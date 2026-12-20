// The app shell: window handling, settings, the tray, and the one-second loop.

pub mod commands;
pub mod state;
pub mod ticker;
mod tray;
mod update;
mod watcher;

mod panel;

use koma_core::{Now, Session, SystemNow, device_id, open_cache, open_memory_cache};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub use state::{MAX_TARGET_SECONDS, SessionState};
pub use ticker::Tick;

/// Everything a command can touch.
pub struct AppCtx {
    pub app: AppHandle,
    pub sessions: Mutex<SessionState>,
    pub cache: Mutex<rusqlite::Connection>,
    /// The watcher on the current data folder. Held here so switching folders
    /// can drop it and start another.
    pub watcher: Mutex<Option<watcher::FolderWatcher>>,
}

impl AppCtx {
    pub fn data_dir(&self) -> PathBuf {
        self.sessions
            .lock()
            .map(|s| s.data_dir.clone())
            .unwrap_or_default()
    }

    /// What the popover shows while a session runs.
    pub fn running_view(&self, now: &dyn Now) -> Option<commands::RunningView> {
        let sessions = self.sessions.lock().ok()?;
        let running = sessions.running.as_ref()?;
        Some(commands::RunningView {
            remaining_seconds: koma_core::remaining_seconds(running.remaining(now)),
            title: running.title.clone(),
            project: running.project.clone(),
            ends_at: running.deadline_wall().format("%H:%M").to_string(),
        })
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Settings {
    data_dir: Option<String>,
}

pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build());

    // The panel plugin manages the state that `to_panel` and
    // `get_webview_panel` read, so it must be registered before this app's own
    // setup runs.
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_nspanel::init());

    builder
        .setup(|app| {
            let handle = app.handle().clone();

            // No Dock icon: koma lives in the menu bar.
            #[cfg(target_os = "macos")]
            {
                let _ = handle.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }

            let data_dir = resolve_data_dir(&handle);
            let device = device_id(&data_dir).unwrap_or_else(|_| "unknown0".to_string());

            let mut session_state = SessionState::new(data_dir.clone(), device);
            let now = SystemNow;

            // A session left behind by a quit is either still counting or was
            // over while nothing watched. Either way, say so out loud.
            if let Some(finished) = session_state.resume_from_disk(&now) {
                notify_finished(&handle, &finished);
            }
            if session_state.running.is_some() {
                set_tray_countdown(&handle, Some(remaining_seconds(&session_state, &now)));
            }

            // Install a newer release in place and restart. A running session
            // skips the check for this launch, so the restart cannot cut it.
            #[cfg(not(debug_assertions))]
            if update::should_check(session_state.running.is_some()) {
                let update_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    match update::check_and_install(&update_handle).await {
                        Ok(true) => update_handle.restart(),
                        Ok(false) => {}
                        Err(e) => eprintln!("update: {e}"),
                    }
                });
            }

            let cache_path = data_dir.join("cache.db");
            let cache = open_cache(&cache_path).or_else(|_| open_memory_cache())?;

            let watch = watcher::FolderWatcher::start(&data_dir, {
                let app = handle.clone();
                move || {
                    let _ = app.emit("sessions-changed", ());
                }
            })
            .ok();

            app.manage(AppCtx {
                app: handle.clone(),
                sessions: Mutex::new(session_state),
                cache: Mutex::new(cache),
                watcher: Mutex::new(watch),
            });

            tray::build(&handle)?;
            panel::init(&handle)?;

            // Clicking anywhere else closes the popover, the way every menu bar
            // item behaves.
            if let Some(window) = handle.get_webview_window("popover") {
                let app = handle.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::Focused(false) = event
                        && !shown_within(Duration::from_millis(400))
                    {
                        hide_popover(&app);
                    }
                });
            }
            spawn_ticker(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::start_session,
            commands::stop_session,
            commands::cancel_session,
            commands::running_session,
            commands::today_summary,
            commands::week_summary,
            commands::list_presets,
            commands::save_preset,
            commands::delete_preset,
            commands::start_preset,
            commands::data_folder,
            commands::hide_popover,
            commands::open_dashboard,
            commands::choose_data_folder,
        ])
        .run(tauri::generate_context!())
        .expect("koma failed to start");
}

fn remaining_seconds(state: &SessionState, now: &dyn Now) -> u32 {
    state
        .running
        .as_ref()
        .map(|r| koma_core::remaining_seconds(r.remaining(now)))
        .unwrap_or(0)
}

/// The one-second loop. It owns the countdown: the tray title, the finish, the
/// notification, and the event both windows listen for.
fn spawn_ticker(app: AppHandle) {
    std::thread::spawn(move || {
        let now = SystemNow;
        loop {
            std::thread::sleep(Duration::from_millis(1000));

            let Some(ctx) = app.try_state::<AppCtx>() else {
                continue;
            };

            let tick = {
                let Ok(mut state) = ctx.sessions.lock() else {
                    continue;
                };
                ticker::tick(&mut state, &now)
            };

            match tick {
                Tick::Idle => {}
                Tick::Counting { remaining_seconds } => {
                    set_tray_countdown(&app, Some(remaining_seconds))
                }
                Tick::Finished { session } => {
                    set_tray_countdown(&app, None);
                    let _ = app.emit("session-finished", &session);
                    notify_finished(&app, &session);
                }
            }
        }
    });
}

