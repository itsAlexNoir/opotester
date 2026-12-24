//! Tests in progress and finished: creation, autosave, scoring, history.

use opotester_core::review::{ReviewState, after_answer};
use opotester_core::{ExamProfile, Item, Mode, Outcome, PlannedItem, ScoreReport, TestConfig, Timer, score};
use rusqlite::{Connection, OptionalExtension, params};

use crate::questions::{StoredQuestion, get_question};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct SessionItem {
    pub position: usize,
    pub question_id: i64,
    pub section_id: String,
    /// Original option indices in display order.
    pub option_order: Vec<u8>,
    /// Original index of the option the user chose.
    pub chosen: Option<u8>,
    /// Bit `i` set = original option `i` was ruled out.
    pub struck_mask: u32,
    pub flagged: bool,
    pub time_spent_ms: i64,
    /// Reserve question of an official exam: only scored if a main question was annulled.
    pub is_reserve: bool,
    /// Annulled by the tribunal: it does not score and a reserve question takes its place.
    pub annulled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionMeta {
    pub id: i64,
    /// The profile the test is scored with (the real one, or a proportional copy).
    pub profile: ExamProfile,
    pub mode: Mode,
    pub config: TestConfig,
    pub started_at: i64,
    pub deadline_ms: Option<i64>,
    pub finished_at: Option<i64>,
    pub score: Option<ScoreReport>,
}

/// A session with its questions, aligned by position.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionData {
    pub meta: SessionMeta,
    pub items: Vec<SessionItem>,
    pub questions: Vec<StoredQuestion>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionSummary {
    pub id: i64,
    pub label: String,
    pub mode: Mode,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub questions: u32,
    pub answered: u32,
    pub score: Option<f64>,
    pub max: Option<f64>,
    pub passed: Option<bool>,
}

/// One question of a test about to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    pub question_id: i64,
    pub section_id: String,
    pub option_order: Vec<u8>,
    pub is_reserve: bool,
    pub annulled: bool,
}

pub fn create_session(conn: &mut Connection, scoring: &ExamProfile, cfg: &TestConfig, items: &[PlannedItem], now_ms: i64) -> Result<i64> {
    let rows: Vec<NewItem> = items
        .iter()
        .map(|i| NewItem { question_id: i.question_id, section_id: i.section_id.clone(), option_order: i.option_order.clone(), is_reserve: false, annulled: false })
        .collect();
    create_session_rows(conn, scoring, cfg, &rows, now_ms)
}

pub fn create_session_rows(conn: &mut Connection, scoring: &ExamProfile, cfg: &TestConfig, items: &[NewItem], now_ms: i64) -> Result<i64> {
    let deadline = match cfg.timer {
        Timer::Countdown { minutes } => Some(now_ms + i64::from(minutes) * 60_000),
        _ => None,
    };
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO test_session (profile_id, profile_json, mode, config_json, started_at, deadline_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![scoring.id, serde_json::to_string(scoring)?, cfg.mode.as_str(), serde_json::to_string(cfg)?, now_ms, deadline],
    )?;
    let id = tx.last_insert_rowid();
    {
        let mut stmt = tx.prepare(
            "INSERT INTO session_item (session_id, position, question_id, section_id, option_order, is_reserve, annulled) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (position, item) in items.iter().enumerate() {
            stmt.execute(params![id, position as i64, item.question_id, item.section_id, serde_json::to_string(&item.option_order)?, item.is_reserve, item.annulled])?;
        }
    }
    tx.commit()?;
    Ok(id)
}

/// Raw `test_session` columns: id, profile, mode, config, started_at, deadline_ms, finished_at, score.
type MetaRow = (i64, String, String, String, i64, Option<i64>, Option<i64>, Option<String>);

fn meta_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MetaRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
}

pub fn load_meta(conn: &Connection, id: i64) -> Result<Option<SessionMeta>> {
    let row = conn
        .query_row(
            "SELECT id, profile_json, mode, config_json, started_at, deadline_ms, finished_at, score_json FROM test_session WHERE id = ?1",
            [id],
            meta_from_row,
        )
        .optional()?;
    let Some((id, profile, mode, config, started_at, deadline_ms, finished_at, score)) = row else { return Ok(None) };
    Ok(Some(SessionMeta {
        id,
        profile: serde_json::from_str(&profile)?,
        mode: Mode::parse(&mode).unwrap_or(Mode::Practice),
        config: serde_json::from_str(&config)?,
        started_at,
        deadline_ms,
        finished_at,
        score: score.map(|s| serde_json::from_str(&s)).transpose()?,
    }))
}

