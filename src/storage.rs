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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParticleBakeRelocation {
    pub source_root: Option<PathBuf>,
    pub source_path: String,
    pub sidecar_sha256: String,
    pub destination_root: PathBuf,
    pub destination_path: String,
}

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
        return Err(error("LIMIT_EXCEEDED", "file", "file exceeds 16 MiB"));
    }
    Ok(bytes)
}
pub fn open(path: &Path) -> Result<Document> {
    let bytes = read_bounded(path)?;
    let base = path
        .canonicalize()
        .map_err(ioerr)?
        .parent()
        .unwrap()
        .to_path_buf();
    open_with_base_bytes(&bytes, &base)
}
pub(crate) fn open_with_base(path: &Path, base: &Path) -> Result<Document> {
    let bytes = read_bounded(path)?;
    let base = base.canonicalize().map_err(ioerr)?;
    open_with_base_bytes(&bytes, &base)
}
fn open_with_base_bytes(bytes: &[u8], base: &Path) -> Result<Document> {
    let mut doc = parse_project(bytes)?;
    crate::roto::migrate_effects(&mut doc);
    doc.validate()?;
    for item in &mut doc.assets {
        if let Some(path) = &mut item.path {
            if Path::new(path).is_relative() {
                *path = base.join(&*path).display().to_string();
            }
        }
    }
    for composition in &mut doc.compositions {
        for layer in &mut composition.layers {
            for effect in &mut layer.effects {
                if let Some(reference) = &mut effect.simulation_bake {
                    crate::particle_bake::resolve_project_bake_uri(base, &reference.path).map_err(
                        |_| error("INVALID_PATH", &layer.id, "invalid particle bake URI"),
                    )?;
                    reference.resolved_project_root = Some(base.to_path_buf());
                }
            }
        }
    }
    Ok(doc)
}
pub const PROJECT_MAGIC: &[u8] = b"AETHERFLOW PROJECT 1\n";
pub fn parse_project(bytes: &[u8]) -> Result<Document> {
    if let Some(json) = bytes.strip_prefix(PROJECT_MAGIC) {
        Document::parse(json)
    } else if bytes.starts_with(b"AETHERFLOW PROJECT ") {
        Err(error(
            "UNSUPPORTED_VERSION",
            "project",
            "Unsupported AetherFlow project file version",
        ))
    } else {
        Document::parse(bytes)
    }
}
pub fn project_bytes(document: &Document, path: &Path) -> Result<Vec<u8>> {
    let json = portable(document, path).serialize()?;
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("aetherflow") || s.eq_ignore_ascii_case("afp"))
    {
        let bytes = [PROJECT_MAGIC, json.as_slice()].concat();
        if bytes.len() > MAX_JSON_BYTES {
            return Err(error(
                "LIMIT_EXCEEDED",
                "project",
                "Project file exceeds 16 MiB",
            ));
        }
        Ok(bytes)
    } else {
        Ok(json)
    }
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
        self.save_with_particle_bake_relocations(document, fault)
            .map(|_| ())
    }

    /// Save atomically and return runtime bake references that were copied or
    /// rebound to the destination root. Callers may adopt these only after
    /// verifying their in-memory snapshot is still current.
    pub fn save_with_particle_bake_relocations(
        &mut self,
        document: &Document,
        fault: Fault,
    ) -> Result<Vec<ParticleBakeRelocation>> {
        let parent = self.path.parent().unwrap_or(Path::new("."));
        let (staged, relocations) = stage_particle_bakes_with_relocations(document, parent)?;
        let bytes = project_bytes(&staged, &self.path)?;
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
        Ok(relocations)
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
        for composition in &mut doc.compositions {
            for layer in &mut composition.layers {
                for effect in &mut layer.effects {
                    if let Some(reference) = &mut effect.simulation_bake {
                        if let Ok(relative) = Path::new(&reference.path).strip_prefix(&base) {
                            reference.path = relative.display().to_string();
                        }
                    }
                }
            }
        }
    }
    doc
}

/// Copy verified particle sidecars into the destination project cache and
/// return a document whose bake references resolve there. The project file is
/// still written atomically afterward; a failed save can leave only an unused
/// cache file, never a reference to a partial sidecar.
pub fn stage_particle_bakes(document: &Document, destination: &Path) -> Result<Document> {
    stage_particle_bakes_with_relocations(document, destination).map(|(document, _)| document)
}

/// Copy verified sidecars and describe references whose backing files moved
/// or whose runtime root was normalized. The caller can use the mapping to
/// rebase the matching live session after, and only after, the project-file
/// write succeeds.
pub fn stage_particle_bakes_with_relocations(
    document: &Document,
    destination: &Path,
) -> Result<(Document, Vec<ParticleBakeRelocation>)> {
    let destination = destination.canonicalize().map_err(ioerr)?;
    let mut staged = document.clone();
    let mut copied = std::collections::HashMap::<(PathBuf, String, String), String>::new();
    let mut relocations = Vec::new();
    for composition in &mut staged.compositions {
        for layer in &mut composition.layers {
            for effect in &mut layer.effects {
                let Some(reference) = &mut effect.simulation_bake else {
                    continue;
                };
                let source = reference
                    .resolved_project_root
                    .clone()
                    .unwrap_or_else(|| destination.clone());
                let source = source.canonicalize().map_err(ioerr)?;
                if source == destination {
                    crate::particle_bake::load_reference(&source, reference).map_err(|_| {
                        error(
                            "INVALID_PARTICLE_BAKE",
                            &layer.id,
                            "particle bake is missing or corrupt",
                        )
                    })?;
                    let source_root = reference.resolved_project_root.clone();
                    reference.resolved_project_root = Some(destination.clone());
                    if source_root.as_ref() != Some(&destination) {
                        relocations.push(ParticleBakeRelocation {
                            source_root,
                            source_path: reference.path.clone(),
                            sidecar_sha256: reference.sidecar_sha256.clone(),
                            destination_root: destination.clone(),
                            destination_path: reference.path.clone(),
                        });
                    }
                    continue;
                }
                let source_root = reference.resolved_project_root.clone();
                let source_path = reference.path.clone();
                let sidecar_sha256 = reference.sidecar_sha256.clone();
                let key = (
                    source.clone(),
                    reference.path.clone(),
                    reference.sidecar_sha256.clone(),
                );
                if let Some(relative) = copied.get(&key) {
                    relocations.push(ParticleBakeRelocation {
                        source_root: source_root.clone(),
                        source_path,
                        sidecar_sha256,
                        destination_root: destination.clone(),
                        destination_path: relative.clone(),
                    });
                    reference.path = relative.clone();
                    reference.resolved_project_root = Some(destination.clone());
                    continue;
                }
                let bake =
                    crate::particle_bake::load_reference(&source, reference).map_err(|_| {
                        error(
                            "INVALID_PARTICLE_BAKE",
                            &layer.id,
                            "particle bake is missing or corrupt",
                        )
                    })?;
                let relative = crate::particle_bake::write_project_bake(&destination, &bake)
                    .map_err(|_| error("IO_ERROR", &layer.id, "could not copy particle bake"))?;
                copied.insert(key, relative.clone());
                relocations.push(ParticleBakeRelocation {
                    source_root,
                    source_path,
                    sidecar_sha256,
                    destination_root: destination.clone(),
                    destination_path: relative.clone(),
                });
                reference.path = relative;
                reference.resolved_project_root = Some(destination.clone());
            }
        }
    }
    Ok((staged, relocations))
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
    doc = stage_particle_bakes(&doc, directory)?;
    Ok(doc)
}
