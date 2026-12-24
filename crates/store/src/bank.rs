//! The question bank as a user-facing collection: browse, filter, edit, retag, retire, delete.

use std::collections::HashMap;

use opotester_core::QuestionDraft;
use rusqlite::{Connection, params, params_from_iter};

use crate::questions::{get_question, load_options};
use crate::review::question_topics;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BankState {
    #[default]
    Any,
    /// Last answer was wrong.
    Failed,
    /// Marked as doubtful in some test.
    Flagged,
    /// Never answered.
    Unseen,
    /// Annulled or taken out of practice.
    Retired,
    /// Has an open reported problem.
    WithIssues,
    /// Has no topic in the syllabus being viewed.
    Untagged,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BankFilter {
    pub text: String,
    /// Topic of `syllabus` (direct or through the mapping).
    pub topic: Option<u32>,
    /// `own`, `official:2026`…: a source, or the part before the colon.
    pub source: Option<String>,
    pub state: BankState,
    pub syllabus: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankRow {
    pub id: i64,
    pub stem: String,
    pub source: String,
    pub retired: bool,
    pub topics: Vec<u32>,
    pub failed: bool,
    pub seen: bool,
    pub open_issues: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankPage {
    pub rows: Vec<BankRow>,
    pub total: usize,
}

/// Turns what the user typed into a safe full-text query.
pub fn fts_query(text: &str) -> Option<String> {
    let q = text.split_whitespace().map(|w| format!("\"{}\"*", w.replace('"', ""))).collect::<Vec<_>>().join(" ");
    (!q.is_empty()).then_some(q)
}

pub fn search_bank(conn: &Connection, f: &BankFilter, limit: usize, offset: usize) -> Result<BankPage> {
    let mut sql = String::from(
        "SELECT q.id, q.stem, q.source, q.retired, coalesce(r.last_correct = 0, 0), r.question_id IS NOT NULL,
                (SELECT count(*) FROM question_issue i WHERE i.question_id = q.id AND i.resolved = 0)
         FROM question q LEFT JOIN review_state r ON r.question_id = q.id WHERE 1 = 1",
    );
    let mut args: Vec<String> = Vec::new();
    if let Some(q) = fts_query(&f.text) {
        sql.push_str(" AND q.id IN (SELECT rowid FROM question_fts WHERE question_fts MATCH ?)");
        args.push(q);
    }
    if let Some(s) = &f.source {
        sql.push_str(" AND (q.source = ? OR q.source LIKE ?)");
        args.push(s.clone());
        args.push(format!("{s}:%"));
    }
    match f.state {
        BankState::Failed => sql.push_str(" AND r.last_correct = 0"),
        BankState::Flagged => sql.push_str(" AND EXISTS (SELECT 1 FROM session_item i WHERE i.question_id = q.id AND i.flagged = 1)"),
        BankState::Unseen => sql.push_str(" AND r.question_id IS NULL"),
        BankState::Retired => sql.push_str(" AND q.retired = 1"),
        BankState::WithIssues => sql.push_str(" AND EXISTS (SELECT 1 FROM question_issue i WHERE i.question_id = q.id AND i.resolved = 0)"),
        BankState::Any | BankState::Untagged => {}
    }
    sql.push_str(" ORDER BY q.id");
    let topics: HashMap<i64, Vec<u32>> = question_topics(conn, &f.syllabus)?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |r| {
        Ok(BankRow {
            id: r.get(0)?,
            stem: r.get(1)?,
            source: r.get(2)?,
            retired: r.get(3)?,
            failed: r.get(4)?,
            seen: r.get(5)?,
            open_issues: r.get(6)?,
            topics: vec![],
        })
    })?;
    let mut all = Vec::new();
    for row in rows {
        let mut row = row?;
        row.topics = topics.get(&row.id).cloned().unwrap_or_default();
        let keep = f.topic.is_none_or(|t| row.topics.contains(&t)) && (f.state != BankState::Untagged || row.topics.is_empty());
        if keep {
            all.push(row);
        }
    }
    let total = all.len();
    Ok(BankPage { rows: all.into_iter().skip(offset).take(limit).collect(), total })
}

/// Sources with their question counts; every `own:<file>` is grouped as `own`.
pub fn list_sources(conn: &Connection) -> Result<Vec<(String, u32)>> {
    let mut stmt = conn.prepare("SELECT source, count(*) FROM question GROUP BY source")?;
    let mut grouped: std::collections::BTreeMap<String, u32> = Default::default();
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))? {
        let (source, n) = row?;
        let key = if source.starts_with("own:") { "own".to_string() } else { source };
        *grouped.entry(key).or_default() += n;
    }
    Ok(grouped.into_iter().collect())
}

