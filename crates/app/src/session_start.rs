//! Turns a [`TestConfig`] into a stored, ready-to-take session.

use opotester_core::{ExamProfile, TestConfig, plan};
use opotester_store::{Store, review, sessions};

use crate::clock::now_ms;

/// Why a test could not be started, in words for the user.
pub async fn start_test(store: &Store, profile: &ExamProfile, cfg: TestConfig) -> Result<i64, String> {
    let (profile, syllabus) = (profile.clone(), profile.syllabus.clone());
    let made = store
        .call(move |conn| {
            let now = now_ms();
            let candidates = review::candidates(conn, &syllabus, now)?;
            let planned = plan(&profile, &cfg, &candidates, now as u64 ^ 0x5DEE_CE66);
            if planned.items.is_empty() {
                return Ok(None);
            }
            Ok(Some(sessions::create_session(conn, &planned.scoring, &cfg, &planned.items, now)?))
        })
        .await
        .map_err(|e| e.to_string())?;
    made.ok_or_else(|| "No hay preguntas que cumplan esos criterios. Cambia los filtros o importa más preguntas.".to_string())
}
