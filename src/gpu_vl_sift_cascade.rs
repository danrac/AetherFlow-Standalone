//! GPU preparation for OpenMVG 2.1's default FAST_CASCADE_HASHING_L2 matcher.
//!
//! This is a separate, unexported prototype. The image-collection matcher
//! centers each descriptor by a global mean of per-view descriptor means,
//! then hashes its 128-byte descriptor with deterministic projections. The
//! projection coefficients are supplied by the independent C++ helper in
//! `tools/camera/openmvg_cascade_projection_v21.cpp`.

use crate::{
    error,
    gpu_context::{self, GpuContext},
    gpu_vl_sift_features::GpuVlFeatFeatureSet,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const MAGIC: &[u8; 8] = b"OMVGCH21";
const HASH_BITS: usize = 128;
const BUCKET_GROUPS: usize = 6;
const BUCKET_BITS: usize = 10;
const PRIMARY_VALUES: usize = HASH_BITS * HASH_BITS;
const SECONDARY_VALUES: usize = BUCKET_GROUPS * BUCKET_BITS * HASH_BITS;
const MAX_VIEWS: usize = 4096;
const MAX_FEATURES: usize = 524_288;
const HASH_RECORD_WORDS: usize = 12;
const MATCH_CHUNK: u32 = 256;
const TOP_CANDIDATES: u32 = 10;
const NO_MATCH: u32 = u32::MAX;

fn words_as_le_bytes(words: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes
}

fn floats_as_le_bytes(values: &[f32]) -> Vec<u8> {
    let words = values
        .iter()
        .map(|value| value.to_bits())
        .collect::<Vec<_>>();
    words_as_le_bytes(&words)
}

fn ranges_as_le_bytes(ranges: &[[u32; 2]]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(ranges.len() * 8);
    for range in ranges {
        bytes.extend_from_slice(&range[0].to_le_bytes());
        bytes.extend_from_slice(&range[1].to_le_bytes());
    }
    bytes
}

const MEAN_WGSL: &str = r#"
struct Params { view_count: u32, _a: u32, _b: u32, _c: u32 }
struct ViewRange { start: u32, count: u32 }

@group(0) @binding(0) var<storage, read> descriptors: array<u32>;
@group(0) @binding(1) var<storage, read> ranges: array<ViewRange>;
@group(0) @binding(2) var<storage, read_write> view_means: array<f32>;
@group(0) @binding(3) var<uniform> params: Params;
@group(0) @binding(4) var<storage, read_write> global_mean: array<f32>;

fn descriptor_byte(index: u32) -> u32 {
    let word = descriptors[index / 4u];
    return (word >> ((index % 4u) * 8u)) & 255u;
}

@compute @workgroup_size(64, 1, 1)
fn per_view_mean(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    let total = params.view_count * 128u;
    if index >= total { return; }
    let view_index = index / 128u;
    let component = index % 128u;
    let range = ranges[view_index];
    var sum = 0.0;
    for (var feature = 0u; feature < range.count; feature += 1u) {
        let byte_index = (range.start + feature) * 128u + component;
        sum += f32(descriptor_byte(byte_index));
    }
    if range.count > 0u {
        view_means[index] = sum / f32(range.count);
    } else {
        view_means[index] = 0.0;
    }
}

@compute @workgroup_size(64, 1, 1)
fn across_view_mean(@builtin(global_invocation_id) gid: vec3<u32>) {
    let component = gid.x;
    if component >= 128u { return; }
    var sum = 0.0;
    for (var view_index = 0u; view_index < params.view_count; view_index += 1u) {
        sum += view_means[view_index * 128u + component];
    }
    global_mean[component] = sum / f32(params.view_count);
}
"#;

const HASH_WGSL: &str = r#"
struct Params { descriptor_count: u32, _a: u32, _b: u32, _c: u32 }

@group(0) @binding(0) var<storage, read> descriptors: array<u32>;
@group(0) @binding(1) var<storage, read> global_mean: array<f32>;
@group(0) @binding(2) var<storage, read> primary_projection: array<f32>;
@group(0) @binding(3) var<storage, read> secondary_projection: array<f32>;
@group(0) @binding(4) var<storage, read_write> hashes: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;

fn descriptor_byte(index: u32) -> u32 {
    let word = descriptors[index / 4u];
    return (word >> ((index % 4u) * 8u)) & 255u;
}

fn centered(feature: u32, component: u32) -> f32 {
    return f32(descriptor_byte(feature * 128u + component)) - global_mean[component];
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let feature = gid.x;
    if feature >= params.descriptor_count { return; }
    let base = feature * 12u;

    for (var hash_bit = 0u; hash_bit < 128u; hash_bit += 1u) {
        var projected = 0.0;
        for (var component = 0u; component < 128u; component += 1u) {
            projected += primary_projection[hash_bit * 128u + component]
                * centered(feature, component);
        }
        if projected > 0.0 {
            let word_index = hash_bit / 32u;
            hashes[base + word_index] |= 1u << (hash_bit % 32u);
        }
    }

    for (var group = 0u; group < 6u; group += 1u) {
        var bucket = 0u;
        for (var bit = 0u; bit < 10u; bit += 1u) {
            let projection_index = (group * 10u + bit) * 128u;
            var projected = 0.0;
            for (var component = 0u; component < 128u; component += 1u) {
                projected += secondary_projection[projection_index + component]
                    * centered(feature, component);
            }
            bucket = (bucket << 1u) + select(0u, 1u, projected > 0.0);
        }
        hashes[base + 4u + group] = bucket;
    }
}
"#;

const CANDIDATES_WGSL: &str = r#"
struct Params {
    query_count: u32, database_count: u32, chunks_per_query: u32, query_offset: u32,
    _pad0: u32, _pad1: u32, _pad2: u32, _pad3: u32,
}

@group(0) @binding(0) var<storage, read> query_hashes: array<u32>;
@group(0) @binding(1) var<storage, read> database_hashes: array<u32>;
@group(0) @binding(2) var<storage, read_write> chunk_candidates: array<vec4<u32>>;
@group(0) @binding(3) var<storage, read_write> raw_memberships: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;

var<workgroup> ranked: array<vec4<u32>, 256>;
var<workgroup> memberships: array<u32, 256>;

fn after(a: vec4<u32>, b: vec4<u32>) -> bool {
    if a.w != b.w { return a.w == 0u; }
    if a.w == 0u { return false; }
    if a.y != b.y { return a.y > b.y; }
    if a.z != b.z { return a.z > b.z; }
    return a.x > b.x;
}

@compute @workgroup_size(64, 1, 1)
fn main(
    @builtin(local_invocation_id) local_id: vec3<u32>,
    @builtin(workgroup_id) workgroup_id: vec3<u32>,
) {
    let query_local = workgroup_id.x;
    let query = params.query_offset + query_local;
    let chunk = workgroup_id.y;
    if query_local >= params.query_count || chunk >= params.chunks_per_query { return; }
    let query_base = query * 12u;
    let first_database = chunk * 256u;

    for (var lane_index = local_id.x; lane_index < 256u; lane_index += 64u) {
        let database_index = first_database + lane_index;
        var membership_count = 0u;
        var first_matching_group = 6u;
        var hamming = 0u;
        if database_index < params.database_count {
            let database_base = database_index * 12u;
            for (var group = 0u; group < 6u; group += 1u) {
                if query_hashes[query_base + 4u + group]
                    == database_hashes[database_base + 4u + group] {
                    membership_count += 1u;
                    if first_matching_group == 6u { first_matching_group = group; }
                }
            }
            if membership_count > 0u {
                for (var word = 0u; word < 4u; word += 1u) {
                    hamming += countOneBits(query_hashes[query_base + word]
                        ^ database_hashes[database_base + word]);
                }
                ranked[lane_index] = vec4<u32>(database_index, hamming, first_matching_group, 1u);
            } else {
                ranked[lane_index] = vec4<u32>(0xffffffffu, 0u, 0u, 0u);
            }
        } else {
            ranked[lane_index] = vec4<u32>(0xffffffffu, 0u, 0u, 0u);
        }
        memberships[lane_index] = membership_count;
    }
    workgroupBarrier();

    for (var stride = 128u; stride > 0u; stride = stride / 2u) {
        for (var lane_index = local_id.x; lane_index < stride; lane_index += 64u) {
            memberships[lane_index] += memberships[lane_index + stride];
        }
        workgroupBarrier();
    }
    if local_id.x == 0u {
        raw_memberships[query_local * params.chunks_per_query + chunk] = memberships[0];
    }
    workgroupBarrier();

    for (var width = 2u; width <= 256u; width = width * 2u) {
        for (var distance = width / 2u; distance > 0u; distance = distance / 2u) {
            for (var lane_index = local_id.x; lane_index < 256u; lane_index += 64u) {
                let partner = lane_index ^ distance;
                if partner > lane_index {
                    let ascending = (lane_index & width) == 0u;
                    let must_swap = after(ranked[lane_index], ranked[partner]);
                    if ascending == must_swap {
                        let temporary = ranked[lane_index];
                        ranked[lane_index] = ranked[partner];
                        ranked[partner] = temporary;
                    }
                }
            }
            workgroupBarrier();
        }
    }

    for (var slot = local_id.x; slot < 10u; slot += 64u) {
        let output_index = (query_local * params.chunks_per_query + chunk) * 10u + slot;
        chunk_candidates[output_index] = ranked[slot];
    }
}
"#;

const FINAL_MATCH_WGSL: &str = r#"
struct Params {
    query_count: u32, database_count: u32, chunks_per_query: u32, query_offset: u32,
    ratio_squared: f32, _pad0: u32, _pad1: u32, _pad2: u32,
}

@group(0) @binding(0) var<storage, read> query_descriptors: array<u32>;
@group(0) @binding(1) var<storage, read> database_descriptors: array<u32>;
@group(0) @binding(2) var<storage, read> chunk_candidates: array<vec4<u32>>;
@group(0) @binding(3) var<storage, read> raw_memberships: array<u32>;
@group(0) @binding(4) var<storage, read_write> result_indices: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;

fn query_descriptor_byte(index: u32) -> u32 {
    let word = query_descriptors[index / 4u];
    return (word >> ((index % 4u) * 8u)) & 255u;
}

fn database_descriptor_byte(index: u32) -> u32 {
    let word = database_descriptors[index / 4u];
    return (word >> ((index % 4u) * 8u)) & 255u;
}

fn ranked_before(a: vec4<u32>, b: vec4<u32>) -> bool {
    if a.w != b.w { return a.w > b.w; }
    if a.w == 0u { return false; }
    if a.y != b.y { return a.y < b.y; }
    if a.z != b.z { return a.z < b.z; }
    return a.x < b.x;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let query_local = gid.x;
    if query_local >= params.query_count { return; }
    let query = params.query_offset + query_local;
    var raw_count = 0u;
    for (var chunk = 0u; chunk < params.chunks_per_query; chunk += 1u) {
        raw_count += raw_memberships[query_local * params.chunks_per_query + chunk];
    }
    if raw_count <= 2u {
        result_indices[query] = 0xffffffffu;
        return;
    }

    var best_candidates: array<vec4<u32>, 10>;
    for (var slot = 0u; slot < 10u; slot += 1u) {
        best_candidates[slot] = vec4<u32>(0xffffffffu, 0u, 0u, 0u);
    }
    for (var chunk = 0u; chunk < params.chunks_per_query; chunk += 1u) {
        for (var candidate_slot = 0u; candidate_slot < 10u; candidate_slot += 1u) {
            let item = chunk_candidates[(query_local * params.chunks_per_query + chunk) * 10u + candidate_slot];
            if item.w == 0u { continue; }
            var insertion = 10u;
            for (var slot = 0u; slot < 10u; slot += 1u) {
                if ranked_before(item, best_candidates[slot]) {
                    insertion = slot;
                    break;
                }
            }
            if insertion < 10u {
                for (var reverse = 0u; reverse < 9u; reverse += 1u) {
                    let slot = 9u - reverse;
                    if slot > insertion { best_candidates[slot] = best_candidates[slot - 1u]; }
                }
                best_candidates[insertion] = item;
            }
        }
    }

    var best_distance = 3.402823466e+38;
    var second_distance = 3.402823466e+38;
    var best_index = 0xffffffffu;
    var second_index = 0xffffffffu;
    var candidate_count = 0u;
    for (var slot = 0u; slot < 10u; slot += 1u) {
        let candidate = best_candidates[slot];
        if candidate.w == 0u { continue; }
        candidate_count += 1u;
        var distance = 0.0;
        for (var component = 0u; component < 128u; component += 4u) {
            let qbase = query * 128u + component;
            let dbase = candidate.x * 128u + component;
            let d0 = f32(query_descriptor_byte(qbase))
                - f32(database_descriptor_byte(dbase));
            let d1 = f32(query_descriptor_byte(qbase + 1u))
                - f32(database_descriptor_byte(dbase + 1u));
            let d2 = f32(query_descriptor_byte(qbase + 2u))
                - f32(database_descriptor_byte(dbase + 2u));
            let d3 = f32(query_descriptor_byte(qbase + 3u))
                - f32(database_descriptor_byte(dbase + 3u));
            distance += d0 * d0 + d1 * d1 + d2 * d2 + d3 * d3;
        }
        if distance < best_distance || (distance == best_distance && candidate.x < best_index) {
            second_distance = best_distance;
            second_index = best_index;
            best_distance = distance;
            best_index = candidate.x;
        } else if distance < second_distance
            || (distance == second_distance && candidate.x < second_index) {
            second_distance = distance;
            second_index = candidate.x;
        }
    }
    if candidate_count >= 2u && best_distance < params.ratio_squared * second_distance {
        result_indices[query] = best_index;
    } else {
        result_indices[query] = 0xffffffffu;
    }
}
"#;

#[derive(Clone, Debug, PartialEq)]
pub struct CascadeProjectionSet {
    primary: Vec<f32>,
    secondary: Vec<f32>,
}

impl CascadeProjectionSet {
    /// Load the checked-in projection stream generated for the pinned macOS
    /// OpenMVG 2.1 runtime. Runtime matching does not compile helper code or
    /// depend on temporary files.
    pub fn from_bundled_asset() -> Result<Self> {
        Self::from_bytes(include_bytes!(
            "../assets/openmvg-v21-cascade-projections.bin"
        ))
    }

    /// Parse the versioned little-endian stream emitted by the pinned C++
    /// helper. Rejects alternative dimensions and non-finite coefficients.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 20 + (PRIMARY_VALUES + SECONDARY_VALUES) * 4
            || &bytes[..8] != MAGIC
            || read_u32(bytes, 8) != HASH_BITS as u32
            || read_u32(bytes, 12) != BUCKET_GROUPS as u32
            || read_u32(bytes, 16) != BUCKET_BITS as u32
        {
            return Err(fail(
                "INVALID_VALUE",
                "OpenMVG CascadeHasher projection header is invalid",
            ));
        }
        let values = bytes[20..]
            .chunks_exact(4)
            .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
            .collect::<Vec<_>>();
        if values.iter().any(|value| !value.is_finite()) {
            return Err(fail(
                "INVALID_VALUE",
                "OpenMVG CascadeHasher coefficients must be finite",
            ));
        }
        let secondary = values[PRIMARY_VALUES..].to_vec();
        Ok(Self {
            primary: values[..PRIMARY_VALUES].to_vec(),
            secondary,
        })
    }

    pub fn primary(&self) -> &[f32] {
        &self.primary
    }

    pub fn secondary(&self) -> &[f32] {
        &self.secondary
    }
}

