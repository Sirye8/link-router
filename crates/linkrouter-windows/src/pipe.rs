//! The named pipe between the engine and the programs that talk to it.
//!
//! Only the current Windows user can connect: the pipe's access list names
//! that user alone, remote clients are refused, and the name includes the
//! user's SID and the Windows session. The engine creates the first
//! instance with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so it can never attach to a
//! pipe someone else created. Clients check that the process on the other
//! end runs as the same user.

use std::fs::{File, OpenOptions};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    PIPE_WAIT,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};

use crate::wide::{from_wide, wide};

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_BUSY: i32 = 231;

/// `\\.\pipe\LinkRouter-<session>-<user SID>`.
pub fn pipe_name() -> Result<String, String> {
    let sid = process_user_sid(None)?;
    let mut session = 0;
    // SAFETY: writes one u32.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    Ok(format!(r"\\.\pipe\LinkRouter-{session}-{sid}"))
}

/// The user SID of a process, as text. `None` means this process.
pub fn process_user_sid(pid: Option<u32>) -> Result<String, String> {
    // SAFETY: handles are checked and closed; buffers are sized from the API.
    unsafe {
        let process = match pid {
            None => GetCurrentProcess(),
            Some(pid) => {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if h.is_null() {
                    return Err(last_error());
                }
                h
            }
        };
        let mut token: HANDLE = null_mut();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        if pid.is_some() {
            CloseHandle(process);
        }
        if opened == 0 {
            return Err(last_error());
        }
        let mut len = 0;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len);
        CloseHandle(token);
        if ok == 0 {
            return Err(last_error());
        }
        let user = &*buf.as_ptr().cast::<TOKEN_USER>();
        let mut text = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(last_error());
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = from_wide(std::slice::from_raw_parts(text, len));
        LocalFree(text as HLOCAL);
        Ok(sid)
    }
}

/// One instance of the server end, waiting for a client.
pub struct Listener {
    handle: HANDLE,
}

// SAFETY: a pipe handle may be used from any thread.
unsafe impl Send for Listener {}

impl Listener {
    /// Creates a pipe instance. `first` must be true for the very first one.
    pub fn create(name: &str, first: bool) -> Result<Self, String> {
        let sid = process_user_sid(None)?;
        // Protected DACL: full access for this user only.
        let sddl = wide(format!("D:P(A;;GA;;;{sid})"))?;
        let name = wide(name)?;
        // SAFETY: the descriptor is freed below; `name` is null-terminated.
        unsafe {
            let mut sd: PSECURITY_DESCRIPTOR = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) == 0 {
                return Err(last_error());
            }
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
            let open_mode = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
            let handle = CreateNamedPipeW(
                name.as_ptr(),
                open_mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                &sa,
            );
            LocalFree(sd as HLOCAL);
            if handle == INVALID_HANDLE_VALUE {
                return Err(last_error());
            }
            Ok(Self { handle })
        }
    }

    /// Waits for a client and returns the connection.
    pub fn accept(self) -> Result<File, String> {
        // SAFETY: valid pipe handle, synchronous call.
        let ok = unsafe { ConnectNamedPipe(self.handle, null_mut()) } != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        // SAFETY: ownership of the handle moves into the File.
        let file = unsafe { File::from_raw_handle(self.handle) };
        std::mem::forget(self);
        if ok { Ok(file) } else { Err(last_error()) }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: closes the handle this Listener owns.
        unsafe { CloseHandle(self.handle) };
    }
}

/// Why a connection to the engine failed.
#[derive(Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// No engine is listening.
    NotRunning,
    /// The pipe exists but stayed busy.
    Busy,
    /// Something else, such as a pipe owned by another user.
    Other(String),
}

/// Connects to the engine, retrying while all instances are busy.
pub fn connect(timeout: Duration) -> Result<File, ConnectError> {
    let name = pipe_name().map_err(ConnectError::Other)?;
    let deadline = Instant::now() + timeout;
    loop {
        match OpenOptions::new().read(true).write(true).open(&name) {
            Ok(file) => {
                check_server(&file).map_err(ConnectError::Other)?;
                return Ok(file);
            }
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => return Err(ConnectError::NotRunning),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                if Instant::now() >= deadline {
                    return Err(ConnectError::Busy);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(ConnectError::Other(e.to_string())),
        }
    }
}

fn check_server(file: &File) -> Result<(), String> {
    let mut pid = 0;
    // SAFETY: valid client pipe handle.
    if unsafe { GetNamedPipeServerProcessId(file.as_raw_handle() as HANDLE, &mut pid) } == 0 {
        return Err(last_error());
    }
    if process_user_sid(Some(pid))? != process_user_sid(None)? {
        return Err("the pipe belongs to another user".into());
    }
    Ok(())
}

/// The engine's process ID, for `AllowSetForegroundWindow`.
pub fn server_pid(file: &File) -> Option<u32> {
    let mut pid = 0;
    // SAFETY: valid client pipe handle.
    (unsafe { GetNamedPipeServerProcessId(file.as_raw_handle() as HANDLE, &mut pid) } != 0).then_some(pid)
}

fn last_error() -> String {
    // SAFETY: reads this thread's last error.
    let code = unsafe { GetLastError() };
    std::io::Error::from_raw_os_error(code as i32).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use linkrouter_core::ipc::{read_message, write_message};

    #[test]
    fn sid_and_name() {
        let sid = process_user_sid(None).unwrap();
        assert!(sid.starts_with("S-1-"), "{sid}");
        assert!(pipe_name().unwrap().ends_with(&sid));
    }

    #[test]
    fn a_second_first_instance_is_refused_and_messages_flow() {
        let name = format!(r"\\.\pipe\LinkRouter-test-{}", std::process::id());
        let listener = Listener::create(&name, true).unwrap();
        assert!(Listener::create(&name, true).is_err(), "nobody else may claim the name");
        let server = std::thread::spawn(move || {
            let mut conn = listener.accept().unwrap();
            let msg: String = read_message(&mut conn).unwrap();
            write_message(&mut conn, &format!("echo {msg}")).unwrap();
        });
        let mut client = loop {
            match OpenOptions::new().read(true).write(true).open(&name) {
                Ok(f) => break f,
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        check_server(&client).unwrap();
        write_message(&mut client, &"hi".to_owned()).unwrap();
        let reply: String = read_message(&mut client).unwrap();
        assert_eq!(reply, "echo hi");
        server.join().unwrap();
    }
}
