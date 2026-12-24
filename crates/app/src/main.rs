mod app;
mod clock;
mod fmt;
mod platform;
mod session_start;
#[cfg(test)]
mod testing;
mod pages;
mod ui;

use opotester_store::Store;

/// What the root component receives at startup: a working database or the reason it failed.
#[derive(Clone)]
pub enum Boot {
    Ready(Store),
    Failed(String),
}

/// `OPOTESTER_CHECK_PDFIUM=<file>` writes whether the PDF engine loads to that file and exits.
/// Packaging checks use it on the installed app, where a GUI program has no console.
fn self_check() {
    if let Some(out) = std::env::var_os("OPOTESTER_CHECK_PDFIUM") {
        let report = match opotester_import::pdf_text::check() {
            Ok(()) => "ok".to_string(),
            Err(e) => format!("error: {e}"),
        };
        let _ = std::fs::write(out, report);
        std::process::exit(0);
    }
}

fn boot() -> Boot {
    self_check();
    platform::init_logging();
    platform::clean_cache();
    let path = platform::db_path();
    match Store::open(&path) {
        Ok(store) => Boot::Ready(store),
        Err(e) => Boot::Failed(format!("{e}\n\nArchivo: {}", path.display())),
    }
}

#[cfg(all(feature = "desktop", not(target_os = "android")))]
fn main() {
    use dioxus::desktop::{Config, LogicalSize, WindowBuilder};

    let boot = boot();
    let window = WindowBuilder::new()
        .with_title("OpoTester")
        .with_inner_size(LogicalSize::new(1180.0, 820.0))
        .with_min_inner_size(LogicalSize::new(760.0, 520.0));

    dioxus::LaunchBuilder::desktop().with_cfg(Config::new().with_window(window)).with_context(boot).launch(app::App);
}

#[cfg(target_os = "android")]
fn main() {
    dioxus::LaunchBuilder::mobile().with_context(boot()).launch(app::App);
}

#[cfg(not(any(feature = "desktop", target_os = "android")))]
fn main() {
    compile_error!("enable the `desktop` feature (default) or build for Android with `mobile`");
}