/// A descriptor view with its centered projection hashes resident on the
/// shared device. The retained reservation accounts for both resident input
/// and hash buffers until this view is dropped.
pub struct GpuCascadeView {
    context: Arc<GpuContext>,
    descriptors: wgpu::Buffer,
    hashes: wgpu::Buffer,
    count: u32,
    _reservation: Mutex<gpu_context::TransientReservation>,
}

impl GpuCascadeView {
    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }

    pub fn count(&self) -> u32 {
        self.count
    }
}

/// Upload and hash one view's scalar RootSIFT descriptors. Projection math is
/// performed entirely on GPU; the caller supplies the shared zero-mean vector
/// and exact pinned CascadeHasher coefficients.
pub fn hash_view(
    features: &GpuVlFeatFeatureSet,
    global_mean: &[f32; 128],
    projections: &CascadeProjectionSet,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuCascadeView> {
    let context = features.context();
    let count = u32::try_from(features.features.len())
        .map_err(|_| fail("LIMIT_EXCEEDED", "CascadeHasher feature count exceeds u32"))?;
    if count > MAX_FEATURES as u32 {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "CascadeHasher view exceeds its bounded descriptor cap",
        ));
    }
    if global_mean.iter().any(|value| !value.is_finite()) {
        return Err(fail("INVALID_VALUE", "CascadeHasher mean must be finite"));
    }
    if count == 0 {
        return Err(fail(
            "INVALID_VALUE",
            "empty CascadeHasher views do not need hash buffers",
        ));
    }
    if cancelled() {
        return Err(fail("CANCELLED", "CascadeHasher hashing cancelled"));
    }

    let input_bytes = u64::from(count) * 128;
    let output_bytes = u64::from(count) * HASH_RECORD_WORDS as u64 * 4;
    let projection_bytes = ((PRIMARY_VALUES + SECONDARY_VALUES) * 4) as u64;
    let scratch_bytes = input_bytes + output_bytes + projection_bytes + 128 * 4 + 16;
    let limits = context.device.limits();
    let max_storage = limits.max_storage_buffer_binding_size;
    if input_bytes > max_storage
        || output_bytes > max_storage
        || input_bytes > limits.max_buffer_size
        || output_bytes > limits.max_buffer_size
        || scratch_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "CascadeHasher view exceeds active GPU resource limits",
        ));
    }
    let mut reservation =
        context.reserve_transient(scratch_bytes, "OpenMVG CascadeHasher view hashes")?;

    let mut descriptor_bytes = Vec::with_capacity(input_bytes as usize);
    for feature in &features.features {
        descriptor_bytes.extend_from_slice(&feature.descriptor);
    }
    let descriptor_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG CascadeHasher view descriptors"),
            contents: &descriptor_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let mean_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG CascadeHasher global descriptor mean"),
            contents: &floats_as_le_bytes(global_mean),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let primary_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG CascadeHasher primary projection"),
            contents: &floats_as_le_bytes(&projections.primary),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let secondary_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG CascadeHasher secondary projections"),
            contents: &floats_as_le_bytes(&projections.secondary),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG CascadeHasher view hash records"),
        size: output_bytes,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let params = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG CascadeHasher hash parameters"),
            contents: &words_as_le_bytes(&[count, 0, 0, 0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let pipeline = hash_pipeline(context.clone())?;
    let bindings = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("OpenMVG CascadeHasher projection bindings"),
            layout: &pipeline.pipeline.get_bind_group_layout(0),
            entries: &[
                buffer_entry(0, &descriptor_buffer),
                buffer_entry(1, &mean_buffer),
                buffer_entry(2, &primary_buffer),
                buffer_entry(3, &secondary_buffer),
                buffer_entry(4, &output),
                buffer_entry(5, &params),
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("OpenMVG CascadeHasher view projection"),
        });
    encoder.clear_buffer(&output, 0, None);
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("OpenMVG primary hashes and six buckets"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.dispatch_workgroups(count.div_ceil(64), 1, 1);
    }
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    context
        .ensure_healthy()
        .map_err(|error| fail("GPU_VALIDATION_ERROR", error))?;
    let created = GpuCascadeView {
        context,
        descriptors: descriptor_buffer,
        hashes: output,
        count,
        _reservation: Mutex::new(reservation),
    };
    Ok(created)
}

