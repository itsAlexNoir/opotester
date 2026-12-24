//! Desktop: native dialogs from `rfd`, folders from `dirs`.

use super::Picked;
use std::future::Future;
use std::path::PathBuf;

pub async fn pick_files(title: &str, filter_name: &str, exts: &[&str], multiple: bool) -> Vec<Picked> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(title);
    if !exts.is_empty() {
        dialog = dialog.add_filter(filter_name, exts);
    }
    let handles = if multiple { dialog.pick_files().await.unwrap_or_default() } else { dialog.pick_file().await.into_iter().collect() };
    handles.into_iter().map(|h| Picked { name: h.file_name(), path: h.path().to_path_buf() }).collect()
}

pub async fn pick_folder(title: &str) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title(title).pick_folder().await.map(|h| h.path().to_path_buf())
}

pub async fn save_with<F, Fut>(suggested_name: &str, filter_name: &str, ext: &str, produce: F) -> Option<Result<String, String>>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Vec<u8>, String>>,
{
    let file = rfd::AsyncFileDialog::new().set_file_name(suggested_name).add_filter(filter_name, &[ext]).save_file().await?;
    let bytes = match produce().await {
        Ok(b) => b,
        Err(e) => return Some(Err(e)),
    };
    Some(file.write(&bytes).await.map(|()| format!("Guardado en {}", file.path().display())).map_err(|e| e.to_string()))
}

/// `~/Library/Application Support/OpoTester` on macOS, `%LOCALAPPDATA%\OpoTester` on Windows,
/// `~/.local/share/OpoTester` on Linux. Local, not roaming: the database should not follow the user
/// from PC to PC (that is what the backup file is for).
pub fn data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("OpoTester")
}

pub fn cache_dir() -> PathBuf {
    std::env::temp_dir().join("OpoTester")
}

pub async fn wait_back() {
    std::future::pending::<()>().await
}

pub fn leave_app() {}

pub fn keep_screen_on(_on: bool) {}

pub fn log(message: &str) {
    eprintln!("{message}");
}

pub fn init_logging() {}
