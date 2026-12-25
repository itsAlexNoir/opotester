<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/wordmark-dark.svg">
    <img src="assets/logo/wordmark-light.svg" alt="OpoTester" width="460">
  </picture>
</p>

<p align="center">
  A fast, offline desktop app for practising multiple-choice <em>oposiciones</em>.<br>
  Realistic mock exams with the official scoring, spaced review of your mistakes, and your own question bank.
</p>

<p align="center">
  <a href="docs/guia-de-uso.md"><strong>Guía de uso (español)</strong></a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="#project-layout">Layout</a>
</p>

<p align="center"><img src="docs/img/test.png" alt="Taking a mock exam" width="860"></p>

## What it does

- **Mock exams that score like the real thing.** Question count, reserve questions, time limit, penalty for wrong
  answers (−1/3, −1/4…), pass mark and per-section minimums all come from a JSON *exam profile*, so the app is not
  tied to one exam. Profiles for **Tecnólogos OPI D3** (2025 call, and the 2023 rules) and **TSE OPI D3** are included.
- **Official past exams.** Import the booklet and the tribunal's answer key from PDF (annulled questions and
  reserve replacements included) and replay the real exam in its original order. The 2023 profile reproduces the
  scores the tribunal published.
- **Your own question bank.** Load Markdown files (two layouts), with Markdown and LaTeX formulas rendered as
  MathML. Search, edit, retag, retire and export it as JSON or CSV.
- **Review that comes back when it is due.** Leitner boxes (1, 3, 7, 14, 30 days) for what you fail; practice
  mode corrects each answer on the spot with its explanation.
- **Progress.** Net-percentage trend over your mocks against the pass line and a 65 % target, weak-block
  alerts, a block × week heat map and coverage per syllabus topic.
- **Scroll-through test screen.** Question navigator, flags, crossing out options, countdown or stopwatch, pause,
  autosave and resume, keyboard shortcuts.
- **Local and private.** One SQLite file, no network, no account. Whole-database backup and restore.

|  |  |
| :-: | :-: |
| ![Result of an official exam](docs/img/resultado.png) | ![Progress dashboard](docs/img/progreso.png) |
| ![New test](docs/img/nuevo.png) | |

## Quick start

**Use the packaged app (macOS, Apple silicon)**

1. Open `Opotester_0.1.0_aarch64.dmg` and drag the app to *Applications*.
2. First launch: right-click → *Open* (the app is not signed with an Apple developer account).
3. **Importar** → pick the folder with your `NN_tema_preguntas.md` files → **Analizar** → **Importar**.
4. **Nuevo test** → *Simulacro oficial* → **Empezar test**.

