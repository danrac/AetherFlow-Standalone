//! GPU-resident reduction for the legacy shot-cut signature. This module is
//! deliberately separate from the UI worker until decode parity is proven.
use crate::{
    document::{ProjectItem, Time},
    error,
    gpu_context::{GpuContext, TransientReservation},
    gpu_media::EncodedRgb8AnalysisFrame,
    media::{self, FrameIdentity},
    render::ImageRole,
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const SIGNATURE_SAMPLES: usize = 64 * 36;
const BYTE_TABLE_WORDS: usize = 256 * 2;
const STATS_WORDS: usize = 7;

/// Convert raw fallback planes through the shared GPU Lanczos/RGB24 path,
/// then apply the pinned ImageCrate encoded-domain thumbnail operation.
pub(crate) fn upload_fallback_yuv420p_analysis_thumbnail(
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    scaled_width: u32,
    scaled_height: u32,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<EncodedRgb8AnalysisFrame> {
    let encoded =
        encode_fallback_yuv420p_rgb8(decoded, scaled_width, scaled_height, time, cancelled)?;
    let [thumbnail_width, thumbnail_height] =
        crate::gpu_particle_pixels::legacy_thumbnail_dimensions(scaled_width, scaled_height)
            .ok_or_else(|| {
                error(
                    "INVALID_IMAGE",
                    "gpu-shot-analysis",
                    "invalid scaled dimensions",
                )
            })?;
    let thumbnail = crate::gpu_shot_thumbnail::thumbnail_encoded_rgb8(
        encoded,
        thumbnail_width,
        thumbnail_height,
        cancelled,
    )?;
    EncodedRgb8AnalysisFrame::from_validated_frame(thumbnail)
}

#[cfg(test)]
pub(crate) fn upload_fallback_yuv420p_encoded_test(
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    scaled_width: u32,
    scaled_height: u32,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    Ok(
        encode_fallback_yuv420p_rgb8(decoded, scaled_width, scaled_height, time, cancelled)?
            .into_frame(),
    )
}

fn encode_fallback_yuv420p_rgb8(
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    scaled_width: u32,
    scaled_height: u32,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_media::EncodedRgb8VideoFrame> {
    decoded.validate()?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "cancelled before upload",
        ));
    }
    if decoded.width == scaled_width && decoded.height == scaled_height {
        if decoded.width.is_multiple_of(16) {
            let frame = crate::gpu_media::upload_legacy_yuv420p_identity_shot_cancelable(
                decoded, time, cancelled,
            )?;
            return crate::gpu_media::EncodedRgb8VideoFrame::from_raw_yuv420p_conversion(frame);
        }
        return encode_identity_yuv420p_c_rgb24(decoded, time, cancelled);
    }
    let context = crate::gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-shot-analysis", &message))?;
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-shot-analysis", &message))?;
    let source_len = decoded.bytes.len().checked_add(3).ok_or_else(|| {
        error(
            "LIMIT_EXCEEDED",
            "gpu-shot-analysis",
            "source alignment overflow",
        )
    })? & !3;
    let mut upload = Vec::with_capacity(source_len);
    upload.extend_from_slice(&decoded.bytes);
    upload.resize(source_len, 0);
    let mut source_reservation =
        context.reserve_transient(source_len as u64, "shot-analysis raw YUV source")?;
    let source = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Shot analysis raw YUV planes"),
            contents: &upload,
            usage: wgpu::BufferUsages::STORAGE,
        });
    drop(upload);
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Shot analysis GPU fallback conversion"),
        });
    let mut scaled = crate::gpu_shot_scaler::encode_yuv420p_packed_rgb24(
        &context,
        decoded,
        &source,
        scaled_width,
        scaled_height,
        cancelled,
        &mut encoder,
    )?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "cancelled before submit",
        ));
    }
    let submission = context.queue.submit([encoder.finish()]);
    source_reservation.track_submission(&submission);
    scaled.track_submission(&submission);
    crate::gpu_media::note_shot_upload_submission_for_test();
    wait_shot_submission(&context, cancelled)?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "cancelled after GPU conversion",
        ));
    }
    let converted = scaled.into_frame(context, time)?;
    crate::gpu_media::EncodedRgb8VideoFrame::from_raw_yuv420p_conversion(converted)
}

fn encode_identity_yuv420p_c_rgb24(
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_media::EncodedRgb8VideoFrame> {
    let context = crate::gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-shot-analysis", &message))?;
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-shot-analysis", &message))?;
    let source_len = decoded.bytes.len().checked_add(3).ok_or_else(|| {
        error(
            "LIMIT_EXCEEDED",
            "gpu-shot-analysis",
            "identity source alignment overflow",
        )
    })? & !3;
    let mut upload = Vec::with_capacity(source_len);
    upload.extend_from_slice(&decoded.bytes);
    upload.resize(source_len, 0);
    let mut source_reservation =
        context.reserve_transient(source_len as u64, "shot identity raw YUV source")?;
    let source = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Shot identity raw YUV planes"),
            contents: &upload,
            usage: wgpu::BufferUsages::STORAGE,
        });
    drop(upload);
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Shot identity GPU C RGB24 conversion"),
        });
    let mut converted = crate::gpu_shot_scaler::encode_yuv420p_unscaled_c_rgb24(
        &context,
        decoded,
        &source,
        cancelled,
        &mut encoder,
    )?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "cancelled before identity submit",
        ));
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-shot-analysis", &message))?;
    let submission = context.queue.submit([encoder.finish()]);
    source_reservation.track_submission(&submission);
    converted.track_submission(&submission);
    crate::gpu_media::note_shot_upload_submission_for_test();
    wait_shot_submission(&context, cancelled)?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "cancelled after identity conversion",
        ));
    }
    let frame = converted.into_frame(context, time)?;
    crate::gpu_media::EncodedRgb8VideoFrame::from_raw_yuv420p_conversion(frame)
}

fn wait_shot_submission(context: &GpuContext, cancelled: &dyn Fn() -> bool) -> Result<()> {
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "cancelled while waiting",
        ));
    }
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    context.queue.on_submitted_work_done(move || {
        let _ = sender.send(());
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-shot-analysis",
                "cancelled while waiting",
            ));
        }
        context
            .ensure_healthy()
            .map_err(|message| error("GPU_UNAVAILABLE", "gpu-shot-analysis", &message))?;
        match receiver.try_recv() {
            Ok(()) => return Ok(()),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(error(
                    "GPU_WAIT_ERROR",
                    "gpu-shot-analysis",
                    "completion callback disconnected",
                ));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        if std::time::Instant::now() >= deadline {
            return Err(error(
                "GPU_WAIT_ERROR",
                "gpu-shot-analysis",
                "GPU work exceeded five seconds",
            ));
        }
        context
            .device
            .poll(wgpu::PollType::Poll)
            .map_err(|message| {
                error("GPU_WAIT_ERROR", "gpu-shot-analysis", &message.to_string())
            })?;
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(crate) struct GpuShotSignature {
    context: Arc<GpuContext>,
    packed_rgb: Arc<wgpu::Buffer>,
    _reservation: TransientReservation,
}

#[cfg(test)]
impl GpuShotSignature {
    pub(crate) fn read_packed_rgb_for_test(&self) -> Result<Vec<u32>> {
        let size = (SIGNATURE_SAMPLES * 4) as u64;
        let readback = self.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU shot signature test readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder =
            self.context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("GPU shot signature test readback copy"),
                });
        encoder.copy_buffer_to_buffer(&self.packed_rgb, 0, &readback, 0, size);
        self.context.queue.submit([encoder.finish()]);
        let bytes = read_buffer(&self.context, &readback, &|| false)?;
        Ok(bytes
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShotStats {
    pub mean_difference: f64,
    pub samples_over_threshold: u32,
    pub is_cut: bool,
}

/// Stateful, source-bound shot analysis for one ordered frame sequence.
/// GPU signatures and typed encoded frame wrappers stay inside the library;
/// callers receive only the exact source identity and scalar transition stats.
#[derive(Default)]
pub struct ShotAnalysisSession {
    source: Option<(String, String)>,
    fingerprint: Option<String>,
    previous: Option<GpuShotSignature>,
    native_frames: media::ExactPngFrameSession,
}

impl ShotAnalysisSession {
    fn bind_source(&mut self, id: &str, path: &str) -> Result<()> {
        let candidate = (id.to_owned(), path.to_owned());
        if self
            .source
            .as_ref()
            .is_some_and(|bound| bound != &candidate)
        {
            return Err(error(
                "INVALID_VALUE",
                "gpu-shot-analysis.source",
                "analysis session is bound to another video source; reset it first",
            ));
        }
        if self.source.is_none() {
            self.source = Some(candidate);
        }
        Ok(())
    }

    /// Analyze one requested source time and retain its GPU signature for the
    /// next call. This deliberately uses the AVFoundation packed-PNG adapter;
    /// it does not silently substitute the separate GPU YUV/FFmpeg decoder.
    pub fn analyze_frame(
        &mut self,
        item: &ProjectItem,
        requested: Time,
        threshold: f64,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<(Option<ShotStats>, FrameIdentity)> {
        use std::sync::atomic::Ordering;
        if cancelled.load(Ordering::Acquire) {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-shot-analysis",
                "shot analysis was cancelled",
            ));
        }
        validate_threshold(threshold)?;
        if item.kind != "video" {
            return Err(error(
                "GPU_UNSUPPORTED",
                "gpu-shot-analysis.source",
                "packed GPU shot analysis currently supports video sources only",
            ));
        }
        let path = item.path.as_deref().ok_or_else(|| {
            error(
                "INVALID_VALUE",
                "gpu-shot-analysis.source",
                "video source path is missing",
            )
        })?;
        self.bind_source(&item.id, path)?;

        // The adapter returns a typed decoded raster and its actual PTS. It
        // refuses the path if the native frame source cannot provide it, so
        // this service cannot silently change the legacy decoder decision.
        let (encoded, identity) = media::analysis_encoded_frame_gpu_with_session(
            item,
            requested,
            &|| cancelled.load(Ordering::Acquire),
            &mut self.native_frames,
        )?;
        if identity.requested != requested {
            return Err(error(
                "INVALID_VALUE",
                "gpu-shot-analysis.source",
                "decoded frame identity does not match the requested source time",
            ));
        }
        if let Some(fingerprint) = &self.fingerprint {
            if fingerprint != &identity.fingerprint {
                return Err(error(
                    "INVALID_VALUE",
                    "gpu-shot-analysis.source",
                    "video source changed during shot analysis",
                ));
            }
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-shot-analysis",
                "shot analysis was cancelled before GPU analysis",
            ));
        }
        #[cfg(test)]
        let signature_started = std::time::Instant::now();
        let (signature, stats) =
            analyze_encoded_frame(&encoded, self.previous.as_ref(), threshold, Some(cancelled))?;
        #[cfg(test)]
        media::update_shot_source_telemetry(|record| {
            record.signature_us = signature_started.elapsed().as_micros() as u64;
        });
        if cancelled.load(Ordering::Acquire) {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-shot-analysis",
                "shot analysis was cancelled before publishing the frame result",
            ));
        }
        self.fingerprint = Some(identity.fingerprint.clone());
        self.previous = Some(signature);
        Ok((stats, identity))
    }

    /// Drop the retained signature and source identity before reusing a
    /// session for another item.
    pub fn reset(&mut self) {
        self.previous = None;
        self.fingerprint = None;
        self.source = None;
        self.native_frames.reset();
    }
}

