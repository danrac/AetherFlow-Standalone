//! Resident, viewer-only Chroma/Luma diagnostics.
//!
//! Unlike `gpu_chroma::Resources`, this path consumes and returns RGBA32F
//! textures. It never uploads or reads back a full-frame CPU image.

use crate::{document::Effect, error, gpu_context, gpu_frame::GpuFrame, Result};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, Weak},
};

const WGSL: &str = include_str!("../shaders/chroma_diagnostic.wgsl");

fn encode_params(values: &[f32; 32]) -> [u8; 128] {
    let mut bytes = [0u8; 128];
    for (index, value) in values.iter().enumerate() {
        bytes[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

#[derive(Clone)]
struct Pipelines {
    pass: Arc<wgpu::ComputePipeline>,
    display: Arc<wgpu::ComputePipeline>,
    pick: Arc<wgpu::ComputePipeline>,
}

type PipelineCache = HashMap<usize, (Weak<gpu_context::GpuContext>, Arc<Pipelines>)>;

static PIPELINES: OnceLock<Mutex<PipelineCache>> = OnceLock::new();

fn prune_expired_owners<T, V>(cache: &mut HashMap<usize, (Weak<T>, Arc<V>)>) {
    cache.retain(|_, (owner, _)| owner.strong_count() != 0);
}

fn pipelines(context: &Arc<gpu_context::GpuContext>) -> Result<Arc<Pipelines>> {
    let cache = PIPELINES.get_or_init(|| Mutex::new(HashMap::new()));
    let key = Arc::as_ptr(context) as usize;
    let mut cache = cache.lock().map_err(|_| {
        error(
            "GPU_KEYER_ERROR",
            "chroma.diagnostic",
            "pipeline cache is unavailable",
        )
    })?;
    // A pointer-keyed cache entry must not keep a dead device's pipelines
    // resident after its context is gone. Callers already holding an Arc keep
    // in-flight pipelines alive when an expired map entry is pruned.
    prune_expired_owners(&mut cache);
    if let Some((owner, pipelines)) = cache.get(&key) {
        if owner
            .upgrade()
            .is_some_and(|owner| Arc::ptr_eq(&owner, context))
        {
            return Ok(pipelines.clone());
        }
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "chroma.diagnostic", &message))?;
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Resident Chroma diagnostic"),
        source: wgpu::ShaderSource::Wgsl(WGSL.into()),
    });
    let make = |label, entry_point| {
        Arc::new(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: None,
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            }),
        )
    };
    let built = Arc::new(Pipelines {
        pass: make("Resident Chroma diagnostic passes", "pass_main"),
        display: make("Resident Chroma diagnostic display", "display_main"),
        pick: make("Resident Chroma 3x3 picker", "pick_main"),
    });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(error(
            "GPU_KEYER_ERROR",
            "chroma.diagnostic",
            &validation.to_string(),
        ));
    }
    cache.insert(key, (Arc::downgrade(context), built.clone()));
    Ok(built)
}

fn validate_effect(effect: &Effect) -> Result<()> {
    if !matches!(effect.kind.as_str(), "chroma_key" | "luma_key") {
        return Err(error(
            "INVALID_VALUE",
            "chroma.diagnostic",
            "unsupported keyer kind",
        ));
    }
    if !effect.amount.is_finite() || !(0.0..=1.0).contains(&effect.amount) {
        return Err(error(
            "INVALID_VALUE",
            "chroma.diagnostic",
            "effect amount is outside [0,1]",
        ));
    }
    let schema = crate::effects::parameters(&effect.kind);
    if schema.is_empty()
        || effect
            .params
            .keys()
            .any(|name| !schema.iter().any(|entry| entry.0 == name))
    {
        return Err(error(
            "INVALID_VALUE",
            "chroma.diagnostic",
            "effect parameters do not match the keyer schema",
        ));
    }
    for (name, _, _, minimum, maximum) in &schema {
        let value = crate::effects::parameter(effect, name);
        if !value.is_finite() || value < *minimum || value > *maximum {
            return Err(error(
                "INVALID_VALUE",
                "chroma.diagnostic",
                "effect parameter is nonfinite or outside its schema range",
            ));
        }
    }
    Ok(())
}

