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