pub(crate) fn analyze_encoded_frame(
    frame: &EncodedRgb8AnalysisFrame,
    previous: Option<&GpuShotSignature>,
    threshold: f64,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(GpuShotSignature, Option<ShotStats>)> {
    use std::sync::atomic::Ordering;
    let frame = frame.as_frame();
    if cancelled.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "shot analysis was cancelled",
        ));
    }
    if frame.role() != ImageRole::Color || frame.depth() != 8 || frame.hdr() {
        return Err(error(
            "INVALID_VALUE",
            "gpu-shot-analysis.frame",
            "expected an encoded 8-bit SDR color frame",
        ));
    }
    if frame.width() == 0 || frame.height() == 0 || frame.width() > 1920 || frame.height() > 1080 {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-shot-analysis.frame",
            "analysis dimensions must be within 1920x1080",
        ));
    }
    validate_threshold(threshold)?;
    let context = frame.context();
    if let Some(previous) = previous {
        if !Arc::ptr_eq(&context, &previous.context) {
            return Err(error(
                "INVALID_VALUE",
                "gpu-shot-analysis.signature",
                "signature belongs to another GPU context",
            ));
        }
    }
    let cancelled_now = || cancelled.is_some_and(|flag| flag.load(Ordering::Acquire));
    if cancelled_now() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "shot analysis was cancelled",
        ));
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-shot-analysis", &message))?;
    let pipeline = pipeline(&context)?;
    let pixel_bytes = SIGNATURE_SAMPLES as u64 * 4;
    let stats_bytes = (STATS_WORDS * 4) as u64;
    let table_bytes = (BYTE_TABLE_WORDS * 4) as u64;
    let uniform_bytes = 32u64;
    let persistent_reservation =
        context.reserve_transient(pixel_bytes, "GPU shot signature buffer")?;
    let scratch_bytes = pixel_bytes + stats_bytes * 2 + table_bytes + uniform_bytes;
    let mut scratch_reservation =
        context.reserve_transient(scratch_bytes, "GPU shot comparison scratch")?;
    let current = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU shot signature"),
        size: pixel_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let empty_previous;
    let previous_buffer = if let Some(previous) = previous {
        previous.packed_rgb.as_ref()
    } else {
        empty_previous = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("empty previous GPU shot signature"),
                contents: &vec![0u8; pixel_bytes as usize],
                usage: wgpu::BufferUsages::STORAGE,
            });
        &empty_previous
    };
    let table = byte_table();
    let table_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("legacy encoded-byte binary64 table"),
            contents: &table,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let stats = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU shot scalar statistics"),
        size: stats_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU shot scalar readback"),
        size: stats_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let (threshold_lo, threshold_hi) = f64_words(threshold);
    let params = [
        frame.width(),
        frame.height(),
        u32::from(previous.is_some()),
        0u32,
        threshold_lo,
        threshold_hi,
        0u32,
        0u32,
    ];
    let params_bytes = words_to_bytes(&params);
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU shot analysis parameters"),
            contents: &params_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let input_view = frame.texture().create_view(&Default::default());
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU shot analysis bindings"),
            layout: &pipeline.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&input_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: previous_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: current.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: table_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: stats.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU shot analysis encoder"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU shot signature and cut reduction"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&stats, 0, &readback, 0, stats_bytes);
    let submission = context.queue.submit([encoder.finish()]);
    scratch_reservation.track_submission(&submission);
    let mut persistent_reservation = persistent_reservation;
    persistent_reservation.track_submission(&submission);
    if cancelled_now() {
        // Keep submitted source/signature/readback resources alive to completion;
        // cancellation only suppresses publication of this result.
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "shot analysis was cancelled",
        ));
    }
    let bytes = read_buffer(&context, &readback, &cancelled_now)?;
    if cancelled_now() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-shot-analysis",
            "shot analysis was cancelled",
        ));
    }
    let words: Vec<u32> = bytes
        .chunks_exact(4)
        .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
        .collect();
    if words[6] != 0 {
        return Err(error(
            "INVALID_IMAGE",
            "gpu-shot-analysis.frame",
            "sampled RGB contains a nonfinite or out-of-range channel",
        ));
    }
    let stats_result = previous.map(|_| ShotStats {
        mean_difference: f64::from_bits((u64::from(words[3]) << 32) | u64::from(words[2])),
        samples_over_threshold: words[1],
        is_cut: words[0] != 0,
    });
    let signature = GpuShotSignature {
        context,
        packed_rgb: Arc::new(current),
        _reservation: persistent_reservation,
    };
    Ok((signature, stats_result))
}

fn validate_threshold(threshold: f64) -> Result<()> {
    if !threshold.is_finite() || !(0.05..=0.8).contains(&threshold) {
        return Err(error(
            "INVALID_VALUE",
            "gpu-shot-analysis.threshold",
            "threshold must be finite and within [0.05, 0.8]",
        ));
    }
    Ok(())
}

struct Pipeline {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}
static PIPELINE: OnceLock<Mutex<Option<Arc<Pipeline>>>> = OnceLock::new();
fn pipeline(context: &Arc<GpuContext>) -> Result<Arc<Pipeline>> {
    let cache = PIPELINE.get_or_init(|| Mutex::new(None));
    let mut slot = cache.lock().map_err(|_| {
        error(
            "GPU_PIPELINE_ERROR",
            "gpu-shot-analysis",
            "pipeline cache lock is unavailable",
        )
    })?;
    if let Some(cached) = slot
        .as_ref()
        .filter(|value| Arc::ptr_eq(&value.context, context))
    {
        return Ok(cached.clone());
    }
    let _device_pipeline_guard = context.pipeline_lock.lock().map_err(|_| {
        error(
            "GPU_PIPELINE_ERROR",
            "gpu-shot-analysis",
            "device pipeline lock is unavailable",
        )
    })?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU shot reduction shader"),
            source: wgpu::ShaderSource::Wgsl(shader().into()),
        });
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU shot reduction layout"),
            entries: &[
                texture_entry(0),
                uniform_entry(1),
                storage_entry(2, true),
                storage_entry(3, false),
                storage_entry(4, true),
                storage_entry(5, false),
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GPU shot reduction pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU shot reduction pipeline"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(failure) = pollster::block_on(scope.pop()) {
        return Err(error(
            "GPU_PIPELINE_ERROR",
            "gpu-shot-analysis",
            &failure.to_string(),
        ));
    }
    let built = Arc::new(Pipeline {
        context: context.clone(),
        layout,
        pipeline,
    });
    *slot = Some(built.clone());
    Ok(built)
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
fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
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

fn byte_table() -> Vec<u8> {
    let mut words = Vec::with_capacity(BYTE_TABLE_WORDS);
    for code in 0..=255u8 {
        let (lo, hi) = f64_words(f64::from(code) / 255.0);
        words.push(lo);
        words.push(hi);
    }
    words_to_bytes(&words)
}
fn words_to_bytes(words: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes
}
fn f64_words(value: f64) -> (u32, u32) {
    let bits = value.to_bits();
    (bits as u32, (bits >> 32) as u32)
}
fn read_buffer(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    use std::time::{Duration, Instant};
    let (tx, rx) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-shot-analysis",
                "shot analysis was cancelled while waiting for the GPU",
            ));
        }
        context
            .ensure_healthy()
            .map_err(|message| error("GPU_UNAVAILABLE", "gpu-shot-analysis", &message))?;
        context
            .device
            .poll(wgpu::PollType::Poll)
            .map_err(|failure| {
                error(
                    "GPU_READBACK_ERROR",
                    "gpu-shot-analysis",
                    &failure.to_string(),
                )
            })?;
        match rx.try_recv() {
            Ok(result) => result.map_err(|failure| {
                error(
                    "GPU_READBACK_ERROR",
                    "gpu-shot-analysis",
                    &failure.to_string(),
                )
            })?,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(error(
                    "GPU_READBACK_ERROR",
                    "gpu-shot-analysis",
                    "mapping callback disconnected",
                ));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                if Instant::now() >= deadline {
                    return Err(error(
                        "GPU_READBACK_ERROR",
                        "gpu-shot-analysis",
                        "scalar readback timed out",
                    ));
                }
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
        }
        break;
    }
    let mapped = buffer.slice(..).get_mapped_range().map_err(|failure| {
        error(
            "GPU_READBACK_ERROR",
            "gpu-shot-analysis",
            &failure.to_string(),
        )
    })?;
    let bytes = mapped.to_vec();
    drop(mapped);
    buffer.unmap();
    Ok(bytes)
}

