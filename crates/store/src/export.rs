//! Export of the bank (JSON, CSV) and of results (CSV), and re-import of the JSON bank.

use opotester_core::{QuestionDraft, TopicRef};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::questions::{ImportStats, get_question, upsert_questions_with_ids};
use crate::stats::finished_sessions;
use crate::{Error, Result};

const FORMAT: &str = "opotester-bank";
const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct BankFile {
    format: String,
    version: u32,
    questions: Vec<ExportedQuestion>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct ExportedQuestion {
    pub source: String,
    pub stem: String,
    pub options: Vec<String>,
    /// Index into `options`.
    pub correct: usize,
    pub explanation: Option<String>,
    pub reference: Option<String>,
    pub topics: Vec<TopicRef>,
    #[serde(default)]
    pub retired: bool,
}

fn all_questions(conn: &Connection) -> Result<Vec<ExportedQuestion>> {
    let ids: Vec<(i64, bool)> = conn
        .prepare("SELECT id, retired FROM question ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut tags = conn.prepare("SELECT syllabus_id, topic FROM question_topic WHERE question_id = ?1 ORDER BY syllabus_id, topic")?;
    let mut out = Vec::with_capacity(ids.len());
    for (id, retired) in ids {
        let Some(q) = get_question(conn, id)? else { continue };
        let topics = tags.query_map([id], |r| Ok(TopicRef::new(r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))?.collect::<rusqlite::Result<_>>()?;
        out.push(ExportedQuestion { source: q.source, stem: q.stem, options: q.options, correct: q.correct, explanation: q.explanation, reference: q.reference, topics, retired });
    }
    Ok(out)
}

/// The whole bank as pretty JSON, readable by [`import_bank_json`].
pub fn bank_json(conn: &Connection) -> Result<String> {
    Ok(serde_json::to_string_pretty(&BankFile { format: FORMAT.into(), version: VERSION, questions: all_questions(conn)? })?)
}

/// Loads a bank exported by [`bank_json`]. Idempotent, like every importer.
pub fn import_bank_json(conn: &mut Connection, text: &str) -> Result<ImportStats> {
    let file: BankFile = serde_json::from_str(text)?;
    if file.format != FORMAT {
        return Err(Error::Invalid(format!("no es un banco de OpoTester (formato «{}»)", file.format)));
    }
    if file.version > VERSION {
        return Err(Error::Invalid(format!("el archivo es de una versión más nueva ({}), esta aplicación entiende hasta la {VERSION}", file.version)));
    }
    let mut drafts = Vec::with_capacity(file.questions.len());
    for (i, q) in file.questions.iter().enumerate() {
        if q.options.len() < 2 || q.correct >= q.options.len() || q.stem.trim().is_empty() {
            return Err(Error::Invalid(format!("la pregunta {} del archivo no es válida (enunciado vacío, menos de 2 alternativas o clave fuera de rango)", i + 1)));
        }
        drafts.push(QuestionDraft {
            number: i as u32 + 1,
            stem: q.stem.clone(),
            options: q.options.clone(),
            correct: q.correct,
            explanation: q.explanation.clone(),
            reference: q.reference.clone(),
            source: q.source.clone(),
            topics: q.topics.clone(),
        });
    }
    let (stats, ids) = upsert_questions_with_ids(conn, &drafts)?;
    let tx = conn.transaction()?;
    for (q, id) in file.questions.iter().zip(ids) {
        if q.retired {
            tx.execute("UPDATE question SET retired = 1 WHERE id = ?1", [id])?;
        }
    }
    tx.commit()?;
    Ok(stats)
}

/// One CSV field, quoted only when it has to be (RFC 4180).
pub fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) { format!("\"{}\"", value.replace('"', "\"\"")) } else { value.to_string() }
}

fn csv_row(fields: &[String]) -> String {
    let mut line = fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(",");
    line.push_str("\r\n");
    line
}

/// UTF-8 byte-order mark: makes Excel read the accents correctly.
const BOM: &str = "\u{feff}";

/// The bank as a spreadsheet: one row per question, options in columns A–D (and E if present).
pub fn bank_csv(conn: &Connection) -> Result<String> {
    let questions = all_questions(conn)?;
    let width = questions.iter().map(|q| q.options.len()).max().unwrap_or(4).max(4);
    let mut out = String::from(BOM);
    let mut header: Vec<String> = ["fuente", "enunciado"].map(String::from).to_vec();
    header.extend((0..width).map(|i| format!("alternativa_{}", (b'a' + i as u8) as char)));
    header.extend(["correcta", "explicacion", "referencia", "temas", "retirada"].map(String::from));
    out.push_str(&csv_row(&header));
    for q in &questions {
        let mut row = vec![q.source.clone(), q.stem.clone()];
        row.extend((0..width).map(|i| q.options.get(i).cloned().unwrap_or_default()));
        row.push(((b'a' + q.correct as u8) as char).to_string());
        row.push(q.explanation.clone().unwrap_or_default());
        row.push(q.reference.clone().unwrap_or_default());
        row.push(q.topics.iter().map(|t| format!("{}:{}", t.syllabus, t.number)).collect::<Vec<_>>().join(";"));
        row.push(if q.retired { "sí".into() } else { String::new() });
        out.push_str(&csv_row(&row));
    }
    Ok(out)
}

/// One row per finished test.
pub fn results_csv(conn: &Connection) -> Result<String> {
    let mut out = String::from(BOM);
    out.push_str(&csv_row(&["id", "test", "modo", "fecha_fin", "aciertos", "fallos", "blancos", "anuladas", "nota", "sobre", "minimo", "aprobado", "neto_pct"].map(String::from)));
    for m in finished_sessions(conn)? {
        let r = &m.report;
        let when = chrono_like(m.finished_at);
        out.push_str(&csv_row(&[
            m.session_id.to_string(),
            m.label.clone(),
            m.mode.as_str().to_string(),
            when,
            r.correct.to_string(),
            r.wrong.to_string(),
            r.blank.to_string(),
            r.annulled.to_string(),
            format!("{:.2}", r.total),
            format!("{:.2}", r.max),
            format!("{:.2}", r.pass_min),
            if r.passed { "sí".into() } else { "no".into() },
            format!("{:.1}", opotester_core::progress::net_percent(r.correct, r.wrong, m.questions(), m.penalty)),
        ]));
    }
    Ok(out)
}

/// `YYYY-MM-DD HH:MM` in UTC (a stable, sortable form for spreadsheets).
fn chrono_like(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use crate::bank::set_retired;
    use crate::sessions::tests::seed_bank;

    #[test]
    fn json_roundtrips_into_an_empty_database_including_tags_and_retired() {
        let a = Store::open_in_memory().unwrap();
        seed_bank(&a, 12);
        a.call_blocking(|c| set_retired(c, &[4], true)).unwrap();
        let json = a.call_blocking(|c| bank_json(c)).unwrap();
        assert!(json.contains("\"format\": \"opotester-bank\""));

        let b = Store::open_in_memory().unwrap();
        let stats = b.call_blocking({ let j = json.clone(); move |c| import_bank_json(c, &j) }).unwrap();
        assert_eq!((stats.inserted, stats.unchanged), (12, 0));
        let again = b.call_blocking({ let j = json.clone(); move |c| import_bank_json(c, &j) }).unwrap();
        assert_eq!((again.inserted, again.unchanged), (0, 12), "importing twice changes nothing");
        let json_b = b.call_blocking(|c| bank_json(c)).unwrap();
        assert_eq!(json, json_b, "export → import → export is the identity");
        assert_eq!(b.call_blocking(|c| crate::questions::question_count(c)).unwrap(), 11, "retired state survived");
    }

    #[test]
    fn import_refuses_foreign_or_broken_files() {
        let store = Store::open_in_memory().unwrap();
        let err = |t: &str| { let t = t.to_string(); store.call_blocking(move |c| import_bank_json(c, &t)).unwrap_err().to_string() };
        assert!(err("{}").contains("JSON") || err("{}").contains("missing"));
        assert!(err(r#"{"format":"otra","version":1,"questions":[]}"#).contains("no es un banco"));
        assert!(err(r#"{"format":"opotester-bank","version":99,"questions":[]}"#).contains("más nueva"));
        assert!(err(r#"{"format":"opotester-bank","version":1,"questions":[{"source":"x","stem":"s","options":["a","b"],"correct":5,"explanation":null,"reference":null,"topics":[]}]}"#).contains("pregunta 1"));
    }

    #[test]
    fn csv_quotes_only_what_needs_it() {
        assert_eq!(csv_field("simple"), "simple");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("di \"hola\""), "\"di \"\"hola\"\"\"");
        assert_eq!(csv_field("dos\nlíneas"), "\"dos\nlíneas\"");
    }

    #[test]
    fn bank_csv_has_a_header_one_row_per_question_and_survives_awkward_text() {
        let store = Store::open_in_memory().unwrap();
        let d = QuestionDraft {
            number: 1,
            stem: "¿Qué es \"FAIR\", exactamente?\nExplica.".into(),
            options: vec!["a, b".into(), "c".into(), "d".into(), "e".into()],
            correct: 2,
            explanation: Some("porque sí".into()),
            reference: None,
            source: "own:x".into(),
            topics: vec![TopicRef::new("tec-d3", 3), TopicRef::new("tec-d3", 4)],
        };
        store.call_blocking(move |c| crate::questions::upsert_questions(c, &[d])).unwrap();
        let csv = store.call_blocking(|c| bank_csv(c)).unwrap();
        assert!(csv.starts_with('\u{feff}'));
        assert!(csv.contains("fuente,enunciado,alternativa_a,alternativa_b,alternativa_c,alternativa_d,correcta,explicacion,referencia,temas,retirada\r\n"), "{csv}");
        assert!(csv.contains("\"¿Qué es \"\"FAIR\"\", exactamente?\nExplica.\""));
        assert!(csv.contains(",c,porque sí,,tec-d3:3;tec-d3:4,"), "{csv}");
        assert_eq!(csv.matches("\r\n").count(), 2, "header + one question");
    }

    #[test]
    fn results_csv_lists_finished_tests_with_net_percent() {
        use crate::sessions::{create_session, finish_session, load_session, save_item};
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 10);
        let p = opotester_core::builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap();
        let mut cfg = opotester_core::TestConfig::practice("Mi test, con coma", 6);
        cfg.mode = opotester_core::Mode::Exam;
        let cands = store.call_blocking(|c| crate::review::candidates(c, "tec-d3", 0)).unwrap();
        let planned = opotester_core::plan(&p, &cfg, &cands, 2);
        let scoring = planned.scoring.clone();
        let id = store.call_blocking(move |c| create_session(c, &scoring, &cfg, &planned.items, 0)).unwrap();
        let data = store.call_blocking(move |c| load_session(c, id)).unwrap().unwrap();
        for (pos, q) in data.questions.iter().enumerate() {
            let chosen = if pos < 4 { Some(q.correct as u8) } else if pos == 4 { Some(((q.correct + 1) % 4) as u8) } else { None };
            store.call_blocking(move |c| save_item(c, id, pos, chosen, 0, false)).unwrap();
        }
        store.call_blocking(move |c| finish_session(c, id, 1_767_225_600_000)).unwrap(); // 2026-01-01 00:00 UTC
        let csv = store.call_blocking(|c| results_csv(c)).unwrap();
        let line = csv.lines().nth(1).unwrap();
        assert!(line.contains("\"Mi test, con coma\",exam,2026-01-01 00:00,4,1,1,0,"), "{line}");
        // net 4 − 1/3 over 6 questions = 61.1 %
        assert!(line.ends_with(",61.1"), "{line}");
    }

    #[test]
    fn civil_dates_are_right() {
        assert_eq!(chrono_like(0), "1970-01-01 00:00");
        assert_eq!(chrono_like(1_767_225_600_000 + 90 * 60_000), "2026-01-01 01:30");
        assert_eq!(chrono_like(951_782_400_000), "2000-02-29 00:00");
    }
}
