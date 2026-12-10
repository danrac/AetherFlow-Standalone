//! Experimental OpenMVG SIFT-Anatomy keypoint/orientation/descriptor stages.
//!
//! This module is intentionally unlinked. Camera's pinned OpenMVG `-m SIFT`
//! selects the separate VLFeat `SIFT_Image_describer`; these Anatomy-derived
//! kernels are not a substitute for that production algorithm. They consume a
//! resident scale space and read back only compact feature records.

use crate::{
    error,
    gpu_context::{self, GpuContext, TransientReservation},
    gpu_sift::GpuSiftScaleSpace,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const DEFAULT_MAX_KEYPOINTS: u32 = 262_144;
const KEYPOINT_BYTES: u64 = 32;
const ORIENTED_BYTES: u64 = 40;
const MAX_ORIENTED_KEYPOINTS: u32 = 1_048_576;
const LOCALIZE_WGSL: &str = r#"
struct Params {
    dimensions: vec4<u32>, // octave width, height, source width, source height
    factors: vec4<f32>,    // octave delta, sigma ratio, reserved, reserved
    thresholds: vec4<f32>, // discrete candidate, refined peak, edge limit, reserved
    indices: vec4<u32>,    // octave, dog scale, candidate cap, reserved
}
struct Counter { count: atomic<u32>, overflow: atomic<u32>, cap: u32, reserved: u32 }
struct Keypoint { x: f32, y: f32, sigma: f32, response: f32, octave: u32, scale: u32, col: u32, row: u32 }

@group(0) @binding(0) var dog_before: texture_2d<f32>;
@group(0) @binding(1) var dog_center: texture_2d<f32>;
@group(0) @binding(2) var dog_after: texture_2d<f32>;
@group(0) @binding(3) var<uniform> params: Params;
@group(0) @binding(4) var<storage, read_write> counter: Counter;
@group(0) @binding(5) var<storage, read_write> keypoints: array<Keypoint>;

fn dog_at(image: texture_2d<f32>, x: i32, y: i32) -> f32 {
    return textureLoad(image, vec2<i32>(x, y), 0).r;
}

fn det3(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32, g: f32, h: f32, i: f32) -> f32 {
    return a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
}

fn finite(value: f32) -> bool {
    return (bitcast<u32>(value) & 0x7f800000u) != 0x7f800000u;
}

fn solve_offset(x: i32, y: i32, center: f32) -> vec4<f32> {
    let dxx = dog_at(dog_center, x - 1, y) + dog_at(dog_center, x + 1, y) - 2.0 * center;
    let dyy = dog_at(dog_center, x, y + 1) + dog_at(dog_center, x, y - 1) - 2.0 * center;
    let dss = dog_at(dog_after, x, y) + dog_at(dog_before, x, y) - 2.0 * center;
    let dxy = ((dog_at(dog_center, x + 1, y + 1) - dog_at(dog_center, x - 1, y + 1))
        - (dog_at(dog_center, x + 1, y - 1) - dog_at(dog_center, x - 1, y - 1))) / 4.0;
    let dxs = ((dog_at(dog_after, x + 1, y) - dog_at(dog_after, x - 1, y))
        - (dog_at(dog_before, x + 1, y) - dog_at(dog_before, x - 1, y))) / 4.0;
    let dys = ((dog_at(dog_after, x, y + 1) - dog_at(dog_after, x, y - 1))
        - (dog_at(dog_before, x, y + 1) - dog_at(dog_before, x, y - 1))) / 4.0;
    let gx = (dog_at(dog_center, x + 1, y) - dog_at(dog_center, x - 1, y)) / 2.0;
    let gy = (dog_at(dog_center, x, y + 1) - dog_at(dog_center, x, y - 1)) / 2.0;
    let gs = (dog_at(dog_after, x, y) - dog_at(dog_before, x, y)) / 2.0;
    let determinant = det3(dxx, dxy, dxs, dxy, dyy, dys, dxs, dys, dss);
    let matrix_scale = max(max(max(abs(dxx), abs(dyy)), abs(dss)), max(max(abs(dxy), abs(dxs)), abs(dys)));
    if !finite(determinant) || matrix_scale == 0.0
        || abs(determinant) <= matrix_scale * matrix_scale * matrix_scale * 3.57627869e-7 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    let ox = det3(-gx, dxy, dxs, -gy, dyy, dys, -gs, dys, dss) / determinant;
    let oy = det3(dxx, -gx, dxs, dxy, -gy, dys, dxs, -gs, dss) / determinant;
    let os = det3(dxx, dxy, -gx, dxy, dyy, -gy, dxs, dys, -gs) / determinant;
    let value = center + (gx * ox + gy * oy + gs * os) / 2.0;
    return vec4<f32>(ox, oy, os, value);
}

fn is_extremum(x: i32, y: i32, center: f32) -> bool {
    let magnitude = abs(center);
    for (var ds = -1; ds <= 1; ds += 1) {
        for (var dy = -1; dy <= 1; dy += 1) {
            for (var dx = -1; dx <= 1; dx += 1) {
                if ds == 0 && dy == 0 && dx == 0 { continue; }
                var sample = 0.0;
                if ds < 0 { sample = abs(dog_at(dog_before, x + dx, y + dy)); }
                else if ds > 0 { sample = abs(dog_at(dog_after, x + dx, y + dy)); }
                else { sample = abs(dog_at(dog_center, x + dx, y + dy)); }
                if magnitude <= sample { return false; }
            }
        }
    }
    return true;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.dimensions.x;
    let height = params.dimensions.y;
    if gid.x == 0u || gid.y == 0u || gid.x + 1u >= width || gid.y + 1u >= height { return; }
    var x = i32(gid.x);
    var y = i32(gid.y);
    var scale = i32(params.indices.y);
    var center = dog_at(dog_center, x, y);
    if abs(center) <= params.thresholds.x || !is_extremum(x, y, center) { return; }

    var offset = vec4<f32>(0.0);
    var converged = false;
    for (var iteration = 0u; iteration < 5u; iteration += 1u) {
        if x <= 0 || y <= 0 || x >= i32(width) - 1 || y >= i32(height) - 1 { break; }
        offset = solve_offset(x, y, center);
        if !finite(offset.w) || (offset.x == 0.0 && offset.y == 0.0 && offset.z == 0.0 && offset.w == 0.0) { break; }
        if abs(offset.x) < 0.6 && abs(offset.y) < 0.6 && abs(offset.z) < 0.6 {
            converged = true;
            break;
        }
        if offset.x > 0.6 && x + 1 < i32(width) - 1 { x += 1; }
        if offset.x < -0.6 && x - 1 > 0 { x -= 1; }
        if offset.y > 0.6 && y + 1 < i32(height) - 1 { y += 1; }
        if offset.y < -0.6 && y - 1 > 0 { y -= 1; }
        center = dog_at(dog_center, x, y);
    }
    if !converged || abs(offset.w) <= params.thresholds.y { return; }

    let hxx = dog_at(dog_center, x - 1, y) + dog_at(dog_center, x + 1, y) - 2.0 * center;
    let hyy = dog_at(dog_center, x, y + 1) + dog_at(dog_center, x, y - 1) - 2.0 * center;
    let hxy = ((dog_at(dog_center, x + 1, y + 1) - dog_at(dog_center, x - 1, y + 1))
        - (dog_at(dog_center, x + 1, y - 1) - dog_at(dog_center, x - 1, y - 1))) / 4.0;
    let edge_det = hxx * hyy - hxy * hxy;
    if edge_det == 0.0 { return; }
    let edge_response = (hxx + hyy) * (hxx + hyy) / edge_det;
    if !finite(edge_response) || edge_response < 0.0 || abs(edge_response) > params.thresholds.z { return; }

    let delta = params.factors.x;
    let refined_x = (f32(x) + offset.x) * delta;
    let refined_y = (f32(y) + offset.y) * delta;
    let sigma_base = 1.6 * delta * pow(2.0, f32(scale) / 3.0);
    let sigma = sigma_base * pow(params.factors.y, offset.z);
    let source_right = f32(params.dimensions.z) * delta;
    let source_bottom = f32(params.dimensions.w) * delta;
    if !(refined_x - sigma > 0.0 && refined_x + sigma < source_right
        && refined_y - sigma > 0.0 && refined_y + sigma < source_bottom) { return; }

    let index = atomicAdd(&counter.count, 1u);
    if index >= counter.cap {
        atomicStore(&counter.overflow, 1u);
        return;
    }
    keypoints[index] = Keypoint(refined_x, refined_y, sigma, offset.w,
        params.indices.x, params.indices.y, u32(x), u32(y));
}
"#;

const ORIENTATION_WGSL: &str = r#"
struct Params { dimensions: vec4<u32>, factors: vec4<f32>, indices: vec4<u32> }
struct Counter { count: atomic<u32>, overflow: atomic<u32>, cap: u32, reserved: u32 }
struct Keypoint { x: f32, y: f32, sigma: f32, response: f32, octave: u32, scale: u32, col: u32, row: u32 }
struct Oriented { x: f32, y: f32, sigma: f32, theta: f32, octave: u32, scale: u32, col: u32, row: u32, source_index: u32, orientation_index: u32 }
@group(0) @binding(0) var gaussian: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> input_keypoints: array<Keypoint>;
@group(0) @binding(2) var<storage, read_write> counter: Counter;
@group(0) @binding(3) var<storage, read_write> output_keypoints: array<Oriented>;
@group(0) @binding(4) var<uniform> params: Params;

fn angle_bin(ori: f32) -> u32 {
    var angle = ori;
    if angle < 0.0 { angle += 6.283185307179586; }
    return u32(floor(angle / 6.283185307179586 * 36.0 + 0.5)) % 36u;
}
fn gradient_x(x: i32, y: i32) -> f32 {
    let left = textureLoad(gaussian, vec2<i32>(max(x - 1, 0), y), 0).r;
    let right = textureLoad(gaussian, vec2<i32>(min(x + 1, i32(params.dimensions.x) - 1), y), 0).r;
    return (right - left) * 0.5;
}
fn gradient_y(x: i32, y: i32) -> f32 {
    let top = textureLoad(gaussian, vec2<i32>(x, max(y - 1, 0)), 0).r;
    let bottom = textureLoad(gaussian, vec2<i32>(x, min(y + 1, i32(params.dimensions.y) - 1)), 0).r;
    return (bottom - top) * 0.5;
}
fn append_orientation(key: Keypoint, source_index: u32, orientation_index: u32, theta: f32) {
    let index = atomicAdd(&counter.count, 1u);
    if index >= counter.cap {
        atomicStore(&counter.overflow, 1u);
        return;
    }
    output_keypoints[index] = Oriented(key.x, key.y, key.sigma, theta,
        key.octave, key.scale, key.col, key.row, source_index, orientation_index);
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let key_index = gid.x;
    if key_index >= params.dimensions.z { return; }
    let key = input_keypoints[key_index];
    let delta = params.factors.x;
    let x = key.x / delta;
    let y = key.y / delta;
    let sigma = key.sigma / delta;
    let radius = 3.0 * params.factors.y * sigma;
    let width = i32(params.dimensions.x);
    let height = i32(params.dimensions.y);
    let min_x = max(i32(x - radius + 0.5), 0);
    let min_y = max(i32(y - radius + 0.5), 0);
    let max_x = min(i32(x + radius + 0.5), width - 1);
    let max_y = min(i32(y + radius + 0.5), height - 1);
    var histogram: array<f32, 36>;
    for (var bin = 0u; bin < 36u; bin += 1u) { histogram[bin] = 0.0; }
    for (var px = min_x; px <= max_x; px += 1) {
        for (var py = min_y; py <= max_y; py += 1) {
            let dx = gradient_x(px, py);
            let dy = gradient_y(px, py);
            let orientation = atan2(dy, dx);
            let sx = (f32(px) - x) / sigma;
            let sy = (f32(py) - y) / sigma;
            let distance2 = sx * sx + sy * sy;
            let magnitude = sqrt(dx * dx + dy * dy)
                * exp(-distance2 / (2.0 * params.factors.y * params.factors.y));
            let bin = angle_bin(orientation);
            histogram[bin] += magnitude;
        }
    }
    for (var iteration = 0u; iteration < 6u; iteration += 1u) {
        var previous: array<f32, 36>;
        for (var bin = 0u; bin < 36u; bin += 1u) { previous[bin] = histogram[bin]; }
        for (var bin = 0u; bin < 36u; bin += 1u) {
            let before = (bin + 35u) % 36u;
            let after = (bin + 1u) % 36u;
            histogram[bin] = previous[before] * 0.25 + previous[bin] * 0.5 + previous[after] * 0.25;
        }
    }
    var maximum = 0.0;
    for (var bin = 0u; bin < 36u; bin += 1u) { maximum = max(maximum, histogram[bin]); }
    var orientation_index = 0u;
    for (var bin = 0u; bin < 36u; bin += 1u) {
        let before = (bin + 35u) % 36u;
        let after = (bin + 1u) % 36u;
        let value = histogram[bin];
        if value > params.factors.z * maximum && value > histogram[before] && value > histogram[after] {
            let offset = (histogram[before] - histogram[after])
                / (2.0 * (histogram[before] + histogram[after] - 2.0 * value));
            var angle = ((f32(bin) + offset + 0.5) * 6.283185307179586) / 36.0;
            if angle > 3.141592653589793 { angle -= 6.283185307179586; }
            append_orientation(key, params.indices.z + key_index, orientation_index, angle);
            orientation_index += 1u;
        }
    }
}
"#;

const DESCRIPTOR_WGSL: &str = r#"
struct Params { dimensions: vec4<u32>, factors: vec4<f32>, indices: vec4<u32> }
struct Oriented { x: f32, y: f32, sigma: f32, theta: f32, octave: u32, scale: u32, col: u32, row: u32, source_index: u32, orientation_index: u32 }
@group(0) @binding(0) var gaussian: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> oriented_keypoints: array<Oriented>;
@group(0) @binding(2) var<storage, read_write> output_words: array<u32>;
@group(0) @binding(3) var<uniform> params: Params;

fn gradient_x(x: i32, y: i32) -> f32 {
    let left = textureLoad(gaussian, vec2<i32>(max(x - 1, 0), y), 0).r;
    let right = textureLoad(gaussian, vec2<i32>(min(x + 1, i32(params.dimensions.x) - 1), y), 0).r;
    return (right - left) * 0.5;
}
fn gradient_y(x: i32, y: i32) -> f32 {
    let top = textureLoad(gaussian, vec2<i32>(x, max(y - 1, 0)), 0).r;
    let bottom = textureLoad(gaussian, vec2<i32>(x, min(y + 1, i32(params.dimensions.y) - 1)), 0).r;
    return (bottom - top) * 0.5;
}
fn atan2_fast(y: f32, x: f32) -> f32 {
    let abs_y = abs(y) + 1.17549435e-38;
    var ratio = 0.0;
    var angle = 0.0;
    if x >= 0.0 {
        ratio = (x - abs_y) / (x + abs_y);
        angle = 0.7853981633974483;
    } else {
        ratio = (x + abs_y) / (abs_y - x);
        angle = 2.356194490192345;
    }
    angle += (0.1821 * ratio * ratio - 0.9675) * ratio;
    if y < 0.0 { return -angle; }
    return angle;
}
fn mod_two_pi(value: f32) -> f32 {
    var angle = value;
    while angle > 6.283185307179586 { angle -= 6.283185307179586; }
    while angle < 0.0 { angle += 6.283185307179586; }
    return angle;
}

@compute @workgroup_size(1, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let key_index = gid.x;
    if key_index >= params.dimensions.z { return; }
    let key = oriented_keypoints[key_index];
    let delta = params.factors.x;
    let x = key.x / delta;
    let y = key.y / delta;
    let sigma = key.sigma / delta;
    let c = cos(-key.theta);
    let s = sin(-key.theta);
    let radius = (1.0 + 1.0 / 4.0) * 6.0 * sigma;
    let patch_radius = 1.4142135623730951 * radius;
    let width = i32(params.dimensions.x);
    let height = i32(params.dimensions.y);
    let min_x = max(i32(x - patch_radius + 0.5), 0);
    let min_y = max(i32(y - patch_radius + 0.5), 0);
    let max_x = min(i32(x + patch_radius + 0.5), width - 1);
    let max_y = min(i32(y + patch_radius + 0.5), height - 1);
    var histogram: array<f32, 128>;
    for (var index = 0u; index < 128u; index += 1u) { histogram[index] = 0.0; }
    for (var px = min_x; px < max_x; px += 1) {
        for (var py = min_y; py < max_y; py += 1) {
            let reference_x = f32(px) - x;
            let reference_y = f32(py) - y;
            let rotated_x = c * reference_x - s * reference_y;
            let rotated_y = s * reference_x + c * reference_y;
            if max(abs(rotated_x), abs(rotated_y)) < radius {
                let dx = gradient_x(px, py);
                let dy = gradient_y(px, py);
                let orientation = mod_two_pi(atan2_fast(dy, dx) - key.theta);
                let scale = 6.0 * sigma;
                let magnitude = sqrt(dx * dx + dy * dy)
                    * exp(-(rotated_x * rotated_x + rotated_y * rotated_y) / (2.0 * scale * scale));
                let alpha = rotated_x / (2.0 * 6.0 * sigma / 4.0) + 1.5;
                let beta = rotated_y / (2.0 * 6.0 * sigma / 4.0) + 1.5;
                let gamma = orientation / 6.283185307179586 * 8.0;
                let floor_alpha = i32(floor(alpha));
                let floor_beta = i32(floor(beta));
                let floor_gamma = floor(gamma);
                for (var cell_x = max(0, floor_alpha); cell_x <= min(3, floor_alpha + 1); cell_x += 1) {
                    for (var cell_y = max(0, floor_beta); cell_y <= min(3, floor_beta + 1); cell_y += 1) {
                        let index = u32(cell_x * 32 + cell_y * 8);
                        let left_bin = u32(i32(gamma) + 8) % 8u;
                        let right_bin = u32(i32(gamma) + 1 + 8) % 8u;
                        let spatial = (1.0 - abs(f32(cell_x) - alpha))
                            * (1.0 - abs(f32(cell_y) - beta)) * magnitude;
                        histogram[index + left_bin] += (1.0 - (gamma - floor_gamma)) * spatial;
                        histogram[index + right_bin] += (1.0 - (floor_gamma + 1.0 - gamma)) * spatial;
                    }
                }
            }
        }
    }
    var squared_norm = 0.0;
    for (var index = 0u; index < 128u; index += 1u) { squared_norm += histogram[index] * histogram[index]; }
    let clip_limit = 0.2 * (sqrt(squared_norm) + 1.1920928955078125e-7);
    var l1_norm = 0.0;
    for (var index = 0u; index < 128u; index += 1u) {
        histogram[index] = min(histogram[index], clip_limit);
        l1_norm += histogram[index];
    }
    l1_norm += 1.1920928955078125e-7;
    let base = (params.dimensions.w + key_index) * 32u;
    for (var word = 0u; word < 32u; word += 1u) {
        var packed = 0u;
        for (var lane = 0u; lane < 4u; lane += 1u) {
            let bin = word * 4u + lane;
            let value = 512.0 * sqrt(max(histogram[bin], 0.0) / l1_norm);
            let byte_value = min(u32(value), 255u);
            packed |= byte_value << (lane * 8u);
        }
        output_words[base + word] = packed;
    }
}
"#;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiftParams {
    pub peak_threshold: f32,
    pub edge_threshold: f32,
    pub max_keypoints: u32,
}

