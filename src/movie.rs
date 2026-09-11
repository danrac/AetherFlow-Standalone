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
    Prores422,
    Prores4444,
}
impl Codec {
    pub const ALL: [Self; 3] = [Self::H264, Self::Prores422, Self::Prores4444];
    pub fn id(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Prores422 => "prores422",
            Self::Prores4444 => "prores4444",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264 · MP4",
            Self::Prores422 => "Apple ProRes 422 · MOV",
            Self::Prores4444 => "Apple ProRes 4444 · MOV + alpha",
        }
    }
    pub fn extension(self) -> &'static str {
        if self == Self::H264 {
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
