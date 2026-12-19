// The popover as a macOS panel.
//
// A plain Tauri window activates the app when it is clicked, which takes focus
// from whatever you were in — the wrong thing for a popover under a menu bar
// item. The fix is an NSPanel with the non-activating style mask, which Tauri
// does not expose, so the window is converted here with `tauri-nspanel`.
//
// The placement maths is pure and tested; the AppKit calls are not, because they
// only exist on macOS and this workspace builds on Linux too.

/// Where the popover goes: centred under the tray icon, and never off the left or
/// right edge of the screen. Only the macOS panel places itself, so elsewhere this
/// is compiled for its tests alone.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn popover_origin(
    tray_x: f64,
    tray_y: f64,
    tray_height: f64,
    width: f64,
    screen_width: f64,
) -> (f64, f64) {
    let centred = tray_x - width / 2.0;
    let max_x = (screen_width - width).max(0.0);
    (centred.clamp(0.0, max_x), tray_y + tray_height)
}

#[cfg(target_os = "macos")]
mod macos {
    use super::popover_origin;
    use tauri::{AppHandle, Manager, Position, Size};
    use tauri_nspanel::ManagerExt;

    /// Tray and window rectangles arrive as either physical or logical pixels.
    /// Return the three numbers the placement needs, in whichever unit they came.
    fn rect_parts(rect: tauri::Rect) -> (f64, f64, f64) {
        let (x, y) = match rect.position {
            Position::Physical(p) => (f64::from(p.x), f64::from(p.y)),
            Position::Logical(p) => (p.x, p.y),
        };
        let height = match rect.size {
            Size::Physical(s) => f64::from(s.height),
            Size::Logical(s) => s.height,
        };
        (x, y, height)
    }

    pub fn show(app: &AppHandle) {
        let Some(window) = app.get_webview_window("popover") else {
            return;
        };

        if let Some(tray) = app.tray_by_id(crate::tray::TRAY_ID)
            && let Ok(Some(rect)) = tray.rect()
        {
            let (tray_x, tray_y, tray_height) = rect_parts(rect);

            let size = window
                .outer_size()
                .map(|s| (f64::from(s.width), f64::from(s.height)))
                .unwrap_or((320.0, 400.0));
            let screen_width = window
                .current_monitor()
                .ok()
                .flatten()
                .map(|m| f64::from(m.size().width) / m.scale_factor())
                .unwrap_or(1512.0);

            let (x, y) = popover_origin(tray_x, tray_y, tray_height, size.0, screen_width);
            let _ = window.set_position(tauri::PhysicalPosition::new(x as i32, y as i32));
        }

        // `show_and_make_key` is the panel call: it takes clicks without
        // activating the app. `set_focus` would activate the whole app.
        if let Ok(panel) = app.get_webview_panel("popover") {
            panel.show_and_make_key();
        } else {
            let _ = window.show();
        }
    }

    /// A menu bar item toggles: the second click puts the popover away.
    pub fn toggle(app: &AppHandle) {
        if let Ok(panel) = app.get_webview_panel("popover")
            && panel.is_visible()
        {
            panel.hide();
            return;
        }
        show(app);
    }

    pub fn hide(app: &AppHandle) {
        if let Ok(panel) = app.get_webview_panel("popover") {
            panel.hide();
        } else if let Some(window) = app.get_webview_window("popover") {
            let _ = window.hide();
        }
    }

    /// Convert the popover window into a panel once, at startup, before the user
    /// can see it.
    pub fn init(app: &AppHandle) -> tauri::Result<()> {
        use tauri_nspanel::{
            CollectionBehavior, PanelLevel, StyleMask, WebviewWindowExt, tauri_panel,
        };

        tauri_panel! {
            panel!(PopoverPanel {
                config: {
                    can_become_key_window: true,
                    can_become_main_window: false,
                    is_floating_panel: true,
                    becomes_key_only_if_needed: true
                }
            })
        }

        let Some(window) = app.get_webview_window("popover") else {
            return Ok(());
        };
        let panel = window.to_panel::<PopoverPanel>()?;

        let _ = panel.set_style_mask(StyleMask::empty().nonactivating_panel().value());
        panel.set_level(PanelLevel::PopUpMenu.value());
        panel.set_collection_behavior(
            CollectionBehavior::new()
                .can_join_all_spaces()
                .full_screen_auxiliary()
                .transient()
                .ignores_cycle()
                .value(),
        );
        panel.set_hides_on_deactivate(false);

        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub use macos::{hide, init, show, toggle};

#[cfg(not(target_os = "macos"))]
mod other {
    use tauri::{AppHandle, Manager};

    pub fn show(app: &AppHandle) {
        if let Some(window) = app.get_webview_window("popover") {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }

    /// A menu bar item toggles: the second click puts the popover away.
    pub fn toggle(app: &AppHandle) {
        if let Some(window) = app.get_webview_window("popover") {
            if window.is_visible().unwrap_or(false) {
                let _ = window.hide();
            } else {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }
    }

    pub fn hide(app: &AppHandle) {
        if let Some(window) = app.get_webview_window("popover") {
            let _ = window.hide();
        }
    }

    pub fn init(_app: &AppHandle) -> tauri::Result<()> {
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
pub use other::{hide, init, show, toggle};

#[cfg(test)]
mod tests {
    use super::popover_origin;

    #[test]
    fn the_panel_sits_under_the_tray_icon() {
        assert_eq!(
            popover_origin(1000.0, 0.0, 24.0, 320.0, 1512.0),
            (840.0, 24.0)
        );
    }

    #[test]
    fn the_panel_stays_on_screen_at_the_left_edge() {
        assert_eq!(popover_origin(10.0, 0.0, 24.0, 320.0, 1512.0), (0.0, 24.0));
    }

    #[test]
    fn the_panel_stays_on_screen_at_the_right_edge() {
        assert_eq!(
            popover_origin(1500.0, 0.0, 24.0, 320.0, 1512.0),
            (1192.0, 24.0)
        );
    }
}
