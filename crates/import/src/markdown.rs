//! Parser for the own question files (`NN_tema_preguntas.md`).
//!
//! Two layouts exist in the bank and the format is detected per file:
//!
//! * **A** — `**N.** stem`, options `a)`–`d)`, and after every few questions an answer paragraph
//!   `*Respuestas 1-5: 1-b (explicación) · 2-c · …*` that may wrap over several lines.
//! * **B** — `### N. stem`, options `a)`–`d)` with the correct one ending in ` ✅`, followed by a
//!   `**Justificación.** …` paragraph.
//!
//! The parser is tolerant of cosmetic slips (`d)texto` without a space) and reports them as
//! warnings; anything that would make a question wrong or ambiguous is an error and that
//! question is left out.

use std::collections::HashMap;

use opotester_core::{QuestionDraft, TopicRef};
use regex::Regex;
use serde::Serialize;

use crate::problem::{Problem, Severity};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Format {
    /// `**N.**` stems with separate `*Respuestas*` paragraphs.
    KeyedParagraphs,
    /// `### N.` stems with a ✅ on the correct option.
    Marked,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParsedFile {
    pub file: String,
    /// Topic number taken from the file name (`07_…` → 7).
    pub topic: Option<u32>,
    pub title: Option<String>,
    pub format: Format,
    pub drafts: Vec<QuestionDraft>,
    pub problems: Vec<Problem>,
}

impl ParsedFile {
    pub fn errors(&self) -> usize {
        self.problems.iter().filter(|p| p.severity == Severity::Error).count()
    }

    pub fn warnings(&self) -> usize {
        self.problems.iter().filter(|p| p.severity == Severity::Warning).count()
    }
}

struct Line<'a> {
    no: usize,
    text: &'a str,
}

struct Patterns {
    topic_prefix: Regex,
    heading_topic: Regex,
    header_a: Regex,
    header_b: Regex,
    option: Regex,
    justification: Regex,
}

impl Patterns {
    fn new() -> Self {
        let re = |p: &str| Regex::new(p).expect("valid regex");
        Self {
            topic_prefix: re(r"^(\d+)_"),
            heading_topic: re(r"Tema (\d+)"),
            header_a: re(r"^\*\*(\d+)\.\*\*\s*(.*)$"),
            header_b: re(r"^###\s+(\d+)\.\s*(.*)$"),
            option: re(r"^([a-f])\)\s*(.*)$"),
            justification: re(r"^\*\*Justificaci[oó]n[.:]?\*\*:?\s*(.*)$"),
        }
    }
}

/// Parses one file. `syllabus` is the syllabus the file name's topic number refers to.
pub fn parse_markdown(file: &str, text: &str, syllabus: &str) -> ParsedFile {
    let p = Patterns::new();
    let lines: Vec<Line> = text.lines().enumerate().map(|(i, t)| Line { no: i + 1, text: t.trim_end() }).collect();

    let topic = p.topic_prefix.captures(file).and_then(|c| c[1].parse().ok());
    let title = lines.iter().find(|l| l.text.starts_with("# ")).map(|l| title_of(&l.text[2..]));
    let mut out = ParsedFile { file: file.to_string(), topic, title, format: Format::Unknown, drafts: vec![], problems: vec![] };

    // Cross-check the topic number in the heading against the file name.
    if let (Some(from_name), Some(h)) = (topic, lines.iter().find(|l| l.text.starts_with("# "))) {
        if let Some(c) = p.heading_topic.captures(h.text) {
            if c[1].parse::<u32>().ok() != Some(from_name) {
                push(&mut out, h.no, None, Severity::Warning, format!("el título dice «Tema {}» pero el nombre del archivo indica el tema {from_name}", &c[1]));
            }
        }
    }

    let topics: Vec<TopicRef> = topic.map(|n| TopicRef::new(syllabus, n)).into_iter().collect();
    let source = format!("own:{}", file.trim_end_matches(".md"));

    out.format = if lines.iter().any(|l| p.header_b.is_match(l.text)) {
        Format::Marked
    } else if lines.iter().any(|l| p.header_a.is_match(l.text)) {
        Format::KeyedParagraphs
    } else {
        Format::Unknown
    };

    let ctx = Ctx { p: &p, source, topics };
    match out.format {
        Format::KeyedParagraphs => parse_keyed(&mut out, &lines, &ctx),
        Format::Marked => parse_marked(&mut out, &lines, &ctx),
        Format::Unknown => push(&mut out, 0, None, Severity::Error, "no se reconoce ninguna pregunta (se esperaba «**1.**» o «### 1.»)".into()),
    }
    out
}

