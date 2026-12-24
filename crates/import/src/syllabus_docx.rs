//! Reads a syllabus (temario) from a `.docx`: "Bloque N. Título (a–b)" headings followed by
//! topics, each as a number paragraph and a title paragraph.

use std::io::Read;
use std::path::Path;

use opotester_core::{Block, Scope, Syllabus, Topic};
use quick_xml::Reader;
use quick_xml::events::Event;
use regex::Regex;

#[derive(Debug, thiserror::Error)]
pub enum SyllabusImportError {
    #[error("{0}")]
    Read(#[from] crate::ReadError),
    #[error("{0} no es un documento .docx válido: {1}")]
    NotDocx(String, String),
    #[error("no se encontró ningún bloque «Bloque N. … (a–b)» en el documento")]
    NoBlocks,
    #[error("el bloque {block} declara los temas {from}–{to} pero contiene {found:?}")]
    RangeMismatch { block: u32, from: u32, to: u32, found: Vec<u32> },
    #[error("el temario importado no es válido: {0}")]
    Invalid(#[from] opotester_core::SyllabusError),
}

/// Paragraph texts of a `.docx` file, in order, empty ones removed.
pub fn docx_paragraphs(path: &Path) -> Result<Vec<String>, SyllabusImportError> {
    let name = path.display().to_string();
    // Same check as for text files, so a cloud placeholder gets the clear message.
    let bytes = crate::source::read_bytes(path)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| SyllabusImportError::NotDocx(name.clone(), e.to_string()))?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|e| SyllabusImportError::NotDocx(name.clone(), e.to_string()))?
        .read_to_string(&mut xml)
        .map_err(|e| SyllabusImportError::NotDocx(name.clone(), e.to_string()))?;
    paragraphs_from_xml(&xml).map_err(|e| SyllabusImportError::NotDocx(name, e))
}

fn paragraphs_from_xml(xml: &str) -> Result<Vec<String>, String> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_text = false;
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) if e.local_name().as_ref() == b"t" => in_text = true,
            Event::End(e) if e.local_name().as_ref() == b"t" => in_text = false,
            Event::Empty(e) if matches!(e.local_name().as_ref(), b"br" | b"tab") => current.push(' '),
            Event::Text(t) if in_text => current.push_str(&t.decode().map_err(|e| e.to_string())?),
            Event::GeneralRef(r) if in_text => {
                // Entities such as &amp; arrive as separate events.
                if let Ok(Some(c)) = r.resolve_char_ref() {
                    current.push(c);
                } else {
                    match r.as_ref() {
                        b"amp" => current.push('&'),
                        b"lt" => current.push('<'),
                        b"gt" => current.push('>'),
                        b"quot" => current.push('"'),
                        b"apos" => current.push('\''),
                        _ => {}
                    }
                }
            }
            Event::End(e) if e.local_name().as_ref() == b"p" => {
                let text = current.split_whitespace().collect::<Vec<_>>().join(" ");
                if !text.is_empty() {
                    out.push(text);
                }
                current.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// Builds a syllabus from paragraph texts.
pub fn syllabus_from_paragraphs(lines: &[String], id: &str, name: &str, source: Option<&str>) -> Result<Syllabus, SyllabusImportError> {
    let block_re = Regex::new(r"^Bloque\s+(.+?)\s*\((\d+)\s*[–-]\s*(\d+)\)\s*$").expect("valid regex");
    let number_prefix = Regex::new(r"^\d+\.\s*").expect("valid regex");
    let mut blocks: Vec<(Block, u32, u32)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].as_str();
        if let Some(c) = block_re.captures(line) {
            let raw = number_prefix.replace(&c[1], "").to_string();
            let lower = raw.to_lowercase();
            let (scope, title) = if lower.starts_with("general") || lower.starts_with("específico") || lower.starts_with("especifico") {
                let scope = if lower.starts_with("general") { Scope::General } else { Scope::Specific };
                // "general del área 6 · Título" / "específico D3 — Título".
                let title = raw.split_once(" · ").or_else(|| raw.split_once(" — ")).map_or(raw.as_str(), |(_, t)| t);
                (Some(scope), title.trim().to_string())
            } else {
                (None, raw.trim().to_string())
            };
            let block = Block { number: blocks.len() as u32 + 1, title, scope, topics: vec![] };
            blocks.push((block, c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0)));
        } else if let (Some((b, _, _)), true) = (blocks.last_mut(), line.chars().all(|c| c.is_ascii_digit())) {
            if let (Some(title), Ok(number)) = (lines.get(i + 1), line.parse::<u32>()) {
                b.topics.push(Topic { number, title: title.clone() });
                i += 1;
            }
        }
        i += 1;
    }
    if blocks.is_empty() {
        return Err(SyllabusImportError::NoBlocks);
    }
    for (b, from, to) in &blocks {
        let found: Vec<u32> = b.topics.iter().map(|t| t.number).collect();
        if found != (*from..=*to).collect::<Vec<_>>() {
            return Err(SyllabusImportError::RangeMismatch { block: b.number, from: *from, to: *to, found });
        }
    }
    let syllabus = Syllabus { id: id.to_string(), name: name.to_string(), source: source.map(str::to_string), blocks: blocks.into_iter().map(|b| b.0).collect() };
    syllabus.validate()?;
    Ok(syllabus)
}

