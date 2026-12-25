//! Official exams: stored once with their own rules, replayable in the original order.

use opotester_core::{ExamInput, ExamProfile, Mode, TestConfig};
use rusqlite::{Connection, OptionalExtension, params};

use crate::questions::{ImportStats, upsert_in};
use crate::sessions::{NewItem, create_session_rows};
use crate::{Error, Result};

/// Imports (or re-imports) an exam. Idempotent: a second run updates keys and tags and replaces
/// the exam's list of items. Annulled questions are kept but retired, so they never show up in
/// practice; one that is also in the user's own bank is left untouched.
pub fn import_exam(conn: &mut Connection, input: &ExamInput) -> Result<ImportStats> {
    let tx = conn.transaction()?;
    let mut stats = ImportStats::default();
    let mut ids = Vec::with_capacity(input.items.len());
    for item in &input.items {
        if item.annulled {
            // There is no valid key, so never overwrite an existing question with the placeholder.
            let hash = item.draft.hash();
            if let Some(id) = tx.query_row("SELECT id FROM question WHERE hash = ?1", [&hash], |r| r.get::<_, i64>(0)).optional()? {
                stats.unchanged += 1;
                ids.push(id);
                continue;
            }
        }
        let (s, got) = upsert_in(&tx, std::slice::from_ref(&item.draft))?;
        stats.inserted += s.inserted;
        stats.updated += s.updated;
        stats.unchanged += s.unchanged;
        ids.push(got[0]);
    }
    // Retire annulled questions that belong to this exam's own source; restore the others.
    for (item, id) in input.items.iter().zip(&ids) {
        tx.execute("UPDATE question SET retired = ?2 WHERE id = ?1 AND source = ?3", params![id, item.annulled, input.source])?;
    }
    tx.execute("DELETE FROM exam WHERE id = ?1", [&input.id])?;
    tx.execute(
        "INSERT INTO exam (id, name, year, profile_id, profile_json, source) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![input.id, input.name, input.year, input.profile.id, serde_json::to_string(&input.profile)?, input.source],
    )?;
    for (position, (item, id)) in input.items.iter().zip(&ids).enumerate() {
        tx.execute(
            "INSERT INTO exam_item (exam_id, position, number, question_id, section_id, is_reserve, annulled) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![input.id, position as i64, item.number, id, item.section_id, item.reserve, item.annulled],
        )?;
    }
    tx.commit()?;
    Ok(stats)
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExamSummary {
    pub id: String,
    pub name: String,
    pub year: Option<i32>,
    pub profile_id: String,
    pub syllabus: String,
    pub main: u32,
    pub reserve: u32,
    pub annulled: u32,
    pub time_limit_min: Option<u32>,
}

pub fn list_exams(conn: &Connection) -> Result<Vec<ExamSummary>> {
    let mut stmt = conn.prepare(
        "SELECT e.id, e.name, e.year, e.profile_id, e.profile_json,
                (SELECT count(*) FROM exam_item i WHERE i.exam_id = e.id AND i.is_reserve = 0),
                (SELECT count(*) FROM exam_item i WHERE i.exam_id = e.id AND i.is_reserve = 1),
                (SELECT count(*) FROM exam_item i WHERE i.exam_id = e.id AND i.annulled = 1)
         FROM exam e ORDER BY e.year DESC, e.name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i32>>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, u32>(5)?, r.get::<_, u32>(6)?, r.get::<_, u32>(7)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, year, profile_id, json, main, reserve, annulled) = row?;
        let profile: ExamProfile = serde_json::from_str(&json)?;
        out.push(ExamSummary { id, name, year, profile_id, syllabus: profile.syllabus.clone(), main, reserve, annulled, time_limit_min: profile.time_limit_min });
    }
    Ok(out)
}

pub fn delete_exam(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM exam WHERE id = ?1", [id])?;
    Ok(())
}

