//! Runs the importer over the real question bank. Skipped when `source_materials` is absent
//! (for example on a machine that does not have the Nextcloud folder).

use std::collections::HashSet;
use std::path::Path;

use opotester_import::{Format, scan};

#[test]
fn the_whole_own_bank_imports_cleanly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials/temas/D3");
    if !dir.is_dir() {
        eprintln!("omitido: no existe {}", dir.display());
        return;
    }
    let preview = scan(&dir, "tec-d3").unwrap();
    let problems: Vec<String> = preview.files.iter().flat_map(|f| f.problems.iter().map(ToString::to_string)).collect();

    assert!(preview.unreadable.is_empty(), "{:?}", preview.unreadable);
    assert_eq!(preview.files.len(), 60);
    assert_eq!(preview.error_count(), 0, "{problems:#?}");
    assert_eq!(preview.question_count(), 944, "{problems:#?}");

    // The only cosmetic slip in the bank: tema 45, question 5 (`d)oro, …` without a space).
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].starts_with("45_") && problems[0].contains("(pregunta 5)") && problems[0].contains("falta un espacio"), "{}", problems[0]);

    // One file per topic 1..=60, in order, with the format split found by the survey.
    let topics: Vec<u32> = preview.files.iter().map(|f| f.topic.unwrap()).collect();
    assert_eq!(topics, (1..=60).collect::<Vec<_>>());
    let keyed = preview.files.iter().filter(|f| f.format == Format::KeyedParagraphs).count();
    let marked = preview.files.iter().filter(|f| f.format == Format::Marked).count();
    assert_eq!((keyed, marked), (44, 16));

    // Every question is complete and no two questions are the same.
    let mut hashes = HashSet::new();
    for d in preview.drafts() {
        assert_eq!(d.options.len(), 4, "{} q{}", d.source, d.number);
        assert!(d.correct < 4);
        assert!(!d.stem.is_empty() && d.options.iter().all(|o| !o.is_empty()), "{} q{}", d.source, d.number);
        assert!(hashes.insert(d.hash()), "duplicada: {} q{}", d.source, d.number);
        assert_eq!(d.topics.len(), 1);
    }
    // Explanations: all of format B, and most of format A.
    let with_explanation = preview.drafts().filter(|d| d.explanation.is_some()).count();
    assert!(with_explanation >= 600, "solo {with_explanation} con explicación");
}
