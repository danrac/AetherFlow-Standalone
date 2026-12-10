//! Candidate host ABI/preflight for `wide_turbulence.wgsl`.
//! Pixel coordinates, hash/noise, octave math, color generation, and blending
//! stay on the GPU. Host floating-point work is limited to resolved scalar
//! controls and four affine-domain corners used for fail-closed admission.
pub const MAX_ROUTE_DIMENSION: u32 = 8192;
pub const STATUS_COORDINATE_DOMAIN: u32 = 1;
pub const STATUS_NONFINITE: u32 = 2;
pub const STATUS_INVALID_CONTROL: u32 = 4;
pub const WIDE_TRANSFORM_IDENTITY: u32 = 1;
const I64_MIN_F64: f64 = -9_223_372_036_854_775_808.0;
const I64_MAX_EXCLUSIVE_F64: f64 = 9_223_372_036_854_775_808.0;
const WIDE_TURBULENCE_WGSL: &str =
    include_str!("builtin_effects/turbulence-wide-f64/wide_turbulence.wgsl");

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WideParams {
    pub width: u32,
    pub height: u32,
    pub octave_count: u32,
    pub flags: u32,
    pub amount: f32,
    pub pad: [u32; 3],
    /// Slots: 0 scale, 1 time*speed, 2 lacunarity, 3 persistence,
    /// 4 seed-as-u64, 5 offset-x, 6 offset-y, 7 sin(rotation),
    /// 8 cos(rotation), 9 pattern phase. Each slot stores bits in x/y.
    pub values: [[u32; 4]; 10],
}

impl WideParams {
    /// Encode the exact little-endian 192-byte uniform ABI without external
    /// byte-casting support or reliance on host struct padding.
    pub fn to_uniform_bytes(self) -> [u8; 192] {
        let mut bytes = [0u8; 192];
        let mut offset = 0usize;
        for word in [self.width, self.height, self.octave_count, self.flags] {
            write_uniform_word(&mut bytes, &mut offset, word);
        }
        write_uniform_word(&mut bytes, &mut offset, self.amount.to_bits());
        for word in self.pad {
            write_uniform_word(&mut bytes, &mut offset, word);
        }
        for word in self.values.into_iter().flatten() {
            write_uniform_word(&mut bytes, &mut offset, word);
        }
        debug_assert_eq!(offset, bytes.len());
        bytes
    }
}

fn write_uniform_word(bytes: &mut [u8; 192], offset: &mut usize, word: u32) {
    let end = *offset + 4;
    bytes[*offset..end].copy_from_slice(&word.to_le_bytes());
    *offset = end;
}

#[derive(Clone, Copy, Debug)]
pub struct ResolvedControls {
    pub amount: f32,
    pub scale: f64,
    pub speed: f64,
    pub seed_parameter: f64,
    pub octaves: f64,
    pub lacunarity: f64,
    pub persistence: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    pub rotation_degrees: f64,
    pub pattern_phase: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    InvalidDimensions,
    NonfiniteInput,
    InvalidAmount,
    InvalidScale,
    InvalidSpeedOrSeed,
    NonfiniteTimePhase,
    CoordinateOutsideSignedLattice,
    NonfiniteShaderValue,
    InvalidShaderControls,
    GpuFault(u32),
}

fn bounded(value: f64, default: f64, minimum: f64, maximum: f64) -> f64 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        default
    }
}

fn canonical_octaves(value: f64) -> u32 {
    if value.is_finite() {
        value.round().clamp(1.0, 8.0) as u32
    } else {
        4
    }
}

fn canonical_lacunarity(value: f64) -> f64 {
    bounded(value, 2.0, 1.0, 4.0)
}

fn canonical_persistence(value: f64) -> f64 {
    bounded(value, 0.5, 0.0, 1.0)
}

fn in_coherent_i64_floor_domain(value: f64) -> bool {
    if !value.is_finite() {
        return false;
    }
    let floor = value.floor();
    // floor+1 is representable iff floor is in [i64::MIN, i64::MAX-1].
    // `i64::MAX as f64` rounds to 2^63, so strict comparison is exact here.
    (I64_MIN_F64..I64_MAX_EXCLUSIVE_F64).contains(&floor)
}

#[derive(Clone, Copy)]
struct CpuScalars {
    scale: f64,
    phase: f64,
    offset_x: f64,
    offset_y: f64,
    rotation: f64,
    pattern_phase: f64,
    octave_count: u32,
    lacunarity: f64,
    persistence: f64,
}

fn transformed_coordinates(
    width: u32,
    height: u32,
    pixel: [f64; 2],
    values: CpuScalars,
) -> (f64, f64) {
    let [pixel_x, pixel_y] = pixel;
    let identity = values.offset_x == 0.0 && values.offset_y == 0.0 && values.rotation == 0.0;
    let (mut x, y) = if identity {
        (
            pixel_x / values.scale + values.phase,
            pixel_y / values.scale,
        )
    } else {
        let center_x = f64::from(width) / 2.0;
        let center_y = f64::from(height) / 2.0;
        let dx = pixel_x - center_x;
        let dy = pixel_y - center_y;
        let (rotation_sin, rotation_cos) = values.rotation.to_radians().sin_cos();
        (
            (dx * rotation_cos - dy * rotation_sin + center_x + values.offset_x) / values.scale
                + values.phase,
            (dx * rotation_sin + dy * rotation_cos + center_y + values.offset_y) / values.scale,
        )
    };
    x += values.pattern_phase;
    (x, y)
}

fn preflight_domain(width: u32, height: u32, values: CpuScalars) -> bool {
    let x1 = f64::from(width - 1);
    let y1 = f64::from(height - 1);
    let corners = [(0.0, 0.0), (x1, 0.0), (0.0, y1), (x1, y1)];
    let default_fractal =
        values.octave_count == 4 && values.lacunarity == 2.0 && values.persistence == 0.5;
    for (pixel_x, pixel_y) in corners {
        let (x, y) = transformed_coordinates(width, height, [pixel_x, pixel_y], values);
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        if default_fractal {
            for factor in [1.0, 2.0, 4.0, 8.0] {
                if !in_coherent_i64_floor_domain(x * factor)
                    || !in_coherent_i64_floor_domain(y * factor)
                {
                    return false;
                }
            }
        } else {
            let mut frequency = 1.0;
            for _ in 0..values.octave_count {
                if !in_coherent_i64_floor_domain(x * frequency)
                    || !in_coherent_i64_floor_domain(y * frequency)
                {
                    return false;
                }
                frequency *= values.lacunarity;
            }
        }
    }
    true
}

fn set_w64(params: &mut WideParams, slot: usize, bits: u64) {
    params.values[slot] = [bits as u32, (bits >> 32) as u32, 0, 0];
}

/// Pack a validated resolved scalar set. `time_seconds` is the same f64
/// conversion of composition rational time used by the CPU reference; phase is
/// computed here in the same `time * speed` order as `effects.rs`.
pub fn prepare_params(
    width: u32,
    height: u32,
    time_seconds: f64,
    controls: ResolvedControls,
) -> Result<WideParams, Refusal> {
    if width == 0 || height == 0 || width > MAX_ROUTE_DIMENSION || height > MAX_ROUTE_DIMENSION {
        return Err(Refusal::InvalidDimensions);
    }
    if !time_seconds.is_finite()
        || !controls.amount.is_finite()
        || !controls.scale.is_finite()
        || !controls.speed.is_finite()
        || !controls.seed_parameter.is_finite()
    {
        return Err(Refusal::NonfiniteInput);
    }
    if !(0.0..=1.0).contains(&controls.amount) {
        return Err(Refusal::InvalidAmount);
    }
    let scale = controls.scale.max(1.0);
    // Exact shipped manifest admission constrains scale to [2, 1000].
    if !scale.is_finite() || !(2.0..=1000.0).contains(&scale) {
        return Err(Refusal::InvalidScale);
    }
    if !(-10.0..=10.0).contains(&controls.speed)
        || !(0.0..=65_535.0).contains(&controls.seed_parameter)
        || controls.seed_parameter.fract() != 0.0
    {
        return Err(Refusal::InvalidSpeedOrSeed);
    }
    let phase = time_seconds * controls.speed;
    if !phase.is_finite() {
        return Err(Refusal::NonfiniteTimePhase);
    }
    let octave_count = canonical_octaves(controls.octaves);
    let lacunarity = canonical_lacunarity(controls.lacunarity);
    let persistence = canonical_persistence(controls.persistence);
    let offset_x = bounded(controls.offset_x, 0.0, -100_000.0, 100_000.0);
    let offset_y = bounded(controls.offset_y, 0.0, -100_000.0, 100_000.0);
    let rotation = bounded(controls.rotation_degrees, 0.0, -360.0, 360.0);
    let pattern_phase = bounded(controls.pattern_phase, 0.0, -1000.0, 1000.0);
    let (rotation_sin, rotation_cos) = rotation.to_radians().sin_cos();
    let scalar_values = CpuScalars {
        scale,
        phase,
        offset_x,
        offset_y,
        rotation,
        pattern_phase,
        octave_count,
        lacunarity,
        persistence,
    };
    if !preflight_domain(width, height, scalar_values) {
        return Err(Refusal::CoordinateOutsideSignedLattice);
    }

    let identity = offset_x == 0.0 && offset_y == 0.0 && rotation == 0.0;
    let mut packed = WideParams {
        width,
        height,
        octave_count,
        flags: if identity { WIDE_TRANSFORM_IDENTITY } else { 0 },
        amount: controls.amount,
        pad: [0; 3],
        values: [[0; 4]; 10],
    };
    set_w64(&mut packed, 0, scale.to_bits());
    set_w64(&mut packed, 1, phase.to_bits());
    set_w64(&mut packed, 2, lacunarity.to_bits());
    set_w64(&mut packed, 3, persistence.to_bits());
    set_w64(&mut packed, 4, controls.seed_parameter as u64);
    set_w64(&mut packed, 5, offset_x.to_bits());
    set_w64(&mut packed, 6, offset_y.to_bits());
    set_w64(&mut packed, 7, rotation_sin.to_bits());
    set_w64(&mut packed, 8, rotation_cos.to_bits());
    set_w64(&mut packed, 9, pattern_phase.to_bits());
    Ok(packed)
}

