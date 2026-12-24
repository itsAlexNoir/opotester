//! The user guide (`docs/guia-de-uso.md`) as an in-app page.
//!
//! One source file serves GitHub and the app. Passages that only make sense in one place are fenced
//! with HTML comments, which GitHub does not show:
//!
//! ```text
//! <!-- app:omit -->     only on GitHub (install steps, logo, the index)
//! <!-- app:inapp -->    only in the app
//! <!-- app:desktop -->  macOS and Windows only
//! <!-- app:mobile -->   Android only
//! <!-- /app -->         closes any of them (no nesting)
//! ```
//!
//! Everything here is pure, so it is tested without a window.

use std::collections::HashMap;
use std::sync::OnceLock;

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

pub const SOURCE: &str = include_str!("../../../../docs/guia-de-uso.md");

/// Section ids other pages link to. A test checks that each one exists.
pub const SECTION_BACKUPS: &str = "9-copias-de-seguridad";
pub const SECTION_MARKDOWN_FORMAT: &str = "31-tus-propios-archivos-de-preguntas-markdown";
pub const SECTION_OFFICIAL_EXAMS: &str = "32-un-examen-oficial-en-pdf";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    Desktop,
    Mobile,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Marker {
    Omit,
    InApp,
    Desktop,
    Mobile,
}

impl Marker {
    fn shown_on(self, platform: Platform) -> bool {
        match self {
            Marker::Omit => false,
            Marker::InApp => true,
            Marker::Desktop => platform == Platform::Desktop,
            Marker::Mobile => platform == Platform::Mobile,
        }
    }
}

enum Line {
    Open(Marker),
    Close,
    Text,
}

fn classify(line: &str) -> Line {
    match line.trim() {
        "<!-- app:omit -->" => Line::Open(Marker::Omit),
        "<!-- app:inapp -->" => Line::Open(Marker::InApp),
        "<!-- app:desktop -->" => Line::Open(Marker::Desktop),
        "<!-- app:mobile -->" => Line::Open(Marker::Mobile),
        "<!-- /app -->" => Line::Close,
        _ => Line::Text,
    }
}

/// Every opener has a closer and nothing nests. Reports the 1-based line of the first mistake.
#[cfg(test)]
pub fn check_markers(src: &str) -> Result<(), String> {
    let mut open_at: Option<usize> = None;
    for (i, line) in src.lines().enumerate() {
        match classify(line) {
            Line::Open(_) => {
                if let Some(at) = open_at {
                    return Err(format!("line {}: a marker opens inside the one from line {at}", i + 1));
                }
                open_at = Some(i + 1);
            }
            Line::Close => {
                if open_at.take().is_none() {
                    return Err(format!("line {}: `<!-- /app -->` without an opener", i + 1));
                }
            }
            Line::Text => {}
        }
    }
    match open_at {
        Some(at) => Err(format!("line {at}: marker never closed")),
        None => Ok(()),
    }
}

