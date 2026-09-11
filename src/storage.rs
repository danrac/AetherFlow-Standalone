use crate::{
    document::{Document, MAX_JSON_BYTES},
    error, Result,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
static TEMP: AtomicU64 = AtomicU64::new(0);
fn ioerr(e: std::io::Error) -> crate::Error {
    error("IO_ERROR", "file", &e.to_string())
}
pub fn read_bounded(path: &Path) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(ioerr)?;
    let mut bytes = Vec::new();
    file.take((MAX_JSON_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(ioerr)?;
    if bytes.len() > MAX_JSON_BYTES {
        return Err(error("LIMIT_EXCEEDED", "file", "file exceeds 1 MiB"));
    }
    Ok(bytes)
}
pub fn open(path: &Path) -> Result<Document> {
    let mut doc = Document::parse(&read_bounded(path)?)?;
    let base = path
        .canonicalize()
        .map_err(ioerr)?
        .parent()
        .unwrap()
        .to_path_buf();
    for item in &mut doc.assets {
        if let Some(path) = &mut item.path {
            if Path::new(path).is_relative() {
                *path = base.join(&*path).display().to_string();
            }
        }
    }
    Ok(doc)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    None,
    DuringWrite,
    BeforeReplace,
}
/// Controlled fault boundary for deterministic filesystem failure tests.
pub fn atomic_write(path: &Path, bytes: &[u8], fault: Fault) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| error("INVALID_PATH", "file", "file name required"))?
        .to_string_lossy();
    let temp = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(ioerr)?;
    let result = (|| {
        if fault == Fault::DuringWrite {
            file.write_all(&bytes[..bytes.len() / 2]).map_err(ioerr)?;
            return Err(error(
                "IO_ERROR",
                "temp.write",
                "injected partial write failure",
            ));
        }
        file.write_all(bytes).map_err(ioerr)?;
        file.sync_all().map_err(ioerr)?;
        drop(file);
        if fault == Fault::BeforeReplace {
            return Err(error("IO_ERROR", "replace", "injected replacement failure"));
        }
        fs::rename(&temp, path).map_err(ioerr)?;
        #[cfg(unix)]
        File::open(parent)
            .and_then(|d| d.sync_all())
            .map_err(|e| error("DURABILITY_UNCERTAIN", "directory", &e.to_string()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
/// Single-owner save target detects observed external changes before replacement.
/// This is not an interprocess filesystem lock; race-free multi-writer saves are deferred.
pub struct SaveTarget {
    path: PathBuf,
    expected: Option<Vec<u8>>,
}
impl SaveTarget {
    pub fn new(path: PathBuf) -> Result<Self> {
        let expected = match read_bounded(&path) {
            Ok(b) => Some(b),
            Err(_) if !path.exists() => None,
            Err(e) => return Err(e),
        };
        Ok(Self { path, expected })
    }
    pub fn save(&mut self, document: &Document, fault: Fault) -> Result<()> {
        let bytes = portable(document, &self.path).serialize()?;
        let current = match read_bounded(&self.path) {
            Ok(b) => Some(b),
            Err(_) if !self.path.exists() => None,
            Err(e) => return Err(e),
        };
        if current != self.expected {
            return Err(error(
                "EXTERNAL_CHANGE",
                "save",
                "destination changed since save target was opened",
            ));
        }
        atomic_write(&self.path, &bytes, fault)?;
        self.expected = Some(bytes);
        Ok(())
    }
}

/// Store paths under the project folder relatively; retain other explicit references.
pub fn portable(document: &Document, path: &Path) -> Document {
    let mut doc = document.clone();
    let parent = path.parent().unwrap_or(Path::new("."));
    if let Ok(base) = parent.canonicalize() {
        for item in &mut doc.assets {
            if let Some(path) = &mut item.path {
                if let Ok(relative) = Path::new(path).strip_prefix(&base) {
                    *path = relative.display().to_string();
                }
            }
        }
    }
    doc
}
/// Copy bounded sources to a fresh output directory before rendering or collecting.
pub fn stage_media(
    document: &Document,
    directory: &Path,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Document> {
    let mut doc = document.clone();
    let mut total = 0u64;
    for item in &mut doc.assets {
        if let Some(source) = &item.path {
            let input_path = Path::new(source);
            let before = fs::metadata(input_path).map_err(ioerr)?;
            total = total
                .checked_add(before.len())
                .ok_or_else(|| error("LIMIT_EXCEEDED", "media", "media total overflow"))?;
            if !before.is_file()
                || before.len() > 512 * 1024 * 1024
                || total > 4 * 1024 * 1024 * 1024
            {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "media",
                    "512 MiB per source and 4 GiB collected media limit",
                ));
            }
            let folder = directory.join("Media");
            fs::create_dir_all(&folder).map_err(ioerr)?;
            let output = folder.join(format!(
                "{}.{}",
                item.id,
                input_path.extension().unwrap_or_default().to_string_lossy()
            ));
            let mut input = File::open(input_path).map_err(ioerr)?;
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&output)
                .map_err(ioerr)?;
            let mut buffer = vec![0u8; 1_048_576];
            let mut written = 0u64;
            loop {
                if cancel.load(std::sync::atomic::Ordering::Acquire) {
                    return Err(error("CANCELLED", "media", "source copy cancelled"));
                }
                let count = input.read(&mut buffer).map_err(ioerr)?;
                if count == 0 {
                    break;
                }
                written += count as u64;
                if written > before.len() {
                    return Err(error(
                        "SOURCE_CHANGED",
                        "media",
                        "source changed while collecting",
                    ));
                }
                file.write_all(&buffer[..count]).map_err(ioerr)?;
            }
            file.sync_all().map_err(ioerr)?;
            let after = fs::metadata(input_path).map_err(ioerr)?;
            if before.len() != written || before.modified().ok() != after.modified().ok() {
                return Err(error(
                    "SOURCE_CHANGED",
                    "media",
                    "source changed while collecting",
                ));
            }
            item.path = Some(output.canonicalize().map_err(ioerr)?.display().to_string());
        }
    }
    Ok(doc)
}
