//! Strict-mode camera solver broker.
//!
//! The Studio process owns decoding and source identity. It sends only bounded
//! PNG frames, local ordinals, and validated numeric settings to a separately
//! enrolled App Sandbox helper. Paths, project/layer IDs, and host runtime
//! selections never cross this protocol.

use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "macos", test))]
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[cfg(unix)]
use std::time::Instant;

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_FRAMES: usize = 48;
pub const DEFAULT_LONG_EDGE: u32 = 640;
pub const MAX_LONG_EDGE: u32 = 960;
pub const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_HEADER_BYTES: usize = 256 * 1024;
pub const MAX_SCENE_BYTES: usize = 64 * 1024 * 1024;
const MAX_HELPER_ERROR_BYTES: usize = 512;
pub const MAX_OUTPUT_BYTES: u64 = 512 * 1024 * 1024;
pub const JOB_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30 * 60);
static HELPER_CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperCapability {
    pub helper_path: PathBuf,
    pub modified_unix_nanos: u128,
    pub helper_sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraInputFrame {
    pub ordinal: u32,
    pub comp_frame: i64,
    pub source: crate::media::FrameIdentity,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputFrame {
    pub ordinal: u32,
    pub width: u32,
    pub height: u32,
    /// A self-contained PNG. Its name is generated from the ordinal by the helper.
    pub png: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameDescriptor {
    pub ordinal: u32,
    pub width: u32,
    pub height: u32,
    pub png_len: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestHeader {
    pub protocol: u32,
    pub focal_pixels: f64,
    pub overlap: u8,
    pub seed_a: u32,
    pub seed_b: u32,
    pub frames: Vec<FrameDescriptor>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub header: RequestHeader,
    pub frames: Vec<InputFrame>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResponseHeader {
    pub protocol: u32,
    pub status: String,
    pub scene_len: u32,
    #[serde(default)]
    pub error: Option<String>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(any(target_os = "macos", all(test, unix)))]
fn openmvg_stage_failure_message(stage_index: usize, status: &std::process::ExitStatus) -> String {
    const STAGES: [&str; 5] = [
        "image listing",
        "pair generation",
        "geometric filtering",
        "incremental reconstruction",
        "scene conversion",
    ];
    let Some(stage) = STAGES.get(stage_index) else {
        return "bundled OpenMVG stage failed".into();
    };
    if let Some(code) = status.code() {
        if code != 0 {
            return format!("OpenMVG {stage} exited with code {code}");
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            if signal > 0 {
                return format!("OpenMVG {stage} terminated by signal {signal}");
            }
        }
    }
    "bundled OpenMVG stage failed".into()
}

#[cfg(any(target_os = "macos", all(test, unix)))]
const MAX_OPENMVG_LOG_TAIL_BYTES: u64 = 4096;

#[cfg(any(target_os = "macos", all(test, unix)))]
fn read_openmvg_log_tail(path: &std::path::Path) -> io::Result<Vec<u8>> {
    use std::io::Seek;

    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(std::io::SeekFrom::Start(
        length.saturating_sub(MAX_OPENMVG_LOG_TAIL_BYTES),
    ))?;
    let mut tail = Vec::with_capacity(length.min(MAX_OPENMVG_LOG_TAIL_BYTES) as usize);
    file.take(MAX_OPENMVG_LOG_TAIL_BYTES)
        .read_to_end(&mut tail)?;
    Ok(tail)
}

#[cfg(any(target_os = "macos", all(test, unix)))]
fn append_openmvg_log_diagnostic(base: &str, bytes: &[u8]) -> String {
    let remaining = MAX_HELPER_ERROR_BYTES.saturating_sub(base.len().saturating_add(2));
    if remaining == 0 || bytes.is_empty() {
        return base.to_owned();
    }

    let decoded = String::from_utf8_lossy(bytes);
    let normalized = decoded
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let tokens = normalized
        .split_whitespace()
        .map(|token| {
            if token.contains('/') || token.contains('\\') {
                "[path]".to_owned()
            } else if token.len() > 128 {
                "[long token omitted]".to_owned()
            } else {
                token.to_owned()
            }
        })
        .collect::<Vec<_>>();

    // Keep the newest whole tokens and remain within the existing 512-byte
    // helper error protocol limit. This also avoids cutting a UTF-8 sequence.
    let mut suffix = Vec::new();
    let mut suffix_bytes = 0usize;
    for token in tokens.iter().rev() {
        let token_bytes = token.len();
        let added = token_bytes + usize::from(!suffix.is_empty());
        if suffix_bytes.saturating_add(added) > remaining {
            break;
        }
        suffix.push(token.as_str());
        suffix_bytes += added;
    }
    if suffix.is_empty() {
        return base.to_owned();
    }
    suffix.reverse();
    format!("{base}: {}", suffix.join(" "))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(any(target_os = "macos", test))]
struct RuntimeManifest {
    bundle_identifier: String,
    protocol: u32,
    #[serde(default)]
    backend: Option<String>,
    #[serde(default)]
    platform: Option<String>,
    files: UniqueStringMap,
    #[serde(default)]
    dependency_inventory: Option<Vec<RuntimeDependency>>,
    #[serde(default)]
    license_review: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(any(target_os = "macos", test))]
struct RuntimeDependency {
    name: String,
    formula: String,
    version: String,
    sha256: String,
    license_files: Vec<String>,
    license_review: String,
}

#[cfg(any(target_os = "macos", test))]
struct UniqueStringMap(BTreeMap<String, String>);

#[cfg(any(target_os = "macos", test))]
impl<'de> Deserialize<'de> for UniqueStringMap {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct UniqueMapVisitor;
        impl<'de> serde::de::Visitor<'de> for UniqueMapVisitor {
            type Value = UniqueStringMap;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a map with unique string keys and string values")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut entries = BTreeMap::new();
                while let Some((key, value)) = map.next_entry::<String, String>()? {
                    if entries.insert(key, value).is_some() {
                        return Err(serde::de::Error::custom("duplicate runtime file entry"));
                    }
                }
                Ok(UniqueStringMap(entries))
            }
        }
        deserializer.deserialize_map(UniqueMapVisitor)
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_runtime_manifest(bytes: &[u8]) -> io::Result<RuntimeManifest> {
    if bytes.len() > MAX_HEADER_BYTES {
        return Err(invalid("camera runtime manifest exceeds size limit"));
    }
    let manifest: RuntimeManifest = serde_json::from_slice(bytes)
        .map_err(|_| invalid("camera runtime manifest is malformed"))?;
    if manifest.bundle_identifier != "org.aetherflow.CameraSandbox"
        || manifest.protocol != PROTOCOL_VERSION
        || manifest.files.0.is_empty()
    {
        return Err(invalid("camera runtime manifest identity is invalid"));
    }
    if manifest
        .backend
        .as_deref()
        .is_some_and(|value| value != "OpenMVG 2.1")
        || manifest
            .platform
            .as_deref()
            .is_some_and(|value| value != "macOS arm64")
        || manifest
            .license_review
            .as_ref()
            .is_some_and(|value| value.is_empty() || value.len() > 512)
    {
        return Err(invalid("camera runtime manifest metadata is invalid"));
    }
    if let Some(inventory) = &manifest.dependency_inventory {
        if inventory.len() > 128 {
            return Err(invalid("camera runtime dependency inventory exceeds limit"));
        }
        let mut names = std::collections::BTreeSet::new();
        for dependency in inventory {
            let hash = &dependency.sha256;
            let key = format!("lib/{}", dependency.name);
            if dependency.name.is_empty()
                || dependency.name.len() > 128
                || dependency.name.contains('/')
                || dependency.formula.is_empty()
                || dependency.formula.len() > 128
                || dependency.version.is_empty()
                || dependency.version.len() > 64
                || dependency.license_review.is_empty()
                || dependency.license_review.len() > 512
                || dependency.license_files.len() > 16
                || dependency.license_files.iter().any(|name| {
                    name.is_empty() || name.len() > 128 || name.contains('/') || name.contains('\\')
                })
                || hash.len() != 64
                || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
                || !names.insert(dependency.name.as_str())
                || manifest.files.0.get(&key).map(String::as_str) != Some(hash.as_str())
            {
                return Err(invalid("camera runtime dependency inventory is invalid"));
            }
        }
    }
    Ok(manifest)
}

/// Called at helper entry before opening handles or creating threads. Snapshot
/// `/dev/fd` while startup is single-threaded, drop the directory iterator,
/// then close captured descriptors. This avoids soft-limit gaps and never runs
/// from `Command::pre_exec`, where it could close Rust's exec-error pipe.
#[cfg(unix)]
fn close_inherited_descriptors_at_entry() -> io::Result<()> {
    #[cfg(unix)]
    {
        let mut descriptors = {
            let entries = std::fs::read_dir("/dev/fd")?;
            let mut descriptors = Vec::new();
            for entry in entries {
                let entry = entry?;
                if let Ok(descriptor) = entry.file_name().to_string_lossy().parse::<libc::c_int>() {
                    if descriptor > libc::STDERR_FILENO {
                        descriptors.push(descriptor);
                    }
                }
            }
            descriptors
        };
        descriptors.sort_unstable();
        descriptors.dedup();
        for descriptor in descriptors {
            if unsafe { libc::close(descriptor) } != 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(libc::EBADF) {
                    return Err(error);
                }
            }
        }
    }
    Ok(())
}

pub fn validate_request(header: &RequestHeader, frames: &[InputFrame]) -> io::Result<()> {
    if header.protocol != PROTOCOL_VERSION
        || !(10.0..=100_000.0).contains(&header.focal_pixels)
        || !header.focal_pixels.is_finite()
        || !(1..=32).contains(&header.overlap)
        || frames.len() != header.frames.len()
        || !(3..=MAX_FRAMES).contains(&frames.len())
        || header.seed_a == header.seed_b
        || header.seed_a as usize >= frames.len()
        || header.seed_b as usize >= frames.len()
        || (header.seed_a.abs_diff(header.seed_b) as usize) > header.overlap as usize
    {
        return Err(invalid("invalid camera broker request settings"));
    }

    let mut total = 0usize;
    let mut decoded_total = 0usize;
    for (index, (descriptor, frame)) in header.frames.iter().zip(frames).enumerate() {
        if frame.ordinal as usize != index
            || descriptor.ordinal != frame.ordinal
            || descriptor.width != frame.width
            || descriptor.height != frame.height
            || descriptor.png_len as usize != frame.png.len()
            || frame.width == 0
            || frame.height == 0
            || frame.width > MAX_LONG_EDGE
            || frame.height > MAX_LONG_EDGE
            || frame.width.max(frame.height) > MAX_LONG_EDGE
            || frame.width as u64 * frame.height as u64
                > MAX_LONG_EDGE as u64 * MAX_LONG_EDGE as u64
            || frame.png.is_empty()
            || frame.png.len() > MAX_INPUT_BYTES
            || png_dimensions(&frame.png) != Some((frame.width, frame.height))
        {
            return Err(invalid("invalid camera broker frame"));
        }
        total = total
            .checked_add(frame.png.len())
            .ok_or_else(|| invalid("camera broker input size overflow"))?;
        if total > MAX_INPUT_BYTES {
            return Err(invalid("camera broker input exceeds 64 MiB"));
        }
        let decoded = (frame.width as usize)
            .checked_mul(frame.height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| invalid("camera decoded pixel size overflow"))?;
        decoded_total = decoded_total
            .checked_add(decoded)
            .ok_or_else(|| invalid("camera decoded pixel size overflow"))?;
        if decoded_total > MAX_DECODED_BYTES {
            return Err(invalid("camera decoded pixels exceed 64 MiB"));
        }
    }
    let seed_distance = header.seed_a.abs_diff(header.seed_b);
    if seed_distance == 0 || seed_distance > header.overlap as u32 {
        return Err(invalid("camera seed pair exceeds matching overlap"));
    }
    Ok(())
}

pub fn make_request(
    focal_pixels: f64,
    overlap: u8,
    seed_a: u32,
    seed_b: u32,
    frames: Vec<InputFrame>,
) -> io::Result<Request> {
    let mut descriptors = Vec::with_capacity(frames.len());
    for frame in &frames {
        descriptors.push(FrameDescriptor {
            ordinal: frame.ordinal,
            width: frame.width,
            height: frame.height,
            png_len: u32::try_from(frame.png.len())
                .map_err(|_| invalid("camera frame payload is too large"))?,
        });
    }
    let header = RequestHeader {
        protocol: PROTOCOL_VERSION,
        focal_pixels,
        overlap,
        seed_a,
        seed_b,
        frames: descriptors,
    };
    validate_request(&header, &frames)?;
    Ok(Request { header, frames })
}

fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24
        || png.get(..8)? != b"\x89PNG\r\n\x1a\n"
        || png.get(12..16)? != b"IHDR"
        || png[24] != 8
        || !matches!(png[25], 2 | 6)
        || png[26] != 0
        || png[27] != 0
        || png[28] != 0
    {
        return None;
    }
    Some((
        u32::from_be_bytes(png.get(16..20)?.try_into().ok()?),
        u32::from_be_bytes(png.get(20..24)?.try_into().ok()?),
    ))
}

fn write_header<W: Write, T: Serialize>(writer: &mut W, header: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(header).map_err(|_| invalid("cannot encode camera header"))?;
    if bytes.is_empty() || bytes.len() > MAX_HEADER_BYTES || bytes.len() > u32::MAX as usize {
        return Err(invalid("camera broker header exceeds limit"));
    }
    writer.write_all(&(bytes.len() as u32).to_be_bytes())?;
    writer.write_all(&bytes)
}

fn read_header<R: Read, T: for<'de> Deserialize<'de>>(reader: &mut R) -> io::Result<T> {
    let mut length = [0; 4];
    reader.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > MAX_HEADER_BYTES {
        return Err(invalid("camera broker header exceeds limit"));
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|_| invalid("malformed camera broker header"))
}

pub fn write_request<W: Write>(writer: &mut W, request: &Request) -> io::Result<()> {
    validate_request(&request.header, &request.frames)?;
    write_header(writer, &request.header)?;
    for frame in &request.frames {
        writer.write_all(&frame.png)?;
    }
    writer.flush()
}

pub fn read_request<R: Read>(reader: &mut R) -> io::Result<Request> {
    let header: RequestHeader = read_header(reader)?;
    if header.frames.len() > MAX_FRAMES {
        return Err(invalid("camera broker frame count exceeds 48"));
    }
    let mut frames = Vec::with_capacity(header.frames.len());
    let mut total = 0usize;
    for descriptor in &header.frames {
        let length = descriptor.png_len as usize;
        total = total
            .checked_add(length)
            .ok_or_else(|| invalid("camera broker input size overflow"))?;
        if length == 0 || total > MAX_INPUT_BYTES {
            return Err(invalid("camera broker input exceeds 64 MiB"));
        }
        let mut png = vec![0; length];
        reader.read_exact(&mut png)?;
        frames.push(InputFrame {
            ordinal: descriptor.ordinal,
            width: descriptor.width,
            height: descriptor.height,
            png,
        });
    }
    validate_request(&header, &frames)?;
    Ok(Request { header, frames })
}

pub fn write_response<W: Write>(writer: &mut W, scene: &[u8]) -> io::Result<()> {
    if scene.is_empty() || scene.len() > MAX_SCENE_BYTES || scene.len() > u32::MAX as usize {
        return Err(invalid("camera scene output exceeds limit"));
    }
    write_header(
        writer,
        &ResponseHeader {
            protocol: PROTOCOL_VERSION,
            status: "ok".into(),
            scene_len: scene.len() as u32,
            error: None,
        },
    )?;
    writer.write_all(scene)?;
    writer.flush()
}

#[derive(Debug)]
enum ResponseReadError {
    Invalid,
    HelperFailure(String),
}

fn safe_helper_error(message: Option<String>) -> String {
    let Some(message) = message else {
        return "Camera solver failed".into();
    };
    if message.len() > MAX_HELPER_ERROR_BYTES || message.contains('/') || message.contains('\\') {
        return "Camera solver failed".into();
    }
    let cleaned = message
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        "Camera solver failed".into()
    } else {
        cleaned
    }
}

fn read_response_classified<R: Read>(
    reader: &mut R,
) -> Result<serde_json::Value, ResponseReadError> {
    let header: ResponseHeader = read_header(reader).map_err(|_| ResponseReadError::Invalid)?;
    if header.protocol != PROTOCOL_VERSION {
        return Err(ResponseReadError::Invalid);
    }
    match header.status.as_str() {
        "error" => {
            if header.scene_len != 0
                || header
                    .error
                    .as_ref()
                    .is_some_and(|message| message.len() > MAX_HELPER_ERROR_BYTES)
            {
                return Err(ResponseReadError::Invalid);
            }
            Err(ResponseReadError::HelperFailure(safe_helper_error(
                header.error,
            )))
        }
        "ok" => {
            if header.error.is_some() {
                return Err(ResponseReadError::Invalid);
            }
            let length = header.scene_len as usize;
            if length == 0 || length > MAX_SCENE_BYTES {
                return Err(ResponseReadError::Invalid);
            }
            let mut bytes = vec![0; length];
            reader
                .read_exact(&mut bytes)
                .map_err(|_| ResponseReadError::Invalid)?;
            serde_json::from_slice(&bytes).map_err(|_| ResponseReadError::Invalid)
        }
        _ => Err(ResponseReadError::Invalid),
    }
}

pub fn read_response<R: Read>(reader: &mut R) -> io::Result<serde_json::Value> {
    match read_response_classified(reader) {
        Ok(value) => Ok(value),
        Err(ResponseReadError::Invalid) => Err(invalid("malformed camera broker response")),
        Err(ResponseReadError::HelperFailure(message)) => Err(io::Error::other(message)),
    }
}

/// Entry point for the separately signed App Sandbox helper executable.
/// The only caller-controlled data is read from stdin using `read_request`;
/// resource paths and OpenMVG arguments are derived exclusively from the
/// helper's own signed bundle and bounded scalar fields.
pub fn helper_main() -> i32 {
    #[cfg(unix)]
    unsafe extern "C" fn request_cancel(_: libc::c_int) {
        HELPER_CANCELLED.store(true, Ordering::Relaxed);
    }
    #[cfg(unix)]
    unsafe {
        if close_inherited_descriptors_at_entry().is_err() {
            return 70;
        }
        libc::signal(
            libc::SIGTERM,
            request_cancel as *const () as libc::sighandler_t,
        );
    }
    HELPER_CANCELLED.store(false, Ordering::Release);
    let result = helper_run();
    match result {
        Ok(scene) => {
            if write_response(&mut io::stdout().lock(), &scene).is_ok() {
                0
            } else {
                70
            }
        }
        Err(error) => {
            let mut output = io::stdout().lock();
            let _ = write_error_response(&mut output, &error.to_string());
            1
        }
    }
}

fn write_error_response<W: Write>(writer: &mut W, message: &str) -> io::Result<()> {
    let mut end = message.len().min(MAX_HELPER_ERROR_BYTES);
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    let message = &message[..end];
    write_header(
        writer,
        &ResponseHeader {
            protocol: PROTOCOL_VERSION,
            status: "error".into(),
            scene_len: 0,
            error: Some(message.to_owned()),
        },
    )?;
    writer.flush()
}

fn helper_run() -> io::Result<Vec<u8>> {
    let request = read_request(&mut io::stdin().lock())?;
    let mut trailing = [0u8; 1];
    if io::stdin().lock().read(&mut trailing)? != 0 {
        return Err(invalid("camera broker request has trailing data"));
    }

    // Validate the encoded images independently of the host's dimensions.
    for frame in &request.frames {
        decode_frame(frame)?;
    }

    let executable = std::env::current_exe()?;
    let contents = executable
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or_else(|| invalid("camera sandbox helper bundle layout is invalid"))?;
    let runtime = contents.join("Resources/OpenMVG");
    let tools = crate::camera_solve::openmvg::Toolchain::from_root(runtime)
        .map_err(|_| invalid("bundled OpenMVG runtime is incomplete"))?;
    let scratch = sandbox_temporary_directory()?.join(format!(
        "aetherflow-camera-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir(&scratch)?;
    let result = run_openmvg(&request, &tools, &scratch).and_then(|scene| {
        let mut value: serde_json::Value = serde_json::from_slice(&scene)
            .map_err(|_| invalid("OpenMVG produced malformed scene JSON"))?;
        scrub_paths(&mut value);
        serde_json::to_vec(&value).map_err(|_| invalid("OpenMVG scene could not be encoded"))
    });
    // Scratch contains only transmitted images and solver intermediates.
    // Remove it on both success and failure; the bundle is read-only.
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

fn scrub_paths(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(object) => {
            for (key, child) in object.iter_mut() {
                if matches!(key.as_str(), "local_path" | "root_path") {
                    if child.is_string() {
                        *child = serde_json::Value::String(String::new());
                    }
                } else {
                    scrub_paths(child);
                }
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                scrub_paths(child);
            }
        }
        _ => {}
    }
}

fn decode_frame(frame: &InputFrame) -> io::Result<image::DynamicImage> {
    if png_dimensions(&frame.png) != Some((frame.width, frame.height)) {
        return Err(invalid(
            "camera frame PNG format or dimensions are unsupported",
        ));
    }
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(&frame.png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_LONG_EDGE);
    limits.max_image_height = Some(MAX_LONG_EDGE);
    limits.max_alloc = Some(MAX_DECODED_BYTES as u64);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|_| invalid("camera frame PNG is invalid or exceeds decode limits"))
}

#[cfg(target_os = "macos")]
fn sandbox_temporary_directory() -> io::Result<std::path::PathBuf> {
    let mut buffer = vec![0u8; 4096];
    let length = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    if length == 0 || length > buffer.len() {
        return Err(io::Error::other(
            "sandbox temporary directory is unavailable",
        ));
    }
    let path = std::ffi::CStr::from_bytes_until_nul(&buffer)
        .map_err(|_| invalid("sandbox temporary directory is invalid"))?
        .to_str()
        .map_err(|_| invalid("sandbox temporary directory is not UTF-8"))?;
    if !path.starts_with('/') {
        return Err(invalid("sandbox temporary directory is not absolute"));
    }
    Ok(std::path::PathBuf::from(path))
}

#[cfg(not(target_os = "macos"))]
fn sandbox_temporary_directory() -> io::Result<std::path::PathBuf> {
    Ok(std::env::temp_dir())
}

fn run_openmvg(
    request: &Request,
    tools: &crate::camera_solve::openmvg::Toolchain,
    scratch: &std::path::Path,
) -> io::Result<Vec<u8>> {
    use std::{process::Stdio, time::Instant};
    let images = scratch.join("images");
    let matches = scratch.join("matches");
    let reconstruction = scratch.join("reconstruction");
    std::fs::create_dir(&images)?;
    std::fs::create_dir(&matches)?;
    std::fs::create_dir(&reconstruction)?;
    for frame in &request.frames {
        let path = images.join(format!("afs_{:05}.png", frame.ordinal));
        std::fs::write(path, &frame.png)?;
    }

    let [width, height] = [request.frames[0].width, request.frames[0].height];
    if request
        .frames
        .iter()
        .any(|frame| frame.width != width || frame.height != height)
    {
        return Err(invalid("camera frame dimensions changed within the shot"));
    }
    let focal = request.header.focal_pixels;
    let k = format!(
        "{focal};0;{};0;{focal};{};0;0;1",
        width as f64 / 2.,
        height as f64 / 2.
    );
    let sfm = matches.join("sfm_data.json");
    let pairs = matches.join("pairs.bin");
    let putative = matches.join("matches.putative.txt");
    let geometric = matches.join("matches.e.bin");
    let output_scene = reconstruction.join("sfm_data.json");
    // Image listing and pair generation remain pinned OpenMVG metadata
    // operations. Feature extraction and AUTO matching use the resident GPU
    // implementation and write the same OpenMVG region/match formats.
    let stages: [(&std::path::Path, Vec<String>); 5] = [
        (
            &tools.init,
            vec![
                "-i".into(),
                images.display().to_string(),
                "-d".into(),
                tools.sensor_database.display().to_string(),
                "-o".into(),
                matches.display().to_string(),
                "-k".into(),
                k,
                "-c".into(),
                "1".into(),
                "-g".into(),
                "1".into(),
            ],
        ),
        (
            &tools.pairs,
            vec![
                "-i".into(),
                sfm.display().to_string(),
                "-o".into(),
                pairs.display().to_string(),
                "-m".into(),
                "CONTIGUOUS".into(),
                "-c".into(),
                request.header.overlap.to_string(),
            ],
        ),
        (
            &tools.geometric_filter,
            vec![
                "-i".into(),
                sfm.display().to_string(),
                "-m".into(),
                putative.display().to_string(),
                "-o".into(),
                geometric.display().to_string(),
                "-p".into(),
                pairs.display().to_string(),
                "-g".into(),
                "e".into(),
                "-f".into(),
                "1".into(),
            ],
        ),
        (
            &tools.incremental,
            vec![
                "-s".into(),
                "INCREMENTAL".into(),
                "-i".into(),
                sfm.display().to_string(),
                "-m".into(),
                matches.display().to_string(),
                "-o".into(),
                reconstruction.display().to_string(),
                "-a".into(),
                format!("afs_{:05}.png", request.header.seed_a),
                "-b".into(),
                format!("afs_{:05}.png", request.header.seed_b),
            ],
        ),
        (
            &tools.convert,
            vec![
                "-i".into(),
                reconstruction.join("sfm_data.bin").display().to_string(),
                "-o".into(),
                output_scene.display().to_string(),
                "-V".into(),
                "-E".into(),
                "-I".into(),
                "-S".into(),
            ],
        ),
    ];
    let started = Instant::now();
    for (stage_index, (program, args)) in stages.into_iter().enumerate() {
        if started.elapsed() > JOB_TIMEOUT {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "camera solve exceeded 30 minutes",
            ));
        }
        let stage_log_path = scratch.join(format!("openmvg-stage-{stage_index}.log"));
        let log = std::fs::File::options()
            .create_new(true)
            .write(true)
            .open(&stage_log_path)?;
        let stderr = log.try_clone()?;
        let mut command = std::process::Command::new(program);
        command
            // Solver tools consume only their fixed argv and explicit scratch
            // paths. Do not forward application or caller environment values
            // such as DYLD overrides, HOME, TMPDIR, or network proxy settings.
            .env_clear()
            .env("LC_ALL", "C")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr));
        let mut child = command.spawn()?;
        let stage_start = Instant::now();
        loop {
            if HELPER_CANCELLED.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "camera solve cancelled",
                ));
            }
            if stage_start.elapsed() > JOB_TIMEOUT || started.elapsed() > JOB_TIMEOUT {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "camera solve exceeded 30 minutes",
                ));
            }
            if directory_bytes(scratch)? > MAX_OUTPUT_BYTES {
                let _ = child.kill();
                let _ = child.wait();
                return Err(invalid("camera solver output exceeded 512 MiB"));
            }
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    #[cfg(any(target_os = "macos", all(test, unix)))]
                    let message = {
                        let base = openmvg_stage_failure_message(stage_index, &status);
                        read_openmvg_log_tail(&stage_log_path)
                            .map(|tail| append_openmvg_log_diagnostic(&base, &tail))
                            .unwrap_or(base)
                    };
                    #[cfg(not(any(target_os = "macos", all(test, unix))))]
                    let message = "bundled OpenMVG stage failed";
                    return Err(io::Error::new(io::ErrorKind::InvalidData, message));
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if stage_index == 1 {
            if HELPER_CANCELLED.load(Ordering::Acquire) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "camera solve cancelled",
                ));
            }
            let cancelled = || HELPER_CANCELLED.load(Ordering::Acquire);
            let regions = crate::camera_solve::gpu_bridge::produce_gpu_camera_regions(
                &sfm, &images, &matches, MAX_FRAMES, &cancelled,
            )
            .map_err(|_| invalid("GPU SIFT feature extraction failed"))?;
            crate::camera_solve::gpu_bridge::match_gpu_camera_auto(
                &regions,
                request.header.overlap,
                &putative,
                &cancelled,
            )
            .map_err(|_| invalid("GPU AUTO feature matching failed"))?;
        }
    }
    let metadata = std::fs::metadata(&output_scene)?;
    if metadata.len() == 0 || metadata.len() > MAX_SCENE_BYTES as u64 {
        return Err(invalid("camera scene JSON is empty or exceeds 64 MiB"));
    }
    std::fs::read(output_scene)
}