struct Ctx<'a> {
    p: &'a Patterns,
    source: String,
    topics: Vec<TopicRef>,
}

fn title_of(heading: &str) -> String {
    let h = heading.trim();
    // "Tema 7 · Preguntas propias — Título" and "Preguntas · Tema 50 · Título".
    let tail = match h.rsplit_once(" — ") {
        Some((_, t)) => t,
        None => h.rsplit_once(" · ").map_or(h, |(_, t)| t),
    };
    tail.trim().to_string()
}

fn push(out: &mut ParsedFile, line: usize, question: Option<u32>, severity: Severity, message: String) {
    out.problems.push(Problem { file: out.file.clone(), line, question, severity, message });
}

/// A question block cut out of the file, before options are separated.
struct Block<'a> {
    number: u32,
    first_line: usize,
    /// Text after the header on the header line itself, then the following lines.
    lines: Vec<Line<'a>>,
}

fn is_rule(text: &str) -> bool {
    let t = text.trim();
    t.len() >= 3 && t.chars().all(|c| c == '-')
}

/// Splits a block into stem and options. Returns `Err(message)` if the options are unusable.
fn split_options(p: &Patterns, block: &Block, stop_at_blank_after_options: bool) -> Result<(String, Vec<String>, Vec<String>), String> {
    let mut stem: Vec<&str> = Vec::new();
    let mut options: Vec<(String, bool)> = Vec::new(); // (text, closed)
    let mut notes: Vec<String> = Vec::new();
    let mut closed = false;
    for l in &block.lines {
        let t = l.text.trim();
        let expected = (b'a' + options.len() as u8) as char;
        if let Some(c) = p.option.captures(t).filter(|c| c[1].starts_with(expected) && !closed) {
            let rest = c.get(2).map_or("", |m| m.as_str());
            if !t.starts_with(&format!("{expected}) ")) && !rest.is_empty() {
                notes.push(format!("falta un espacio tras «{expected})» en la línea {}", l.no));
            }
            options.push((rest.trim().to_string(), false));
        } else if options.is_empty() {
            stem.push(l.text);
        } else if t.is_empty() {
            if stop_at_blank_after_options {
                closed = true;
            }
        } else if closed {
            notes.push(format!("la línea {} queda después de las alternativas y se ignora", l.no));
        } else if let Some(last) = options.last_mut() {
            // Continuation of the previous option.
            last.0.push('\n');
            last.0.push_str(t);
        }
    }
    if options.len() < 2 {
        return Err(format!("se encontraron {} alternativas (mínimo 2, empezando por «a)»)", options.len()));
    }
    let stem = stem.join("\n").trim().to_string();
    if stem.is_empty() {
        return Err("el enunciado está vacío".into());
    }
    Ok((stem, options.into_iter().map(|o| o.0).collect(), notes))
}

// ───────────────────────────── format A ─────────────────────────────

struct AnswerEntry {
    number: u32,
    letter: usize,
    explanation: Option<String>,
    line: usize,
}

