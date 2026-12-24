//! SQLite persistence for OpoTester.
//!
//! All database work happens on one dedicated thread that owns the connection, so the UI thread
//! never blocks on disk. Callers send a closure and await its result (see [`Store::call`]).

pub mod backup;
pub mod bank;
mod error;
pub mod exams;
pub mod export;
mod migrate;
pub mod queries;
pub mod questions;
pub mod stats;
pub mod review;
pub mod sessions;
mod seed;
mod store;

pub use questions::ImportStats;
pub use error::{Error, Result};
pub use store::{Store, default_db_path};
