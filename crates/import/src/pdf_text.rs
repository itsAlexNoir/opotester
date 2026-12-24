//! PDF text with its layout kept, using an embedded PDFium instead of an external `pdftotext`.
//!
//! The exam parsers need the *layout* of the page: question numbers at the start of a line, the
//! option grid, and the answer key as columns. PDFium gives characters with their boxes, so
//! [`layout_text`] rebuilds the lines: it groups glyphs by baseline, sorts them left to right and
//! turns horizontal gaps into runs of spaces, the way `pdftotext -layout` does.

use std::path::{Path, PathBuf};

/// One visible character with its box in page units (y grows upwards).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub top: f32,
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    values[values.len() / 2]
}

fn expand(ch: char, out: &mut String) {
    match ch {
        'ﬀ' => out.push_str("ff"),
        'ﬁ' => out.push_str("fi"),
        'ﬂ' => out.push_str("fl"),
        'ﬃ' => out.push_str("ffi"),
        'ﬄ' => out.push_str("ffl"),
        '\u{00a0}' => out.push(' '),
        c => out.push(c),
    }
}

/// Text of one page from its glyphs, one line per baseline, columns kept with spaces.
pub fn layout_text(glyphs: &[Glyph]) -> String {
    let mut glyphs: Vec<Glyph> = glyphs.iter().copied().filter(|g| (g.ch.is_whitespace() || !g.ch.is_control()) && g.right >= g.left && g.top >= g.bottom).collect();
    if glyphs.iter().all(|g| g.ch.is_whitespace()) {
        return String::new();
    }
    if glyphs.is_empty() {
        return String::new();
    }
    let height = median(&mut glyphs.iter().map(|g| g.top - g.bottom).collect::<Vec<_>>()).max(1.0);
    let page_left = glyphs.iter().filter(|g| !g.ch.is_whitespace()).map(|g| g.left).fold(f32::INFINITY, f32::min);
    // One text column is about a quarter of the font size: a normal word gap is one column.
    let column = (height * 0.25).max(0.5);

    // Top line first; glyphs within half a line height of a line's mean baseline belong to it.
    glyphs.sort_by(|a, b| ((b.top + b.bottom) / 2.0).total_cmp(&((a.top + a.bottom) / 2.0)));
    let mut lines: Vec<(f32, Vec<Glyph>)> = Vec::new();
    for g in glyphs {
        let mid = (g.top + g.bottom) / 2.0;
        match lines.last_mut() {
            Some((mean, members)) if (mid - *mean).abs() <= height * 0.4 => {
                *mean = (*mean * members.len() as f32 + mid) / (members.len() as f32 + 1.0);
                members.push(g);
            }
            _ => lines.push((mid, vec![g])),
        }
    }

    let mut out = String::new();
    let mut blank_gap = 0.0_f32;
    let mut prev_mean: Option<f32> = None;
    for (mean, mut members) in lines {
        members.sort_by(|a, b| a.left.total_cmp(&b.left));
        if members.iter().all(|g| g.ch.is_whitespace()) {
            continue;
        }
        // A vertical gap of more than two lines leaves one blank line, as in pdftotext.
        if let Some(prev) = prev_mean {
            blank_gap = prev - mean;
            if blank_gap > height * 2.2 {
                out.push('\n');
            }
        }
        prev_mean = Some(mean);

        let mut line = String::new();
        let first = members.iter().find(|g| !g.ch.is_whitespace()).expect("line has a visible glyph");
        let indent = ((first.left - page_left) / column).round().max(0.0) as usize;
        line.extend(std::iter::repeat_n(' ', indent));
        let mut prev_right: Option<f32> = None;
        let mut space_seen = false;
        for g in &members {
            if g.ch.is_whitespace() {
                space_seen = true;
                continue;
            }
            if let Some(pr) = prev_right {
                // The boxes of neighbouring letters overlap a real space, so the space characters in
                // the stream count as much as the measured gap; wide gaps become runs of spaces.
                let gap = g.left - pr;
                let n = if gap > height * 0.12 { (gap / column).round().max(1.0) as usize } else { usize::from(space_seen) };
                line.extend(std::iter::repeat_n(' ', n));
            }
            space_seen = false;
            expand(g.ch, &mut line);
            prev_right = Some(prev_right.map_or(g.right, |pr| pr.max(g.right)));
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    let _ = blank_gap;
    out
}

/// Why a PDF could not be read.
#[derive(Debug, thiserror::Error)]
pub enum PdfTextError {
    #[error("no se encuentra la biblioteca de lectura de PDF (PDFium). Busqué en: {0}")]
    NoLibrary(String),
    #[error("no se puede abrir el PDF: {0}")]
    Open(String),
    #[error("el PDF no tiene capa de texto (¿es un escaneo?)")]
    NoText,
}

fn library_candidates() -> Vec<PathBuf> {
    use pdfium_render::prelude::Pdfium;
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os("OPOTESTER_PDFIUM") {
        dirs.push(PathBuf::from(dir));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.to_path_buf());
            dirs.push(dir.join("pdfium"));
            // macOS app bundle: Contents/MacOS/<exe>; libraries sit in Contents/Frameworks or Resources.
            if let Some(contents) = dir.parent() {
                dirs.push(contents.join("Frameworks"));
                dirs.push(contents.join("Resources"));
                dirs.push(contents.join("Resources").join("pdfium"));
            }
            // `cargo run` and `cargo test` binaries live in target/<profile>[/deps].
            #[cfg(debug_assertions)]
            for up in [dir.parent(), dir.parent().and_then(Path::parent), dir.parent().and_then(Path::parent).and_then(Path::parent)].into_iter().flatten() {
                dirs.push(up.join("third_party").join("pdfium").join(platform_dir()).join(lib_subdir()));
            }
        }
    }
    // Development checkouts (not compiled into release builds, which would embed this machine's path).
    #[cfg(debug_assertions)]
    dirs.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/pdfium").join(platform_dir()).join(lib_subdir()));
    // `pdfium.bin` is the name the bundler gives the library on every platform (tools/fetch_pdfium.sh).
    let mut files: Vec<PathBuf> = dirs.iter().flat_map(|d| [Pdfium::pdfium_platform_library_name_at_path(d), d.join("pdfium.bin")]).collect();
    // Android loads `libpdfium.so` from the app's native library folder by bare name.
    files.push(PathBuf::from(Pdfium::pdfium_platform_library_name()));
    files
}