pub fn import_syllabus(path: &Path, id: &str, name: &str, source: Option<&str>) -> Result<Syllabus, SyllabusImportError> {
    syllabus_from_paragraphs(&docx_paragraphs(path)?, id, name, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn builds_blocks_and_topics_with_both_heading_styles() {
        let s = syllabus_from_paragraphs(
            &lines(&[
                "TEMARIO", "Bloque general del área 6 · Panorama (1–2)", "1", "Primero.", "2", "Segundo.",
                "Bloque específico D3 — Estadística (3–3)", "3", "Tercero.",
            ]),
            "x", "X", Some("BOE-1"),
        )
        .unwrap();
        assert_eq!(s.blocks.len(), 2);
        assert_eq!((s.blocks[0].title.as_str(), s.blocks[0].scope), ("Panorama", Some(Scope::General)));
        assert_eq!((s.blocks[1].title.as_str(), s.blocks[1].scope), ("Estadística", Some(Scope::Specific)));
        assert_eq!(s.topic(3).unwrap().title, "Tercero.");
        let t = syllabus_from_paragraphs(&lines(&["Bloque 1. Fundamentos (1–1)", "1", "Uno."]), "t", "T", None).unwrap();
        assert_eq!((t.blocks[0].title.as_str(), t.blocks[0].scope), ("Fundamentos", None));
    }

    #[test]
    fn rejects_documents_whose_ranges_do_not_match() {
        let err = syllabus_from_paragraphs(&lines(&["Bloque 1. A (1–3)", "1", "Uno.", "2", "Dos."]), "x", "X", None).unwrap_err();
        assert!(matches!(err, SyllabusImportError::RangeMismatch { block: 1, from: 1, to: 3, .. }));
        assert!(matches!(syllabus_from_paragraphs(&lines(&["nada"]), "x", "X", None), Err(SyllabusImportError::NoBlocks)));
    }

    /// Builds a tiny .docx so the XML path is tested without any external file.
    fn docx_with(paragraphs: &[&str]) -> Vec<u8> {
        let body: String = paragraphs
            .iter()
            .map(|p| format!("<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", p.replace('&', "&amp;")))
            .collect();
        let xml = format!("<?xml version=\"1.0\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}</w:body></w:document>");
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn reads_paragraphs_from_a_docx_file() {
        let dir = std::env::temp_dir().join(format!("opotester-docx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.docx");
        std::fs::write(&path, docx_with(&["Bloque 1. Datos & más (1–1)", "1", "Panorama de I+D+i."])).unwrap();
        let s = import_syllabus(&path, "t", "T", None).unwrap();
        assert_eq!(s.blocks[0].title, "Datos & más");
        assert_eq!(s.topic(1).unwrap().title, "Panorama de I+D+i.");
        std::fs::write(dir.join("bad.docx"), b"not a zip").unwrap();
        assert!(matches!(import_syllabus(&dir.join("bad.docx"), "t", "T", None), Err(SyllabusImportError::NotDocx(..))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The Rust importer must reproduce the JSON the Python tool generated from the real files.
    #[test]
    fn real_temarios_match_the_shipped_syllabi() {
        let guias = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials/guias");
        let profiles = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/syllabi");
        for (docx, json, id) in [("Temario_D3_Tecnologos.docx", "tec-d3.json", "tec-d3"), ("Temario_D3_TSE.docx", "tse-d3.json", "tse-d3")] {
            let path = guias.join(docx);
            if !path.exists() {
                eprintln!("omitido: no existe {}", path.display());
                continue;
            }
            let expected: Syllabus = serde_json::from_str(&std::fs::read_to_string(profiles.join(json)).unwrap()).unwrap();
            let got = import_syllabus(&path, id, &expected.name, expected.source.as_deref()).unwrap();
            assert_eq!(got, expected, "{docx}");
        }
    }
}
