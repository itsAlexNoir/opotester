//! What the learning loop needs from the database: candidate questions for a new test,
//! the spaced-review queue, per-topic performance and reported issues.

use std::collections::HashMap;

use opotester_core::Candidate;
use rusqlite::{Connection, params};

use crate::Result;

/// Topics of every question in a syllabus: direct tags plus the TEC↔TSE mapping, both ways.
pub fn question_topics(conn: &Connection, syllabus_id: &str) -> Result<HashMap<i64, Vec<u32>>> {
    let mut stmt = conn.prepare(
        "SELECT question_id, topic FROM question_topic WHERE syllabus_id = ?1
         UNION
         SELECT qt.question_id, m.to_topic FROM question_topic qt
           JOIN topic_mapping m ON m.from_syllabus = qt.syllabus_id AND m.from_topic = qt.topic
          WHERE m.to_syllabus = ?1
         UNION
         SELECT qt.question_id, m.from_topic FROM question_topic qt
           JOIN topic_mapping m ON m.to_syllabus = qt.syllabus_id AND m.to_topic = qt.topic
          WHERE m.from_syllabus = ?1",
    )?;
    let mut map: HashMap<i64, Vec<u32>> = HashMap::new();
    for row in stmt.query_map([syllabus_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u32>(1)?)))? {
        let (q, t) = row?;
        map.entry(q).or_default().push(t);
    }
    for topics in map.values_mut() {
        topics.sort_unstable();
    }
    Ok(map)
}

/// `(correct, answered)` per topic of the syllabus, from every answer the user has given
/// (finished tests, plus practice answers even if the session is still open).
pub fn topic_performance(conn: &Connection, syllabus_id: &str) -> Result<HashMap<u32, (u32, u32)>> {
    let topics = question_topics(conn, syllabus_id)?;
    let mut stmt = conn.prepare(
        "SELECT i.question_id,
                (SELECT o.is_correct FROM option o WHERE o.question_id = i.question_id AND o.position = i.chosen)
         FROM session_item i JOIN test_session s ON s.id = i.session_id
         WHERE i.chosen IS NOT NULL AND (s.finished_at IS NOT NULL OR s.mode = 'practice')",
    )?;
    let mut stats: HashMap<u32, (u32, u32)> = HashMap::new();
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<bool>>(1)?.unwrap_or(false))))? {
        let (q, ok) = row?;
        for t in topics.get(&q).into_iter().flatten() {
            let e = stats.entry(*t).or_default();
            e.0 += u32::from(ok);
            e.1 += 1;
        }
    }
    Ok(stats)
}

/// Everything [`opotester_core::plan`] needs to pick questions for `syllabus_id`.
pub fn candidates(conn: &Connection, syllabus_id: &str, now_ms: i64) -> Result<Vec<Candidate>> {
    let topics = question_topics(conn, syllabus_id)?;
    let performance = topic_performance(conn, syllabus_id)?;
    let weakness_of = |ts: &[u32]| -> f64 {
        if ts.is_empty() {
            return 0.5;
        }
        // Smoothed accuracy: with no record a topic counts as 50 %.
        let acc: f64 = ts
            .iter()
            .map(|t| performance.get(t).map_or(0.5, |&(c, n)| (f64::from(c) + 1.0) / (f64::from(n) + 2.0)))
            .sum::<f64>()
            / ts.len() as f64;
        1.0 - acc
    };
    let mut in_exams: HashMap<i64, Vec<String>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT DISTINCT question_id, exam_id FROM exam_item WHERE annulled = 0 ORDER BY exam_id")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (q, e) = row?;
        in_exams.entry(q).or_default().push(e);
    }
    drop(stmt);
    let mut stmt = conn.prepare(
        "SELECT q.id,
                (SELECT count(*) FROM option o WHERE o.question_id = q.id),
                r.question_id IS NOT NULL,
                coalesce(r.last_correct = 0, 0),
                coalesce(r.due_at <= ?1, 0),
                EXISTS (SELECT 1 FROM session_item i WHERE i.question_id = q.id AND i.flagged = 1)
         FROM question q LEFT JOIN review_state r ON r.question_id = q.id
         WHERE q.retired = 0
         ORDER BY q.id",
    )?;
    let rows = stmt.query_map([now_ms], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, u8>(1)?, r.get::<_, bool>(2)?, r.get::<_, bool>(3)?, r.get::<_, bool>(4)?, r.get::<_, bool>(5)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, n_options, seen, failed, due, flagged) = row?;
        let ts = topics.get(&id).cloned().unwrap_or_default();
        out.push(Candidate { id, weakness: weakness_of(&ts), topics: ts, n_options, seen, failed, flagged, due, exams: in_exams.remove(&id).unwrap_or_default() });
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReviewCounts {
    /// Questions with a review state (answered at least once).
    pub seen: u32,
    pub due: u32,
    pub failed: u32,
    pub flagged: u32,
    /// Questions per Leitner box 1..=5.
    pub boxes: [u32; 5],
    pub open_issues: u32,
}