fn platform_dir() -> &'static str {
    if cfg!(target_os = "macos") {
        "mac-arm64"
    } else if cfg!(target_os = "windows") {
        "win-x64"
    } else if cfg!(all(target_os = "android", target_arch = "x86_64")) {
        "android-x64"
    } else if cfg!(target_os = "android") {
        "android-arm64"
    } else {
        "linux-x64"
    }
}

fn lib_subdir() -> &'static str {
    if cfg!(target_os = "windows") { "bin" } else { "lib" }
}

/// PDFium can be bound once per process, so the result (library or the reason it failed) is kept.
fn pdfium() -> Result<&'static pdfium_render::prelude::Pdfium, PdfTextError> {
    use pdfium_render::prelude::Pdfium;
    use std::sync::OnceLock;
    static PDFIUM: OnceLock<Result<Pdfium, String>> = OnceLock::new();
    PDFIUM
        .get_or_init(|| {
            let mut tried = Vec::new();
            for file in library_candidates() {
                match Pdfium::bind_to_library(&file) {
                    Ok(bindings) => return Ok(Pdfium::new(bindings)),
                    Err(_) => tried.push(file.display().to_string()),
                }
            }
            Err(tried.join("; "))
        })
        .as_ref()
        .map_err(|tried| PdfTextError::NoLibrary(tried.clone()))
}

