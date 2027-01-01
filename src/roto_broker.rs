//! Bounded, path-free wire format for the separately enrolled Roto worker.
//!
//! This module validates and serializes bounded bytes, verifies the separately
//! signed helper and launches it as the fixed MPS-only worker.
use serde::{Deserialize, Serialize};
#[cfg(any(unix, test))]
use std::sync::mpsc;
use std::{
    io::{self, Read, Write},
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
};
#[cfg(unix)]
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

pub const PROTOCOL_VERSION: u32 = 3;
pub const MAX_FRAMES: usize = 48;
pub const MAX_DIMENSION: u32 = 512;
pub const MAX_HEADER_BYTES: usize = 1024 * 1024;
pub const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_RESULT_BYTES: usize = 48 * 1024 * 1024;

/// Identity of the locally installed, signed Roto capability. The UI caches
/// this result for the Studio session; worker launch independently rechecks
/// the signature before every analysis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperCapability {
    pub bundle_identifier: String,
    pub helper_path: PathBuf,
    pub helper_modified_unix_nanos: u128,
    pub helper_sha256: String,
    pub gpu_device: String,
    pub torch_version: String,
    pub fallback_disabled: bool,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(target_os = "macos")]
struct GpuProbeResult {
    protocol: u32,
    status: String,
    backend: String,
    device: String,
    torch_version: String,
    fallback_disabled: bool,
    matmul_device: String,
    conv_device: String,
    position_resize_device: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputFrame {
    pub ordinal: u32,
    pub width: u32,
    pub height: u32,
    /// Packed RGB8, row-major, exactly width * height * 3 bytes.
    pub rgb: Vec<u8>,
    /// Optional packed L8 prior selection mask.
    pub prior_mask: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputFrameDescriptor {
    pub ordinal: u32,
    pub width: u32,
    pub height: u32,
    pub rgb_len: u32,
    pub prior_mask_len: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestHeader {
    pub protocol: u32,
    pub operation: String,
    pub token: String,
    pub device: String,
    pub seed_ordinal: u32,
    pub reverse: bool,
    pub band: f64,
    pub refine_only: bool,
    pub frames: Vec<InputFrameDescriptor>,
    pub strokes: Vec<WireStroke>,
}

/// Scrubbed prompt data. Authored stroke IDs and source frame numbers never
/// cross the helper boundary; coordinates are in transmitted raster pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireStroke {
    pub ordinal: u32,
    pub mode: String,
    pub radius: f64,
    pub points: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultFrameDescriptor {
    pub ordinal: u32,
    pub width: u32,
    pub height: u32,
    pub alpha16_len: u32,
    pub selection8_len: u32,
    #[serde(default)]
    pub absent: bool,
    #[serde(default)]
    pub presence_logit: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResponseHeader {
    pub protocol: u32,
    pub operation: String,
    pub token: String,
    pub alpha_ready: bool,
    pub frames: Vec<ResultFrameDescriptor>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutputFrame {
    pub ordinal: u32,
    pub width: u32,
    pub height: u32,
    /// Packed little-endian linear u16 coverage.
    pub alpha16_le: Vec<u8>,
    /// Packed L8 selection values.
    pub selection8: Vec<u8>,
    pub absent: bool,
    pub presence_logit: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedResponse {
    pub token: String,
    pub alpha_ready: bool,
    pub frames: Vec<OutputFrame>,
}

/// Convert authored source-coordinate strokes to the broker's local ordinal
/// and transmitted raster coordinate space. Stroke IDs and absolute frame
/// numbers are intentionally discarded.
pub fn wire_strokes(
    strokes: &[crate::roto::Stroke],
    first_frame: i64,
    source_size: [u32; 2],
    dimensions_by_ordinal: &[(u32, u32, u32)],
) -> io::Result<Vec<WireStroke>> {
    if source_size.contains(&0) || source_size.iter().any(|dimension| *dimension > 16_384) {
        return Err(invalid("invalid Roto source dimensions"));
    }
    let dimensions = dimensions_by_ordinal
        .iter()
        .map(|(ordinal, width, height)| (*ordinal, (*width as f64, *height as f64)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut result = Vec::new();
    for stroke in strokes {
        let ordinal = stroke
            .frame
            .checked_sub(first_frame)
            .and_then(|value| u32::try_from(value).ok());
        let Some(ordinal) = ordinal else {
            continue;
        };
        let Some(&(width, height)) = dimensions.get(&ordinal) else {
            continue;
        };
        let scale_x = width / source_size[0] as f64;
        let scale_y = height / source_size[1] as f64;
        if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
            return Err(invalid("invalid broker stroke scale"));
        }
        let points = stroke
            .points
            .iter()
            .map(|point| [point[0] * scale_x, point[1] * scale_y])
            .collect();
        result.push(WireStroke {
            ordinal,
            mode: stroke.mode.clone(),
            radius: stroke.radius * (scale_x + scale_y) * 0.5,
            points,
        });
    }
    validate_strokes(
        &dimensions_by_ordinal
            .iter()
            .map(|(ordinal, width, height)| InputFrameDescriptor {
                ordinal: *ordinal,
                width: *width,
                height: *height,
                rgb_len: (*width).saturating_mul(*height).saturating_mul(3),
                prior_mask_len: 0,
            })
            .collect::<Vec<_>>(),
        &result,
    )?;
    Ok(result)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn pixels(width: u32, height: u32) -> io::Result<usize> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(invalid("invalid broker frame dimensions"));
    }
    (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| invalid("broker frame dimensions overflow"))
}

fn read_header<R: Read, T: for<'de> Deserialize<'de>>(reader: &mut R) -> io::Result<T> {
    let mut length = [0; 4];
    reader.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > MAX_HEADER_BYTES {
        return Err(invalid("broker header exceeds limit"));
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|_| invalid("malformed broker header"))
}

fn write_header<W: Write, T: Serialize>(writer: &mut W, header: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(header).map_err(|_| invalid("cannot encode broker header"))?;
    if bytes.is_empty() || bytes.len() > MAX_HEADER_BYTES || bytes.len() > u32::MAX as usize {
        return Err(invalid("broker header exceeds limit"));
    }
    writer.write_all(&(bytes.len() as u32).to_be_bytes())?;
    writer.write_all(&bytes)
}

fn validate_token(token: &str) -> io::Result<()> {
    if token.len() != 32 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid("invalid broker token"));
    }
    Ok(())
}

fn validate_strokes(
    descriptors: &[InputFrameDescriptor],
    strokes: &[WireStroke],
) -> io::Result<()> {
    let by_ordinal = descriptors
        .iter()
        .map(|frame| (frame.ordinal, (frame.width as f64, frame.height as f64)))
        .collect::<std::collections::BTreeMap<_, _>>();
    for stroke in strokes {
        let Some(&(width, height)) = by_ordinal.get(&stroke.ordinal) else {
            return Err(invalid("stroke references unknown broker ordinal"));
        };
        if ![
            "foreground",
            "background",
            "unknown",
            "known_foreground",
            "known_background",
        ]
        .contains(&stroke.mode.as_str())
            || !stroke.radius.is_finite()
            || !(0.5..=512.0).contains(&stroke.radius)
            || stroke.points.is_empty()
            || stroke.points.len() > 4096
            || stroke.points.iter().any(|point| {
                !point[0].is_finite()
                    || !point[1].is_finite()
                    || point[0] < 0.0
                    || point[1] < 0.0
                    || point[0] >= width
                    || point[1] >= height
            })
        {
            return Err(invalid("invalid broker stroke"));
        }
    }
    Ok(())
}

pub fn random_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[allow(clippy::too_many_arguments)] // Keep each serialized protocol field explicit at this audited boundary.
pub fn write_request<W: Write>(
    writer: &mut W,
    token: &str,
    seed_ordinal: u32,
    reverse: bool,
    band: f64,
    refine_only: bool,
    frames: &[InputFrame],
    strokes: &[WireStroke],
) -> io::Result<()> {
    validate_token(token)?;
    if frames.is_empty() || frames.len() > MAX_FRAMES || strokes.len() > 256 {
        return Err(invalid("broker frame or stroke count exceeds limit"));
    }
    if !band.is_finite() || !(1.0..=32.0).contains(&band) {
        return Err(invalid("invalid broker refinement band"));
    }
    let mut ordinals = std::collections::BTreeSet::new();
    let mut aggregate = 0usize;
    let mut descriptors = Vec::with_capacity(frames.len());
    for frame in frames {
        let count = pixels(frame.width, frame.height)?;
        let rgb_len = count
            .checked_mul(3)
            .ok_or_else(|| invalid("input size overflow"))?;
        let prior_len = frame.prior_mask.as_ref().map_or(0, Vec::len);
        if !ordinals.insert(frame.ordinal)
            || frame.rgb.len() != rgb_len
            || (prior_len != 0 && prior_len != count)
        {
            return Err(invalid("invalid or duplicate broker input frame"));
        }
        aggregate = aggregate
            .checked_add(rgb_len)
            .and_then(|total| total.checked_add(prior_len))
            .ok_or_else(|| invalid("broker input size overflow"))?;
        if aggregate > MAX_INPUT_BYTES {
            return Err(invalid("broker input exceeds limit"));
        }
        descriptors.push(InputFrameDescriptor {
            ordinal: frame.ordinal,
            width: frame.width,
            height: frame.height,
            rgb_len: u32::try_from(rgb_len).map_err(|_| invalid("input frame too large"))?,
            prior_mask_len: u32::try_from(prior_len)
                .map_err(|_| invalid("prior mask too large"))?,
        });
    }
    if !ordinals.contains(&seed_ordinal) {
        return Err(invalid("seed ordinal is absent"));
    }
    let header = RequestHeader {
        protocol: PROTOCOL_VERSION,
        operation: "analyze".into(),
        token: token.into(),
        device: "mps".into(),
        seed_ordinal,
        reverse,
        band,
        refine_only,
        frames: descriptors,
        strokes: strokes.to_vec(),
    };
    validate_strokes(&header.frames, &header.strokes)?;
    write_header(writer, &header)?;
    for (frame, descriptor) in frames.iter().zip(&header.frames) {
        writer.write_all(&frame.rgb)?;
        if descriptor.prior_mask_len != 0 {
            writer.write_all(frame.prior_mask.as_ref().expect("validated prior mask"))?;
        }
    }
    writer.flush()
}

pub fn read_request<R: Read>(reader: &mut R) -> io::Result<(RequestHeader, Vec<InputFrame>)> {
    let header: RequestHeader = read_header(reader)?;
    validate_token(&header.token)?;
    if header.protocol != PROTOCOL_VERSION
        || header.operation != "analyze"
        || header.device != "mps"
        || header.frames.is_empty()
        || header.frames.len() > MAX_FRAMES
        || header.strokes.len() > 256
        || !header.band.is_finite()
        || !(1.0..=32.0).contains(&header.band)
    {
        return Err(invalid("unsupported or invalid broker request"));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut aggregate = 0usize;
    for frame in &header.frames {
        let count = pixels(frame.width, frame.height)?;
        let expected_rgb = count
            .checked_mul(3)
            .ok_or_else(|| invalid("input size overflow"))?;
        if !seen.insert(frame.ordinal)
            || frame.rgb_len as usize != expected_rgb
            || (frame.prior_mask_len != 0 && frame.prior_mask_len as usize != count)
        {
            return Err(invalid("invalid or duplicate broker input descriptor"));
        }
        aggregate = aggregate
            .checked_add(frame.rgb_len as usize)
            .and_then(|value| value.checked_add(frame.prior_mask_len as usize))
            .ok_or_else(|| invalid("broker input size overflow"))?;
    }
    if aggregate > MAX_INPUT_BYTES || !seen.contains(&header.seed_ordinal) {
        return Err(invalid("broker input exceeds limit or lacks seed"));
    }
    validate_strokes(&header.frames, &header.strokes)?;
    let mut frames = Vec::with_capacity(header.frames.len());
    for descriptor in &header.frames {
        let mut rgb = vec![0; descriptor.rgb_len as usize];
        reader.read_exact(&mut rgb)?;
        let prior_mask = if descriptor.prior_mask_len == 0 {
            None
        } else {
            let mut mask = vec![0; descriptor.prior_mask_len as usize];
            reader.read_exact(&mut mask)?;
            Some(mask)
        };
        frames.push(InputFrame {
            ordinal: descriptor.ordinal,
            width: descriptor.width,
            height: descriptor.height,
            rgb,
            prior_mask,
        });
    }
    Ok((header, frames))
}

pub fn write_response<W: Write>(
    writer: &mut W,
    token: &str,
    frames: &[OutputFrame],
) -> io::Result<()> {
    let alpha_ready = frames.iter().all(|frame| !frame.alpha16_le.is_empty());
    write_response_with_alpha_ready(writer, token, frames, alpha_ready)
}

pub fn write_response_with_alpha_ready<W: Write>(
    writer: &mut W,
    token: &str,
    frames: &[OutputFrame],
    alpha_ready: bool,
) -> io::Result<()> {
    validate_token(token)?;
    if frames.is_empty() || frames.len() > MAX_FRAMES {
        return Err(invalid("invalid broker result count"));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut total = 0usize;
    let mut descriptors = Vec::with_capacity(frames.len());
    for frame in frames {
        let count = pixels(frame.width, frame.height)?;
        let expected_alpha_len = if alpha_ready {
            count
                .checked_mul(2)
                .ok_or_else(|| invalid("output size overflow"))?
        } else {
            0
        };
        if !seen.insert(frame.ordinal)
            || frame.alpha16_le.len() != expected_alpha_len
            || frame.selection8.len() != count
        {
            return Err(invalid("invalid or duplicate broker result frame"));
        }
        total = total
            .checked_add(expected_alpha_len)
            .and_then(|value| value.checked_add(count))
            .ok_or_else(|| invalid("broker result size overflow"))?;
        if total > MAX_RESULT_BYTES {
            return Err(invalid("broker result exceeds limit"));
        }
        descriptors.push(ResultFrameDescriptor {
            ordinal: frame.ordinal,
            width: frame.width,
            height: frame.height,
            alpha16_len: u32::try_from(expected_alpha_len)
                .map_err(|_| invalid("alpha too large"))?,
            selection8_len: u32::try_from(count).map_err(|_| invalid("mask too large"))?,
            absent: frame.absent,
            presence_logit: frame.presence_logit,
        });
    }
    write_header(
        writer,
        &ResponseHeader {
            protocol: PROTOCOL_VERSION,
            operation: "complete".into(),
            token: token.into(),
            alpha_ready,
            frames: descriptors,
        },
    )?;
    for frame in frames {
        writer.write_all(&frame.alpha16_le)?;
        writer.write_all(&frame.selection8)?;
    }
    writer.flush()
}

pub fn read_response<R: Read>(
    reader: &mut R,
    expected_token: &str,
    expected: &[(u32, u32, u32)],
) -> io::Result<ValidatedResponse> {
    validate_token(expected_token)?;
    if expected.is_empty() || expected.len() > MAX_FRAMES {
        return Err(invalid("invalid expected result set"));
    }
    let header: ResponseHeader = read_header(reader)?;
    if header.protocol != PROTOCOL_VERSION
        || header.operation != "complete"
        || header.token != expected_token
        || header.frames.len() != expected.len()
    {
        return Err(invalid("broker result identity mismatch"));
    }
    let mut expected_map = std::collections::BTreeMap::new();
    for (ordinal, width, height) in expected {
        if pixels(*width, *height).is_err()
            || expected_map.insert(*ordinal, (*width, *height)).is_some()
        {
            return Err(invalid("invalid expected result map"));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut total = 0usize;
    for frame in &header.frames {
        let Some(&(width, height)) = expected_map.get(&frame.ordinal) else {
            return Err(invalid("unknown broker result ordinal"));
        };
        let count = pixels(width, height)?;
        let expected_alpha_len = if header.alpha_ready {
            count
                .checked_mul(2)
                .ok_or_else(|| invalid("output size overflow"))?
        } else {
            0
        };
        if !seen.insert(frame.ordinal)
            || frame.width != width
            || frame.height != height
            || frame.alpha16_len as usize != expected_alpha_len
            || frame.selection8_len as usize != count
            || frame
                .presence_logit
                .is_some_and(|value| !value.is_finite() || (frame.absent && value > 0.0))
        {
            return Err(invalid("invalid or duplicate broker result descriptor"));
        }
        total = total
            .checked_add(expected_alpha_len)
            .and_then(|value| value.checked_add(count))
            .ok_or_else(|| invalid("broker result size overflow"))?;
        if total > MAX_RESULT_BYTES {
            return Err(invalid("broker result exceeds limit"));
        }
    }
    if seen.len() != expected_map.len() {
        return Err(invalid("incomplete broker result set"));
    }
    let mut frames = Vec::with_capacity(header.frames.len());
    for descriptor in header.frames {
        let mut alpha16_le = vec![0; descriptor.alpha16_len as usize];
        reader.read_exact(&mut alpha16_le)?;
        let mut selection8 = vec![0; descriptor.selection8_len as usize];
        reader.read_exact(&mut selection8)?;
        frames.push(OutputFrame {
            absent: descriptor.absent,
            presence_logit: descriptor.presence_logit,
            ordinal: descriptor.ordinal,
            width: descriptor.width,
            height: descriptor.height,
            alpha16_le,
            selection8,
        });
    }
    Ok(ValidatedResponse {
        token: header.token,
        alpha_ready: header.alpha_ready,
        frames,
    })
}

/// Call only after the child process has exited and its stdout pipe has closed.
/// Keeping this separate from `read_response` prevents waiting on EOF while a
/// still-running worker is stuck after emitting a response.
pub fn ensure_eof_after_exit<R: Read>(reader: &mut R) -> io::Result<()> {
    let mut trailing = [0];
    if reader.read(&mut trailing)? != 0 {
        return Err(invalid("trailing broker response bytes"));
    }
    Ok(())
}

#[cfg(test)]
mod seed_stream_tests {
    use super::*;
    const TOKEN: &str = "0123456789abcdef0123456789abcdef";
    fn preview(wire: &mut Vec<u8>, attempt: u32, ordinal: u32) {
        write_header(wire,&serde_json::json!({"protocol":PROTOCOL_VERSION,"operation":"seed","token":TOKEN,"attempt":attempt,"ordinal":ordinal,"width":2,"height":2,"selection8_len":4})).unwrap();
        wire.extend_from_slice(&[0, 255, 255, 0]);
    }
    fn complete(wire: &mut Vec<u8>) {
        write_response_with_alpha_ready(
            wire,
            TOKEN,
            &[OutputFrame {
                ordinal: 0,
                width: 2,
                height: 2,
                selection8: vec![0, 255, 255, 0],
                alpha16_le: vec![],
                absent: false,
                presence_logit: Some(5.),
            }],
            false,
        )
        .unwrap();
    }
    #[test]
    fn seed_retry_is_bounded_and_acknowledged_before_completion() {
        let mut wire = vec![];
        preview(&mut wire, 0, 0);
        preview(&mut wire, 1, 0);
        complete(&mut wire);
        let (tx, rx) = mpsc::channel();
        let mut attempts = 0;
        let gate: SeedGate = Box::new(move |_| {
            attempts += 1;
            Ok(attempts == 1)
        });
        let r = read_seed_stream(
            &mut wire.as_slice(),
            TOKEN,
            &[(0, 2, 2)],
            0,
            Some(gate),
            &tx,
        )
        .unwrap();
        assert_eq!(r.frames.len(), 1);
        assert!(matches!(
            rx.try_recv().unwrap(),
            WriterControl::SeedDecision {
                attempt: 0,
                retry: true
            }
        ));
        assert!(matches!(
            rx.try_recv().unwrap(),
            WriterControl::SeedDecision {
                attempt: 1,
                retry: false
            }
        ));
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn seed_stream_refuses_skipped_wrong_duplicate_and_exhausted_previews() {
        for case in 0..5 {
            let mut wire = vec![];
            match case {
                0 => complete(&mut wire),
                1 => preview(&mut wire, 0, 7),
                2 => preview(&mut wire, 1, 0),
                3 => {
                    preview(&mut wire, 0, 0);
                    preview(&mut wire, 0, 0);
                }
                _ => {
                    preview(&mut wire, 0, 0);
                    preview(&mut wire, 1, 0);
                }
            }
            let (tx, _rx) = mpsc::channel();
            let gate: SeedGate = Box::new(|_| Ok(true));
            assert!(
                read_seed_stream(
                    &mut wire.as_slice(),
                    TOKEN,
                    &[(0, 2, 2)],
                    0,
                    Some(gate),
                    &tx
                )
                .is_err(),
                "case {case}"
            );
        }
    }
    #[test]
    fn seed_stream_refuses_duplicate_json_fields_without_normalizing() {
        let body = format!(
            r#"{{"protocol":3,"protocol":3,"operation":"seed","token":"{TOKEN}","attempt":0,"ordinal":0,"width":2,"height":2,"selection8_len":4}}"#
        );
        let mut wire = vec![];
        wire.extend_from_slice(&(body.len() as u32).to_be_bytes());
        wire.extend_from_slice(body.as_bytes());
        wire.extend_from_slice(&[0; 4]);
        let (tx, _rx) = mpsc::channel();
        assert!(read_seed_stream(
            &mut wire.as_slice(),
            TOKEN,
            &[(0, 2, 2)],
            0,
            Some(Box::new(|_| Ok(false))),
            &tx
        )
        .is_err());
    }
    #[test]
    fn absence_metadata_refuses_nonfinite_and_positive_presence() {
        for presence in [serde_json::json!(1.0), serde_json::json!(1e300)] {
            let header = serde_json::json!({"protocol":PROTOCOL_VERSION,"operation":"complete","token":TOKEN,"alpha_ready":false,"frames":[{"ordinal":0,"width":2,"height":2,"alpha16_len":0,"selection8_len":4,"absent":true,"presence_logit":presence}]});
            let mut wire = vec![];
            write_header(&mut wire, &header).unwrap();
            wire.extend_from_slice(&[0; 4]);
            assert!(read_response(&mut wire.as_slice(), TOKEN, &[(0, 2, 2)]).is_err());
        }
    }
}

pub(crate) type SeedGate = Box<dyn FnMut(&OutputFrame) -> io::Result<bool> + Send>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(any(unix, test))]
struct SeedHeader {
    protocol: u32,
    operation: String,
    token: String,
    attempt: u32,
    ordinal: u32,
    width: u32,
    height: u32,
    selection8_len: u32,
}

/// At most two bounded seed previews precede the final response. A callback
/// returns true only for the single permitted retry after solver non-convergence.
/// Raw header bytes are retained so strict serde parsing still refuses duplicate
/// fields rather than normalizing them through a JSON value.
#[cfg(any(unix, test))]
fn read_seed_stream<R: Read>(
    reader: &mut R,
    token: &str,
    expected: &[(u32, u32, u32)],
    seed_ordinal: u32,
    gate: Option<SeedGate>,
    control: &mpsc::Sender<WriterControl>,
) -> io::Result<ValidatedResponse> {
    read_seed_stream_with(reader, token, expected, seed_ordinal, gate, |attempt, retry| {
        control.send(WriterControl::SeedDecision { attempt, retry })
            .map_err(|_| io::Error::other("seed control writer stopped"))
    })
}

#[cfg(any(unix, test))]
fn read_seed_stream_with<R: Read>(
    reader: &mut R, token: &str, expected: &[(u32, u32, u32)],
    seed_ordinal: u32, mut gate: Option<SeedGate>,
    mut decision: impl FnMut(u32, bool) -> io::Result<()>,
) -> io::Result<ValidatedResponse> {
    let mut attempt = 0;
    let mut accepted = false;
    loop {
        let mut length_bytes = [0u8; 4];
        reader.read_exact(&mut length_bytes)?;
        let length = u32::from_be_bytes(length_bytes) as usize;
        if length == 0 || length > MAX_HEADER_BYTES {
            return Err(invalid("seed stream header exceeds limit"));
        }
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes)?;
        let hint: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| invalid("malformed seed stream header"))?;
        if hint.get("operation").and_then(|v| v.as_str()) == Some("complete") {
            if gate.is_some() && !accepted {
                return Err(invalid("worker completed without an accepted seed"));
            }
            let prefix = [length_bytes.as_slice(), bytes.as_slice()].concat();
            return read_response(
                &mut std::io::Cursor::new(prefix).chain(reader),
                token,
                expected,
            );
        }
        let header: SeedHeader =
            serde_json::from_slice(&bytes).map_err(|_| invalid("invalid seed preview header"))?;
        let dimensions = expected
            .iter()
            .find(|(ordinal, _, _)| *ordinal == seed_ordinal);
        let count = pixels(header.width, header.height)?;
        if gate.is_none()
            || accepted
            || attempt > 1
            || header.protocol != PROTOCOL_VERSION
            || header.operation != "seed"
            || header.token != token
            || header.attempt != attempt
            || header.ordinal != seed_ordinal
            || dimensions != Some(&(header.ordinal, header.width, header.height))
            || header.selection8_len as usize != count
        {
            return Err(invalid("seed preview identity or attempt mismatch"));
        }
        let mut selection8 = vec![0; count];
        reader.read_exact(&mut selection8)?;
        let frame = OutputFrame {
            ordinal: header.ordinal,
            width: header.width,
            height: header.height,
            selection8,
            alpha16_le: Vec::new(),
            absent: false,
            presence_logit: None,
        };
        let retry = gate.as_mut().ok_or_else(|| invalid("missing seed gate"))?(&frame)?;
        if retry && attempt != 0 {
            return Err(invalid("seed retry exhausted"));
        }
        decision(attempt, retry)?;
        accepted = !retry;
        attempt += 1;
    }
}

#[cfg(any(unix, test))]
enum WriterControl {
    SeedDecision {
        attempt: u32,
        retry: bool,
    },
    #[cfg(unix)]
    Cancel,
    #[cfg(unix)]
    Close,
}

#[cfg(unix)]
fn classify_response_reader_error(error: io::Error, cancellation_started: bool) -> io::Error {
    if cancellation_started && error.kind() == io::ErrorKind::UnexpectedEof {
        io::Error::new(
            io::ErrorKind::Interrupted,
            format!("Roto broker cancelled after response stream ended: {error}"),
        )
    } else {
        error
    }
}

#[cfg(unix)]
fn check_trailing_nonblocking(stream: &mut std::process::ChildStdout) -> io::Result<bool> {
    use std::os::fd::AsRawFd;
    let fd = stream.as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut byte = [0];
    let result = stream.read(&mut byte);
    let restore = unsafe { libc::fcntl(fd, libc::F_SETFL, flags) };
    if restore < 0 {
        return Err(io::Error::last_os_error());
    }
    match result {
        Ok(0) => Ok(true),
        Ok(_) => Err(invalid("trailing broker response bytes")),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
        Err(error) => Err(error),
    }
}

/// Run a caller-created, already-verified fixed Roto helper. The function is
/// crate-private so arbitrary commands cannot escape through the public API.
/// Request I/O runs off-thread; cancellation remains responsive while large
/// payloads are crossing a pipe, and every terminal path reaps the process
/// group before joining pipe workers.
#[cfg(target_os = "macos")]
fn enrolled_roto_app_path() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let contents = executable
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("Studio executable is outside its app bundle"))?;
    Ok(contents.join("Helpers/AetherFlowRotoSandbox.app"))
}

#[cfg(target_os = "macos")]
fn verified_roto_helper() -> io::Result<PathBuf> {
    fn check(command: &mut Command) -> io::Result<std::process::Output> {
        crate::plugin_api::run_bounded_output(command)
            .map_err(|_| io::Error::other("Roto sandbox signature verification failed"))
    }
    fn display_entitlements(path: &Path, expected: &[&str]) -> io::Result<()> {
        let result = check(
            Command::new("/usr/bin/codesign")
                .args(["--display", "--entitlements", ":-"])
                .arg(path),
        )?;
        crate::plugin_api::validate_entitlements_output(&result.stdout, expected)
            .map_err(|_| io::Error::other("Roto sandbox entitlements are invalid"))
    }
    let app = enrolled_roto_app_path()?;
    let app_contents = app.join("Contents");
    let helper = app_contents.join("MacOS/afs-roto-sandbox");
    let worker = app_contents.join("Resources/afs-roto/afs-roto");
    for path in [&helper, &worker] {
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|_| io::Error::other("Roto sandbox resource is missing"))?;
        if !metadata.file_type().is_file() {
            return Err(io::Error::other(
                "Roto sandbox resource is not a regular file",
            ));
        }
    }
    let verified = check(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--deep"])
            .arg(&app),
    )?;
    if !verified.status.success() {
        return Err(io::Error::other("Roto sandbox helper signature is invalid"));
    }
    let identity = check(
        Command::new("/usr/bin/codesign")
            .args(["--display", "--verbose=4"])
            .arg(&app),
    )?;
    let diagnostic = String::from_utf8_lossy(&identity.stderr);
    if !diagnostic
        .lines()
        .any(|line| line == "Identifier=org.aetherflow.RotoSandbox")
    {
        return Err(io::Error::other("Roto sandbox helper identity is invalid"));
    }
    display_entitlements(&helper, &["com.apple.security.app-sandbox"])?;
    display_entitlements(
        &worker,
        &[
            "com.apple.security.app-sandbox",
            "com.apple.security.inherit",
        ],
    )?;
    Ok(helper)
}

/// One successful device probe for a single, already-verified enrollment in
/// this process. This is not an attestation cache. Every caller must first
/// revalidate the current signed bundle, entitlements and manifests.
#[cfg(any(target_os = "macos", all(test, unix)))]
struct VerifiedProbeCache<K, T>(std::sync::Mutex<Option<(K, T, Instant)>>);

#[cfg(any(target_os = "macos", all(test, unix)))]
impl<K: PartialEq, T: Clone> VerifiedProbeCache<K, T> {
    const fn new() -> Self { Self(std::sync::Mutex::new(None)) }

    fn after_verified(&self, key: K, ttl: Duration,
        run: impl FnOnce() -> io::Result<T>) -> io::Result<(T, bool)>
    {
        let mut slot = self.0.lock().map_err(|_| io::Error::other("Roto MPS probe lock unavailable"))?;
        if let Some((previous, result, at)) = slot.as_ref() {
            if previous == &key && at.elapsed() < ttl { return Ok((result.clone(), true)); }
        }
        // A failed or new enrollment cannot fall back to an older result.
        *slot = None;
        let result = run()?;
        *slot = Some((key, result.clone(), Instant::now()));
        Ok((result, false))
    }
}

#[cfg(target_os = "macos")]
#[derive(PartialEq)]
struct VerifiedProbeIdentity {
    helper: PathBuf,
    helper_hash: String,
    worker_hash: String,
    manifest_hash: String,
    resource_seal_hash: String,
    checkpoint_hash: String,
}

#[cfg(target_os = "macos")]
static LOCAL_VERIFIED_MPS_PROBE: VerifiedProbeCache<VerifiedProbeIdentity, GpuProbeResult> =
    VerifiedProbeCache::new();

#[cfg(target_os = "macos")]
fn run_verified_device_probe(helper: &Path) -> io::Result<GpuProbeResult> {
    let began = Instant::now();
    let result = (|| {
        let output = crate::plugin_api::run_bounded_output(Command::new(helper).arg("--mps-probe"))
            .map_err(|_| io::Error::other("Roto sandbox MPS probe timed out"))?;
        let probe: GpuProbeResult = serde_json::from_slice(&output.stdout)
            .map_err(|_| io::Error::other("Roto sandbox MPS probe returned invalid data"))?;
        if !output.status.success()
            || probe.protocol != 1
            || probe.status != "pass"
            || probe.backend != "mps"
            || probe.device != "mps:0"
            || probe.torch_version != "2.5.1"
            || !probe.fallback_disabled
            || probe.matmul_device != probe.device
            || probe.conv_device != probe.device
            || probe.position_resize_device != probe.device
        {
            return Err(io::Error::other(
                "Roto sandbox could not verify MPS operators with CPU fallback disabled",
            ));
        }
        Ok(probe)
    })();
    local_roto_stage("mps_probe_process", began.elapsed(), result.is_ok());
    result
}

/// Performs the one-time UI capability probe off the UI thread. It binds the
/// result to the signed helper's identity, file modification time and digest,
/// and verifies the package manifest against the active model registry.
#[cfg(target_os = "macos")]
pub fn capability_status() -> io::Result<HelperCapability> {
    fn digest(path: &Path) -> io::Result<String> {
        let output = crate::plugin_api::run_bounded_output(
            Command::new("/usr/bin/shasum")
                .args(["-a", "256"])
                .arg(path),
        )
        .map_err(|_| io::Error::other("Roto capability hash timed out"))?;
        if !output.status.success() {
            return Err(io::Error::other("Roto capability hash failed"));
        }
        let line = String::from_utf8_lossy(&output.stdout);
        let hash = line.split_whitespace().next().unwrap_or_default();
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(io::Error::other("Roto capability hash output is invalid"));
        }
        Ok(hash.to_ascii_lowercase())
    }

    let helper = verified_roto_helper()?;
    let contents = helper
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("Roto helper bundle layout is invalid"))?;
    let app = contents
        .parent()
        .ok_or_else(|| io::Error::other("Roto helper bundle layout is invalid"))?;
    let resources = contents.join("Resources");
    let manifest_path = resources.join("roto-sandbox-bundle.json");
    let model_manifest_path = resources.join("roto-model/model-manifest.json");
    let worker = resources.join("afs-roto/afs-roto");
    let model = resources.join("roto-model/sam2.1_hiera_small.pt");
    let metadata = std::fs::symlink_metadata(&helper)
        .map_err(|_| io::Error::other("Roto sandbox helper is missing"))?;
    if !metadata.file_type().is_file() {
        return Err(io::Error::other(
            "Roto sandbox helper is not a regular file",
        ));
    }
    let modified = metadata
        .modified()
        .map_err(|_| io::Error::other("Roto sandbox helper modification time is unavailable"))?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| io::Error::other("Roto sandbox helper modification time is invalid"))?
        .as_nanos();
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(&manifest_path)
            .map_err(|_| io::Error::other("Roto sandbox package manifest is missing"))?,
    )
    .map_err(|_| io::Error::other("Roto sandbox package manifest is invalid"))?;
    let model_manifest = std::fs::read(&model_manifest_path)
        .map_err(|_| io::Error::other("Roto model manifest is missing"))?;
    let expected_model_manifest = include_bytes!("../native/roto/model-manifest.json");
    if model_manifest != expected_model_manifest {
        return Err(io::Error::other(
            "Roto model manifest is not the enrolled version",
        ));
    }
    let expected_model: serde_json::Value = serde_json::from_slice(expected_model_manifest)
        .map_err(|_| io::Error::other("Enrolled Roto model manifest is invalid"))?;
    let helper_hash = digest(&helper)?;
    let worker_hash = digest(&worker)?;
    let verified_manifest_hash = if let Some((helper_pin, worker_pin, manifest_pin)) = LOCAL_COMBINED_ROTO_PINS {
        let manifest_hash = digest(&manifest_path)?;
        if helper_hash != helper_pin || worker_hash != worker_pin || manifest_hash != manifest_pin {
            return Err(io::Error::other("Combined local Roto enrollment pin mismatch"));
        }
        Some(manifest_hash)
    } else { None };

    let model_hash = if model.is_file() {
        digest(&model)?
    } else if manifest
        .get("model_included")
        .and_then(serde_json::Value::as_bool)
        == Some(false)
        && manifest
            .get("external_model_transport")
            .and_then(serde_json::Value::as_str)
            == Some("stdio-checkpoint-v1")
    {
        expected_model
            .get("sha256")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| io::Error::other("Enrolled Roto checkpoint hash is missing"))?
            .to_owned()
    } else {
        return Err(io::Error::other(
            "Roto checkpoint is absent and external transport is not enrolled",
        ));
    };
    let host_executable = std::env::current_exe()?;
    let host_contents = host_executable
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("Studio app bundle layout is invalid"))?;
    let enrolled_helper_hash =
        std::fs::read_to_string(host_contents.join("Resources/roto-sandbox-helper.sha256"))
            .map_err(|_| io::Error::other("Roto helper is not enrolled by this app bundle"))?;
    if enrolled_helper_hash.trim() != helper_hash {
        return Err(io::Error::other(
            "Roto helper hash differs from the app enrollment",
        ));
    }
    validate_enrolled_resources(&manifest, &expected_model, &worker_hash, &model_hash)?;
    let probe = if let Some(manifest_hash) = verified_manifest_hash {
        let started = Instant::now();
        let key = VerifiedProbeIdentity {
            helper: helper.clone(), helper_hash: helper_hash.clone(), worker_hash,
            manifest_hash, resource_seal_hash: digest(&contents.join("_CodeSignature/CodeResources"))?,
            checkpoint_hash: model_hash,
        };
        let (probe, reused) = LOCAL_VERIFIED_MPS_PROBE.after_verified(
            key, Duration::from_secs(90), || run_verified_device_probe(&helper),
        )?;
        if reused { local_roto_stage("mps_probe_reuse", started.elapsed(), true); }
        probe
    } else {
        run_verified_device_probe(&helper)?
    };
    let _ = app;
    Ok(HelperCapability {
        bundle_identifier: "org.aetherflow.RotoSandbox".into(),
        helper_path: helper,
        helper_modified_unix_nanos: modified,
        helper_sha256: helper_hash,
        gpu_device: probe.device,
        torch_version: probe.torch_version,
        fallback_disabled: probe.fallback_disabled,
    })
}

