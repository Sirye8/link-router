//! Talking to the engine from the link handler, the browser helper and the
//! command line, including starting it again after a crash.

use std::fs::File;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use linkrouter_core::ipc::{Envelope, Request, Response, VERSION, read_message, write_message};
use linkrouter_core::state::{State, unix_now};

use crate::paths;
use crate::pipe::{ConnectError, connect, server_pid};
use crate::signals::{ENGINE_MUTEX, SingleInstance};

/// How long a running engine has to answer.
pub const ANSWER_LIMIT: Duration = Duration::from_millis(500);
/// How long to wait when the engine has to be started first.
pub const START_LIMIT: Duration = Duration::from_secs(2);
/// How long to wait once the engine said it is still working.
pub const WORKING_LIMIT: Duration = Duration::from_secs(10);

/// Why the engine cannot be used for this link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// The user chose Exit: routing stays off until Link Router is started.
    RoutingOff,
    /// The engine stopped too often; restarting was given up.
    GaveUp,
    NotRunning,
    Failed(String),
}

impl Unavailable {
    pub fn describe(&self) -> String {
        match self {
            Self::RoutingOff => "Link Router is turned off (Exit was chosen).".into(),
            Self::GaveUp => "The engine stopped three times in five minutes, so it is not restarted. Start Link Router again.".into(),
            Self::NotRunning => "The engine is not running.".into(),
            Self::Failed(e) => format!("The engine could not be reached: {e}"),
        }
    }
}

pub struct Engine {
    file: File,
    pub pid: Option<u32>,
    /// True when this connection had to start the engine.
    pub started: bool,
}

impl Engine {
    /// Connects to the engine. With `start`, an engine that is not running
    /// is started first, unless the user turned routing off or restarting
    /// was given up.
    pub fn connect(start: bool) -> Result<Self, Unavailable> {
        match connect(Duration::from_millis(100)) {
            Ok(file) => return Ok(Self::from(file, false)),
            Err(ConnectError::Other(e)) => return Err(Unavailable::Failed(e)),
            Err(ConnectError::NotRunning | ConnectError::Busy) => {}
        }
        let dir = paths::config_dir();
        let mut state = State::load(&dir);
        if state.routing_off {
            return Err(Unavailable::RoutingOff);
        }
        if !start {
            return Err(Unavailable::NotRunning);
        }
        if !SingleInstance::is_held(ENGINE_MUTEX) {
            if state.gave_up {
                return Err(Unavailable::GaveUp);
            }
            let allowed = state.record_restart(unix_now());
            let _ = state.save(&dir);
            if !allowed {
                return Err(Unavailable::GaveUp);
            }
            spawn_engine(&["--restarted"]).map_err(Unavailable::Failed)?;
        }
        let deadline = Instant::now() + START_LIMIT;
        loop {
            match connect(Duration::from_millis(50)) {
                Ok(file) => return Ok(Self::from(file, true)),
                Err(ConnectError::Other(e)) => return Err(Unavailable::Failed(e)),
                Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => return Err(Unavailable::Failed("the engine did not start in time".into())),
            }
        }
    }

    fn from(file: File, started: bool) -> Self {
        let pid = server_pid(&file);
        Self { file, pid, started }
    }

    pub fn send(&mut self, request: Request) -> Result<(), String> {
        write_message(&mut self.file, &Envelope::new(request))
    }

    /// Waits for the next answer, at most `limit`.
    pub fn receive(&mut self, limit: Duration) -> Result<Response, String> {
        let mut reader = self.file.try_clone().map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(read_message::<_, Envelope<Response>>(&mut reader));
        });
        let envelope = rx.recv_timeout(limit).map_err(|_| "the engine did not answer in time".to_owned())??;
        if envelope.version != VERSION {
            return Err(format!("the engine is version {}, this program is {VERSION}; restart Link Router", envelope.version));
        }
        Ok(envelope.body)
    }

    /// Sends a request and waits for its answer.
    pub fn ask(&mut self, request: Request, limit: Duration) -> Result<Response, String> {
        self.send(request)?;
        self.receive(limit)
    }
}

/// Starts a program that outlives this one, such as the engine.
///
/// It gets no console handles. Windows also hands a new process every
/// inheritable handle of its parent, so this program's own standard handles are
/// made non-inheritable first: if they are a pipe that a caller reads to its
/// end (a script running `linkrouter install`, say), the engine would keep that
/// pipe open and the caller would wait forever.
pub fn spawn_detached(cmd: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: GetStdHandle has no preconditions; a null or invalid handle
        // only makes SetHandleInformation fail, which is harmless here.
        unsafe { SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0) };
    }
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()
}

/// Starts the engine next to this program.
pub fn spawn_engine(args: &[&str]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("linkrouter-engine.exe");
    if !exe.is_file() {
        return Err(format!("{} is missing", exe.display()));
    }
    spawn_detached(std::process::Command::new(&exe).args(args)).map(drop)
        .map_err(|e| format!("could not start the engine: {e}"))
}
