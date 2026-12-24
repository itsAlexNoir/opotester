//! Official exam PDFs: the question booklet and the answer key, as plain text from `pdftotext`.
//!
//! Two layouts are known (see PLAN §0.1): `6.  ¿…?` with `A)` options (2026) and `1   ¿…?` with
//! `A.` options (2023). Both repeat a page header, put reserve questions after a marker, and
//! publish the key as a grid of `number letter` pairs where annulled questions say ANULADA.
//! Questions are recognised by **sequence** (the next expected number), which keeps numbered
//! lines inside a stem from being taken for a new question.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use opotester_core::{ExamInput, ExamItemInput, ExamProfile, QuestionDraft, TopicRef};
use regex::Regex;

use crate::problem::{Problem, Severity};

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).expect("valid regex"));
    };
}

re!(QUESTION_START, r"^\s*(\d{1,3})(?:\.\s+|\s{2,})(\S.*)$");
re!(OPTION, r"^\s*([A-D])[.)]\s+(\S.*)$");
re!(LONE_NUMBER, r"^\s*\d{1,3}\s*$");
re!(
    PAGE_NOISE,
    r"(?i)(p[aá]gina:?\s*\d+\s*de\s*\d+|^\s*proceso selectivo|^\s*de tecn[oó]logos de los|^\s*resoluci[oó]n de \d+ de|^\s*primer ejercicio\s*$|^\s*20\d\d-20\d\d(-20\d\d)?\s*$|fecha:\s*\d)"
);
re!(RESERVE_MARK, r"(?i)preguntas\s+de\s+reserva");
re!(END_MARK, r"(?i)fin\s+del\s+cuestionario");
re!(KEY_PAIR, r"\b(\d{1,3})\s+(?:(ANULADA|anulada|Anulada)|([A-D]))\b");
re!(KEY_END, r"(?i)(las preguntas v[aá]lidas|publicaci[oó]n|realizada la calificaci)");
re!(REPLACEMENT, r"(?i)anulada\s+(\d+)\s*,?\s*se\s+sustituye\s+por\s+la\s+pregunta\s+de\s+reserva\s+(\d+)");

#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    #[error("no se puede ejecutar «pdftotext» (¿está instalado poppler? `brew install poppler`): {0}")]
    NoTool(std::io::Error),
    #[error("pdftotext no pudo leer {path}: {detail}")]
    Failed { path: PathBuf, detail: String },
    #[error(transparent)]
    Read(#[from] crate::source::ReadError),
}

/// Text of a PDF with its layout preserved. Reports an online-only (not downloaded) file clearly.
pub fn extract_text(path: &Path) -> Result<String, PdfError> {
    crate::source::read_bytes(path)?; // detects cloud placeholders before the tool fails obscurely
    let out = Command::new("pdftotext").arg("-layout").arg(path).arg("-").output().map_err(PdfError::NoTool)?;
    if !out.status.success() {
        return Err(PdfError::Failed { path: path.to_path_buf(), detail: String::from_utf8_lossy(&out.stderr).trim().to_string() });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfQuestion {
    pub number: u32,
    pub stem: String,
    pub options: Vec<String>,
    pub reserve: bool,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedTest {
    pub questions: Vec<PdfQuestion>,
    pub problems: Vec<Problem>,
}

fn problem(file: &str, line: usize, question: Option<u32>, severity: Severity, message: impl Into<String>) -> Problem {
    Problem { file: file.to_string(), line, question, severity, message: message.into() }
}

/// Escapes what Markdown would otherwise interpret: PDF text is plain text.
pub fn escape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for (i, c) in text.chars().enumerate() {
        if matches!(c, '\\' | '*' | '_' | '`' | '$' | '<' | '>' | '[' | ']' | '|' | '~') || (i == 0 && matches!(c, '-' | '+' | '#')) {
            out.push('\\');
        }
        out.push(c);
    }
    // A leading «1.» or «2)» would become a list.
    static LIST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)([.)])").expect("valid regex"));
    LIST.replace(&out, "$1\\$2").into_owned()
}