fn shader() -> String {
    let mut source = String::from(SHOT_SHADER_HEAD);
    source.push_str(PAIR64_HELPERS);
    source.push_str(SHOT_SHADER_TAIL);
    source
}
const SHOT_SHADER_HEAD: &str = r#"
struct Params { width:u32, height:u32, has_previous:u32, _pad:u32, threshold_lo:u32, threshold_hi:u32, _pad2:vec2<u32> }
struct Stats { cut:u32, over:u32, mean_lo:u32, mean_hi:u32, sum_lo:u32, sum_hi:u32, invalid:u32 }
@group(0) @binding(0) var input_image:texture_2d<f32>;
@group(0) @binding(1) var<uniform> params:Params;
@group(0) @binding(2) var<storage,read> previous:array<u32>;
@group(0) @binding(3) var<storage,read_write> current:array<u32>;
@group(0) @binding(4) var<storage,read> byte_values:array<U64Pair>;
@group(0) @binding(5) var<storage,read_write> stats:Stats;
"#;
const PAIR64_HELPERS: &str = r#"// Binary64 emulation uses integer words because Metal's WGSL fast-math mode
// reassociates error-free floating-point transforms. Values in this kernel's
// exp-table path are nonnegative, finite, and normal.
struct U64Pair { lo: u32, hi: u32 }
struct U128Words { words: array<u32, 8> }
struct SignedPair { magnitude: U64Pair, negative: u32 }

fn pair_exponent(value: U64Pair) -> u32 { return (value.hi >> 20u) & 2047u; }
fn pair_significand(value: U64Pair) -> U64Pair {
    return U64Pair(value.lo, (value.hi & 1048575u) | 1048576u);
}
fn pair_zero() -> U64Pair { return U64Pair(0u, 0u); }
fn pair_is_zero(value: U64Pair) -> bool { return (value.lo | value.hi) == 0u; }

fn pair_shift_jam(value: U64Pair, shift: u32) -> U64Pair {
    if shift == 0u { return value; }
    var result = pair_zero();
    var lost = false;
    if shift < 32u {
        lost = (value.lo & ((1u << shift) - 1u)) != 0u;
        result.lo = (value.lo >> shift) | (value.hi << (32u - shift));
        result.hi = value.hi >> shift;
    } else if shift == 32u {
        lost = value.lo != 0u;
        result.lo = value.hi;
    } else if shift < 64u {
        let high_shift = shift - 32u;
        lost = value.lo != 0u || (value.hi & ((1u << high_shift) - 1u)) != 0u;
        result.lo = value.hi >> high_shift;
    } else {
        lost = !pair_is_zero(value);
    }
    if lost { result.lo |= 1u; }
    return result;
}

fn pair_add_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(left) { return right; }
    if pair_is_zero(right) { return left; }
    var a = left;
    var b = right;
    var exp_a = pair_exponent(a);
    var exp_b = pair_exponent(b);
    if exp_a < exp_b || (exp_a == exp_b && (a.hi < b.hi || (a.hi == b.hi && a.lo < b.lo))) {
        let swap = a; a = b; b = swap;
        exp_a = pair_exponent(a); exp_b = pair_exponent(b);
    }
    let sig_a = pair_significand(a);
    let sig_b = pair_significand(b);
    let ext_a = U64Pair(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    let ext_b = pair_shift_jam(U64Pair(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u)), exp_a - exp_b);
    let low_sum = ext_a.lo + ext_b.lo;
    var sum = U64Pair(low_sum, ext_a.hi + ext_b.hi + select(0u, 1u, low_sum < ext_a.lo));
    var result_exp = exp_a;
    if (sum.hi & 16777216u) != 0u {
        sum = pair_shift_jam(sum, 1u);
        result_exp += 1u;
    }
    var significand = U64Pair((sum.lo >> 3u) | (sum.hi << 29u), sum.hi >> 3u);
    let round_bits = sum.lo & 7u;
    if round_bits > 4u || (round_bits == 4u && (significand.lo & 1u) != 0u) {
        let rounded_low = significand.lo + 1u;
        significand.lo = rounded_low;
        significand.hi += select(0u, 1u, rounded_low == 0u);
    }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        result_exp += 1u;
    }
    return U64Pair(significand.lo, (result_exp << 20u) | (significand.hi & 1048575u));
}

fn pair_subtract_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(right) { return left; }
    if left.lo == right.lo && left.hi == right.hi { return pair_zero(); }
    var a = left;
    var b = right;
    let exp_a = pair_exponent(a);
    let exp_b = pair_exponent(b);
    let sig_a = pair_significand(a);
    let sig_b = pair_significand(b);
    let ext_a = U64Pair(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    let ext_b = pair_shift_jam(U64Pair(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u)), exp_a - exp_b);
    let borrow = select(0u, 1u, ext_a.lo < ext_b.lo);
    var difference = U64Pair(ext_a.lo - ext_b.lo, ext_a.hi - ext_b.hi - borrow);
    var result_exp = exp_a;
    loop {
        if (difference.hi & 8388608u) != 0u || result_exp == 0u { break; }
        difference = U64Pair((difference.lo << 1u), (difference.hi << 1u) | (difference.lo >> 31u));
        result_exp -= 1u;
    }
    let round_bits = difference.lo & 7u;
    var significand = U64Pair((difference.lo >> 3u) | (difference.hi << 29u), difference.hi >> 3u);
    if round_bits > 4u || (round_bits == 4u && (significand.lo & 1u) != 0u) {
        let rounded_low = significand.lo + 1u;
        significand.lo = rounded_low;
        significand.hi += select(0u, 1u, rounded_low == 0u);
    }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        result_exp += 1u;
    }
    return U64Pair(significand.lo, (result_exp << 20u) | (significand.hi & 1048575u));
}

fn product_word(product: U128Words, index: u32) -> u32 { return product.words[index]; }
fn product_bit(product: U128Words, bit: u32) -> u32 {
    return (product_word(product, bit / 16u) >> (bit & 15u)) & 1u;
}
fn pair_multiply_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(left) || pair_is_zero(right) { return pair_zero(); }
    let a = pair_significand(left);
    let b = pair_significand(right);
    var a16: array<u32, 4>;
    var b16: array<u32, 4>;
    a16[0] = a.lo & 65535u; a16[1] = a.lo >> 16u; a16[2] = a.hi & 65535u; a16[3] = a.hi >> 16u;
    b16[0] = b.lo & 65535u; b16[1] = b.lo >> 16u; b16[2] = b.hi & 65535u; b16[3] = b.hi >> 16u;
    var words: array<u32, 8>;
    for (var i = 0u; i < 4u; i += 1u) {
        var carry = 0u;
        for (var j = 0u; j < 4u; j += 1u) {
            let slot = i + j;
            let current = words[slot] + a16[i] * b16[j] + carry;
            words[slot] = current & 65535u;
            carry = current >> 16u;
        }
        var slot = i + 4u;
        loop {
            if carry == 0u || slot >= 8u { break; }
            let current = words[slot] + carry;
            words[slot] = current & 65535u;
            carry = current >> 16u;
            slot += 1u;
        }
    }
    let product = U128Words(words);
    var highest = 105u;
    if product_bit(product, 105u) == 0u { highest = 104u; }
    let shift = highest - 52u;
    // The normalized 53-bit product begins at bit 52 or 53. Pack its
    // 16-bit limbs into four 32-bit words and extract the retained bits,
    // guard, and sticky bits with constant shifts. The former per-bit loops
    // were on the hot descriptor path and compiled into thousands of
    // dependent integer operations for each Gaussian sample.
    let word0 = product.words[0] | (product.words[1] << 16u);
    let word1 = product.words[2] | (product.words[3] << 16u);
    let word2 = product.words[4] | (product.words[5] << 16u);
    let word3 = product.words[6] | (product.words[7] << 16u);
    let low_shift = shift - 32u; // 20 or 21 for the normalized product.
    let high_shift = 32u - low_shift;
    var significand = U64Pair(
        (word1 >> low_shift) | (word2 << high_shift),
        ((word2 >> low_shift) | (word3 << high_shift)) & 2097151u,
    );
    let guard_shift = low_shift - 1u;
    let guard = (word1 >> guard_shift) & 1u;
    let sticky_mask = (1u << guard_shift) - 1u;
    let sticky = word0 != 0u || (word1 & sticky_mask) != 0u;
    if guard != 0u && (sticky || (significand.lo & 1u) != 0u) {
        let next = significand.lo + 1u;
        significand.lo = next;
        significand.hi += select(0u, 1u, next == 0u);
    }
    var exponent = pair_exponent(left) + pair_exponent(right) - 1023u;
    if highest == 105u { exponent += 1u; }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        exponent += 1u;
    }
    return U64Pair(significand.lo, (exponent << 20u) | (significand.hi & 1048575u));
}

fn pair_from_f32(value: f32) -> U64Pair {
    let bits = bitcast<u32>(value);
    let exponent = (bits >> 23u) & 255u;
    let fraction = bits & 8388607u;
    if exponent == 0u && fraction == 0u { return pair_zero(); }
    var normalized = fraction;
    var double_exponent = 0u;
    if exponent != 0u {
        double_exponent = exponent + 896u;
    } else {
        var highest = 0u;
        for (var bit = 0u; bit < 23u; bit += 1u) { if fraction >= (1u << bit) { highest = bit; } }
        normalized = fraction << (23u - highest);
        double_exponent = highest + 874u;
    }
    normalized &= 8388607u;
    return U64Pair(normalized << 29u, (double_exponent << 20u) | (normalized >> 3u));
}

fn pair_floor_u32(value: U64Pair) -> u32 {
    let exponent = pair_exponent(value);
    if exponent < 1023u { return 0u; }
    let shift = exponent - 1023u;
    let significand = pair_significand(value);
    if shift >= 32u { return 0xffffffffu; }
    if shift >= 20u { return (significand.hi << (shift - 20u)) | (significand.lo >> (52u - shift)); }
    return significand.hi >> (20u - shift);
}

fn pair_from_u32(value: u32) -> U64Pair {
    if value == 0u { return pair_zero(); }
    var highest = 0u;
    for (var bit = 0u; bit < 32u; bit += 1u) { if value >= (1u << bit) { highest = bit; } }
    let normalized = value << (20u - highest);
    return U64Pair(0u, ((1023u + highest) << 20u) | (normalized & 1048575u));
}