/// Starts a replay of an official exam: every question in the original order (reserve ones at
/// the end), the exam's own time limit and scoring, annulments applied when it is scored.
pub fn start_official(conn: &mut Connection, exam_id: &str, now_ms: i64) -> Result<i64> {
    let (name, json): (String, String) = conn
        .query_row("SELECT name, profile_json FROM exam WHERE id = ?1", [exam_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(|| Error::Invalid(format!("no existe el examen «{exam_id}»")))?;
    let profile: ExamProfile = serde_json::from_str(&json)?;
    let mut stmt = conn.prepare(
        "SELECT i.question_id, i.section_id, i.is_reserve, i.annulled, (SELECT count(*) FROM option o WHERE o.question_id = i.question_id)
         FROM exam_item i WHERE i.exam_id = ?1 ORDER BY i.position",
    )?;
    let items: Vec<NewItem> = stmt
        .query_map([exam_id], |r| {
            let n: u8 = r.get(4)?;
            Ok(NewItem { question_id: r.get(0)?, section_id: r.get(1)?, option_order: (0..n).collect(), is_reserve: r.get(2)?, annulled: r.get(3)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    drop(stmt);
    let cfg = TestConfig { label: name, mode: Mode::Exam, shuffle_questions: false, shuffle_options: false, ..TestConfig::official(&profile) };
    create_session_rows(conn, &profile, &cfg, &items, now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use crate::sessions::{finish_session, load_session, save_item};
    use opotester_core::{ExamItemInput, QuestionDraft, TopicRef, builtin};

    fn profile() -> ExamProfile {
        let mut p = builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap();
        // A small exam: 4 questions + 2 reserve.
        p.sections[0].questions = 4;
        p.sections[0].reserve = 2;
        p.scoring.max_score = 20.0;
        p.scoring.pass_min = 10.0;
        p.time_limit_min = Some(30);
        p
    }

    fn item(number: u32, correct: usize, reserve: bool, annulled: bool) -> ExamItemInput {
        ExamItemInput {
            number,
            reserve,
            annulled,
            section_id: "all".into(),
            draft: QuestionDraft {
                number,
                stem: format!("Pregunta oficial {number}"),
                options: vec!["a".into(), "b".into(), "c".into(), "d".into()],
                correct,
                explanation: None,
                reference: None,
                source: "official:test".into(),
                topics: vec![TopicRef::new("tec-d3", 1)],
            },
        }
    }

    fn input() -> ExamInput {
        // Questions 1-4, question 2 annulled; reserve 5 (valid) and 6.
        ExamInput {
            id: "t".into(),
            name: "Examen de prueba".into(),
            year: Some(2026),
            profile: profile(),
            source: "official:test".into(),
            items: vec![item(1, 0, false, false), item(2, 0, false, true), item(3, 2, false, false), item(4, 3, false, false), item(5, 1, true, false), item(6, 0, true, false)],
        }
    }

    #[test]
    fn import_is_idempotent_and_retires_annulled_questions() {
        let store = Store::open_in_memory().unwrap();
        let i = input();
        let stats = store.call_blocking({ let i = i.clone(); move |c| import_exam(c, &i) }).unwrap();
        assert_eq!((stats.inserted, stats.unchanged), (6, 0));
        let again = store.call_blocking({ let i = i.clone(); move |c| import_exam(c, &i) }).unwrap();
        assert_eq!((again.inserted, again.updated, again.unchanged), (0, 0, 6));
        let (active, retired): (i64, i64) = store
            .call_blocking(|c| Ok((c.query_row("SELECT count(*) FROM question WHERE retired = 0", [], |r| r.get(0))?, c.query_row("SELECT count(*) FROM question WHERE retired = 1", [], |r| r.get(0))?)))
            .unwrap();
        assert_eq!((active, retired), (5, 1), "the annulled one is out of the practice bank");
        let list = store.call_blocking(|c| list_exams(c)).unwrap();
        assert_eq!((list[0].main, list[0].reserve, list[0].annulled, list[0].time_limit_min), (4, 2, 1, Some(30)));
    }

    #[test]
    fn a_corrected_key_updates_the_question_and_an_annulled_twin_in_the_own_bank_is_left_alone() {
        let store = Store::open_in_memory().unwrap();
        // The user already has question 2 in their own bank, with a real key.
        let mut own = item(2, 3, false, false).draft;
        own.source = "own:x".into();
        store.call_blocking(move |c| crate::questions::upsert_questions(c, &[own])).unwrap();
        let mut i = input();
        store.call_blocking({ let i = i.clone(); move |c| import_exam(c, &i) }).unwrap();
        let q2 = store.call_blocking(|c| crate::questions::search(c, "Pregunta oficial 2", 5)).unwrap();
        let stored = store.call_blocking(move |c| crate::questions::get_question(c, q2[0])).unwrap().unwrap();
        assert_eq!(stored.correct, 3, "placeholder key did not overwrite the own question");
        let retired: i64 = store.call_blocking(|c| Ok(c.query_row("SELECT count(*) FROM question WHERE retired = 1", [], |r| r.get(0))?)).unwrap();
        assert_eq!(retired, 0, "an own-bank question is never retired by an exam");

        // A key correction on a normal question.
        i.items[2].draft.correct = 1;
        let stats = store.call_blocking(move |c| import_exam(c, &i)).unwrap();
        assert_eq!(stats.updated, 1);
    }

    #[test]
    fn replaying_scores_with_the_exams_own_rules_annulment_and_reserve() {
        let store = Store::open_in_memory().unwrap();
        store.call_blocking(|c| import_exam(c, &input())).unwrap();
        let id = store.call_blocking(|c| start_official(c, "t", 1_000)).unwrap();
        let data = store.call_blocking(move |c| load_session(c, id)).unwrap().unwrap();
        assert_eq!(data.items.len(), 6);
        assert_eq!(data.meta.config.label, "Examen de prueba");
        assert_eq!(data.meta.deadline_ms, Some(1_000 + 30 * 60_000));
        assert!(data.items[4].is_reserve && data.items[1].annulled);
        assert_eq!(data.items.iter().map(|i| i.question_id).collect::<Vec<_>>().len(), 6);
        // Answer everything right except question 4 wrong; answer the annulled one wrongly and
        // the first reserve (its replacement) rightly.
        for (pos, chosen) in [(0usize, Some(0u8)), (1, Some(3)), (2, Some(2)), (3, Some(0)), (4, Some(1)), (5, None)] {
            store.call_blocking(move |c| save_item(c, id, pos, chosen, 0, false)).unwrap();
        }
        let r = store.call_blocking(move |c| finish_session(c, id, 9_000)).unwrap();
        // Effective items: 1 ✓, (2 → reserve 5 ✓), 3 ✓, 4 ✗ → 3 right, 1 wrong over 4 questions.
        assert_eq!((r.correct, r.wrong, r.blank, r.annulled, r.reserves_used), (3, 1, 0, 1, 1));
        let expected = (3.0 - 1.0 / 3.0) / 4.0 * 20.0;
        assert!((r.total - expected).abs() < 1e-9, "{} vs {}", r.total, expected);
        // The annulled question's wrong answer never reached the spaced review.
        let reviewed: i64 = store.call_blocking(|c| Ok(c.query_row("SELECT count(*) FROM review_state", [], |r| r.get(0))?)).unwrap();
        assert_eq!(reviewed, 4, "answers 1,3,4 and reserve 5; not the annulled 2");
    }

    #[test]
    fn candidates_know_which_exams_they_came_from() {
        let store = Store::open_in_memory().unwrap();
        // The user's own question 2 survives the annulment, but does not count as official.
        let mut own = item(2, 3, false, false).draft;
        own.source = "own:x".into();
        store.call_blocking(move |c| crate::questions::upsert_questions(c, &[own])).unwrap();
        let mut extra = item(99, 0, false, false).draft;
        extra.stem = "Pregunta propia".into();
        extra.source = "own:x".into();
        store.call_blocking(move |c| crate::questions::upsert_questions(c, &[extra])).unwrap();
        store.call_blocking(|c| import_exam(c, &input())).unwrap();
        let cands = store.call_blocking(|c| crate::review::candidates(c, "tec-d3", 0)).unwrap();
        let official: Vec<_> = cands.iter().filter(|c| c.exams == ["t"]).collect();
        assert_eq!(official.len(), 5, "1, 3, 4 and both reserves");
        assert_eq!(cands.iter().filter(|c| c.exams.is_empty()).count(), 2, "own 99 and the annulled 2");
        let cfg = TestConfig::from_official_exams("x", 50, vec![]);
        assert_eq!(opotester_core::available(&cfg, &cands), 5);
    }

    #[test]
    fn unknown_exam_is_a_clear_error() {
        let store = Store::open_in_memory().unwrap();
        let err = store.call_blocking(|c| start_official(c, "nope", 0)).unwrap_err();
        assert!(err.to_string().contains("nope"));
    }
}
