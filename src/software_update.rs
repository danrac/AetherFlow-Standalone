//! Explicit, SDK-managed application updates. Models/settings remain external.
//! Checks and downloads run on an owned worker; applying only arms Velopack's
//! wait-for-current-process mode. Studio must then close through its normal guards.
use std::{
    ffi::OsString,
    path::PathBuf,
    str::FromStr,
    sync::{mpsc, Arc, Mutex},
    thread::{self, JoinHandle},
};
use velopack::{
    sources::HttpSource, HttpOptions, UpdateCheck, UpdateInfo, UpdateManager, UpdateOptions,
};

pub const APP_ID: &str = "AetherFlowStudio";
pub const RELEASE_URL: &str = "https://github.com/danrac/AetherFlow-Standalone/releases";
const PREVIEW_FEED: &str =
    "https://github.com/danrac/AetherFlow-Standalone/releases/download/updates-preview";
const STABLE_FEED: &str =
    "https://github.com/danrac/AetherFlow-Standalone/releases/download/updates-stable";
const CHECK_TIMEOUT_MS: u64 = 15_000;
const DOWNLOAD_TIMEOUT_MS: u64 = 1_200_000;
const MAX_PACKAGE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Must be called before creating Studio. Startup never automatically applies
/// a previously downloaded package; the explicit guarded install action owns it.
pub fn bootstrap() {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        velopack::VelopackApp::build()
            .set_auto_apply_on_startup(false)
            .run();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    ReadyToRestart,
    WaitingForExit,
    Unavailable,
    Error,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub state: UpdateState,
    pub current_version: String,
    pub available_version: Option<String>,
    pub progress_percent: u8,
    pub detail: String,
    pub release_url: String,
    pub requires_bootstrap: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExitGuards {
    pub unsaved_changes: bool,
    pub active_jobs: bool,
}

#[derive(Clone, Debug)]
struct Failure {
    detail: String,
    bootstrap: bool,
}
impl From<String> for Failure {
    fn from(detail: String) -> Self {
        Self {
            detail,
            bootstrap: false,
        }
    }
}
type Outcome<T> = Result<T, Failure>;
enum Checked {
    Current(String),
    Available { current: String, version: String },
}
trait Backend: Send {
    fn check(&mut self) -> Outcome<Checked>;
    fn download(&mut self, progress: &mut dyn FnMut(u8)) -> Outcome<()>;
    fn arm(&mut self, restart_args: Vec<OsString>) -> Outcome<()>;
}

/// Lifecycle owner for update work. A check never downloads, and a download
/// never arms the updater. Only arm_install_after_exit can request installation.
pub struct SoftwareUpdater {
    snapshot: Arc<Mutex<Snapshot>>,
    backend: Arc<Mutex<Box<dyn Backend>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    worker: Option<JoinHandle<()>>,
}

impl SoftwareUpdater {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self::with_backend(Box::new(SdkBackend::default()), wake)
    }
    fn with_backend(backend: Box<dyn Backend>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(Snapshot {
                state: UpdateState::Idle,
                current_version: include_str!("../APP_VERSION").trim().into(),
                available_version: None,
                progress_percent: 0,
                detail: String::new(),
                release_url: RELEASE_URL.into(),
                requires_bootstrap: false,
            })),
            backend: Arc::new(Mutex::new(backend)),
            wake,
            worker: None,
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    pub fn is_busy(&self) -> bool {
        matches!(
            self.snapshot().state,
            UpdateState::Checking | UpdateState::Downloading | UpdateState::WaitingForExit
        )
    }
    fn reap(&mut self) -> Result<(), String> {
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.is_finished())
        {
            self.worker
                .take()
                .expect("finished worker")
                .join()
                .map_err(|_| "Software update worker stopped")?;
        }
        if self.worker.is_some() {
            return Err("A software update operation is already running".into());
        }
        Ok(())
    }
    pub fn check_async(&mut self) -> Result<(), String> {
        self.reap()?;
        if matches!(
            self.snapshot().state,
            UpdateState::ReadyToRestart | UpdateState::WaitingForExit
        ) {
            return Err("A downloaded update is waiting to restart".into());
        }
        {
            let mut state = self
                .snapshot
                .lock()
                .map_err(|_| "Update state unavailable")?;
            state.state = UpdateState::Checking;
            state.detail = "Checking for updates".into();
            state.requires_bootstrap = false;
            state.available_version = None;
        }
        self.spawn(false);
        Ok(())
    }
    pub fn download_async(&mut self) -> Result<(), String> {
        self.reap()?;
        {
            let mut state = self
                .snapshot
                .lock()
                .map_err(|_| "Update state unavailable")?;
            if state.state != UpdateState::Available {
                return Err("Check for an available update before downloading".into());
            }
            state.state = UpdateState::Downloading;
            state.progress_percent = 0;
            state.detail = "Downloading and verifying update".into();
        }
        self.spawn(true);
        Ok(())
    }
    fn spawn(&mut self, download: bool) {
        let state = Arc::clone(&self.snapshot);
        let backend = Arc::clone(&self.backend);
        let wake = Arc::clone(&self.wake);
        self.worker = Some(thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || -> Outcome<Option<Checked>> {
                    let mut backend = backend
                        .lock()
                        .map_err(|_| Failure::from("Update backend unavailable".to_string()))?;
                    if download {
                        backend.download(&mut |value| {
                            if let Ok(mut current) = state.lock() {
                                if current.state == UpdateState::Downloading {
                                    current.progress_percent = value.min(100);
                                }
                            }
                            wake();
                        })?;
                        Ok(None)
                    } else {
                        backend.check().map(Some)
                    }
                },
            ))
            .unwrap_or_else(|_| Err(Failure::from("Software update worker stopped".to_string())));
            if let Ok(mut current) = state.lock() {
                match result {
                    Ok(Some(Checked::Current(version))) => {
                        current.state = UpdateState::Current;
                        current.current_version = version;
                        current.detail = "AetherFlow is up to date".into();
                    }
                    Ok(Some(Checked::Available {
                        current: version,
                        version: next,
                    })) => {
                        current.state = UpdateState::Available;
                        current.current_version = version;
                        current.available_version = Some(next);
                        current.detail = "An update is available".into();
                    }
                    Ok(None) => {
                        current.state = UpdateState::ReadyToRestart;
                        current.progress_percent = 100;
                        current.detail = "Update verified and ready to install".into();
                    }
                    Err(error) => {
                        current.state = if error.bootstrap {
                            UpdateState::Unavailable
                        } else {
                            UpdateState::Error
                        };
                        current.requires_bootstrap = error.bootstrap;
                        current.detail = error.detail;
                    }
                }
            }
            wake();
        }));
    }
    /// Call only after Studio has flushed edits and resolved Save/Discard/Cancel
    /// and active-job guards. Success does not exit; request normal window close.
    pub fn arm_install_after_exit(
        &mut self,
        guards: ExitGuards,
        restart_args: Vec<OsString>,
    ) -> Result<(), String> {
        self.reap()?;
        if guards.unsaved_changes {
            return Err("Save or discard unsaved changes before installing the update".into());
        }
        if guards.active_jobs {
            return Err("Finish active jobs before installing the update".into());
        }
        if self.snapshot().state != UpdateState::ReadyToRestart {
            return Err("No verified update is ready to install".into());
        }
        let result = self
            .backend
            .lock()
            .map_err(|_| "Update backend unavailable")?
            .arm(restart_args);
        match result {
            Ok(()) => {
                let mut state = self
                    .snapshot
                    .lock()
                    .map_err(|_| "Update state unavailable")?;
                state.state = UpdateState::WaitingForExit;
                state.detail = "Closing AetherFlow to install and reopen".into();
                Ok(())
            }
            Err(error) => {
                let mut state = self
                    .snapshot
                    .lock()
                    .map_err(|_| "Update state unavailable")?;
                state.detail = error.detail.clone();
                Err(error.detail)
            }
        }
    }
}
impl Drop for SoftwareUpdater {
    fn drop(&mut self) {
        // SDK network calls have no cancellation API. Never hold normal Studio
        // shutdown for a transfer: unfinished in-process threads end with the
        // process. They can only check/download SDK cache bytes, never arm/apply
        // an update. No external helper is spawned until the guarded arm call.
        if let Some(worker) = self.worker.take() {
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Target {
    os: &'static str,
    arch: &'static str,
    channel: &'static str,
    feed: &'static str,
}
fn target_for(os: &str, arch: &str, stable: bool) -> Result<Target, String> {
    let (os, arch, channel) = match (os, arch, stable) {
        ("windows", "x86_64", false) => ("win", "x64", "win-x64-preview"),
        ("windows", "x86_64", true) => ("win", "x64", "win-x64-stable"),
        ("macos", "aarch64", false) => ("osx", "arm64", "osx-arm64-preview"),
        ("macos", "aarch64", true) => ("osx", "arm64", "osx-arm64-stable"),
        _ => return Err("Software updates are not enrolled for this OS/architecture".into()),
    };
    Ok(Target {
        os,
        arch,
        channel,
        feed: if stable { STABLE_FEED } else { PREVIEW_FEED },
    })
}
fn parse_like<T: FromStr>(value: &str, _: &T) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| "Update package version is invalid".into())
}
fn validate_asset<T: FromStr + PartialOrd>(
    asset: &velopack::VelopackAsset,
    current: &T,
    target: Target,
) -> Result<(), String> {
    let remote = parse_like(&asset.Version, current)?;
    if !matches!(
        remote.partial_cmp(current),
        Some(std::cmp::Ordering::Greater)
    ) {
        return Err("Update is not newer than the installed version".into());
    }
    if target.channel.ends_with("-stable")
        && asset.Version.split('+').next().unwrap_or("").contains('-')
    {
        return Err("Prerelease versions cannot enter the stable update channel".into());
    }
    let expected = format!("{APP_ID}-{}-{}-full.nupkg", asset.Version, target.channel);
    if asset.PackageId != APP_ID || asset.Type != "Full" || asset.FileName != expected {
        return Err(
            "Update package identity or platform/channel differs from this application".into(),
        );
    }
    if asset.SHA256.len() != 64
        || !asset.SHA256.bytes().all(|b| b.is_ascii_hexdigit())
        || asset.Size == 0
        || asset.Size > MAX_PACKAGE_BYTES
    {
        return Err("Update package requires a bounded size and SHA-256 digest".into());
    }
    Ok(())
}

/// Cache a full package without touching the installed updater executable.
/// Velopack 1.2.161 download_updates rewrites Update.exe non-atomically on
/// Windows. Its public source API avoids that side effect, so ordinary process
/// shutdown can interrupt network work safely. The installed SDK helper remains
/// the pinned package bootstrap version until the explicit apply operation.
#[doc(hidden)]
#[cfg(any(target_os = "windows", test))]
pub fn cache_full_package(
    directory: &std::path::Path,
    asset: &velopack::VelopackAsset,
    download: impl FnOnce(&std::path::Path) -> Result<(), String>,
) -> Result<(), String> {
    use std::{fs, sync::atomic::AtomicBool};
    // The public acceptance fixture shares this primitive, but it must never
    // turn a malformed package name into a write outside the SDK cache.
    if asset.PackageId != APP_ID
        || asset.Type != "Full"
        || !asset.FileName.ends_with("-full.nupkg")
        || asset
            .FileName
            .bytes()
            .any(|b| !b.is_ascii_alphanumeric() && !b"-_.+".contains(&b))
        || asset.SHA256.len() != 64
        || !asset.SHA256.bytes().all(|b| b.is_ascii_hexdigit())
        || asset.Size == 0
        || asset.Size > MAX_PACKAGE_BYTES
    {
        return Err(
            "Update cache requires a bounded full package identity, name and SHA-256".into(),
        );
    }
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let target = directory.join(&asset.FileName);
    let verify = |path: &std::path::Path| {
        crate::runtime_download::verify_file(
            path,
            asset.Size,
            &asset.SHA256.to_ascii_lowercase(),
            &AtomicBool::new(false),
        )
    };
    match fs::symlink_metadata(&target) {
        Ok(metadata) => {
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err("Update cache target is not a regular package file".into());
            }
            if verify(&target).is_ok() {
                return Ok(());
            }
            // This exact checked cache name belongs to this update. A corrupt
            // prior package is replaceable; it must not poison all later retries.
            fs::remove_file(&target).map_err(|e| e.to_string())?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }
    struct Staged(std::path::PathBuf);
    impl Drop for Staged {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let staged = Staged(directory.join(format!(
        ".aetherflow-update-{}.partial",
        uuid::Uuid::new_v4()
    )));
    download(&staged.0)?;
    verify(&staged.0)?;
    // Publish only a fully verified staged package. If a concurrent destination
    // prevents renaming, reuse it only after the same independent verification.
    if let Err(error) = fs::rename(&staged.0, &target) {
        if verify(&target).is_err() {
            return Err(error.to_string());
        }
    }
    Ok(())
}

#[derive(Default)]
struct SdkBackend {
    check_manager: Option<UpdateManager>,
    download_manager: Option<UpdateManager>,
    target: Option<Target>,
    pending: Option<UpdateInfo>,
    packages_dir: Option<PathBuf>,
}
impl SdkBackend {
    fn verify_cached_package(&self) -> Outcome<()> {
        let asset = &self
            .pending
            .as_ref()
            .ok_or_else(|| Failure::from("No checked update".to_string()))?
            .TargetFullRelease;
        let path = self
            .packages_dir
            .as_ref()
            .ok_or_else(|| Failure::from("Update cache unavailable".to_string()))?
            .join(&asset.FileName);
        crate::runtime_download::verify_file(
            &path,
            asset.Size,
            &asset.SHA256.to_ascii_lowercase(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .map_err(|e| {
            Failure::from(format!(
                "Cached update failed independent SHA-256 verification: {e}"
            ))
        })
    }
    fn initialize(&mut self) -> Outcome<()> {
        if self.check_manager.is_some() {
            return Ok(());
        }
        // No environment/custom feeds and no credentials in a normal build.
        // The release channel is read from the SDK-packaged installed manifest.
        let locator = velopack::locator::auto_locate_app_manifest(velopack::locator::LocationContext::FromCurrentExe)
            .map_err(|_| Failure { detail: "Install the update-enabled AetherFlow package once from GitHub Releases to enable automatic updates. Existing unpackaged apps keep the manual download workflow.".into(), bootstrap: true })?;
        self.packages_dir = Some(locator.get_packages_dir());
        let manifest = locator.get_manifest();
        let stable = manifest.channel.ends_with("-stable");
        let target = target_for(std::env::consts::OS, std::env::consts::ARCH, stable)
            .map_err(Failure::from)?;
        if manifest.id != APP_ID
            || manifest.channel != target.channel
            || manifest.os != target.os
            || manifest.machine_architecture != target.arch
        {
            return Err(Failure::from(
                "Installed updater identity, platform, architecture or channel is not enrolled"
                    .to_string(),
            ));
        }
        let manager = |timeout| {
            UpdateManager::new(
                HttpSource::new_with_options(
                    target.feed,
                    HttpOptions {
                        TimeoutMilliseconds: timeout,
                        ..Default::default()
                    },
                ),
                Some(UpdateOptions {
                    AllowVersionDowngrade: false,
                    ExplicitChannel: Some(target.channel.into()),
                    MaximumDeltasBeforeFallback: -1,
                }),
                None,
            )
            .map_err(|e| Failure::from(format!("Could not initialize software updater: {e}")))
        };
        self.check_manager = Some(manager(CHECK_TIMEOUT_MS)?);
        self.download_manager = Some(manager(DOWNLOAD_TIMEOUT_MS)?);
        self.target = Some(target);
        Ok(())
    }
}
impl Backend for SdkBackend {
    fn check(&mut self) -> Outcome<Checked> {
        self.initialize()?;
        self.pending = None;
        let manager = self.check_manager.as_ref().expect("initialized manager");
        let current = manager.get_current_version();
        match manager
            .check_for_updates()
            .map_err(|e| Failure::from(format!("Update check could not complete: {e}")))?
        {
            UpdateCheck::UpdateAvailable(info) => {
                if info.IsDowngrade {
                    return Err(Failure::from("Update downgrade refused".to_string()));
                }
                validate_asset(
                    &info.TargetFullRelease,
                    &current,
                    self.target.expect("initialized target"),
                )
                .map_err(Failure::from)?;
                if !info.DeltasToTarget.is_empty() {
                    return Err(Failure::from(
                        "Unexpected delta strategy in full-package update".to_string(),
                    ));
                }
                let next = info.TargetFullRelease.Version.clone();
                self.pending = Some(*info);
                Ok(Checked::Available {
                    current: current.to_string(),
                    version: next,
                })
            }
            UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty => {
                Ok(Checked::Current(current.to_string()))
            }
        }
    }
    fn download(&mut self, progress: &mut dyn FnMut(u8)) -> Outcome<()> {
        let manager = self
            .download_manager
            .as_ref()
            .ok_or_else(|| Failure::from("Check for updates first".to_string()))?;
        let pending = self
            .pending
            .as_ref()
            .ok_or_else(|| Failure::from("No checked update is available".to_string()))?;
        validate_asset(
            &pending.TargetFullRelease,
            &manager.get_current_version(),
            self.target.expect("initialized target"),
        )
        .map_err(Failure::from)?;
        let (sender, receiver) = mpsc::channel();
        // SDK checksum/size verification completes before ReadyToRestart. The
        // progress receiver is owned and joined before returning to the UI.
        thread::scope(|scope| {
            let download = scope.spawn(|| -> Result<(), String> {
                #[cfg(target_os = "windows")]
                {
                    use velopack::sources::UpdateSource;
                    let source = HttpSource::new_with_options(
                        self.target.expect("initialized target").feed,
                        HttpOptions {
                            TimeoutMilliseconds: DOWNLOAD_TIMEOUT_MS,
                            ..Default::default()
                        },
                    );
                    let directory = self
                        .packages_dir
                        .as_ref()
                        .ok_or("Update cache unavailable")?;
                    cache_full_package(directory, &pending.TargetFullRelease, |path| {
                        source
                            .download_release_entry(&pending.TargetFullRelease, path, Some(sender))
                            .map_err(|e| e.to_string())
                    })
                }
                #[cfg(not(target_os = "windows"))]
                manager
                    .download_updates(pending, Some(sender))
                    .map_err(|e| e.to_string())
            });
            for value in receiver {
                progress(value.clamp(0, 100) as u8);
            }
            download
                .join()
                .map_err(|_| Failure::from("Update download worker stopped".to_string()))?
                .map_err(|e| Failure::from(format!("Update download or verification failed: {e}")))
        })?;
        self.verify_cached_package()
    }
    fn arm(&mut self, restart_args: Vec<OsString>) -> Outcome<()> {
        self.verify_cached_package()?;
        let manager = self
            .download_manager
            .as_ref()
            .ok_or_else(|| Failure::from("No downloaded update".to_string()))?;
        let pending = self
            .pending
            .as_ref()
            .ok_or_else(|| Failure::from("No downloaded update".to_string()))?;
        validate_asset(
            &pending.TargetFullRelease,
            &manager.get_current_version(),
            self.target.expect("initialized target"),
        )
        .map_err(Failure::from)?;
        manager
            .wait_exit_then_apply_updates(&pending.TargetFullRelease, false, true, restart_args)
            .map_err(|e| Failure::from(format!("Could not prepare update restart: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[derive(Default)]
    struct Calls {
        checks: AtomicUsize,
        downloads: AtomicUsize,
        arms: AtomicUsize,
    }
    struct Fake {
        calls: Arc<Calls>,
        fail_download: bool,
        bootstrap: bool,
    }
    impl Backend for Fake {
        fn check(&mut self) -> Outcome<Checked> {
            self.calls.checks.fetch_add(1, Ordering::SeqCst);
            if self.bootstrap {
                return Err(Failure {
                    detail: "bootstrap required".into(),
                    bootstrap: true,
                });
            }
            Ok(Checked::Available {
                current: "1.2.35".into(),
                version: "1.2.36".into(),
            })
        }
        fn download(&mut self, progress: &mut dyn FnMut(u8)) -> Outcome<()> {
            self.calls.downloads.fetch_add(1, Ordering::SeqCst);
            progress(43);
            if self.fail_download {
                Err(Failure::from("checksum mismatch".to_string()))
            } else {
                Ok(())
            }
        }
        fn arm(&mut self, _: Vec<OsString>) -> Outcome<()> {
            self.calls.arms.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    fn updater(fail_download: bool, bootstrap: bool) -> (SoftwareUpdater, Arc<Calls>) {
        let calls = Arc::new(Calls::default());
        (
            SoftwareUpdater::with_backend(
                Box::new(Fake {
                    calls: Arc::clone(&calls),
                    fail_download,
                    bootstrap,
                }),
                Arc::new(|| {}),
            ),
            calls,
        )
    }
    fn finish(updater: &mut SoftwareUpdater) {
        if let Some(worker) = updater.worker.take() {
            worker.join().unwrap();
        }
    }
    #[test]
    fn launch_check_never_downloads_or_applies_and_download_requires_explicit_request() {
        let (mut updater, calls) = updater(false, false);
        assert!(updater.download_async().is_err());
        updater.check_async().unwrap();
        finish(&mut updater);
        assert_eq!(updater.snapshot().state, UpdateState::Available);
        assert_eq!(calls.checks.load(Ordering::SeqCst), 1);
        assert_eq!(calls.downloads.load(Ordering::SeqCst), 0);
        assert_eq!(calls.arms.load(Ordering::SeqCst), 0);
        updater.download_async().unwrap();
        finish(&mut updater);
        assert_eq!(updater.snapshot().state, UpdateState::ReadyToRestart);
        assert_eq!(updater.snapshot().progress_percent, 100);
        assert_eq!(calls.downloads.load(Ordering::SeqCst), 1);
        assert_eq!(calls.arms.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn unsaved_and_job_guards_prevent_arming_even_after_verified_download() {
        let (mut updater, calls) = updater(false, false);
        updater.check_async().unwrap();
        finish(&mut updater);
        assert!(updater
            .arm_install_after_exit(ExitGuards::default(), vec![])
            .is_err());
        updater.download_async().unwrap();
        finish(&mut updater);
        for guards in [
            ExitGuards {
                unsaved_changes: true,
                active_jobs: false,
            },
            ExitGuards {
                unsaved_changes: false,
                active_jobs: true,
            },
        ] {
            assert!(updater.arm_install_after_exit(guards, vec![]).is_err());
            assert_eq!(updater.snapshot().state, UpdateState::ReadyToRestart);
        }
        assert_eq!(calls.arms.load(Ordering::SeqCst), 0);
        updater
            .arm_install_after_exit(ExitGuards::default(), vec![])
            .unwrap();
        assert_eq!(updater.snapshot().state, UpdateState::WaitingForExit);
        assert_eq!(calls.arms.load(Ordering::SeqCst), 1);
        assert!(updater
            .arm_install_after_exit(ExitGuards::default(), vec![])
            .is_err());
        assert_eq!(calls.arms.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn failed_verification_never_becomes_ready_or_applies() {
        let (mut updater, calls) = updater(true, false);
        updater.check_async().unwrap();
        finish(&mut updater);
        updater.download_async().unwrap();
        finish(&mut updater);
        assert_eq!(updater.snapshot().state, UpdateState::Error);
        assert!(updater.snapshot().detail.contains("checksum"));
        assert!(updater
            .arm_install_after_exit(ExitGuards::default(), vec![])
            .is_err());
        assert_eq!(calls.arms.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn unpackaged_install_reports_bootstrap_and_never_downloads() {
        let (mut updater, calls) = updater(false, true);
        updater.check_async().unwrap();
        finish(&mut updater);
        let state = updater.snapshot();
        assert_eq!(state.state, UpdateState::Unavailable);
        assert!(state.requires_bootstrap);
        assert_eq!(state.release_url, RELEASE_URL);
        assert!(updater.download_async().is_err());
        assert_eq!(calls.downloads.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn controller_drop_does_not_wait_for_network_or_arm_any_update() {
        struct Blocking {
            entered: mpsc::Sender<()>,
            resume: mpsc::Receiver<()>,
        }
        impl Backend for Blocking {
            fn check(&mut self) -> Outcome<Checked> {
                self.entered.send(()).unwrap();
                self.resume.recv().unwrap();
                Ok(Checked::Current("1.2.35".into()))
            }
            fn download(&mut self, _: &mut dyn FnMut(u8)) -> Outcome<()> {
                panic!("not requested")
            }
            fn arm(&mut self, _: Vec<OsString>) -> Outcome<()> {
                panic!("not requested")
            }
        }
        let (entered_tx, entered) = mpsc::channel();
        let (resume, resume_rx) = mpsc::channel();
        let mut updater = SoftwareUpdater::with_backend(
            Box::new(Blocking {
                entered: entered_tx,
                resume: resume_rx,
            }),
            Arc::new(|| {}),
        );
        updater.check_async().unwrap();
        entered.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(updater.check_async().is_err());
        let (dropped_tx, dropped) = mpsc::channel();
        let owner = thread::spawn(move || {
            drop(updater);
            dropped_tx.send(()).unwrap();
        });
        // The real worker is still blocked, but dropping the UI owner must
        // finish promptly. This worker never has permission to arm/apply.
        dropped.recv_timeout(Duration::from_secs(2)).unwrap();
        owner.join().unwrap();
        resume.send(()).unwrap();
    }
    #[test]
    fn dropping_during_sdk_download_is_prompt_and_cannot_arm_restart() {
        struct DownloadBlock {
            entered: mpsc::Sender<()>,
            resume: mpsc::Receiver<()>,
            completed: mpsc::Sender<()>,
            arms: Arc<AtomicUsize>,
        }
        impl Backend for DownloadBlock {
            fn check(&mut self) -> Outcome<Checked> {
                Ok(Checked::Available {
                    current: "1.2.35".into(),
                    version: "1.2.36".into(),
                })
            }
            fn download(&mut self, _: &mut dyn FnMut(u8)) -> Outcome<()> {
                self.entered.send(()).unwrap();
                self.resume.recv().unwrap();
                self.completed.send(()).unwrap();
                Ok(())
            }
            fn arm(&mut self, _: Vec<OsString>) -> Outcome<()> {
                self.arms.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }
        let (entered_tx, entered) = mpsc::channel();
        let (resume, resume_rx) = mpsc::channel();
        let (completed_tx, completed) = mpsc::channel();
        let arms = Arc::new(AtomicUsize::new(0));
        let mut updater = SoftwareUpdater::with_backend(
            Box::new(DownloadBlock {
                entered: entered_tx,
                resume: resume_rx,
                completed: completed_tx,
                arms: Arc::clone(&arms),
            }),
            Arc::new(|| {}),
        );
        updater.check_async().unwrap();
        finish(&mut updater);
        updater.download_async().unwrap();
        entered.recv_timeout(Duration::from_secs(2)).unwrap();
        let (dropped_tx, dropped) = mpsc::channel();
        let owner = thread::spawn(move || {
            drop(updater);
            dropped_tx.send(()).unwrap();
        });
        dropped.recv_timeout(Duration::from_secs(1)).unwrap();
        owner.join().unwrap();
        assert_eq!(arms.load(Ordering::SeqCst), 0);
        resume.send(()).unwrap();
        completed.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(arms.load(Ordering::SeqCst), 0);
    }
    fn asset() -> velopack::VelopackAsset {
        velopack::VelopackAsset {
            PackageId: APP_ID.into(),
            Version: "1.2.36".into(),
            Type: "Full".into(),
            FileName: format!("{APP_ID}-1.2.36-win-x64-preview-full.nupkg"),
            SHA256: "a".repeat(64),
            Size: 200,
            ..Default::default()
        }
    }
    #[test]
    fn identity_architecture_channel_sha256_and_downgrade_are_independently_required() {
        let target = target_for("windows", "x86_64", false).unwrap();
        // Use the SDK's actual semantic version parser, including prereleases,
        // without creating an installed app or making any network requests.
        let root =
            std::env::temp_dir().join(format!("afs-update-version-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let config = velopack::locator::VelopackLocatorConfig {
            ManifestPath: root.join("sq.version"),
            ..Default::default()
        };
        let write_version = |version: &str| {
            // The pinned SDK requires mainExe when parsing Windows manifests.
            std::fs::write(&config.ManifestPath, format!("<package><metadata><id>{APP_ID}</id><version>{version}</version><mainExe>aetherflow-studio.exe</mainExe></metadata></package>")).unwrap()
        };
        write_version("1.2.35");
        let current = config.load_manifest().unwrap().version;
        write_version("1.2.36");
        let same = config.load_manifest().unwrap().version;
        write_version("1.2.37");
        let newer = config.load_manifest().unwrap().version;
        assert!(validate_asset(&asset(), &current, target).is_ok());
        assert!(validate_asset(&asset(), &same, target).is_err());
        assert!(validate_asset(&asset(), &newer, target).is_err());
        for variant in 0..6 {
            let mut bad = asset();
            match variant {
                0 => bad.PackageId = "OtherApp".into(),
                1 => bad.FileName = "../update.nupkg".into(),
                2 => bad.FileName = format!("{APP_ID}-1.2.36-osx-arm64-preview-full.nupkg"),
                3 => bad.SHA256.clear(),
                4 => bad.Size = MAX_PACKAGE_BYTES + 1,
                _ => bad.Type = "Delta".into(),
            }
            assert!(validate_asset(&bad, &current, target).is_err());
        }
        let mut prerelease = asset();
        prerelease.Version = "1.2.37-preview.1".into();
        prerelease.FileName = format!("{APP_ID}-{}-win-x64-stable-full.nupkg", prerelease.Version);
        assert!(validate_asset(
            &prerelease,
            &current,
            target_for("windows", "x86_64", true).unwrap()
        )
        .unwrap_err()
        .contains("Prerelease"));
        assert!(target_for("windows", "aarch64", false).is_err());
        assert!(target_for("linux", "x86_64", false).is_err());
        assert!(validate_asset(
            &asset(),
            &current,
            target_for("windows", "x86_64", true).unwrap()
        )
        .is_err());
        assert_eq!(target.feed, PREVIEW_FEED);
        assert_eq!(
            target_for("macos", "aarch64", true).unwrap().feed,
            STABLE_FEED
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn corrupt_or_changed_existing_sdk_cache_is_not_trusted() {
        let root = std::env::temp_dir().join(format!(
            "afs-update-cache-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir(&root).unwrap();
        let mut target = asset();
        target.Size = 3;
        target.SHA256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into();
        let path = root.join(&target.FileName);
        std::fs::write(&path, b"abc").unwrap();
        let backend = SdkBackend {
            packages_dir: Some(root.clone()),
            pending: Some(UpdateInfo {
                TargetFullRelease: target,
                ..Default::default()
            }),
            ..Default::default()
        };
        backend.verify_cached_package().unwrap();
        std::fs::write(&path, b"bad").unwrap();
        assert!(backend.verify_cached_package().is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn windows_cache_download_interruption_preserves_helper_and_retry_repairs_cache() {
        use velopack::sources::{FileSource, UpdateSource};
        let root =
            std::env::temp_dir().join(format!("afs-update-safe-cache-{}", uuid::Uuid::new_v4()));
        let packages = root.join("packages");
        let feed = root.join("feed");
        std::fs::create_dir_all(&feed).unwrap();
        let helper = root.join("Update.exe");
        std::fs::write(&helper, b"installed pinned SDK helper").unwrap();
        let mut asset = asset();
        asset.Size = 3;
        asset.SHA256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into();
        let target = packages.join(&asset.FileName);
        // Ordinary quit can stop here: only an unpublished unique cache file
        // has been written. No SDK helper extraction occurs in this path.
        assert!(cache_full_package(&packages, &asset, |path| {
            std::fs::write(path, b"a").unwrap();
            assert!(!target.exists());
            assert_eq!(
                std::fs::read(&helper).unwrap(),
                b"installed pinned SDK helper"
            );
            Err("interrupted download".into())
        })
        .is_err());
        assert!(!target.exists());
        assert_eq!(std::fs::read_dir(&packages).unwrap().count(), 0);
        assert!(cache_full_package(&packages, &asset, |path| {
            std::fs::write(path, b"bad").unwrap();
            Ok(())
        })
        .is_err());
        assert!(!target.exists(), "bad digest must never publish a package");
        // A damaged finalized cache from an earlier run must not prevent a
        // fresh source download, unlike SDK download_updates's exists shortcut.
        std::fs::write(&target, b"bad").unwrap();
        std::fs::write(feed.join(&asset.FileName), b"abc").unwrap();
        let source = FileSource::new(feed);
        cache_full_package(&packages, &asset, |path| {
            source
                .download_release_entry(&asset, path, None)
                .map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"abc");
        assert_eq!(
            std::fs::read(&helper).unwrap(),
            b"installed pinned SDK helper"
        );
        cache_full_package(&packages, &asset, |_| {
            panic!("verified cache should be reused")
        })
        .unwrap();
        assert_eq!(std::fs::read_dir(&packages).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