fn validate_params(params: SiftParams) -> Result<()> {
    if !params.peak_threshold.is_finite()
        || params.peak_threshold <= 0.0
        || !params.edge_threshold.is_finite()
        || params.edge_threshold <= 0.0
        || params.max_keypoints == 0
        || params.max_keypoints > DEFAULT_MAX_KEYPOINTS
    {
        return Err(fail(
            "INVALID_VALUE",
            "SIFT thresholds or feature cap are invalid",
        ));
    }
    Ok(())
}

impl Default for SiftParams {
    fn default() -> Self {
        Self {
            peak_threshold: 0.04,
            edge_threshold: 10.0,
            max_keypoints: DEFAULT_MAX_KEYPOINTS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalizedKeypoint {
    pub x: f32,
    pub y: f32,
    pub sigma: f32,
    pub response: f32,
    pub octave: u32,
    pub scale: u32,
    pub column: u32,
    pub row: u32,
}

pub struct GpuLocalizedKeypoints {
    context: Arc<GpuContext>,
    pub keypoints: Vec<LocalizedKeypoint>,
    _reservation: Mutex<TransientReservation>,
}

struct Pipeline {
    context: Arc<GpuContext>,
    pipeline: wgpu::ComputePipeline,
}

struct StagePipeline {
    context: Arc<GpuContext>,
    pipeline: wgpu::ComputePipeline,
}

static PIPELINE: OnceLock<Mutex<Option<Arc<Pipeline>>>> = OnceLock::new();
static ORIENTATION_PIPELINE: OnceLock<Mutex<Option<Arc<StagePipeline>>>> = OnceLock::new();
static DESCRIPTOR_PIPELINE: OnceLock<Mutex<Option<Arc<StagePipeline>>>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-openmvg-sift-localize", &message.to_string())
}

fn pipeline(context: Arc<GpuContext>) -> Result<Arc<Pipeline>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "localization pipeline cache poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        if !Arc::ptr_eq(&pipeline.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "SIFT localization pipeline belongs to another GPU context",
            ));
        }
        return Ok(pipeline.clone());
    }
    let _guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "GPU pipeline lock poisoned"))?;
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG SIFT keypoint localization WGSL"),
            source: wgpu::ShaderSource::Wgsl(LOCALIZE_WGSL.into()),
        });
    let compiled = Arc::new(Pipeline {
        context: context.clone(),
        pipeline: context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("OpenMVG SIFT keypoint localization"),
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            }),
    });
    drop(_guard);
    *cache = Some(compiled.clone());
    Ok(compiled)
}

