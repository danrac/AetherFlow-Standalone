//! Resident resampling for preview render targets.
//!
//! This keeps processing frames linear and premultiplied while moving a graph
//! branch to its requested pixel extent. Display conversion stays at the
//! presentation boundary.

use crate::{
    error,
    gpu_context::GpuContext,
    gpu_frame::{create_frame_texture, GpuFrame},
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const BOX_RESAMPLE_WGSL: &str = r#"
struct Params { source: vec2<u32>, target_size: vec2<u32> }
@group(0) @binding(0) var input_frame: texture_2d<f32>;
@group(0) @binding(1) var output_frame: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.target_size.x || gid.y >= params.target_size.y { return; }
    let scale = vec2<f32>(params.source) / vec2<f32>(params.target_size);
    let begin = vec2<f32>(gid.xy) * scale;
    let end = vec2<f32>(gid.xy + vec2<u32>(1u)) * scale;
    let first = vec2<i32>(floor(begin));
    let after = vec2<i32>(ceil(end));
    var sum = vec4<f32>(0.0);
    var total = 0.0;
    for (var y = first.y; y < after.y; y += 1) {
        let overlap_y = max(0.0, min(end.y, f32(y + 1)) - max(begin.y, f32(y)));
        for (var x = first.x; x < after.x; x += 1) {
            let overlap_x = max(0.0, min(end.x, f32(x + 1)) - max(begin.x, f32(x)));
            let weight = overlap_x * overlap_y;
            if weight > 0.0 {
                sum += textureLoad(input_frame, vec2<i32>(x, y), 0) * weight;
                total += weight;
            }
        }
    }
    textureStore(output_frame, vec2<i32>(gid.xy), sum / max(total, 1e-20));
}
"#;

struct Pipeline {
    device_id: usize,
    pipeline: wgpu::ComputePipeline,
}

static PIPELINE: OnceLock<Mutex<Option<Pipeline>>> = OnceLock::new();
#[cfg(test)]
static LAST_DISPATCH: Mutex<[u32; 2]> = Mutex::new([0, 0]);

fn pipeline(context: &GpuContext) -> Result<std::sync::Arc<wgpu::ComputePipeline>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut cache = cache.lock().map_err(|_| {
        error(
            "GPU_UNAVAILABLE",
            "gpu-resample",
            "pipeline cache lock poisoned",
        )
    })?;
    let device_id = Arc::as_ptr(&context.device) as usize;
    if let Some(pipeline) = cache
        .as_ref()
        .filter(|pipeline| pipeline.device_id == device_id)
    {
        return Ok(Arc::new(pipeline.pipeline.clone()));
    }
    let _lock = context
        .pipeline_lock
        .lock()
        .map_err(|_| error("GPU_UNAVAILABLE", "gpu-resample", "pipeline lock poisoned"))?;
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Linear preview box resampler"),
            source: wgpu::ShaderSource::Wgsl(BOX_RESAMPLE_WGSL.into()),
        });
    let bind_group_layout =
        context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Linear preview box resampler ABI"),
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
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
    let layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Linear preview box resampler pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Linear preview box resampler"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let pipeline = Arc::new(pipeline);
    *cache = Some(Pipeline {
        device_id,
        pipeline: (*pipeline).clone(),
    });
    Ok(pipeline)
}

/// Area-average a resident linear premultiplied frame to a smaller extent.
pub(crate) fn resize_box(
    source: &GpuFrame,
    width: u32,
    height: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if width == source.width() && height == source.height() {
        return Ok(source.clone());
    }
    let context = source.context();
    let limits = context.device.limits();
    let bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-resample", "output size overflow"))?;
    if width == 0
        || height == 0
        || width > source.width()
        || height > source.height()
        || width > limits.max_texture_dimension_2d
        || height > limits.max_texture_dimension_2d
        || width.div_ceil(8) > limits.max_compute_workgroups_per_dimension
        || height.div_ceil(8) > limits.max_compute_workgroups_per_dimension
    {
        return Err(error(
            "INVALID_VALUE",
            "gpu-resample",
            "invalid preview extent",
        ));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-resample",
            "render canceled",
        ));
    }
    let mut reservation = context.reserve_transient(bytes, "preview resample output")?;
    let output = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "Preview resample output",
    ));
    let pipeline = pipeline(&context)?;
    let uniform = [source.width(), source.height(), width, height]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let uniform_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Preview resample dimensions"),
            contents: &uniform,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let source_view = source.texture().create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Preview resample bindings"),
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
                    resource: uniform_buffer.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Preview resample encoder"),
        });
    let timestamp_token = context.compute_pass_timestamp_writes("preview/resample");
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Preview resample dispatch"),
            timestamp_writes,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    #[cfg(test)]
    if let Ok(mut extent) = LAST_DISPATCH.lock() {
        *extent = [width, height];
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-resample",
            "render canceled",
        ));
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-resample", &message))?;
    GpuFrame::from_texture(
        context,
        output,
        width,
        height,
        source.time(),
        source.role(),
        source.depth(),
        source.hdr(),
    )
}