/// The executor integration must add this exact four-byte copy to GPU readback
/// telemetry and return an error for every nonzero value before downstream use.
pub fn status_result(word: u32) -> Result<(), Refusal> {
    if word == 0 {
        Ok(())
    } else if word & STATUS_COORDINATE_DOMAIN != 0 {
        Err(Refusal::CoordinateOutsideSignedLattice)
    } else if word & STATUS_NONFINITE != 0 {
        Err(Refusal::NonfiniteShaderValue)
    } else if word & STATUS_INVALID_CONTROL != 0 {
        Err(Refusal::InvalidShaderControls)
    } else {
        Err(Refusal::GpuFault(word))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wgpu::util::DeviceExt;

    fn poll_future_bounded<F: std::future::Future>(
        future: F,
        timeout: std::time::Duration,
        mut pump: impl FnMut() -> std::result::Result<(), String>,
    ) -> std::result::Result<F::Output, String> {
        let deadline = std::time::Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| "GPU future deadline overflow".to_owned())?;
        let waker = std::task::Waker::noop();
        let mut task_context = std::task::Context::from_waker(waker);
        let mut future = std::pin::pin!(future);
        loop {
            if std::time::Instant::now() >= deadline {
                return Err("GPU error-scope pop exceeded its bounded wait".into());
            }
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut task_context) {
                return Ok(output);
            }
            pump()?;
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            std::thread::sleep(remaining.min(std::time::Duration::from_millis(1)));
        }
    }

    fn pop_validation_scope_bounded(
        device: &wgpu::Device,
        scope: wgpu::ErrorScopeGuard,
    ) -> std::result::Result<Option<wgpu::Error>, String> {
        // wgpu 30 documents that ErrorScopeGuard::pop takes effect immediately.
        // On the pinned wgpu-core backend it removes the thread-local scope and
        // returns a ready future; the deadline also bounds other backend futures.
        poll_future_bounded(scope.pop(), std::time::Duration::from_secs(2), || {
            device
                .poll(wgpu::PollType::Poll)
                .map(|_| ())
                .map_err(|problem| format!("GPU error-scope polling failed: {problem}"))
        })
    }

    struct NativePipelines {
        context: Arc<crate::gpu_context::GpuContext>,
        noise: wgpu::ComputePipeline,
        noise_layout: wgpu::BindGroupLayout,
        precision: wgpu::ComputePipeline,
    }

    impl NativePipelines {
        fn new(context: Arc<crate::gpu_context::GpuContext>) -> std::result::Result<Self, String> {
            context.ensure_healthy()?;
            let device = &context.device;
            let _pipeline_guard = context
                .pipeline_lock
                .lock()
                .map_err(|_| "GPU pipeline lock poisoned".to_owned())?;
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("fullwide Turbulence candidate test shader"),
                source: wgpu::ShaderSource::Wgsl(WIDE_TURBULENCE_WGSL.into()),
            });
            let noise_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("fullwide Turbulence test ABI"),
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
                            min_binding_size: wgpu::BufferSize::new(192),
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
            let noise_pipeline_layout =
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fullwide Turbulence test pipeline layout"),
                    bind_group_layouts: &[Some(&noise_layout)],
                    immediate_size: 0,
                });
            let noise = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("fullwide Turbulence test pipeline"),
                layout: Some(&noise_pipeline_layout),
                module: &module,
                entry_point: Some("wide_turbulence_main"),
                compilation_options: Default::default(),
                cache: None,
            });
            let precision_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("existing GPU precision boundary"),
                source: wgpu::ShaderSource::Wgsl(crate::gpu_effects::PRECISION_WGSL.into()),
            });
            let precision = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("existing GPU precision boundary"),
                layout: None,
                module: &precision_module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
            if let Some(problem) = pop_validation_scope_bounded(device, scope)? {
                return Err(format!("native shader validation failed: {problem}"));
            }
            context.ensure_healthy()?;
            Ok(Self {
                context: context.clone(),
                noise,
                noise_layout,
                precision,
            })
        }

        fn dispatch(
            &self,
            input: &crate::gpu_frame::GpuFrame,
            output_context: Arc<crate::gpu_context::GpuContext>,
            params: WideParams,
            cancelled: &dyn Fn() -> bool,
        ) -> std::result::Result<crate::gpu_frame::GpuFrame, String> {
            if cancelled() {
                return Err("render canceled before fullwide dispatch".into());
            }
            if !Arc::ptr_eq(&input.context(), &output_context)
                || !Arc::ptr_eq(&self.context, &output_context)
            {
                return Err("fullwide source, pipeline, and output contexts differ".into());
            }
            output_context.ensure_healthy()?;
            let width = input.width();
            let height = input.height();
            if params.width != width || params.height != height {
                return Err("fullwide uniform dimensions do not match source frame".into());
            }
            let device = &output_context.device;
            // wgpu error scopes are stack-based per device. Serialize all scoped
            // resource creation, submission, completion, and pop with the shared
            // context lock, including this dispatch (not only pipeline creation).
            let scope_guard = output_context
                .pipeline_lock
                .lock()
                .map_err(|_| "GPU pipeline lock poisoned during fullwide dispatch".to_owned())?;
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let dispatch_result = (|| {
                let noise_output = Arc::new(crate::gpu_frame::create_frame_texture(
                    &output_context,
                    width,
                    height,
                    "fullwide candidate output",
                ));
                let source_view = input.texture().create_view(&Default::default());
                let output_view = noise_output.create_view(&Default::default());
                let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("fullwide exact-word uniform"),
                    contents: &params.to_uniform_bytes(),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let status = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("fullwide one-word fault status"),
                    size: 4,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                output_context
                    .queue
                    .write_buffer(&status, 0, &0u32.to_le_bytes());
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("fullwide candidate job bindings"),
                    layout: &self.noise_layout,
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
                            resource: uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: status.as_entire_binding(),
                        },
                    ],
                });
                let status_readback = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("fullwide four-byte status readback"),
                    size: 4,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("fullwide candidate dispatch"),
                });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("fullwide candidate dispatch"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&self.noise);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
                }
                if cancelled() {
                    return Err("render canceled before fullwide submission".into());
                }
                // This is the only GPU-to-CPU status read before accepting the produced frame.
                encoder.copy_buffer_to_buffer(&status, 0, &status_readback, 0, 4);
                let submission = output_context.queue.submit([encoder.finish()]);
                let (sender, receiver) = std::sync::mpsc::channel();
                status_readback
                    .slice(..4)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        let _ = sender.send(result);
                    });
                let poll_result = device.poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(std::time::Duration::from_secs(30)),
                });
                let readback_result = receiver
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .map_err(|problem| format!("fullwide status map callback failed: {problem}"))
                    .and_then(|result| {
                        result.map_err(|problem| format!("fullwide status map failed: {problem}"))
                    })
                    .and_then(|()| {
                        status_readback
                            .slice(..4)
                            .get_mapped_range()
                            .map(|mapped| u32::from_le_bytes(mapped[..4].try_into().unwrap()))
                            .map_err(|problem| format!("fullwide status range failed: {problem}"))
                    });
                status_readback.unmap();
                poll_result.map_err(|problem| format!("fullwide status wait failed: {problem}"))?;
                readback_result.map(|status_word| (status_word, noise_output))
            })();
            // Always pop the scope, including cancellation, map timeout, and poll
            // errors; the readback buffer has been unmapped on every closure path.
            let validation_error = pop_validation_scope_bounded(device, scope)
                .map_err(|problem| format!("fullwide dispatch scope completion failed: {problem}"));
            drop(scope_guard);
            output_context.ensure_healthy()?;
            if let Some(problem) = validation_error? {
                return Err(format!("fullwide dispatch validation failed: {problem}"));
            }
            let (status_word, noise_output) = dispatch_result?;
            status_result(status_word)
                .map_err(|problem| format!("fullwide GPU refusal: {problem:?}"))?;
            if cancelled() {
                return Err("render canceled after fullwide status completion".into());
            }

            let result_texture = if input.depth() == 32 {
                noise_output.clone()
            } else {
                self.apply_precision(&noise_output, width, height, input.depth())?
            };
            output_context.ensure_healthy()?;
            if cancelled() {
                return Err("render canceled before fullwide frame publication".into());
            }
            let frame = crate::gpu_frame::GpuFrame::from_texture(
                output_context.clone(),
                result_texture,
                width,
                height,
                input.time(),
                input.role(),
                input.depth(),
                input.hdr(),
            )
            .map_err(|problem| problem.to_string())?;
            output_context.ensure_healthy()?;
            Ok(frame)
        }

        fn apply_precision(
            &self,
            source: &wgpu::Texture,
            width: u32,
            height: u32,
            depth: u8,
        ) -> std::result::Result<Arc<wgpu::Texture>, String> {
            let device = &self.context.device;
            let scope_guard = self.context.pipeline_lock.lock().map_err(|_| {
                "GPU pipeline lock poisoned during fullwide precision pass".to_owned()
            })?;
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let precision_result = (|| {
                let destination = Arc::new(crate::gpu_frame::create_frame_texture(
                    &self.context,
                    width,
                    height,
                    "fullwide existing precision boundary output",
                ));
                let source_view = source.create_view(&Default::default());
                let destination_view = destination.create_view(&Default::default());
                let header = [width, height, u32::from(depth), 0u32];
                let uniform_bytes: Vec<u8> =
                    header.into_iter().flat_map(u32::to_le_bytes).collect();
                let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("existing precision boundary parameters"),
                    contents: &uniform_bytes,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let layout = self.precision.get_bind_group_layout(0);
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("existing precision boundary bindings"),
                    layout: &layout,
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
                            resource: uniform.as_entire_binding(),
                        },
                    ],
                });
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("existing precision boundary"),
                });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("existing precision boundary"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&self.precision);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
                }
                let submission = self.context.queue.submit([encoder.finish()]);
                device
                    .poll(wgpu::PollType::Wait {
                        submission_index: Some(submission),
                        timeout: Some(std::time::Duration::from_secs(30)),
                    })
                    .map_err(|problem| {
                        format!("fullwide precision completion wait failed: {problem}")
                    })?;
                Ok(destination)
            })();
            let validation_error = pop_validation_scope_bounded(device, scope).map_err(|problem| {
                format!("fullwide precision scope completion failed: {problem}")
            });
            drop(scope_guard);
            self.context.ensure_healthy()?;
            if let Some(problem) = validation_error? {
                return Err(format!("fullwide precision validation failed: {problem}"));
            }
            precision_result
        }
    }

    fn quantize_cpu_to_existing_depth(image: &mut crate::render::Image, depth: u8) {
        if depth == 32 {
            return;
        }
        let levels = if depth == 8 { 255.0f32 } else { 65_535.0f32 };
        for pixel in &mut image.pixels {
            let old_alpha = pixel[3].clamp(0.0, 1.0);
            let alpha = ((old_alpha * levels + 0.5).floor()) / levels;
            for channel in &mut pixel[..3] {
                let straight = if old_alpha > 0.0 {
                    *channel / old_alpha
                } else {
                    0.0
                };
                *channel = ((straight.clamp(0.0, 1.0) * levels + 0.5).floor()) / levels * alpha;
            }
            pixel[3] = alpha;
        }
    }

    fn source_image(
        time: crate::document::Time,
        hdr: bool,
        extended: bool,
    ) -> crate::render::Image {
        let (width, height) = (37u32, 23u32);
        let pixels = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    let index = y * width + x;
                    let alpha = if index % 13 == 0 {
                        0.0
                    } else if index % 7 == 0 {
                        0.25
                    } else {
                        0.35 + ((index % 53) as f32 / 100.0)
                    };
                    if hdr && extended && index % 17 == 0 {
                        [1.25, 0.7, 1.5, 1.0]
                    } else {
                        let straight = [
                            (x % 17) as f32 / 16.0,
                            (y % 13) as f32 / 12.0,
                            ((x + y) % 19) as f32 / 18.0,
                        ];
                        [
                            straight[0] * alpha,
                            straight[1] * alpha,
                            straight[2] * alpha,
                            alpha,
                        ]
                    }
                })
            })
            .collect();
        crate::render::Image {
            role: crate::render::ImageRole::Color,
            width,
            height,
            time,
            pixels,
        }
    }

    fn cpu_effect(controls: ResolvedControls) -> crate::document::Effect {
        let mut effect = crate::effects::default_effect("turbulence_noise");
        effect.amount = f64::from(controls.amount);
        for (key, value) in [
            ("scale", controls.scale),
            ("speed", controls.speed),
            ("seed", controls.seed_parameter),
            ("octaves", controls.octaves),
            ("lacunarity", controls.lacunarity),
            ("persistence", controls.persistence),
            ("offset_x", controls.offset_x),
            ("offset_y", controls.offset_y),
            ("rotation", controls.rotation_degrees),
            ("phase", controls.pattern_phase),
        ] {
            effect.params.insert(key.into(), value);
        }
        effect
    }

    fn close_rendered_pixels(expected: &[[f32; 4]], actual: &[[f32; 4]], label: &str) {
        assert_eq!(expected.len(), actual.len());
        let mut max_abs = 0.0f32;
        let mut first_mismatch = None;
        for (index, (left, right)) in expected.iter().zip(actual).enumerate() {
            for channel in 0..4 {
                let delta = (left[channel] - right[channel]).abs();
                max_abs = max_abs.max(delta);
                if left[channel].to_bits() != right[channel].to_bits() && first_mismatch.is_none() {
                    first_mismatch = Some((index, channel, left[channel], right[channel]));
                }
            }
        }
        eprintln!("fullwide parity {label} max_abs={max_abs} first={first_mismatch:?}");
        assert!(
            first_mismatch.is_none(),
            "fullwide CPU parity mismatch in {label}: max_abs={max_abs}, first={first_mismatch:?}"
        );
    }

    fn native_controls(c: &str) -> ResolvedControls {
        match c {
            "default" => ResolvedControls {
                amount: 0.75,
                scale: 17.5,
                speed: 0.375,
                seed_parameter: 0.0,
                octaves: 4.0,
                lacunarity: 2.0,
                persistence: 0.5,
                offset_x: 0.0,
                offset_y: 0.0,
                rotation_degrees: 0.0,
                pattern_phase: 0.0,
            },
            "nondefault" => ResolvedControls {
                amount: 0.625,
                scale: 23.0,
                speed: -0.5,
                seed_parameter: 65_535.0,
                octaves: 3.0,
                lacunarity: 1.75,
                persistence: 0.35,
                offset_x: 0.0,
                offset_y: 0.0,
                rotation_degrees: 0.0,
                pattern_phase: 0.0,
            },
            "affine-phase" => ResolvedControls {
                amount: 0.4,
                scale: 11.25,
                speed: 0.125,
                seed_parameter: 257.0,
                octaves: 5.0,
                lacunarity: 1.25,
                persistence: 0.7,
                offset_x: 3.25,
                offset_y: -2.5,
                rotation_degrees: -37.5,
                pattern_phase: 0.125,
            },
            "phase-only" => ResolvedControls {
                amount: 1.0,
                scale: 31.5,
                speed: 0.25,
                seed_parameter: 1.0,
                octaves: 2.0,
                lacunarity: 1.5,
                persistence: 0.0,
                offset_x: 0.0,
                offset_y: 0.0,
                rotation_degrees: 0.0,
                pattern_phase: -0.375,
            },
            "negative-zero-persistence" => ResolvedControls {
                amount: 0.5,
                scale: 13.0,
                speed: 0.0,
                seed_parameter: 65_535.0,
                octaves: 4.0,
                lacunarity: 2.0,
                persistence: -0.0,
                offset_x: -0.0,
                offset_y: 0.0,
                rotation_degrees: -0.0,
                pattern_phase: 0.0,
            },
            _ => unreachable!("unknown native test case"),
        }
    }

    #[test]
    #[ignore = "requires native GPU backend; compares fullwide candidate with unchanged CPU Image effect at supported depths"]
    fn native_fullframe_turbulence_matches_cpu_effect_across_depth_hdr_and_domains() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let pipelines = NativePipelines::new(context.clone()).expect("candidate shader compiles");
        let time_pairs = [(13, 24), (301, 120)];
        for (case_index, name) in [
            "default",
            "nondefault",
            "affine-phase",
            "phase-only",
            "negative-zero-persistence",
        ]
        .into_iter()
        .enumerate()
        {
            let controls = native_controls(name);
            let time = crate::document::Time::new(
                time_pairs[case_index % time_pairs.len()].0,
                time_pairs[case_index % time_pairs.len()].1,
            )
            .unwrap();
            let params =
                prepare_params(37, 23, time.num as f64 / time.den as f64, controls).unwrap();
            let effect = cpu_effect(controls);
            for hdr in [false, true] {
                for depth in [8u8, 16, 32] {
                    let input = source_image(time, hdr, depth == 32);
                    let mut expected = input.clone();
                    crate::effects::try_apply_precision(
                        &mut expected,
                        std::slice::from_ref(&effect),
                        hdr,
                    )
                    .expect("CPU reference effect and precision oracle succeed");
                    quantize_cpu_to_existing_depth(&mut expected, depth);
                    let source_frame = crate::gpu_frame::GpuFrame::upload_image(&input, depth, hdr)
                        .expect("test source upload");
                    let actual = pipelines
                        .dispatch(&source_frame, context.clone(), params, &|| false)
                        .expect("fullwide device dispatch")
                        .readback_image()
                        .expect("explicit test readback");
                    close_rendered_pixels(
                        &expected.pixels,
                        &actual.pixels,
                        &format!(
                            "{name}/time={}/{} depth={depth} hdr={hdr}",
                            time.num, time.den
                        ),
                    );
                }
            }
        }
    }

    type BitwiseDiagnostic = (usize, f32, Option<(usize, usize, f32, f32)>);

    fn bitwise_diagnostic(expected: &[[f32; 4]], actual: &[[f32; 4]]) -> BitwiseDiagnostic {
        assert_eq!(expected.len(), actual.len());
        let mut mismatches = 0usize;
        let mut max_abs = 0.0f32;
        let mut first = None;
        for (index, (left, right)) in expected.iter().zip(actual).enumerate() {
            for channel in 0..4 {
                max_abs = max_abs.max((left[channel] - right[channel]).abs());
                if left[channel].to_bits() != right[channel].to_bits() {
                    mismatches += 1;
                    if first.is_none() {
                        first = Some((index, channel, left[channel], right[channel]));
                    }
                }
            }
        }
        (mismatches, max_abs, first)
    }

    #[test]
    #[ignore = "requires native GPU backend; collects all 30 exact-bit full-frame comparisons before applying the unchanged gate"]
    fn native_fullframe_turbulence_diagnostic_collects_all_cases_before_exact_gate() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let pipelines = NativePipelines::new(context.clone()).expect("candidate shader compiles");
        let time_pairs = [(13, 24), (301, 120)];
        let mut failures = Vec::new();
        for (case_index, name) in [
            "default",
            "nondefault",
            "affine-phase",
            "phase-only",
            "negative-zero-persistence",
        ]
        .into_iter()
        .enumerate()
        {
            let controls = native_controls(name);
            let time = crate::document::Time::new(
                time_pairs[case_index % time_pairs.len()].0,
                time_pairs[case_index % time_pairs.len()].1,
            )
            .unwrap();
            let params = prepare_params(37, 23, time.num as f64 / time.den as f64, controls)
                .expect("known legal controls prepare");
            let effect = cpu_effect(controls);
            for hdr in [false, true] {
                for depth in [8u8, 16, 32] {
                    let input = source_image(time, hdr, depth == 32);
                    let mut expected = input.clone();
                    crate::effects::try_apply_precision(
                        &mut expected,
                        std::slice::from_ref(&effect),
                        hdr,
                    )
                    .expect("CPU reference effect and precision oracle succeed");
                    quantize_cpu_to_existing_depth(&mut expected, depth);
                    let source_frame = crate::gpu_frame::GpuFrame::upload_image(&input, depth, hdr)
                        .expect("test source upload");
                    let actual = pipelines
                        .dispatch(&source_frame, context.clone(), params, &|| false)
                        .expect("fullwide device dispatch")
                        .readback_image()
                        .expect("explicit test readback");
                    let (mismatch_count, max_abs, first) =
                        bitwise_diagnostic(&expected.pixels, &actual.pixels);
                    eprintln!(
                        "fullwide exact diagnostic case={name} time={}/{} depth={depth} hdr={hdr} mismatching_channels={mismatch_count} max_abs={max_abs} first={first:?} stage=fullwide_plus_existing_precision",
                        time.num, time.den
                    );
                    if mismatch_count != 0 {
                        failures.push(format!(
                            "{name}/time={}/{} depth={depth} hdr={hdr}: {mismatch_count} differing channels, max_abs={max_abs}, first={first:?}",
                            time.num, time.den
                        ));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "unchanged exact-bit full-frame gate failed after collecting all 30 cases: {failures:#?}"
        );
    }

    #[test]
    #[ignore = "requires native GPU backend; isolates generator and existing precision-stage outputs without changing either oracle"]
    fn native_fullwide_generator_and_precision_stage_isolation_diagnostic() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let pipelines = NativePipelines::new(context.clone()).expect("candidate shader compiles");
        let time_pairs = [(13, 24), (301, 120)];
        let mut generator_failures = Vec::new();
        for (case_index, name) in [
            "default",
            "nondefault",
            "affine-phase",
            "phase-only",
            "negative-zero-persistence",
        ]
        .into_iter()
        .enumerate()
        {
            let time = crate::document::Time::new(
                time_pairs[case_index % time_pairs.len()].0,
                time_pairs[case_index % time_pairs.len()].1,
            )
            .unwrap();
            let controls = native_controls(name);
            for (source_label, hdr, amount) in [
                ("black-opaque-generator", false, 1.0),
                ("matrix-source-mix", false, controls.amount),
                ("matrix-source-mix", true, controls.amount),
            ] {
                let mut stage_controls = controls;
                stage_controls.amount = amount;
                let params =
                    prepare_params(37, 23, time.num as f64 / time.den as f64, stage_controls)
                        .expect("known legal controls prepare");
                let effect = cpu_effect(stage_controls);
                let input_image = if source_label == "black-opaque-generator" {
                    let mut image = source_image(time, false, false);
                    image.pixels.fill([0.0, 0.0, 0.0, 1.0]);
                    image
                } else {
                    source_image(time, hdr, true)
                };
                let mut expected = input_image.clone();
                crate::effects::try_apply_precision(
                    &mut expected,
                    std::slice::from_ref(&effect),
                    hdr,
                )
                .expect("CPU reference effect oracle succeeds");
                let input = crate::gpu_frame::GpuFrame::upload_image(&input_image, 32, hdr)
                    .expect("32-bit diagnostic source upload");
                let actual = pipelines
                    .dispatch(&input, context.clone(), params, &|| false)
                    .expect("32-bit generator/mix dispatch; no precision stage runs")
                    .readback_image()
                    .expect("32-bit generator/mix readback");
                let (mismatch_count, max_abs, first) =
                    bitwise_diagnostic(&expected.pixels, &actual.pixels);
                eprintln!(
                    "fullwide 32-bit case={name} time={}/{} source={source_label} hdr={hdr} mismatching_channels={mismatch_count} max_abs={max_abs} first={first:?} stage={}",
                    time.num,
                    time.den,
                    if source_label == "black-opaque-generator" { "generator_only" } else { "generator_plus_source_mix" }
                );
                if mismatch_count != 0 {
                    generator_failures.push(format!(
                        "{name}/time={}/{} source={source_label} hdr={hdr}: {mismatch_count} differing channels, max_abs={max_abs}, first={first:?}",
                        time.num, time.den
                    ));
                }
            }
        }

        let mut precision_failures = Vec::new();
        let time = crate::document::Time::new(13, 24).unwrap();
        for depth in [8u8, 16] {
            for hdr in [false, true] {
                let source = source_image(time, hdr, false);
                let input = crate::gpu_frame::GpuFrame::upload_image(&source, depth, hdr)
                    .expect("precision-isolation source upload");
                let source_readback = input
                    .readback_image()
                    .expect("precision CPU source readback");
                let mut authoritative = source_readback.clone();
                let mut document = crate::editor::blank();
                crate::precision::set(&mut document, u32::from(depth))
                    .expect("valid precision depth");
                for pixel in &mut authoritative.pixels {
                    crate::precision::pixel(&document, pixel);
                }
                let mut historical_helper = source_readback;
                quantize_cpu_to_existing_depth(&mut historical_helper, depth);
                let precision_output = pipelines
                    .apply_precision(input.texture(), input.width(), input.height(), depth)
                    .expect("existing precision-only dispatch");
                let output_frame = crate::gpu_frame::GpuFrame::from_texture(
                    context.clone(),
                    precision_output,
                    input.width(),
                    input.height(),
                    input.time(),
                    input.role(),
                    depth,
                    hdr,
                )
                .expect("precision-only output frame");
                let actual = output_frame
                    .readback_image()
                    .expect("precision-only explicit readback");
                let (mismatch_count, max_abs, first) =
                    bitwise_diagnostic(&authoritative.pixels, &actual.pixels);
                let (history_count, history_max, history_first) =
                    bitwise_diagnostic(&historical_helper.pixels, &actual.pixels);
                eprintln!(
                    "precision-only depth={depth} hdr={hdr} authoritative_cpu_mismatches={mismatch_count} max_abs={max_abs} first={first:?} historical_floor_bias_mismatches={history_count} max_abs={history_max} first={history_first:?}",
                );
                if mismatch_count != 0 {
                    precision_failures.push(format!(
                        "depth={depth} hdr={hdr}: {mismatch_count} differing channels from precision::pixel, max_abs={max_abs}, first={first:?}"
                    ));
                }
            }
        }
        assert!(
            generator_failures.is_empty() && precision_failures.is_empty(),
            "stage isolation is diagnostic only; exact mismatches: generator={generator_failures:#?}, precision={precision_failures:#?}"
        );
    }

    #[test]
    fn precision_boundary_wgsl_validates_with_naga() {
        let source = crate::gpu_effects::PRECISION_WGSL;
        assert_eq!(
            source.as_bytes(),
            include_bytes!("precision_boundary_candidate.wgsl"),
            "the tested WGSL bytes must match the recorded candidate constant"
        );
        let module = wgpu::naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("precision boundary WGSL validates");
        assert_eq!(module.entry_points.len(), 1);
        assert_eq!(
            module.entry_points[0].stage,
            wgpu::naga::ShaderStage::Compute
        );
    }

    #[test]
    fn precision_unit_identities_preserve_finite_positive_binary32_bits() {
        let source = crate::gpu_effects::PRECISION_WGSL;
        let mul = source
            .split("fn f32_mul_bits")
            .nth(1)
            .unwrap()
            .split("fn f32_div_bits")
            .next()
            .unwrap();
        let div = source
            .split("fn f32_div_bits")
            .nth(1)
            .unwrap()
            .split("// Rust f32::round")
            .next()
            .unwrap();
        assert!(
            mul.find("if (ab & 0x7fffffffu) == 0u").unwrap()
                < mul.find("bb == 0x3f800000u").unwrap()
        );
        assert!(mul.find("((ab >> 23u) & 255u) != 255u").is_some());
        assert!(mul.find("((bb >> 23u) & 255u) != 255u").is_some());
        assert!(
            div.find("if (ab & 0x7fffffffu) == 0u").unwrap()
                < div.find("bb == 0x3f800000u").unwrap()
        );
        assert!(div.find("((ab >> 23u) & 255u) != 255u").is_some());

        let one = 1.0f32.to_bits();
        let finite_positive = [
            0x0000_0001u32,
            0x0000_0002,
            0x003f_ffff,
            0x0080_0000,
            0x0080_0001,
            0x3f00_0000,
            0x3f80_0000,
            0x3f80_0001,
            0x7f7f_fffe,
            0x7f7f_ffff,
        ];
        for bits in finite_positive {
            let value = f32::from_bits(bits);
            assert_eq!(
                (value * 1.0).to_bits(),
                bits,
                "multiply right identity {bits:#010x}"
            );
            assert_eq!(
                (1.0 * value).to_bits(),
                bits,
                "multiply left identity {bits:#010x}"
            );
            assert_eq!(
                (value / 1.0).to_bits(),
                bits,
                "division identity {bits:#010x}"
            );
        }
        for nonfinite in [0x7f80_0000u32, 0x7fc0_0001, 0xff80_0000, 0xffc0_0001] {
            assert_eq!((nonfinite >> 23) & 255, 255);
        }
        // The pre-existing zero classification remains ahead of the identity
        // fast path; callers continue handling channel signs outside helpers.
        assert_eq!((-0.0f32).to_bits() & 0x7fff_ffff, 0);
        assert_eq!(one, 0x3f80_0000);
    }

    #[test]
    fn precision_premultiply_all_codes_match_independent_f64_product() {
        for levels in [255u32, 65535] {
            let alpha_codes = [
                0,
                1,
                2,
                3,
                levels / 2 - 1,
                levels / 2,
                levels / 2 + 1,
                levels - 3,
                levels - 2,
                levels - 1,
                levels,
            ];
            for alpha_code in alpha_codes {
                // These f32 operands mirror exact code/levels quantization. The
                // denominator is at most 16 bits, so f64 division carries ample
                // guard precision before the final binary32 conversion.
                let alpha = (f64::from(alpha_code) / f64::from(levels)) as f32;
                for code in 0..=levels {
                    let unit = (f64::from(code) / f64::from(levels)) as f32;
                    let actual = unit * alpha;
                    // Product of two binary32 significands is exact in f64
                    // (at most 48 significant bits), then rounded once to f32.
                    let expected = (f64::from(unit) * f64::from(alpha)) as f32;
                    assert_eq!(
                        actual.to_bits(),
                        expected.to_bits(),
                        "levels={levels} code={code} alpha={alpha_code}"
                    );
                    if code != 0 && alpha_code != 0 {
                        assert!(
                            actual >= f32::MIN_POSITIVE,
                            "normal-product bound: levels={levels} code={code} alpha={alpha_code}"
                        );
                    } else {
                        assert_eq!(actual.to_bits(), 0);
                    }
                }
            }
        }
    }

    #[test]
    fn authoritative_precision_ieee_golden_vectors() {
        let mut document = crate::editor::blank();
        for (depth, expected) in [
            (8u32, [0x3e810183u32, 0x80000000, 0x3f008081, 0x3f008081]),
            (16u32, [0x3e800100u32, 0x80000000, 0x3f000080, 0x3f000080]),
        ] {
            crate::precision::set(&mut document, depth).unwrap();
            let mut pixel = [0.25f32, -0.0, 0.875, 0.5];
            crate::precision::pixel(&document, &mut pixel);
            assert_eq!(pixel.map(f32::to_bits), expected, "depth={depth}");
        }
    }

    struct PrecisionBenchmarkPipelines {
        context: Arc<crate::gpu_context::GpuContext>,
        candidate: wgpu::ComputePipeline,
        baseline: wgpu::ComputePipeline,
        compile_ms: f64,
    }

    impl PrecisionBenchmarkPipelines {
        fn new(context: Arc<crate::gpu_context::GpuContext>) -> std::result::Result<Self, String> {
            Self::create(context, true)
        }

        fn new_precheck(
            context: Arc<crate::gpu_context::GpuContext>,
        ) -> std::result::Result<Self, String> {
            Self::create(context, false)
        }

        fn create(
            context: Arc<crate::gpu_context::GpuContext>,
            measure_pipeline_setup: bool,
        ) -> std::result::Result<Self, String> {
            context.ensure_healthy()?;
            let started = measure_pipeline_setup.then(std::time::Instant::now);
            let device = &context.device;
            let _guard = context.pipeline_lock.lock().map_err(|_| {
                "GPU pipeline lock poisoned during precision benchmark setup".to_owned()
            })?;
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let candidate_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("precision v10 candidate benchmark shader"),
                source: wgpu::ShaderSource::Wgsl(crate::gpu_effects::PRECISION_WGSL.into()),
            });
            let candidate = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("precision v10 candidate benchmark pipeline"),
                layout: None,
                module: &candidate_module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
            let baseline_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("validated v9 precision baseline benchmark shader"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("precision_boundary_baseline.wgsl").into(),
                ),
            });
            let baseline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("validated v9 precision baseline benchmark pipeline"),
                layout: None,
                module: &baseline_module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
            if let Some(problem) = pop_validation_scope_bounded(device, scope)? {
                return Err(format!(
                    "precision benchmark pipeline validation failed: {problem}"
                ));
            }
            context.ensure_healthy()?;
            Ok(Self {
                context: context.clone(),
                candidate,
                baseline,
                compile_ms: started.map_or(0.0, |started| started.elapsed().as_secs_f64() * 1000.0),
            })
        }

        fn bindings(
            &self,
            pipeline: &wgpu::ComputePipeline,
            input: &wgpu::Texture,
            output: &wgpu::Texture,
            width: u32,
            height: u32,
            depth: u8,
        ) -> wgpu::BindGroup {
            let device = &self.context.device;
            let source_view = input.create_view(&Default::default());
            let output_view = output.create_view(&Default::default());
            let header = [width, height, u32::from(depth), 0u32];
            let uniform_bytes: Vec<u8> = header.into_iter().flat_map(u32::to_le_bytes).collect();
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("precision benchmark parameters"),
                contents: &uniform_bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("precision benchmark bindings"),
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
                        resource: uniform.as_entire_binding(),
                    },
                ],
            })
        }

        fn dispatch_complete(
            &self,
            pipeline: &wgpu::ComputePipeline,
            bindings: &wgpu::BindGroup,
            width: u32,
            height: u32,
        ) {
            let device = &self.context.device;
            let uploads_before = crate::gpu_frame::cpu_image_upload_calls();
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("fenced precision boundary benchmark dispatch"),
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("fenced precision boundary benchmark dispatch"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bindings, &[]);
                pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
            }
            let submission = self.context.queue.submit([encoder.finish()]);
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(std::time::Duration::from_secs(30)),
                })
                .expect("precision benchmark GPU completion fence");
            assert_eq!(
                crate::gpu_frame::cpu_image_upload_calls(),
                uploads_before,
                "precision dispatch must not upload CPU pixels"
            );
        }

        fn sample(
            &self,
            pipeline: &wgpu::ComputePipeline,
            bindings: &wgpu::BindGroup,
            width: u32,
            height: u32,
        ) -> f64 {
            let started = std::time::Instant::now();
            self.dispatch_complete(pipeline, bindings, width, height);
            started.elapsed().as_secs_f64() * 1000.0
        }
    }

    fn precision_benchmark_image(width: u32, height: u32) -> crate::render::Image {
        let time = crate::document::Time::new(13, 24).expect("benchmark time");
        let alphas = [0.35f32, 0.38, 0.87, 1.0];
        let pixels = (0..width as usize * height as usize)
            .map(|index| {
                let alpha = alphas[index % alphas.len()];
                let straight = [
                    ((index * 37 % 281) as f32 / 200.0) - 0.2,
                    ((index * 53 % 263) as f32 / 190.0) - 0.15,
                    ((index * 97 % 239) as f32 / 180.0) - 0.1,
                ];
                [
                    straight[0] * alpha,
                    straight[1] * alpha,
                    straight[2] * alpha,
                    alpha,
                ]
            })
            .collect();
        crate::render::Image {
            role: crate::render::ImageRole::Color,
            width,
            height,
            time,
            pixels,
        }
    }

    fn precision_benchmark_mismatch(
        image: &crate::render::Image,
        actual: &[[f32; 4]],
        document: &crate::document::Document,
    ) -> PrecisionBenchmarkPixelDiagnostic {
        assert_eq!(image.pixels.len(), actual.len());
        let mut mismatches = 0usize;
        let mut max_abs = 0.0f32;
        let mut first = None;
        for (pixel_index, (source, observed)) in image.pixels.iter().zip(actual).enumerate() {
            let mut expected = *source;
            crate::precision::pixel(document, &mut expected);
            for (channel, (expected_channel, observed_channel)) in expected
                .into_iter()
                .zip(observed.iter().copied())
                .enumerate()
            {
                if expected_channel.to_bits() != observed_channel.to_bits() {
                    mismatches += 1;
                    max_abs = max_abs.max((expected_channel - observed_channel).abs());
                    first.get_or_insert((pixel_index, channel, expected_channel, observed_channel));
                }
            }
        }
        (mismatches, max_abs, first)
    }

    type PrecisionBenchmarkPixelDiagnostic = (usize, f32, Option<(usize, usize, f32, f32)>);

    fn precision_benchmark_mean(samples: &[f64]) -> f64 {
        assert_eq!(samples.len(), 20, "each ABBA arm has 20 samples");
        samples.iter().sum::<f64>() / 20.0
    }

    fn precision_benchmark_median(samples: &[f64]) -> f64 {
        let mut sorted = samples.to_vec();
        sorted.sort_by(f64::total_cmp);
        let middle = sorted.len() / 2;
        if sorted.len().is_multiple_of(2) {
            (sorted[middle - 1] + sorted[middle]) / 2.0
        } else {
            sorted[middle]
        }
    }

    #[test]
    #[ignore = "native fenced precision-only cost diagnostic; test-only source, not GUI cadence"]
    fn native_precision_boundary_hd_uhd_fenced_benchmark() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let precheck_pipelines = PrecisionBenchmarkPipelines::new_precheck(context.clone())
            .expect("v9 and v10 precheck pipelines compile");
        for (width, height) in [(1920u32, 1080u32), (3840u32, 2160u32)] {
            for depth in [8u8, 16] {
                let case_setup = std::time::Instant::now();
                let image = precision_benchmark_image(width, height);
                let input = crate::gpu_frame::GpuFrame::upload_image(&image, depth, true)
                    .expect("benchmark input upload outside the timed samples");
                let output_a = Arc::new(crate::gpu_frame::create_frame_texture(
                    &context,
                    width,
                    height,
                    "precision v10 precheck output",
                ));
                let output_b = Arc::new(crate::gpu_frame::create_frame_texture(
                    &context,
                    width,
                    height,
                    "precision v9 precheck output",
                ));
                let bindings_a = precheck_pipelines.bindings(
                    &precheck_pipelines.candidate,
                    input.texture(),
                    &output_a,
                    width,
                    height,
                    depth,
                );
                let bindings_b = precheck_pipelines.bindings(
                    &precheck_pipelines.baseline,
                    input.texture(),
                    &output_b,
                    width,
                    height,
                    depth,
                );
                let frame_a = crate::gpu_frame::GpuFrame::from_texture(
                    context.clone(),
                    output_a,
                    width,
                    height,
                    image.time,
                    image.role,
                    depth,
                    true,
                )
                .expect("candidate output frame");
                let frame_b = crate::gpu_frame::GpuFrame::from_texture(
                    context.clone(),
                    output_b,
                    width,
                    height,
                    image.time,
                    image.role,
                    depth,
                    true,
                )
                .expect("baseline output frame");
                let case_setup_ms = case_setup.elapsed().as_secs_f64() * 1000.0;

                precheck_pipelines.dispatch_complete(
                    &precheck_pipelines.candidate,
                    &bindings_a,
                    width,
                    height,
                );
                precheck_pipelines.dispatch_complete(
                    &precheck_pipelines.baseline,
                    &bindings_b,
                    width,
                    height,
                );

                // Validate both shader outputs against the authoritative CPU
                // oracle and against each other before warmups or ABBA samples.
                // Explicit GPU readbacks remain outside the timer.
                let mut document = crate::editor::blank();
                crate::precision::set(&mut document, u32::from(depth))
                    .expect("benchmark precision depth");
                let candidate_output = frame_a
                    .readback_image()
                    .expect("candidate correctness readback outside timings");
                let (candidate_mismatches, candidate_max_abs, candidate_first) =
                    precision_benchmark_mismatch(&image, &candidate_output.pixels, &document);
                let baseline_output = frame_b
                    .readback_image()
                    .expect("validated v9 baseline correctness readback outside timings");
                let (baseline_mismatches, baseline_max_abs, baseline_first) =
                    precision_benchmark_mismatch(&image, &baseline_output.pixels, &document);
                let pair_mismatches = candidate_output
                    .pixels
                    .iter()
                    .zip(&baseline_output.pixels)
                    .flat_map(|(v10, v9)| v10.iter().zip(v9))
                    .filter(|(v10, v9)| v10.to_bits() != v9.to_bits())
                    .count();
                println!(
                    "PRECISION_BENCH_PRECHECK {}",
                    serde_json::json!({
                        "width": width,
                        "height": height,
                        "depth": depth,
                        "v10_candidate_cpu_reference_mismatches": candidate_mismatches,
                        "v10_candidate_cpu_reference_max_abs": candidate_max_abs,
                        "v10_candidate_cpu_reference_first": candidate_first,
                        "v9_baseline_cpu_reference_mismatches": baseline_mismatches,
                        "v9_baseline_cpu_reference_max_abs": baseline_max_abs,
                        "v9_baseline_cpu_reference_first": baseline_first,
                        "v9_vs_v10_bit_mismatches": pair_mismatches
                    })
                );
                assert_eq!(
                    candidate_mismatches, 0,
                    "v10 CPU oracle precheck before timing"
                );
                assert_eq!(
                    baseline_mismatches, 0,
                    "v9 CPU oracle precheck before timing"
                );
                assert_eq!(
                    pair_mismatches, 0,
                    "v9 and v10 outputs must be bit-identical before timing"
                );
                drop(candidate_output);
                drop(baseline_output);
                drop(frame_a);
                drop(frame_b);
                drop(bindings_a);
                drop(bindings_b);

                // Set up fresh benchmark pipelines only after both shader arms
                // pass their CPU oracle and bitwise parity prechecks.
                let pipelines = PrecisionBenchmarkPipelines::new(context.clone())
                    .expect("validated v9 and v10 benchmark pipelines compile");
                let timed_output_a = Arc::new(crate::gpu_frame::create_frame_texture(
                    &context,
                    width,
                    height,
                    "precision v10 timed output",
                ));
                let timed_output_b = Arc::new(crate::gpu_frame::create_frame_texture(
                    &context,
                    width,
                    height,
                    "precision v9 timed output",
                ));
                let timed_bindings_a = pipelines.bindings(
                    &pipelines.candidate,
                    input.texture(),
                    &timed_output_a,
                    width,
                    height,
                    depth,
                );
                let timed_bindings_b = pipelines.bindings(
                    &pipelines.baseline,
                    input.texture(),
                    &timed_output_b,
                    width,
                    height,
                    depth,
                );
                let first_dispatch_a =
                    pipelines.sample(&pipelines.candidate, &timed_bindings_a, width, height);
                let first_dispatch_b =
                    pipelines.sample(&pipelines.baseline, &timed_bindings_b, width, height);

                let warmup_a: Vec<f64> = (0..3)
                    .map(|_| {
                        pipelines.sample(&pipelines.candidate, &timed_bindings_a, width, height)
                    })
                    .collect();
                let warmup_b: Vec<f64> = (0..3)
                    .map(|_| {
                        pipelines.sample(&pipelines.baseline, &timed_bindings_b, width, height)
                    })
                    .collect();
                let mut measured_v9 = Vec::with_capacity(20);
                let mut measured_v10 = Vec::with_capacity(20);
                let mut order = String::with_capacity(40);
                for _ in 0..10 {
                    // A is the exact registered v9 shader; B is the v10 candidate.
                    for v10_arm in [false, true, true, false] {
                        if v10_arm {
                            measured_v10.push(pipelines.sample(
                                &pipelines.candidate,
                                &timed_bindings_a,
                                width,
                                height,
                            ));
                            order.push('B');
                        } else {
                            measured_v9.push(pipelines.sample(
                                &pipelines.baseline,
                                &timed_bindings_b,
                                width,
                                height,
                            ));
                            order.push('A');
                        }
                    }
                }

                // Validate the exact fresh output textures used by every timed
                // sample. Readback stays outside timing and uses the same CPU
                // oracle and v9/v10 bit-parity gate as the untimed precheck.
                drop(timed_bindings_a);
                drop(timed_bindings_b);
                let timed_frame_a = crate::gpu_frame::GpuFrame::from_texture(
                    context.clone(),
                    timed_output_a,
                    width,
                    height,
                    image.time,
                    image.role,
                    depth,
                    true,
                )
                .expect("timed v10 candidate output frame");
                let timed_frame_b = crate::gpu_frame::GpuFrame::from_texture(
                    context.clone(),
                    timed_output_b,
                    width,
                    height,
                    image.time,
                    image.role,
                    depth,
                    true,
                )
                .expect("timed v9 baseline output frame");
                let post_candidate_output = timed_frame_a
                    .readback_image()
                    .expect("timed v10 output correctness readback outside timing");
                let (post_candidate_mismatches, post_candidate_max_abs, post_candidate_first) =
                    precision_benchmark_mismatch(&image, &post_candidate_output.pixels, &document);
                let post_baseline_output = timed_frame_b
                    .readback_image()
                    .expect("timed v9 output correctness readback outside timing");
                let (post_baseline_mismatches, post_baseline_max_abs, post_baseline_first) =
                    precision_benchmark_mismatch(&image, &post_baseline_output.pixels, &document);
                let post_pair_mismatches = post_candidate_output
                    .pixels
                    .iter()
                    .zip(&post_baseline_output.pixels)
                    .flat_map(|(v10, v9)| v10.iter().zip(v9))
                    .filter(|(v10, v9)| v10.to_bits() != v9.to_bits())
                    .count();
                println!(
                    "PRECISION_BENCH_POSTCHECK {}",
                    serde_json::json!({
                        "width": width,
                        "height": height,
                        "depth": depth,
                        "v10_candidate_cpu_reference_mismatches": post_candidate_mismatches,
                        "v10_candidate_cpu_reference_max_abs": post_candidate_max_abs,
                        "v10_candidate_cpu_reference_first": post_candidate_first,
                        "v9_baseline_cpu_reference_mismatches": post_baseline_mismatches,
                        "v9_baseline_cpu_reference_max_abs": post_baseline_max_abs,
                        "v9_baseline_cpu_reference_first": post_baseline_first,
                        "v9_vs_v10_bit_mismatches": post_pair_mismatches
                    })
                );
                assert_eq!(post_candidate_mismatches, 0, "timed v10 CPU oracle check");
                assert_eq!(post_baseline_mismatches, 0, "timed v9 CPU oracle check");
                assert_eq!(post_pair_mismatches, 0, "timed v9/v10 bit parity check");
                drop(post_candidate_output);
                drop(post_baseline_output);
                drop(timed_frame_a);
                drop(timed_frame_b);

                let mut benchmark_record = serde_json::json!({
                    "width": width,
                    "height": height,
                    "depth": depth,
                    "hdr": true,
                    "alpha_values": [0.35, 0.38, 0.87, 1.0],
                    "adapter": context.adapter_info.name,
                    "comparison": "validated v9 exact registered precision shader (A) versus v10 bounded-division candidate (B)",
                    "v9_baseline_shader_sha256": "eb33b69a2aaddb0916eb148ee42abd3e1acb51e0f6ac4ff95de52ccdc236cbe6",
                    "v10_candidate_shader_sha256": "0fe15495bb2891eb9d1eb9172805b00ce6a0e9891aa2039e67ed3e5ae43a538b",
                    "gpu_timestamps": false,
                    "timed_scope": "command_encoder_creation_through_queue_submit_and_matching_submission_completion_wait",
                    "pipeline_compile_ms_pair": pipelines.compile_ms,
                    "first_dispatch_scope_note": "fresh pipeline objects after correctness precheck; precheck has already warmed device/driver code paths, so this is not an OS-cold measurement",
                    "case_source_upload_texture_binding_setup_ms": case_setup_ms,
                    "v9_first_dispatch_after_pipeline_setup_ms": first_dispatch_b,
                    "v10_first_dispatch_after_pipeline_setup_ms": first_dispatch_a,
                    "v9_warmup_ms": warmup_b,
                    "v10_warmup_ms": warmup_a,
                    "abba_blocks": 10,
                    "samples_per_arm": 20
                });
                benchmark_record.as_object_mut().expect("benchmark JSON object").extend(
                    serde_json::json!({
                        "measured_order": order,
                        "A_arm": "v9 validated exact shader",
                        "B_arm": "v10 candidate shader",
                        "v9_samples_ms": measured_v9,
                        "v10_samples_ms": measured_v10,
                        "median_convention": "sort ascending; odd middle, even mean of two middle samples",
                        "v9_mean_ms": precision_benchmark_mean(&measured_v9),
                        "v10_mean_ms": precision_benchmark_mean(&measured_v10),
                        "v9_median_ms": precision_benchmark_median(&measured_v9),
                        "v10_median_ms": precision_benchmark_median(&measured_v10),
                        "v10_over_v9_median": precision_benchmark_median(&measured_v10) / precision_benchmark_median(&measured_v9),
                        "v9_cpu_reference_mismatches": baseline_mismatches,
                        "v9_cpu_reference_max_abs": baseline_max_abs,
                        "v9_cpu_reference_first": baseline_first,
                        "v10_cpu_reference_mismatches": candidate_mismatches,
                        "v10_cpu_reference_max_abs": candidate_max_abs,
                        "v10_cpu_reference_first": candidate_first
                    })
                    .as_object()
                    .expect("benchmark JSON object")
                    .clone(),
                );
                benchmark_record
                    .as_object_mut()
                    .expect("benchmark JSON object")
                    .extend(
                        serde_json::json!({
                            "v9_vs_v10_bit_mismatches": pair_mismatches,
                            "post_timing_v9_cpu_reference_mismatches": post_baseline_mismatches,
                            "post_timing_v10_cpu_reference_mismatches": post_candidate_mismatches,
                            "post_timing_v9_vs_v10_bit_mismatches": post_pair_mismatches,
                            "uploads_inside_timed_scope": 0,
                            "readbacks_inside_timed_scope": 0,
                            "peak_live_gpu_textures": 3,
                            "source_media_or_gui_cadence": false
                        })
                        .as_object()
                        .expect("benchmark JSON object")
                        .clone(),
                    );
                println!("PRECISION_BOUNDARY_BENCH {}", benchmark_record);
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks integer IEEE precision emulation against authoritative precision::pixel"]
    fn native_precision_every_code_neighbors_match_authoritative_cpu() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let pipelines = NativePipelines::new(context.clone()).expect("candidate shader compiles");
        let mut failures = Vec::new();
        for depth in [8u8, 16] {
            let levels = if depth == 8 { 255u32 } else { 65_535u32 };
            let alphas = [0.35f32, 0.38, 0.87, 1.0];
            let mut pixels = Vec::with_capacity(levels as usize * alphas.len() + 9);
            for code in 0..levels {
                let boundary = (code as f32 + 0.5) / levels as f32;
                for alpha in alphas {
                    let center = alpha * boundary;
                    let bits = center.to_bits();
                    let neighbors = [
                        f32::from_bits(bits.saturating_sub(1)),
                        center,
                        f32::from_bits(bits.saturating_add(1)),
                    ];
                    pixels.push([neighbors[0], neighbors[1], neighbors[2], alpha]);
                }
            }
            let smallest_subnormal = f32::from_bits(1);
            pixels.extend([
                [0.0, 0.0, 0.0, 0.0],
                [-0.0, 0.0, -0.0, -0.0],
                [
                    smallest_subnormal,
                    0.0,
                    -smallest_subnormal,
                    smallest_subnormal,
                ],
                [-0.25, 0.5, 2.0, 0.35],
                [2.0, -0.25, 0.125, 0.87],
                [0.2, -0.4, 0.1, -0.35],
                [0.5, 0.25, 0.125, 1.5],
                [0.0, 0.0, 0.0, 1.0],
                [-0.0, -0.0, -0.0, 1.0],
            ]);
            assert_eq!(pixels.len(), levels as usize * alphas.len() + 9);
            assert!(pixels.len() <= 270_000, "threshold fixture is bounded");
            let width = 4096u32;
            let height = (pixels.len() as u32).div_ceil(width);
            let padded_len = usize::try_from(width * height).expect("bounded dimensions");
            assert!(padded_len <= 270_000, "padded threshold fixture is bounded");
            pixels.resize(padded_len, [0.0; 4]);
            let image = crate::render::Image {
                role: crate::render::ImageRole::Color,
                width,
                height,
                time: crate::document::Time::new(0, 1).unwrap(),
                pixels,
            };
            let input = crate::gpu_frame::GpuFrame::upload_image(&image, depth, false)
                .expect("finite threshold fixture upload");
            let source = input.readback_image().expect("read uploaded source texels");
            let special_base = levels as usize * alphas.len();
            assert_eq!(
                source.pixels[special_base + 1].map(f32::to_bits),
                image.pixels[special_base + 1].map(f32::to_bits),
                "RGBA32F storage must preserve signed zero and subnormal source bits",
            );
            assert_eq!(
                source.pixels[special_base + 2].map(f32::to_bits),
                image.pixels[special_base + 2].map(f32::to_bits),
                "RGBA32F storage must preserve subnormal channel and alpha bits",
            );
            let mut authoritative = source.clone();
            let mut document = crate::editor::blank();
            crate::precision::set(&mut document, u32::from(depth)).unwrap();
            for pixel in &mut authoritative.pixels {
                crate::precision::pixel(&document, pixel);
            }
            let mut historical_helper = source;
            quantize_cpu_to_existing_depth(&mut historical_helper, depth);
            let output_texture = pipelines
                .apply_precision(input.texture(), width, height, depth)
                .expect("precision-only candidate dispatch");
            let actual = crate::gpu_frame::GpuFrame::from_texture(
                context.clone(),
                output_texture,
                width,
                height,
                input.time(),
                input.role(),
                depth,
                false,
            )
            .expect("precision candidate frame")
            .readback_image()
            .expect("precision candidate readback");
            let (cpu_count, cpu_max, cpu_first) =
                bitwise_diagnostic(&authoritative.pixels, &actual.pixels);
            let (history_count, history_max, history_first) =
                bitwise_diagnostic(&historical_helper.pixels, &actual.pixels);
            eprintln!("authoritative precision neighbors depth={depth} pixels={} cpu_mismatches={cpu_count} max_abs={cpu_max} first={cpu_first:?} historical_helper_mismatches={history_count} max_abs={history_max} first={history_first:?}", actual.pixels.len());
            if cpu_count != 0 {
                failures.push(format!("depth={depth}: {cpu_count} channels differ from precision::pixel, max_abs={cpu_max}, first={cpu_first:?}"));
            }
        }
        assert!(failures.is_empty(), "integer precision shader must match authoritative CPU operation tree exactly: {failures:#?}");
    }

    #[test]
    #[ignore = "requires native GPU backend; validates bounded refusal and no downstream use on status"]
    fn native_dispatch_refuses_cancellation_invalid_shader_status_and_foreign_context() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let pipelines = NativePipelines::new(context.clone()).expect("candidate shader compiles");
        let time = crate::document::Time::new(0, 1).unwrap();
        let source = source_image(time, false, false);
        let frame = crate::gpu_frame::GpuFrame::upload_image(&source, 32, false).unwrap();
        let controls = native_controls("default");
        let params = prepare_params(37, 23, 0.0, controls).unwrap();
        assert!(pipelines
            .dispatch(&frame, context.clone(), params, &|| true)
            .err()
            .unwrap()
            .contains("canceled"));
        let late_status_polls = std::cell::Cell::new(0u8);
        let late_status_cancel = || {
            let poll = late_status_polls.get() + 1;
            late_status_polls.set(poll);
            poll == 3
        };
        assert!(pipelines
            .dispatch(&frame, context.clone(), params, &late_status_cancel)
            .err()
            .unwrap()
            .contains("after fullwide status completion"));
        let precision_frame = crate::gpu_frame::GpuFrame::upload_image(&source, 8, false).unwrap();
        let late_publish_polls = std::cell::Cell::new(0u8);
        let late_publish_cancel = || {
            let poll = late_publish_polls.get() + 1;
            late_publish_polls.set(poll);
            poll == 4
        };
        assert!(pipelines
            .dispatch(
                &precision_frame,
                context.clone(),
                params,
                &late_publish_cancel
            )
            .err()
            .unwrap()
            .contains("before fullwide frame publication"));
        let mut invalid = params;
        invalid.values[2] = [0, 0, 0, 0];
        let status_error = pipelines
            .dispatch(&frame, context.clone(), invalid, &|| false)
            .err()
            .unwrap();
        assert!(
            status_error.contains("InvalidShaderControls"),
            "unexpected GPU refusal: {status_error}"
        );
        let foreign = crate::gpu_context::GpuContext::standalone().expect("second native context");
        let context_error = pipelines
            .dispatch(&frame, foreign, params, &|| false)
            .err()
            .unwrap();
        assert!(
            context_error.contains("contexts differ"),
            "unexpected context refusal: {context_error}"
        );
    }

    #[test]
    #[ignore = "requires native GPU backend; verifies scoped dispatch validation is captured without poisoning the shared device"]
    fn native_scoped_validation_captures_malformed_bind_group_without_poisoning_context() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let _pipeline_guard = context
            .pipeline_lock
            .lock()
            .expect("device error scopes serialize");
        let device = &context.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fullwide malformed-binding scope test layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fullwide malformed-binding scope test texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let _invalid_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fullwide intentionally invalid texture-for-uniform binding"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        let captured = pop_validation_scope_bounded(device, scope)
            .expect("validation-scope pop completes within its bound");
        assert!(
            captured.is_some(),
            "validation error should be captured by scope"
        );
        context
            .ensure_healthy()
            .expect("a scoped validation error must not poison shared context");
    }

    #[test]
    fn error_scope_future_timeout_is_bounded() {
        use std::cell::Cell;
        let pump_calls = Cell::new(0usize);
        let started = std::time::Instant::now();
        let result = poll_future_bounded(
            std::future::pending::<()>(),
            std::time::Duration::from_millis(5),
            || {
                pump_calls.set(pump_calls.get() + 1);
                Ok(())
            },
        );
        assert!(result.unwrap_err().contains("bounded wait"));
        assert!(pump_calls.get() > 0);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    fn controls() -> ResolvedControls {
        ResolvedControls {
            amount: 0.35,
            scale: 7.25,
            speed: 0.125,
            seed_parameter: 0x7654 as f64,
            octaves: 4.0,
            lacunarity: 2.0,
            persistence: 0.5,
            offset_x: 0.0,
            offset_y: 0.0,
            rotation_degrees: 0.0,
            pattern_phase: 0.0,
        }
    }

    fn hash(x: i64, y: i64, seed: u64) -> f64 {
        let mut n = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (y as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9)
            ^ seed;
        n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn noise(x: f64, y: f64, seed: u64) -> f64 {
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let smooth = |value: f64| value * value * (3.0 - 2.0 * value);
        let a = smooth(x - x.floor());
        let b = smooth(y - y.floor());
        (hash(ix, iy, seed) * (1.0 - a) + hash(ix + 1, iy, seed) * a) * (1.0 - b)
            + (hash(ix, iy + 1, seed) * (1.0 - a) + hash(ix + 1, iy + 1, seed) * a) * b
    }

    fn default_fractal(x: f64, y: f64, seed: u64) -> f64 {
        (noise(x, y, seed)
            + noise(x * 2.0, y * 2.0, seed + 1) * 0.5
            + noise(x * 4.0, y * 4.0, seed + 2) * 0.25
            + noise(x * 8.0, y * 8.0, seed + 3) * 0.125)
            / 1.875
    }

    fn general_fbm(
        x: f64,
        y: f64,
        seed: u64,
        octaves: u32,
        lacunarity: f64,
        persistence: f64,
    ) -> f64 {
        let (mut frequency, mut amplitude) = (1.0, 1.0);
        let (mut total, mut normalization) = (0.0, 0.0);
        for octave in 0..octaves {
            total += noise(
                x * frequency,
                y * frequency,
                seed.wrapping_add(octave as u64),
            ) * amplitude;
            normalization += amplitude;
            frequency *= lacunarity;
            amplitude *= persistence;
        }
        total / normalization
    }

    #[test]
    fn independent_cpu_tree_fixture_bits_are_stable() {
        assert_eq!(
            default_fractal(1.25, -2.75, 0x7654).to_bits(),
            0x3fe0_9683_8e9a_7d52
        );
        assert_eq!(
            general_fbm(6.125, 3.75, 0x8000_0000_0000_0001, 3, 1.75, 0.35).to_bits(),
            0x3fe0_c7ac_8b96_baee
        );
    }

    #[test]
    fn premultiplied_blend_fixture_keeps_f32_operation_order_and_alpha() {
        let noise = default_fractal(1.25, -2.75, 0x7654) as f32;
        let source = [0.1f32, 0.2, 0.3, 0.6];
        let amount = 0.35f32;
        let keep = 1.0 - amount;
        let actual = [
            source[0] * keep + noise * source[3] * amount,
            source[1] * keep + noise * source[3] * amount,
            source[2] * keep + noise * source[3] * amount,
        ];
        assert_eq!(
            actual.map(f32::to_bits),
            [0x3e32_07ee, 0x3e74_974a, 0x3e9b_9354]
        );
        assert_eq!(source[3].to_bits(), 0x3f19_999a);
    }

    #[test]
    fn transformed_coordinate_tree_matches_cpu_operation_order_fixture() {
        let (x, y) = transformed_coordinates(
            64,
            36,
            [17.0, 21.0],
            CpuScalars {
                scale: 7.25,
                phase: 0.125,
                offset_x: 3.25,
                offset_y: -2.5,
                rotation: 0.0,
                pattern_phase: -0.375,
                octave_count: 4,
                lacunarity: 2.0,
                persistence: 0.5,
            },
        );
        assert_eq!(x.to_bits(), 0x4004_5846_9ee5_846a);
        assert_eq!(y.to_bits(), 0x4004_69ee_5846_9ee6);
        assert_eq!(
            default_fractal(x, y, 0x7654).to_bits(),
            0x3fe5_e441_8a22_ffa6
        );
    }

    #[test]
    fn preflight_checks_all_octave_domains_without_a_time_cap() {
        let mut c = controls();
        c.octaves = 4.0;
        c.lacunarity = 2.0;
        c.persistence = 0.5;
        c.speed = 1.0;
        let time = (i64::MAX as f64) / 2.0;
        // Independent identity-transform witness: phase is added before the
        // octave-8 scale in effects.rs, so this legal control genuinely exceeds
        // the signed lattice coordinate domain.
        let eighth_octave_phase = (time * c.speed) * 8.0;
        assert!(eighth_octave_phase > i64::MAX as f64);
        assert_eq!(
            prepare_params(1, 1, time, c),
            Err(Refusal::CoordinateOutsideSignedLattice)
        );
        c.octaves = 8.0;
        c.lacunarity = 4.0;
        c.persistence = 0.5;
        assert_eq!(
            prepare_params(1, 1, 1.0e50, c),
            Err(Refusal::CoordinateOutsideSignedLattice)
        );
        c.speed = 0.0;
        assert!(prepare_params(8192, 8192, 1.0e300, c).is_ok());
    }

    #[test]
    fn preflight_accepts_unbounded_time_when_coordinate_stays_coherent() {
        let mut c = controls();
        c.speed = 0.0;
        assert!(prepare_params(1, 1, 1.0e300, c).is_ok());
        c.octaves = 1.0;
        c.lacunarity = 1.0;
        c.persistence = 0.0;
        c.speed = 1.0;
        assert!(prepare_params(1, 1, (i64::MAX as f64) - 1024.0, c).is_ok());
        assert_eq!(
            prepare_params(1, 1, i64::MAX as f64, c),
            Err(Refusal::CoordinateOutsideSignedLattice)
        );
        assert!(prepare_params(1, 1, i64::MIN as f64, c).is_ok());
        assert_eq!(
            prepare_params(1, 1, (i64::MIN as f64) - 2048.0, c),
            Err(Refusal::CoordinateOutsideSignedLattice)
        );
    }

    #[test]
    fn shader_source_validates_as_one_production_compute_entrypoint() {
        let module = wgpu::naga::front::wgsl::parse_str(WIDE_TURBULENCE_WGSL)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(WIDE_TURBULENCE_WGSL)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("wide Turbulence WGSL validates");
        assert_eq!(module.entry_points.len(), 1);
        assert_eq!(module.entry_points[0].name, "wide_turbulence_main");
        assert_eq!(
            module.entry_points[0].stage,
            wgpu::naga::ShaderStage::Compute
        );
        let binding = |name: &str| {
            module
                .global_variables
                .iter()
                .find(|(_, variable)| variable.name.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("missing WGSL resource {name}"))
        };
        for (name, slot) in [
            ("wide_source", 0),
            ("wide_output", 1),
            ("wide_params", 2),
            ("wide_fault_status", 3),
        ] {
            let (_, variable) = binding(name);
            let resource = variable.binding.as_ref().expect("bound WGSL resource");
            assert_eq!((resource.group, resource.binding), (0, slot), "{name}");
        }
        let (_, params) = binding("wide_params");
        assert!(matches!(params.space, wgpu::naga::AddressSpace::Uniform));
        let (members, span) = match &module.types[params.ty].inner {
            wgpu::naga::TypeInner::Struct { members, span } => (members, *span),
            other => panic!("wide_params must be a struct, got {other:?}"),
        };
        assert_eq!(span, 192);
        assert_eq!(
            members
                .iter()
                .map(|member| member.offset)
                .collect::<Vec<_>>(),
            [0, 4, 8, 12, 16, 20, 24, 28, 32]
        );
        match &module.types[members[8].ty].inner {
            wgpu::naga::TypeInner::Array {
                size: wgpu::naga::ArraySize::Constant(count),
                stride,
                ..
            } => {
                assert_eq!(count.get(), 10);
                assert_eq!(*stride, 16);
            }
            other => panic!("wide values must be array<vec4<u32>, 10>, got {other:?}"),
        }
        let (_, source) = binding("wide_source");
        assert!(matches!(
            &module.types[source.ty].inner,
            wgpu::naga::TypeInner::Image {
                dim: wgpu::naga::ImageDimension::D2,
                arrayed: false,
                class: wgpu::naga::ImageClass::Sampled {
                    kind: wgpu::naga::ScalarKind::Float,
                    multi: false,
                },
            }
        ));
        let (_, output) = binding("wide_output");
        assert!(matches!(
            &module.types[output.ty].inner,
            wgpu::naga::TypeInner::Image {
                dim: wgpu::naga::ImageDimension::D2,
                arrayed: false,
                class: wgpu::naga::ImageClass::Storage {
                    format: wgpu::naga::StorageFormat::Rgba32Float,
                    access,
                },
            } if access.contains(wgpu::naga::StorageAccess::STORE)
        ));
        let (_, status) = binding("wide_fault_status");
        assert!(matches!(
            status.space,
            wgpu::naga::AddressSpace::Storage { access }
                if access.contains(
                    wgpu::naga::StorageAccess::LOAD | wgpu::naga::StorageAccess::STORE
                )
        ));
        match &module.types[status.ty].inner {
            wgpu::naga::TypeInner::Array {
                size: wgpu::naga::ArraySize::Dynamic,
                stride,
                base,
            } => {
                assert_eq!(*stride, 4);
                assert!(matches!(
                    module.types[*base].inner,
                    wgpu::naga::TypeInner::Atomic(wgpu::naga::Scalar {
                        kind: wgpu::naga::ScalarKind::Uint,
                        width: 4,
                    })
                ));
            }
            other => panic!("status binding must be runtime array<atomic<u32>>, got {other:?}"),
        }
    }

    #[test]
    fn signed_zero_persistence_is_retained_by_host_abi_and_cpu_tree() {
        let mut negative = controls();
        negative.persistence = -0.0;
        let packed_negative = prepare_params(64, 36, 2.0, negative).unwrap();
        let negative_words = packed_negative.values[3];
        let negative_bits = u64::from(negative_words[0]) | (u64::from(negative_words[1]) << 32);
        assert_eq!(negative_bits, (-0.0f64).to_bits());
        let mut positive = negative;
        positive.persistence = 0.0;
        let packed_positive = prepare_params(64, 36, 2.0, positive).unwrap();
        let positive_words = packed_positive.values[3];
        let positive_bits = u64::from(positive_words[0]) | (u64::from(positive_words[1]) << 32);
        assert_eq!(positive_bits, 0.0f64.to_bits());
        assert_eq!(
            general_fbm(6.125, 3.75, 0x7654, 4, 2.0, -0.0).to_bits(),
            general_fbm(6.125, 3.75, 0x7654, 4, 2.0, 0.0).to_bits()
        );
        let bytes = packed_negative.to_uniform_bytes();
        assert_eq!(&bytes[80..88], &(-0.0f64).to_bits().to_le_bytes());
    }

    #[test]
    fn abi_layout_seed_slot_and_four_byte_status_contract() {
        let mut c = controls();
        c.seed_parameter = 65_535.0;
        let packed = prepare_params(64, 36, 2.0, c).unwrap();
        assert_eq!(packed.values[4][0], 65_535);
        assert_eq!(packed.values[4][1], 0);
        assert_eq!(packed.values[4][2..], [0, 0]);
        assert_eq!(core::mem::size_of::<WideParams>(), 192);
        assert_eq!(core::mem::align_of::<WideParams>(), 16);
        assert_eq!(core::mem::offset_of!(WideParams, width), 0);
        assert_eq!(core::mem::offset_of!(WideParams, height), 4);
        assert_eq!(core::mem::offset_of!(WideParams, octave_count), 8);
        assert_eq!(core::mem::offset_of!(WideParams, flags), 12);
        assert_eq!(core::mem::offset_of!(WideParams, amount), 16);
        assert_eq!(core::mem::offset_of!(WideParams, pad), 20);
        assert_eq!(core::mem::offset_of!(WideParams, values), 32);
        let bytes = packed.to_uniform_bytes();
        assert_eq!(&bytes[0..4], &64u32.to_le_bytes());
        assert_eq!(&bytes[16..20], &packed.amount.to_bits().to_le_bytes());
        assert_eq!(&bytes[96..100], &65_535u32.to_le_bytes());
        assert_eq!(status_result(0), Ok(()));
        assert_eq!(
            status_result(STATUS_COORDINATE_DOMAIN),
            Err(Refusal::CoordinateOutsideSignedLattice)
        );
        assert_eq!(
            status_result(STATUS_INVALID_CONTROL),
            Err(Refusal::InvalidShaderControls)
        );
        assert_eq!(status_result(8), Err(Refusal::GpuFault(8)));
    }
}