fn clean(text: &str) -> String {
    escape_markdown(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn lines_without_noise(text: &str) -> Vec<(usize, &str)> {
    text.lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l))
        .filter(|(_, l)| !l.trim().is_empty() && !PAGE_NOISE.is_match(l) && !LONE_NUMBER.is_match(l))
        .collect()
}

/// Splits the booklet into questions, stems and options.
pub fn parse_test(file: &str, text: &str) -> ParsedTest {
    let lines = lines_without_noise(text);
    let mut problems = Vec::new();

    // The real first question is the one numbered 1 that reaches an «A» option before any other
    // numbered line; the instructions also contain «1.» and «2.» bullets.
    let reaches_option_a = |from: usize| {
        for (_, l) in lines[from + 1..].iter().take(12) {
            if OPTION.captures(l).is_some_and(|o| &o[1] == "A") {
                return true;
            }
            if QUESTION_START.is_match(l) {
                return false;
            }
        }
        false
    };
    let start = lines.iter().enumerate().position(|(i, (_, l))| QUESTION_START.captures(l).is_some_and(|c| &c[1] == "1") && reaches_option_a(i));
    let Some(start) = start else {
        problems.push(problem(file, 0, None, Severity::Error, "no se encuentra la pregunta 1 con sus alternativas: ¿es el cuestionario?"));
        return ParsedTest { questions: vec![], problems };
    };

    struct Open {
        number: u32,
        line: usize,
        reserve: bool,
        stem: Vec<String>,
        options: Vec<Vec<String>>,
    }
    let finish = |o: Open, out: &mut Vec<PdfQuestion>, problems: &mut Vec<Problem>| {
        if o.options.len() != 4 {
            problems.push(problem(file, o.line, Some(o.number), Severity::Error, format!("tiene {} alternativas en lugar de 4", o.options.len())));
        }
        out.push(PdfQuestion {
            number: o.number,
            stem: clean(&o.stem.join(" ")),
            options: o.options.iter().map(|p| clean(&p.join(" "))).collect(),
            reserve: o.reserve,
            line: o.line,
        });
    };

    let (mut questions, mut current, mut expected, mut reserve) = (Vec::new(), None::<Open>, 1u32, false);
    for (line_no, line) in &lines[start..] {
        if END_MARK.is_match(line) {
            break;
        }
        if RESERVE_MARK.is_match(line) {
            reserve = true;
            continue;
        }
        if let Some(c) = QUESTION_START.captures(line).filter(|c| c[1].parse() == Ok(expected)) {
            if let Some(o) = current.take() {
                finish(o, &mut questions, &mut problems);
            }
            current = Some(Open { number: expected, line: *line_no, reserve, stem: vec![c[2].to_string()], options: vec![] });
            expected += 1;
            continue;
        }
        let Some(open) = current.as_mut() else { continue };
        let next_letter = (b'A' + open.options.len() as u8) as char;
        if let Some(o) = OPTION.captures(line).filter(|o| o[1].starts_with(next_letter)) {
            open.options.push(vec![o[2].to_string()]);
        } else if let Some(last) = open.options.last_mut() {
            last.push(line.trim().to_string());
        } else {
            open.stem.push(line.trim().to_string());
        }
    }
    if let Some(o) = current.take() {
        finish(o, &mut questions, &mut problems);
    }
    if questions.is_empty() {
        problems.push(problem(file, 0, None, Severity::Error, "no se ha encontrado ninguna pregunta"));
    }
    ParsedTest { questions, problems }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEntry {
    /// Index of the correct option (A = 0).
    Answer(usize),
    Annulled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedKey {
    pub entries: BTreeMap<u32, KeyEntry>,
    /// «annulled N is replaced by reserve M», when the tribunal says so in the text.
    pub replacements: Vec<(u32, u32)>,
    pub problems: Vec<Problem>,
}

/// Reads the key table of a «plantilla» or «corrección» document.
pub fn parse_key(file: &str, text: &str) -> ParsedKey {
    let mut problems = Vec::new();
    let all: Vec<&str> = text.lines().collect();
    let first = all.iter().position(|l| l.contains("Preg"));
    let Some(first) = first else {
        problems.push(problem(file, 0, None, Severity::Error, "no se encuentra la tabla «Preg. Respuesta»"));
        return ParsedKey { entries: BTreeMap::new(), replacements: vec![], problems };
    };
    let mut entries = BTreeMap::new();
    for (i, line) in all.iter().enumerate().skip(first + 1) {
        if KEY_END.is_match(line) {
            break;
        }
        for c in KEY_PAIR.captures_iter(line) {
            let number: u32 = c[1].parse().unwrap_or(0);
            let entry = match c.get(3) {
                Some(letter) => KeyEntry::Answer(usize::from(letter.as_str().as_bytes()[0] - b'A')),
                None => KeyEntry::Annulled,
            };
            if entries.insert(number, entry).is_some() {
                problems.push(problem(file, i + 1, Some(number), Severity::Error, "la pregunta aparece dos veces en la plantilla"));
            }
        }
    }
    if entries.is_empty() {
        problems.push(problem(file, first + 1, None, Severity::Error, "la tabla de respuestas está vacía"));
    }
    let replacements = REPLACEMENT.captures_iter(text).filter_map(|c| Some((c[1].parse().ok()?, c[2].parse().ok()?))).collect();
    ParsedKey { entries, replacements, problems }
}

/// A later key (the final one) overrides an earlier one (the provisional one).
pub fn merge_keys(base: ParsedKey, over: ParsedKey) -> ParsedKey {
    let mut entries = base.entries;
    entries.extend(over.entries);
    let mut problems = base.problems;
    problems.extend(over.problems);
    ParsedKey { entries, replacements: if over.replacements.is_empty() { base.replacements } else { over.replacements }, problems }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExamQuestion {
    pub number: u32,
    pub reserve: bool,
    pub annulled: bool,
    /// The key has no entry for it: the draft's `correct` is a placeholder and must be fixed.
    pub key_missing: bool,
    pub draft: QuestionDraft,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedExam {
    pub questions: Vec<ExamQuestion>,
    /// Annulled → reserve, as applied by the scoring rule (in order).
    pub replacements: Vec<(u32, u32)>,
    pub problems: Vec<Problem>,
}

impl ParsedExam {
    pub fn errors(&self) -> usize {
        self.problems.iter().filter(|p| p.severity == Severity::Error).count()
    }

    pub fn main_count(&self) -> usize {
        self.questions.iter().filter(|q| !q.reserve).count()
    }

    pub fn reserve_count(&self) -> usize {
        self.questions.iter().filter(|q| q.reserve).count()
    }

    pub fn annulled_count(&self) -> usize {
        self.questions.iter().filter(|q| q.annulled).count()
    }
}

/// Joins booklet and key into drafts. `source` is e.g. `official:2026`.
pub fn build_exam(source: &str, test: ParsedTest, key: ParsedKey) -> ParsedExam {
    let mut problems = test.problems;
    problems.extend(key.problems.iter().cloned());
    let mut questions = Vec::new();
    for q in &test.questions {
        let (correct, annulled, key_missing) = match key.entries.get(&q.number) {
            Some(KeyEntry::Answer(i)) if *i < q.options.len() => (*i, false, false),
            Some(KeyEntry::Answer(i)) => {
                problems.push(problem(source, q.line, Some(q.number), Severity::Error, format!("la plantilla da la alternativa {} pero solo hay {}", (b'A' + *i as u8) as char, q.options.len())));
                (0, false, true)
            }
            Some(KeyEntry::Annulled) => (0, true, false),
            None => {
                problems.push(problem(source, q.line, Some(q.number), Severity::Error, "la plantilla no tiene respuesta para esta pregunta"));
                (0, false, true)
            }
        };
        questions.push(ExamQuestion {
            number: q.number,
            reserve: q.reserve,
            annulled,
            key_missing,
            draft: QuestionDraft {
                number: q.number,
                stem: q.stem.clone(),
                options: q.options.clone(),
                correct,
                explanation: None,
                reference: None,
                source: source.to_string(),
                topics: vec![],
            },
        });
    }
    for number in key.entries.keys().filter(|n| !test.questions.iter().any(|q| q.number == **n)) {
        problems.push(problem(source, 0, Some(*number), Severity::Warning, "la plantilla tiene respuesta para una pregunta que no está en el cuestionario"));
    }

    // Annulled questions are replaced, in order, by the next valid reserve question.
    let annulled: Vec<u32> = questions.iter().filter(|q| !q.reserve && q.annulled).map(|q| q.number).collect();
    let spare: Vec<u32> = questions.iter().filter(|q| q.reserve && !q.annulled).map(|q| q.number).collect();
    let replacements: Vec<(u32, u32)> = annulled.iter().copied().zip(spare.iter().copied()).collect();
    if annulled.len() > spare.len() {
        problems.push(problem(source, 0, None, Severity::Warning, format!("hay {} preguntas anuladas y solo {} de reserva válidas", annulled.len(), spare.len())));
    }
    if !key.replacements.is_empty() && key.replacements != replacements {
        problems.push(problem(
            source,
            0,
            None,
            Severity::Warning,
            format!("el tribunal indica las sustituciones {:?} y la regla en orden da {:?}", key.replacements, replacements),
        ));
    }
    problems.sort_by_key(|p| (p.severity == Severity::Warning, p.line));
    ParsedExam { questions, replacements, problems }
}

impl ParsedExam {
    /// Best topic for each non-annulled question, as proposed by `suggester`; questions whose best
    /// match scores under `min_score` are left untagged for the user to decide.
    pub fn suggest_topics(&self, suggester: &opotester_core::TopicSuggester, min_score: f64) -> std::collections::HashMap<u32, Vec<u32>> {
        self.questions
            .iter()
            .filter(|q| !q.annulled)
            .filter_map(|q| {
                let text = format!("{} {}", q.draft.stem, q.draft.options.join(" "));
                let best = suggester.suggest(&text, 1).into_iter().next().filter(|s| s.score >= min_score)?;
                Some((q.number, vec![best.topic]))
            })
            .collect()
    }

    /// Builds what the database stores. `topics` maps a question number to its topic numbers in
    /// `syllabus` (annulled questions are never tagged). Every question goes to the first section
    /// of the profile whose topic range contains one of its topics, or else to the first section.
    pub fn to_input(&self, id: &str, name: &str, year: Option<i32>, profile: &ExamProfile, syllabus: &str, topics: &std::collections::HashMap<u32, Vec<u32>>) -> ExamInput {
        let items = self
            .questions
            .iter()
            .map(|q| {
                let mine = if q.annulled { &[][..] } else { topics.get(&q.number).map_or(&[][..], Vec::as_slice) };
                let section = profile
                    .sections
                    .iter()
                    .find(|s| s.topics.is_some_and(|r| mine.iter().any(|t| r.contains(*t))))
                    .or(profile.sections.first())
                    .map_or_else(|| "all".to_string(), |s| s.id.clone());
                let mut draft = q.draft.clone();
                draft.topics = mine.iter().map(|t| TopicRef::new(syllabus, *t)).collect();
                ExamItemInput { number: q.number, draft, reserve: q.reserve, annulled: q.annulled, section_id: section }
            })
            .collect();
        ExamInput { id: id.to_string(), name: name.to_string(), year, profile: profile.clone(), source: self.questions.first().map_or_else(String::new, |q| q.draft.source.clone()), items }
    }
}

/// The three PDFs of an exam, resolved from what the user gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFiles {
    pub test: PathBuf,
    pub key: PathBuf,
    pub provisional: Option<PathBuf>,
}

/// `path` is the booklet PDF or a folder to search; `key` and `provisional` override the guess.
pub fn resolve_files(path: &Path, key: Option<&Path>, provisional: Option<&Path>) -> Result<ResolvedFiles, String> {
    let (mut test, mut final_key, mut prov) = (path.to_path_buf(), key.map(Path::to_path_buf), provisional.map(Path::to_path_buf));
    if path.is_dir() {
        let guessed = guess_files(path);
        test = guessed.test.ok_or("No encuentro el PDF del cuestionario en esa carpeta: indica el archivo.")?;
        final_key = final_key.or(guessed.key);
        prov = prov.or(guessed.provisional);
    }
    let key = final_key.ok_or("Falta la plantilla de respuestas: indica el PDF de la plantilla.")?;
    Ok(ResolvedFiles { test, key, provisional: prov })
}

/// Reads the PDFs and builds the exam (key corrections applied, annulments resolved).
pub fn read_exam(files: &ResolvedFiles, source: &str) -> Result<ParsedExam, String> {
    let text = |p: &Path| extract_text(p).map_err(|e| e.to_string());
    let name = |p: &Path| p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut keys = parse_key(&name(&files.key), &text(&files.key)?);
    if let Some(p) = &files.provisional {
        keys = merge_keys(parse_key(&name(p), &text(p)?), keys);
    }
    Ok(build_exam(source, parse_test(&name(&files.test), &text(&files.test)?), keys))
}

/// The files of an exam folder, guessed from their names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExamFiles {
    pub test: Option<PathBuf>,
    pub key: Option<PathBuf>,
    pub provisional: Option<PathBuf>,
}

/// Looks (two levels deep) for a booklet, a final key and a provisional key.
pub fn guess_files(dir: &Path) -> ExamFiles {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() && depth > 0 {
                walk(&p, depth - 1, out);
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                out.push(p);
            }
        }
    }
    let mut pdfs = Vec::new();
    walk(dir, 2, &mut pdfs);
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let find = |f: &dyn Fn(&str) -> bool| pdfs.iter().find(|p| f(&name(p))).cloned();
    ExamFiles {
        test: find(&|n| (n.contains("cuestionario") || n.contains("test-final") || n.contains("tipo-test")) && !n.contains("caso") && !n.contains("solucion") && !n.contains("zip")),
        key: find(&|n| n.contains("correccion") || n.contains("plantdef") || n.contains("definitiv")),
        provisional: find(&|n| n.contains("plantprov") || n.contains("provisional")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOKLET_2026: &str = "\
          Proceso selectivo por el sistema de acceso libre para ingreso en la Escala
         de Tecnólogos de los Organismos Públicos de Investigación, convocado por      Fecha:
         resolución de 22 de diciembre de 2025 (BOE Nº314 30 de diciembre) – OEP       10/05/2026
                                        2023-2024-2025                                 Página: 1 de 28
                                        Primer Ejercicio
Instrucciones:
    1. Cuadernillo con el cuestionario de preguntas tipo test.
    2. Hoja de respuestas donde se consignará la respuesta.
-   Dispone de 90 minutos.

1.       En el contexto actual de la Ciencia de Datos,
         ¿qué caracteriza al cuarto paradigma?

     A) El reemplazo del método científico.
     B) El uso de grandes volúmenes de datos junto con técnicas
        computacionales para el descubrimiento.
     C) Modelos teóricos sin experimentación.
     D) La automatización completa.

