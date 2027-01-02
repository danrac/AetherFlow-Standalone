use crate::{
    document::{Document, MAX_JSON_BYTES},
    error, Result,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicU64, Ordering}, Mutex, OnceLock},
};
static TEMP: AtomicU64 = AtomicU64::new(0);
// Generated text outlines are immutable and unreferenced until a successful
// editor transaction. Keep their completed publication non-blocking on the
// live key route, then force their durability before serializing a project
// or an automatic recovery checkpoint that refers to them.
const MAX_PENDING_GENERATED_TEXT: usize = 4096;
type PendingGeneratedText = std::collections::BTreeMap<PathBuf, (u64, String)>;
static PENDING_GENERATED_TEXT: OnceLock<Mutex<PendingGeneratedText>> = OnceLock::new();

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
pub(crate) fn open_with_base_bytes(bytes: &[u8], base: &Path) -> Result<Document> {
    let mut doc = parse_project(bytes)?;
    crate::roto::migrate_effects(&mut doc);
    doc.validate()?;
    // All fallback work across an open is bounded. Valid recorded paths
    // require no hashing. Only a missing absolute reference enrolled by the
    // new managed import route can attempt a single exact sibling candidate.
    let mut relocation_bytes = crate::media::MANAGED_RELOCATION_LIMIT;
    for item in &mut doc.assets {
        if let Some(path) = &mut item.path {
            let recorded = Path::new(path);
            if recorded.is_relative() {
                *path = resolve_recorded_asset_path(base, recorded)?.display().to_string();
            } else if let Some(relocated) = relocate_missing_enrolled_asset(base, recorded, &mut relocation_bytes) {
                *path = relocated.display().to_string();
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
/// Resolve only the recorded relative path, never a basename search. Missing
/// assets stay offline, so no similarly named file can be substituted. New
/// project-owned Assets paths cannot escape their adjacent real directory.
fn resolve_recorded_asset_path(base: &Path, recorded: &Path) -> Result<PathBuf> {
    use std::path::Component;
    if recorded.components().next() == Some(Component::Normal(std::ffi::OsStr::new(crate::media::PROJECT_ASSETS_DIR))) {
        let mut resolved=base.to_path_buf();
        let mut components=recorded.components().peekable();
        while let Some(component)=components.next() {
            let Component::Normal(segment)=component else {
                return Err(error("INVALID_PATH", "asset", "Managed asset path must stay inside AetherFlow Assets"));
            };
            resolved.push(segment);
            match fs::symlink_metadata(&resolved) {
                Ok(meta) if meta.file_type().is_symlink() => return Err(error("INVALID_PATH", "asset", "Managed asset paths must not contain symlinks")),
                Ok(meta) if components.peek().is_some() && !meta.is_dir() => return Err(error("INVALID_PATH","asset","Managed asset parent must be a directory")),
                Ok(_) => {},
                Err(e) if e.kind()==std::io::ErrorKind::NotFound => {},
                Err(e) => return Err(ioerr(e)),
            }
        }
        return Ok(resolved);
    }
    // Preserve old project paths including legacy AetherFlow Media, Collect's
    // Media, and any explicit external link recorded by the artist.
    Ok(base.join(recorded))
}

/// Safe relocation is deliberately not a directory search: the managed
/// imported filename in the AFP binds a unique recorded basename plus SHA256.
/// Only one candidate in the conventional adjacent directory can qualify.
fn relocate_missing_enrolled_asset(base: &Path, recorded: &Path, remaining: &mut u64) -> Option<PathBuf> {
    if recorded.parent()?.file_name()? != crate::media::PROJECT_ASSETS_DIR ||
        !matches!(fs::symlink_metadata(recorded), Err(e) if e.kind() == std::io::ErrorKind::NotFound) { return None; }
    let stem = recorded.file_stem()?.to_str()?;
    let (prefix, expected) = stem.rsplit_once("-sha256-")?;
    if prefix.is_empty() || expected.len()!=64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let relative=Path::new(crate::media::PROJECT_ASSETS_DIR).join(recorded.file_name()?);
    let candidate=resolve_recorded_asset_path(base,&relative).ok()?;
    let before=fs::symlink_metadata(&candidate).ok()?;
    if !before.file_type().is_file() || before.len() > *remaining { return None; }
    // Charge attempts even if content mismatch or a later read fails.
    *remaining -= before.len();
    let identity=crate::media::fingerprint_file_identity(&before).ok()?;
    let mut file=File::open(&candidate).ok()?;
    if crate::media::fingerprint_file_identity(&file.metadata().ok()?).ok()? != identity { return None; }
    let mut sha=crate::media::FileSha256::new();
    let mut buffer=[0u8; 65_536];
    let mut count=0u64;
    loop {
        let n=file.read(&mut buffer).ok()?;
        if n==0 { break; }
        count=count.checked_add(n as u64)?;
        if count>before.len() { return None; }
        sha.update(&buffer[..n]);
    }
    if count!=before.len() || crate::media::fingerprint_file_identity(&fs::symlink_metadata(&candidate).ok()?).ok()? != identity { return None; }
    let actual=sha.finish().iter().map(|b| format!("{b:02x}")).collect::<String>();
    (actual==expected).then_some(candidate)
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
    flush_referenced_generated_text(document)?;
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
/// Publish an already complete same-volume export without replacing a destination.
pub fn publish_new_output(source: &Path, destination: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        crate::model_library::rename_directory_noreplace(source, destination).map_err(ioerr)
    }
    #[cfg(not(unix))]
    {
        let _ = (source, destination);
        Err(error(
            "UNSUPPORTED_OUTPUT",
            "final export",
            "Exclusive final-output publication is not enrolled on this platform",
        ))
    }
}
/// Controlled fault boundary for deterministic filesystem failure tests.
pub fn atomic_write(path: &Path, bytes: &[u8], fault: Fault) -> Result<()> {
    atomic_write_impl(path, bytes, fault, true, true)
}

/// Publish a complete file at a new path. A competing writer keeps its file.
pub fn atomic_write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    atomic_write_impl(path, bytes, Fault::None, false, true)
}

/// Complete an immutable generated outline before the project can reference
/// it. No overwrite, partial-file exposure, or suppression of write errors.
/// An explicitly saved project/checkpoint still forces the file and directory
/// to durable storage through project_bytes. At the bounded registry limit,
/// use the ordinary synchronous durable publication instead.
pub fn publish_generated_text(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or_else(|| error("INVALID_PATH", "text", "managed folder required"))?;
    let name = path.file_name().ok_or_else(|| error("INVALID_PATH", "text", "managed file name required"))?;
    let absolute = parent.canonicalize().map_err(ioerr)?.join(name);
    let registry = PENDING_GENERATED_TEXT.get_or_init(Default::default);
    let defer = registry.lock().map(|pending| pending.len() < MAX_PENDING_GENERATED_TEXT).unwrap_or(false);
    atomic_write_impl(&absolute, bytes, Fault::None, false, !defer)?;
    if defer {
        // Publication is complete and the caller hasn't yet adopted this
        // path. Do not hold a lock during any disk synchronization.
        let mut registered = false;
        if let Ok(mut pending) = registry.lock() {
            if pending.len() < MAX_PENDING_GENERATED_TEXT {
                pending.insert(absolute.clone(), (bytes.len() as u64, crate::creative_knowledge::content_sha256(bytes)));
                registered = true;
            }
        }
        // Concurrent publishers can fill the bounded registry between the
        // initial check and insertion. Preserve durability on that fallback.
        if !registered {
            File::open(&absolute).and_then(|f| f.sync_all()).map_err(ioerr)?;
            #[cfg(unix)]
            sync_parent_directory(&absolute)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn sync_parent_directory(path: &Path) -> Result<()> {
    let parent = path.parent().ok_or_else(|| error("INVALID_PATH", "directory", "parent required"))?;
    File::open(parent).and_then(|d| d.sync_all())
        .map_err(|e| error("DURABILITY_UNCERTAIN", "directory", &e.to_string()))
}

fn flush_referenced_generated_text(document: &Document) -> Result<()> {
    let Some(registry) = PENDING_GENERATED_TEXT.get() else { return Ok(()); };
    let paths = {
        let pending = registry.lock().map_err(|_| error("DURABILITY_UNCERTAIN", "text", "generated text state unavailable"))?;
        document.assets.iter().filter(|a| a.kind == "text")
            .filter_map(|a| a.path.as_ref().map(PathBuf::from))
            .filter_map(|path| pending.get(&path).cloned().map(|receipt| (path, receipt)))
            .collect::<PendingGeneratedText>()
    };
    if paths.is_empty() { return Ok(()); }
    for (path,(length,digest)) in &paths {
        // Never return serializable project bytes pointing at an unflushed
        // newly generated asset if its actual backing file disappeared,
        // was replaced, or was altered after publication.
        let meta = fs::symlink_metadata(path).map_err(ioerr)?;
        if !meta.file_type().is_file() || meta.len() != *length {
            return Err(error("SOURCE_CHANGED", "text", "generated outline changed before save"));
        }
        let mut file = File::open(path).map_err(ioerr)?;
        let mut bytes = Vec::new();
        (&mut file).take(length.saturating_add(1)).read_to_end(&mut bytes).map_err(ioerr)?;
        if bytes.len() as u64 != *length || crate::creative_knowledge::content_sha256(&bytes) != *digest {
            return Err(error("SOURCE_CHANGED", "text", "generated outline changed before save"));
        }
        file.sync_all().map_err(ioerr)?;
    }
    #[cfg(unix)]
    {
        let mut parents = std::collections::BTreeSet::new();
        for path in paths.keys() {
            if parents.insert(path.parent()) { sync_parent_directory(path)?; }
        }
    }
    let mut pending = registry.lock().map_err(|_| error("DURABILITY_UNCERTAIN", "text", "generated text state unavailable"))?;
    for path in paths.keys() { pending.remove(path); }
    Ok(())
}

fn atomic_write_impl(path: &Path, bytes: &[u8], fault: Fault, replace: bool, durable: bool) -> Result<()> {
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
        if durable { file.sync_all().map_err(ioerr)?; }
        drop(file);
        if fault == Fault::BeforeReplace {
            return Err(error("IO_ERROR", "replace", "injected replacement failure"));
        }
        if replace {
            fs::rename(&temp, path).map_err(ioerr)?;
        } else {
            fs::hard_link(&temp, path).map_err(ioerr)?;
            let _ = fs::remove_file(&temp);
        }
        #[cfg(unix)]
        if durable {
            File::open(parent)
                .and_then(|d| d.sync_all())
                .map_err(|e| error("DURABILITY_UNCERTAIN", "directory", &e.to_string()))?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
/// Single-owner save target detects observed external changes before replacement.
/// This is not an interprocess filesystem lock; race-free multi-writer saves are deferred.
#[derive(Clone)]
pub struct SaveTarget {
    path: PathBuf,
    expected: Option<Vec<u8>>,
}
impl SaveTarget {
    /// Bind an already verified open to the exact bytes it read. Subsequent
    /// writes still use the standard external-change guard.
    pub(crate) fn from_opened_bytes(path:PathBuf,bytes:Vec<u8>)->Self {
        Self {path,expected:Some(bytes)}
    }
    pub fn new(path: PathBuf) -> Result<Self> {
        let expected = match read_bounded(&path) {
            Ok(b) => Some(b),
            Err(_) if !path.exists() => None,
            Err(e) => return Err(e),
        };
        Ok(Self { path, expected })
    }
    /// Recheck the exact file opened or written by this save target.
    pub fn verify_saved(&self) -> Result<()> {
        let current = read_bounded(&self.path)?;
        if self.expected.as_deref() != Some(current.as_slice()) {
            return Err(error("EXTERNAL_CHANGE", "delivery", "The saved project changed. Open and review the current saved cut before delivering."));
        }
        Ok(())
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
    let missing=crate::media_relink::offline_items(document);
    if !missing.is_empty(){return Err(error("MISSING_MEDIA","Collect Project",&crate::media_relink::offline_summary(&missing)));}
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

#[cfg(test)]
mod generated_text_durability_tests {
    use super::*;
    use crate::{document::ProjectItem, editor, text};
    #[test]
    fn generated_outline_publication_and_save_recovery_durability_barrier() {
        let root=std::env::temp_dir().join(format!("afs-text-durable-{}-{}",std::process::id(),TEMP.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap();
        let root=root.canonicalize().unwrap();
        let dst=root.join("Project.afp");
        let mut save=SaveTarget::new(dst.clone()).unwrap();
        let mut doc=editor::blank();
        save.save(&doc,Fault::None).unwrap();
        let saved=fs::read(&dst).unwrap();
        let source=text::TextSource{content:"Durable".into(),..Default::default()};
        let (svg,size)=text::outlined_text_with_size(&source,doc.composition().width,doc.composition().height).unwrap();
        let path=root.join("text-first.svg");
        publish_generated_text(&path,svg.as_bytes()).unwrap();
        assert_eq!(fs::read(&path).unwrap(),svg.as_bytes());
        assert!(publish_generated_text(&path,b"not allowed to replace").is_err());
        assert_eq!(fs::read(&path).unwrap(),svg.as_bytes());
        assert!(PENDING_GENERATED_TEXT.get().unwrap().lock().unwrap().contains_key(&path));
        doc.assets.push(ProjectItem{id:"durable-text".into(),name:"Durable".into(),kind:"text".into(),size,color_linear:[1.;4],path:Some(path.display().to_string()),duration:None,path_geometry:None,shape:None,primitive:None});
        doc.extensions.insert(text::EXT.into(),serde_json::json!({"durable-text":source}));
        for feature in ["project-items.v1","media-sources.v1","live-text.v1"]{editor::feature(&mut doc,feature);}
        doc.validate().unwrap();
        let mut changed=svg.as_bytes().to_vec(); changed[0]^=1;fs::write(&path,&changed).unwrap();
        assert!(save.save(&doc,Fault::None).is_err(),"changed unsynced outline must refuse save");
        assert_eq!(saved,fs::read(&dst).unwrap(),"previous saved project is exact");
        fs::write(&path,svg.as_bytes()).unwrap();
        save.save(&doc,Fault::None).unwrap();
        assert!(!PENDING_GENERATED_TEXT.get().unwrap().lock().unwrap().contains_key(&path));
        assert_eq!(open(&dst).unwrap(),doc);
        let next=root.join("text-second.svg");
        publish_generated_text(&next,svg.as_bytes()).unwrap();
        doc.assets[0].path=Some(next.display().to_string());
        let recovery=root.join("recovery");
        let checkpoint=crate::recovery::checkpoint(&recovery,"generated-text",1,&doc,Fault::None).unwrap();
        assert!(!PENDING_GENERATED_TEXT.get().unwrap().lock().unwrap().contains_key(&next));
        assert_eq!(open(&checkpoint).unwrap(),doc);
        let _=fs::remove_dir_all(root);
    }
}
