//! The koma windows. One bundle draws both; the window's query string decides
//! which one.

pub mod dashboard;
pub mod format;
pub mod popover;

mod bridge;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Popover,
    Dashboard,
}

/// `?view=dashboard` is the dashboard; anything else, including nothing, is the
/// popover, because that is the window you open far more often.
pub fn parse_view(query: &str) -> View {
    let query = query.trim_start_matches('?');
    for pair in query.split('&') {
        let mut parts = pair.splitn(2, '=');
        if parts.next() == Some("view") && parts.next() == Some("dashboard") {
            return View::Dashboard;
        }
    }
    View::Popover
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    let query = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();

    match parse_view(&query) {
        View::Popover => leptos::mount::mount_to_body(popover::Popover),
        View::Dashboard => leptos::mount::mount_to_body(dashboard::Dashboard),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_decides_the_view() {
        assert_eq!(parse_view("?view=dashboard"), View::Dashboard);
        assert_eq!(parse_view("?view=popover"), View::Popover);
        assert_eq!(parse_view(""), View::Popover);
        assert_eq!(parse_view("?view=nonsense"), View::Popover);
        assert_eq!(parse_view("?a=1&view=dashboard"), View::Dashboard);
    }
}
