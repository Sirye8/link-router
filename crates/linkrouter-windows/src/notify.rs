//! Windows notifications. A notice never contains a link or a token: only a
//! random id inside a `linkrouter:` address, which the link handler passes
//! back to the engine when a button is pressed.

use std::path::Path;

use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::HSTRING;

use crate::register::ACTION_SCHEME;
use crate::registry::{Root, delete_tree, set_string};

/// The id Windows files Link Router's notices under.
pub const APP_ID: &str = "LinkRouter.App";
const GROUP: &str = "linkrouter";

/// Lets an unpackaged program show notices with its own name and icon.
pub fn register_app_id(icon_png: Option<&Path>) -> Result<(), String> {
    let key = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    set_string(Root::CurrentUser, &key, Some("DisplayName"), "Link Router")?;
    if let Some(icon) = icon_png.filter(|p| p.is_file()) {
        set_string(Root::CurrentUser, &key, Some("IconUri"), &icon.display().to_string())?;
    }
    Ok(())
}

pub fn unregister_app_id() -> Result<(), String> {
    delete_tree(Root::CurrentUser, &format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
}

/// One button on a notice: its label and the action after `linkrouter:`.
pub struct Button<'a> {
    pub label: &'a str,
    pub action: &'a str,
}

/// Shows a notice. `tag` lets it be removed later with `remove`.
pub fn show(tag: &str, title: &str, text: &str, buttons: &[Button<'_>]) -> Result<(), String> {
    let mut actions = String::new();
    for b in buttons {
        actions.push_str(&format!(
            r#"<action content="{}" activationType="protocol" arguments="{}:{}"/>"#,
            escape(b.label),
            ACTION_SCHEME,
            escape(b.action)
        ));
    }
    let xml = format!(
        r#"<toast activationType="protocol" launch="{ACTION_SCHEME}:settings" duration="short"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual>{}<audio silent="true"/></toast>"#,
        escape(title),
        escape(text),
        if actions.is_empty() { String::new() } else { format!("<actions>{actions}</actions>") }
    );
    let run = || -> windows::core::Result<()> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml.as_str()))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        toast.SetTag(&HSTRING::from(tag))?;
        toast.SetGroup(&HSTRING::from(GROUP))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)
    };
    run().map_err(|e| e.message().to_string())
}

/// Removes a notice from the screen and from the notification centre.
pub fn remove(tag: &str) {
    if let Ok(history) = ToastNotificationManager::History() {
        let _ = history.RemoveGroupedTagWithId(&HSTRING::from(tag), &HSTRING::from(GROUP), &HSTRING::from(APP_ID));
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped() {
        assert_eq!(escape(r#"<a href="x">&'"#), "&lt;a href=&quot;x&quot;&gt;&amp;&apos;");
    }
}
