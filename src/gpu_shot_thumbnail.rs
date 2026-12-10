//! Resident ImageCrate `DynamicImage::thumbnail` adapter for encoded RGB8 video.
//!
//! This is the second stage after FFmpeg-compatible YUV scaling and RGB8
//! conversion. It intentionally does not use Lanczos or linear-light math.

use crate::{
    error,
    gpu_context::GpuContext,
    gpu_frame::{create_frame_texture, GpuFrame},
    render::ImageRole,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use wgpu::util::DeviceExt;

const THUMBNAIL_WGSL: &str = r#"
struct Params { source: vec4<u32>, destination: vec4<u32> }
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var target_image: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn source_code(x: i32, y: i32) -> vec4<u32> {
    let px = textureLoad(source_image,
        clamp(vec2<i32>(x, y), vec2<i32>(0), vec2<i32>(params.source.xy) - vec2<i32>(1)), 0);
    let rgb = vec3<u32>(floor(clamp(px.rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0 + vec3<f32>(0.5)));
    return vec4<u32>(rgb, 255u);
}

fn store_code(x: u32, y: u32, value: vec4<f32>) {
    textureStore(target_image, vec2<i32>(i32(x), i32(y)), vec4<f32>(value.rgb / 255.0, value.a / 255.0));
}

fn thumbnail_pixel(x: u32, y: u32) -> vec4<f32> {
    let sw = params.source.x;
    let sh = params.source.y;
    let dw = params.destination.x;
    let dh = params.destination.y;
    let xr = f32(sw) / f32(dw);
    let yr = f32(sh) / f32(dh);
    let leftf = f32(x) * xr;
    let rightf = leftf + xr;
    let bottomf = f32(y) * yr;
    let topf = bottomf + yr;
    let left = min(u32(ceil(leftf)), sw - 1u);
    let right = min(max(u32(ceil(rightf)), left), sw);
    let bottom = min(u32(ceil(bottomf)), sh - 1u);
    let top = min(max(u32(ceil(topf)), bottom), sh);
    if bottom != top && left != right {
        var sum = vec4<u32>(0u);
        for (var sy = bottom; sy < top; sy += 1u) {
            for (var sx = left; sx < right; sx += 1u) {
                sum += source_code(i32(sx), i32(sy));
            }
        }
        let n = (right - left) * (top - bottom);
        return vec4<f32>((sum + vec4<u32>(n / 2u)) / vec4<u32>(n));
    }
    if bottom != top {
        let fraction = (fract(leftf) + fract(rightf)) * 0.5;
        var a = vec4<u32>(0u);
        var b = vec4<u32>(0u);
        for (var sy = bottom; sy < top; sy += 1u) {
            a += source_code(i32(right - 1u), i32(sy));
            b += source_code(i32(right), i32(sy));
        }
        let rows = f32(top - bottom);
        let value = vec4<f32>(a) * ((1.0 - fraction) / rows) + vec4<f32>(b) * (fraction / rows);
        return floor(value);
    }
    if left != right {
        let fraction = (fract(topf) + fract(bottomf)) * 0.5;
        var a = vec4<u32>(0u);
        var b = vec4<u32>(0u);
        for (var sx = left; sx < right; sx += 1u) {
            a += source_code(i32(sx), i32(top - 1u));
            b += source_code(i32(sx), i32(top));
        }
        let columns = f32(right - left);
        let value = vec4<f32>(a) * ((1.0 - fraction) / columns) + vec4<f32>(b) * (fraction / columns);
        return floor(value);
    }
    let hfrac = (fract(leftf) + fract(rightf)) * 0.5;
    let vfrac = (fract(topf) + fract(bottomf)) * 0.5;
    let bl = vec4<f32>(source_code(i32(right) - 1, i32(top) - 1));
    let tl = vec4<f32>(source_code(i32(right) - 1, i32(top)));
    let br = vec4<f32>(source_code(i32(right), i32(top) - 1));
    let tr = vec4<f32>(source_code(i32(right), i32(top)));
    let fact_tr = vfrac * hfrac;
    let fact_tl = vfrac * (1.0 - hfrac);
    let fact_br = (1.0 - vfrac) * hfrac;
    let fact_bl = (1.0 - vfrac) * (1.0 - hfrac);
    return floor(fact_br * br + fact_tr * tr + fact_bl * bl + fact_tl * tl);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.destination.x || gid.y >= params.destination.y { return; }
    store_code(gid.x, gid.y, thumbnail_pixel(gid.x, gid.y));
}
"#;

struct ThumbnailRuntime {
    context: Weak<GpuContext>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

static THUMBNAIL_RUNTIME: OnceLock<Mutex<Option<ThumbnailRuntime>>> = OnceLock::new();

fn thumbnail_error(code: &str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-media.thumbnail", &message.to_string())
}

fn runtime(
    context: &Arc<GpuContext>,
) -> Result<std::sync::MutexGuard<'static, Option<ThumbnailRuntime>>> {
    let cache = THUMBNAIL_RUNTIME.get_or_init(Default::default);
    let mut guard = cache.lock().map_err(|_| {
        thumbnail_error(
            "GPU_PIPELINE_ERROR",
            "thumbnail pipeline cache lock poisoned",
        )
    })?;
    if guard.as_ref().is_some_and(|cached| {
        cached
            .context
            .upgrade()
            .is_some_and(|owner| Arc::ptr_eq(&owner, context))
    }) {
        return Ok(guard);
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| thumbnail_error("GPU_PIPELINE_ERROR", "GPU pipeline lock poisoned"))?;
    context
        .ensure_healthy()
        .map_err(|message| thumbnail_error("GPU_UNAVAILABLE", message))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Encoded RGB8 integer thumbnail ABI"),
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
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                    count: None,
                },
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Encoded RGB8 integer thumbnail layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ImageCrate encoded RGB8 thumbnail"),
            source: wgpu::ShaderSource::Wgsl(THUMBNAIL_WGSL.into()),
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ImageCrate encoded RGB8 thumbnail"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(problem) = pollster::block_on(scope.pop()) {
        return Err(thumbnail_error("GPU_PIPELINE_ERROR", problem));
    }
    *guard = Some(ThumbnailRuntime {
        context: Arc::downgrade(context),
        layout,
        pipeline,
    });
    Ok(guard)
}

