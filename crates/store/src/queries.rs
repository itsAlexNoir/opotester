//! Typed queries used by the app. Each takes a connection and runs on the store thread.

use opotester_core::{Block, ExamProfile, Scope, Syllabus, Topic};
use rusqlite::{Connection, OptionalExtension};

use crate::Result;

pub const SELECTED_PROFILE: &str = "selected_profile";

pub fn list_profiles(conn: &Connection) -> Result<Vec<ExamProfile>> {
    let mut stmt = conn.prepare("SELECT json FROM exam_profile ORDER BY builtin DESC, id")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for json in rows {
        out.push(ExamProfile::from_json(&json?)?);
    }
    Ok(out)
}

/// Inserts or updates a syllabus. Never deletes, so questions already tagged with a topic keep it.
pub fn upsert_syllabus(conn: &Connection, s: &Syllabus) -> Result<()> {
    conn.execute(
        "INSERT INTO syllabus (id, name, source) VALUES (?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, source = excluded.source",
        rusqlite::params![s.id, s.name, s.source],
    )?;
    for b in &s.blocks {
        let scope = b.scope.map(|sc| match sc {
            Scope::General => "general",
            Scope::Specific => "specific",
        });
        conn.execute(
            "INSERT INTO block (syllabus_id, number, title, scope) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(syllabus_id, number) DO UPDATE SET title = excluded.title, scope = excluded.scope",
            rusqlite::params![s.id, b.number, b.title, scope],
        )?;
        for t in &b.topics {
            conn.execute(
                "INSERT INTO topic (syllabus_id, number, title, block_number) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(syllabus_id, number) DO UPDATE SET title = excluded.title, block_number = excluded.block_number",
                rusqlite::params![s.id, t.number, t.title, b.number],
            )?;
        }
    }
    Ok(())
}

pub fn get_syllabus(conn: &Connection, id: &str) -> Result<Option<Syllabus>> {
    let Some((name, source)) = conn
        .query_row("SELECT name, source FROM syllabus WHERE id = ?1", [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))
        .optional()?
    else {
        return Ok(None);
    };
    let mut blocks: Vec<Block> = Vec::new();
    let mut stmt = conn.prepare("SELECT number, title, scope FROM block WHERE syllabus_id = ?1 ORDER BY number")?;
    let rows = stmt.query_map([id], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
    for row in rows {
        let (number, title, scope) = row?;
        let scope = scope.map(|s| if s == "general" { Scope::General } else { Scope::Specific });
        blocks.push(Block { number, title, scope, topics: Vec::new() });
    }
    let mut stmt = conn.prepare("SELECT number, title, block_number FROM topic WHERE syllabus_id = ?1 ORDER BY number")?;
    let rows = stmt.query_map([id], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?, r.get::<_, u32>(2)?)))?;
    for row in rows {
        let (number, title, block_number) = row?;
        if let Some(b) = blocks.iter_mut().find(|b| b.number == block_number) {
            b.topics.push(Topic { number, title });
        }
    }
    Ok(Some(Syllabus { id: id.to_string(), name, source, blocks }))
}

/// `(id, name)` of every syllabus, built-in first.
pub fn list_syllabi(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name FROM syllabus ORDER BY name")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    #[test]
    fn profiles_roundtrip_through_the_database() {
        let store = Store::open_in_memory().unwrap();
        let from_db = store.call_blocking(|c| list_profiles(c)).unwrap();
        let mut ids: Vec<_> = from_db.iter().map(|p| p.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["tecnologos-opi-d3", "tecnologos-opi-d3-2023", "tse-opi-d3"]);
        let builtin = opotester_core::builtin::profiles().unwrap();
        for p in &from_db {
            assert_eq!(Some(p), builtin.iter().find(|b| b.id == p.id));
        }
    }

    #[test]
    fn syllabi_roundtrip_through_the_database() {
        let store = Store::open_in_memory().unwrap();
        for expected in opotester_core::builtin::syllabi().unwrap() {
            let got = store.call_blocking({
                let id = expected.id.clone();
                move |c| get_syllabus(c, &id)
            });
            assert_eq!(got.unwrap(), Some(expected));
        }
        assert_eq!(store.call_blocking(|c| get_syllabus(c, "nope")).unwrap(), None);
    }

    #[test]
    fn lists_the_syllabi() {
        let store = Store::open_in_memory().unwrap();
        let ids: Vec<String> = store.call_blocking(|c| list_syllabi(c)).unwrap().into_iter().map(|s| s.0).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"tec-d3".to_string()) && ids.contains(&"tse-d3".to_string()));
    }

    #[test]
    fn settings_are_upserted() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.call_blocking(|c| get_setting(c, "x")).unwrap(), None);
        store.call_blocking(|c| set_setting(c, "x", "1")).unwrap();
        store.call_blocking(|c| set_setting(c, "x", "2")).unwrap();
        assert_eq!(store.call_blocking(|c| get_setting(c, "x")).unwrap().as_deref(), Some("2"));
    }
}
