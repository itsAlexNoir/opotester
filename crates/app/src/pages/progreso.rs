//! «Progreso»: how the mock exams are trending, where the weak blocks are, what is covered.

use dioxus::prelude::*;
use opotester_core::analysis::BlockStat;
use opotester_core::progress::{self, AnswerRecord, GUIDE_TARGET_PCT, HeatRow, TopicCoverage};
use opotester_core::{ExamProfile, Mode, Syllabus};
use opotester_store::stats::{self, MockRow};
use opotester_store::{queries, questions};

use crate::app::{Profiles, Route, use_store};
use crate::clock::{date_time, now_ms};
use crate::fmt::num;

/// A block must be under this share of correct answers…
const WEAK_BELOW: f64 = 0.5;
/// …in each of its last this-many mocks…
const WEAK_STREAK: usize = 2;
/// …counting only mocks that asked it at least this many questions.
const WEAK_MIN_QUESTIONS: u32 = 3;
const HEAT_WEEKS: usize = 12;
/// A topic is «sólido» with this many answers at this accuracy.
const SOLID_ANSWERS: u32 = 5;
const SOLID_ACCURACY: f64 = 0.7;

struct Loaded {
    syllabus: Syllabus,
    mocks: Vec<MockRow>,
    records: Vec<AnswerRecord>,
    bank: std::collections::HashMap<u32, u32>,
}

#[component]
pub fn Progreso() -> Element {
    let profiles = use_context::<Profiles>();
    let Some(profile) = profiles.current() else { return rsx! { p { class: "muted", "Cargando…" } } };
    rsx! { Dashboard { key: "{profile.id}", profile } }
}

#[component]
fn Dashboard(profile: ExamProfile) -> Element {
    let store = use_store();
    let syllabus_id = profile.syllabus.clone();
    let loaded = use_resource(move || {
        let (store, id) = (store.clone(), syllabus_id.clone());
        async move {
            store
                .call(move |c| {
                    let Some(syllabus) = queries::get_syllabus(c, &id)? else { return Ok(None) };
                    let mocks = stats::finished_sessions(c)?.into_iter().filter(|m| m.syllabus == id).collect();
                    let records = stats::answer_records(c, &id)?;
                    let bank = questions::topic_question_counts(c, &id)?;
                    Ok(Some(Loaded { syllabus, mocks, records, bank }))
                })
                .await
        }
    });
    match &*loaded.read_unchecked() {
        None => rsx! { p { class: "muted", "Calculando tu progreso…" } },
        Some(Err(e)) => rsx! { div { class: "banner error", role: "alert", "{e}" } },
        Some(Ok(None)) => rsx! { div { class: "banner error", role: "alert", "Este examen no tiene temario cargado." } },
        Some(Ok(Some(l))) => rsx! { View { profile: profile.clone(), syllabus: l.syllabus.clone(), mocks: l.mocks.clone(), records: l.records.clone(), bank: l.bank.clone() } },
    }
}

/// Net percentage (right minus the penalty for wrong, over the questions that counted).
fn mock_pct(m: &MockRow) -> f64 {
    progress::net_percent(m.report.correct, m.report.wrong, m.questions(), m.penalty)
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartPoint {
    pub x: f64,
    pub y: f64,
}

/// Chart coordinates for `values` (percentages) in a `w`×`h` box with `pad` margins; the first
/// point is at the left edge, the last at the right, and 0 % is at the bottom.
pub fn chart_points(values: &[f64], w: f64, h: f64, pad: f64) -> Vec<ChartPoint> {
    let (iw, ih) = (w - 2.0 * pad, h - 2.0 * pad);
    let n = values.len();
    values
        .iter()
        .enumerate()
        .map(|(i, v)| ChartPoint { x: pad + if n <= 1 { iw / 2.0 } else { iw * i as f64 / (n - 1) as f64 }, y: pad + ih * (1.0 - v.clamp(0.0, 100.0) / 100.0) })
        .collect()
}

fn ago(now: i64, then: i64) -> String {
    let days = (now - then).max(0) / 86_400_000;
    match days {
        0 => "hoy".into(),
        1 => "ayer".into(),
        n => format!("hace {n} días"),
    }
}

fn heat_class(acc: f64) -> &'static str {
    match (acc * 100.0).round() as u32 {
        0..=39 => "heat h1",
        40..=54 => "heat h2",
        55..=69 => "heat h3",
        70..=84 => "heat h4",
        _ => "heat h5",
    }
}