/// Match query view J against database view I with OpenMVG 2.1's default
/// `FAST_CASCADE_HASHING_L2` candidate order, top-10 exact squared-L2 rerank,
/// and strict squared distance ratio. Returns `(query_index, database_index)`
/// pairs in query order; callers may then perform the pinned scalar XY
/// duplicate filter without reading any image or descriptor pixels back.
pub fn match_cascade(
    query: &GpuCascadeView,
    database: &GpuCascadeView,
    ratio: f32,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(u32, u32)>> {
    if !Arc::ptr_eq(&query.context, &database.context) {
        return Err(fail(
            "GPU_CONTEXT_MISMATCH",
            "CascadeHasher query and database must share one GPU context",
        ));
    }
    if !ratio.is_finite() || !(0.0..=1.0).contains(&ratio) {
        return Err(fail(
            "INVALID_VALUE",
            "CascadeHasher ratio must be finite in [0,1]",
        ));
    }
    if query.count == 0 || database.count == 0 {
        return Ok(Vec::new());
    }
    if cancelled() {
        return Err(fail("CANCELLED", "CascadeHasher matching cancelled"));
    }
    let context = query.context.clone();
    let chunks_per_query = database.count.div_ceil(MATCH_CHUNK);
    let per_query_candidate_bytes = u64::from(chunks_per_query)
        .checked_mul(u64::from(TOP_CANDIDATES) * 16)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "CascadeHasher candidate size overflow"))?;
    let limits = context.device.limits();
    let max_storage = limits.max_storage_buffer_binding_size;
    if per_query_candidate_bytes == 0 || per_query_candidate_bytes > max_storage {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "one CascadeHasher query exceeds the device candidate-buffer limit",
        ));
    }
    let batch_queries = (max_storage / per_query_candidate_bytes)
        .min(u64::from(limits.max_compute_workgroups_per_dimension))
        .min(u64::from(query.count)) as u32;
    if batch_queries == 0 {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "CascadeHasher matching cannot fit one query on this device",
        ));
    }
    let batch_candidate_bytes = u64::from(batch_queries) * per_query_candidate_bytes;
    let batch_raw_bytes = u64::from(batch_queries) * u64::from(chunks_per_query) * 4;
    let result_bytes = u64::from(query.count) * 4;
    let candidate_staging_bytes = result_bytes;
    if chunks_per_query > limits.max_compute_workgroups_per_dimension
        || batch_raw_bytes > max_storage
        || result_bytes > max_storage
        || result_bytes > limits.max_buffer_size
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "CascadeHasher matching dimensions exceed active device limits",
        ));
    }
    let batch_count = u64::from(query.count).div_ceil(u64::from(batch_queries));
    let uniform_bytes = batch_count
        .checked_mul(64)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "CascadeHasher uniform size overflow"))?;
    let scratch_bytes = batch_candidate_bytes
        .checked_add(batch_raw_bytes)
        .and_then(|value| value.checked_add(result_bytes * 2))
        .and_then(|value| value.checked_add(uniform_bytes))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "CascadeHasher scratch size overflow"))?;
    if scratch_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "CascadeHasher candidate and result buffers exceed the shared transient budget",
        ));
    }
    let mut reservation =
        context.reserve_transient(scratch_bytes, "OpenMVG cascade candidate matching")?;
    let candidate_pipeline = match_pipeline(context.clone())?;
    let chunk_candidates = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG cascade top-10 candidates per bucket chunk"),
        size: batch_candidate_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let raw_memberships = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG cascade raw bucket membership counts"),
        size: batch_raw_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let result_indices = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG cascade ratio-filtered match indices"),
        size: result_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG compact accepted-match readback"),
        size: candidate_staging_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut query_offset = 0u32;
    while query_offset < query.count {
        if cancelled() {
            return Err(fail("CANCELLED", "CascadeHasher matching cancelled"));
        }
        let this_batch = batch_queries.min(query.count - query_offset);
        let candidate_params =
            context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("OpenMVG cascade candidate work parameters"),
                    contents: &words_as_le_bytes(&[
                        this_batch,
                        database.count,
                        chunks_per_query,
                        query_offset,
                        0u32,
                        0,
                        0,
                        0,
                    ]),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
        let final_params = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("OpenMVG cascade exact-distance ratio parameters"),
                contents: &words_as_le_bytes(&[
                    this_batch,
                    database.count,
                    chunks_per_query,
                    query_offset,
                    (ratio * ratio).to_bits(),
                    0,
                    0,
                    0,
                ]),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let candidate_bindings = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("OpenMVG cascade bucket candidate bindings"),
                layout: &candidate_pipeline.candidates.get_bind_group_layout(0),
                entries: &[
                    buffer_entry(0, &query.hashes),
                    buffer_entry(1, &database.hashes),
                    buffer_entry(2, &chunk_candidates),
                    buffer_entry(3, &raw_memberships),
                    buffer_entry(4, &candidate_params),
                ],
            });
        let final_bindings = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("OpenMVG cascade exact distance and ratio bindings"),
                layout: &candidate_pipeline.final_match.get_bind_group_layout(0),
                entries: &[
                    buffer_entry(0, &query.descriptors),
                    buffer_entry(1, &database.descriptors),
                    buffer_entry(2, &chunk_candidates),
                    buffer_entry(3, &raw_memberships),
                    buffer_entry(4, &result_indices),
                    buffer_entry(5, &final_params),
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("OpenMVG cascade candidate and ratio dispatch"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("OpenMVG cascade bucket union and Hamming ranking"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&candidate_pipeline.candidates);
            pass.set_bind_group(0, &candidate_bindings, &[]);
            pass.dispatch_workgroups(this_batch, chunks_per_query, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("OpenMVG exact top-10 L2 and distance-ratio test"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&candidate_pipeline.final_match);
            pass.set_bind_group(0, &final_bindings, &[]);
            pass.dispatch_workgroups(this_batch.div_ceil(64), 1, 1);
        }
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        query_offset += this_batch;
    }
    let mut copy = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("OpenMVG compact match readback copy"),
        });
    copy.copy_buffer_to_buffer(&result_indices, 0, &staging, 0, result_bytes);
    let submission = context.queue.submit([copy.finish()]);
    reservation.track_submission(&submission);
    let bytes = map_bytes(&context, &staging, &submission)?;
    let mut matches = Vec::new();
    for query_index in 0..query.count as usize {
        let offset = query_index * 4;
        let database_index = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        if database_index != NO_MATCH {
            matches.push((query_index as u32, database_index));
        }
    }
    drop(reservation);
    Ok(matches)
}

