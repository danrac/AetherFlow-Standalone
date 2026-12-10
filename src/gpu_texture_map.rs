//! GPU-resident derivation for image-node texture maps.
//!
//! Input pixels stay on the shared device; the resulting map is a data-role
//! frame that downstream material consumers can sample without a CPU roundtrip.

use crate::{
    error,
    gpu_context::GpuContext,
    gpu_frame::{create_frame_texture, GpuFrame},
    render::ImageRole,
    texture_maps::{self, Settings},
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const MAX_FRAME_BYTES: u64 = 512 * 1024 * 1024;

const SHADER: &str = r#"
struct Params {
  width: u32,
  height: u32,
  port: u32,
  invert: u32,
  normal_strength: f32,
  roughness: f32,
  variation: f32,
  height_amount: f32,
  metallic: f32,
  occlusion: f32,
  pad0: f32,
  pad1: f32,
}
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn height_at(x: u32, y: u32) -> f32 {
  let p = textureLoad(source, vec2<i32>(i32(x), i32(y)), 0);
  var luminance = 0.0;
  if p.a > 0.0 {
    luminance = dot(p.rgb / p.a, vec3<f32>(0.2126, 0.7152, 0.0722));
    luminance = clamp(luminance, 0.0, 1.0);
    if params.invert != 0u { luminance = 1.0 - luminance; }
  }
  return clamp(0.5 + (luminance - 0.5) * (0.25 + params.height_amount * 1.75), 0.0, 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  if gid.x >= params.width || gid.y >= params.height { return; }
  let x = gid.x;
  let y = gid.y;
  let i = vec2<i32>(gid.xy);
  let source_pixel = textureLoad(source, i, 0);
  var luminance = 0.0;
  if source_pixel.a > 0.0 {
    luminance = dot(source_pixel.rgb / source_pixel.a, vec3<f32>(0.2126, 0.7152, 0.0722));
    luminance = clamp(luminance, 0.0, 1.0);
    if params.invert != 0u { luminance = 1.0 - luminance; }
  }
  let current_height = clamp(0.5 + (luminance - 0.5) * (0.25 + params.height_amount * 1.75), 0.0, 1.0);

  var rgb = vec3<f32>(current_height);
  if params.port == 0u {
    let left = x - select(0u, 1u, x > 0u);
    let right = min(x + 1u, params.width - 1u);
    let top = y - select(0u, 1u, y > 0u);
    let bottom = min(y + 1u, params.height - 1u);
    let dx = f32(right - left);
    let dy = f32(bottom - top);
    let nx = -(height_at(right, y) - height_at(left, y)) / dx * params.normal_strength;
    let ny = (height_at(x, bottom) - height_at(x, top)) / dy * params.normal_strength;
    let n = normalize(vec3<f32>(nx, ny, 1.0));
    rgb = n * 0.5 + vec3<f32>(0.5);
  } else if params.port == 1u {
    rgb = vec3<f32>(clamp(params.roughness + (0.5 - luminance) * params.variation, 0.0, 1.0));
  } else if params.port == 2u {
    rgb = vec3<f32>(params.metallic);
  } else if params.port == 3u {
    rgb = vec3<f32>(current_height);
  } else {
    var sum = 0.0;
    var count = 0.0;
    for (var yy = i32(y) - 1; yy <= i32(y) + 1; yy += 1) {
      if yy < 0 || yy >= i32(params.height) { continue; }
      for (var xx = i32(x) - 1; xx <= i32(x) + 1; xx += 1) {
        if xx < 0 || xx >= i32(params.width) { continue; }
        sum += height_at(u32(xx), u32(yy));
        count += 1.0;
      }
    }
    rgb = vec3<f32>(1.0 - clamp(max(sum / count - current_height, 0.0) * params.occlusion * 8.0, 0.0, 1.0));
  }
  textureStore(destination, i, vec4<f32>(rgb, 1.0));
}
"#;

static PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-texture-map", &message.to_string())
}

fn pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .map_err(|_| fail("GPU_TEXTURE_MAP_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_TEXTURE_MAP_ERROR", "shared pipeline lock poisoned"))?;
    if let Some(pipeline) = cache.as_ref() {
        return Ok(pipeline.clone());
    }
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let bgl = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("resident texture-map ABI"),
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
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(48),
                    },
                    count: None,
                },
            ],
        });
    let layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("resident texture-map pipeline layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("resident texture-map shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
    let created = Arc::new(context.device.create_compute_pipeline(
        &wgpu::ComputePipelineDescriptor {
            label: Some("resident texture-map pipeline"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        },
    ));
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    *cache = Some(created.clone());
    Ok(created)
}

/// Derive one material map from a resident color image without CPU pixel access.
pub fn derive(
    input: &GpuFrame,
    settings: &Settings,
    port: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let Some(port_index) = texture_maps::PORTS
        .iter()
        .position(|candidate| *candidate == port)
    else {
        return Err(fail("INVALID_VALUE", "unknown texture-map port"));
    };
    let width = input.width();
    let height = input.height();
    let bytes = (width as u64)
        .checked_mul(height as u64)
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "frame size overflow"))?;
    if !settings.valid()
        || input.role() != ImageRole::Color
        || width < 2
        || height < 2
        || bytes > MAX_FRAME_BYTES
    {
        return Err(fail(
            "INVALID_VALUE",
            "requires a bounded color frame at least 2 by 2 and valid settings",
        ));
    }
    if cancelled() {
        return Err(fail("RENDER_SUPERSEDED", "render canceled"));
    }
    let context = input.context();
    let pipeline = pipeline(&context)?;
    let output = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "resident texture map",
    ));
    let source_view = input.texture().create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let params = [width, height, port_index as u32, u32::from(settings.invert)]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .chain((settings.normal_strength as f32).to_le_bytes())
        .chain((settings.roughness as f32).to_le_bytes())
        .chain((settings.variation as f32).to_le_bytes())
        .chain((settings.height as f32).to_le_bytes())
        .chain((settings.metallic as f32).to_le_bytes())
        .chain((settings.occlusion as f32).to_le_bytes())
        .chain(0.0f32.to_le_bytes())
        .chain(0.0f32.to_le_bytes())
        .collect::<Vec<_>>();
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("resident texture-map parameters"),
            contents: &params,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resident texture-map bind group"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("resident texture-map dispatch"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("resident texture-map dispatch"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    context.queue.submit([encoder.finish()]);
    if cancelled() {
        return Err(fail("RENDER_SUPERSEDED", "render canceled"));
    }
    let role = match port_index {
        0 => ImageRole::Normal,
        1 => ImageRole::Roughness,
        2 => ImageRole::Metallic,
        3 => ImageRole::Height,
        _ => ImageRole::Occlusion,
    };
    GpuFrame::from_texture(
        context,
        output,
        width,
        height,
        input.time(),
        role,
        input.depth(),
        input.hdr(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Image;

    #[test]
    fn texture_map_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(SHADER)
            .unwrap_or_else(|error| panic!("texture-map WGSL parse failed: {error}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("texture-map WGSL validation failed: {error}"));
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn resident_texture_maps_match_cpu_reference_for_all_ports() {
        let image = Image {
            role: ImageRole::Color,
            width: 4,
            height: 3,
            time: crate::document::Time::new(3, 2).unwrap(),
            pixels: (0..12)
                .map(|index| {
                    let x = (index % 4) as f32;
                    let y = (index / 4) as f32;
                    let alpha = if index == 5 { 0.0 } else { 0.75 };
                    [
                        x / 5.0 * alpha,
                        y / 4.0 * alpha,
                        (x + y) / 9.0 * alpha,
                        alpha,
                    ]
                })
                .collect(),
        };
        let settings = Settings {
            normal_strength: 2.3,
            roughness: 0.4,
            variation: 0.35,
            height: 0.72,
            metallic: 0.61,
            occlusion: 0.45,
            invert: true,
        };
        let input = GpuFrame::upload_image(&image, 32, true).unwrap();
        for port in texture_maps::PORTS {
            let actual = derive(&input, &settings, port, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            let expected = texture_maps::derive(&image, &settings, port).unwrap();
            assert_eq!(actual.role, expected.role, "port {port}");
            assert_eq!(
                (actual.width, actual.height, actual.time),
                (4, 3, image.time)
            );
            for (pixel_index, (actual, expected)) in
                actual.pixels.iter().zip(&expected.pixels).enumerate()
            {
                for channel in 0..4 {
                    assert!(
                        (actual[channel] - expected[channel]).abs() <= 2.0e-5,
                        "port {port}, pixel {pixel_index}, channel {channel}: GPU {} != CPU {}",
                        actual[channel],
                        expected[channel]
                    );
                }
            }
        }
    }
}