fn stage_pipeline(
    context: Arc<GpuContext>,
    cache: &'static OnceLock<Mutex<Option<Arc<StagePipeline>>>>,
    source: &'static str,
    label: &'static str,
) -> Result<Arc<StagePipeline>> {
    let cache = cache.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "SIFT stage pipeline cache poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        if !Arc::ptr_eq(&pipeline.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "SIFT stage belongs to another GPU context",
            ));
        }
        return Ok(pipeline.clone());
    }
    let _guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "GPU pipeline lock poisoned"))?;
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    let pipeline = Arc::new(StagePipeline {
        context: context.clone(),
        pipeline: context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            }),
    });
    drop(_guard);
    *cache = Some(pipeline.clone());
    Ok(pipeline)
}

/// Find SIFT-Anatomy DoG extrema and refine them with a 3D quadratic model.
/// This experimental helper is not used for Camera's VLFeat SIFT route.
pub fn detect_localize(
    scale_space: &GpuSiftScaleSpace,
    source_width: u32,
    source_height: u32,
    params: SiftParams,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuLocalizedKeypoints> {
    validate_params(params)?;
    let base_octave = scale_space
        .octave(0)
        .ok_or_else(|| fail("GPU_SIFT_ERROR", "SIFT scale space contains no base octave"))?;
    if (base_octave.width, base_octave.height) != (source_width, source_height) {
        return Err(fail(
            "INVALID_VALUE",
            "SIFT source dimensions do not match the scale-space base octave",
        ));
    }
    let context = scale_space.context();
    let pipeline = pipeline(context.clone())?;
    let records_bytes = u64::from(params.max_keypoints)
        .checked_mul(KEYPOINT_BYTES)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "keypoint buffer size overflow"))?;
    let parameter_bytes = (scale_space.octave_count() as u64) * 3 * 64;
    let scratch_bytes = records_bytes
        .checked_mul(2)
        .and_then(|bytes| bytes.checked_add(16 + parameter_bytes))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "keypoint scratch size overflow"))?;
    let limits = context.device.limits();
    if records_bytes > u64::from(limits.max_storage_buffer_binding_size)
        || records_bytes > limits.max_buffer_size
        || scratch_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "keypoint records exceed the GPU resource cap",
        ));
    }
    let reservation = context.reserve_transient(scratch_bytes, "OpenMVG SIFT keypoint records")?;
    let count = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG SIFT keypoint count and overflow"),
            contents: &[0u8; 16],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let mut counter = [0u32; 4];
    counter[2] = params.max_keypoints;
    context
        .queue
        .write_buffer(&count, 0, bytemuck::cast_slice(&counter));
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG SIFT localized keypoints"),
        size: records_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut encoder = context.device.create_command_encoder(&Default::default());
    let bg_layout = pipeline.pipeline.get_bind_group_layout(0);
    for octave_index in 0..scale_space.octave_count() {
        if cancelled() {
            return Err(fail("CANCELLED", "SIFT keypoint localization cancelled"));
        }
        let octave = scale_space
            .octave(octave_index)
            .expect("octave index is valid");
        if octave.dog_scale_count() < 5 {
            return Err(fail(
                "GPU_SIFT_ERROR",
                "scale-space octave has fewer than five DoGs",
            ));
        }
        let delta = (1u32 << octave_index) as f32;
        for scale in 1..4usize {
            let before = scale_space.dog_view(octave_index, scale - 1)?;
            let center = scale_space.dog_view(octave_index, scale)?;
            let after = scale_space.dog_view(octave_index, scale + 1)?;
            let mut words = Vec::with_capacity(16);
            // OpenMVG Border_Check uses each octave's own dimensions times its
            // delta, rather than source dimensions rounded up to the base.
            words.extend([octave.width, octave.height, octave.width, octave.height]);
            words.extend([delta.to_bits(), 2.0f32.powf(1.0 / 3.0).to_bits(), 0, 0]);
            words.extend([
                // Discrete search uses 0.8 * peak threshold; interpolation
                // applies the full threshold. NbSlice() is 3, excluding the
                // supplementary images.
                (0.8 * params.peak_threshold / 3.0).to_bits(),
                (params.peak_threshold / 3.0).to_bits(),
                ((params.edge_threshold + 1.0).powi(2) / params.edge_threshold).to_bits(),
                0,
            ]);
            words.extend([octave_index as u32, scale as u32, params.max_keypoints, 0]);
            let parameter = context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("OpenMVG SIFT localization parameters"),
                    contents: bytemuck::cast_slice(&words),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let bind_group = context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("OpenMVG SIFT localized extrema bindings"),
                    layout: &bg_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&before),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&center),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&after),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: parameter.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: count.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: output.as_entire_binding(),
                        },
                    ],
                });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("OpenMVG SIFT DoG extrema and localization"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(octave.width.div_ceil(8), octave.height.div_ceil(8), 1);
        }
    }
    let submission = context.queue.submit([encoder.finish()]);
    scale_space.track_transient_submission(&submission);
    let mut reservation = reservation;
    reservation.track_submission(&submission);
    let count_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG SIFT keypoint count readback"),
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut count_encoder = context.device.create_command_encoder(&Default::default());
    count_encoder.copy_buffer_to_buffer(&count, 0, &count_staging, 0, 16);
    let count_submission = context.queue.submit([count_encoder.finish()]);
    reservation.track_submission(&count_submission);
    map_wait(&context, &count_staging, count_submission.clone())?;
    let count_view = count_staging
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let count_words = count_view
        .chunks_exact(4)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().expect("four-byte word")))
        .collect::<Vec<_>>();
    drop(count_view);
    count_staging.unmap();
    let keypoint_count = count_words[0];
    if count_words[1] != 0 || keypoint_count > params.max_keypoints {
        return Err(fail(
            "LIMIT_EXCEEDED",
            format!(
                "SIFT keypoint cap {} exceeded; refusing to truncate",
                params.max_keypoints
            ),
        ));
    }
    if keypoint_count == 0 {
        return Ok(GpuLocalizedKeypoints {
            context,
            keypoints: Vec::new(),
            _reservation: Mutex::new(reservation),
        });
    }
    let bytes = u64::from(keypoint_count) * KEYPOINT_BYTES;
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG compact SIFT keypoint readback"),
        size: bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = context.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, bytes);
    let copy_submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&copy_submission);
    map_wait(&context, &staging, copy_submission)?;
    let mapped = staging
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let mut keypoints = mapped
        .chunks_exact(32)
        .map(|record| {
            let f32_at =
                |offset| f32::from_le_bytes(record[offset..offset + 4].try_into().unwrap());
            let u32_at =
                |offset| u32::from_le_bytes(record[offset..offset + 4].try_into().unwrap());
            LocalizedKeypoint {
                x: f32_at(0),
                y: f32_at(4),
                sigma: f32_at(8),
                response: f32_at(12),
                octave: u32_at(16),
                scale: u32_at(20),
                column: u32_at(24),
                row: u32_at(28),
            }
        })
        .collect::<Vec<_>>();
    drop(mapped);
    staging.unmap();
    keypoints.sort_by_key(|key| (key.octave, key.scale, key.row, key.column));
    Ok(GpuLocalizedKeypoints {
        context,
        keypoints,
        _reservation: Mutex::new(reservation),
    })
}

