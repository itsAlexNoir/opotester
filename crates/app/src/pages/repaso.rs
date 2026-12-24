//! Learning loop: what is due, spaced-review boxes, quick starts, reported problems, history.

use dioxus::prelude::*;
use opotester_core::{Subset, TestConfig, Weighting};
use opotester_store::review::{self, Issue, ReviewCounts};
use opotester_store::sessions::{self, SessionSummary};

use crate::app::{Profiles, Route, use_store};
use crate::clock::{date_time, now_ms};
use crate::fmt::num;
use crate::session_start::start_test;

#[component]
pub fn Repaso() -> Element {
    let store = use_store();
    let profiles = use_context::<Profiles>();
    let nav = use_navigator();
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let mut data = use_resource({
        let store = store.clone();
        move || {
            let store = store.clone();
            async move {
                store
                    .call(|c| {
                        let now = now_ms();
                        Ok((review::review_counts(c, now)?, review::list_issues(c)?, sessions::list_sessions(c, 12)?))
                    })
                    .await
            }
        }
    });

    let start = use_callback({
        let store = store.clone();
        move |cfg: TestConfig| {
            let (store, profile) = (store.clone(), profiles.current());
            let Some(profile) = profile else { return };
            busy.set(true);
            error.set(None);
            spawn(async move {
                match start_test(&store, &profile, cfg).await {
                    Ok(id) => {
                        nav.push(Route::Test { id });
                    }
                    Err(e) => {
                        error.set(Some(e));
                        busy.set(false);
                    }
                }
            });
        }
    });

    let resolve = {
        let store = store.clone();
        move |(id, resolved): (i64, bool)| {
            let store = store.clone();
            spawn(async move {
                if let Err(e) = store.call(move |c| review::set_issue_resolved(c, id, resolved)).await {
                    error.set(Some(e.to_string()));
                }
                data.restart();
            });
        }
    };

    let body = match &*data.read_unchecked() {
        None => rsx! { p { class: "muted", "Cargando…" } },
        Some(Err(e)) => rsx! { div { class: "banner error", role: "alert", "{e}" } },
        Some(Ok((counts, issues, history))) => {
            let ReviewCounts { seen, due, failed, flagged, boxes, open_issues } = *counts;
            let max_box = boxes.iter().copied().max().unwrap_or(0).max(1);
            rsx! {
                section { class: "panel",
                    h2 { "Qué toca hoy" }
                    div { class: "stat-row",
                        Stat { value: due, label: "pendientes de repaso" }
                        Stat { value: failed, label: "falladas" }
                        Stat { value: flagged, label: "dudosas" }
                        Stat { value: seen, label: "preguntas vistas" }
                    }
                    div { class: "row",
                        button { class: "btn primary", r#type: "button", disabled: busy() || due == 0,
                            onclick: move |_| start.call(TestConfig { subset: Subset::Due, weighting: Weighting::Uniform, review_first: false, ..TestConfig::practice("Pendientes de repaso", 40) }),
                            "Repasar pendientes ({due.min(40)})"
                        }
                        button { class: "btn", r#type: "button", disabled: busy(),
                            onclick: move |_| start.call(TestConfig::weekly_review()),
                            "Repaso semanal"
                        }
                        button { class: "btn", r#type: "button", disabled: busy() || failed == 0,
                            onclick: move |_| start.call(TestConfig { subset: Subset::Failed, weighting: Weighting::Uniform, review_first: false, ..TestConfig::practice("Solo falladas", 40) }),
                            "Solo falladas"
                        }
                        button { class: "btn", r#type: "button", disabled: busy() || flagged == 0,
                            onclick: move |_| start.call(TestConfig { subset: Subset::Flagged, weighting: Weighting::Uniform, review_first: false, ..TestConfig::practice("Dudosas", 40) }),
                            "Dudosas"
                        }
                    }
                    if seen == 0 { p { class: "note", "Todavía no has respondido nada: el calendario de repaso se llena según contestas." } }
                }

                section { class: "panel",
                    h2 { "Cajas de repaso" }
                    p { class: "muted", "Un acierto sube la pregunta una caja y la aleja (1, 3, 7, 14 y 30 días). Un fallo la devuelve a la caja 1 para mañana." }
                    div { class: "boxes",
                        for (i, count) in boxes.iter().enumerate() {
                            div { key: "{i}", class: "box",
                                div { class: "box-bar", style: "height: {(*count as f64 / max_box as f64 * 100.0).max(2.0)}%" }
                                strong { "{count}" }
                                span { class: "muted", "Caja {i + 1}" }
                            }
                        }
                    }
                }

                section { class: "panel",
                    h2 { "Problemas anotados" if open_issues > 0 { span { class: "badge warn", if open_issues == 1 { "1 abierto" } else { "{open_issues} abiertos" } } } }
                    if issues.is_empty() {
                        p { class: "muted", "Ninguno. Si una pregunta tiene mal la clave o el enunciado, usa «Reportar un problema» al corregir un test." }
                    } else {
                        ul { class: "issues",
                            for issue in issues.iter() {
                                IssueRow { key: "{issue.id}", issue: issue.clone(), on_toggle: resolve.clone() }
                            }
                        }
                    }
                }

                section { class: "panel",
                    h2 { "Historial" }
                    if history.is_empty() {
                        p { class: "muted", "Aún no has hecho ningún test." }
                    } else {
                        table { class: "table",
                            thead { tr { th { "Fecha" } th { "Test" } th { "Preguntas" } th { "Nota" } th {} } }
                            tbody {
                                for h in history.iter() { HistoryRow { key: "{h.id}", item: h.clone() } }
                            }
                        }
                    }
                }
            }
        }
    };

    rsx! {
        header { class: "page-head",
            h1 { "Repaso" }
            p { class: "muted", "Lo que fallas vuelve cuando toca, sin que tengas que acordarte." }
        }
        if let Some(e) = error() { div { class: "banner error", role: "alert", "{e}" } }
        {body}
    }
}

