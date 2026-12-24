//! «Banco»: browse, search, correct, retag, retire and export the question bank.

use std::collections::HashSet;

use dioxus::prelude::*;
use opotester_core::{ExamProfile, Syllabus};
use opotester_store::bank::{self, BankFilter, BankPage, BankState, QuestionEdit, TagMode};
use opotester_store::{backup, export, queries, questions, review};

use crate::app::{Profiles, use_store};
use crate::clock::{now_ms, stamp};
use crate::ui::render::{markdown_to_html, plain_text};

const PAGE: usize = 40;

#[derive(Clone, PartialEq)]
enum Notice {
    Ok(String),
    Err(String),
}

#[component]
pub fn Banco() -> Element {
    let profiles = use_context::<Profiles>();
    let Some(profile) = profiles.current() else { return rsx! { p { class: "muted", "Cargando…" } } };
    rsx! { BankView { key: "{profile.id}", profile } }
}

fn state_key(s: BankState) -> &'static str {
    match s {
        BankState::Any => "any",
        BankState::Failed => "failed",
        BankState::Flagged => "flagged",
        BankState::Unseen => "unseen",
        BankState::Retired => "retired",
        BankState::WithIssues => "issues",
        BankState::Untagged => "untagged",
    }
}

fn state_from(s: &str) -> BankState {
    match s {
        "failed" => BankState::Failed,
        "flagged" => BankState::Flagged,
        "unseen" => BankState::Unseen,
        "retired" => BankState::Retired,
        "issues" => BankState::WithIssues,
        "untagged" => BankState::Untagged,
        _ => BankState::Any,
    }
}

