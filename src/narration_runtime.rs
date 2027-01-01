//! Optional signed, offline Chatterbox binding. The edit stays on the Studio owner.
use crate::agents::{
    editorial_roles::WritingRequest,
    editorial_writing,
    story_plan::{Compiled, Plan},
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const WAV_LIMIT: usize = 8 * 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(90);
const CHECKPOINTS: [&str; 5] = [
    "ve.safetensors",
    "t3_cfg.safetensors",
    "s3gen.safetensors",
    "tokenizer.json",
    "conds.pt",
];

// The only entrypoint is from_local. No registry or pretrained fallback.
// PCM is written with a fixed representation and measured again by Rust.
const WORKER: &str = r#"
import contextlib, json, os, resource, sys, wave
resource.setrlimit(resource.RLIMIT_FSIZE, (8388608, 8388608))
root, output = sys.argv[1:]
payload = json.loads(sys.stdin.readline(4096))
with contextlib.redirect_stdout(sys.stderr):
    import torch
    from chatterbox.tts import ChatterboxTTS, Conditionals
    torch.set_num_threads(2)
    model = ChatterboxTTS.from_local(root, "cpu")
    if payload["stock_conditionals"] is not None:
        model.conds = Conditionals.load(payload["stock_conditionals"], map_location="cpu")
    wav = model.generate(payload["text"], audio_prompt_path=payload["reference"])
    rate = int(model.sr)
    if wav.ndim != 2 or wav.shape[0] != 1 or not 8000 <= rate <= 192000:
        raise ValueError("Unexpected local narration audio shape")
    values = wav.detach().cpu().flatten()
    if not 0 < values.numel() <= min(15 * rate, payload["available_ms"] * rate // 1000):
        raise ValueError("Measured voice output exceeds the edit budget")
    if not torch.isfinite(values).all():
        raise ValueError("Nonfinite narration")
    pcm = (values.clamp(-1., 1.) * 32767.).round().to(torch.int16).numpy().astype("<i2").tobytes()
    with open(output, "xb") as sink:
        with wave.open(sink, "wb") as audio:
            audio.setnchannels(1)
            audio.setsampwidth(2)
            audio.setframerate(rate)
            audio.writeframes(pcm)
        sink.flush()
        os.fsync(sink.fileno())
print(json.dumps({"ready": True}), flush=True)
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VoiceKind {
    Stock,
    Consented,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VoiceChoice {
    pub id: String,
    pub label: String,
    pub kind: VoiceKind,
    reference: Option<String>,
    consent_receipt: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    version: u32,
    files: BTreeMap<String, String>,
    voices: Vec<VoiceChoice>,
}

#[derive(Clone)]
pub struct Runtime {
    app: PathBuf,
    python: PathBuf,
    inventory_file: PathBuf,
    inventory_bytes: Vec<u8>,
    model: PathBuf,
    inventory: Inventory,
}

fn component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
        && path.canonicalize().ok().as_deref() == Some(path)
}

fn verify_seal(app: &Path) -> Result<(), String> {
    let result = std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .output()
        .map_err(|e| format!("Could not inspect the narration app seal: {e}"))?;
    result
        .status
        .success()
        .then_some(())
        .ok_or_else(|| "Local narration requires an intact signed app payload".into())
}

impl Runtime {
    /// A packaged Apple Silicon build needs an enrolled runtime and local
    /// checkpoints. This never provisions them or falls back to cloud.
    pub fn discover() -> Result<Self, String> {
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return Err("Local narration needs the enrolled Apple Silicon runtime".into());
        }
        let executable = std::env::current_exe()
            .and_then(|p| p.canonicalize())
            .map_err(|e| e.to_string())?;
        let macos = executable
            .parent()
            .ok_or("Missing app executable directory")?;
        let contents = macos.parent().ok_or("Missing app contents")?;
        let app = contents.parent().ok_or("Missing application bundle")?;
        if macos.file_name() != Some("MacOS".as_ref())
            || contents.file_name() != Some("Contents".as_ref())
            || app.extension() != Some("app".as_ref())
        {
            return Err("Local narration requires a signed application bundle".into());
        }
        let root = contents.join("Resources/chatterbox-runtime");
        let python = root.join("python/bin/python3");
        let inventory_file = root.join("enrollment.json");
        if !regular(&python) || !regular(&inventory_file) {
            return Err("No enrolled Chatterbox runtime. The narration remains a draft.".into());
        }
        verify_seal(app)?;
        let inventory_bytes = read_bounded(&inventory_file, 64 * 1024)?;
        let inventory: Inventory =
            serde_json::from_slice(&inventory_bytes).map_err(|e| e.to_string())?;
        let library = crate::runtime_locations::library_root()?
            .ok_or("Choose the provisioned local model library")?;
        let model = library
            .canonicalize()
            .map_err(|e| e.to_string())?
            .join("models/chatterbox");
        if model.canonicalize().ok().as_ref() != Some(&model)
            || !model.is_dir()
            || !valid_inventory(&inventory)
            || inventory
                .files
                .keys()
                .any(|name| !regular(&model.join(name)))
        {
            return Err(
                "The local Chatterbox checkpoint or enrolled voice inventory is incomplete".into(),
            );
        }
        Ok(Self {
            app: app.into(),
            python,
            inventory_file,
            inventory_bytes,
            model,
            inventory,
        })
    }

    pub fn voices(&self) -> &[VoiceChoice] {
        &self.inventory.voices
    }

    pub fn prepare(
        &self,
        plan: &Plan,
        compiled: &Compiled,
        request: WritingRequest,
        voice_id: &str,
    ) -> Result<Prepared, String> {
        let choice = self
            .inventory
            .voices
            .iter()
            .find(|voice| voice.id == voice_id)
            .ok_or("Choose an enrolled stock or consented voice")?;
        let voice = match choice.kind {
            VoiceKind::Stock => editorial_writing::Voice::Stock(&choice.id),
            VoiceKind::Consented => editorial_writing::Voice::Consented(&choice.id),
        };
        let draft = plan
            .writing
            .as_ref()
            .ok_or("No proposed narration in the edit")?;
        let narration = editorial_writing::prepare(
            plan,
            compiled,
            request,
            draft,
            editorial_writing::Runtime::LocalChatterbox(voice),
        )?
        .narration
        .ok_or("No validated narration proposal")?;
        let review = Review {
            text: narration.proposal.text.clone(),
            voice: choice.clone(),
            insert_at_ms: narration.insert_at_ms,
            estimated_ms: narration.proposal.estimated_ms,
            available_ms: narration.available_ms,
            approval_key: narration.approval_key.ok_or("No approval binding")?,
        };
        Ok(Prepared {
            runtime: self.clone(),
            review,
        })
    }
}

fn valid_inventory(inventory: &Inventory) -> bool {
    let mut ids = std::collections::BTreeSet::new();
    inventory.version == 1
        && !inventory.voices.is_empty()
        && inventory.voices.len() <= 16
        && inventory.files.len() <= 32
        && CHECKPOINTS
            .iter()
            .all(|name| inventory.files.contains_key(*name))
        && inventory.files.iter().all(|(name, digest)| {
            component(name)
                && digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
        && inventory.voices.iter().all(|voice| {
            component(&voice.id)
                && ids.insert(voice.id.as_str())
                && !voice.label.trim().is_empty()
                && voice.label.len() <= 128
                && match voice.kind {
                    VoiceKind::Stock => {
                        voice.reference.is_none() && voice.consent_receipt.is_none()
                    }
                    VoiceKind::Consented => {
                        voice.reference.as_ref().is_some_and(|sample| {
                            component(sample)
                                && sample.ends_with(".wav")
                                && inventory.files.contains_key(sample)
                        }) && voice
                            .consent_receipt
                            .as_ref()
                            .is_some_and(|id| component(id))
                    }
                }
        })
}

pub struct Review {
    pub text: String,
    pub voice: VoiceChoice,
    pub insert_at_ms: u64,
    pub estimated_ms: u64,
    pub available_ms: u64,
    pub approval_key: String,
}

pub struct Prepared {
    runtime: Runtime,
    review: Review,
}

impl Prepared {
    pub fn review(&self) -> &Review {
        &self.review
    }

    /// The Studio UI must call this only from the explicit narration approval
    /// gesture and only if the reviewed revision is still current.
    pub fn approve(self) -> Approved {
        Approved(self)
    }
}

pub struct Approved(Prepared);

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self, String> {
        let root = std::env::temp_dir()
            .canonicalize()
            .map_err(|e| e.to_string())?
            .join(format!("afs-narration-{}", uuid::Uuid::new_v4()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&root).map_err(|e| e.to_string())?;
        Ok(Self(root))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub struct Rendered {
    pub approval_key: String,
    pub insert_at_ms: u64,
    pub duration_ms: u64,
    pub sample_frames: u64,
    pub sample_rate_hz: u32,
    bytes: Vec<u8>,
}

impl Rendered {
    /// The host chooses an owned asset location after rechecking the revision.
    pub fn write_new(&self, path: &Path) -> Result<(), String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        if let Err(e) = file.write_all(&self.bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(e.to_string());
        }
        Ok(())
    }
}

impl Approved {
    pub fn synthesize(self, cancel: &AtomicBool) -> Result<Rendered, String> {
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return Err("Local narration needs the enrolled Apple Silicon runtime".into());
        }
        let Prepared { runtime, review } = self.0;
        verify_seal(&runtime.app)?;
        if read_bounded(&runtime.inventory_file, 64 * 1024)? != runtime.inventory_bytes
            || !regular(&runtime.python)
        {
            return Err("Narration enrollment changed after review".into());
        }
        for (name, digest) in &runtime.inventory.files {
            let path = runtime.model.join(name);
            if !regular(&path)
                || crate::agents::story_plan::source_file_fingerprint(&path, cancel)? != *digest
            {
                return Err("An enrolled local narration asset changed".into());
            }
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Narration cancelled".into());
        }
        let scratch = Scratch::new()?;
        let output = scratch.0.join("narration.wav");
        // The synthesis worker uses a private, verified copy of the authorized
        // voice data. A later edit to a library voice cannot change this request.
        let (source_name, snapshot_name, limit) = match review.voice.reference.as_deref() {
            Some(name) => (name, "approved-reference.wav", 10 * 1024 * 1024),
            None => ("conds.pt", "approved-stock.pt", 64 * 1024 * 1024),
        };
        let voice_bytes = read_bounded(&runtime.model.join(source_name), limit)?;
        if runtime.inventory.files.get(source_name)
            != Some(&crate::creative_knowledge::content_sha256(&voice_bytes))
        {
            return Err("The authorized voice changed before synthesis".into());
        }
        let voice_path = scratch.0.join(snapshot_name);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&voice_path)
            .and_then(|mut file| file.write_all(&voice_bytes))
            .map_err(|e| e.to_string())?;
        drop(voice_bytes);
        let (reference, stock_conditionals) = if review.voice.reference.is_some() {
            (Some(voice_path), None)
        } else {
            (None, Some(voice_path))
        };
        let profile = r#"(version 1)(allow default)(deny network*)(deny file-write*)(allow file-write* (subpath (param "AFS_NARRATION_SCRATCH")))"#;
        let mut job = crate::language::Job::spawn_with_env(
            Path::new("/usr/bin/sandbox-exec"),
            &[
                "-D".into(),
                format!("AFS_NARRATION_SCRATCH={}", scratch.0.display()).into(),
                "-p".into(),
                profile.into(),
                runtime.python,
                "-I".into(),
                "-B".into(),
                "-c".into(),
                WORKER.into(),
                runtime.model,
                output.clone(),
            ],
            &serde_json::json!({
                "text":review.text,"reference":reference,"stock_conditionals":stock_conditionals,
                "available_ms":review.available_ms,
            }),
            &[
                ("HF_HUB_OFFLINE", Some("1".into())),
                ("TRANSFORMERS_OFFLINE", Some("1".into())),
                ("NUMBA_DISABLE_JIT", Some("1".into())),
                ("PYTORCH_ENABLE_MPS_FALLBACK", Some("0".into())),
                ("HOME", Some(scratch.0.as_os_str().to_owned())),
                ("TMPDIR", Some(scratch.0.as_os_str().to_owned())),
            ],
        )?;
        let started = Instant::now();
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("Narration cancelled".into());
            }
            if started.elapsed() > TIME_LIMIT {
                return Err("Local narration exceeded its time budget".into());
            }
            if let Some(response) = job.poll() {
                if response.get("ready").and_then(|ready| ready.as_bool()) != Some(true) {
                    return Err(
                        "The enrolled local Chatterbox worker did not return finished audio".into(),
                    );
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        drop(job);
        if cancel.load(Ordering::Acquire) || !regular(&output) {
            return Err("Narration cancelled or missing verified audio output".into());
        }
        let bytes = read_bounded(&output, WAV_LIMIT)?;
        let (sample_frames, sample_rate_hz) = measured_pcm(&bytes)?;
        let duration_ms = (sample_frames * 1000).div_ceil(u64::from(sample_rate_hz));
        if duration_ms > review.available_ms || duration_ms > 15_000 {
            return Err("Measured narration exceeds the approved timing budget".into());
        }
        Ok(Rendered {
            approval_key: review.approval_key,
            insert_at_ms: review.insert_at_ms,
            duration_ms,
            sample_frames,
            sample_rate_hz,
            bytes,
        })
    }
}

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut result = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit as u64 + 1)
        .read_to_end(&mut result)
        .map_err(|e| e.to_string())?;
    if result.len() > limit {
        return Err("Narration file exceeds its size budget".into());
    }
    Ok(result)
}

fn measured_pcm(bytes: &[u8]) -> Result<(u64, u32), String> {
    // Python's wave writer above emits the fixed 44-byte PCM header. Refuse
    // alternate layouts rather than trusting a claimed duration from the worker.
    let invalid = || "Local narration is not canonical mono PCM16 WAV".to_owned();
    if bytes.len() < 46
        || &bytes[0..4] != b"RIFF"
        || &bytes[8..16] != b"WAVEfmt "
        || &bytes[16..24] != [16, 0, 0, 0, 1, 0, 1, 0]
        || &bytes[32..36] != [2, 0, 16, 0]
        || &bytes[36..40] != b"data"
    {
        return Err(invalid());
    }
    let word = |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let rate = word(24);
    let data = bytes.len() - 44;
    if !(8000..=192000).contains(&rate)
        || rate * 2 != word(28)
        || data % 2 != 0
        || data != word(40) as usize
        || bytes.len() - 8 != word(4) as usize
    {
        return Err(invalid());
    }
    Ok(((data / 2) as u64, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_receipt_rejects_wav_lengths_not_backed_by_bytes() {
        let mut wave = Vec::new();
        wave.extend(b"RIFF");
        wave.extend(84_u32.to_le_bytes());
        wave.extend(b"WAVEfmt ");
        wave.extend(16_u32.to_le_bytes());
        wave.extend(1_u16.to_le_bytes());
        wave.extend(1_u16.to_le_bytes());
        wave.extend(24_000_u32.to_le_bytes());
        wave.extend(48_000_u32.to_le_bytes());
        wave.extend(2_u16.to_le_bytes());
        wave.extend(16_u16.to_le_bytes());
        wave.extend(b"data");
        wave.extend(48_u32.to_le_bytes());
        wave.extend([0; 48]);
        assert_eq!(measured_pcm(&wave), Ok((24, 24_000)));
        wave.pop();
        assert!(measured_pcm(&wave).is_err());
    }
}