/// GPU-computed global descriptor mean used by OpenMVG's image-collection
/// CascadeHasher. Each view contributes its mean equally, including an empty
/// view's zero row, exactly as `Cascade_Hashing_Matcher_Regions` constructs
/// its `matForZeroMean` matrix.
pub fn global_zero_mean(
    views: &[&GpuVlFeatFeatureSet],
    cancelled: &dyn Fn() -> bool,
) -> Result<[f32; 128]> {
    if views.is_empty() || views.len() > MAX_VIEWS {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "CascadeHasher view count is outside the supported bound",
        ));
    }
    let context = views[0].context();
    if views
        .iter()
        .any(|view| !Arc::ptr_eq(&context, &view.context()))
    {
        return Err(fail(
            "GPU_CONTEXT_MISMATCH",
            "CascadeHasher views must share one GPU context",
        ));
    }
    let total_features = views
        .iter()
        .try_fold(0usize, |total, view| total.checked_add(view.features.len()))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "CascadeHasher feature count overflow"))?;
    if total_features > MAX_FEATURES {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "CascadeHasher descriptor count exceeds the bounded GPU input cap",
        ));
    }
    if cancelled() {
        return Err(fail("CANCELLED", "CascadeHasher mean was cancelled"));
    }

    let descriptor_bytes = total_features
        .checked_mul(128)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "descriptor byte count overflow"))?;
    let range_bytes = views.len() * 8;
    let mean_bytes = views.len() * 128 * 4;
    let context_limits = context.device.limits();
    let max_storage = context_limits.max_storage_buffer_binding_size;
    for (label, bytes) in [
        ("descriptor", descriptor_bytes),
        ("view range", range_bytes),
        ("view mean", mean_bytes),
    ] {
        if bytes == 0 && label == "descriptor" {
            continue;
        }
        if bytes as u64 > max_storage || bytes as u64 > context_limits.max_buffer_size {
            return Err(fail(
                "LIMIT_EXCEEDED",
                format!("CascadeHasher {label} buffer exceeds device limits"),
            ));
        }
    }
    let descriptor_buffer_bytes = (descriptor_bytes as u64).max(4);
    let scratch_bytes = descriptor_buffer_bytes + range_bytes as u64 + mean_bytes as u64 + 1024;
    if scratch_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "CascadeHasher mean exceeds the transient GPU budget",
        ));
    }
    let mut reservation =
        context.reserve_transient(scratch_bytes, "OpenMVG cascade descriptor mean")?;

    let mut descriptors = Vec::with_capacity(descriptor_bytes);
    let mut ranges = Vec::<[u32; 2]>::with_capacity(views.len());
    let mut start = 0u32;
    for view in views {
        let count = u32::try_from(view.features.len())
            .map_err(|_| fail("LIMIT_EXCEEDED", "view feature count exceeds u32"))?;
        ranges.push([start, count]);
        for feature in &view.features {
            descriptors.extend_from_slice(&feature.descriptor);
        }
        start = start
            .checked_add(count)
            .ok_or_else(|| fail("LIMIT_EXCEEDED", "descriptor index overflow"))?;
    }

    let descriptor_words = if descriptors.is_empty() {
        vec![0u32]
    } else {
        descriptors
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
            .collect::<Vec<_>>()
    };
    let descriptor_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG CascadeHasher input descriptors"),
            contents: &words_as_le_bytes(&descriptor_words),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let range_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG CascadeHasher image ranges"),
            contents: &ranges_as_le_bytes(&ranges),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let view_mean_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG CascadeHasher per-view means"),
        size: mean_bytes as u64,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let global_mean_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG CascadeHasher global mean"),
        size: 128 * 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG CascadeHasher compact mean readback"),
        size: 128 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let params = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG CascadeHasher mean parameters"),
            contents: &words_as_le_bytes(&[views.len() as u32, 0, 0, 0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let pipelines = mean_pipelines(context.clone())?;
    let per_view_bind = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("OpenMVG CascadeHasher per-view mean bindings"),
            layout: &pipelines.per_view.get_bind_group_layout(0),
            entries: &[
                buffer_entry(0, &descriptor_buffer),
                buffer_entry(1, &range_buffer),
                buffer_entry(2, &view_mean_buffer),
                buffer_entry(3, &params),
                buffer_entry(4, &global_mean_buffer),
            ],
        });
    let global_bind = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("OpenMVG CascadeHasher global mean bindings"),
            layout: &pipelines.global.get_bind_group_layout(0),
            entries: &[
                buffer_entry(0, &descriptor_buffer),
                buffer_entry(1, &range_buffer),
                buffer_entry(2, &view_mean_buffer),
                buffer_entry(3, &params),
                buffer_entry(4, &global_mean_buffer),
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("OpenMVG CascadeHasher GPU mean reduction"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("OpenMVG per-view descriptor means"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.per_view);
        pass.set_bind_group(0, &per_view_bind, &[]);
        pass.dispatch_workgroups((views.len() as u32 * 128).div_ceil(64), 1, 1);
    }
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("OpenMVG view-balanced descriptor mean"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.global);
        pass.set_bind_group(0, &global_bind, &[]);
        pass.dispatch_workgroups(2, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&global_mean_buffer, 0, &staging, 0, 128 * 4);
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    let bytes = map_bytes(&context, &staging, &submission)?;
    let mut mean = [0.0f32; 128];
    for (index, slot) in mean.iter_mut().enumerate() {
        *slot = f32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap());
    }
    if mean.iter().any(|value| !value.is_finite()) {
        return Err(fail(
            "GPU_INVALID_OUTPUT",
            "CascadeHasher mean is non-finite",
        ));
    }
    drop(reservation);
    Ok(mean)
}

