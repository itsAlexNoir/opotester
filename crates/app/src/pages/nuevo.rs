//! «Nuevo test»: pick a preset, adjust anything, see how many questions are available, start.

use std::collections::HashSet;

use dioxus::prelude::*;
use opotester_core::{Candidate, ExamProfile, Mode, Subset, Syllabus, TestConfig, Timer, Weighting, available};
use opotester_store::{exams, queries, review};

use crate::app::{Profiles, Route, use_store};
use crate::clock::now_ms;
use crate::session_start::start_test;

#[derive(Clone, Copy, PartialEq)]
enum Preset {
    Official,
    Weekly,
    Scope,
    Failed,
    Due,
    FromExams,
    Custom,
}

fn config_for(preset: Preset, profile: &ExamProfile) -> TestConfig {
    match preset {
        Preset::Official => TestConfig::official(profile),
        Preset::Weekly => TestConfig::weekly_review(),
        Preset::Scope => TestConfig { weighting: Weighting::Uniform, review_first: false, ..TestConfig::practice("Por bloque o tema", 30) },
        Preset::Failed => TestConfig { subset: Subset::Failed, weighting: Weighting::Uniform, review_first: false, ..TestConfig::practice("Solo falladas", 40) },
        Preset::Due => TestConfig { subset: Subset::Due, weighting: Weighting::Uniform, review_first: false, ..TestConfig::practice("Pendientes de repaso", 40) },
        Preset::FromExams => TestConfig::from_official_exams("Preguntas de exámenes oficiales", 30, vec![]),
        Preset::Custom => TestConfig { weighting: Weighting::Uniform, review_first: false, mode: Mode::Exam, timer: Timer::None, auto_submit: false, ..TestConfig::practice("Test personalizado", 20) },
    }
}

#[component]
pub fn Nuevo() -> Element {
    let profiles = use_context::<Profiles>();
    let Some(profile) = profiles.current() else { return rsx! { p { class: "muted", "Cargando…" } } };
    rsx! { Builder { key: "{profile.id}", profile } }
}

