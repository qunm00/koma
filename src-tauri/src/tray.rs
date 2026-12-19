// The menu bar item: what it says, and what its menu does.
//
// The countdown lives here because the popover window can be closed while a
// session keeps running.

use std::time::Duration;
use tauri::AppHandle;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

pub const TRAY_ID: &str = "koma";
pub const OPEN_DASHBOARD: &str = "open-dashboard";
pub const CHOOSE_DATA_FOLDER: &str = "choose-data-folder";
pub const QUIT: &str = "quit";

const TRAY_ICON: &[u8] = include_bytes!("../icons/tray.png");

/// What the menu bar shows. Nothing is idle; `24:59` while counting; minutes are
/// never truncated, so an hour and a half reads `90:00`.
pub fn title_for(remaining: Option<Duration>) -> Option<String> {
    remaining.map(|left| {
        let seconds = left.as_secs();
        format!("{}:{:02}", seconds / 60, seconds % 60)
    })
}

/// Build the tray item and its menu.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN_DASHBOARD, "Open dashboard", true, None::<&str>)?;
    let choose = MenuItem::with_id(
        app,
        CHOOSE_DATA_FOLDER,
        "Choose data folder…",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, QUIT, "Quit koma", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &choose, &quit])?;

    TrayIconBuilder::with_id(TRAY_ID)
        // A template image is drawn from its alpha channel, so the system keeps
        // it readable in both light and dark menu bars.
        .icon_templated(tauri::image::Image::from_bytes(TRAY_ICON)?)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            OPEN_DASHBOARD => super::show_dashboard(app),
            CHOOSE_DATA_FOLDER => super::ask_for_data_folder(app),
            QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // Left click toggles the popover. Right click belongs to the menu,
            // which the tray shows on its own.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                super::toggle_popover(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

/// Set the countdown text, or clear it when nothing is running.
pub fn set_title(app: &AppHandle, remaining: Option<Duration>) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_title(title_for(remaining));
    }
}

#[cfg(test)]
mod tests {
    use super::title_for;
    use std::time::Duration;

    #[test]
    fn formats_remaining_as_minutes_and_seconds() {
        assert_eq!(
            title_for(Some(Duration::from_secs(1499))).as_deref(),
            Some("24:59")
        );
        assert_eq!(
            title_for(Some(Duration::from_secs(9))).as_deref(),
            Some("0:09")
        );
    }

    #[test]
    fn shows_nothing_when_idle() {
        assert_eq!(title_for(None), None);
    }

    #[test]
    fn formats_an_hour_plus_without_truncating() {
        assert_eq!(
            title_for(Some(Duration::from_secs(7200))).as_deref(),
            Some("120:00")
        );
    }

    #[test]
    fn a_finished_countdown_reads_zero() {
        assert_eq!(title_for(Some(Duration::ZERO)).as_deref(), Some("0:00"));
    }
}
