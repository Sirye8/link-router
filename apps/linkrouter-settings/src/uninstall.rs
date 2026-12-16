//! `linkrouter-settings --uninstall [--silent]`: the window Windows opens from
//! Installed apps. It runs `linkrouter.exe uninstall` and then removes the
//! program folder, this program included, once its window has closed.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use linkrouter_core::ipc::VERSION;
use linkrouter_ui::ui::glyph;
use linkrouter_ui::wizard::{self, Job, Plan, Progress, Row};
use linkrouter_windows::{launch, paths, register};

const NO_WINDOW: u32 = 0x0800_0000;

fn here() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// This copy is the installed one, so the folder goes too.
fn installed() -> bool {
    let (a, b) = (here(), paths::install_dir());
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

fn system32(name: &str) -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("System32").join(name)
}

/// Runs `linkrouter.exe uninstall --quiet`. Its output goes to a file for the error message.
fn uninstall(wipe: bool) -> Result<(), String> {
    let cli = here().join("linkrouter.exe");
    if !cli.is_file() {
        return Err(format!("{} is missing.", cli.display()));
    }
    let log = std::env::temp_dir().join(format!("linkrouter-uninstall-{}.log", std::process::id()));
    let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&cli);
    cmd.args(["uninstall", "--quiet"]);
    if wipe {
        cmd.arg("--remove-settings");
    }
    let status = cmd.stdout(out).stderr(err).creation_flags(NO_WINDOW).status().map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_file(&log);
    if status.success() {
        Ok(())
    } else if text.trim().is_empty() {
        Err(format!("linkrouter.exe uninstall failed ({status})."))
    } else {
        Err(text.trim().to_owned())
    }
}

/// Everything in the folder but this program, which is still running.
fn remove_files() {
    let me = std::env::current_exe().ok();
    let Ok(entries) = std::fs::read_dir(here()) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if Some(&p) == me.as_ref() {
            continue;
        }
        let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
    }
}

/// A running program can't delete its own file, so leave that to a command
/// that waits for it. The path goes through the environment, where no
/// character in it means anything.
fn remove_folder_later() {
    let script =
        "for /l %i in (1,1,30) do @if exist \"%LINKROUTER_HOME%\" (rmdir /s /q \"%LINKROUTER_HOME%\" & %SystemRoot%\\System32\\ping.exe -n 2 127.0.0.1 >nul)";
    let _ = Command::new(system32("cmd.exe"))
        .raw_arg(format!("/d /c {script}"))
        .env("LINKROUTER_HOME", paths::install_dir())
        .current_dir(std::env::temp_dir())
        .creation_flags(NO_WINDOW)
        .spawn();
}

fn work(p: &Progress, wipe: bool) -> Result<(), String> {
    p.step(0);
    p.step(1);
    uninstall(wipe)?;
    p.step(2);
    if installed() {
        remove_files();
    }
    Ok(())
}

fn choose_browser() {
    let _ = launch::shell_open("ms-settings:defaultapps");
}

pub fn run(args: &[String]) {
    if args.iter().any(|a| a == "--silent") {
        if work(&Progress::default(), args.iter().any(|a| a == "--remove-settings")).is_ok() && installed() {
            remove_folder_later();
        }
        return;
    }
    let was_default = register::is_default();
    let mut ask = vec![Row::new(glyph::GLOBE, "Links open straight in your browser again"), Row::new(glyph::APPS, "Your apps and browsers are not changed")];
    if was_default {
        ask.push(Row::warn(glyph::WARN, "Link Router opens your web links now. Afterwards, Windows asks which app should."));
    }
    let plan = Plan {
        job: Job::Remove,
        name: "Link Router",
        version: VERSION.to_owned(),
        from: None,
        icon: crate::ICON_PNG,
        accent: 0x5B5BF0,
        ask,
        done: vec![Row::new(glyph::CHECK, "Everything Link Router changed in Windows is back as it was")],
        kept: Some("Its settings, rules and history are kept, in case you install it again".into()),
        steps: vec!["Closing Link Router", "Putting Windows back as it was", "Removing its files"],
        wipe: installed().then_some("Also delete its settings, rules and history"),
        extra: was_default.then(|| (Row::new(glyph::GEAR, "Choose the app for web links in Windows Settings"), "Windows Settings", choose_browser as fn())),
        open: String::new(),
        work: Arc::new(work),
    };
    let out = wizard::run(plan);
    if out.done && installed() {
        remove_folder_later();
    }
}
