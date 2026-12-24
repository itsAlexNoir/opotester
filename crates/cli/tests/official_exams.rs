//! Phase 5 done-criterion: the 2026 and 2023 D3 exams can be played with their final keys and
//! official scoring. Skipped without `source_materials` / `pdftotext`.

use std::path::{Path, PathBuf};

use opotester_core::{TopicSuggester, builtin};
use opotester_import::{build_exam, extract_text, guess_files, merge_keys, parse_key, parse_test};
use opotester_store::{Store, bank, exams, questions, sessions};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials")
}

fn available() -> bool {
    root().join("cuestionarios").exists() && std::process::Command::new("pdftotext").arg("-v").output().is_ok()
}

fn import(store: &Store, year: &str, profile_id: &str) -> String {
    let files = guess_files(&root().join("cuestionarios").join(year));
    let mut key = parse_key("key", &extract_text(&files.key.unwrap()).unwrap());
    if let Some(p) = files.provisional {
        key = merge_keys(parse_key("prov", &extract_text(&p).unwrap()), key);
    }
    let exam = build_exam(&format!("official:{year}"), parse_test("test", &extract_text(&files.test.unwrap()).unwrap()), key);
    assert_eq!(exam.errors(), 0, "{:?}", exam.problems);
    let profile = builtin::profiles().unwrap().into_iter().find(|p| p.id == profile_id).unwrap();
    let syllabus = builtin::syllabi().unwrap().into_iter().find(|s| s.id == profile.syllabus).unwrap();
    let tagged = store.call_blocking(|c| bank::tagged_texts(c, "tec-d3")).unwrap();
    let topics = exam.suggest_topics(&TopicSuggester::new(&syllabus, &tagged), 0.05);
    let input = exam.to_input(profile_id, &format!("Examen {year}"), year.parse().ok(), &profile, "tec-d3", &topics);
    store.call_blocking(move |c| exams::import_exam(c, &input)).unwrap();
    profile_id.to_string()
}

/// Plays an exam answering the official key correctly for `right` questions of the main list
/// (in order), wrongly for the next `wrong`, blank for the rest; reserves answered correctly.
fn play(store: &Store, exam: &str, right: usize, wrong: usize) -> opotester_core::ScoreReport {
    let exam = exam.to_string();
    let id = store.call_blocking(move |c| exams::start_official(c, &exam, 1_000)).unwrap();
    let data = store.call_blocking(move |c| sessions::load_session(c, id)).unwrap().unwrap();
    let mut main_seen = 0;
    for (pos, (item, q)) in data.items.iter().zip(&data.questions).enumerate() {
        let chosen = if item.is_reserve {
            Some(q.correct as u8)
        } else {
            main_seen += 1;
            if main_seen <= right { Some(q.correct as u8) } else if main_seen <= right + wrong { Some(((q.correct + 1) % 4) as u8) } else { None }
        };
        store.call_blocking(move |c| sessions::save_item(c, id, pos, chosen, 0, false)).unwrap();
    }
    store.call_blocking(move |c| sessions::finish_session(c, id, 2_000)).unwrap()
}

#[test]
fn the_2026_exam_replays_with_its_key_annulments_and_scoring() {
    if !available() {
        eprintln!("skipped");
        return;
    }
    let store = Store::open_in_memory().unwrap();
    let id = import(&store, "2026", "tecnologos-opi-d3");
    let list = store.call_blocking(|c| exams::list_exams(c)).unwrap();
    assert_eq!((list[0].main, list[0].reserve, list[0].annulled, list[0].time_limit_min), (100, 5, 2, Some(90)));

    // Original order, reserve at the end, 90-minute clock.
    let sid = store.call_blocking({ let id = id.clone(); move |c| exams::start_official(c, &id, 0) }).unwrap();
    let data = store.call_blocking(move |c| sessions::load_session(c, sid)).unwrap().unwrap();
    assert_eq!(data.items.len(), 105);
    assert!(data.questions[0].stem.contains("cuarto paradigma"));
    assert!(data.items[9].annulled && data.items[99].annulled && data.items[100].is_reserve);
    assert_eq!(data.meta.deadline_ms, Some(90 * 60_000));
    store.call_blocking(move |c| sessions::delete_session(c, sid)).unwrap();

    // Everything right (annulled 10 and 100 are replaced by reserve 101 and 102, answered right):
    let perfect = play(&store, &id, 100, 0);
    assert_eq!((perfect.correct, perfect.wrong, perfect.blank, perfect.annulled, perfect.reserves_used), (100, 0, 0, 2, 2));
    assert!((perfect.total - 20.0).abs() < 1e-9 && perfect.passed);

    // 80 right, 18 wrong among the 98 valid main questions' first 98 → plus 2 reserves right:
    // main order: 100 slots, 2 annulled. right=82 covers slots 1-82 (80 valid + 2 annulled).
    let mixed = play(&store, &id, 80, 18);
    let valid_right = mixed.correct;
    assert_eq!(valid_right + mixed.wrong + mixed.blank, 100, "always 100 scored questions");
    let expected = (f64::from(mixed.correct) - f64::from(mixed.wrong) / 3.0) / 100.0 * 20.0;
    assert!((mixed.total - expected).abs() < 1e-9, "{} vs {expected}", mixed.total);

    // Nothing answered except the reserves → 2 reserves count, rest blank.
    let blank = play(&store, &id, 0, 0);
    assert_eq!((blank.correct, blank.wrong, blank.blank), (2, 0, 98));
    assert!((blank.total - 0.4).abs() < 1e-9);
}

#[test]
fn the_2023_exam_replays_on_its_own_70_question_scale() {
    if !available() {
        eprintln!("skipped");
        return;
    }
    let store = Store::open_in_memory().unwrap();
    let id = import(&store, "2023", "tecnologos-opi-d3-2023");
    let perfect = play(&store, &id, 70, 0);
    assert_eq!((perfect.correct, perfect.annulled, perfect.reserves_used), (70, 1, 1));
    assert!((perfect.total - 20.0).abs() < 1e-9);
    // The 2023 penalty is 25 %. Slot 1 is annulled, so the 69 remaining main questions plus
    // reserve 71 are the 70 scored ones: 46 right + the right reserve = 47 right, 23 wrong.
    let published = play(&store, &id, 47, 23);
    assert_eq!((published.correct, published.wrong, published.blank), (47, 23, 0));
    assert!((published.total - 11.79).abs() < 0.006, "the tribunal published 11,79; got {:.4}", published.total);
}

#[test]
fn replaying_an_exam_feeds_the_bank_but_annulled_questions_stay_out_of_practice() {
    if !available() {
        eprintln!("skipped");
        return;
    }
    let store = Store::open_in_memory().unwrap();
    import(&store, "2026", "tecnologos-opi-d3");
    assert_eq!(store.call_blocking(|c| questions::question_count(c)).unwrap(), 103, "105 questions, 2 annulled retired");
}
