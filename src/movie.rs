//! Optional system-codec helper. PNG export is independent of movie availability.
use crate::{error, storage, Result};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Codec {
    #[default]
    H264,
    Hevc,
    Prores422,
    Prores4444,
}
impl Codec {
    pub const ALL: [Self; 4] = [Self::H264, Self::Hevc, Self::Prores422, Self::Prores4444];
    pub fn id(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Prores422 => "prores422",
            Self::Prores4444 => "prores4444",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264 · MP4",
            Self::Hevc => "HEVC · MP4",
            Self::Prores422 => "Apple ProRes 422 · MOV",
            Self::Prores4444 => "Apple ProRes 4444 · MOV + alpha",
        }
    }
    pub fn extension(self) -> &'static str {
        if matches!(self, Self::H264 | Self::Hevc) {
            "mp4"
        } else {
            "mov"
        }
    }
}
pub fn helper() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let path = std::env::current_exe().ok()?.parent()?.join("afs-movie");
    path.is_file().then_some(path)
}
/// Output belongs to a newly-created export directory. Never replace a prior preview.
pub fn encode(helper: &Path, destination: &Path, cancel: &AtomicBool) -> Result<String> {
    encode_with_codec(helper, destination, cancel, Codec::H264)
}
pub fn encode_with_codec(
    helper: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    codec: Codec,
) -> Result<String> {
    let directory = destination
        .canonicalize()
        .map_err(|e| error("IO_ERROR", "movie", &e.to_string()))?;
    let output = directory.join(format!("Preview.{}", codec.extension()));
    let partial = directory.join(format!(".Preview.encoding.{}", codec.extension()));
    if output.exists() || partial.exists() {
        return Err(error("EXISTING_OUTPUT", "movie", "preview already exists"));
    }
    let record = |status: &str, message: Option<String>| {
        storage::atomic_write(&directory.join("movie.json"),&serde_json::to_vec_pretty(&serde_json::json!({"status":status,"format":codec.label(),"alpha":if codec==Codec::Prores4444 {"preserved"}else{"flattened over black in linear light"},"message":message})).unwrap(),storage::Fault::None)
    };
    record("encoding", None)?;
    let result = (|| {
        let log = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(directory.join("movie-encoder.log"))
            .map_err(|e| error("IO_ERROR", "movie log", &e.to_string()))?;
        let stderr = log
            .try_clone()
            .map_err(|e| error("IO_ERROR", "movie log", &e.to_string()))?;
        let mut child = Command::new(helper)
            .arg("encode")
            .arg(&directory)
            .arg(&partial)
            .arg(codec.id())
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr))
            .spawn()
            .map_err(|e| error("ENCODER_ERROR", "movie", &e.to_string()))?;
        let started = Instant::now();
        loop {
            if cancel.load(Ordering::Acquire) || started.elapsed() > Duration::from_secs(900) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&partial);
                if cancel.load(Ordering::Acquire) {
                    return Ok("cancelled".to_string());
                }
                return Err(error(
                    "ENCODER_TIMEOUT",
                    "movie",
                    "movie encoder exceeded 15 minutes",
                ));
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        return Err(error(
                            "ENCODER_ERROR",
                            "movie",
                            "system encoder failed; see movie-encoder.log",
                        ));
                    }
                    std::fs::rename(&partial, &output)
                        .map_err(|e| error("IO_ERROR", "movie", &e.to_string()))?;
                    return Ok("complete".to_string());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error("ENCODER_ERROR", "movie", &e.to_string()));
                }
            }
        }
    })();
    match &result {
        Ok(status) => record(status, None)?,
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            record("failed", Some(e.to_string()))?;
        }
    }
    result
}

/// Render in an owned staging directory, publish only the movie, then remove staging.
pub fn video_only(
    doc: &crate::document::Document,
    revision: u64,
    output: &Path,
    range: (i64, i64),
    codec: Codec,
    cancel: &AtomicBool,
    progress: impl FnMut(i64),
) -> Result<crate::export::Report> {
    let helper =
        helper().ok_or_else(|| error("ENCODER_ERROR", "movie", "movie helper unavailable"))?;
    video_only_using(
        (doc, revision),
        output,
        range,
        (&helper, codec),
        cancel,
        progress,
    )
}
fn video_only_using(
    snapshot: (&crate::document::Document, u64),
    output: &Path,
    range: (i64, i64),
    encoder: (&Path, Codec),
    cancel: &AtomicBool,
    progress: impl FnMut(i64),
) -> Result<crate::export::Report> {
    let (doc, revision) = snapshot;
    let (helper, codec) = encoder;
    crate::export::validate_range(doc, range.0, range.1)?;
    if output.exists() {
        return Err(error("EXISTING_OUTPUT", "movie", "output already exists"));
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("afs-video-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&root).map_err(|e| error("IO_ERROR", "movie staging", &e.to_string()))?;
    struct Staging(PathBuf);
    impl Drop for Staging {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let owned = Staging(root);
    let sequence = owned.0.join("sequence");
    let mut report =
        crate::export::sequence_gpu(doc, revision, &sequence, range.0, range.1, cancel, progress)?;
    report.format = "aetherflow.video.v1";
    if report.status != "complete" {
        return Ok(report);
    }
    let status = encode_with_codec(helper, &sequence, cancel, codec)?;
    if status != "complete" || cancel.load(Ordering::Acquire) {
        report.status = "cancelled".into();
        return Ok(report);
    }
    let mut input = std::fs::File::open(sequence.join(format!("Preview.{}", codec.extension())))
        .map_err(|e| error("IO_ERROR", "movie", &e.to_string()))?;
    let mut dest = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| error("IO_ERROR", "movie output", &e.to_string()))?;
    if let Err(e) = std::io::copy(&mut input, &mut dest).and_then(|_| dest.sync_all()) {
        drop(dest);
        let _ = std::fs::remove_file(output);
        return Err(error("IO_ERROR", "movie output", &e.to_string()));
    }
    report.status = format!("complete; {}", codec.label());
    Ok(report)
}

#[cfg(all(test, target_os = "macos"))]
mod video_only_tests {
    use super::*;
    #[test]
    #[ignore = "requires built release afs-movie and native macOS codecs"]
    fn native_video_only_leaves_one_movie_and_never_overwrites() {
        let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/afs-movie");
        assert!(helper.is_file());
        let root = std::env::temp_dir().join(format!("afs-video-only-test-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut d = crate::editor::blank();
        d.composition_mut().width = 16;
        d.composition_mut().height = 16;
        for codec in Codec::ALL {
            let output = root.join(format!("{}.{}", codec.id(), codec.extension()));
            let report = video_only_using(
                (&d, 0),
                &output,
                (0, 1),
                (&helper, codec),
                &AtomicBool::new(false),
                |_| {},
            )
            .unwrap();
            assert!(report.status.starts_with("complete"));
            let before = std::fs::read(&output).unwrap();
            assert!(before.len() > 100);
            assert!(video_only_using(
                (&d, 0),
                &output,
                (0, 1),
                (&helper, codec),
                &AtomicBool::new(false),
                |_| {}
            )
            .is_err());
            assert_eq!(std::fs::read(&output).unwrap(), before);
        }
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), Codec::ALL.len());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
