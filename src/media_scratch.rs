//! Optional location for disposable media staging. Never reroute a configured
//! but unavailable volume to the system disk, and never relocate final output.
use std::{
    path::{Path, PathBuf},
    sync::RwLock,
};

static ROOT: RwLock<Option<PathBuf>> = RwLock::new(None);
const RESERVE: u64 = 1024 * 1024 * 1024;

pub fn configure(folder: Option<PathBuf>) {
    *ROOT.write().unwrap_or_else(|e| e.into_inner()) = folder;
}

fn failure(message: impl AsRef<str>) -> crate::Error {
    crate::error(
        "SCRATCH_DISK_UNAVAILABLE",
        "preferences.scratchDisk",
        message.as_ref(),
    )
}

pub fn free_bytes(folder: &Path) -> crate::Result<u64> {
    if !folder.is_dir() {
        return Err(failure("The scratch folder is unavailable. Reconnect the drive or change Preferences → Disk & Cache."));
    }
    platform_free_bytes(folder)
}

#[cfg(unix)]
fn platform_free_bytes(folder: &Path) -> crate::Result<u64> {
    crate::model_library::available_bytes(folder).map_err(|e| {
        failure(
            e.replace("backup folder", "scratch folder")
                .replace("backup space", "scratch space"),
        )
    })
}

#[cfg(windows)]
fn platform_free_bytes(folder: &Path) -> crate::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            root: *const u16,
            free: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }
    let mut wide: Vec<u16> = folder.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(failure("Invalid scratch folder path."));
    }
    wide.push(0);
    let mut free = 0u64;
    // SAFETY: null-terminated path and writable free-space output; other outputs are optional.
    if unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(failure(std::io::Error::last_os_error().to_string()));
    }
    Ok(free)
}

#[cfg(not(any(unix, windows)))]
fn platform_free_bytes(_folder: &Path) -> crate::Result<u64> {
    Err(failure(
        "Scratch free-space checks are unsupported on this platform.",
    ))
}

pub fn validate(folder: &Path) -> crate::Result<u64> {
    let free = free_bytes(folder)?;
    let path = folder.join(format!(".aetherflow-write-test-{}", uuid::Uuid::new_v4()));
    let probe = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| failure(format!("The scratch folder is not writable: {e}")))?;
    drop(probe);
    std::fs::remove_file(path).map_err(|e| {
        failure(format!(
            "Could not remove the scratch folder write test: {e}"
        ))
    })?;
    Ok(free)
}

fn admit(folder: &Path, required: u64, free: u64) -> crate::Result<()> {
    if free < RESERVE.saturating_add(required) {
        return Err(failure(format!("Not enough space on the scratch disk ({}). AetherFlow leaves 1 GiB free. Free space or choose another folder in Preferences → Disk & Cache.", folder.display())));
    }
    Ok(())
}

fn resolve(selected: Option<&Path>, required: u64) -> crate::Result<PathBuf> {
    let Some(folder) = selected else {
        return Ok(std::env::temp_dir());
    };
    if !folder.is_absolute() {
        return Err(failure(
            "Choose an absolute scratch folder in Preferences → Disk & Cache.",
        ));
    }
    // Do not create a missing parent: an unmounted external volume must not
    // be silently replaced with an identically named folder on another disk.
    let free = free_bytes(folder)?;
    admit(folder, required, free)?;
    let folder = folder.canonicalize().map_err(|e| failure(e.to_string()))?;
    let owned = folder.join("AetherFlow Scratch");
    match std::fs::create_dir(&owned) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(failure(format!("The scratch folder is not writable: {e}"))),
    }
    if !std::fs::symlink_metadata(&owned).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
        return Err(failure(
            "AetherFlow Scratch must be a real directory on the selected disk.",
        ));
    }
    Ok(owned)
}

pub(crate) fn directory(required: u64) -> crate::Result<PathBuf> {
    let selected = ROOT.read().unwrap_or_else(|e| e.into_inner()).clone();
    resolve(selected.as_deref(), required)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_scratch_refuses_missing_or_full_volume_without_rerouting() {
        let base = std::env::temp_dir().join(format!("afs-scratch-test-{}", uuid::Uuid::new_v4()));
        assert_eq!(
            resolve(Some(&base), 0).unwrap_err().code,
            "SCRATCH_DISK_UNAVAILABLE"
        );
        assert!(!base.exists());
        assert!(admit(&base, 1, RESERVE).is_err());
        assert!(admit(&base, 1, RESERVE + 1).is_ok());
        assert_eq!(resolve(None, 0).unwrap(), std::env::temp_dir());
    }

    #[test]
    fn preferences_scratch_uses_only_its_own_subfolder() {
        let base = std::env::temp_dir().join(format!("afs-scratch-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();
        validate(&base).unwrap();
        assert!(std::fs::read_dir(&base).unwrap().next().is_none());
        let root = resolve(Some(&base), 8).unwrap();
        assert_eq!(
            root,
            base.canonicalize().unwrap().join("AetherFlow Scratch")
        );
        assert!(root.is_dir());
        std::fs::remove_dir(root).unwrap();
        std::fs::remove_dir(base).unwrap();
    }

    #[test]
    #[ignore = "requires host FFmpeg and runs a real media decode with process-wide scratch configuration"]
    fn preferences_scratch_routes_real_video_and_refuses_missing_disk() {
        let base =
            std::env::temp_dir().join(format!("afs-scratch-decode-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                configure(None);
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(base.clone());
        let clip = base.join("fixture.mp4");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=64x48:rate=24:duration=0.5",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(status.success());
        let destination = base.join("selected disk");
        std::fs::create_dir(&destination).unwrap();
        configure(Some(destination.clone()));
        let t = crate::document::Time::new(0, 1).unwrap();
        assert!(crate::media::decode_gpu_video_source(&clip, t).is_ok());
        let owned = destination.join("AetherFlow Scratch");
        assert!(owned.is_dir());
        assert!(std::fs::read_dir(&owned).unwrap().next().is_none());
        assert!(clip.is_file());

        let unavailable = base.join("unmounted disk");
        std::fs::rename(destination, &unavailable).unwrap();
        let next = crate::document::Time::new(1, 8).unwrap();
        let result = crate::media::decode_gpu_video_source(&clip, next);
        assert!(matches!(result, Err(e) if e.code == "SCRATCH_DISK_UNAVAILABLE"));
        assert!(!base.join("selected disk").exists());
    }
}
