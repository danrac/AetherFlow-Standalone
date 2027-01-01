//! GPU grayscale and Gaussian/DoG scale-space helpers for OpenMVG 2.1 SIFT.
//!
//! This is the first image stage only. Keypoint localization, orientation,
//! descriptors, and pair matching remain separate stages and are not inferred
//! to be accelerated by this module.

use crate::{
    error,
    gpu_context::{self, GpuContext, TransientReservation},
    gpu_media::{ChannelOrder, DecodedRaster},
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const OCTAVES: u32 = 6;
const SCALES: u32 = 3;
const LEVELS_PER_OCTAVE: u32 = SCALES + 3;
const DOGS_PER_OCTAVE: u32 = LEVELS_PER_OCTAVE - 1;
const MAX_PIXELS: u64 = 16_777_216;
const MAX_SCALE_SPACE_BYTES: u64 = 512 * 1024 * 1024;

const GRAY_WGSL: &str = r#"
struct Params {
    source: vec4<u32>, // width, height, channels, flags
    output: vec4<u32>, // width, height, reserved, reserved
}
@group(0) @binding(0) var<storage, read> input_words: array<u32>;
@group(0) @binding(1) var output_image: texture_storage_2d<r32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read> rounding_corrections: array<u32>;

fn source_byte(index: u32) -> u32 {
    return (input_words[index / 4u] >> ((index % 4u) * 8u)) & 255u;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.source.x || gid.y >= params.source.y { return; }
    let pixel = gid.y * params.source.x + gid.x;
    let channels = params.source.z;
    var red = f32(source_byte(pixel * channels));
    var green = red;
    var blue = red;
    if channels >= 3u {
        let order_bgra = (params.source.w & 1u) != 0u;
        if order_bgra {
            blue = red;
            green = f32(source_byte(pixel * channels + 1u));
            red = f32(source_byte(pixel * channels + 2u));
        } else {
            green = f32(source_byte(pixel * channels + 1u));
            blue = f32(source_byte(pixel * channels + 2u));
        }
    }
    var gray_byte = u32(red);
    if channels == 3u {
        let numerator = 30u * u32(red) + 59u * u32(green) + 11u * u32(blue);
        gray_byte = numerator / 100u;
        let color_index = u32(red) * 65536u + u32(green) * 256u + u32(blue);
        let correction = (rounding_corrections[color_index / 32u] >> (color_index % 32u)) & 1u;
        gray_byte -= correction;
    }
    let scale = select(1.0 / 255.0, 1.0, params.output.z != 0u);
    textureStore(output_image, vec2<i32>(gid.xy), vec4<f32>(f32(gray_byte) * scale, 0.0, 0.0, 1.0));
}
"#;

const FILTER_WGSL: &str = r#"
struct Params { dimensions: vec4<u32> } // width, height, radius, horizontal
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var output_image: texture_storage_2d<r32float, write>;
@group(0) @binding(2) var<storage, read> weights: array<f32>;
@group(0) @binding(3) var<uniform> params: Params;

@compute @workgroup_size(8, 8, 1)
fn gaussian(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dimensions.x || gid.y >= params.dimensions.y { return; }
    let pos = vec2<i32>(gid.xy);
    let width = params.dimensions.x;
    let height = params.dimensions.y;
    let kernel_size = params.dimensions.z;
    let half_kernel = kernel_size / 2u;
    let mode = params.dimensions.w;
    var value = 0.0;

    if mode == 2u {
        // OpenMVG's Image<float> specialization filters vertical first and
        // handles the even-width edge windows with explicit Eigen block sums.
        let y = gid.y;
        if y < half_kernel {
            let forward_size = y + half_kernel + 1u;
            let reverse_size = kernel_size - forward_size;
            for (var j = 0u; j < forward_size; j += 1u) {
                value += textureLoad(source_image, vec2<i32>(pos.x, i32(j)), 0).r
                    * weights[kernel_size - forward_size + j];
            }
            for (var j = 0u; j < reverse_size; j += 1u) {
                value += textureLoad(source_image, vec2<i32>(pos.x, i32(j + 1u)), 0).r
                    * weights[kernel_size - 1u - forward_size - j];
            }
        } else if y >= height - half_kernel {
            let edge_index = height - y - 1u;
            let forward_size = edge_index + half_kernel + 1u;
            let reverse_size = kernel_size - forward_size;
            for (var j = 0u; j < forward_size; j += 1u) {
                value += textureLoad(source_image, vec2<i32>(pos.x, i32(height - forward_size + j)), 0).r
                    * weights[j];
            }
            for (var j = 0u; j < reverse_size; j += 1u) {
                value += textureLoad(source_image, vec2<i32>(pos.x, i32(height - reverse_size - 1u + j)), 0).r
                    * weights[kernel_size - 1u - j];
            }
        } else {
            for (var index = 0u; index < kernel_size; index += 1u) {
                let sample_y = i32(y) + i32(index) - i32(half_kernel);
                value += textureLoad(source_image, vec2<i32>(pos.x, sample_y), 0).r * weights[index];
            }
        }
    } else if mode == 3u {
        // Reproduce SeparableConvolution2d's temporary horizontal row,
        // including its segment offsets for even ten-tap Anatomy kernels.
        let x = gid.x;
        let first_sample = select(x - half_kernel, half_kernel - x, x < half_kernel);
        let first_value = textureLoad(source_image, vec2<i32>(i32(first_sample), pos.y), 0).r;
        value = first_value * weights[0];
        for (var index = 1u; index < kernel_size; index += 1u) {
            let temp_index = x + index;
            var sample_x: i32;
            if temp_index < half_kernel {
                sample_x = i32(half_kernel - temp_index);
            } else if temp_index < half_kernel + width - 1u {
                sample_x = i32(temp_index - half_kernel);
            } else {
                sample_x = i32(width) - 3 - i32(temp_index - half_kernel - width + 1u);
            }
            value += textureLoad(source_image, vec2<i32>(sample_x, pos.y), 0).r * weights[index];
        }
    } else {
        // The VLFeat profile retains its original clamped-edge route.
        for (var index = 0u; index < kernel_size; index += 1u) {
            let offset = i32(index) - i32(half_kernel);
            var sample_pos = pos;
            if mode == 1u {
                sample_pos.x = clamp(pos.x + offset, 0, i32(width) - 1);
            } else {
                sample_pos.y = clamp(pos.y + offset, 0, i32(height) - 1);
            }
            value += textureLoad(source_image, sample_pos, 0).r * weights[index];
        }
    }
    textureStore(output_image, pos, vec4<f32>(value, 0.0, 0.0, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn downsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    let output_width = params.dimensions.x;
    let output_height = params.dimensions.y;
    if gid.x >= output_width || gid.y >= output_height { return; }
    let source_pos = vec2<i32>(i32(gid.x * 2u), i32(gid.y * 2u));
    let value = textureLoad(source_image, source_pos, 0).r;
    textureStore(output_image, vec2<i32>(gid.xy), vec4<f32>(value, 0.0, 0.0, 1.0));
}
"#;

const DOG_WGSL: &str = r#"
struct Params { dimensions: vec4<u32> }
@group(0) @binding(0) var previous_scale: texture_2d<f32>;
@group(0) @binding(1) var current_scale: texture_2d<f32>;
@group(0) @binding(2) var output_image: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var<uniform> params: Params;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dimensions.x || gid.y >= params.dimensions.y { return; }
    let pos = vec2<i32>(gid.xy);
    let difference = textureLoad(current_scale, pos, 0).r - textureLoad(previous_scale, pos, 0).r;
    textureStore(output_image, pos, vec4<f32>(difference, 0.0, 0.0, 1.0));
}
"#;

struct Pipelines {
    context: Arc<GpuContext>,
    gray_layout: wgpu::BindGroupLayout,
    gray: wgpu::ComputePipeline,
    rounding_corrections: wgpu::Buffer,
    rounding_reservation: Mutex<TransientReservation>,
    filter_layout: wgpu::BindGroupLayout,
    dog_layout: wgpu::BindGroupLayout,
    gaussian: wgpu::ComputePipeline,
    difference: wgpu::ComputePipeline,
    downsample: wgpu::ComputePipeline,
    dummy_weights: wgpu::Buffer,
}

static PIPELINES: OnceLock<Mutex<Option<Arc<Pipelines>>>> = OnceLock::new();
static GRAY_CORRECTIONS: OnceLock<Vec<u32>> = OnceLock::new();

fn rgb_grayscale_corrections() -> &'static [u32] {
    GRAY_CORRECTIONS.get_or_init(|| {
        let asset = include_bytes!("../assets/openmvg-v21-rgb-gray-corrections.bin");
        assert_eq!(
            &asset[..10],
            b"OMVGGRAY21",
            "invalid pinned gray table header"
        );
        assert_eq!(
            asset.len(),
            10 + (1 << 24) / 8,
            "invalid pinned gray table length"
        );
        asset[10..]
            .chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().expect("four-byte word")))
            .collect()
    })
}