fn map_wait(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
) -> Result<()> {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?
        .map_err(|e| fail("GPU_READBACK_ERROR", e))
}

impl GpuLocalizedKeypoints {
    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }

    pub fn track_transient_submission(&self, submission: &wgpu::SubmissionIndex) {
        if let Ok(mut reservation) = self._reservation.lock() {
            reservation.track_submission(submission);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrientedKeypoint {
    pub x: f32,
    pub y: f32,
    pub sigma: f32,
    pub theta: f32,
    pub octave: u32,
    pub scale: u32,
    pub column: u32,
    pub row: u32,
    pub source_index: u32,
    pub orientation_index: u32,
}

pub struct GpuOrientedKeypoints {
    context: Arc<GpuContext>,
    pub keypoints: Vec<OrientedKeypoint>,
    _reservation: Mutex<TransientReservation>,
}

impl GpuOrientedKeypoints {
    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }

    pub fn track_transient_submission(&self, submission: &wgpu::SubmissionIndex) {
        if let Ok(mut reservation) = self._reservation.lock() {
            reservation.track_submission(submission);
        }
    }
}

fn encode_localized_keypoint(key: LocalizedKeypoint, output: &mut Vec<u8>) {
    for value in [key.x, key.y, key.sigma, key.response] {
        output.extend_from_slice(&value.to_le_bytes());
    }
    for value in [key.octave, key.scale, key.column, key.row] {
        output.extend_from_slice(&value.to_le_bytes());
    }
}

/// Assign all principal SIFT orientations using the pinned 36-bin, six-pass
/// circular histogram. Each keypoint's bounded histogram is accumulated in a
/// GPU invocation. The compact oriented feature records are the only readback.
pub fn assign_orientations(
    scale_space: &GpuSiftScaleSpace,
    localized: &GpuLocalizedKeypoints,
    max_orientations: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuOrientedKeypoints> {
    if !Arc::ptr_eq(&scale_space.context(), &localized.context()) {
        return Err(fail(
            "GPU_CONTEXT_MISMATCH",
            "SIFT keypoints and pyramid use different GPU devices",
        ));
    }
    if max_orientations == 0 || max_orientations > MAX_ORIENTED_KEYPOINTS {
        return Err(fail(
            "INVALID_VALUE",
            "SIFT orientation feature cap is invalid",
        ));
    }
    let context = localized.context();
    let pipeline = stage_pipeline(
        context.clone(),
        &ORIENTATION_PIPELINE,
        ORIENTATION_WGSL,
        "OpenMVG SIFT orientation WGSL",
    )?;
    if localized.keypoints.is_empty() {
        let reservation = context.reserve_transient(16, "empty SIFT orientation result")?;
        return Ok(GpuOrientedKeypoints {
            context,
            keypoints: Vec::new(),
            _reservation: Mutex::new(reservation),
        });
    }
    let mut ranges = Vec::<(usize, usize)>::new();
    let mut start = 0usize;
    while start < localized.keypoints.len() {
        let key = localized.keypoints[start];
        let mut end = start + 1;
        while end < localized.keypoints.len()
            && localized.keypoints[end].octave == key.octave
            && localized.keypoints[end].scale == key.scale
        {
            end += 1;
        }
        ranges.push((start, end));
        start = end;
    }
    let input_bytes = (localized.keypoints.len() as u64) * KEYPOINT_BYTES;
    let output_bytes = u64::from(max_orientations) * ORIENTED_BYTES;
    let staging_bytes = output_bytes;
    let uniform_bytes = (ranges.len() as u64) * 48;
    let reserved_bytes = input_bytes
        .checked_add(output_bytes)
        .and_then(|bytes| bytes.checked_add(staging_bytes + uniform_bytes + 32))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "orientation scratch size overflow"))?;
    let limits = context.device.limits();
    if output_bytes > u64::from(limits.max_storage_buffer_binding_size)
        || output_bytes > limits.max_buffer_size
        || reserved_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "SIFT orientation output exceeds GPU limits",
        ));
    }
    let reservation = context.reserve_transient(reserved_bytes, "OpenMVG SIFT orientations")?;
    let counter_bytes = [0u32, 0, max_orientations, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let counter = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG SIFT orientation count"),
            contents: &counter_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG oriented keypoint records"),
        size: output_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut encoder = context.device.create_command_encoder(&Default::default());
    let layout = pipeline.pipeline.get_bind_group_layout(0);
    for (group_index, (begin, end)) in ranges.iter().copied().enumerate() {
        if cancelled() {
            return Err(fail("CANCELLED", "SIFT orientation assignment cancelled"));
        }
        let first = localized.keypoints[begin];
        let octave = scale_space
            .octave(first.octave as usize)
            .ok_or_else(|| fail("GPU_SIFT_ERROR", "keypoint octave is outside the pyramid"))?;
        let gaussian = scale_space.gaussian_view(first.octave as usize, first.scale as usize)?;
        let mut input_bytes = Vec::with_capacity((end - begin) * KEYPOINT_BYTES as usize);
        for keypoint in &localized.keypoints[begin..end] {
            encode_localized_keypoint(*keypoint, &mut input_bytes);
        }
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("OpenMVG localized SIFT input records"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let delta = (1u32 << first.octave) as f32;
        let mut words = Vec::with_capacity(12);
        words.extend([
            octave.width,
            octave.height,
            (end - begin) as u32,
            max_orientations,
        ]);
        words.extend([delta.to_bits(), 1.5f32.to_bits(), 0.8f32.to_bits(), 0]);
        words.extend([first.octave, first.scale, begin as u32, group_index as u32]);
        let parameters = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("OpenMVG SIFT orientation parameters"),
                contents: bytemuck::cast_slice(&words),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("OpenMVG SIFT orientation bindings"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&gaussian),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: counter.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: output.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: parameters.as_entire_binding(),
                    },
                ],
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("OpenMVG principal SIFT orientation histogram"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(((end - begin) as u32).div_ceil(64), 1, 1);
    }
    let submission = context.queue.submit([encoder.finish()]);
    scale_space.track_transient_submission(&submission);
    localized.track_transient_submission(&submission);
    let mut reservation = reservation;
    reservation.track_submission(&submission);
    let count_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG orientation count readback"),
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut copy = context.device.create_command_encoder(&Default::default());
    copy.copy_buffer_to_buffer(&counter, 0, &count_staging, 0, 16);
    let count_submission = context.queue.submit([copy.finish()]);
    reservation.track_submission(&count_submission);
    map_wait(&context, &count_staging, count_submission)?;
    let count_view = count_staging
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let count = u32::from_le_bytes(count_view[0..4].try_into().unwrap());
    let overflow = u32::from_le_bytes(count_view[4..8].try_into().unwrap());
    drop(count_view);
    count_staging.unmap();
    if overflow != 0 || count > max_orientations {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "SIFT orientation cap exceeded; refusing to truncate",
        ));
    }
    if count == 0 {
        return Ok(GpuOrientedKeypoints {
            context,
            keypoints: Vec::new(),
            _reservation: Mutex::new(reservation),
        });
    }
    let bytes = u64::from(count) * ORIENTED_BYTES;
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG compact oriented SIFT records"),
        size: bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut copy = context.device.create_command_encoder(&Default::default());
    copy.copy_buffer_to_buffer(&output, 0, &staging, 0, bytes);
    let copy_submission = context.queue.submit([copy.finish()]);
    reservation.track_submission(&copy_submission);
    map_wait(&context, &staging, copy_submission)?;
    let mapped = staging
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let mut keypoints = mapped
        .chunks_exact(40)
        .map(|record| {
            let f = |offset| f32::from_le_bytes(record[offset..offset + 4].try_into().unwrap());
            let u = |offset| u32::from_le_bytes(record[offset..offset + 4].try_into().unwrap());
            OrientedKeypoint {
                x: f(0),
                y: f(4),
                sigma: f(8),
                theta: f(12),
                octave: u(16),
                scale: u(20),
                column: u(24),
                row: u(28),
                source_index: u(32),
                orientation_index: u(36),
            }
        })
        .collect::<Vec<_>>();
    drop(mapped);
    staging.unmap();
    keypoints.sort_by_key(|key| (key.source_index, key.orientation_index));
    Ok(GpuOrientedKeypoints {
        context,
        keypoints,
        _reservation: Mutex::new(reservation),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct GpuSiftFeature {
    pub x: f32,
    pub y: f32,
    pub sigma: f32,
    pub theta: f32,
    pub descriptor: [u8; 128],
}

pub struct GpuSiftRegions {
    context: Arc<GpuContext>,
    pub features: Vec<GpuSiftFeature>,
    _reservation: Mutex<TransientReservation>,
}

impl GpuSiftRegions {
    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }

    pub fn track_transient_submission(&self, submission: &wgpu::SubmissionIndex) {
        if let Ok(mut reservation) = self._reservation.lock() {
            reservation.track_submission(submission);
        }
    }
}

fn encode_oriented_keypoint(key: OrientedKeypoint, output: &mut Vec<u8>) {
    for value in [key.x, key.y, key.sigma, key.theta] {
        output.extend_from_slice(&value.to_le_bytes());
    }
    for value in [
        key.octave,
        key.scale,
        key.column,
        key.row,
        key.source_index,
        key.orientation_index,
    ] {
        output.extend_from_slice(&value.to_le_bytes());
    }
}

/// Compute pinned OpenMVG's rotated 4×4×8 SIFT histogram and RootSIFT byte
/// quantization on GPU. The host reads only final descriptor bytes; Gaussian
/// pyramid pixels remain device-resident.
pub fn describe_rootsift(
    scale_space: &GpuSiftScaleSpace,
    oriented: &GpuOrientedKeypoints,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuSiftRegions> {
    if !Arc::ptr_eq(&scale_space.context(), &oriented.context()) {
        return Err(fail(
            "GPU_CONTEXT_MISMATCH",
            "SIFT orientations and pyramid use different GPU devices",
        ));
    }
    let context = oriented.context();
    let pipeline = stage_pipeline(
        context.clone(),
        &DESCRIPTOR_PIPELINE,
        DESCRIPTOR_WGSL,
        "OpenMVG RootSIFT descriptor WGSL",
    )?;
    if oriented.keypoints.is_empty() {
        let reservation = context.reserve_transient(16, "empty SIFT descriptor result")?;
        return Ok(GpuSiftRegions {
            context,
            features: Vec::new(),
            _reservation: Mutex::new(reservation),
        });
    }
    let mut ranges = Vec::<(usize, usize)>::new();
    let mut start = 0usize;
    while start < oriented.keypoints.len() {
        let key = oriented.keypoints[start];
        let mut end = start + 1;
        while end < oriented.keypoints.len()
            && oriented.keypoints[end].octave == key.octave
            && oriented.keypoints[end].scale == key.scale
        {
            end += 1;
        }
        ranges.push((start, end));
        start = end;
    }
    let input_bytes = (oriented.keypoints.len() as u64) * ORIENTED_BYTES;
    let descriptor_bytes = (oriented.keypoints.len() as u64) * 128;
    let uniform_bytes = (ranges.len() as u64) * 48;
    let reserved_bytes = input_bytes
        .checked_add(descriptor_bytes * 2)
        .and_then(|bytes| bytes.checked_add(uniform_bytes))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "RootSIFT scratch size overflow"))?;
    let limits = context.device.limits();
    if descriptor_bytes > u64::from(limits.max_storage_buffer_binding_size)
        || descriptor_bytes > limits.max_buffer_size
        || reserved_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "RootSIFT descriptor buffer exceeds GPU limits",
        ));
    }
    let reservation = context.reserve_transient(reserved_bytes, "OpenMVG RootSIFT descriptors")?;
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG RootSIFT packed descriptors"),
        size: descriptor_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut encoder = context.device.create_command_encoder(&Default::default());
    let layout = pipeline.pipeline.get_bind_group_layout(0);
    for (begin, end) in ranges.iter().copied() {
        if cancelled() {
            return Err(fail("CANCELLED", "SIFT descriptor extraction cancelled"));
        }
        let first = oriented.keypoints[begin];
        let octave = scale_space.octave(first.octave as usize).ok_or_else(|| {
            fail(
                "GPU_SIFT_ERROR",
                "oriented keypoint octave is outside the pyramid",
            )
        })?;
        let gaussian = scale_space.gaussian_view(first.octave as usize, first.scale as usize)?;
        let mut input_bytes = Vec::with_capacity((end - begin) * ORIENTED_BYTES as usize);
        for keypoint in &oriented.keypoints[begin..end] {
            encode_oriented_keypoint(*keypoint, &mut input_bytes);
        }
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("OpenMVG oriented SIFT descriptor inputs"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let delta = (1u32 << first.octave) as f32;
        let mut words = Vec::with_capacity(12);
        words.extend([
            octave.width,
            octave.height,
            (end - begin) as u32,
            begin as u32,
        ]);
        words.extend([delta.to_bits(), 6.0f32.to_bits(), 0.2f32.to_bits(), 0]);
        words.extend([first.octave, first.scale, 0, 0]);
        let parameters = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("OpenMVG RootSIFT descriptor parameters"),
                contents: bytemuck::cast_slice(&words),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("OpenMVG RootSIFT descriptor bindings"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&gaussian),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: output.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: parameters.as_entire_binding(),
                    },
                ],
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("OpenMVG RootSIFT histogram extraction"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups((end - begin) as u32, 1, 1);
    }
    let submission = context.queue.submit([encoder.finish()]);
    scale_space.track_transient_submission(&submission);
    oriented.track_transient_submission(&submission);
    let mut reservation = reservation;
    reservation.track_submission(&submission);
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("OpenMVG RootSIFT compact descriptor readback"),
        size: descriptor_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut copy = context.device.create_command_encoder(&Default::default());
    copy.copy_buffer_to_buffer(&output, 0, &staging, 0, descriptor_bytes);
    let copy_submission = context.queue.submit([copy.finish()]);
    reservation.track_submission(&copy_submission);
    map_wait(&context, &staging, copy_submission)?;
    let mapped = staging
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let mut features = Vec::with_capacity(oriented.keypoints.len());
    for (index, record) in mapped.chunks_exact(128).enumerate() {
        let key = oriented.keypoints[index];
        let mut descriptor = [0u8; 128];
        descriptor.copy_from_slice(record);
        features.push(GpuSiftFeature {
            x: key.x,
            y: key.y,
            sigma: key.sigma,
            theta: key.theta,
            descriptor,
        });
    }
    drop(mapped);
    staging.unmap();
    Ok(GpuSiftRegions {
        context,
        features,
        _reservation: Mutex::new(reservation),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localization_shader_is_valid_wgsl() {
        let module = wgpu::naga::front::wgsl::parse_str(LOCALIZE_WGSL)
            .expect("localization WGSL should parse");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("localization WGSL should validate");
    }

    #[test]
    fn orientation_and_descriptor_shaders_are_valid_wgsl() {
        for source in [ORIENTATION_WGSL, DESCRIPTOR_WGSL] {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .expect("SIFT orientation/descriptor WGSL should parse");
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("SIFT orientation/descriptor WGSL should validate");
        }
    }

    #[test]
    fn default_caps_are_bounded_and_invalid_parameters_refuse() {
        assert_eq!(SiftParams::default().max_keypoints, DEFAULT_MAX_KEYPOINTS);
        assert!(validate_params(SiftParams::default()).is_ok());
        assert_eq!(
            validate_params(SiftParams {
                max_keypoints: DEFAULT_MAX_KEYPOINTS + 1,
                ..Default::default()
            })
            .unwrap_err()
            .code,
            "INVALID_VALUE"
        );
        assert_eq!(
            validate_params(SiftParams {
                peak_threshold: f32::NAN,
                ..Default::default()
            })
            .unwrap_err()
            .code,
            "INVALID_VALUE"
        );
    }
}
