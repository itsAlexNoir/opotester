//! `opotester-cli`: check and load question files without opening the app.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use opotester_core::{Mode, Subset, TestConfig, Timer, TopicSuggester, plan};
use opotester_import::{Format, ParsedExam, Preview, Severity, resolve_files, scan};
use opotester_store::{Store, backup, bank, default_db_path, exams, export, queries, questions, review, sessions};

#[derive(Parser)]
#[command(name = "opotester-cli", version, about = "Valida e importa preguntas y temarios para OpoTester")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Comprueba un archivo o una carpeta de `*_preguntas.md` sin escribir nada.
    Validate {
        path: PathBuf,
        /// Temario al que se refieren los números de tema de los nombres de archivo.
        #[arg(long, default_value = "tec-d3")]
        syllabus: String,
    },
    /// Importa preguntas a la base de datos (idempotente: repetirlo no duplica nada).
    Import {
        path: PathBuf,
        #[arg(long, default_value = "tec-d3")]
        syllabus: String,
        /// Base de datos (por defecto la de la aplicación, o `OPOTESTER_DB`).
        #[arg(long)]
        db: Option<PathBuf>,
        /// Si hay errores, importa igualmente las preguntas válidas (por defecto no se escribe nada).
        #[arg(long)]
        skip_invalid: bool,
    },
    /// Importa un temario desde un .docx («Bloque N. … (a–b)» y temas).
    ImportSyllabus {
        docx: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Comprueba un examen oficial en PDF (cuestionario + plantilla) sin escribir nada.
    ValidateExam(ExamArgs),
    /// Importa un examen oficial en PDF: preguntas, plantilla, anuladas y reservas.
    ImportExam {
        #[command(flatten)]
        files: ExamArgs,
        /// Perfil del examen (reglas de puntuación): `tecnologos-opi-d3`, `tecnologos-opi-d3-2023`…
        #[arg(long)]
        profile: String,
        /// Identificador del examen (por defecto «<perfil>-<año>»).
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        year: i32,
        /// No proponer temas automáticamente.
        #[arg(long)]
        no_tags: bool,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Prepara un test: lo escribe en Markdown (preguntas y plantilla al final) y, con `--start`,
    /// lo deja guardado para hacerlo en la aplicación.
    Test {
        /// Perfil que da el temario y la puntuación.
        #[arg(long, default_value = "tecnologos-opi-d3")]
        profile: String,
        /// Solo preguntas de exámenes oficiales (de todos, o de los indicados con `--exam`).
        #[arg(long)]
        official: bool,
        /// Solo preguntas de este examen oficial (se puede repetir; implica `--official`).
        #[arg(long = "exam", value_name = "ID")]
        exams: Vec<String>,
        /// Número de preguntas.
        #[arg(long, default_value_t = 30)]
        count: u32,
        /// Solo estos temas del temario del perfil (se puede repetir).
        #[arg(long = "topic", value_name = "N")]
        topics: Vec<u32>,
        /// Qué preguntas: `any`, `unseen`, `failed`, `flagged` o `due`.
        #[arg(long, default_value = "any")]
        subset: SubsetArg,
        /// Mezclar las alternativas.
        #[arg(long)]
        shuffle_options: bool,
        /// Semilla para repetir exactamente el mismo test.
        #[arg(long)]
        seed: Option<u64>,
        /// Guardarlo como test sin terminar para hacerlo en la aplicación (modo examen).
        #[arg(long)]
        start: bool,
        /// Archivo de salida; sin él se escribe por la salida estándar.
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Lista los exámenes oficiales importados.
    Exams {
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Exporta el banco (`bank-json`, `bank-csv`) o los resultados (`results-csv`).
    Export {
        what: ExportKind,
        /// Archivo de salida; sin él se escribe por la salida estándar.
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Guarda una copia completa de la base de datos (banco, exámenes, tests, repaso).
    Backup {
        file: PathBuf,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Restaura una copia completa; guarda antes lo que hubiera en `backups/`.
    Restore {
        file: PathBuf,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Importa un banco exportado con `export bank-json`.
    ImportJson {
        file: PathBuf,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Muestra cuántas preguntas hay por tema de un temario.
    Stats {
        #[arg(long, default_value = "tec-d3")]
        syllabus: String,
        #[arg(long)]
        db: Option<PathBuf>,
    },
}

#[derive(clap::Args, Clone)]
struct ExamArgs {
    /// El PDF del cuestionario, o una carpeta donde buscar cuestionario y plantilla.
    path: PathBuf,
    /// PDF con la plantilla definitiva (se busca en la carpeta si no se indica).
    #[arg(long)]
    key: Option<PathBuf>,
    /// PDF con la plantilla provisional; la definitiva la corrige.
    #[arg(long)]
    provisional: Option<PathBuf>,
}

#[derive(clap::ValueEnum, Clone, Copy)]
enum SubsetArg {
    Any,
    Unseen,
    Failed,
    Flagged,
    Due,
}

impl From<SubsetArg> for Subset {
    fn from(s: SubsetArg) -> Self {
        match s {
            SubsetArg::Any => Subset::Any,
            SubsetArg::Unseen => Subset::Unseen,
            SubsetArg::Failed => Subset::Failed,
            SubsetArg::Flagged => Subset::Flagged,
            SubsetArg::Due => Subset::Due,
        }
    }
}

#[derive(clap::ValueEnum, Clone, Copy)]
enum ExportKind {
    BankJson,
    BankCsv,
    ResultsCsv,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn open(db: Option<PathBuf>) -> Result<Store, String> {
    let path = db.unwrap_or_else(default_db_path);
    Store::open(&path).map_err(|e| format!("{e} ({})", path.display()))
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Command::Validate { path, syllabus } => {
            let preview = scan(&path, &syllabus).map_err(|e| format!("{}: {e}", path.display()))?;
            report(&preview);
            Ok(if preview.error_count() == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
        }
        Command::Import { path, syllabus, db, skip_invalid } => {
            let preview = scan(&path, &syllabus).map_err(|e| format!("{}: {e}", path.display()))?;
            report(&preview);
            if preview.error_count() > 0 && !skip_invalid {
                eprintln!("\nNo se ha escrito nada: hay {} errores. Corrígelos o usa --skip-invalid.", preview.error_count());
                return Ok(ExitCode::FAILURE);
            }
            let store = open(db)?;
            let drafts: Vec<_> = preview.drafts().cloned().collect();
            let stats = store.call_blocking(move |c| questions::upsert_questions(c, &drafts)).map_err(|e| e.to_string())?;
            println!("\nImportadas: {} nuevas, {} actualizadas, {} sin cambios.", stats.inserted, stats.updated, stats.unchanged);
            Ok(if preview.error_count() == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
        }
        Command::ImportSyllabus { docx, id, name, source, db } => {
            let syllabus = opotester_import::syllabus_docx::import_syllabus(&docx, &id, &name, source.as_deref()).map_err(|e| e.to_string())?;
            let store = open(db)?;
            let (blocks, topics) = (syllabus.blocks.len(), syllabus.topic_count());
            store.call_blocking(move |c| queries::upsert_syllabus(c, &syllabus)).map_err(|e| e.to_string())?;
            println!("Temario «{id}» importado: {blocks} bloques, {topics} temas.");
            Ok(ExitCode::SUCCESS)
        }
        Command::ValidateExam(args) => {
            let exam = read_exam(&args, "official:?")?;
            report_exam(&exam);
            Ok(if exam.errors() == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
        }
        Command::ImportExam { files, profile, id, name, year, no_tags, db } => {
            let exam = read_exam(&files, &format!("official:{year}"))?;
            report_exam(&exam);
            if exam.errors() > 0 {
                eprintln!("\nNo se ha escrito nada: hay {} errores.", exam.errors());
                return Ok(ExitCode::FAILURE);
            }
            let store = open(db)?;
            let wanted = profile.clone();
            let (profile, syllabus, tagged) = store
                .call_blocking(move |c| {
                    let p = queries::list_profiles(c)?.into_iter().find(|p| p.id == wanted);
                    let Some(p) = p else { return Ok(None) };
                    let s = queries::get_syllabus(c, &p.syllabus)?;
                    let tagged = bank::tagged_texts(c, &p.syllabus)?;
                    Ok(Some((p, s, tagged)))
                })
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("no existe el perfil «{profile}»"))?;
            let syllabus = syllabus.ok_or("el perfil no tiene temario cargado")?;
            let topics = if no_tags { Default::default() } else { exam.suggest_topics(&TopicSuggester::new(&syllabus, &tagged), 0.05) };
            let input = exam.to_input(
                &id.unwrap_or_else(|| if profile.id.ends_with(&year.to_string()) { profile.id.clone() } else { format!("{}-{year}", profile.id) }),
                &name.unwrap_or_else(|| format!("Examen oficial {year}")),
                Some(year),
                &profile,
                &syllabus.id,
                &topics,
            );
            let id = input.id.clone();
            let stats = store.call_blocking(move |c| exams::import_exam(c, &input)).map_err(|e| e.to_string())?;
            println!("\nExamen «{id}» importado: {} nuevas, {} actualizadas, {} sin cambios.", stats.inserted, stats.updated, stats.unchanged);
            if !no_tags {
                let valid = exam.questions.iter().filter(|q| !q.annulled).count();
                println!("Temas propuestos para {} de {valid} preguntas (revísalos en la aplicación).", topics.len());
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Test { profile, official, exams: wanted, count, topics, subset, shuffle_options, seed, start, out, db } => {
            let store = open(db)?;
            let known = store.call_blocking(|c| exams::list_exams(c)).map_err(|e| e.to_string())?;
            if let Some(bad) = wanted.iter().find(|w| !known.iter().any(|e| &e.id == *w)) {
                return Err(format!("no existe el examen «{bad}» (mira `opotester-cli exams`)"));
            }
            let only_official = official || !wanted.is_empty();
            if only_official && known.is_empty() {
                return Err("no hay exámenes oficiales importados (usa `opotester-cli import-exam`)".into());
            }
            let label = if wanted.is_empty() { "Preguntas de exámenes oficiales".to_string() } else { format!("Preguntas de {}", wanted.join(", ")) };
            let mut cfg = if only_official { TestConfig::from_official_exams(&label, count, wanted) } else { TestConfig::practice("Test desde la línea de órdenes", count) };
            cfg.weighting = opotester_core::Weighting::Uniform;
            cfg.review_first = false;
            cfg.topics = topics;
            cfg.subset = subset.into();
            cfg.shuffle_options = shuffle_options;
            if start {
                cfg.mode = Mode::Exam;
                cfg.timer = Timer::Stopwatch;
                cfg.auto_submit = false;
            }
            let seed = seed.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64));
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            let wanted_profile = profile.clone();
            let made = store
                .call_blocking(move |c| {
                    let Some(p) = queries::list_profiles(c)?.into_iter().find(|p| p.id == wanted_profile) else { return Ok(None) };
                    let candidates = review::candidates(c, &p.syllabus, now)?;
                    let planned = plan(&p, &cfg, &candidates, seed);
                    let mut shown = Vec::with_capacity(planned.items.len());
                    for item in &planned.items {
                        if let Some(q) = questions::get_question(c, item.question_id)? {
                            shown.push((q, item.option_order.clone()));
                        }
                    }
                    let session = if start && !planned.items.is_empty() { Some(sessions::create_session(c, &planned.scoring, &cfg, &planned.items, now)?) } else { None };
                    Ok(Some((cfg, planned.shortfalls, shown, session)))
                })
                .map_err(|e| e.to_string())?;
            let (cfg, shortfalls, shown, session) = made.ok_or_else(|| format!("no existe el perfil «{profile}»"))?;
            if shown.is_empty() {
                return Err("ninguna pregunta cumple esos criterios".into());
            }
            if let Some(s) = shortfalls.first() {
                eprintln!("Solo hay {} preguntas de las {} pedidas; se usan todas.", s.got, s.wanted);
            }
            let text = test_markdown(&cfg.label, &shown);
            match out {
                Some(path) => {
                    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
                    eprintln!("Escrito {} ({} preguntas)", path.display(), shown.len());
                }
                None => print!("{text}"),
            }
            if let Some(id) = session {
                eprintln!("Guardado como test sin terminar (n.º {id}): ábrelo en la aplicación para hacerlo.");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Exams { db } => {
            let list = open(db)?.call_blocking(|c| exams::list_exams(c)).map_err(|e| e.to_string())?;
            if list.is_empty() {
                println!("No hay exámenes importados.");
            }
            for e in list {
                println!("{:<28} {:<40} {} + {} reserva, {} anuladas, {}", e.id, e.name, e.main, e.reserve, e.annulled, e.time_limit_min.map_or("sin límite".to_string(), |m| format!("{m} min")));
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Export { what, out, db } => {
            let store = open(db)?;
            let text = store
                .call_blocking(move |c| match what {
                    ExportKind::BankJson => export::bank_json(c),
                    ExportKind::BankCsv => export::bank_csv(c),
                    ExportKind::ResultsCsv => export::results_csv(c),
                })
                .map_err(|e| e.to_string())?;
            match out {
                Some(path) => {
                    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
                    eprintln!("Escrito {}", path.display());
                }
                None => print!("{text}"),
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Backup { file, db } => {
            let dest = file.clone();
            open(db)?.call_blocking(move |c| backup::backup_to(c, &dest)).map_err(|e| e.to_string())?;
            println!("Copia guardada en {}", file.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Restore { file, db } => {
            let info = backup::inspect(&file).map_err(|e| e.to_string())?;
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let src = file.clone();
            let saved = open(db)?.call_blocking(move |c| backup::restore_from(c, &src, &stamp.to_string())).map_err(|e| e.to_string())?;
            println!("Restauradas {} preguntas, {} tests y {} exámenes.", info.questions, info.tests, info.exams);
            if let Some(p) = saved {
                println!("Lo anterior se guardó en {}", p.display());
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::ImportJson { file, db } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let stats = open(db)?.call_blocking(move |c| export::import_bank_json(c, &text)).map_err(|e| e.to_string())?;
            println!("Importadas: {} nuevas, {} actualizadas, {} sin cambios.", stats.inserted, stats.updated, stats.unchanged);
            Ok(ExitCode::SUCCESS)
        }
        Command::Stats { syllabus, db } => {
            let store = open(db)?;
            let id = syllabus.clone();
            let (syl, counts, total) = store
                .call_blocking(move |c| Ok((queries::get_syllabus(c, &id)?, questions::topic_question_counts(c, &id)?, questions::question_count(c)?)))
                .map_err(|e| e.to_string())?;
            let syl = syl.ok_or_else(|| format!("no existe el temario «{syllabus}»"))?;
            let mut empty = 0;
            for b in &syl.blocks {
                let in_block: u32 = b.topics.iter().map(|t| counts.get(&t.number).copied().unwrap_or(0)).sum();
                println!("\nBloque {} · {} ({in_block})", b.number, b.title);
                for t in &b.topics {
                    let n = counts.get(&t.number).copied().unwrap_or(0);
                    empty += usize::from(n == 0);
                    println!("  {:>3}  {:>4}  {}", t.number, if n == 0 { "—".to_string() } else { n.to_string() }, t.title);
                }
            }
            println!("\n{total} preguntas en el banco · {empty} de {} temas sin preguntas.", syl.topic_count());
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn report(preview: &Preview) {
    for f in &preview.files {
        let layout = match f.format {
            Format::KeyedParagraphs => "A",
            Format::Marked => "B",
            Format::Unknown => "?",
        };
        let topic = f.topic.map_or("  —".to_string(), |t| format!("{t:>3}"));
        println!("{:<62} tema {topic}  formato {layout}  {:>3} preguntas  {} avisos  {} errores", f.file, f.drafts.len(), f.warnings(), f.errors());
    }
    for e in &preview.unreadable {
        println!("{e}");
    }
    let problems: Vec<_> = preview.files.iter().flat_map(|f| &f.problems).collect();
    if !problems.is_empty() {
        println!();
        for p in &problems {
            println!("{}{p}", if p.severity == Severity::Error { "✗ " } else { "! " });
        }
    }
    println!(
        "\n{} archivos · {} preguntas · {} avisos · {} errores",
        preview.files.len() + preview.unreadable.len(),
        preview.question_count(),
        preview.warning_count(),
        preview.error_count()
    );
}

/// The test as Markdown in the layout the importer reads: numbered questions, lettered options
/// in the order they were drawn, and the key in one `*Respuestas*` line at the end.
fn test_markdown(label: &str, shown: &[(questions::StoredQuestion, Vec<u8>)]) -> String {
    const LETTERS: &[u8] = b"abcdefghij";
    let mut s = format!("# {label}\n\n");
    let mut key = Vec::with_capacity(shown.len());
    for (n, (q, order)) in shown.iter().enumerate() {
        let n = n + 1;
        s.push_str(&format!("**{n}.** {}\n\n", q.stem));
        for (shown_at, &original) in order.iter().enumerate() {
            let letter = LETTERS.get(shown_at).map_or('?', |&b| b as char);
            s.push_str(&format!("{letter}) {}\n", q.options.get(original as usize).map_or("", String::as_str)));
            if original as usize == q.correct {
                key.push(format!("{n}-{letter}"));
            }
        }
        s.push('\n');
    }
    s.push_str(&format!("*Respuestas 1-{}: {}.*\n", shown.len(), key.join(" · ")));
    s
}

fn read_exam(args: &ExamArgs, source: &str) -> Result<ParsedExam, String> {
    let files = resolve_files(&args.path, args.key.as_deref(), args.provisional.as_deref())?;
    println!("Cuestionario: {}\nPlantilla:    {}", files.test.display(), files.key.display());
    if let Some(p) = &files.provisional {
        println!("Provisional:  {} (la definitiva la corrige)", p.display());
    }
    opotester_import::read_exam(&files, source)
}

fn report_exam(exam: &ParsedExam) {
    println!(
        "\n{} preguntas + {} de reserva · {} anuladas{}",
        exam.main_count(),
        exam.reserve_count(),
        exam.annulled_count(),
        if exam.replacements.is_empty() { String::new() } else { format!(" · sustituciones {}", exam.replacements.iter().map(|(a, r)| format!("{a}→{r}")).collect::<Vec<_>>().join(", ")) }
    );
    for p in &exam.problems {
        println!("{}{p}", if p.severity == Severity::Error { "✗ " } else { "! " });
    }
    println!("{} avisos · {} errores", exam.problems.len() - exam.errors(), exam.errors());
}
