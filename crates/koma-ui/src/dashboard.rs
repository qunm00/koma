// The dashboard: today's projects and sessions, and the week grid.

use crate::bridge::invoke;
use crate::format;
use crate::popover::{RunningView, TodaySummary};
use chrono::{Datelike, Local, NaiveDate};
use koma_core::{Session, WeekGrid};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Today,
    Week,
}

#[component]
pub fn Dashboard() -> impl IntoView {
    let (tab, set_tab) = signal(Tab::Today);
    let (today, set_today) = signal(TodaySummary::default());
    let (week, set_week) = signal(WeekGrid {
        week_start: fallback_monday(),
        rows: Vec::new(),
    });

    let load_today = move || {
        spawn_local(async move {
            if let Ok(summary) = invoke::<TodaySummary>("today_summary", json!({})).await {
                set_today.set(summary);
            }
        });
    };

    let load_week = move |start: NaiveDate| {
        spawn_local(async move {
            if let Ok(grid) = invoke::<WeekGrid>(
                "week_summary",
                json!({ "weekStart": start.format("%Y-%m-%d").to_string() }),
            )
            .await
            {
                set_week.set(grid);
            }
        });
    };

    Effect::new(move |_| {
        load_today();
        load_week(fallback_monday());

        // Another Mac's sessions arrive through Syncthing, and this window may
        // be open for hours, so it asks again every few seconds.
        spawn_local(async move {
            loop {
                gloo_timers::future::TimeoutFuture::new(5000).await;
                load_today();
            }
        });
    });

    let shift_week = move |days: i64| {
        let current = week.get().week_start;
        load_week(current + chrono::Duration::days(days));
    };

    let total = move || format::duration_label(today.get().total_seconds);
    let busiest = move || {
        today
            .get()
            .projects
            .iter()
            .map(|p| p.seconds)
            .max()
            .unwrap_or(0)
    };

    let project_rows = move || {
        let busiest = busiest();
        today
            .get()
            .projects
            .iter()
            .map(|total| {
                let width = format::bar_percent(total.seconds, busiest);
                view! {
                    <div class="project-row">
                        <span class="project-name">{total.project.clone()}</span>
                        <span class="bar"><span class="fill" style=format!("width:{width}%")></span></span>
                        <span class="project-time">{format::duration_label(total.seconds)}</span>
                    </div>
                }
            })
            .collect_view()
    };

    let session_rows = move || {
        let mut sessions = today.get().sessions;
        sessions.reverse();
        sessions
            .into_iter()
            .map(|session| view! { <SessionRow session=session /> })
            .collect_view()
    };

    let week_head = move || {
        let headers = format::day_headers(week.get().week_start);
        headers
            .into_iter()
            .map(|(name, day)| {
                view! { <th><span class="day-name">{name}</span><span class="day-number">{day}</span></th> }
            })
            .collect_view()
    };

    let week_rows = move || {
        week.get()
            .rows
            .into_iter()
            .map(|row| {
                let cells = row
                    .minutes
                    .iter()
                    .map(|minutes| {
                        if *minutes == 0 {
                            view! { <td class="empty"></td> }.into_any()
                        } else {
                            view! { <td>{format::duration_label(*minutes * 60)}</td> }.into_any()
                        }
                    })
                    .collect_view();
                view! {
                    <tr>
                        <th class="project-name">{row.project}</th>
                        {cells}
                        <td class="week-total">{format::duration_label(row.total_minutes * 60)}</td>
                    </tr>
                }
            })
            .collect_view()
    };

    view! {
        <main class="dashboard">
            <header class="dashboard-header">
                <div class="tabs">
                    <button class="tab" class:selected=move || tab.get() == Tab::Today on:click=move |_| set_tab.set(Tab::Today)>"Today"</button>
                    <button class="tab" class:selected=move || tab.get() == Tab::Week on:click=move |_| set_tab.set(Tab::Week)>"Week"</button>
                </div>
                <span class="dashboard-total">{total}" today"</span>
            </header>

            {move || match tab.get() {
                Tab::Today => view! {
                    <section class="today">
                        {move || today.get().running.map(|RunningView { remaining_seconds, title, project, .. }| view! {
                            <div class="now-running">
                                <span class="dot"></span>
                                {format::mmss(remaining_seconds)}
                                " "
                                {title}
                                <span class="muted">{project}</span>
                            </div>
                        })}
                        <div class="projects">{project_rows}</div>
                        <div class="sessions">
                            {move || if today.get().sessions.is_empty() {
                                view! { <p class="empty-note">"Nothing yet today."</p> }.into_any()
                            } else {
                                view! { <>{session_rows}</> }.into_any()
                            }}
                        </div>
                    </section>
                }.into_any(),
                Tab::Week => view! {
                    <section class="week">
                        <div class="week-nav">
                            <button class="link" on:click=move |_| shift_week(-7)>"‹"</button>
                            <span class="week-label">{move || format::week_label(week.get().week_start)}</span>
                            <button class="link" on:click=move |_| shift_week(7)>"›"</button>
                        </div>
                        <table class="week-table">
                            <thead>
                                <tr>
                                    <th></th>
                                    {week_head}
                                    <th class="week-total">"Total"</th>
                                </tr>
                            </thead>
                            <tbody>{week_rows}</tbody>
                        </table>
                        {move || if week.get().rows.is_empty() {
                            view! { <p class="empty-note">"Nothing this week."</p> }.into_any()
                        } else {
                            view! { <span></span> }.into_any()
                        }}
                    </section>
                }.into_any(),
            }}
        </main>
    }
}

#[component]
fn SessionRow(session: Session) -> impl IntoView {
    let range = format::clock_range(&session);
    let length = format::session_duration_label(&session);
    let project = if session.project.is_empty() {
        "untitled".to_string()
    } else {
        session.project.clone()
    };
    let title = session.title.clone();

    view! {
        <div class="session-row">
            <span class="session-range">{range}</span>
            <span class="session-title">{title}</span>
            <span class="session-project">{project}</span>
            <span class="session-length">{length}</span>
        </div>
    }
}

/// The Monday of the week that holds today, from the machine's own zone.
fn fallback_monday() -> NaiveDate {
    let today = Local::now().date_naive();
    today - chrono::Duration::days(i64::from(today.weekday().num_days_from_monday()))
}