pub fn load_session(conn: &Connection, id: i64) -> Result<Option<SessionData>> {
    let Some(meta) = load_meta(conn, id)? else { return Ok(None) };
    let mut stmt = conn.prepare(
        "SELECT position, question_id, section_id, option_order, chosen, struck_mask, flagged, time_spent_ms, is_reserve, annulled
         FROM session_item WHERE session_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<i64>>(4)?, r.get::<_, i64>(5)?, r.get::<_, bool>(6)?, r.get::<_, i64>(7)?, r.get::<_, bool>(8)?, r.get::<_, bool>(9)?))
    })?;
    let mut items = Vec::new();
    for row in rows {
        let (position, question_id, section_id, order, chosen, mask, flagged, time, is_reserve, annulled) = row?;
        items.push(SessionItem {
            position: position as usize,
            question_id,
            section_id,
            option_order: serde_json::from_str(&order)?,
            chosen: chosen.map(|c| c as u8),
            struck_mask: mask as u32,
            flagged,
            time_spent_ms: time,
            is_reserve,
            annulled,
        });
    }
    let mut questions = Vec::with_capacity(items.len());
    for item in &items {
        questions.push(get_question(conn, item.question_id)?.ok_or(Error::Sqlite(rusqlite::Error::QueryReturnedNoRows))?);
    }
    Ok(Some(SessionData { meta, items, questions }))
}

/// Autosave of one answer, strike-out set and flag.
pub fn save_item(conn: &Connection, session: i64, position: usize, chosen: Option<u8>, struck_mask: u32, flagged: bool) -> Result<()> {
    conn.execute(
        "UPDATE session_item SET chosen = ?3, struck_mask = ?4, flagged = ?5 WHERE session_id = ?1 AND position = ?2",
        params![session, position as i64, chosen.map(i64::from), i64::from(struck_mask), flagged],
    )?;
    Ok(())
}