pub fn set_tray_countdown(app: &AppHandle, remaining_seconds: Option<u32>) {
    tray::set_title(
        app,
        remaining_seconds.map(|s| Duration::from_secs(u64::from(s))),
    );
}

/// Show the popover under the menu bar item. On macOS this is a panel, so it does
/// not take focus from whatever you were in.
/// When the popover was last put on screen. A tray click that opens the popover
/// also delivers a focus-loss event from the state before it opened, so a
/// focus-loss this soon after showing is not the user clicking away.
fn last_shown() -> &'static Mutex<Option<std::time::Instant>> {
    static LAST_SHOWN: std::sync::OnceLock<Mutex<Option<std::time::Instant>>> =
        std::sync::OnceLock::new();
    LAST_SHOWN.get_or_init(|| Mutex::new(None))
}

fn note_shown() {
    if let Ok(mut stamp) = last_shown().lock() {
        *stamp = Some(std::time::Instant::now());
    }
}

fn shown_within(settle: Duration) -> bool {
    last_shown()
        .lock()
        .ok()
        .and_then(|stamp| *stamp)
        .is_some_and(|at| at.elapsed() < settle)
}

pub fn show_popover(app: &AppHandle) {
    note_shown();
    panel::show(app);
}

/// The tray click: open the popover, or put it away when it is already open.
pub fn toggle_popover(app: &AppHandle) {
    if panel::is_visible(app) {
        panel::hide(app);
        return;
    }
    show_popover(app);
}

pub fn hide_popover(app: &AppHandle) {
    panel::hide(app);
}

pub fn show_dashboard(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("dashboard") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn notify_finished(app: &AppHandle, session: &Session) {
    use tauri_plugin_notification::NotificationExt;
    let minutes = (session.seconds + 30) / 60;
    let project = if session.project.is_empty() {
        "untitled".to_string()
    } else {
        session.project.clone()
    };
    let _ = app
        .notification()
        .builder()
        .title(session.title.clone())
        .body(format!("{minutes}m · {project}"))
        .show();
}

/// Where the session files live. The user can point this at a Syncthing folder;
/// until they do, it is the application support folder for this Mac.
fn resolve_data_dir(app: &AppHandle) -> PathBuf {
    if let Some(dir) = std::env::var_os("KOMA_DATA_DIR") {
        return PathBuf::from(dir);
    }
    if let Ok(settings) = load_settings(app)
        && let Some(dir) = settings.data_dir
    {
        return PathBuf::from(dir);
    }
    default_data_dir(app)
}

fn default_data_dir(app: &AppHandle) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        app.path()
            .home_dir()
            .map(|home| {
                home.join("Library")
                    .join("Application Support")
                    .join("koma")
            })
            .unwrap_or_else(|_| PathBuf::from("."))
    }
    #[cfg(not(target_os = "macos"))]
    {
        app.path()
            .home_dir()
            .map(|home| home.join(".local").join("share").join("koma"))
            .unwrap_or_else(|_| PathBuf::from("."))
    }
}

fn settings_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("settings.json"))
        .unwrap_or_else(|_| PathBuf::from("settings.json"))
}

fn load_settings(app: &AppHandle) -> std::io::Result<Settings> {
    let text = std::fs::read_to_string(settings_path(app))?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

fn save_settings(app: &AppHandle, settings: &Settings) -> std::io::Result<()> {
    let path = settings_path(app);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(settings).unwrap_or_default();
    std::fs::write(path, text)
}

/// Point koma at another folder, which is how it gets onto a Syncthing share.
pub fn switch_data_dir(app: &AppHandle, dir: &Path) -> Result<(), String> {
    let mut settings = load_settings(app).unwrap_or_default();
    settings.data_dir = Some(dir.to_string_lossy().to_string());
    save_settings(app, &settings).map_err(|e| e.to_string())?;

    let Some(ctx) = app.try_state::<AppCtx>() else {
        return Ok(());
    };
    let device = device_id(dir).map_err(|e| e.to_string())?;

    // Lock the cache first, then the sessions: the same order every reader uses,
    // so a reader and this cannot wedge each other.
    let mut cache = ctx.cache.lock().map_err(|e| e.to_string())?;
    let mut sessions = ctx.sessions.lock().map_err(|e| e.to_string())?;

    let running = sessions.running.clone();
    *sessions = SessionState::new(dir.to_path_buf(), device);
    sessions.running = running;
    *cache = open_cache(&dir.join("cache.db")).map_err(|e| e.to_string())?;
    drop(cache);
    drop(sessions);

    // The old watcher points at the old folder. Drop it and watch the new one,
    // so a Syncthing folder picked here is live at once.
    if let Ok(mut slot) = ctx.watcher.lock() {
        *slot = None;
        let app = app.clone();
        *slot = watcher::FolderWatcher::start(dir, move || {
            let _ = app.emit("sessions-changed", ());
        })
        .ok();
    }

    Ok(())
}

/// Open the picker and remember the answer, from the tray menu.
pub fn ask_for_data_folder(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || {
        use tauri_plugin_dialog::DialogExt;
        if let Some(path) = handle.dialog().file().blocking_pick_folder()
            && let Ok(path) = path.into_path()
        {
            let _ = switch_data_dir(&handle, &path);
        }
    });
}
