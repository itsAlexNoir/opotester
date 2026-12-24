//! Questions: idempotent import, lookup and per-topic coverage.

use std::collections::HashMap;

use opotester_core::QuestionDraft;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Error, Result};

/// What an import changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportStats {
    pub inserted: usize,
    pub updated: usize,
    pub unchanged: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredQuestion {
    pub id: i64,
    pub stem: String,
    pub options: Vec<String>,
    pub correct: usize,
    pub explanation: Option<String>,
    pub reference: Option<String>,
    pub source: String,
}

/// Writes the drafts in one transaction. Questions are identified by their content hash, so
/// importing the same file again changes nothing, and fixing a key or an explanation updates
/// the existing question (keeping its history). Topic tags are only ever added, never removed,
/// so a retag made in the app survives a re-import.
pub fn upsert_questions(conn: &mut Connection, drafts: &[QuestionDraft]) -> Result<ImportStats> {
    upsert_questions_with_ids(conn, drafts).map(|(stats, _)| stats)
}

/// Like [`upsert_questions`], also returning the database id of every draft, in order.
pub fn upsert_questions_with_ids(conn: &mut Connection, drafts: &[QuestionDraft]) -> Result<(ImportStats, Vec<i64>)> {
    let tx = conn.transaction()?;
    let result = upsert_in(&tx, drafts)?;
    tx.commit()?;
    Ok(result)
}

/// The same inside a transaction the caller owns.
pub(crate) fn upsert_in(tx: &rusqlite::Transaction<'_>, drafts: &[QuestionDraft]) -> Result<(ImportStats, Vec<i64>)> {
    let mut stats = ImportStats::default();
    let mut ids = Vec::with_capacity(drafts.len());
    for d in drafts {
        let hash = d.hash();
        for t in &d.topics {
            let known: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM topic WHERE syllabus_id = ?1 AND number = ?2)", params![t.syllabus, t.number], |r| r.get(0))?;
            if !known {
                return Err(Error::UnknownTopic { syllabus: t.syllabus.clone(), topic: t.number, question: d.number, origin: d.source.clone() });
            }
        }

        let existing: Option<i64> = tx.query_row("SELECT id FROM question WHERE hash = ?1", [&hash], |r| r.get(0)).optional()?;
        let id = match existing {
            None => {
                tx.execute(
                    "INSERT INTO question (hash, stem, explanation, reference, source) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![hash, d.stem, d.explanation, d.reference, d.source],
                )?;
                let id = tx.last_insert_rowid();
                write_options(tx, id, d)?;
                refresh_fts(tx, id, d)?;
                stats.inserted += 1;
                id
            }
            Some(id) => {
                if same_content(tx, id, d)? {
                    stats.unchanged += 1;
                } else {
                    tx.execute(
                        "UPDATE question SET stem = ?2, explanation = ?3, reference = ?4, updated_at = unixepoch() WHERE id = ?1",
                        params![id, d.stem, d.explanation, d.reference],
                    )?;
                    tx.execute("DELETE FROM option WHERE question_id = ?1", [id])?;
                    write_options(tx, id, d)?;
                    refresh_fts(tx, id, d)?;
                    stats.updated += 1;
                }
                id
            }
        };
        for t in &d.topics {
            tx.execute("INSERT OR IGNORE INTO question_topic (question_id, syllabus_id, topic) VALUES (?1, ?2, ?3)", params![id, t.syllabus, t.number])?;
        }
        ids.push(id);
    }
    Ok((stats, ids))
}

fn write_options(conn: &Connection, id: i64, d: &QuestionDraft) -> Result<()> {
    let mut stmt = conn.prepare("INSERT INTO option (question_id, position, text, is_correct) VALUES (?1, ?2, ?3, ?4)")?;
    for (i, text) in d.options.iter().enumerate() {
        stmt.execute(params![id, i as i64, text, i == d.correct])?;
    }
    Ok(())
}

fn refresh_fts(conn: &Connection, id: i64, d: &QuestionDraft) -> Result<()> {
    conn.execute("DELETE FROM question_fts WHERE rowid = ?1", [id])?;
    conn.execute(
        "INSERT INTO question_fts (rowid, stem, options, explanation) VALUES (?1, ?2, ?3, ?4)",
        params![id, d.stem, d.options.join("\n"), d.explanation.as_deref().unwrap_or("")],
    )?;
    Ok(())
}