/// Whether the PDF engine can be loaded on this machine.
pub fn available() -> bool {
    pdfium().is_ok()
}

/// `Ok` if the engine loads, otherwise why not (every place that was tried).
pub fn check() -> Result<(), PdfTextError> {
    pdfium().map(|_| ())
}

/// Text of a whole PDF with its layout kept; pages are separated by a form feed like `pdftotext`.
pub fn pdf_layout_text(path: &Path) -> Result<String, PdfTextError> {
    let pdfium = pdfium()?;
    let doc = pdfium.load_pdf_from_file(path, None).map_err(|e| PdfTextError::Open(e.to_string()))?;
    let mut out = String::new();
    for page in doc.pages().iter() {
        let text = page.text().map_err(|e| PdfTextError::Open(e.to_string()))?;
        let mut glyphs = Vec::new();
        for c in text.chars().iter() {
            let Some(ch) = c.unicode_char() else { continue };
            if c.is_generated().unwrap_or(false) {
                continue;
            }
            let Ok(b) = c.loose_bounds() else { continue };
            glyphs.push(Glyph { ch, left: b.left().value, right: b.right().value, bottom: b.bottom().value, top: b.top().value });
        }
        out.push_str(&layout_text(&glyphs));
        out.push('\u{c}');
    }
    if out.chars().all(|c| c.is_whitespace()) {
        return Err(PdfTextError::NoText);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Glyphs of `text`, 6 units wide and 12 tall, side by side from `x`; `row` counts lines down.
    fn row(text: &str, x: f32, row: usize) -> Vec<Glyph> {
        text.chars()
            .enumerate()
            .map(|(i, ch)| {
                let left = x + i as f32 * 6.0;
                let top = 800.0 - row as f32 * 14.0;
                Glyph { ch, left, right: left + 6.0, bottom: top - 12.0, top }
            })
            .collect()
    }

    #[test]
    fn rebuilds_lines_columns_and_indent() {
        // One column is a quarter of the 12-unit height: 3 units.
        let mut g = row("6.", 0.0, 0);
        g.extend(row("¿Qué", 21.0, 0)); // 9-unit gap: three spaces
        g.extend(row("A)", 9.0, 1)); // indent of three columns
        g.extend(row("uno", 24.0, 1)); // 3-unit gap: one space
        g.extend(row("C)", 9.0, 2));
        // The order of glyphs in the input must not matter.
        g.reverse();
        assert_eq!(layout_text(&g), "6.   ¿Qué\n   A) uno\n   C)\n");
    }

    #[test]
    fn leaves_a_blank_line_for_a_big_vertical_gap() {
        let mut g = row("uno", 0.0, 0);
        g.extend(row("dos", 0.0, 4));
        assert_eq!(layout_text(&g), "uno\n\ndos\n");
    }

    #[test]
    fn expands_ligatures_and_trims_trailing_spaces() {
        let mut g = row("ﬁn", 0.0, 0);
        g.push(Glyph { ch: ' ', left: 12.0, right: 18.0, bottom: 788.0, top: 800.0 });
        assert_eq!(layout_text(&g), "fin\n");
    }

    #[test]
    fn a_space_character_counts_even_when_the_letter_boxes_overlap() {
        // "el" and "problema" with a real space whose box overlaps both neighbours.
        let g = vec![
            Glyph { ch: 'e', left: 0.0, right: 6.0, bottom: 0.0, top: 12.0 },
            Glyph { ch: 'l', left: 5.9, right: 9.0, bottom: 0.0, top: 12.0 },
            Glyph { ch: ' ', left: 8.5, right: 11.5, bottom: 0.0, top: 12.0 },
            Glyph { ch: 'p', left: 9.5, right: 15.0, bottom: 0.0, top: 12.0 },
        ];
        assert_eq!(layout_text(&g), "el p\n");
    }

    #[test]
    fn empty_page_is_empty() {
        assert_eq!(layout_text(&[]), "");
    }
}
