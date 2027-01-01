//! Resolution of the optional model-free runtime in the app's sealed resources.
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
};

const SIZE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const ENTRY_LIMIT: usize = 32_768;
const PYTHON: &str = "python/bin/python3";
const OLLAMA: &str = "ollama/bin/ollama";

pub(super) struct BundledRuntime {
    app: PathBuf,
    root: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    version: u32,
    platform: String,
    entries: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    bytes: u64,
    sha256: String,
}

impl BundledRuntime {
    // A packaged launch has no development runtime fallback.
    pub(super) fn locate() -> Option<Self> {
        let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
        let macos = executable.parent()?;
        let contents = macos.parent()?;
        let app = contents.parent()?;
        if macos.file_name()? != "MacOS"
            || contents.file_name()? != "Contents"
            || app.extension()? != "app"
        {
            return None;
        }
        Some(Self {
            app: app.to_path_buf(),
            root: contents.join("Resources/assistant-runtime"),
        })
    }

    pub(super) fn present(&self) -> bool {
        cfg!(all(target_os = "macos", target_arch = "aarch64"))
            && [
                self.root.join(PYTHON),
                self.root.join(OLLAMA),
                self.manifest(),
            ]
            .iter()
            .all(|path| fs::symlink_metadata(path).is_ok_and(|data| data.is_file()))
    }

    pub(super) fn python(&self) -> PathBuf {
        self.root.join(PYTHON)
    }

    pub(super) fn ollama(&self) -> PathBuf {
        self.root.join(OLLAMA)
    }

    fn manifest(&self) -> PathBuf {
        self.root.with_extension("json")
    }

    pub(super) fn verify(&self, cancel: &AtomicBool) -> Result<(), String> {
        static VERIFIED: OnceLock<PathBuf> = OnceLock::new();
        if VERIFIED.get() == Some(&self.root) {
            return Ok(());
        }
        if !self.present() {
            return Err(
                "This app has no enrolled Apple Silicon Creative Assistant runtime payload".into(),
            );
        }
        let status = std::process::Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&self.app)
            .output()
            .map_err(|e| format!("Could not verify the assistant runtime's app seal: {e}"))?;
        if !status.status.success() {
            return Err("The app seal around the assistant runtime is invalid".into());
        }
        self.verify_inventory(cancel)?;
        let _ = VERIFIED.set(self.root.clone());
        Ok(())
    }

    fn verify_inventory(&self, cancel: &AtomicBool) -> Result<(), String> {
        let mut bytes = Vec::new();
        File::open(self.manifest())
            .map_err(|e| e.to_string())?
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err("Assistant runtime manifest exceeds its size budget".into());
        }
        let inventory: Inventory = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if inventory.version != 1
            || inventory.platform != "macos-arm64"
            || inventory.entries.len() > ENTRY_LIMIT
            || self.root.canonicalize().ok().as_ref() != Some(&self.root)
        {
            return Err("Assistant runtime manifest or location is invalid".into());
        }
        let mut entries = BTreeMap::new();
        let mut total = 0u64;
        for entry in inventory.entries {
            let path = PathBuf::from(&entry.path);
            let normal = path
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
            let prefix = path
                .components()
                .next()
                .and_then(|part| part.as_os_str().to_str());
            if !normal
                || !matches!(prefix, Some("python" | "ollama" | "notices"))
                || entry.sha256.len() != 64
                || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                || entries.insert(path, (entry.bytes, entry.sha256)).is_some()
            {
                return Err("Assistant runtime inventory has an invalid or duplicate path".into());
            }
            total = total
                .checked_add(entry.bytes)
                .filter(|bytes| *bytes <= SIZE_LIMIT)
                .ok_or("Assistant runtime exceeds its size budget")?;
        }
        if ![PYTHON, OLLAMA].iter().all(|path| {
            entries
                .get(Path::new(path))
                .is_some_and(|(bytes, _)| *bytes > 0)
        }) {
            return Err("Assistant runtime inventory does not enroll both executables".into());
        }
        let mut pending = vec![self.root.clone()];
        let mut visited = 0usize;
        while let Some(directory) = pending.pop() {
            for item in fs::read_dir(directory).map_err(|e| e.to_string())? {
                if cancel.load(Ordering::Acquire) {
                    return Err("Assistant runtime verification cancelled".into());
                }
                visited += 1;
                if visited > ENTRY_LIMIT * 2 {
                    return Err("Assistant runtime tree exceeds its bounds".into());
                }
                let item = item.map_err(|e| e.to_string())?;
                let kind = item.file_type().map_err(|e| e.to_string())?;
                let path = item.path();
                if kind.is_dir() {
                    pending.push(path);
                } else if kind.is_file() {
                    let relative = path.strip_prefix(&self.root).map_err(|e| e.to_string())?;
                    let (size, digest) = entries
                        .remove(relative)
                        .ok_or("Unlisted file in assistant runtime payload")?;
                    let mut file = File::open(path).map_err(|e| e.to_string())?;
                    if file.metadata().map_err(|e| e.to_string())?.len() != size {
                        return Err("Assistant runtime file size differs from its inventory".into());
                    }
                    crate::model_library::verify_reader_digest(&mut file, size, &digest, cancel)?;
                } else {
                    return Err("Assistant runtime payload has a link or unsupported entry".into());
                }
            }
        }
        if !entries.is_empty() {
            return Err("Some enrolled assistant runtime files are missing".into());
        }
        Ok(())
    }
}