2.       ¿Qué valor tiene x_n + 2 * y?

     A) 1. primero
     B) 2
     C) 3
     D) 4
         Proceso selectivo por el sistema de acceso libre para ingreso en la Escala
        de Tecnólogos de los Organismos Públicos de Investigación, convocado por      Fecha:
        resolución de 22 de diciembre de 2025 (BOE Nº314 30 de diciembre) – OEP       10/05/2026
                                       2023-2024-2025                                 Página: 2 de 28
                                       Primer Ejercicio

3.       Tercera pregunta con
         continuación tras salto de página

     A) uno
     B) dos
     C) tres
     D) cuatro

                                  PREGUNTAS DE RESERVA

4.        Una de reserva

     A) a
     B) b
     C) c
     D) d

***************************FIN DEL CUESTIONARIO**************************
";

    const BOOKLET_2023: &str = "\
El cuestionario consta de 70 preguntas.
1
1   En las arquitecturas de aprendizaje profundo, ¿Dónde no se puede situar una capa?
    A. Delante de la primera capa
    B. Detrás de la capa completamente conectada
    C. Intercalada entre varias
    D. Delante de la capa completa
2   Segunda pregunta
    A. uno
    B. dos
    C. tres
    D. cuatro
     PREGUNTAS DE RESERVA
