//! Q53-certified generated-f32 GPU route with exact Fullwide correction.
//! Production route admission and lifecycle are owned by `gpu_effects`; this
//! module contains the bounded certifier, correction dispatch, and diagnostics.
use std::{sync::Arc, time::Duration};

use crate::{
    fullwide_turbulence::{self, WideParams},
    gpu_context::GpuContext,
};
use wgpu::util::DeviceExt;

const Q53_CERTIFIER_WGSL: &str = include_str!("builtin_effects/turbulence_q53_certify.wgsl");
const Q53_HORIZONTAL_WGSL: &str = include_str!("builtin_effects/turbulence_q53_horizontal.wgsl");
const HYBRID_SUFFIX_WGSL: &str = include_str!("builtin_effects/q53_fullwide_hybrid_suffix.wgsl");
#[cfg(test)]
const TEST_OVERRIDE_WGSL: &str = include_str!("builtin_effects/q53_test_record_override.wgsl");
#[cfg(test)]
const COST_DIAGNOSTIC_WGSL: &str = include_str!("builtin_effects/q53_cost_diagnostic.wgsl");
const Q53_UNIFORM_BYTES: u64 = 64;
const Q53_RESULT_BYTES_PER_PIXEL: u64 = 8;
// Uniforms, fault/status readbacks, and fixed-size probe bindings retained during dispatch.
const Q53_TRANSIENT_AUX_BYTES: u64 =
    64 + crate::fullwide_turbulence::WIDE_UNIFORM_BYTES + 4 + 4 + 32 + 16;
const U: f64 = f64::EPSILON * 0.5;
const Q53: f64 = 9_007_199_254_740_992.0;

#[derive(Clone, Copy)]
pub(crate) struct Q53Uniform {
    bytes: [u8; 64],
    fullwide_descriptor: [u8; 320],
}

impl Q53Uniform {
    pub(crate) fn bytes(&self) -> &[u8; 64] {
        &self.bytes
    }
}

fn set_word(bytes: &mut [u8; 64], index: usize, word: u32) {
    let offset = index * 4;
    bytes[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
}

fn set_i64(bytes: &mut [u8; 64], first_word: usize, value: i64) {
    let bits = value as u64;
    set_word(bytes, first_word, bits as u32);
    set_word(bytes, first_word + 1, (bits >> 32) as u32);
}

fn buffer_layout(
    binding: u32,
    ty: wgpu::BufferBindingType,
    minimum_size: u64,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(minimum_size),
        },
        count: None,
    }
}

fn next_up_nonnegative(value: f64) -> Option<f64> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some(if value == 0.0 {
        f64::from_bits(1)
    } else {
        f64::from_bits(value.to_bits() + 1)
    })
}

fn identity_coordinate_error(pixel: u32, scale: f64, phase: f64) -> Option<f64> {
    if pixel > 8191 || !scale.is_finite() || !(2.0..=1000.0).contains(&scale) || !phase.is_finite()
    {
        return None;
    }
    let x = f64::from(pixel);
    let quotient = x / scale;
    let coordinate = quotient + phase;
    if !coordinate.is_finite() || coordinate.abs() >= 32768.0 {
        return None;
    }
    let term = U * (3.0 * quotient + phase.abs())
        + x * 2.0f64.powi(-63)
        + 2.0f64.powi(-44)
        + 4.0 * f64::from_bits(1);
    if !term.is_finite() || term < 0.0 || next_up_nonnegative(coordinate.abs() + term)? >= 32768.0 {
        return None;
    }
    next_up_nonnegative(term + 8.0 * U * term)
}

fn noise_error_radius(error_x: f64, error_y: f64) -> Option<f64> {
    if !error_x.is_finite() || !error_y.is_finite() || error_x < 0.0 || error_y < 0.0 {
        return None;
    }
    let bound = 3.2 * (error_x + error_y) + 8.0 / Q53 + 384.0 * U + 512.0 * f64::from_bits(1);
    next_up_nonnegative(bound + 16.0 * U * bound)
}

fn q62_slope(scale: f64) -> Option<i64> {
    let value = (1.0 / scale * (1u64 << 62) as f64).round_ties_even();
    value.is_finite().then_some(value as i64)
}

fn q44_intercept(phase: f64) -> Option<i64> {
    if !phase.is_finite() || phase.abs() >= 32768.0 {
        return None;
    }
    let value = (phase * (1u64 << 44) as f64).round_ties_even();
    if !value.is_finite() || value.abs() >= (1i64 << 59) as f64 {
        return None;
    }
    Some(value as i64)
}

/// Host arithmetic only builds a fixed-size proof uniform; pixel math remains
/// in WGSL. `None` means use the ordinary Fullwide route without approximation.
pub(crate) fn prepare_q53_uniform(params: WideParams) -> Option<Q53Uniform> {
    let read64 =
        |slot: usize| u64::from(params.values[slot][0]) | (u64::from(params.values[slot][1]) << 32);
    let scale = f64::from_bits(read64(0));
    let phase = f64::from_bits(read64(1));
    let lacunarity = f64::from_bits(read64(2));
    let persistence = f64::from_bits(read64(3));
    let seed = read64(4);
    let offset_x = f64::from_bits(read64(5));
    let offset_y = f64::from_bits(read64(6));
    let pattern_phase = f64::from_bits(read64(9));
    if params.width == 0
        || params.height == 0
        || params.width > 8192
        || params.height > 8192
        || params.flags != fullwide_turbulence::WIDE_TRANSFORM_IDENTITY
        || params.octave_count != 4
        || lacunarity != 2.0
        || persistence != 0.5
        || offset_x != 0.0
        || offset_y != 0.0
        || pattern_phase != 0.0
        || !(2.0..=1000.0).contains(&scale)
        || !phase.is_finite()
        || seed > 65_535
    {
        return None;
    }
    let slope_x = q62_slope(scale)?;
    let slope_y = slope_x;
    let intercept_x = q44_intercept(phase)?;
    let intercept_y = 0;
    // In identity mode each axis is monotone in the pixel coordinate. Check
    // both corners so a large negative phase cannot hide an out-of-domain
    // origin behind a smaller far endpoint.
    let error_x = identity_coordinate_error(0, scale, phase)?.max(identity_coordinate_error(
        params.width - 1,
        scale,
        phase,
    )?);
    let error_y = identity_coordinate_error(0, scale, 0.0)?.max(identity_coordinate_error(
        params.height - 1,
        scale,
        0.0,
    )?);
    let radius_f64 = noise_error_radius(error_x, error_y)?;
    let scaled_radius = next_up_nonnegative(radius_f64 * Q53)?;
    if scaled_radius.ceil() >= Q53 {
        return None;
    }
    let radius = scaled_radius.ceil() as u64;
    let mut bytes = [0u8; 64];
    set_word(&mut bytes, 0, params.width);
    set_word(&mut bytes, 1, params.height);
    set_word(&mut bytes, 2, radius as u32);
    set_word(&mut bytes, 3, (radius >> 32) as u32);
    set_word(&mut bytes, 4, seed as u32);
    set_word(&mut bytes, 5, (seed >> 32) as u32);
    set_i64(&mut bytes, 6, slope_x);
    set_i64(&mut bytes, 8, slope_y);
    set_i64(&mut bytes, 10, intercept_x);
    set_i64(&mut bytes, 12, intercept_y);
    Some(Q53Uniform {
        bytes,
        fullwide_descriptor: params.to_uniform_bytes(),
    })
}