pub fn review_counts(conn: &Connection, now_ms: i64) -> Result<ReviewCounts> {
    let mut c = ReviewCounts::default();
    let (seen, due, failed): (u32, u32, u32) = conn.query_row(
        "SELECT count(*), coalesce(sum(due_at <= ?1), 0), coalesce(sum(last_correct = 0), 0) FROM review_state",
        [now_ms],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    (c.seen, c.due, c.failed) = (seen, due, failed);
    c.flagged = conn.query_row("SELECT count(DISTINCT question_id) FROM session_item WHERE flagged = 1", [], |r| r.get(0))?;
    let mut stmt = conn.prepare("SELECT box, count(*) FROM review_state GROUP BY box")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, u32>(0)? as usize, r.get::<_, u32>(1)?)))? {
        let (b, n) = row?;
        if (1..=5).contains(&b) {
            c.boxes[b - 1] = n;
        }
    }
    c.open_issues = conn.query_row("SELECT count(*) FROM question_issue WHERE resolved = 0", [], |r| r.get(0))?;
    Ok(c)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub id: i64,
    pub question_id: i64,
    pub stem: String,
    pub note: String,
    pub created_at: i64,
    pub resolved: bool,
}

pub fn add_issue(conn: &Connection, question_id: i64, note: &str) -> Result<()> {
    conn.execute("INSERT INTO question_issue (question_id, note) VALUES (?1, ?2)", params![question_id, note.trim()])?;
    Ok(())
}

pub fn set_issue_resolved(conn: &Connection, id: i64, resolved: bool) -> Result<()> {
    conn.execute("UPDATE question_issue SET resolved = ?2 WHERE id = ?1", params![id, resolved])?;
    Ok(())
}