fn pair_to_f32(value: U64Pair) -> f32 {
    let exponent = pair_exponent(value);
    if pair_is_zero(value) { return 0.0; }
    let significand = pair_significand(value);
    let f32_exp = exponent - 896u;
    var mantissa = (significand.hi << 3u) | (significand.lo >> 29u);
    let discarded = significand.lo & 0x1fffffffu;
    let halfway = 0x10000000u;
    if discarded > halfway || (discarded == halfway && (mantissa & 1u) != 0u) { mantissa += 1u; }
    var out_exp = f32_exp;
    if mantissa >= 16777216u { mantissa >>= 1u; out_exp += 1u; }
    return bitcast<f32>((out_exp << 23u) | (mantissa & 8388607u));
}

fn pair_less_positive(left: U64Pair, right: U64Pair) -> bool {
    let left_exp = pair_exponent(left);
    let right_exp = pair_exponent(right);
    return left_exp < right_exp
        || (left_exp == right_exp && (left.hi < right.hi || (left.hi == right.hi && left.lo < right.lo)));
}

fn pair_scale_pow2(value: U64Pair, exponent: u32) -> U64Pair {
    if pair_is_zero(value) { return value; }
    return U64Pair(value.lo, value.hi + (exponent << 20u));
}

fn pair_unscale_pow2(value: U64Pair, exponent: u32) -> U64Pair {
    if pair_is_zero(value) { return value; }
    return U64Pair(value.lo, value.hi - (exponent << 20u));
}

fn pair_divide_positive(numerator: U64Pair, denominator: U64Pair) -> U64Pair {
    if pair_is_zero(numerator) { return pair_zero(); }
    if pair_is_zero(denominator) { return pair_zero(); }
    let numerator_significand = pair_significand(numerator);
    let denominator_significand = pair_significand(denominator);
    let numerator_is_smaller = pair_words_less(numerator_significand, denominator_significand);
    var remainder: U64Pair;
    var exponent = i32(pair_exponent(numerator)) - i32(pair_exponent(denominator)) + 1023;
    if numerator_is_smaller {
        remainder = pair_words_subtract(pair_words_shift_left_one(numerator_significand), denominator_significand);
        exponent -= 1;
    } else {
        remainder = pair_words_subtract(numerator_significand, denominator_significand);
    }

    // The normalized quotient starts with its implicit leading one. Generate
    // the remaining 52 significand bits by exact binary long division.
    var quotient = U64Pair(1u, 0u);
    for (var bit = 0u; bit < 52u; bit += 1u) {
        remainder = pair_words_shift_left_one(remainder);
        let quotient_bit = !pair_words_less(remainder, denominator_significand);
        if quotient_bit {
            remainder = pair_words_subtract(remainder, denominator_significand);
        }
        quotient = pair_words_shift_left_one(quotient);
        if quotient_bit { quotient.lo |= 1u; }
    }

    // Round the exact quotient to nearest-even using its integer remainder.
    let twice_remainder = pair_words_shift_left_one(remainder);
    let round_up = pair_words_less(denominator_significand, twice_remainder)
        || (twice_remainder.lo == denominator_significand.lo
            && twice_remainder.hi == denominator_significand.hi
            && (quotient.lo & 1u) != 0u);
    if round_up {
        quotient.lo += 1u;
        if quotient.lo == 0u { quotient.hi += 1u; }
    }
    if quotient.hi >= 2097152u {
        quotient = U64Pair((quotient.lo >> 1u) | (quotient.hi << 31u), quotient.hi >> 1u);
        exponent += 1;
    }
    return U64Pair(quotient.lo, (u32(exponent) << 20u) | (quotient.hi & 1048575u));
}

fn pair_words_less(left: U64Pair, right: U64Pair) -> bool {
    return left.hi < right.hi || (left.hi == right.hi && left.lo < right.lo);
}

fn pair_words_shift_left_one(value: U64Pair) -> U64Pair {
    return U64Pair(value.lo << 1u, (value.hi << 1u) | (value.lo >> 31u));
}

fn pair_words_subtract(left: U64Pair, right: U64Pair) -> U64Pair {
    let borrow = select(0u, 1u, left.lo < right.lo);
    return U64Pair(left.lo - right.lo, left.hi - right.hi - borrow);
}

fn pair_divmod_small_by_three(value: u32) -> vec2<u32> {
    // Callers pass one base-2^16 long-division partial: at most
    // 3 * 65536 - 1 because the prior remainder is in 0..=2. This
    // reciprocal-free correction is exact for that range.
    var quotient = (value >> 2u) + (value >> 4u);
    quotient += quotient >> 4u;
    quotient += quotient >> 8u;
    quotient += quotient >> 16u;
    let residual = value - 3u * quotient;
    quotient += (11u * residual) >> 5u;
    return vec2<u32>(quotient, value - 3u * quotient);
}

fn pair_divide_by_three(value: U64Pair) -> U64Pair {
    if pair_is_zero(value) { return pair_zero(); }
    let significand = pair_significand(value);
    let numerator_lo = significand.lo << 2u;
    let numerator_hi = (significand.hi << 2u) | (significand.lo >> 30u);
    let chunk3 = numerator_hi >> 16u;
    let chunk2 = numerator_hi & 65535u;
    let chunk1 = numerator_lo >> 16u;
    let chunk0 = numerator_lo & 65535u;

    let partial3 = chunk3;
    let quotient_remainder3 = pair_divmod_small_by_three(partial3);
    let quotient3 = quotient_remainder3.x;
    let remainder3 = quotient_remainder3.y;
    let partial2 = remainder3 * 65536u + chunk2;
    let quotient_remainder2 = pair_divmod_small_by_three(partial2);
    let quotient2 = quotient_remainder2.x;
    let remainder2 = quotient_remainder2.y;
    let partial1 = remainder2 * 65536u + chunk1;
    let quotient_remainder1 = pair_divmod_small_by_three(partial1);
    let quotient1 = quotient_remainder1.x;
    let remainder1 = quotient_remainder1.y;
    let partial0 = remainder1 * 65536u + chunk0;
    let quotient_remainder0 = pair_divmod_small_by_three(partial0);
    let quotient0 = quotient_remainder0.x;
    let remainder0 = quotient_remainder0.y;

    var quotient = U64Pair((quotient1 << 16u) | quotient0, (quotient3 << 16u) | quotient2);
    var exponent = pair_exponent(value) - 2u;
    if quotient.hi >= 2097152u {
        let retained_low = (quotient.lo >> 1u) | (quotient.hi << 31u);
        let retained_high = quotient.hi >> 1u;
        let guard = quotient.lo & 1u;
        if guard != 0u && (remainder0 != 0u || (retained_low & 1u) != 0u) {
            let rounded_low = retained_low + 1u;
            quotient = U64Pair(rounded_low, retained_high + select(0u, 1u, rounded_low == 0u));
        } else {
            quotient = U64Pair(retained_low, retained_high);
        }
        exponent += 1u;
    } else if remainder0 == 2u {
        let rounded_low = quotient.lo + 1u;
        quotient = U64Pair(rounded_low, quotient.hi + select(0u, 1u, rounded_low == 0u));
    }

    if quotient.hi >= 2097152u {
        quotient = U64Pair((quotient.lo >> 1u) | (quotient.hi << 31u), quotient.hi >> 1u);
        exponent += 1u;
    }
    return U64Pair(quotient.lo, (exponent << 20u) | (quotient.hi & 1048575u));
}

fn signed_subtract_positive(left: U64Pair, right: U64Pair) -> SignedPair {
    if pair_less_positive(left, right) {
        return SignedPair(pair_subtract_positive(right, left), 1u);
    }
    return SignedPair(pair_subtract_positive(left, right), 0u);
}

fn signed_add_positive(value: SignedPair, addend: U64Pair) -> SignedPair {
    if value.negative == 0u {
        return SignedPair(pair_add_positive(value.magnitude, addend), 0u);
    }
    if pair_less_positive(value.magnitude, addend) {
        return SignedPair(pair_subtract_positive(addend, value.magnitude), 0u);
    }
    return SignedPair(pair_subtract_positive(value.magnitude, addend), 1u);
}

fn signed_add(left: SignedPair, right: SignedPair) -> SignedPair {
    if left.negative == right.negative {
        return SignedPair(pair_add_positive(left.magnitude, right.magnitude), left.negative);
    }
    if pair_less_positive(left.magnitude, right.magnitude) {
        return SignedPair(pair_subtract_positive(right.magnitude, left.magnitude), right.negative);
    }
    return SignedPair(pair_subtract_positive(left.magnitude, right.magnitude), left.negative);
}

fn signed_subtract(left: SignedPair, right: SignedPair) -> SignedPair {
    var negated = right;
    if !pair_is_zero(negated.magnitude) { negated.negative = 1u - negated.negative; }
    return signed_add(left, negated);
}

fn signed_from_positive(value: U64Pair) -> SignedPair {
    return SignedPair(value, 0u);
}

fn signed_multiply(left: SignedPair, right: SignedPair) -> SignedPair {
    return SignedPair(pair_multiply_positive(left.magnitude, right.magnitude), left.negative ^ right.negative);
}

fn signed_multiply_positive(value: SignedPair, factor: U64Pair) -> SignedPair {
    return SignedPair(pair_multiply_positive(value.magnitude, factor), value.negative);
}

fn signed_divide(value: SignedPair, denominator: SignedPair) -> SignedPair {
    return SignedPair(
        pair_divide_positive(value.magnitude, denominator.magnitude),
        value.negative ^ denominator.negative,
    );
}

fn signed_to_f32(value: SignedPair) -> f32 {
    let bits = bitcast<u32>(pair_to_f32(value.magnitude));
    return bitcast<f32>((bits & 0x7fffffffu) | (value.negative << 31u));
}