#[cfg(any(target_os = "macos", test))]
fn validate_enrolled_resources(
    manifest: &serde_json::Value,
    expected_model: &serde_json::Value,
    worker_hash: &str,
    model_hash: &str,
) -> io::Result<()> {
    if manifest
        .get("bundle_identifier")
        .and_then(|value| value.as_str())
        != Some("org.aetherflow.RotoSandbox")
        || manifest.get("strict_mode").and_then(|value| value.as_str())
            != Some("mps-only-stdio-broker-v3")
        || manifest
            .get("worker_sha256")
            .and_then(|value| value.as_str())
            != Some(worker_hash)
        || manifest
            .get("model_sha256")
            .and_then(|value| value.as_str())
            != Some(model_hash)
        || expected_model
            .get("sha256")
            .and_then(|value| value.as_str())
            != Some(model_hash)
    {
        return Err(io::Error::other(
            "Roto sandbox package does not match its enrolled resources",
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn capability_status() -> io::Result<HelperCapability> {
    Err(io::Error::other(
        "Strict Roto analysis requires the macOS sandbox helper",
    ))
}

#[cfg(target_os = "macos")]
#[allow(clippy::too_many_arguments)] // These parameters are the complete broker job, with no implicit process state.
pub(crate) fn run_worker(
    token: String,
    seed_ordinal: u32,
    reverse: bool,
    band: f64,
    refine_only: bool,
    frames: Vec<InputFrame>,
    strokes: Vec<WireStroke>,
    expected: Vec<(u32, u32, u32)>,
    cancel: Arc<AtomicBool>,
    seed_gate: Option<SeedGate>,
) -> io::Result<ValidatedResponse> {
    if warm::enabled() {
        let at=Instant::now();
        let result=warm::try_run(warm::Job { token, seed_ordinal, reverse, band, refine_only,
            frames, strokes, expected, cancel, seed_gate });
        warm_receipt::record("broker",at.elapsed(),0,false,false,warm::job_outcome(result.as_ref().err()));
        return result;
    }
    let expected_path = enrolled_roto_app_path()?.join("Contents/MacOS/afs-roto-sandbox");
    // The bounded first read is only an I/O scheduling hint. Do not launch,
    // send bytes or use that manifest as authority until signature/identity/
    // entitlements pass and the signed transport is read again.
    let candidate = expects_external_checkpoint(&expected_path)?;
    let (helper, checkpoint) = std::thread::scope(|scope| {
        let checking = scope.spawn(move || crate::roto_runtime::open_verified_broker_checkpoint(candidate));
        let helper = verified_roto_helper()?;
        let external = expects_external_checkpoint(&helper)?;
        let checkpoint = if candidate == external && helper == expected_path {
            checking.join()
                .map_err(|_| io::Error::other("Roto checkpoint verification stopped"))?
        } else {
            return Err(invalid("Roto helper transport changed during verification"));
        }
        .map_err(io::Error::other)?;
        Ok::<_, io::Error>((helper, checkpoint))
    })?;
    if cancel.load(Ordering::Acquire) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "Roto launch cancelled"));
    }
    let mut command = Command::new(helper);
    if checkpoint.is_some() {
        command.arg("--external-model");
    }
    run_child_with_checkpoint(
        &mut command,
        token,
        seed_ordinal,
        reverse,
        band,
        refine_only,
        frames,
        strokes,
        expected,
        cancel,
        seed_gate,
        checkpoint,
    )
}

#[cfg(target_os = "macos")]
fn expects_external_checkpoint(helper: &Path) -> io::Result<bool> {
    let resources = helper
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| invalid("invalid enrolled Roto helper layout"))?
        .join("Resources");
    let manifest_file = std::fs::File::open(resources.join("roto-sandbox-bundle.json"))?;
    let mut bytes = Vec::new();
    std::io::Read::take(manifest_file, 16_385).read_to_end(&mut bytes)?;
    if bytes.len() > 16_384 {
        return Err(invalid("invalid enrolled Roto helper manifest size"));
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| invalid("invalid enrolled Roto helper manifest"))?;
    checkpoint_transport(&manifest)
}