fn directory_bytes(root: &std::path::Path) -> io::Result<u64> {
    let mut total = 0u64;
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                pending.push(entry.path());
            } else if file_type.is_file() {
                total = total.saturating_add(entry.metadata()?.len());
                if total > MAX_OUTPUT_BYTES {
                    return Ok(total);
                }
            }
        }
    }
    Ok(total)
}

#[cfg(target_os = "macos")]
fn verified_helper() -> io::Result<(PathBuf, PathBuf)> {
    use std::process::Command;
    let executable = std::env::current_exe()?;
    let host_contents = executable
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or_else(|| io::Error::other("Studio executable is outside its app bundle"))?;
    let helper_app = host_contents.join("Helpers/AetherFlowCameraSandbox.app");
    let helper_contents = helper_app.join("Contents");
    let helper = helper_contents.join("MacOS/afs-camera-sandbox");
    let resources = helper_contents.join("Resources");
    let runtime_manifest = resources.join("OpenMVG/MANIFEST.json");
    for path in [helper.as_path(), runtime_manifest.as_path()] {
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|_| io::Error::other("Camera sandbox resource is missing"))?;
        if !metadata.file_type().is_file() {
            return Err(io::Error::other(
                "Camera sandbox resource is not a regular file",
            ));
        }
    }
    let output = crate::plugin_api::run_bounded_output(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--deep"])
            .arg(&helper_app),
    )
    .map_err(|_| io::Error::other("Camera sandbox signature check timed out"))?;
    if !output.status.success() {
        return Err(io::Error::other("Camera sandbox signature is invalid"));
    }
    let output = crate::plugin_api::run_bounded_output(
        Command::new("/usr/bin/codesign")
            .args(["--display", "--verbose=4"])
            .arg(&helper_app),
    )
    .map_err(|_| io::Error::other("Camera sandbox identity check timed out"))?;
    let identity = String::from_utf8_lossy(&output.stderr);
    if !identity
        .lines()
        .any(|line| line == "Identifier=org.aetherflow.CameraSandbox")
    {
        return Err(io::Error::other(
            "Camera sandbox helper identity is invalid",
        ));
    }
    let output = crate::plugin_api::run_bounded_output(
        Command::new("/usr/bin/codesign")
            .args(["--display", "--entitlements", ":-"])
            .arg(&helper),
    )
    .map_err(|_| io::Error::other("Camera sandbox entitlement check timed out"))?;
    crate::plugin_api::validate_entitlements_output(
        &output.stdout,
        &["com.apple.security.app-sandbox"],
    )
    .map_err(|_| io::Error::other("Camera sandbox entitlements are invalid"))?;
    Ok((helper, host_contents.to_path_buf()))
}