/// `(position, milliseconds)` pairs, overwriting the stored time.
pub fn save_times(conn: &mut Connection, session: i64, times: &[(usize, i64)]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare("UPDATE session_item SET time_spent_ms = ?3 WHERE session_id = ?1 AND position = ?2")?;
        for (p, ms) in times {
            stmt.execute(params![session, *p as i64, ms])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Moves the clock forward after a pause: the time spent paused is not time spent in the test.
pub fn shift_clock(conn: &Connection, session: i64, delta_ms: i64) -> Result<()> {
    conn.execute(
        "UPDATE test_session SET started_at = started_at + ?2, deadline_ms = deadline_ms + ?2 WHERE id = ?1 AND finished_at IS NULL",
        params![session, delta_ms],
    )?;
    Ok(())
}

pub fn delete_session(conn: &Connection, session: i64) -> Result<()> {
    conn.execute("DELETE FROM test_session WHERE id = ?1", [session])?;
    Ok(())
}

/// How one item turned out, given the answer key.
pub fn outcome(chosen: Option<u8>, correct: usize) -> Outcome {
    match chosen {
        None => Outcome::Blank,
        Some(c) if usize::from(c) == correct => Outcome::Correct,
        Some(_) => Outcome::Wrong,
    }
}

/// Scores a session as it stands (also used for a live "so far" figure).
pub fn score_session(data: &SessionData) -> Result<ScoreReport> {
    let item = |i: &SessionItem, q: &StoredQuestion| {
        if i.annulled { Item::annulled(i.section_id.clone()) } else { Item::new(i.section_id.clone(), outcome(i.chosen, q.correct)) }
    };
    let (mut main, mut reserve) = (Vec::new(), Vec::new());
    for (i, q) in data.items.iter().zip(&data.questions) {
        if i.is_reserve { reserve.push(item(i, q)) } else { main.push(item(i, q)) }
    }
    score(&data.meta.profile, &main, &reserve).map_err(|e| Error::Mapping(e.to_string()))
}

/// Updates the spaced-review state of one question.
pub fn record_review(conn: &Connection, question: i64, correct: bool, now_ms: i64) -> Result<()> {
    let previous = conn
        .query_row("SELECT box, due_at, streak FROM review_state WHERE question_id = ?1", [question], |r| {
            Ok(ReviewState { box_no: r.get::<_, u8>(0)?, due_at: r.get(1)?, streak: r.get(2)? })
        })
        .optional()?;
    let next = after_answer(previous, correct, now_ms);
    conn.execute(
        "INSERT INTO review_state (question_id, box, due_at, streak, last_correct, last_seen_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(question_id) DO UPDATE SET box = ?2, due_at = ?3, streak = ?4, last_correct = ?5, last_seen_at = ?6",
        params![question, next.box_no, next.due_at, next.streak, correct, now_ms],
    )?;
    Ok(())
}

/// Ends a test: stores its score and, for exams, feeds every answered question into the spaced
/// review (practice already did so answer by answer). Safe to call twice.
pub fn finish_session(conn: &mut Connection, id: i64, now_ms: i64) -> Result<ScoreReport> {
    let data = load_session(conn, id)?.ok_or(Error::Sqlite(rusqlite::Error::QueryReturnedNoRows))?;
    let report = score_session(&data)?;
    if data.meta.finished_at.is_some() {
        return Ok(report);
    }
    let tx = conn.transaction()?;
    tx.execute("UPDATE test_session SET finished_at = ?2, score_json = ?3 WHERE id = ?1", params![id, now_ms, serde_json::to_string(&report)?])?;
    if data.meta.mode == Mode::Exam {
        for (item, q) in data.items.iter().zip(&data.questions) {
            if item.annulled {
                continue;
            }
            if let Some(c) = item.chosen {
                record_review(&tx, q.id, usize::from(c) == q.correct, now_ms)?;
            }
        }
    }
    tx.commit()?;
    Ok(report)
}

fn summary_from(conn: &Connection, id: i64) -> Result<Option<SessionSummary>> {
    let row = conn
        .query_row(
            "SELECT s.config_json, s.mode, s.started_at, s.finished_at, s.score_json,
                    (SELECT count(*) FROM session_item WHERE session_id = s.id),
                    (SELECT count(*) FROM session_item WHERE session_id = s.id AND chosen IS NOT NULL)
             FROM test_session s WHERE s.id = ?1",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, u32>(5)?, r.get::<_, u32>(6)?)),
        )
        .optional()?;
    let Some((config, mode, started_at, finished_at, score_json, questions, answered)) = row else { return Ok(None) };
    let cfg: TestConfig = serde_json::from_str(&config)?;
    let report: Option<ScoreReport> = score_json.map(|s| serde_json::from_str(&s)).transpose()?;
    Ok(Some(SessionSummary {
        id,
        label: cfg.label,
        mode: Mode::parse(&mode).unwrap_or(Mode::Practice),
        started_at,
        finished_at,
        questions,
        answered,
        score: report.as_ref().map(|r| r.total),
        max: report.as_ref().map(|r| r.max),
        passed: report.as_ref().map(|r| r.passed),
    }))
}

/// Latest sessions, newest first.
pub fn list_sessions(conn: &Connection, limit: u32) -> Result<Vec<SessionSummary>> {
    let ids: Vec<i64> = conn
        .prepare("SELECT id FROM test_session ORDER BY started_at DESC, id DESC LIMIT ?1")?
        .query_map([limit], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.extend(summary_from(conn, id)?);
    }
    Ok(out)
}

/// The most recent test that was started and never finished, if any.
pub fn unfinished_session(conn: &Connection) -> Result<Option<SessionSummary>> {
    let id: Option<i64> =
        conn.query_row("SELECT id FROM test_session WHERE finished_at IS NULL ORDER BY started_at DESC, id DESC LIMIT 1", [], |r| r.get(0)).optional()?;
    id.map_or(Ok(None), |id| summary_from(conn, id))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Store, questions::upsert_questions};
    use opotester_core::{QuestionDraft, TopicRef, builtin, plan};

    pub(crate) fn seed_bank(store: &Store, n: usize) {
        let drafts: Vec<QuestionDraft> = (0..n)
            .map(|i| QuestionDraft {
                number: i as u32 + 1,
                stem: format!("Pregunta {i}"),
                options: vec!["a".into(), "b".into(), "c".into(), format!("d{i}")],
                correct: i % 4,
                explanation: Some(format!("porque {i}")),
                reference: None,
                source: "own:t".into(),
                topics: vec![TopicRef::new("tec-d3", (i % 60) as u32 + 1)],
            })
            .collect();
        store.call_blocking(move |c| upsert_questions(c, &drafts)).unwrap();
    }

    fn profile() -> ExamProfile {
        builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap()
    }

    fn start(store: &Store, cfg: TestConfig, _n: usize) -> i64 {
        let p = profile();
        let cands = store.call_blocking(|c| crate::review::candidates(c, "tec-d3", 0)).unwrap();
        let planned = plan(&p, &cfg, &cands, 1);
        let scoring = planned.scoring.clone();
        store.call_blocking(move |c| create_session(c, &scoring, &cfg, &planned.items, 1_000)).unwrap()
    }

    #[test]
    fn create_load_and_autosave_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 30);
        let mut cfg = TestConfig::practice("prueba", 10);
        cfg.shuffle_options = true;
        let id = start(&store, cfg, 10);
        let data = store.call_blocking(move |c| load_session(c, id)).unwrap().unwrap();
        assert_eq!(data.items.len(), 10);
        assert_eq!(data.questions.len(), 10);
        assert!(data.items.iter().all(|i| i.chosen.is_none()));
        assert_eq!(data.meta.profile.total_questions(), 10);

        store.call_blocking(move |c| save_item(c, id, 3, Some(2), 0b0011, true)).unwrap();
        let again = store.call_blocking(move |c| load_session(c, id)).unwrap().unwrap();
        assert_eq!((again.items[3].chosen, again.items[3].struck_mask, again.items[3].flagged), (Some(2), 3, true));
        assert_eq!(again.items[3].option_order, data.items[3].option_order, "shuffled order survives a reload");
    }

    #[test]
    fn exam_score_matches_a_hand_calculation_and_feeds_the_review() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 30);
        let mut cfg = TestConfig::practice("examen", 10);
        cfg.mode = Mode::Exam;
        cfg.shuffle_questions = false;
        cfg.review_first = false;
        let id = start(&store, cfg, 10);
        let data = store.call_blocking(move |c| load_session(c, id)).unwrap().unwrap();
        // 6 right, 2 wrong, 2 blank.
        for (p, item) in data.items.iter().enumerate() {
            let (position, correct) = (item.position, data.questions[p].correct as u8);
            let chosen = match p {
                0..=5 => Some(correct),
                6 | 7 => Some((correct + 1) % 4),
                _ => None,
            };
            store.call_blocking(move |c| save_item(c, id, position, chosen, 0, false)).unwrap();
        }
        let report = store.call_blocking(move |c| finish_session(c, id, 5_000)).unwrap();
        assert_eq!((report.correct, report.wrong, report.blank), (6, 2, 2));
        // net 6 − 2/3 = 5.333… over 10 questions, on a 20-point scale → 10.666…
        assert!((report.total - (6.0 - 2.0 / 3.0) / 10.0 * 20.0).abs() < 1e-9, "{}", report.total);
        assert!(report.passed);

        let again = store.call_blocking(move |c| finish_session(c, id, 9_999)).unwrap();
        assert_eq!(again.total, report.total, "finishing twice changes nothing");
        let finished_at: i64 = store.call_blocking(move |c| Ok(c.query_row("SELECT finished_at FROM test_session WHERE id = ?1", [id], |r| r.get(0))?)).unwrap();
        assert_eq!(finished_at, 5_000);

        let (reviewed, failed): (i64, i64) = store
            .call_blocking(|c| Ok((c.query_row("SELECT count(*) FROM review_state", [], |r| r.get(0))?, c.query_row("SELECT count(*) FROM review_state WHERE last_correct = 0", [], |r| r.get(0))?)))
            .unwrap();
        assert_eq!((reviewed, failed), (8, 2), "blanks are not evidence");
        let summary = store.call_blocking(|c| list_sessions(c, 5)).unwrap();
        assert_eq!(summary.len(), 1);
        assert_eq!((summary[0].answered, summary[0].questions, summary[0].passed), (8, 10, Some(true)));
        assert!(store.call_blocking(|c| unfinished_session(c)).unwrap().is_none());
    }

    #[test]
    fn unfinished_sessions_are_found_and_the_clock_shifts_on_pause() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 20);
        let mut cfg = TestConfig::official(&profile());
        cfg.count = 10;
        cfg.official = false;
        let id = start(&store, cfg, 10);
        let open = store.call_blocking(|c| unfinished_session(c)).unwrap().unwrap();
        assert_eq!((open.id, open.finished_at), (id, None));
        store.call_blocking(move |c| shift_clock(c, id, 60_000)).unwrap();
        let meta = store.call_blocking(move |c| load_meta(c, id)).unwrap().unwrap();
        assert_eq!(meta.started_at, 1_000 + 60_000);
        assert_eq!(meta.deadline_ms, Some(1_000 + 90 * 60_000 + 60_000));
        store.call_blocking(move |c| delete_session(c, id)).unwrap();
        assert!(store.call_blocking(|c| unfinished_session(c)).unwrap().is_none());
    }

    #[test]
    fn a_full_100_question_mock_scores_like_the_hand_calculation() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 300);
        let p = profile();
        let id = start(&store, TestConfig::official(&p), 100);
        let data = store.call_blocking(move |c| load_session(c, id)).unwrap().unwrap();
        assert_eq!(data.items.len(), 100);
        assert_eq!(data.meta.profile, p, "a full mock is scored with the real profile");
        assert_eq!(data.meta.deadline_ms, Some(1_000 + 90 * 60_000), "90-minute countdown");
        // 70 right, 18 wrong, 12 blank: net 70 − 18/3 = 64 → 64/100 × 20 = 12.8 points.
        for (pos, q) in data.questions.iter().enumerate() {
            let correct = q.correct as u8;
            let chosen = match pos {
                0..=69 => Some(correct),
                70..=87 => Some((correct + 2) % 4),
                _ => None,
            };
            store.call_blocking(move |c| save_item(c, id, pos, chosen, 0, false)).unwrap();
        }
        let report = store.call_blocking(move |c| finish_session(c, id, 2_000)).unwrap();
        assert_eq!((report.correct, report.wrong, report.blank), (70, 18, 12));
        assert!((report.net - 64.0).abs() < 1e-9);
        assert!((report.total - 12.8).abs() < 1e-9, "{}", report.total);
        assert!(report.passed, "12.8 ≥ 10");
        // The score is stored, so the result screen shows the same figure later.
        let stored = store.call_blocking(move |c| load_meta(c, id)).unwrap().unwrap();
        assert_eq!(stored.score.unwrap().total, report.total);
    }

    #[test]
    fn wrong_answers_come_back_when_due_and_right_ones_wait() {
        use crate::review::{candidates, review_counts};
        const DAY: i64 = 86_400_000;
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 20);
        let mut cfg = TestConfig::practice("p", 10);
        cfg.shuffle_questions = false;
        cfg.review_first = false;
        let id = start(&store, cfg, 10);
        let data = store.call_blocking(move |c| load_session(c, id)).unwrap().unwrap();
        // Practice records each answer as it is given, at t = 0.
        let (mut right, mut wrong) = (vec![], vec![]);
        for (pos, q) in data.questions.iter().enumerate() {
            let ok = pos % 2 == 0;
            let chosen = if ok { q.correct as u8 } else { ((q.correct + 1) % 4) as u8 };
            let qid = q.id;
            store.call_blocking(move |c| { save_item(c, id, pos, Some(chosen), 0, false)?; record_review(c, qid, ok, 0) }).unwrap();
            if ok { right.push(q.id) } else { wrong.push(q.id) }
        }
        let at = |t: i64| store.call_blocking(move |c| candidates(c, "tec-d3", t)).unwrap();
        let due_ids = |t: i64| -> Vec<i64> { at(t).into_iter().filter(|c| c.due).map(|c| c.id).collect() };
        assert!(due_ids(0).is_empty(), "nothing is due the moment you answer");
        let mut tomorrow = due_ids(DAY + 1);
        tomorrow.sort_unstable();
        assert_eq!(tomorrow, wrong, "after a day exactly the mistakes are due");
        let mut in_a_week = due_ids(7 * DAY);
        in_a_week.sort_unstable();
        let mut everything: Vec<i64> = right.iter().chain(&wrong).copied().collect();
        everything.sort_unstable();
        assert_eq!(in_a_week, everything, "the 3-day box of the right ones has come round too");
        let counts = store.call_blocking(move |c| review_counts(c, DAY + 1)).unwrap();
        assert_eq!((counts.due, counts.failed, counts.boxes[0], counts.boxes[1]), (5, 5, 5, 5));

        // The preset built for it picks them first.
        let p = profile();
        let weekly = plan(&p, &TestConfig { count: 5, ..TestConfig::weekly_review() }, &at(DAY + 1), 4);
        let mut picked: Vec<i64> = weekly.items.iter().map(|i| i.question_id).collect();
        picked.sort_unstable();
        assert_eq!(picked, wrong, "the weekly review starts with what is due");
    }
}
