//! Carrying out a routing decision.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};

use linkrouter_core::{Decision, Outcome, Plan, Step};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::registry::scheme_registered;
use crate::wide::{from_wide, wide};

/// Brave 1.95 added `--container`. Older versions ignore it and open the link
/// in the normal session, which would mean the wrong account.
const BRAVE_CONTAINERS_SINCE: (u16, u16) = (1, 95);

/// What happened, in words for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub text: String,
    pub used_fallback: bool,
}

/// Carries out a decision. A step that fails in a way Windows can report
/// falls back to the decision's fallback step. Windows cannot tell whether an
/// application understood a link, so success means "handed over".
pub fn execute(d: &Decision) -> Result<Report, String> {
    match &d.outcome {
        Outcome::Open(step) => match run_step(step) {
            Ok(()) => Ok(Report { text: format!("Sent to {}.", step.label), used_fallback: false }),
            Err(e) => fallback(d, &format!("Could not open in {}: {e}", step.label)),
        },
        Outcome::Fallback { reason } => fallback(d, reason),
        Outcome::Resolve { .. } => fallback(d, "Short links are resolved from phase 2 on."),
        Outcome::Ask => fallback(d, "Choosing where to open a link arrives with the settings app."),
        Outcome::Ignore => Ok(Report { text: "Ignored, as the rule says.".into(), used_fallback: false }),
    }
}

fn fallback(d: &Decision, reason: &str) -> Result<Report, String> {
    run_step(&d.fallback).map_err(|e| format!("{reason} The fallback, {}, also failed: {e}", d.fallback.label))?;
    Ok(Report { text: format!("{reason} Opened in {}.", d.fallback.label), used_fallback: true })
}

/// Starts one step after checking what can be checked first.
pub fn run_step(step: &Step) -> Result<(), String> {
    if let Some(name) = &step.only_if_running
        && !process_running(name) {
            return Err(format!("{name} is not running"));
        }
    match &step.plan {
        Plan::OpenUri { uri, scheme } => {
            if !scheme_registered(scheme) {
                return Err(format!("no application is registered for {scheme}: links"));
            }
            shell_open(uri)
        }
        Plan::Run { program, args, cwd } => {
            if !program.is_file() {
                return Err(format!("{} does not exist", program.display()));
            }
            if step.container.is_some() {
                check_brave_containers(program)?;
            }
            let mut cmd = Command::new(program);
            // Each argument is passed separately and quoted by the standard
            // library. Nothing goes through a shell.
            cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            if let Some(dir) = cwd {
                cmd.current_dir(dir);
            }
            // CREATE_BREAKAWAY_FROM_JOB is not used: the child may stay in a job
            // the caller is in. CREATE_NEW_PROCESS_GROUP keeps Ctrl+C in a
            // terminal from reaching the launched program.
            cmd.creation_flags(0x0000_0200);
            cmd.spawn().map(drop).map_err(|e| e.to_string())
        }
    }
}

/// Opens an application address through Windows, as if it were clicked.
pub fn shell_open(uri: &str) -> Result<(), String> {
    let verb = wide("open")?;
    let file = wide(uri)?;
    // SAFETY: COM may already be set up on this thread, which is fine.
    unsafe { CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) };
    // SAFETY: an all-zero SHELLEXECUTEINFOW is valid; the fields used are set below.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    // NOASYNC: finish before returning, as this process may exit right away.
    // FLAG_NO_UI: report errors to us instead of showing a dialog.
    info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    // SAFETY: `info` and the strings it points to live until the call returns.
    if unsafe { ShellExecuteExW(&mut info) } != 0 {
        Ok(())
    } else {
        // SAFETY: reads this thread's last error.
        let code = unsafe { GetLastError() };
        Err(std::io::Error::from_raw_os_error(code as i32).to_string())
    }
}