#[cfg(target_os = "macos")]
pub fn capability_status() -> io::Result<HelperCapability> {
    use std::process::Command;
    let (helper_path, host_contents) = verified_helper()?;
    let metadata = std::fs::symlink_metadata(&helper_path)?;
    let modified_unix_nanos = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| invalid("camera helper modification time is invalid"))?
        .as_nanos();
    let output = crate::plugin_api::run_bounded_output(
        Command::new("/usr/bin/shasum")
            .args(["-a", "256"])
            .arg(&helper_path),
    )
    .map_err(|_| io::Error::other("Camera capability hash timed out"))?;
    if !output.status.success() {
        return Err(io::Error::other("Camera capability hash failed"));
    }
    let helper_sha256 = String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if helper_sha256.len() != 64 || !helper_sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid("camera helper hash is invalid"));
    }
    let enrolled =
        std::fs::read_to_string(host_contents.join("Resources/camera-sandbox-helper.sha256"))
            .map_err(|_| io::Error::other("Camera sandbox helper is not enrolled by this app"))?;
    if enrolled.trim() != helper_sha256 {
        return Err(io::Error::other(
            "Camera sandbox helper differs from app enrollment",
        ));
    }
    validate_runtime_manifest(&helper_path)?;
    Ok(HelperCapability {
        helper_path,
        modified_unix_nanos,
        helper_sha256,
    })
}