#[component]
fn View(profile: ExamProfile, syllabus: Syllabus, mocks: Vec<MockRow>, records: Vec<AnswerRecord>, bank: std::collections::HashMap<u32, u32>) -> Element {
    let now = now_ms();
    let mock_rows: Vec<&MockRow> = mocks.iter().filter(|m| m.mode == Mode::Exam).collect();
    let pcts: Vec<f64> = mock_rows.iter().map(|m| mock_pct(m)).collect();
    let ids: Vec<i64> = mock_rows.iter().map(|m| m.session_id).collect();
    let per_mock: Vec<Vec<BlockStat>> = progress::blocks_per_mock(&syllabus, &records, &ids).into_iter().map(|(_, b)| b).collect();
    let alerts = progress::weak_block_alerts(&per_mock, WEAK_BELOW, WEAK_STREAK, WEAK_MIN_QUESTIONS);
    let heat: Vec<HeatRow> = progress::weekly_heatmap(&syllabus, &records, HEAT_WEEKS, now);
    let cov: Vec<TopicCoverage> = progress::coverage(&syllabus, &bank, &records);
    let ready = progress::readiness(&cov, SOLID_ANSWERS, SOLID_ACCURACY);
    let pass_pct = mock_rows.last().map_or(profile.scoring.pass_min / profile.scoring.max_score * 100.0, |m| m.report.pass_min / m.report.max * 100.0);
    let answered: u32 = cov.iter().map(|c| c.tally.total()).sum();

    rsx! {
        header { class: "page-head",
            h1 { "Progreso" }
            p { class: "muted", "{profile.name}: {mock_rows.len()} simulacros terminados · {answered} preguntas respondidas." }
        }

        section { class: "panel",
            h2 { "Preparación" }
            div { class: "chips",
                span { class: "chip", strong { "{ready.practised}" } " de {ready.topics} temas practicados" }
                span { class: "chip", strong { "{ready.solid}" } " temas sólidos" }
                span { class: "chip", strong { "{ready.with_questions}" } " temas con preguntas en el banco" }
                if let Some(a) = ready.accuracy { span { class: "chip", "acierto global " strong { "{num(a * 100.0, 0)} %" } } }
            }
            p { class: "note", "Sólido: al menos {SOLID_ANSWERS} respuestas con un {num(SOLID_ACCURACY * 100.0, 0)} % o más de aciertos." }
        }

        section { class: "panel",
            h2 { "Simulacros" }
            if mock_rows.is_empty() {
                p { class: "muted", "Aún no has terminado ningún simulacro. Haz uno desde " Link { class: "inline-link", to: Route::Nuevo {}, "Nuevo test" } " y aquí verás cómo evolucionas." }
            } else {
                TrendChart { values: pcts.clone(), pass_pct, labels: mock_rows.iter().map(|m| format!("{} · {}", m.label, date_time(m.finished_at))).collect::<Vec<_>>() }
                p { class: "note", "Porcentaje neto de cada simulacro: aciertos menos la penalización por fallos, sobre las preguntas puntuables. La línea discontinua más baja es el aprobado ({num(pass_pct, 0)} %) y la otra el objetivo de la guía ({num(GUIDE_TARGET_PCT, 0)} %)." }
                table { class: "table",
                    thead { tr { th { "Simulacro" } th { "Fecha" } th { "Nota" } th { "Neto" } th { "" } } }
                    tbody {
                        for (m, pct) in mock_rows.iter().zip(pcts.iter()).rev() {
                            tr { key: "{m.session_id}",
                                td { "{m.label}" }
                                td { "{date_time(m.finished_at)}" }
                                td { "{num(m.report.total, 2)} / {num(m.report.max, 2)}" if m.report.passed { span { class: "tag", "aprobado" } } }
                                td { "{num(*pct, 1)} %" }
                                td { Link { class: "inline-link", to: Route::Resultado { id: m.session_id }, "Ver" } }
                            }
                        }
                    }
                }
            }
        }

        section { class: "panel",
            h2 { "Bloques a vigilar" }
            if alerts.is_empty() {
                p { class: "muted",
                    if mock_rows.len() < WEAK_STREAK { "Hacen falta al menos {WEAK_STREAK} simulacros para detectar rachas flojas." } else { "Ningún bloque está por debajo del {num(WEAK_BELOW * 100.0, 0)} % en sus últimos {WEAK_STREAK} simulacros. Bien." }
                }
            } else {
                ul { class: "alerts",
                    for a in alerts.iter() {
                        {
                            let seen = a.accuracies.iter().map(|x| format!("{} %", num(x * 100.0, 0))).collect::<Vec<_>>().join(", ");
                            rsx! {
                                li { key: "{a.block}", class: "alert",
                                    strong { "Bloque {a.block}. {a.title}" }
                                    span { class: "muted", " bajo el {num(WEAK_BELOW * 100.0, 0)} % en sus últimos {WEAK_STREAK} simulacros ({seen}). Dedícale un repaso." }
                                }
                            }
                        }
                    }
                }
            }
        }

        section { class: "panel",
            h2 { "Últimas {HEAT_WEEKS} semanas por bloque" }
            if heat.is_empty() {
                p { class: "muted", "Todavía no hay respuestas recientes." }
            } else {
                div { class: "heatmap", role: "table", "aria-label": "Acierto por bloque y semana",
                    for row in heat.iter() {
                        div { key: "{row.block}", class: "heat-row", role: "row",
                            span { class: "heat-label", title: "{row.title}", "{row.block}. {row.title}" }
                            for (i, cell) in row.weeks.iter().enumerate() {
                                match cell {
                                    Some(t) => rsx! { span { key: "{i}", class: heat_class(t.accuracy()), role: "cell", title: "{t.correct} de {t.total()} bien", "{num(t.accuracy() * 100.0, 0)}" } },
                                    None => rsx! { span { key: "{i}", class: "heat none", role: "cell" } },
                                }
                            }
                        }
                    }
                }
                p { class: "note", "De izquierda a derecha, de la semana más antigua a la actual. Solo cuentan las preguntas respondidas." }
            }
        }

        section { class: "panel",
            h2 { "Cobertura del temario" }
            for b in syllabus.blocks.iter() {
                {
                    let rows: Vec<&TopicCoverage> = cov.iter().filter(|c| c.block == b.number).collect();
                    let seen = rows.iter().filter(|c| c.tally.total() > 0).count();
                    rsx! {
                        details { key: "{b.number}", open: false,
                            summary { "Bloque {b.number} · {b.title}" span { class: "tree-count", "{seen}/{rows.len()} practicados" } }
                            table { class: "table",
                                thead { tr { th { "Tema" } th { "En el banco" } th { "Respondidas" } th { "Acierto" } th { "Última vez" } } }
                                tbody {
                                    for c in rows {
                                        tr { key: "{c.number}", class: if c.in_bank == 0 { "dim" } else { "" },
                                            td { "{c.number}. {c.title}" }
                                            td { "{c.in_bank}" }
                                            td { "{c.tally.total()}" }
                                            td { if c.tally.total() > 0 { "{num(c.tally.accuracy() * 100.0, 0)} %" } else { "—" } }
                                            td { match c.last_seen_ms { Some(t) => rsx! { "{ago(now, t)}" }, None => rsx! { "nunca" } } }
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

#[component]
fn TrendChart(values: Vec<f64>, pass_pct: f64, labels: Vec<String>) -> Element {
    const W: f64 = 900.0;
    const H: f64 = 260.0;
    const PAD: f64 = 28.0;
    let pts = chart_points(&values, W, H, PAD);
    let line = pts.iter().map(|p| format!("{:.1},{:.1}", p.x, p.y)).collect::<Vec<_>>().join(" ");
    let y_of = |pct: f64| PAD + (H - 2.0 * PAD) * (1.0 - pct / 100.0);
    rsx! {
        svg { class: "trend", view_box: "0 0 {W} {H}", role: "img", "aria-label": "Evolución del porcentaje neto en los simulacros",
            for g in [0.0, 25.0, 50.0, 75.0, 100.0] {
                line { key: "{g}", class: "grid", x1: "{PAD}", x2: "{W - PAD}", y1: "{y_of(g)}", y2: "{y_of(g)}" }
                text { class: "axis", x: "2", y: "{y_of(g) + 4.0}", "{g}%" }
            }
            line { class: "pass-line", x1: "{PAD}", x2: "{W - PAD}", y1: "{y_of(pass_pct)}", y2: "{y_of(pass_pct)}" }
            line { class: "target-line", x1: "{PAD}", x2: "{W - PAD}", y1: "{y_of(GUIDE_TARGET_PCT)}", y2: "{y_of(GUIDE_TARGET_PCT)}" }
            if pts.len() > 1 { polyline { class: "series", points: "{line}" } }
            for (i, p) in pts.iter().enumerate() {
                circle { key: "{i}", class: "dot", cx: "{p.x}", cy: "{p.y}", r: "4.5",
                    title { "{labels[i]}: {num(values[i], 1)} %" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_points_span_the_box_with_zero_at_the_bottom() {
        let p = chart_points(&[0.0, 50.0, 100.0], 640.0, 220.0, 28.0);
        assert_eq!((p[0].x, p[2].x), (28.0, 612.0));
        assert_eq!(p[0].y, 192.0, "0 % at the bottom");
        assert_eq!(p[2].y, 28.0, "100 % at the top");
        assert_eq!(p[1].y, 110.0);
        let one = chart_points(&[40.0], 640.0, 220.0, 28.0);
        assert_eq!(one[0].x, 320.0, "a single point sits in the middle");
        assert!(chart_points(&[], 640.0, 220.0, 28.0).is_empty());
        assert_eq!(chart_points(&[150.0, -20.0], 100.0, 100.0, 0.0).iter().map(|p| p.y).collect::<Vec<_>>(), vec![0.0, 100.0], "values are clamped");
    }

    #[test]
    fn relative_days_in_spanish() {
        let day = 86_400_000;
        assert_eq!(ago(10 * day, 10 * day - 5), "hoy");
        assert_eq!(ago(10 * day, 9 * day - 1), "ayer");
        assert_eq!(ago(10 * day, 3 * day), "hace 7 días");
    }

    #[test]
    fn heat_buckets() {
        assert_eq!(heat_class(0.2), "heat h1");
        assert_eq!(heat_class(0.5), "heat h2");
        assert_eq!(heat_class(0.6), "heat h3");
        assert_eq!(heat_class(0.8), "heat h4");
        assert_eq!(heat_class(1.0), "heat h5");
    }
}