"#;
const SHOT_SHADER_TAIL: &str = r#"
@compute @workgroup_size(1) fn main() {
    let threshold=U64Pair(params.threshold_lo,params.threshold_hi);
    var total=pair_zero(); var above=0u; var invalid=0u;
    for(var i=0u;i<2304u;i+=1u) {
        let gx=i%64u; let gy=i/64u;
        let px=min(((2u*gx+1u)*params.width)/128u,params.width-1u);
        let py=min(((2u*gy+1u)*params.height)/72u,params.height-1u);
        let rgb=textureLoad(input_image,vec2<i32>(i32(px),i32(py)),0);
        if (!(rgb.r>=0.0 && rgb.r<=1.0 && rgb.g>=0.0 && rgb.g<=1.0 && rgb.b>=0.0 && rgb.b<=1.0)) {
            invalid=1u; current[i]=0u; continue;
        }
        let r=u32(clamp(floor(rgb.r*255.0+0.5),0.0,255.0));
        let g=u32(clamp(floor(rgb.g*255.0+0.5),0.0,255.0));
        let b=u32(clamp(floor(rgb.b*255.0+0.5),0.0,255.0));
        current[i]=(r)|(g<<8u)|(b<<16u);
        if(params.has_previous!=0u) {
            let old=previous[i];
            let dr=signed_subtract(signed_from_positive(byte_values[r]),signed_from_positive(byte_values[old&255u])).magnitude;
            let dg=signed_subtract(signed_from_positive(byte_values[g]),signed_from_positive(byte_values[(old>>8u)&255u])).magnitude;
            let db=signed_subtract(signed_from_positive(byte_values[b]),signed_from_positive(byte_values[(old>>16u)&255u])).magnitude;
            let rgb_sum=pair_add_positive(pair_add_positive(dr,dg),db);
            let delta=pair_divide_by_three(rgb_sum);
            total=pair_add_positive(total,delta);
            if(pair_less_positive(threshold,delta)) { above+=1u; }
        }
    }
    if(params.has_previous!=0u) {
        let mean=pair_divide_positive(total,pair_from_u32(2304u));
        let is_cut=u32(pair_less_positive(threshold,mean) && above>1152u);
        stats.cut=is_cut; stats.over=above; stats.mean_lo=mean.lo; stats.mean_hi=mean.hi; stats.sum_lo=total.lo; stats.sum_hi=total.hi; stats.invalid=invalid;
    } else { stats.cut=0u; stats.over=0u; stats.mean_lo=0u; stats.mean_hi=0u; stats.sum_lo=0u; stats.sum_hi=0u; stats.invalid=invalid; }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn aligned_limited_709_fixture() -> crate::gpu_media::DecodedVideoPlanes {
        let width = 32u32;
        let height = 12u32;
        let y_bytes = (width * height) as usize;
        let uv_bytes = (width / 2 * (height / 2)) as usize;
        let mut bytes = vec![100u8; y_bytes];
        bytes.extend(std::iter::repeat_n(128u8, uv_bytes * 2));
        crate::gpu_media::DecodedVideoPlanes {
            width,
            height,
            y_stride: width,
            chroma_stride: width / 2,
            alpha_stride: 0,
            chroma_width: width / 2,
            chroma_height: height / 2,
            sample_bits: 8,
            msb_aligned: false,
            big_endian: false,
            subsample_x: 2,
            subsample_y: 2,
            interleaved_chroma: false,
            planar_rgb: false,
            legacy_fallback_chroma_upsampling: true,
            legacy_fallback_color_conversion: true,
            avfoundation_left_vertical_chroma_compat: false,
            uv_reversed: false,
            full_range: false,
            has_alpha: false,
            matrix: 1,
            chroma_location: 1,
            source_transfer: 1,
            source_primaries: 0,
            bytes: Arc::from(bytes),
        }
    }

    #[test]
    #[ignore = "requires host GPU; proves cancellation after the real identity YUV queue submission drains tracked leases"]
    fn native_identity_yuv_upload_cancels_after_submit_and_releases_reservations() -> Result<()> {
        let context = crate::gpu_context::shared().expect("GPU context");
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .map_err(|message| {
                error(
                    "GPU_WAIT_ERROR",
                    "gpu-shot-analysis.test",
                    &message.to_string(),
                )
            })?;
        let baseline = context.transient_usage()?.0;
        let decoded = aligned_limited_709_fixture();
        decoded.validate()?;
        let before = crate::gpu_media::shot_upload_submissions_for_test();
        let time = Time::new(0, 1)?;
        let result = upload_fallback_yuv420p_encoded_test(
            &decoded,
            decoded.width,
            decoded.height,
            time,
            &|| crate::gpu_media::shot_upload_submissions_for_test() > before,
        );
        assert_eq!(
            crate::gpu_media::shot_upload_submissions_for_test(),
            before + 1,
            "cancellation predicate must observe the actual queue submission"
        );
        let failure = result
            .err()
            .expect("post-submit cancellation must not publish a frame");
        assert_eq!(failure.code, "CANCELLED");
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .map_err(|message| {
                error(
                    "GPU_WAIT_ERROR",
                    "gpu-shot-analysis.test",
                    &message.to_string(),
                )
            })?;
        assert_eq!(
            context.transient_usage()?.0,
            baseline,
            "identity input and frame reservations must drain after submitted work completes"
        );
        Ok(())
    }

    #[test]
    fn shot_analysis_session_binds_source_and_reset_releases_sequence_identity() {
        let mut session = ShotAnalysisSession::default();
        session.bind_source("video-a", "/media/a.mov").unwrap();
        session.bind_source("video-a", "/media/a.mov").unwrap();
        assert!(session.bind_source("video-b", "/media/b.mov").is_err());
        assert!(session
            .bind_source("video-a", "/media/renamed.mov")
            .is_err());
        session.reset();
        session.bind_source("video-b", "/media/b.mov").unwrap();
    }
    use crate::document::Time;
    use crate::gpu_frame::GpuFrame;
    use crate::render::ImageRole;
    use std::sync::atomic::AtomicBool;
    use wgpu::util::DeviceExt;

    fn legacy_cut(a: &[[u8; 3]], b: &[[u8; 3]], threshold: f64) -> (f64, u32, bool) {
        let mut sum = 0.0f64;
        let mut over = 0u32;
        for (left, right) in a.iter().zip(b) {
            let dr = (f64::from(left[0]) / 255.0 - f64::from(right[0]) / 255.0).abs();
            let dg = (f64::from(left[1]) / 255.0 - f64::from(right[1]) / 255.0).abs();
            let db = (f64::from(left[2]) / 255.0 - f64::from(right[2]) / 255.0).abs();
            let delta = (dr + dg + db) / 3.0;
            sum += delta;
            if delta > threshold {
                over += 1;
            }
        }
        let mean = sum / a.len() as f64;
        (mean, over, mean > threshold && over * 2 > a.len() as u32)
    }

    #[test]
    #[ignore = "requires host Metal and the native Movie helper; validates the opaque production session against the named legacy CPU oracle"]
    fn native_shot_analysis_session_matches_legacy_two_frame_sequence() -> Result<()> {
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("examples/media/Motion.mp4")
                    .display()
                    .to_string(),
            ),
            duration: None,
            id: "gpu-shot-session-native-test".into(),
            name: "Motion.mp4".into(),
            kind: "video".into(),
            size: [512.0, 512.0],
            color_linear: [1.0; 4],
        };
        let times = [Time::new(0, 1)?, Time::new(1, 24)?];
        let threshold = 0.12f64;
        let cancelled = AtomicBool::new(false);
        let mut session = ShotAnalysisSession::default();
        let mut references = Vec::with_capacity(times.len());
        for time in times {
            let (legacy, identity) = crate::media::analysis_frame(&item, time)?;
            let mut samples = Vec::with_capacity(SIGNATURE_SAMPLES);
            for y in 0..36usize {
                for x in 0..64usize {
                    let px =
                        ((2 * x + 1) * legacy.width as usize / 128).min(legacy.width as usize - 1);
                    let py =
                        ((2 * y + 1) * legacy.height as usize / 72).min(legacy.height as usize - 1);
                    let offset = (py * legacy.width as usize + px) * 4;
                    samples.push([
                        legacy.rgba[offset],
                        legacy.rgba[offset + 1],
                        legacy.rgba[offset + 2],
                    ]);
                }
            }
            references.push((identity, samples));
        }
        for (index, time) in times.into_iter().enumerate() {
            let (actual, identity) = session.analyze_frame(&item, time, threshold, &cancelled)?;
            assert_eq!(identity, references[index].0);
            if index == 0 {
                assert!(actual.is_none(), "the first frame has no prior signature");
                continue;
            }
            let (mean, over, is_cut) =
                legacy_cut(&references[index].1, &references[index - 1].1, threshold);
            let actual = actual.expect("second frame should report a transition");
            assert_eq!(actual.mean_difference.to_bits(), mean.to_bits());
            assert_eq!(actual.samples_over_threshold, over);
            assert_eq!(actual.is_cut, is_cut);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg, native Movie helper, and host Metal; validates exact 30 fps PTS fallback through the production GPU adapter and session"]
    fn native_shot_session_matches_legacy_30fps_selection_and_rgb() -> Result<()> {
        use std::process::Command;

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "afs-shot-session-30fps-{}-{nonce}",
            std::process::id(),
        ));
        let io_error = |failure: std::io::Error| {
            crate::error(
                "IO_ERROR",
                "gpu-shot-analysis.fixture",
                &failure.to_string(),
            )
        };
        std::fs::create_dir(&directory).map_err(io_error)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
                .map_err(io_error)?;
        }
        let clip = directory.join("fixture-30fps.mp4");
        let result = (|| {
            let ffmpeg = std::env::var_os("AFS_FFMPEG")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| "ffmpeg".into());
            let generated = Command::new(ffmpeg)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x180:rate=30:duration=0.4",
                    "-frames:v",
                    "12",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-bf",
                    "2",
                    "-pix_fmt",
                    "yuv420p",
                    "-video_track_timescale",
                    "30000",
                    "-color_range",
                    "tv",
                    "-colorspace",
                    "bt709",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "bt709",
                    "-y",
                ])
                .arg(&clip)
                .output()
                .map_err(io_error)?;
            if !generated.status.success() || !clip.is_file() {
                return Err(crate::error(
                    "MEDIA_ERROR",
                    "gpu-shot-analysis.fixture",
                    &String::from_utf8_lossy(&generated.stderr),
                ));
            }
            let item = crate::document::ProjectItem {
                path_geometry: None,
                primitive: None,
                shape: None,
                path: Some(clip.display().to_string()),
                duration: None,
                id: "gpu-shot-session-30fps-test".into(),
                name: "30 fps source-selection fixture".into(),
                kind: "video".into(),
                size: [320.0, 180.0],
                color_linear: [1.0; 4],
            };
            let first_time = Time::new(0, 1)?;
            let requested = Time::new(1, 24)?;
            let (legacy_first, first_identity) = crate::media::analysis_frame(&item, first_time)?;
            let (legacy_target, target_identity) = crate::media::analysis_frame(&item, requested)?;
            assert_eq!(target_identity.pts, Time::new(1, 15)?);
            assert_eq!([legacy_target.width, legacy_target.height], [320, 180]);

            // This adapter is the production opaque source route: the test does
            // not fabricate an EncodedRgb8AnalysisFrame or call the old decoder.
            let (encoded, encoded_identity) =
                crate::media::analysis_encoded_frame_gpu(&item, requested, &|| false)?;
            assert_eq!(encoded_identity, target_identity);
            let actual = encoded.as_frame().readback_image()?;
            assert_eq!(
                [actual.width, actual.height],
                [legacy_target.width, legacy_target.height]
            );
            let mut first_diff = None;
            let mut max_delta = 0u8;
            for (index, expected) in legacy_target.rgba.chunks_exact(4).enumerate() {
                for (channel, expected_channel) in expected.iter().copied().take(3).enumerate() {
                    let got = (actual.pixels[index][channel] * 255.0).round() as u8;
                    let delta = got.abs_diff(expected_channel);
                    max_delta = max_delta.max(delta);
                    if delta != 0 && first_diff.is_none() {
                        first_diff = Some((index, channel, got, expected_channel));
                    }
                }
                assert_eq!(
                    actual.pixels[index][3], 1.0,
                    "opaque output alpha at pixel {index}"
                );
            }
            eprintln!(
                "SHOT_30FPS_SOURCE requested={requested:?} expected_pts={:?} actual_pts={:?} full={:?} analysis={:?} max_rgb_delta={max_delta} first_diff={first_diff:?} fixture={}",
                target_identity.pts,
                encoded_identity.pts,
                encoded_identity.full_size,
                encoded_identity.analysis_size,
                clip.display()
            );
            assert_eq!(
                max_delta,
                0,
                "resident RGB must match the exact legacy CPU oracle; first diff={first_diff:?}; fixture={}",
                clip.display()
            );

            let mut first_samples = Vec::with_capacity(SIGNATURE_SAMPLES);
            let mut target_samples = Vec::with_capacity(SIGNATURE_SAMPLES);
            for y in 0..36usize {
                for x in 0..64usize {
                    let sample = |image: &crate::media::Raster| {
                        let px = ((2 * x + 1) * image.width as usize / 128)
                            .min(image.width as usize - 1);
                        let py = ((2 * y + 1) * image.height as usize / 72)
                            .min(image.height as usize - 1);
                        let offset = (py * image.width as usize + px) * 4;
                        [
                            image.rgba[offset],
                            image.rgba[offset + 1],
                            image.rgba[offset + 2],
                        ]
                    };
                    first_samples.push(sample(&legacy_first));
                    target_samples.push(sample(&legacy_target));
                }
            }
            let threshold = 0.12;
            let (expected_mean, expected_over, expected_cut) =
                legacy_cut(&target_samples, &first_samples, threshold);
            let mut session = ShotAnalysisSession::default();
            let cancelled = AtomicBool::new(false);
            let (first_stats, first_result_identity) =
                session.analyze_frame(&item, first_time, threshold, &cancelled)?;
            assert!(first_stats.is_none());
            assert_eq!(first_result_identity, first_identity);
            let (stats, result_identity) =
                session.analyze_frame(&item, requested, threshold, &cancelled)?;
            assert_eq!(result_identity, target_identity);
            let stats = stats.expect("second frame should report a transition");
            assert_eq!(stats.mean_difference.to_bits(), expected_mean.to_bits());
            assert_eq!(stats.samples_over_threshold, expected_over);
            assert_eq!(stats.is_cut, expected_cut);
            Ok(())
        })();
        if result.is_err() {
            eprintln!("SHOT_30FPS_FIXTURE_RETAINED path={}", directory.display());
        }
        result
    }

    #[test]
    fn shot_analysis_wgsl_passes_naga_validation() {
        let module =
            wgpu::naga::front::wgsl::parse_str(&shader()).expect("shot analysis WGSL should parse");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("shot analysis WGSL should validate");
    }

    #[test]
    fn shot_threshold_boundary_preserves_legacy_binary64_order() {
        let current = [[0, 0, 39]; SIGNATURE_SAMPLES];
        let previous = [[0, 0, 0]; SIGNATURE_SAMPLES];
        let threshold: f64 = 39.0 / 765.0;
        let thresholds = [
            f64::from_bits(threshold.to_bits() - 1),
            threshold,
            f64::from_bits(threshold.to_bits() + 1),
        ];
        let observed: Vec<_> = thresholds
            .iter()
            .map(|candidate| legacy_cut(&current, &previous, *candidate))
            .collect();
        assert_eq!(
            observed.iter().map(|value| value.1).collect::<Vec<_>>(),
            [2304, 2304, 0]
        );
        assert_eq!(
            observed.iter().map(|value| value.2).collect::<Vec<_>>(),
            [false, false, false]
        );
        assert!(observed.iter().all(|value| value.0 < threshold));
        let rational_integer_cutoff_over_threshold = 39.0_f64 > threshold * 765.0;
        assert!(
            !rational_integer_cutoff_over_threshold,
            "the algebraically simplified cutoff classifies the equality case at threshold"
        );

        // 1,152 full-white samples put the global mean above threshold while
        // exactly half the samples are over it. One legacy-rounded 39-byte
        // sample makes the per-sample count 1,153 and crosses the strict
        // majority boundary; a rational integer cutoff would leave a tie.
        let mut majority_current = [[0, 0, 0]; SIGNATURE_SAMPLES];
        let majority_previous = [[0, 0, 0]; SIGNATURE_SAMPLES];
        for pixel in majority_current.iter_mut().take(SIGNATURE_SAMPLES / 2) {
            *pixel = [255, 0, 0];
        }
        majority_current[SIGNATURE_SAMPLES - 1] = [0, 0, 39];
        let (mean, over, cut) = legacy_cut(&majority_current, &majority_previous, threshold);
        assert!(mean > threshold);
        assert_eq!(over, 1153);
        assert!(cut);
        assert_eq!(
            1152 * 2,
            SIGNATURE_SAMPLES,
            "integer cutoff leaves a strict-majority tie"
        );
    }

    #[test]
    #[ignore = "requires native GPU; validates exact legacy f64 threshold boundaries"]
    fn native_gpu_shot_threshold_equality_and_adjacent_floats_match_legacy() {
        let context = crate::gpu_context::shared().expect("GPU context");
        let rgba = [0.0f32, 0.0, 39.0 / 255.0, 1.0];
        let bytes: Vec<u8> = rgba.into_iter().flat_map(f32::to_le_bytes).collect();
        let texture = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shot threshold encoded RGB fixture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        context.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let frame = GpuFrame::from_texture(
            context.clone(),
            Arc::new(texture),
            1,
            1,
            Time::new(0, 1).unwrap(),
            ImageRole::Color,
            8,
            false,
        )
        .unwrap();
        let frame = EncodedRgb8AnalysisFrame::from_test_fixture(frame).unwrap();
        let previous_bytes = vec![0u8; SIGNATURE_SAMPLES * 4];
        let previous = GpuShotSignature {
            context: context.clone(),
            packed_rgb: Arc::new(context.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("zero previous signature fixture"),
                    contents: &previous_bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                },
            )),
            _reservation: context
                .reserve_transient((SIGNATURE_SAMPLES * 4) as u64, "test signature")
                .unwrap(),
        };
        let exact: f64 = 39.0 / 765.0;
        let thresholds = [
            f64::from_bits(exact.to_bits() - 1),
            exact,
            f64::from_bits(exact.to_bits() + 1),
        ];
        let current = [[0, 0, 39]; SIGNATURE_SAMPLES];
        let previous_rgb = [[0, 0, 0]; SIGNATURE_SAMPLES];
        let mut observed = Vec::new();
        let mut expected = Vec::new();
        for threshold in thresholds {
            let (gpu_signature, actual) =
                analyze_encoded_frame(&frame, Some(&previous), threshold, None).unwrap();
            let (expected_mean, expected_over, expected_cut) =
                legacy_cut(&current, &previous_rgb, threshold);
            observed.push((threshold.to_bits(), actual.unwrap()));
            expected.push((
                threshold.to_bits(),
                expected_mean,
                expected_over,
                expected_cut,
            ));
            drop(gpu_signature);
        }
        eprintln!("GPU shot threshold observations: {observed:?}");
        eprintln!("CPU legacy threshold expectations: {expected:?}");
        for ((threshold_bits, actual), (_, expected_mean, expected_over, expected_cut)) in
            observed.iter().zip(&expected)
        {
            assert_eq!(
                actual.mean_difference.to_bits(),
                expected_mean.to_bits(),
                "mean at threshold bits {threshold_bits:016x}"
            );
            assert_eq!(actual.samples_over_threshold, *expected_over);
            assert_eq!(actual.is_cut, *expected_cut);
        }
        let cancelled = AtomicBool::new(true);
        let error = analyze_encoded_frame(&frame, Some(&previous), exact, Some(&cancelled))
            .err()
            .expect("cancelled analysis must refuse");
        assert_eq!(error.code, "RENDER_SUPERSEDED");
    }

    #[test]
    #[ignore = "requires native GPU; distinguishes legacy f64 threshold rounding at the strict majority boundary"]
    fn native_gpu_shot_legacy_rounding_crosses_strict_majority_boundary() {
        let context = crate::gpu_context::shared().expect("GPU context");
        let width = 64u32;
        let height = 36u32;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        let mut current = [[0u8; 3]; SIGNATURE_SAMPLES];
        let previous_rgb = [[0u8; 3]; SIGNATURE_SAMPLES];
        for (index, sample) in current.iter_mut().enumerate() {
            let color = if index < SIGNATURE_SAMPLES / 2 {
                [255u8, 0, 0]
            } else if index == SIGNATURE_SAMPLES - 1 {
                [0, 0, 39]
            } else {
                [0, 0, 0]
            };
            *sample = color;
            rgba.extend([
                f32::from(color[0]) / 255.0,
                f32::from(color[1]) / 255.0,
                f32::from(color[2]) / 255.0,
                1.0,
            ]);
        }
        let source_bytes: Vec<u8> = rgba.into_iter().flat_map(f32::to_le_bytes).collect();
        let texture = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shot strict-majority exact lattice fixture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        context.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &source_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 16),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let frame = GpuFrame::from_texture(
            context.clone(),
            Arc::new(texture),
            width,
            height,
            Time::new(0, 1).unwrap(),
            ImageRole::Color,
            8,
            false,
        )
        .unwrap();
        let frame = EncodedRgb8AnalysisFrame::from_test_fixture(frame).unwrap();
        let previous_bytes = vec![0u8; SIGNATURE_SAMPLES * 4];
        let previous = GpuShotSignature {
            context: context.clone(),
            packed_rgb: Arc::new(context.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("zero previous majority signature"),
                    contents: &previous_bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                },
            )),
            _reservation: context
                .reserve_transient((SIGNATURE_SAMPLES * 4) as u64, "test majority signature")
                .unwrap(),
        };
        let threshold: f64 = 39.0 / 765.0;
        let (gpu_signature, actual) =
            analyze_encoded_frame(&frame, Some(&previous), threshold, None).unwrap();
        let (mean, over, is_cut) = legacy_cut(&current, &previous_rgb, threshold);
        let actual = actual.unwrap();
        eprintln!(
            "GPU majority stats: {actual:?}; CPU legacy mean={mean:?}, over={over}, cut={is_cut}"
        );
        assert_eq!(actual.mean_difference.to_bits(), mean.to_bits());
        assert_eq!(actual.samples_over_threshold, over);
        assert_eq!(actual.is_cut, is_cut);
        assert_eq!(over, 1153);
        assert!(is_cut);
        drop(gpu_signature);
    }

    #[test]
    #[ignore = "requires native GPU; verifies invalid sampled RGB is reported, not clamped to code zero"]
    fn native_gpu_shot_rejects_nonfinite_sampled_rgb() {
        let context = crate::gpu_context::shared().expect("GPU context");
        let rgba = [f32::NAN, 0.0f32, 0.0, 1.0];
        let bytes: Vec<u8> = rgba.into_iter().flat_map(f32::to_le_bytes).collect();
        let texture = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shot invalid sample fixture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        context.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let frame = GpuFrame::from_texture(
            context,
            Arc::new(texture),
            1,
            1,
            Time::new(0, 1).unwrap(),
            ImageRole::Color,
            8,
            false,
        )
        .unwrap();
        let frame = EncodedRgb8AnalysisFrame::from_test_fixture(frame).unwrap();
        let failure = analyze_encoded_frame(&frame, None, 0.25, None)
            .err()
            .expect("nonfinite sampled RGB must be rejected");
        assert_eq!(failure.code, "INVALID_IMAGE");
    }

    /// End-to-end timing of the public session API. Run in a fresh test-binary
    /// process per profile. The source clip is generated before the run.
    #[test]
    #[ignore = "requires an explicitly supplied HD or UHD clip, FFmpeg/native Movie helper, and host Metal; performance only"]
    fn native_shot_analysis_cold_warm_perf() -> crate::Result<()> {
        use std::{
            env, fs,
            sync::atomic::AtomicBool,
            time::{Duration, Instant},
        };

        fn drain_gpu(context: &crate::gpu_context::GpuContext) -> crate::Result<()> {
            context
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(5)),
                })
                .map_err(|failure| {
                    crate::error("GPU_UNAVAILABLE", "gpu-shot-perf", &failure.to_string())
                })?;
            Ok(())
        }

        fn emit_source_timing(phase: &str, pass: usize, frame_index: usize, total_us: u64) {
            let mut record = crate::media::take_shot_source_telemetry()
                .expect("shot source telemetry was started for this request");
            record.total_call_us = total_us;
            eprintln!(
                "SHOT_SOURCE_STAGES phase={phase} pass={pass} frame={frame_index} branch={} native_fallback={} requested={:?} actual_pts={:?} total_us={} fingerprint_us={} fingerprint_cache=not_instrumented native_helper_us={} helper_response_bytes={} png_codec_us={} png_codec_bytes={} png_pack_us={} png_pack_bytes={} png_gpu_upload_us={} ffprobe_cache={} ffprobe_lookup_ms={:.3} ffprobe_probe_us={} ffprobe_json_bytes={} ffmpeg_process_us={} raw_read_us={} raw_plane_bytes={} yuv_resample_color_us={} yuv_thumbnail_us={} yuv_gpu_scale_thumbnail_us={} yuv_padded_source_upload_bytes={} yuv_output={}x{} final_identity_us={} signature_us={} signature_readback_bytes=28 timing=wall_includes_gpu_wait_not_device_timestamps",
                record.branch,
                record.native_fallback_reason,
                record.requested,
                record.actual_pts,
                record.total_call_us,
                record.source_fingerprint_us,
                record.native_helper_us,
                record.native_helper_response_bytes,
                record.png_codec_us,
                record.png_codec_bytes,
                record.png_pack_us,
                record.png_pack_bytes,
                record.png_gpu_upload_us,
                record.ffprobe_cache_outcome,
                record.ffprobe_lookup_ms,
                record.ffprobe_us,
                record.ffprobe_json_bytes,
                record.ffmpeg_process_us,
                record.raw_plane_read_us,
                record.raw_plane_bytes,
                record.yuv_gpu_resample_color_us,
                record.yuv_gpu_thumbnail_us,
                record.yuv_gpu_scale_thumbnail_us,
                record.yuv_gpu_input_bytes,
                record.yuv_gpu_output_width,
                record.yuv_gpu_output_height,
                record.final_source_validation_us,
                record.signature_us,
            );
        }

        let profile = env::var("AFS_SHOT_PERF_PROFILE").map_err(|_| {
            crate::error(
                "INVALID_VALUE",
                "gpu-shot-perf",
                "set AFS_SHOT_PERF_PROFILE=hd-input or uhd-input",
            )
        })?;
        let (expected_full, expected_decode) = match profile.as_str() {
            "hd-input" => ([2560, 1440], [1920, 1080]),
            "uhd-input" => ([3840, 2160], [1920, 1080]),
            _ => {
                return Err(crate::error(
                    "INVALID_VALUE",
                    "gpu-shot-perf",
                    "unknown shot performance profile",
                ));
            }
        };
        let path = env::var_os("AFS_SHOT_PERF_CLIP").ok_or_else(|| {
            crate::error(
                "INVALID_VALUE",
                "gpu-shot-perf",
                "set AFS_SHOT_PERF_CLIP to a generated benchmark clip",
            )
        })?;
        let path = std::path::PathBuf::from(path);
        let metadata = fs::metadata(&path)
            .map_err(|failure| crate::error("IO_ERROR", "gpu-shot-perf", &failure.to_string()))?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 512 * 1024 * 1024 {
            return Err(crate::error(
                "LIMIT_EXCEEDED",
                "gpu-shot-perf",
                "benchmark clip is not a bounded regular file",
            ));
        }
        let item = ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.to_string_lossy().into_owned()),
            duration: Some(2.0),
            id: format!("shot-perf-{profile}"),
            name: format!("Shot analysis {profile}"),
            kind: "video".into(),
            size: [expected_full[0] as f64, expected_full[1] as f64],
            color_linear: [1.0; 4],
        };
        // All three requests lie within the retained 0.21 s HD strict-parity
        // fixture. They are off the 30 fps frame grid, so the legacy route is
        // exercised without requesting past the final source PTS.
        let times = [Time::new(1, 24)?, Time::new(1, 12)?, Time::new(1, 8)?];
        let cancelled = AtomicBool::new(false);

        let process_start = Instant::now();
        let device_start = Instant::now();
        let context = crate::gpu_context::shared()
            .map_err(|message| crate::error("GPU_UNAVAILABLE", "gpu-shot-perf", &message))?;
        let device_init_ms = device_start.elapsed().as_secs_f64() * 1000.0;
        let mut session = ShotAnalysisSession::default();
        session.reset();
        drain_gpu(&context)?;
        let baseline = context.reset_gpu_resource_high_water()?;
        crate::media::reset_cpu_image_raster_pixel_counters();
        crate::render::reset_cpu_pixel_path_counters();
        crate::plugin_api::reset_cpu_effect_worker_stats();
        crate::media::reset_gpu_media_source_counters();
        let baseline_workers = crate::plugin_api::cpu_effect_worker_stats();
        let baseline_sources = crate::media::gpu_media_source_counters();

        crate::media::begin_shot_source_telemetry(times[0]);
        let cold_started = Instant::now();
        let (cold_stats, cold_identity) =
            session.analyze_frame(&item, times[0], 0.25, &cancelled)?;
        let cold_service_ms = cold_started.elapsed().as_secs_f64() * 1000.0;
        emit_source_timing("cold", 0, 0, (cold_service_ms * 1000.0) as u64);
        assert!(
            cold_stats.is_none(),
            "first source frame has no predecessor"
        );
        assert_eq!(cold_identity.requested, times[0]);
        assert_ne!(
            cold_identity.pts, times[0],
            "benchmark fixture must take the off-grid FFmpeg fallback branch"
        );
        assert_eq!(
            cold_identity.full_size, expected_full,
            "fixture input profile changed"
        );
        let expected_analysis = crate::gpu_particle_pixels::legacy_thumbnail_dimensions(
            expected_decode[0],
            expected_decode[1],
        )
        .unwrap();
        assert_eq!(cold_identity.analysis_size, expected_analysis);
        let cold_usage = context.gpu_resource_usage()?;
        let cold_sources = crate::media::gpu_media_source_counters();
        eprintln!(
            "SHOT_SESSION_COLD profile={profile} input={}x{} first_stage_gpu={}x{} analysis={}x{} device_init_ms={device_init_ms:.3} device_ready_service_ms={cold_service_ms:.3} process_inner_cold_total_ms={:.3} process_startup=excluded service_includes=movie-helper,source-decode,GPU-scale,thumbnail,signature,28-byte-scalar-readback pts={:?} tiny_gpu_readback_bytes=28 metadata_gpu_readback_bytes=0",
            cold_identity.full_size[0],
            cold_identity.full_size[1],
            expected_decode[0],
            expected_decode[1],
            cold_identity.analysis_size[0],
            cold_identity.analysis_size[1],
            device_init_ms + cold_service_ms,
            cold_identity.pts,
        );
        eprintln!(
            "SHOT_SESSION_COLD_RESOURCES profile={profile} transient_base={} transient_peak={} transient_peak_delta={} transient_current={} textures_base={} textures_peak={} textures_peak_delta={} textures_current={} tracked_textures={}",
            baseline.transient_reservations.current_bytes,
            cold_usage.transient_reservations.peak_bytes,
            cold_usage
                .transient_reservations
                .peak_bytes
                .saturating_sub(baseline.transient_reservations.current_bytes),
            cold_usage.transient_reservations.current_bytes,
            baseline.tracked_textures.current_bytes,
            cold_usage.tracked_textures.peak_bytes,
            cold_usage
                .tracked_textures
                .peak_bytes
                .saturating_sub(baseline.tracked_textures.current_bytes),
            cold_usage.tracked_textures.current_bytes,
            cold_usage.tracked_textures.tracked_texture_count,
        );
        eprintln!(
            "SHOT_SESSION_COLD_INSTRUMENTED_MEDIA_COUNTERS profile={profile} scope=existing_generic_media_routes_only adapter_route_counters=not_instrumented video_decode_calls={} cache_hits={} cache_misses={} decoded_video_bytes={} helper_transfer_bytes={}",
            cold_sources
                .video_decode_calls
                .saturating_sub(baseline_sources.video_decode_calls),
            cold_sources
                .video_decode_cache_hits
                .saturating_sub(baseline_sources.video_decode_cache_hits),
            cold_sources
                .video_decode_cache_misses
                .saturating_sub(baseline_sources.video_decode_cache_misses),
            cold_sources
                .decoded_video_bytes
                .saturating_sub(baseline_sources.decoded_video_bytes),
            cold_sources
                .helper_transfer_bytes
                .saturating_sub(baseline_sources.helper_transfer_bytes),
        );

        // Warm process-wide GPU/helper caches, but begin every sequence with a
        // fresh session so its first frame has no predecessor.
        let mut reference_ids: Option<Vec<FrameIdentity>> = None;
        let mut reference_stats: Option<Vec<Option<ShotStats>>> = None;
        for warmup_pass in 0..3 {
            session.reset();
            let mut ids = Vec::with_capacity(times.len());
            let mut pass_stats = Vec::with_capacity(times.len());
            for (index, time) in times.iter().copied().enumerate() {
                crate::media::begin_shot_source_telemetry(time);
                let stage_started = Instant::now();
                let (stats, identity) = session.analyze_frame(&item, time, 0.25, &cancelled)?;
                emit_source_timing(
                    "warmup",
                    warmup_pass + 1,
                    index,
                    stage_started.elapsed().as_micros() as u64,
                );
                assert_eq!(identity.requested, time);
                assert_eq!(identity.full_size, expected_full);
                assert_eq!(identity.analysis_size, expected_analysis);
                assert_ne!(identity.pts, time, "warmup fixture changed decoder route");
                assert_eq!(
                    stats.is_none(),
                    index == 0,
                    "session transition shape changed"
                );
                ids.push(identity);
                pass_stats.push(stats);
            }
            if let Some(expected_ids) = &reference_ids {
                assert_eq!(&ids, expected_ids, "warmup pass changed source identity");
                assert_eq!(
                    &pass_stats,
                    reference_stats.as_ref().unwrap(),
                    "warmup pass changed sequence statistics"
                );
            } else {
                reference_ids = Some(ids);
                reference_stats = Some(pass_stats);
            }
        }

        session.reset();
        drain_gpu(&context)?;
        let warm_baseline = context.reset_gpu_resource_high_water()?;
        let source_before = crate::media::gpu_media_source_counters();
        let mut samples_ms = vec![Vec::<f64>::with_capacity(5); times.len()];
        let mut measured_ids: Option<Vec<FrameIdentity>> = None;
        let mut measured_stats: Option<Vec<Option<ShotStats>>> = None;
        for _pass in 0..5 {
            session.reset();
            let mut ids = Vec::with_capacity(times.len());
            let mut pass_stats = Vec::with_capacity(times.len());
            for (index, time) in times.iter().copied().enumerate() {
                crate::media::begin_shot_source_telemetry(time);
                let started = Instant::now();
                let (stats, identity) = session.analyze_frame(&item, time, 0.25, &cancelled)?;
                let elapsed_us = started.elapsed().as_micros() as u64;
                samples_ms[index].push(elapsed_us as f64 / 1000.0);
                emit_source_timing("measured", samples_ms[index].len(), index, elapsed_us);
                assert_eq!(identity.requested, time);
                assert_eq!(identity.full_size, expected_full);
                assert_eq!(identity.analysis_size, expected_analysis);
                assert_ne!(identity.pts, time, "measured fixture changed decoder route");
                assert_eq!(
                    stats.is_none(),
                    index == 0,
                    "measured sequence transition shape changed"
                );
                ids.push(identity);
                pass_stats.push(stats);
            }
            if let Some(expected_ids) = &measured_ids {
                assert_eq!(&ids, expected_ids, "measured repeat changed FrameIdentity");
                assert_eq!(
                    &pass_stats,
                    measured_stats.as_ref().unwrap(),
                    "measured repeat changed statistics"
                );
            } else {
                measured_ids = Some(ids);
                measured_stats = Some(pass_stats);
            }
        }
        assert_eq!(
            measured_ids.as_ref().unwrap(),
            reference_ids.as_ref().unwrap(),
            "measured sequence differs from warmup identity"
        );
        assert_eq!(
            measured_stats.as_ref().unwrap(),
            reference_stats.as_ref().unwrap(),
            "measured sequence differs from warmup statistics"
        );

        session.reset();
        drain_gpu(&context)?;
        let warm_usage = context.gpu_resource_usage()?;
        let sources_after = crate::media::gpu_media_source_counters();
        let workers_after = crate::plugin_api::cpu_effect_worker_stats();
        let cpu_raster = crate::media::cpu_image_raster_pixel_counters();
        let cpu_render = crate::render::cpu_pixel_path_counters();
        assert_eq!(
            cpu_raster,
            Default::default(),
            "production shot analysis used CPU image-raster pixel work"
        );
        assert_eq!(
            cpu_render,
            Default::default(),
            "production shot analysis used CPU render pixel work"
        );
        assert_eq!(
            workers_after.successful_starts, 0,
            "production shot analysis started a CPU effect worker"
        );
        assert_eq!(
            workers_after.successful_requests, 0,
            "production shot analysis requested CPU effect-worker pixels"
        );
        assert_eq!(
            warm_usage.transient_reservations.current_bytes,
            warm_baseline.transient_reservations.current_bytes,
            "transient GPU reservations must drain after session reset and queue completion",
        );

        for (index, mut row) in samples_ms.into_iter().enumerate() {
            row.sort_by(f64::total_cmp);
            let median_ms = row[row.len() / 2];
            let p95_ms = row[((row.len() * 95).div_ceil(100))
                .saturating_sub(1)
                .min(row.len() - 1)];
            eprintln!(
                "SHOT_SESSION_WARM profile={profile} request={:?} pts={:?} samples=5 median_ms={median_ms:.3} p95_ms={p95_ms:.3} scalar_readback_bytes=28 metadata_gpu_readback_bytes=0",
                times[index],
                measured_ids.as_ref().unwrap()[index].pts,
            );
        }
        let process_total_ms = process_start.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "SHOT_SESSION_WARM_TOTAL profile={profile} warmup_passes=3 measured_passes=5 sequence_len={} process_inner_elapsed_ms={process_total_ms:.3} transient_base={} transient_peak={} transient_peak_delta={} transient_current={} texture_base={} texture_peak={} texture_peak_delta={} texture_current={} tracked_textures={} media_counter_scope=generic_routes_only adapter_route_counters=not_instrumented source_decode_calls={} source_cache_hits={} source_cache_misses={} decoded_source_bytes={} helper_transfer_bytes={} cpu_image_pixels={cpu_raster:?} cpu_render_pixels={cpu_render:?} cpu_worker_starts={} cpu_worker_requests={}",
            times.len(),
            warm_baseline.transient_reservations.current_bytes,
            warm_usage.transient_reservations.peak_bytes,
            warm_usage
                .transient_reservations
                .peak_bytes
                .saturating_sub(warm_baseline.transient_reservations.current_bytes),
            warm_usage.transient_reservations.current_bytes,
            warm_baseline.tracked_textures.current_bytes,
            warm_usage.tracked_textures.peak_bytes,
            warm_usage
                .tracked_textures
                .peak_bytes
                .saturating_sub(warm_baseline.tracked_textures.current_bytes),
            warm_usage.tracked_textures.current_bytes,
            warm_usage.tracked_textures.tracked_texture_count,
            sources_after
                .video_decode_calls
                .saturating_sub(source_before.video_decode_calls),
            sources_after
                .video_decode_cache_hits
                .saturating_sub(source_before.video_decode_cache_hits),
            sources_after
                .video_decode_cache_misses
                .saturating_sub(source_before.video_decode_cache_misses),
            sources_after
                .decoded_video_bytes
                .saturating_sub(source_before.decoded_video_bytes),
            sources_after
                .helper_transfer_bytes
                .saturating_sub(source_before.helper_transfer_bytes),
            workers_after
                .successful_starts
                .saturating_sub(baseline_workers.successful_starts),
            workers_after
                .successful_requests
                .saturating_sub(baseline_workers.successful_requests),
        );
        eprintln!(
            "SHOT_SESSION_CACHE profile={profile} interpretation=GPU_signature_context_and_pipeline_reuse_only decoded_frame_cache_is_not_assumed per_pass_session_reset=true first_request_has_no_predecessor source_requests_in_range=true",
        );
        Ok(())
    }
}
