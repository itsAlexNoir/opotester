//! Reads a file or a folder of question files and gathers everything found into one preview.

use std::path::{Path, PathBuf};

use opotester_core::QuestionDraft;

use crate::markdown::{ParsedFile, parse_markdown};
use crate::source::{ReadError, read_text};

/// What an import would do, before anything is written.
#[derive(Debug, Default)]
pub struct Preview {
    pub files: Vec<ParsedFile>,
    /// Files that could not be read at all (cloud placeholders, bad encoding…).
    pub unreadable: Vec<ReadError>,
}

impl Preview {
    pub fn drafts(&self) -> impl Iterator<Item = &QuestionDraft> {
        self.files.iter().flat_map(|f| f.drafts.iter())
    }

    pub fn question_count(&self) -> usize {
        self.files.iter().map(|f| f.drafts.len()).sum()
    }

    pub fn error_count(&self) -> usize {
        self.files.iter().map(ParsedFile::errors).sum::<usize>() + self.unreadable.len()
    }

    pub fn warning_count(&self) -> usize {
        self.files.iter().map(ParsedFile::warnings).sum()
    }
}

/// Files of a folder that look like question files (`*_preguntas.md`), sorted by name.
pub fn question_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with("_preguntas.md")))
        .collect();
    files.sort();
    Ok(files)
}

/// Parses a single file, or every `*_preguntas.md` in a folder. `syllabus` is the syllabus the
/// topic numbers in the file names refer to.
pub fn scan(path: &Path, syllabus: &str) -> std::io::Result<Preview> {
    let paths = if path.is_dir() { question_files(path)? } else { vec![path.to_path_buf()] };
    let mut preview = Preview::default();
    for p in paths {
        match read_text(&p) {
            Ok(text) => {
                let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
                preview.files.push(parse_markdown(&name, &text, syllabus));
            }
            Err(e) => preview.unreadable.push(e),
        }
    }
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_a_folder_in_name_order_and_ignores_other_files() {
        let dir = std::env::temp_dir().join(format!("opotester-scan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let q = "**1.** A\n\na) x\nb) y\n\n*Respuestas 1-1: 1-a.*\n";
        std::fs::write(dir.join("02_b_preguntas.md"), q).unwrap();
        std::fs::write(dir.join("01_a_preguntas.md"), q).unwrap();
        std::fs::write(dir.join("01_a_esquema.md"), "no").unwrap();
        std::fs::write(dir.join("notas.txt"), "no").unwrap();
        let p = scan(&dir, "tec-d3").unwrap();
        let names: Vec<_> = p.files.iter().map(|f| f.file.as_str()).collect();
        assert_eq!(names, ["01_a_preguntas.md", "02_b_preguntas.md"]);
        assert_eq!((p.question_count(), p.error_count()), (2, 0));
        // A single file works whatever its name.
        std::fs::write(dir.join("otro.md"), q).unwrap();
        assert_eq!(scan(&dir.join("otro.md"), "tec-d3").unwrap().question_count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
