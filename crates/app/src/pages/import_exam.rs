//! «Examen oficial (PDF)»: read the booklet and the tribunal's key, check them, tag the topics, import.

use std::collections::HashMap;
use std::path::PathBuf;

use dioxus::prelude::*;
use opotester_core::{ExamProfile, Syllabus, TopicSuggester};
use opotester_import::{ParsedExam, Severity, read_exam, resolve_files};
use opotester_store::{bank, exams, queries};

use crate::app::{Profiles, use_store};

/// What the analysis found, ready to be reviewed and corrected.
#[derive(Clone, PartialEq)]
struct Draft {
    exam: ParsedExam,
    syllabus: Syllabus,
    /// Chosen topic per question number (one is enough to place it in a block).
    topic: HashMap<u32, u32>,
    /// Other likely topics per question number, best first.
    alternatives: HashMap<u32, Vec<u32>>,
    files: String,
}

#[derive(Clone, PartialEq)]
enum Notice {
    Done(String),
    Failed(String),
}

fn guess_year(text: &str) -> String {
    let b = text.as_bytes();
    (0..b.len().saturating_sub(3))
        .rfind(|&i| b[i..i + 4].iter().all(u8::is_ascii_digit) && matches!(&text[i..i + 2], "19" | "20") && (i == 0 || !b[i - 1].is_ascii_digit()) && b.get(i + 4).is_none_or(|c| !c.is_ascii_digit()))
        .map(|i| text[i..i + 4].to_string())
        .unwrap_or_default()
}

fn letter(i: usize) -> char {
    (b'A' + i as u8) as char
}