The step-by-step manual, including the question file formats and how to import official exams, is in
[`docs/guia-de-uso.md`](docs/guia-de-uso.md) (Spanish, like the app). The same file is built into the app
(**Ayuda**, in the sidebar or the phone's *Más* sheet); passages for one platform are fenced with
`<!-- app:desktop -->` / `app:mobile` / `app:omit` / `app:inapp` … `<!-- /app -->` comments (see `crates/app/src/ui/guide.rs`).

Your data lives in `~/Library/Application Support/OpoTester/opotester.db` on macOS and
`%LOCALAPPDATA%\OpoTester\opotester.db` on Windows (set `OPOTESTER_DB=/path/to.db` to use another file). On Android
it is private to the app: move it between devices with **Banco → Guardar / Restaurar copia completa**.

**Platforms:** macOS (Apple silicon), Windows 11 (NSIS installer, built by CI) and Android phones (sideloaded APK,
Android 9+). All three share the same code; the phone layout (bottom tab bar, question-map sheet) switches on
below 640 px wide.

## Build from source

Requires a recent stable Rust toolchain. PDF exam import uses the PDFium library: run `tools/fetch_pdfium.sh` once (it downloads it into `third_party/`).

```sh
cargo run -p opotester-app --release      # run the app
cargo test --workspace                    # ~190 tests
cargo clippy --workspace --all-targets
```

**Package a macOS `.app` and `.dmg`**

```sh
cargo install dioxus-cli                  # puts `dx` in ~/.cargo/bin (another `dx` may be first on PATH)
cd crates/app
~/.cargo/bin/dx bundle --desktop --release --package-types macos --package-types dmg
```

The bundles are written to `target/dx/opotester/bundle/macos/macos/`.

**Windows 11 installer** (CI builds it, see `.github/workflows/ci.yml`; locally on a Windows machine):

```sh
tools/fetch_pdfium.sh && tools/fetch_pdfium.sh --stage win-x64
cd crates/app && dx bundle --release --platform desktop --package-types nsis
```

**Android APK** (needs the Android SDK + NDK, JDK 17+, `rustup target add aarch64-linux-android`):

```sh
tools/fetch_pdfium.sh                      # includes the Android libraries
cd crates/app
dx bundle --release --platform android --target aarch64-linux-android --no-default-features --features mobile
cd ../.. && tools/android_icons.sh release # OpoTester launcher icon, rebuilds the APK
OPOTESTER_KEYSTORE=~/keys/opotester.jks tools/sign_android.sh   # sideloadable, signed APK
```

`adb logcat -s OpoTester` shows the app's diagnostics. The signing key never goes in the repository.

## Command line

`opotester-cli` works on the same database as the app:

| Command | What it does |
| :-- | :-- |
| `validate <path>` | Check question files without writing anything |
| `import <path>` | Import question files |
| `import-syllabus <docx>` | Load a syllabus from a Word document |
| `validate-exam <dir>` / `import-exam <dir> --profile … --year …` | Check / import an official exam from PDF |
| `exams` | List imported official exams |
| `test [--official] [--exam ID]… [--topic N]… [--count N] [--start]` | Draw a test (optionally only from official exams) as Markdown with its key; `--start` also saves it to take in the app |
| `stats` | Questions per topic |
| `export bank-json\|bank-csv\|results-csv` / `import-json <file>` | Export and re-import the bank |
| `backup <file>` / `restore <file>` | Whole-database copy |

Add `--db FILE` to use another database.

## Project layout

```
crates/
  core/     exam profiles, scoring, question model, test planning, spaced review, progress,
            topic suggester (pure Rust, no I/O)
  import/   Markdown question files, official exam PDFs, syllabus .docx
  store/    SQLite (rusqlite): migrations, sessions, exams, bank, export, backup
  cli/      opotester-cli
  app/      Dioxus desktop UI
profiles/   exam profiles and syllabi as JSON
assets/logo logo mark and wordmark
docs/       user guide and screenshots
```

Design notes:

- **Exam-agnostic.** A profile describes the exam; the code only knows "sections, penalty, pass mark".
- **A question is its content.** Identity is a hash of the stem and options, so re-importing never duplicates, and
  fixing an answer key updates the question and keeps its history.
- **One database thread.** All SQLite access goes through a single thread; the UI awaits it.
- **Tested by mounting the real screens.** The app tests render every page against an in-memory database;
  `OPOTESTER_DUMP_DIR=dir cargo test -p opotester-app` writes each page's HTML there for screenshots.

## Status

All the planned phases are built (core, importers, test screen, review loop, official exams, progress and bank,
packaging). Android was checked on an emulator (import of Markdown and official-exam PDFs, backup save/restore,
tests, resuming after the app is killed, a countdown that expired while the app was closed, back button, release
build with R8). The Windows build and installer are produced and smoke-tested by CI only; they have not been run on
a real Windows 11 machine yet. Nothing is code-signed (macOS, Windows, Android sideload key is yours).

## Licence

MIT (see `Cargo.toml`). The exam profiles encode public rules; official exam PDFs and your question files are
yours and are never shipped with the app.
