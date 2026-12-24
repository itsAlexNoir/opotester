//! Reading source files, with a clear message for cloud files that are not downloaded.

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error(
        "{0} es un archivo en la nube que aún no está descargado en este equipo. \
         Márcalo como «disponible sin conexión» en tu cliente (Nextcloud, iCloud…) y vuelve a intentarlo"
    )]
    NotDownloaded(PathBuf),
    #[error("no se puede leer {0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("{0} no está codificado en UTF-8")]
    NotUtf8(PathBuf),
}

/// macOS marks cloud placeholders with this file flag (`SF_DATALESS`).
#[cfg(target_os = "macos")]
fn is_placeholder(path: &Path) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    std::fs::metadata(path).is_ok_and(|m| m.st_flags() & SF_DATALESS != 0)
}

#[cfg(not(target_os = "macos"))]
fn is_placeholder(_path: &Path) -> bool {
    false
}

/// Reading a placeholder fails with `EDEADLK` ("Resource deadlock avoided") on macOS.
fn is_deadlock(err: &std::io::Error) -> bool {
    #[cfg(target_os = "macos")]
    {
        err.raw_os_error() == Some(11)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = err;
        false
    }
}

/// Reads a whole file, reporting cloud placeholders in plain words.
pub fn read_bytes(path: &Path) -> Result<Vec<u8>, ReadError> {
    if is_placeholder(path) {
        return Err(ReadError::NotDownloaded(path.to_path_buf()));
    }
    match std::fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(e) if is_deadlock(&e) => Err(ReadError::NotDownloaded(path.to_path_buf())),
        Err(e) => Err(ReadError::Io(path.to_path_buf(), e)),
    }
}

pub fn read_text(path: &Path) -> Result<String, ReadError> {
    String::from_utf8(read_bytes(path)?).map_err(|_| ReadError::NotUtf8(path.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_normal_file_and_reports_a_missing_one() {
        let dir = std::env::temp_dir().join(format!("opotester-src-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("a.md");
        std::fs::write(&ok, "hola ñ").unwrap();
        assert_eq!(read_text(&ok).unwrap(), "hola ñ");
        assert!(matches!(read_text(&dir.join("nope.md")), Err(ReadError::Io(..))));
        let bad = dir.join("bad.md");
        std::fs::write(&bad, [0xff, 0xfe, 0x41]).unwrap();
        assert!(matches!(read_text(&bad), Err(ReadError::NotUtf8(_))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_placeholder_message_tells_what_to_do() {
        let msg = ReadError::NotDownloaded("x.md".into()).to_string();
        assert!(msg.contains("disponible sin conexión"));
    }
}