3   Reserva uno
    A. a
    B. b
    C. c
    D. d
";

    #[test]
    fn parses_the_2026_layout_with_headers_wraps_and_reserve() {
        let t = parse_test("t26.txt", BOOKLET_2026);
        assert!(t.problems.is_empty(), "{:?}", t.problems);
        assert_eq!(t.questions.len(), 4);
        assert_eq!(t.questions[0].stem, "En el contexto actual de la Ciencia de Datos, ¿qué caracteriza al cuarto paradigma?");
        assert_eq!(t.questions[0].options[1], "El uso de grandes volúmenes de datos junto con técnicas computacionales para el descubrimiento.");
        assert_eq!(t.questions[2].stem, "Tercera pregunta con continuación tras salto de página", "a page header in the middle is dropped");
        assert!(!t.questions[2].reserve && t.questions[3].reserve);
        assert!(t.questions.iter().all(|q| q.options.len() == 4));
    }

    #[test]
    fn instruction_bullets_are_not_questions_and_markdown_is_escaped() {
        let t = parse_test("t26.txt", BOOKLET_2026);
        let q2 = &t.questions[1];
        assert_eq!(q2.stem, r"¿Qué valor tiene x\_n + 2 \* y?");
        assert_eq!(q2.options[0], r"1\. primero", "a leading «1.» must not become a list");
    }

    #[test]
    fn parses_the_2023_layout_with_dot_options_and_a_lone_page_number() {
        let t = parse_test("t23.txt", BOOKLET_2023);
        assert!(t.problems.is_empty(), "{:?}", t.problems);
        assert_eq!(t.questions.len(), 3);
        assert!(t.questions[2].reserve);
        assert_eq!(t.questions[0].options[3], "Delante de la capa completa");
    }

    #[test]
    fn a_question_with_three_options_is_an_error() {
        let text = "1.   Hola\n\n  A) a\n  B) b\n  C) c\n\n2.   Adiós\n\n  A) a\n  B) b\n  C) c\n  D) d\n";
        let t = parse_test("x", text);
        assert_eq!(t.problems.len(), 1);
        assert_eq!(t.problems[0].question, Some(1));
        assert!(t.problems[0].message.contains("3 alternativas"));
    }

    #[test]
    fn a_text_that_is_not_a_booklet_is_one_clear_error() {
        let t = parse_test("x", "Resolución de publicación de notas\nsin preguntas");
        assert!(t.questions.is_empty());
        assert!(t.problems[0].message.contains("pregunta 1"));
    }

    const KEY_2026: &str = "\
Preg. Respuesta Preg. Respuesta Preg. Respuesta EXTRA Respuesta
 1    B             3  A             101   B
 2 ANULADA          4  C             102   D

     Las preguntas válidas son las 1-100, excepto las siguientes preguntas anuladas que se sustituyen
     La pregunta anulada 2, se sustituye por la pregunta de reserva 101.
     El número total de preguntas válidas es de 100. Fecha 10 B
