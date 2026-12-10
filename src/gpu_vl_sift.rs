//! Device-resident VLFeat SIFT extrema detection and subpixel localization.
//!
//! This stage targets OpenMVG 2.1 `SIFT_Image_describer` (`-m SIFT`), not its
//! separate SIFT-Anatomy implementation. It consumes only the explicitly
//! marked VLFeat scale-space profile and reads back compact keypoint records.

use crate::{
    error,
    gpu_context::{self, GpuContext},
    gpu_sift::GpuSiftScaleSpace,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const DEFAULT_MAX_KEYPOINTS: u32 = 262_144;
const KEYPOINT_BYTES: u64 = 40;

fn words_as_le_bytes(words: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes
}

const LOCALIZE_WGSL: &str = r#"
struct Params {
    dimensions: vec4<u32>, // width, height, max feature count, octave
    thresholds: vec4<f32>, // candidate contrast, refined contrast, edge limit, pixel delta
    indices: vec4<u32>,    // VLFeat scale, cap, reserved, reserved
}
struct Counter { count: atomic<u32>, overflow: atomic<u32>, cap: u32, reserved: u32 }
struct Keypoint { x: f32, y: f32, sigma: f32, response: f32, octave: u32, scale: u32, col: u32, row: u32, scan_col: u32, scan_row: u32 }

@group(0) @binding(0) var dog_before: texture_2d<f32>;
@group(0) @binding(1) var dog_center: texture_2d<f32>;
@group(0) @binding(2) var dog_after: texture_2d<f32>;
@group(0) @binding(3) var<uniform> params: Params;
@group(0) @binding(4) var<storage, read_write> counter: Counter;
@group(0) @binding(5) var<storage, read_write> keypoints: array<Keypoint>;

fn sample_dog(scale: i32, x: i32, y: i32) -> f32 {
    let pos = vec2<i32>(x, y);
    if scale < 0 { return textureLoad(dog_before, pos, 0).r; }
    if scale > 0 { return textureLoad(dog_after, pos, 0).r; }
    return textureLoad(dog_center, pos, 0).r;
}

fn solve_taylor(x: i32, y: i32) -> vec4<f32> {
    let center = sample_dog(0, x, y);
    let dx = 0.5 * (sample_dog(0, x + 1, y) - sample_dog(0, x - 1, y));
    let dy = 0.5 * (sample_dog(0, x, y + 1) - sample_dog(0, x, y - 1));
    let ds = 0.5 * (sample_dog(1, x, y) - sample_dog(-1, x, y));
    let dxx = sample_dog(0, x + 1, y) + sample_dog(0, x - 1, y) - 2.0 * center;
    let dyy = sample_dog(0, x, y + 1) + sample_dog(0, x, y - 1) - 2.0 * center;
    let dss = sample_dog(1, x, y) + sample_dog(-1, x, y) - 2.0 * center;
    let dxy = 0.25 * (sample_dog(0, x + 1, y + 1) + sample_dog(0, x - 1, y - 1)
        - sample_dog(0, x - 1, y + 1) - sample_dog(0, x + 1, y - 1));
    let dxs = 0.25 * (sample_dog(1, x + 1, y) + sample_dog(-1, x - 1, y)
        - sample_dog(1, x - 1, y) - sample_dog(-1, x + 1, y));
    let dys = 0.25 * (sample_dog(1, x, y + 1) + sample_dog(-1, x, y - 1)
        - sample_dog(1, x, y - 1) - sample_dog(-1, x, y + 1));

    // VLFeat's Gauss elimination with row pivoting and its absolute 1e-10
    // singular-pivot threshold. Matrix storage follows its column-major Aat.
    var a: array<f32, 9> = array<f32, 9>(
        dxx, dxy, dxs,
        dxy, dyy, dys,
        dxs, dys, dss,
    );
    var b: array<f32, 3> = array<f32, 3>(-dx, -dy, -ds);
    var singular = false;
    for (var j = 0u; j < 3u; j += 1u) {
        var max_abs = 0.0;
        var pivot = j;
        for (var i = j; i < 3u; i += 1u) {
            let candidate = abs(a[i + j * 3u]);
            if candidate > max_abs {
                max_abs = candidate;
                pivot = i;
            }
        }
        if max_abs < 1e-10 {
            b[0] = 0.0;
            b[1] = 0.0;
            b[2] = 0.0;
            singular = true;
            break;
        }
        let pivot_value = a[pivot + j * 3u];
        for (var column = j; column < 3u; column += 1u) {
            let pivot_index = pivot + column * 3u;
            let row_index = j + column * 3u;
            let temporary = a[pivot_index];
            a[pivot_index] = a[row_index];
            a[row_index] = temporary;
            a[row_index] /= pivot_value;
        }
        let temporary_b = b[j];
        b[j] = b[pivot];
        b[pivot] = temporary_b;
        b[j] /= pivot_value;
        for (var i = j + 1u; i < 3u; i += 1u) {
            let factor = a[i + j * 3u];
            for (var column = j; column < 3u; column += 1u) {
                a[i + column * 3u] -= factor * a[j + column * 3u];
            }
            b[i] -= factor * b[j];
        }
    }
    if !singular {
        for (var reverse = 0u; reverse < 2u; reverse += 1u) {
            let i = 2u - reverse;
            let value = b[i];
            for (var row = 0u; row < i; row += 1u) {
                b[row] -= value * a[row + i * 3u];
            }
        }
    }
    let peak = center + 0.5 * (dx * b[0] + dy * b[1] + ds * b[2]);
    return vec4<f32>(b[0], b[1], b[2], peak);
}

fn is_strict_extremum(x: i32, y: i32, center: f32) -> bool {
    if center > params.thresholds.x {
        for (var ds = -1; ds <= 1; ds += 1) {
            for (var dy = -1; dy <= 1; dy += 1) {
                for (var dx = -1; dx <= 1; dx += 1) {
                    if ds == 0 && dy == 0 && dx == 0 { continue; }
                    if center <= sample_dog(ds, x + dx, y + dy) { return false; }
                }
            }
        }
        return true;
    }
    if center < -params.thresholds.x {
        for (var ds = -1; ds <= 1; ds += 1) {
            for (var dy = -1; dy <= 1; dy += 1) {
                for (var dx = -1; dx <= 1; dx += 1) {
                    if ds == 0 && dy == 0 && dx == 0 { continue; }
                    if center >= sample_dog(ds, x + dx, y + dy) { return false; }
                }
            }
        }
        return true;
    }
    return false;
}

fn finite(value: f32) -> bool {
    return (bitcast<u32>(value) & 0x7f800000u) != 0x7f800000u;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = i32(params.dimensions.x);
    let height = i32(params.dimensions.y);
    if gid.x == 0u || gid.y == 0u || gid.x + 1u >= params.dimensions.x || gid.y + 1u >= params.dimensions.y { return; }
    var x = i32(gid.x);
    var y = i32(gid.y);
    let initial = textureLoad(dog_center, vec2<i32>(x, y), 0).r;
    if !is_strict_extremum(x, y, initial) { return; }

    var offset = vec4<f32>(0.0, 0.0, 0.0, initial);
    var dx_step = 0;
    var dy_step = 0;
    for (var iteration = 0u; iteration < 5u; iteration += 1u) {
        x += dx_step;
        y += dy_step;
        if x <= 0 || y <= 0 || x >= width - 1 || y >= height - 1 { return; }
        offset = solve_taylor(x, y);
        dx_step = 0;
        dy_step = 0;
        if offset.x > 0.6 && x < width - 2 { dx_step = 1; }
        if offset.x < -0.6 && x > 1 { dx_step = -1; }
        if offset.y > 0.6 && y < height - 2 { dy_step = 1; }
        if offset.y < -0.6 && y > 1 { dy_step = -1; }
        if dx_step == 0 && dy_step == 0 { break; }
    }

    let center = textureLoad(dog_center, vec2<i32>(x, y), 0).r;
    let hxx = textureLoad(dog_center, vec2<i32>(x + 1, y), 0).r
        + textureLoad(dog_center, vec2<i32>(x - 1, y), 0).r - 2.0 * center;
    let hyy = textureLoad(dog_center, vec2<i32>(x, y + 1), 0).r
        + textureLoad(dog_center, vec2<i32>(x, y - 1), 0).r - 2.0 * center;
    let hxy = 0.25 * (textureLoad(dog_center, vec2<i32>(x + 1, y + 1), 0).r
        + textureLoad(dog_center, vec2<i32>(x - 1, y - 1), 0).r
        - textureLoad(dog_center, vec2<i32>(x - 1, y + 1), 0).r
        - textureLoad(dog_center, vec2<i32>(x + 1, y - 1), 0).r);
    let determinant = hxx * hyy - hxy * hxy;
    let edge_score = (hxx + hyy) * (hxx + hyy) / determinant;
    let xn = f32(x) + offset.x;
    let yn = f32(y) + offset.y;
    let sn = f32(params.indices.x) + offset.z;
    if !finite(edge_score) || abs(offset.w) <= params.thresholds.y
        || edge_score < 0.0 || edge_score >= params.thresholds.z
        || abs(offset.x) >= 1.5 || abs(offset.y) >= 1.5 || abs(offset.z) >= 1.5
        || xn < 0.0 || xn > f32(width - 1) || yn < 0.0 || yn > f32(height - 1)
        || sn < -1.0 || sn > 4.0 { return; }

    let delta = params.thresholds.w;
    let sigma = 1.6 * pow(2.0, (sn + 1.0) / 3.0) * delta;
    let index = atomicAdd(&counter.count, 1u);
    if index >= counter.cap {
        atomicStore(&counter.overflow, 1u);
        return;
    }
    keypoints[index] = Keypoint(xn * delta, yn * delta, sigma, offset.w,
        params.dimensions.w, params.indices.x, u32(x), u32(y), gid.x, gid.y);
}
"#;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VlFeatParams {
    pub peak_threshold: f32,
    pub edge_threshold: f32,
    pub max_keypoints: u32,
}