/// Check the mandatory certification-record allocation before the caller
/// selects this route. `None` means retain the existing Fullwide dispatch.
pub(crate) fn q53_result_buffer_bytes(params: WideParams, limits: &wgpu::Limits) -> Option<u64> {
    if params.width == 0 || params.height == 0 || params.width > 8192 || params.height > 8192 {
        return None;
    }
    let bytes = u64::from(params.width)
        .checked_mul(u64::from(params.height))?
        .checked_mul(Q53_RESULT_BYTES_PER_PIXEL)?;
    (bytes <= limits.max_storage_buffer_binding_size && bytes <= limits.max_buffer_size)
        .then_some(bytes)
}

/// Exact conservative transient reservation for production Q53 dispatch buffers.
/// Test-only counters/timestamps and variable-length arithmetic probes reserve
/// their own additional bounded allocations at their call sites.
pub(crate) fn q53_transient_reservation_bytes(
    params: WideParams,
    limits: &wgpu::Limits,
) -> Option<u64> {
    q53_result_buffer_bytes(params, limits)?.checked_add(Q53_TRANSIENT_AUX_BYTES)
}

pub(crate) struct HybridPipeline {
    context: Arc<GpuContext>,
    q53_compute: wgpu::ComputePipeline,
    q53_layout: wgpu::BindGroupLayout,
    hybrid_compute: wgpu::ComputePipeline,
    hybrid_layout: wgpu::BindGroupLayout,
    horizontal_cache: Option<HorizontalCachePipelines>,
    #[cfg(test)]
    test_override_compute: wgpu::ComputePipeline,
    #[cfg(test)]
    test_override_layout: wgpu::BindGroupLayout,
    #[cfg(test)]
    cost_diagnostic_compute: wgpu::ComputePipeline,
    #[cfg(test)]
    cost_diagnostic_layout: wgpu::BindGroupLayout,
}

struct HorizontalCachePipelines {
    layout: wgpu::BindGroupLayout,
    build: wgpu::ComputePipeline,
    certify: wgpu::ComputePipeline,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Q53CostSample {
    pub(crate) certified_pixels: u32,
    pub(crate) uncertain_pixels: u32,
    pub(crate) invalid_or_unknown_pixels: u32,
    pub(crate) workgroups_with_uncertain: u32,
    pub(crate) certifier_ms: f64,
    pub(crate) hybrid_ms: f64,
    pub(crate) timestamp_period_ns: f64,
}

#[cfg(not(test))]
struct Q53CostSample;

#[derive(Default)]
struct Q53DispatchStats {
    #[cfg(test)]
    override_counts: Option<[u32; 2]>,
    #[cfg(test)]
    cost: Option<Q53CostSample>,
}

pub(crate) struct HybridDispatch<'a> {
    pub(crate) source: &'a wgpu::Texture,
    pub(crate) destination: &'a wgpu::Texture,
    pub(crate) params: WideParams,
    pub(crate) q53_uniform: Q53Uniform,
    pub(crate) source_context: &'a Arc<GpuContext>,
    pub(crate) destination_context: &'a Arc<GpuContext>,
    pub(crate) cancelled: &'a dyn Fn() -> bool,
    pub(crate) pipeline_lock_held: bool,
    pub(crate) reservation: crate::gpu_context::TransientReservation,
}