#[cfg(any(target_os = "macos", test))]
fn checkpoint_transport(manifest: &serde_json::Value) -> io::Result<bool> {
    match (manifest["model_included"].as_bool(), manifest["external_model_transport"].as_str()) {
        (Some(false), Some("stdio-checkpoint-v1")) => Ok(true),
        (Some(true), _) | (None, None) => Ok(false),
        _ => Err(invalid("invalid enrolled Roto checkpoint transport")),
    }
}

#[test]
fn model_free_roto_helper_requires_enrolled_checkpoint_transport() {
    assert!(checkpoint_transport(&serde_json::json!({
        "model_included": false, "external_model_transport": "stdio-checkpoint-v1"
    })).unwrap());
    assert!(!checkpoint_transport(&serde_json::json!({"model_included": true})).unwrap());
    assert!(checkpoint_transport(&serde_json::json!({"model_included": false})).is_err());
}

#[cfg(all(unix, test))]
#[allow(clippy::too_many_arguments)] // Keep process I/O and the exact broker job explicit at the child boundary.
fn run_child(
    command: &mut Command,
    token: String,
    seed_ordinal: u32,
    reverse: bool,
    band: f64,
    refine_only: bool,
    frames: Vec<InputFrame>,
    strokes: Vec<WireStroke>,
    expected: Vec<(u32, u32, u32)>,
    cancel: Arc<AtomicBool>,
    seed_gate: Option<SeedGate>,
) -> io::Result<ValidatedResponse> {
    run_child_with_checkpoint(
        command,
        token,
        seed_ordinal,
        reverse,
        band,
        refine_only,
        frames,
        strokes,
        expected,
        cancel,
        seed_gate,
        None,
    )
}

