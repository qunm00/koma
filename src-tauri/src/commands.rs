// The IPC surface. Every command is thin: it locks the context, calls one
// koma-core function, and returns a value the views can serde straight into.

use crate::AppCtx;
use chrono::NaiveDate;
use koma_core::{
    Now, Preset, ProjectTotal, Session, SystemNow, WeekGrid, load_all, local_day, read_presets,
    refresh, remove_preset, totals_for_day, totals_for_week, upsert_preset, write_presets,
};
use serde::Serialize;
use tauri::State;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct TodaySummary {
    pub day: String,
    pub total_seconds: u32,
    pub projects: Vec<ProjectTotal>,
    pub sessions: Vec<Session>,
    pub running: Option<RunningView>,
}

#[derive(Debug, Serialize)]
pub struct RunningView {
    pub remaining_seconds: u32,
    pub title: String,
    pub project: String,
    /// Local wall time this session ends, as `HH:MM`.
    pub ends_at: String,
}

fn message(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Read the logs into the cache, then read the cache back. The logs win every
/// time, so a session another Mac recorded shows up without a restart.
fn sessions_now(ctx: &State<'_, AppCtx>) -> Result<Vec<Session>, String> {
    let mut cache = ctx.cache.lock().map_err(message)?;
    let sessions_dir = ctx.data_dir().join("sessions");
    refresh(&mut cache, &sessions_dir).map_err(message)?;
    load_all(&cache).map_err(message)
}

#[tauri::command]
pub fn start_session(
    ctx: State<'_, AppCtx>,
    title: String,
    project: String,
    target_seconds: u32,
) -> Result<(), String> {
    let now = SystemNow;
    {
        let mut sessions = ctx.sessions.lock().map_err(message)?;
        sessions
            .start(
                Uuid::now_v7().to_string(),
                &title,
                &project,
                target_seconds,
                &now,
            )
            .map_err(message)?;
    }
    crate::set_tray_countdown(&ctx.app, Some(target_seconds));
    Ok(())
}

#[tauri::command]
pub fn stop_session(ctx: State<'_, AppCtx>) -> Result<Option<Session>, String> {
    let now = SystemNow;
    let stopped = {
        let mut sessions = ctx.sessions.lock().map_err(message)?;
        sessions.stop(&now).map_err(message)?
    };
    crate::set_tray_countdown(&ctx.app, None);
    Ok(stopped)
}

#[tauri::command]
pub fn cancel_session(ctx: State<'_, AppCtx>) -> Result<(), String> {
    {
        let mut sessions = ctx.sessions.lock().map_err(message)?;
        sessions.cancel().map_err(message)?;
    }
    crate::set_tray_countdown(&ctx.app, None);
    Ok(())
}

#[tauri::command]
pub fn running_session(ctx: State<'_, AppCtx>) -> Result<Option<RunningView>, String> {
    Ok(ctx.running_view(&SystemNow))
}

#[tauri::command]
pub fn today_summary(ctx: State<'_, AppCtx>) -> Result<TodaySummary, String> {
    let now = SystemNow;
    let today: NaiveDate = now.wall().date_naive();
    let sessions = sessions_now(&ctx)?;
    let projects = totals_for_day(&sessions, today);
    let total_seconds = projects.iter().map(|p| p.seconds).sum();

    Ok(TodaySummary {
        day: today.to_string(),
        total_seconds,
        projects,
        sessions: sessions
            .into_iter()
            .filter(|s| local_day(s) == today)
            .collect(),
        running: ctx.running_view(&now),
    })
}

#[tauri::command]
pub fn week_summary(ctx: State<'_, AppCtx>, week_start: String) -> Result<WeekGrid, String> {
    let day = NaiveDate::parse_from_str(&week_start, "%Y-%m-%d").map_err(message)?;
    let sessions = sessions_now(&ctx)?;
    Ok(totals_for_week(&sessions, day))
}

#[tauri::command]
pub fn list_presets(ctx: State<'_, AppCtx>) -> Result<Vec<Preset>, String> {
    Ok(read_presets(&ctx.data_dir()))
}

#[tauri::command]
pub fn save_preset(
    ctx: State<'_, AppCtx>,
    title: String,
    project: String,
    minutes: u32,
) -> Result<Vec<Preset>, String> {
    let now = SystemNow;
    let preset = Preset {
        id: Uuid::now_v7().to_string(),
        title,
        project,
        minutes: minutes.clamp(1, 1440),
        updated_at: now.wall(),
    };
    let presets = upsert_preset(read_presets(&ctx.data_dir()), preset);
    write_presets(&ctx.data_dir(), &presets).map_err(message)?;
    Ok(presets)
}

#[tauri::command]
pub fn delete_preset(ctx: State<'_, AppCtx>, id: String) -> Result<Vec<Preset>, String> {
    let presets = remove_preset(read_presets(&ctx.data_dir()), &id);
    write_presets(&ctx.data_dir(), &presets).map_err(message)?;
    Ok(presets)
}

#[tauri::command]
pub fn data_folder(ctx: State<'_, AppCtx>) -> Result<String, String> {
    Ok(ctx.data_dir().to_string_lossy().to_string())
}

/// Start the session a preset describes. A preset row is one click, so this is
/// one call.
#[tauri::command]
pub fn start_preset(ctx: State<'_, AppCtx>, id: String) -> Result<(), String> {
    let presets = read_presets(&ctx.data_dir());
    let Some(preset) = presets.into_iter().find(|p| p.id == id) else {
        return Err("that preset is gone".to_string());
    };
    start_session(ctx, preset.title, preset.project, preset.minutes * 60)
}

#[tauri::command]
pub fn hide_popover(app: tauri::AppHandle) -> Result<(), String> {
    crate::hide_popover(&app);
    Ok(())
}

#[tauri::command]
pub fn open_dashboard(app: tauri::AppHandle) -> Result<(), String> {
    crate::show_dashboard(&app);
    Ok(())
}

#[tauri::command]
pub async fn choose_data_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let handle = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt;
        handle.dialog().file().blocking_pick_folder()
    })
    .await
    .map_err(message)?;

    let Some(path) = picked else {
        return Ok(None);
    };
    let path = path.into_path().map_err(message)?;
    crate::switch_data_dir(&app, &path).map_err(message)?;
    Ok(Some(path.to_string_lossy().to_string()))
}