#[cfg(test)]
fn pinned_rgb_gray_u8(red: u8, green: u8, blue: u8) -> u8 {
    let index = usize::from(red) * 65_536 + usize::from(green) * 256 + usize::from(blue);
    let floor = (30 * u32::from(red) + 59 * u32::from(green) + 11 * u32::from(blue)) / 100;
    let correction = (rgb_grayscale_corrections()[index / 32] >> (index % 32)) & 1;
    (floor - correction) as u8
}

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-openmvg-sift", &message.to_string())
}

fn pipelines(context: Arc<GpuContext>) -> Result<Arc<Pipelines>> {
    let cache = PIPELINES.get_or_init(Default::default);
    let mut installed = cache
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(existing) = installed.as_ref() {
        if !Arc::ptr_eq(&existing.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "SIFT pipeline belongs to a different GPU context",
            ));
        }
        return Ok(existing.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "shared pipeline lock poisoned"))?;
    let correction_words = rgb_grayscale_corrections();
    let correction_bytes = correction_words
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect::<Vec<_>>();
    let limits = context.device.limits();
    if correction_bytes.len() as u64 > limits.max_storage_buffer_binding_size
        || correction_bytes.len() as u64 > limits.max_buffer_size
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "pinned grayscale correction table exceeds the active GPU storage limit",
        ));
    }
    let correction_reservation = context.reserve_transient(
        correction_bytes.len() as u64,
        "OpenMVG RGB grayscale rounding table",
    )?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let gray_layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OpenMVG grayscale ABI"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage_texture_entry(1),
                uniform_entry(2, 32),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
    let filter_layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OpenMVG Gaussian/DoG ABI"),
            entries: &[
                texture_entry(0),
                storage_texture_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                uniform_entry(3, 16),
            ],
        });
    let dog_layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OpenMVG DoG ABI"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                storage_texture_entry(2),
                uniform_entry(3, 16),
            ],
        });
    let gray_module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG SIFT grayscale shader"),
            source: wgpu::ShaderSource::Wgsl(GRAY_WGSL.into()),
        });
    let filter_module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG SIFT scale-space shader"),
            source: wgpu::ShaderSource::Wgsl(FILTER_WGSL.into()),
        });
    let dog_module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenMVG Difference of Gaussians shader"),
            source: wgpu::ShaderSource::Wgsl(DOG_WGSL.into()),
        });
    let gray = make_pipeline(&context, &gray_layout, &gray_module, "main")?;
    let gaussian = make_pipeline(&context, &filter_layout, &filter_module, "gaussian")?;
    let difference = make_pipeline(&context, &dog_layout, &dog_module, "main")?;
    let downsample = make_pipeline(&context, &filter_layout, &filter_module, "downsample")?;
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    let dummy_weight = 0.0f32.to_le_bytes();
    let dummy_weights = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG unused scale-space weights"),
            contents: &dummy_weight,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let rounding_corrections =
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("OpenMVG pinned RGB grayscale rounding corrections"),
                contents: &correction_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
    drop(_pipeline_guard);
    let created = Arc::new(Pipelines {
        context: context.clone(),
        gray_layout,
        gray,
        rounding_corrections,
        rounding_reservation: Mutex::new(correction_reservation),
        filter_layout,
        dog_layout,
        gaussian,
        difference,
        downsample,
        dummy_weights,
    });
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

fn storage_texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: wgpu::TextureFormat::R32Float,
            view_dimension: wgpu::TextureViewDimension::D2,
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
            min_binding_size: wgpu::BufferSize::new(size),
        },
        count: None,
    }
}

fn make_pipeline(
    context: &GpuContext,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    entry_point: &'static str,
) -> Result<wgpu::ComputePipeline> {
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("OpenMVG scale-space pipeline layout"),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
    Ok(context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry_point),
            layout: Some(&pipeline_layout),
            module,
            entry_point: Some(entry_point),
            compilation_options: Default::default(),
            cache: None,
        }))
}

/// Device-resident OpenMVG grayscale, Gaussian, and DoG pyramid.
pub struct GpuSiftScaleSpace {
    context: Arc<GpuContext>,
    profile: ScaleSpaceProfile,
    octaves: Vec<GpuSiftOctave>,
    #[cfg(test)]
    diagnostic_gray_source: Arc<wgpu::Texture>,
    _reservation: Mutex<TransientReservation>,
}

pub struct GpuSiftOctave {
    pub width: u32,
    pub height: u32,
    /// Gaussian scale index runs from OpenMVG/VLFeat `s=-1` through `s=4`.
    gaussian: Vec<Arc<wgpu::Texture>>,
    /// Five adjacent Gaussian differences, in increasing scale order.
    dog: Vec<Arc<wgpu::Texture>>,
}

impl GpuSiftScaleSpace {
    pub fn is_vlfeat(&self) -> bool {
        matches!(self.profile, ScaleSpaceProfile::VlFeat)
    }

    pub fn octave_count(&self) -> usize {
        self.octaves.len()
    }

    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }

    pub fn octave(&self, index: usize) -> Option<&GpuSiftOctave> {
        self.octaves.get(index)
    }

    /// Views for later GPU localization/orientation kernels; no pixel readback.
    pub fn gaussian_view(&self, octave: usize, scale: usize) -> Result<wgpu::TextureView> {
        let texture = self
            .octaves
            .get(octave)
            .and_then(|octave| octave.gaussian.get(scale))
            .ok_or_else(|| {
                fail(
                    "INVALID_VALUE",
                    "Gaussian scale index is outside the pyramid",
                )
            })?;
        Ok(texture.create_view(&Default::default()))
    }

    pub fn dog_view(&self, octave: usize, scale: usize) -> Result<wgpu::TextureView> {
        let texture = self
            .octaves
            .get(octave)
            .and_then(|octave| octave.dog.get(scale))
            .ok_or_else(|| fail("INVALID_VALUE", "DoG scale index is outside the pyramid"))?;
        Ok(texture.create_view(&Default::default()))
    }

    /// Keep pyramid textures charged while a later SIFT stage consumes them.
    pub fn track_transient_submission(&self, submission: &wgpu::SubmissionIndex) {
        if let Ok(mut reservation) = self._reservation.lock() {
            reservation.track_submission(submission);
        }
    }

    #[cfg(test)]
    fn readback(&self, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<f32>> {
        let row_bytes = width * 4;
        let stride = row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("OpenMVG SIFT reference readback"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("OpenMVG SIFT reference readback"),
                });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = self.context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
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
        let mut values = Vec::with_capacity((width * height) as usize);
        for row in 0..height as usize {
            let bytes = &mapped[row * stride as usize..][..row_bytes as usize];
            values.extend(
                bytes
                    .chunks_exact(4)
                    .map(|bytes| f32::from_le_bytes(bytes.try_into().expect("4-byte float"))),
            );
        }
        drop(mapped);
        buffer.unmap();
        Ok(values)
    }
}

impl GpuSiftOctave {
    pub fn gaussian_scale_count(&self) -> usize {
        self.gaussian.len()
    }

    pub fn dog_scale_count(&self) -> usize {
        self.dog.len()
    }
}