/// Reported issues, open first, newest first.
pub fn list_issues(conn: &Connection) -> Result<Vec<Issue>> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.question_id, q.stem, i.note, i.created_at, i.resolved
         FROM question_issue i JOIN question q ON q.id = i.question_id
         ORDER BY i.resolved, i.created_at DESC, i.id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Issue { id: r.get(0)?, question_id: r.get(1)?, stem: r.get(2)?, note: r.get(3)?, created_at: r.get(4)?, resolved: r.get(5)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use crate::sessions::{create_session, finish_session, load_session, record_review, save_item, tests::seed_bank};
    use opotester_core::{Mode, TestConfig, builtin, plan};

    const DAY: i64 = 86_400_000;

    #[test]
    fn candidates_follow_the_review_state_and_topics() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 12);
        store
            .call_blocking(|c| {
                record_review(c, 1, false, 0)?; // failed, due after one day
                record_review(c, 2, true, 0)?; // fine, due in three days
                Ok(())
            })
            .unwrap();
        let at = |t: i64| store.call_blocking(move |c| candidates(c, "tec-d3", t)).unwrap();
        let now = at(0);
        let by = |v: &[Candidate], id: i64| v.iter().find(|c| c.id == id).cloned().unwrap();
        assert_eq!(now.len(), 12);
        assert!(by(&now, 1).seen && by(&now, 1).failed && !by(&now, 1).due);
        assert!(by(&now, 2).seen && !by(&now, 2).failed);
        assert!(!by(&now, 3).seen);
        assert_eq!(by(&now, 3).topics, vec![3]);
        let later = at(DAY + 1);
        assert!(by(&later, 1).due && !by(&later, 2).due);
        let tse = store.call_blocking(|c| candidates(c, "tse-d3", 0)).unwrap();
        assert!(by(&tse, 3).topics.iter().all(|t| *t >= 1), "mapped into the TSE numbering");
        assert_ne!(by(&tse, 3).topics, vec![3], "TEC topic 3 is not TSE topic 3");
    }

    #[test]
    fn answered_questions_make_their_topics_look_weak_or_strong() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 12);
        let mut cfg = TestConfig::practice("x", 12);
        cfg.mode = Mode::Practice;
        cfg.shuffle_questions = false;
        cfg.review_first = false;
        let cands = store.call_blocking(|c| candidates(c, "tec-d3", 0)).unwrap();
        let p = builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap();
        let planned = plan(&p, &cfg, &cands, 1);
        let scoring = planned.scoring.clone();
        let id = store.call_blocking(move |c| create_session(c, &scoring, &cfg, &planned.items, 1)).unwrap();
        let data = store.call_blocking(move |c| load_session(c, id)).unwrap().unwrap();
        // Topic 1 answered right, topic 2 answered wrong.
        for (pos, q) in data.questions.iter().enumerate().take(2) {
            let chosen = if pos == 0 { q.correct as u8 } else { ((q.correct + 1) % 4) as u8 };
            store.call_blocking(move |c| save_item(c, id, pos, Some(chosen), 0, false)).unwrap();
        }
        let perf = store.call_blocking(|c| topic_performance(c, "tec-d3")).unwrap();
        assert_eq!((perf[&1], perf[&2]), ((1, 1), (0, 1)));
        let after = store.call_blocking(|c| candidates(c, "tec-d3", 0)).unwrap();
        let weakness = |t: u32| after.iter().find(|c| c.topics == vec![t]).unwrap().weakness;
        assert!(weakness(2) > weakness(3) && weakness(3) > weakness(1), "{} {} {}", weakness(2), weakness(3), weakness(1));
        // The practice session is still open, yet its answers already count.
        store.call_blocking(move |c| finish_session(c, id, 9)).unwrap();
    }

    #[test]
    fn counts_boxes_and_issues() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 6);
        store
            .call_blocking(|c| {
                record_review(c, 1, true, 0)?;
                record_review(c, 2, false, 0)?;
                record_review(c, 3, false, 0)?;
                add_issue(c, 2, "  la clave parece mal  ")?;
                add_issue(c, 3, "enunciado ambiguo")
            })
            .unwrap();
        let counts = store.call_blocking(|c| review_counts(c, DAY)).unwrap();
        assert_eq!((counts.seen, counts.failed, counts.due, counts.open_issues), (3, 2, 2, 2));
        assert_eq!(counts.boxes, [2, 1, 0, 0, 0]);
        let issues = store.call_blocking(|c| list_issues(c)).unwrap();
        assert_eq!(issues[0].note, "enunciado ambiguo", "newest first");
        assert_eq!(issues[1].note, "la clave parece mal", "notes are trimmed");
        let first = issues[0].id;
        store.call_blocking(move |c| set_issue_resolved(c, first, true)).unwrap();
        let counts = store.call_blocking(|c| review_counts(c, DAY)).unwrap();
        assert_eq!(counts.open_issues, 1);
        let issues = store.call_blocking(|c| list_issues(c)).unwrap();
        assert!(issues.last().unwrap().resolved, "resolved issues sink to the bottom");
    }
}
