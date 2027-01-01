//! Bounded, project-managed particle simulation sidecars.
//!
//! A bake stores unique analytic particle birth states for an exact frame
//! range, never rendered pixels. V1 baking is supported only when simulation
//! drivers are unanimated; this preserves renderer semantics without
//! duplicating each birth state for every frame.

use crate::{document::Time, particle_core::ParticleState};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};

pub const FORMAT_VERSION: u32 = 1;
pub const ALGORITHM_VERSION: u32 = 1;
pub const ALGORITHM_VERSION_BIRTH_SNAPSHOT: u32 = 2;
pub const MAX_BAKE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_BAKE_FRAMES: usize = 10_000;
pub const MAX_BAKE_STATES: usize = 500_000;

const MAGIC: &[u8; 8] = b"AFSPB001";
const HEADER_BYTES: usize = 8 + 4 + 4 + 8 + 8 + 8 + 8 + 4 + 4 + 32 + 8;
const STATE_BYTES: usize = 8 + 8 + 1 + 8 + 4 + 16 + 16 + 16 + 16;
const CHECKSUM_BYTES: usize = 32;
static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
const MAX_DECODED_CACHE_BYTES: usize = 128 * 1024 * 1024;
static DECODED_CACHE: OnceLock<Mutex<DecodedCache>> = OnceLock::new();

