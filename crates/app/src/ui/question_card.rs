//! One question: stem, lettered options, selection and strike-out.
//!
//! Stateless on purpose: the screens own the answers and pass them down, so this card is reused
//! unchanged by exam mode, practice mode, the results review and the import preview.
//! Indices are positions **as displayed** (options may be shuffled).

use dioxus::prelude::*;

pub fn letter(index: usize) -> char {
    (b'a' + index as u8) as char
}

#[component]
pub fn QuestionCard(
    number: u32,
    /// Stem as HTML (already rendered by `render::markdown_to_html`).
    stem: String,
    /// Options as HTML, in display order.
    options: Vec<String>,
    selected: Option<usize>,
    /// Index of the correct option, shown in review and import previews. A selected option that
    /// is not this one is drawn as wrong.
    #[props(default)]
    correct: Option<usize>,
    /// Same length as `options`; `true` for options the user ruled out.
    struck: Vec<bool>,
    on_select: EventHandler<usize>,
    on_strike: EventHandler<usize>,
    /// The question the keyboard acts on.
    #[props(default)]
    active: bool,
    /// Doubtful mark. The flag button only appears when `show_flag` is set.
    #[props(default)]
    flagged: bool,
    #[props(default)]
    show_flag: bool,
    #[props(default)]
    on_flag: EventHandler<()>,
    /// No more changes (practice answer given, or a finished test).
    #[props(default)]
    locked: bool,
    /// Section label shown in the header, when the exam has several.
    #[props(default)]
    section: Option<String>,
) -> Element {
    let card_class = match (active, flagged) {
        (true, true) => "q-card active flagged",
        (true, false) => "q-card active",
        (false, true) => "q-card flagged",
        (false, false) => "q-card",
    };
    rsx! {
        article { class: "{card_class}", id: "q-{number}",
            header { class: "q-head",
                span { class: "q-num", "{number}" }
                if let Some(label) = section { span { class: "q-section", "{label}" } }
                if show_flag {
                    button {
                        class: if flagged { "q-flag on" } else { "q-flag" },
                        r#type: "button",
                        title: "Marcar como dudosa (F)",
                        "aria-pressed": "{flagged}",
                        onclick: move |_| on_flag.call(()),
                        "⚑ ", if flagged { "Dudosa" } else { "Marcar" }
                    }
                }
            }
            div { class: "q-stem prose", dangerous_inner_html: "{stem}" }
            ul { class: "q-options", role: "radiogroup", "aria-label": "Alternativas de la pregunta {number}",
                for (i, html) in options.iter().enumerate() {
                    {
                        let is_selected = selected == Some(i);
                        let is_struck = struck.get(i).copied().unwrap_or(false);
                        let mut class = String::from("q-option");
                        if is_selected { class.push_str(" selected"); }
                        if correct == Some(i) { class.push_str(" correct"); }
                        if is_selected && correct.is_some() && correct != Some(i) { class.push_str(" wrong"); }
                        if is_struck && !is_selected { class.push_str(" struck"); }
                        let name = letter(i).to_ascii_uppercase();
                        rsx! {
                            li {
                                key: "{i}",
                                class: "{class}",
                                role: "radio",
                                tabindex: "0",
                                "aria-checked": "{is_selected}",
                                onclick: move |_| if !locked { on_select.call(i) },
                                onkeydown: move |e| {
                                    if !locked && (e.key() == Key::Enter || e.key() == Key::Character(" ".into())) {
                                        e.prevent_default();
                                        on_select.call(i);
                                    }
                                },
                                span { class: "q-letter", "{name}" }
                                div { class: "q-text prose", dangerous_inner_html: "{html}" }
                                if !locked {
                                    button {
                                        class: "q-strike",
                                        r#type: "button",
                                        title: if is_struck { "Recuperar esta alternativa (X + número)" } else { "Descartar esta alternativa (X + número)" },
                                        "aria-label": if is_struck { "Recuperar alternativa {name}" } else { "Descartar alternativa {name}" },
                                        onclick: move |e| {
                                            e.stop_propagation();
                                            on_strike.call(i);
                                        },
                                        if is_struck { "↺" } else { "✕" }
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
