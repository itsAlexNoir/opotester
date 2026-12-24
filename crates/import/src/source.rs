//! Reading source files, with a clear message for cloud files that are not downloaded.

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error(
        "{0} es un archivo en la nube que aún no está descargado en este equipo. \
         Márcalo como «disponible sin conexión» en tu cliente de sincronización y vuelve a intentarlo"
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

/// OneDrive and other Windows sync clients mark files that are not on disk with these attributes.
#[cfg(windows)]
fn is_placeholder(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::metadata(path).is_ok_and(|m| windows_attributes_mean_cloud_only(m.file_attributes()))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn is_placeholder(_path: &Path) -> bool {
    false
}

/// `FILE_ATTRIBUTE_OFFLINE`, `FILE_ATTRIBUTE_RECALL_ON_OPEN` and `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn windows_attributes_mean_cloud_only(attributes: u32) -> bool {
    const OFFLINE: u32 = 0x0000_1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

/// `ERROR_CLOUD_FILE_*` (362–395): the sync provider is not running, the file is not hydrated, etc.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn windows_error_is_cloud_file(code: i32) -> bool {
    (362..=395).contains(&code)
}

/// Reading a placeholder fails with `EDEADLK` ("Resource deadlock avoided") on macOS and with an
/// `ERROR_CLOUD_FILE_*` code on Windows.
fn is_deadlock(err: &std::io::Error) -> bool {
    #[cfg(target_os = "macos")]
    {
        err.raw_os_error() == Some(11)
    }
    #[cfg(windows)]
    {
        err.raw_os_error().is_some_and(windows_error_is_cloud_file)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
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
    fn windows_cloud_files_are_recognised() {
        assert!(windows_attributes_mean_cloud_only(0x0040_0020), "recall on data access + archive");
        assert!(windows_attributes_mean_cloud_only(0x1000));
        assert!(!windows_attributes_mean_cloud_only(0x20), "a normal archive file");
        assert!(windows_error_is_cloud_file(362) && windows_error_is_cloud_file(395));
        assert!(!windows_error_is_cloud_file(5), "access denied is not a cloud error");
    }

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
