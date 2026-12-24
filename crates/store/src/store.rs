use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;

use rusqlite::Connection;
use tokio::sync::oneshot;

use crate::{Error, Result, migrate, seed};

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Handle to the database thread. Cheap to clone; the thread stops when the last clone is dropped.
///
/// Two handles are equal when they talk to the same thread, which lets UI components take a
/// `Store` as a property.
#[derive(Clone)]
pub struct Store {
    jobs: mpsc::Sender<Job>,
    id: u64,
}

impl PartialEq for Store {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// Default database path for command-line use: `~/Library/Application Support/OpoTester/opotester.db`
/// on macOS, `%LOCALAPPDATA%\OpoTester\opotester.db` on Windows (override with `OPOTESTER_DB`).
/// The app has its own `platform::db_path`, which also knows about Android.
pub fn default_db_path() -> PathBuf {
    if let Some(p) = std::env::var_os("OPOTESTER_DB") {
        return PathBuf::from(p);
    }
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("OpoTester").join("opotester.db")
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(())
}

fn prepare(conn: &mut Connection) -> Result<()> {
    configure(conn)?;
    migrate::run(conn)?;
    seed::seed_builtin(conn)
}

impl Store {
    /// Opens (creating if needed) the database file, migrates it and loads the built-in data.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| Error::Io(dir.to_path_buf(), e))?;
        }
        let path = path.to_path_buf();
        Self::spawn(move || {
            let mut conn = Connection::open(&path)?;
            // WAL keeps writes from blocking reads; it is a property of the file, set once.
            conn.pragma_update(None, "journal_mode", "WAL")?;
            conn.pragma_update(None, "synchronous", "NORMAL")?;
            prepare(&mut conn)?;
            Ok(conn)
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::spawn(|| {
            let mut conn = Connection::open_in_memory()?;
            prepare(&mut conn)?;
            Ok(conn)
        })
    }

    /// Starts the thread, which builds its own connection; returns once it is ready or has failed.
    fn spawn(init: impl FnOnce() -> Result<Connection> + Send + 'static) -> Result<Self> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<()>>(1);
        thread::Builder::new()
            .name("opotester-store".into())
            .spawn(move || {
                let mut conn = match init() {
                    Ok(c) => {
                        let _ = ready_tx.send(Ok(()));
                        c
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                while let Ok(job) = inbox.recv() {
                    job(&mut conn);
                }
            })
            .map_err(|e| Error::Io(PathBuf::from("opotester-store"), e))?;
        ready_rx.recv().map_err(|_| Error::Closed)??;
        Ok(Self { jobs, id: NEXT_ID.fetch_add(1, Ordering::Relaxed) })
    }

    /// Runs `f` on the database thread and awaits its result without blocking the caller.
    pub async fn call<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        self.jobs
            .send(Box::new(move |conn| {
                let _ = tx.send(f(conn));
            }))
            .map_err(|_| Error::Closed)?;
        rx.await.map_err(|_| Error::Closed)?
    }

    /// Blocking variant for tests and the command-line tool; do not call from the UI thread.
    pub fn call_blocking<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    {
        let (tx, rx) = mpsc::sync_channel(1);
        self.jobs
            .send(Box::new(move |conn| {
                let _ = tx.send(f(conn));
            }))
            .map_err(|_| Error::Closed)?;
        rx.recv().map_err(|_| Error::Closed)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_closures_on_a_single_thread_and_returns_results() {
        let store = Store::open_in_memory().unwrap();
        let a = store.call_blocking(|c| Ok(c.query_row("SELECT 40 + 2", [], |r| r.get::<_, i64>(0))?)).unwrap();
        assert_eq!(a, 42);
        let name = store.call_blocking(|_| Ok(std::thread::current().name().map(str::to_owned))).unwrap();
        assert_eq!(name.as_deref(), Some("opotester-store"));
    }

    #[test]
    fn async_call_works_from_a_runtime() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let store = Store::open_in_memory().unwrap();
        let n = rt.block_on(store.call(|c| Ok(c.query_row("SELECT count(*) FROM exam_profile", [], |r| r.get::<_, i64>(0))?)));
        assert_eq!(n.unwrap(), 3);
    }

    #[test]
    fn file_database_persists_between_opens() {
        let dir = std::env::temp_dir().join(format!("opotester-test-{}", std::process::id()));
        let path = dir.join("nested").join("t.db");
        {
            let s = Store::open(&path).unwrap();
            s.call_blocking(|c| Ok(c.execute("INSERT INTO setting VALUES ('k', 'v')", [])?)).unwrap();
        }
        let s = Store::open(&path).unwrap();
        let v = s.call_blocking(|c| Ok(c.query_row("SELECT value FROM setting WHERE key = 'k'", [], |r| r.get::<_, String>(0))?)).unwrap();
        assert_eq!(v, "v");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clones_are_equal_and_separate_stores_are_not() {
        let a = Store::open_in_memory().unwrap();
        let b = Store::open_in_memory().unwrap();
        assert!(a == a.clone());
        assert!(a != b);
    }

    #[test]
    fn a_failing_closure_returns_its_error_and_the_thread_survives() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.call_blocking(|c| Ok(c.execute("SELECT * FROM missing_table", [])?)).is_err());
        assert!(store.call_blocking(|c| Ok(c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0))?)).is_ok());
    }
}
