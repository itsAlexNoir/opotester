//! Whole-database backup and restore: one `.db` file that holds everything (bank, exams, history).

use std::path::{Path, PathBuf};

use rusqlite::{Connection, MAIN_DB, OpenFlags};

use crate::{Error, Result, migrate, seed};

/// Writes a consistent copy of the live database to `dest` (replacing a file already there).
pub fn backup_to(conn: &Connection, dest: &Path) -> Result<()> {
    if dest.exists() {
        std::fs::remove_file(dest).map_err(|e| Error::Io(dest.to_path_buf(), e))?;
    }
    let text = dest.to_str().ok_or_else(|| Error::Invalid("la ruta no es texto válido".into()))?;
    // VACUUM INTO writes a compact, fully consistent snapshot even while the app is running.
    conn.execute("VACUUM INTO ?1", [text])?;
    Ok(())
}

/// What a backup file holds, read without touching the live database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupInfo {
    pub questions: i64,
    pub tests: i64,
    pub exams: i64,
}

/// Checks that `path` is an intact OpoTester database this version understands.
pub fn inspect(path: &Path) -> Result<BackupInfo> {
    let not_ours = || Error::Invalid("ese archivo no es una copia de seguridad de OpoTester".into());
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| not_ours())?;
    let ok: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|_| not_ours())?;
    if ok != "ok" {
        return Err(Error::Invalid("la copia de seguridad está dañada".into()));
    }
    let version: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version > migrate::latest_version() {
        return Err(Error::DbTooNew { found: version, supported: migrate::latest_version() });
    }
    let has = |table: &str| -> bool { conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [table], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0 };
    if !(has("question") && has("test_session")) {
        return Err(not_ours());
    }
    let count = |table: &str| -> i64 { if has(table) { conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap_or(0) } else { 0 } };
    Ok(BackupInfo { questions: count("question"), tests: count("test_session"), exams: count("exam") })
}

/// Replaces the live database with the backup at `src`. The current one is first saved next to
/// it as `before-restore-<stamp>.db`, so a mistaken restore can be undone. Returns that path
/// (none for an in-memory database). An older backup is migrated to the current schema.
pub fn restore_from(conn: &mut Connection, src: &Path, stamp: &str) -> Result<Option<PathBuf>> {
    inspect(src)?;
    let safety = match conn.path().filter(|p| !p.is_empty()).map(PathBuf::from) {
        Some(live) => {
            let dir = live.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf).join("backups");
            std::fs::create_dir_all(&dir).map_err(|e| Error::Io(dir.clone(), e))?;
            let copy = dir.join(format!("before-restore-{stamp}.db"));
            backup_to(conn, &copy)?;
            Some(copy)
        }
        None => None,
    };
    conn.restore(MAIN_DB, src, None::<fn(rusqlite::backup::Progress)>)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    migrate::run(conn)?;
    seed::seed_builtin(conn)?;
    Ok(safety)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use crate::sessions::tests::seed_bank;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("opotester-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_backup_restores_into_another_database_and_the_old_one_is_kept() {
        let dir = scratch("roundtrip");
        let a = Store::open(&dir.join("a.db")).unwrap();
        seed_bank(&a, 25);
        let file = dir.join("copia.db");
        let target = file.clone();
        a.call_blocking(move |c| backup_to(c, &target)).unwrap();
        // Writing over an existing file works too.
        let target = file.clone();
        a.call_blocking(move |c| backup_to(c, &target)).unwrap();
        let info = inspect(&file).unwrap();
        assert_eq!((info.questions, info.tests, info.exams), (25, 0, 0));

        let b = Store::open(&dir.join("b.db")).unwrap();
        seed_bank(&b, 3);
        let src = file.clone();
        let safety = b.call_blocking(move |c| restore_from(c, &src, "20261223")).unwrap().unwrap();
        assert_eq!(b.call_blocking(|c| crate::questions::question_count(c)).unwrap(), 25, "the backup replaced the data");
        assert!(safety.ends_with("backups/before-restore-20261223.db"));
        assert_eq!(inspect(&safety).unwrap().questions, 3, "what was there before is saved");
        // The restored database keeps working: the built-in profiles are still there.
        assert!(!b.call_blocking(|c| crate::queries::list_profiles(c)).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn foreign_or_broken_files_are_refused_before_anything_changes() {
        let dir = scratch("refuse");
        let text = dir.join("notas.db");
        std::fs::write(&text, "esto no es una base de datos, ni de lejos, ni un poco, nada de nada").unwrap();
        assert!(inspect(&text).unwrap_err().to_string().contains("no es una copia"));

        let other = dir.join("otra.db");
        Connection::open(&other).unwrap().execute_batch("CREATE TABLE x (a); INSERT INTO x VALUES (1);").unwrap();
        assert!(inspect(&other).is_err());

        let future = dir.join("futura.db");
        {
            let s = Store::open(&dir.join("f.db")).unwrap();
            let f = future.clone();
            s.call_blocking(move |c| backup_to(c, &f)).unwrap();
        }
        Connection::open(&future).unwrap().pragma_update(None, "user_version", migrate::latest_version() + 1).unwrap();
        assert!(matches!(inspect(&future), Err(Error::DbTooNew { .. })));

        let live = Store::open(&dir.join("live.db")).unwrap();
        seed_bank(&live, 4);
        for bad in [text, other, future] {
            assert!(live.call_blocking(move |c| restore_from(c, &bad, "x")).is_err());
        }
        assert_eq!(live.call_blocking(|c| crate::questions::question_count(c)).unwrap(), 4, "nothing changed");
        assert!(!dir.join("backups").exists(), "no safety copy for a refused restore");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_older_backup_is_migrated_on_restore() {
        let dir = scratch("old");
        let old = dir.join("v1.db");
        {
            let s = Store::open(&dir.join("src.db")).unwrap();
            seed_bank(&s, 6);
            let o = old.clone();
            s.call_blocking(move |c| backup_to(c, &o)).unwrap();
        }
        // Pretend it predates the official-exam tables.
        let c = Connection::open(&old).unwrap();
        c.execute_batch("DROP TABLE exam_item; DROP TABLE exam; ALTER TABLE question DROP COLUMN retired;").unwrap();
        c.pragma_update(None, "user_version", 2).unwrap();
        drop(c);
        let live = Store::open(&dir.join("live.db")).unwrap();
        live.call_blocking(move |c| restore_from(c, &old, "s")).unwrap();
        assert_eq!(live.call_blocking(|c| crate::questions::question_count(c)).unwrap(), 6);
        assert!(live.call_blocking(|c| crate::exams::list_exams(c)).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
