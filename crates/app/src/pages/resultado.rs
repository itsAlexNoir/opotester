//! Results of a finished test: score, pass/fail, sections, blocks, and every question reviewed.

use std::collections::HashMap;

use dioxus::prelude::*;
use opotester_core::analysis::{self, Tally};
use opotester_core::{Failure, Mode, Outcome, ScoreReport, Syllabus, TestConfig};
use opotester_store::sessions::{self, SessionData};
use opotester_store::{queries, review};

use crate::app::{Profiles, Route, use_store};
use crate::clock::{clock, date_time};
use crate::fmt::num;
use crate::pages::home::Unverified;
use crate::pages::test::Go;
use crate::session_start::start_test;
use crate::ui::feedback::Feedback;
use crate::ui::question_card::QuestionCard;
use crate::ui::render::{RenderedQuestion, render_question};

struct Loaded {
    data: SessionData,
    syllabus: Option<Syllabus>,
    topics: HashMap<i64, Vec<u32>>,
}

#[component]
pub fn Resultado(id: i64) -> Element {
    let store = use_store();
    let loaded = use_resource(use_reactive!(|id| {
        let store = store.clone();
        async move {
            store
                .call(move |c| {
                    let Some(data) = sessions::load_session(c, id)? else { return Ok(None) };
                    let syllabus = queries::get_syllabus(c, &data.meta.profile.syllabus)?;
                    let topics = review::question_topics(c, &data.meta.profile.syllabus)?;
                    Ok(Some(Loaded { data, syllabus, topics }))
                })
                .await
        }
    }));
    match &*loaded.read_unchecked() {
        None => rsx! { p { class: "muted", "Calculando la nota…" } },
        Some(Err(e)) => rsx! { div { class: "banner error", role: "alert", "{e}" } },
        Some(Ok(None)) => rsx! {
            div { class: "banner error", role: "alert", "Este test ya no existe." }
            Link { class: "inline-link", to: Route::Home {}, "Volver al inicio" }
        },
        Some(Ok(Some(l))) if l.data.meta.finished_at.is_none() => rsx! { Go { to: Route::Test { id } } },
        Some(Ok(Some(l))) => rsx! { ResultView { key: "{id}", data: l.data.clone(), syllabus: l.syllabus.clone(), topics: l.topics.clone() } },
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Wrong,
    Blank,
    Flagged,
    Right,
}

#[component]
fn ResultView(data: SessionData, syllabus: Option<Syllabus>, topics: HashMap<i64, Vec<u32>>) -> Element {
    let store = use_store();
    let nav = use_navigator();
    let profiles = use_context::<Profiles>();
    let mut filter = use_signal(|| Filter::All);
    let mut error = use_signal(|| None::<String>);
    let mut starting = use_signal(|| false);

    let report: ScoreReport = match &data.meta.score {
        Some(r) => r.clone(),
        None => sessions::score_session(&data).expect("a stored session always matches its own profile"),
    };
    let profile = &data.meta.profile;
    let outcomes: Vec<Outcome> = data.items.iter().zip(&data.questions).map(|(i, q)| sessions::outcome(i.chosen, q.correct)).collect();
    let roles = item_roles(&data, report.reserves_used);
    let counted = |i: usize| roles[i].counts();
    let rendered: Vec<RenderedQuestion> = use_hook(|| data.questions.iter().map(render_question).collect());

    let analysis_items: Vec<(Vec<u32>, Outcome)> =
        data.items.iter().zip(&outcomes).enumerate().filter(|(n, _)| counted(*n)).map(|(_, (i, o))| (topics.get(&i.question_id).cloned().unwrap_or_default(), *o)).collect();
    let blocks = syllabus.as_ref().map(|s| analysis::by_block(s, &analysis_items)).unwrap_or_default();
    let weak = syllabus.as_ref().map(|s| analysis::weakest_topics(s, &analysis_items, 6)).unwrap_or_default();

    let n = roles.iter().filter(|r| r.counts()).count();
    let spent_ms = data.meta.finished_at.unwrap_or(data.meta.started_at) - data.meta.started_at;
    let practice = data.meta.mode == Mode::Practice;
    let partial = profile.sections.len() == 1 && profile.sections[0].id == "all";
    let mistakes: Vec<i64> = data
        .items
        .iter()
        .zip(&outcomes)
        .zip(&roles)
        .filter(|((_, o), r)| r.counts() && **o != Outcome::Correct)
        .map(|((i, _), _)| i.question_id)
        .collect();
    let label = data.meta.config.label.clone();
    let verify: Vec<String> = profile.verify.clone();
    let subtitle = format!("{label} · {} · {} · {}", if practice { "práctica" } else { "examen" }, date_time(data.meta.started_at), clock(spent_ms));

    let review_mistakes = {
        let ids = mistakes.clone();
        move |_| {
            let (store, profile) = (store.clone(), profiles.current());
            let ids = ids.clone();
            let Some(profile) = profile else { return };
            starting.set(true);
            spawn(async move {
                match start_test(&store, &profile, TestConfig::of_questions("Repaso de errores", ids)).await {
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

    let total_items = data.items.len();
    let shown: Vec<usize> = (0..total_items)
        .filter(|i| match filter() {
            Filter::All => true,
            Filter::Wrong => counted(*i) && outcomes[*i] == Outcome::Wrong,
            Filter::Blank => counted(*i) && outcomes[*i] == Outcome::Blank,
            Filter::Right => counted(*i) && outcomes[*i] == Outcome::Correct,
            Filter::Flagged => data.items[*i].flagged,
        })
        .collect();
    let count_of = |f: Filter| -> usize {
        (0..total_items)
            .filter(|i| match f {
                Filter::All => true,
                Filter::Wrong => counted(*i) && outcomes[*i] == Outcome::Wrong,
                Filter::Blank => counted(*i) && outcomes[*i] == Outcome::Blank,
                Filter::Right => counted(*i) && outcomes[*i] == Outcome::Correct,
                Filter::Flagged => data.items[*i].flagged,
            })
            .count()
    };

    rsx! {
        header { class: "page-head",
            h1 { "Resultado" }
            p { class: "muted", "{subtitle}" }
        }

        if let Some(e) = error() { div { class: "banner error", role: "alert", "{e}" } }

        section { class: if report.passed { "panel score pass" } else { "panel score fail" },
            div { class: "score-main",
                div { class: "score-number", "{num(report.total, 2)}" span { class: "score-max", " / {num(report.max, 2)}" } }
                div { class: "score-verdict",
                    if report.passed { "Aprobado" } else { "No aprobado" }
                    if !verify.is_empty() { Unverified {} }
                }
            }
            div { class: "chips",
                span { class: "chip good", strong { "{report.correct}" } " aciertos" }
                span { class: "chip bad", strong { "{report.wrong}" } " fallos" }
                span { class: "chip", strong { "{report.blank}" } " en blanco" }
                span { class: "chip", "neto " strong { "{num(report.net, 2)}" } " de {n}" }
                span { class: "chip", "mínimo para aprobar " strong { "{num(report.pass_min, 2)}" } }
            }
            for f in report.failures.iter() {
                p { class: "bad-text", key: "{failure_text(f, profile.sections.as_slice())}", "{failure_text(f, profile.sections.as_slice())}" }
            }
            if report.annulled > 0 {
                p { class: "note", "{annulled_note(report.annulled, report.reserves_used)}" }
            }
            if partial {
                p { class: "note", "Test de {n} preguntas: la nota se calcula sobre {num(report.max, 2)} como si el examen entero fuese igual de bien. Las notas mínimas por sección no se aplican." }
            }
            if !verify.is_empty() {
                p { class: "note", "Parámetros por confirmar en este examen: {verify.join(\", \")}. La nota es orientativa." }
            }
        }

        if report.sections.len() > 1 {
            section { class: "panel",
                h2 { "Por sección" }
                table { class: "table",
                    thead { tr { th { "Sección" } th { "Aciertos" } th { "Fallos" } th { "Blanco" } th { "Nota" } th { "Mínimo" } } }
                    tbody {
                        for s in report.sections.iter() {
                            tr { key: "{s.id}",
                                td { "{s.name}" }
                                td { "{s.correct}" } td { "{s.wrong}" } td { "{s.blank}" }
                                td { "{num(s.score, 2)} / {num(s.max, 2)}" }
                                td { class: if s.meets_min { "" } else { "bad-text" },
                                    match s.min_score { Some(m) => format!("{} {}", num(m, 2), if s.meets_min { "✓" } else { "✗" }), None => "—".to_string() }
                                }
                            }
                        }
                    }
                }
            }
        }

        if !blocks.is_empty() {
            section { class: "panel",
                h2 { "Por bloque del temario" }
                table { class: "table blocks",
                    thead { tr { th { "Bloque" } th { "Preguntas" } th { "Aciertos" } th { "Rendimiento" } } }
                    tbody {
                        for b in blocks.iter() {
                            tr { key: "{b.number}",
                                td { "{b.number}. {b.title}" }
                                td { "{b.tally.total()}" }
                                td { "{b.tally.correct}" }
                                td { Meter { tally: b.tally } }
                            }
                        }
                    }
                }
                if !weak.is_empty() {
                    h3 { "Temas para repasar" }
                    ul { class: "weak",
                        for t in weak.iter() {
                            li { key: "{t.number}", span { class: "weak-n", "Tema {t.number}" } " {t.title} " span { class: "muted", "({t.tally.correct}/{t.tally.total()})" } }
                        }
                    }
                }
            }
        }

        section { class: "panel",
            div { class: "row",
                button { class: "btn primary", r#type: "button", disabled: mistakes.is_empty() || starting(), onclick: review_mistakes,
                    if mistakes.is_empty() { "Sin errores que repasar" } else { "Repasar {mistakes.len()} fallos y blancos" }
                }
                Link { class: "btn", to: Route::Nuevo {}, "Nuevo test" }
                Link { class: "btn", to: Route::Repaso {}, "Ir a Repaso" }
            }
        }

        section { class: "panel",
            h2 { "Revisión de preguntas" }
            div { class: "chips filters", role: "tablist",
                FilterChip { label: "Todas", count: count_of(Filter::All), active: filter() == Filter::All, on_pick: move |_| filter.set(Filter::All) }
                FilterChip { label: "Fallos", count: count_of(Filter::Wrong), active: filter() == Filter::Wrong, on_pick: move |_| filter.set(Filter::Wrong) }
                FilterChip { label: "En blanco", count: count_of(Filter::Blank), active: filter() == Filter::Blank, on_pick: move |_| filter.set(Filter::Blank) }
                FilterChip { label: "Dudosas", count: count_of(Filter::Flagged), active: filter() == Filter::Flagged, on_pick: move |_| filter.set(Filter::Flagged) }
                FilterChip { label: "Aciertos", count: count_of(Filter::Right), active: filter() == Filter::Right, on_pick: move |_| filter.set(Filter::Right) }
            }
        }

        for pos in shown {
            {
                let (item, q, r) = (&data.items[pos], &data.questions[pos], &rendered[pos]);
                let options: Vec<String> = item.option_order.iter().map(|o| r.options[usize::from(*o)].clone()).collect();
                let display = |orig: usize| item.option_order.iter().position(|o| usize::from(*o) == orig);
                let selected = item.chosen.and_then(|c| display(usize::from(c)));
                let correct = display(q.correct).unwrap_or(0);
                let struck: Vec<bool> = item.option_order.iter().map(|o| item.struck_mask & (1 << o) != 0).collect();
                let role = roles[pos];
                let verdict = match outcomes[pos] { Outcome::Correct => Some(true), Outcome::Wrong => Some(false), Outcome::Blank => None };
                let verdict = if role == Role::Annulled { None } else { verdict };
                rsx! {
                    div { key: "{pos}", class: "test-item",
                        if let Some(text) = role.badge() { p { class: if role == Role::Annulled { "tag annulled" } else { "tag" }, "{text}" } }
                        QuestionCard {
                            number: pos as u32 + 1,
                            stem: r.stem.clone(),
                            options,
                            selected,
                            correct: if role == Role::Annulled { None } else { Some(correct) },
                            struck,
                            flagged: item.flagged,
                            locked: true,
                            on_select: |_| {},
                            on_strike: |_| {},
                        }
                        if role != Role::Annulled {
                            Feedback { question_id: q.id, rendered: r.clone(), answered_correctly: verdict, correct_display: correct }
                        }
                    }
                }
            }
        }
    }
}

/// What each question of the test was worth when it was scored.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    Counted,
    /// Annulled by the tribunal: it never counts.
    Annulled,
    /// Reserve question that took the place of an annulled one.
    ReserveUsed,
    /// Reserve question that was not needed.
    ReserveSpare,
}

impl Role {
    fn counts(self) -> bool {
        matches!(self, Role::Counted | Role::ReserveUsed)
    }

    fn badge(self) -> Option<&'static str> {
        match self {
            Role::Counted => None,
            Role::Annulled => Some("Anulada por el tribunal: no puntúa"),
            Role::ReserveUsed => Some("Reserva: sustituye a una anulada"),
            Role::ReserveSpare => Some("Reserva: no hizo falta, no puntúa"),
        }
    }
}

/// Reserve questions are used in order, as many as there are annulled ones in the main list.
fn item_roles(data: &SessionData, reserves_used: u32) -> Vec<Role> {
    let mut left = reserves_used;
    data.items
        .iter()
        .map(|i| match (i.annulled, i.is_reserve) {
            (true, _) => Role::Annulled,
            (false, false) => Role::Counted,
            (false, true) if left > 0 => {
                left -= 1;
                Role::ReserveUsed
            }
            (false, true) => Role::ReserveSpare,
        })
        .collect()
}

fn annulled_note(annulled: u32, reserves: u32) -> String {
    let (a, r) = (annulled, reserves);
    format!(
        "El tribunal anuló {a} {}; {} sustituida{} por {} de reserva. Las anuladas no puntúan.",
        if a == 1 { "pregunta" } else { "preguntas" },
        if a == 1 { "fue" } else { "fueron" },
        if a == 1 { "" } else { "s" },
        if r == 1 { "la primera pregunta válida".to_string() } else { format!("las {r} primeras preguntas válidas") },
    )
}

fn failure_text(f: &Failure, sections: &[opotester_core::Section]) -> String {
    match f {
        Failure::TotalBelowMin { score, min } => format!("La nota total ({}) no llega al mínimo ({}).", num(*score, 2), num(*min, 2)),
        Failure::SectionBelowMin { section, score, min } => {
            let name = sections.iter().find(|s| &s.id == section).map_or(section.as_str(), |s| s.name.as_str());
            format!("La sección «{name}» ({}) no llega a su mínimo ({}).", num(*score, 2), num(*min, 2))
        }
    }
}

#[component]
fn FilterChip(label: String, count: usize, active: bool, on_pick: EventHandler<()>) -> Element {
    rsx! {
        button { class: if active { "chip pick on" } else { "chip pick" }, r#type: "button", role: "tab", "aria-selected": "{active}", onclick: move |_| on_pick.call(()),
            "{label} " strong { "{count}" }
        }
    }
}

#[component]
fn Meter(tally: Tally) -> Element {
    let pct = (tally.accuracy() * 100.0).round();
    let class = if pct >= 70.0 { "meter good" } else if pct >= 50.0 { "meter mid" } else { "meter low" };
    rsx! {
        div { class: "{class}", title: "{pct}% de aciertos",
            div { class: "meter-bar", style: "width: {pct}%" }
            span { class: "meter-text", "{pct}%" }
        }
    }
}
