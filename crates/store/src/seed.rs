//! Loads the built-in syllabi and exam profiles into the database. Safe to run on every start.

use opotester_core::builtin;
use rusqlite::{Connection, params};

use crate::Result;

pub fn seed_builtin(conn: &mut Connection) -> Result<()> {
    let syllabi = builtin::syllabi()?;
    let profiles = builtin::profiles()?;

    let tx = conn.transaction()?;
    for s in &syllabi {
        crate::queries::upsert_syllabus(&tx, s)?;
    }
    let mapping = builtin::topic_mapping().map_err(|e| crate::Error::Mapping(e.to_string()))?;
    for (from, to) in mapping.pairs() {
        tx.execute(
            "INSERT OR IGNORE INTO topic_mapping (from_syllabus, from_topic, to_syllabus, to_topic) VALUES (?1, ?2, ?3, ?4)",
            params![mapping.from, from, mapping.to, to],
        )?;
    }
    for p in &profiles {
        // A copy the user edited has builtin = 0 and is left alone.
        tx.execute(
            "INSERT INTO exam_profile (id, json, builtin) VALUES (?1, ?2, 1)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json WHERE exam_profile.builtin = 1",
            params![p.id, serde_json::to_string(p)?],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate;

    fn db() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        migrate::run(&mut c).unwrap();
        c
    }

    fn count(c: &Connection, table: &str) -> i64 {
        c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn seeds_everything_once_and_is_idempotent() {
        let mut c = db();
        seed_builtin(&mut c).unwrap();
        seed_builtin(&mut c).unwrap();
        assert_eq!(count(&c, "syllabus"), 2);
        assert_eq!(count(&c, "block"), 11 + 15);
        assert_eq!(count(&c, "topic"), 60 + 64);
        assert_eq!(count(&c, "exam_profile"), 3);
    }

    #[test]
    fn the_topic_mapping_is_seeded() {
        let mut c = db();
        seed_builtin(&mut c).unwrap();
        seed_builtin(&mut c).unwrap();
        let expected = opotester_core::builtin::topic_mapping().unwrap().pairs().len() as i64;
        assert_eq!(count(&c, "topic_mapping"), expected);
    }

    #[test]
    fn user_edited_profiles_are_not_overwritten() {
        let mut c = db();
        seed_builtin(&mut c).unwrap();
        c.execute("UPDATE exam_profile SET json = 'mine', builtin = 0 WHERE id = 'tecnologos-opi-d3'", []).unwrap();
        seed_builtin(&mut c).unwrap();
        let json: String = c.query_row("SELECT json FROM exam_profile WHERE id = 'tecnologos-opi-d3'", [], |r| r.get(0)).unwrap();
        assert_eq!(json, "mine");
    }

    #[test]
    fn reseeding_keeps_tagged_questions() {
        let mut c = db();
        seed_builtin(&mut c).unwrap();
        c.execute("INSERT INTO question (id, hash, stem, source) VALUES (1, 'h', 's', 'own')", []).unwrap();
        c.execute("INSERT INTO question_topic VALUES (1, 'tec-d3', 12)", []).unwrap();
        seed_builtin(&mut c).unwrap();
        assert_eq!(count(&c, "question_topic"), 1);
    }
}