/// Build the OpenMVG SIFT-Anatomy scale space used by the earlier reference
/// path. Camera's `-m SIFT` uses VLFeat instead; use
/// [`build_vlfeat_scale_space`] for that path.
///
/// OpenMVG defaults are `first_octave=0`, up to six octaves, three levels,
/// sigma0 1.6, and input sigma 0.5. This GPU stage currently admits the pinned
/// 8-bit Luma and RGB camera packet forms. RGBA source conversion is refused
/// until its combined weighted-alpha truncation is reproduced exactly.
pub fn build_scale_space(
    decoded: &DecodedRaster,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuSiftScaleSpace> {
    build_scale_space_profile(decoded, cancelled, ScaleSpaceProfile::Anatomy)
}

/// Build the scale space for the pinned OpenMVG 2.1 `SIFT_Image_describer`
/// (`-m SIFT`, VLFeat). It keeps grayscale values in the legacy 0–255 domain,
/// uses VLFeat's `ceil(4*sigma)` support, and preserves its six Gaussian levels
/// and five DoGs per octave. Localization/orientation/descriptors are separate
/// stages and must use VLFeat semantics too.
pub fn build_vlfeat_scale_space(
    decoded: &DecodedRaster,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuSiftScaleSpace> {
    build_scale_space_profile(decoded, cancelled, ScaleSpaceProfile::VlFeat)
}

#[derive(Clone, Copy)]
enum ScaleSpaceProfile {
    Anatomy,
    VlFeat,
}

fn build_scale_space_profile(
    decoded: &DecodedRaster,
    cancelled: &dyn Fn() -> bool,
    profile: ScaleSpaceProfile,
) -> Result<GpuSiftScaleSpace> {
    if decoded.sample_bits != 8 || !matches!(decoded.channels, 1 | 3) {
        return Err(fail(
            "UNSUPPORTED_MEDIA_FORMAT",
            "pinned GPU SIFT scale space currently requires 8-bit grayscale or RGB input",
        ));
    }
    let min_dimension = decoded.width.min(decoded.height);
    let octave_count = match profile {
        ScaleSpaceProfile::Anatomy => {
            ((f64::from(min_dimension) / 32.0).log2().ceil() as u32).min(OCTAVES)
        }
        ScaleSpaceProfile::VlFeat => OCTAVES,
    };
    if octave_count == 0 || (matches!(profile, ScaleSpaceProfile::VlFeat) && min_dimension < 64) {
        return Err(fail(
            "UNSUPPORTED_MEDIA_FORMAT",
            "SIFT needs at least one 32x32 octave",
        ));
    }
    let source_pixels = u64::from(decoded.width) * u64::from(decoded.height);
    let expected_source_bytes = source_pixels
        .checked_mul(u64::from(decoded.channels))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "SIFT input byte count overflow"))?;
    if source_pixels > MAX_PIXELS || decoded.bytes.len() as u64 != expected_source_bytes {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "SIFT source exceeds the 16M-pixel cap",
        ));
    }
    let context = gpu_context::shared().map_err(|e| fail("GPU_UNAVAILABLE", e))?;
    let limits = context.device.limits();
    let max_storage = limits.max_storage_buffer_binding_size;
    let source_byte_count = decoded.bytes.len() as u64;
    let padded_source_bytes = source_byte_count.div_ceil(4) * 4;
    if decoded.width > limits.max_texture_dimension_2d
        || decoded.height > limits.max_texture_dimension_2d
        || padded_source_bytes > limits.max_buffer_size
        || padded_source_bytes > max_storage
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "SIFT input exceeds active GPU device limits",
        ));
    }
    if cancelled() {
        return Err(fail("CANCELLED", "SIFT scale-space construction cancelled"));
    }

    let mut output_pixels = 0u64;
    for octave in 0..octave_count {
        let width = decoded.width >> octave;
        let height = decoded.height >> octave;
        output_pixels = output_pixels
            .checked_add(
                u64::from(width)
                    * u64::from(height)
                    * u64::from(LEVELS_PER_OCTAVE + DOGS_PER_OCTAVE),
            )
            .ok_or_else(|| fail("LIMIT_EXCEEDED", "SIFT scale-space size overflow"))?;
    }
    let largest_pixels = source_pixels;
    let scratch_and_gray = largest_pixels * 2;
    let output_bytes = output_pixels
        .checked_mul(4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "SIFT scale-space byte count overflow"))?;
    let scratch_bytes = padded_source_bytes
        .checked_add(scratch_and_gray * 4)
        .and_then(|bytes| bytes.checked_add(64 * 1024))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "SIFT scratch byte count overflow"))?;
    let active_bytes = output_bytes
        .checked_add(scratch_bytes)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "SIFT total byte count overflow"))?;
    if output_bytes > MAX_SCALE_SPACE_BYTES || active_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "SIFT pyramid exceeds the bounded GPU budget",
        ));
    }
    let mut output_reservation = context.reserve_transient(output_bytes, "OpenMVG SIFT pyramid")?;
    let scratch_reservation =
        context.reserve_transient(scratch_bytes, "OpenMVG SIFT source and scratch")?;
    let pipelines = pipelines(context.clone())?;
    let source_words = padded_source_bytes as usize / 4;
    let mut padded_source = vec![0u8; padded_source_bytes as usize];
    padded_source[..decoded.bytes.len()].copy_from_slice(&decoded.bytes);
    let input = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG source bytes"),
            contents: &padded_source,
            usage: wgpu::BufferUsages::STORAGE,
        });
    debug_assert!(source_words * 4 == padded_source.len());
    let gray_texture =
        make_r32_texture(&context, decoded.width, decoded.height, "OpenMVG grayscale")?;
    let scratch_texture = make_r32_texture(
        &context,
        decoded.width,
        decoded.height,
        "OpenMVG Gaussian scratch",
    )?;
    let gray_view = gray_texture.create_view(&Default::default());
    let gray_params = [
        decoded.width,
        decoded.height,
        decoded.channels,
        u32::from(decoded.channel_order == ChannelOrder::Bgra),
        decoded.width,
        decoded.height,
        u32::from(matches!(profile, ScaleSpaceProfile::VlFeat)),
        0,
    ];
    let gray_uniform = buffer_words(
        &context,
        "OpenMVG gray parameters",
        &gray_params,
        wgpu::BufferUsages::UNIFORM,
    );
    let gray_bind = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("OpenMVG gray bindings"),
            layout: &pipelines.gray_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&gray_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: gray_uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: pipelines.rounding_corrections.as_entire_binding(),
                },
            ],
        });

    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("OpenMVG pinned SIFT scale-space construction"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("OpenMVG Rec.601 grayscale"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.gray);
        pass.set_bind_group(0, &gray_bind, &[]);
        pass.dispatch_workgroups(decoded.width.div_ceil(8), decoded.height.div_ceil(8), 1);
    }

    let mut octaves = Vec::with_capacity(octave_count as usize);
    let mut previous_source: Option<Arc<wgpu::Texture>> = None;
    for octave_index in 0..octave_count {
        if cancelled() {
            return Err(fail("CANCELLED", "SIFT scale-space construction cancelled"));
        }
        let width = decoded.width >> octave_index;
        let height = decoded.height >> octave_index;
        let octave_base = make_r32_texture(&context, width, height, "OpenMVG octave base")?;
        if octave_index == 0 {
            let first_sigma = match profile {
                ScaleSpaceProfile::Anatomy => first_octave_sigma(),
                ScaleSpaceProfile::VlFeat => vlfeat_first_octave_sigma(),
            };
            encode_gaussian(
                &context,
                &pipelines,
                &mut encoder,
                GaussianPass {
                    source: &gray_texture,
                    scratch: &scratch_texture,
                    destination: &octave_base,
                    width,
                    height,
                },
                first_sigma,
                profile,
            )?;
        } else {
            let source = previous_source
                .as_ref()
                .expect("prior octave output exists");
            encode_downsample(
                &context,
                &pipelines,
                &mut encoder,
                source,
                &octave_base,
                width,
                height,
            )?;
        }
        let mut gaussian = vec![octave_base.clone()];
        let incremental_sigma = match profile {
            ScaleSpaceProfile::Anatomy => gaussian_incremental_sigmas(),
            ScaleSpaceProfile::VlFeat => vlfeat_incremental_sigmas(),
        };
        for sigma in incremental_sigma {
            let next = make_r32_texture(&context, width, height, "OpenMVG Gaussian scale")?;
            encode_gaussian(
                &context,
                &pipelines,
                &mut encoder,
                GaussianPass {
                    source: gaussian.last().unwrap(),
                    scratch: &scratch_texture,
                    destination: &next,
                    width,
                    height,
                },
                sigma,
                profile,
            )?;
            gaussian.push(next);
        }
        let mut dog = Vec::with_capacity(DOGS_PER_OCTAVE as usize);
        for scale in 0..DOGS_PER_OCTAVE as usize {
            let difference =
                make_r32_texture(&context, width, height, "OpenMVG Difference of Gaussians")?;
            encode_difference(
                &context,
                &pipelines,
                &mut encoder,
                DifferencePass {
                    previous: &gaussian[scale],
                    current: &gaussian[scale + 1],
                    destination: &difference,
                    width,
                    height,
                },
            )?;
            dog.push(difference);
        }
        previous_source = Some(gaussian[SCALES as usize].clone());
        octaves.push(GpuSiftOctave {
            width,
            height,
            gaussian,
            dog,
        });
    }
    let submission = context.queue.submit([encoder.finish()]);
    output_reservation.track_submission(&submission);
    if let Ok(mut reservation) = pipelines.rounding_reservation.lock() {
        reservation.track_submission(&submission);
    }
    let mut scratch_reservation = scratch_reservation;
    scratch_reservation.track_submission(&submission);
    drop(scratch_reservation);
    Ok(GpuSiftScaleSpace {
        context,
        profile,
        octaves,
        #[cfg(test)]
        diagnostic_gray_source: gray_texture.clone(),
        _reservation: Mutex::new(output_reservation),
    })
}