fn cancelled(check: &dyn Fn() -> bool) -> Result<()> {
    if check() {
        Err(error(
            "CANCELLED",
            "chroma.diagnostic",
            "request was superseded",
        ))
    } else {
        Ok(())
    }
}

/// Generate a resident diagnostic frame from an already resident effect input.
/// `mode` follows the existing Chroma UI labels and CPU oracle contract.
pub fn render(
    source: &GpuFrame,
    effect: &Effect,
    mode: &str,
    cancelled_check: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    cancelled(cancelled_check)?;
    validate_effect(effect)?;
    if !source.role().is_color() {
        return Err(error(
            "INVALID_VALUE",
            "chroma.diagnostic",
            "diagnostics require a color source",
        ));
    }
    if !matches!(
        mode,
        "Raw matte" | "Refined matte" | "Despill" | "Final result"
    ) {
        return Err(error(
            "INVALID_VALUE",
            "chroma.diagnostic",
            "unknown display mode",
        ));
    }
    let width = source.width();
    let height = source.height();
    let bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(8))
        .filter(|size| {
            *size
                <= source
                    .context()
                    .device
                    .limits()
                    .max_storage_buffer_binding_size
        })
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "chroma.diagnostic",
                "frame exceeds storage binding limit",
            )
        })?;
    let context = source.context();
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "chroma.diagnostic", &message))?;
    let transient_bytes = bytes
        .checked_mul(2)
        .and_then(|value| value.checked_add(6 * 128))
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "chroma.diagnostic",
                "scratch byte count overflow",
            )
        })?;
    let mut reservation =
        context.reserve_transient(transient_bytes, "Chroma diagnostic scratch")?;
    let cached = pipelines(&context)?;
    let pipeline = &cached.pass;
    let output_pipeline = &cached.display;
    let device = &context.device;
    let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
    let make_buffer = |label| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes,
            usage,
            mapped_at_creation: false,
        })
    };
    let a = make_buffer("Chroma diagnostic A");
    let b = make_buffer("Chroma diagnostic B");
    let params: Vec<_> = (0..6)
        .map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Chroma diagnostic parameters"),
                size: 128,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
        .collect();
    let mut values = [0.0f32; 32];
    values[0] = width as f32;
    values[1] = height as f32;
    for (index, name) in [
        "screenR",
        "screenG",
        "screenB",
        "similarity",
        "softness",
        "black",
        "white",
        "gamma",
        "grow",
        "feather",
        "despill",
        "balance",
    ]
    .iter()
    .enumerate()
    {
        values[index + 4] = crate::effects::parameter(effect, name) as f32;
    }
    // The CPU oracle rounds these scalar radii with f64::round (ties away
    // from zero). Resolve that bounded control math before dispatch so shader
    // conversion cannot introduce a different halfway rule.
    values[12] = crate::effects::parameter(effect, "grow").round() as f32;
    values[13] = crate::effects::parameter(effect, "feather").round() as f32;
    values[16] = if effect.kind == "luma_key" { 1.0 } else { 0.0 };
    values[17] = crate::effects::parameter(effect, "lower") as f32;
    values[18] = crate::effects::parameter(effect, "upper") as f32;
    values[19] = crate::effects::parameter(effect, "invert") as f32;
    values[20] = effect.amount as f32;
    values[21] = match mode {
        "Raw matte" => 0.0,
        "Refined matte" => 1.0,
        "Despill" => 2.0,
        _ => 3.0,
    };
    if values[4..22].iter().any(|value| !value.is_finite()) || values[11] <= 0.0 {
        return Err(error(
            "INVALID_VALUE",
            "chroma.diagnostic",
            "effect parameters must be finite and gamma positive",
        ));
    }

    let output = Arc::new(device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Resident Chroma diagnostic frame"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    }));
    // Establish persistent texture-budget ownership before commands can reference it.
    let output_frame = GpuFrame::from_texture(
        context.clone(),
        output.clone(),
        width,
        height,
        source.time(),
        source.role(),
        source.depth(),
        source.hdr(),
    )?;
    let output_view = output.create_view(&Default::default());
    let source_view = source.texture().create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    let mut previous_is_a = false;
    for stage in 0..=4u32 {
        cancelled(cancelled_check)?;
        values[2] = stage as f32;
        context
            .queue
            .write_buffer(&params[stage as usize], 0, &encode_params(&values));
        let target = if stage % 2 == 0 { &a } else { &b };
        let previous = if stage == 0 {
            &b
        } else if previous_is_a {
            &a
        } else {
            &b
        };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Chroma diagnostic pass bindings"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params[stage as usize].as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: previous.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: target.as_entire_binding(),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Chroma diagnostic pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(width.div_ceil(16), height.div_ceil(16), 1);
        previous_is_a = stage % 2 == 0;
    }
    cancelled(cancelled_check)?;
    values[2] = 5.0;
    context
        .queue
        .write_buffer(&params[5], 0, &encode_params(&values));
    let previous = if previous_is_a { &a } else { &b };
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Chroma diagnostic display bindings"),
        layout: &output_pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params[5].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&source_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: previous.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&output_view),
            },
        ],
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Chroma diagnostic display"),
            timestamp_writes: None,
        });
        pass.set_pipeline(output_pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(width.div_ceil(16), height.div_ceil(16), 1);
    }
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "chroma.diagnostic", &message))?;
    cancelled(cancelled_check)?;
    Ok(output_frame)
}

