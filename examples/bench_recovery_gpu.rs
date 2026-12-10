use aetherflow_headless::{
    document::Time,
    gpu_compositor, gpu_context, gpu_display, gpu_effects, gpu_graph_ops,
    gpu_output::{
        self, AlphaMode, AlphaZeroRgb, ByteOrder, OutputFormat, OutputOptions, TransferEncoding,
    },
    gpu_particles, plugin_api, render, storage,
};
use serde_json::json;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn median_ms(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn sha256_file(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let output = std::process::Command::new("shasum")
        .arg("-a")
        .arg("256")
        .arg(path)
        .output()?;
    if !output.status.success() {
        return Err(format!("shasum failed for {}", path.display()).into());
    }
    let line = String::from_utf8(output.stdout)?;
    line.split_whitespace()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| format!("shasum returned no digest for {}", path.display()).into())
}

#[derive(serde::Serialize)]
struct GraphDispatchSample {
    width: u32,
    height: u32,
    mode: u32,
}

#[derive(serde::Serialize)]
struct EffectDispatchSample {
    effects: Vec<String>,
    extent: [u32; 2],
    effect_passes: u32,
    precision_passes: u32,
    upload_bytes: u64,
    readback_bytes: u64,
    completion_waited: bool,
    elapsed_ms: f64,
    adapter: String,
}

#[derive(serde::Serialize)]
struct ParticleDispatchSample {
    effect_id: String,
    particle_count: usize,
    effect_passes: u32,
    precision_passes: u32,
    upload_bytes: u64,
    readback_bytes: u64,
    elapsed_ms: f64,
    adapter: String,
}

#[derive(serde::Serialize)]
struct PassTimingSample {
    label: String,
    elapsed_ms: f64,
}

#[derive(serde::Serialize)]
struct FrameDispatchTelemetry {
    render_wall_ms: f64,
    display_or_pack_wall_ms: f64,
    render_and_consumer_wall_ms: f64,
    timestamp_resolve_wall_ms: Option<f64>,
    pass_timestamp_status: String,
    pass_timestamp_samples: Vec<PassTimingSample>,
    pass_timestamp_dropped: u32,
    queue_timestamp_status: String,
    queue_interval_ms: Option<f64>,
    graph_dispatches: Vec<GraphDispatchSample>,
    compositor_canvas_extents: Vec<[u32; 2]>,
    effect_dispatches: Vec<EffectDispatchSample>,
    particle_dispatches: Vec<ParticleDispatchSample>,
    logical_frame_bytes: u64,
    logical_display_bytes: u64,
    packed_output_readback_bytes: u64,
}

fn scaled_copy(
    source: &aetherflow_headless::document::Document,
    width: u32,
    height: u32,
) -> Result<aetherflow_headless::document::Document, Box<dyn std::error::Error>> {
    let mut doc = source.clone();
    let old = source
        .compositions
        .iter()
        .find(|c| c.id == "comp-001")
        .unwrap();
    let sx = width as f64 / old.width as f64;
    let sy = height as f64 / old.height as f64;
    for comp in &mut doc.compositions {
        comp.width = (comp.width as f64 * sx).round() as u32;
        comp.height = (comp.height as f64 * sy).round() as u32;
        for layer in &mut comp.layers {
            layer.position[0] *= sx;
            layer.position[1] *= sy;
            layer.size[0] *= sx;
            layer.size[1] *= sy;
            for track in &mut layer.tracks {
                let scale = match track.property.as_str() {
                    "positionX" => Some(sx),
                    "positionY" => Some(sy),
                    _ => None,
                };
                if let Some(scale) = scale {
                    for key in &mut track.keys {
                        if let Some(value) = key.value.as_f64() {
                            key.value = json!(value * scale);
                        }
                    }
                }
            }
        }
    }
    if u64::from(width) * u64::from(height) > aetherflow_headless::document::MAX_PIXELS as u64 {
        aetherflow_headless::editor::feature(&mut doc, "gpu-large-canvas.v1");
    }
    doc.validate()?;
    Ok(doc)
}

