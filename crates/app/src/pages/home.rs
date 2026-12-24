use std::collections::HashMap;

use dioxus::prelude::*;
use opotester_core::{ExamProfile, Scope, Syllabus};
use opotester_core::TestConfig;
use opotester_store::{queries, questions, review, sessions};

use crate::app::Route;
use crate::clock::now_ms;
use crate::session_start::start_test;

use crate::app::{Profiles, use_store};
use crate::fmt::num;

#[component]
pub fn Home() -> Element {
    let profiles = use_context::<Profiles>();
    let store = use_store();

    let syllabus = use_resource({
        let store = store.clone();
        move || {
            let store = store.clone();
            let id = profiles.current().map(|p| p.syllabus);
            async move {
                match id {
                    Some(id) => store.call(move |c| queries::get_syllabus(c, &id)).await,
                    None => Ok(None),
                }
            }
        }
    });
    let question_count = use_resource({
        let store = store.clone();
        move || {
            let store = store.clone();
            async move { store.call(|c| questions::question_count(c)).await }
        }
    });
    let counts = use_resource({
        let store = store.clone();
        move || {
            let store = store.clone();
            let id = profiles.current().map(|p| p.syllabus);
            async move {
                match id {
                    Some(id) => store.call(move |c| questions::topic_question_counts(c, &id)).await,
                    None => Ok(HashMap::new()),
                }
            }
        }
    });

    let Some(profile) = profiles.current() else {
        return rsx! { p { class: "muted", "Cargando…" } };
    };

    rsx! {
        header { class: "page-head",
            h1 { "{profile.name}" }
            if let Some(source) = &profile.source { p { class: "muted", "Convocatoria {source}" } }
        }

        StartPanel { profile: profile.clone() }

        ProfileCard { profile: profile.clone() }

        section { class: "panel",
            h2 { "Banco de preguntas" }
            match &*question_count.read_unchecked() {
                Some(Ok(0)) => rsx! {
                    p { class: "muted", "Todavía no hay preguntas. " Link { class: "inline-link", to: crate::app::Route::Importar {}, "Importa tu banco" } "." }
                },
                Some(Ok(n)) => rsx! { p { "{n} preguntas en el banco. " Link { class: "inline-link", to: crate::app::Route::Importar {}, "Importar más" } } },
                Some(Err(e)) => rsx! { p { class: "banner error", "{e}" } },
                None => rsx! { p { class: "muted", "Cargando…" } },
            }
        }

        section { class: "panel",
            h2 { "Temario" }
            match &*syllabus.read_unchecked() {
                Some(Ok(Some(s))) => rsx! { SyllabusTree { syllabus: s.clone(), counts: counts.read_unchecked().as_ref().and_then(|r| r.as_ref().ok()).cloned().unwrap_or_default() } },
                Some(Ok(None)) => rsx! { p { class: "muted", "Este perfil no tiene temario cargado." } },
                Some(Err(e)) => rsx! { p { class: "banner error", "{e}" } },
                None => rsx! { p { class: "muted", "Cargando…" } },
            }
        }
    }
}

