// The popover panel. This is a plain window for now; Task 16 converts it to a
// non-activating NSPanel so it never steals focus.

use tauri::AppHandle;
use tauri::Manager;

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("popover") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("popover") {
        let _ = window.hide();
    }
}
