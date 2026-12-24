//! Importers for OpoTester. Everything here turns text into validated drafts plus a list of
//! problems with file, line and question number, so a bad file is reported, never half-imported.

pub mod exam_pdf;
pub mod markdown;
pub mod pdf_text;
pub mod problem;
pub mod scan;
pub mod source;
pub mod syllabus_docx;

pub use exam_pdf::{ExamFiles, ExamQuestion, KeyEntry, ParsedExam, build_exam, extract_text, guess_files, read_exam, resolve_files, ResolvedFiles, merge_keys, parse_key, parse_test};
pub use markdown::{Format, ParsedFile, parse_markdown};
pub use problem::{Problem, Severity};
pub use scan::{Preview, scan};
pub use source::{ReadError, read_bytes, read_text};
