//! A plain system alert, for the problems the user has to hear about.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication};
use objc2_foundation::NSString;

fn show(mtm: MainThreadMarker, title: &str, text: &str, buttons: &[&str]) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(text));
    for button in buttons {
        alert.addButtonWithTitle(&NSString::from_str(button));
    }
    if buttons.is_empty() {
        alert.runModal();
        return false;
    }
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Shows a modal alert and returns when it is dismissed. Safe to call before the
/// GPUI app has started, which is when a database that will not open is found.
pub fn alert(mtm: MainThreadMarker, title: &str, text: &str) {
    show(mtm, title, text, &[]);
}

/// A two-button alert. Returns `true` when the first (action) button was
/// pressed, `false` on cancel or close.
pub fn confirm(mtm: MainThreadMarker, title: &str, text: &str, action: &str, cancel: &str) -> bool {
    show(mtm, title, text, &[action, cancel])
}