";

    #[test]
    fn parses_the_key_table_and_ignores_prose_after_it() {
        let k = parse_key("k", KEY_2026);
        assert!(k.problems.is_empty(), "{:?}", k.problems);
        assert_eq!(k.entries.len(), 6, "{:?}", k.entries);
        assert_eq!(k.entries[&1], KeyEntry::Answer(1));
        assert_eq!(k.entries[&2], KeyEntry::Annulled);
        assert_eq!(k.entries[&102], KeyEntry::Answer(3));
        assert_eq!(k.replacements, vec![(2, 101)]);
    }

    #[test]
    fn lowercase_annulled_and_a_reserve_column_in_the_2023_key() {
        let text = "  Preg.   Respuesta    Preg.   Respuesta\n    1      anulada      21         D\n    2         B           RESERVA\n                       71         B\n   PUBLICACIÓN\n   99 C\n";
        let k = parse_key("k23", text);
        assert_eq!(k.entries[&1], KeyEntry::Annulled);
        assert_eq!(k.entries[&21], KeyEntry::Answer(3));
        assert_eq!(k.entries[&71], KeyEntry::Answer(1));
        assert!(!k.entries.contains_key(&99), "after PUBLICACIÓN nothing is a key");
    }

    #[test]
    fn a_later_key_overrides_an_earlier_one() {
        let prov = parse_key("p", "Preg. Respuesta\n 1 A  2 B\n");
        let fin = parse_key("f", "Preg. Respuesta\n 1 ANULADA  2 C\n");
        let merged = merge_keys(prov, fin);
        assert_eq!(merged.entries[&1], KeyEntry::Annulled);
        assert_eq!(merged.entries[&2], KeyEntry::Answer(2));
    }

    #[test]
    fn building_the_exam_applies_key_annulments_and_replacements() {
        let booklet = parse_test("t", BOOKLET_2026);
        let key = parse_key("k", "Preg. Respuesta\n 1 B  2 ANULADA  3 A  4 C\n");
        let exam = build_exam("official:2026", booklet, key);
        assert_eq!(exam.errors(), 0, "{:?}", exam.problems);
        assert_eq!((exam.main_count(), exam.reserve_count(), exam.annulled_count()), (3, 1, 1));
        assert_eq!(exam.replacements, vec![(2, 4)]);
        assert_eq!(exam.questions[0].draft.correct, 1);
        assert!(exam.questions[1].annulled);
        assert_eq!(exam.questions[0].draft.source, "official:2026");
    }

    #[test]
    fn missing_and_impossible_keys_are_errors() {
        let booklet = parse_test("t", BOOKLET_2026);
        let key = parse_key("k", "Preg. Respuesta\n 1 B  3 A  9 C\n");
        let exam = build_exam("official:x", booklet, key);
        let messages: Vec<&str> = exam.problems.iter().map(|p| p.message.as_str()).collect();
        assert!(messages.iter().any(|m| m.contains("no tiene respuesta")), "{messages:?}");
        assert_eq!(exam.errors(), 2, "questions 2 and 4 have no key");
        assert!(exam.questions[1].key_missing);
        assert!(messages.iter().any(|m| m.contains("no está en el cuestionario")));
    }

    #[test]
    fn a_disagreement_with_the_tribunals_replacements_is_flagged() {
        let booklet = parse_test("t", BOOKLET_2026);
        let key = parse_key("k", "Preg. Respuesta\n 1 B  2 ANULADA  3 A  4 C\n   La pregunta anulada 2, se sustituye por la pregunta de reserva 7.\n");
        let exam = build_exam("o", booklet, key);
        assert!(exam.problems.iter().any(|p| p.message.contains("sustituciones")), "{:?}", exam.problems);
    }

    #[test]
    fn guesses_files_from_names() {
        let dir = std::env::temp_dir().join(format!("opotester-guess-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("D3")).unwrap();
        for f in ["D3/A6-D3-Test-Final.pdf", "D3/Correccion-D3-PUBLICACION.pdf", "D3/Soluciones-tipo-test-D3.pdf", "D3/A6-D3-casos.pdf", "A6-Tipo-test.zip", "plantprov1.pdf"] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let g = guess_files(&dir);
        assert!(g.test.unwrap().ends_with("A6-D3-Test-Final.pdf"));
        assert!(g.key.unwrap().ends_with("Correccion-D3-PUBLICACION.pdf"));
        assert!(g.provisional.unwrap().ends_with("plantprov1.pdf"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
