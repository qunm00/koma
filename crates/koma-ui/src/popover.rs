// The popover: start a session in one field, or watch the one that is running.

use crate::bridge::invoke;
use crate::format;
use koma_core::{Preset, Session};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RunningView {
    pub remaining_seconds: u32,
    pub title: String,
    pub project: String,
    pub ends_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct TodaySummary {
    pub day: String,
    pub total_seconds: u32,
    pub projects: Vec<koma_core::ProjectTotal>,
    pub sessions: Vec<Session>,
    pub running: Option<RunningView>,
}

#[component]
pub fn Popover() -> impl IntoView {
    let (title, set_title) = signal(String::new());
    let (project, set_project) = signal(String::new());
    let (minutes, set_minutes) = signal(25u32);
    let (save_as_preset, set_save_as_preset) = signal(false);
    let (running, set_running) = signal(Option::<RunningView>::None);
    let (presets, set_presets) = signal(Vec::<Preset>::new());
    let (today, set_today) = signal(TodaySummary::default());

    let reload = move || {
        spawn_local(async move {
            if let Ok(found) = invoke::<Option<RunningView>>("running_session", json!({})).await {
                set_running.set(found);
            }
            if let Ok(list) = invoke::<Vec<Preset>>("list_presets", json!({})).await {
                set_presets.set(list);
            }
            if let Ok(summary) = invoke::<TodaySummary>("today_summary", json!({})).await {
                set_today.set(summary);
            }
        });
    };

    // One poll a second while this window is open: the countdown, and nothing
    // else, needs to move that often.
    Effect::new(move |_| {
        reload();
        spawn_local(async move {
            loop {
                gloo_timers::future::TimeoutFuture::new(1000).await;
                if let Ok(found) = invoke::<Option<RunningView>>("running_session", json!({})).await
                {
                    set_running.set(found);
                }
            }
        });
    });

    let start_now = move || {
        let title = title.get();
        let project = project.get();
        let seconds = minutes.get() * 60;
        let remember = save_as_preset.get();
        spawn_local(async move {
            let started = invoke::<()>(
                "start_session",
                json!({ "title": title, "project": project, "targetSeconds": seconds }),
            )
            .await;
            if started.is_ok() {
                if remember {
                    let _ = invoke::<Vec<Preset>>(
                        "save_preset",
                        json!({ "title": title, "project": project, "minutes": seconds / 60 }),
                    )
                    .await;
                }
                let _ = invoke::<()>("hide_popover", json!({})).await;
            }
        });
    };

    let start_preset = move |id: String| {
        spawn_local(async move {
            let _ = invoke::<()>("start_preset", json!({ "id": id })).await;
            let _ = invoke::<()>("hide_popover", json!({})).await;
        });
    };

    let stop = move || {
        spawn_local(async move {
            let _ = invoke::<Option<Session>>("stop_session", json!({})).await;
            let _ = invoke::<()>("hide_popover", json!({})).await;
        });
    };

    let cancel = move || {
        spawn_local(async move {
            let _ = invoke::<()>("cancel_session", json!({})).await;
            set_running.set(None);
            let _ = invoke::<()>("hide_popover", json!({})).await;
        });
    };

    let delete_preset = move |id: String| {
        spawn_local(async move {
            if let Ok(list) = invoke::<Vec<Preset>>("delete_preset", json!({ "id": id })).await {
                set_presets.set(list);
            }
        });
    };

    let open_dashboard = move |_| {
        spawn_local(async move {
            let _ = invoke::<()>("open_dashboard", json!({})).await;
            let _ = invoke::<()>("hide_popover", json!({})).await;
        });
    };

    let today_total = move || format::duration_label(today.get().total_seconds);
    let today_count = move || today.get().sessions.len();
    let recent_projects = move || {
        let projects = format::recent_projects(&today.get().sessions, 6);
        projects
            .iter()
            .map(|p| view! { <option value=p.clone()></option> })
            .collect_view()
    };

    view! {
        <main class="popover">
            {move || match running.get() {
                Some(run) => view! {
                    <section class="running">
                        <div class="countdown">{format::mmss(run.remaining_seconds)}</div>
                        <div class="running-title">{run.title}</div>
                        <div class="running-meta">
                            {if run.project.is_empty() { "untitled".to_string() } else { run.project.clone() }}
                            " · "
                            {format!("ends {}", run.ends_at)}
                        </div>
                        <div class="row">
                            <button class="primary" on:click=move |_| stop()>"Stop"</button>
                            <button class="ghost" on:click=move |_| cancel()>"Cancel"</button>
                        </div>
                    </section>
                }.into_any(),
                None => view! {
                    <section class="start">
                        <input
                            class="title-input"
                            type="text"
                            placeholder="What are you focusing on?"
                            prop:value=move || title.get()
                            on:input=move |ev| set_title.set(event_target_value(&ev))
                        />
                        <div class="row">
                            <input
                                class="project-input"
                                type="text"
                                list="projects"
                                placeholder="project"
                                prop:value=move || project.get()
                                on:input=move |ev| set_project.set(event_target_value(&ev))
                            />
                            <datalist id="projects">{recent_projects}</datalist>
                            <div class="chips">
                                {format::duration_chips().into_iter().map(|chip| view! {
                                    <button
                                        class="chip"
                                        class:selected=move || minutes.get() == chip
                                        on:click=move |_| set_minutes.set(chip)
                                    >{format!("{chip}m")}</button>
                                }).collect_view()}
                            </div>
                            <input
                                class="minutes-input"
                                type="number"
                                min="1"
                                max="1440"
                                prop:value=move || minutes.get().to_string()
                                on:input=move |ev| {
                                    if let Ok(value) = event_target_value(&ev).parse::<u32>() {
                                        set_minutes.set(value.clamp(1, 1440));
                                    }
                                }
                            />
                        </div>
                        <div class="row between">
                            <label class="remember">
                                <input
                                    type="checkbox"
                                    prop:checked=move || save_as_preset.get()
                                    on:change=move |ev| set_save_as_preset.set(event_target_checked(&ev))
                                />
                                "save as preset"
                            </label>
                            <button
                                class="primary"
                                disabled=move || !format::can_start(&title.get(), running.get().is_some())
                                on:click=move |_| start_now()
                            >"Start"</button>
                        </div>

                        <div class="presets">
                            <div class="section-label">"Presets"</div>
                            {move || presets.get().into_iter().map(|preset| {
                                let id = preset.id.clone();
                                let remove_id = preset.id.clone();
                                view! {
                                    <div class="preset-row">
                                        <button class="preset" on:click=move |_| start_preset(id.clone())>
                                            {format::preset_label(&preset)}
                                        </button>
                                        <button class="remove" on:click=move |_| delete_preset(remove_id.clone())>"×"</button>
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                    </section>
                }.into_any(),
            }}

            <footer class="footer">
                <span class="today-total">
                    {move || format!("{} today", today_total())}
                    " · "
                    {move || format!("{} session{}", today_count(), if today_count() == 1 { "" } else { "s" })}
                </span>
                <button class="link" on:click=open_dashboard>"Dashboard"</button>
            </footer>
        </main>
    }
}