struct MeanPipelines {
    context: Arc<GpuContext>,
    per_view: wgpu::ComputePipeline,
    global: wgpu::ComputePipeline,
}

struct HashPipeline {
    context: Arc<GpuContext>,
    pipeline: wgpu::ComputePipeline,
}

struct MatcherPipelines {
    context: Arc<GpuContext>,
    candidates: wgpu::ComputePipeline,
    final_match: wgpu::ComputePipeline,
}

static MEAN_PIPELINES: OnceLock<Mutex<Option<Arc<MeanPipelines>>>> = OnceLock::new();
static HASH_PIPELINE: OnceLock<Mutex<Option<Arc<HashPipeline>>>> = OnceLock::new();
static MATCH_PIPELINES: OnceLock<Mutex<Option<Arc<MatcherPipelines>>>> = OnceLock::new();

fn match_pipeline(context: Arc<GpuContext>) -> Result<Arc<MatcherPipelines>> {
    let cache = MATCH_PIPELINES.get_or_init(Default::default);
    let mut installed = cache.lock().map_err(|_| {
        fail(
            "GPU_SIFT_ERROR",
            "CascadeHasher matching pipeline cache poisoned",
        )
    })?;
    if let Some(existing) = installed.as_ref() {
        if !Arc::ptr_eq(&existing.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "CascadeHasher matching pipeline belongs to another GPU context",
            ));
        }
        return Ok(existing.clone());
    }
    let candidate_shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG CascadeHasher bucket candidate WGSL"),
            source: wgpu::ShaderSource::Wgsl(CANDIDATES_WGSL.into()),
        });
    let candidate_layout =
        context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("OpenMVG CascadeHasher candidate layout"),
                entries: &[
                    storage_entry(0, true),
                    storage_entry(1, true),
                    storage_entry(2, false),
                    storage_entry(3, false),
                    uniform_entry(4, 32),
                ],
            });
    let candidate_pipeline_layout =
        context
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("OpenMVG CascadeHasher candidate pipeline layout"),
                bind_group_layouts: &[Some(&candidate_layout)],
                immediate_size: 0,
            });
    let final_shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG CascadeHasher exact ratio WGSL"),
            source: wgpu::ShaderSource::Wgsl(FINAL_MATCH_WGSL.into()),
        });
    let final_layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OpenMVG CascadeHasher exact ratio layout"),
            entries: &[
                storage_entry(0, true),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
                uniform_entry(5, 32),
            ],
        });
    let final_pipeline_layout =
        context
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("OpenMVG CascadeHasher exact ratio pipeline layout"),
                bind_group_layouts: &[Some(&final_layout)],
                immediate_size: 0,
            });
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let candidates = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("OpenMVG CascadeHasher candidate union and Hamming ranking"),
            layout: Some(&candidate_pipeline_layout),
            module: &candidate_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let final_match = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("OpenMVG CascadeHasher exact L2 and ratio"),
            layout: Some(&final_pipeline_layout),
            module: &final_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    let created = Arc::new(MatcherPipelines {
        context,
        candidates,
        final_match,
    });
    *installed = Some(created.clone());
    Ok(created)
}