/// Average the clamped 3×3 source neighborhood on the GPU. Only one vec4
/// (RGB plus contributing-pixel count) crosses back to the CPU.
pub fn pick_3x3(
    source: &GpuFrame,
    x: u32,
    y: u32,
    cancelled_check: &dyn Fn() -> bool,
) -> Result<Option<[f64; 3]>> {
    cancelled(cancelled_check)?;
    if x >= source.width() || y >= source.height() {
        return Err(error(
            "INVALID_VALUE",
            "chroma.picker",
            "sample point is outside the source",
        ));
    }
    if !source.role().is_color() {
        return Err(error(
            "INVALID_VALUE",
            "chroma.picker",
            "picker requires a color source",
        ));
    }
    let context = source.context();
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "chroma.picker", &message))?;
    let mut reservation = context.reserve_transient(160, "Chroma picker readback")?;
    let cached = pipelines(&context)?;
    let pipeline = &cached.pick;
    let device = &context.device;
    let mut values = [0.0f32; 32];
    values[0] = source.width() as f32;
    values[1] = source.height() as f32;
    values[22] = x as f32;
    values[23] = y as f32;
    cancelled(cancelled_check)?;
    let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let params = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Chroma picker parameters"),
        size: 128,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    context
        .queue
        .write_buffer(&params, 0, &encode_params(&values));
    let result = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Chroma picker result"),
        size: 16,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Chroma picker tiny readback"),
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let view = source.texture().create_view(&Default::default());
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Chroma picker bindings"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: result.as_entire_binding(),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Chroma 3x3 picker"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&result, 0, &readback, 0, 16);
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    if let Some(validation) = pollster::block_on(validation_scope.pop()) {
        return Err(error(
            "GPU_PICKER_ERROR",
            "chroma.picker",
            &validation.to_string(),
        ));
    }
    let slice = readback.slice(..16);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    slice.map_async(wgpu::MapMode::Read, move |mapped| {
        let _ = tx.send(mapped);
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        cancelled(cancelled_check)?;
        context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "chroma.picker", &message))?;
        match rx.try_recv() {
            Ok(mapped) => {
                mapped.map_err(|failure| {
                    error("GPU_READBACK_ERROR", "chroma.picker", &failure.to_string())
                })?;
                break;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(error(
                    "GPU_READBACK_ERROR",
                    "chroma.picker",
                    "mapping callback was lost",
                ));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        if std::time::Instant::now() >= deadline {
            return Err(error(
                "GPU_WAIT_ERROR",
                "chroma.picker",
                "bounded GPU readback timed out",
            ));
        }
        device
            .poll(wgpu::PollType::Poll)
            .map_err(|failure| error("GPU_WAIT_ERROR", "chroma.picker", &failure.to_string()))?;
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let mapped = slice
        .get_mapped_range()
        .map_err(|failure| error("GPU_READBACK_ERROR", "chroma.picker", &failure.to_string()))?;
    let values: [f32; 4] =
        std::array::from_fn(|i| f32::from_le_bytes(mapped[i * 4..i * 4 + 4].try_into().unwrap()));
    drop(mapped);
    readback.unmap();
    if values.iter().any(|value| !value.is_finite()) {
        return Err(error(
            "GPU_DEVICE_ERROR",
            "chroma.picker",
            "GPU returned a nonfinite sample",
        ));
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "chroma.picker", &message))?;
    cancelled(cancelled_check)?;
    Ok((values[3] > 0.0).then(|| [values[0] as f64, values[1] as f64, values[2] as f64]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_cache_prunes_dead_owners_and_retains_inflight_arcs() {
        let live_owner = Arc::new(());
        let live_value = Arc::new("live-pipeline");
        let mut cache = HashMap::new();
        cache.insert(1, (Arc::downgrade(&live_owner), live_value.clone()));

        let expired_owner = Arc::new(());
        let expired_value = Arc::new("inflight-pipeline");
        let in_flight = expired_value.clone();
        cache.insert(2, (Arc::downgrade(&expired_owner), expired_value));
        drop(expired_owner);

        prune_expired_owners(&mut cache);
        assert_eq!(cache.len(), 1);
        assert!(cache.contains_key(&1));
        assert_eq!(&**cache.get(&1).unwrap().1, "live-pipeline");
        assert_eq!(*in_flight, "inflight-pipeline");
        assert_eq!(Arc::strong_count(&in_flight), 1);
        assert!(Arc::ptr_eq(&cache.get(&1).unwrap().1, &live_value));
    }

    #[test]
    #[ignore = "authorized native GPU benchmark; run serially with exact candidate"]
    fn native_chroma_ui_chain_hd_uhd_four_modes() {
        use crate::{
            document::{Document, Time},
            render,
        };
        use std::time::Instant;

        fn fixture(width: u32, height: u32) -> (Document, String) {
            let mut doc = Document::parse(include_bytes!("../examples/two-solids.json")).unwrap();
            if !doc
                .required_features
                .iter()
                .any(|feature| feature == "gpu-large-canvas.v1")
            {
                doc.required_features.push("gpu-large-canvas.v1".into());
            }
            let composition = doc.composition_mut();
            composition.width = width;
            composition.height = height;
            for layer in &mut composition.layers {
                layer.size = [width as f64, height as f64];
            }
            let source_id = "solid-blue".to_owned();
            let source = composition
                .layers
                .iter_mut()
                .find(|layer| layer.id == source_id)
                .unwrap();
            source.color_linear = [0.02, 0.85, 0.07, 1.0];
            source.position = [0.0, 0.0];
            source.opacity = 1.0;
            doc.validate().unwrap();
            (doc, source_id)
        }

        fn wait(context: &gpu_context::GpuContext) {
            context
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(std::time::Duration::from_secs(60)),
                })
                .expect("GPU chain completion");
        }

        fn run_once(
            doc: &Document,
            layer_id: &str,
            effect: &crate::document::Effect,
            mode: &str,
        ) -> GpuFrame {
            let layer = doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            let source = render::effect_input_gpu_cancelable(
                doc,
                layer,
                Time::new(0, 24).unwrap(),
                0,
                &|| false,
            )
            .unwrap();
            let output = render(&source, effect, mode, &|| false).unwrap();
            let display = crate::gpu_display::prepare_canvas_sized(
                &output,
                output.width(),
                output.height(),
                &|| false,
            )
            .unwrap();
            assert_eq!(
                [display.width(), display.height()],
                [output.width(), output.height()]
            );
            let context = source.context();
            wait(&context);
            drop(display);
            output
        }

        let modes = ["Raw matte", "Refined matte", "Despill", "Final result"];
        let mut effect = crate::effects::default_effect("chroma_key");
        effect.params.insert("screenR".into(), 0.02);
        effect.params.insert("screenG".into(), 0.85);
        effect.params.insert("screenB".into(), 0.07);
        effect.params.insert("similarity".into(), 0.25);
        effect.params.insert("softness".into(), 0.35);
        effect.params.insert("feather".into(), 1.0);
        effect.amount = 0.8;
        validate_effect(&effect).expect("benchmark effect schema");

        // Build and validate every document before creating/using the shared GPU.
        let fixtures = [[1920, 1080], [3840, 2160]].map(|[width, height]| {
            let fixture = fixture(width, height);
            let layer = fixture
                .0
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == fixture.1)
                .unwrap();
            assert_eq!(fixture.0.composition().width, width);
            assert_eq!(fixture.0.composition().height, height);
            assert_eq!(layer.kind, "solid");
            fixture
        });
        let fixture_bytes: Vec<Vec<u8>> = fixtures
            .iter()
            .map(|(doc, _)| serde_json::to_vec(doc).expect("fixture serialization"))
            .collect();
        crate::render::reset_cpu_pixel_path_counters();
        crate::plugin_api::reset_cpu_effect_worker_stats();
        let _gpu = gpu_context::shared().expect("authorized native GPU context");

        for (fixture_index, ([width, height], (doc, layer_id))) in [[1920, 1080], [3840, 2160]]
            .into_iter()
            .zip(fixtures)
            .enumerate()
        {
            let context = gpu_context::shared().unwrap();
            let baseline = context.reset_gpu_resource_high_water().unwrap();
            // Record a separate first canvas-size request. HD follows shared
            // device initialization; UHD follows the completed HD chain.
            let start = Instant::now();
            drop(run_once(&doc, &layer_id, &effect, modes[0]));
            let size_first_request_ms = start.elapsed().as_secs_f64() * 1000.0;
            let first_request_scope = if width == 1920 {
                "after_device_initialization"
            } else {
                "after_hd_chain"
            };
            eprintln!(
                "CHROMA_UI_CHAIN_FIRST_REQUEST {{\"width\":{width},\"height\":{height},\"scope\":\"{first_request_scope}\",\"elapsed_ms\":{size_first_request_ms:.3}}}"
            );

            let oracle = crate::render::Image {
                role: crate::render::ImageRole::Color,
                width: 1,
                height: 1,
                time: Time::new(0, 24).unwrap(),
                pixels: vec![[0.02, 0.85, 0.07, 1.0]],
            };
            let expected_picks: Vec<_> = modes
                .iter()
                .map(|mode| {
                    let expected = crate::chroma::diagnostic(&oracle, &effect, mode).pixels[0];
                    if expected[3] <= 1.0e-6 {
                        None
                    } else {
                        Some(crate::chroma::straight(expected).map(crate::chroma::encoded))
                    }
                })
                .collect();

            for (mode_index, mode) in modes.into_iter().enumerate() {
                for _ in 0..3 {
                    drop(run_once(&doc, &layer_id, &effect, mode));
                }
                let mut timings_ms = Vec::with_capacity(5);
                for sample_index in 0..5 {
                    let start = Instant::now();
                    let output = run_once(&doc, &layer_id, &effect, mode);
                    timings_ms.push(start.elapsed().as_secs_f64() * 1000.0);
                    // The fixed 16-byte picker is outside the timer. Check its
                    // first sample against an independent constant-color CPU oracle.
                    let pick = pick_3x3(&output, width / 2, height / 2, &|| false).unwrap();
                    if sample_index == 0 {
                        match (pick, expected_picks[mode_index]) {
                            (Some(actual), Some(expected)) => {
                                assert!(actual.iter().all(|value| value.is_finite()));
                                for (actual, expected) in actual.into_iter().zip(expected) {
                                    assert!(
                                        (actual - f64::from(expected)).abs() <= 2.0e-6,
                                        "picker/oracle mismatch for {mode}: {actual} vs {expected}"
                                    );
                                }
                            }
                            (None, None) => {}
                            pair => panic!("picker alpha skip disagrees with CPU oracle: {pair:?}"),
                        }
                    } else if let Some(actual) = pick {
                        assert!(actual.iter().all(|value| value.is_finite()));
                    }
                    wait(&context);
                    drop(output);
                }
                timings_ms.sort_by(f64::total_cmp);
                let usage = context.gpu_resource_usage().unwrap();
                eprintln!(
                    "CHROMA_UI_CHAIN_BENCH {{\"width\":{width},\"height\":{height},\"mode\":\"{mode}\",\"warmup_count\":3,\"samples_ms\":{:?},\"median_ms\":{:.3},\"texture_current\":{},\"texture_peak\":{},\"transient_current\":{},\"transient_peak\":{},\"picker_readbacks\":5,\"picker_bytes_each\":16}}",
                    timings_ms,
                    timings_ms[timings_ms.len() / 2],
                    usage.tracked_textures.current_bytes,
                    usage.tracked_textures.peak_bytes,
                    usage.transient_reservations.current_bytes,
                    usage.transient_reservations.peak_bytes,
                );
                assert_eq!(
                    crate::render::cpu_pixel_path_counters(),
                    crate::render::CpuPixelPathCounters::default(),
                    "diagnostic UI chain invoked a CPU pixel path"
                );
                assert_eq!(
                    crate::plugin_api::cpu_effect_worker_stats(),
                    crate::plugin_api::CpuEffectWorkerStats::default(),
                    "diagnostic UI chain started a CPU effect worker"
                );
                assert_eq!(
                    serde_json::to_vec(&doc).unwrap(),
                    fixture_bytes[fixture_index],
                    "benchmark mutated the source document"
                );
            }
            let final_usage = context.gpu_resource_usage().unwrap();
            assert_eq!(
                final_usage.tracked_textures.current_bytes, baseline.tracked_textures.current_bytes,
                "all output textures should be released after the HD/UHD chain"
            );
            assert_eq!(
                final_usage.transient_reservations.current_bytes,
                baseline.transient_reservations.current_bytes,
                "all transient reservations should be released after the HD/UHD chain"
            );
        }
    }

    #[test]
    #[ignore = "requires the authorized native GPU runner"]
    fn resident_diagnostics_match_cpu_oracle_without_full_frame_readback_path() {
        use crate::{
            chroma,
            document::Time,
            render::{Image, ImageRole},
        };
        let mut image = Image {
            role: ImageRole::Color,
            width: 8,
            height: 8,
            time: Time::new(0, 24).unwrap(),
            pixels: (0..64)
                .map(|i| {
                    let x = (i % 8) as f32 / 7.0;
                    let y = (i / 8) as f32 / 7.0;
                    let alpha = if i % 9 == 0 { 0.0 } else { 0.25 + x * 0.75 };
                    [x * alpha, y * alpha, (1.0 - x) * alpha, alpha]
                })
                .collect(),
        };
        // Exercise untonemapped HDR values through every display mode.
        image.pixels[1] = [1.5, 0.75, 0.25, 1.0];
        let mut effect = crate::effects::default_effect("chroma_key");
        effect.params.insert("screenR".into(), 0.0);
        effect.params.insert("screenG".into(), 1.0);
        effect.params.insert("screenB".into(), 0.0);
        effect.params.insert("similarity".into(), 0.25);
        effect.params.insert("softness".into(), 0.35);
        effect.params.insert("feather".into(), 1.0);
        effect.amount = 0.8;
        let source = GpuFrame::upload_image(&image, 32, true).unwrap();
        for mode in ["Raw matte", "Refined matte", "Despill", "Final result"] {
            let output = render(&source, &effect, mode, &|| false).unwrap();
            assert!(output.hdr(), "diagnostic output must preserve HDR metadata");
            let actual = output.readback_image().unwrap();
            let expected = chroma::diagnostic(&image, &effect, mode);
            let max_error = actual
                .pixels
                .iter()
                .zip(expected.pixels.iter())
                .flat_map(|(a, b)| a.iter().zip(b.iter()))
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_error <= 2.0e-6,
                "{mode} maximum component error {max_error}"
            );
        }
        let picked = pick_3x3(&source, 0, 0, &|| false).unwrap().unwrap();
        let mut expected_pick = [0.0f64; 3];
        let mut contributing = 0.0;
        for y in -1..=1 {
            for x in -1..=1 {
                let sx = x.clamp(0, image.width as i32 - 1) as usize;
                let sy = y.clamp(0, image.height as i32 - 1) as usize;
                let pixel = image.pixels[sy * image.width as usize + sx];
                if pixel[3] > 1e-6 {
                    let encoded = chroma::straight(pixel).map(chroma::encoded);
                    for channel in 0..3 {
                        expected_pick[channel] += encoded[channel] as f64;
                    }
                    contributing += 1.0;
                }
            }
        }
        for channel in 0..3 {
            expected_pick[channel] /= contributing;
            assert!((picked[channel] - expected_pick[channel]).abs() <= 2e-6);
        }
        assert!(pick_3x3(&source, 8, 0, &|| false).is_err());

        // Drain the picker's asynchronous submission before taking the
        // cancellation baseline; its transient readback lease may still be
        // completing when pick_3x3 returns.
        let context = source.context();
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .unwrap();
        // Cancellation after one encoded pass must drop both unsubmitted
        // scratch reservations and the pretracked output texture lease.
        let texture_baseline = context.logical_texture_usage().unwrap().current_bytes;
        let scratch_baseline = context.transient_reservation_usage().unwrap().current_bytes;
        let checks = std::sync::atomic::AtomicUsize::new(0);
        let cancel_after_first_stage =
            || checks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 2;
        assert!(render(&source, &effect, "Final result", &cancel_after_first_stage).is_err());
        assert_eq!(
            context.logical_texture_usage().unwrap().current_bytes,
            texture_baseline
        );
        assert_eq!(
            context.transient_reservation_usage().unwrap().current_bytes,
            scratch_baseline
        );
    }

    #[test]
    fn keyer_schema_validation_rejects_unbounded_or_unknown_parameters() {
        assert!(validate_effect(&crate::effects::default_effect("chroma_key")).is_ok());
        assert!(validate_effect(&crate::effects::default_effect("luma_key")).is_ok());

        let mut wrong_kind = crate::effects::default_effect("chroma_key");
        wrong_kind.kind = "not_a_keyer".into();
        assert!(validate_effect(&wrong_kind).is_err());

        let mut unknown = crate::effects::default_effect("chroma_key");
        unknown.params.insert("unexpected".into(), 0.0);
        assert!(validate_effect(&unknown).is_err());

        let mut huge_radius = crate::effects::default_effect("chroma_key");
        huge_radius.params.insert("grow".into(), 1_000_000.0);
        assert!(validate_effect(&huge_radius).is_err());

        let mut nonfinite = crate::effects::default_effect("luma_key");
        nonfinite.amount = f64::NAN;
        assert!(validate_effect(&nonfinite).is_err());
    }

    #[test]
    fn parameter_encoding_is_explicit_little_endian() {
        let mut values = [0.0f32; 32];
        values[0] = 1.0;
        values[1] = -2.5;
        let encoded = encode_params(&values);
        assert_eq!(&encoded[..4], &1.0f32.to_le_bytes());
        assert_eq!(&encoded[4..8], &(-2.5f32).to_le_bytes());
    }

    #[test]
    fn cancelled_render_fails_before_gpu_access() {
        assert!(cancelled(&|| true).is_err());
    }
}