fn same_content(conn: &Connection, id: i64, d: &QuestionDraft) -> Result<bool> {
    let (stem, explanation, reference): (String, Option<String>, Option<String>) =
        conn.query_row("SELECT stem, explanation, reference FROM question WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    if stem != d.stem || explanation != d.explanation || reference != d.reference {
        return Ok(false);
    }
    let stored = load_options(conn, id)?;
    Ok(stored.0 == d.options && stored.1 == d.correct)
}

pub(crate) fn load_options(conn: &Connection, id: i64) -> Result<(Vec<String>, usize)> {
    let mut stmt = conn.prepare("SELECT text, is_correct FROM option WHERE question_id = ?1 ORDER BY position")?;
    let rows = stmt.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?;
    let (mut texts, mut correct) = (Vec::new(), 0);
    for (i, row) in rows.enumerate() {
        let (text, is_correct) = row?;
        if is_correct {
            correct = i;
        }
        texts.push(text);
    }
    Ok((texts, correct))
}

pub fn get_question(conn: &Connection, id: i64) -> Result<Option<StoredQuestion>> {
    let row = conn
        .query_row("SELECT stem, explanation, reference, source FROM question WHERE id = ?1", [id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?))
        })
        .optional()?;
    let Some((stem, explanation, reference, source)) = row else { return Ok(None) };
    let (options, correct) = load_options(conn, id)?;
    Ok(Some(StoredQuestion { id, stem, options, correct, explanation, reference, source }))
}

pub fn question_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM question WHERE retired = 0", [], |r| r.get(0))?)
}