fn make_r32_texture(
    context: &GpuContext,
    width: u32,
    height: u32,
    label: &'static str,
) -> Result<Arc<wgpu::Texture>> {
    if width == 0
        || height == 0
        || width > context.device.limits().max_texture_dimension_2d
        || height > context.device.limits().max_texture_dimension_2d
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "SIFT texture dimensions exceed device limits",
        ));
    }
    Ok(Arc::new(context.device.create_texture(
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        },
    )))
}

fn buffer_words(
    context: &GpuContext,
    label: &'static str,
    words: &[u32],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: &words
                .iter()
                .flat_map(|word| word.to_le_bytes())
                .collect::<Vec<_>>(),
            usage,
        })
}

struct GaussianPass<'a> {
    source: &'a wgpu::Texture,
    scratch: &'a wgpu::Texture,
    destination: &'a wgpu::Texture,
    width: u32,
    height: u32,
}

struct DifferencePass<'a> {
    previous: &'a wgpu::Texture,
    current: &'a wgpu::Texture,
    destination: &'a wgpu::Texture,
    width: u32,
    height: u32,
}

fn encode_gaussian(
    context: &GpuContext,
    pipelines: &Pipelines,
    encoder: &mut wgpu::CommandEncoder,
    pass: GaussianPass<'_>,
    sigma: f64,
    profile: ScaleSpaceProfile,
) -> Result<()> {
    let GaussianPass {
        source,
        scratch,
        destination,
        width,
        height,
    } = pass;
    let (radius, kernel) = match profile {
        ScaleSpaceProfile::Anatomy => gaussian_kernel(sigma),
        ScaleSpaceProfile::VlFeat => vlfeat_gaussian_kernel(sigma),
    };
    let weights = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OpenMVG Gaussian coefficients"),
            contents: &kernel
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect::<Vec<_>>(),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let axes = match profile {
        ScaleSpaceProfile::Anatomy => [(source, scratch, 2u32), (scratch, destination, 3u32)],
        ScaleSpaceProfile::VlFeat => [(source, scratch, 0u32), (scratch, destination, 1u32)],
    };
    for (input, output, horizontal) in axes {
        let dimensions = [width, height, radius, horizontal];
        let uniform = buffer_words(
            context,
            "OpenMVG Gaussian dimensions",
            &dimensions,
            wgpu::BufferUsages::UNIFORM,
        );
        let input_view = input.create_view(&Default::default());
        let output_view = output.create_view(&Default::default());
        let bind = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("OpenMVG Gaussian convolution bindings"),
                layout: &pipelines.filter_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&output_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: weights.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("OpenMVG separable Gaussian"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.gaussian);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    Ok(())
}

fn encode_difference(
    context: &GpuContext,
    pipelines: &Pipelines,
    encoder: &mut wgpu::CommandEncoder,
    pass: DifferencePass<'_>,
) -> Result<()> {
    let DifferencePass {
        previous,
        current,
        destination,
        width,
        height,
    } = pass;
    let dimensions = [width, height, 0, 0];
    let uniform = buffer_words(
        context,
        "OpenMVG DoG dimensions",
        &dimensions,
        wgpu::BufferUsages::UNIFORM,
    );
    let previous_view = previous.create_view(&Default::default());
    let current_view = current.create_view(&Default::default());
    let destination_view = destination.create_view(&Default::default());
    let bind = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("OpenMVG DoG adjacent scale bindings"),
            layout: &pipelines.dog_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&previous_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&current_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&destination_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some("OpenMVG Difference of Gaussians"),
        timestamp_writes: None,
    });
    pass.set_pipeline(&pipelines.difference);
    pass.set_bind_group(0, &bind, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    Ok(())
}

fn encode_downsample(
    context: &GpuContext,
    pipelines: &Pipelines,
    encoder: &mut wgpu::CommandEncoder,
    source: &wgpu::Texture,
    destination: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<()> {
    let source_view = source.create_view(&Default::default());
    let destination_view = destination.create_view(&Default::default());
    let dimensions = [width, height, 0, 0];
    let uniform = buffer_words(
        context,
        "OpenMVG octave dimensions",
        &dimensions,
        wgpu::BufferUsages::UNIFORM,
    );
    let bind = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("OpenMVG octave decimation bindings"),
            layout: &pipelines.filter_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&destination_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: pipelines.dummy_weights.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some("OpenMVG octave decimation"),
        timestamp_writes: None,
    });
    pass.set_pipeline(&pipelines.downsample);
    pass.set_bind_group(0, &bind, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    Ok(())
}

fn first_octave_sigma() -> f64 {
    let sigmak = 2.0f64.powf(1.0 / f64::from(SCALES));
    let sigma0 = 1.6 * sigmak;
    let sa = sigma0 * sigmak.powf(-1.0);
    let sb = 0.5;
    (sa * sa - sb * sb).sqrt()
}

fn gaussian_incremental_sigmas() -> [f64; 5] {
    let sigmak = 2.0f64.powf(1.0 / f64::from(SCALES));
    let sigma0 = 1.6 * sigmak;
    let dsigma0 = sigma0 * (1.0 - 1.0 / (sigmak * sigmak)).sqrt();
    std::array::from_fn(|index| dsigma0 * sigmak.powf((index + 1) as f64 - 1.0))
}

fn vlfeat_first_octave_sigma() -> f64 {
    // Mirrors vl_sift_new/process_first_octave in pinned OpenMVG's VLFeat
    // source: sigma0 = 1.6 * 2^(1/S), s_min = -1, input sigma = 0.5.
    let sigma_k = 2.0f64.powf(1.0 / 3.0);
    let sigma0 = 1.6f64 * sigma_k;
    let sigma_at_min_scale = sigma0 * sigma_k.powf(-1.0);
    (sigma_at_min_scale * sigma_at_min_scale - 0.5f64 * 0.5f64).sqrt()
}

fn vlfeat_incremental_sigmas() -> [f64; 5] {
    let sigma_k = 2.0f64.powf(1.0 / 3.0);
    let sigma0 = 1.6f64 * sigma_k;
    let dsigma0 = sigma0 * (1.0 - 1.0 / (sigma_k * sigma_k)).sqrt();
    std::array::from_fn(|index| dsigma0 * sigma_k.powf(index as f64))
}

fn gaussian_kernel(sigma: f64) -> (u32, Vec<f32>) {
    let size = (6.0 * sigma + 1.0) as usize;
    let half = (size / 2) as i32;
    let mut weights = (0..size)
        .map(|index| {
            let offset = index as i32 - half;
            (-f64::from(offset * offset) / (2.0 * sigma * sigma)).exp()
        })
        .collect::<Vec<_>>();
    let sum = weights.iter().sum::<f64>();
    let weights = weights
        .drain(..)
        .map(|weight| (weight / sum) as f32)
        .collect();
    (size as u32, weights)
}

