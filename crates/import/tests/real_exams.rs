//! The two official D3 exams, from the real PDFs. Skipped when `source_materials` is missing
//! or the PDFium library is not found (`tools/fetch_pdfium.sh`).

use std::path::{Path, PathBuf};

use opotester_import::{KeyEntry, build_exam, extract_text, guess_files, merge_keys, parse_key, parse_test};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials/cuestionarios")
}

fn available() -> bool {
    root().exists() && opotester_import::pdf_text::available()
}

#[test]
fn exam_2026_has_100_plus_5_with_two_annulled_and_their_replacements() {
    if !available() {
        eprintln!("skipped");
        return;
    }
    let files = guess_files(&root().join("2026"));
    let (test, key) = (files.test.expect("booklet found"), files.key.expect("key found"));
    let parsed = build_exam("official:2026", parse_test("test", &extract_text(&test).unwrap()), parse_key("key", &extract_text(&key).unwrap()));
    assert_eq!(parsed.errors(), 0, "{:#?}", parsed.problems);
    assert_eq!((parsed.main_count(), parsed.reserve_count(), parsed.annulled_count()), (100, 5, 2));
    assert_eq!(parsed.replacements, vec![(10, 101), (100, 102)], "same as the tribunal's resolution");
    assert!(parsed.problems.is_empty(), "no warnings either: {:#?}", parsed.problems);
    // Spot checks against the published key and the booklet.
    let q = |n: u32| parsed.questions.iter().find(|q| q.number == n).unwrap();
    assert_eq!(q(1).draft.correct, 1, "1-B");
    assert_eq!(q(3).draft.correct, 0, "3-A");
    assert!(q(1).draft.stem.contains("cuarto paradigma"));
    assert_eq!(q(105).draft.correct, 2, "105-C");
    assert!(q(101).reserve && q(101).draft.stem.contains("PCA"));
    assert!(parsed.questions.iter().all(|q| q.draft.options.len() == 4));
}

#[test]
fn exam_2023_has_70_plus_5_with_question_1_annulled_and_the_final_key_wins() {
    if !available() {
        eprintln!("skipped");
        return;
    }
    let files = guess_files(&root().join("2023"));
    let (test, fin, prov) = (files.test.expect("booklet"), files.key.expect("final key"), files.provisional.expect("provisional key"));
    assert!(fin.to_string_lossy().contains("plantdef") && prov.to_string_lossy().contains("plantprov"));
    let provisional = parse_key("prov", &extract_text(&prov).unwrap());
    let final_key = parse_key("final", &extract_text(&fin).unwrap());
    assert_eq!(final_key.entries.get(&1), Some(&KeyEntry::Annulled));
    let changed: Vec<u32> = provisional.entries.iter().filter(|(n, e)| final_key.entries.get(n) != Some(e)).map(|(n, _)| *n).collect();
    eprintln!("questions whose key changed between provisional and final: {changed:?}");
    let merged = merge_keys(provisional, final_key);
    let parsed = build_exam("official:2023", parse_test("test", &extract_text(&test).unwrap()), merged);
    assert_eq!(parsed.errors(), 0, "{:#?}", parsed.problems);
    assert_eq!((parsed.main_count(), parsed.reserve_count(), parsed.annulled_count()), (70, 5, 1));
    assert_eq!(parsed.replacements, vec![(1, 71)]);
    let q = |n: u32| parsed.questions.iter().find(|q| q.number == n).unwrap();
    assert_eq!(q(2).draft.correct, 1, "2-B");
    assert_eq!(q(21).draft.correct, 3, "21-D");
    assert_eq!(q(75).draft.correct, 0, "75-A");
    assert!(q(1).draft.stem.contains("pooling"));
}
