//! «Ayuda»: the user guide, read inside the app. The text comes from `docs/guia-de-uso.md`.

use dioxus::prelude::*;

use crate::ui::guide;

/// Jumps to a heading inside the scrolling content pane. Native `#` navigation is not used: the
/// router and each webview treat it differently.
const ANCHORS_JS: &str = r##"
const root = document.querySelector('.doc-wrap');
if (root && !root.__opoAnchors) {
  root.__opoAnchors = true;
  root.addEventListener('click', (e) => {
    const a = e.target.closest(`a[href^='#']`);
    if (!a) return;
    e.preventDefault();
    document.getElementById(decodeURIComponent(a.getAttribute('href').slice(1)))?.scrollIntoView({ block: 'start' });
  });
}
"##;

#[component]
pub fn Ayuda(s: String) -> Element {
    let guide = guide::current();

    use_effect(use_reactive!(|s| {
        let target = serde_json_string(&s);
        let _ = document::eval(&format!(
            "{ANCHORS_JS}\nconst id = {target};\nif (id) setTimeout(() => document.getElementById(id)?.scrollIntoView({{ block: 'start' }}), 30); else document.querySelector('.content')?.scrollTo(0, 0);"
        ));
    }));

    rsx! {
        div { class: "doc-wrap",
            h1 { "Guía de uso" }
            p { class: "muted", "Todo lo que hace la aplicación, paso a paso. Funciona sin conexión." }
            details { class: "panel doc-toc",
                summary { "Índice" }
                ol {
                    for (id, title) in guide.toc.iter() {
                        li { a { href: "#{id}", "{title}" } }
                    }
                }
            }
            article { class: "prose doc", dangerous_inner_html: "{guide.html}" }
        }
    }
}

/// A JavaScript string literal for `text`.
fn serde_json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::serde_json_string;

    #[test]
    fn js_strings_are_escaped() {
        assert_eq!(serde_json_string(""), "\"\"");
        assert_eq!(serde_json_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }
}
