mod app;
mod clock;
mod fmt;
mod session_start;
#[cfg(test)]
mod testing;
mod pages;
mod ui;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use opotester_store::{Store, default_db_path};

/// What the root component receives at startup: a working database or the reason it failed.
#[derive(Clone)]
pub enum Boot {
    Ready(Store),
    Failed(String),
}

fn main() {
    let path = default_db_path();
    let boot = match Store::open(&path) {
        Ok(store) => Boot::Ready(store),
        Err(e) => Boot::Failed(format!("{e}\n\nArchivo: {}", path.display())),
    };

    let window = WindowBuilder::new()
        .with_title("OpoTester")
        .with_inner_size(LogicalSize::new(1180.0, 820.0))
        .with_min_inner_size(LogicalSize::new(760.0, 520.0));

    dioxus::LaunchBuilder::desktop()
        .with_cfg(Config::new().with_window(window))
        .with_context(boot)
        .launch(app::App);
}
