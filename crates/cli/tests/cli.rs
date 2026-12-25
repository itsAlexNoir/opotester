use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_opotester-cli")).args(args).output().unwrap()
}

fn out(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn workdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("opotester-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const GOOD: &str = "# Tema 12 · Preguntas propias — Contrastes\n\n**1.** ¿Qué test compara medias?\n\na) t de Student\nb) Chi-cuadrado\nc) Kolmogorov\nd) Ninguno\n\n*Respuestas 1-1: 1-a (t de Student).*\n";
const BAD: &str = "**1.** Sin respuesta\n\na) x\nb) y\n";

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

#[test]
fn validate_succeeds_on_good_files_and_fails_on_bad_ones() {
    let d = workdir("validate");
    write(&d, "12_contrastes_preguntas.md", GOOD);
    let ok = cli(&["validate", d.to_str().unwrap()]);
    assert!(ok.status.success(), "{}", out(&ok));
    assert!(out(&ok).contains("1 archivos · 1 preguntas · 0 avisos · 0 errores"), "{}", out(&ok));

    write(&d, "13_mala_preguntas.md", BAD);
    let bad = cli(&["validate", d.to_str().unwrap()]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(out(&bad).contains("13_mala_preguntas.md:1: error (pregunta 1): no tiene respuesta"), "{}", out(&bad));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn import_is_idempotent_and_stats_reflect_it() {
    let d = workdir("import");
    let db = d.join("t.db");
    let (dir, db) = (d.to_str().unwrap().to_string(), db.to_str().unwrap().to_string());
    write(&d, "12_contrastes_preguntas.md", GOOD);

    let first = cli(&["import", &dir, "--db", &db]);
    assert!(first.status.success(), "{}", out(&first));
    assert!(out(&first).contains("1 nuevas, 0 actualizadas, 0 sin cambios"), "{}", out(&first));
    let second = cli(&["import", &dir, "--db", &db]);
    assert!(out(&second).contains("0 nuevas, 0 actualizadas, 1 sin cambios"), "{}", out(&second));

    let stats = cli(&["stats", "--db", &db]);
    let text = out(&stats);
    assert!(text.contains("  12     1  Pruebas de hipótesis"), "{text}");
    assert!(text.contains("1 preguntas en el banco · 59 de 60 temas sin preguntas"), "{text}");
    // The same question counts for the equivalent TSE topic (30).
    let tse = out(&cli(&["stats", "--syllabus", "tse-d3", "--db", &db]));
    assert!(tse.contains("  30     1  Test estadísticos"), "{tse}");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn import_writes_nothing_when_there_are_errors_unless_asked() {
    let d = workdir("skip");
    let db = d.join("t.db");
    let (dir, db) = (d.to_str().unwrap().to_string(), db.to_str().unwrap().to_string());
    write(&d, "12_contrastes_preguntas.md", GOOD);
    write(&d, "13_mala_preguntas.md", BAD);

    let strict = cli(&["import", &dir, "--db", &db]);
    assert_eq!(strict.status.code(), Some(1));
    assert!(out(&strict).contains("No se ha escrito nada"), "{}", out(&strict));
    assert!(!out(&cli(&["stats", "--db", &db])).contains("1 preguntas en el banco"));

    let lenient = cli(&["import", &dir, "--db", &db, "--skip-invalid"]);
    assert_eq!(lenient.status.code(), Some(1), "still reports failure");
    assert!(out(&lenient).contains("1 nuevas"), "{}", out(&lenient));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_missing_path_is_a_clear_error() {
    let o = cli(&["validate", "/no/existe/nada"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(out(&o).contains("no se puede leer /no/existe/nada"), "{}", out(&o));
    assert!(out(&o).contains("0 preguntas · 0 avisos · 1 errores"), "{}", out(&o));
}

/// A database with one small official exam (question 2 annulled) and one question of the own bank.
fn db_with_official_exam(d: &Path) -> PathBuf {
    use opotester_core::{ExamInput, ExamItemInput, QuestionDraft, TopicRef, builtin};
    let db = d.join("test.db");
    let store = opotester_store::Store::open(&db).unwrap();
    let draft = |n: u32, stem: &str, source: &str| QuestionDraft {
        number: n,
        stem: stem.into(),
        options: vec!["uno".into(), "dos".into(), "tres".into(), "cuatro".into()],
        correct: (n as usize) % 4,
        explanation: None,
        reference: None,
        source: source.into(),
        topics: vec![TopicRef::new("tec-d3", 12)],
    };
    let own = draft(9, "Pregunta propia", "own:x");
    store.call_blocking(move |c| opotester_store::questions::upsert_questions(c, &[own])).unwrap();
    let mut profile = builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap();
    profile.sections[0].questions = 3;
    profile.sections[0].reserve = 1;
    let items = (1..=4)
        .map(|n| ExamItemInput { number: n, draft: draft(n, &format!("Oficial {n}"), "official:2099"), reserve: n == 4, annulled: n == 2, section_id: "all".into() })
        .collect();
    let input = ExamInput { id: "ex-2099".into(), name: "Examen 2099".into(), year: Some(2099), profile, source: "official:2099".into(), items };
    store.call_blocking(move |c| opotester_store::exams::import_exam(c, &input)).unwrap();
    db
}

#[test]
fn test_command_draws_only_official_questions_and_can_save_the_test() {
    let d = workdir("test-official");
    let db = db_with_official_exam(&d);
    let db = db.to_str().unwrap();

    let o = cli(&["test", "--official", "--count", "10", "--seed", "3", "--db", db]);
    assert!(o.status.success(), "{}", out(&o));
    let md = String::from_utf8_lossy(&o.stdout);
    assert!(md.starts_with("# Preguntas de exámenes oficiales"), "{md}");
    for n in [1, 3, 4] {
        assert!(md.contains(&format!("Oficial {n}")), "{md}");
    }
    assert!(!md.contains("Oficial 2") && !md.contains("Pregunta propia"), "no annulled, no own bank: {md}");
    // Each printed key letter is the stored key: «Oficial n» has its right answer at n % 4.
    let key = md.lines().find(|l| l.starts_with("*Respuestas 1-3: ")).expect("key line");
    let stems: Vec<&str> = md.split("**").map(str::trim_start).filter(|b| b.starts_with("Oficial ")).collect();
    assert_eq!(stems.len(), 3);
    for (i, block) in stems.iter().enumerate() {
        let n: usize = block["Oficial ".len()..].split_whitespace().next().unwrap().parse().unwrap();
        let letter = ["a", "b", "c", "d"][n % 4];
        assert!(key.contains(&format!("{}-{letter}", i + 1)), "question {} (Oficial {n}) should be {letter}: {key}", i + 1);
    }
    assert!(out(&o).contains("Solo hay 3 preguntas de las 10 pedidas"));

    // The printed key matches the stored key (correct = n % 4 → "uno".."cuatro").
    let back = d.join("back");
    std::fs::create_dir_all(&back).unwrap();
    std::fs::write(back.join("12_vuelta_preguntas.md"), md.as_bytes()).unwrap();
    let v = cli(&["validate", back.to_str().unwrap()]);
    assert!(v.status.success() && out(&v).contains("3 preguntas · 0 avisos · 0 errores"), "the output is importable: {}", out(&v));

    let one = cli(&["test", "--exam", "ex-2099", "--count", "2", "--start", "--db", db]);
    assert!(one.status.success(), "{}", out(&one));
    assert!(out(&one).contains("Guardado como test sin terminar"));
    let store = opotester_store::Store::open(Path::new(db)).unwrap();
    let open_tests: i64 = store.call_blocking(|c| Ok(c.query_row("SELECT count(*) FROM test_session WHERE finished_at IS NULL", [], |r| r.get(0))?)).unwrap();
    assert_eq!(open_tests, 1);

    let bad = cli(&["test", "--exam", "nope", "--db", db]);
    assert!(!bad.status.success() && out(&bad).contains("no existe el examen «nope»"), "{}", out(&bad));
    std::fs::remove_dir_all(d).unwrap();
}
