//! Import screen: pick files, see exactly what would be imported, then import.

use dioxus::prelude::*;
use opotester_import::{ParsedFile, Severity, scan};
use opotester_store::{queries, questions};

use crate::app::use_store;
use crate::ui::question_card::QuestionCard;
use crate::ui::render::markdown_to_html;

/// Everything the preview screen shows, detached from the importer's own types.
#[derive(Clone, PartialEq)]
pub struct PreviewView {
    pub files: Vec<ParsedFile>,
    pub unreadable: Vec<String>,
}

impl PreviewView {
    pub fn questions(&self) -> usize {
        self.files.iter().map(|f| f.drafts.len()).sum()
    }

    pub fn errors(&self) -> usize {
        self.files.iter().map(ParsedFile::errors).sum::<usize>() + self.unreadable.len()
    }

    pub fn warnings(&self) -> usize {
        self.files.iter().map(ParsedFile::warnings).sum()
    }
}

#[derive(Clone, PartialEq)]
enum Notice {
    Done(String),
    Failed(String),
}

#[component]
pub fn Importar() -> Element {
    let store = use_store();
    let nav = use_navigator();
    let mut path = use_signal(String::new);
    let mut syllabus = use_signal(|| "tec-d3".to_string());
    let mut preview = use_signal(|| None::<PreviewView>);
    let mut open_file = use_signal(|| None::<usize>);
    let mut skip_invalid = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut notice = use_signal(|| None::<Notice>);

    let syllabi = use_resource({
        let store = store.clone();
        move || {
            let store = store.clone();
            async move { store.call(|c| queries::list_syllabi(c)).await }
        }
    });

    let analyse = move |_| {
        let target = path.read().trim().to_string();
        if target.is_empty() {
            notice.set(Some(Notice::Failed("Indica un archivo o una carpeta, o elige uno con los botones.".into())));
            return;
        }
        let syl = syllabus.read().clone();
        busy.set(true);
        notice.set(None);
        open_file.set(None);
        spawn(async move {
            let scanned = tokio::task::spawn_blocking(move || scan(std::path::Path::new(&target), &syl)).await;
            match scanned {
                Ok(Ok(p)) => {
                    let unreadable = p.unreadable.iter().map(ToString::to_string).collect();
                    if p.files.is_empty() && p.unreadable.is_empty() {
                        notice.set(Some(Notice::Failed("No hay archivos «*_preguntas.md» en esa carpeta.".into())));
                        preview.set(None);
                    } else {
                        preview.set(Some(PreviewView { files: p.files, unreadable }));
                    }
                }
                Ok(Err(e)) => {
                    notice.set(Some(Notice::Failed(format!("No se puede leer la ruta: {e}"))));
                    preview.set(None);
                }
                Err(e) => notice.set(Some(Notice::Failed(format!("El análisis se interrumpió: {e}")))),
            }
            busy.set(false);
        });
    };

    let pick = move |folder: bool| {
        move |_| {
            spawn(async move {
                if folder {
                    if let Some(dir) = crate::platform::pick_folder("Carpeta con archivos «*_preguntas.md»").await {
                        path.set(dir.display().to_string());
                    }
                    return;
                }
                // Several files: they land in one folder (on Android, a fresh cache folder), so the
                // whole selection is analysed as one batch.
                let files = crate::platform::pick_files("Archivos de preguntas", "Markdown", &["md", "markdown", "txt"], crate::platform::IS_MOBILE).await;
                match files.as_slice() {
                    [] => {}
                    [one] => path.set(one.path.display().to_string()),
                    [first, ..] => {
                        if let Some(dir) = first.path.parent() {
                            path.set(dir.display().to_string());
                        }
                    }
                }
            });
        }
    };

    let run_import = {
        let store = store.clone();
        move |_| {
            let Some(view) = preview.read().clone() else { return };
            if view.errors() > 0 && !skip_invalid() {
                return;
            }
            let drafts: Vec<_> = view.files.iter().flat_map(|f| f.drafts.iter().cloned()).collect();
            let store = store.clone();
            busy.set(true);
            spawn(async move {
                match store.call(move |c| questions::upsert_questions(c, &drafts)).await {
                    Ok(s) => notice.set(Some(Notice::Done(format!(
                        "Importación terminada: {} nuevas, {} actualizadas, {} sin cambios.",
                        s.inserted, s.updated, s.unchanged
                    )))),
                    Err(e) => notice.set(Some(Notice::Failed(format!("No se importó nada: {e}")))),
                }
                busy.set(false);
            });
        }
    };

    let view = preview.read().clone();
    rsx! {
        nav { class: "tabs", role: "tablist",
            button { class: "tab on", r#type: "button", role: "tab", "aria-selected": "true", "Preguntas (Markdown)" }
            button { class: "tab", r#type: "button", role: "tab", "aria-selected": "false", onclick: move |_| { nav.push(crate::app::Route::ImportarExamen {}); }, "Examen oficial (PDF)" }
        }
        header { class: "page-head",
            h1 { "Importar preguntas" }
            p { class: "muted",
                if crate::platform::CAN_PICK_FOLDER {
                    "Elige un archivo o una carpeta de archivos «NN_tema_preguntas.md». Verás qué se va a importar antes de escribir nada."
                } else {
                    "Elige uno o varios archivos «NN_tema_preguntas.md». Verás qué se va a importar antes de escribir nada."
                }
            }
            p { class: "muted",
                Link { to: crate::app::Route::Ayuda { s: crate::ui::guide::SECTION_MARKDOWN_FORMAT.to_string() }, "Formato de los archivos de preguntas (guía de uso)" }
            }
        }

        section { class: "panel",
            div { class: "row",
                input {
                    class: "input grow",
                    r#type: "text",
                    placeholder: if crate::platform::CAN_PICK_FOLDER { "/ruta/a/la/carpeta o archivo.md" } else { "Archivos elegidos" },
                    value: "{path}",
                    oninput: move |e| path.set(e.value()),
                }
                if crate::platform::CAN_PICK_FOLDER {
                    button { class: "btn", r#type: "button", onclick: pick(true), "Elegir carpeta…" }
                    button { class: "btn", r#type: "button", onclick: pick(false), "Elegir archivo…" }
                } else {
                    button { class: "btn", r#type: "button", onclick: pick(false), "Elegir archivos…" }
                }
            }
            label { class: "field inline",
                span { class: "field-label", "Los números de tema de los nombres de archivo corresponden al temario" }
                select {
                    value: "{syllabus}",
                    onchange: move |e| syllabus.set(e.value()),
                    match &*syllabi.read_unchecked() {
                        Some(Ok(list)) => rsx! {
                            for (id, name) in list.iter() {
                                option { key: "{id}", value: "{id}", selected: *id == syllabus(), "{name}" }
                            }
                        },
                        _ => rsx! { option { value: "tec-d3", "Tecnólogos OPI · D3" } },
                    }
                }
            }
            div { class: "row",
                button { class: "btn primary", r#type: "button", disabled: busy(), onclick: analyse, if busy() { "Trabajando…" } else { "Analizar" } }
            }
        }

        if let Some(n) = notice() {
            match n {
                Notice::Done(m) => rsx! { div { class: "banner ok", role: "status", "{m}" Link { class: "inline-link", to: crate::app::Route::Home {}, "Ver el banco" } } },
                Notice::Failed(m) => rsx! { div { class: "banner error", role: "alert", "{m}" } },
            }
        }

        if let Some(view) = view {
            PreviewPanel {
                view: view.clone(),
                open: open_file(),
                on_open: move |i: Option<usize>| open_file.set(i),
            }
            section { class: "panel",
                if view.errors() > 0 {
                    label { class: "check",
                        input { r#type: "checkbox", checked: skip_invalid(), onchange: move |e| skip_invalid.set(e.checked()) }
                        "Importar las preguntas válidas aunque haya errores (las que tienen error se omiten)"
                    }
                }
                div { class: "row",
                    button {
                        class: "btn primary",
                        r#type: "button",
                        disabled: busy() || view.questions() == 0 || (view.errors() > 0 && !skip_invalid()),
                        onclick: run_import,
                        "Importar {view.questions()} preguntas"
                    }
                    if view.errors() > 0 && !skip_invalid() {
                        span { class: "muted", "Corrige los errores en los archivos y vuelve a analizar, o marca la casilla." }
                    }
                }
            }
        }
    }
}

#[component]
pub fn PreviewPanel(view: PreviewView, open: Option<usize>, on_open: EventHandler<Option<usize>>) -> Element {
    let opened = use_memo(use_reactive!(|view, open| {
        open.and_then(|i| view.files.get(i).cloned()).map(|f| {
            f.drafts
                .iter()
                .map(|d| {
                    (
                        d.number,
                        markdown_to_html(&d.stem),
                        d.options.iter().map(|o| markdown_to_html(o)).collect::<Vec<_>>(),
                        d.correct,
                        d.explanation.as_deref().map(markdown_to_html),
                    )
                })
                .collect::<Vec<_>>()
        })
    }));

    rsx! {
        section { class: "panel",
            h2 { "Qué se va a importar" }
            div { class: "chips",
                span { class: "chip", strong { "{view.files.len()}" } " archivos" }
                span { class: "chip", strong { "{view.questions()}" } " preguntas" }
                span { class: if view.warnings() > 0 { "chip warn" } else { "chip" }, strong { "{view.warnings()}" } " avisos" }
                span { class: if view.errors() > 0 { "chip bad" } else { "chip" }, strong { "{view.errors()}" } " errores" }
            }
            if !view.unreadable.is_empty() {
                div { class: "banner error", role: "alert",
                    for m in view.unreadable.iter() { p { key: "{m}", "{m}" } }
                }
            }
            table { class: "table files",
                thead { tr { th { "Archivo" } th { "Tema" } th { "Formato" } th { "Preguntas" } th { "Avisos" } th { "Errores" } th {} } }
                tbody {
                    for (i, f) in view.files.iter().enumerate() {
                        tr { key: "{f.file}", class: if open == Some(i) { "open" } else { "" },
                            td { class: "file-name", "{f.file}" }
                            td { match f.topic { Some(t) => rsx! { "{t}" }, None => rsx! { "—" } } }
                            td { match f.format {
                                opotester_import::Format::KeyedParagraphs => "A",
                                opotester_import::Format::Marked => "B",
                                opotester_import::Format::Unknown => "?",
                            } }
                            td { "{f.drafts.len()}" }
                            td { class: if f.warnings() > 0 { "warn-text" } else { "" }, "{f.warnings()}" }
                            td { class: if f.errors() > 0 { "bad-text" } else { "" }, "{f.errors()}" }
                            td { class: "right",
                                if !f.drafts.is_empty() {
                                    button {
                                        class: "btn small",
                                        r#type: "button",
                                        onclick: { let target = if open == Some(i) { None } else { Some(i) }; move |_| on_open.call(target) },
                                        if open == Some(i) { "Ocultar" } else { "Ver preguntas" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            ProblemList { files: view.files.clone() }
        }

        if let Some(cards) = opened() {
            for (number, stem, options, correct, explanation) in cards {
                div { key: "{number}",
                    QuestionCard {
                        number,
                        stem,
                        struck: vec![false; options.len()],
                        options,
                        selected: None,
                        correct: Some(correct),
                        on_select: |_| {},
                        on_strike: |_| {},
                    }
                    if let Some(html) = explanation {
                        div { class: "q-explanation prose", dangerous_inner_html: "{html}" }
                    }
                }
            }
        }
    }
}

#[component]
fn ProblemList(files: Vec<ParsedFile>) -> Element {
    let total: usize = files.iter().map(|f| f.problems.len()).sum();
    if total == 0 {
        return rsx! {};
    }
    rsx! {
        h3 { "Avisos y errores" }
        ul { class: "problems",
            for f in files.iter() {
                for (k, p) in f.problems.iter().enumerate() {
                    li { key: "{f.file}-{k}", class: if p.severity == Severity::Error { "problem error" } else { "problem warning" },
                        span { class: "problem-level", if p.severity == Severity::Error { "error" } else { "aviso" } }
                        span { class: "problem-where", "{p.file}", if p.line > 0 { ":{p.line}" } }
                        if let Some(q) = p.question { span { class: "problem-q", "pregunta {q}" } }
                        span { class: "problem-msg", "{p.message}" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opotester_import::parse_markdown;

    fn view() -> PreviewView {
        let ok = parse_markdown("12_contrastes_preguntas.md", "**1.** ¿Test de medias?\n\na) $t$ de Student\nb) $\\chi^2$\n\n*Respuestas 1-1: 1-a (explicación).*\n", "tec-d3");
        let bad = parse_markdown("13_mala_preguntas.md", "**1.** Sin respuesta\n\na) x\nb) y\n", "tec-d3");
        PreviewView { files: vec![ok, bad], unreadable: vec!["x.md es un archivo en la nube".into()] }
    }

    fn render(open: Option<usize>) -> String {
        fn page(open: Option<usize>) -> Element {
            rsx! { PreviewPanel { view: view(), open, on_open: |_| {} } }
        }
        let mut dom = VirtualDom::new_with_props(page, open);
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn counts_files_and_problems() {
        let v = view();
        assert_eq!((v.questions(), v.errors(), v.warnings()), (1, 2, 0), "one parse error + one unreadable file");
        let html = render(None);
        assert!(html.contains("12_contrastes_preguntas.md") && html.contains("13_mala_preguntas.md"));
        assert!(html.contains("no tiene respuesta"), "{html}");
        assert!(html.contains("archivo en la nube"));
        assert!(html.contains("Ver preguntas"));
        assert!(!html.contains("q-card"), "nothing is expanded by default");
    }

    #[test]
    fn expanding_a_file_shows_its_questions_with_the_key_and_math() {
        let html = render(Some(0));
        assert!(html.contains("q-card"), "{html}");
        assert!(html.contains("<math"), "math is rendered");
        assert!(html.contains("q-option correct"), "the correct option is marked");
        assert!(html.contains("explicación"), "the explanation is shown");
        assert!(html.contains("Ocultar"));
    }
}
