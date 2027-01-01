//! Per-user application paths, with an explicit isolated profile for local-test builds.
use std::path::{Component, Path, PathBuf};

const PROFILE_MARKER: &str = ".aetherflow-local-test-profile";
const PROFILE_MARKER_CONTENTS: &[u8] = b"AetherFlow local test profile v1\n";

/// Resolve an app-owned storage path under the opt-in local test profile.
/// The profile root is supplied by the developer/test launcher; normal builds
/// do not set it and continue using platform paths.
pub fn local_test_path(area: &str) -> Option<PathBuf> {
    let root = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE")?;
    let root = validate_root(Path::new(&root)).ok()?;
    profile_path(&root, area)
}

/// Fail closed when an explicitly configured test profile is missing, unmarked,
/// relative, or redirected through a symlink.
pub fn validate_startup() -> Result<(), String> {
    let Some(root) = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE") else {
        return Ok(());
    };
    validate_root(Path::new(&root)).map(|_| ())
}

/// Windows canonicalization adds a verbatim prefix even to an ordinary drive
/// path. Check existing directories for redirection before creating any missing
/// children and again when resolving the directory for use.
#[cfg(windows)]
pub(crate) fn check_directory_chain(root: &Path) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    if !root.is_absolute()
        || root
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("Application directory must be absolute and normalized".into());
    }
    for ancestor in root.ancestors() {
        let metadata = match std::fs::symlink_metadata(ancestor) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.to_string()),
        };
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("Application directory cannot contain links or junctions".into());
        }
    }
    Ok(())
}

pub(crate) fn validate_root(root: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    check_directory_chain(root)?;
    #[cfg(not(windows))]
    if !root.is_absolute() || root.components().any(|part| part == Component::ParentDir) {
        return Err("local test profile must be an absolute normalized path".into());
    }
    let canonical = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve local test profile: {error}"))?;
    #[cfg(not(windows))]
    if canonical != root {
        return Err("local test profile must not contain symlinked path components".into());
    }
    let marker = std::fs::read(canonical.join(PROFILE_MARKER))
        .map_err(|error| format!("local test profile marker is unavailable: {error}"))?;
    if marker != PROFILE_MARKER_CONTENTS {
        return Err("local test profile marker is invalid".into());
    }
    Ok(canonical)
}

fn profile_path(root: &Path, area: &str) -> Option<PathBuf> {
    let relative = Path::new(area);
    if !root.is_absolute()
        || relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(root.join("AetherFlow").join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_profile_paths_are_scoped_and_reject_traversal() {
        let root = std::env::temp_dir().join("aetherflow-isolated-profile");
        assert_eq!(
            profile_path(&root, "Recovery"),
            Some(root.join("AetherFlow/Recovery"))
        );
        assert_eq!(profile_path(&root, "../outside"), None);
        assert_eq!(profile_path(&root, "/outside"), None);
        assert_eq!(
            profile_path(Path::new("relative/profile"), "Recovery"),
            None
        );
    }

    #[test]
    fn invalid_configured_profile_fails_closed_before_fallback_paths() {
        let root =
            std::env::temp_dir().join(format!("aetherflow-invalid-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let canonical = root.canonicalize().unwrap();
        assert!(validate_root(&canonical).unwrap_err().contains("marker"));
        std::fs::write(canonical.join(PROFILE_MARKER), PROFILE_MARKER_CONTENTS).unwrap();
        assert_eq!(validate_root(&canonical).unwrap(), canonical);
        #[cfg(windows)]
        assert_eq!(validate_root(&root).unwrap(), canonical);
        #[cfg(unix)]
        {
            let symlink = canonical.with_extension("symlink");
            std::os::unix::fs::symlink(&canonical, &symlink).unwrap();
            assert!(validate_root(&symlink).is_err());
            std::fs::remove_file(symlink).unwrap();
        }
        std::fs::remove_dir_all(canonical).unwrap();
    }
}