fn parse_keyed(out: &mut ParsedFile, lines: &[Line], ctx: &Ctx) {
    let p = ctx.p;
    let mut blocks: Vec<Block> = Vec::new();
    let mut answers: Vec<AnswerEntry> = Vec::new();

    let mut i = 0;
    let mut current: Option<Block> = None;
    while i < lines.len() {
        let l = &lines[i];
        if l.text.trim_start().starts_with("*Respuestas") {
            blocks.extend(current.take());
            // The paragraph runs until a blank line.
            let start = i;
            let mut joined = String::new();
            while i < lines.len() && !lines[i].text.trim().is_empty() {
                joined.push_str(lines[i].text.trim());
                joined.push(' ');
                i += 1;
            }
            match parse_answer_entries(joined.trim(), lines[start].no) {
                Ok(mut entries) => answers.append(&mut entries),
                Err((line, msg)) => push(out, line, None, Severity::Error, format!("líneas de respuestas: {msg}")),
            }
            continue;
        }
        if let Some(c) = p.header_a.captures(l.text) {
            blocks.extend(current.take());
            let number = c[1].parse().unwrap_or(0);
            let mut b = Block { number, first_line: l.no, lines: vec![] };
            b.lines.push(Line { no: l.no, text: c.get(2).map_or("", |m| m.as_str()) });
            current = Some(b);
        } else if is_rule(l.text) {
            blocks.extend(current.take());
        } else if let Some(b) = current.as_mut() {
            b.lines.push(Line { no: l.no, text: l.text });
        }
        i += 1;
    }
    blocks.extend(current.take());

    let mut by_number: HashMap<u32, &AnswerEntry> = HashMap::new();
    for a in &answers {
        if by_number.insert(a.number, a).is_some() {
            push(out, a.line, Some(a.number), Severity::Warning, "la respuesta aparece más de una vez; se usa la última".into());
        }
    }

    let mut seen: Vec<u32> = Vec::new();
    for b in &blocks {
        if seen.contains(&b.number) {
            push(out, b.first_line, Some(b.number), Severity::Warning, "el número de pregunta está repetido en el archivo".into());
        }
        seen.push(b.number);
        let (stem, options, notes) = match split_options(p, b, true) {
            Ok(v) => v,
            Err(m) => {
                push(out, b.first_line, Some(b.number), Severity::Error, m);
                continue;
            }
        };
        for n in notes {
            push(out, b.first_line, Some(b.number), Severity::Warning, n);
        }
        let Some(entry) = by_number.get(&b.number) else {
            push(out, b.first_line, Some(b.number), Severity::Error, "no tiene respuesta en las líneas «*Respuestas …*»".into());
            continue;
        };
        if entry.letter >= options.len() {
            push(out, entry.line, Some(b.number), Severity::Error, format!("la respuesta «{}» no existe: la pregunta tiene {} alternativas", (b'a' + entry.letter as u8) as char, options.len()));
            continue;
        }
        out.drafts.push(QuestionDraft {
            number: b.number,
            stem,
            options,
            correct: entry.letter,
            explanation: entry.explanation.clone(),
            reference: None,
            source: ctx.source.clone(),
            topics: ctx.topics.clone(),
        });
    }

    for a in &answers {
        if !blocks.iter().any(|b| b.number == a.number) {
            push(out, a.line, Some(a.number), Severity::Warning, "hay una respuesta para una pregunta que no existe en el archivo".into());
        }
    }
}

