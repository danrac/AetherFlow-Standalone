use aetherflow_headless::plugin_api::{self, MANIFEST_FILE};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

static GPU_REGISTRY_LOCK: Mutex<()> = Mutex::new(());

pub struct GpuRegistry {
    root: PathBuf,
    empty: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

impl GpuRegistry {
    pub fn new(ids: &[&str]) -> Self {
        let guard = GPU_REGISTRY_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before UNIX epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-gpu-test-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&root).expect("create isolated GPU package root");
        let empty = root.join("empty");
        fs::create_dir(&empty).expect("create empty GPU package root");

        for (index, id) in ids.iter().enumerate() {
            let source = fs::read_dir(&source_root)
                .expect("read example plugins")
                .map(|entry| entry.expect("read plugin entry").path())
                .find(|directory| {
                    fs::read(directory.join(MANIFEST_FILE))
                        .ok()
                        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                        .is_some_and(|manifest| {
                            manifest["id"].as_str() == Some(id)
                                && manifest["gpu"]["shaderPath"].as_str().is_some()
                        })
                })
                .unwrap_or_else(|| panic!("missing GPU package {id}"));
            let manifest_path = source.join(MANIFEST_FILE);
            let manifest_bytes = fs::read(&manifest_path).expect("read GPU package manifest");
            let manifest: Value =
                serde_json::from_slice(&manifest_bytes).expect("parse GPU package manifest");
            let shader_path = PathBuf::from(
                manifest["gpu"]["shaderPath"]
                    .as_str()
                    .expect("GPU shader path"),
            );
            let destination = root.join(format!("package-{index}"));
            fs::create_dir(&destination).expect("create isolated GPU package directory");
            fs::copy(manifest_path, destination.join(MANIFEST_FILE))
                .expect("copy GPU package manifest");
            let shader_destination = destination.join(&shader_path);
            fs::create_dir_all(shader_destination.parent().unwrap())
                .expect("create isolated shader directory");
            fs::copy(source.join(&shader_path), shader_destination).expect("copy GPU shader");
        }

        Self {
            root,
            empty,
            _guard: guard,
        }
    }

    pub fn enable(&self, ids: &[&str]) {
        plugin_api::configure_external_effects(
            &self.root,
            ids.iter()
                .map(|id| (*id).to_owned())
                .collect::<BTreeSet<_>>(),
        )
        .expect("configure isolated GPU packages");
    }

    #[allow(
        dead_code,
        reason = "Shared integration-test support; not every consuming harness disables packages"
    )]
    pub fn disable(&self) {
        plugin_api::configure_external_effects(&self.empty, BTreeSet::new())
            .expect("disable isolated GPU packages");
    }
}

impl Drop for GpuRegistry {
    fn drop(&mut self) {
        let _ = plugin_api::configure_external_effects(&self.empty, BTreeSet::new());
        let _ = fs::remove_dir_all(&self.root);
    }
}