/// `(topic, text)` of every active question that has a topic in `syllabus`, to teach the topic
/// suggester the vocabulary of each topic. A question with several topics counts for each.
pub fn tagged_texts(conn: &Connection, syllabus: &str) -> Result<Vec<(u32, String)>> {
    let topics = question_topics(conn, syllabus)?;
    let mut stmt = conn.prepare(
        "SELECT q.id, q.stem, coalesce((SELECT group_concat(text, ' ') FROM option o WHERE o.question_id = q.id), '')
         FROM question q WHERE q.retired = 0 ORDER BY q.id",
    )?;
    let mut out = Vec::new();
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
        let (id, stem, options) = row?;
        for t in topics.get(&id).into_iter().flatten() {
            out.push((*t, format!("{stem} {options}")));
        }
    }
    Ok(out)
}

/// Topics assigned directly to a question (not through the mapping), for editing.
pub fn direct_topics(conn: &Connection, question: i64, syllabus: &str) -> Result<Vec<u32>> {
    let mut stmt = conn.prepare("SELECT topic FROM question_topic WHERE question_id = ?1 AND syllabus_id = ?2 ORDER BY topic")?;
    Ok(stmt.query_map(params![question, syllabus], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionEdit {
    pub stem: String,
    /// Same number of options as before: past tests refer to options by position.
    pub options: Vec<String>,
    pub correct: usize,
    pub explanation: Option<String>,
    pub reference: Option<String>,
}

pub fn update_question(conn: &mut Connection, id: i64, edit: &QuestionEdit) -> Result<()> {
    let current = get_question(conn, id)?.ok_or_else(|| Error::Invalid("la pregunta ya no existe".into()))?;
    let clean = |s: &str| s.trim().to_string();
    let (stem, options) = (clean(&edit.stem), edit.options.iter().map(|o| clean(o)).collect::<Vec<_>>());
    if stem.is_empty() {
        return Err(Error::Invalid("el enunciado no puede estar vacío".into()));
    }
    if options.len() != current.options.len() {
        return Err(Error::Invalid(format!("la pregunta tiene {} alternativas y no se puede cambiar su número", current.options.len())));
    }
    if options.iter().any(String::is_empty) {
        return Err(Error::Invalid("ninguna alternativa puede estar vacía".into()));
    }
    if edit.correct >= options.len() {
        return Err(Error::Invalid("la alternativa correcta no existe".into()));
    }
    let non_empty = |o: &Option<String>| o.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let draft = QuestionDraft {
        number: 0,
        stem: stem.clone(),
        options: options.clone(),
        correct: edit.correct,
        explanation: non_empty(&edit.explanation),
        reference: non_empty(&edit.reference),
        source: current.source.clone(),
        topics: vec![],
    };
    let hash = draft.hash();
    let twin: Option<i64> = conn.query_row("SELECT id FROM question WHERE hash = ?1 AND id != ?2", params![hash, id], |r| r.get(0)).ok();
    if let Some(twin) = twin {
        return Err(Error::Invalid(format!("ya existe otra pregunta idéntica (n.º {twin}) en el banco")));
    }
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE question SET hash = ?2, stem = ?3, explanation = ?4, reference = ?5, updated_at = unixepoch() WHERE id = ?1",
        params![id, hash, draft.stem, draft.explanation, draft.reference],
    )?;
    for (i, text) in draft.options.iter().enumerate() {
        tx.execute("UPDATE option SET text = ?3, is_correct = ?4 WHERE question_id = ?1 AND position = ?2", params![id, i as i64, text, i == draft.correct])?;
    }
    tx.execute("DELETE FROM question_fts WHERE rowid = ?1", [id])?;
    tx.execute(
        "INSERT INTO question_fts (rowid, stem, options, explanation) VALUES (?1, ?2, ?3, ?4)",
        params![id, draft.stem, draft.options.join("\n"), draft.explanation.as_deref().unwrap_or("")],
    )?;
    tx.commit()?;
    debug_assert_eq!(load_options(conn, id)?.1, edit.correct);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagMode {
    /// Keep the tags it has and add these.
    Add,
    /// Make these the only tags in that syllabus.
    Replace,
}

pub fn set_topics(conn: &mut Connection, ids: &[i64], syllabus: &str, topics: &[u32], mode: TagMode) -> Result<()> {
    let tx = conn.transaction()?;
    for t in topics {
        let known: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM topic WHERE syllabus_id = ?1 AND number = ?2)", params![syllabus, t], |r| r.get(0))?;
        if !known {
            return Err(Error::Invalid(format!("el tema {t} no existe en el temario «{syllabus}»")));
        }
    }
    for id in ids {
        if mode == TagMode::Replace {
            tx.execute("DELETE FROM question_topic WHERE question_id = ?1 AND syllabus_id = ?2", params![id, syllabus])?;
        }
        for t in topics {
            tx.execute("INSERT OR IGNORE INTO question_topic (question_id, syllabus_id, topic) VALUES (?1, ?2, ?3)", params![id, syllabus, t])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn set_retired(conn: &mut Connection, ids: &[i64], retired: bool) -> Result<()> {
    let tx = conn.transaction()?;
    for id in ids {
        tx.execute("UPDATE question SET retired = ?2 WHERE id = ?1", params![id, retired])?;
    }
    tx.commit()?;
    Ok(())
}

/// Deletes a question that no test or exam has used. Anything else must be retired instead.
pub fn delete_question(conn: &mut Connection, id: i64) -> Result<()> {
    let used: i64 = conn.query_row(
        "SELECT (SELECT count(*) FROM session_item WHERE question_id = ?1) + (SELECT count(*) FROM exam_item WHERE question_id = ?1)",
        [id],
        |r| r.get(0),
    )?;
    if used > 0 {
        return Err(Error::Invalid("la pregunta forma parte de tests o exámenes ya hechos: retírala en lugar de borrarla".into()));
    }
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM question_fts WHERE rowid = ?1", [id])?;
    tx.execute("DELETE FROM question WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use crate::sessions::tests::seed_bank;

    fn run<T: Send + 'static>(s: &Store, f: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static) -> T {
        s.call_blocking(f).unwrap()
    }

    fn filter() -> BankFilter {
        BankFilter { syllabus: "tec-d3".into(), ..Default::default() }
    }

    #[test]
    fn search_by_text_topic_source_and_state_with_paging() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 30);
        let all = run(&store, |c| search_bank(c, &filter(), 10, 0));
        assert_eq!((all.total, all.rows.len()), (30, 10));
        let page3 = run(&store, |c| search_bank(c, &filter(), 10, 20));
        assert_eq!(page3.rows.len(), 10);
        assert!(page3.rows[0].id > all.rows[9].id);

        let by_text = run(&store, |c| search_bank(c, &BankFilter { text: "pregunta 7".into(), ..filter() }, 50, 0));
        assert!(by_text.rows.iter().any(|r| r.stem == "Pregunta 7"), "{:?}", by_text.rows.iter().map(|r| &r.stem).collect::<Vec<_>>());
        let prefix = run(&store, |c| search_bank(c, &BankFilter { text: "pregu".into(), ..filter() }, 50, 0));
        assert_eq!(prefix.total, 30, "prefix search finds words as you type");

        let topic = run(&store, |c| search_bank(c, &BankFilter { topic: Some(3), ..filter() }, 50, 0));
        assert_eq!(topic.rows.iter().map(|r| r.stem.as_str()).collect::<Vec<_>>(), vec!["Pregunta 2"]);
        let tse = run(&store, |c| search_bank(c, &BankFilter { topic: Some(1), syllabus: "tse-d3".into(), ..Default::default() }, 50, 0));
        assert!(tse.total == 0 || tse.rows.iter().all(|r| r.topics.contains(&1)), "mapping is followed");

        let own = run(&store, |c| search_bank(c, &BankFilter { source: Some("own".into()), ..filter() }, 50, 0));
        assert_eq!(own.total, 30);
        let none = run(&store, |c| search_bank(c, &BankFilter { source: Some("official:2026".into()), ..filter() }, 50, 0));
        assert_eq!(none.total, 0);
        assert_eq!(run(&store, |c| list_sources(c)), vec![("own".to_string(), 30)]);

        run(&store, |c| crate::sessions::record_review(c, 1, false, 0));
        run(&store, |c| crate::review::add_issue(c, 2, "mal"));
        let st = |c: &Connection, state| search_bank(c, &BankFilter { state, ..filter() }, 50, 0).map(|p| (p.total, p.rows.first().map(|r| r.id)));
        assert_eq!(run(&store, move |c| st(c, BankState::Failed)), (1, Some(1)));
        assert_eq!(run(&store, move |c| st(c, BankState::Unseen)).0, 29);
        assert_eq!(run(&store, move |c| st(c, BankState::WithIssues)), (1, Some(2)));
        assert_eq!(run(&store, move |c| st(c, BankState::Retired)).0, 0);
    }

    #[test]
    fn editing_keeps_the_id_updates_search_and_refuses_bad_input() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 5);
        let q = run(&store, |c| get_question(c, 1)).unwrap();
        let mut edit = QuestionEdit { stem: "  Enunciado nuevo sobre wombats  ".into(), options: q.options.clone(), correct: 2, explanation: Some("explicación nueva".into()), reference: None };
        run(&store, { let e = edit.clone(); move |c| update_question(c, 1, &e) });
        let after = run(&store, |c| get_question(c, 1)).unwrap();
        assert_eq!((after.stem.as_str(), after.correct, after.explanation.as_deref()), ("Enunciado nuevo sobre wombats", 2, Some("explicación nueva")));
        assert_eq!(run(&store, |c| crate::questions::search(c, "wombats", 5)), vec![1], "search sees the new text");

        let err = |s: &Store, id: i64, e: QuestionEdit| s.call_blocking(move |c| update_question(c, id, &e)).unwrap_err().to_string();
        edit.options.pop();
        assert!(err(&store, 1, edit.clone()).contains("alternativas"));
        edit.options = q.options.clone();
        edit.stem = "  ".into();
        assert!(err(&store, 1, edit.clone()).contains("vacío"));
        edit.stem = "x".into();
        edit.correct = 9;
        assert!(err(&store, 1, edit.clone()).contains("no existe"));
        // Making it identical to another question is refused.
        let other = run(&store, |c| get_question(c, 2)).unwrap();
        let twin = QuestionEdit { stem: other.stem.clone(), options: other.options.clone(), correct: 0, explanation: None, reference: None };
        assert!(err(&store, 1, twin).contains("idéntica"));
    }

    #[test]
    fn retagging_one_or_many_and_retiring() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 6);
        run(&store, |c| set_topics(c, &[1, 2], "tec-d3", &[10, 11], TagMode::Add));
        assert_eq!(run(&store, |c| direct_topics(c, 1, "tec-d3")), vec![1, 10, 11]);
        run(&store, |c| set_topics(c, &[1], "tec-d3", &[5], TagMode::Replace));
        assert_eq!(run(&store, |c| direct_topics(c, 1, "tec-d3")), vec![5]);
        assert_eq!(run(&store, |c| direct_topics(c, 2, "tec-d3")), vec![2, 10, 11]);
        let e = store.call_blocking(|c| set_topics(c, &[1], "tec-d3", &[999], TagMode::Add)).unwrap_err();
        assert!(e.to_string().contains("999"));
        assert_eq!(run(&store, |c| direct_topics(c, 1, "tec-d3")), vec![5], "a failed retag changes nothing");

        run(&store, |c| set_retired(c, &[3], true));
        assert_eq!(run(&store, |c| crate::questions::question_count(c)), 5);
        assert_eq!(run(&store, |c| crate::review::candidates(c, "tec-d3", 0)).len(), 5, "retired never reach a test");
        run(&store, |c| set_retired(c, &[3], false));
        assert_eq!(run(&store, |c| crate::questions::question_count(c)), 6);
    }

    #[test]
    fn deleting_is_only_allowed_for_questions_nobody_used() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 4);
        run(&store, |c| delete_question(c, 4));
        assert_eq!(run(&store, |c| crate::questions::question_count(c)), 3);
        assert!(run(&store, |c| crate::questions::search(c, "Pregunta 3", 5)).is_empty());
        // Use question 1 in a test, then try to delete it.
        let p = opotester_core::builtin::profiles().unwrap().remove(0);
        let cfg = opotester_core::TestConfig::of_questions("x", vec![1]);
        let cands = run(&store, |c| crate::review::candidates(c, "tec-d3", 0));
        let planned = opotester_core::plan(&p, &cfg, &cands, 1);
        let scoring = planned.scoring.clone();
        run(&store, move |c| crate::sessions::create_session(c, &scoring, &cfg, &planned.items, 0));
        let e = store.call_blocking(|c| delete_question(c, 1)).unwrap_err();
        assert!(e.to_string().contains("retírala"), "{e}");
        assert_eq!(run(&store, |c| crate::questions::question_count(c)), 3);
    }
}