#[component]
fn Stat(value: u32, label: String) -> Element {
    rsx! { div { class: "stat-box", strong { "{value}" } span { class: "muted", "{label}" } } }
}

#[component]
fn IssueRow(issue: Issue, on_toggle: EventHandler<(i64, bool)>) -> Element {
    let preview = crate::ui::render::plain_text(&issue.stem, 110);
    let (id, resolved) = (issue.id, issue.resolved);
    rsx! {
        li { class: if resolved { "issue-row done" } else { "issue-row" },
            div {
                p { class: "issue-note", "{issue.note}" }
                p { class: "muted", "{date_time(issue.created_at * 1000)} · {preview}…" }
            }
            button { class: "btn small", r#type: "button", onclick: move |_| on_toggle.call((id, !resolved)), if resolved { "Reabrir" } else { "Resuelto" } }
        }
    }
}

#[component]
fn HistoryRow(item: SessionSummary) -> Element {
    let id = item.id;
    let kind = if item.mode == opotester_core::Mode::Exam { "examen" } else { "práctica" };
    rsx! {
        tr {
            td { "{date_time(item.started_at)}" }
            td { "{item.label} " span { class: "muted", "· {kind}" } }
            td { "{item.answered}/{item.questions}" }
            td {
                match (item.score, item.max, item.passed) {
                    (Some(s), Some(m), Some(p)) => rsx! { span { class: if p { "good-text" } else { "bad-text" }, "{num(s, 2)} / {num(m, 2)}" } },
                    _ => rsx! { span { class: "muted", "sin terminar" } },
                }
            }
            td { class: "right",
                if item.finished_at.is_some() { Link { class: "btn small", to: Route::Resultado { id }, "Ver" } }
                else { Link { class: "btn small primary", to: Route::Test { id }, "Continuar" } }
            }
        }
    }
}
