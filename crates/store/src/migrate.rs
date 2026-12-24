//! Minimal forward-only migrations tracked with SQLite's `user_version`.

use rusqlite::Connection;

use crate::{Error, Result};

/// Migrations in order; index `i` takes the schema from version `i` to `i + 1`.
const MIGRATIONS: &[&str] = &[include_str!("../migrations/V1__init.sql"), include_str!("../migrations/V2__session_option_order.sql"),
    include_str!("../migrations/V3__official_exams.sql"),
];

pub fn latest_version() -> u32 {
    MIGRATIONS.len() as u32
}

pub fn run(conn: &mut Connection) -> Result<()> {
    let current: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if current > latest_version() {
        return Err(Error::DbTooNew { found: current, supported: latest_version() });
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
        // Each migration and its version bump commit together or not at all.
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as u32 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_a_new_database_and_is_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        run(&mut conn).unwrap();
        run(&mut conn).unwrap();
        let v: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v, latest_version());
    }

    #[test]
    fn refuses_a_database_from_the_future() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", latest_version() + 1).unwrap();
        assert!(matches!(run(&mut conn), Err(Error::DbTooNew { .. })));
    }

    #[test]
    fn full_text_search_is_available_and_ignores_accents() {
        let mut conn = Connection::open_in_memory().unwrap();
        run(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO question_fts (rowid, stem, options, explanation) VALUES (1, ?1, '', '')",
            ["¿Qué es la incertidumbre estadística?"],
        )
        .unwrap();
        let hits: i64 = conn
            .query_row("SELECT count(*) FROM question_fts WHERE question_fts MATCH 'incertidumbre estadistica'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(hits, 1);
    }
}
