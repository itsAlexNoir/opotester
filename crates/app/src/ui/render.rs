//! Markdown (with `$…$` math) → HTML with MathML. Pure and cheap to test.
//!
//! Questions and explanations are rendered once when a test is built and the HTML is reused for
//! every redraw, so scrolling never re-parses anything.

use opotester_store::questions::StoredQuestion;
use pulldown_cmark::{Event, Options, Parser, html};
use pulldown_latex::{RenderConfig, Storage, config::DisplayMode, mathml::push_mathml};
use pulldown_latex::Parser as LatexParser;

/// A question ready to draw: every piece already converted to HTML.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderedQuestion {
    pub stem: String,
    /// In the question's original option order.
    pub options: Vec<String>,
    pub explanation: Option<String>,
    pub reference: Option<String>,
    pub source: String,
}

pub fn render_question(q: &StoredQuestion) -> RenderedQuestion {
    RenderedQuestion {
        stem: markdown_to_html(&q.stem),
        options: q.options.iter().map(|o| markdown_to_html(o)).collect(),
        explanation: q.explanation.as_deref().map(markdown_to_html),
        reference: q.reference.as_deref().map(markdown_to_html),
        source: q.source.clone(),
    }
}

/// Renders Markdown to HTML. Raw HTML in the source is shown as text, never executed.
pub fn markdown_to_html(src: &str) -> String {
    let options = Options::ENABLE_MATH | Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let events = Parser::new_ext(src, options).map(|event| match event {
        Event::InlineMath(tex) => Event::InlineHtml(math_to_html(&tex, false).into()),
        Event::DisplayMath(tex) => Event::Html(math_to_html(&tex, true).into()),
        // Anything the author typed as HTML becomes literal text.
        Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
        other => other,
    });
    let mut out = String::with_capacity(src.len() * 2);
    // `map` sees each original event once, so the math HTML produced above is never re-escaped.
    html::push_html(&mut out, events);
    out
}

/// Markdown reduced to one line of plain text, for lists: no `*`, `` ` `` or `$` markers, line
/// breaks as spaces, formulas as their LaTeX source, cut at `max` characters with an ellipsis.
pub fn plain_text(src: &str, max: usize) -> String {
    let options = Options::ENABLE_MATH | Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut out = String::new();
    for event in Parser::new_ext(src, options) {
        match event {
            Event::Text(t) | Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) | Event::Html(t) | Event::InlineHtml(t) => out.push_str(&t),
            Event::SoftBreak | Event::HardBreak | Event::End(pulldown_cmark::TagEnd::Paragraph) => out.push(' '),
            _ => {}
        }
    }
    let flat = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > max { format!("{}…", flat.chars().take(max).collect::<String>().trim_end()) } else { flat }
}

/// LaTeX → MathML, or the source in a `<code>` span if it does not parse (never an error).
pub fn math_to_html(tex: &str, display: bool) -> String {
    let storage = Storage::new();
    if LatexParser::new(tex, &storage).any(|e| e.is_err()) {
        return fallback(tex, display);
    }
    let storage = Storage::new();
    let config = RenderConfig {
        display_mode: if display { DisplayMode::Block } else { DisplayMode::Inline },
        annotation: None,
        ..RenderConfig::default()
    };
    let mut mathml = String::new();
    match push_mathml(&mut mathml, LatexParser::new(tex, &storage), config) {
        Ok(()) => mathml,
        Err(_) => fallback(tex, display),
    }
}

fn fallback(tex: &str, display: bool) -> String {
    let class = if display { "math-fallback math-block" } else { "math-fallback" };
    format!("<code class=\"{class}\">{}</code>", escape(tex))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    #[test]
    fn plain_text_drops_markdown_markers_and_flattens_lines() {
        use super::plain_text;
        assert_eq!(plain_text("Según *The Turing Way*, un resultado es **replicable** cuando:", 200), "Según The Turing Way, un resultado es replicable cuando:");
        assert_eq!(plain_text("En `scipy.integrate.solve_ivp`, el método `BDF`", 200), "En scipy.integrate.solve_ivp, el método BDF");
        assert_eq!(plain_text("Valor de $x^2$ si $x=2$\n\nsegunda línea", 200), "Valor de x^2 si x=2 segunda línea");
        assert_eq!(plain_text("  mucho   espacio  ", 200), "mucho espacio");
        assert_eq!(plain_text("abcdefghij", 5), "abcde…");
        assert_eq!(plain_text("", 5), "");
    }

    use super::*;

    #[test]
    fn inline_math_becomes_inline_mathml() {
        let html = markdown_to_html(r"Euler: $y_{n+1} = y_n + h f$ fin.");
        assert!(html.contains(r#"<math display="inline""#), "{html}");
        assert!(html.contains("<msub>"), "{html}");
        assert!(html.starts_with("<p>Euler: "), "{html}");
    }

    #[test]
    fn display_math_becomes_block_mathml() {
        let html = markdown_to_html("$$\\frac{h}{3}\\left[f_0 + 4 f_1 + f_2\\right]$$");
        assert!(html.contains(r#"<math display="block""#), "{html}");
        assert!(html.contains("<mfrac>"), "{html}");
    }

    #[test]
    fn arrows_from_the_question_files_render() {
        // The own bank writes `$\to$`, `$O(n+m)$` and `$C^{(2)}$`.
        for tex in [r"\to", "O(n+m)", "C^{(2)}", r"\sum_k k(k-2)p_k=0", r"\alpha \le \beta"] {
            let html = math_to_html(tex, false);
            assert!(html.starts_with("<math"), "{tex} → {html}");
        }
    }

    #[test]
    fn unknown_commands_fall_back_to_the_source() {
        let html = math_to_html(r"\notacommand{x}", false);
        assert_eq!(html, r#"<code class="math-fallback">\notacommand{x}</code>"#);
        assert!(markdown_to_html(r"a $\notacommand{x}$ b").contains("math-fallback"));
    }

    #[test]
    fn fallback_escapes_html() {
        let html = math_to_html(r"\bad{<script>}", true);
        assert!(!html.contains("<script>"), "{html}");
        assert!(html.contains("math-block"));
    }

    #[test]
    fn raw_html_in_the_source_is_not_executed() {
        let html = markdown_to_html("Hola <script>alert(1)</script> y <b>negrita</b>\n\n<div onclick=x>caja</div>");
        assert!(!html.contains("<script>") && !html.contains("<b>") && !html.contains("<div"), "{html}");
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn plain_markdown_still_works() {
        let html = markdown_to_html("**negrita** y `código`\n\n- uno\n- dos");
        assert!(html.contains("<strong>negrita</strong>") && html.contains("<code>código</code>") && html.contains("<li>uno</li>"));
    }

    #[test]
    fn dollar_amounts_are_not_math() {
        // A lone `$` must not swallow the paragraph.
        let html = markdown_to_html("Cuesta 5 $ y 7 € hoy");
        assert!(!html.contains("<math"), "{html}");
    }
}
