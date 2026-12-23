//! Native toast notifications.
//!
//! Toasts need an AppUserModelID registered under HKCU. That key is written lazily, the first time
//! a notification is actually shown.

use std::sync::Once;

use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::HSTRING;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

use super::wide;

const APP_ID: &str = "Orbit.Terminal";

/// Gives the process its own taskbar and notification identity.
pub fn set_app_identity() {
    // SAFETY: null-terminated string.
    unsafe { SetCurrentProcessExplicitAppUserModelID(wide(APP_ID).as_ptr()) };
}

fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let key_path = wide(format!(r"Software\Classes\AppUserModelId\{APP_ID}"));
        let (name, value) = (wide("DisplayName"), wide("Orbit"));
        // SAFETY: valid strings and out-parameters; the key is closed on success.
        unsafe {
            let mut key = std::mem::zeroed();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key_path.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_WRITE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            ) == 0
            {
                RegSetValueExW(
                    key,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                );
                RegCloseKey(key);
            }
        }
    });
}

pub fn escape_xml(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .fold(String::with_capacity(s.len()), |mut o, c| {
            match c {
                '&' => o.push_str("&amp;"),
                '<' => o.push_str("&lt;"),
                '>' => o.push_str("&gt;"),
                '"' => o.push_str("&quot;"),
                '\'' => o.push_str("&apos;"),
                c => o.push(c),
            }
            o
        })
}

/// Shows a toast. `tag` replaces an earlier toast about the same session.
pub fn toast(title: &str, body: &str, tag: &str) -> windows::core::Result<()> {
    register();
    let xml = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual><audio silent=\"true\"/></toast>",
        escape_xml(title),
        escape_xml(body)
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    toast.SetTag(&HSTRING::from(&tag[..tag.len().min(16)]))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)
}