#[cfg(target_os = "macos")]
fn validate_runtime_manifest(helper: &std::path::Path) -> io::Result<()> {
    use std::process::Command;
    let contents = helper
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or_else(|| invalid("camera helper bundle layout is invalid"))?;
    let resources = contents.join("Resources");
    let manifest_bytes = std::fs::read(resources.join("OpenMVG/MANIFEST.json"))?;
    let manifest = parse_runtime_manifest(&manifest_bytes)?;
    for (relative, expected) in manifest.files.0 {
        let rel = std::path::Path::new(&relative);
        if rel.is_absolute()
            || rel
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            || expected.len() != 64
            || !expected.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(invalid("camera runtime manifest entry is invalid"));
        }
        let path = resources.join("OpenMVG").join(rel);
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|_| invalid("camera runtime resource is missing"))?;
        if !metadata.file_type().is_file() {
            return Err(invalid("camera runtime resource is not a regular file"));
        }
        let output = crate::plugin_api::run_bounded_output(
            Command::new("/usr/bin/shasum")
                .args(["-a", "256"])
                .arg(&path),
        )
        .map_err(|_| io::Error::other("camera runtime hash timed out"))?;
        let output_text = String::from_utf8_lossy(&output.stdout).into_owned();
        let actual = output_text.split_whitespace().next().unwrap_or_default();
        if !output.status.success() || actual != expected {
            return Err(invalid(
                "camera runtime resource hash differs from enrollment",
            ));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn capability_status() -> io::Result<HelperCapability> {
    Err(io::Error::other(
        "Strict Camera analysis requires the macOS sandbox helper",
    ))
}

#[cfg(any(target_os = "macos", test))]
fn finish_worker_response(
    cancelled: bool,
    failure: Option<String>,
    nonzero_exit: bool,
    write_done: bool,
    response: Option<serde_json::Value>,
) -> io::Result<serde_json::Value> {
    if cancelled {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Camera analysis cancelled",
        ));
    }
    if let Some(error) = failure {
        return Err(io::Error::other(error));
    }
    if nonzero_exit {
        return Err(io::Error::other("Camera sandbox helper failed"));
    }
    if !write_done {
        return Err(io::Error::other("Camera request did not finish"));
    }
    response.ok_or_else(|| io::Error::other("Camera helper exited without a result"))
}