/// Apply ImageCrate's 8-bit encoded-channel integer thumbnail directly from
/// a validated YUV420P conversion texture. No RGB pixels leave the GPU.
pub(crate) fn thumbnail_encoded_rgb8(
    source: crate::gpu_media::EncodedRgb8VideoFrame,
    target_width: u32,
    target_height: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let source = source.into_frame();
    if target_width == 0
        || target_height == 0
        || target_width > source.width()
        || target_height > source.height()
    {
        return Err(thumbnail_error(
            "INVALID_VALUE",
            "thumbnail dimensions must be nonzero and no larger than the source",
        ));
    }
    source.time().validated()?;
    if cancelled() {
        return Err(thumbnail_error(
            "CANCELLED",
            "thumbnail cancelled before dispatch",
        ));
    }
    if target_width == source.width() && target_height == source.height() {
        return Ok(source);
    }
    let context = source.context();
    context
        .ensure_healthy()
        .map_err(|message| thumbnail_error("GPU_UNAVAILABLE", message))?;
    let pixel_count = u64::from(target_width)
        .checked_mul(u64::from(target_height))
        .ok_or_else(|| thumbnail_error("LIMIT_EXCEEDED", "thumbnail size overflow"))?;
    let reservation_bytes = pixel_count
        .checked_mul(16)
        .and_then(|bytes| bytes.checked_add(32))
        .ok_or_else(|| thumbnail_error("LIMIT_EXCEEDED", "thumbnail reservation overflow"))?;
    let limits = context.device.limits();
    if target_width > limits.max_texture_dimension_2d
        || target_height > limits.max_texture_dimension_2d
        || reservation_bytes > limits.max_buffer_size
    {
        return Err(thumbnail_error(
            "LIMIT_EXCEEDED",
            "thumbnail exceeds GPU limits",
        ));
    }
    let mut reservation =
        context.reserve_transient(reservation_bytes, "Encoded RGB8 shot thumbnail")?;
    let runtime_guard = runtime(&context)?;
    let runtime = runtime_guard
        .as_ref()
        .ok_or_else(|| thumbnail_error("GPU_PIPELINE_ERROR", "thumbnail pipeline unavailable"))?;
    let target = Arc::new(create_frame_texture(
        &context,
        target_width,
        target_height,
        "Encoded RGB8 integer thumbnail",
    ));
    let source_view = source.texture().create_view(&Default::default());
    let target_view = target.create_view(&Default::default());
    let params = [
        source.width(),
        source.height(),
        0,
        0,
        target_width,
        target_height,
        0,
        0,
    ];
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Encoded RGB8 thumbnail parameters"),
            contents: &params
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Encoded RGB8 thumbnail bindings"),
            layout: &runtime.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&target_view),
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
            label: Some("Encoded RGB8 thumbnail encoder"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("ImageCrate RGB8 integer thumbnail"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
    }
    if cancelled() {
        return Err(thumbnail_error(
            "CANCELLED",
            "thumbnail cancelled before submission",
        ));
    }
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    let (done_sender, done_receiver) = std::sync::mpsc::sync_channel(1);
    context.queue.on_submitted_work_done(move || {
        let _ = done_sender.send(());
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if cancelled() {
            return Err(thumbnail_error(
                "CANCELLED",
                "thumbnail cancelled while GPU work was in flight",
            ));
        }
        context
            .ensure_healthy()
            .map_err(|message| thumbnail_error("GPU_UNAVAILABLE", message))?;
        match done_receiver.try_recv() {
            Ok(()) => break,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(thumbnail_error(
                    "GPU_WAIT_ERROR",
                    "thumbnail completion notification disconnected",
                ));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        if std::time::Instant::now() >= deadline {
            return Err(thumbnail_error(
                "GPU_WAIT_ERROR",
                "thumbnail did not complete before the bounded deadline",
            ));
        }
        context
            .device
            .poll(wgpu::PollType::Poll)
            .map_err(|message| thumbnail_error("GPU_WAIT_ERROR", message))?;
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    context
        .ensure_healthy()
        .map_err(|message| thumbnail_error("GPU_UNAVAILABLE", message))?;
    if cancelled() {
        return Err(thumbnail_error(
            "CANCELLED",
            "thumbnail cancelled after dispatch",
        ));
    }
    drop(runtime_guard);
    let output = GpuFrame::from_texture(
        context,
        target,
        target_width,
        target_height,
        source.time(),
        ImageRole::Color,
        8,
        false,
    )?;
    drop(reservation);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encoded_rgb8_thumbnail_shader_validates_with_naga() {
        let module = wgpu::naga::front::wgsl::parse_str(THUMBNAIL_WGSL)
            .expect("ImageCrate thumbnail WGSL parses");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("ImageCrate thumbnail WGSL validates");
    }

    #[test]
    #[ignore = "requires host Metal GPU; compares all encoded RGB8 thumbnail bytes to image 0.25.10"]
    fn native_encoded_rgb8_thumbnail_matches_image_crate_all_bytes() {
        use crate::{document::Time, render::Image};

        let _context = crate::gpu_context::shared().expect("native GPU context");
        for (sw, sh, dw, dh) in [(17, 11, 9, 6), (7, 5, 4, 3), (4, 3, 2, 2)] {
            let mut bytes = Vec::with_capacity((sw * sh * 4) as usize);
            let mut pixels = Vec::with_capacity((sw * sh) as usize);
            for y in 0..sh {
                for x in 0..sw {
                    let rgba = [
                        ((x * 31 + y * 17 + 9) & 255) as u8,
                        ((x * 7 + y * 53 + 101) & 255) as u8,
                        (if (x + y) & 1 == 0 { 0 } else { 255 }) as u8,
                        255,
                    ];
                    bytes.extend_from_slice(&rgba);
                    pixels.push(rgba.map(|code| f32::from(code) / 255.0));
                }
            }
            let source_rgba = image::RgbaImage::from_raw(sw, sh, bytes).unwrap();
            let expected = image::DynamicImage::ImageRgba8(source_rgba)
                .thumbnail_exact(dw, dh)
                .to_rgba8()
                .into_raw();
            let source = GpuFrame::upload_image(
                &Image {
                    role: ImageRole::Color,
                    width: sw,
                    height: sh,
                    time: Time::new(2, 7).unwrap(),
                    pixels,
                },
                8,
                false,
            )
            .expect("upload encoded fixture to GPU texture");
            let encoded =
                crate::gpu_media::EncodedRgb8VideoFrame::from_test_encoded_frame(source).unwrap();
            let output = thumbnail_encoded_rgb8(encoded, dw, dh, &|| false).expect("GPU thumbnail");
            let actual = output.readback_image().expect("thumbnail readback");
            assert_eq!([actual.width, actual.height], [dw, dh]);
            assert_eq!(output.time(), Time::new(2, 7).unwrap());
            let actual_bytes = actual
                .pixels
                .into_iter()
                .flat_map(|pixel| pixel.map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8))
                .collect::<Vec<_>>();
            assert_eq!(
                actual_bytes, expected,
                "ImageCrate encoded RGB8 thumbnail {sw}x{sh} -> {dw}x{dh}"
            );
        }

        let identity_image = Image {
            role: ImageRole::Color,
            width: 4,
            height: 3,
            time: Time::new(5, 11).unwrap(),
            pixels: vec![[0.25, 0.5, 0.75, 1.0]; 12],
        };
        let identity_source =
            GpuFrame::upload_image(&identity_image, 8, false).expect("upload identity fixture");
        let identity_texture = identity_source.texture_arc();
        let identity = thumbnail_encoded_rgb8(
            crate::gpu_media::EncodedRgb8VideoFrame::from_test_encoded_frame(identity_source)
                .unwrap(),
            4,
            3,
            &|| false,
        )
        .expect("identity thumbnail reuses source");
        assert!(Arc::ptr_eq(&identity_texture, &identity.texture_arc()));
        assert_eq!(identity.time(), Time::new(5, 11).unwrap());

        let cancelled_source =
            GpuFrame::upload_image(&identity_image, 8, false).expect("upload pre-cancel fixture");
        let cancelled = thumbnail_encoded_rgb8(
            crate::gpu_media::EncodedRgb8VideoFrame::from_test_encoded_frame(cancelled_source)
                .unwrap(),
            2,
            2,
            &|| true,
        );
        assert!(
            cancelled.is_err(),
            "pre-cancel must refuse before submission"
        );
    }
}
