//! The embedded PDFium text must lead the exam parsers to the same result as `pdftotext -layout`
//! did. Skipped without `source_materials`, `pdftotext` (only used here, for comparison) or PDFium.

use std::path::{Path, PathBuf};
use std::process::Command;

use opotester_import::pdf_text::pdf_layout_text;
use opotester_import::{build_exam, guess_files, parse_key, parse_test};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials/cuestionarios")
}

fn pdftotext(path: &Path) -> Option<String> {
    let out = Command::new("pdftotext").arg("-layout").arg(path).arg("-").output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Everything the exam parsers produce, with whitespace squashed so layout differences do not count.
fn summary(test_text: &str, key_text: &str) -> Vec<String> {
    let exam = build_exam("official:test", parse_test("test", test_text), parse_key("key", key_text));
    let mut out = vec![format!("replacements {:?}", exam.replacements), format!("errors {}", exam.errors())];
    for q in &exam.questions {
        out.push(format!(
            "{} reserve={} annulled={} correct={} | {} | {}",
            q.number,
            q.reserve,
            q.annulled,
            q.draft.correct,
            squash(&q.draft.stem),
            q.draft.options.iter().map(|o| squash(o)).collect::<Vec<_>>().join(" / ")
        ));
    }
    out
}

fn compare(year: &str) {
    let dir = root().join(year);
    if !dir.exists() {
        eprintln!("skipped: no source_materials");
        return;
    }
    let files = guess_files(&dir);
    let (test, key) = (files.test.expect("booklet"), files.key.expect("key"));
    let (Some(old_test), Some(old_key)) = (pdftotext(&test), pdftotext(&key)) else {
        eprintln!("skipped: no pdftotext");
        return;
    };
    let (new_test, new_key) = match (pdf_layout_text(&test), pdf_layout_text(&key)) {
        (Ok(t), Ok(k)) => (t, k),
        (Err(opotester_import::pdf_text::PdfTextError::NoLibrary(why)), _) | (_, Err(opotester_import::pdf_text::PdfTextError::NoLibrary(why))) => {
            eprintln!("skipped: no PDFium library ({why})");
            return;
        }
        (Err(e), _) | (_, Err(e)) => panic!("PDFium could not read the exam: {e}"),
    };
    let (old, new) = (summary(&old_test, &old_key), summary(&new_test, &new_key));
    let diffs: Vec<String> = old.iter().zip(&new).filter(|(a, b)| a != b).map(|(a, b)| format!("- {a}\n+ {b}")).collect();
    assert_eq!(old.len(), new.len(), "different number of questions");
    assert!(diffs.is_empty(), "{} differences:\n{}", diffs.len(), diffs.iter().take(6).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn exam_2026_gives_the_same_questions_and_key() {
    compare("2026");
}

#[test]
fn exam_2023_gives_the_same_questions_and_key() {
    compare("2023");
}