impl Default for VlFeatParams {
    fn default() -> Self {
        Self {
            peak_threshold: 0.04,
            edge_threshold: 10.0,
            max_keypoints: DEFAULT_MAX_KEYPOINTS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VlFeatKeypoint {
    pub x: f32,
    pub y: f32,
    pub sigma: f32,
    pub response: f32,
    pub octave: u32,
    pub scale: u32,
    pub column: u32,
    pub row: u32,
    pub(crate) scan_column: u32,
    pub(crate) scan_row: u32,
}

pub struct GpuVlFeatKeypoints {
    context: Arc<GpuContext>,
    pub keypoints: Vec<VlFeatKeypoint>,
}

impl GpuVlFeatKeypoints {
    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }
}

struct Pipeline {
    context: Arc<GpuContext>,
    pipeline: wgpu::ComputePipeline,
}

static PIPELINE: OnceLock<Mutex<Option<Arc<Pipeline>>>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-openmvg-vlfeat-sift", &message.to_string())
}

fn pipeline(context: Arc<GpuContext>) -> Result<Arc<Pipeline>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut installed = cache
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "VLFeat pipeline cache lock poisoned"))?;
    if let Some(existing) = installed.as_ref() {
        if !Arc::ptr_eq(&existing.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "VLFeat SIFT pipeline belongs to another GPU context",
            ));
        }
        return Ok(existing.clone());
    }
    let shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG VLFeat SIFT localization WGSL"),
            source: wgpu::ShaderSource::Wgsl(LOCALIZE_WGSL.into()),
        });
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OpenMVG VLFeat SIFT localization layout"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                texture_entry(2),
                uniform_entry(3, 48),
                storage_entry(4, false),
                storage_entry(5, false),
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("OpenMVG VLFeat SIFT localization pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("OpenMVG VLFeat SIFT extrema and localization"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    let created = Arc::new(Pipeline { context, pipeline });
    *installed = Some(created.clone());
    Ok(created)
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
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

/// Detect and localize VLFeat SIFT extrema. Candidates are thresholded at
/// `0.8 * 255 * peak_threshold / 3`; refined extrema use the full threshold.
/// Records are sorted into VLFeat's octave/scale/row/column scan order after
/// compact readback, so atomic GPU append ordering does not leak into `.feat`.
pub fn detect_localize(
    scale_space: &GpuSiftScaleSpace,
    params: VlFeatParams,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuVlFeatKeypoints> {
    if !scale_space.is_vlfeat() {
        return Err(fail(
            "INVALID_VALUE",
            "VLFeat localization requires the VLFeat scale-space profile",
        ));
    }
    if !params.peak_threshold.is_finite()
        || params.peak_threshold <= 0.0
        || !params.edge_threshold.is_finite()
        || params.edge_threshold <= 0.0
        || params.max_keypoints == 0
        || params.max_keypoints > DEFAULT_MAX_KEYPOINTS
    {
        return Err(fail("INVALID_VALUE", "VLFeat SIFT parameters are invalid"));
    }
    let context = scale_space.context();
    let pipeline = pipeline(context.clone())?;
    let record_bytes = u64::from(params.max_keypoints) * KEYPOINT_BYTES;
    let scratch_bytes = record_bytes + 16 + (6 * 3 * 48);
    let limits = context.device.limits();
    if record_bytes > limits.max_storage_buffer_binding_size
        || record_bytes > limits.max_buffer_size
        || scratch_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "VLFeat keypoint records exceed device limits",
        ));
    }
    let mut reservation =
        context.reserve_transient(scratch_bytes, "VLFeat SIFT localized keypoints")?;
    let counter = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("VLFeat SIFT keypoint counter"),
        size: 16,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut initial_counter = [0u32; 4];
    initial_counter[2] = params.max_keypoints;
    let initial_counter_bytes = words_as_le_bytes(&initial_counter);
    context
        .queue
        .write_buffer(&counter, 0, &initial_counter_bytes);
    context
        .ensure_healthy()
        .map_err(|error| fail("GPU_VALIDATION_ERROR", error))?;
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("VLFeat SIFT localized keypoints"),
        size: record_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("VLFeat SIFT DoG detection and localization"),
        });
    for octave_index in 0..scale_space.octave_count() {
        if cancelled() {
            return Err(fail("CANCELLED", "VLFeat SIFT localization cancelled"));
        }
        let octave = scale_space.octave(octave_index).unwrap();
        if octave.dog_scale_count() != 5 {
            return Err(fail(
                "GPU_SIFT_ERROR",
                "VLFeat octave must contain five DoGs",
            ));
        }
        let delta = (1u32 << octave_index) as f32;
        for dog_index in 1..4usize {
            let before = scale_space.dog_view(octave_index, dog_index - 1)?;
            let center = scale_space.dog_view(octave_index, dog_index)?;
            let after = scale_space.dog_view(octave_index, dog_index + 1)?;
            let peak_threshold = 255.0 * params.peak_threshold / 3.0;
            let words = [
                octave.width,
                octave.height,
                params.max_keypoints,
                octave_index as u32,
                (0.8 * peak_threshold).to_bits(),
                peak_threshold.to_bits(),
                ((params.edge_threshold + 1.0).powi(2) / params.edge_threshold).to_bits(),
                delta.to_bits(),
                (dog_index as u32 - 1),
                params.max_keypoints,
                0,
                0,
            ];
            let uniform = context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("VLFeat SIFT localization parameters"),
                    contents: &words_as_le_bytes(&words),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let bind_group = context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("VLFeat SIFT localization bindings"),
                    layout: &pipeline.pipeline.get_bind_group_layout(0),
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
                            resource: uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: counter.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: output.as_entire_binding(),
                        },
                    ],
                });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("VLFeat SIFT extrema localization"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(octave.width.div_ceil(8), octave.height.div_ceil(8), 1);
        }
    }
    let counter_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("VLFeat SIFT counter readback"),
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_buffer_to_buffer(&counter, 0, &counter_staging, 0, 16);
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    scale_space.track_transient_submission(&submission);
    let (count, overflow) = map_words(&context, &counter_staging, &submission)?;
    context
        .ensure_healthy()
        .map_err(|error| fail("GPU_VALIDATION_ERROR", error))?;
    if overflow != 0 || count > params.max_keypoints {
        return Err(fail(
            "LIMIT_EXCEEDED",
            format!(
                "VLFeat keypoint cap {} exceeded (observed count {}, overflow {}); refusing truncation",
                params.max_keypoints, count, overflow
            ),
        ));
    }
    if count == 0 {
        drop(reservation);
        return Ok(GpuVlFeatKeypoints {
            context,
            keypoints: Vec::new(),
        });
    }
    let bytes = u64::from(count) * KEYPOINT_BYTES;
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("VLFeat compact keypoint readback"),
        size: bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut copy = context.device.create_command_encoder(&Default::default());
    copy.copy_buffer_to_buffer(&output, 0, &staging, 0, bytes);
    let copy_submission = context.queue.submit([copy.finish()]);
    reservation.track_submission(&copy_submission);
    scale_space.track_transient_submission(&copy_submission);
    let mapped = map_bytes(&context, &staging, &copy_submission)?;
    let mut keypoints = mapped
        .chunks_exact(KEYPOINT_BYTES as usize)
        .map(|row| VlFeatKeypoint {
            x: f32::from_le_bytes(row[0..4].try_into().unwrap()),
            y: f32::from_le_bytes(row[4..8].try_into().unwrap()),
            sigma: f32::from_le_bytes(row[8..12].try_into().unwrap()),
            response: f32::from_le_bytes(row[12..16].try_into().unwrap()),
            octave: u32::from_le_bytes(row[16..20].try_into().unwrap()),
            scale: u32::from_le_bytes(row[20..24].try_into().unwrap()),
            column: u32::from_le_bytes(row[24..28].try_into().unwrap()),
            row: u32::from_le_bytes(row[28..32].try_into().unwrap()),
            scan_column: u32::from_le_bytes(row[32..36].try_into().unwrap()),
            scan_row: u32::from_le_bytes(row[36..40].try_into().unwrap()),
        })
        .collect::<Vec<_>>();
    keypoints.sort_by_key(|point| (point.octave, point.scale, point.scan_row, point.scan_column));
    drop(reservation);
    Ok(GpuVlFeatKeypoints { context, keypoints })
}