/// Parses `Respuestas 6-10: 6-b (explicación) · 7-c · …` into entries.
///
/// The answers of a paragraph are numbered consecutively, so a `N-x` marker is accepted only
/// when `N` is the number expected next (the first one comes from the `6-10` range of the label).
/// Whatever lies between two accepted markers is the explanation of the first. This survives
/// explanations that contain parentheses, math with stray brackets, or text such as "ver 2-b".
fn parse_answer_entries(paragraph: &str, line: usize) -> Result<Vec<AnswerEntry>, (usize, String)> {
    let label_range = Regex::new(r"^\*?\s*Respuestas\s+(\d+)\s*[-–]\s*(\d+)").expect("valid regex");
    let label = Regex::new(r"^\*?\s*Respuestas[^:]*:\s*").expect("valid regex");
    let marker = Regex::new(r"(?:^|[\s·;,])(\d+)-([a-fA-F])\b").expect("valid regex");

    let range: Option<(u32, u32)> = label_range.captures(paragraph).and_then(|c| Some((c[1].parse().ok()?, c[2].parse().ok()?)));
    let body = label.replace(paragraph.trim(), "").trim().trim_end_matches('*').trim().to_string();

    // Accept markers in strict sequence.
    let mut expected: Option<u32> = range.map(|r| r.0);
    let mut accepted: Vec<(u32, usize, usize, usize)> = Vec::new(); // (number, letter, marker start, marker end)
    for c in marker.captures_iter(&body) {
        let number: u32 = c[1].parse().unwrap_or(0);
        if expected.is_some_and(|e| e != number) {
            continue;
        }
        let whole = c.get(0).expect("whole match");
        let letter = c[2].to_ascii_lowercase().chars().next().expect("one letter") as usize - 'a' as usize;
        accepted.push((number, letter, whole.start(), whole.end()));
        expected = Some(number + 1);
    }

    if let Some((from, to)) = range {
        let got: Vec<u32> = accepted.iter().map(|a| a.0).collect();
        if got != (from..=to).collect::<Vec<_>>() {
            let missing = (from..=to).find(|n| !got.contains(n)).unwrap_or(to);
            return Err((line, format!("se esperaban las respuestas {from}–{to} y no se encuentra la {missing} con el formato «{missing}-letra»")));
        }
    } else if accepted.is_empty() {
        return Err((line, "no se encontró ninguna respuesta con el formato «número-letra»".into()));
    }

    let mut out = Vec::new();
    for (k, &(number, letter, _, end)) in accepted.iter().enumerate() {
        let stop = accepted.get(k + 1).map_or(body.len(), |next| next.2);
        let mut rest = body[end..stop].trim().trim_matches(|c: char| matches!(c, '·' | ';' | ',')).trim();
        if rest.starts_with('/') && rest[1..].starts_with(|c: char| c.is_alphabetic()) {
            return Err((line, format!("la respuesta {number} indica varias letras; solo se admite una")));
        }
        // "5-c. Texto suelto" — prose after the last answer is not an explanation.
        let explanation = if rest.starts_with('.') {
            None
        } else {
            if rest.ends_with(").") {
                rest = &rest[..rest.len() - 1];
            }
            let rest = if rest.starts_with('(') && rest.ends_with(')') { rest[1..rest.len() - 1].trim() } else { rest };
            (!rest.is_empty()).then(|| rest.to_string())
        };
        out.push(AnswerEntry { number, letter, explanation, line });
    }
    Ok(out)
}

// ───────────────────────────── format B ─────────────────────────────

