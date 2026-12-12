//! TEST-ONLY native Velopack install/update/uninstall acceptance fixture.
//! The production updater never accepts a local/custom feed. This example does
//! so explicitly to qualify two private versions without changing public feeds.
use aetherflow_headless::{particle_bake::sha256, software_update};
use serde_json::json;
use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use velopack::{
    sources::{FileSource, NoneSource},
    UpdateCheck, UpdateManager,
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn file_digest(path: &Path) -> Result<(u64, String), String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > 512 * 1024 * 1024
    {
        return Err("Fixture checksum input is not a bounded regular file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(512 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != metadata.len() {
        return Err("Fixture checksum input changed".into());
    }
    Ok((metadata.len(), hex(&sha256(&bytes))))
}
fn write_receipt(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut output, value).map_err(|e| e.to_string())?;
    output.write_all(b"\n").map_err(|e| e.to_string())?;
    output.sync_all().map_err(|e| e.to_string())
}
fn run() -> Result<(), String> {
    software_update::bootstrap();
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let arg = |name: &str| {
        args.windows(2)
            .find(|pair| pair[0] == name)
            .map(|pair| pair[1].clone())
    };
    let manager = UpdateManager::new(NoneSource {}, None, None).map_err(|e| e.to_string())?;
    if manager.get_app_id() != software_update::APP_ID {
        return Err("Unexpected fixture app identity".into());
    }
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let executable_directory = executable
        .parent()
        .ok_or("Missing fixture executable parent")?;
    #[cfg(target_os = "macos")]
    let marker = executable_directory
        .parent()
        .ok_or("Missing fixture Contents directory")?
        .join("Resources/acceptance-version.txt");
    #[cfg(not(target_os = "macos"))]
    let marker = executable_directory.join("acceptance-version.txt");
    let marker_text = fs::read_to_string(&marker).map_err(|e| e.to_string())?;
    let mut receipt = json!({"fixture":"Velopack two-version lifecycle; no GPU or production custom feed", "pid":std::process::id(),
        "app_id":manager.get_app_id(), "installed_version":manager.get_current_version_as_string(),
        "executable":executable, "executable_sha256":file_digest(&executable)?.1,
        "marker":marker_text.trim(), "marker_sha256":file_digest(&marker)?.1});
    for (name, key) in [
        ("--model-sentinel", "model_sentinel"),
        ("--preference-sentinel", "preference_sentinel"),
    ] {
        if let Some(path) = arg(name) {
            let path = PathBuf::from(path);
            receipt[key] = json!({"path":path,"sha256":file_digest(&path)?.1});
        }
    }
    if let Some(feed) = arg("--update-from") {
        let receipt_path =
            PathBuf::from(arg("--receipt").ok_or("--receipt is required for fixture update")?);
        let restart_receipt = arg("--restart-receipt").ok_or("--restart-receipt is required")?;
        let source = FileSource::new(PathBuf::from(feed));
        let updater = UpdateManager::new(source.clone(), None, None).map_err(|e| e.to_string())?;
        let info = match updater.check_for_updates().map_err(|e| e.to_string())? {
            UpdateCheck::UpdateAvailable(info) => info,
            _ => return Err("Fixture has no newer available version".into()),
        };
        let asset = &info.TargetFullRelease;
        if info.IsDowngrade
            || asset.PackageId != software_update::APP_ID
            || asset.SHA256.len() != 64
            || Path::new(&asset.FileName).components().count() != 1
            || !asset.FileName.ends_with("-full.nupkg")
        {
            return Err("Fixture update identity/version/hash refused".into());
        }
        let locator = velopack::locator::auto_locate_app_manifest(
            velopack::locator::LocationContext::FromCurrentExe,
        )
        .map_err(|e| e.to_string())?;
        #[cfg(target_os = "windows")]
        {
            use velopack::sources::UpdateSource;
            // Exercise the exact production cache transaction, including its
            // refusal to rewrite the installed Update.exe during a download.
            software_update::cache_full_package(&locator.get_packages_dir(), asset, |path| {
                source
                    .download_release_entry(asset, path, None)
                    .map_err(|e| e.to_string())
            })?;
        }
        #[cfg(not(target_os = "windows"))]
        updater
            .download_updates(&info, None)
            .map_err(|e| e.to_string())?;
        let cached = locator.get_packages_dir().join(&asset.FileName);
        let (bytes, hash) = file_digest(&cached)?;
        if bytes != asset.Size || !hash.eq_ignore_ascii_case(&asset.SHA256) {
            return Err("Fixture cached package differs from full SHA-256/size".into());
        }
        let mut restart_args = vec![OsString::from("--probe"), restart_receipt];
        for name in ["--model-sentinel", "--preference-sentinel"] {
            if let Some(path) = arg(name) {
                restart_args.extend([OsString::from(name), path]);
            }
        }
        receipt["stage"] = json!("downloaded and verified; arming wait-for-current-process");
        receipt["target_version"] = json!(asset.Version);
        receipt["package_sha256"] = json!(hash);
        write_receipt(&receipt_path, &receipt)?;
        // This fixture has no authored documents/jobs. Return from main normally
        // after arming; never use the SDK's immediate process-exit convenience.
        updater
            .wait_exit_then_apply_updates(asset, true, true, restart_args)
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    let output = arg("--probe").map(PathBuf::from).unwrap_or_else(|| {
        std::env::temp_dir().join(format!("afs-velopack-startup-{}.json", std::process::id()))
    });
    receipt["stage"] = json!("probe");
    write_receipt(&output, &receipt)?;
    println!("{}", receipt);
    Ok(())
}
fn main() -> Result<(), String> {
    run()
}