#[component]
fn ProfileCard(profile: ExamProfile) -> Element {
    let p = &profile;
    let penalty = format!("−{} de un acierto por error", p.scoring.penalty_per_wrong);
    let time = match p.time_limit_min {
        Some(m) => format!("{m} min"),
        None => "sin límite fijado".to_string(),
    };
    let flag = |field: &str| p.needs_verification(field);
    rsx! {
        section { class: "panel",
            h2 { "Reglas del examen" }
            dl { class: "facts",
                Fact { label: "Preguntas", value: format!("{} + {} de reserva", p.total_questions(), p.total_reserve()), verify: false }
                Fact { label: "Alternativas", value: p.options_per_question.to_string(), verify: false }
                Fact { label: "Penalización", value: penalty, verify: flag("penalty_per_wrong") }
                Fact { label: "Puntuación", value: format!("0–{}", num(p.scoring.max_score, 2)), verify: flag("max_score") }
                Fact { label: "Mínimo para aprobar", value: num(p.scoring.pass_min, 2), verify: flag("pass_min") }
                Fact { label: "Tiempo", value: time, verify: flag("time_limit_min") }
            }
            if p.sections.len() > 1 || p.sections.iter().any(|s| s.min_score.is_some()) {
                table { class: "table",
                    thead { tr { th { "Sección" } th { "Preguntas" } th { "Temas" } th { "Mínimo propio" } } }
                    tbody {
                        for s in p.sections.iter() {
                            tr { key: "{s.id}",
                                td { "{s.name}" }
                                td { "{s.questions}" }
                                td { match s.topics { Some(r) => format!("{}–{}", r.from, r.to), None => "todos".to_string() } }
                                td {
                                    match s.min_score {
                                        Some(m) => rsx! { "{num(m, 2)} puntos" if flag("min_score") { Unverified {} } },
                                        None => rsx! { "—" },
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(notes) = &p.notes { p { class: "note", "{notes}" } }
        }
    }
}

#[component]
fn Fact(label: String, value: String, verify: bool) -> Element {
    rsx! {
        div { class: "fact",
            dt { "{label}" }
            dd { "{value}" if verify { Unverified {} } }
        }
    }
}

#[component]
pub fn Unverified() -> Element {
    rsx! { span { class: "badge warn", title: "Dato supuesto: no consta en un documento oficial revisado", "por confirmar" } }
}

#[component]
fn SyllabusTree(syllabus: Syllabus, counts: HashMap<u32, u32>) -> Element {
    let topics = syllabus.topic_count();
    let empty = syllabus.topics().filter(|t| counts.get(&t.number).copied().unwrap_or(0) == 0).count();
    rsx! {
        p { class: "muted", "{syllabus.blocks.len()} bloques · {topics} temas · {empty} sin preguntas" }
        div { class: "tree",
            for b in syllabus.blocks.iter() {
                details { key: "{b.number}",
                    summary {
                        span { class: "tree-title", "{b.number}. {b.title}" }
                        if b.scope == Some(Scope::General) { span { class: "badge", "general" } }
                        span { class: "tree-count", "{b.topics.iter().map(|t| counts.get(&t.number).copied().unwrap_or(0)).sum::<u32>()} preguntas" }
                    }
                    ol { class: "topics",
                        for t in b.topics.iter() {
                            {
                                let n = counts.get(&t.number).copied().unwrap_or(0);
                                rsx! {
                                    li { key: "{t.number}", value: "{t.number}",
                                        "{t.title}"
                                        if n == 0 { span { class: "topic-n none", "sin preguntas" } } else { span { class: "topic-n", "{n}" } }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Resume an unfinished test, or start the two most common ones in one click.
#[component]
fn StartPanel(profile: ExamProfile) -> Element {
    let store = use_store();
    let nav = use_navigator();
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut confirm_discard = use_signal(|| false);

    let mut status = use_resource({
        let store = store.clone();
        move || {
            let store = store.clone();
            async move { store.call(|c| Ok((sessions::unfinished_session(c)?, review::review_counts(c, now_ms())?, questions::question_count(c)?))).await }
        }
    });

    let start = use_callback({
        let (store, profile) = (store.clone(), profile.clone());
        move |cfg: TestConfig| {
            let (store, profile) = (store.clone(), profile.clone());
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

    let discard = use_callback({
        let store = store.clone();
        move |id: i64| {
            let store = store.clone();
            spawn(async move {
                let _ = store.call(move |c| sessions::delete_session(c, id)).await;
                confirm_discard.set(false);
                status.restart();
            });
        }
    });

    let official = TestConfig::official(&profile);
    let body = match &*status.read_unchecked() {
        Some(Ok((open, counts, total))) => {
            let (due, total) = (counts.due, *total);
            rsx! {
                if let Some(s) = open {
                    {
                        let id = s.id;
                        rsx! {
                            div { class: "resume",
                                div {
                                    strong { "Tienes un test sin terminar" }
                                    p { class: "muted", "{s.label} · {s.answered} de {s.questions} respondidas · {crate::clock::date_time(s.started_at)}" }
                                }
                                div { class: "row",
                                    Link { class: "btn primary", to: Route::Test { id }, "Continuar" }
                                    if confirm_discard() {
                                        button { class: "btn danger", r#type: "button", onclick: move |_| discard.call(id), "Sí, descartarlo" }
                                        button { class: "btn", r#type: "button", onclick: move |_| confirm_discard.set(false), "No" }
                                    } else {
                                        button { class: "btn", r#type: "button", onclick: move |_| confirm_discard.set(true), "Descartar" }
                                    }
                                }
                            }
                        }
                    }
                }
                if total == 0 {
                    p { class: "muted", "Para empezar necesitas preguntas: " Link { class: "inline-link", to: Route::Importar {}, "importa tu banco" } "." }
                } else {
                    div { class: "row",
                        button { class: "btn primary big", r#type: "button", disabled: busy(), onclick: { let c = official.clone(); move |_| start.call(c.clone()) }, "Simulacro oficial" }
                        button { class: "btn big", r#type: "button", disabled: busy(), onclick: move |_| start.call(TestConfig::weekly_review()), "Repaso semanal" }
                        Link { class: "btn big", to: Route::Nuevo {}, "Otro test…" }
                    }
                    if due > 0 {
                        p { class: "note", strong { "{due}" } " preguntas pendientes de repaso. " Link { class: "inline-link", to: Route::Repaso {}, "Ver repaso" } }
                    }
                }
            }
        }
        Some(Err(e)) => rsx! { div { class: "banner error", role: "alert", "{e}" } },
        None => rsx! { p { class: "muted", "Cargando…" } },
    };

    rsx! {
        section { class: "panel start-panel",
            h2 { "Empezar" }
            if let Some(e) = error() { div { class: "banner error", role: "alert", "{e}" } }
            {body}
        }
    }
}
