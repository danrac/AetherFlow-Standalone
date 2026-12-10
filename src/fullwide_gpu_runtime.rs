//! Candidate resident-texture runtime for the exact-shipped fullwide
//! Turbulence route. Pixel math is the v6 WGSL; host work is resource setup,
//! one bounded status readback, and refusal propagation.
use std::sync::Arc;

use crate::fullwide_turbulence::{status_result, WideParams, WIDE_TURBULENCE_WGSL};

pub(crate) struct Dispatch<'a> {
    pub(crate) source: &'a wgpu::Texture,
    pub(crate) destination: &'a wgpu::Texture,
    pub(crate) source_context: &'a Arc<crate::gpu_context::GpuContext>,
    pub(crate) destination_context: &'a Arc<crate::gpu_context::GpuContext>,
    pub(crate) params: WideParams,
    pub(crate) cancelled: &'a (dyn Fn() -> bool + 'a),
    pub(crate) pipeline_lock_held: bool,
}

pub(crate) struct Pipeline {
    context: Arc<crate::gpu_context::GpuContext>,
    compute: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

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

pub(crate) fn pop_validation_scope_bounded(
    device: &wgpu::Device,
    scope: wgpu::ErrorScopeGuard,
) -> std::result::Result<Option<wgpu::Error>, String> {
    poll_future_bounded(scope.pop(), std::time::Duration::from_secs(2), || {
        device
            .poll(wgpu::PollType::Poll)
            .map(|_| ())
            .map_err(|problem| format!("GPU error-scope polling failed: {problem}"))
    })
}

impl Pipeline {
    pub(crate) fn new(
        context: Arc<crate::gpu_context::GpuContext>,
    ) -> std::result::Result<Self, String> {
        context.ensure_healthy()?;
        let _pipeline_guard = context
            .pipeline_lock
            .lock()
            .map_err(|_| "GPU pipeline lock poisoned".to_owned())?;
        let device = &context.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fullwide Turbulence ABI"),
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
                        min_binding_size: wgpu::BufferSize::new(
                            crate::fullwide_turbulence::WIDE_UNIFORM_BYTES,
                        ),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fullwide Turbulence pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fullwide Turbulence exact-shipped shader"),
            source: wgpu::ShaderSource::Wgsl(WIDE_TURBULENCE_WGSL.into()),
        });
        let compute = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("fullwide Turbulence"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("wide_turbulence_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(problem) = pop_validation_scope_bounded(device, scope)? {
            return Err(format!("fullwide shader validation failed: {problem}"));
        }
        context.ensure_healthy()?;
        Ok(Self {
            context: context.clone(),
            compute,
            layout,
        })
    }

    /// Dispatch to Main's resident ping-pong target and block until the single
    /// four-byte shader status has been checked. The caller submits this as an
    /// isolated queue segment before encoding any downstream effect.
    pub(crate) fn dispatch_into(&self, dispatch: Dispatch<'_>) -> std::result::Result<(), String> {
        let Dispatch {
            source,
            destination,
            source_context,
            destination_context,
            params,
            cancelled,
            pipeline_lock_held,
        } = dispatch;
        if cancelled() {
            return Err("render canceled before fullwide dispatch".into());
        }
        let valid_2d = |texture: &wgpu::Texture| {
            texture.dimension() == wgpu::TextureDimension::D2
                && texture.depth_or_array_layers() == 1
                && texture.mip_level_count() == 1
                && texture.sample_count() == 1
        };
        if !Arc::ptr_eq(&self.context, source_context)
            || !Arc::ptr_eq(&self.context, destination_context)
            || source == destination
            || source.width() != destination.width()
            || source.height() != destination.height()
            || params.width != source.width()
            || params.height != source.height()
            || source.format() != wgpu::TextureFormat::Rgba32Float
            || destination.format() != wgpu::TextureFormat::Rgba32Float
            || !valid_2d(source)
            || !valid_2d(destination)
            || !source
                .usage()
                .contains(wgpu::TextureUsages::TEXTURE_BINDING)
            || !destination
                .usage()
                .contains(wgpu::TextureUsages::STORAGE_BINDING)
        {
            return Err(
                "fullwide textures, context, or uniform dimensions are incompatible".into(),
            );
        }
        source_context.ensure_healthy()?;
        let _scope_guard =
            if pipeline_lock_held {
                None
            } else {
                Some(source_context.pipeline_lock.lock().map_err(|_| {
                    "GPU pipeline lock poisoned during fullwide dispatch".to_owned()
                })?)
            };
        let device = &source_context.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let dispatch_result = (|| {
            let source_view = source.create_view(&Default::default());
            let destination_view = destination.create_view(&Default::default());
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fullwide exact-word uniform"),
                contents: &params.to_uniform_bytes(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let status = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fullwide one-word shader fault status"),
                size: 4,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            source_context
                .queue
                .write_buffer(&status, 0, &0u32.to_le_bytes());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fullwide resident dispatch bindings"),
                layout: &self.layout,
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
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: status.as_entire_binding(),
                    },
                ],
            });
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fullwide four-byte status readback"),
                size: 4,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("fullwide isolated chain segment"),
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("fullwide resident dispatch"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.compute);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(params.width.div_ceil(8), params.height.div_ceil(8), 1);
            }
            if cancelled() {
                return Err("render canceled before fullwide submission".to_owned());
            }
            encoder.copy_buffer_to_buffer(&status, 0, &readback, 0, 4);
            let submission = source_context.queue.submit([encoder.finish()]);
            let (sender, receiver) = std::sync::mpsc::channel();
            readback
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
                    readback
                        .slice(..4)
                        .get_mapped_range()
                        .map(|mapped| u32::from_le_bytes(mapped[..4].try_into().unwrap()))
                        .map_err(|problem| format!("fullwide status range failed: {problem}"))
                });
            readback.unmap();
            poll_result.map_err(|problem| format!("fullwide status wait failed: {problem}"))?;
            readback_result
        })();
        let scope_result = pop_validation_scope_bounded(device, scope)
            .map_err(|problem| format!("fullwide dispatch scope completion failed: {problem}"));
        source_context.ensure_healthy()?;
        if let Some(problem) = scope_result? {
            return Err(format!("fullwide dispatch validation failed: {problem}"));
        }
        let status = dispatch_result?;
        status_result(status).map_err(|problem| format!("fullwide GPU refusal: {problem:?}"))?;
        if cancelled() {
            return Err("render canceled after fullwide status completion".into());
        }
        Ok(())
    }
}

use wgpu::util::DeviceExt;