/// Keeps what `platform` should see and drops the marker lines themselves.
pub fn filter_for(platform: Platform, src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut current: Option<Marker> = None;
    for line in src.lines() {
        match classify(line) {
            Line::Open(m) => current = Some(m),
            Line::Close => current = None,
            Line::Text => {
                if current.is_none_or(|m| m.shown_on(platform)) {
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
    }
    out
}

/// GitHub's heading id: lower case, keep letters (accents too), digits, `-` and `_`, spaces become `-`.
pub fn slug(text: &str) -> String {
    text.trim()
        .chars()
        .filter_map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c.to_lowercase().collect::<String>())
            } else if c == ' ' {
                Some("-".to_string())
            } else {
                None
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Guide {
    pub html: String,
    /// The level-2 headings, in order: `(id, title)`.
    pub toc: Vec<(String, String)>,
}

fn level_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Markdown to HTML with an `id` on every heading. Raw HTML in the source is dropped, not shown.
pub fn render(src: &str) -> Guide {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let events: Vec<Event> = Parser::new_ext(src, options)
        .filter(|e| !matches!(e, Event::Html(_) | Event::InlineHtml(_)))
        .collect();

    let mut out_events: Vec<Event> = Vec::with_capacity(events.len() + 16);
    let mut toc = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut i = 0;
    while i < events.len() {
        if let Event::Start(Tag::Heading { level, .. }) = &events[i] {
            let level = *level;
            let end = (i + 1..events.len())
                .find(|&j| matches!(events[j], Event::End(TagEnd::Heading(_))))
                .unwrap_or(events.len() - 1);
            let mut text = String::new();
            for e in &events[i + 1..end] {
                if let Event::Text(t) | Event::Code(t) = e {
                    text.push_str(t);
                }
            }
            let base = slug(&text);
            let count = seen.entry(base.clone()).or_insert(0);
            let id = if *count == 0 { base.clone() } else { format!("{base}-{count}") };
            *count += 1;
            let n = level_number(level);
            if n == 2 {
                toc.push((id.clone(), text.trim().to_string()));
            }
            out_events.push(Event::Html(CowStr::from(format!("<h{n} id=\"{id}\">"))));
            out_events.extend(events[i + 1..end].iter().cloned());
            out_events.push(Event::Html(CowStr::from(format!("</h{n}>\n"))));
            i = end + 1;
        } else {
            out_events.push(events[i].clone());
            i += 1;
        }
    }

    let mut html_out = String::with_capacity(src.len() * 2);
    html::push_html(&mut html_out, out_events.into_iter());
    Guide { html: html_out, toc }
}

/// The guide for this platform, rendered once per run.
pub fn current() -> &'static Guide {
    static GUIDE: OnceLock<Guide> = OnceLock::new();
    GUIDE.get_or_init(|| {
        let platform = if crate::platform::IS_MOBILE { Platform::Mobile } else { Platform::Desktop };
        render(&filter_for(platform, SOURCE))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(guide: &Guide) -> Vec<String> {
        let mut found = Vec::new();
        for part in guide.html.split("id=\"").skip(1) {
            if let Some(id) = part.split('"').next() {
                found.push(id.to_string());
            }
        }
        found
    }

    fn links(html: &str) -> Vec<String> {
        html.split("href=\"#").skip(1).filter_map(|p| p.split('"').next()).map(String::from).collect()
    }

    #[test]
    fn markers_in_the_guide_are_balanced() {
        check_markers(SOURCE).unwrap();
    }

    #[test]
    fn marker_check_catches_mistakes() {
        assert!(check_markers("<!-- app:omit -->\nx\n").is_err());
        assert!(check_markers("x\n<!-- /app -->\n").is_err());
        assert!(check_markers("<!-- app:omit -->\n<!-- app:mobile -->\n<!-- /app -->\n").is_err());
        assert!(check_markers("<!-- app:omit -->\nx\n<!-- /app -->\n").is_ok());
    }

    #[test]
    fn filter_keeps_each_platform_its_own_text() {
        let src = "a\n<!-- app:omit -->\nb\n<!-- /app -->\n<!-- app:inapp -->\nc\n<!-- /app -->\n\
                   <!-- app:desktop -->\nd\n<!-- /app -->\n<!-- app:mobile -->\ne\n<!-- /app -->\nf\n";
        assert_eq!(filter_for(Platform::Desktop, src), "a\nc\nd\nf\n");
        assert_eq!(filter_for(Platform::Mobile, src), "a\nc\ne\nf\n");
    }

    #[test]
    fn slug_follows_github() {
        assert_eq!(slug("7. Las secciones de la aplicación"), "7-las-secciones-de-la-aplicación");
        assert_eq!(slug("3.1 Tus propios archivos de preguntas (Markdown)"), SECTION_MARKDOWN_FORMAT);
        assert_eq!(slug("10. Problemas frecuentes"), "10-problemas-frecuentes");
    }

    #[test]
    fn repeated_headings_get_numbered_ids() {
        let guide = render("## Uno\n\n## Uno\n\n## Uno\n");
        assert_eq!(ids(&guide), vec!["uno", "uno-1", "uno-2"]);
    }

    #[test]
    fn raw_html_is_dropped_and_headings_get_ids() {
        let guide = render("<img src=x onerror=alert(1)>\n\n# Título\n\ntexto <b>negrita</b> y <script>mal()</script>\n");
        assert!(!guide.html.contains("<img") && !guide.html.contains("<script") && !guide.html.contains("<b>"));
        assert!(guide.html.contains("<h1 id=\"título\">Título</h1>"));
    }

    #[test]
    fn every_internal_link_has_a_target_on_both_platforms() {
        for platform in [Platform::Desktop, Platform::Mobile] {
            let guide = render(&filter_for(platform, SOURCE));
            let ids = ids(&guide);
            for link in links(&guide.html) {
                assert!(ids.contains(&link), "{platform:?}: link #{link} has no heading");
            }
        }
    }

    #[test]
    fn links_from_other_pages_resolve() {
        let ids = ids(&render(&filter_for(Platform::Desktop, SOURCE)));
        for id in [SECTION_BACKUPS, SECTION_MARKDOWN_FORMAT, SECTION_OFFICIAL_EXAMS] {
            assert!(ids.iter().any(|i| i == id), "no heading {id}");
        }
        let ids = ids_for_mobile();
        for id in [SECTION_BACKUPS, SECTION_MARKDOWN_FORMAT, SECTION_OFFICIAL_EXAMS] {
            assert!(ids.iter().any(|i| i == id), "no heading {id} on mobile");
        }
    }

    fn ids_for_mobile() -> Vec<String> {
        ids(&render(&filter_for(Platform::Mobile, SOURCE)))
    }

    #[test]
    fn the_app_guide_has_no_leftovers() {
        for platform in [Platform::Desktop, Platform::Mobile] {
            let guide = render(&filter_for(platform, SOURCE));
            assert!(!guide.html.contains("<img") && !guide.html.contains("<!--") && !guide.html.contains("app:"));
            assert!(!guide.html.contains("Instalar y abrir"), "install steps belong on GitHub only");
            assert!(guide.toc.len() >= 9, "{platform:?}: toc has {} entries", guide.toc.len());
            assert!(guide.toc[0].1.starts_with("1. Tus datos"));
        }
    }

    #[test]
    fn desktop_and_mobile_differ_where_they_should() {
        let desktop = render(&filter_for(Platform::Desktop, SOURCE)).html;
        let mobile = render(&filter_for(Platform::Mobile, SOURCE)).html;
        assert!(desktop.contains("Atajos de teclado") && !mobile.contains("Atajos de teclado"));
        assert!(desktop.contains("opotester-cli") && !mobile.contains("opotester-cli"));
        assert!(mobile.contains("Borrar datos") && !desktop.contains("Borrar datos"));
        assert!(mobile.contains("barra <em>Inicio") && !desktop.contains("barra <em>Inicio"));
    }

    #[test]
    fn dollar_examples_stay_as_code() {
        let html = render(&filter_for(Platform::Desktop, SOURCE)).html;
        assert!(html.contains("<code>$x^2$</code>"));
        assert!(!html.contains("<math"));
    }
}
