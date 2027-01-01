//! GPU packing at final image-encoding boundaries.
//!
//! Color unpremultiplication, transfer encoding, compositing, and integer
//! quantization stay on the device. PNG/EXR compression remains a CPU codec
//! operation over the returned tightly packed bytes.

use crate::{error, gpu_context::GpuContext, gpu_frame::GpuFrame, render::ImageRole, Result};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};
use std::time::Duration;
use wgpu::util::DeviceExt;

const MAX_PACKED_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputFormat {
    Rgba8,
    Rgba16,
    Float32,
}

impl OutputFormat {
    fn words_per_pixel(self) -> u64 {
        match self {
            Self::Rgba8 => 1,
            Self::Rgba16 => 2,
            Self::Float32 => 4,
        }
    }

    fn bytes_per_pixel(self) -> u32 {
        self.words_per_pixel() as u32 * 4
    }
}

/// Component byte order in the packed encoder buffer. RGBA8 is unaffected;
/// Float32 is always little-endian. Big-endian RGBA16 is ready for PNG's
/// network-order sample stream without a CPU byte-swap pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ByteOrder {
    LittleEndian,
    BigEndian,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferEncoding {
    Linear,
    Srgb,
    DisplayP3,
    Rec709,
    LinearP3,
    Linear2020,
}
impl TransferEncoding {
    fn code(self) -> u32 { match self {Self::Linear=>0,Self::Srgb=>1,Self::DisplayP3=>2,Self::Rec709=>3,Self::LinearP3=>4,Self::Linear2020=>5} }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    Straight,
    CompositeBackground([f32; 3]),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlphaZeroRgb {
    /// Match the existing export path: transparent pixels have zero RGB.
    Zero,
    /// Preserve the input premultiplied values when alpha is zero.
    PreservePremultiplied,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputOptions {
    pub format: OutputFormat,
    pub byte_order: ByteOrder,
    pub transfer: TransferEncoding,
    pub alpha: AlphaMode,
    pub alpha_zero_rgb: AlphaZeroRgb,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackedPixels {
    pub width: u32,
    pub height: u32,
    pub row_stride: u32,
    pub format: OutputFormat,
    pub byte_order: ByteOrder,
    pub role: ImageRole,
    pub hdr: bool,
    pub bytes: Vec<u8>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    width: u32,
    height: u32,
    format: u32,
    transfer: u32,
    role_color: u32,
    alpha_mode: u32,
    alpha_zero_rgb: u32,
    byte_order: u32,
    background: [f32; 4],
    tone: [f32;4],
}

impl Params {
    fn bytes(self) -> [u8; 64] {
        self.words()
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>()
            .try_into()
            .expect("GPU output ABI has fixed size")
    }

    fn words(self) -> [u32; 16] {
        [
            self.width,
            self.height,
            self.format,
            self.transfer,
            self.role_color,
            self.alpha_mode,
            self.alpha_zero_rgb,
            self.byte_order,
            self.background[0].to_bits(),
            self.background[1].to_bits(),
            self.background[2].to_bits(),
            self.background[3].to_bits(),
            self.tone[0].to_bits(),self.tone[1].to_bits(),self.tone[2].to_bits(),self.tone[3].to_bits(),
        ]
    }
}

const PACK_WGSL: &str = concat!(include_str!("color_finishing.wgsl"),r#"
struct Params {
    dimensions: vec4<u32>, // width, height, format, transfer
    controls: vec4<u32>, // is color, alpha mode, zero-alpha RGB policy, big-endian u16
    background: vec4<f32>,
    tone: vec4<f32>,
}
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> output_words: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read_write> status: array<atomic<u32>>;

fn finite(value: f32) -> bool {
    return (bitcast<u32>(value) & 0x7f800000u) != 0x7f800000u;
}

fn encode_srgb(value: f32) -> f32 {
    if value <= 0.0031308 { return value * 12.92; }
    return 1.055 * pow(value, 1.0 / 2.4) - 0.055;
}

fn quantize_unorm(value: f32, max_value: f32) -> u32 {
    return u32(floor(clamp(value, 0.0, 1.0) * max_value + 0.5));
}

@compute @workgroup_size(8, 8, 1)
fn pack(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.dimensions.x;
    let height = params.dimensions.y;
    if gid.x >= width || gid.y >= height { return; }
    let index = gid.y * width + gid.x;
    let pixel = textureLoad(source_image, vec2<i32>(gid.xy), 0);
    if !finite(pixel.r) || !finite(pixel.g) || !finite(pixel.b) || !finite(pixel.a)
        || pixel.a < 0.0 || pixel.a > 1.0 {
        atomicOr(&status[0], 1u);
        return;
    }
    var alpha = pixel.a;
    var rgb = vec3<f32>(0.0);
    if params.controls.y == 1u {
        rgb = pixel.rgb + params.background.rgb * (1.0 - clamp(alpha, 0.0, 1.0));
        alpha = 1.0;
    } else if pixel.a > 0.0 {
        // Preserve the established export convention for Color and data roles.
        rgb = pixel.rgb / pixel.a;
    } else if params.controls.z == 1u {
        rgb = pixel.rgb;
    }
    if params.controls.x == 1u {
        if params.dimensions.z!=2u && params.tone.z>0.0 {rgb=sdr_tone_rgb(rgb,params.tone);}
        let transfer = params.dimensions.w;
        if transfer == 2u || transfer == 4u { rgb = working_to_p3(rgb); }
        if transfer == 5u { rgb = working_to_2020(rgb); }
        if params.dimensions.z!=2u && params.tone.w>0.0{
            if transfer==2u{rgb=gamut_fit_p3(rgb);}
            else if transfer==1u||transfer==3u{rgb=gamut_fit_709(rgb);}
        }
        if transfer == 1u || transfer == 2u {
            rgb = vec3<f32>(encode_srgb(rgb.r), encode_srgb(rgb.g), encode_srgb(rgb.b));
        } else if transfer == 3u {
            rgb = vec3<f32>(encode_rec709(rgb.r), encode_rec709(rgb.g), encode_rec709(rgb.b));
        }
    }
    if !finite(rgb.r) || !finite(rgb.g) || !finite(rgb.b) || !finite(alpha)
        || alpha < 0.0 || alpha > 1.0 {
        atomicOr(&status[0], 1u);
        return;
    }
    let format = params.dimensions.z;
    if format == 0u {
        let r = quantize_unorm(rgb.r, 255.0);
        let g = quantize_unorm(rgb.g, 255.0);
        let b = quantize_unorm(rgb.b, 255.0);
        let a = quantize_unorm(alpha, 255.0);
        output_words[index] = r | (g << 8u) | (b << 16u) | (a << 24u);
    } else if format == 1u {
        let base = index * 2u;
        let r = quantize_unorm(rgb.r, 65535.0);
        let g = quantize_unorm(rgb.g, 65535.0);
        let b = quantize_unorm(rgb.b, 65535.0);
        let a = quantize_unorm(alpha, 65535.0);
        var rr = r;
        var gg = g;
        var bb = b;
        var aa = a;
        if params.controls.w == 1u {
            rr = ((r & 0xffu) << 8u) | (r >> 8u);
            gg = ((g & 0xffu) << 8u) | (g >> 8u);
            bb = ((b & 0xffu) << 8u) | (b >> 8u);
            aa = ((a & 0xffu) << 8u) | (a >> 8u);
        }
        output_words[base] = rr | (gg << 16u);
        output_words[base + 1u] = bb | (aa << 16u);
    } else {
        let base = index * 4u;
        output_words[base] = bitcast<u32>(rgb.r);
        output_words[base + 1u] = bitcast<u32>(rgb.g);
        output_words[base + 2u] = bitcast<u32>(rgb.b);
        output_words[base + 3u] = bitcast<u32>(alpha);
    }
}
"#);

struct PipelineSet {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

static PIPELINE: OnceLock<Mutex<Option<Arc<PipelineSet>>>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-output", &message.to_string())
}

fn pipeline(context: Arc<GpuContext>) -> Result<Arc<PipelineSet>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut guard = cache
        .lock()
        .map_err(|_| fail("GPU_OUTPUT_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(installed) = guard.as_ref() {
        if !Arc::ptr_eq(&installed.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "output pipeline belongs to another GPU context",
            ));
        }
        return Ok(installed.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_OUTPUT_ERROR", "shared pipeline lock poisoned"))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU final output pack layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                },
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GPU final output pack pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU final output pack WGSL"),
            source: wgpu::ShaderSource::Wgsl(PACK_WGSL.into()),
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU final output pack"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("pack"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    drop(_pipeline_guard);
    let installed = Arc::new(PipelineSet {
        context,
        layout,
        pipeline,
    });
    *guard = Some(installed.clone());
    Ok(installed)
}

/// Pack a resident frame for a CPU encoder or file boundary.
///
/// `row_stride` is tight. `byte_order` describes 16-bit channel samples;
/// RGBA8 is byte-order neutral and Float32 is always little-endian. The only
/// full-frame readback is this final encoded pixel buffer; the other mapped
/// value is a four-byte validation status.
pub fn pack_rgba(
    frame: &GpuFrame,
    options: OutputOptions,
    cancelled: &AtomicBool,
) -> Result<PackedPixels> {
    pack_rgba_with_tone(frame,options,crate::color_finishing::ToneMapping::default(),cancelled)
}
/// Opt-in SDR output look. Raw float and numerical roles deliberately bypass.
pub fn pack_rgba_with_tone(
    frame:&GpuFrame,options:OutputOptions,tone:crate::color_finishing::ToneMapping,cancelled:&AtomicBool
)->Result<PackedPixels>{
    if !tone.valid(){return Err(fail("INVALID_TONE_MAPPING","Invalid SDR exposure"));}
    let tone=if options.format==OutputFormat::Float32 || !frame.role().is_color(){crate::color_finishing::ToneMapping::default()}else{tone};
    if !tone.is_default() && options.alpha!=AlphaMode::Straight{
        return Err(fail("INVALID_TONE_MAPPING","SDR tone packing expects straight alpha; composite background at the proper presentation boundary"));
    }
    if cancelled.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "output packing was cancelled"));
    }
    if options.transfer.code() >= 2 {
        let linear = matches!(options.transfer, TransferEncoding::LinearP3 | TransferEncoding::Linear2020);
        if !frame.role().is_color() || linear != (options.format == OutputFormat::Float32) {
            return Err(fail("UNSUPPORTED_OUTPUT_PROFILE", "Profile packing requires Color data and compatible encoding"));
        }
    }

    if let AlphaMode::CompositeBackground(background) = options.alpha {
        if frame.role() != ImageRole::Color {
            return Err(fail(
                "INVALID_VALUE",
                "background compositing is only valid for Color frames",
            ));
        }
        if background.iter().any(|value| !value.is_finite()) {
            return Err(fail(
                "INVALID_VALUE",
                "background contains nonfinite values",
            ));
        }
    }
    if options.format == OutputFormat::Float32 && options.byte_order != ByteOrder::LittleEndian {
        return Err(fail(
            "INVALID_VALUE",
            "Float32 output requires little-endian bytes",
        ));
    }
    let context = frame.context();
    context
        .ensure_healthy()
        .map_err(|message| fail("GPU_DEVICE_ERROR", message))?;
    let pipeline = pipeline(context.clone())?;
    let pixel_count = u64::from(frame.width())
        .checked_mul(u64::from(frame.height()))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "pixel count overflow"))?;
    let byte_count = pixel_count
        .checked_mul(options.format.words_per_pixel() * 4)
        .filter(|bytes| *bytes <= MAX_PACKED_BYTES)
        .ok_or_else(|| {
            fail(
                "LIMIT_EXCEEDED",
                "packed output exceeds bounded transfer size",
            )
        })?;
    let storage_limit = context.device.limits().max_storage_buffer_binding_size;
    if byte_count > storage_limit {
        return Err(fail(
            "LIMIT_EXCEEDED",
            format!(
                "packed output ({byte_count} bytes) exceeds GPU storage binding limit ({storage_limit})"
            ),
        ));
    }
    let background = match options.alpha {
        AlphaMode::Straight => [0.0, 0.0, 0.0, 0.0],
        AlphaMode::CompositeBackground(rgb) => [rgb[0], rgb[1], rgb[2], 0.0],
    };
    let params = Params {
        width: frame.width(),
        height: frame.height(),
        format: match options.format {
            OutputFormat::Rgba8 => 0,
            OutputFormat::Rgba16 => 1,
            OutputFormat::Float32 => 2,
        },
        transfer: options.transfer.code(),
        role_color: u32::from(frame.role() == ImageRole::Color),
        alpha_mode: u32::from(matches!(options.alpha, AlphaMode::CompositeBackground(_))),
        alpha_zero_rgb: u32::from(options.alpha_zero_rgb == AlphaZeroRgb::PreservePremultiplied),
        byte_order: u32::from(options.byte_order == ByteOrder::BigEndian),
        background,
        tone:tone.uniform(),
    };
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU final packed RGBA pixels"),
        size: byte_count,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let status = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU final output validation status"),
            contents: &[0u8; 4],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU final output parameters"),
            contents: &params.bytes(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let source_view = frame.texture().create_view(&wgpu::TextureViewDescriptor {
        label: Some("GPU final output source view"),
        format: Some(wgpu::TextureFormat::Rgba32Float),
        dimension: Some(wgpu::TextureViewDimension::D2),
        usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
        aspect: wgpu::TextureAspect::All,
        base_mip_level: 0,
        mip_level_count: Some(1),
        base_array_layer: 0,
        array_layer_count: Some(1),
    });
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU final output pack bindings"),
            layout: &pipeline.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: status.as_entire_binding(),
                },
            ],
        });
    let output_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU final packed RGBA readback"),
        size: byte_count,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let status_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU final output status readback"),
        size: 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU final output conversion"),
        });
    let timestamp_token = context.compute_pass_timestamp_writes("output/pack-rgba");
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU final output conversion and quantization"),
            timestamp_writes,
        });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(frame.width().div_ceil(8), frame.height().div_ceil(8), 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &output_readback, 0, byte_count);
    encoder.copy_buffer_to_buffer(&status, 0, &status_readback, 0, 4);
    let submission = context.queue.submit([encoder.finish()]);
    let output_bytes = map_read(&context, &output_readback, submission.clone())?;
    let status_bytes = map_read(&context, &status_readback, submission)?;
    if u32::from_le_bytes(status_bytes[..4].try_into().unwrap()) != 0 {
        return Err(fail(
            "INVALID_IMAGE",
            "source frame contains nonfinite values",
        ));
    }
    if cancelled.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "output packing was cancelled"));
    }
    context
        .ensure_healthy()
        .map_err(|message| fail("GPU_DEVICE_ERROR", message))?;
    let row_stride = frame
        .width()
        .checked_mul(options.format.bytes_per_pixel())
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "output row stride overflow"))?;
    Ok(PackedPixels {
        width: frame.width(),
        height: frame.height(),
        row_stride,
        format: options.format,
        byte_order: options.byte_order,
        role: frame.role(),
        hdr: frame.hdr(),
        bytes: output_bytes,
    })
}