impl HybridPipeline {
    pub(crate) fn new(context: Arc<GpuContext>) -> Result<Self, String> {
        context.ensure_healthy()?;
        let _guard = context
            .pipeline_lock
            .lock()
            .map_err(|_| "GPU pipeline lock poisoned".to_owned())?;
        let device = &context.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let q53_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Q53 exact-generated f32 certifier"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(Q53_UNIFORM_BYTES),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(8),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                    count: None,
                },
            ],
        });
        let q53_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Q53 integer certifier"),
            source: wgpu::ShaderSource::Wgsl(Q53_CERTIFIER_WGSL.into()),
        });
        let q53_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Q53 certifier layout"),
            bind_group_layouts: &[Some(&q53_layout)],
            immediate_size: 0,
        });
        let q53_compute = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Q53 exact-generated f32 certifier"),
            layout: Some(&q53_pipeline_layout),
            module: &q53_shader,
            entry_point: Some("turbulence_q53_certify"),
            compilation_options: Default::default(),
            cache: None,
        });
        let hybrid_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Fullwide Q53 hybrid ABI"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(8),
                    },
                    count: None,
                },
            ],
        });
        let hybrid_source = format!(
            "{}\n{}",
            fullwide_turbulence::WIDE_TURBULENCE_WGSL,
            HYBRID_SUFFIX_WGSL
        );
        let hybrid_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Fullwide Q53 hybrid"),
            source: wgpu::ShaderSource::Wgsl(hybrid_source.into()),
        });
        let hybrid_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Fullwide Q53 hybrid layout"),
                bind_group_layouts: &[Some(&hybrid_layout)],
                immediate_size: 0,
            });
        let hybrid_compute = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Fullwide Q53 certified with exact fallback"),
            layout: Some(&hybrid_pipeline_layout),
            module: &hybrid_shader,
            entry_point: Some("wide_turbulence_q53_hybrid_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        #[cfg(test)]
        let (test_override_layout, test_override_compute) = {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("test-only Q53 record override ABI"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(8),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(16),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(8),
                        },
                        count: None,
                    },
                ],
            });
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("test-only Q53 record override"),
                source: wgpu::ShaderSource::Wgsl(TEST_OVERRIDE_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("test-only Q53 record override layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("test-only Q53 record override"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some("q53_test_override"),
                compilation_options: Default::default(),
                cache: None,
            });
            (layout, pipeline)
        };
        #[cfg(test)]
        let (cost_diagnostic_layout, cost_diagnostic_compute) = {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("test-only Q53 cost diagnostic ABI"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(Q53_RESULT_BYTES_PER_PIXEL),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(16),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(8),
                        },
                        count: None,
                    },
                ],
            });
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("test-only read-only Q53 cost diagnostic"),
                source: wgpu::ShaderSource::Wgsl(COST_DIAGNOSTIC_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("test-only Q53 cost diagnostic layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("test-only Q53 cost diagnostic"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some("q53_cost_diagnostic"),
                compilation_options: Default::default(),
                cache: None,
            });
            (layout, pipeline)
        };
        if let Some(problem) =
            crate::fullwide_gpu_runtime::pop_validation_scope_bounded(device, scope)?
        {
            return Err(format!("Q53 hybrid pipeline validation failed: {problem}"));
        }
        context.ensure_healthy()?;
        Ok(Self {
            context: context.clone(),
            q53_compute,
            q53_layout,
            hybrid_compute,
            hybrid_layout,
            horizontal_cache: None,
            #[cfg(test)]
            test_override_compute,
            #[cfg(test)]
            test_override_layout,
            #[cfg(test)]
            cost_diagnostic_compute,
            #[cfg(test)]
            cost_diagnostic_layout,
        })
    }

    /// Creates the optional cache pipelines lazily so the direct Q53 route
    /// remains independent of this experimental shader module.
    pub(crate) fn prepare_horizontal_cache(&mut self) -> Result<(), String> {
        if self.horizontal_cache.is_some() {
            return Ok(());
        }
        self.context.ensure_healthy()?;
        let _guard = self
            .context
            .pipeline_lock
            .lock()
            .map_err(|_| "GPU pipeline lock poisoned".to_owned())?;
        let device = &self.context.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Q53 horizontal-cache and cached-certifier ABI"),
            entries: &[
                buffer_layout(0, wgpu::BufferBindingType::Uniform, 64),
                buffer_layout(1, wgpu::BufferBindingType::Storage { read_only: false }, 8),
                buffer_layout(4, wgpu::BufferBindingType::Storage { read_only: false }, 8),
                buffer_layout(5, wgpu::BufferBindingType::Uniform, 64),
                buffer_layout(6, wgpu::BufferBindingType::Storage { read_only: false }, 4),
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Q53 exact horizontal cache"),
            source: wgpu::ShaderSource::Wgsl(Q53_HORIZONTAL_WGSL.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Q53 horizontal-cache pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let build = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Q53 horizontal-row cache builder"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("q53_horizontal_cache_build"),
            compilation_options: Default::default(),
            cache: None,
        });
        let certify = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Q53 cached horizontal certifier"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("turbulence_q53_certify_horizontal"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(problem) =
            crate::fullwide_gpu_runtime::pop_validation_scope_bounded(device, scope)?
        {
            return Err(format!(
                "Q53 horizontal-cache pipeline validation failed: {problem}"
            ));
        }
        self.context.ensure_healthy()?;
        self.horizontal_cache = Some(HorizontalCachePipelines {
            layout,
            build,
            certify,
        });
        Ok(())
    }

    /// Two direct GPU passes or three cached GPU passes, one ordered submit,
    /// and the existing one-word fault transaction. No generated pixels return to CPU memory.
    pub(crate) fn dispatch_into(&self, dispatch: HybridDispatch<'_>) -> Result<(), String> {
        self.dispatch_impl(dispatch, None, None, false, None)
            .map(|_| ())
    }

    pub(crate) fn dispatch_into_horizontal_cache(
        &self,
        dispatch: HybridDispatch<'_>,
        layout: crate::q53_horizontal_cache::Q53HorizontalCacheLayout,
    ) -> Result<(), String> {
        if self.horizontal_cache.is_none() {
            return Err("Q53 horizontal-cache pipelines were not preflighted".into());
        }
        self.dispatch_impl(dispatch, None, Some(layout), false, None)
            .map(|_| ())
    }

    #[cfg(test)]
    pub(crate) fn dispatch_into_with_test_record_override(
        &self,
        dispatch: HybridDispatch<'_>,
        mode: u32,
    ) -> Result<[u32; 2], String> {
        if mode > 3 {
            return Err("unknown test-only Q53 override mode".into());
        }
        let test_reservation = dispatch
            .source_context
            .reserve_transient(64, "Q53 test-only override buffers")
            .map_err(|failure| failure.to_string())?;
        self.dispatch_impl(dispatch, Some(mode), None, false, Some(test_reservation))?
            .override_counts
            .ok_or_else(|| "test-only Q53 route counters were not produced".to_owned())
    }

    #[cfg(test)]
    pub(crate) fn dispatch_into_with_cost_diagnostic(
        &self,
        dispatch: HybridDispatch<'_>,
    ) -> Result<Q53CostSample, String> {
        // Includes counters/staging buffers, extent uniform, timestamp query
        // set, resolve buffer, and timestamp readback. The padding is
        // conservative and remains test-only.
        let test_reservation = dispatch
            .source_context
            .reserve_transient(512, "Q53 test-only cost diagnostic buffers")
            .map_err(|failure| failure.to_string())?;
        let stats = self.dispatch_impl(dispatch, None, None, true, Some(test_reservation))?;
        stats
            .cost
            .ok_or_else(|| "test-only Q53 cost counters were not produced".to_owned())
    }

    fn dispatch_impl(
        &self,
        dispatch: HybridDispatch<'_>,
        test_override: Option<u32>,
        horizontal_layout: Option<crate::q53_horizontal_cache::Q53HorizontalCacheLayout>,
        _test_cost_diagnostic: bool,
        mut _test_reservation: Option<crate::gpu_context::TransientReservation>,
    ) -> Result<Q53DispatchStats, String> {
        let HybridDispatch {
            source,
            destination,
            params,
            q53_uniform,
            source_context,
            destination_context,
            cancelled,
            pipeline_lock_held,
            mut reservation,
        } = dispatch;
        if cancelled() {
            return Err("render canceled before Q53 hybrid dispatch".into());
        }
        let valid = |texture: &wgpu::Texture| {
            texture.dimension() == wgpu::TextureDimension::D2
                && texture.depth_or_array_layers() == 1
                && texture.mip_level_count() == 1
                && texture.sample_count() == 1
                && texture.format() == wgpu::TextureFormat::Rgba32Float
        };
        if !Arc::ptr_eq(&self.context, source_context)
            || !Arc::ptr_eq(&self.context, destination_context)
            || source == destination
            || source.width() != destination.width()
            || source.height() != destination.height()
            || source.width() != params.width
            || source.height() != params.height
            || !valid(source)
            || !valid(destination)
            || !source
                .usage()
                .contains(wgpu::TextureUsages::TEXTURE_BINDING)
            || !destination
                .usage()
                .contains(wgpu::TextureUsages::STORAGE_BINDING)
            || params.to_uniform_bytes() != q53_uniform.fullwide_descriptor
        {
            return Err(
                "Q53 hybrid texture, context, parameters, or dimensions are incompatible".into(),
            );
        }
        if horizontal_layout.is_some_and(|layout| {
            self.horizontal_cache.is_none()
                || crate::q53_horizontal_cache::prepare_layout(
                    params,
                    q53_uniform.bytes(),
                    &self.context.device.limits(),
                ) != Some(layout)
        }) {
            return Err("Q53 horizontal-cache layout failed exact dispatch preflight".into());
        }
        let expected_reservation_bytes = if let Some(layout) = horizontal_layout {
            layout.reservation_bytes
        } else {
            q53_transient_reservation_bytes(params, &self.context.device.limits()).ok_or_else(
                || "Q53 hybrid transient reservation exceeds checked bounds".to_owned(),
            )?
        };
        if reservation.bytes() != expected_reservation_bytes {
            return Err(format!(
                "Q53 hybrid transient reservation mismatch: expected {expected_reservation_bytes} bytes, received {}",
                reservation.bytes()
            ));
        }
        source_context.ensure_healthy()?;
        let _guard = if pipeline_lock_held {
            None
        } else {
            Some(
                source_context
                    .pipeline_lock
                    .lock()
                    .map_err(|_| "GPU pipeline lock poisoned during Q53 dispatch".to_owned())?,
            )
        };
        let device = &source_context.device;
        #[cfg(test)]
        if _test_cost_diagnostic
            && !source_context
                .device_features
                .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            return Err("Q53 cost diagnostic requires enabled timestamp queries".into());
        }
        let result_bytes = q53_result_buffer_bytes(params, &device.limits())
            .ok_or("Q53 hybrid result buffer exceeds its checked bounds")?;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let dispatch_result = (|| {
            let q53_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Q53 fixed proof uniform"),
                contents: &q53_uniform.bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let q53_results = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Q53 certified generated-f32 records"),
                size: result_bytes,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let horizontal_words = horizontal_layout.map(|layout| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Q53 exact horizontal-row cache"),
                    size: layout.cache_bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                    mapped_at_creation: false,
                })
            });
            let cache_row_table = horizontal_layout.map(|layout| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Q53 exact horizontal-row table"),
                    contents: &layout.row_table_bytes(),
                    usage: wgpu::BufferUsages::UNIFORM,
                })
            });
            #[cfg(test)]
            let diagnostic_counts = if _test_cost_diagnostic {
                let counts = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("test-only Q53 route counts"),
                    size: 16,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                source_context.queue.write_buffer(&counts, 0, &[0u8; 16]);
                Some(counts)
            } else {
                None
            };
            #[cfg(test)]
            let diagnostic_counts_readback = if _test_cost_diagnostic {
                Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("test-only Q53 route-count staging readback"),
                    size: 16,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }))
            } else {
                None
            };
            #[cfg(test)]
            let diagnostic_extent = if _test_cost_diagnostic {
                Some(
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("test-only Q53 diagnostic extent"),
                        contents: &[params.width.to_le_bytes(), params.height.to_le_bytes()]
                            .concat(),
                        usage: wgpu::BufferUsages::UNIFORM,
                    }),
                )
            } else {
                None
            };
            #[cfg(test)]
            let diagnostic_bind =
                if let (Some(counts), Some(extent)) = (&diagnostic_counts, &diagnostic_extent) {
                    Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("test-only Q53 cost bindings"),
                        layout: &self.cost_diagnostic_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: q53_results.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: counts.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: extent.as_entire_binding(),
                            },
                        ],
                    }))
                } else {
                    None
                };
            #[cfg(test)]
            let timestamp_queries = _test_cost_diagnostic.then(|| {
                device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("test-only Q53 per-pass timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 4,
                })
            });
            #[cfg(test)]
            let timestamp_resolve = _test_cost_diagnostic.then(|| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("test-only Q53 timestamp resolve"),
                    size: 256,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                })
            });
            #[cfg(test)]
            let timestamp_readback = _test_cost_diagnostic.then(|| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("test-only Q53 timestamp readback"),
                    size: 32,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            });
            let probe_inputs = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Q53 unused probe input binding"),
                size: 32,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let probe_outputs = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Q53 unused probe output binding"),
                size: 16,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Fullwide exact controls"),
                contents: &params.to_uniform_bytes(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let status = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Q53 hybrid shared fault status"),
                size: 4,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            source_context
                .queue
                .write_buffer(&status, 0, &0u32.to_le_bytes());
            let source_view = source.create_view(&Default::default());
            let destination_view = destination.create_view(&Default::default());
            let q53_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Q53 certifier bindings"),
                layout: &self.q53_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: q53_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: q53_results.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: probe_inputs.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: probe_outputs.as_entire_binding(),
                    },
                ],
            });
            let horizontal_bind = if let (Some(cache), Some(rows), Some(pipelines)) = (
                horizontal_words.as_ref(),
                cache_row_table.as_ref(),
                self.horizontal_cache.as_ref(),
            ) {
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Q53 horizontal-cache and cached-certifier bindings"),
                    layout: &pipelines.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: q53_uniform_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: q53_results.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: cache.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: rows.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: status.as_entire_binding(),
                        },
                    ],
                }))
            } else {
                None
            };
            #[cfg(test)]
            let test_override_bind = if let Some(test_override_mode) = test_override {
                let mut words = [0u8; 16];
                words[0..4].copy_from_slice(&test_override_mode.to_le_bytes());
                words[4..8].copy_from_slice(&params.width.to_le_bytes());
                words[8..12].copy_from_slice(&params.height.to_le_bytes());
                let controls = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("test-only Q53 override controls"),
                    contents: &words,
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let counts = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("test-only Q53 route counters"),
                    size: 8,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                source_context.queue.write_buffer(&counts, 0, &[0u8; 8]);
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("test-only Q53 override bindings"),
                    layout: &self.test_override_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: q53_results.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: controls.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: counts.as_entire_binding(),
                        },
                    ],
                });
                Some((controls, counts, bind_group))
            } else {
                None
            };
            let hybrid_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("hybrid Fullwide correction bindings"),
                layout: &self.hybrid_layout,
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
                        resource: params_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: status.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: q53_results.as_entire_binding(),
                    },
                ],
            });
            let readback_bytes = if test_override.is_some() { 12 } else { 4 };
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Q53 hybrid four-byte status readback"),
                size: readback_bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some(if horizontal_layout.is_some() {
                    "Q53 horizontal cache, certify, and Fullwide correction"
                } else {
                    "Q53 then Fullwide correction"
                }),
            });
            if let (Some(layout), Some(bind_group), Some(pipelines)) = (
                horizontal_layout,
                horizontal_bind.as_ref(),
                self.horizontal_cache.as_ref(),
            ) {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Q53 exact horizontal-row cache build"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&pipelines.build);
                pass.set_bind_group(0, bind_group, &[]);
                pass.dispatch_workgroups(layout.cache_workgroups, 1, 1);
            }
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some(if horizontal_layout.is_some() {
                        "Q53 cached horizontal certification"
                    } else {
                        "Q53 certification"
                    }),
                    timestamp_writes: {
                        #[cfg(test)]
                        {
                            timestamp_queries.as_ref().map(|query_set| {
                                wgpu::ComputePassTimestampWrites {
                                    query_set,
                                    beginning_of_pass_write_index: Some(0),
                                    end_of_pass_write_index: Some(1),
                                }
                            })
                        }
                        #[cfg(not(test))]
                        {
                            None
                        }
                    },
                });
                if let (Some(bind_group), Some(pipelines)) =
                    (horizontal_bind.as_ref(), self.horizontal_cache.as_ref())
                {
                    pass.set_pipeline(&pipelines.certify);
                    pass.set_bind_group(0, bind_group, &[]);
                } else {
                    pass.set_pipeline(&self.q53_compute);
                    pass.set_bind_group(0, &q53_bind, &[]);
                }
                pass.dispatch_workgroups(params.width.div_ceil(64), params.height, 1);
            }
            #[cfg(test)]
            if let Some((_controls, _counts, bind_group)) = &test_override_bind {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("test-only Q53 record override"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.test_override_compute);
                pass.set_bind_group(0, bind_group, &[]);
                pass.dispatch_workgroups(params.width.div_ceil(8), params.height.div_ceil(8), 1);
            }
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("certified blend and exact Fullwide correction"),
                    timestamp_writes: {
                        #[cfg(test)]
                        {
                            timestamp_queries.as_ref().map(|query_set| {
                                wgpu::ComputePassTimestampWrites {
                                    query_set,
                                    beginning_of_pass_write_index: Some(2),
                                    end_of_pass_write_index: Some(3),
                                }
                            })
                        }
                        #[cfg(not(test))]
                        {
                            None
                        }
                    },
                });
                pass.set_pipeline(&self.hybrid_compute);
                pass.set_bind_group(0, &hybrid_bind, &[]);
                pass.dispatch_workgroups(params.width.div_ceil(8), params.height.div_ceil(8), 1);
            }
            // Keep the two measured compute passes adjacent to preserve their
            // ordinary ordering/cache behavior; this read-only classifier is
            // deliberately after the hybrid pass and outside both intervals.
            #[cfg(test)]
            if let Some(bind_group) = &diagnostic_bind {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("test-only natural Q53 route count diagnostic"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.cost_diagnostic_compute);
                pass.set_bind_group(0, bind_group, &[]);
                pass.dispatch_workgroups(params.width.div_ceil(8), params.height.div_ceil(8), 1);
            }
            #[cfg(test)]
            if let (Some(counts), Some(counts_readback)) =
                (&diagnostic_counts, &diagnostic_counts_readback)
            {
                // STORAGE remains GPU-only. Copy into a separate readback staging
                // buffer only after the untimed post-pass classifier has completed.
                encoder.copy_buffer_to_buffer(counts, 0, counts_readback, 0, 16);
            }
            if cancelled() {
                return Err("render canceled before Q53 hybrid submission".into());
            }
            encoder.copy_buffer_to_buffer(&status, 0, &readback, 0, 4);
            #[cfg(test)]
            if let (
                Some(counts),
                Some(timestamp_queries),
                Some(timestamp_resolve),
                Some(timestamp_readback),
            ) = (
                &diagnostic_counts,
                &timestamp_queries,
                &timestamp_resolve,
                &timestamp_readback,
            ) {
                let _ = counts;
                encoder.resolve_query_set(timestamp_queries, 0..4, timestamp_resolve, 0);
                encoder.copy_buffer_to_buffer(timestamp_resolve, 0, timestamp_readback, 0, 32);
            }
            #[cfg(test)]
            if let Some((_controls, counts, _bind_group)) = &test_override_bind {
                encoder.copy_buffer_to_buffer(counts, 0, &readback, 4, 8);
            }
            let submission = source_context.queue.submit([encoder.finish()]);
            reservation.track_submission(&submission);
            #[cfg(test)]
            if let Some(test_reservation) = &mut _test_reservation {
                test_reservation.track_submission(&submission);
            }
            let (sender, receiver) = std::sync::mpsc::channel();
            let status_sender = sender.clone();
            readback
                .slice(..readback_bytes)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = status_sender.send(result);
                });
            #[cfg(test)]
            let diagnostic_map_count = if let (Some(counts_readback), Some(timing)) =
                (&diagnostic_counts_readback, &timestamp_readback)
            {
                let tx_counts = sender.clone();
                counts_readback
                    .slice(..16)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        let _ = tx_counts.send(result);
                    });
                let tx_timing = sender.clone();
                timing
                    .slice(..32)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        let _ = tx_timing.send(result);
                    });
                2
            } else {
                0
            };
            let poll_result = device.poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            });
            let mapped_result = receiver
                .recv_timeout(Duration::from_secs(2))
                .map_err(|e| format!("Q53 status callback failed: {e}"))
                .and_then(|result| result.map_err(|e| format!("Q53 status map failed: {e}")));
            #[cfg(test)]
            let diagnostic_maps_result: Result<(), String> = (0..diagnostic_map_count)
                .try_for_each(|_| {
                    receiver
                        .recv_timeout(Duration::from_secs(2))
                        .map_err(|e| format!("Q53 diagnostic map callback failed: {e}"))?
                        .map_err(|e| format!("Q53 diagnostic map failed: {e}"))
                });
            type WordReadbackResult =
                Result<(u32, Option<[u32; 2]>, Option<Q53CostSample>), String>;
            let word_result: WordReadbackResult = mapped_result.and_then(|()| {
                    readback
                        .slice(..readback_bytes)
                        .get_mapped_range()
                        .map_err(|e| format!("Q53 status map range failed: {e}"))
                        .and_then(|mapped| {
                            let bytes: [u8; 4] = mapped
                                .get(..4)
                                .ok_or_else(|| {
                                    "Q53 status readback is shorter than four bytes".to_owned()
                                })?
                                .try_into()
                                .map_err(|_| {
                                    "Q53 status readback has an invalid word length".to_owned()
                                })?;
                            let status = u32::from_le_bytes(bytes);
                            let stats = if test_override.is_some() {
                                let stats_bytes: [u8; 8] = mapped
                                    .get(4..12)
                                    .ok_or_else(|| {
                                        "Q53 test counters are shorter than eight bytes".to_owned()
                                    })?
                                    .try_into()
                                    .map_err(|_| {
                                        "Q53 test counters have an invalid byte length".to_owned()
                                    })?;
                                Some([
                                    u32::from_le_bytes(
                                        stats_bytes[..4]
                                            .try_into()
                                            .map_err(|_| "invalid certified count")?,
                                    ),
                                    u32::from_le_bytes(
                                        stats_bytes[4..]
                                            .try_into()
                                            .map_err(|_| "invalid fallback count")?,
                                    ),
                                ])
                            } else {
                                None
                            };
                            #[cfg(test)]
                            let cost = if let (Some(counts_readback), Some(timing)) =
                                (&diagnostic_counts_readback, &timestamp_readback)
                            {
                                let count_bytes = counts_readback
                                    .slice(..16)
                                    .get_mapped_range()
                                    .map_err(|e| format!("Q53 count map range failed: {e}"))?;
                                let timing_bytes = timing
                                    .slice(..32)
                                    .get_mapped_range()
                                    .map_err(|e| format!("Q53 timestamp map range failed: {e}"))?;
                                let mut count_words = [0u32; 4];
                                for (index, word) in count_words.iter_mut().enumerate() {
                                    let start = index * 4;
                                    let bytes: [u8; 4] = count_bytes
                                        .get(start..start + 4)
                                        .ok_or_else(|| "Q53 counter buffer is short".to_owned())?
                                        .try_into()
                                        .map_err(|_| "invalid Q53 counter word".to_owned())?;
                                    *word = u32::from_le_bytes(bytes);
                                }
                                let mut ticks = [0u64; 4];
                                for (index, tick) in ticks.iter_mut().enumerate() {
                                    let start = index * 8;
                                    let bytes: [u8; 8] = timing_bytes
                                        .get(start..start + 8)
                                        .ok_or_else(|| "Q53 timestamp buffer is short".to_owned())?
                                        .try_into()
                                        .map_err(|_| "invalid Q53 timestamp word".to_owned())?;
                                    *tick = u64::from_le_bytes(bytes);
                                }
                                drop(timing_bytes);
                                drop(count_bytes);
                                let timestamp_period_ns =
                                    f64::from(source_context.queue.get_timestamp_period());
                                if !timestamp_period_ns.is_finite() || timestamp_period_ns <= 0.0 {
                                    return Err("invalid GPU timestamp period".to_owned());
                                }
                                let certifier_ticks =
                                    ticks[1].checked_sub(ticks[0]).ok_or_else(|| {
                                        "Q53 certifier timestamps reversed".to_owned()
                                    })?;
                                let hybrid_ticks = ticks[3]
                                    .checked_sub(ticks[2])
                                    .ok_or_else(|| "Q53 hybrid timestamps reversed".to_owned())?;
                                if certifier_ticks == 0 || hybrid_ticks == 0 {
                                    return Err(
                                        "Q53 diagnostic requires positive certifier and hybrid timestamp deltas"
                                            .to_owned(),
                                    );
                                }
                                Some(Q53CostSample {
                                    certified_pixels: count_words[0],
                                    uncertain_pixels: count_words[1],
                                    invalid_or_unknown_pixels: count_words[2],
                                    workgroups_with_uncertain: count_words[3],
                                    certifier_ms: certifier_ticks as f64 * timestamp_period_ns
                                        / 1_000_000.0,
                                    hybrid_ms: hybrid_ticks as f64 * timestamp_period_ns
                                        / 1_000_000.0,
                                    timestamp_period_ns,
                                })
                            } else {
                                None
                            };
                            #[cfg(not(test))]
                            let cost: Option<Q53CostSample> = None;
                            Ok((status, stats, cost))
                        })
                });
            readback.unmap();
            #[cfg(test)]
            if let Some(counts_readback) = &diagnostic_counts_readback {
                counts_readback.unmap();
            }
            #[cfg(test)]
            if let Some(timing) = &timestamp_readback {
                timing.unmap();
            }
            poll_result.map_err(|e| format!("Q53 hybrid GPU wait failed: {e}"))?;
            #[cfg(test)]
            diagnostic_maps_result?;
            let (word, override_counts, cost) = word_result?;
            fullwide_turbulence::status_result(word)
                .map_err(|e| format!("Q53 hybrid GPU refusal: {e:?}"))?;
            if cancelled() {
                return Err("render canceled after Q53 status completion".into());
            }
            #[cfg(test)]
            {
                Ok(Q53DispatchStats {
                    override_counts,
                    cost,
                })
            }
            #[cfg(not(test))]
            {
                let _ = (override_counts, cost);
                Ok(Q53DispatchStats::default())
            }
        })();
        let scope_result = crate::fullwide_gpu_runtime::pop_validation_scope_bounded(device, scope)
            .map_err(|e| format!("Q53 hybrid validation scope wait failed: {e}"));
        source_context.ensure_healthy()?;
        match (dispatch_result, scope_result) {
            (Err(dispatch_problem), Ok(Some(scope_problem))) => Err(format!(
                "{dispatch_problem}; Q53 hybrid GPU validation failed: {scope_problem}"
            )),
            (Err(dispatch_problem), Err(scope_problem)) => Err(format!(
                "{dispatch_problem}; Q53 hybrid validation scope wait failed: {scope_problem}"
            )),
            (Err(dispatch_problem), Ok(None)) => Err(dispatch_problem),
            (Ok(_), Err(scope_problem)) => Err(scope_problem),
            (Ok(_), Ok(Some(scope_problem))) => {
                Err(format!("Q53 hybrid GPU validation failed: {scope_problem}"))
            }
            (Ok(stats), Ok(None)) => Ok(stats),
        }
    }
}