fn parse_marked(out: &mut ParsedFile, lines: &[Line], ctx: &Ctx) {
    let p = ctx.p;
    let mut blocks: Vec<Block> = Vec::new();
    let mut current: Option<Block> = None;
    for l in lines {
        if let Some(c) = p.header_b.captures(l.text) {
            blocks.extend(current.take());
            let mut b = Block { number: c[1].parse().unwrap_or(0), first_line: l.no, lines: vec![] };
            b.lines.push(Line { no: l.no, text: c.get(2).map_or("", |m| m.as_str()) });
            current = Some(b);
        } else if is_rule(l.text) {
            blocks.extend(current.take());
        } else if let Some(b) = current.as_mut() {
            b.lines.push(Line { no: l.no, text: l.text });
        }
    }
    blocks.extend(current.take());

    let mut seen: Vec<u32> = Vec::new();
    for b in &blocks {
        if seen.contains(&b.number) {
            push(out, b.first_line, Some(b.number), Severity::Warning, "el número de pregunta está repetido en el archivo".into());
        }
        seen.push(b.number);

        // Separate the justification paragraph(s) from the stem and options.
        let at = b.lines.iter().position(|l| p.justification.is_match(l.text.trim()));
        let (body, tail) = match at {
            Some(k) => b.lines.split_at(k),
            None => (&b.lines[..], &b.lines[..0]),
        };
        let body_block = Block { number: b.number, first_line: b.first_line, lines: body.iter().map(|l| Line { no: l.no, text: l.text }).collect() };
        let (stem, mut options, notes) = match split_options(p, &body_block, true) {
            Ok(v) => v,
            Err(m) => {
                push(out, b.first_line, Some(b.number), Severity::Error, m);
                continue;
            }
        };
        for n in notes {
            push(out, b.first_line, Some(b.number), Severity::Warning, n);
        }

        let marked: Vec<usize> = options.iter().enumerate().filter(|(_, o)| is_marked(o)).map(|(i, _)| i).collect();
        for o in &mut options {
            *o = strip_mark(o);
        }
        let correct = match marked.as_slice() {
            [one] => *one,
            [] => {
                push(out, b.first_line, Some(b.number), Severity::Error, "ninguna alternativa está marcada con ✅".into());
                continue;
            }
            _ => {
                push(out, b.first_line, Some(b.number), Severity::Error, format!("{} alternativas marcadas con ✅ (debe haber una)", marked.len()));
                continue;
            }
        };

        let explanation = if tail.is_empty() {
            push(out, b.first_line, Some(b.number), Severity::Warning, "no tiene párrafo «Justificación»".into());
            None
        } else {
            let mut paras: Vec<String> = Vec::new();
            let mut cur: Vec<String> = Vec::new();
            for (k, l) in tail.iter().enumerate() {
                let t = l.text.trim();
                let t = if k == 0 { p.justification.captures(t).map_or(t.to_string(), |c| c[1].to_string()) } else { t.to_string() };
                if t.is_empty() {
                    if !cur.is_empty() {
                        paras.push(cur.join(" "));
                        cur.clear();
                    }
                } else {
                    cur.push(t);
                }
            }
            if !cur.is_empty() {
                paras.push(cur.join(" "));
            }
            let text = paras.join("\n\n");
            (!text.is_empty()).then_some(text)
        };

        out.drafts.push(QuestionDraft {
            number: b.number,
            stem,
            options,
            correct,
            explanation,
            reference: None,
            source: ctx.source.clone(),
            topics: ctx.topics.clone(),
        });
    }
}

fn is_marked(option: &str) -> bool {
    option.trim_end().trim_end_matches('\u{fe0f}').ends_with('✅')
}

fn strip_mark(option: &str) -> String {
    option.trim_end().trim_end_matches('\u{fe0f}').trim_end_matches('✅').trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(file: &str, text: &str) -> ParsedFile {
        parse_markdown(file, text, "tec-d3")
    }

    fn messages(f: &ParsedFile) -> Vec<String> {
        f.problems.iter().map(|p| p.to_string()).collect()
    }

    const A: &str = "# Tema 7 · Preguntas propias — Incertidumbre

---

**1.** Según el GUM, la incertidumbre típica es:

a) Una diferencia
b) Una desviación típica
c) Un error
d) Un intervalo

**2.** ¿Qué es $\\sigma$?
Segunda línea del enunciado.

a) La media
b) Un error
c) La desviación típica
d) Nada

---