#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
fn run_child_with_checkpoint(
    command: &mut Command,
    token: String,
    seed_ordinal: u32,
    reverse: bool,
    band: f64,
    refine_only: bool,
    frames: Vec<InputFrame>,
    strokes: Vec<WireStroke>,
    expected: Vec<(u32, u32, u32)>,
    cancel: Arc<AtomicBool>,
    seed_gate: Option<SeedGate>,
    checkpoint: Option<std::fs::File>,
) -> io::Result<ValidatedResponse> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::plugin_api::configure_worker_process_group(command);
    let child = command.spawn()?;
    let mut child = crate::plugin_api::WorkerProcess::new(child);
    let stdin = child
        .child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("Roto helper stdin unavailable"))?;
    let stdout = child
        .child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Roto helper stdout unavailable"))?;

    let (control_tx, control_rx) = mpsc::channel();
    let (writer_tx, writer_rx) = mpsc::channel();
    let writer_token = token.clone();
    let writer = thread::Builder::new()
        .name("roto-broker-writer".into())
        .spawn(move || {
            let mut stdin = stdin;
            let result = (|| {
                if let Some(mut checkpoint) = checkpoint {
                    let length = checkpoint.metadata()?.len();
                    if length != 184_416_285 { return Err(io::Error::other("Roto checkpoint size changed")); }
                    stdin.write_all(&length.to_be_bytes())?;
                    if io::copy(&mut Read::by_ref(&mut checkpoint).take(length), &mut stdin)? != length {
                        return Err(io::Error::other("Roto checkpoint transmission was truncated"));
                    }
                }
                write_request(
                &mut stdin,
                &writer_token,
                seed_ordinal,
                reverse,
                band,
                refine_only,
                &frames,
                &strokes,
            )
            })();
            let _ = writer_tx.send(result.as_ref().map(|_| ()).map_err(|e| e.to_string()));
            if result.is_ok() {
                loop { match control_rx.recv() {
                    Ok(WriterControl::SeedDecision { attempt, retry }) => {
                        write_header(&mut stdin, &serde_json::json!({"protocol": PROTOCOL_VERSION, "operation": "seed-decision", "token": writer_token, "attempt": attempt, "decision": if retry { "retry" } else { "accept" }}))?;
                        stdin.flush()?;
                    }
                    Ok(WriterControl::Cancel) => {
                        let mut record = serde_json::to_vec(&serde_json::json!({
                            "protocol": PROTOCOL_VERSION,
                            "operation": "cancel",
                            "token": writer_token,
                        }))
                        .map_err(|_| io::Error::other("Roto cancel encoding failed"))?;
                        if record.len() > MAX_HEADER_BYTES {
                            return Err(io::Error::other("Roto cancel header too large"));
                        }
                        let length = (record.len() as u32).to_be_bytes();
                        stdin.write_all(&length)?;
                        stdin.write_all(&record)?;
                        stdin.flush()?;
                        record.clear();
                        break;
                    }
                    Ok(WriterControl::Close) | Err(_) => break,
                }}
            }
            Ok::<(), io::Error>(())
        })?;
    let (reader_tx, reader_rx) = mpsc::channel();
    let seed_control_tx = control_tx.clone();
    let reader = match thread::Builder::new()
        .name("roto-broker-reader".into())
        .spawn(move || {
            let mut stdout = stdout;
            let response = read_seed_stream(
                &mut stdout,
                &token,
                &expected,
                seed_ordinal,
                seed_gate,
                &seed_control_tx,
            );
            let _ = reader_tx.send((response, stdout));
        }) {
        Ok(reader) => reader,
        Err(error) => {
            let _ = control_tx.send(WriterControl::Close);
            let _ = child.terminate();
            let _ = writer.join();
            return Err(error);
        }
    };

    let started = Instant::now();
    let mut writer_finished = false;
    let mut cancel_started = None;
    let mut control_sent = false;
    let mut close_sent = false;
    let mut response_started = None;
    let mut response = None;
    let mut reader_error = None;
    let timeout = Duration::from_secs(180);
    loop {
        if !writer_finished {
            match writer_rx.try_recv() {
                Ok(Ok(())) => writer_finished = true,
                Ok(Err(message)) => {
                    let _ = child.terminate();
                    let _ = writer.join();
                    let _ = reader.join();
                    return Err(io::Error::other(format!(
                        "Roto broker request failed: {message}"
                    )));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = child.terminate();
                    let _ = writer.join();
                    let _ = reader.join();
                    return Err(io::Error::other("Roto broker writer stopped"));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if cancel.load(Ordering::Acquire) && cancel_started.is_none() {
            cancel_started = Some(Instant::now());
        }
        if cancel_started.is_some() && writer_finished && !control_sent {
            control_sent = control_tx.send(WriterControl::Cancel).is_ok();
        }
        if cancel_started.is_some_and(|time| time.elapsed() >= Duration::from_secs(5)) {
            let _ = child.terminate();
            let _ = control_tx.send(WriterControl::Close);
            let _ = writer.join();
            let _ = reader.join();
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Roto broker cancelled",
            ));
        }
        if started.elapsed() >= timeout {
            let _ = child.terminate();
            let _ = control_tx.send(WriterControl::Close);
            let _ = writer.join();
            let _ = reader.join();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Roto broker timed out",
            ));
        }
        if response.is_none() {
            match reader_rx.try_recv() {
                Ok((Ok(value), stdout)) => {
                    response = Some((value, stdout));
                    response_started = Some(Instant::now());
                }
                Ok((Err(error), _)) => reader_error = Some(error),
                Err(mpsc::TryRecvError::Disconnected) => {
                    reader_error = Some(io::Error::other("Roto broker reader stopped"));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(error) = reader_error.take() {
            let _ = child.terminate();
            let _ = control_tx.send(WriterControl::Close);
            let _ = writer.join();
            let _ = reader.join();
            return Err(classify_response_reader_error(
                error,
                cancel_started.is_some(),
            ));
        }
        if response.is_some() {
            if !close_sent {
                close_sent = control_tx.send(WriterControl::Close).is_ok();
            }
            let Some((_, stdout)) = response.as_mut() else {
                continue;
            };
            if check_trailing_nonblocking(stdout).is_err() {
                let _ = child.terminate();
                let _ = writer.join();
                let _ = reader.join();
                return Err(invalid("Roto helper wrote bytes after its response"));
            }
            if response_started.is_some_and(|time| time.elapsed() > Duration::from_secs(5)) {
                let _ = child.terminate();
                let _ = writer.join();
                let _ = reader.join();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Roto helper did not exit after its response",
                ));
            }
        }
        if child.has_exited()? {
            let status = child.terminate()?;
            if response.is_none() {
                match reader_rx.recv_timeout(Duration::from_secs(2)) {
                    Ok((Ok(value), stdout)) => response = Some((value, stdout)),
                    Ok((Err(error), _)) => reader_error = Some(error),
                    Err(_) => {
                        reader_error = Some(io::Error::other("Roto response reader did not finish"))
                    }
                }
            }
            let result = if let Some((value, mut stdout)) = response.take() {
                if !check_trailing_nonblocking(&mut stdout)? {
                    Err(io::Error::other(
                        "Roto stdout remained open after process-group cleanup",
                    ))
                } else if !status.success() {
                    Err(io::Error::other("Roto helper exited unsuccessfully"))
                } else if cancel_started.is_some() {
                    Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "Roto broker cancelled",
                    ))
                } else {
                    Ok(value)
                }
            } else if let Some(error) = reader_error {
                Err(classify_response_reader_error(
                    error,
                    cancel_started.is_some(),
                ))
            } else {
                Err(io::Error::other(
                    "Roto helper exited before a complete response",
                ))
            };
            let _ = control_tx.send(WriterControl::Close);
            let _ = writer.join();
            let _ = reader.join();
            return result;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(not(target_os = "macos"))]