#[component]
fn BankView(profile: ExamProfile) -> Element {
    let store = use_store();
    let mut text = use_signal(String::new);
    let mut topic = use_signal(|| None::<u32>);
    let mut source = use_signal(|| None::<String>);
    let mut state = use_signal(|| BankState::Any);
    let mut page = use_signal(|| 0usize);
    let mut open = use_signal(|| None::<i64>);
    let mut checked = use_signal(HashSet::<i64>::new);
    let mut bulk_topic = use_signal(|| None::<u32>);
    let mut notice = use_signal(|| None::<Notice>);
    let mut pending_restore = use_signal(|| None::<(std::path::PathBuf, backup::BackupInfo)>);
    // Bumped after every change so the list is read again.
    let mut version = use_signal(|| 0u32);
    let syllabus_id = profile.syllabus.clone();

    let meta = use_resource({
        let (store, id) = (store.clone(), syllabus_id.clone());
        move || {
            let (store, id) = (store.clone(), id.clone());
            let _ = version();
            async move { store.call(move |c| Ok((queries::get_syllabus(c, &id)?, bank::list_sources(c)?, questions::question_count(c)?))).await }
        }
    });
    let list = use_resource({
        let (store, id) = (store.clone(), syllabus_id.clone());
        move || {
            let filter = BankFilter { text: text(), topic: topic(), source: source(), state: state(), syllabus: id.clone() };
            let (store, offset) = (store.clone(), page() * PAGE);
            let _ = version();
            async move { store.call(move |c| bank::search_bank(c, &filter, PAGE, offset)).await }
        }
    });

    let (syllabus, sources, active): (Option<Syllabus>, Vec<(String, u32)>, i64) = match &*meta.read_unchecked() {
        Some(Ok((s, src, n))) => (s.clone(), src.clone(), *n),
        _ => (None, vec![], 0),
    };
    let result: Option<BankPage> = match &*list.read_unchecked() {
        Some(Ok(p)) => Some(p.clone()),
        _ => None,
    };
    let total = result.as_ref().map_or(0, |p| p.total);
    let pages = total.div_ceil(PAGE).max(1);

    let save_as = {
        let store = store.clone();
        move |kind: &'static str| {
            let store = store.clone();
            spawn(async move {
                let (name, ext) = match kind {
                    "bank-json" => ("banco-opotester.json", "json"),
                    "bank-csv" => ("banco-opotester.csv", "csv"),
                    _ => ("resultados-opotester.csv", "csv"),
                };
                let store = store.clone();
                let Some(outcome) = crate::platform::save_with(name, ext, ext, || async move {
                    store
                        .call(move |c| match kind {
                            "bank-json" => export::bank_json(c),
                            "bank-csv" => export::bank_csv(c),
                            _ => export::results_csv(c),
                        })
                        .await
                        .map(String::into_bytes)
                        .map_err(|e| e.to_string())
                })
                .await
                else {
                    return;
                };
                notice.set(Some(match outcome {
                    Ok(m) => Notice::Ok(m),
                    Err(e) => Notice::Err(format!("No se pudo guardar: {e}")),
                }));
            });
        }
    };
    let import_json = {
        let store = store.clone();
        move |_| {
            let store = store.clone();
            spawn(async move {
                let Some(file) = crate::platform::pick_files("Banco exportado (JSON)", "JSON", &["json"], false).await.into_iter().next() else { return };
                let content = match tokio::fs::read(&file.path).await {
                    Ok(bytes) => String::from_utf8(bytes),
                    Err(e) => {
                        notice.set(Some(Notice::Err(format!("No se pudo leer el archivo: {e}"))));
                        return;
                    }
                };
                let outcome = match content {
                    Ok(text) => store.call(move |c| export::import_bank_json(c, &text)).await.map_err(|e| e.to_string()),
                    Err(_) => Err("el archivo no es texto UTF-8".to_string()),
                };
                notice.set(Some(match outcome {
                    Ok(s) => {
                        version += 1;
                        Notice::Ok(format!("Importadas: {} nuevas, {} actualizadas, {} sin cambios.", s.inserted, s.updated, s.unchanged))
                    }
                    Err(e) => Notice::Err(format!("No se importó nada: {e}")),
                }));
            });
        }
    };

    let save_backup = {
        let store = store.clone();
        move |_| {
            let store = store.clone();
            spawn(async move {
                let name = format!("opotester-{}.db", stamp(now_ms()));
                let scratch = crate::platform::cache_dir().join(format!("backup-{}.db", std::process::id()));
                let made = crate::platform::save_with(&name, "Copia de OpoTester", "db", move || async move {
                    let tmp = scratch.clone();
                    store.call(move |c| backup::backup_to(c, &tmp)).await.map_err(|e| e.to_string())?;
                    let bytes = tokio::fs::read(&scratch).await.map_err(|e| e.to_string());
                    let _ = tokio::fs::remove_file(&scratch).await;
                    bytes
                })
                .await;
                match made {
                    None => {}
                    Some(Ok(msg)) => notice.set(Some(Notice::Ok(format!("Copia completa. {msg}")))),
                    Some(Err(e)) => notice.set(Some(Notice::Err(format!("No se pudo guardar la copia: {e}")))),
                }
            });
        }
    };
    let choose_backup = move |_| {
        spawn(async move {
            let Some(file) = crate::platform::pick_files("Copia de seguridad de OpoTester", "Copia de OpoTester", &["db"], false).await.into_iter().next() else { return };
            let path = file.path;
            let probe = path.clone();
            match tokio::task::spawn_blocking(move || backup::inspect(&probe)).await {
                Ok(Ok(info)) => pending_restore.set(Some((path, info))),
                Ok(Err(e)) => notice.set(Some(Notice::Err(e.to_string()))),
                Err(e) => notice.set(Some(Notice::Err(e.to_string()))),
            }
        });
    };
    let restore = {
        let store = store.clone();
        move |_| {
            let Some((path, _)) = pending_restore.read().clone() else { return };
            let store = store.clone();
            spawn(async move {
                let stamp = stamp(now_ms());
                match store.call(move |c| backup::restore_from(c, &path, &stamp)).await {
                    Ok(saved) => {
                        pending_restore.set(None);
                        checked.write().clear();
                        open.set(None);
                        version += 1;
                        let kept = saved.map_or(String::new(), |p| format!(" Lo que tenías antes está en {}.", p.display()));
                        notice.set(Some(Notice::Ok(format!("Copia restaurada.{kept}"))));
                    }
                    Err(e) => {
                        pending_restore.set(None);
                        notice.set(Some(Notice::Err(format!("No se restauró nada: {e}"))));
                    }
                }
            });
        }
    };

    let bulk = {
        let (store, id) = (store.clone(), syllabus_id.clone());
        use_callback(move |action: &'static str| {
            let ids: Vec<i64> = checked.read().iter().copied().collect();
            if ids.is_empty() {
                return;
            }
            let (store, id, tag) = (store.clone(), id.clone(), bulk_topic());
            spawn(async move {
                let done = store
                    .call(move |c| match action {
                        "add" | "replace" => match tag {
                            Some(t) => bank::set_topics(c, &ids, &id, &[t], if action == "add" { TagMode::Add } else { TagMode::Replace }),
                            None => Err(opotester_store::Error::Invalid("Elige primero el tema.".into())),
                        },
                        "retire" => bank::set_retired(c, &ids, true),
                        _ => bank::set_retired(c, &ids, false),
                    })
                    .await;
                match done {
                    Ok(()) => {
                        checked.write().clear();
                        version += 1;
                        notice.set(Some(Notice::Ok("Hecho.".into())));
                    }
                    Err(e) => notice.set(Some(Notice::Err(e.to_string()))),
                }
            });
        })
    };

    rsx! {
        header { class: "page-head",
            h1 { "Banco de preguntas" }
            p { class: "muted", "{active} preguntas activas. Busca, corrige, cambia de tema o retira las que no valgan." }
        }

        if let Some(n) = notice() {
            match n {
                Notice::Ok(m) => rsx! { div { class: "banner ok", role: "status", "{m}" } },
                Notice::Err(m) => rsx! { div { class: "banner error", role: "alert", "{m}" } },
            }
        }

        section { class: "panel",
            div { class: "row",
                input {
                    class: "input grow", r#type: "search", placeholder: "Buscar en enunciados, alternativas y explicaciones…", "aria-label": "Buscar",
                    value: "{text}",
                    oninput: move |e| { text.set(e.value()); page.set(0); },
                }
            }
            div { class: "form-grid",
                label { class: "field",
                    span { class: "field-label", "Tema" }
                    select {
                        onchange: move |e| { topic.set(e.value().parse().ok()); page.set(0); },
                        option { value: "", selected: topic().is_none(), "Todos" }
                        if let Some(s) = &syllabus {
                            for t in s.topics() { option { key: "{t.number}", value: "{t.number}", selected: topic() == Some(t.number), "{t.number}. {t.title}" } }
                        }
                    }
                }
                label { class: "field",
                    span { class: "field-label", "Origen" }
                    select {
                        onchange: move |e| { let v = e.value(); source.set((!v.is_empty()).then_some(v)); page.set(0); },
                        option { value: "", selected: source().is_none(), "Todos" }
                        for (s, n) in sources.iter() { option { key: "{s}", value: "{s}", selected: source().as_deref() == Some(s.as_str()), "{s} ({n})" } }
                    }
                }
                label { class: "field",
                    span { class: "field-label", "Estado" }
                    select {
                        onchange: move |e| { state.set(state_from(&e.value())); page.set(0); },
                        for (k, label) in [("any", "Cualquiera"), ("failed", "Falladas"), ("flagged", "Marcadas como dudosas"), ("unseen", "Nunca vistas"), ("issues", "Con problema abierto"), ("untagged", "Sin tema"), ("retired", "Retiradas")] {
                            option { key: "{k}", value: "{k}", selected: state_key(state()) == k, "{label}" }
                        }
                    }
                }
            }
        }

        if !checked.read().is_empty() {
            section { class: "panel bulk", role: "region", "aria-label": "Acciones sobre las seleccionadas",
                strong { "{checked.read().len()} seleccionadas" }
                select {
                    "aria-label": "Tema para las seleccionadas",
                    onchange: move |e| bulk_topic.set(e.value().parse().ok()),
                    option { value: "", selected: bulk_topic().is_none(), "Elige un tema…" }
                    if let Some(s) = &syllabus {
                        for t in s.topics() { option { key: "{t.number}", value: "{t.number}", "{t.number}. {t.title}" } }
                    }
                }
                button { class: "btn", r#type: "button", onclick: move |_| bulk.call("add"), "Añadir tema" }
                button { class: "btn", r#type: "button", onclick: move |_| bulk.call("replace"), "Poner solo este tema" }
                button { class: "btn", r#type: "button", onclick: move |_| bulk.call("retire"), "Retirar" }
                button { class: "btn", r#type: "button", onclick: move |_| bulk.call("restore"), "Restaurar" }
                button { class: "btn", r#type: "button", onclick: move |_| checked.write().clear(), "Quitar selección" }
            }
        }

        section { class: "panel",
            match &result {
                None => rsx! { p { class: "muted", "Buscando…" } },
                Some(p) if p.rows.is_empty() && active == 0 && source().is_none() && topic().is_none() && text().is_empty() && state() == BankState::Any => rsx! {
                    p { class: "muted",
                        "El banco está vacío. "
                        Link { class: "inline-link", to: crate::app::Route::Importar {}, "Importa tus preguntas" }
                        ", un examen oficial en PDF o "
                        "restaura una copia completa (abajo)."
                    }
                },
                Some(p) if p.rows.is_empty() => rsx! { p { class: "muted", "Ninguna pregunta cumple estos filtros." } },
                Some(p) => rsx! {
                    p { class: "muted", "{total} preguntas · página {page() + 1} de {pages}" }
                    ul { class: "bank-list",
                        for r in p.rows.iter() {
                            {
                                let id = r.id;
                                let is_open = open() == Some(id);
                                let stem = plain_text(&r.stem, 140);
                                let is_checked = checked.read().contains(&id);
                                rsx! {
                                    li { key: "{id}", class: if r.retired { "bank-row retired" } else { "bank-row" },
                                        div { class: "bank-line",
                                            input {
                                                r#type: "checkbox", "aria-label": "Seleccionar la pregunta {id}", checked: is_checked,
                                                onchange: move |e| { if e.checked() { checked.write().insert(id); } else { checked.write().remove(&id); } },
                                            }
                                            button { class: "bank-open", r#type: "button", "aria-expanded": "{is_open}", onclick: move |_| open.set(if is_open { None } else { Some(id) }),
                                                span { class: "bank-id", "#{id}" }
                                                span { class: "bank-stem", "{stem}" }
                                            }
                                            span { class: "bank-tags",
                                                if r.retired { span { class: "tag annulled", "retirada" } }
                                                if r.failed { span { class: "tag", "fallada" } }
                                                if r.open_issues > 0 { span { class: "tag", "{r.open_issues} problema(s)" } }
                                                if r.topics.is_empty() { span { class: "tag", "sin tema" } } else { span { class: "tag", "tema {r.topics.iter().map(u32::to_string).collect::<Vec<_>>().join(\", \")}" } }
                                            }
                                        }
                                        if is_open {
                                            Editor { key: "{id}", id, syllabus: syllabus.clone(), on_changed: move |m: Notice| { notice.set(Some(m)); version += 1; }, on_deleted: move |_| { open.set(None); version += 1; } }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "row pager",
                        button { class: "btn", r#type: "button", disabled: page() == 0, onclick: move |_| page -= 1, "← Anterior" }
                        button { class: "btn", r#type: "button", disabled: page() + 1 >= pages, onclick: move |_| page += 1, "Siguiente →" }
                    }
                },
            }
        }

        section { class: "panel",
            h2 { "Copia de seguridad y exportación" }
            p { class: "muted", "El JSON guarda todo el banco (preguntas, claves, explicaciones, temas) y se puede volver a importar. El CSV se abre en una hoja de cálculo." }
            div { class: "row",
                button { class: "btn", r#type: "button", onclick: { let s = save_as.clone(); move |_| s("bank-json") }, "Exportar banco (JSON)" }
                button { class: "btn", r#type: "button", onclick: { let s = save_as.clone(); move |_| s("bank-csv") }, "Exportar banco (CSV)" }
                button { class: "btn", r#type: "button", onclick: { let s = save_as.clone(); move |_| s("results-csv") }, "Exportar resultados (CSV)" }
                button { class: "btn", r#type: "button", onclick: import_json, "Importar banco (JSON)…" }
            }
            h3 { "Copia completa" }
            p { class: "muted",
                Link { to: crate::app::Route::Ayuda { s: crate::ui::guide::SECTION_BACKUPS.to_string() }, "Cómo guardar y restaurar copias (guía de uso)" }
            }
            p { class: "muted", "Un solo archivo con todo: banco, exámenes, tests hechos, repaso y ajustes. Guárdalo de vez en cuando (por ejemplo, en una carpeta sincronizada en la nube) y restáuralo en otro ordenador o si algo sale mal." }
            div { class: "row",
                button { class: "btn", r#type: "button", onclick: save_backup, "Guardar copia completa…" }
                button { class: "btn", r#type: "button", onclick: choose_backup, "Restaurar una copia…" }
            }
            if let Some((path, info)) = pending_restore() {
                div { class: "banner warn", role: "alertdialog", "aria-label": "Confirmar restauración",
                    p { strong { "¿Restaurar esta copia?" } " {path.display()}" }
                    p { "Contiene {info.questions} preguntas, {info.tests} tests hechos y {info.exams} exámenes oficiales. Sustituirá todo lo que tienes ahora. Antes se guardará una copia de lo actual para poder deshacerlo." }
                    div { class: "row",
                        button { class: "btn primary", r#type: "button", onclick: restore, "Sí, restaurar" }
                        button { class: "btn", r#type: "button", onclick: move |_| pending_restore.set(None), "Cancelar" }
                    }
                }
            }
        }
    }
}

struct Loaded {
    q: questions::StoredQuestion,
    topics: Vec<u32>,
    retired: bool,
    issues: Vec<review::Issue>,
}

#[component]
fn Editor(id: i64, syllabus: Option<Syllabus>, on_changed: EventHandler<Notice>, on_deleted: EventHandler<()>) -> Element {
    let store = use_store();
    let syl_id = syllabus.as_ref().map(|s| s.id.clone()).unwrap_or_default();
    let loaded = use_resource({
        let store = store.clone();
        move || {
            let (store, syl) = (store.clone(), syl_id.clone());
            async move {
                store
                    .call(move |c| {
                        let Some(q) = questions::get_question(c, id)? else { return Ok(None) };
                        let topics = bank::direct_topics(c, id, &syl)?;
                        let retired = c.query_row("SELECT retired FROM question WHERE id = ?1", [id], |r| r.get::<_, bool>(0))?;
                        let issues = review::list_issues(c)?.into_iter().filter(|i| i.question_id == id).collect();
                        Ok(Some(Loaded { q, topics, retired, issues }))
                    })
                    .await
            }
        }
    });
    match &*loaded.read_unchecked() {
        None => rsx! { p { class: "muted", "Abriendo…" } },
        Some(Err(e)) => rsx! { div { class: "banner error", role: "alert", "{e}" } },
        Some(Ok(None)) => rsx! { p { class: "bad-text", "La pregunta ya no existe." } },
        Some(Ok(Some(l))) => rsx! {
            EditorForm { id, q: l.q.clone(), topics: l.topics.clone(), retired: l.retired, issues: l.issues.clone(), syllabus, on_changed, on_deleted }
        },
    }
}

#[component]
fn EditorForm(
    id: i64,
    q: questions::StoredQuestion,
    topics: Vec<u32>,
    retired: bool,
    issues: Vec<review::Issue>,
    syllabus: Option<Syllabus>,
    on_changed: EventHandler<Notice>,
    on_deleted: EventHandler<()>,
) -> Element {
    let store = use_store();
    let mut stem = use_signal(|| q.stem.clone());
    let mut options = use_signal(|| q.options.clone());
    let mut correct = use_signal(|| q.correct);
    let mut explanation = use_signal(|| q.explanation.clone().unwrap_or_default());
    let mut reference = use_signal(|| q.reference.clone().unwrap_or_default());
    let mut mine = use_signal(|| topics.clone());
    let mut error = use_signal(|| None::<String>);
    let mut confirm_delete = use_signal(|| false);
    let syl_id = syllabus.as_ref().map(|s| s.id.clone()).unwrap_or_default();

    let save = {
        let (store, syl) = (store.clone(), syl_id.clone());
        move |_| {
            let edit = QuestionEdit {
                stem: stem(),
                options: options(),
                correct: correct(),
                explanation: Some(explanation()),
                reference: Some(reference()),
            };
            let (store, syl, tags) = (store.clone(), syl.clone(), mine());
            spawn(async move {
                let done = store
                    .call(move |c| {
                        bank::update_question(c, id, &edit)?;
                        if !syl.is_empty() {
                            bank::set_topics(c, &[id], &syl, &tags, TagMode::Replace)?;
                        }
                        Ok(())
                    })
                    .await;
                match done {
                    Ok(()) => on_changed.call(Notice::Ok(format!("Pregunta #{id} guardada."))),
                    Err(e) => error.set(Some(e.to_string())),
                }
            });
        }
    };
    let toggle_retired = {
        let store = store.clone();
        move |_| {
            let store = store.clone();
            spawn(async move {
                match store.call(move |c| bank::set_retired(c, &[id], !retired)).await {
                    Ok(()) => on_changed.call(Notice::Ok(if retired { format!("Pregunta #{id} restaurada.") } else { format!("Pregunta #{id} retirada: ya no saldrá en tests.") })),
                    Err(e) => error.set(Some(e.to_string())),
                }
            });
        }
    };
    let delete = {
        let store = store.clone();
        move |_| {
            let store = store.clone();
            spawn(async move {
                match store.call(move |c| bank::delete_question(c, id)).await {
                    Ok(()) => on_deleted.call(()),
                    Err(e) => {
                        confirm_delete.set(false);
                        error.set(Some(e.to_string()));
                    }
                }
            });
        }
    };

    let preview_stem = markdown_to_html(&stem());
    let preview_options: Vec<String> = options().iter().map(|o| markdown_to_html(o)).collect();
    let preview_expl = markdown_to_html(&explanation());

    rsx! {
        div { class: "editor",
            if let Some(e) = error() { div { class: "banner error", role: "alert", "{e}" } }
            p { class: "muted small", "Origen: {q.source}" }
            div { class: "editor-grid",
                div { class: "editor-fields",
                    label { class: "field",
                        span { class: "field-label", "Enunciado (Markdown; $fórmula$ para matemáticas)" }
                        textarea { class: "input", rows: "4", value: "{stem}", oninput: move |e| stem.set(e.value()) }
                    }
                    for (i , text) in options().iter().enumerate() {
                        label { key: "{i}", class: "field option-edit",
                            span { class: "field-label",
                                input { r#type: "radio", name: "correct-{id}", checked: correct() == i, "aria-label": "Alternativa {i + 1} correcta", onchange: move |_| correct.set(i) }
                                " Alternativa {(b'A' + i as u8) as char}"
                                if correct() == i { span { class: "tag", "correcta" } }
                            }
                            input { class: "input", r#type: "text", value: "{text}", oninput: move |e| options.with_mut(|o| o[i] = e.value()) }
                        }
                    }
                    label { class: "field",
                        span { class: "field-label", "Explicación" }
                        textarea { class: "input", rows: "3", value: "{explanation}", oninput: move |e| explanation.set(e.value()) }
                    }
                    label { class: "field",
                        span { class: "field-label", "Referencia" }
                        input { class: "input", r#type: "text", value: "{reference}", oninput: move |e| reference.set(e.value()) }
                    }
                    if let Some(s) = &syllabus {
                        div { class: "field",
                            span { class: "field-label", "Temas" }
                            div { class: "chips",
                                for t in mine().iter() {
                                    {
                                        let n = *t;
                                        let title = s.topic(n).map_or(String::new(), |t| t.title.clone());
                                        rsx! {
                                            span { key: "{n}", class: "chip", title: "{title}", "{n} "
                                                button { class: "chip-x", r#type: "button", "aria-label": "Quitar el tema {n}", onclick: move |_| mine.with_mut(|m| m.retain(|x| *x != n)), "×" }
                                            }
                                        }
                                    }
                                }
                                if mine().is_empty() { span { class: "muted", "Sin tema" } }
                            }
                            select {
                                "aria-label": "Añadir tema",
                                onchange: move |e| if let Ok(n) = e.value().parse::<u32>() { mine.with_mut(|m| if !m.contains(&n) { m.push(n); m.sort_unstable(); }) },
                                option { value: "", selected: true, "Añadir tema…" }
                                for t in s.topics() { option { key: "{t.number}", value: "{t.number}", "{t.number}. {t.title}" } }
                            }
                        }
                    }
                }
                div { class: "editor-preview",
                    h3 { "Vista previa" }
                    div { class: "prose", dangerous_inner_html: "{preview_stem}" }
                    ol { class: "preview-options", type: "A",
                        for (i , html) in preview_options.iter().enumerate() {
                            li { key: "{i}", class: if correct() == i { "is-key" } else { "" }, div { class: "prose", dangerous_inner_html: "{html}" } }
                        }
                    }
                    if !explanation().trim().is_empty() { div { class: "prose explanation", dangerous_inner_html: "{preview_expl}" } }
                }
            }
            if !issues.is_empty() {
                div { class: "field",
                    span { class: "field-label", "Problemas comunicados" }
                    ul {
                        for i in issues.iter() {
                            {
                                let (issue_id, resolved, store) = (i.id, i.resolved, store.clone());
                                rsx! {
                                    li { key: "{i.id}", class: if resolved { "muted" } else { "" },
                                        "{i.note}"
                                        button { class: "btn small-btn", r#type: "button",
                                            onclick: move |_| {
                                                let store = store.clone();
                                                spawn(async move {
                                                    match store.call(move |c| review::set_issue_resolved(c, issue_id, !resolved)).await {
                                                        Ok(()) => on_changed.call(Notice::Ok("Problema actualizado.".into())),
                                                        Err(e) => error.set(Some(e.to_string())),
                                                    }
                                                });
                                            },
                                            if resolved { "Reabrir" } else { "Marcar como resuelto" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "row",
                button { class: "btn primary", r#type: "button", onclick: save, "Guardar cambios" }
                button { class: "btn", r#type: "button", onclick: toggle_retired, if retired { "Restaurar" } else { "Retirar de los tests" } }
                if confirm_delete() {
                    span { class: "bad-text", "¿Borrar para siempre?" }
                    button { class: "btn danger", r#type: "button", onclick: delete, "Sí, borrar" }
                    button { class: "btn", r#type: "button", onclick: move |_| confirm_delete.set(false), "Cancelar" }
                } else {
                    button { class: "btn", r#type: "button", onclick: move |_| confirm_delete.set(true), "Borrar…" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use opotester_store::Store;

    use super::*;
    use crate::testing::seed_bank;

    fn wrap() -> Element {
        rsx! { Editor { id: 1, syllabus: None::<Syllabus>, on_changed: |_| {}, on_deleted: |_| {} } }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_editor_shows_every_field_a_live_preview_and_the_actions() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 3);
        let mut dom = VirtualDom::new(wrap).with_root_context(store);
        dom.rebuild_in_place();
        for _ in 0..10 {
            let _ = tokio::time::timeout(Duration::from_millis(30), dom.wait_for_work()).await;
            dom.render_immediate(&mut dioxus::core::NoOpMutations);
        }
        let html = dioxus_ssr::render(&dom);
        for needle in ["Enunciado", "Alternativa A", "Alternativa D", "Explicación", "Referencia", "Vista previa", "Guardar cambios", "Retirar de los tests", "Borrar…", "Origen: own:test"] {
            assert!(html.contains(needle), "missing {needle}");
        }
        assert!(html.contains("<math"), "math in the stem is previewed as MathML");
        assert!(html.contains("<strong>siempre</strong>"), "Markdown in options is previewed");
        assert!(html.contains("correcta"), "the key is marked");
        assert!(!html.contains("¿Borrar para siempre?"), "deleting needs a second click");
    }
}