#[cfg(test)]
mod host_admission_tests {
    use super::*;

    fn controls() -> fullwide_turbulence::ResolvedControls {
        fullwide_turbulence::ResolvedControls {
            amount: 0.5,
            scale: 70.0,
            speed: 0.37,
            seed_parameter: 37.0,
            octaves: 4.0,
            lacunarity: 2.0,
            persistence: 0.5,
            offset_x: 0.0,
            offset_y: 0.0,
            rotation_degrees: 0.0,
            pattern_phase: 0.0,
        }
    }

    fn word(uniform: Q53Uniform, index: usize) -> u32 {
        u32::from_le_bytes(uniform.bytes[index * 4..index * 4 + 4].try_into().unwrap())
    }

    fn low64_probe_cases() -> Vec<(u64, u64)> {
        let mut patterns = vec![
            0,
            1,
            2,
            0xffff,
            0x1_0000,
            0xffff_ffff,
            0x1_0000_0000,
            0xffff_ffff_0000_0000,
            0xffff_0000_ffff_0000,
            0x0000_ffff_0000_ffff,
            0x7fff_ffff_ffff_ffff,
            0x8000_0000_0000_0000,
            0xffff_ffff_ffff_ffff,
            0x9e37_79b9_7f4a_7c15,
            0xbf58_476d_1ce4_e5b9,
            0x94d0_49bb_1331_11eb,
            0x7f4a_7c15_9e37_79b9,
            0x1ce4_e5b9_bf58_476d,
            0x1331_11eb_94d0_49bb,
        ];
        for value in [i32::MIN, -65_537, -65_536, -1, 0, 1, 65_535, i32::MAX] {
            patterns.push((value as i64) as u64);
        }
        let mut cases = Vec::with_capacity(patterns.len() * patterns.len() + 1024);
        for &a in &patterns {
            for &b in &patterns {
                cases.push((a, b));
            }
        }
        let mut state = 0x6a09_e667_f3bc_c909u64;
        for _ in 0..1024 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let a = state;
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            cases.push((a, state));
        }
        cases
    }

    fn run_q53_arithmetic_probe(
        context: &Arc<GpuContext>,
        layout: &wgpu::BindGroupLayout,
        cases: &[(u64, u64)],
        operation: u32,
    ) -> Result<Vec<[u32; 4]>, String> {
        if cases.is_empty() || cases.len() > 4096 {
            return Err("Q53 low64 probe case count is outside 1..=4096".into());
        }
        let count = u32::try_from(cases.len()).map_err(|_| "Q53 probe count exceeds u32")?;
        let mut input_bytes = Vec::with_capacity(cases.len() * 32);
        for &(a, b) in cases {
            let words = [
                operation,
                a as u32,
                (a >> 32) as u32,
                b as u32,
                (b >> 32) as u32,
                0,
                0,
                0,
            ];
            for word in words {
                input_bytes.extend_from_slice(&word.to_le_bytes());
            }
        }
        let output_bytes = u64::from(count) * 16;
        let probe_reservation_bytes = u64::try_from(input_bytes.len())
            .ok()
            .and_then(|input| input.checked_add(output_bytes))
            .and_then(|bytes| bytes.checked_add(64 + 8 + output_bytes))
            .ok_or_else(|| "Q53 probe transient reservation overflow".to_owned())?;
        let mut probe_reservation = context
            .reserve_transient(probe_reservation_bytes, "Q53 native arithmetic probe")
            .map_err(|error| error.to_string())?;
        let _lock = context
            .pipeline_lock
            .lock()
            .map_err(|_| "GPU pipeline lock poisoned during Q53 low64 probe".to_owned())?;
        context.ensure_healthy()?;
        let device = &context.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let dispatch_result = (|| -> Result<Vec<[u32; 4]>, String> {
            let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Q53 low64 probe dummy parameter ABI"),
                contents: &[0u8; 64],
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let result = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Q53 low64 probe dummy certificate storage"),
                size: 8,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Q53 low64 probe operands"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
            let output = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Q53 low64 probe results"),
                size: output_bytes,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Q53 low64 bounded readback"),
                size: output_bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Q53 exact certifier arithmetic probe module"),
                source: wgpu::ShaderSource::Wgsl(Q53_CERTIFIER_WGSL.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Q53 low64 probe layout"),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Q53 low64 actual shader probe"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some("q53_arithmetic_probe"),
                compilation_options: Default::default(),
                cache: None,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Q53 low64 probe bindings"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: result.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Q53 low64 actual arithmetic probe"),
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Q53 low64 actual arithmetic probe"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(count.div_ceil(64), 1, 1);
            }
            encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, output_bytes);
            let submission = context.queue.submit([encoder.finish()]);
            probe_reservation.track_submission(&submission);
            let (sender, receiver) = std::sync::mpsc::channel();
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = sender.send(result);
                });
            let poll_result = device.poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            });
            receiver
                .recv_timeout(Duration::from_secs(2))
                .map_err(|error| format!("Q53 probe map callback failed: {error}"))?
                .map_err(|error| format!("Q53 probe map failed: {error}"))?;
            let values = {
                let mapped = readback
                    .slice(..)
                    .get_mapped_range()
                    .map_err(|error| format!("Q53 probe mapped range failed: {error}"))?;
                mapped
                    .chunks_exact(16)
                    .map(|record| {
                        [
                            u32::from_le_bytes(record[0..4].try_into().unwrap()),
                            u32::from_le_bytes(record[4..8].try_into().unwrap()),
                            u32::from_le_bytes(record[8..12].try_into().unwrap()),
                            u32::from_le_bytes(record[12..16].try_into().unwrap()),
                        ]
                    })
                    .collect::<Vec<_>>()
            };
            readback.unmap();
            poll_result.map_err(|error| format!("Q53 probe GPU wait failed: {error}"))?;
            Ok(values)
        })();
        let validation = crate::fullwide_gpu_runtime::pop_validation_scope_bounded(device, scope);
        drop(_lock);
        context.ensure_healthy()?;
        if let Some(problem) = validation? {
            return Err(format!("Q53 low64 probe validation failed: {problem}"));
        }
        dispatch_result
    }

    fn q53_low64_mul_expected(a: u64, b: u64) -> u64 {
        (u128::from(a) * u128::from(b)) as u64
    }

    #[test]
    fn low64_hash_multiplier_adversarial_vectors_match_u128_oracle() {
        assert_eq!(q53_low64_mul_expected(u64::MAX, u64::MAX), 1);
        assert_eq!(
            q53_low64_mul_expected(0xffff_ffff, 0xffff_ffff),
            0xffff_fffe_0000_0001
        );
        assert_eq!(q53_low64_mul_expected(1u64 << 32, 1u64 << 32), 0);
        let cases = low64_probe_cases();
        assert!(cases.len() >= 1400);
        assert!(cases.iter().any(|(a, _)| *a == (-1i64) as u64));
        assert!(cases.iter().any(|(_, b)| *b == 0x9e37_79b9_7f4a_7c15));
        assert!(cases.iter().any(|(_, b)| *b == 0xbf58_476d_1ce4_e5b9));
    }

    #[test]
    #[ignore = "native GPU; compares the Q53 shader low64 hash multiply with independent Rust u128 modulo results"]
    fn native_q53_low64_hash_multiplier_matches_u128() -> Result<(), String> {
        let context = GpuContext::standalone()?;
        let runtime = HybridPipeline::new(context.clone())?;
        let cases = low64_probe_cases();
        let actual = run_q53_arithmetic_probe(&context, &runtime.q53_layout, &cases, 7)?;
        assert_eq!(actual.len(), cases.len());
        for (index, (&(a, b), got)) in cases.iter().zip(&actual).enumerate() {
            let expected = q53_low64_mul_expected(a, b);
            let product = u64::from(got[0]) | (u64::from(got[1]) << 32);
            assert_eq!(
                product, expected,
                "Q53 low64 product mismatch at case {index}: {a:#018x} * {b:#018x}"
            );
            assert_eq!(got[2], 1, "low64 probe flag at case {index}");
        }
        Ok(())
    }

    #[test]
    fn q53_u128_multiplier_adversarial_vectors_match_u128_oracle() {
        let cases = low64_probe_cases();
        assert!(cases.len() >= 1400);
        for &(a, b) in &cases {
            let expected = u128::from(a) * u128::from(b);
            let words = [
                expected as u32,
                (expected >> 32) as u32,
                (expected >> 64) as u32,
                (expected >> 96) as u32,
            ];
            let reconstructed = u128::from(words[0])
                | (u128::from(words[1]) << 32)
                | (u128::from(words[2]) << 64)
                | (u128::from(words[3]) << 96);
            assert_eq!(reconstructed, expected);
        }
        assert_eq!(
            u128::from(u64::MAX) * u128::from(u64::MAX),
            u128::MAX - ((1u128 << 65) - 2)
        );
    }

    #[test]
    #[ignore = "native GPU; compares all four words of the Q53 shader u128 multiplier with independent Rust u128 products"]
    fn native_q53_u128_multiplier_matches_u128() -> Result<(), String> {
        let context = GpuContext::standalone()?;
        let runtime = HybridPipeline::new(context.clone())?;
        let cases = low64_probe_cases();
        let actual = run_q53_arithmetic_probe(&context, &runtime.q53_layout, &cases, 0)?;
        assert_eq!(actual.len(), cases.len());
        for (index, (&(a, b), got)) in cases.iter().zip(&actual).enumerate() {
            let expected = u128::from(a) * u128::from(b);
            let expected_words = [
                expected as u32,
                (expected >> 32) as u32,
                (expected >> 64) as u32,
                (expected >> 96) as u32,
            ];
            assert_eq!(
                *got, expected_words,
                "Q53 u128 product mismatch at case {index}: {a:#018x} * {b:#018x}"
            );
        }
        Ok(())
    }

    #[test]
    fn q53_uniform_comes_from_the_validated_fullwide_identity_descriptor() {
        let params = fullwide_turbulence::prepare_params(1920, 1080, 19.0 / 12.0, controls())
            .expect("valid Fullwide controls");
        let uniform = prepare_q53_uniform(params).expect("identity/default Q53 scope");
        assert_eq!((word(uniform, 0), word(uniform, 1)), (1920, 1080));
        assert_eq!((word(uniform, 4), word(uniform, 5)), (37, 0));
        assert_ne!((word(uniform, 2), word(uniform, 3)), (0, 0));
        assert!(word(uniform, 6) != 0 || word(uniform, 7) != 0);
        assert_eq!(
            (word(uniform, 8), word(uniform, 9)),
            (word(uniform, 6), word(uniform, 7))
        );
        assert_eq!((word(uniform, 12), word(uniform, 13)), (0, 0));
    }

    #[test]
    fn q53_uniform_refuses_out_of_model_fullwide_controls() {
        let mut changed = controls();
        changed.lacunarity = 3.0;
        let params = fullwide_turbulence::prepare_params(64, 36, 1.0, changed)
            .expect("Fullwide still admits nondefault controls");
        assert!(prepare_q53_uniform(params).is_none());

        let mut changed = controls();
        changed.rotation_degrees = 15.0;
        let params = fullwide_turbulence::prepare_params(64, 36, 1.0, changed)
            .expect("Fullwide still admits affine controls");
        assert!(prepare_q53_uniform(params).is_none());
    }

    #[test]
    fn q53_model_v8_independent_radius_vectors_and_descriptor_binding() {
        // Frozen vectors were calculated from model-v8's outward-rounded
        // binary64 equations, independently of this Rust packer.
        for (width, height, scale, time, radius) in [
            (1920, 1080, 70.0, 19.0 / 12.0, 4092u64),
            (67, 41, 70.0, 13.0 / 24.0, 3685u64),
            (1920, 1080, 500.0, 301.0 / 120.0, 3739u64),
        ] {
            let mut controls = controls();
            controls.scale = scale;
            let params = fullwide_turbulence::prepare_params(width, height, time, controls)
                .expect("valid descriptor");
            let prepared = prepare_q53_uniform(params).expect("Q53-admitted descriptor");
            let actual_radius = u64::from(word(prepared, 2)) | (u64::from(word(prepared, 3)) << 32);
            assert_eq!(actual_radius, radius, "{width}x{height} scale={scale}");
            assert_eq!(prepared.fullwide_descriptor, params.to_uniform_bytes());
        }
    }

    #[test]
    fn q53_admission_refuses_each_unsupported_control_and_resource_limit() {
        let base = fullwide_turbulence::prepare_params(67, 41, 13.0 / 24.0, controls())
            .expect("valid baseline");
        let mut cases = Vec::new();
        for (slot, value) in [
            (0, 70.0f64.to_bits()),
            (1, 1.0f64.to_bits()),
            (2, 2.0f64.to_bits()),
        ] {
            let mut params = base;
            params.values[slot][0] = value as u32;
            params.values[slot][1] = (value >> 32) as u32;
            if slot == 0 {
                params.values[0][0] = 0;
                params.values[0][1] = 0x3ff0_0000;
            } else if slot == 1 {
                params.values[1][0] = 0;
                params.values[1][1] = 0x7ff0_0000;
            } else {
                params.values[2][0] = 0;
                params.values[2][1] = 0x4008_0000;
            }
            cases.push(params);
        }
        let mut seed = base;
        seed.values[4][0] = 65_536;
        cases.push(seed);
        let mut offset = base;
        offset.values[5][0] = 1;
        cases.push(offset);
        let mut phase = base;
        phase.values[9][0] = 1;
        cases.push(phase);
        let mut transformed = base;
        transformed.flags = 0;
        cases.push(transformed);
        let mut too_wide = base;
        too_wide.width = 8193;
        cases.push(too_wide);
        for (index, params) in cases.into_iter().enumerate() {
            assert!(
                prepare_q53_uniform(params).is_none(),
                "unsupported case {index}"
            );
        }
        assert_eq!(
            q53_result_buffer_bytes(base, &wgpu::Limits::downlevel_defaults()),
            Some(67 * 41 * 8)
        );
        let mut oversized = base;
        oversized.width = 8192;
        oversized.height = 8192;
        let tiny = wgpu::Limits {
            max_storage_buffer_binding_size: 1024,
            max_buffer_size: 1024,
            ..wgpu::Limits::downlevel_defaults()
        };
        assert_eq!(q53_result_buffer_bytes(oversized, &tiny), None);
    }

    #[test]
    fn q53_hybrid_shader_entrypoints_bindings_and_uniform_layout_validate() {
        fn validate(source: &str, label: &str) -> wgpu::naga::Module {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|error| panic!("{label} parse failed: {error}"));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("{label} validation failed: {error:#?}"));
            module
        }
        let cert = validate(Q53_CERTIFIER_WGSL, "Q53 certifier");
        let horizontal = validate(Q53_HORIZONTAL_WGSL, "Q53 horizontal cache");
        assert!(cert
            .entry_points
            .iter()
            .any(|entry| entry.name == "turbulence_q53_certify"));
        assert!(cert
            .entry_points
            .iter()
            .any(|entry| entry.name == "q53_arithmetic_probe"));
        assert!(horizontal
            .entry_points
            .iter()
            .any(|entry| entry.name == "q53_horizontal_cache_build"));
        assert!(horizontal
            .entry_points
            .iter()
            .any(|entry| entry.name == "turbulence_q53_certify_horizontal"));
        assert!(horizontal
            .entry_points
            .iter()
            .any(|entry| entry.name == "q53_arithmetic_probe"));
        let combined = format!(
            "{}\n{}",
            fullwide_turbulence::WIDE_TURBULENCE_WGSL,
            HYBRID_SUFFIX_WGSL
        );
        let hybrid = validate(&combined, "Fullwide hybrid");
        assert!(hybrid
            .entry_points
            .iter()
            .any(|entry| entry.name == "wide_turbulence_main"));
        assert!(hybrid
            .entry_points
            .iter()
            .any(|entry| entry.name == "wide_turbulence_q53_hybrid_main"));
        assert!(cert
            .entry_points
            .iter()
            .all(|entry| entry.stage == wgpu::naga::ShaderStage::Compute));
        assert!(hybrid
            .entry_points
            .iter()
            .all(|entry| entry.stage == wgpu::naga::ShaderStage::Compute));
        let override_module = validate(TEST_OVERRIDE_WGSL, "test record override");
        let cost_module = validate(COST_DIAGNOSTIC_WGSL, "cost diagnostic");
        assert_eq!(cost_module.entry_points.len(), 1);
        assert_eq!(cost_module.entry_points[0].name, "q53_cost_diagnostic");
        assert_eq!(override_module.entry_points.len(), 1);
        assert_eq!(override_module.entry_points[0].name, "q53_test_override");
        let resource_bindings = |module: &wgpu::naga::Module| {
            module
                .global_variables
                .iter()
                .filter_map(|(_, variable)| {
                    variable.binding.as_ref().map(|binding| {
                        (
                            variable.name.clone().unwrap_or_default(),
                            binding.group,
                            binding.binding,
                        )
                    })
                })
                .collect::<Vec<_>>()
        };
        assert!(resource_bindings(&override_module).contains(&("records".into(), 0, 0)));
        assert!(resource_bindings(&override_module).contains(&("controls".into(), 0, 1)));
        assert!(resource_bindings(&override_module).contains(&("route_counts".into(), 0, 2)));
        assert!(resource_bindings(&cost_module).contains(&("records".into(), 0, 0)));
        assert!(resource_bindings(&cost_module).contains(&("counts".into(), 0, 1)));
        assert!(resource_bindings(&cost_module).contains(&("extent".into(), 0, 2)));
        assert!(resource_bindings(&cert).contains(&("params".into(), 0, 0)));
        assert!(resource_bindings(&cert).contains(&("result_words".into(), 0, 1)));
        assert!(resource_bindings(&cert).contains(&("probe_inputs".into(), 0, 2)));
        assert!(resource_bindings(&cert).contains(&("probe_outputs".into(), 0, 3)));
        for (name, binding) in [
            ("params", 0),
            ("result_words", 1),
            ("horizontal_words", 4),
            ("cache_row_table", 5),
            ("cache_fault_status", 6),
        ] {
            assert!(resource_bindings(&horizontal).contains(&(name.into(), 0, binding)));
        }
        assert!(resource_bindings(&hybrid).contains(&("wide_source".into(), 0, 0)));
        assert!(resource_bindings(&hybrid).contains(&("wide_output".into(), 0, 1)));
        assert!(resource_bindings(&hybrid).contains(&("wide_params".into(), 0, 2)));
        assert!(resource_bindings(&hybrid).contains(&("wide_fault_status".into(), 0, 3)));
        assert!(resource_bindings(&hybrid).contains(&("q53_certified_words".into(), 0, 4)));
        let wide_params = hybrid
            .global_variables
            .iter()
            .find(|(_, variable)| variable.name.as_deref() == Some("wide_params"))
            .expect("320-byte Fullwide uniform")
            .1;
        match &hybrid.types[wide_params.ty].inner {
            wgpu::naga::TypeInner::Struct { span, .. } => assert_eq!(*span, 320),
            other => panic!("Fullwide uniform must be a struct, got {other:?}"),
        }
        let params = cert
            .global_variables
            .iter()
            .find(|(_, variable)| variable.name.as_deref() == Some("params"))
            .expect("certifier uniform")
            .1;
        let (members, span) = match &cert.types[params.ty].inner {
            wgpu::naga::TypeInner::Struct { members, span } => (members, *span),
            other => panic!("Q53 uniform is not a struct: {other:?}"),
        };
        assert_eq!(span, Q53_UNIFORM_BYTES as u32);
        assert_eq!(
            members
                .iter()
                .map(|member| member.offset)
                .collect::<Vec<_>>(),
            [0]
        );
        match &cert.types[members[0].ty].inner {
            wgpu::naga::TypeInner::Array {
                size: wgpu::naga::ArraySize::Constant(count),
                stride,
                ..
            } => {
                assert_eq!(count.get(), 4);
                assert_eq!(*stride, 16);
            }
            other => panic!("Q53 uniform words must be array<vec4<u32>, 4>, got {other:?}"),
        }
        assert_eq!(Q53_RESULT_BYTES_PER_PIXEL, 8);
        assert_eq!(320, std::mem::size_of::<WideParams>());
        assert_eq!(Q53_UNIFORM_BYTES, 64);
        let records = cert
            .global_variables
            .iter()
            .find(|(_, variable)| variable.name.as_deref() == Some("result_words"))
            .expect("certificate record storage")
            .1;
        match &cert.types[records.ty].inner {
            wgpu::naga::TypeInner::Array {
                size: wgpu::naga::ArraySize::Dynamic,
                stride,
                ..
            } => assert_eq!(*stride, Q53_RESULT_BYTES_PER_PIXEL as u32),
            other => panic!("certificate records must have 8-byte stride, got {other:?}"),
        }
        let cache_rows = horizontal
            .global_variables
            .iter()
            .find(|(_, variable)| variable.name.as_deref() == Some("cache_row_table"))
            .expect("four-record horizontal row table")
            .1;
        match &horizontal.types[cache_rows.ty].inner {
            wgpu::naga::TypeInner::Struct { members, span } => {
                assert_eq!(*span, 64);
                assert_eq!(members.len(), 1);
                match &horizontal.types[members[0].ty].inner {
                    wgpu::naga::TypeInner::Array {
                        size: wgpu::naga::ArraySize::Constant(count),
                        stride,
                        ..
                    } => {
                        assert_eq!(count.get(), 4);
                        assert_eq!(*stride, 16);
                    }
                    other => panic!("row table must be four vec4 records, got {other:?}"),
                }
            }
            other => panic!("Q53 row table must be a 64-byte struct, got {other:?}"),
        }
        let cache_status = horizontal
            .global_variables
            .iter()
            .find(|(_, variable)| variable.name.as_deref() == Some("cache_fault_status"))
            .expect("cache fault status is the shared four-byte atomic word")
            .1;
        match &horizontal.types[cache_status.ty].inner {
            wgpu::naga::TypeInner::Array {
                size: wgpu::naga::ArraySize::Dynamic,
                stride,
                base,
            } => {
                assert_eq!(*stride, 4);
                match &horizontal.types[*base].inner {
                    wgpu::naga::TypeInner::Atomic(scalar) => {
                        assert_eq!(scalar.kind, wgpu::naga::ScalarKind::Uint);
                        assert_eq!(scalar.width, 4);
                    }
                    other => panic!("cache fault status element must be atomic u32, got {other:?}"),
                }
            }
            other => panic!("cache fault status must be a runtime atomic u32 array, got {other:?}"),
        }
    }
}