#[allow(clippy::too_many_arguments)] // Matches the macOS broker job API; unsupported targets fail closed.
pub(crate) fn run_worker(
    _token: String,
    _seed_ordinal: u32,
    _reverse: bool,
    _band: f64,
    _refine_only: bool,
    _frames: Vec<InputFrame>,
    _strokes: Vec<WireStroke>,
    _expected: Vec<(u32, u32, u32)>,
    _cancel: Arc<AtomicBool>,
    _seed_gate: Option<SeedGate>,
) -> io::Result<ValidatedResponse> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Roto sandbox helper is currently supported only on macOS",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::fs;
    #[cfg(unix)]
    use std::process::Command;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn capability_enrollment_rejects_missing_tampered_or_wrong_model_data() {
        let model_hash = "a".repeat(64);
        let worker_hash = "b".repeat(64);
        let manifest = serde_json::json!({
            "bundle_identifier": "org.aetherflow.RotoSandbox",
            "strict_mode": "mps-only-stdio-broker-v3",
            "worker_sha256": worker_hash.clone(),
            "model_sha256": model_hash.clone(),
        });
        let enrolled_model = serde_json::json!({"sha256": model_hash.clone()});
        validate_enrolled_resources(&manifest, &enrolled_model, &worker_hash, &model_hash).unwrap();
        assert!(validate_enrolled_resources(
            &serde_json::json!({}),
            &enrolled_model,
            &worker_hash,
            &model_hash
        )
        .is_err());
        assert!(validate_enrolled_resources(
            &manifest,
            &enrolled_model,
            &"c".repeat(64),
            &model_hash
        )
        .is_err());
        assert!(validate_enrolled_resources(
            &manifest,
            &serde_json::json!({"sha256": "d".repeat(64)}),
            &worker_hash,
            &model_hash
        )
        .is_err());
    }

    fn frame(ordinal: u32, width: u32, height: u32) -> InputFrame {
        let count = width as usize * height as usize;
        InputFrame {
            ordinal,
            width,
            height,
            rgb: vec![17; count * 3],
            prior_mask: None,
        }
    }

    fn valid_request() -> Vec<u8> {
        let mut wire = Vec::new();
        write_request(
            &mut wire,
            TOKEN,
            0,
            false,
            6.0,
            false,
            &[frame(0, 2, 2)],
            &[],
        )
        .unwrap();
        wire
    }

    fn alter_header(mut wire: Vec<u8>, update: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let length = u32::from_be_bytes(wire[..4].try_into().unwrap()) as usize;
        let mut json: serde_json::Value = serde_json::from_slice(&wire[4..4 + length]).unwrap();
        update(&mut json);
        let encoded = serde_json::to_vec(&json).unwrap();
        let mut out = (encoded.len() as u32).to_be_bytes().to_vec();
        out.extend(encoded);
        out.extend(&wire[4 + length..]);
        wire.clear();
        out
    }

    #[test]
    fn input_round_trip_bounds_and_prior_mask() {
        let mut input = frame(3, 2, 2);
        input.prior_mask = Some(vec![255; 4]);
        let mut wire = Vec::new();
        write_request(&mut wire, TOKEN, 3, true, 6.0, false, &[input.clone()], &[]).unwrap();
        let (header, decoded) = read_request(&mut wire.as_slice()).unwrap();
        assert_eq!(header.seed_ordinal, 3);
        assert!(header.reverse);
        assert_eq!(decoded, vec![input]);
    }

    #[test]
    fn broker_rejects_non_mps_device_requests() {
        let wire = alter_header(valid_request(), |header| {
            header["device"] = serde_json::Value::String("cpu".into());
        });
        assert!(read_request(&mut wire.as_slice()).is_err());
    }

    #[test]
    fn wire_strokes_strip_source_identity_and_reject_invalid_coordinates() {
        let stroke = WireStroke {
            ordinal: 0,
            mode: "foreground".into(),
            radius: 2.0,
            points: vec![[1.0, 1.0]],
        };
        let mut wire = Vec::new();
        write_request(
            &mut wire,
            TOKEN,
            0,
            false,
            6.0,
            false,
            &[frame(0, 2, 2)],
            std::slice::from_ref(&stroke),
        )
        .unwrap();
        let (header, _) = read_request(&mut wire.as_slice()).unwrap();
        let encoded = serde_json::to_value(header).unwrap();
        assert_eq!(encoded["strokes"][0].as_object().unwrap().len(), 4);
        assert!(write_request(
            &mut Vec::new(),
            TOKEN,
            0,
            false,
            6.0,
            false,
            &[frame(0, 2, 2)],
            &[WireStroke {
                ordinal: 9,
                ..stroke.clone()
            }]
        )
        .is_err());
        assert!(write_request(
            &mut Vec::new(),
            TOKEN,
            0,
            false,
            6.0,
            false,
            &[frame(0, 2, 2)],
            &[WireStroke {
                points: vec![[f64::NAN, 0.0]],
                ..stroke.clone()
            }]
        )
        .is_err());
        assert!(write_request(
            &mut Vec::new(),
            TOKEN,
            0,
            false,
            6.0,
            false,
            &[frame(0, 2, 2)],
            &[WireStroke {
                points: vec![[2.0, 0.0]],
                ..stroke.clone()
            }]
        )
        .is_err());
        assert!(write_request(
            &mut Vec::new(),
            TOKEN,
            0,
            false,
            6.0,
            false,
            &[frame(0, 2, 2)],
            &[WireStroke {
                mode: "unknown-mode".into(),
                ..stroke
            }]
        )
        .is_err());
    }

    #[test]
    fn authored_strokes_are_scaled_and_reindexed_without_ids() {
        let authored = crate::roto::Stroke {
            id: "private-stroke-id".into(),
            frame: 105,
            mode: "foreground".into(),
            radius: 10.0,
            points: vec![[100.0, 50.0]],
        };
        let wire = wire_strokes(&[authored], 100, [1000, 500], &[(5, 500, 250)]).unwrap();
        assert_eq!(wire.len(), 1);
        assert_eq!(wire[0].ordinal, 5);
        assert_eq!(wire[0].radius, 5.0);
        assert_eq!(wire[0].points, vec![[50.0, 25.0]]);
        let json = serde_json::to_value(&wire[0]).unwrap();
        assert!(json.get("id").is_none());
        assert!(json.get("frame").is_none());
    }

    #[test]
    fn rejects_bad_tokens_duplicates_dimensions_and_over_budget() {
        assert!(write_request(
            &mut Vec::new(),
            "bad",
            0,
            false,
            6.0,
            false,
            &[frame(0, 1, 1)],
            &[]
        )
        .is_err());
        assert!(write_request(
            &mut Vec::new(),
            TOKEN,
            0,
            false,
            6.0,
            false,
            &[frame(0, 1, 1), frame(0, 1, 1)],
            &[]
        )
        .is_err());
        assert!(write_request(
            &mut Vec::new(),
            TOKEN,
            0,
            false,
            6.0,
            false,
            &[frame(0, 513, 1)],
            &[]
        )
        .is_err());
        let mut many = Vec::new();
        for i in 0..=MAX_FRAMES {
            many.push(frame(i as u32, 1, 1));
        }
        assert!(write_request(&mut Vec::new(), TOKEN, 0, false, 6.0, false, &many, &[]).is_err());
    }

    #[test]
    fn parser_rejects_unknown_header_fields_and_truncated_payload() {
        let unknown = alter_header(valid_request(), |json| json["forbidden"] = true.into());
        assert!(read_request(&mut unknown.as_slice()).is_err());
        let mut truncated = valid_request();
        truncated.pop();
        assert!(read_request(&mut truncated.as_slice()).is_err());
    }

    #[test]
    fn response_requires_exact_ordinals_sizes_token_and_no_trailing_bytes() {
        let output = OutputFrame {
            absent: false,
            presence_logit: None,
            ordinal: 0,
            width: 2,
            height: 2,
            alpha16_le: vec![0; 8],
            selection8: vec![255; 4],
        };
        let mut wire = Vec::new();
        write_response(&mut wire, TOKEN, std::slice::from_ref(&output)).unwrap();
        let got = read_response(&mut wire.as_slice(), TOKEN, &[(0, 2, 2)]).unwrap();
        assert!(got.alpha_ready);
        assert_eq!(got.frames, vec![output]);
        assert!(read_response(
            &mut wire.as_slice(),
            "ffffffffffffffffffffffffffffffff",
            &[(0, 2, 2)]
        )
        .is_err());
        let mut trailing = wire.clone();
        trailing.push(0);
        let mut trailing = trailing.as_slice();
        read_response(&mut trailing, TOKEN, &[(0, 2, 2)]).unwrap();
        assert!(ensure_eof_after_exit(&mut trailing).is_err());
        assert!(read_response(&mut wire.as_slice(), TOKEN, &[(1, 2, 2)]).is_err());
    }

    #[test]
    fn deferred_alpha_response_keeps_selection_and_has_no_alpha_payload() {
        let output = OutputFrame {
            absent: false,
            presence_logit: None,
            ordinal: 3,
            width: 2,
            height: 1,
            alpha16_le: vec![],
            selection8: vec![0, 255],
        };
        let mut wire = Vec::new();
        write_response_with_alpha_ready(&mut wire, TOKEN, std::slice::from_ref(&output), false)
            .unwrap();
        let response = read_response(&mut wire.as_slice(), TOKEN, &[(3, 2, 1)]).unwrap();
        assert!(!response.alpha_ready);
        assert_eq!(response.frames, vec![output]);

        let invalid = OutputFrame {
            absent: false,
            presence_logit: None,
            alpha16_le: vec![0; 4],
            ..response.frames[0].clone()
        };
        assert!(
            write_response_with_alpha_ready(&mut Vec::new(), TOKEN, &[invalid], false).is_err()
        );
    }

    #[test]
    fn response_rejects_duplicates_unknown_ordinals_and_oversized_result() {
        let duplicate = OutputFrame {
            absent: false,
            presence_logit: None,
            ordinal: 0,
            width: 1,
            height: 1,
            alpha16_le: vec![0; 2],
            selection8: vec![0],
        };
        assert!(write_response(&mut Vec::new(), TOKEN, &[duplicate.clone(), duplicate]).is_err());
        let many = (0..=MAX_FRAMES)
            .map(|ordinal| OutputFrame {
                absent: false,
                presence_logit: None,
                ordinal: ordinal as u32,
                width: 1,
                height: 1,
                alpha16_le: vec![0; 2],
                selection8: vec![0],
            })
            .collect::<Vec<_>>();
        assert!(write_response(&mut Vec::new(), TOKEN, &many).is_err());
        let mut wire = Vec::new();
        write_response(
            &mut wire,
            TOKEN,
            &[OutputFrame {
                absent: false,
                presence_logit: None,
                ordinal: 4,
                width: 1,
                height: 1,
                alpha16_le: vec![0; 2],
                selection8: vec![0],
            }],
        )
        .unwrap();
        assert!(read_response(&mut wire.as_slice(), TOKEN, &[(0, 1, 1)]).is_err());
    }

    #[cfg(unix)]
    fn fixture_command(script: &str) -> Command {
        let mut command = Command::new("python3");
        command.args(["-c", script]);
        command
    }

    #[cfg(unix)]
    fn fixture_command_with_marker(script: &str, marker: &std::path::Path) -> Command {
        let mut command = fixture_command(script);
        command.arg(marker);
        command
    }

    #[cfg(unix)]
    struct FixtureMarkerDirectory(std::path::PathBuf);

    #[cfg(unix)]
    impl FixtureMarkerDirectory {
        fn new() -> Self {
            use std::time::{SystemTime, UNIX_EPOCH};
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("test clock is after UNIX epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "afs-roto-reader-eof-{}-{nonce}",
                std::process::id()
            ));
            fs::create_dir(&path).expect("create unique task-owned fixture marker directory");
            Self(path)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    #[cfg(unix)]
    impl Drop for FixtureMarkerDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    fn fixture_run(
        command: &mut Command,
        cancel: Arc<AtomicBool>,
    ) -> io::Result<ValidatedResponse> {
        run_child(
            command,
            TOKEN.into(),
            0,
            false,
            6.0,
            false,
            vec![frame(0, 1, 1)],
            vec![],
            vec![(0, 1, 1)],
            cancel,
            None,
        )
    }

    #[cfg(unix)]
    fn python_reply_script(extra: &str) -> String {
        format!(
            concat!(
                "import sys,struct,json,time\n",
                "s=sys.stdin.buffer; o=sys.stdout.buffer\n",
                "n=struct.unpack('>I',s.read(4))[0]; h=json.loads(s.read(n))\n",
                "d=h['frames'][0]; s.read(d['rgb_len']+d['prior_mask_len'])\n",
                "r={{'protocol':3,'operation':'complete','token':h['token'],'alpha_ready':True,'frames':[{{'ordinal':0,'width':1,'height':1,'alpha16_len':2,'selection8_len':1}}]}}\n",
                "b=json.dumps(r,separators=(',',':')).encode(); o.write(struct.pack('>I',len(b))+b+b'\\x01\\x00\\xff'); o.flush()\n",
                "{}\n",
            ),
            extra
        )
    }

    #[cfg(unix)]
    #[test]
    fn process_group_runner_accepts_fast_exit_without_reader_race() {
        let script = python_reply_script("pass");
        let mut command = fixture_command(&script);
        let response = fixture_run(&mut command, Arc::new(AtomicBool::new(false))).unwrap();
        assert_eq!(response.frames.len(), 1);
        assert_eq!(response.frames[0].alpha16_le, [1, 0]);
    }

    #[cfg(unix)]
    fn python_request_then_cancel_eof_script() -> &'static str {
        concat!(
            "import sys,struct,json\n",
            "s=sys.stdin.buffer\n",
            "def exact(n):\n",
            " b=bytearray()\n",
            " while len(b)<n:\n",
            "  part=s.read(n-len(b))\n",
            "  if not part: raise EOFError('short request')\n",
            "  b.extend(part)\n",
            " return bytes(b)\n",
            "n=struct.unpack('>I',exact(4))[0]; h=json.loads(exact(n))\n",
            "assert h['protocol']==3 and h['operation']=='analyze'\n",
            "for f in h['frames']: exact(f['rgb_len']+f['prior_mask_len'])\n",
            "n=struct.unpack('>I',exact(4))[0]; c=json.loads(exact(n))\n",
            "assert c['protocol']==3 and c['operation']=='cancel' and c['token']==h['token']\n",
            "with open(sys.argv[1],'x') as f: f.write('request-and-cancel-read\\n')\n",
            "sys.exit(0)\n",
        )
    }

    #[cfg(unix)]
    fn python_request_then_eof_script() -> &'static str {
        concat!(
            "import sys,struct,json\n",
            "s=sys.stdin.buffer\n",
            "def exact(n):\n",
            " b=bytearray()\n",
            " while len(b)<n:\n",
            "  part=s.read(n-len(b))\n",
            "  if not part: raise EOFError('short request')\n",
            "  b.extend(part)\n",
            " return bytes(b)\n",
            "n=struct.unpack('>I',exact(4))[0]; h=json.loads(exact(n))\n",
            "assert h['protocol']==3 and h['operation']=='analyze'\n",
            "for f in h['frames']: exact(f['rgb_len']+f['prior_mask_len'])\n",
            "with open(sys.argv[1],'x') as f: f.write('request-read\\n')\n",
            "sys.exit(0)\n",
        )
    }

    #[cfg(unix)]
    #[test]
    fn response_eof_is_interrupted_only_after_cancel_control_is_sent() {
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&cancel);
        let cancel_thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            trigger.store(true, Ordering::Release);
        });
        let markers = FixtureMarkerDirectory::new();
        let cancel_marker = markers.path().join("cancel.marker");
        let mut cancelled_command =
            fixture_command_with_marker(python_request_then_cancel_eof_script(), &cancel_marker);
        let cancelled = fixture_run(&mut cancelled_command, cancel);
        cancel_thread.join().unwrap();
        let cancelled = cancelled.expect_err("cancelled EOF must not look like success");
        assert_eq!(cancelled.kind(), io::ErrorKind::Interrupted, "{cancelled}");
        assert!(cancelled.to_string().contains("response stream ended"));
        let cancel_marker_contents = fs::read_to_string(&cancel_marker)
            .expect("cancelled fixture must create its complete-consumption marker");
        assert_eq!(
            cancel_marker_contents, "request-and-cancel-read\n",
            "cancelled fixture must prove complete request and cancel records were consumed"
        );

        let eof_marker = markers.path().join("eof.marker");
        let mut unsolicited_command =
            fixture_command_with_marker(python_request_then_eof_script(), &eof_marker);
        let unsolicited = fixture_run(&mut unsolicited_command, Arc::new(AtomicBool::new(false)))
            .expect_err("uncancelled EOF must remain an error");
        assert_eq!(
            unsolicited.kind(),
            io::ErrorKind::UnexpectedEof,
            "{unsolicited}"
        );
        let eof_marker_contents = fs::read_to_string(&eof_marker)
            .expect("uncancelled fixture must create its complete-consumption marker");
        assert_eq!(
            eof_marker_contents, "request-read\n",
            "uncancelled fixture must prove the complete request was consumed"
        );

        let protocol_error = classify_response_reader_error(
            io::Error::new(io::ErrorKind::InvalidData, "malformed response"),
            true,
        );
        assert_eq!(
            protocol_error.kind(),
            io::ErrorKind::InvalidData,
            "explicit cancellation must not relabel a protocol error as EOF"
        );
    }

    #[cfg(unix)]
    #[test]
    fn stalled_upload_cancellation_is_bounded() {
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&cancel);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            trigger.store(true, Ordering::Release);
        });
        let mut command = fixture_command("import time; time.sleep(30)");
        let large = (0..MAX_FRAMES)
            .map(|ordinal| InputFrame {
                ordinal: ordinal as u32,
                width: 512,
                height: 512,
                rgb: vec![0; 512 * 512 * 3],
                prior_mask: None,
            })
            .collect::<Vec<_>>();
        let start = Instant::now();
        let result = run_child(
            &mut command,
            TOKEN.into(),
            0,
            false,
            6.0,
            false,
            large,
            vec![],
            vec![(0, 512, 512)],
            cancel,
            None,
        );
        assert!(result.is_err());
        assert!(start.elapsed() < Duration::from_secs(8));
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    #[cfg(target_os = "macos")]
    struct ProcessIdentity {
        pid: i32,
        ppid: i32,
        pgid: i32,
        started: String,
        command: String,
    }

    #[cfg(target_os = "macos")]
    impl ProcessIdentity {
        fn parse(line: &str) -> Option<Self> {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let ppid = fields.next()?.parse().ok()?;
            let pgid = fields.next()?.parse().ok()?;
            let started = (0..5)
                .map(|_| fields.next())
                .collect::<Option<Vec<_>>>()?
                .join(" ");
            let command = fields.collect::<Vec<_>>().join(" ");
            (!command.is_empty()).then_some(Self {
                pid,
                ppid,
                pgid,
                started,
                command,
            })
        }

        fn same_process(&self, other: &Self) -> bool {
            self.pid == other.pid
                && self.pgid == other.pgid
                && self.started == other.started
                && self.command == other.command
        }
    }

    #[cfg(target_os = "macos")]
    fn command_starts_with_executable(command: &str, executable: &str) -> bool {
        command == executable
            || command
                .strip_prefix(executable)
                .is_some_and(|tail| tail.starts_with(' '))
    }

    #[derive(Clone, Debug)]
    #[cfg(target_os = "macos")]
    struct OwnedProcessGroup {
        pgid: i32,
        known_members: Vec<ProcessIdentity>,
    }

    #[cfg(target_os = "macos")]
    impl OwnedProcessGroup {
        fn from_leader(leader: ProcessIdentity) -> Option<Self> {
            (leader.pid == leader.pgid).then_some(Self {
                pgid: leader.pgid,
                known_members: vec![leader],
            })
        }

        fn refresh_members(&mut self) -> io::Result<Vec<ProcessIdentity>> {
            let rows = process_group_snapshot(self.pgid)?;
            if rows.is_empty() {
                return Ok(rows);
            }
            if rows.len() > 256 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "task process group exceeded 256 observed members; refusing signal",
                ));
            }
            let anchored = rows.iter().any(|row| {
                self.known_members
                    .iter()
                    .any(|known| known.same_process(row))
            });
            if !anchored {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "process-group identity no longer matches observed task-owned members; refusing signal"));
            }
            for row in &rows {
                if !self
                    .known_members
                    .iter()
                    .any(|known| known.same_process(row))
                {
                    self.known_members.push(row.clone());
                }
            }
            Ok(rows)
        }
    }

    #[cfg(target_os = "macos")]
    fn process_group_snapshot(group: i32) -> io::Result<Vec<ProcessIdentity>> {
        let output = Command::new("/bin/ps")
            .env("LC_ALL", "C")
            .args([
                "-g",
                &group.to_string(),
                "-o",
                "pid=,ppid=,pgid=,lstart=,command=",
            ])
            .output()?;
        if !matches!(output.status.code(), Some(0 | 1)) || !output.stderr.is_empty() {
            return Err(io::Error::other(format!(
                "ps process-group query failed: status={:?}, stderr={}",
                output.status.code(),
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        let mut rows = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| !line.trim().is_empty())
        {
            let row = ProcessIdentity::parse(line).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "could not parse ps process identity",
                )
            })?;
            if row.pgid != group {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "ps returned a process outside queried group",
                ));
            }
            rows.push(row);
        }
        Ok(rows)
    }

    #[cfg(target_os = "macos")]
    struct BrokerCancelJoin<T> {
        cancel: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<T>>,
        process_group: Option<OwnedProcessGroup>,
        expected_helper: PathBuf,
        armed: bool,
    }

    #[cfg(target_os = "macos")]
    impl<T> BrokerCancelJoin<T> {
        fn new(
            cancel: Arc<AtomicBool>,
            worker: thread::JoinHandle<T>,
            expected_helper: PathBuf,
        ) -> Self {
            Self {
                cancel,
                worker: Some(worker),
                process_group: None,
                expected_helper,
                armed: true,
            }
        }

        fn set_process_group(&mut self, group: OwnedProcessGroup) {
            self.process_group = Some(group);
            if let Some(group) = self.process_group.as_mut() {
                let _ = group.refresh_members();
            }
        }
        fn cancel(&self) {
            self.cancel.store(true, Ordering::Release);
        }
        fn is_finished(&self) -> bool {
            self.worker
                .as_ref()
                .is_none_or(thread::JoinHandle::is_finished)
        }

        fn cancel_and_join(&mut self) -> thread::Result<T> {
            self.cancel();
            self.wait_then_join(Duration::from_secs(10))
        }

        fn join_with_timeout(&mut self, timeout: Duration) -> thread::Result<T> {
            self.wait_then_join(timeout)
        }

        fn disarm_after_reap_verification(&mut self) {
            self.armed = false;
        }

        fn wait_then_join(&mut self, timeout: Duration) -> thread::Result<T> {
            let deadline = Instant::now() + timeout;
            while !self.is_finished() && Instant::now() < deadline {
                self.refresh_process_group();
                thread::sleep(Duration::from_millis(20));
            }
            self.refresh_process_group();
            if !self.is_finished() {
                if self.process_group.is_none() {
                    self.process_group = discover_direct_group(&self.expected_helper);
                }
                if let Some(group) = self.process_group.as_mut() {
                    let _ = terminate_owned_group(group);
                }
                let deadline = Instant::now() + Duration::from_secs(3);
                while !self.is_finished() && Instant::now() < deadline {
                    self.refresh_process_group();
                    thread::sleep(Duration::from_millis(20));
                }
            }
            assert!(
                self.is_finished(),
                "cancelled broker did not finish within bounded cleanup window"
            );
            self.worker.take().expect("worker handle retained").join()
        }

        fn refresh_process_group(&mut self) {
            if let Some(group) = self.process_group.as_mut() {
                let _ = group.refresh_members();
            } else {
                self.process_group = discover_direct_group(&self.expected_helper);
            }
        }
    }

    #[cfg(target_os = "macos")]
    impl<T> Drop for BrokerCancelJoin<T> {
        fn drop(&mut self) {
            if !self.armed {
                return;
            }
            self.cancel();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !self.is_finished() && Instant::now() < deadline {
                self.refresh_process_group();
                thread::sleep(Duration::from_millis(20));
            }
            self.refresh_process_group();
            if let Some(group) = self.process_group.as_mut() {
                let _ = terminate_owned_group(group);
            }
            let deadline = Instant::now() + Duration::from_secs(3);
            while !self.is_finished() && Instant::now() < deadline {
                self.refresh_process_group();
                thread::sleep(Duration::from_millis(20));
            }
            if self.is_finished() {
                if let Some(worker) = self.worker.take() {
                    let _ = worker.join();
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn discover_direct_group(expected_executable: &Path) -> Option<OwnedProcessGroup> {
        let output = Command::new("/bin/ps")
            .env("LC_ALL", "C")
            .args(["-axo", "pid=,ppid=,pgid=,lstart=,command="])
            .output()
            .ok()?;
        if !output.status.success() || !output.stderr.is_empty() {
            return None;
        }
        let expected = expected_executable.to_str()?;
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(ProcessIdentity::parse)
            .find_map(|identity| {
                (identity.ppid == std::process::id() as i32
                    && identity.pgid == identity.pid
                    && command_starts_with_executable(&identity.command, expected))
                .then(|| OwnedProcessGroup::from_leader(identity))
                .flatten()
            })
    }

    #[cfg(target_os = "macos")]
    fn signal_verified_group(
        group: &mut OwnedProcessGroup,
        signal: libc::c_int,
    ) -> io::Result<bool> {
        if group.refresh_members()?.is_empty() {
            return Ok(false);
        }
        #[cfg(unix)]
        let result = unsafe { libc::killpg(group.pgid, signal) };
        #[cfg(not(unix))]
        let result = {
            let _ = signal;
            -1
        };
        if result == 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) && group.refresh_members()?.is_empty() {
            return Ok(false);
        }
        Err(error)
    }

    #[cfg(target_os = "macos")]
    fn terminate_owned_group(group: &mut OwnedProcessGroup) -> io::Result<bool> {
        let initial = group.refresh_members()?;
        if initial.is_empty() {
            return Ok(true);
        }
        let current = group.refresh_members()?;
        if current.is_empty() {
            return Ok(true);
        }
        if !signal_verified_group(group, libc::SIGTERM)? {
            return Ok(true);
        }
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if group.refresh_members()?.is_empty() {
                return Ok(true);
            }
            thread::sleep(Duration::from_millis(20));
        }
        let current = group.refresh_members()?;
        if current.is_empty() {
            return Ok(true);
        }
        if !signal_verified_group(group, libc::SIGKILL)? {
            return Ok(true);
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if group.refresh_members()?.is_empty() {
                return Ok(true);
            }
            thread::sleep(Duration::from_millis(20));
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "owned Roto process group remained after bounded TERM/KILL cleanup",
        ))
    }

    #[cfg(target_os = "macos")]
    fn assert_process_group_gone(group: &mut OwnedProcessGroup) {
        let initially_empty = group
            .refresh_members()
            .expect("revalidate exact Roto task-group identity")
            .is_empty();
        if !initially_empty {
            let cleanup = terminate_owned_group(group);
            assert!(
                cleanup.is_ok(),
                "verified Roto task-group cleanup failed: {cleanup:?}"
            );
        }
        assert!(initially_empty, "Roto broker returned while its verified task-owned process group still had live members; cleanup attempted, but acceptance fails");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a model-free signed Test.app and marked profile with an installed checkpoint; runs real MPS inference"]
    fn native_signed_helper_uses_external_installed_checkpoint() {
        use std::{collections::BTreeSet, fs, path::PathBuf};

        let scratch_root = PathBuf::from(std::env::var_os("HOME").expect("HOME is required"))
            .join("Library/Containers/org.aetherflow.RotoSandbox/Data/tmp");
        assert!(
            scratch_root.is_dir(),
            "Roto sandbox temp container must already exist"
        );
        let capability =
            capability_status().expect("the helper must be enrolled by this task-owned app bundle");
        assert_eq!(capability.bundle_identifier, "org.aetherflow.RotoSandbox");
        assert_eq!(capability.gpu_device, "mps:0");
        assert!(capability.fallback_disabled);
        assert!(
            crate::runtime_locations::component_binding(
                crate::runtime_locations::ComponentId::RotoSamSmall
            )
            .unwrap()
            .is_some(),
            "Bind the externally installed checkpoint in this isolated profile"
        );
        let helper_contents = capability.helper_path.parent().unwrap().parent().unwrap();
        assert!(
            !helper_contents
                .join("Resources/roto-model/sam2.1_hiera_small.pt")
                .exists(),
            "Acceptance requires a model-free helper bundle"
        );
        let before = fs::read_dir(&scratch_root)
            .expect("read only Roto sandbox temp entries")
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .filter(|name| name.starts_with("afs-roto-broker-"))
            .collect::<BTreeSet<_>>();

        let pixels = image::load_from_memory(include_bytes!("../examples/roto/astronaut.png"))
            .expect("bundled Roto source fixture decodes")
            .to_rgb8();
        assert_eq!(pixels.dimensions(), (512, 512));
        let rgb = pixels.into_raw();
        let frames = (0..8)
            .map(|ordinal| InputFrame {
                ordinal,
                width: 512,
                height: 512,
                rgb: rgb.clone(),
                prior_mask: None,
            })
            .collect::<Vec<_>>();
        let strokes = vec![
            WireStroke {
                ordinal: 0,
                mode: "foreground".into(),
                radius: 10.0,
                points: vec![[256.0, 256.0]],
            },
            WireStroke {
                ordinal: 0,
                mode: "background".into(),
                radius: 8.0,
                points: vec![[12.0, 12.0]],
            },
        ];
        let expected = (0..8)
            .map(|ordinal| (ordinal, 512, 512))
            .collect::<Vec<_>>();
        let expected_worker = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("Helpers/AetherFlowRotoSandbox.app/Contents/Resources/afs-roto/afs-roto");
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let worker = thread::spawn(move || {
            run_worker(
                TOKEN.into(),
                0,
                false,
                6.0,
                false,
                frames,
                strokes,
                expected,
                worker_cancel,
                Some(Box::new(|_| Ok(false))),
            )
        });
        let mut guarded = BrokerCancelJoin::new(cancel, worker, expected_worker.clone());

        let deadline = Instant::now() + Duration::from_secs(150);
        let mut active_scratch = None;
        let mut saw_first_output = false;
        let mut saw_second_output = false;
        while Instant::now() < deadline {
            for entry in fs::read_dir(&scratch_root).expect("Roto temp container remains readable")
            {
                let entry = entry.expect("Roto scratch entry is readable");
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with("afs-roto-broker-") || before.contains(&name) {
                    continue;
                }
                let metadata = fs::symlink_metadata(entry.path()).expect("Roto scratch metadata");
                assert!(metadata.is_dir() && !metadata.file_type().is_symlink());
                let first = entry.path().join("seg-0.png");
                let second = entry.path().join("seg-1.png");
                if first.is_file() {
                    saw_first_output = true;
                    saw_second_output = second.exists();
                    active_scratch = Some(entry.path());
                    break;
                }
                active_scratch = Some(entry.path());
            }
            if saw_first_output || guarded.is_finished() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let Some(scratch) = active_scratch else {
            let result = guarded.cancel_and_join();
            panic!("signed MPS helper did not create an observable task scratch: {result:?}");
        };
        if !saw_first_output {
            let result = guarded.cancel_and_join();
            panic!("helper started but produced no first-frame model output: {result:?}");
        }

        let process_table = Command::new("/bin/ps")
            .env("LC_ALL", "C")
            .args(["-axo", "pid=,ppid=,pgid=,lstart=,command="])
            .output()
            .expect("inspect current task process table");
        assert!(process_table.status.success());
        let helper = String::from_utf8_lossy(&process_table.stdout).lines().filter_map(ProcessIdentity::parse).find(|identity| {
            identity.ppid == std::process::id() as i32 && identity.pgid == identity.pid && command_starts_with_executable(&identity.command, expected_worker.to_str().unwrap())
        }).expect("first output must come from the live direct signed worker in its own process group");
        let helper_pid = helper.pid;
        let helper_group = OwnedProcessGroup::from_leader(helper)
            .expect("observed worker is its own process-group leader");
        guarded.set_process_group(helper_group);
        assert_ne!(helper_pid, std::process::id() as i32);
        assert!(
            !saw_second_output,
            "cancellation must be requested before the second frame artifact"
        );

        guarded.cancel();
        let result = guarded
            .join_with_timeout(Duration::from_secs(10))
            .expect("Roto broker worker panicked");
        let error =
            result.expect_err("cancelled Roto analysis unexpectedly returned a completed result");
        assert_eq!(
            error.kind(),
            io::ErrorKind::Interrupted,
            "only the explicit broker-cancel outcome counts; got {error}"
        );
        assert!(
            !scratch.exists(),
            "Roto helper did not clean its exact task-created scratch"
        );
        assert_process_group_gone(
            guarded
                .process_group
                .as_mut()
                .expect("observed task-owned Roto group retained"),
        );
        guarded.disarm_after_reap_verification();
        println!(
            "{}",
            serde_json::json!({
                "phase":"signed_roto_helper_external_checkpoint_output",
                "helperSha256":capability.helper_sha256,
                "workerSha256":crate::particle_bake::hex(&crate::particle_bake::sha256(&fs::read(&expected_worker).unwrap())),
                "modelSha256":"6d1aa6f30de5c92224f8172114de081d104bbd23dd9dc5c58996f0cad5dc4d38",
                "device":capability.gpu_device,
                "fallbackDisabled":capability.fallback_disabled,
                "firstFrameArtifactObserved":saw_first_output,
                "secondFrameArtifactObserved":saw_second_output,
                "helperPid":helper_pid,
                "cancelledErrorKind":"Interrupted",
                "scratchRemoved":true,
                "helperProcessGroupReaped":true,
                "kernelPreemptionClaim":false
            })
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires the task-owned Test.app and the verified v9 signed MPS helper/model"]
    fn native_signed_helper_cancels_after_first_real_model_output() {
        use std::{collections::BTreeSet, fs, path::PathBuf};

        let scratch_root = PathBuf::from(std::env::var_os("HOME").expect("HOME is required"))
            .join("Library/Containers/org.aetherflow.RotoSandbox/Data/tmp");
        assert!(
            scratch_root.is_dir(),
            "Roto sandbox temp container must already exist"
        );
        let capability =
            capability_status().expect("the helper must be enrolled by this task-owned app bundle");
        assert_eq!(capability.bundle_identifier, "org.aetherflow.RotoSandbox");
        assert_eq!(capability.gpu_device, "mps:0");
        assert!(capability.fallback_disabled);
        assert_eq!(
            capability.helper_sha256,
            "54085f8cb8c67d73b903eef9c2da5c606f7f5d1c1288eeda6d39a1d4b0834bba"
        );
        let before = fs::read_dir(&scratch_root)
            .expect("read only Roto sandbox temp entries")
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .filter(|name| name.starts_with("afs-roto-broker-"))
            .collect::<BTreeSet<_>>();

        let pixels = image::load_from_memory(include_bytes!("../examples/roto/astronaut.png"))
            .expect("bundled Roto source fixture decodes")
            .to_rgb8();
        assert_eq!(pixels.dimensions(), (512, 512));
        let rgb = pixels.into_raw();
        let frames = (0..8)
            .map(|ordinal| InputFrame {
                ordinal,
                width: 512,
                height: 512,
                rgb: rgb.clone(),
                prior_mask: None,
            })
            .collect::<Vec<_>>();
        let strokes = vec![
            WireStroke {
                ordinal: 0,
                mode: "foreground".into(),
                radius: 10.0,
                points: vec![[256.0, 256.0]],
            },
            WireStroke {
                ordinal: 0,
                mode: "background".into(),
                radius: 8.0,
                points: vec![[12.0, 12.0]],
            },
        ];
        let expected = (0..8)
            .map(|ordinal| (ordinal, 512, 512))
            .collect::<Vec<_>>();
        let expected_worker = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("Helpers/AetherFlowRotoSandbox.app/Contents/Resources/afs-roto/afs-roto");
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let worker = thread::spawn(move || {
            run_worker(
                TOKEN.into(),
                0,
                false,
                6.0,
                false,
                frames,
                strokes,
                expected,
                worker_cancel,
                None,
            )
        });
        let mut guarded = BrokerCancelJoin::new(cancel, worker, expected_worker.clone());

        let deadline = Instant::now() + Duration::from_secs(150);
        let mut active_scratch = None;
        let mut saw_first_output = false;
        let mut saw_second_output = false;
        while Instant::now() < deadline {
            for entry in fs::read_dir(&scratch_root).expect("Roto temp container remains readable")
            {
                let entry = entry.expect("Roto scratch entry is readable");
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with("afs-roto-broker-") || before.contains(&name) {
                    continue;
                }
                let metadata = fs::symlink_metadata(entry.path()).expect("Roto scratch metadata");
                assert!(metadata.is_dir() && !metadata.file_type().is_symlink());
                let first = entry.path().join("seg-0.png");
                let second = entry.path().join("seg-1.png");
                if first.is_file() {
                    saw_first_output = true;
                    saw_second_output = second.exists();
                    active_scratch = Some(entry.path());
                    break;
                }
                active_scratch = Some(entry.path());
            }
            if saw_first_output || guarded.is_finished() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let Some(scratch) = active_scratch else {
            let result = guarded.cancel_and_join();
            panic!("signed MPS helper did not create an observable task scratch: {result:?}");
        };
        if !saw_first_output {
            let result = guarded.cancel_and_join();
            panic!("helper started but produced no first-frame model output: {result:?}");
        }

        let process_table = Command::new("/bin/ps")
            .env("LC_ALL", "C")
            .args(["-axo", "pid=,ppid=,pgid=,lstart=,command="])
            .output()
            .expect("inspect current task process table");
        assert!(process_table.status.success());
        let helper = String::from_utf8_lossy(&process_table.stdout).lines().filter_map(ProcessIdentity::parse).find(|identity| {
            identity.ppid == std::process::id() as i32 && identity.pgid == identity.pid && command_starts_with_executable(&identity.command, expected_worker.to_str().unwrap())
        }).expect("first output must come from the live direct signed worker in its own process group");
        let helper_pid = helper.pid;
        let helper_group = OwnedProcessGroup::from_leader(helper)
            .expect("observed worker is its own process-group leader");
        guarded.set_process_group(helper_group);
        assert_ne!(helper_pid, std::process::id() as i32);
        assert!(
            !saw_second_output,
            "cancellation must be requested before the second frame artifact"
        );

        guarded.cancel();
        let result = guarded
            .join_with_timeout(Duration::from_secs(10))
            .expect("Roto broker worker panicked");
        let error =
            result.expect_err("cancelled Roto analysis unexpectedly returned a completed result");
        assert_eq!(
            error.kind(),
            io::ErrorKind::Interrupted,
            "only the explicit broker-cancel outcome counts; got {error}"
        );
        assert!(
            !scratch.exists(),
            "Roto helper did not clean its exact task-created scratch"
        );
        assert_process_group_gone(
            guarded
                .process_group
                .as_mut()
                .expect("observed task-owned Roto group retained"),
        );
        guarded.disarm_after_reap_verification();
        println!(
            "{}",
            serde_json::json!({
                "phase":"signed_roto_helper_cancelled_after_model_output",
                "helperSha256":capability.helper_sha256,
                "workerSha256":"2a0e97bb8631242bf4c6cdef8b7e7f13f0b51e3ebf9d9ffcad0d7e6d6fef7bb2",
                "modelSha256":"6d1aa6f30de5c92224f8172114de081d104bbd23dd9dc5c58996f0cad5dc4d38",
                "device":capability.gpu_device,
                "fallbackDisabled":capability.fallback_disabled,
                "firstFrameArtifactObserved":saw_first_output,
                "secondFrameArtifactObserved":saw_second_output,
                "helperPid":helper_pid,
                "cancelledErrorKind":"Interrupted",
                "scratchRemoved":true,
                "helperProcessGroupReaped":true,
                "kernelPreemptionClaim":false
            })
        );
    }

    #[cfg(unix)]
    #[test]
    fn trailing_output_and_nonexiting_worker_are_rejected_promptly() {
        let mut command = fixture_command(&python_reply_script(
            "o.write(b'\\x00'*65536); o.flush(); time.sleep(30)",
        ));
        let start = Instant::now();
        assert!(fixture_run(&mut command, Arc::new(AtomicBool::new(false))).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}


// Unsigned v4 transport is compiled for validation but not routable from
// run_worker until the packaging/attestation and live MPS gates are met.
#[cfg(target_os = "macos")]
#[allow(dead_code)]
mod warm;


#[cfg(target_os = "macos")]
pub(crate) fn shutdown_warm_owner() {
    warm::revoke();
}

// Lease revocation does not block the UI. The dedicated owner performs kill/reap.
pub struct StudioRotoWarmLease(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl StudioRotoWarmLease {
    pub fn is_live(&self) -> bool { !self.0.load(std::sync::atomic::Ordering::Acquire) }
}
impl Drop for StudioRotoWarmLease {
    fn drop(&mut self) { self.0.store(true,std::sync::atomic::Ordering::Release); }
}
#[doc(hidden)]
pub fn studio_roto_completed_budget_requires_handoff() -> bool {
    #[cfg(target_os = "macos")]
    { warm::completed_budget_requires_handoff() }
    #[cfg(not(target_os = "macos"))]
    { false }
}

pub fn prewarm_studio_roto() -> Option<StudioRotoWarmLease> {
    #[cfg(target_os="macos")]
    {
        let stop=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        if warm::prewarm(stop.clone()) { return Some(StudioRotoWarmLease(stop)); }
    }
    None
}

#[cfg(target_os="macos")]
const LOCAL_COMBINED_ROTO_PINS: Option<(&str,&str,&str)>=Some(("33072259e2ace147dcb6fe93a6728f492e2a90c5ea1b0261bee31e6e9498271e","a53e009f016346f37860050268d0c5d867ef537b7e46f2b32d16ef2ba86154a5","74ddba53b142efb968fea8b8dac924583a9d41d4db9d4acb67f681b629949ab0"));

#[cfg(target_os="macos")]
mod warm_receipt;
#[doc(hidden)]
pub fn studio_roto_warm_event(first_view:bool,elapsed:std::time::Duration) {
    #[cfg(target_os="macos")]
    warm_receipt::record(if first_view {"first_view_draw"} else {"first_stroke_commit"},elapsed,0,false,false,"ok");
    #[cfg(not(target_os="macos"))]
    let _=(first_view,elapsed);
}

#[doc(hidden)]
pub fn studio_roto_visible_timing(provisional:bool, elapsed:std::time::Duration) {
    local_roto_stage(if provisional {"stroke_to_provisional_draw"} else {"stroke_to_exact_draw"},elapsed,true);
}

pub(crate) fn local_roto_stage(stage:&'static str,elapsed:std::time::Duration,ok:bool) {
    #[cfg(target_os="macos")]
    warm_receipt::record(stage,elapsed,0,false,false,if ok {"ok"} else {"error"});
    #[cfg(not(target_os="macos"))]
    let _=(stage,elapsed,ok);
}

#[cfg(all(test, unix))]
mod verified_probe_cache_tests {
    use super::*;

    #[test]
    fn probe_single_flight_for_identical_enrollment_and_rejects_changes() {
        use std::sync::atomic::AtomicUsize;
        let cache = VerifiedProbeCache::<u32, u32>::new();
        let calls = AtomicUsize::new(0);
        let verified_callers = std::sync::Barrier::new(2);
        let begin = Instant::now();
        let results = thread::scope(|scope| {
            let run = || {
                verified_callers.wait();
                cache.after_verified(123, Duration::from_secs(30), || {
                    calls.fetch_add(1, Ordering::SeqCst);
                    thread::sleep(Duration::from_millis(150));
                    Ok(99)
                }).unwrap()
            };
            let a = scope.spawn(run);
            let b = scope.spawn(run);
            [a.join().unwrap(), b.join().unwrap()]
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(results.iter().filter(|result| result.1).count(), 1);
        assert!(results.iter().all(|result| result.0 == 99));
        eprintln!("two admitted callers, one 150ms device probe: {:?}", begin.elapsed());
        let failure = cache.after_verified(234, Duration::from_secs(30), || Err(io::Error::other("probe failed")));
        assert!(failure.is_err());
        // The failed/mismatched request did not return, or keep, the old probe.
        assert_eq!(cache.after_verified(123, Duration::from_secs(30), || Ok(17)).unwrap(), (17, false));
        assert_eq!(cache.after_verified(123, Duration::ZERO, || Ok(18)).unwrap(), (18, false));
    }
}
