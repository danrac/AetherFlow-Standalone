//! Per-user application paths, with an explicit isolated profile for local-test builds.
use std::path::{Component, Path, PathBuf};

const PROFILE_MARKER: &str = ".aetherflow-local-test-profile";
const PROFILE_MARKER_CONTENTS: &[u8] = b"AetherFlow local test profile v1\n";

/// Resolve an app-owned storage path under the opt-in local test profile.
/// The profile root is supplied by the developer/test launcher; normal builds
/// do not set it and continue using platform paths.
pub fn local_test_path(area: &str) -> Option<PathBuf> {
    let root = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE")?;
    validate_root(Path::new(&root)).ok()?;
    profile_path(Path::new(&root), area)
}

/// Fail closed when an explicitly configured test profile is missing, unmarked,
/// relative, or redirected through a symlink.
pub fn validate_startup() -> Result<(), String> {
    let Some(root) = std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE") else {
        return Ok(());
    };
    validate_root(Path::new(&root))
}

fn validate_root(root: &Path) -> Result<(), String> {
    if !root.is_absolute()
        || root
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("local test profile must be an absolute normalized path".into());
    }
    let canonical = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve local test profile: {error}"))?;
    if canonical != root {
        return Err("local test profile must not contain symlinked path components".into());
    }
    let marker = std::fs::read(root.join(PROFILE_MARKER))
        .map_err(|error| format!("local test profile marker is unavailable: {error}"))?;
    if marker != PROFILE_MARKER_CONTENTS {
        return Err("local test profile marker is invalid".into());
    }
    Ok(())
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
        assert_eq!(
            profile_path(Path::new("/isolated/profile"), "Recovery"),
            Some(PathBuf::from("/isolated/profile/AetherFlow/Recovery"))
        );
        assert_eq!(
            profile_path(Path::new("/isolated/profile"), "../outside"),
            None
        );
        assert_eq!(
            profile_path(Path::new("/isolated/profile"), "/outside"),
            None
        );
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
        validate_root(&canonical).unwrap();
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