/// Full-text search over stem, options and explanation; accents and case are ignored.
/// Returns question ids, best match first.
pub fn search(conn: &Connection, text: &str, limit: u32) -> Result<Vec<i64>> {
    // Quote every word so punctuation typed by the user cannot become FTS syntax.
    let query = text.split_whitespace().map(|w| format!("\"{}\"", w.replace('"', ""))).collect::<Vec<_>>().join(" ");
    if query.is_empty() {
        return Ok(vec![]);
    }
    let mut stmt = conn.prepare("SELECT rowid FROM question_fts WHERE question_fts MATCH ?1 ORDER BY rank LIMIT ?2")?;
    let ids = stmt.query_map(params![query, limit], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
    Ok(ids)
}

/// Number of questions per topic of a syllabus, counting a question for every topic it covers
/// directly **or through the topic mapping** (a question tagged with Tecnólogos topic 12 counts
/// for TSE topic 30 too). Topics without questions are present with 0.
pub fn topic_question_counts(conn: &Connection, syllabus_id: &str) -> Result<HashMap<u32, u32>> {
    let mut stmt = conn.prepare(
        "SELECT t.number, count(DISTINCT x.question_id)
         FROM topic t
         LEFT JOIN (
             SELECT question_id, topic FROM question_topic WHERE syllabus_id = ?1
             UNION
             SELECT qt.question_id, m.to_topic FROM question_topic qt
               JOIN topic_mapping m ON m.from_syllabus = qt.syllabus_id AND m.from_topic = qt.topic
              WHERE m.to_syllabus = ?1
             UNION
             SELECT qt.question_id, m.from_topic FROM question_topic qt
               JOIN topic_mapping m ON m.to_syllabus = qt.syllabus_id AND m.to_topic = qt.topic
              WHERE m.from_syllabus = ?1
         ) x ON x.topic = t.number AND x.question_id IN (SELECT id FROM question WHERE retired = 0)
         WHERE t.syllabus_id = ?1
         GROUP BY t.number",
    )?;
    let rows = stmt.query_map([syllabus_id], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u32>(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<HashMap<_, _>>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use opotester_core::TopicRef;

    fn draft(stem: &str, correct: usize, topic: u32) -> QuestionDraft {
        QuestionDraft {
            number: 1,
            stem: stem.into(),
            options: vec!["uno".into(), "dos".into(), "tres".into(), "cuatro".into()],
            correct,
            explanation: Some("porque sí".into()),
            reference: None,
            source: "own:t".into(),
            topics: vec![TopicRef::new("tec-d3", topic)],
        }
    }

    fn run<T: Send + 'static>(s: &Store, f: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static) -> T {
        s.call_blocking(f).unwrap()
    }

    #[test]
    fn insert_roundtrip_and_reimport_is_a_no_op() {
        let s = Store::open_in_memory().unwrap();
        let d = vec![draft("¿Qué es FAIR?", 2, 45), draft("¿Qué es OAIS?", 0, 53)];
        let first = run(&s, { let d = d.clone(); move |c| upsert_questions(c, &d) });
        assert_eq!(first, ImportStats { inserted: 2, updated: 0, unchanged: 0 });
        let again = run(&s, { let d = d.clone(); move |c| upsert_questions(c, &d) });
        assert_eq!(again, ImportStats { inserted: 0, updated: 0, unchanged: 2 });
        assert_eq!(run(&s, |c| question_count(c)), 2);

        let q = run(&s, |c| get_question(c, 1)).unwrap();
        assert_eq!((q.stem.as_str(), q.correct, q.options.len()), ("¿Qué es FAIR?", 2, 4));
        assert_eq!(q.explanation.as_deref(), Some("porque sí"));
        assert_eq!(run(&s, |c| get_question(c, 99)), None);
    }

    #[test]
    fn fixing_the_key_updates_instead_of_duplicating() {
        let s = Store::open_in_memory().unwrap();
        run(&s, |c| upsert_questions(c, &[draft("¿Qué es FAIR?", 1, 45)]));
        let mut fixed = draft("¿Qué es FAIR?", 3, 45);
        fixed.explanation = Some("corregida".into());
        let stats = run(&s, move |c| upsert_questions(c, &[fixed]));
        assert_eq!(stats, ImportStats { inserted: 0, updated: 1, unchanged: 0 });
        let q = run(&s, |c| get_question(c, 1)).unwrap();
        assert_eq!((q.correct, q.explanation.as_deref()), (3, Some("corregida")));
        assert_eq!(run(&s, |c| question_count(c)), 1);
        // The search index follows the update.
        assert_eq!(run(&s, |c| search(c, "corregida", 10)), vec![1]);
        assert!(run(&s, |c| search(c, "porque", 10)).is_empty());
    }

    #[test]
    fn retags_survive_a_reimport_and_new_topics_are_added() {
        let s = Store::open_in_memory().unwrap();
        run(&s, |c| upsert_questions(c, &[draft("¿Q?", 0, 45)]));
        run(&s, |c| Ok(c.execute("INSERT INTO question_topic VALUES (1, 'tec-d3', 46)", [])?));
        run(&s, |c| upsert_questions(c, &[draft("¿Q?", 0, 45)]));
        let n: i64 = run(&s, |c| Ok(c.query_row("SELECT count(*) FROM question_topic WHERE question_id = 1", [], |r| r.get(0))?));
        assert_eq!(n, 2, "the manual tag is kept");
    }

    #[test]
    fn an_unknown_topic_aborts_the_whole_import() {
        let s = Store::open_in_memory().unwrap();
        let err = s.call_blocking(|c| upsert_questions(c, &[draft("¿Ok?", 0, 45), draft("¿Mal?", 0, 99)])).unwrap_err();
        assert!(matches!(err, Error::UnknownTopic { topic: 99, .. }), "{err}");
        assert_eq!(run(&s, |c| question_count(c)), 0, "nothing was written");
    }

    #[test]
    fn search_ignores_accents_case_and_punctuation() {
        let s = Store::open_in_memory().unwrap();
        run(&s, |c| upsert_questions(c, &[draft("¿Qué mide la INCERTIDUMBRE estadística?", 0, 7)]));
        for q in ["incertidumbre", "Estadistica", "que mide", "  incertidumbre   estadística ", "\"incertidumbre"] {
            assert_eq!(run(&s, { let q = q.to_string(); move |c| search(c, &q, 10) }), vec![1], "{q}");
        }
        assert!(run(&s, |c| search(c, "", 10)).is_empty());
        assert!(run(&s, |c| search(c, "zzz", 10)).is_empty());
        // Options are searchable too.
        assert_eq!(run(&s, |c| search(c, "cuatro", 10)), vec![1]);
    }

    #[test]
    fn coverage_counts_follow_the_topic_mapping_both_ways() {
        let s = Store::open_in_memory().unwrap();
        // Tecnólogos topics 12 (≙ TSE 30) and 29 (≙ TSE 41), two questions on 29.
        run(&s, |c| upsert_questions(c, &[draft("a", 0, 12), draft("b", 0, 29), draft("c", 0, 29)]));
        let tec = run(&s, |c| topic_question_counts(c, "tec-d3"));
        assert_eq!((tec[&12], tec[&29], tec[&1]), (1, 2, 0));
        assert_eq!(tec.len(), 60);
        let tse = run(&s, |c| topic_question_counts(c, "tse-d3"));
        assert_eq!((tse[&30], tse[&41], tse[&25]), (1, 2, 0));
        assert_eq!(tse.len(), 64);
    }
}