fn map_read(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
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
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    receiver
        .recv_timeout(Duration::from_secs(2))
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
    use crate::{document::Time, render::Image};

    #[test]
    fn builtin_pack_shader_is_valid_wgsl() {
        let module = wgpu::naga::front::wgsl::parse_str(PACK_WGSL)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(PACK_WGSL)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("GPU final output WGSL must pass Naga validation");
    }

    #[test]
    fn output_abi_packs_parameters_little_endian() {
        let params = Params {
            width: 3,
            height: 2,
            format: 1,
            transfer: 1,
            role_color: 1,
            alpha_mode: 1,
            alpha_zero_rgb: 0,
            byte_order: 0,
            background: [0.25, 0.5, 1.0, 0.0],
            tone:crate::color_finishing::ToneMapping::default().uniform(),
        };
        let words = params.bytes();
        assert_eq!(words.len(), 64);
        assert_eq!(
            &words[..16],
            &[3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]
        );
        assert_eq!(
            u32::from_le_bytes(words[32..36].try_into().unwrap()),
            0.25f32.to_bits()
        );
    }

    #[test]
    #[ignore = "requires a native GPU"]
    fn native_gpu_output_packing_matches_rgba8_rgba16_and_float_oracles() {
        let image = Image {
            role: ImageRole::Color,
            width: 3,
            height: 2,
            time: Time::new(3, 24).unwrap(),
            pixels: vec![
                [0.2, 0.1, 0.0, 0.0],
                [0.1, 0.2, 0.4, 0.5],
                [0.0, 0.25, 1.0, 1.0],
                [0.03, 0.06, 0.09, 0.3],
                [0.0, 0.0, 0.0, 0.0],
                [0.4, 0.2, 0.1, 0.8],
            ],
        };
        let frame = GpuFrame::upload_image(&image, 32, false).unwrap();
        let cancelled = AtomicBool::new(false);
        for (format, byte_order) in [
            (OutputFormat::Rgba8, ByteOrder::LittleEndian),
            (OutputFormat::Rgba16, ByteOrder::LittleEndian),
            (OutputFormat::Rgba16, ByteOrder::BigEndian),
        ] {
            let packed = pack_rgba(
                &frame,
                OutputOptions {
                    format,
                    byte_order,
                    transfer: TransferEncoding::Srgb,
                    alpha: AlphaMode::Straight,
                    alpha_zero_rgb: AlphaZeroRgb::Zero,
                },
                &cancelled,
            )
            .unwrap();
            assert_eq!((packed.width, packed.height), (3, 2));
            assert_eq!(packed.byte_order, byte_order);
            let bytes_per_component = if format == OutputFormat::Rgba8 { 1 } else { 2 };
            assert_eq!(packed.row_stride, 3 * 4 * bytes_per_component);
            for (pixel_index, source) in image.pixels.iter().enumerate() {
                let mut expected = if source[3] > 0.0 {
                    [
                        source[0] / source[3],
                        source[1] / source[3],
                        source[2] / source[3],
                        source[3],
                    ]
                } else {
                    [0.0; 4]
                };
                for component in &mut expected[..3] {
                    *component = if *component <= 0.0031308 {
                        *component * 12.92
                    } else {
                        1.055 * component.powf(1.0 / 2.4) - 0.055
                    };
                }
                if format == OutputFormat::Rgba8 {
                    for (channel, expected_value) in expected.iter().enumerate() {
                        let byte = (expected_value.clamp(0.0, 1.0) * 255.0).round() as u8;
                        assert_eq!(packed.bytes[pixel_index * 4 + channel], byte);
                    }
                } else {
                    for (channel, expected_value) in expected.iter().enumerate() {
                        let sample = packed.bytes
                            [pixel_index * 8 + channel * 2..pixel_index * 8 + channel * 2 + 2]
                            .try_into()
                            .unwrap();
                        let value = match byte_order {
                            ByteOrder::LittleEndian => u16::from_le_bytes(sample),
                            ByteOrder::BigEndian => u16::from_be_bytes(sample),
                        };
                        assert_eq!(
                            value,
                            (expected_value.clamp(0.0, 1.0) * 65535.0).round() as u16
                        );
                    }
                }
            }
        }
        let float = pack_rgba(
            &frame,
            OutputOptions {
                format: OutputFormat::Float32,
                byte_order: ByteOrder::LittleEndian,
                transfer: TransferEncoding::Linear,
                alpha: AlphaMode::Straight,
                alpha_zero_rgb: AlphaZeroRgb::Zero,
            },
            &cancelled,
        )
        .unwrap();
        assert_eq!(float.bytes.len(), 3 * 2 * 16);
        assert_eq!(
            f32::from_le_bytes(float.bytes[0..4].try_into().unwrap()),
            0.0,
            "transparent Color output follows the zero-RGB export policy"
        );
        let straight_red = f32::from_le_bytes(float.bytes[3 * 16..3 * 16 + 4].try_into().unwrap());
        assert!((straight_red - 0.1).abs() < 1.0e-6);

        let data_image = Image {
            role: ImageRole::Normal,
            width: 1,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.2, 0.4, 0.6, 0.5]],
        };
        let data_frame = GpuFrame::upload_image(&data_image, 32, false).unwrap();
        let data_output = pack_rgba(
            &data_frame,
            OutputOptions {
                format: OutputFormat::Float32,
                byte_order: ByteOrder::LittleEndian,
                transfer: TransferEncoding::Srgb,
                alpha: AlphaMode::Straight,
                alpha_zero_rgb: AlphaZeroRgb::Zero,
            },
            &cancelled,
        )
        .unwrap();
        let data_channels: [f32; 4] = std::array::from_fn(|channel| {
            f32::from_le_bytes(
                data_output.bytes[channel * 4..channel * 4 + 4]
                    .try_into()
                    .unwrap(),
            )
        });
        assert_eq!(data_channels, [0.4, 0.8, 1.2, 0.5]);

        let hdr_image = Image {
            role: ImageRole::Color,
            width: 1,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[-0.1, 0.2, 0.75, 0.5]],
        };
        let hdr_frame = GpuFrame::upload_image(&hdr_image, 32, true).unwrap();
        let hdr_float = pack_rgba(
            &hdr_frame,
            OutputOptions {
                format: OutputFormat::Float32,
                byte_order: ByteOrder::LittleEndian,
                transfer: TransferEncoding::Linear,
                alpha: AlphaMode::Straight,
                alpha_zero_rgb: AlphaZeroRgb::Zero,
            },
            &cancelled,
        )
        .unwrap();
        let hdr_channels: [f32; 4] = std::array::from_fn(|channel| {
            f32::from_le_bytes(
                hdr_float.bytes[channel * 4..channel * 4 + 4]
                    .try_into()
                    .unwrap(),
            )
        });
        assert_eq!(hdr_channels, [-0.2, 0.4, 1.5, 0.5]);
        let flattened = pack_rgba(
            &hdr_frame,
            OutputOptions {
                format: OutputFormat::Float32,
                byte_order: ByteOrder::LittleEndian,
                transfer: TransferEncoding::Linear,
                alpha: AlphaMode::CompositeBackground([0.2, 0.4, 0.6]),
                alpha_zero_rgb: AlphaZeroRgb::Zero,
            },
            &cancelled,
        )
        .unwrap();
        let flattened_channels: [f32; 4] = std::array::from_fn(|channel| {
            f32::from_le_bytes(
                flattened.bytes[channel * 4..channel * 4 + 4]
                    .try_into()
                    .unwrap(),
            )
        });
        assert_eq!(flattened_channels, [0.0, 0.4, 1.05, 1.0]);

        let invalid_alpha = Image {
            role: ImageRole::Color,
            width: 1,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.1, 0.1, 1.01]],
        };
        let invalid_frame = GpuFrame::upload_image(&invalid_alpha, 32, false).unwrap();
        let error = pack_rgba(
            &invalid_frame,
            OutputOptions {
                format: OutputFormat::Rgba8,
                byte_order: ByteOrder::LittleEndian,
                transfer: TransferEncoding::Srgb,
                alpha: AlphaMode::Straight,
                alpha_zero_rgb: AlphaZeroRgb::Zero,
            },
            &cancelled,
        )
        .unwrap_err();
        assert_eq!(error.code, "INVALID_IMAGE");
    }
}