#[cfg(target_os = "macos")]
pub fn run_worker(request: Request, cancel: Arc<AtomicBool>) -> io::Result<serde_json::Value> {
    use std::{
        process::{Command, Stdio},
        sync::mpsc,
        thread,
    };
    enum Message {
        Written(Result<(), String>),
        Response(Result<serde_json::Value, String>),
    }
    validate_request(&request.header, &request.frames)?;
    let capability = capability_status()?;
    let mut command = Command::new(capability.helper_path);
    command
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::plugin_api::configure_worker_process_group(&mut command);
    let child = command.spawn()?;
    let mut child = crate::plugin_api::WorkerProcess::new(child);
    let stdin = child
        .child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("camera helper stdin unavailable"))?;
    let stdout = child
        .child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("camera helper stdout unavailable"))?;
    let (tx, rx) = mpsc::channel::<Message>();
    let write_tx = tx.clone();
    let writer = thread::spawn(move || {
        let result = write_request(&mut std::io::BufWriter::new(stdin), &request);
        let _ = write_tx.send(Message::Written(
            result.map_err(|_| "camera request write failed".to_owned()),
        ));
    });
    let reader = thread::spawn(move || {
        let result = match read_response_classified(&mut std::io::BufReader::new(stdout)) {
            Ok(value) => Ok(value),
            Err(ResponseReadError::HelperFailure(message)) => Err(message),
            Err(ResponseReadError::Invalid) => {
                Err("camera helper returned an invalid response".to_owned())
            }
        };
        let _ = tx.send(Message::Response(result));
    });
    let started = Instant::now();
    let mut response = None;
    let mut write_done = false;
    let mut failure = None;
    let mut nonzero_exit = false;
    loop {
        while let Ok(message) = rx.try_recv() {
            match message {
                Message::Written(result) => {
                    write_done = true;
                    if let Err(error) = result {
                        failure = Some(error);
                    }
                }
                Message::Response(result) => match result {
                    Ok(value) => response = Some(value),
                    Err(error) => failure = Some(error),
                },
            }
        }
        if cancel.load(Ordering::Acquire) {
            let _ = terminate_camera_group(&mut child);
            break;
        }
        if started.elapsed() > JOB_TIMEOUT {
            let _ = terminate_camera_group(&mut child);
            failure = Some("Camera analysis exceeded the 30 minute limit".into());
            break;
        }
        if child.has_exited()? {
            nonzero_exit = !child.terminate()?.success();
            break;
        }
        if failure.is_some() {
            let _ = terminate_camera_group(&mut child);
            break;
        }
        thread::sleep(std::time::Duration::from_millis(25));
    }
    let _ = writer.join();
    let _ = reader.join();
    while let Ok(message) = rx.try_recv() {
        match message {
            Message::Written(result) => {
                write_done = true;
                if let Err(error) = result {
                    failure.get_or_insert(error);
                }
            }
            Message::Response(result) => match result {
                Ok(value) => response = Some(value),
                Err(error) => {
                    failure.get_or_insert(error);
                }
            },
        }
    }
    finish_worker_response(
        cancel.load(Ordering::Acquire),
        failure,
        nonzero_exit,
        write_done,
        response,
    )
}

