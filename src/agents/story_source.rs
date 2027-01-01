//! Read-only checks for a host-authorized media item. Run on the source worker.
//! No path or media facts are accepted from the language model.
use super::story_plan::{source_file_fingerprint, Transcript};
use crate::{
    document::{ProjectItem, Time},
    media,
};
use serde::Deserialize;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub source_id: String,
    pub source_fingerprint: String,
    pub duration_ms: u64,
    pub has_audio: bool,
    pub has_video: bool,
    pub display_size: Option<[u32; 2]>,
}

impl Facts {
    /// Cache lookup also requires verified word timings and transcript integrity.
    pub fn matches_transcript(&self, transcript: &Transcript) -> bool {
        self.source_id == transcript.source_id
            && self.source_fingerprint == transcript.source_fingerprint
            && self.duration_ms == transcript.source_duration_ms
            && transcript.validate().is_ok()
    }
}

#[derive(Deserialize)]
struct Probe {
    duration: f64,
    audio: bool,
    video: bool,
}

fn milliseconds(seconds: f64) -> Result<u64, String> {
    if !(0.001..=86_400.).contains(&seconds) {
        return Err("Source duration must be between one millisecond and one day. Reprobe or relink the media.".into());
    }
    Ok((seconds * 1000.).floor() as u64)
}

fn validate_tracks(item: &ProjectItem, probe: &Probe) -> Result<u64, String> {
    if !probe.audio {
        return Err(
            "No audio track for speech transcription. Select or relink a source with audio.".into(),
        );
    }
    if !matches!(
        (item.kind.as_str(), probe.video),
        ("video", true) | ("audio", false)
    ) {
        return Err("The source tracks disagree with the project's media type. Reprobe or relink the correct audio or video.".into());
    }
    let actual = milliseconds(probe.duration)?;
    let imported = milliseconds(
        item.duration
            .ok_or("Missing project duration. Reprobe the source.")?,
    )?;
    if imported != actual {
        return Err(format!("Project duration is {imported} ms but the current source measures {actual} ms. Reprobe or relink before editing."));
    }
    Ok(actual)
}

fn validate_dimensions(item: &ProjectItem, size: [u32; 2]) -> Result<(), String> {
    if size.contains(&0) || item.size != size.map(f64::from) {
        return Err(format!("Project size is {} × {} but the current video displays at {} × {}. Reprobe or relink before editing.",item.size[0],item.size[1],size[0],size[1]));
    }
    Ok(())
}

/// The probe helper has no cancellation argument. Check on each side and never
/// publish a late result. Video decoding and streaming SHA-256 are cancellable.
pub fn verify(item: &ProjectItem, path: &Path, cancel: &AtomicBool) -> Result<Facts, String> {
    let cancelled = || cancel.load(Ordering::Acquire);
    let check = || {
        if cancelled() {
            Err("Source inspection cancelled")
        } else {
            Ok(())
        }
    };
    check()?;
    if item.id.is_empty() || !matches!(item.kind.as_str(), "audio" | "video") {
        return Err("Select an imported audio or video source.".into());
    }
    let bound = Path::new(item.path.as_deref().ok_or("Relink the selected source.")?);
    let canonical = |p: &Path| {
        p.canonicalize()
            .map_err(|_| "Relink the missing media source.")
    };
    if !bound.is_absolute()
        || !path.is_absolute()
        || canonical(bound)? != path
        || canonical(path)? != path
    {
        return Err(
            "Source path differs from the authorized project binding. Refresh or relink the media."
                .into(),
        );
    }
    let metadata = path.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || !(1..=64_u64 * 1024 * 1024 * 1024).contains(&metadata.len()) {
        return Err("Choose a nonempty regular media file up to 64 GiB.".into());
    }
    let identity = || media::gpu_source_cache_key(path).map_err(|e| e.to_string());
    let initial = identity()?;
    let current = || -> Result<(), String> {
        check()?;
        if canonical(bound)? != path || initial != identity()? {
            return Err("Source changed during inspection. Reprobe or relink the media.".into());
        }
        Ok(())
    };
    check()?;
    let result = media::run_helper(&[
        "probe".into(),
        path.to_str()
            .ok_or("The source needs a UTF-8 path.")?
            .into(),
    ]);
    current()?;
    let bytes = result.map_err(|e| {
        format!(
            "Unable to probe this media. Check the local media helper or relink the source. {e}"
        )
    })?;
    if bytes.len() > 16 * 1024 {
        return Err("Unexpected media probe response size.".into());
    }
    let probe: Probe = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Invalid media track or duration data. Reprobe the source. {e}"))?;
    let duration_ms = validate_tracks(item, &probe)?;
    let display_size = if probe.video {
        // Match media::import's orientation and pixel-aspect-aware display size.
        let result = media::decode_gpu_video_source_with_key_cancelable(
            path,
            Time { num: 0, den: 1 },
            &cancelled,
        );
        current()?;
        let (frame, _) = result.map_err(|e| {
            format!(
                "Could not verify video dimensions. Check local decoding support or relink. {e}"
            )
        })?;
        validate_dimensions(item, frame.display_size)?;
        Some(frame.display_size)
    } else {
        None
    };
    let source_fingerprint = source_file_fingerprint(path, cancel)?;
    current()?;
    Ok(Facts {
        source_id: item.id.clone(),
        source_fingerprint,
        duration_ms,
        has_audio: probe.audio,
        has_video: probe.video,
        display_size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item() -> ProjectItem {
        ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: None,
            duration: Some(62.125),
            id: "source".into(),
            name: "Test".into(),
            kind: "video".into(),
            size: [1080., 1920.],
            color_linear: [1.; 4],
        }
    }
    #[test]
    fn rejects_stale_duration_missing_speech_or_incompatible_tracks() {
        let mut source = item();
        let mut probe = Probe {
            duration: 62.1259,
            audio: true,
            video: true,
        };
        assert_eq!(validate_tracks(&source, &probe).unwrap(), 62125);
        probe.duration = 62.127;
        assert!(validate_tracks(&source, &probe)
            .unwrap_err()
            .contains("Reprobe"));
        probe.duration = 62.125;
        probe.audio = false;
        assert!(validate_tracks(&source, &probe).is_err());
        probe.audio = true;
        probe.video = false;
        assert!(validate_tracks(&source, &probe).is_err());
        source.kind = "audio".into();
        assert_eq!(validate_tracks(&source, &probe).unwrap(), 62125);
        probe.video = true;
        assert!(validate_tracks(&source, &probe).is_err());
    }
    #[test]
    fn display_dimensions_are_oriented_and_exact() {
        let mut source = item();
        assert!(validate_dimensions(&source, [1080, 1920]).is_ok());
        assert!(validate_dimensions(&source, [1920, 1080]).is_err());
        source.size[1] = 1920.5;
        assert!(validate_dimensions(&source, [1080, 1920]).is_err());
    }
    #[test]
    fn cancellation_precedes_io_and_duration_is_bounded() {
        assert!(verify(&item(), Path::new("unused"), &AtomicBool::new(true))
            .unwrap_err()
            .contains("cancelled"));
        for seconds in [f64::NAN, f64::INFINITY, -1., 0., 0.0009, 86400.1] {
            assert!(milliseconds(seconds).is_err());
        }
    }
}