#[cfg(test)]
pub(crate) fn last_dispatch_extent() -> [u32; 2] {
    LAST_DISPATCH.lock().map(|value| *value).unwrap_or([0, 0])
}

#[cfg(test)]
pub(crate) fn clear_last_dispatch_extent() {
    if let Ok(mut extent) = LAST_DISPATCH.lock() {
        *extent = [0, 0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::Time,
        render::{Image, ImageRole},
    };

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn resident_float_resample_preserves_metadata_and_matches_area_integral() {
        let time = Time::new(7, 3).unwrap();
        let pixels = vec![
            [-0.25, 0.125, 2.0, 0.75],
            [0.5, -1.0, 4.0, 1.25],
            [3.0, 0.25, -2.0, 0.5],
            [1.0, 2.0, 0.125, 0.875],
            [-3.0, 0.5, 1.0, 1.5],
            [0.75, 8.0, -0.5, 0.25],
            [2.0, -0.75, 0.5, 1.0],
            [0.375, 1.25, 3.0, 0.625],
            [-1.5, 0.875, 0.25, 1.125],
        ];
        let image = Image {
            role: ImageRole::Color,
            width: 3,
            height: 3,
            time,
            pixels: pixels.clone(),
        };
        let source = GpuFrame::upload_image(&image, 32, true).unwrap();
        if let Ok(mut extent) = LAST_DISPATCH.lock() {
            *extent = [0, 0];
        }
        let cancelled = || true;
        assert_eq!(
            resize_box(&source, 2, 2, &cancelled).err().unwrap().code,
            "RENDER_SUPERSEDED"
        );
        assert_eq!(last_dispatch_extent(), [0, 0]);

        let output = resize_box(&source, 2, 2, &|| false).unwrap();
        assert_eq!([output.width(), output.height()], [2, 2]);
        assert_eq!(output.time(), time);
        assert_eq!(output.role(), ImageRole::Color);
        assert_eq!(output.depth(), 32);
        assert!(output.hdr());
        assert_eq!(last_dispatch_extent(), [2, 2]);
        let actual = output.readback_image().unwrap();
        for ty in 0..2 {
            for tx in 0..2 {
                let x0 = f64::from(tx) * 1.5;
                let x1 = f64::from(tx + 1) * 1.5;
                let y0 = f64::from(ty) * 1.5;
                let y1 = f64::from(ty + 1) * 1.5;
                let mut expected = [0.0_f64; 4];
                for sy in y0.floor() as u32..y1.ceil() as u32 {
                    for sx in x0.floor() as u32..x1.ceil() as u32 {
                        let wx = (x1.min(f64::from(sx + 1)) - x0.max(f64::from(sx))).max(0.0);
                        let wy = (y1.min(f64::from(sy + 1)) - y0.max(f64::from(sy))).max(0.0);
                        let weight = wx * wy / 2.25;
                        let sample = pixels[(sy * 3 + sx) as usize];
                        for channel in 0..4 {
                            expected[channel] += f64::from(sample[channel]) * weight;
                        }
                    }
                }
                let actual = actual.pixels[(ty * 2 + tx) as usize];
                for channel in 0..4 {
                    assert!(
                        (f64::from(actual[channel]) - expected[channel]).abs() < 2.0e-6,
                        "({tx},{ty}) channel {channel}: {} != {}",
                        actual[channel],
                        expected[channel]
                    );
                }
            }
        }
    }
}
