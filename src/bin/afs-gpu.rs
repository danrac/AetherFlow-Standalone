use aetherflow_headless::{
    document::{Document, Time},
    evaluate,
    gpu::{Generation, Gpu},
    plugin_api::{self, EffectPluginManifest, GPU_EFFECT_KIND},
    render, storage,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
type R<T> = Result<T, Box<dyn std::error::Error>>;

struct TemporaryGpuPackages(PathBuf);

impl Drop for TemporaryGpuPackages {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn create_private_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(path)
    }
}

/// Enroll only the shipped Invert WGSL package needed by this verifier.
/// This is process-local CLI setup; it never reads preferences or user packages.
fn install_verify_gpu_effects() -> R<TemporaryGpuPackages> {
    let package_root = std::env::temp_dir().join(format!(
        "aetherflow-afs-gpu-verify-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    create_private_directory(&package_root)?;
    let temporary_packages = TemporaryGpuPackages(package_root.clone());

    // The distributed verifier must not depend on the build machine's source
    // checkout. Keep its exact enrolled oracle package alongside the binary.
    let source_manifest =
        include_bytes!("../../examples/plugins/external-invert/aetherflow-effect.json");
    let source_shader =
        include_bytes!("../../examples/plugins/external-invert/external_invert.wgsl");
    let manifest: EffectPluginManifest = serde_json::from_slice(source_manifest)?;
    manifest.validate()?;
    let enrolled = plugin_api::shipped_gpu_effect_manifest("invert")
        .ok_or("shipped Invert GPU manifest is unavailable")?;
    if &manifest != enrolled || manifest.id != plugin_api::BUILTIN_INVERT_ID {
        return Err("shipped Invert package does not match the enrolled manifest".into());
    }
    if manifest.implementation.kind != GPU_EFFECT_KIND {
        return Err("shipped Invert package is not a GPU compute effect".into());
    }
    let shader_relative = manifest
        .gpu
        .as_ref()
        .ok_or("shipped Invert GPU descriptor is unavailable")?
        .shader_path
        .clone();
    if shader_relative != "external_invert.wgsl" {
        return Err("shipped Invert shader does not match the embedded verifier fixture".into());
    }
    let installed_package = package_root.join("builtin-invert");
    fs::create_dir(&installed_package)?;
    fs::write(
        installed_package.join(plugin_api::MANIFEST_FILE),
        source_manifest,
    )?;
    let installed_shader = installed_package.join(&shader_relative);
    if let Some(parent) = installed_shader.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(installed_shader, source_shader)?;

    let enabled = BTreeSet::from([plugin_api::BUILTIN_INVERT_ID.to_owned()]);
    let registered = plugin_api::configure_external_effects(&package_root, enabled)?;
    if registered.len() != 1
        || !plugin_api::external_effect_is_enabled(plugin_api::BUILTIN_INVERT_ID)
    {
        return Err("the verifier could not enroll its shipped Invert package".into());
    }
    Ok(temporary_packages)
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn fixture() -> Document {
    Document::parse(include_bytes!("../../examples/two-solids.json")).unwrap()
}
fn scene(name: &str) -> R<Document> {
    match name {
        "control" => Ok(fixture()),
        "stress" => Ok(Document::parse(&storage::read_bounded(Path::new(
            "examples/stress-1080p.json",
        ))?)?),
        _ => Err("unknown scene".into()),
    }
}
#[derive(serde::Serialize)]
struct Run {
    first_pixel: usize,
    count: usize,
    cpu: [f32; 4],
    gpu: [f32; 4],
    delta: [f32; 4],
}
fn compare(cpu: &render::Image, gpu: &render::Image) -> R<Value> {
    if (cpu.width, cpu.height, cpu.time) != (gpu.width, gpu.height, gpu.time)
        || cpu.pixels.len() != gpu.pixels.len()
    {
        return Err("image identity mismatch".into());
    }
    let (mut max, mut sum, mut changed, mut failed) = (0f32, 0f64, 0usize, 0usize);
    let mut runs: Vec<Run> = Vec::new();
    for (i, (a, b)) in cpu.pixels.iter().zip(&gpu.pixels).enumerate() {
        let mut delta = [0.; 4];
        for c in 0..4 {
            delta[c] = b[c] - a[c];
            let d = delta[c].abs();
            max = max.max(d);
            sum += d as f64;
            if !a[c].is_finite()
                || !b[c].is_finite()
                || d > 1e-6
                || ((a[c] == 0. || a[c] == 1.) && a[c] != b[c])
            {
                failed += 1;
            }
        }
        if delta.iter().any(|d| *d != 0.) {
            changed += 1;
            if let Some(last) = runs
                .last_mut()
                .filter(|r| r.first_pixel + r.count == i && r.cpu == *a && r.gpu == *b)
            {
                last.count += 1;
            } else {
                runs.push(Run {
                    first_pixel: i,
                    count: 1,
                    cpu: *a,
                    gpu: *b,
                    delta,
                });
            }
        }
    }
    let a = render::rgba8(cpu);
    let b = render::rgba8(gpu);
    let png_changed = a.iter().zip(&b).filter(|(a, b)| a != b).count();
    if failed > 0 {
        return Err(format!("numerical mismatch: {failed} channels; max {max}").into());
    }
    // Stronger than the raw tolerance: require exact exported bytes in tested scenes.
    if png_changed > 0 {
        return Err(format!("export byte mismatch: {png_changed} channels").into());
    }
    Ok(
        json!({"max_abs":max,"mean_abs":sum/(cpu.pixels.len()*4) as f64,"pixels":cpu.pixels.len(),"changed_pixels":changed,"failed_channels":failed,"rgba8_changed_channels":png_changed,"deviations_rle_row_major":runs}),
    )
}
fn verification_gpu_frame(g: &Gpu, d: &Document, t: Time) -> R<(render::Image, &'static str)> {
    if aetherflow_headless::gpu::supports(d) {
        let gate = Generation::default();
        let ticket = gate.next();
        let (image, _) = g.render(d, t, &gate, ticket, || {})?;
        Ok((image, "legacy-gpu-renderer"))
    } else {
        let frame = render::at_time_gpu_cancelable(d, t, &|| false)?;
        Ok((frame.readback_image()?, "strict-gpu-compositor"))
    }
}

fn checked(g: &Gpu, d: &Document, t: Time) -> R<(render::Image, Value)> {
    let cpu = render::at_time(d, t)?;
    let (gpu, route) = verification_gpu_frame(g, d, t)?;
    let mut diff = compare(&cpu, &gpu)?;
    diff["gpu_route"] = json!(route);
    Ok((gpu, diff))
}

/// Independent host-oracle path for the CLI's transformed two-solid fixture.
/// It deliberately refuses to broaden itself to arbitrary effect documents.
fn transformed_solid_oracle(d: &Document, t: Time) -> R<render::Image> {
    if d.compositions.len() != 1 || !d.assets.is_empty() || d.extensions != fixture().extensions {
        return Err("transformed-solid oracle requires the two-solids fixture metadata".into());
    }
    let composition = d.composition();
    if composition.layers.len() != 2
        || composition.layer_order.len() != 2
        || composition.scene_samples != 1
        || composition.motion_blur.enabled
        || d.active_composition
            .as_deref()
            .is_some_and(|active| active != composition.id.as_str())
    {
        return Err("transformed-solid oracle requires the two-layer fixture".into());
    }
    let base_id = composition.layer_order[0].clone();
    let overlay_id = composition.layer_order[1].clone();
    let base = composition
        .layers
        .iter()
        .find(|layer| layer.id == base_id)
        .ok_or("transformed-solid base layer is missing")?;
    let overlay = composition
        .layers
        .iter()
        .find(|layer| layer.id == overlay_id)
        .ok_or("transformed-solid overlay layer is missing")?;
    if base.kind != "solid"
        || overlay.kind != "solid"
        || base.source.is_some()
        || overlay.source.is_some()
        || !base.modifiers.is_empty()
        || !overlay.modifiers.is_empty()
        || !base.expressions.is_empty()
        || !overlay.expressions.is_empty()
        || base.camera.is_some()
        || overlay.camera.is_some()
        || base.shape.is_some()
        || overlay.shape.is_some()
        || base.path_style.is_some()
        || overlay.path_style.is_some()
        || !base.masks.is_empty()
        || !overlay.masks.is_empty()
        || base.scene_3d
        || overlay.scene_3d
        || base.light.is_some()
        || overlay.light.is_some()
        || base.extrusion.is_some()
        || overlay.extrusion.is_some()
        || base.motion_blur
        || overlay.motion_blur
        || base.matte.is_some()
        || overlay.matte.is_some()
        || base.blend != "normal"
        || overlay.blend != "normal"
        || !base.tracks.is_empty()
        || base.effects.len() != 1
        || base.effects[0].kind != "invert"
        || !base.effects[0].enabled
        || !base.effects[0].animation.is_empty()
        || !base.effects[0].params.is_empty()
        || base.effects[0].simulation_bake.is_some()
        || base.effects[0].sprite_source.is_some()
        || base.effects[0].emitter_source.is_some()
        || base.effects[0].curve_emitter.is_some()
        || base.effects[0].particle_appearance.is_some()
        || base.effects[0].particle_over_life.is_some()
        || !overlay.effects.is_empty()
        || d.extensions.contains_key("org.aetherflow.precision")
        || base
            .effects
            .iter()
            .any(|effect| effect.kind != "invert" || !effect.enabled)
    {
        return Err("transformed-solid oracle received an unsupported fixture".into());
    }
    let effect = base.effects[0].clone();

    let mut oracle_document = d.clone();
    let base_layer = oracle_document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == base_id)
        .ok_or("transformed-solid base layer is missing from oracle clone")?;
    evaluate::effects_precision(
        &mut base_layer.color_linear,
        std::slice::from_ref(&effect),
        false,
    );
    base_layer.effects.clear();
    Ok(render::at_time(&oracle_document, t)?)
}

fn checked_against(
    g: &Gpu,
    d: &Document,
    t: Time,
    cpu: &render::Image,
) -> R<(render::Image, Value)> {
    let (gpu, route) = verification_gpu_frame(g, d, t)?;
    let mut diff = compare(cpu, &gpu)?;
    diff["gpu_route"] = json!(route);
    Ok((gpu, diff))
}

fn verify(out: &Path) -> R<Value> {
    let _temporary_gpu_packages = install_verify_gpu_effects()?;
    std::fs::create_dir_all(out)?;
    let g = Gpu::new_standalone()?;
    let mut cases = Vec::new();
    let d = fixture();
    for frame in [0, 6, 12, 23] {
        let t = evaluate::frame_time(&d.compositions[0], frame)?;
        let (image, diff) = checked(&g, &d, t)?;
        storage::atomic_write(
            &out.join(format!("frame-{frame:04}.png")),
            &render::png_bytes(&image)?,
            storage::Fault::None,
        )?;
        cases.push(json!({"case":format!("fixture-{frame}"),"diff":diff}));
    }
    let mut expression = fixture();
    aetherflow_headless::editor::feature(&mut expression, "scalar-expressions.v1");
    expression.compositions[0].layers.truncate(1);
    expression.compositions[0].layer_order = vec![expression.compositions[0].layers[0].id.clone()];
    let layer = &mut expression.compositions[0].layers[0];
    layer.tracks.clear();
    layer.position = [0., 0.];
    layer.size = [4., 2.];
    layer.color_linear = [1., 0., 0., 1.];
    layer.expressions.insert(
        "opacity".into(),
        aetherflow_headless::expressions::Expression {
            version: 1,
            enabled: true,
            source: "0.25 + time * 0.5".into(),
        },
    );
    let (image, diff) = checked(&g, &expression, Time::new(1, 2)?)?;
    if image.pixels.iter().any(|p| *p != [0.5, 0., 0., 0.5]) {
        return Err("expression half-alpha expected value mismatch".into());
    }
    cases.push(
        json!({"case":"expression-subframe-half-alpha","expected":[0.5,0.,0.,0.5],"diff":diff}),
    );
    // Independent contract examples; GPU must match these explicit raw values.
    let mut alpha = fixture();
    for l in &mut alpha.compositions[0].layers {
        l.tracks.clear();
        l.position = [0., 0.];
        l.size = [4., 2.];
        l.opacity = 1.;
        l.color_linear[3] = 0.5;
    }
    let (im, diff) = checked(&g, &alpha, Time::new(0, 1)?)?;
    assert!(im.pixels.iter().all(|p| *p == [0.5, 0., 0.25, 0.75]));
    cases.push(json!({"case":"independent-half-alpha-red-over-blue","expected":[0.5,0.,0.25,0.75],"diff":diff}));
    alpha.compositions[0].layer_order.reverse();
    let (im, diff) = checked(&g, &alpha, Time::new(0, 1)?)?;
    assert!(im.pixels.iter().all(|p| *p == [0.25, 0., 0.5, 0.75]));
    cases.push(json!({"case":"independent-reversed-order","diff":diff}));
    let mut transfer = fixture();
    transfer.compositions[0].layers[0].color_linear = [0., 0., 0., 1.];
    let l = &mut transfer.compositions[0].layers[1];
    l.tracks.clear();
    l.size = [4., 2.];
    l.color_linear = [1., 1., 1., 1.];
    l.opacity = 0.5;
    let (im, diff) = checked(&g, &transfer, Time::new(0, 1)?)?;
    assert!(render::rgba8(&im)
        .chunks_exact(4)
        .all(|p| p == [188, 188, 188, 255]));
    cases.push(json!({"case":"independent-linear-half-white-srgb188","diff":diff}));
    transfer.compositions[0].layers[0].visible = false;
    let (im, diff) = checked(&g, &transfer, Time::new(0, 1)?)?;
    assert!(render::rgba8(&im)
        .chunks_exact(4)
        .all(|p| p == [255, 255, 255, 128]));
    cases.push(json!({"case":"independent-half-alpha-byte128","diff":diff}));
    for n in 0..96 {
        let mut d = fixture();
        d.compositions[0].width = 17;
        d.compositions[0].height = 9;
        for (i, l) in d.compositions[0].layers.iter_mut().enumerate() {
            l.tracks.clear();
            l.position = [
                (n % 12) as f64 - 3. + [0., 0.5, 0.50000000001, 0.49999999999][n % 4],
                i as f64 - 0.5,
            ];
            l.size = [(n % 13 + 1) as f64 + 0.5, 7.5];
            l.color_linear = [
                (n % 7) as f64 / 6.,
                (n % 11) as f64 / 10.,
                (n % 5) as f64 / 4.,
                (n % 9) as f64 / 8.,
            ];
            l.opacity = (n % 8) as f64 / 7.;
        }
        if n % 5 == 0 {
            d.compositions[0].layers[0].visible = false;
        }
        if n == 0 {
            for l in &mut d.compositions[0].layers {
                l.visible = false;
            }
        }
        let (_, diff) = checked(&g, &d, Time::new(1, 48)?)?;
        cases.push(json!({"case":format!("fractional-alpha-{n}"),"diff":diff}));
    }
    for pos in [-1e9, 1e9, -0.5000000000001, 0.5000000000001] {
        let mut d = fixture();
        for l in &mut d.compositions[0].layers {
            l.tracks.clear();
            l.position = [pos, pos];
            l.size = [1e9, 1e9];
        }
        let (_, diff) = checked(&g, &d, Time::new(0, 1)?)?;
        cases.push(json!({"case":"large-or-boundary-position","position":pos,"diff":diff}));
    }
    for t in [
        Time::new(0, 1)?,
        Time::new(1, 48)?,
        Time::new(1, 2)?,
        Time::new(1001, 30000)?,
        Time::new(29999, 30000)?,
    ] {
        let mut d = fixture();
        d.compositions[0].fps = Time::new(30000, 1001)?;
        let (_, diff) = checked(&g, &d, t)?;
        cases.push(json!({"case":"rational-subframe","time":t,"diff":diff}));
    }
    let mut rotated = fixture();
    aetherflow_headless::editor::feature(&mut rotated, "transform-2d.v1");
    rotated.compositions[0].height = 3;
    rotated.compositions[0].layers[0].visible = false;
    let l = &mut rotated.compositions[0].layers[1];
    l.tracks.clear();
    l.position = [3., 0.];
    l.size = [2., 1.];
    l.opacity = 1.;
    l.color_linear = [1., 0., 0., 1.];
    l.transform.rotation = 90.;
    let (image, diff) = checked(&g, &rotated, Time::new(0, 1)?)?;
    let covered: Vec<_> = image
        .pixels
        .iter()
        .enumerate()
        .filter(|(_, p)| p[3] > 0.)
        .map(|(i, _)| i)
        .collect();
    if covered != vec![2, 6] {
        return Err("independent rotated coverage mismatch".into());
    }
    cases.push(json!({"case":"independent-90-degree-rotation","covered":covered,"diff":diff}));
    let mut timed = rotated.clone();
    aetherflow_headless::editor::feature(&mut timed, "layer-timing.v1");
    timed.compositions[0].layers[1].timing = Some(aetherflow_headless::document::LayerTiming {
        start: Time::new(0, 1)?,
        in_point: Time::new(1, 4)?,
        out_point: Time::new(1, 2)?,
    });
    for (num, expected) in [(5, 0), (6, 2), (11, 2), (12, 0)] {
        let (image, diff) = checked(&g, &timed, Time::new(num, 24)?)?;
        let count = image.pixels.iter().filter(|p| p[3] > 0.).count();
        if count != expected {
            return Err("independent layer in/out coverage mismatch".into());
        }
        cases
            .push(json!({"case":"independent-layer-trim","frame":num,"covered":count,"diff":diff}));
    }
    for angle in [-179.5, -90., -45., 0., 13.37, 45., 90., 180., 270.] {
        for scale in [[1., 1.], [0.5, 1.75], [2., 0.8]] {
            let mut scene = fixture();
            aetherflow_headless::editor::feature(&mut scene, "transform-2d.v1");
            aetherflow_headless::editor::feature(&mut scene, "color-effects.v1");
            let layer = &mut scene.compositions[0].layers[0];
            layer.transform.rotation = angle;
            layer.transform.scale = scale;
            layer.transform.anchor = [0.7, 0.4];
            layer.effects = vec![aetherflow_headless::document::Effect {
                id: None,
                animation: Default::default(),
                expressions: Default::default(),
                simulation_bake: None,
                sprite_source: None,
                curve_emitter: None,
                emitter_source: None,
                particle_appearance: None,
                particle_over_life: None, rain_inputs:Default::default(),
                params: Default::default(),
                kind: "invert".into(),
                enabled: true,
                amount: 0.35,
            }];
            let time = Time::new(0, 1)?;
            let cpu = transformed_solid_oracle(&scene, time)?;
            let (_, diff) = checked_against(&g, &scene, time, &cpu)?;
            cases.push(json!({"case":"transformed-effect-coverage","angle":angle,"scale":scale,"diff":diff}));
        }
    }
    for mode in ["smooth", "hold"] {
        for num in [0, 1, 3, 6, 9, 12, 23] {
            let mut d = fixture();
            d.required_features.push("eased-tracks.v1".into());
            for l in &mut d.compositions[0].layers {
                for track in &mut l.tracks {
                    track.interpolation = mode.into();
                }
            }
            let (_, diff) = checked(&g, &d, Time::new(num, 24)?)?;
            cases.push(json!({"case":"eased-animation","mode":mode,"frame":num,"diff":diff}));
        }
    }
    let stress = scene("stress")?;
    for f in [0, 6, 12, 23] {
        let t = evaluate::frame_time(&stress.compositions[0], f)?;
        let (im, diff) = checked(&g, &stress, t)?;
        let cpu = render::at_time(&stress, t)?;
        storage::atomic_write(
            &out.join(format!("stress-{f:04}-gpu.png")),
            &render::png_bytes(&im)?,
            storage::Fault::None,
        )?;
        storage::atomic_write(
            &out.join(format!("stress-{f:04}-cpu.png")),
            &render::png_bytes(&cpu)?,
            storage::Fault::None,
        )?;
        cases.push(json!({"case":format!("stress-{f}"),"diff":diff}));
    }
    let gate = Generation::default();
    let ticket = gate.next();
    assert_eq!(
        g.render(&d, Time::new(1, 1)?, &gate, ticket, || {})
            .unwrap_err()
            .code,
        "TIME_OUT_OF_RANGE"
    );
    assert_eq!(
        g.render(&d, Time::new(-1, 24)?, &gate, ticket, || {})
            .unwrap_err()
            .code,
        "TIME_OUT_OF_RANGE"
    );
    gate.next();
    assert_eq!(
        g.render(&d, Time::new(0, 1)?, &gate, ticket, || {})
            .unwrap_err()
            .code,
        "STALE_RENDER"
    );
    let ticket = gate.next();
    assert_eq!(
        g.render(&d, Time::new(0, 1)?, &gate, ticket, || {
            gate.next();
        })
        .unwrap_err()
        .code,
        "STALE_RENDER"
    );
    let ticket = gate.next();
    let (im, _) = g.render(&d, Time::new(0, 1)?, &gate, ticket, || {})?;
    compare(&render::at_frame(&d, 0)?, &im)?;
    let ticket = gate.next();
    assert!(g
        .render(&d, Time::new(0, 1)?, &gate, ticket, || g.destroy())
        .is_err());
    assert!(g
        .render(&d, Time::new(0, 1)?, &gate, ticket, || {})
        .is_err());
    let recovery = Gpu::new_standalone()?;
    let (_, diff) = checked(&recovery, &d, Time::new(0, 1)?)?;
    Ok(
        json!({"status":"pass","adapter":g.info,"cases":cases,"failures":{"negative_and_outpoint":"rejected","cancel_before_submit":"rejected","supersede_after_submit_before_acceptance":"completed result rejected","new_generation_after_cancel":"pass","explicit_device_destroy":"destroy after submission rejected; subsequent render refused","device_messages":g.failure_messages(),"recreated_device_cpu_comparison":diff,"device_recreation_scope":"standalone diagnostic renderer only; shared Studio device recovery is not tested","real_driver_crash":"not induced"}}),
    )
}
fn bench(name: &str, mode: &str, out: &Path) -> R<Value> {
    let start = Instant::now();
    let d = scene(name)?;
    let g = Gpu::new()?;
    let gate = Generation::default();
    let mut samples = Vec::new();
    let count = if mode == "cold" {
        1
    } else if mode == "warm" {
        30
    } else {
        return Err("mode must be cold/warm".into());
    };
    if mode == "warm" {
        let t = gate.next();
        let _ = g.render(&d, Time::new(0, 1)?, &gate, t, || {})?;
    }
    for n in 0..count {
        let frame = if mode == "cold" { 0 } else { (n * 7) % 24 };
        let t = evaluate::frame_time(&d.compositions[0], frame)?;
        let ticket = gate.next();
        let (gpu, timing) = g.render(&d, t, &gate, ticket, || {})?;
        let first_completed_ms = if n == 0 { Some(ms(start)) } else { None };
        let enc = Instant::now();
        let png = render::png_bytes(&gpu)?;
        let png_encode_ms = ms(enc);
        let io = Instant::now();
        storage::atomic_write(out, &png, storage::Fault::None)?;
        let durable_file_ms = ms(io);
        let cpu_start = Instant::now();
        let cpu = render::at_time(&d, t)?;
        let cpu_ms = ms(cpu_start);
        let enc = Instant::now();
        let cpu_png = render::png_bytes(&cpu)?;
        let cpu_png_encode_ms = ms(enc);
        let io = Instant::now();
        storage::atomic_write(
            &out.with_extension("cpu.png"),
            &cpu_png,
            storage::Fault::None,
        )?;
        let cpu_durable_file_ms = ms(io);
        let mut diff = compare(&cpu, &gpu)?;
        // Stream each sample's complete deviation map to disk. Retaining all
        // serde_json trees would benchmark diagnostic accumulation, not rendering.
        let runs = diff
            .as_object_mut()
            .unwrap()
            .remove("deviations_rle_row_major")
            .unwrap();
        let map_path = out.with_file_name(format!(
            "{}-sample-{n:02}-deviations.json",
            out.file_stem().unwrap().to_string_lossy()
        ));
        let mut writer = std::io::BufWriter::new(std::fs::File::create(&map_path)?);
        serde_json::to_writer(&mut writer, &runs)?;
        std::io::Write::flush(&mut writer)?;
        drop(runs);
        diff["deviations_rle_file"] = json!(map_path);
        samples.push(json!({"frame":frame,"time":t,"gpu_export_ms":timing.total_ms+png_encode_ms+durable_file_ms,"cpu_export_ms":cpu_ms+cpu_png_encode_ms+cpu_durable_file_ms,"cpu_ms":cpu_ms,"gpu":timing,"png_encode_ms":png_encode_ms,"durable_file_ms":durable_file_ms,"cpu_png_encode_ms":cpu_png_encode_ms,"cpu_durable_file_ms":cpu_durable_file_ms,"first_completed_since_entry_ms":first_completed_ms,"comparison":diff}));
    }
    Ok(
        json!({"scene":name,"mode":mode,"adapter":g.info,"samples":samples,"timing_notes":"Single synchronous in-flight job; warm reuses pipeline/device but recreates per-frame resources. Fixed seek order (n*7)%24; CPU follows GPU; full FP32 resolution; export is render+readback+PNG+atomic write/fsync. Does not measure presentation; no pure GPU timestamp; OS caches not purged."}),
    )
}
fn soak() -> R<Value> {
    let d = scene("stress")?;
    let g = Gpu::new()?;
    let gate = Generation::default();
    let start = Instant::now();
    let mut completed_ms = Vec::new();
    let mut last_frame = 0;
    while start.elapsed().as_secs_f64() < 60. {
        last_frame = (completed_ms.len() as i64 * 7) % 24;
        let t = evaluate::frame_time(&d.compositions[0], last_frame)?;
        let ticket = gate.next();
        let (_, timing) = g.render(&d, t, &gate, ticket, || {})?;
        completed_ms.push(timing.total_ms);
    }
    let elapsed_ms = ms(start);
    let (_, diff) = checked(
        &g,
        &d,
        evaluate::frame_time(&d.compositions[0], last_frame)?,
    )?;
    Ok(
        json!({"status":"pass", "duration_ms":elapsed_ms, "completed_frames":completed_ms.len(), "completed_render_ms":completed_ms, "last_frame_comparison":diff, "device_errors":g.failure_messages(), "scope":"60-second synchronous render/readback loop; no PNG, CPU oracle or diagnostic accumulation inside timed loop"}),
    )
}
fn main() -> R<()> {
    let a: Vec<_> = std::env::args().collect();
    let result = match a.get(1).map(String::as_str) {
        Some("soak") => soak()?,
        Some("verify") => verify(Path::new(a.get(2).ok_or("output directory required")?))?,
        Some("bench") => bench(
            a.get(2).ok_or("scene required")?,
            a.get(3).ok_or("mode required")?,
            Path::new(a.get(4).ok_or("output PNG required")?),
        )?,
        _ => {
            return Err(
                "usage: afs-gpu verify DIR | bench control|stress cold|warm OUTPUT.png".into(),
            )
        }
    };
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