#[component]
fn Builder(profile: ExamProfile) -> Element {
    let store = use_store();
    let nav = use_navigator();
    let mut preset = use_signal(|| Preset::Official);
    let mut cfg = use_signal({
        let p = profile.clone();
        move || TestConfig::official(&p)
    });
    let mut error = use_signal(|| None::<String>);
    let mut starting = use_signal(|| false);

    let syllabus = use_resource({
        let (store, id) = (store.clone(), profile.syllabus.clone());
        move || {
            let (store, id) = (store.clone(), id.clone());
            async move { store.call(move |c| queries::get_syllabus(c, &id)).await }
        }
    });
    let candidates = use_resource({
        let (store, id) = (store.clone(), profile.syllabus.clone());
        move || {
            let (store, id) = (store.clone(), id.clone());
            async move { store.call(move |c| review::candidates(c, &id, now_ms())).await }
        }
    });

    let official = use_resource({
        let store = store.clone();
        move || {
            let store = store.clone();
            async move { store.call(|c| exams::list_exams(c)).await }
        }
    });
    let play = {
        let store = store.clone();
        use_callback(move |exam: String| {
            let store = store.clone();
            starting.set(true);
            error.set(None);
            spawn(async move {
                match store.call(move |c| exams::start_official(c, &exam, now_ms())).await {
                    Ok(id) => {
                        nav.push(Route::Test { id });
                    }
                    Err(e) => {
                        error.set(Some(e.to_string()));
                        starting.set(false);
                    }
                }
            });
        })
    };
    let all_exams: Vec<exams::ExamSummary> = match &*official.read_unchecked() {
        Some(Ok(v)) => v.clone(),
        _ => vec![],
    };
    let official_exams: Vec<exams::ExamSummary> = all_exams.iter().filter(|e| e.syllabus == profile.syllabus).cloned().collect();

    let pool: Vec<Candidate> = match &*candidates.read_unchecked() {
        Some(Ok(v)) => v.clone(),
        _ => vec![],
    };
    let loaded = matches!(&*candidates.read_unchecked(), Some(Ok(_)));
    let c = cfg.read().clone();
    let free = available(&c, &pool);
    let wanted = if c.official { profile.total_questions() as usize } else { c.count as usize };
    let will_use = free.min(wanted);
    let is_official = c.official;

    let begin = {
        let (store, profile) = (store.clone(), profile.clone());
        move |_| {
            let (store, profile, config) = (store.clone(), profile.clone(), cfg.read().clone());
            starting.set(true);
            error.set(None);
            spawn(async move {
                match start_test(&store, &profile, config).await {
                    Ok(id) => {
                        nav.push(Route::Test { id });
                    }
                    Err(e) => {
                        error.set(Some(e));
                        starting.set(false);
                    }
                }
            });
        }
    };

    let pick = use_callback({
        let profile = profile.clone();
        move |p: Preset| {
            let c = config_for(p, &profile);
            preset.set(p);
            cfg.set(c);
        }
    });

    rsx! {
        header { class: "page-head",
            h1 { "Nuevo test" }
            p { class: "muted", "Elige un tipo de test; después puedes ajustarlo. {pool.len()} preguntas en el banco." }
        }

        if loaded && pool.is_empty() {
            div { class: "banner info", role: "status",
                "El banco está vacío, así que todavía no se puede hacer un test. "
                Link { class: "inline-link", to: Route::Importar {}, "Importa tus preguntas" }
                " o "
                Link { class: "inline-link", to: Route::ImportarExamen {}, "un examen oficial en PDF" }
                "."
            }
        }

        if !official_exams.is_empty() {
            section { class: "panel",
                h2 { "Exámenes oficiales" }
                p { class: "muted", "Las preguntas reales, en su orden, con su plantilla, su tiempo y su puntuación. Las anuladas se sustituyen por reservas." }
                ul { class: "official-list",
                    for e in official_exams.iter() {
                        {
                            let id = e.id.clone();
                            let time = e.time_limit_min.map_or(String::new(), |m| format!(" · {m} min"));
                            rsx! {
                                li { key: "{e.id}",
                                    div {
                                        strong { "{e.name}" }
                                        span { class: "muted", " {e.main} preguntas + {e.reserve} de reserva{time}" if e.annulled > 0 { " · {e.annulled} anulada(s)" } }
                                    }
                                    button { class: "btn", r#type: "button", disabled: starting(), onclick: move |_| play.call(id.clone()), "Hacer este examen" }
                                }
                            }
                        }
                    }
                }
            }
        }

        section { class: "presets", role: "radiogroup", "aria-label": "Tipo de test",
            PresetCard { title: "Simulacro oficial", text: "Mismo número de preguntas, secciones y tiempo que el examen real.", on: preset() == Preset::Official, pick: move |_| pick.call(Preset::Official) }
            PresetCard { title: "Repaso semanal", text: "40 preguntas con explicación: primero fallos y pendientes, luego nuevas.", on: preset() == Preset::Weekly, pick: move |_| pick.call(Preset::Weekly) }
            PresetCard { title: "Por bloque o tema", text: "Practica solo lo que elijas del temario.", on: preset() == Preset::Scope, pick: move |_| pick.call(Preset::Scope) }
            PresetCard { title: "Solo falladas", text: "Las preguntas cuya última respuesta fue un error.", on: preset() == Preset::Failed, pick: move |_| pick.call(Preset::Failed) }
            PresetCard { title: "Pendientes de repaso", text: "Las que toca ver otra vez según tu calendario de repaso.", on: preset() == Preset::Due, pick: move |_| pick.call(Preset::Due) }
            if !all_exams.is_empty() {
                PresetCard { title: "Preguntas oficiales", text: "Solo preguntas reales de exámenes anteriores, mezcladas y filtradas a tu gusto.", on: preset() == Preset::FromExams, pick: move |_| pick.call(Preset::FromExams) }
            }
            PresetCard { title: "Personalizado", text: "Tú decides cada ajuste.", on: preset() == Preset::Custom, pick: move |_| pick.call(Preset::Custom) }
        }

        section { class: "panel",
            h2 { "Ajustes" }
            div { class: "form-grid",
                label { class: "field",
                    span { class: "field-label", "Modo" }
                    select {
                        value: if c.mode == Mode::Exam { "exam" } else { "practice" },
                        onchange: move |e| cfg.with_mut(|c| {
                            c.mode = Mode::parse(&e.value()).unwrap_or(Mode::Practice);
                            c.auto_submit = c.mode == Mode::Exam && !matches!(c.timer, Timer::None);
                        }),
                        option { value: "exam", selected: c.mode == Mode::Exam, "Examen: la nota al final" }
                        option { value: "practice", selected: c.mode == Mode::Practice, "Práctica: corrección tras cada respuesta" }
                    }
                }
                label { class: "field",
                    span { class: "field-label", "Preguntas" }
                    input {
                        class: "input", r#type: "number", min: "1", max: "500",
                        disabled: is_official,
                        value: if is_official { profile.total_questions().to_string() } else { c.count.to_string() },
                        oninput: move |e| if let Ok(n) = e.value().parse::<u32>() { cfg.with_mut(|c| c.count = n.clamp(1, 500)) },
                    }
                }
                label { class: "field",
                    span { class: "field-label", "Reloj" }
                    select {
                        value: match c.timer { Timer::None => "none", Timer::Countdown { .. } => "countdown", Timer::Stopwatch => "stopwatch" },
                        onchange: move |e| cfg.with_mut(|c| {
                            c.timer = match e.value().as_str() {
                                "countdown" => Timer::Countdown { minutes: profile_minutes(&c.timer, c.count) },
                                "stopwatch" => Timer::Stopwatch,
                                _ => Timer::None,
                            };
                            c.auto_submit = matches!(c.timer, Timer::Countdown { .. }) && c.mode == Mode::Exam;
                        }),
                        option { value: "none", selected: matches!(c.timer, Timer::None), "Sin reloj" }
                        option { value: "countdown", selected: matches!(c.timer, Timer::Countdown { .. }), "Cuenta atrás" }
                        option { value: "stopwatch", selected: matches!(c.timer, Timer::Stopwatch), "Cronómetro" }
                    }
                }
                if let Timer::Countdown { minutes } = c.timer {
                    label { class: "field",
                        span { class: "field-label", "Minutos" }
                        input {
                            class: "input", r#type: "number", min: "1", max: "600", value: "{minutes}",
                            oninput: move |e| if let Ok(m) = e.value().parse::<u32>() { cfg.with_mut(|c| c.timer = Timer::Countdown { minutes: m.clamp(1, 600) }) },
                        }
                    }
                }
                label { class: "field",
                    span { class: "field-label", "Qué preguntas" }
                    select {
                        disabled: is_official,
                        value: subset_key(c.subset),
                        onchange: move |e| cfg.with_mut(|c| c.subset = subset_from(&e.value())),
                        option { value: "any", selected: c.subset == Subset::Any, "Todas" }
                        option { value: "unseen", selected: c.subset == Subset::Unseen, "Nunca vistas" }
                        option { value: "failed", selected: c.subset == Subset::Failed, "Falladas" }
                        option { value: "flagged", selected: c.subset == Subset::Flagged, "Marcadas como dudosas" }
                        option { value: "due", selected: c.subset == Subset::Due, "Pendientes de repaso" }
                    }
                }
                label { class: "field",
                    span { class: "field-label", "Reparto" }
                    select {
                        disabled: is_official,
                        value: if c.weighting == Weighting::Weak { "weak" } else { "uniform" },
                        onchange: move |e| cfg.with_mut(|c| c.weighting = if e.value() == "weak" { Weighting::Weak } else { Weighting::Uniform }),
                        option { value: "uniform", selected: c.weighting == Weighting::Uniform, "Uniforme" }
                        option { value: "weak", selected: c.weighting == Weighting::Weak, "Más de lo que peor llevo" }
                    }
                }
            }
            div { class: "checks",
                label { class: "check", input { r#type: "checkbox", checked: c.review_first, disabled: is_official, onchange: move |e| cfg.with_mut(|c| c.review_first = e.checked()) } "Primero fallos y pendientes, luego nuevas" }
                label { class: "check", input { r#type: "checkbox", checked: c.shuffle_questions, onchange: move |e| cfg.with_mut(|c| c.shuffle_questions = e.checked()) } "Mezclar el orden de las preguntas" }
                label { class: "check", input { r#type: "checkbox", checked: c.shuffle_options, onchange: move |e| cfg.with_mut(|c| c.shuffle_options = e.checked()) } "Mezclar las alternativas" }
                if matches!(c.timer, Timer::Countdown { .. }) {
                    label { class: "check", input { r#type: "checkbox", checked: c.auto_submit, onchange: move |e| cfg.with_mut(|c| c.auto_submit = e.checked()) } "Entregar solo al acabarse el tiempo" }
                }
            }
        }

        if !all_exams.is_empty() {
            OriginPicker { exams: all_exams.clone(), pool: pool.clone(), selected: c.exams.clone(), on_change: move |e: Option<Vec<String>>| cfg.with_mut(|c| c.exams = e) }
        }

        if !is_official {
            match &*syllabus.read_unchecked() {
                Some(Ok(Some(s))) => rsx! {
                    ScopePicker { syllabus: s.clone(), selected: c.topics.clone(), on_change: move |t: Vec<u32>| cfg.with_mut(|c| c.topics = t) }
                },
                _ => rsx! {},
            }
        }

        section { class: "panel start",
            if !loaded {
                p { class: "muted", "Mirando el banco…" }
            } else if free == 0 {
                p { class: "bad-text", "Ninguna pregunta cumple estos criterios." }
            } else if free < wanted {
                p { class: "warn-text",
                    "Hay {free} preguntas disponibles de las {wanted} pedidas. "
                    if is_official { "Se hará un test de {will_use} y la nota se expresará sobre {profile.scoring.max_score} como si fuese el examen entero." } else { "Se usarán todas." }
                }
            } else {
                p { class: "muted", "{free} preguntas disponibles · se usarán {will_use}." }
            }
            if let Some(e) = error() { div { class: "banner error", role: "alert", "{e}" } }
            button { class: "btn primary big", r#type: "button", disabled: !loaded || free == 0 || starting(), onclick: begin,
                if starting() { "Preparando…" } else { "Empezar test" }
            }
        }
    }
}

fn profile_minutes(previous: &Timer, count: u32) -> u32 {
    match previous {
        Timer::Countdown { minutes } => *minutes,
        // Roughly the real exam's pace: 54 s per question.
        _ => ((count as f64 * 0.9).ceil() as u32).max(5),
    }
}

fn subset_key(s: Subset) -> &'static str {
    match s {
        Subset::Any => "any",
        Subset::Unseen => "unseen",
        Subset::Failed => "failed",
        Subset::Flagged => "flagged",
        Subset::Due => "due",
    }
}

fn subset_from(s: &str) -> Subset {
    match s {
        "unseen" => Subset::Unseen,
        "failed" => Subset::Failed,
        "flagged" => Subset::Flagged,
        "due" => Subset::Due,
        _ => Subset::Any,
    }
}

/// Whole bank, or only questions of official exams (all of them, or the ones ticked).
#[component]
fn OriginPicker(exams: Vec<exams::ExamSummary>, pool: Vec<Candidate>, selected: Option<Vec<String>>, on_change: EventHandler<Option<Vec<String>>>) -> Element {
    let only_official = selected.is_some();
    let chosen: Vec<String> = selected.clone().unwrap_or_default();
    let in_exam = |id: &str| pool.iter().filter(|c| c.exams.iter().any(|e| e == id)).count();
    rsx! {
        section { class: "panel",
            h2 { "Origen de las preguntas" }
            label { class: "field",
                span { class: "field-label", "Sacar las preguntas de" }
                select {
                    value: if only_official { "official" } else { "bank" },
                    onchange: move |e| on_change.call(if e.value() == "official" { Some(vec![]) } else { None }),
                    option { value: "bank", selected: !only_official, "Todo el banco" }
                    option { value: "official", selected: only_official, "Solo exámenes oficiales" }
                }
            }
            if only_official {
                p { class: "muted", if chosen.is_empty() { "Todos los exámenes. Marca alguno para limitarlo." } else { "{chosen.len()} examen(es) elegidos." } }
                div { class: "checks",
                    for e in exams.iter() {
                        {
                            let (id, chosen_e) = (e.id.clone(), chosen.clone());
                            let n = in_exam(&e.id);
                            rsx! {
                                label { key: "{e.id}", class: "check",
                                    input {
                                        r#type: "checkbox", checked: chosen.contains(&e.id),
                                        onchange: move |ev| {
                                            let mut next = chosen_e.clone();
                                            next.retain(|x| x != &id);
                                            if ev.checked() { next.push(id.clone()); }
                                            next.sort();
                                            on_change.call(Some(next));
                                        },
                                    }
                                    "{e.name} "
                                    span { class: "muted", "({n} preguntas)" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn PresetCard(title: String, text: String, on: bool, pick: EventHandler<()>) -> Element {
    rsx! {
        button { class: if on { "preset on" } else { "preset" }, r#type: "button", role: "radio", "aria-checked": "{on}", onclick: move |_| pick.call(()),
            strong { "{title}" }
            span { class: "muted", "{text}" }
        }
    }
}

/// Block and topic checkboxes. Nothing ticked means the whole syllabus.
#[component]
fn ScopePicker(syllabus: Syllabus, selected: Vec<u32>, on_change: EventHandler<Vec<u32>>) -> Element {
    let chosen: HashSet<u32> = selected.iter().copied().collect();
    let total = chosen.len();
    rsx! {
        section { class: "panel",
            h2 { "Temario" }
            p { class: "muted", if total == 0 { "Todo el temario. Marca bloques o temas para limitarlo." } else { "{total} temas elegidos." } }
            div { class: "tree",
                for b in syllabus.blocks.iter() {
                    {
                        let numbers: Vec<u32> = b.topics.iter().map(|t| t.number).collect();
                        let ticked = numbers.iter().filter(|n| chosen.contains(n)).count();
                        let all = ticked == numbers.len();
                        let (chosen_a, numbers_a) = (chosen.clone(), numbers.clone());
                        rsx! {
                            details { key: "{b.number}", open: ticked > 0,
                                summary {
                                    input {
                                        r#type: "checkbox", checked: all,
                                        onclick: move |e| e.stop_propagation(),
                                        onchange: move |e| {
                                            let mut next = chosen_a.clone();
                                            for n in &numbers_a { if e.checked() { next.insert(*n); } else { next.remove(n); } }
                                            let mut v: Vec<u32> = next.into_iter().collect();
                                            v.sort_unstable();
                                            on_change.call(v);
                                        },
                                    }
                                    " Bloque {b.number} · {b.title}"
                                    span { class: "tree-count", "{ticked}/{numbers.len()}" }
                                }
                                ol { class: "topics",
                                    for t in b.topics.iter() {
                                        {
                                            let (n, chosen_b) = (t.number, chosen.clone());
                                            rsx! {
                                                li { key: "{t.number}", value: "{t.number}",
                                                    label { class: "check",
                                                        input {
                                                            r#type: "checkbox", checked: chosen.contains(&n),
                                                            onchange: move |e| {
                                                                let mut next = chosen_b.clone();
                                                                if e.checked() { next.insert(n); } else { next.remove(&n); }
                                                                let mut v: Vec<u32> = next.into_iter().collect();
                                                                v.sort_unstable();
                                                                on_change.call(v);
                                                            },
                                                        }
                                                        "{t.title}"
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
            }
        }
    }
}