*Respuestas 1-2: 1-b (GUM §2.3.1, p. 3; ver $C^{(2)}$ y
el apartado (a) del anexo) · 2-c.*
";

    #[test]
    fn keyed_paragraphs_with_wrapped_balanced_answers() {
        let f = parse("07_incertidumbre_preguntas.md", A);
        assert_eq!(f.format, Format::KeyedParagraphs);
        assert_eq!(f.topic, Some(7));
        assert_eq!(f.title.as_deref(), Some("Incertidumbre"));
        assert_eq!(f.problems, vec![], "{:?}", messages(&f));
        assert_eq!(f.drafts.len(), 2);
        let q1 = &f.drafts[0];
        assert_eq!((q1.correct, q1.options.len()), (1, 4));
        assert_eq!(q1.explanation.as_deref(), Some("GUM §2.3.1, p. 3; ver $C^{(2)}$ y el apartado (a) del anexo"));
        assert_eq!(q1.topics, vec![TopicRef::new("tec-d3", 7)]);
        assert_eq!(q1.source, "own:07_incertidumbre_preguntas");
        let q2 = &f.drafts[1];
        assert_eq!(q2.stem, "¿Qué es $\\sigma$?\nSegunda línea del enunciado.");
        assert_eq!((q2.correct, q2.explanation.as_deref()), (2, None));
    }

    #[test]
    fn missing_key_and_unknown_letter_are_errors_that_skip_only_that_question() {
        let text = "**1.** A\n\na) x\nb) y\n\n**2.** B\n\na) x\nb) y\n\n**3.** C\n\na) x\nb) y\n\n*Respuestas: 1-a · 2-d.*\n";
        let f = parse("01_x_preguntas.md", text);
        let m = messages(&f).join("\n");
        assert!(m.contains("(pregunta 3): no tiene respuesta"), "{m}");
        assert!(m.contains("(pregunta 2): la respuesta «d» no existe"), "{m}");
        assert_eq!(f.drafts.len(), 1);
        assert_eq!(f.errors(), 2);
    }

    #[test]
    fn missing_or_malformed_answers_are_reported_against_the_label_range() {
        let q = |tail: &str| format!("**1.** A\n\na) x\nb) y\n\n**2.** B\n\na) x\nb) y\n\n{tail}\n");
        let m = messages(&parse("01_x_preguntas.md", &q("*Respuestas 1-2: 1-a · dos-b.*"))).join("\n");
        assert!(m.contains("no se encuentra la 2 con el formato «2-letra»"), "{m}");
        let m = messages(&parse("01_x_preguntas.md", &q("*Respuestas 1-2: 1-a/b · 2-a.*"))).join("\n");
        assert!(m.contains("varias letras"), "{m}");
        let m = messages(&parse("01_x_preguntas.md", &q("*Respuestas: nada.*"))).join("\n");
        assert!(m.contains("no se encontró ninguna respuesta"), "{m}");
    }

    #[test]
    fn explanations_survive_the_quirks_found_in_the_real_files() {
        // Math outside parentheses, prose after the last answer, a `)` inside math, "ver 2-b" in text.
        let text = "**1.** A\n\na) x\nb) y\n\n**2.** B\n\na) x\nb) y\n\n**3.** C\n\na) x\nb) y\n\n\
            *Respuestas 1-3: 1-a $(S_4$ = $T_1/T_4$ = 2,5) · 2-b (regla $m\\approx \\sqrt{p})$ y ver 2-b) · 3-a. Nota general suelta.*\n";
        let f = parse("01_x_preguntas.md", text);
        assert_eq!(f.problems, vec![], "{:?}", messages(&f));
        assert_eq!(f.drafts[0].explanation.as_deref(), Some("$(S_4$ = $T_1/T_4$ = 2,5)"));
        assert_eq!(f.drafts[1].explanation.as_deref(), Some("regla $m\\approx \\sqrt{p})$ y ver 2-b"));
        assert_eq!(f.drafts[2].explanation, None, "prose after `3-a.` is not an explanation");
        assert_eq!(f.drafts.iter().map(|d| d.correct).collect::<Vec<_>>(), [0, 1, 0]);
    }

    #[test]
    fn answers_for_missing_questions_and_duplicates_are_warnings() {
        let text = "**1.** A\n\na) x\nb) y\n\n*Respuestas 1-1: 1-a.*\n\n*Respuestas 1-1: 1-b.*\n\n*Respuestas 9-9: 9-a.*\n";
        let f = parse("01_x_preguntas.md", text);
        assert_eq!(f.drafts.len(), 1);
        assert_eq!(f.drafts[0].correct, 1, "the last answer given wins");
        assert_eq!(f.warnings(), 2, "{:?}", messages(&f));
        assert_eq!(f.errors(), 0);
    }

    const B: &str = "# Preguntas · Tema 45 · Principios del acceso abierto

### 1. La definición de Budapest exige:

a) Un embargo.
b) Gratuidad y reutilización con límite de autoría. ✅
c) Un DOI.
d)Revisión por pares.

**Justificación.** Budapest exige gratuidad.
(a) es un embargo temporal.

### 2. Segunda:

a) uno
b) dos
c) tres ✅
d) cuatro

**Justificación.** Porque sí.

Párrafo adicional con $x^2$.
";

    #[test]
    fn marked_format_with_tolerated_missing_space() {
        let f = parse("45_principios_preguntas.md", B);
        assert_eq!(f.format, Format::Marked);
        assert_eq!(f.drafts.len(), 2, "{:?}", messages(&f));
        let q1 = &f.drafts[0];
        assert_eq!(q1.correct, 1);
        assert_eq!(q1.options[1], "Gratuidad y reutilización con límite de autoría.", "the mark is stripped");
        assert_eq!(q1.options[3], "Revisión por pares.");
        assert_eq!(q1.explanation.as_deref(), Some("Budapest exige gratuidad. (a) es un embargo temporal."));
        assert_eq!(f.errors(), 0);
        assert_eq!(f.warnings(), 1, "{:?}", messages(&f));
        assert!(messages(&f)[0].contains("falta un espacio tras «d)»"));
        let q2 = &f.drafts[1];
        assert_eq!(q2.explanation.as_deref(), Some("Porque sí.\n\nPárrafo adicional con $x^2$."));
    }

    #[test]
    fn marked_format_needs_exactly_one_check() {
        let none = "### 1. A\n\na) x\nb) y\n\n**Justificación.** z\n";
        let two = "### 1. A\n\na) x ✅\nb) y ✅\n\n**Justificación.** z\n";
        assert!(messages(&parse("01_a_preguntas.md", none)).join("").contains("ninguna alternativa"));
        assert!(messages(&parse("01_a_preguntas.md", two)).join("").contains("2 alternativas marcadas"));
        assert!(parse("01_a_preguntas.md", none).drafts.is_empty());
        assert!(parse("01_a_preguntas.md", two).drafts.is_empty());
    }

    #[test]
    fn marked_format_without_justification_still_imports_with_a_warning() {
        let f = parse("01_a_preguntas.md", "### 1. A\n\na) x ✅\nb) y\n");
        assert_eq!(f.drafts.len(), 1);
        assert_eq!(f.drafts[0].explanation, None);
        assert!(messages(&f).join("").contains("no tiene párrafo «Justificación»"));
    }

    #[test]
    fn options_that_wrap_over_several_lines() {
        let text = "### 1. A\n\na) primera\n   continúa aquí\nb) segunda ✅\n\n**Justificación.** z\n";
        let f = parse("01_a_preguntas.md", text);
        assert_eq!(f.drafts[0].options[0], "primera\ncontinúa aquí");
    }

    #[test]
    fn fewer_than_two_options_and_empty_stems_are_errors() {
        let f = parse("01_x_preguntas.md", "**1.** A\n\na) solo una\n\n*Respuestas 1-1: 1-a.*\n");
        assert!(messages(&f).join("").contains("1 alternativas"));
        let f = parse("01_x_preguntas.md", "### 1.\n\na) x ✅\nb) y\n\n**Justificación.** z\n");
        assert!(messages(&f).join("").contains("enunciado está vacío"));
    }

    #[test]
    fn unrecognised_files_and_heading_mismatch() {
        let f = parse("01_x_preguntas.md", "# Solo un título\n\nTexto.\n");
        assert_eq!(f.format, Format::Unknown);
        assert_eq!(f.errors(), 1);
        let f = parse("08_x_preguntas.md", "# Tema 7 · Preguntas propias — Otro\n\n**1.** A\n\na) x\nb) y\n\n*Respuestas 1-1: 1-a.*\n");
        assert!(messages(&f).join("").contains("el título dice «Tema 7»"));
        assert_eq!(f.topic, Some(8), "the file name wins");
    }

    #[test]
    fn a_name_without_a_topic_number_yields_no_topics() {
        let f = parse("preguntas.md", "**1.** A\n\na) x\nb) y\n\n*Respuestas 1-1: 1-a.*\n");
        assert_eq!(f.topic, None);
        assert!(f.drafts[0].topics.is_empty());
    }
}