fn hash_pipeline(context: Arc<GpuContext>) -> Result<Arc<HashPipeline>> {
    let cache = HASH_PIPELINE.get_or_init(Default::default);
    let mut installed = cache.lock().map_err(|_| {
        fail(
            "GPU_SIFT_ERROR",
            "CascadeHasher hash pipeline cache poisoned",
        )
    })?;
    if let Some(existing) = installed.as_ref() {
        if !Arc::ptr_eq(&existing.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "CascadeHasher hash pipeline belongs to another GPU context",
            ));
        }
        return Ok(existing.clone());
    }
    let shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG CascadeHasher projection WGSL"),
            source: wgpu::ShaderSource::Wgsl(HASH_WGSL.into()),
        });
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OpenMVG CascadeHasher projection layout"),
            entries: &[
                storage_entry(0, true),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
                uniform_entry(5, 16),
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("OpenMVG CascadeHasher projection pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let created_pipeline =
        context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("OpenMVG CascadeHasher primary and secondary projection"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    let created = Arc::new(HashPipeline {
        context,
        pipeline: created_pipeline,
    });
    *installed = Some(created.clone());
    Ok(created)
}

fn mean_pipelines(context: Arc<GpuContext>) -> Result<Arc<MeanPipelines>> {
    let cache = MEAN_PIPELINES.get_or_init(Default::default);
    let mut installed = cache
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "CascadeHasher pipeline cache poisoned"))?;
    if let Some(existing) = installed.as_ref() {
        if !Arc::ptr_eq(&existing.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "CascadeHasher mean pipeline belongs to another GPU context",
            ));
        }
        return Ok(existing.clone());
    }
    let shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG CascadeHasher descriptor mean WGSL"),
            source: wgpu::ShaderSource::Wgsl(MEAN_WGSL.into()),
        });
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OpenMVG CascadeHasher mean layout"),
            entries: &[
                storage_entry(0, true),
                storage_entry(1, true),
                storage_entry(2, false),
                uniform_entry(3, 16),
                storage_entry(4, false),
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("OpenMVG CascadeHasher mean pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let per_view = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("OpenMVG per-view descriptor mean"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("per_view_mean"),
            compilation_options: Default::default(),
            cache: None,
        });
    let global = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("OpenMVG global descriptor mean"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("across_view_mean"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    let created = Arc::new(MeanPipelines {
        context,
        per_view,
        global,
    });
    *installed = Some(created.clone());
    Ok(created)
}

fn buffer_entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: std::num::NonZeroU64::new(size),
        },
        count: None,
    }
}

