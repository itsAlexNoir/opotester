//! Raw material for the progress dashboard: finished tests and every answer given.

use opotester_core::progress::AnswerRecord;
use opotester_core::{ExamProfile, Mode, Outcome, ScoreReport};
use rusqlite::Connection;

use crate::review::question_topics;
use crate::Result;

#[derive(Debug, Clone, PartialEq)]
pub struct MockRow {
    pub session_id: i64,
    pub label: String,
    pub mode: Mode,
    pub syllabus: String,
    pub finished_at: i64,
    pub report: ScoreReport,
    /// Share of the exam's own penalty, as a fraction of one correct answer.
    pub penalty: f64,
}

impl MockRow {
    /// Questions that counted (after annulments).
    pub fn questions(&self) -> u32 {
        self.report.correct + self.report.wrong + self.report.blank
    }
}

/// Finished tests, oldest first.
pub fn finished_sessions(conn: &Connection) -> Result<Vec<MockRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, config_json, mode, finished_at, score_json, profile_json
         FROM test_session WHERE finished_at IS NOT NULL AND score_json IS NOT NULL ORDER BY finished_at, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (session_id, config, mode, finished_at, score, profile) = row?;
        let cfg: opotester_core::TestConfig = serde_json::from_str(&config)?;
        let profile: ExamProfile = serde_json::from_str(&profile)?;
        out.push(MockRow {
            session_id,
            label: cfg.label,
            mode: Mode::parse(&mode).unwrap_or(Mode::Practice),
            syllabus: profile.syllabus.clone(),
            finished_at,
            report: serde_json::from_str(&score)?,
            penalty: profile.scoring.penalty_per_wrong.to_f64(),
        });
    }
    Ok(out)
}

/// Every answer the user has given, with the topics of the question in `syllabus_id`.
/// Finished tests contribute blanks too; open practice tests only what was answered.
pub fn answer_records(conn: &Connection, syllabus_id: &str) -> Result<Vec<AnswerRecord>> {
    let topics = question_topics(conn, syllabus_id)?;
    let mut stmt = conn.prepare(
        "SELECT i.session_id, coalesce(s.finished_at, s.started_at), i.question_id, i.chosen,
                (SELECT o.is_correct FROM option o WHERE o.question_id = i.question_id AND o.position = i.chosen)
         FROM session_item i JOIN test_session s ON s.id = i.session_id
         WHERE i.annulled = 0
           AND (i.is_reserve = 0 OR i.chosen IS NOT NULL)
           AND (s.finished_at IS NOT NULL OR (s.mode = 'practice' AND i.chosen IS NOT NULL))
         ORDER BY s.started_at, i.position",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, Option<bool>>(4)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (session_id, at_ms, question, chosen, correct) = row?;
        let outcome = match (chosen, correct) {
            (None, _) => Outcome::Blank,
            (Some(_), Some(true)) => Outcome::Correct,
            (Some(_), _) => Outcome::Wrong,
        };
        out.push(AnswerRecord { session_id, at_ms, topics: topics.get(&question).cloned().unwrap_or_default(), outcome });
    }
    Ok(out)
}