#[cfg(unix)]
fn terminate_camera_group(
    child: &mut crate::plugin_api::WorkerProcess,
) -> io::Result<std::process::ExitStatus> {
    use std::time::Instant;
    let group = child.id() as libc::pid_t;
    let signal_result = unsafe { libc::killpg(group, libc::SIGTERM) };
    if signal_result == 0 {
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        while Instant::now() < deadline {
            if child.has_exited()? {
                return child.terminate();
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
    child.terminate()
}

#[cfg(not(target_os = "macos"))]
pub fn run_worker(_request: Request, _cancel: Arc<AtomicBool>) -> io::Result<serde_json::Value> {
    Err(io::Error::other("Strict Camera analysis requires macOS"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Request {
        let mut png = vec![0; 128];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&640u32.to_be_bytes());
        png[20..24].copy_from_slice(&360u32.to_be_bytes());
        png[24] = 8;
        png[25] = 2;
        make_request(
            800.0,
            4,
            0,
            2,
            (0..3)
                .map(|ordinal| InputFrame {
                    ordinal,
                    width: 640,
                    height: 360,
                    png: {
                        let mut value = png.clone();
                        value[40] = ordinal as u8 + 1;
                        value
                    },
                })
                .collect(),
        )
        .unwrap()
    }

    fn runtime_manifest_json(extra: &str) -> String {
        format!(
            r#"{{"bundle_identifier":"org.aetherflow.CameraSandbox","protocol":1,"files":{{"lib/libx.dylib":"{hash}"}}{extra}}}"#,
            hash = "a".repeat(64),
        )
    }

    #[test]
    fn camera_runtime_manifest_accepts_legacy_and_typed_package_metadata() {
        assert!(parse_runtime_manifest(runtime_manifest_json("").as_bytes()).is_ok());
        let rich = runtime_manifest_json(&format!(
            r#","backend":"OpenMVG 2.1","platform":"macOS arm64","dependency_inventory":[{{"name":"libx.dylib","formula":"example","version":"1.2","sha256":"{}","license_files":["LICENSE"],"license_review":"pending"}}],"license_review":"local evaluation only""#,
            "a".repeat(64)
        ));
        assert!(parse_runtime_manifest(rich.as_bytes()).is_ok());
    }

    #[test]
    fn camera_runtime_manifest_rejects_unknown_duplicate_and_malformed_metadata() {
        for json in [
            runtime_manifest_json(r#","unexpected":true"#),
            runtime_manifest_json(r#","protocol":1"#),
            runtime_manifest_json(r#","backend":7"#),
            runtime_manifest_json(r#","platform":"other""#),
            runtime_manifest_json(&format!(
                r#","dependency_inventory":[{{"name":"libx.dylib","formula":"x","version":"1","sha256":"{}","license_files":[],"license_review":"pending","extra":1}}]"#,
                "a".repeat(64)
            )),
        ] {
            assert!(parse_runtime_manifest(json.as_bytes()).is_err(), "{json}");
        }
        let duplicate_file = format!(
            r#"{{"bundle_identifier":"org.aetherflow.CameraSandbox","protocol":1,"files":{{"lib/libx.dylib":"{hash}","lib/libx.dylib":"{hash}"}}}}"#,
            hash = "a".repeat(64),
        );
        assert!(parse_runtime_manifest(duplicate_file.as_bytes()).is_err());
        let hash_mismatch = runtime_manifest_json(&format!(
            r#","dependency_inventory":[{{"name":"libx.dylib","formula":"x","version":"1","sha256":"{}","license_files":[],"license_review":"pending"}}]"#,
            "b".repeat(64)
        ));
        assert!(parse_runtime_manifest(hash_mismatch.as_bytes()).is_err());
    }

    #[test]
    fn camera_protocol_roundtrips_only_ordinals_scalars_and_pixels() {
        let request = fixture();
        let mut bytes = Vec::new();
        write_request(&mut bytes, &request).unwrap();
        let decoded = read_request(&mut bytes.as_slice()).unwrap();
        assert_eq!(request, decoded);
        let json = serde_json::to_string(&request.header).unwrap();
        assert!(!json.contains("path"));
        assert!(!json.contains("layerId"));
        assert!(!json.contains("runtimeRoot"));
    }

    #[test]
    fn camera_protocol_rejects_oversized_and_malformed_requests() {
        let mut request = fixture();
        request.header.frames[0].width = MAX_LONG_EDGE + 1;
        assert!(validate_request(&request.header, &request.frames).is_err());

        let mut request = fixture();
        let base = request.frames[0].clone();
        for ordinal in 3..19 {
            let mut frame = base.clone();
            frame.ordinal = ordinal;
            request.frames.push(frame);
        }
        request.header.frames = request
            .frames
            .iter()
            .map(|frame| FrameDescriptor {
                ordinal: frame.ordinal,
                width: frame.width,
                height: frame.height,
                png_len: frame.png.len() as u32,
            })
            .collect();
        for frame in &mut request.frames {
            frame.width = 960;
            frame.height = 960;
            frame.png[16..20].copy_from_slice(&960u32.to_be_bytes());
            frame.png[20..24].copy_from_slice(&960u32.to_be_bytes());
        }
        for descriptor in &mut request.header.frames {
            descriptor.width = 960;
            descriptor.height = 960;
        }
        assert!(validate_request(&request.header, &request.frames).is_err());

        let mut request = fixture();
        request.frames[0].png[16..20].copy_from_slice(&320u32.to_be_bytes());
        assert!(validate_request(&request.header, &request.frames).is_err());

        let mut request = fixture();
        request.frames[0].png[24] = 16;
        assert!(validate_request(&request.header, &request.frames).is_err());

        let mut request = fixture();
        request.frames[0].ordinal = 8;
        assert!(validate_request(&request.header, &request.frames).is_err());

        let mut request = fixture();
        request.header.seed_b = 47;
        assert!(validate_request(&request.header, &request.frames).is_err());

        let mut encoded = Vec::new();
        encoded.extend_from_slice(&u32::MAX.to_be_bytes());
        assert!(read_request(&mut encoded.as_slice()).is_err());
    }

    #[test]
    fn response_is_size_bounded_and_json_validated() {
        let mut bytes = Vec::new();
        write_response(&mut bytes, br#"{"views":[],"extrinsics":[]}"#).unwrap();
        assert_eq!(
            read_response(&mut bytes.as_slice()).unwrap()["views"],
            serde_json::json!([])
        );

        let header = ResponseHeader {
            protocol: PROTOCOL_VERSION,
            status: "ok".into(),
            scene_len: (MAX_SCENE_BYTES + 1) as u32,
            error: None,
        };
        let mut bytes = Vec::new();
        write_header(&mut bytes, &header).unwrap();
        assert!(read_response(&mut bytes.as_slice()).is_err());
    }

    fn encoded_error_response(status: &str, scene_len: u32, error: Option<String>) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_header(
            &mut bytes,
            &ResponseHeader {
                protocol: PROTOCOL_VERSION,
                status: status.to_owned(),
                scene_len,
                error,
            },
        )
        .unwrap();
        bytes
    }

    #[test]
    fn declared_solver_errors_are_bounded_and_sanitized() {
        let bytes = encoded_error_response(
            "error",
            0,
            Some("insufficient matches\ntry another frame".to_owned()),
        );
        let error = read_response(&mut bytes.as_slice()).unwrap_err();
        assert_eq!(error.to_string(), "insufficient matches try another frame");

        let bytes = encoded_error_response(
            "error",
            0,
            Some("solver failed at /private/tmp/camera-job".to_owned()),
        );
        let error = read_response(&mut bytes.as_slice()).unwrap_err();
        assert_eq!(error.to_string(), "Camera solver failed");

        let bytes = encoded_error_response("error", 0, None);
        let error = read_response(&mut bytes.as_slice()).unwrap_err();
        assert_eq!(error.to_string(), "Camera solver failed");
    }

    #[test]
    fn malformed_or_oversized_error_responses_remain_protocol_errors() {
        for (status, scene_len, error) in [
            ("error", 1, Some("solver failed".to_owned())),
            ("ok", 0, None),
            ("ok", 1, Some("unexpected error field".to_owned())),
            ("unexpected", 0, Some("solver failed".to_owned())),
            ("error", 0, Some("x".repeat(MAX_HELPER_ERROR_BYTES + 1))),
        ] {
            let bytes = encoded_error_response(status, scene_len, error);
            let parsed = read_response_classified(&mut bytes.as_slice());
            assert!(matches!(parsed, Err(ResponseReadError::Invalid)));
        }
        let mut wrong_version = Vec::new();
        write_header(
            &mut wrong_version,
            &ResponseHeader {
                protocol: PROTOCOL_VERSION + 1,
                status: "error".into(),
                scene_len: 0,
                error: Some("solver failed".into()),
            },
        )
        .unwrap();
        assert!(matches!(
            read_response_classified(&mut wrong_version.as_slice()),
            Err(ResponseReadError::Invalid)
        ));
        let truncated = [0, 0, 0, 1, b'{'];
        assert!(matches!(
            read_response_classified(&mut truncated.as_slice()),
            Err(ResponseReadError::Invalid)
        ));
    }

    #[test]
    fn helper_error_writer_enforces_utf8_byte_limit() {
        let mut bytes = Vec::new();
        write_error_response(&mut bytes, &"é".repeat(MAX_HELPER_ERROR_BYTES)).unwrap();
        let header: ResponseHeader = read_header(&mut bytes.as_slice()).unwrap();
        let message = header.error.unwrap();
        assert!(message.len() <= MAX_HELPER_ERROR_BYTES);
        assert!(message.len() >= MAX_HELPER_ERROR_BYTES - 1);
    }

    #[cfg(unix)]
    #[test]
    fn openmvg_log_diagnostic_is_bounded_sanitized_and_utf8_safe() {
        let hostile = format!(
            "\u{1b}[31mIncremental reconstruction failed\ninput /Users/alice/private/frame.png --output=/private/tmp/job\r\n{}\0 done",
            "x".repeat(8192),
        );
        let message = append_openmvg_log_diagnostic(
            "OpenMVG incremental reconstruction exited with code 1",
            hostile.as_bytes(),
        );
        assert!(message.len() <= MAX_HELPER_ERROR_BYTES);
        assert!(!message.contains('/') && !message.contains('\\'));
        assert!(!message.chars().any(char::is_control));
        assert!(message.contains("[path]"));
        assert!(message.contains("[long token omitted]"));
        assert!(message.starts_with("OpenMVG incremental reconstruction exited with code 1:"));
        assert_eq!(safe_helper_error(Some(message.clone())), message);

        let unicode = "é漢🙂".repeat(400);
        let unicode_message = append_openmvg_log_diagnostic("stage failed", unicode.as_bytes());
        assert!(unicode_message.len() <= MAX_HELPER_ERROR_BYTES);
        assert!(unicode_message.is_char_boundary(unicode_message.len()));
        assert!(!unicode_message.chars().any(char::is_control));
    }

    #[cfg(unix)]
    #[test]
    fn openmvg_log_tail_reads_only_the_bounded_suffix() {
        let path = std::env::temp_dir().join(format!(
            "afs-camera-log-tail-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        struct RemoveFile(std::path::PathBuf);
        impl Drop for RemoveFile {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        std::fs::write(&path, format!("{}\nTAIL-DIAGNOSTIC", "a".repeat(9000))).unwrap();
        let _cleanup = RemoveFile(path.clone());
        let tail = read_openmvg_log_tail(&path).unwrap();
        assert_eq!(tail.len(), MAX_OPENMVG_LOG_TAIL_BYTES as usize);
        let message = append_openmvg_log_diagnostic("stage failed", &tail);
        assert!(message.len() <= MAX_HELPER_ERROR_BYTES);
        assert!(message.ends_with("TAIL-DIAGNOSTIC"));
    }

    #[cfg(unix)]
    #[test]
    fn openmvg_stage_failures_report_fixed_status_and_bounded_log_tail() {
        use std::os::unix::process::ExitStatusExt;

        let exit = std::process::ExitStatus::from_raw(1 << 8);
        let exit_message = append_openmvg_log_diagnostic(
            &openmvg_stage_failure_message(3, &exit),
            b"ERROR: insufficient matches for seed pair",
        );
        assert!(exit_message.starts_with("OpenMVG incremental reconstruction exited with code 1:"));
        assert!(exit_message.ends_with("ERROR: insufficient matches for seed pair"));
        assert!(exit_message.len() <= MAX_HELPER_ERROR_BYTES);
        let mut response = Vec::new();
        write_error_response(&mut response, &exit_message).unwrap();
        assert_eq!(
            read_response(&mut response.as_slice())
                .unwrap_err()
                .to_string(),
            exit_message
        );

        let signal = std::process::ExitStatus::from_raw(libc::SIGABRT);
        let signal_message = append_openmvg_log_diagnostic(
            &openmvg_stage_failure_message(3, &signal),
            b"fatal error",
        );
        assert!(signal_message
            .starts_with("OpenMVG incremental reconstruction terminated by signal 6:"));
        assert!(signal_message.ends_with("fatal error"));
        assert!(signal_message.len() <= MAX_HELPER_ERROR_BYTES);
    }

    #[cfg(unix)]
    #[test]
    fn openmvg_stage_failures_report_only_fixed_stage_and_exit_status() {
        use std::os::unix::process::ExitStatusExt;

        let exited = std::process::ExitStatus::from_raw(1 << 8);
        for (index, label) in [
            "image listing",
            "pair generation",
            "geometric filtering",
            "incremental reconstruction",
            "scene conversion",
        ]
        .into_iter()
        .enumerate()
        {
            let message = openmvg_stage_failure_message(index, &exited);
            assert_eq!(message, format!("OpenMVG {label} exited with code 1"));
            assert!(message.len() <= MAX_HELPER_ERROR_BYTES);
            assert!(!message.contains('/') && !message.contains('\\'));
            let mut response = Vec::new();
            write_error_response(&mut response, &message).unwrap();
            assert_eq!(
                read_response(&mut response.as_slice())
                    .unwrap_err()
                    .to_string(),
                message
            );
        }

        for signal in [libc::SIGABRT, libc::SIGSEGV] {
            let status = std::process::ExitStatus::from_raw(signal);
            let message = openmvg_stage_failure_message(3, &status);
            assert_eq!(
                message,
                format!("OpenMVG incremental reconstruction terminated by signal {signal}")
            );
            let mut response = Vec::new();
            write_error_response(&mut response, &message).unwrap();
            assert_eq!(
                read_response(&mut response.as_slice())
                    .unwrap_err()
                    .to_string(),
                message
            );
        }

        let invalid_index = openmvg_stage_failure_message(usize::MAX, &exited);
        assert_eq!(invalid_index, "bundled OpenMVG stage failed");
        let success = std::process::ExitStatus::from_raw(0);
        assert_eq!(
            openmvg_stage_failure_message(0, &success),
            "bundled OpenMVG stage failed"
        );
    }

    #[test]
    fn declared_or_protocol_response_precedes_generic_nonzero_exit() {
        let solver_error = finish_worker_response(
            false,
            Some("insufficient camera matches".into()),
            true,
            true,
            None,
        )
        .unwrap_err();
        assert_eq!(solver_error.to_string(), "insufficient camera matches");

        let malformed = finish_worker_response(
            false,
            Some("camera helper returned an invalid response".into()),
            true,
            true,
            None,
        )
        .unwrap_err();
        assert_eq!(
            malformed.to_string(),
            "camera helper returned an invalid response"
        );

        let write_failure = finish_worker_response(
            false,
            Some("camera request write failed".into()),
            true,
            false,
            None,
        )
        .unwrap_err();
        assert_eq!(write_failure.to_string(), "camera request write failed");
    }

    #[test]
    fn successful_payload_is_rejected_after_nonzero_helper_exit() {
        let error = finish_worker_response(
            false,
            None,
            true,
            true,
            Some(serde_json::json!({"views": [], "extrinsics": []})),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "Camera sandbox helper failed");
    }

    #[test]
    fn cancellation_takes_precedence_over_response_and_process_errors() {
        let error = finish_worker_response(
            true,
            Some("declared solver failure".into()),
            true,
            true,
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(error.to_string(), "Camera analysis cancelled");
    }

    #[test]
    fn scene_path_fields_are_scrubbed_before_crossing_back_to_host() {
        let mut scene = serde_json::json!({
            "root_path": "/Users/private/Library/Containers/camera/tmp/job",
            "views": [{"value": {"local_path": "/Users/private/source.mov", "filename": "afs_00000.png"}}],
        });
        scrub_paths(&mut scene);
        assert_eq!(scene["root_path"], "");
        assert_eq!(scene["views"][0]["value"]["local_path"], "");
        assert_eq!(scene["views"][0]["value"]["filename"], "afs_00000.png");
    }

    #[test]
    fn helper_png_decoder_rejects_bad_crc_and_accepts_only_8_bit_rgb_or_rgba() {
        use image::{GenericImageView, ImageEncoder};
        let pixels = vec![127u8; 4 * 3 * 3];
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&pixels, 4, 3, image::ExtendedColorType::Rgb8)
            .unwrap();
        let frame = InputFrame {
            ordinal: 0,
            width: 4,
            height: 3,
            png: png.clone(),
        };
        assert_eq!(decode_frame(&frame).unwrap().dimensions(), (4, 3));
        let mut corrupt = frame;
        corrupt.png[41] ^= 0x80;
        assert!(decode_frame(&corrupt).is_err());
    }
}
