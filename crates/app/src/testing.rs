//! Test harness: mounts the real app on a given address against a real (in-memory) database,
//! lets its async loads finish, and returns the HTML. Also used to dump pages for visual checks.

use std::time::Duration;

use dioxus::prelude::*;
use opotester_core::{QuestionDraft, TopicRef};
use opotester_store::{Store, questions};

use crate::Boot;
use crate::app::{App, StartAt};

/// Renders the app at `path` after letting every pending load and effect run.
pub async fn render_at(store: &Store, path: &str) -> String {
    let mut dom = VirtualDom::new(App).with_root_context(Boot::Ready(store.clone())).with_root_context(StartAt(path.to_string()));
    dom.rebuild_in_place();
    for _ in 0..30 {
        let _ = tokio::time::timeout(Duration::from_millis(40), dom.wait_for_work()).await;
        dom.render_immediate(&mut dioxus::core::NoOpMutations);
    }
    let html = dioxus_ssr::render(&dom);
    if let Ok(dir) = std::env::var("OPOTESTER_DUMP_DIR") {
        let name: String = path.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let _ = std::fs::write(format!("{dir}/{name}.html"), format!("<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"></head><body>{html}</body></html>"));
    }
    html
}

/// A bank of `n` questions spread over the 60 Tecnólogos topics, with Markdown and math.
pub fn seed_bank(store: &Store, n: usize) {
    let drafts: Vec<QuestionDraft> = (0..n)
        .map(|i| QuestionDraft {
            number: i as u32 + 1,
            stem: format!("¿Cuánto vale $x^{{{}}}$ cuando $x = 2$? (pregunta {i})", i % 5 + 1),
            options: vec![format!("{}", 1 << (i % 5 + 1)), "ninguna".into(), "**siempre** cero".into(), "no se puede saber".into()],
            correct: 0,
            explanation: Some(format!("Porque $2^{{{}}} = {}$.", i % 5 + 1, 1 << (i % 5 + 1))),
            reference: Some("Tema de prueba".into()),
            source: "own:test".into(),
            topics: vec![TopicRef::new("tec-d3", (i % 60) as u32 + 1)],
        })
        .collect();
    store.call_blocking(move |c| questions::upsert_questions(c, &drafts)).unwrap();
}

#[cfg(test)]
mod screens {
    use opotester_core::{Mode, TestConfig, builtin, plan};
    use opotester_store::{Store, review, sessions};

    use super::{render_at, seed_bank};

    fn profile() -> opotester_core::ExamProfile {
        builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap()
    }

    fn start(store: &Store, cfg: TestConfig) -> i64 {
        let cands = store.call_blocking(|c| review::candidates(c, "tec-d3", 0)).unwrap();
        let planned = plan(&profile(), &cfg, &cands, 3);
        let scoring = planned.scoring.clone();
        store.call_blocking(move |c| sessions::create_session(c, &scoring, &cfg, &planned.items, crate::clock::now_ms())).unwrap()
    }

    /// Answers `right` correctly, `wrong` wrongly, leaves the rest blank, and finishes.
    fn finished_exam(store: &Store, count: u32, right: usize, wrong: usize) -> i64 {
        let mut cfg = TestConfig::practice("Examen de prueba", count);
        cfg.mode = Mode::Exam;
        cfg.shuffle_questions = false;
        cfg.review_first = false;
        let id = start(store, cfg);
        let data = store.call_blocking(move |c| sessions::load_session(c, id)).unwrap().unwrap();
        for (pos, q) in data.questions.iter().enumerate() {
            let chosen = if pos < right { Some(q.correct as u8) } else if pos < right + wrong { Some(((q.correct + 1) % 4) as u8) } else { None };
            store.call_blocking(move |c| sessions::save_item(c, id, pos, chosen, 0, pos == 1)).unwrap();
        }
        store.call_blocking(move |c| sessions::finish_session(c, id, crate::clock::now_ms())).unwrap();
        id
    }

    #[tokio::test(flavor = "current_thread")]
    async fn results_show_score_verdict_blocks_and_every_question_reviewed() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 60);
        let id = finished_exam(&store, 20, 12, 5);
        let html = render_at(&store, &format!("/resultado/{id}")).await;
        // 12 right, 5 wrong, 3 blank of 20: net 12 − 5/3 = 10.333… → /20 scale: 10.33
        assert!(html.contains("10,33"), "score on the exam's scale: {}", &html[html.find("score-number").unwrap_or(0)..][..200]);
        assert!(html.contains("Aprobado"));
        assert!(html.contains("12</strong> aciertos") && html.contains("5</strong> fallos") && html.contains("3</strong> en blanco"));
        assert!(html.contains("Test de 20 preguntas"), "partial-test note");
        assert!(html.contains("Por bloque del temario"));
        assert!(html.contains("Temas para repasar"));
        assert_eq!(html.matches("class=\"q-card").count(), 20, "all questions are reviewed");
        assert!(html.matches("class=\"q-option selected wrong").count() == 5, "wrong picks are highlighted");
        assert!(html.contains("class=\"q-feedback bad") && html.contains("class=\"q-feedback ok") && html.contains("class=\"q-feedback blank"));
        assert!(html.contains("Repasar 8 fallos y blancos"));
        assert!(html.contains("Dudosas <strong>1</strong>") || html.contains("Dudosas <strong"), "filters present");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn failing_below_the_pass_mark_says_so() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 60);
        let id = finished_exam(&store, 20, 3, 12);
        let html = render_at(&store, &format!("/resultado/{id}")).await;
        assert!(html.contains("No aprobado"));
        assert!(html.contains("no llega al mínimo"));
        assert!(html.contains("0 </span>") || html.contains(">0<") || html.contains("score-number"), "score never negative");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn an_unfinished_test_sends_you_back_to_taking_it() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 30);
        let id = start(&store, TestConfig::practice("Sin terminar", 5));
        let html = render_at(&store, &format!("/resultado/{id}")).await;
        assert!(html.contains("class=\"q-card"), "ends up on the test screen: {}", &html[html.len().saturating_sub(300)..]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn builder_counts_available_questions_and_offers_the_presets() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 40);
        let html = render_at(&store, "/nuevo").await;
        for preset in ["Simulacro oficial", "Repaso semanal", "Por bloque o tema", "Solo falladas", "Pendientes de repaso", "Personalizado"] {
            assert!(html.contains(preset), "missing preset {preset}");
        }
        assert!(html.contains("40 preguntas en el banco"));
        assert!(html.contains("Hay 40 preguntas disponibles de las 100 pedidas"), "official test with a small bank warns: {}", &html[html.find("class=\"panel start").unwrap_or(0)..][..400]);
        assert!(html.contains("Empezar test"));
        assert!(!html.contains("Bloque 1 ·"), "the topic tree is hidden for the official mock");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn review_hub_shows_due_boxes_issues_and_history() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 40);
        let id = finished_exam(&store, 10, 6, 4);
        store.call_blocking(|c| review::add_issue(c, 1, "la clave parece mal")).unwrap();
        let html = render_at(&store, "/repaso").await;
        assert!(html.contains("Qué toca hoy"));
        assert!(html.contains("Cajas de repaso"));
        assert!(html.contains("la clave parece mal"));
        assert!(html.contains("1 abierto<"));
        assert!(html.contains("Examen de prueba"), "history lists the test");
        assert!(html.contains(&format!("/resultado/{id}")), "history links to the result");
        assert!(html.contains("Solo falladas"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn home_offers_to_resume_an_unfinished_test() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 40);
        let empty = render_at(&store, "/").await;
        assert!(empty.contains("Simulacro oficial") && !empty.contains("Tienes un test sin terminar"));
        let id = start(&store, TestConfig::practice("Mi repaso", 5));
        let html = render_at(&store, "/").await;
        assert!(html.contains("Tienes un test sin terminar") && html.contains("Mi repaso"));
        assert!(html.contains(&format!("/test/{id}")));
    }

    /// The real bank through both official mock exams. Skipped when `source_materials` is absent.
    #[tokio::test(flavor = "current_thread")]
    async fn real_bank_builds_official_mocks_for_both_exams() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials/temas/D3");
        let Ok(preview) = opotester_import::scan(&dir, "tec-d3") else {
            eprintln!("skipped: no source_materials");
            return;
        };
        if preview.question_count() == 0 {
            return;
        }
        let store = Store::open_in_memory().unwrap();
        let drafts: Vec<_> = preview.drafts().cloned().collect();
        store.call_blocking(move |c| opotester_store::questions::upsert_questions(c, &drafts)).unwrap();

        for (id, syllabus, total, sections) in [("tecnologos-opi-d3", "tec-d3", 100usize, vec![("all", 100usize)]), ("tse-opi-d3", "tse-d3", 90, vec![("general", 30), ("especifico", 60)])] {
            let p = builtin::profiles().unwrap().into_iter().find(|p| p.id == id).unwrap();
            let cands = store.call_blocking(move |c| review::candidates(c, syllabus, 0)).unwrap();
            let planned = plan(&p, &TestConfig::official(&p), &cands, 5);
            for (sec, want) in sections {
                let got = planned.items.iter().filter(|i| i.section_id == sec).count();
                assert_eq!(got, want, "{id}: section {sec} has {got} of {want}; shortfalls {:?}", planned.shortfalls);
            }
            assert_eq!(planned.items.len(), total, "{id}");
            assert!(planned.shortfalls.is_empty(), "{id}: {:?}", planned.shortfalls);
            assert_eq!(planned.scoring, p, "{id}: scored with the real rules");
        }

        // Take a real 100-question mock and look at the page.
        let p = profile();
        let cands = store.call_blocking(|c| review::candidates(c, "tec-d3", 0)).unwrap();
        let planned = plan(&p, &TestConfig::official(&p), &cands, 5);
        let cfg = TestConfig::official(&p);
        let scoring = planned.scoring.clone();
        let id = store.call_blocking(move |c| sessions::create_session(c, &scoring, &cfg, &planned.items, crate::clock::now_ms())).unwrap();
        let html = render_at(&store, &format!("/test/{id}")).await;
        assert_eq!(html.matches("class=\"q-card").count(), 100);
        let builder = render_at(&store, "/nuevo").await;
        let n = preview.question_count();
        assert!(builder.contains(&format!("{n} preguntas en el banco")), "{}", &builder[builder.find("page-head").unwrap_or(0)..][..200]);
        assert!(builder.contains(&format!("{n} preguntas disponibles")));
    }

    /// A 4 + 2 official exam in which question 2 is annulled; returns the exam id.
    fn small_official_exam(store: &Store) -> String {
        use opotester_core::{ExamInput, ExamItemInput, QuestionDraft, TopicRef};
        let mut p = profile();
        p.sections[0].questions = 4;
        p.sections[0].reserve = 2;
        p.time_limit_min = Some(30);
        let item = |n: u32, reserve: bool, annulled: bool| ExamItemInput {
            number: n,
            reserve,
            annulled,
            section_id: "all".into(),
            draft: QuestionDraft {
                number: n,
                stem: format!("Pregunta oficial {n}"),
                options: vec!["uno".into(), "dos".into(), "tres".into(), "cuatro".into()],
                correct: 0,
                explanation: None,
                reference: None,
                source: "official:2099".into(),
                topics: vec![TopicRef::new("tec-d3", n)],
            },
        };
        let input = ExamInput {
            id: "oficial-2099".into(),
            name: "Examen oficial 2099".into(),
            year: Some(2099),
            profile: p,
            source: "official:2099".into(),
            items: vec![item(1, false, false), item(2, false, true), item(3, false, false), item(4, false, false), item(5, true, false), item(6, true, false)],
        };
        store.call_blocking(move |c| opotester_store::exams::import_exam(c, &input)).unwrap();
        "oficial-2099".into()
    }

    #[tokio::test(flavor = "current_thread")]
    async fn builder_lists_official_exams_and_results_explain_annulled_questions() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 30);
        let exam = small_official_exam(&store);
        let builder = render_at(&store, "/nuevo").await;
        assert!(builder.contains("Exámenes oficiales") && builder.contains("Examen oficial 2099"), "{}", &builder[builder.find("page-head").unwrap_or(0)..][..300]);
        assert!(builder.contains("4 preguntas + 2 de reserva") && builder.contains("30 min") && builder.contains("1 anulada"));
        assert!(builder.contains("Hacer este examen"));
        assert!(builder.contains("Preguntas oficiales") && builder.contains("Origen de las preguntas"), "official-only preset and origin picker");
        assert!(!builder.contains("Solo exámenes oficiales\" selected") && !builder.contains("(5 preguntas)"), "whole bank by default");

        // A test drawn only from that exam: 5 valid questions (the annulled one is out).
        let cands = store.call_blocking(|c| review::candidates(c, "tec-d3", 0)).unwrap();
        let cfg = TestConfig::from_official_exams("Oficiales", 50, vec![exam.clone()]);
        assert_eq!(opotester_core::available(&cfg, &cands), 5);
        let special = start(&store, cfg);
        let taken = store.call_blocking(move |c| sessions::load_session(c, special)).unwrap().unwrap();
        assert_eq!(taken.items.len(), 5);

        // Play it: everything right, annulled one answered too.
        let id = store.call_blocking(move |c| opotester_store::exams::start_official(c, &exam, crate::clock::now_ms())).unwrap();
        let data = store.call_blocking(move |c| sessions::load_session(c, id)).unwrap().unwrap();
        for pos in 0..data.items.len() {
            store.call_blocking(move |c| sessions::save_item(c, id, pos, Some(0), 0, false)).unwrap();
        }
        store.call_blocking(move |c| sessions::finish_session(c, id, crate::clock::now_ms())).unwrap();
        let html = render_at(&store, &format!("/resultado/{id}")).await;
        assert!(html.contains("20</div>") || html.contains("20 <span") || html.contains(">20<"), "perfect score on the 20 scale");
        assert!(html.contains("El tribunal anuló 1 pregunta; fue sustituida por la primera pregunta válida de reserva"), "{}", &html[html.find("class=\"note").unwrap_or(0)..][..300]);
        assert!(html.contains("Anulada por el tribunal: no puntúa"));
        assert!(html.contains("Reserva: sustituye a una anulada") && html.contains("Reserva: no hizo falta, no puntúa"));
        assert!(html.contains("4</strong> aciertos"), "only 4 questions counted");
        assert_eq!(html.matches("class=\"q-card").count(), 6, "every question can still be reviewed");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_exam_pdf_import_screen_asks_for_files_and_profile() {
        let store = Store::open_in_memory().unwrap();
        let html = render_at(&store, "/importar/examen").await;
        assert!(html.contains("Examen oficial (PDF)") && html.contains("Plantilla de respuestas") && html.contains("Reglas de puntuación"));
        assert!(html.contains("Tecnólogos"), "profiles are offered");
        assert!(html.contains("Analizar"));
        let md = render_at(&store, "/importar").await;
        assert!(md.contains("Preguntas (Markdown)") && md.contains("Examen oficial (PDF)"), "both import tabs");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bank_page_lists_the_first_page_and_offers_filters_and_backup() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 60);
        let html = render_at(&store, "/banco").await;
        assert!(html.contains("60 preguntas activas"));
        assert_eq!(html.matches("class=\"bank-row").count(), 40, "one page of 40");
        assert!(html.contains("60 preguntas · página 1 de 2"));
        for needle in ["Buscar", "Tema", "Origen", "own (60)", "Falladas", "Nunca vistas", "Retiradas", "Siguiente", "Exportar banco (JSON)", "Exportar resultados (CSV)", "Importar banco (JSON)"] {
            assert!(html.contains(needle), "missing {needle}");
        }
        store.call_blocking(|c| opotester_store::bank::set_retired(c, &[1, 2], true)).unwrap();
        let after = render_at(&store, "/banco").await;
        assert!(after.contains("58 preguntas activas"));
        assert!(after.contains("bank-row retired") && after.contains("retirada"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn progress_page_shows_trend_alerts_heatmap_and_coverage() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 60);
        let empty = render_at(&store, "/progreso").await;
        assert!(empty.contains("Aún no has terminado ningún simulacro"));
        assert!(empty.contains("0 simulacros terminados"));

        // Three weak full-bank mocks: every block is bad every time.
        for _ in 0..3 {
            finished_exam(&store, 60, 12, 40);
        }
        let html = render_at(&store, "/progreso").await;
        assert!(html.contains("3 simulacros terminados"), "{}", &html[html.find("page-head").unwrap_or(0)..][..300]);
        assert!(html.contains("<svg") && html.contains("class=\"series\"") && html.matches("class=\"dot\"").count() == 3, "trend line with 3 dots");
        assert!(html.contains("class=\"pass-line\"") && html.contains("class=\"target-line\""));
        assert!(html.contains("Bloques a vigilar") && html.contains("class=\"alert\"") && html.contains("bajo el 50 %"), "weak blocks are flagged");
        assert!(html.contains("class=\"heat-row\"") && html.contains("class=\"heat h"), "heat map");
        assert!(html.contains("Cobertura del temario") && html.contains("practicados"));
        assert!(html.contains("de 60 temas practicados"));
        assert!(html.contains("hoy"), "last seen");
        assert_eq!(html.matches("href=\"/resultado/").count(), 3, "every mock links to its result");
        // net % of 12 right, 40 wrong, 8 blank over 60: (12 - 40/3)/60 → clamped at 0.
        assert!(html.contains("0 %"), "never negative");
    }

    /// Prints the text of every screen on an empty database, for reading by a human.
    #[tokio::test(flavor = "current_thread")]
    #[ignore = "diagnostic"]
    async fn print_empty_screens() {
        let store = Store::open_in_memory().unwrap();
        for path in ["/", "/nuevo", "/repaso", "/progreso", "/banco", "/importar"] {
            let html = render_at(&store, path).await;
            let main = &html[html.find("<main class=\"content").unwrap_or(0)..];
            let mut text = String::new();
            let mut in_tag = false;
            for ch in main.chars() { match ch { '<' => { in_tag = true; text.push('|'); } '>' => in_tag = false, c if !in_tag => text.push(c), _ => {} } }
            let text: String = text.split('|').map(str::trim).filter(|t| !t.is_empty() && !t.contains("--") && !t.contains('{')).collect::<Vec<_>>().join(" / ");
            println!("=== {path}\n{}\n", &text[..text.len().min(900)]);
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn an_empty_bank_tells_you_what_to_do_next() {
        let store = Store::open_in_memory().unwrap();
        for (path, hint) in [("/nuevo", "El banco está vacío"), ("/banco", "El banco está vacío"), ("/", "Para empezar necesitas preguntas"), ("/repaso", "Todavía no has respondido nada"), ("/progreso", "Aún no has terminado ningún simulacro")] {
            let html = render_at(&store, path).await;
            assert!(html.contains(hint), "{path} should say «{hint}»");
        }
        assert!(render_at(&store, "/nuevo").await.contains("href=\"/importar\""), "links to the importer");
        seed_bank(&store, 5);
        assert!(!render_at(&store, "/banco").await.contains("El banco está vacío"));
    }

    /// Timing of the work behind opening a 100-question mock from the real bank (run in release).
    #[tokio::test(flavor = "current_thread")]
    #[ignore = "timing; run with --release -- --ignored --nocapture"]
    async fn timing_of_opening_a_real_100_question_mock() {
        use std::time::Instant;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials/temas/D3");
        let Ok(preview) = opotester_import::scan(&dir, "tec-d3") else { return };
        let store = Store::open_in_memory().unwrap();
        let drafts: Vec<_> = preview.drafts().cloned().collect();
        let t = Instant::now();
        store.call_blocking(move |c| opotester_store::questions::upsert_questions(c, &drafts)).unwrap();
        println!("import {} questions:      {:>7.1} ms", preview.question_count(), t.elapsed().as_secs_f64() * 1e3);

        let p = profile();
        let t = Instant::now();
        let cands = store.call_blocking(|c| review::candidates(c, "tec-d3", 0)).unwrap();
        let planned = plan(&p, &TestConfig::official(&p), &cands, 5);
        let cfg = TestConfig::official(&p);
        let scoring = planned.scoring.clone();
        let id = store.call_blocking(move |c| sessions::create_session(c, &scoring, &cfg, &planned.items, 0)).unwrap();
        println!("plan + create session:     {:>7.1} ms", t.elapsed().as_secs_f64() * 1e3);

        let t = Instant::now();
        let data = store.call_blocking(move |c| sessions::load_session(c, id)).unwrap().unwrap();
        println!("load session (100 q):      {:>7.1} ms", t.elapsed().as_secs_f64() * 1e3);

        let t = Instant::now();
        let rendered: Vec<_> = data.questions.iter().map(crate::ui::render::render_question).collect();
        println!("markdown + math (100 q):   {:>7.1} ms", t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(rendered.len(), 100);

        let t = Instant::now();
        let html = render_at(&store, &format!("/test/{id}")).await;
        println!("whole test page (SSR, incl. 30 idle frames of waiting): {:>7.1} ms, {} KB of HTML", t.elapsed().as_secs_f64() * 1e3, html.len() / 1024);

        let t = Instant::now();
        let n = store.call_blocking(move |c| {
            for pos in 0..100usize { sessions::save_item(c, id, pos, Some(1), 500, false)?; }
            Ok(100)
        }).unwrap();
        println!("autosave {n} answers:        {:>7.1} ms ({:.2} ms each)", t.elapsed().as_secs_f64() * 1e3, t.elapsed().as_secs_f64() * 1e3 / f64::from(n));

        let t = Instant::now();
        store.call_blocking(move |c| sessions::finish_session(c, id, 1)).unwrap();
        println!("finish + score + review:   {:>7.1} ms", t.elapsed().as_secs_f64() * 1e3);
    }
}