#[component]
pub fn ImportarExamen() -> Element {
    let store = use_store();
    let nav = use_navigator();
    let profiles = use_context::<Profiles>();
    let mut path = use_signal(String::new);
    let mut key_path = use_signal(String::new);
    let mut profile_id = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut year = use_signal(String::new);
    let mut draft = use_signal(|| None::<Draft>);
    let mut busy = use_signal(|| false);
    let mut notice = use_signal(|| None::<Notice>);

    let chosen_profile = move || -> Option<ExamProfile> {
        let id = if profile_id.read().is_empty() { profiles.selected.read().clone() } else { profile_id.read().clone() };
        profiles.all.read().iter().find(|p| p.id == id).cloned()
    };

    let pick = move |what: u8| {
        move |_| {
            spawn(async move {
                let chosen = if what == 0 {
                    crate::platform::pick_folder("Carpeta del examen").await
                } else {
                    let title = if what == 1 { "PDF del cuestionario" } else { "PDF de la plantilla de respuestas" };
                    crate::platform::pick_files(title, "PDF", &["pdf"], false).await.into_iter().next().map(|f| f.path)
                };
                if let Some(p) = chosen {
                    let text = p.display().to_string();
                    if what == 2 {
                        key_path.set(text);
                    } else {
                        if year.read().is_empty() {
                            year.set(guess_year(&text));
                        }
                        path.set(text);
                    }
                }
            });
        }
    };

    let analyse = {
        let store = store.clone();
        move |_| {
            let Some(profile) = chosen_profile() else { return };
            let target = path.read().trim().to_string();
            if target.is_empty() {
                notice.set(Some(Notice::Failed("Indica la carpeta del examen o el PDF del cuestionario.".into())));
                return;
            }
            if year.read().is_empty() {
                year.set(guess_year(&target));
            }
            let key = key_path.read().trim().to_string();
            let source = format!("official:{}", if year.read().is_empty() { "?".to_string() } else { year.read().clone() });
            let store = store.clone();
            busy.set(true);
            notice.set(None);
            spawn(async move {
                let read = tokio::task::spawn_blocking(move || {
                    let key = (!key.is_empty()).then(|| PathBuf::from(key));
                    let files = resolve_files(std::path::Path::new(&target), key.as_deref(), None)?;
                    let exam = read_exam(&files, &source)?;
                    let used = format!("{} · {}", files.test.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), files.key.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
                    Ok::<_, String>((exam, used))
                })
                .await;
                let (exam, used) = match read {
                    Ok(Ok(v)) => v,
                    Ok(Err(e)) => {
                        notice.set(Some(Notice::Failed(e)));
                        busy.set(false);
                        return;
                    }
                    Err(e) => {
                        notice.set(Some(Notice::Failed(format!("La lectura se interrumpió: {e}"))));
                        busy.set(false);
                        return;
                    }
                };
                let syl = profile.syllabus.clone();
                let loaded = store.call(move |c| Ok((queries::get_syllabus(c, &syl)?, bank::tagged_texts(c, &syl)?))).await;
                match loaded {
                    Ok((Some(syllabus), tagged)) => {
                        let suggester = TopicSuggester::new(&syllabus, &tagged);
                        let (mut topic, mut alternatives) = (HashMap::new(), HashMap::new());
                        for q in exam.questions.iter().filter(|q| !q.annulled) {
                            let text = format!("{} {}", q.draft.stem, q.draft.options.join(" "));
                            let found: Vec<_> = suggester.suggest(&text, 3).into_iter().filter(|s| s.score >= 0.05).map(|s| s.topic).collect();
                            if let Some(best) = found.first() {
                                topic.insert(q.number, *best);
                                alternatives.insert(q.number, found[1..].to_vec());
                            }
                        }
                        draft.set(Some(Draft { exam, syllabus, topic, alternatives, files: used }));
                    }
                    Ok((None, _)) => notice.set(Some(Notice::Failed("El examen elegido no tiene temario cargado.".into()))),
                    Err(e) => notice.set(Some(Notice::Failed(e.to_string()))),
                }
                busy.set(false);
            });
        }
    };

    let run_import = {
        let store = store.clone();
        move |_| {
            let (Some(d), Some(profile)) = (draft.read().clone(), chosen_profile()) else { return };
            let year_n = year.read().trim().parse::<i32>().ok();
            let Some(year_n) = year_n else {
                notice.set(Some(Notice::Failed("Indica el año del examen (por ejemplo 2026).".into())));
                return;
            };
            let label = if name.read().trim().is_empty() { format!("Examen oficial {year_n}") } else { name.read().trim().to_string() };
            let id = if profile.id.ends_with(&year_n.to_string()) { profile.id.clone() } else { format!("{}-{year_n}", profile.id) };
            let topics: HashMap<u32, Vec<u32>> = d.topic.iter().map(|(q, t)| (*q, vec![*t])).collect();
            let input = d.exam.to_input(&id, &label, Some(year_n), &profile, &d.syllabus.id, &topics);
            let store = store.clone();
            busy.set(true);
            spawn(async move {
                match store.call(move |c| exams::import_exam(c, &input)).await {
                    Ok(s) => {
                        notice.set(Some(Notice::Done(format!("«{label}» importado: {} preguntas nuevas, {} actualizadas, {} sin cambios.", s.inserted, s.updated, s.unchanged))));
                        draft.set(None);
                    }
                    Err(e) => notice.set(Some(Notice::Failed(format!("No se importó nada: {e}")))),
                }
                busy.set(false);
            });
        }
    };

    let current = draft.read().clone();
    let profile_now = chosen_profile();
    rsx! {
        nav { class: "tabs", role: "tablist",
            button { class: "tab", r#type: "button", role: "tab", "aria-selected": "false", onclick: move |_| { nav.push(crate::app::Route::Importar {}); }, "Preguntas (Markdown)" }
            button { class: "tab on", r#type: "button", role: "tab", "aria-selected": "true", "Examen oficial (PDF)" }
        }
        header { class: "page-head",
            h1 { "Examen oficial (PDF)" }
            p { class: "muted", "Lee el cuestionario y la plantilla de respuestas del tribunal. Las preguntas anuladas y las de reserva se detectan solas; los temas se proponen y puedes corregirlos." }
            p { class: "muted",
                Link { to: crate::app::Route::Ayuda { s: crate::ui::guide::SECTION_OFFICIAL_EXAMS.to_string() }, "Cómo importar un examen oficial (guía de uso)" }
            }
        }
        section { class: "panel",
            div { class: "row",
                input { class: "input grow", r#type: "text", placeholder: "Carpeta del examen o PDF del cuestionario", value: "{path}", oninput: move |e| path.set(e.value()) }
                if crate::platform::CAN_PICK_FOLDER {
                    button { class: "btn", r#type: "button", onclick: pick(0), "Elegir carpeta…" }
                }
                button { class: "btn", r#type: "button", onclick: pick(1), "Elegir PDF…" }
            }
            div { class: "row",
                input { class: "input grow", r#type: "text", placeholder: "Plantilla de respuestas (solo si no está en la carpeta)", value: "{key_path}", oninput: move |e| key_path.set(e.value()) }
                button { class: "btn", r#type: "button", onclick: pick(2), "Elegir plantilla…" }
            }
            div { class: "form-grid",
                label { class: "field",
                    span { class: "field-label", "Reglas de puntuación" }
                    select {
                        onchange: move |e| profile_id.set(e.value()),
                        for p in profiles.all.read().iter() {
                            option { key: "{p.id}", value: "{p.id}", selected: profile_now.as_ref().is_some_and(|c| c.id == p.id), "{p.name}" }
                        }
                    }
                }
                label { class: "field",
                    span { class: "field-label", "Año" }
                    input { class: "input", r#type: "text", inputmode: "numeric", maxlength: "4", value: "{year}", oninput: move |e| year.set(e.value()) }
                }
                label { class: "field",
                    span { class: "field-label", "Nombre" }
                    input { class: "input", r#type: "text", placeholder: "Examen oficial {year}", value: "{name}", oninput: move |e| name.set(e.value()) }
                }
            }
            div { class: "row",
                button { class: "btn primary", r#type: "button", disabled: busy(), onclick: analyse, if busy() { "Trabajando…" } else { "Analizar" } }
            }
        }

        if let Some(n) = notice() {
            match n {
                Notice::Done(m) => rsx! { div { class: "banner ok", role: "status", "{m} " Link { class: "inline-link", to: crate::app::Route::Nuevo {}, "Hacerlo ahora" } } },
                Notice::Failed(m) => rsx! { div { class: "banner error", role: "alert", "{m}" } },
            }
        }

        if let Some(d) = current {
            ExamReview { draft: d.clone(), on_key: move |(n, key): (u32, Option<usize>)| {
                draft.with_mut(|d| if let Some(d) = d && let Some(q) = d.exam.questions.iter_mut().find(|q| q.number == n) {
                    match key {
                        Some(k) => { q.annulled = false; q.key_missing = false; q.draft.correct = k; }
                        None => { q.annulled = true; q.key_missing = false; }
                    }
                });
            }, on_topic: move |(n, t): (u32, Option<u32>)| {
                draft.with_mut(|d| if let Some(d) = d {
                    match t { Some(t) => { d.topic.insert(n, t); } None => { d.topic.remove(&n); } }
                });
            } }
            section { class: "panel",
                { let missing = d_missing(&draft.read()); rsx! {
                    if missing > 0 { p { class: "bad-text", "{missing} preguntas no tienen respuesta en la plantilla: elígela antes de importar." } }
                    div { class: "row",
                        button { class: "btn primary", r#type: "button", disabled: busy() || missing > 0 || draft.read().as_ref().is_some_and(|d| d.exam.errors() > 0), onclick: run_import, "Importar el examen" }
                    }
                } }
            }
        }
    }
}

fn d_missing(d: &Option<Draft>) -> usize {
    d.as_ref().map_or(0, |d| d.exam.questions.iter().filter(|q| q.key_missing).count())
}

#[component]
fn ExamReview(draft: Draft, on_key: EventHandler<(u32, Option<usize>)>, on_topic: EventHandler<(u32, Option<u32>)>) -> Element {
    let exam = &draft.exam;
    let replacements = exam.replacements.iter().map(|(a, r)| format!("{a} → {r}")).collect::<Vec<_>>().join(", ");
    let topics: Vec<_> = draft.syllabus.topics().collect();
    rsx! {
        section { class: "panel",
            h2 { "Qué se ha leído" }
            p { class: "muted", "{draft.files}" }
            div { class: "chips",
                span { class: "chip", strong { "{exam.main_count()}" } " preguntas" }
                span { class: "chip", strong { "{exam.reserve_count()}" } " de reserva" }
                span { class: if exam.annulled_count() > 0 { "chip bad" } else { "chip" }, strong { "{exam.annulled_count()}" } " anuladas" }
                if !replacements.is_empty() { span { class: "chip", "sustituciones " strong { "{replacements}" } } }
                span { class: if exam.errors() > 0 { "chip bad" } else { "chip good" }, strong { "{exam.errors()}" } " errores" }
            }
            if !exam.problems.is_empty() {
                ul { class: "problems",
                    for (i, p) in exam.problems.iter().enumerate() {
                        li { key: "{i}", class: if p.severity == Severity::Error { "bad-text" } else { "warn-text" }, "{p}" }
                    }
                }
            }
        }
        section { class: "panel",
            h2 { "Respuestas y temas" }
            p { class: "muted", "Comprueba la plantilla y corrige lo que haga falta. «Anulada» la saca de la puntuación; el tema se propone por parecido con tus otras preguntas." }
            table { class: "table exam-table",
                thead { tr { th { "N.º" } th { "Pregunta" } th { "Clave" } th { "Tema" } } }
                tbody {
                    for q in exam.questions.iter() {
                        {
                            let n = q.number;
                            let stem = if q.draft.stem.chars().count() > 110 { format!("{}…", q.draft.stem.chars().take(110).collect::<String>().trim_end()) } else { q.draft.stem.clone() };
                            let key = if q.annulled { "X".to_string() } else if q.key_missing { String::new() } else { letter(q.draft.correct).to_string() };
                            let topic = draft.topic.get(&n).copied();
                            let alts = draft.alternatives.get(&n).cloned().unwrap_or_default();
                            rsx! {
                                tr { key: "{n}", class: if q.reserve { "reserve" } else { "" },
                                    td { "{n}" if q.reserve { span { class: "tag", "reserva" } } }
                                    td { class: "stem-cell", title: "{q.draft.stem}", "{stem}" }
                                    td {
                                        select {
                                            "aria-label": "Clave de la pregunta {n}",
                                            class: if q.key_missing { "bad-field" } else { "" },
                                            onchange: move |e| on_key.call((n, match e.value().as_str() { "X" => None, v if v.len() == 1 => Some((v.as_bytes()[0] - b'A') as usize), _ => return })),
                                            option { value: "", selected: key.is_empty(), disabled: true, "—" }
                                            for i in 0..q.draft.options.len() {
                                                option { key: "{i}", value: "{letter(i)}", selected: key == letter(i).to_string(), "{letter(i)}" }
                                            }
                                            option { value: "X", selected: q.annulled, "Anulada" }
                                        }
                                    }
                                    td {
                                        if q.annulled {
                                            span { class: "muted", "—" }
                                        } else {
                                            select {
                                                "aria-label": "Tema de la pregunta {n}",
                                                onchange: move |e| on_topic.call((n, e.value().parse::<u32>().ok())),
                                                option { value: "", selected: topic.is_none(), "Sin tema" }
                                                for t in topics.iter() {
                                                    option { key: "{t.number}", value: "{t.number}", selected: topic == Some(t.number), "{t.number}. {t.title}" }
                                                }
                                            }
                                            if !alts.is_empty() {
                                                span { class: "muted small", " también: {alts.iter().map(u32::to_string).collect::<Vec<_>>().join(\", \")}" }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn real_draft() -> Option<Draft> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials");
        if !root.join("cuestionarios/2026").exists() || !opotester_import::pdf_text::available() {
            return None;
        }
        let files = resolve_files(&root.join("cuestionarios/2026"), None, None).ok()?;
        let exam = read_exam(&files, "official:2026").ok()?;
        let bank = opotester_import::scan(&root.join("temas/D3"), "tec-d3").ok()?;
        let syllabus = opotester_core::builtin::syllabi().ok()?.into_iter().find(|s| s.id == "tec-d3")?;
        let tagged: Vec<(u32, String)> = bank.drafts().map(|d| (d.topics[0].number, format!("{} {}", d.stem, d.options.join(" ")))).collect();
        let suggester = TopicSuggester::new(&syllabus, &tagged);
        let mut topic = HashMap::new();
        let mut alternatives = HashMap::new();
        for q in exam.questions.iter().filter(|q| !q.annulled) {
            let found: Vec<u32> = suggester.suggest(&format!("{} {}", q.draft.stem, q.draft.options.join(" ")), 3).into_iter().map(|s| s.topic).collect();
            topic.insert(q.number, found[0]);
            alternatives.insert(q.number, found[1..].to_vec());
        }
        Some(Draft { exam, syllabus, topic, alternatives, files: "A6-D3-Test-Final.pdf · Correccion-D3.pdf".into() })
    }

    #[test]
    fn the_review_of_the_real_2026_exam_lists_every_question_with_key_and_topic() {
        let Some(draft) = real_draft() else {
            eprintln!("skipped");
            return;
        };
        fn wrap() -> Element {
            let d = use_context::<Draft>();
            rsx! { ExamReview { draft: d, on_key: |_| {}, on_topic: |_| {} } }
        }
        let mut dom = VirtualDom::new(wrap).with_root_context(draft);
        dom.rebuild_in_place();
        let html = dioxus_ssr::render(&dom);
        assert!(html.contains("<strong>100</strong> preguntas") && html.contains("<strong>5</strong> de reserva") && html.contains("<strong>2</strong> anuladas"), "counts");
        assert!(html.contains("10 → 101, 100 → 102"), "replacements");
        assert_eq!(html.matches("aria-label=\"Clave de la pregunta").count(), 105);
        assert_eq!(html.matches("aria-label=\"Tema de la pregunta").count(), 103, "annulled questions have no topic");
        assert!(html.contains("reserva</span>"));
        if let Ok(dir) = std::env::var("OPOTESTER_DUMP_DIR") {
            let css = include_str!("../../assets/app.css");
            let _ = std::fs::write(format!("{dir}/exam_review.html"), format!("<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><style>{css}</style></head><body><main class=\"content\">{html}</main></body></html>"));
        }
    }

    #[test]
    fn guesses_the_year_from_a_path() {
        assert_eq!(guess_year("/x/cuestionarios/2026/Ciencia de datos/D3"), "2026");
        assert_eq!(guess_year("/x/2023/A6-2026-test.pdf"), "2026", "the last one wins");
        assert_eq!(guess_year("/x/123456/abc"), "");
        assert_eq!(guess_year(""), "");
    }
}
