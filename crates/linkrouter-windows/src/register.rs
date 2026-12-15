//! Per-user registration as a web link handler, the way Windows 11 expects:
//! a ProgId, a Capabilities key and an entry under RegisteredApplications.
//! The user picks Link Router as the default in Windows Settings; nothing
//! here changes the default or touches the protected UserChoice keys.

use std::path::Path;

use crate::registry::{Key, Root, delete_tree, delete_value, set_string};

pub const APP_NAME: &str = "Link Router";
pub const PROG_ID: &str = "LinkRouter.URL";
/// Addresses used by Link Router's own notices, such as "Open in browser instead".
pub const ACTION_SCHEME: &str = "linkrouter";
const CAPABILITIES: &str = r"Software\LinkRouter\Capabilities";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const DESCRIPTION: &str = "Opens web links in the right app: Spotify, Discord, Steam or any app or browser you choose.";

/// The command Windows runs for a link. `%1` is left unquoted on purpose,
/// as browsers do; the handler takes the rest of the line as the link.
pub fn handler_command(handler: &Path) -> String {
    format!("\"{}\" --single-argument %1", handler.display())
}

pub fn register(handler: &Path) -> Result<(), String> {
    let exe = handler.display().to_string();
    let icon = format!("{exe},0");
    let classes = format!(r"Software\Classes\{PROG_ID}");
    set_string(Root::CurrentUser, &classes, None, "Link Router web link")?;
    set_string(Root::CurrentUser, &classes, Some("FriendlyTypeName"), "Link Router web link")?;
    set_string(Root::CurrentUser, &format!(r"{classes}\DefaultIcon"), None, &icon)?;
    set_string(Root::CurrentUser, &format!(r"{classes}\shell\open\command"), None, &handler_command(handler))?;
    set_string(Root::CurrentUser, &format!(r"{classes}\Application"), Some("ApplicationName"), APP_NAME)?;
    set_string(Root::CurrentUser, &format!(r"{classes}\Application"), Some("ApplicationDescription"), DESCRIPTION)?;
    set_string(Root::CurrentUser, &format!(r"{classes}\Application"), Some("ApplicationIcon"), &icon)?;

    set_string(Root::CurrentUser, CAPABILITIES, Some("ApplicationName"), APP_NAME)?;
    set_string(Root::CurrentUser, CAPABILITIES, Some("ApplicationDescription"), DESCRIPTION)?;
    set_string(Root::CurrentUser, CAPABILITIES, Some("ApplicationIcon"), &icon)?;
    for scheme in ["http", "https"] {
        set_string(Root::CurrentUser, &format!(r"{CAPABILITIES}\URLAssociations"), Some(scheme), PROG_ID)?;
    }
    set_string(Root::CurrentUser, r"Software\RegisteredApplications", Some(APP_NAME), CAPABILITIES)?;

    let action = format!(r"Software\Classes\{ACTION_SCHEME}");
    set_string(Root::CurrentUser, &action, None, "URL:Link Router action")?;
    set_string(Root::CurrentUser, &action, Some("URL Protocol"), "")?;
    set_string(Root::CurrentUser, &format!(r"{action}\shell\open\command"), None, &handler_command(handler))?;
    notify_changed();
    Ok(())
}

/// Removes everything `register` and `set_startup` wrote, and nothing else.
pub fn unregister() -> Result<(), String> {
    delete_tree(Root::CurrentUser, &format!(r"Software\Classes\{PROG_ID}"))?;
    delete_tree(Root::CurrentUser, &format!(r"Software\Classes\{ACTION_SCHEME}"))?;
    delete_tree(Root::CurrentUser, r"Software\LinkRouter")?;
    delete_value(Root::CurrentUser, r"Software\RegisteredApplications", APP_NAME)?;
    set_startup(None)?;
    notify_changed();
    Ok(())
}

/// The handler path Windows would start, if Link Router is registered.
pub fn registered_handler() -> Option<String> {
    let command = Key::open(Root::CurrentUser, &format!(r"Software\Classes\{PROG_ID}\shell\open\command"))?.string(None, None)?;
    crate::browsers::program_from_command(&command)
}

/// The ProgId Windows uses for `https` links now.
pub fn current_default() -> Option<String> {
    Key::open(Root::CurrentUser, r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice")?.string(None, Some("ProgId"))
}

pub fn is_default() -> bool {
    current_default().as_deref() == Some(PROG_ID)
}

/// Starts the engine when the user signs in, or stops doing so with `None`.
pub fn set_startup(engine: Option<&Path>) -> Result<(), String> {
    match engine {
        Some(exe) => set_string(Root::CurrentUser, RUN_KEY, Some(APP_NAME), &format!("\"{}\"", exe.display())),
        None => delete_value(Root::CurrentUser, RUN_KEY, APP_NAME),
    }
}

pub fn startup_command() -> Option<String> {
    Key::open(Root::CurrentUser, RUN_KEY)?.string(None, Some(APP_NAME))
}

/// The Windows Settings page where the user makes Link Router the default.
pub fn default_apps_page() -> String {
    format!("ms-settings:defaultapps?registeredAppUser={}", APP_NAME.replace(' ', "%20"))
}

fn notify_changed() {
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    // SAFETY: tells Explorer that associations changed; no data is passed.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}