fn benchmark_variant(
    doc: &aetherflow_headless::document::Document,
    frame_num: i64,
    target_divisor: u32,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let fps = doc.composition().fps;
    let time = Time::new(frame_num * fps.den, fps.num)?;
    let (width, height) = (doc.composition().width, doc.composition().height);
    let target_extent = [
        width.div_ceil(target_divisor),
        height.div_ceil(target_divisor),
    ];
    let mut preview_ms = Vec::new();
    let mut export_ms = Vec::new();
    let mut preview_telemetry = Vec::new();
    let mut export_telemetry = Vec::new();
    let mut packed_bytes = 0usize;
    let capture_gpu_timestamps = std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some();
    let steady_uhd = std::env::var_os("AFS_GPU_BENCH_STEADY_UHD").is_some();
    let (warmups, measured) = if width >= 3840 && !steady_uhd {
        (0, 1)
    } else {
        (3, 10)
    };
    let modes: &[&str] = if target_divisor == 1 {
        &["preview", "export"]
    } else {
        &["preview"]
    };
    for mode in modes {
        for sample in 0..(warmups + measured) {
            gpu_effects::clear_reports();
            gpu_particles::clear_reports();
            gpu_graph_ops::clear_dispatch_reports();
            gpu_compositor::clear_canvas_extent_reports();
            let (
                pass_timestamp_scope,
                queue_timestamp_scope,
                pass_timestamp_status,
                queue_timestamp_status,
            ) = if capture_gpu_timestamps {
                let context = gpu_context::shared().map_err(|error| error.to_string())?;
                let pass_status = context.pass_timestamp_status().to_owned();
                let queue_status = context.queue_timestamp_status().to_owned();
                (
                    context.begin_gpu_pass_timestamp_scope()?,
                    context.begin_gpu_queue_timestamp_scope()?,
                    pass_status,
                    queue_status,
                )
            } else {
                (None, None, "disabled".to_owned(), "disabled".to_owned())
            };
            let render_started = Instant::now();
            let frame = if *mode == "preview" {
                render::at_time_gpu_preview_cancelable(doc, time, target_divisor, &|| false)?
            } else {
                render::at_time_gpu_cancelable(doc, time, &|| false)?
            };
            let render_wall_ms = render_started.elapsed().as_secs_f64() * 1000.0;
            let consumer_started = Instant::now();
            let mut display_bytes = 0u64;
            if *mode == "preview" {
                let display = gpu_display::prepare(&frame, None, &|| false)?;
                if display.width() != target_extent[0] || display.height() != target_extent[1] {
                    return Err("preview dimensions changed unexpectedly".into());
                }
                display_bytes = u64::from(display.width()) * u64::from(display.height()) * 4;
            } else {
                let packed = gpu_output::pack_rgba(
                    &frame,
                    OutputOptions {
                        format: OutputFormat::Rgba8,
                        byte_order: ByteOrder::LittleEndian,
                        transfer: TransferEncoding::Srgb,
                        alpha: AlphaMode::Straight,
                        alpha_zero_rgb: AlphaZeroRgb::Zero,
                    },
                    &std::sync::atomic::AtomicBool::new(false),
                )?;
                packed_bytes = packed.bytes.len();
            }
            let display_or_pack_wall_ms = consumer_started.elapsed().as_secs_f64() * 1000.0;
            let elapsed = render_wall_ms + display_or_pack_wall_ms;
            let timestamp_resolve_started = Instant::now();
            // Queue timestamps bracket the render/consumer submissions. Their
            // interval can include CPU gaps between submissions, so per-pass
            // samples below are the kernel timings.
            let queue_interval_ms = match queue_timestamp_scope {
                Some(scope) => Some(scope.finish()?),
                None => None,
            };
            let pass_timestamp_report = match pass_timestamp_scope {
                Some(scope) => scope.finish()?,
                None => gpu_context::GpuPassTimestampReport::default(),
            };
            let timestamp_resolve_wall_ms = capture_gpu_timestamps
                .then(|| timestamp_resolve_started.elapsed().as_secs_f64() * 1000.0);
            let effect_reports = gpu_effects::take_reports();
            let particle_reports = gpu_particles::take_reports();
            let graph_reports = gpu_graph_ops::take_dispatch_reports();
            let canvas_extents = gpu_compositor::take_canvas_extent_reports();
            if sample >= warmups {
                let telemetry = FrameDispatchTelemetry {
                    render_wall_ms,
                    display_or_pack_wall_ms,
                    render_and_consumer_wall_ms: elapsed,
                    timestamp_resolve_wall_ms,
                    pass_timestamp_status,
                    pass_timestamp_samples: pass_timestamp_report
                        .samples
                        .into_iter()
                        .map(|entry| PassTimingSample {
                            label: entry.label,
                            elapsed_ms: entry.elapsed_ms,
                        })
                        .collect(),
                    pass_timestamp_dropped: pass_timestamp_report.dropped,
                    queue_timestamp_status,
                    queue_interval_ms,
                    graph_dispatches: graph_reports
                        .into_iter()
                        .map(|entry| GraphDispatchSample {
                            width: entry.width,
                            height: entry.height,
                            mode: entry.mode,
                        })
                        .collect(),
                    compositor_canvas_extents: canvas_extents
                        .into_iter()
                        .map(|(width, height)| [width, height])
                        .collect(),
                    effect_dispatches: effect_reports
                        .into_iter()
                        .map(|entry| EffectDispatchSample {
                            effects: entry.effects,
                            extent: [entry.width, entry.height],
                            effect_passes: entry.effect_passes,
                            precision_passes: entry.precision_passes,
                            upload_bytes: entry.upload_bytes,
                            readback_bytes: entry.readback_bytes,
                            completion_waited: entry.completion_waited,
                            elapsed_ms: entry.elapsed_ms,
                            adapter: entry.adapter,
                        })
                        .collect(),
                    particle_dispatches: particle_reports
                        .into_iter()
                        .map(|entry| ParticleDispatchSample {
                            effect_id: entry.effect_id,
                            particle_count: entry.particle_count,
                            effect_passes: entry.effect_passes,
                            precision_passes: entry.precision_passes,
                            upload_bytes: entry.upload_bytes,
                            readback_bytes: entry.readback_bytes,
                            elapsed_ms: entry.elapsed_ms,
                            adapter: entry.adapter,
                        })
                        .collect(),
                    logical_frame_bytes: u64::from(frame.width()) * u64::from(frame.height()) * 16,
                    logical_display_bytes: display_bytes,
                    packed_output_readback_bytes: if *mode == "export" {
                        packed_bytes as u64
                    } else {
                        0
                    },
                };
                if *mode == "preview" {
                    preview_ms.push(elapsed);
                    preview_telemetry.push(telemetry);
                } else {
                    export_ms.push(elapsed);
                    export_telemetry.push(telemetry);
                }
            }
        }
    }
    if width >= 3840 && !steady_uhd {
        return Ok(json!({
            "status":"probe-only",
            "dimensions":[width,height],
            "targetDivisor":target_divisor,
            "previewExtent":target_extent,
            "firstGpuDisplayPreviewAttemptMs":preview_ms.first(),
            "firstGpuPackedExportAttemptMs":export_ms.first(),
            "firstGpuDisplayPreviewTelemetry":preview_telemetry.first(),
            "firstGpuPackedExportTelemetry":export_telemetry.first(),
            "coldScope": if std::env::var_os("AFS_GPU_BENCH_UHD_DIVISOR").is_some() { "requested UHD quality in a separate process; device/context initialization and first-use pipeline work are included, so this is not a kernel-only cold measurement" } else if target_divisor == 1 { "first UHD Full attempt in a separate process; device/context initialization and first-use pipeline work are included, so this is not a kernel-only cold measurement" } else { "first UHD quality attempt after the Full probe in this process; device/context and pipeline setup may already be warm, so this is not a process-cold measurement" },
            "reason":"UHD route probe-only; set AFS_GPU_BENCH_STEADY_UHD=1 to collect 3 warmups and 10 measured samples"
        }));
    }
    let preview_median = median_ms(&mut preview_ms);
    let export_median = (!export_ms.is_empty()).then(|| median_ms(&mut export_ms));
    Ok(json!({
        "frame":frame_num,
        "dimensions":[width,height],
        "targetDivisor":target_divisor,
        "previewExtent":target_extent,
        "warmups":warmups,
        "measuredSamples":measured,
        "previewRenderAndGpuDisplayWallMs":preview_ms,
        "previewMedianMs":preview_median,
        "previewMeasuredDispatches":preview_telemetry,
        "exportRenderAndGpuPackReadbackWallMs":export_ms,
        "exportMedianMs":export_median,
        "exportMeasuredDispatches":export_telemetry,
        "packedRgba8Bytes":packed_bytes,
        "residentFrameBytesLowerBound":u64::from(target_extent[0]) * u64::from(target_extent[1]) * 16,
        "logicalPeakResidencyBytes":"not instrumented; the frame/display values above are per-sample lower bounds, not a whole-render high-water mark",
        "timestampScope":"per-pass timestamps measure GPU pass intervals when the device exposes TIMESTAMP_QUERY; queue interval is a separate coarse bracket that can include CPU submission gaps. Timestamp resolve/readback wall time is reported separately."
    }))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let project = root.join("out/perf-audit-2026-10-06/Firstmotionstudy-recovery.afp");
    let project_bytes = std::fs::read(&project)?;
    let project_sha256 = sha256_file(&project)?;
    let executable = std::env::current_exe()?;
    let executable_sha256 = sha256_file(&executable)?;
    let telemetry_source_hashes = [
        "examples/bench_recovery_gpu.rs",
        "src/gpu_context.rs",
        "src/gpu_output.rs",
        "src/gpu_effects.rs",
        "src/gpu_graph_ops.rs",
        "src/gpu_compositor.rs",
        "src/gpu_display.rs",
    ]
    .into_iter()
    .map(|relative| Ok((relative, sha256_file(&root.join(relative))?)))
    .collect::<Result<std::collections::BTreeMap<_, _>, Box<dyn std::error::Error>>>()?;
    let mut doc = storage::open(&project)?;
    doc.active_composition = Some("comp-001".into());
    let comp = doc.composition();
    let fps = comp.fps;
    let width = comp.width;
    let height = comp.height;

    let package_root = std::env::temp_dir().join(format!(
        "aetherflow-recovery-gpu-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    std::fs::create_dir(&package_root)?;
    let _temp = Temp(package_root.clone());
    let shipped = root.join("examples/plugins");
    let ids = [
        "com.aetherflow.builtin.turbulence-noise",
        "com.aetherflow.builtin.wave-distort",
        "studio.aetherflow.hue",
    ];
    let mut enabled = BTreeSet::new();
    for id in ids {
        let mut found = false;
        for entry in std::fs::read_dir(&shipped)? {
            let package = entry?.path();
            let manifest_path = package.join(plugin_api::MANIFEST_FILE);
            if !manifest_path.is_file() {
                continue;
            }
            let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest_path)?)?;
            if value["id"].as_str() != Some(id) || value["gpu"]["shaderPath"].as_str().is_none() {
                continue;
            }
            let shader_rel = value["gpu"]["shaderPath"].as_str().unwrap();
            let target = package_root.join(package.file_name().unwrap());
            std::fs::create_dir(&target)?;
            std::fs::copy(&manifest_path, target.join(plugin_api::MANIFEST_FILE))?;
            let shader_target = target.join(shader_rel);
            std::fs::create_dir_all(shader_target.parent().unwrap())?;
            std::fs::copy(package.join(shader_rel), shader_target)?;
            enabled.insert(id.to_owned());
            found = true;
            break;
        }
        if !found {
            return Err(format!("missing canonical GPU package {id}").into());
        }
    }
    let registry = plugin_api::configure_external_effects(&package_root, enabled)?;
    eprintln!(
        "enabled={:?}; registered={:?}; layers={:?}",
        plugin_api::external_effect_plugins()
            .iter()
            .map(|(p, e)| (&p.manifest.id, *e))
            .collect::<Vec<_>>(),
        registry.iter().map(|p| &p.manifest.id).collect::<Vec<_>>(),
        doc.composition()
            .layers
            .iter()
            .map(|l| (&l.id, l.effects.iter().map(|e| &e.kind).collect::<Vec<_>>()))
            .collect::<Vec<_>>()
    );
    let packages: Vec<_> = registry
        .iter()
        .map(|p| {
            json!({
                "id": p.manifest.id,
                "kind": p.manifest.implementation.kind,
                "shader": p.manifest.gpu.as_ref().map(|g| g.shader_path.clone()),
            })
        })
        .collect();
    plugin_api::reset_cpu_effect_worker_stats();
    render::reset_cpu_pixel_path_counters();
    let only_uhd = std::env::var_os("AFS_GPU_BENCH_ONLY_UHD").is_some();
    let only_uhd_divisor = std::env::var("AFS_GPU_BENCH_UHD_DIVISOR")
        .ok()
        .map(|value| value.parse::<u32>())
        .transpose()?;
    if only_uhd_divisor.is_some_and(|divisor| ![1, 2, 4].contains(&divisor))
        || (only_uhd_divisor.is_some() && !only_uhd)
    {
        return Err(
            "AFS_GPU_BENCH_UHD_DIVISOR requires UHD-only mode and a value of 1, 2, or 4".into(),
        );
    }
    let mut runs = Vec::new();
    for frame_num in if only_uhd {
        Vec::new()
    } else {
        vec![38_i64, 32, 38, 44, 32, 38, 44]
    } {
        gpu_effects::clear_reports();
        let time = Time::new(frame_num * fps.den, fps.num)?;
        let start = Instant::now();
        let frame = render::at_time_gpu_cancelable(&doc, time, &|| false)?;
        frame.wait_for_gpu_completion()?;
        let render_ms = start.elapsed().as_secs_f64() * 1000.0;
        let reports = gpu_effects::take_reports();
        runs.push(json!({
            "frame": frame_num,
            "width": frame.width(),
            "height": frame.height(),
            "renderAndCompletionWallMs": render_ms,
            "effectReports": reports,
        }));
    }

    let mut scaled = Vec::new();
    for (label, dimensions) in [
        ("project-640x360", (width, height)),
        ("scaled-hd-1920x1080", (1920, 1080)),
        ("scaled-uhd-3840x2160", (3840, 2160)),
    ]
    .into_iter()
    .filter(|(_, dimensions)| !only_uhd || *dimensions == (3840, 2160))
    {
        let variant_doc = if dimensions == (width, height) {
            Ok(doc.clone())
        } else {
            scaled_copy(&doc, dimensions.0, dimensions.1)
        };
        match variant_doc {
            Ok(variant_doc) => {
                let divisors: Vec<u32> = if let Some(divisor) = only_uhd_divisor {
                    vec![divisor]
                } else {
                    vec![1, 2, 4]
                };
                for divisor in divisors {
                    let quality = match divisor {
                        1 => "full",
                        2 => "half",
                        _ => "quarter",
                    };
                    match benchmark_variant(&variant_doc, 38, divisor) {
                        Ok(result) => scaled.push(json!({
                            "variant":label,
                            "quality":quality,
                            "result":result
                        })),
                        Err(error) => scaled.push(json!({
                            "variant":label,
                            "quality":quality,
                            "status":"unsupported-or-failed",
                            "error":error.to_string()
                        })),
                    }
                }
            }
            Err(error) => scaled.push(json!({
                "variant":label,
                "status":"unsupported-or-failed",
                "error":error.to_string()
            })),
        }
    }
    let workers = plugin_api::cpu_effect_worker_stats();
    let cpu_pixels = render::cpu_pixel_path_counters();
    if workers.successful_starts != 0
        || workers.successful_requests != 0
        || cpu_pixels != Default::default()
    {
        return Err(format!("production render crossed a CPU pixel/worker path: workers={workers:?}, cpu={cpu_pixels:?}").into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "status":"pass",
            "benchmark":"immutable recovery project GPU render; no document bytes modified",
            "projectPath":project.display().to_string(),
            "projectByteLength":project_bytes.len(),
            "projectSha256":project_sha256,
            "benchmarkExecutablePath":executable.display().to_string(),
            "benchmarkExecutableSha256":executable_sha256,
            "telemetrySourceSha256":telemetry_source_hashes,
            "composition":"comp-001",
            "dimensions":[width,height],
            "fps":{"num":fps.num,"den":fps.den},
            "enabledGpuPackages":packages,
            "runs":runs,
            "scaledVariants":scaled,
            "cpuWorkers":{"successfulStarts":workers.successful_starts,"successfulRequests":workers.successful_requests},
            "cpuPixelPaths":{"referenceRenderCalls":cpu_pixels.reference_render_calls,"precisionImageCalls":cpu_pixels.precision_image_calls,"rgba8PackCalls":cpu_pixels.rgba8_pack_calls,"imageExportCalls":cpu_pixels.image_export_calls},
            "measurementScope":"recovery-project route; preview uses actual RenderTarget Full/Half/Quarter, and Full also records packed export. Each steady variant reports three warmups and ten measurements, effect/graph/compositor/display/output-pack pass timestamps where enabled, a separate coarse queue interval, render and consumer wall time, and timestamp resolve/readback wall time. HD/UHD variants scale composition dimensions, layer geometry and position tracks only; authored effect values and time remain unchanged. The project uses solid-color inputs, so no image/video file decode/upload stage is exercised.",
            "note":"peak whole-render texture residency is not instrumented; lower-bound output-frame bytes are recorded per variant"
        }))?
    );
    Ok(())
}