fn map_bytes(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: &wgpu::SubmissionIndex,
) -> Result<Vec<u8>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission.clone()),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    context
        .ensure_healthy()
        .map_err(|error| fail("GPU_VALIDATION_ERROR", error))?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    let bytes = mapped.to_vec();
    drop(mapped);
    buffer.unmap();
    Ok(bytes)
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-openmvg-cascade", &message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    fn synthetic_view(
        context: &Arc<GpuContext>,
        descriptors: &[[u8; 128]],
        hashes: &[[u32; HASH_RECORD_WORDS]],
        label: &'static str,
    ) -> GpuCascadeView {
        assert_eq!(descriptors.len(), hashes.len());
        assert!(!descriptors.is_empty());
        let mut descriptor_bytes = Vec::with_capacity(descriptors.len() * 128);
        for descriptor in descriptors {
            descriptor_bytes.extend_from_slice(descriptor);
        }
        let hash_bytes = hashes
            .iter()
            .flat_map(|record| record.iter().flat_map(|word| word.to_le_bytes()))
            .collect::<Vec<_>>();
        let reservation = context
            .reserve_transient(
                descriptor_bytes.len() as u64 + hash_bytes.len() as u64,
                format!("synthetic OpenMVG cascade fixture: {label}"),
            )
            .unwrap();
        let descriptor_buffer =
            context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Synthetic cascade descriptors"),
                    contents: &descriptor_bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                });
        let hash_buffer = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Synthetic cascade hash records"),
                contents: &hash_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        GpuCascadeView {
            context: context.clone(),
            descriptors: descriptor_buffer,
            hashes: hash_buffer,
            count: descriptors.len() as u32,
            _reservation: Mutex::new(reservation),
        }
    }

    fn synthetic_hash(hamming: u32) -> [u32; HASH_RECORD_WORDS] {
        let mut record = [0; HASH_RECORD_WORDS];
        for bit in 0..hamming.min(128) {
            record[(bit / 32) as usize] |= 1 << (bit % 32);
        }
        record[4..10].fill(0);
        record
    }

    // Independent CPU transcription of CascadeHasher's bucket concatenation,
    // duplicate suppression, Hamming buckets, first ten candidates, exact L2
    // top two, and the downstream strict squared-distance ratio.
    fn reference_match(
        query_descriptor: &[u8; 128],
        query_hash: &[u32; HASH_RECORD_WORDS],
        database_descriptors: &[[u8; 128]],
        database_hashes: &[[u32; HASH_RECORD_WORDS]],
        ratio: f32,
    ) -> Option<u32> {
        let mut candidate_ids = Vec::new();
        let mut seen = vec![false; database_descriptors.len()];
        let mut raw_membership_count = 0usize;
        for group in 0..BUCKET_GROUPS {
            for (index, record) in database_hashes.iter().enumerate() {
                if record[4 + group] == query_hash[4 + group] {
                    raw_membership_count += 1;
                    if !seen[index] {
                        seen[index] = true;
                        candidate_ids.push((index as u32, group as u32));
                    }
                }
            }
        }
        if raw_membership_count <= 2 {
            return None;
        }
        let mut candidates = candidate_ids
            .into_iter()
            .map(|(index, first_group)| {
                let hamming = (0..4)
                    .map(|word| {
                        (query_hash[word] ^ database_hashes[index as usize][word]).count_ones()
                    })
                    .sum::<u32>();
                (hamming, first_group, index)
            })
            .collect::<Vec<_>>();
        candidates.sort_by_key(|candidate| *candidate);
        candidates.truncate(TOP_CANDIDATES as usize);
        let mut distances = candidates
            .into_iter()
            .map(|(_, _, index)| {
                let distance = query_descriptor
                    .iter()
                    .zip(&database_descriptors[index as usize])
                    .map(|(a, b)| {
                        let difference = i32::from(*a) - i32::from(*b);
                        (difference * difference) as u64
                    })
                    .sum::<u64>();
                (distance, index)
            })
            .collect::<Vec<_>>();
        distances.sort_unstable();
        let [(best_distance, best_index), (second_distance, _), ..] = distances.as_slice() else {
            return None;
        };
        ((*best_distance as f32) < ratio * ratio * (*second_distance as f32)).then_some(*best_index)
    }

    type PinnedCascadeFixture = (
        Vec<[u8; 128]>,
        Vec<[u32; HASH_RECORD_WORDS]>,
        Vec<[u8; 128]>,
        Vec<[u32; HASH_RECORD_WORDS]>,
        Vec<u32>,
    );

    fn pinned_cascade_fixture() -> PinnedCascadeFixture {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let temp =
            std::env::temp_dir().join(format!("aetherflow-openmvg-cascade-{}", std::process::id()));
        fs::create_dir_all(&temp).unwrap();
        let executable = temp.join("cascade-oracle");
        let output = temp.join("cascade-fixture.bin");
        let source = root.join("tools/camera/openmvg_cascade_match_v21.cpp");
        let compile = Command::new("clang++")
            .arg("-std=c++17")
            .arg("-O3")
            .arg("-DNDEBUG")
            .arg(format!(
                "-I{}",
                root.join(".tooling/openMVG-v2.1/src").display()
            ))
            .arg(format!(
                "-I{}",
                root.join(".tooling/openMVG-v2.1/src/third_party/eigen")
                    .display()
            ))
            .arg(source)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("clang++ must compile the pinned CascadeHasher oracle");
        assert!(
            compile.status.success(),
            "pinned CascadeHasher oracle compilation failed: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = Command::new(&executable)
            .arg(&output)
            .output()
            .expect("run the pinned CascadeHasher oracle");
        assert!(
            run.status.success(),
            "pinned CascadeHasher oracle failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let bytes = fs::read(&output).unwrap();
        assert_eq!(&bytes[..8], b"OMVCM21\0");
        let query_count = read_u32(&bytes, 8) as usize;
        let database_count = read_u32(&bytes, 12) as usize;
        let mut cursor = 16;
        let read_descriptors = |bytes: &[u8], cursor: &mut usize, count: usize| {
            (0..count)
                .map(|_| {
                    let end = *cursor + 128;
                    let descriptor = bytes[*cursor..end].try_into().unwrap();
                    *cursor = end;
                    descriptor
                })
                .collect::<Vec<[u8; 128]>>()
        };
        let query_descriptors = read_descriptors(&bytes, &mut cursor, query_count);
        let database_descriptors = read_descriptors(&bytes, &mut cursor, database_count);
        let read_hashes = |bytes: &[u8], cursor: &mut usize, count: usize| {
            (0..count)
                .map(|_| {
                    let end = *cursor + HASH_RECORD_WORDS * 4;
                    let record = bytes[*cursor..end]
                        .chunks_exact(4)
                        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
                        .collect::<Vec<_>>()
                        .try_into()
                        .unwrap();
                    *cursor = end;
                    record
                })
                .collect::<Vec<[u32; HASH_RECORD_WORDS]>>()
        };
        let query_hashes = read_hashes(&bytes, &mut cursor, query_count);
        let database_hashes = read_hashes(&bytes, &mut cursor, database_count);
        let expected = (0..query_count)
            .map(|_| {
                let value = read_u32(&bytes, cursor);
                cursor += 4;
                value
            })
            .collect::<Vec<_>>();
        assert_eq!(cursor, bytes.len(), "unexpected pinned CascadeHasher bytes");
        assert_eq!(expected, [17, 258, 700, 31, 514, 99, 768, 420]);
        let _ = fs::remove_dir_all(temp);
        (
            query_descriptors,
            query_hashes,
            database_descriptors,
            database_hashes,
            expected,
        )
    }

    #[test]
    fn projection_fixture_header_rejects_wrong_version_and_nonfinite_data() {
        let mut bytes = Vec::with_capacity(20 + (PRIMARY_VALUES + SECONDARY_VALUES) * 4);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&(HASH_BITS as u32).to_le_bytes());
        bytes.extend_from_slice(&(BUCKET_GROUPS as u32).to_le_bytes());
        bytes.extend_from_slice(&(BUCKET_BITS as u32).to_le_bytes());
        bytes.resize(20 + (PRIMARY_VALUES + SECONDARY_VALUES) * 4, 0);
        assert_eq!(
            CascadeProjectionSet::from_bytes(&bytes)
                .unwrap()
                .primary
                .len(),
            PRIMARY_VALUES
        );
        bytes[8..12].copy_from_slice(&127u32.to_le_bytes());
        assert!(CascadeProjectionSet::from_bytes(&bytes).is_err());
        bytes[8..12].copy_from_slice(&(HASH_BITS as u32).to_le_bytes());
        bytes[20..24].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(CascadeProjectionSet::from_bytes(&bytes).is_err());
    }

    #[test]
    fn bundled_projection_asset_matches_pinned_openmvg_dimensions() {
        let projections = CascadeProjectionSet::from_bundled_asset().unwrap();
        assert_eq!(projections.primary.len(), PRIMARY_VALUES);
        assert_eq!(projections.secondary.len(), SECONDARY_VALUES);
        assert!(projections
            .primary
            .iter()
            .chain(&projections.secondary)
            .all(|value| value.is_finite()));
        assert_eq!(
            include_bytes!("../assets/openmvg-v21-cascade-projections.bin").len(),
            96_276
        );
    }

    #[test]
    fn cascade_mean_shaders_are_valid_wgsl() {
        for source in [MEAN_WGSL, HASH_WGSL, CANDIDATES_WGSL, FINAL_MATCH_WGSL] {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("OpenMVG cascade shader must validate");
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks chunked AUTO cascade candidates and strict ratio against CPU reference"]
    fn native_gpu_cascade_chunk_top10_and_ratio_match_cpu_reference() {
        let context = gpu_context::shared().expect("native GPU context");
        let mut query_descriptors = vec![[0u8; 128], [1u8; 128]];
        let mut query_hashes = vec![synthetic_hash(0), synthetic_hash(0)];
        query_hashes[0][4..10].fill(0);
        query_hashes[1][4..10].fill(0);

        let mut database_descriptors = vec![[100u8; 128]; 769];
        let mut database_hashes = (0..database_descriptors.len())
            .map(|index| synthetic_hash(1 + (index as u32 % 16)))
            .collect::<Vec<_>>();
        for record in &mut database_hashes {
            record[4..10].fill(0);
        }
        database_descriptors[700] = [0; 128];
        database_descriptors[701] = [1; 128];
        database_hashes[700] = synthetic_hash(0);
        database_hashes[701] = synthetic_hash(0);
        let expected = query_descriptors
            .iter()
            .zip(&query_hashes)
            .map(|(descriptor, hash)| {
                reference_match(
                    descriptor,
                    hash,
                    &database_descriptors,
                    &database_hashes,
                    0.8,
                )
            })
            .enumerate()
            .filter_map(|(query, database)| database.map(|database| (query as u32, database)))
            .collect::<Vec<_>>();
        assert_eq!(expected, [(0, 700), (1, 701)]);
        let query = synthetic_view(&context, &query_descriptors, &query_hashes, "queries");
        let database = synthetic_view(
            &context,
            &database_descriptors,
            &database_hashes,
            "database across three chunks",
        );
        assert_eq!(
            match_cascade(&query, &database, 0.8, &|| false).unwrap(),
            expected
        );

        // At the nominal 0.8 boundary, the pinned f32 computation of
        // `ratio * ratio * 100` rounds to 64.0000076, so the strict comparison
        // accepts distance 64. Preserve that target behavior explicitly.
        let ratio_query = [[0u8; 128]];
        let ratio_query_hash = [synthetic_hash(0)];
        let mut ratio_database = vec![[0u8; 128]; 3];
        ratio_database[0][..16].fill(2); // squared L2 distance 64
        ratio_database[1][..25].fill(2); // squared L2 distance 100
        ratio_database[2][0] = 20;
        let ratio_hashes = vec![synthetic_hash(0); 3];
        assert_eq!(
            reference_match(
                &ratio_query[0],
                &ratio_query_hash[0],
                &ratio_database,
                &ratio_hashes,
                0.8,
            ),
            Some(0),
            "pinned f32 0.8 ratio arithmetic accepts this rounded boundary"
        );
        let ratio_query_gpu =
            synthetic_view(&context, &ratio_query, &ratio_query_hash, "0.8 ratio query");
        let ratio_database_gpu = synthetic_view(
            &context,
            &ratio_database,
            &ratio_hashes,
            "0.8 ratio database",
        );
        assert_eq!(
            match_cascade(&ratio_query_gpu, &ratio_database_gpu, 0.8, &|| false).unwrap(),
            [(0, 0)]
        );

        query_descriptors.truncate(1);
        query_descriptors[0] = [0; 128];
        query_hashes.truncate(1);
        let mut boundary_descriptors = vec![[0u8; 128]; 3];
        for value in &mut boundary_descriptors[0][..9] {
            *value = 1;
        }
        for value in &mut boundary_descriptors[1][..16] {
            *value = 1;
        }
        boundary_descriptors[2][0] = 20;
        let boundary_hashes = vec![synthetic_hash(0); 3];
        assert_eq!(
            reference_match(
                &query_descriptors[0],
                &query_hashes[0],
                &boundary_descriptors,
                &boundary_hashes,
                0.75,
            ),
            None,
            "strict 0.75 squared-distance boundary must reject exact equality"
        );
        let query = synthetic_view(
            &context,
            &query_descriptors,
            &query_hashes,
            "ratio boundary query",
        );
        let database = synthetic_view(
            &context,
            &boundary_descriptors,
            &boundary_hashes,
            "ratio boundary database",
        );
        assert!(match_cascade(&query, &database, 0.75, &|| false)
            .unwrap()
            .is_empty());
    }

    #[test]
    #[ignore = "requires native GPU; compares GPU AUTO cascade with pinned OpenMVG 2.1 fixture"]
    fn native_gpu_cascade_matches_pinned_openmvg_auto_fixture() {
        let context = gpu_context::shared().expect("native GPU context");
        let (query_descriptors, query_hashes, database_descriptors, database_hashes, expected) =
            pinned_cascade_fixture();
        let query = synthetic_view(
            &context,
            &query_descriptors,
            &query_hashes,
            "pinned OpenMVG AUTO queries",
        );
        let database = synthetic_view(
            &context,
            &database_descriptors,
            &database_hashes,
            "pinned OpenMVG AUTO database",
        );
        let actual = match_cascade(&query, &database, 0.8, &|| false).unwrap();
        let expected = expected
            .into_iter()
            .enumerate()
            .filter_map(|(query, database)| {
                (database != NO_MATCH).then_some((query as u32, database))
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }
}
