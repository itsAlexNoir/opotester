//! Everything that depends on the operating system: file pickers, save dialogs and folders.
//!
//! Pages call this module and never `cfg` on the platform. Desktop uses native dialogs (`rfd`).
//! Android uses the system document picker through JNI and copies what the user picks into the
//! app cache, so the rest of the app can keep working with plain paths.

use std::future::Future;
use std::path::PathBuf;

#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
use desktop as imp;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
use android as imp;

/// A file the user picked, available as a local path.
#[derive(Clone, Debug)]
pub struct Picked {
    #[allow(dead_code)]
    pub name: String,
    pub path: PathBuf,
}

/// Whether the platform can pick a whole folder. Android cannot: the user picks files instead.
pub const CAN_PICK_FOLDER: bool = cfg!(not(target_os = "android"));

/// `true` on phones, where there is no keyboard shortcut layer and no folder access.
pub const IS_MOBILE: bool = cfg!(target_os = "android");

/// Lets the user pick one or more files with the given extensions (no dot).
pub async fn pick_files(title: &str, filter_name: &str, exts: &[&str], multiple: bool) -> Vec<Picked> {
    imp::pick_files(title, filter_name, exts, multiple).await
}

/// Lets the user pick a folder. `None` if cancelled or unsupported.
pub async fn pick_folder(title: &str) -> Option<PathBuf> {
    imp::pick_folder(title).await
}

/// Asks where to save, then calls `produce` for the content and writes it.
///
/// Returns `None` if the user cancelled, otherwise a message describing where it was saved or why
/// it could not be. `produce` runs only after the user has chosen a destination.
pub async fn save_with<F, Fut>(suggested_name: &str, filter_name: &str, ext: &str, produce: F) -> Option<Result<String, String>>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Vec<u8>, String>>,
{
    imp::save_with(suggested_name, filter_name, ext, produce).await
}

/// Completes when the user asks to go back (Android's back button or gesture). Never completes
/// on desktop.
pub async fn wait_back() {
    imp::wait_back().await
}

/// Sends the app to the background. Only meaningful on Android.
pub fn leave_app() {
    imp::leave_app()
}

/// Keeps the screen on while a timed test runs. Only meaningful on Android.
pub fn keep_screen_on(on: bool) {
    imp::keep_screen_on(on)
}

/// Prints a diagnostic line (stderr on desktop, logcat tag `OpoTester` on Android).
#[allow(dead_code)]
pub fn log(message: &str) {
    imp::log(message)
}

/// Routes panics somewhere visible. Call once at startup.
pub fn init_logging() {
    imp::init_logging()
}

/// Folder that holds `opotester.db`.
pub fn data_dir() -> PathBuf {
    imp::data_dir()
}

/// Path of the database, honouring `OPOTESTER_DB` for tests and development.
pub fn db_path() -> PathBuf {
    match std::env::var_os("OPOTESTER_DB") {
        Some(p) => PathBuf::from(p),
        None => data_dir().join("opotester.db"),
    }
}

/// Scratch folder for copies of picked files. Emptied at every start.
pub fn cache_dir() -> PathBuf {
    let dir = imp::cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Deletes leftovers of earlier runs from the cache folder.
pub fn clean_cache() {
    let dir = cache_dir().join("picked");
    let _ = std::fs::remove_dir_all(dir);
}

/// A fresh empty folder under the cache for one pick.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn fresh_pick_dir() -> std::io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = cache_dir().join("picked").join(format!("{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
