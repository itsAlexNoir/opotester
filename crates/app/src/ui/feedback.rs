//! What appears under a question once the answer is known: verdict, explanation, source and the
//! «report a problem» form. Shared by practice mode and the results review.

use dioxus::prelude::*;
use opotester_store::review;

use crate::app::use_store;
use crate::ui::question_card::letter;
use crate::ui::render::RenderedQuestion;

#[component]
pub fn Feedback(
    question_id: i64,
    rendered: RenderedQuestion,
    /// `None` when left blank.
    answered_correctly: Option<bool>,
    /// Letter of the right option as displayed.
    correct_display: usize,
) -> Element {
    let verdict = match answered_correctly {
        Some(true) => ("ok", "Correcta".to_string()),
        Some(false) => ("bad", format!("Incorrecta · la respuesta es la {}", letter(correct_display).to_ascii_uppercase())),
        None => ("blank", format!("Sin responder · la respuesta es la {}", letter(correct_display).to_ascii_uppercase())),
    };
    rsx! {
        div { class: "q-feedback {verdict.0}",
            p { class: "q-verdict", "{verdict.1}" }
            if let Some(html) = &rendered.explanation {
                div { class: "prose", dangerous_inner_html: "{html}" }
            } else {
                p { class: "muted", "Esta pregunta no tiene explicación." }
            }
            p { class: "q-source",
                "Fuente: {rendered.source}"
                if let Some(r) = &rendered.reference { " · " span { class: "prose inline", dangerous_inner_html: "{r}" } }
            }
            IssueForm { question_id }
        }
    }
}

#[component]
fn IssueForm(question_id: i64) -> Element {
    let store = use_store();
    let mut open = use_signal(|| false);
    let mut note = use_signal(String::new);
    let mut state = use_signal(|| None::<Result<(), String>>);

    let send = move |_| {
        let text = note.read().trim().to_string();
        if text.is_empty() {
            return;
        }
        let store = store.clone();
        spawn(async move {
            let result = store.call(move |c| review::add_issue(c, question_id, &text)).await.map_err(|e| e.to_string());
            if result.is_ok() {
                note.set(String::new());
                open.set(false);
            }
            state.set(Some(result));
        });
    };

    rsx! {
        div { class: "issue",
            if let Some(Ok(())) = state() { span { class: "muted", "Anotado: lo verás en Repaso → Problemas. " } }
            if let Some(Err(e)) = state() { span { class: "bad-text", "No se pudo guardar: {e} " } }
            if open() {
                textarea {
                    class: "input",
                    rows: "2",
                    placeholder: "¿Qué falla? (la clave, el enunciado, una opción…)",
                    value: "{note}",
                    oninput: move |e| note.set(e.value()),
                }
                div { class: "row",
                    button { class: "btn small primary", r#type: "button", disabled: note.read().trim().is_empty(), onclick: send, "Guardar aviso" }
                    button { class: "btn small", r#type: "button", onclick: move |_| open.set(false), "Cancelar" }
                }
            } else {
                button { class: "btn small", r#type: "button", onclick: move |_| { state.set(None); open.set(true) }, "Reportar un problema" }
            }
        }
    }
}