/// True if a process with this file name (such as `Spotify.exe`) is running.
pub fn process_running(name: &str) -> bool {
    // SAFETY: the snapshot handle is checked and closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return false;
    }
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = false;
    // SAFETY: `entry.dwSize` is set as the API requires.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        if from_wide(&entry.szExeFile).eq_ignore_ascii_case(name) {
            found = true;
            break;
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: closes the snapshot opened above.
    unsafe { CloseHandle(snapshot) };
    found
}

/// The four-part file version of a program, such as `[159, 1, 101, 63]`.
pub fn file_version(path: &Path) -> Option<[u16; 4]> {
    let name = wide(path).ok()?;
    let mut ignored = 0;
    // SAFETY: `name` is null-terminated.
    let size = unsafe { GetFileVersionInfoSizeW(name.as_ptr(), &mut ignored) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` holds `size` bytes.
    if unsafe { GetFileVersionInfoW(name.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let root = wide("\\").ok()?;
    let mut ptr = null_mut();
    let mut len = 0;
    // SAFETY: on success `ptr` points into `data`, which outlives its use here.
    if unsafe { VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut ptr, &mut len) } == 0
        || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
    {
        return None;
    }
    // SAFETY: Windows returned a VS_FIXEDFILEINFO of at least `len` bytes.
    let info = unsafe { std::ptr::read_unaligned(ptr.cast::<VS_FIXEDFILEINFO>()) };
    Some([
        (info.dwFileVersionMS >> 16) as u16,
        info.dwFileVersionMS as u16,
        (info.dwFileVersionLS >> 16) as u16,
        info.dwFileVersionLS as u16,
    ])
}

/// Brave's file version is the Chromium major version followed by Brave's
/// own version: 159.1.101.63 is Brave 1.101.63.
fn check_brave_containers(program: &Path) -> Result<(), String> {
    let stem = program.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase());
    if stem.as_deref() != Some("brave") {
        return Err("containers only work in Brave".into());
    }
    let [_, major, minor, patch] = file_version(program).ok_or("Brave's version could not be read, so the container may be ignored")?;
    if (major, minor) < BRAVE_CONTAINERS_SINCE {
        return Err(format!(
            "Brave {major}.{minor}.{patch} would ignore the container and use your normal session. Update Brave to {}.{} or newer",
            BRAVE_CONTAINERS_SINCE.0, BRAVE_CONTAINERS_SINCE.1
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_this_test_process() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy();
        assert!(process_running(&name));
        assert!(!process_running("linkrouter-no-such-process.exe"));
    }

    #[test]
    fn reads_file_versions() {
        let windir = std::env::var("WINDIR").unwrap();
        let v = file_version(&Path::new(&windir).join(r"System32\kernel32.dll")).unwrap();
        assert!(v[2] > 0, "{v:?}");
        let brave = Path::new(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe");
        if brave.is_file() {
            let v = file_version(brave).unwrap();
            assert!(v[0] > 100 && v[1] == 1, "Brave's version looks like Chromium.1.x.y: {v:?}");
            check_brave_containers(brave).unwrap();
        }
    }

    #[test]
    fn unregistered_schemes_fail_before_launching() {
        let step = Step {
            plan: Plan::OpenUri { uri: "linkrouter-test-not-a-real-scheme:x".into(), scheme: "linkrouter-test-not-a-real-scheme".into() },
            label: "Test".into(),
            only_if_running: None,
            container: None,
            browser: false,
        };
        assert!(run_step(&step).unwrap_err().contains("no application"));
    }

    #[test]
    fn missing_programs_and_processes_fail_before_launching() {
        let step = Step {
            plan: Plan::Run { program: r"C:\linkrouter-missing\app.exe".into(), args: vec![], cwd: None },
            label: "Test".into(),
            only_if_running: None,
            container: None,
            browser: false,
        };
        assert!(run_step(&step).unwrap_err().contains("does not exist"));
        let step = Step { only_if_running: Some("linkrouter-no-such-process.exe".into()), ..step };
        assert!(run_step(&step).unwrap_err().contains("not running"));
    }
}
