//! Optional system-codec helper. PNG export is independent of movie availability.
use crate::{error, storage, Result};
use crate::color_finishing::{self,OutputProfile};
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
    Prores422High,
    Prores4444High,
    HevcPq,
    HevcHlg,
}
impl Codec {
    pub const ALL: [Self; 4] = [Self::H264, Self::Hevc, Self::Prores422, Self::Prores4444];
    /// Explicit higher-precision SDR delivery choices. Existing four codec
    /// IDs continue to use their original exact 8-bit path.
    pub const DELIVERY_OPTIONS: [Self; 8] = [Self::H264,Self::Hevc,Self::Prores422,Self::Prores4444,Self::Prores422High,Self::Prores4444High,Self::HevcPq,Self::HevcHlg];
    pub fn hdr_profile(self)->Option<OutputProfile>{match self{Self::HevcPq=>Some(OutputProfile::Rec2020Pq),Self::HevcHlg=>Some(OutputProfile::Rec2020Hlg),_=>None}}
    pub fn default_output_profile(self)->OutputProfile{self.hdr_profile().unwrap_or_default()}
    pub fn high_bit(self)->bool{matches!(self,Self::Prores422High|Self::Prores4444High)}
    pub fn preserves_alpha(self)->bool{matches!(self,Self::Prores4444|Self::Prores4444High)}
    pub fn id(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Prores422 => "prores422",
            Self::Prores4444 => "prores4444",
            Self::Prores422High => "prores422-high",
            Self::Prores4444High => "prores4444-high",
            Self::HevcPq => "hevc-pq",
            Self::HevcHlg => "hevc-hlg",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264 · MP4",
            Self::Hevc => "HEVC · MP4",
            Self::Prores422 => "Apple ProRes 422 · MOV",
            Self::Prores4444 => "Apple ProRes 4444 · MOV + alpha",
            Self::Prores422High => "Apple ProRes 422 · high precision SDR (10-bit)",
            Self::Prores4444High => "Apple ProRes 4444 · high precision SDR (12-bit + alpha)",
            Self::HevcPq => "HEVC Main10 · Rec.2020 PQ HDR",
            Self::HevcHlg => "HEVC Main10 · Rec.2020 HLG HDR",
        }
    }
    pub fn extension(self) -> &'static str {
        if matches!(self, Self::H264 | Self::Hevc|Self::HevcPq|Self::HevcHlg) {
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
    encode_with_codec_profile(helper,destination,cancel,codec,OutputProfile::Legacy)
}
pub fn encode_with_codec_profile(
    helper:&Path,destination:&Path,cancel:&AtomicBool,codec:Codec,profile:OutputProfile,
)->Result<String> {
    profile.validate_movie_codec(codec)?;
    let directory = destination
        .canonicalize()
        .map_err(|e| error("IO_ERROR", "movie", &e.to_string()))?;
    let output = directory.join(format!("Preview.{}", codec.extension()));
    let partial = directory.join(format!(".Preview.encoding.{}", codec.extension()));
    if output.exists() || partial.exists() {
        return Err(error("EXISTING_OUTPUT", "movie", "preview already exists"));
    }
    let record = |status: &str, message: Option<String>| {
        let mut info=serde_json::json!({"status":status,"format":codec.label(),"alpha":if codec.preserves_alpha() {"preserved"}else{"flattened over black in linear light"},"message":message,
            "renderOriginXml":if crate::provenance::sidecar_path(&output).is_file() {"sidecar"} else if directory.join(crate::provenance::SEQUENCE_XMP).is_file() && status=="complete" {"embedded"} else {"not confirmed"}
        });
        if profile!=OutputProfile::Legacy{info["outputColorProfile"]=profile.id().into();}
        if codec.high_bit(){info["movieIntermediateDepth"]=16.into();}
        if let Some(hdr)=profile.hdr_delivery(){info["movieIntermediateDepth"]=32.into();info["hdrDelivery"]=serde_json::to_value(hdr).unwrap();}
        storage::atomic_write(&directory.join("movie.json"),&serde_json::to_vec_pretty(&info).unwrap(),storage::Fault::None)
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
        let mut command=Command::new(helper);
        command.arg("encode").arg(&directory).arg(&partial).arg(codec.id());
        if profile!=OutputProfile::Legacy{command.arg(profile.id());}
        let mut child=command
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
                        if codec.hdr_profile().is_some(){
                            let _=std::fs::remove_file(&partial);
                            // Temporary native export staging is removed by
                            // video_only. Surface only our bounded, known
                            // domain refusal strings, not arbitrary helper
                            // output or private source paths.
                            let path=directory.join("movie-encoder.log");
                            if std::fs::metadata(&path).is_ok_and(|m|m.len()<=65536){
                                if let Ok(log)=std::fs::read_to_string(path){
                                    for message in [
                                        "HDR source has invalid nonfinite pixels or alpha",
                                        "HDR source contains negative out-of-Rec.2020 gamut radiance; explicitly correct gamut before export",
                                        "HDR PQ radiance exceeds 10000 nit signal ceiling; no silent clipping",
                                        "HDR HLG radiance exceeds assumed 1000 nit gamma-1.2 domain; no silent clipping",
                                    ]{if log.contains(message){return Err(error("HDR_SIGNAL_REFUSED","movie",message));}}
                                }
                            }
                        }
                        return Err(error(
                            "ENCODER_ERROR",
                            "movie",
                            "system encoder failed; see movie-encoder.log",
                        ));
                    }
                    let origin_file=directory.join(crate::provenance::SEQUENCE_XMP);
                    let mut made_sidecar=None;
                    if origin_file.is_file() {
                        let xml=crate::provenance::read_xml_file(&origin_file)?;
                        let expected=crate::provenance::Origin::from_xml(&xml)?;
                        let actual=Command::new(helper).arg("project-origin").arg(&partial)
                            .output().ok().filter(|p|p.status.success()).and_then(|p|String::from_utf8(p.stdout).ok())
                            .and_then(|s|crate::provenance::Origin::from_xml(&s).ok());
                        if actual.as_ref().is_some_and(|origin|origin!=&expected){
                            return Err(error("RENDER_METADATA","movie","Encoded XML does not match the expected saved source"));
                        }
                        if actual.is_none() {
                            let path=crate::provenance::sidecar_path(&output);
                            storage::atomic_write_new(&path,xml.as_bytes())?;
                            made_sidecar=Some(path);
                        }
                    }
                    if let Err(e)=std::fs::rename(&partial, &output) {
                        if let Some(path)=made_sidecar {let _=std::fs::remove_file(path);}
                        return Err(error("IO_ERROR", "movie", &e.to_string()));
                    }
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
    let profile=color_finishing::output(doc);profile.validate_movie_codec(codec)?;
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
        crate::export::sequence_gpu_movie_intermediates_for_codec(doc, revision, &sequence, range.0, range.1, cancel, progress,codec)?;
    report.format = "aetherflow.video.v1";
    if codec.high_bit(){report.movie_intermediate_depth=Some(16);}
    report.output_color_profile=(profile!=OutputProfile::Legacy).then(||profile.id());
    if report.status != "complete" {
        return Ok(report);
    }
    let status = encode_with_codec_profile(helper, &sequence, cancel, codec, profile)?;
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
    let rendered=sequence.join(format!("Preview.{}",codec.extension()));
    let fallback=crate::provenance::sidecar_path(&rendered);
    if fallback.is_file() {
        let result=(||->Result<()>{
            let xml=crate::provenance::read_xml_file(&fallback)?;
            crate::provenance::Origin::from_xml(&xml)?;
            storage::atomic_write_new(&crate::provenance::sidecar_path(output),xml.as_bytes())
        })();
        if let Err(e)=result {
            drop(dest);
            let _=std::fs::remove_file(output);
            return Err(e)
        }
        report.status = format!("complete; {}; render origin XML in adjacent sidecar", codec.label());
    } else {
        report.status = format!("complete; {}", codec.label());
    }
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