#[derive(Default)]
struct DecodedCache {
    entries: HashMap<String, (Arc<ParticleBake>, usize)>,
    order: VecDeque<String>,
    bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ParticleBakeRef {
    /// Relative `<project>/Particle Cache/...` URI in saved projects; storage
    /// resolves this to an absolute path in the live document.
    pub path: String,
    pub format_version: u32,
    pub algorithm_version: u32,
    pub start_frame: i64,
    pub end_frame_exclusive: i64,
    pub fps: Time,
    pub width: u32,
    pub height: u32,
    pub fingerprint_sha256: String,
    /// SHA-256 of host-owned source bindings and transform ancestry for a
    /// Curve or Image emitter source binding; `None` for point/box emitters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding_fingerprint_sha256: Option<String>,
    pub sidecar_sha256: String,
    pub frozen: bool,
    /// Runtime-only root capability installed by storage after it has
    /// validated the persisted relative URI. Never serialized from a project.
    #[serde(skip)]
    pub resolved_project_root: Option<PathBuf>,
}

impl ParticleBakeRef {
    pub fn from_bake(path: String, bake: &ParticleBake, frozen: bool) -> Result<Self, BakeError> {
        let sidecar = bake.encode()?;
        Ok(Self {
            path,
            format_version: FORMAT_VERSION,
            algorithm_version: bake.algorithm_version,
            start_frame: bake.start_frame,
            end_frame_exclusive: bake.end_frame_exclusive,
            fps: bake.fps,
            width: bake.width,
            height: bake.height,
            fingerprint_sha256: hex(&bake.fingerprint),
            binding_fingerprint_sha256: None,
            sidecar_sha256: hex(&sha256(&sidecar)),
            frozen,
            resolved_project_root: None,
        })
    }
}

pub fn validate_document(document: &crate::document::Document) -> crate::Result<()> {
    for composition in &document.compositions {
        for layer in &composition.layers {
            for effect in &layer.effects {
                let Some(reference) = &effect.simulation_bake else {
                    continue;
                };
                if !document
                    .required_features
                    .iter()
                    .any(|feature| feature == "particle-bake.v1")
                {
                    return Err(crate::error(
                        "MISSING_FEATURE",
                        &layer.id,
                        "particle bake references require particle-bake.v1",
                    ));
                }
                let valid_hash = |hash: &str| {
                    hash.len() == 64
                        && hash
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                };
                let path_is_safe = || {
                    let path = Path::new(&reference.path);
                    let components: Vec<_> = path.components().collect();
                    components.len() == 2
                        && components[0] == Component::Normal("Particle Cache".as_ref())
                        && matches!(components[1], Component::Normal(_))
                        && path
                            .extension()
                            .is_some_and(|extension| extension == "afspb")
                };
                if effect.kind != "particles"
                    || reference.path.is_empty()
                    || reference.path.len() > 1024
                    || reference.path.contains('\0')
                    || !path_is_safe()
                    || reference.format_version != FORMAT_VERSION
                    || !supported_algorithm_version(reference.algorithm_version)
                    || reference.start_frame < 0
                    || reference.end_frame_exclusive <= reference.start_frame
                    || reference.end_frame_exclusive - reference.start_frame
                        > MAX_BAKE_FRAMES as i64
                    || reference.fps.num <= 0
                    || reference.fps.den <= 0
                    || reference.width == 0
                    || reference.height == 0
                    || (reference.width as usize)
                        .checked_mul(reference.height as usize)
                        .is_none_or(|pixels| pixels > crate::document::MAX_PIXELS)
                    || !valid_hash(&reference.fingerprint_sha256)
                    || !valid_hash(&reference.sidecar_sha256)
                {
                    return Err(crate::error(
                        "INVALID_VALUE",
                        &layer.id,
                        "invalid particle bake reference",
                    ));
                }
            }
        }
    }
    // The image-node worker protocol does not carry resolved analytic particle
    // states yet. Refuse graph references explicitly instead of validating a
    // sidecar that the graph renderer would silently ignore.
    for composition in &document.compositions {
        if let Some(graph) = crate::node_graph::get_for_composition(document, &composition.id) {
            if graph.nodes.iter().any(|node| {
                node.effect
                    .as_ref()
                    .is_some_and(|effect| effect.simulation_bake.is_some())
            }) {
                return Err(crate::error(
                    "UNSUPPORTED_FEATURE",
                    &composition.id,
                    "particle bakes on node-graph effects are not supported",
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(DIGITS[(byte >> 4) as usize] as char);
        output.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    output
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParticleBake {
    pub algorithm_version: u32,
    pub start_frame: i64,
    pub end_frame_exclusive: i64,
    pub fps: Time,
    pub width: u32,
    pub height: u32,
    /// SHA-256 of canonical simulation-driving configuration and bindings.
    pub fingerprint: [u8; 32],
    /// Unique analytic birth states that can contribute anywhere in the range.
    pub states: Vec<ParticleState>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BakeError {
    Invalid(&'static str),
    LimitExceeded,
    Corrupt,
    Io,
}

impl std::fmt::Display for BakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::LimitExceeded => f.write_str("particle bake exceeds bounded limits"),
            Self::Corrupt => f.write_str("particle bake data is missing or corrupt"),
            Self::Io => f.write_str("particle bake file operation failed"),
        }
    }
}
impl std::error::Error for BakeError {}

impl ParticleBake {
    pub fn validate(&self) -> Result<(), BakeError> {
        if !supported_algorithm_version(self.algorithm_version) {
            return Err(BakeError::Invalid("unsupported particle bake algorithm"));
        }
        if self.start_frame < 0 || self.end_frame_exclusive <= self.start_frame {
            return Err(BakeError::Invalid("invalid particle bake frame range"));
        }
        if self.fps.num <= 0 || self.fps.den <= 0 {
            return Err(BakeError::Invalid("invalid particle bake timebase"));
        }
        if self.width == 0
            || self.height == 0
            || (self.width as usize)
                .checked_mul(self.height as usize)
                .is_none_or(|pixels| pixels > crate::document::MAX_PIXELS)
        {
            return Err(BakeError::Invalid("invalid particle bake dimensions"));
        }
        let expected = usize::try_from(self.end_frame_exclusive - self.start_frame)
            .map_err(|_| BakeError::LimitExceeded)?;
        if expected > MAX_BAKE_FRAMES || self.states.len() > MAX_BAKE_STATES {
            return Err(BakeError::LimitExceeded);
        }
        let start = frame_time(self.start_frame, self.fps)?;
        let end = frame_time(self.end_frame_exclusive, self.fps)?;
        let mut identities = std::collections::BTreeSet::new();
        for state in &self.states {
            if !identities.insert(state.id) {
                return Err(BakeError::Invalid("duplicate particle birth state"));
            }
            state
                .sample_at(state.birth_time)
                .map_err(|_| BakeError::Corrupt)?;
            if state.birth_time.compare(end).is_ge() || death_time(*state)?.compare(start).is_le() {
                return Err(BakeError::Invalid(
                    "particle birth state is outside bake range",
                ));
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>, BakeError> {
        self.validate()?;
        let state_count = self.states.len();
        let estimated = HEADER_BYTES
            .checked_add(
                state_count
                    .checked_mul(STATE_BYTES)
                    .ok_or(BakeError::LimitExceeded)?,
            )
            .and_then(|bytes| bytes.checked_add(CHECKSUM_BYTES))
            .ok_or(BakeError::LimitExceeded)?;
        if estimated > MAX_BAKE_BYTES {
            return Err(BakeError::LimitExceeded);
        }
        let mut bytes = Vec::with_capacity(estimated);
        bytes.extend_from_slice(MAGIC);
        put_u32(&mut bytes, FORMAT_VERSION);
        put_u32(&mut bytes, self.algorithm_version);
        put_i64(&mut bytes, self.start_frame);
        put_i64(&mut bytes, self.end_frame_exclusive);
        put_i64(&mut bytes, self.fps.num);
        put_i64(&mut bytes, self.fps.den);
        put_u32(&mut bytes, self.width);
        put_u32(&mut bytes, self.height);
        bytes.extend_from_slice(&self.fingerprint);
        put_u64(&mut bytes, state_count as u64);
        for state in &self.states {
            encode_state(&mut bytes, *state);
        }
        let checksum = sha256(&bytes);
        bytes.extend_from_slice(&checksum);
        debug_assert_eq!(bytes.len(), estimated);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, BakeError> {
        if bytes.len() > MAX_BAKE_BYTES
            || bytes.len() < HEADER_BYTES + CHECKSUM_BYTES
            || &bytes[..8] != MAGIC
        {
            return Err(BakeError::Corrupt);
        }
        let payload_end = bytes.len() - CHECKSUM_BYTES;
        let stored_checksum: [u8; 32] = bytes[payload_end..]
            .try_into()
            .map_err(|_| BakeError::Corrupt)?;
        if sha256(&bytes[..payload_end]) != stored_checksum {
            return Err(BakeError::Corrupt);
        }
        let mut cursor = Cursor::new(&bytes[..payload_end]);
        cursor.expect(MAGIC)?;
        let format_version = cursor.u32()?;
        if format_version != FORMAT_VERSION {
            return Err(BakeError::Invalid("unsupported particle bake format"));
        }
        let algorithm_version = cursor.u32()?;
        let start_frame = cursor.i64()?;
        let end_frame_exclusive = cursor.i64()?;
        let fps = Time::new(cursor.i64()?, cursor.i64()?).map_err(|_| BakeError::Corrupt)?;
        let width = cursor.u32()?;
        let height = cursor.u32()?;
        let fingerprint: [u8; 32] = cursor
            .take(32)?
            .try_into()
            .map_err(|_| BakeError::Corrupt)?;
        let declared_states =
            usize::try_from(cursor.u64()?).map_err(|_| BakeError::LimitExceeded)?;
        let range_len = end_frame_exclusive
            .checked_sub(start_frame)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(BakeError::Corrupt)?;
        if range_len == 0 || range_len > MAX_BAKE_FRAMES || declared_states > MAX_BAKE_STATES {
            return Err(BakeError::LimitExceeded);
        }
        // Validate the exact fixed-width payload size before allocating state
        // storage.
        let minimum = HEADER_BYTES
            .checked_add(
                declared_states
                    .checked_mul(STATE_BYTES)
                    .ok_or(BakeError::LimitExceeded)?,
            )
            .ok_or(BakeError::LimitExceeded)?;
        if minimum != payload_end {
            return Err(BakeError::Corrupt);
        }
        let mut states = Vec::with_capacity(declared_states);
        for _ in 0..declared_states {
            states.push(decode_state(&mut cursor)?);
        }
        if !cursor.is_empty() {
            return Err(BakeError::Corrupt);
        }
        let bake = Self {
            algorithm_version,
            start_frame,
            end_frame_exclusive,
            fps,
            width,
            height,
            fingerprint,
            states,
        };
        bake.validate()?;
        Ok(bake)
    }
}

fn supported_algorithm_version(version: u32) -> bool {
    matches!(
        version,
        ALGORITHM_VERSION | ALGORITHM_VERSION_BIRTH_SNAPSHOT
    )
}

/// Build a compact v1 analytic-state bake. V1 intentionally refuses animated
/// simulation drivers: those retain the historical renderer-time semantics
/// and are not silently reinterpreted as birth-time snapshots.
pub fn build_static_v1(
    effect: &crate::document::Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
) -> Result<ParticleBake, BakeError> {
    build_static_v1_cancellable(
        effect,
        width,
        height,
        fps,
        start_frame,
        end_frame_exclusive,
        None,
    )
}

pub fn build_static_v1_cancellable(
    effect: &crate::document::Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<ParticleBake, BakeError> {
    if effect.curve_emitter.is_some() || effect.emitter_source.is_some() {
        return Err(BakeError::Invalid(
            "Bound emitters require the document-aware bake resolver",
        ));
    }
    let fingerprint = fingerprint_v1(effect, width, height, fps, start_frame, end_frame_exclusive)?;
    let start = frame_time(start_frame, fps)?;
    let end = frame_time(end_frame_exclusive, fps)?;
    let system = crate::effects::particle_system_for_effect(effect, width, height)
        .map_err(|_| BakeError::Invalid("particle system settings are invalid"))?;
    let states = system
        .birth_states_in_range(start, end, cancelled)
        .map_err(|error| match error {
            crate::particle_core::ParticleError::Cancelled => {
                BakeError::Invalid("particle bake cancelled")
            }
            _ => BakeError::LimitExceeded,
        })?;
    let bake = ParticleBake {
        algorithm_version: ALGORITHM_VERSION,
        start_frame,
        end_frame_exclusive,
        fps,
        width,
        height,
        fingerprint,
        states,
    };
    bake.validate()?;
    Ok(bake)
}

pub fn build_birth_snapshot_v2_cancellable(
    effect: &crate::document::Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<ParticleBake, BakeError> {
    if effect.curve_emitter.is_some() || effect.emitter_source.is_some() {
        return Err(BakeError::Invalid(
            "Bound emitters require the document-aware bake resolver",
        ));
    }
    let fingerprint = fingerprint_v2(effect, width, height, fps, start_frame, end_frame_exclusive)?;
    let start = frame_time(start_frame, fps)?;
    let end = frame_time(end_frame_exclusive, fps)?;
    let system = crate::effects::particle_system_for_effect(effect, width, height)
        .map_err(|_| BakeError::Invalid("particle system settings are invalid"))?;
    let maximum_lifetime = crate::effects::particle_lifetime_envelope(effect)
        .map_err(|_| BakeError::Invalid("particle lifetime envelope is invalid"))?;
    let states = system
        .birth_states_in_range_with_snapshots(
            start,
            end,
            maximum_lifetime,
            cancelled,
            |id, birth_time| {
                crate::effects::particle_birth_state_v2(effect, width, height, id, birth_time)
            },
        )
        .map_err(|error| match error {
            crate::particle_core::ParticleError::Cancelled => {
                BakeError::Invalid("particle bake cancelled")
            }
            _ => BakeError::LimitExceeded,
        })?;
    let bake = ParticleBake {
        algorithm_version: ALGORITHM_VERSION_BIRTH_SNAPSHOT,
        start_frame,
        end_frame_exclusive,
        fps,
        width,
        height,
        fingerprint,
        states,
    };
    bake.validate()?;
    Ok(bake)
}

pub fn fingerprint_v1(
    effect: &crate::document::Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
) -> Result<[u8; 32], BakeError> {
    const DRIVERS: &[&str] = &[
        "particle_system_version",
        "emitter_shape",
        "emitter_x",
        "emitter_y",
        "emitter_width",
        "emitter_height",
        "emission_mode",
        "rate",
        "start_time",
        "end_time",
        "burst_count",
        "burst_time",
        "seed",
        "lifetime",
        "velocity_x",
        "velocity_y",
    ];
    if effect.kind != "particles" || crate::effects::particle_system_version(effect) != 1 {
        return Err(BakeError::Invalid("particle system v1 is not enabled"));
    }
    if DRIVERS
        .iter()
        .any(|driver| effect.animation.contains_key(*driver))
    {
        return Err(BakeError::Invalid(
            "v1 bake requires unanimated simulation parameters",
        ));
    }
    if start_frame < 0
        || end_frame_exclusive <= start_frame
        || end_frame_exclusive - start_frame > MAX_BAKE_FRAMES as i64
    {
        return Err(BakeError::LimitExceeded);
    }
    let mut canonical = Vec::with_capacity(32 + DRIVERS.len() * 16);
    canonical.extend_from_slice(b"AFS-PARTICLE-SIM-V1\0");
    canonical.extend_from_slice(&width.to_le_bytes());
    canonical.extend_from_slice(&height.to_le_bytes());
    canonical.extend_from_slice(&fps.num.to_le_bytes());
    canonical.extend_from_slice(&fps.den.to_le_bytes());
    canonical.extend_from_slice(&start_frame.to_le_bytes());
    canonical.extend_from_slice(&end_frame_exclusive.to_le_bytes());
    for driver in DRIVERS {
        canonical.extend_from_slice(driver.as_bytes());
        canonical.push(0);
        canonical.extend_from_slice(
            &crate::effects::parameter(effect, driver)
                .to_bits()
                .to_le_bytes(),
        );
    }
    append_appearance_fingerprint(&mut canonical, effect)?;
    append_over_life_fingerprint(&mut canonical, effect)?;
    Ok(sha256(&canonical))
}

pub fn fingerprint_v2(
    effect: &crate::document::Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
) -> Result<[u8; 32], BakeError> {
    const DRIVERS: &[&str] = &[
        "particle_system_version",
        "emitter_shape",
        "emitter_x",
        "emitter_y",
        "emitter_width",
        "emitter_height",
        "emission_mode",
        "rate",
        "start_time",
        "end_time",
        "burst_count",
        "burst_time",
        "seed",
        "lifetime",
        "velocity_x",
        "velocity_y",
    ];
    if effect.kind != "particles" || crate::effects::particle_system_version(effect) != 2 {
        return Err(BakeError::Invalid("particle system v2 is not enabled"));
    }
    crate::effects::validate_particle_v2_tracks(effect)
        .map_err(|_| BakeError::Invalid("particle v2 tracks are unsupported"))?;
    if start_frame < 0
        || end_frame_exclusive <= start_frame
        || end_frame_exclusive - start_frame > MAX_BAKE_FRAMES as i64
    {
        return Err(BakeError::LimitExceeded);
    }
    let mut canonical = Vec::with_capacity(128);
    canonical.extend_from_slice(b"AFS-PARTICLE-SIM-V2-BIRTH-SNAPSHOT\0");
    canonical.extend_from_slice(&width.to_le_bytes());
    canonical.extend_from_slice(&height.to_le_bytes());
    canonical.extend_from_slice(&fps.num.to_le_bytes());
    canonical.extend_from_slice(&fps.den.to_le_bytes());
    canonical.extend_from_slice(&start_frame.to_le_bytes());
    canonical.extend_from_slice(&end_frame_exclusive.to_le_bytes());
    for driver in DRIVERS {
        canonical.extend_from_slice(driver.as_bytes());
        canonical.push(0);
        canonical.extend_from_slice(
            &crate::effects::parameter(effect, driver)
                .to_bits()
                .to_le_bytes(),
        );
        if let Some(track) = effect.animation.get(*driver) {
            canonical.push(1);
            let encoded = serde_json::to_vec(track)
                .map_err(|_| BakeError::Invalid("particle v2 track cannot be encoded"))?;
            let length = u64::try_from(encoded.len()).map_err(|_| BakeError::LimitExceeded)?;
            if length > crate::document::MAX_JSON_BYTES as u64 {
                return Err(BakeError::LimitExceeded);
            }
            canonical.extend_from_slice(&length.to_le_bytes());
            canonical.extend_from_slice(&encoded);
        } else {
            canonical.push(0);
        }
    }
    append_appearance_fingerprint(&mut canonical, effect)?;
    append_over_life_fingerprint(&mut canonical, effect)?;
    Ok(sha256(&canonical))
}

fn append_appearance_fingerprint(
    canonical: &mut Vec<u8>,
    effect: &crate::document::Effect,
) -> Result<(), BakeError> {
    if let Some(appearance) = effect.particle_appearance {
        canonical.extend_from_slice(b"PARTICLE-APPEARANCE-V1\0");
        canonical.extend_from_slice(
            &serde_json::to_vec(&appearance)
                .map_err(|_| BakeError::Invalid("particle appearance cannot be encoded"))?,
        );
    }
    Ok(())
}

fn append_over_life_fingerprint(
    canonical: &mut Vec<u8>,
    effect: &crate::document::Effect,
) -> Result<(), BakeError> {
    if let Some(curves) = &effect.particle_over_life {
        canonical.extend_from_slice(b"PARTICLE-OVER-LIFE-V1\0");
        let encoded = serde_json::to_vec(curves)
            .map_err(|_| BakeError::Invalid("particle over-life curves cannot be encoded"))?;
        let length = u64::try_from(encoded.len()).map_err(|_| BakeError::LimitExceeded)?;
        if length > crate::document::MAX_JSON_BYTES as u64 {
            return Err(BakeError::LimitExceeded);
        }
        canonical.extend_from_slice(&length.to_le_bytes());
        canonical.extend_from_slice(&encoded);
    }
    Ok(())
}

pub fn validate_reference_for_effect(
    effect: &crate::document::Effect,
    width: u32,
    height: u32,
    reference: &ParticleBakeRef,
) -> Result<(), BakeError> {
    if reference.width != width || reference.height != height {
        return Err(BakeError::Invalid("particle bake dimensions do not match"));
    }
    let fingerprint = match reference.algorithm_version {
        ALGORITHM_VERSION => fingerprint_v1(
            effect,
            width,
            height,
            reference.fps,
            reference.start_frame,
            reference.end_frame_exclusive,
        )?,
        ALGORITHM_VERSION_BIRTH_SNAPSHOT => fingerprint_v2(
            effect,
            width,
            height,
            reference.fps,
            reference.start_frame,
            reference.end_frame_exclusive,
        )?,
        _ => return Err(BakeError::Invalid("unsupported particle bake algorithm")),
    };
    if reference.fingerprint_sha256 != hex(&fingerprint) {
        return Err(BakeError::Corrupt);
    }
    Ok(())
}

/// Write only beneath `<project>/Particle Cache`; the returned URI remains
/// portable relative to the project root. Existing files are never replaced.
pub fn write_project_bake(project_root: &Path, bake: &ParticleBake) -> Result<String, BakeError> {
    let bytes = bake.encode()?;
    let root = project_root.canonicalize().map_err(|_| BakeError::Io)?;
    let directory = root.join("Particle Cache");
    match fs::symlink_metadata(&directory) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err(BakeError::Invalid(
                "particle cache path is not a real directory",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&directory).map_err(|_| BakeError::Io)?;
        }
        Err(_) => return Err(BakeError::Io),
    }
    let directory = directory.canonicalize().map_err(|_| BakeError::Io)?;
    if !directory.starts_with(&root) {
        return Err(BakeError::Invalid("particle cache escaped project root"));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| BakeError::Io)?
        .as_nanos();
    let serial = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let filename = format!("particle-{now:x}-{}-{serial:x}.afspb", std::process::id());
    let path = directory.join(&filename);
    if path.exists() {
        return Err(BakeError::Io);
    }
    crate::storage::atomic_write(&path, &bytes, crate::storage::Fault::None)
        .map_err(|_| BakeError::Io)?;
    Ok(format!("Particle Cache/{filename}"))
}

/// Resolve only the generated cache URI form, rejecting absolute paths,
/// traversal, symlinked cache directories, and files outside project root.
pub fn resolve_project_bake(project_root: &Path, relative: &str) -> Result<PathBuf, BakeError> {
    let relative_path = Path::new(relative);
    let components: Vec<_> = relative_path.components().collect();
    if components.len() != 2
        || components[0] != Component::Normal("Particle Cache".as_ref())
        || !matches!(components[1], Component::Normal(_))
        || relative_path.is_absolute()
        || relative_path.extension().is_none_or(|ext| ext != "afspb")
    {
        return Err(BakeError::Invalid("invalid particle bake relative path"));
    }
    let root = project_root.canonicalize().map_err(|_| BakeError::Io)?;
    let directory = root.join("Particle Cache");
    let metadata = fs::symlink_metadata(&directory).map_err(|_| BakeError::Io)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(BakeError::Invalid(
            "particle cache path is not a real directory",
        ));
    }
    let canonical_directory = directory.canonicalize().map_err(|_| BakeError::Io)?;
    if !canonical_directory.starts_with(&root) {
        return Err(BakeError::Invalid("particle cache escaped project root"));
    }
    let path = canonical_directory.join(components[1].as_os_str());
    let file_meta = fs::symlink_metadata(&path).map_err(|_| BakeError::Io)?;
    if file_meta.file_type().is_symlink()
        || !file_meta.is_file()
        || file_meta.len() as usize > MAX_BAKE_BYTES
    {
        return Err(BakeError::Invalid(
            "particle bake is not a bounded regular file",
        ));
    }
    let canonical_path = path.canonicalize().map_err(|_| BakeError::Io)?;
    if canonical_path.parent() != Some(canonical_directory.as_path()) {
        return Err(BakeError::Invalid("particle bake escaped cache directory"));
    }
    Ok(canonical_path)
}

/// Resolve a project URI during open while allowing a missing sidecar to stay
/// attached for visible stale/missing-state reporting in the UI.
pub fn resolve_project_bake_uri(project_root: &Path, relative: &str) -> Result<PathBuf, BakeError> {
    let relative_path = Path::new(relative);
    let components: Vec<_> = relative_path.components().collect();
    if components.len() != 2
        || components[0] != Component::Normal("Particle Cache".as_ref())
        || !matches!(components[1], Component::Normal(_))
        || relative_path.is_absolute()
        || relative_path.extension().is_none_or(|ext| ext != "afspb")
    {
        return Err(BakeError::Invalid("invalid particle bake relative path"));
    }
    let root = project_root.canonicalize().map_err(|_| BakeError::Io)?;
    let directory = root.join("Particle Cache");
    match fs::symlink_metadata(&directory) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err(BakeError::Invalid(
                "particle cache path is not a real directory",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(directory.join(components[1].as_os_str()));
        }
        Err(_) => return Err(BakeError::Io),
    }
    let canonical_directory = directory.canonicalize().map_err(|_| BakeError::Io)?;
    if !canonical_directory.starts_with(&root) {
        return Err(BakeError::Invalid("particle cache escaped project root"));
    }
    let candidate = canonical_directory.join(components[1].as_os_str());
    match fs::symlink_metadata(&candidate) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            Err(BakeError::Invalid("particle bake is not a regular file"))
        }
        Ok(_) => Ok(candidate),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(candidate),
        Err(_) => Err(BakeError::Io),
    }
}

pub fn read_project_bake(project_root: &Path, relative: &str) -> Result<ParticleBake, BakeError> {
    let path = resolve_project_bake(project_root, relative)?;
    let file = fs::File::open(path).map_err(|_| BakeError::Io)?;
    let mut bytes = Vec::new();
    use std::io::Read;
    file.take((MAX_BAKE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| BakeError::Io)?;
    if bytes.len() > MAX_BAKE_BYTES {
        return Err(BakeError::LimitExceeded);
    }
    ParticleBake::decode(&bytes)
}

/// Load a resolved project reference, validating its content hash and all
/// duplicated reference metadata. Decoded entries are cached by path,
/// expected content SHA-256, file length, and modification time.
pub fn load_reference(
    project_root: &Path,
    reference: &ParticleBakeRef,
) -> Result<Arc<ParticleBake>, BakeError> {
    let resolved = resolve_project_bake(project_root, &reference.path)?;
    let metadata = fs::metadata(&resolved).map_err(|_| BakeError::Io)?;
    let modified = metadata.modified().map_err(|_| BakeError::Io)?;
    let key = format!(
        "{}|{}|{}|{:?}",
        resolved.display(),
        reference.sidecar_sha256,
        metadata.len(),
        modified
    );
    let cache = DECODED_CACHE.get_or_init(|| Mutex::new(DecodedCache::default()));
    if let Some(value) = cache.lock().map_err(|_| BakeError::Io)?.entries.get(&key) {
        return Ok(Arc::clone(&value.0));
    }
    let file = fs::File::open(&resolved).map_err(|_| BakeError::Io)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    use std::io::Read;
    file.take((MAX_BAKE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| BakeError::Io)?;
    if bytes.len() > MAX_BAKE_BYTES {
        return Err(BakeError::LimitExceeded);
    }
    if hex(&sha256(&bytes)) != reference.sidecar_sha256 {
        return Err(BakeError::Corrupt);
    }
    let bake = ParticleBake::decode(&bytes)?;
    if reference.format_version != FORMAT_VERSION
        || reference.algorithm_version != bake.algorithm_version
        || reference.start_frame != bake.start_frame
        || reference.end_frame_exclusive != bake.end_frame_exclusive
        || reference.fps != bake.fps
        || reference.width != bake.width
        || reference.height != bake.height
        || reference.fingerprint_sha256 != hex(&bake.fingerprint)
    {
        return Err(BakeError::Corrupt);
    }
    let bake = Arc::new(bake);
    let estimated_bytes = HEADER_BYTES + bake.states.len() * STATE_BYTES + CHECKSUM_BYTES;
    if estimated_bytes <= MAX_DECODED_CACHE_BYTES {
        let mut cache = cache.lock().map_err(|_| BakeError::Io)?;
        while cache.bytes + estimated_bytes > MAX_DECODED_CACHE_BYTES {
            let Some(oldest) = cache.order.pop_front() else {
                break;
            };
            if let Some((_, old_bytes)) = cache.entries.remove(&oldest) {
                cache.bytes -= old_bytes;
            }
        }
        cache.bytes += estimated_bytes;
        cache.order.push_back(key.clone());
        cache
            .entries
            .insert(key, (Arc::clone(&bake), estimated_bytes));
    }
    Ok(bake)
}

pub fn load_resolved_reference(
    reference: &ParticleBakeRef,
) -> Result<Arc<ParticleBake>, BakeError> {
    let root = reference
        .resolved_project_root
        .as_deref()
        .ok_or(BakeError::Invalid(
            "particle bake has no trusted project root",
        ))?;
    load_reference(Path::new(root), reference)
}

pub fn frozen_positions_for_render(
    effect: &crate::document::Effect,
    reference: &ParticleBakeRef,
    time: Time,
    render_width: u32,
    render_height: u32,
) -> Result<Vec<[f64; 2]>, BakeError> {
    Ok(
        frozen_samples_for_render(effect, reference, time, render_width, render_height)?
            .into_iter()
            .map(|sample| sample.position)
            .collect(),
    )
}

pub fn frozen_samples_for_render(
    effect: &crate::document::Effect,
    reference: &ParticleBakeRef,
    time: Time,
    render_width: u32,
    render_height: u32,
) -> Result<Vec<crate::particle_core::ParticleSample>, BakeError> {
    let start = frame_time(reference.start_frame, reference.fps)?;
    let end = frame_time(reference.end_frame_exclusive, reference.fps)?;
    if time.compare(start).is_lt() || time.compare(end).is_ge() {
        return Err(BakeError::Invalid(
            "frozen particle bake does not cover this frame",
        ));
    }
    validate_reference_for_effect(effect, reference.width, reference.height, reference)?;
    let scale_x = render_width as f64 / reference.width as f64;
    let scale_y = render_height as f64 / reference.height as f64;
    if !scale_x.is_finite() || scale_x <= 0.0 || (scale_x - scale_y).abs() > 1e-6 {
        return Err(BakeError::Invalid(
            "frozen particle bake render scale is incompatible",
        ));
    }
    let bake = load_resolved_reference(reference)?;
    let mut samples = Vec::new();
    for state in &bake.states {
        if let Some(mut sample) = state.sample_at(time).map_err(|_| BakeError::Corrupt)? {
            sample.position = [sample.position[0] * scale_x, sample.position[1] * scale_y];
            samples.push(sample);
        }
    }
    Ok(samples)
}

fn encode_state(bytes: &mut Vec<u8>, state: ParticleState) {
    put_u64(bytes, state.id.seed);
    put_u64(bytes, state.id.emitter_id);
    bytes.push(state.id.event_kind);
    put_u64(bytes, state.id.event_id);
    put_u32(bytes, state.id.ordinal);
    put_i64(bytes, state.birth_time.num);
    put_i64(bytes, state.birth_time.den);
    for value in state.initial_position.into_iter().chain(state.velocity) {
        put_u64(bytes, value.to_bits());
    }
    put_i64(bytes, state.lifetime.num);
    put_i64(bytes, state.lifetime.den);
}

fn decode_state(cursor: &mut Cursor<'_>) -> Result<ParticleState, BakeError> {
    let state = ParticleState {
        id: crate::particle_core::ParticleId {
            seed: cursor.u64()?,
            emitter_id: cursor.u64()?,
            event_kind: cursor.byte()?,
            event_id: cursor.u64()?,
            ordinal: cursor.u32()?,
        },
        birth_time: Time::new(cursor.i64()?, cursor.i64()?).map_err(|_| BakeError::Corrupt)?,
        initial_position: [f64::from_bits(cursor.u64()?), f64::from_bits(cursor.u64()?)],
        velocity: [f64::from_bits(cursor.u64()?), f64::from_bits(cursor.u64()?)],
        lifetime: Time::new(cursor.i64()?, cursor.i64()?).map_err(|_| BakeError::Corrupt)?,
    };
    if !state
        .initial_position
        .iter()
        .chain(&state.velocity)
        .all(|v| v.is_finite())
        || state.birth_time.num < 0
        || state.lifetime.num <= 0
    {
        return Err(BakeError::Corrupt);
    }
    Ok(state)
}

pub(crate) fn sha256(input: &[u8]) -> [u8; 32] {
    let mut digest = StreamingSha256::new();
    digest.update(input);
    digest.finish()
}

/// Incremental SHA-256 for large host-side media identities; never copies the input.
pub(crate) struct StreamingSha256 {
    state: [u32; 8],
    tail: [u8; 64],
    used: usize,
    bytes: u64,
}

impl StreamingSha256 {
    pub(crate) fn new() -> Self {
        Self {
            state: [
        0x6a09e667u32,
        0xbb67ae85,
        0x3c6ef372,
        0xa54ff53a,
        0x510e527f,
        0x9b05688c,
        0x1f83d9ab,
        0x5be0cd19,
            ],
            tail: [0; 64],
            used: 0,
            bytes: 0,
        }
    }

    pub(crate) fn update(&mut self, mut input: &[u8]) {
        self.bytes = self.bytes.wrapping_add(input.len() as u64);
        if self.used != 0 {
            let take = input.len().min(64 - self.used);
            self.tail[self.used..self.used + take].copy_from_slice(&input[..take]);
            self.used += take;
            input = &input[take..];
            if self.used != 64 {
                return;
            }
            sha256_block(&mut self.state, &self.tail);
        }
        let mut blocks = input.chunks_exact(64);
        for block in &mut blocks {
            sha256_block(&mut self.state, block);
        }
        let rest = blocks.remainder();
        self.used = rest.len();
        self.tail[..self.used].copy_from_slice(rest);
    }

    pub(crate) fn finish(mut self) -> [u8; 32] {
        self.tail[self.used..].fill(0);
        self.tail[self.used] = 0x80;
        if self.used >= 56 {
            sha256_block(&mut self.state, &self.tail);
            self.tail.fill(0);
        }
        self.tail[56..].copy_from_slice(&self.bytes.wrapping_mul(8).to_be_bytes());
        sha256_block(&mut self.state, &self.tail);
        let mut output = [0u8; 32];
        for (index, value) in self.state.into_iter().enumerate() {
            output[index * 4..index * 4 + 4].copy_from_slice(&value.to_be_bytes());
        }
        output
    }
}

fn sha256_block(state: &mut [u32; 8], chunk: &[u8]) {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
        let mut w = [0u32; 64];
        for (i, word) in w[..16].iter_mut().enumerate() {
            *word = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (state, value) in state.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *state = state.wrapping_add(value);
        }
}

fn frame_time(frame: i64, fps: Time) -> Result<Time, BakeError> {
    Time::wide(
        i128::from(frame)
            .checked_mul(i128::from(fps.den))
            .ok_or(BakeError::LimitExceeded)?,
        i128::from(fps.num),
    )
    .map_err(|_| BakeError::Invalid("invalid bake timebase"))
}

fn death_time(state: ParticleState) -> Result<Time, BakeError> {
    let numerator = i128::from(state.birth_time.num)
        .checked_mul(i128::from(state.lifetime.den))
        .and_then(|birth| {
            i128::from(state.lifetime.num)
                .checked_mul(i128::from(state.birth_time.den))
                .and_then(|life| birth.checked_add(life))
        })
        .ok_or(BakeError::LimitExceeded)?;
    let denominator = i128::from(state.birth_time.den)
        .checked_mul(i128::from(state.lifetime.den))
        .ok_or(BakeError::LimitExceeded)?;
    Time::wide(numerator, denominator).map_err(|_| BakeError::Invalid("invalid particle time"))
}

fn put_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}
fn put_u64(bytes: &mut Vec<u8>, value: u64) {
    bytes.extend_from_slice(&value.to_le_bytes());
}
fn put_i64(bytes: &mut Vec<u8>, value: i64) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
    fn take(&mut self, count: usize) -> Result<&'a [u8], BakeError> {
        let end = self.offset.checked_add(count).ok_or(BakeError::Corrupt)?;
        let result = self.bytes.get(self.offset..end).ok_or(BakeError::Corrupt)?;
        self.offset = end;
        Ok(result)
    }
    fn expect(&mut self, value: &[u8]) -> Result<(), BakeError> {
        if self.take(value.len())? == value {
            Ok(())
        } else {
            Err(BakeError::Corrupt)
        }
    }
    fn byte(&mut self) -> Result<u8, BakeError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, BakeError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| BakeError::Corrupt)?,
        ))
    }
    fn u64(&mut self) -> Result<u64, BakeError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| BakeError::Corrupt)?,
        ))
    }
    fn i64(&mut self) -> Result<i64, BakeError> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| BakeError::Corrupt)?,
        ))
    }
    fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particle_core::{ContinuousEmission, EmitterGeometry, ParticleSystem, Rate};

    fn time(num: i64, den: i64) -> Time {
        Time::new(num, den).unwrap()
    }

    fn sample_bake() -> ParticleBake {
        let system = ParticleSystem {
            seed: 5,
            emitter_id: 2,
            geometry: EmitterGeometry::Point {
                position: [2.0, 3.0],
            },
            velocity: [1.0, -1.0],
            lifetime: time(2, 1),
            continuous: Some(ContinuousEmission {
                id: 8,
                rate: Rate::new(1, 1).unwrap(),
                rate_curve: Vec::new(),
                rate_interpolation: crate::particle_core::RateInterpolation::Linear,
                start: time(0, 1),
                end: time(2, 1),
            }),
            bursts: Vec::new(),
        };
        ParticleBake {
            algorithm_version: ALGORITHM_VERSION,
            start_frame: 0,
            end_frame_exclusive: 2,
            fps: time(24, 1),
            width: 8,
            height: 8,
            fingerprint: [42; 32],
            states: system.sample_at(time(1, 24), None).unwrap().particles,
        }
    }

    #[test]
    fn binary_bake_round_trips_exact_birth_states_and_rejects_corruption() {
        let bake = sample_bake();
        let bytes = bake.encode().unwrap();
        assert_eq!(ParticleBake::decode(&bytes).unwrap(), bake);
        let mut corrupt = bytes;
        corrupt[HEADER_BYTES] ^= 1;
        assert_eq!(ParticleBake::decode(&corrupt), Err(BakeError::Corrupt));
    }

    #[test]
    fn appearance_samples_match_live_and_frozen_births_and_config_changes_stale_bake() {
        let mut effect = crate::effects::default_effect("particles");
        for (key, value) in [
            ("particle_system_version", 2.0),
            ("emitter_shape", 0.0),
            ("emission_mode", 1.0),
            ("burst_count", 12.0),
            ("burst_time", 0.25),
            ("seed", 37.0),
            ("lifetime", 2.0),
            ("velocity_x", 1.0),
            ("velocity_y", -0.5),
        ] {
            effect.params.insert(key.into(), value);
        }
        effect.particle_appearance = Some(crate::document::ParticleAppearanceV1 {
            size_multiplier: [0.5, 1.5],
            rotation_degrees: [-45.0, 90.0],
            color_multiplier_min: [0.5, 0.75, 1.0],
            color_multiplier_max: [1.5, 1.25, 2.0],
        });
        effect.particle_over_life = Some(crate::document::ParticleOverLifeV1 {
            size: Some(vec![[0.0, 0.5], [1.0, 2.0]]),
            opacity: Some(vec![[0.0, 1.0], [1.0, 0.25]]),
            red: Some(vec![[0.0, 1.0], [1.0, 0.5]]),
            green: None,
            blue: None,
        });
        let fps = time(24, 1);
        let bake = build_birth_snapshot_v2_cancellable(&effect, 64, 64, fps, 0, 48, None).unwrap();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-particle-appearance-bake-{}-{}",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        let uri = write_project_bake(&root, &bake).unwrap();
        let mut reference = ParticleBakeRef::from_bake(uri, &bake, true).unwrap();
        reference.resolved_project_root = Some(root.clone());
        let render_time = time(1, 2);
        let live =
            crate::effects::particle_samples_for_sprite(&effect, 64, 64, render_time).unwrap();
        let frozen = frozen_samples_for_render(&effect, &reference, render_time, 64, 64).unwrap();
        assert_eq!(live, frozen);
        let blank = || crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 64,
            height: 64,
            time: render_time,
            pixels: vec![[0.0; 4]; 64 * 64],
        };
        let mut live_pixels = blank();
        crate::effects::try_apply_precision(&mut live_pixels, std::slice::from_ref(&effect), false)
            .unwrap();
        let mut frozen_effect = effect.clone();
        frozen_effect.simulation_bake = Some(reference.clone());
        let mut frozen_pixels = blank();
        crate::effects::try_apply_precision(
            &mut frozen_pixels,
            std::slice::from_ref(&frozen_effect),
            false,
        )
        .unwrap();
        assert_eq!(live_pixels.pixels, frozen_pixels.pixels);
        let appearance = effect.particle_appearance.unwrap();
        let over_life = effect.particle_over_life.as_ref().unwrap();
        let live_samples = live
            .iter()
            .map(|sample| {
                over_life
                    .resolve(appearance.sample(sample.id), sample.normalized_age)
                    .quantized_for_worker()
            })
            .collect::<Vec<_>>();
        let frozen_samples = frozen
            .iter()
            .map(|sample| {
                over_life
                    .resolve(appearance.sample(sample.id), sample.normalized_age)
                    .quantized_for_worker()
            })
            .collect::<Vec<_>>();
        assert_eq!(live_samples, frozen_samples);

        effect.particle_appearance.as_mut().unwrap().size_multiplier = [1.0, 2.0];
        let stale = validate_reference_for_effect(&effect, 64, 64, &reference);
        assert!(
            matches!(stale, Err(BakeError::Corrupt)),
            "appearance change should stale the bake; got {stale:?}"
        );
        effect.particle_appearance.as_mut().unwrap().size_multiplier = [0.5, 1.5];
        effect.particle_over_life.as_mut().unwrap().size = Some(vec![[0.0, 1.0], [1.0, 3.0]]);
        let stale_curve = validate_reference_for_effect(&effect, 64, 64, &reference);
        assert!(
            matches!(stale_curve, Err(BakeError::Corrupt)),
            "over-life curve change should stale the bake; got {stale_curve:?}"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn parser_rejects_oversized_declared_state_count_before_allocation() {
        let mut bytes = sample_bake().encode().unwrap();
        bytes[88..96].copy_from_slice(&((MAX_BAKE_STATES as u64) + 1).to_le_bytes());
        let checksum_at = bytes.len() - CHECKSUM_BYTES;
        let checksum = sha256(&bytes[..checksum_at]);
        bytes[checksum_at..].copy_from_slice(&checksum);
        assert_eq!(ParticleBake::decode(&bytes), Err(BakeError::LimitExceeded));
    }

    #[test]
    fn sha256_matches_reference_vector() {
        let hex = |digest: [u8; 32]| {
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(
            hex(sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            hex(sha256(&vec![b'a'; 1_000_000])),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn project_bake_round_trip_and_uri_traversal_rejection() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-particle-bake-{}-{}",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        let bake = sample_bake();
        let uri = write_project_bake(&root, &bake).unwrap();
        assert_eq!(read_project_bake(&root, &uri).unwrap(), bake);
        let mut reference = ParticleBakeRef::from_bake(uri.clone(), &bake, true).unwrap();
        assert_eq!(*load_reference(&root, &reference).unwrap(), bake);
        let mut absolute = reference.clone();
        absolute.path = root.join(uri).display().to_string();
        assert!(load_reference(&root, &absolute).is_err());
        reference.sidecar_sha256 = "ff".repeat(32);
        assert_eq!(load_reference(&root, &reference), Err(BakeError::Corrupt));
        assert!(resolve_project_bake(&root, "Particle Cache/../outside.afspb").is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn save_as_and_collect_relocate_bakes_portably() {
        let unique = format!(
            "aetherflow-particle-relocate-{}-{}",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        );
        let base = std::env::temp_dir().join(unique);
        let source = base.join("source");
        let destination = base.join("destination");
        let collected = base.join("collected");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&destination).unwrap();
        fs::create_dir_all(&collected).unwrap();

        let bake = sample_bake();
        let original_uri = write_project_bake(&source, &bake).unwrap();
        let mut document = crate::document::Document::parse(include_bytes!(
            "../examples/particle-system-v1-demo.aetherflow.json"
        ))
        .unwrap();
        if !document
            .required_features
            .iter()
            .any(|feature| feature == "particle-bake.v1")
        {
            document.required_features.push("particle-bake.v1".into());
        }
        let particle = document
            .compositions
            .iter_mut()
            .flat_map(|composition| &mut composition.layers)
            .flat_map(|layer| &mut layer.effects)
            .find(|effect| effect.kind == "particles")
            .unwrap();
        let mut reference = ParticleBakeRef::from_bake(original_uri, &bake, false).unwrap();
        reference.resolved_project_root = Some(source.clone());
        particle.simulation_bake = Some(reference);

        let project = destination.join("SaveAs.afp");
        let mut target = crate::storage::SaveTarget::new(project.clone()).unwrap();
        target.save(&document, crate::storage::Fault::None).unwrap();
        let reopened = crate::storage::open(&project).unwrap();
        let reopened_effect = reopened
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .flat_map(|layer| &layer.effects)
            .find(|effect| effect.kind == "particles")
            .unwrap();
        assert_eq!(
            *load_resolved_reference(reopened_effect.simulation_bake.as_ref().unwrap()).unwrap(),
            bake
        );
        assert!(reopened_effect
            .simulation_bake
            .as_ref()
            .unwrap()
            .path
            .starts_with("Particle Cache/"));

        let staged = crate::storage::stage_media(
            &document,
            &collected,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let collected_project = collected.join("Project.afp");
        crate::storage::atomic_write(
            &collected_project,
            &crate::storage::project_bytes(&staged, &collected_project).unwrap(),
            crate::storage::Fault::None,
        )
        .unwrap();
        let collected_open = crate::storage::open(&collected_project).unwrap();
        let collected_effect = collected_open
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .flat_map(|layer| &layer.effects)
            .find(|effect| effect.kind == "particles")
            .unwrap();
        assert_eq!(
            *load_resolved_reference(collected_effect.simulation_bake.as_ref().unwrap()).unwrap(),
            bake
        );

        fs::remove_dir_all(source).unwrap();
        assert_eq!(
            *load_resolved_reference(reopened_effect.simulation_bake.as_ref().unwrap()).unwrap(),
            bake
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn save_as_rebases_live_session_and_history_before_source_is_removed() {
        let unique = format!(
            "aetherflow-particle-live-relocate-{}-{}",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        );
        let base = std::env::temp_dir().join(unique);
        let source = base.join("source");
        let destination = base.join("destination");
        let failed_destination = base.join("failed-destination");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&destination).unwrap();
        fs::create_dir_all(&failed_destination).unwrap();

        let mut document = crate::document::Document::parse(include_bytes!(
            "../examples/particle-system-v1-demo.aetherflow.json"
        ))
        .unwrap();
        if !document
            .required_features
            .iter()
            .any(|feature| feature == "particle-bake.v1")
        {
            document.required_features.push("particle-bake.v1".into());
        }
        let (layer_id, width, height, fps, effect_snapshot) = {
            let composition = &document.compositions[0];
            let layer = composition
                .layers
                .iter()
                .find(|layer| {
                    layer
                        .effects
                        .iter()
                        .any(|effect| effect.kind == "particles")
                })
                .unwrap();
            (
                layer.id.clone(),
                composition.width,
                composition.height,
                composition.fps,
                layer
                    .effects
                    .iter()
                    .find(|effect| effect.kind == "particles")
                    .unwrap()
                    .clone(),
            )
        };
        let bake =
            build_static_v1_cancellable(&effect_snapshot, width, height, fps, 0, 2, None).unwrap();
        let uri = write_project_bake(&source, &bake).unwrap();
        let mut reference = ParticleBakeRef::from_bake(uri, &bake, true).unwrap();
        reference.resolved_project_root = Some(source.clone());
        let particle = document
            .compositions
            .iter_mut()
            .flat_map(|composition| &mut composition.layers)
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .iter_mut()
            .find(|effect| effect.kind == "particles")
            .unwrap();
        particle.simulation_bake = Some(reference);
        document.validate().unwrap();

        let mut session = crate::session::Session::new(document).unwrap();
        let initial = session.snapshot();
        session.saved(&initial);
        session
            .apply(
                session.revision(),
                &[crate::session::Command::Name {
                    layer: layer_id.clone(),
                    value: "edited particle layer".into(),
                }],
            )
            .unwrap();
        let snapshot = session.snapshot();
        let original_reference = snapshot.document.compositions[0]
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .iter()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .simulation_bake
            .as_ref()
            .unwrap()
            .clone();
        let time = time(1, 24);
        let expected_samples = frozen_samples_for_render(
            &effect_snapshot_with_reference(
                &snapshot.document,
                &layer_id,
                original_reference.clone(),
            ),
            &original_reference,
            time,
            width,
            height,
        )
        .unwrap();

        let original_revision = session.revision();
        let original_document = session.snapshot().document;
        let original_dirty = session.dirty();
        let mut failed =
            crate::storage::SaveTarget::new(failed_destination.join("Failed.afp")).unwrap();
        assert!(failed
            .save_with_particle_bake_relocations(
                &snapshot.document,
                crate::storage::Fault::BeforeReplace
            )
            .is_err());
        assert_eq!(session.snapshot().document, original_document);
        assert_eq!(session.revision(), original_revision);
        assert_eq!(session.dirty(), original_dirty);
        assert_eq!(
            session.snapshot().document.compositions[0]
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap()
                .effects
                .iter()
                .find(|effect| effect.kind == "particles")
                .unwrap()
                .simulation_bake
                .as_ref()
                .unwrap()
                .resolved_project_root,
            Some(source.clone())
        );

        let project = destination.join("SaveAs.afp");
        let canonical_destination = destination.canonicalize().unwrap();
        let mut target = crate::storage::SaveTarget::new(project.clone()).unwrap();
        let relocations = target
            .save_with_particle_bake_relocations(&snapshot.document, crate::storage::Fault::None)
            .unwrap();
        assert_eq!(relocations.len(), 1);
        assert!(session.saved_with_particle_bake_relocations(&snapshot, &relocations));
        assert!(!session.dirty());
        assert_eq!(session.revision(), original_revision + 1);

        fs::remove_dir_all(&source).unwrap();
        let live = session.snapshot();
        let live_effect = live.document.compositions[0]
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .iter()
            .find(|effect| effect.kind == "particles")
            .unwrap();
        let live_reference = live_effect.simulation_bake.as_ref().unwrap();
        assert_eq!(
            live_reference.resolved_project_root,
            Some(canonical_destination.clone())
        );
        assert_eq!(
            frozen_samples_for_render(live_effect, live_reference, time, width, height).unwrap(),
            expected_samples
        );

        session.undo(session.revision()).unwrap();
        let undo_snapshot = session.snapshot();
        let undo_reference = undo_snapshot.document.compositions[0]
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .iter()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .simulation_bake
            .as_ref()
            .unwrap();
        assert_eq!(
            undo_reference.resolved_project_root,
            Some(canonical_destination.clone())
        );
        load_resolved_reference(undo_reference).unwrap();
        session.redo(session.revision()).unwrap();
        let redo_snapshot = session.snapshot();
        let redo_reference = redo_snapshot.document.compositions[0]
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .iter()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .simulation_bake
            .as_ref()
            .unwrap();
        assert_eq!(
            redo_reference.resolved_project_root,
            Some(canonical_destination)
        );
        load_resolved_reference(redo_reference).unwrap();

        let reopened = crate::storage::open(&project).unwrap();
        let reopened_effect = reopened.compositions[0]
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .iter()
            .find(|effect| effect.kind == "particles")
            .unwrap();
        assert_eq!(
            frozen_samples_for_render(
                reopened_effect,
                reopened_effect.simulation_bake.as_ref().unwrap(),
                time,
                width,
                height,
            )
            .unwrap(),
            expected_samples
        );
        let _ = fs::remove_dir_all(base);
    }

    fn effect_snapshot_with_reference(
        document: &crate::document::Document,
        layer_id: &str,
        reference: ParticleBakeRef,
    ) -> crate::document::Effect {
        let mut effect = document.compositions[0]
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .iter()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .clone();
        effect.simulation_bake = Some(reference);
        effect
    }

    #[test]
    fn bake_reference_requires_particle_bake_feature_and_valid_metadata() {
        let mut document = crate::document::Document::parse(include_bytes!(
            "../examples/particle-system-v1-demo.aetherflow.json"
        ))
        .unwrap();
        let effect = document
            .compositions
            .iter_mut()
            .flat_map(|composition| &mut composition.layers)
            .flat_map(|layer| &mut layer.effects)
            .find(|effect| effect.kind == "particles")
            .unwrap();
        effect.simulation_bake = Some(ParticleBakeRef {
            path: "Particle Cache/particle-demo.afspb".into(),
            format_version: FORMAT_VERSION,
            algorithm_version: ALGORITHM_VERSION,
            start_frame: 0,
            end_frame_exclusive: 10,
            fps: time(24, 1),
            width: 8,
            height: 8,
            fingerprint_sha256: "00".repeat(32),
            binding_fingerprint_sha256: None,
            sidecar_sha256: "11".repeat(32),
            frozen: true,
            resolved_project_root: None,
        });
        assert!(document.validate().is_err());
        document.required_features.push("particle-bake.v1".into());
        assert!(document.validate().is_ok());
        document.compositions[0].layers[0]
            .effects
            .iter_mut()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .simulation_bake
            .as_mut()
            .unwrap()
            .path = "/tmp/Particle Cache/forged.afspb".into();
        assert!(document.validate().is_err());
        document.compositions[0].layers[0]
            .effects
            .iter_mut()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .simulation_bake
            .as_mut()
            .unwrap()
            .path = "Particle Cache/particle-demo.afspb".into();
        document.compositions[0].layers[0]
            .effects
            .iter_mut()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .simulation_bake
            .as_mut()
            .unwrap()
            .path = "Particle Cache/../outside.afspb".into();
        assert!(document.validate().is_err());
    }

    #[test]
    fn graph_particle_bakes_are_rejected_until_graph_transport_exists() {
        let mut document = crate::document::Document::parse(include_bytes!(
            "../examples/particle-system-v1-demo.aetherflow.json"
        ))
        .unwrap();
        let composition_id = document.composition().id.clone();
        let mut effect = crate::effects::default_effect("particles");
        effect.simulation_bake = Some(ParticleBakeRef {
            path: "Particle Cache/graph.afspb".into(),
            format_version: FORMAT_VERSION,
            algorithm_version: ALGORITHM_VERSION,
            start_frame: 0,
            end_frame_exclusive: 10,
            fps: time(24, 1),
            width: 8,
            height: 8,
            fingerprint_sha256: "00".repeat(32),
            binding_fingerprint_sha256: None,
            sidecar_sha256: "11".repeat(32),
            frozen: true,
            resolved_project_root: None,
        });
        crate::node_graph::store_for_composition(
            &mut document,
            &composition_id,
            &crate::node_graph::Graph {
                enabled: true,
                nodes: vec![crate::node_graph::Node {
                    layer_inputs: vec![],
                    maps: None,
                    difference_matte: None,
                    gradient_wipe: None,
                    blend_image: None,
                    compound_arithmetic: None,
                    calculations: None,
                    stereo_views: None,
                    compound_blur: None,
                    vector_blur: None,
                    texturize: None,
                    environment_map: None,
                    color_link: None,
                    displacement_map: None,
                    posterize_time: None,
                    time_difference: None,
                    echo: None,
                    temporal_blend: None,
                    timewarp: None,
                    id: "particle-node".into(),
                    name: "Particles".into(),
                    kind: "effect".into(),
                    layer: None,
                    effect: Some(effect),
                    source: None,
                    secondary: None,
                    mode: "normal".into(),
                    position: [0.0, 0.0],
                }],
            },
        );
        document.required_features.push("particle-bake.v1".into());
        assert!(document.validate().is_err());
    }

    #[test]
    fn static_v1_bake_is_compact_range_bound_and_rejects_animated_drivers() {
        let mut effect = crate::effects::default_effect("particles");
        effect.params.insert("particle_system_version".into(), 1.0);
        effect.params.insert("emission_mode".into(), 1.0);
        effect.params.insert("burst_count".into(), 6.0);
        effect.params.insert("burst_time".into(), 0.5);
        effect.params.insert("lifetime".into(), 2.0);
        let bake = build_static_v1(&effect, 16, 16, time(24, 1), 0, 48).unwrap();
        assert_eq!(bake.states.len(), 6);
        assert!(bake
            .states
            .iter()
            .all(|state| state.birth_time == time(1, 2)));
        let mut animated = effect;
        animated.animation.insert(
            "velocity_x".into(),
            crate::document::Track {
                property: "velocity_x".into(),
                interpolation: "linear".into(),
                keys: vec![crate::document::Key {
                    tangents: None,
                    time: time(0, 1),
                    value: serde_json::json!(1.0),
                }],
            },
        );
        assert!(build_static_v1(&animated, 16, 16, time(24, 1), 0, 48).is_err());
    }
}