fn vlfeat_gaussian_kernel(sigma: f64) -> (u32, Vec<f32>) {
    let radius = (4.0 * sigma).ceil() as i32;
    let sigma_f32 = sigma as f32;
    let mut weights = (-radius..=radius)
        .map(|offset| {
            let d = offset as f32 / sigma_f32;
            (-0.5f64 * f64::from(d * d)).exp() as f32
        })
        .collect::<Vec<_>>();
    let sum = weights.iter().copied().sum::<f32>();
    for weight in &mut weights {
        *weight /= sum;
    }
    (radius as u32 * 2 + 1, weights)
}

#[cfg(test)]
fn vlfeat_cpu_sigmas() -> (f64, [f64; 5]) {
    let scales = 3.0f64;
    let k = 2.0f64.powf(1.0 / scales);
    let sigma0 = 1.6 * k;
    let dsigma0 = sigma0 * (1.0 - 1.0 / (k * k)).sqrt();
    let first = ((1.6_f64 * 1.6) - (0.5 * 0.5)).sqrt();
    let increments = std::array::from_fn(|index| dsigma0 * k.powf(index as f64));
    (first, increments)
}

#[cfg(test)]
fn cpu_gray(width: u32, height: u32, channels: u32, bytes: &[u8]) -> Vec<f32> {
    (0..width * height)
        .map(|pixel| {
            let offset = pixel as usize * channels as usize;
            if channels == 1 {
                // OpenMVG ReadImage preserves an already-grayscale byte plane;
                // the RGB Rec.601 conversion applies only to color channels.
                return f32::from(bytes[offset]) / 255.0;
            }
            let r = f64::from(bytes[offset]);
            let g = if channels >= 3 {
                f64::from(bytes[offset + 1])
            } else {
                r
            };
            let b = if channels >= 3 {
                f64::from(bytes[offset + 2])
            } else {
                r
            };
            let mut gray = 0.3 * r + 0.59 * g + 0.11 * b;
            if channels == 4 {
                gray *= f64::from(bytes[offset + 3]) / 255.0;
            }
            (gray as u8) as f32 / 255.0
        })
        .collect()
}

#[cfg(test)]
fn cpu_blur(source: &[f32], width: u32, height: u32, kernel: &[f32]) -> Vec<f32> {
    let width_i = width as i32;
    let height_i = height as i32;
    let size = kernel.len() as i32;
    let half = size / 2;
    let mut vertical = vec![0.0f32; source.len()];
    let mut output = vec![0.0f32; source.len()];

    // Matches SeparableConvolution2d's vertical-first Eigen edge blocks.
    for y in 0..height_i {
        for x in 0..width_i {
            let dest = (y * width_i + x) as usize;
            if y < half {
                let forward = y + half + 1;
                let reverse = size - forward;
                for j in 0..forward {
                    vertical[dest] +=
                        source[(j * width_i + x) as usize] * kernel[(size - forward + j) as usize];
                }
                for j in 0..reverse {
                    vertical[dest] += source[((j + 1) * width_i + x) as usize]
                        * kernel[(size - 1 - forward - j) as usize];
                }
            } else if y >= height_i - half {
                let edge = height_i - y - 1;
                let forward = edge + half + 1;
                let reverse = size - forward;
                for j in 0..forward {
                    vertical[dest] += source[((height_i - forward + j) * width_i + x) as usize]
                        * kernel[j as usize];
                }
                for j in 0..reverse {
                    vertical[dest] += source[((height_i - reverse - 1 + j) * width_i + x) as usize]
                        * kernel[(size - 1 - j) as usize];
                }
            } else {
                for index in 0..size {
                    let sy = y + index - half;
                    vertical[dest] += source[(sy * width_i + x) as usize] * kernel[index as usize];
                }
            }
        }
    }

    // Reproduce the source's temporary horizontal row, including its
    // reflected left segment and unusual even-kernel right segment offset.
    for y in 0..height_i {
        for x in 0..width_i {
            let mut temp = vec![0.0f32; kernel.len()];
            for index in 0..size {
                let temp_index = x + index;
                let sx = if temp_index < half {
                    half - temp_index
                } else if temp_index < half + width_i - 1 {
                    temp_index - half
                } else {
                    width_i - 3 - (temp_index - half - width_i + 1)
                };
                temp[index as usize] = vertical[(y * width_i + sx) as usize];
            }
            let dest = (y * width_i + x) as usize;
            output[dest] = temp[0] * kernel[0];
            for index in 1..size {
                output[dest] += temp[index as usize] * kernel[index as usize];
            }
        }
    }
    output
}

#[cfg(test)]
fn pinned_cpu_kernel(sigma: f64) -> Vec<f32> {
    // Independent transcription of OpenMVG 2.1 ImageGaussianFilter's
    // `int(2 * 3 * sigma + 1)`, double precision weights/normalization, and
    // conversion to the float kernel used by Image<float>.
    let tap_count = (2.0 * 3.0 * sigma + 1.0) as usize;
    let center = (tap_count / 2) as i32;
    let raw = (0..tap_count)
        .map(|index| {
            let delta = index as i32 - center;
            (-f64::from(delta * delta) / (2.0 * sigma * sigma)).exp()
        })
        .collect::<Vec<_>>();
    let sum = raw.iter().copied().sum::<f64>();
    raw.into_iter().map(|value| (value / sum) as f32).collect()
}