fn map_words(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: &wgpu::SubmissionIndex,
) -> Result<(u32, u32)> {
    let bytes = map_bytes(context, buffer, submission)?;
    Ok((
        u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
    ))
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
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let bytes = mapped.to_vec();
    drop(mapped);
    buffer.unmap();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::{Path, PathBuf},
        process::Command,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct TempRoot(PathBuf);

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn vlfeat_localization_shader_is_valid_wgsl() {
        let module = wgpu::naga::front::wgsl::parse_str(LOCALIZE_WGSL)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(LOCALIZE_WGSL)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("VLFeat localization WGSL must validate");
    }

    #[test]
    #[ignore = "requires native GPU and the pinned OpenMVG runtime; compares against ComputeFeatures -m SIFT"]
    fn native_vlfeat_localizer_matches_openmvg_compute_features_fixture() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
        let runtime = repository.join(".tooling/openmvg-runtime-v2.1/bin");
        let image_listing = runtime.join("openMVG_main_SfMInit_ImageListing");
        let compute_features = runtime.join("openMVG_main_ComputeFeatures");
        let sensor_db = repository
            .join(".tooling/openmvg-runtime-v2.1/share/openMVG/sensor_width_camera_database.txt");
        let source = repository.join("examples/roto/astronaut.png");
        assert!(
            image_listing.is_file(),
            "pinned image-listing binary missing"
        );
        assert!(compute_features.is_file(), "pinned feature binary missing");
        assert!(sensor_db.is_file(), "pinned camera database missing");
        assert!(source.is_file(), "feature fixture missing");

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after epoch")
            .as_nanos();
        let root = TempRoot(std::env::temp_dir().join(format!(
            "afs-vlfeat-native-oracle-{}-{unique}",
            std::process::id()
        )));
        let images = root.0.join("images");
        let matches = root.0.join("matches");
        fs::create_dir_all(&images).unwrap();
        fs::create_dir_all(&matches).unwrap();
        fs::copy(&source, images.join("frame.png")).unwrap();
        let run = |binary: &Path, args: &[&std::ffi::OsStr]| {
            let output = Command::new(binary)
                .args(args)
                .env("OMP_NUM_THREADS", "1")
                .output()
                .unwrap_or_else(|error| panic!("failed to launch {}: {error}", binary.display()));
            assert!(
                output.status.success(),
                "{} failed: {}\n{}",
                binary.display(),
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        };
        let sfm = matches.join("sfm_data.json");
        let image_arg = images.as_os_str();
        let matches_arg = matches.as_os_str();
        let sensor_arg = sensor_db.as_os_str();
        run(
            &image_listing,
            &[
                "-i".as_ref(),
                image_arg,
                "-o".as_ref(),
                matches_arg,
                "-d".as_ref(),
                sensor_arg,
                "-f".as_ref(),
                "1000".as_ref(),
                "-c".as_ref(),
                "1".as_ref(),
            ],
        );
        let sfm_arg = sfm.as_os_str();
        run(
            &compute_features,
            &[
                "-i".as_ref(),
                sfm_arg,
                "-o".as_ref(),
                matches_arg,
                "-m".as_ref(),
                "SIFT".as_ref(),
                "-p".as_ref(),
                "NORMAL".as_ref(),
                "-f".as_ref(),
                "1".as_ref(),
            ],
        );

        let features = fs::read_to_string(matches.join("frame.feat")).unwrap();
        let mut cpu_points = Vec::<[f32; 3]>::new();
        for line in features.lines() {
            let values = line
                .split_whitespace()
                .map(|value| {
                    value
                        .parse::<f32>()
                        .expect("OpenMVG feature must be numeric")
                })
                .collect::<Vec<_>>();
            assert_eq!(values.len(), 4);
            let point = [values[0], values[1], values[2]];
            if cpu_points.last().is_none_or(|last| {
                last[0].to_bits() != point[0].to_bits()
                    || last[1].to_bits() != point[1].to_bits()
                    || last[2].to_bits() != point[2].to_bits()
            }) {
                cpu_points.push(point);
            }
        }
        assert!(
            !cpu_points.is_empty(),
            "OpenMVG fixture must produce features"
        );

        let decoded = crate::media::decode_gpu_source(&source).unwrap();
        let scale_space = crate::gpu_sift::build_vlfeat_scale_space(&decoded, &|| false).unwrap();
        let localized = detect_localize(&scale_space, VlFeatParams::default(), &|| false).unwrap();
        let count = cpu_points.len().max(localized.keypoints.len());
        let mut order_mismatches = cpu_points.len().abs_diff(localized.keypoints.len());
        let mut max_error = [0.0f32; 3];
        let mut absolute_error_sum = [0.0f64; 3];
        let mut max_position_error = 0.0f32;
        let mut position_errors =
            Vec::with_capacity(cpu_points.len().min(localized.keypoints.len()));
        let mut unmatched_cpu = None;
        let mut unmatched_gpu = None;
        for index in 0..count {
            let (Some(expected), Some(actual)) =
                (cpu_points.get(index), localized.keypoints.get(index))
            else {
                if unmatched_cpu.is_none() && index < cpu_points.len() {
                    unmatched_cpu = cpu_points.get(index).copied();
                }
                if unmatched_gpu.is_none() && index < localized.keypoints.len() {
                    let point = localized.keypoints[index];
                    unmatched_gpu = Some([point.x, point.y, point.sigma]);
                }
                continue;
            };
            let errors = [
                (actual.x - expected[0]).abs(),
                (actual.y - expected[1]).abs(),
                (actual.sigma - expected[2]).abs(),
            ];
            for axis in 0..3 {
                max_error[axis] = max_error[axis].max(errors[axis]);
                absolute_error_sum[axis] += f64::from(errors[axis]);
            }
            let position_error = errors[0].max(errors[1]);
            max_position_error = max_position_error.max(position_error);
            position_errors.push(position_error);
            if errors.iter().any(|error| *error > 0.02) {
                order_mismatches += 1;
                if unmatched_cpu.is_none() {
                    unmatched_cpu = Some(*expected);
                }
                if unmatched_gpu.is_none() {
                    unmatched_gpu = Some([actual.x, actual.y, actual.sigma]);
                }
            }
        }
        let compared_count = cpu_points.len().min(localized.keypoints.len()).max(1);
        let mean_error = absolute_error_sum.map(|sum| sum / compared_count as f64);
        position_errors.sort_by(f32::total_cmp);
        let percentile = |fraction: f64| -> f32 {
            position_errors
                .get(((position_errors.len() as f64 * fraction).ceil() as usize).saturating_sub(1))
                .copied()
                .unwrap_or(0.0)
        };
        let xy_percentiles = [percentile(0.50), percentile(0.95), percentile(0.99)];
        let mut claimed_gpu = vec![false; localized.keypoints.len()];
        let mut unmatched_cpu_points = Vec::new();
        for expected in &cpu_points {
            let best = localized
                .keypoints
                .iter()
                .enumerate()
                .filter(|(index, _)| !claimed_gpu[*index])
                .map(|(index, point)| {
                    let errors = [
                        (point.x - expected[0]).abs(),
                        (point.y - expected[1]).abs(),
                        (point.sigma - expected[2]).abs(),
                    ];
                    (index, errors, errors[0].max(errors[1]).max(errors[2]))
                })
                .min_by(|left, right| left.2.total_cmp(&right.2));
            if let Some((index, errors, maximum)) = best {
                let point = localized.keypoints[index];
                let nearest_gpu = [point.x, point.y, point.sigma];
                if errors.iter().all(|error| *error <= 0.02) {
                    claimed_gpu[index] = true;
                } else {
                    unmatched_cpu_points.push((*expected, nearest_gpu, maximum, errors));
                }
            } else {
                unmatched_cpu_points.push((
                    *expected,
                    [f32::NAN; 3],
                    f32::INFINITY,
                    [f32::INFINITY; 3],
                ));
            }
        }
        let unmatched_gpu_points = localized
            .keypoints
            .iter()
            .enumerate()
            .filter(|(index, _)| !claimed_gpu[*index])
            .map(|(_, point)| [point.x, point.y, point.sigma])
            .collect::<Vec<_>>();
        let mut best_skip = None;
        let mut best_alignment_cost = f64::INFINITY;
        let mut best_alignment_max = [0.0f32; 3];
        let mut best_alignment_mean = [0.0f64; 3];
        let mut best_alignment_over_tolerance = 0usize;
        let mut best_alignment_outliers = Vec::new();
        if cpu_points.len() == localized.keypoints.len() + 1 {
            for skipped_cpu in 0..cpu_points.len() {
                let mut cost = 0.0f64;
                let mut maxima = [0.0f32; 3];
                let mut sums = [0.0f64; 3];
                let mut over_tolerance = 0usize;
                let mut outliers = Vec::new();
                for gpu_index in 0..localized.keypoints.len() {
                    let cpu_index = if gpu_index < skipped_cpu {
                        gpu_index
                    } else {
                        gpu_index + 1
                    };
                    let expected = cpu_points[cpu_index];
                    let actual = localized.keypoints[gpu_index];
                    let errors = [
                        (actual.x - expected[0]).abs(),
                        (actual.y - expected[1]).abs(),
                        (actual.sigma - expected[2]).abs(),
                    ];
                    for axis in 0..3 {
                        maxima[axis] = maxima[axis].max(errors[axis]);
                        sums[axis] += f64::from(errors[axis]);
                        cost += f64::from(errors[axis]) * f64::from(errors[axis]);
                    }
                    if errors.iter().any(|error| *error > 0.02) {
                        over_tolerance += 1;
                        outliers.push((
                            cpu_index,
                            expected,
                            [actual.x, actual.y, actual.sigma],
                            errors,
                        ));
                    }
                }
                if cost < best_alignment_cost {
                    best_alignment_cost = cost;
                    best_alignment_max = maxima;
                    best_alignment_mean = sums.map(|sum| sum / localized.keypoints.len() as f64);
                    best_alignment_over_tolerance = over_tolerance;
                    best_alignment_outliers = outliers;
                    best_skip = Some((skipped_cpu, cpu_points[skipped_cpu]));
                }
            }
        }
        let precision = (localized.keypoints.len().saturating_sub(order_mismatches)) as f64
            / localized.keypoints.len().max(1) as f64;
        let recall = (cpu_points.len().saturating_sub(order_mismatches)) as f64
            / cpu_points.len().max(1) as f64;
        eprintln!(
            "VLFeat ComputeFeatures localization diagnostic: cpu_unique={} gpu={} precision={precision:.5} recall={recall:.5} order_mismatches={order_mismatches} max_abs_xyz={max_error:?} mean_abs_xyz={mean_error:?} xy_p50_p95_p99={xy_percentiles:?} max_xy={max_position_error:.7} first_index_mismatch_cpu={unmatched_cpu:?} first_index_mismatch_gpu={unmatched_gpu:?} one_to_one_unmatched_cpu={} first_unmatched_cpu={:?} unmatched_cpu_points={unmatched_cpu_points:?} one_to_one_unmatched_gpu={} first_unmatched_gpu={:?} unmatched_gpu_points={unmatched_gpu_points:?} best_single_skip={best_skip:?} best_skip_max_xyz={best_alignment_max:?} best_skip_mean_xyz={best_alignment_mean:?} best_skip_over_0_02={best_alignment_over_tolerance} best_skip_outliers={best_alignment_outliers:?}",
            cpu_points.len(),
            localized.keypoints.len(),
            unmatched_cpu_points.len(),
            unmatched_cpu_points.first(),
            unmatched_gpu_points.len(),
            unmatched_gpu_points.first()
        );
        assert_eq!(
            order_mismatches, 0,
            "VLFeat localizer must preserve feature count and scan order within 0.02 px/scale"
        );
    }
}