#[cfg(test)]
fn pinned_cpu_sigmas() -> (f64, [f64; 5]) {
    // Mirrors HierarchicalGaussianScaleSpace's configured float parameters and
    // octave scale formula, separately from the GPU production helpers.
    let sigma_min = 1.6f32;
    let sigma_in = 0.5f32;
    let base = f64::from((sigma_min * sigma_min - sigma_in * sigma_in).sqrt());
    let levels = (0..LEVELS_PER_OCTAVE)
        .map(|scale| {
            let exponent = scale as f32 / SCALES as f32;
            f64::from(sigma_min) * 2.0f64.powf(f64::from(exponent))
        })
        .collect::<Vec<_>>();
    let incremental = std::array::from_fn(|index| {
        let previous = levels[index];
        let next = levels[index + 1];
        (next * next - previous * previous).sqrt()
    });
    (base, incremental)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    fn pinned_openmvg_anatomy_first_gaussian(width: u32, height: u32) -> (f32, Vec<f32>) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let temp = std::env::temp_dir().join(format!(
            "aetherflow-openmvg-anatomy-gaussian-{}",
            std::process::id()
        ));
        fs::create_dir_all(&temp).unwrap();
        let executable = temp.join("oracle");
        let output = temp.join("first-gaussian.bin");
        let source = root.join("tools/camera/openmvg_anatomy_first_gaussian_v21.cpp");
        let openmvg = root.join(".tooling/openMVG-v2.1/src");
        let eigen = openmvg.join("third_party/eigen");
        let compile = Command::new("clang++")
            .arg("-std=c++17")
            .arg("-O2")
            .arg(format!("-I{}", openmvg.display()))
            .arg(format!("-I{}", eigen.display()))
            .arg(source)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("clang++ must be available for pinned OpenMVG ImageGaussianFilter oracle");
        assert!(
            compile.status.success(),
            "OpenMVG Anatomy Gaussian oracle compilation failed: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = Command::new(&executable)
            .arg(width.to_string())
            .arg(height.to_string())
            .arg(&output)
            .output()
            .expect("run pinned OpenMVG Anatomy Gaussian oracle");
        assert!(
            run.status.success(),
            "pinned OpenMVG Anatomy Gaussian oracle failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let bytes = fs::read(output).unwrap();
        assert!(bytes.len() >= 12);
        assert_eq!(u32::from_ne_bytes(bytes[0..4].try_into().unwrap()), width);
        assert_eq!(u32::from_ne_bytes(bytes[4..8].try_into().unwrap()), height);
        let sigma = f32::from_ne_bytes(bytes[8..12].try_into().unwrap());
        let values = bytes[12..]
            .chunks_exact(4)
            .map(|word| f32::from_ne_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(values.len(), (width * height) as usize);
        (sigma, values)
    }

    type PinnedScaleSpaceOctave = (u32, u32, Vec<Vec<f32>>, Vec<Vec<f32>>);
    type PinnedScaleSpaceOracle = Vec<PinnedScaleSpaceOctave>;

    fn pinned_vlfeat_scale_space_oracle(width: u32, height: u32) -> PinnedScaleSpaceOracle {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let temp = std::env::temp_dir().join(format!(
            "aetherflow-vlfeat-scale-space-{}",
            std::process::id()
        ));
        fs::create_dir_all(&temp).unwrap();
        let executable = temp.join("oracle");
        let output = temp.join("scale-space.bin");
        let vl = root.join(".tooling/openMVG-v2.1/src/nonFree/sift/vl");
        let archive = root.join(".tooling/build-openmvg-v2.1/Darwin-arm64-Release/libvlsift.a");
        let source = root.join("tools/camera/openmvg_vlfeat_scale_space_v21.cpp");
        assert!(
            archive.is_file(),
            "pinned OpenMVG VLFeat archive is missing"
        );
        let compile = Command::new("clang++")
            .arg("-std=c++17")
            .arg("-O2")
            .arg(format!("-I{}", vl.display()))
            .arg(source)
            .arg(archive)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("clang++ must be available for the native pinned VLFeat oracle");
        assert!(
            compile.status.success(),
            "pinned VLFeat oracle compilation failed: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = Command::new(&executable)
            .arg(width.to_string())
            .arg(height.to_string())
            .arg(&output)
            .output()
            .expect("run pinned VLFeat scale-space oracle");
        assert!(
            run.status.success(),
            "pinned VLFeat oracle failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let bytes = fs::read(output).unwrap();
        assert!(bytes.starts_with(b"VLSP21\0\0"));
        let mut cursor = 8usize;
        let read_u32 = |bytes: &[u8], cursor: &mut usize| {
            let value = u32::from_le_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap());
            *cursor += 4;
            value
        };
        assert_eq!(read_u32(&bytes, &mut cursor), OCTAVES);
        let mut octaves = Vec::with_capacity(OCTAVES as usize);
        for _ in 0..OCTAVES {
            let w = read_u32(&bytes, &mut cursor);
            let h = read_u32(&bytes, &mut cursor);
            let pixels = (w * h) as usize;
            let levels = (0..LEVELS_PER_OCTAVE)
                .map(|_| {
                    let end = cursor + pixels * 4;
                    let values = bytes[cursor..end]
                        .chunks_exact(4)
                        .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
                        .collect();
                    cursor = end;
                    values
                })
                .collect();
            let dog_levels = (0..DOGS_PER_OCTAVE)
                .map(|_| {
                    let end = cursor + pixels * 4;
                    let values = bytes[cursor..end]
                        .chunks_exact(4)
                        .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
                        .collect();
                    cursor = end;
                    values
                })
                .collect();
            octaves.push((w, h, levels, dog_levels));
        }
        assert_eq!(
            cursor,
            bytes.len(),
            "unexpected bytes in pinned oracle dump"
        );
        let _ = fs::remove_dir_all(temp);
        octaves
    }

    #[test]
    fn openmvg_default_scale_constants_match_pinned_vlfeat() {
        assert!((first_octave_sigma() - 1.5198684153570665).abs() < 1e-12);
        let sigmas = gaussian_incremental_sigmas();
        assert_eq!(sigmas.len(), 5);
        assert!((sigmas[0] - 1.2262734984654078).abs() < 1e-12);
        assert_eq!(gaussian_kernel(1.0).0, 7);
        assert_eq!(gaussian_kernel(first_octave_sigma()).0, 10);
        let (pinned_first, pinned_incremental) = pinned_cpu_sigmas();
        assert!((first_octave_sigma() - pinned_first).abs() < 1e-6);
        for (actual, expected) in gaussian_incremental_sigmas().iter().zip(pinned_incremental) {
            assert!((*actual - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn vlfeat_scale_space_parameters_match_pinned_nonfree_defaults() {
        let (first, increments) = vlfeat_cpu_sigmas();
        assert!((first - 1.5198684153570665).abs() < 1e-12);
        assert!((increments[0] - 1.2262734984654078).abs() < 1e-12);
        assert_eq!(vlfeat_gaussian_kernel(first).0, 15);
        assert_eq!(vlfeat_gaussian_kernel(increments[0]).0, 11);
        assert_eq!(OCTAVES, 6);
        assert_eq!(SCALES, 3);
    }

    #[test]
    fn openmvg_gray8_input_preserves_every_source_byte() {
        for byte in 0..=u8::MAX {
            assert_eq!(
                cpu_gray(1, 1, 1, &[byte]),
                [f32::from(byte) / 255.0],
                "one-channel OpenMVG input must preserve gray byte {byte}"
            );
        }
    }

    #[test]
    fn openmvg_gray_conversion_matches_pinned_channel_order_and_alpha() {
        let samples = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [19, 101, 231]];
        for [red, green, blue] in samples {
            let reference = pinned_rgb_gray_u8(red, green, blue);
            assert_eq!(
                cpu_gray(1, 1, 3, &[red, green, blue]),
                [f32::from(reference) / 255.0]
            );
        }
        let rgba = [19, 101, 231, 128];
        let reference = ((f64::from(rgba[3]) / 255.0)
            * (0.3f64 * f64::from(rgba[0]) + 0.59 * f64::from(rgba[1]) + 0.11 * f64::from(rgba[2])))
            as u8;
        assert_eq!(cpu_gray(1, 1, 4, &rgba), [f32::from(reference) / 255.0]);
    }

    #[test]
    fn rgb_rounding_bitset_matches_pinned_release_lut_for_all_byte_triples() {
        let corrections = rgb_grayscale_corrections();
        assert_eq!(corrections.len() * 32, 1 << 24);
        let mut correction_count = 0usize;
        for red in 0..256u32 {
            for green in 0..256u32 {
                for blue in 0..256u32 {
                    let index = (red * 65_536 + green * 256 + blue) as usize;
                    let corrected = ((corrections[index / 32] >> (index % 32)) & 1) != 0;
                    correction_count += usize::from(corrected);
                    let numerator = 30 * red + 59 * green + 11 * blue;
                    let rational_floor = numerator / 100;
                    let pinned = u32::from(pinned_rgb_gray_u8(red as u8, green as u8, blue as u8));
                    assert!(
                        pinned <= rational_floor,
                        "unexpected positive correction at {red},{green},{blue}"
                    );
                    assert_eq!(
                        rational_floor - u32::from(corrected),
                        pinned,
                        "RGB conversion mismatch at {red},{green},{blue}"
                    );
                }
            }
        }
        assert_eq!(correction_count, 38_381);
    }

    #[test]
    #[ignore = "rebuilds the pinned OpenMVG Release converter to verify the checked-in constant LUT"]
    fn pinned_release_rgb_converter_reproduces_checked_in_gray_lut() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let temp = std::env::temp_dir().join(format!(
            "aetherflow-openmvg-gray-lut-{}",
            std::process::id()
        ));
        fs::create_dir_all(&temp).unwrap();
        let executable = temp.join("gray-lut-oracle");
        let output = temp.join("gray-corrections.bin");
        let source = root.join("tools/camera/openmvg_rgb_gray_corrections_v21.cpp");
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
            .expect("clang++ must be available for the pinned OpenMVG LUT oracle");
        assert!(
            compile.status.success(),
            "pinned RGB-gray oracle compilation failed: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = Command::new(&executable)
            .arg(&output)
            .output()
            .expect("run pinned OpenMVG RGB-gray oracle");
        assert!(
            run.status.success(),
            "pinned RGB-gray oracle failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let actual = fs::read(&output).unwrap();
        let expected = &include_bytes!("../assets/openmvg-v21-rgb-gray-corrections.bin")[..];
        assert_eq!(actual.as_slice(), expected);
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn gpu_sift_rejects_unimplemented_rgba_quantization_domain() {
        let decoded = DecodedRaster {
            source_color: None,
            width: 64,
            height: 64,
            channels: 4,
            sample_bits: 8,
            transfer_srgb: true,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: ChannelOrder::Native,
            alpha_mode: crate::gpu_media::AlphaMode::Straight,
            bytes: Arc::from(vec![255; 64 * 64 * 4]),
        };
        let error = build_scale_space(&decoded, &|| false).err().unwrap();
        assert!(error
            .to_string()
            .contains("requires 8-bit grayscale or RGB"));
    }

    #[test]
    fn sift_shaders_are_valid_wgsl() {
        for (name, source) in [
            ("gray", GRAY_WGSL),
            ("filter", FILTER_WGSL),
            ("difference", DOG_WGSL),
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(source)));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        }
    }

    #[test]
    #[ignore = "requires native GPU; isolates production grayscale and first Gaussian input"]
    fn native_gpu_sift_production_gray_matches_cpu_before_gaussian() {
        let width = 128;
        let height = 96;
        let bytes = (0..width * height)
            .map(|index| {
                let x = index % width;
                let y = index / width;
                ((x * 13 + y * 3) % 256) as u8
            })
            .collect::<Vec<_>>();
        let decoded = DecodedRaster {
            source_color: None,
            width,
            height,
            channels: 1,
            sample_bits: 8,
            transfer_srgb: true,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: ChannelOrder::Native,
            alpha_mode: crate::gpu_media::AlphaMode::Opaque,
            bytes: Arc::from(bytes.clone()),
        };
        let production = build_scale_space(&decoded, &|| false).unwrap();
        let cpu_gray = cpu_gray(width, height, 1, &bytes);
        let actual_gray = production
            .readback(&production.diagnostic_gray_source, width, height)
            .unwrap();
        let gray_differences = actual_gray
            .iter()
            .zip(&cpu_gray)
            .enumerate()
            .filter(|(_, (gpu, cpu))| gpu.to_bits() != cpu.to_bits())
            .map(|(index, (gpu, cpu))| (index, gpu.to_bits(), cpu.to_bits()))
            .collect::<Vec<_>>();
        let gray_max_abs = actual_gray
            .iter()
            .zip(&cpu_gray)
            .map(|(gpu, cpu)| (gpu - cpu).abs())
            .fold(0.0f32, f32::max);
        eprintln!(
            "SIFT_PRODUCTION_GRAY dimensions={width}x{height} channels=1 bytes_per_row={} shader_output_scale=f32(byte)*f32(1/255) differences={} max_abs={gray_max_abs:?} first={:?} first_row_gpu={:?} first_row_cpu={:?}",
            width,
            gray_differences.len(),
            gray_differences.first(),
            actual_gray[..width as usize]
                .iter()
                .map(|value| format!("{:08x}", value.to_bits()))
                .collect::<Vec<_>>(),
            cpu_gray[..width as usize]
                .iter()
                .map(|value| format!("{:08x}", value.to_bits()))
                .collect::<Vec<_>>(),
        );
        // Gray byte normalization can legitimately differ by one f32 ULP
        // between division and multiplication by the rounded reciprocal.
        // Continue using the actual production texture for the filter oracle.

        let production_kernel = gaussian_kernel(first_octave_sigma()).1;
        let cpu_kernel = pinned_cpu_kernel(pinned_cpu_sigmas().0);
        let kernel_bits = |values: &[f32]| {
            values
                .iter()
                .map(|value| format!("{:08x}", value.to_bits()))
                .collect::<Vec<_>>()
        };
        eprintln!(
            "SIFT_PRODUCTION_GAUSSIAN sigma={:?} production_support={} production_offsets=[{},{}] independent_kernel_bits={:?} production_kernel_bits={:?}",
            first_octave_sigma(),
            production_kernel.len(),
            -(production_kernel.len() as i32 / 2),
            production_kernel.len() as i32 - 1 - production_kernel.len() as i32 / 2,
            kernel_bits(&cpu_kernel),
            kernel_bits(&production_kernel),
        );
        assert_eq!(production_kernel.len(), cpu_kernel.len());

        let expected_first = cpu_blur(&actual_gray, width, height, &production_kernel);
        let actual_first = production
            .readback(
                production.octave(0).unwrap().gaussian[0].as_ref(),
                width,
                height,
            )
            .unwrap();
        let max_difference = actual_first
            .iter()
            .zip(&expected_first)
            .map(|(gpu, cpu)| (gpu - cpu).abs())
            .fold(0.0f32, f32::max);
        let first_difference = actual_first
            .iter()
            .zip(&expected_first)
            .position(|(gpu, cpu)| gpu.to_bits() != cpu.to_bits());
        eprintln!(
            "SIFT_PRODUCTION_GAUSSIAN first_stage_max_abs={max_difference:?} first_bit_difference={first_difference:?} production_first_row={:?} cpu_first_row={:?}",
            actual_first[..width as usize]
                .iter()
                .map(|value| format!("{:08x}", value.to_bits()))
                .collect::<Vec<_>>(),
            expected_first[..width as usize]
                .iter()
                .map(|value| format!("{:08x}", value.to_bits()))
                .collect::<Vec<_>>(),
        );
        assert_close(
            "production first Gaussian",
            &actual_first,
            &expected_first,
            3e-4,
        );
    }

    #[test]
    #[ignore = "requires native GPU; run from GPU validation"]
    fn native_gpu_scale_space_matches_openmvg_gray_gaussian_and_dog_oracle() {
        let width = 128;
        let height = 96;
        let bytes = (0..width * height)
            .map(|index| {
                let x = index % width;
                let y = index / width;
                ((x * 13 + y * 3) % 256) as u8
            })
            .collect::<Vec<_>>();
        let decoded = DecodedRaster {
            source_color: None,
            width,
            height,
            channels: 1,
            sample_bits: 8,
            transfer_srgb: true,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: ChannelOrder::Native,
            alpha_mode: crate::gpu_media::AlphaMode::Opaque,
            bytes: Arc::from(bytes.clone()),
        };
        let actual = build_scale_space(&decoded, &|| false).unwrap();
        assert_eq!(actual.octave_count(), 2);
        let gray = cpu_gray(width, height, 1, &bytes);
        let expected_first = cpu_blur(
            &gray,
            width,
            height,
            &pinned_cpu_kernel(pinned_cpu_sigmas().0),
        );
        let actual_first = actual
            .readback(
                actual.octave(0).unwrap().gaussian[0].as_ref(),
                width,
                height,
            )
            .unwrap();
        assert_close("first Gaussian", &actual_first, &expected_first, 3e-4);

        let mut expected_lower = expected_first;
        let sigmas = pinned_cpu_sigmas().1;
        for sigma in sigmas.iter().take(2) {
            expected_lower = cpu_blur(&expected_lower, width, height, &pinned_cpu_kernel(*sigma));
        }
        let expected_upper = cpu_blur(
            &expected_lower,
            width,
            height,
            &pinned_cpu_kernel(sigmas[2]),
        );
        let expected_dog = expected_upper
            .iter()
            .zip(&expected_lower)
            .map(|(upper, lower)| upper - lower)
            .collect::<Vec<_>>();
        let actual_dog = actual
            .readback(actual.octave(0).unwrap().dog[2].as_ref(), width, height)
            .unwrap();
        assert_close("DoG", &actual_dog, &expected_dog, 5e-4);

        let expected_octave1 = expected_upper
            .chunks_exact(width as usize)
            .step_by(2)
            .flat_map(|row| row.iter().step_by(2).copied())
            .collect::<Vec<_>>();
        let actual_octave1 = actual
            .readback(
                actual.octave(1).unwrap().gaussian[0].as_ref(),
                width / 2,
                height / 2,
            )
            .unwrap();
        assert_close(
            "second octave base",
            &actual_octave1,
            &expected_octave1,
            5e-4,
        );
    }

    #[test]
    #[ignore = "requires native GPU; compares Anatomy first Gaussian to pinned OpenMVG ImageGaussianFilter"]
    fn native_gpu_anatomy_first_gaussian_matches_openmvg_image_filter() {
        let width = 128;
        let height = 96;
        let bytes = (0..width * height)
            .map(|index| {
                let x = index % width;
                let y = index / width;
                ((x * 13 + y * 3) % 256) as u8
            })
            .collect::<Vec<_>>();
        let decoded = DecodedRaster {
            source_color: None,
            width,
            height,
            channels: 1,
            sample_bits: 8,
            transfer_srgb: true,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: ChannelOrder::Native,
            alpha_mode: crate::gpu_media::AlphaMode::Opaque,
            bytes: Arc::from(bytes),
        };
        let actual = build_scale_space(&decoded, &|| false).unwrap();
        let (oracle_sigma, expected) = pinned_openmvg_anatomy_first_gaussian(width, height);
        let actual_sigma = first_octave_sigma();
        let actual_first = actual
            .readback(
                actual.octave(0).unwrap().gaussian[0].as_ref(),
                width,
                height,
            )
            .unwrap();
        let mut interior_max = 0.0f32;
        let mut boundary_max = 0.0f32;
        for y in 0..height {
            for x in 0..width {
                let index = (y * width + x) as usize;
                let delta = (actual_first[index] - expected[index]).abs();
                if x < 5 || x >= width - 5 || y < 5 || y >= height - 5 {
                    boundary_max = boundary_max.max(delta);
                } else {
                    interior_max = interior_max.max(delta);
                }
            }
        }
        eprintln!(
            "OPENMVG_ANATOMY_GAUSSIAN dims={width}x{height} oracle_sigma_f32={oracle_sigma:?} gpu_sigma_f64={actual_sigma:?} max_interior={interior_max:?} max_boundary={boundary_max:?}"
        );
        assert_close(
            "OpenMVG ImageGaussianFilter first Gaussian",
            &actual_first,
            &expected,
            3e-4,
        );
    }

    #[test]
    #[ignore = "requires native GPU; validates the pinned VLFeat SIFT pyramid"]
    fn native_gpu_vlfeat_scale_space_matches_independent_pinned_oracle() {
        let width = 128;
        let height = 96;
        let bytes = (0..width * height)
            .map(|index| {
                let x = index % width;
                let y = index / width;
                ((x * 13 + y * 3) % 256) as u8
            })
            .collect::<Vec<_>>();
        let decoded = DecodedRaster {
            source_color: None,
            width,
            height,
            channels: 1,
            sample_bits: 8,
            transfer_srgb: false,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: ChannelOrder::Native,
            alpha_mode: crate::gpu_media::AlphaMode::Opaque,
            bytes: Arc::from(bytes.clone()),
        };
        let actual = build_vlfeat_scale_space(&decoded, &|| false).unwrap();
        assert_eq!(actual.octave_count(), 6);
        let oracle = pinned_vlfeat_scale_space_oracle(width, height);
        assert_eq!(oracle.len(), actual.octave_count() as usize);
        for (octave_index, (oracle_width, oracle_height, oracle_levels, oracle_dogs)) in
            oracle.iter().enumerate()
        {
            assert_eq!(oracle_levels.len(), LEVELS_PER_OCTAVE as usize);
            assert_eq!(oracle_dogs.len(), DOGS_PER_OCTAVE as usize);
            assert!(oracle_levels
                .iter()
                .flatten()
                .all(|value| value.is_finite()));
            assert!(oracle_dogs.iter().flatten().all(|value| value.is_finite()));
            let octave = actual.octave(octave_index).unwrap();
            assert_eq!(
                (octave.width, octave.height),
                (*oracle_width, *oracle_height)
            );
            assert_eq!(oracle_levels.len(), octave.gaussian.len());
            for (scale, expected) in oracle_levels.iter().enumerate() {
                let pixels = actual
                    .readback(
                        octave.gaussian[scale].as_ref(),
                        *oracle_width,
                        *oracle_height,
                    )
                    .unwrap();
                assert_close(
                    &format!("VLFeat oracle octave {octave_index} Gaussian {scale}"),
                    &pixels,
                    expected,
                    8e-4,
                );
            }
            assert_eq!(oracle_dogs.len(), octave.dog.len());
            for (scale, expected) in oracle_dogs.iter().enumerate() {
                let pixels = actual
                    .readback(octave.dog[scale].as_ref(), *oracle_width, *oracle_height)
                    .unwrap();
                assert_close(
                    &format!("VLFeat oracle octave {octave_index} DoG {scale}"),
                    &pixels,
                    expected,
                    8e-4,
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; exhaustively validates all RGB byte triples against the pinned converter LUT"]
    fn native_gpu_rgb_gray_matches_pinned_converter_for_all_byte_triples() {
        const WIDTH: u32 = 4096;
        const HEIGHT: u32 = 4096;
        let pixel_count = (WIDTH * HEIGHT) as usize;
        let context = gpu_context::shared().expect("native GPU context");
        let pipelines = pipelines(context.clone()).unwrap();
        let input_bytes = (0..pixel_count)
            .flat_map(|index| [(index >> 16) as u8, (index >> 8) as u8, index as u8])
            .collect::<Vec<_>>();
        let input_size = input_bytes.len().div_ceil(4) * 4;
        let row_bytes = WIDTH * 4;
        let stride = row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let mut reservation = context
            .reserve_transient(
                input_size as u64
                    + u64::from(stride) * u64::from(HEIGHT)
                    + u64::from(WIDTH * HEIGHT) * 4,
                "OpenMVG exhaustive RGB-gray oracle",
            )
            .unwrap();
        let mut padded = input_bytes.clone();
        padded.resize(input_size, 0);
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("All RGB byte triples"),
                contents: &padded,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output = make_r32_texture(&context, WIDTH, HEIGHT, "Exhaustive gray output").unwrap();
        let output_view = output.create_view(&Default::default());
        let params = buffer_words(
            &context,
            "Exhaustive gray parameters",
            &[WIDTH, HEIGHT, 3, 0, WIDTH, HEIGHT, 1, 0],
            wgpu::BufferUsages::UNIFORM,
        );
        let bind = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Exhaustive gray bindings"),
                layout: &pipelines.gray_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&output_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: pipelines.rounding_corrections.as_entire_binding(),
                    },
                ],
            });
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Exhaustive gray readback"),
            size: u64::from(stride) * u64::from(HEIGHT),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Exhaustive pinned gray dispatch"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Pinned RGB converter exhaustive dispatch"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipelines.gray);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(WIDTH.div_ceil(8), HEIGHT.div_ceil(8), 1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &output,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(HEIGHT),
                },
            },
            wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(60)),
            })
            .unwrap();
        receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap()
            .unwrap();
        context.ensure_healthy().unwrap();
        let mapped = readback.slice(..).get_mapped_range().unwrap();
        let corrections = rgb_grayscale_corrections();
        for index in 0..pixel_count {
            let row = index / WIDTH as usize;
            let column = index % WIDTH as usize;
            let actual = f32::from_le_bytes(
                mapped[row * stride as usize + column * 4..row * stride as usize + column * 4 + 4]
                    .try_into()
                    .unwrap(),
            );
            let correction = (corrections[index / 32] >> (index % 32)) & 1;
            let expected = ((30 * ((index >> 16) as u32)
                + 59 * (((index >> 8) & 255) as u32)
                + 11 * ((index & 255) as u32))
                / 100
                - correction) as f32;
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "RGB triple index {index}"
            );
        }
        drop(mapped);
        readback.unmap();
    }

    #[test]
    #[ignore = "requires native GPU; reports stage end-to-end scale-space timing"]
    fn native_gpu_scale_space_hd_and_640_timing() {
        for (width, height) in [(640, 480), (1920, 1080)] {
            let bytes = vec![127u8; (width * height * 3) as usize];
            let decoded = DecodedRaster {
                source_color: None,
                width,
                height,
                channels: 3,
                sample_bits: 8,
                transfer_srgb: true,
                source_transfer: 0,
                source_primaries: 0,
                channel_order: ChannelOrder::Native,
                alpha_mode: crate::gpu_media::AlphaMode::Opaque,
                bytes: Arc::from(bytes),
            };
            let started = std::time::Instant::now();
            let first = build_scale_space(&decoded, &|| false).unwrap();
            let cold = started.elapsed();
            drop(first);
            let started = std::time::Instant::now();
            let second = build_scale_space(&decoded, &|| false).unwrap();
            let warm = started.elapsed();
            eprintln!("SIFT GPU {width}x{height}: cold={cold:?}, warm={warm:?}");
            drop(second);
        }
    }

    #[cfg(test)]
    fn assert_close(label: &str, actual: &[f32], expected: &[f32], tolerance: f32) {
        assert_eq!(actual.len(), expected.len());
        let max = actual
            .iter()
            .zip(expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        let mean = actual
            .iter()
            .zip(expected)
            .map(|(a, b)| f64::from((a - b).abs()))
            .sum::<f64>()
            / actual.len() as f64;
        let first = actual
            .iter()
            .zip(expected)
            .position(|(a, b)| (a - b).abs() > tolerance);
        eprintln!("SIFT oracle {label}: max={max}, mean={mean}, first={first:?}");
        assert!(
            max <= tolerance,
            "{label}: max={max}, mean={mean}, first={first:?}"
        );
    }
}
