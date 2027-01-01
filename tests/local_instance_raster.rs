//! Real resident production raster diagnostic, default shipping path unchanged.
//! Requires native GPU; dense fixture is explicitly supplied, all edits cloned.
use aetherflow_headless as af;
use af::{
    document::{Document, Time},
    editor, gpu_scene, lighting, media, primitives, render,
    session::Session,
    storage,
};
use std::{path::PathBuf, time::Instant};

fn evidence(image: &render::Image, label: &str) {
    if let Some(dir) = std::env::var_os("AF_MOGRAPH_EVIDENCE") {
        let bytes = af::export::image_bytes(image, af::export::ImageFormat::Png8, None).unwrap();
        std::fs::write(PathBuf::from(dir).join(format!("{label}.png")), bytes).unwrap();
    }
}
fn counter(report: &af::profile_capture::CaptureReport, name: &str) -> u64 {
    report
        .counters
        .iter()
        .find(|c| c.label == name)
        .map_or(0, |c| c.sum)
}
fn preview(
    d: &Document,
    t: Time,
    divisor: u32,
    local: bool,
) -> (render::Image, af::profile_capture::CaptureReport, f64) {
    let capture = af::profile_capture::begin();
    let start = Instant::now();
    let draw = || render::at_time_gpu_preview_cancelable(d, t, divisor, &|| false);
    gpu_scene::take_used();
    let gpu = if local {
        render::with_local_instance_projection_diagnostic(draw)
    } else {
        render::with_legacy_world_projection_diagnostic(draw)
    }
    .expect("real resident 3D frame");
    let ms = start.elapsed().as_secs_f64() * 1000.;
    assert!(
        gpu_scene::take_used(),
        "must execute actual native scene shader"
    );
    let report = capture.finish_report();
    let image = gpu.readback_image().unwrap();
    (image, report, ms)
}
// Unsupported optical domains are explicit: shipping default uses the
// exact native world path, while forcing the experimental local path
// fails instead of pretending to have qualified it.
fn optical_fallback(d:&Document,t:Time,divisor:u32,expected:&render::Image) {
    let capture=af::profile_capture::begin();
    gpu_scene::take_used();
    let frame=render::at_time_gpu_preview_cancelable(d,t,divisor,&||false).unwrap();
    assert!(gpu_scene::take_used());
    assert_eq!(frame.readback_image().unwrap().pixels,expected.pixels);
    let report=capture.finish_report();
    assert!(counter(&report,"3D local raster optical compatibility fallback")>0);
    assert_eq!(counter(&report,"3D GPU local packet producer dispatch"),0);
    let error=render::with_local_instance_projection_diagnostic(||render::at_time_gpu_preview_cancelable(d,t,divisor,&||false)).err().expect("explicit force must refuse unqualified optics");
    assert_eq!(error.code,"LOCAL_INSTANCE_UNAVAILABLE");
}
fn compare(a: &render::Image, b: &render::Image, label: &str) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let mut max = 0_f32;
    let mut sum = 0_f64;
    let mut changed = 0;
    for (p, q) in a.pixels.iter().zip(&b.pixels) {
        assert_eq!(p[3].to_bits(), q[3].to_bits(), "{label} alpha is exact");
        for j in 0..3 {
            let e = (p[j] - q[j]).abs();
            assert!(e.is_finite());
            max = max.max(e);
            sum += e as f64;
        }
        if p != q {
            changed += 1;
        }
    }
    let mean = sum / (a.pixels.len() * 3) as f64;
    eprintln!("{label}: changed pixels {changed}; RGB max {max:.6e}, mean {mean:.6e}");
    // Proposed strict preview threshold, not permission to ship arbitrary
    // image differences. Any larger error stops the candidate qualification.
    assert!(
        max <= 2e-4 && mean <= 1e-6,
        "{label} optical/coverage error exceeds proposed preview gate"
    );
}
fn adaptive(d: &mut Document) {
    render::request_adaptive_native_viewport(d);
    let q = &mut d.composition_mut().render_engine.preview;
    q.reflection_samples = q.reflection_samples.min(4);
    q.ao_samples = q.ao_samples.min(4);
    d.composition_mut().scene_samples = 1;
}
fn median(v: &[f64]) -> f64 {
    let mut a = v.to_vec();
    a.sort_by(f64::total_cmp);
    a[a.len() / 2]
}
#[test]
#[ignore = "requires native GPU and explicit AF_LOCAL_INSTANCE_DENSE_FIXTURE path"]
fn resident_local_instance_preview_reuses_static_source_and_preserves_shaded_frames() {
    let path = PathBuf::from(
        std::env::var_os("AF_LOCAL_INSTANCE_DENSE_FIXTURE")
            .expect("explicit frozen furniture fixture"),
    );
    let mut original = storage::open(&path).unwrap();
    let t = Time::new(0, 1).unwrap();
    adaptive(&mut original);
    assert!(
        original
            .composition()
            .render_engine
            .preview
            .scene_reflections,
        "actual Shaded furniture optical preview"
    );
    let id = original
        .composition()
        .layers
        .iter()
        .find(|l| l.name.contains("Original upholstered"))
        .unwrap()
        .id
        .clone();
    let tr = af::evaluate::object_transform(
        original
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap(),
        t,
    )
    .unwrap()
    .unwrap();
    let mut poses = Vec::new();
    for k in 0..8 {
        let mut d = original.clone();
        let l = d
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        let o = l.object_transform.as_mut().unwrap();
        o.position[0] = tr.position[0] + k as f64 * 2.5;
        o.rotation[1] = tr.rotation[1] + k as f64 * 1.5;
        o.scale = [
            tr.scale[0] * (1. + k as f64 * 0.008),
            tr.scale[1] * (1. + k as f64 * 0.005),
            tr.scale[2] * (1. + k as f64 * 0.006),
        ];
        d.validate().unwrap();
        poses.push(d);
    }
    gpu_scene::purge();
    let mut reference = Vec::new();
    let mut old_ms = Vec::new();
    for (i, d) in poses.iter().enumerate() {
        let (im, _, ms) = preview(d, t, 4, false);
        if i > 0 {
            old_ms.push(ms);
        }
        reference.push(im);
    }
    gpu_scene::purge();
    let mut new_ms = Vec::new();
    for (i, d) in poses.iter().enumerate() {
        let (im, report, ms) = preview(d, t, 4, true);
        compare(&reference[i], &im, &format!("dense move {i}"));
        assert!(
            counter(&report, "3D GPU local packet producer dispatch") > 0,
            "exercise actual local producer, not fallback only"
        );
        if i > 0 {
            assert!(
                counter(&report, "3D local instance template faces reused") >= 28832,
                "moved armchair template must be reused"
            );
            assert_eq!(
                counter(&report, "3D local source GPU upload bytes"),
                0,
                "warm transform must not upload immutable geometry"
            );
            assert_eq!(
                counter(&report, "3D local changed instance descriptor bytes"),
                96,
                "only moved object's matrix/cofactor update"
            );
            new_ms.push(ms);
        } else {
            assert!(counter(&report, "3D local source GPU upload bytes") > 0);
        }
        eprintln!(
            "dense local pose {i} {ms:.3} ms capture={:?}",
            report.counters
        );
    }
    eprintln!("matched native warm moving-object median baseline {:.3} ms candidate {:.3} ms; readback excluded",median(&old_ms),median(&new_ms));
    // Shipping default is the same real qualified reduced preview path,
    // no diagnostic override or authoring marker beyond existing adaptive.
    let capture = af::profile_capture::begin();
    let default_frame =
        render::at_time_gpu_preview_cancelable(poses.last().unwrap(), t, 4, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
    let default_report = capture.finish_report();
    assert!(
        counter(&default_report, "3D GPU local packet producer dispatch") > 0,
        "qualified default preview must run local producer"
    );
    compare(
        reference.last().unwrap(),
        &default_frame,
        "default reduced shaded preview",
    );
    // Real forced local-specific resource refusal must replan the whole
    // default frame via exact legacy GPU projection, with no old local
    // template, CPU pixel fallback or duplicate retry.
    let capture = af::profile_capture::begin();
    let fallback = render::with_local_instance_refusal_diagnostic(|| {
        render::at_time_gpu_preview_cancelable(poses.last().unwrap(), t, 4, &|| false)
    })
    .unwrap()
    .readback_image()
    .unwrap();
    let fallback_report = capture.finish_report();
    assert_eq!(fallback.pixels, reference.last().unwrap().pixels);
    assert_eq!(
        counter(&fallback_report, "3D local instance compatibility fallback"),
        1
    );
    assert_eq!(
        counter(&fallback_report, "3D GPU local packet producer dispatch"),
        0
    );
    // Forced-local diagnostics report the actual refusal instead of hiding
    // it behind the default compatibility path.
    let refused = render::with_local_instance_projection_diagnostic(|| {
        render::with_local_instance_refusal_diagnostic(|| {
            render::at_time_gpu_preview_cancelable(poses.last().unwrap(), t, 4, &|| false)
        })
    });
    assert!(matches!(refused,Err(e) if e.code=="LOCAL_INSTANCE_UNAVAILABLE"));
    // Switching scoped diagnostics off must not leave a stale local packet.
    let back = preview(poses.last().unwrap(), t, 4, false).0;
    assert_eq!(back.pixels, reference.last().unwrap().pixels);
    // Full/final always use unchanged legacy path, even under diagnostic scope.
    let d = poses.last().unwrap();
    let full = preview(d, t, 1, false).0;
    let full_local = preview(d, t, 1, true).0;
    assert_eq!(full_local.pixels, full.pixels);
    let final_draw = || {
        render::at_time_gpu_cancelable(d, t, &|| false)
            .unwrap()
            .readback_image()
            .unwrap()
    };
    assert_eq!(
        final_draw().pixels,
        render::with_local_instance_projection_diagnostic(final_draw).pixels
    );
    // Shadow pass remains meaningfully visible, not dropped to gain speed.
    let mut no_shadow = d.clone();
    no_shadow
        .composition_mut()
        .render_engine
        .preview
        .direct_shadows = false;
    let old_off = preview(&no_shadow, t, 4, false).0;
    let new_off = preview(&no_shadow, t, 4, true).0;
    compare(&old_off, &new_off, "dense shadow-off oracle");
    assert_ne!(
        old_off.pixels,
        reference.last().unwrap().pixels,
        "actual shadow fixture must respond"
    );
}
fn grid_obj() -> String {
    // Same plane and UV orientation as existing textured reflection fixture,
    // tessellated 8x8 so the ordinary static indexed template threshold is met.
    let n = 8;
    let mut out = String::new();
    for y in 0..=n {
        for x in 0..=n {
            let u = x as f64 / n as f64;
            let v = y as f64 / n as f64;
            out.push_str(&format!(
                "v {} {} 0\nvt {} {}\n",
                2. * u - 1.,
                2. * v - 1.,
                u,
                v
            ));
        }
    }
    out.push_str("vn 0 0 1\n");
    for y in 0..n {
        for x in 0..n {
            let a = y * (n + 1) + x + 1;
            let b = a + 1;
            let d = a + n + 1;
            let c = d + 1;
            out.push_str(&format!(
                "f {a}/{a}/1 {b}/{b}/1 {c}/{c}/1\nf {a}/{a}/1 {c}/{c}/1 {d}/{d}/1\n"
            ));
        }
    }
    out
}
#[test]
#[ignore = "requires native GPU"]
fn local_duplicate_textured_offscreen_reflection_stays_world_ray_exact() {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("afs-local-reflected-uv-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let mut doc = editor::blank();
    let c = doc.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 256;
    c.height = 144;
    let (d, mirror) = primitives::add(&doc, "cube").unwrap();
    let (mut d, target) = primitives::add(&d, "cube").unwrap();
    let source = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == target)
        .unwrap()
        .source
        .clone()
        .unwrap();
    let obj = root.join("Grid.obj");
    std::fs::write(&obj, grid_obj()).unwrap();
    let item = media::import(&obj, &root, source.clone()).unwrap();
    *d.assets.iter_mut().find(|a| a.id == source).unwrap() = item;
    let texture = root.join("Texture.png");
    image::RgbImage::from_fn(8, 8, |x, y| {
        if x < 4 {
            image::Rgb([200, 29 + y as u8 * 5, 40])
        } else {
            image::Rgb([20, 180, 220 - y as u8 * 5])
        }
    })
    .save(&texture)
    .unwrap();
    d.assets
        .push(media::import(&texture, &root, "reflection-uv-rgb".into()).unwrap());
    editor::feature(&mut d, "media-sources.v1");
    editor::feature(&mut d, "render-engine-properties.v1");
    for (id, position, scale) in [
        (&mirror, [128., 72., 0.], [3., 3., 0.01]),
        (&target, [260., 72., 200.], [0.42; 3]),
    ] {
        let l = d
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| &l.id == id)
            .unwrap();
        let tr = l.object_transform.as_mut().unwrap();
        tr.position = position;
        tr.rotation = [0.; 3];
        tr.scale = scale;
    }
    let light = lighting::Light {
        ambient: 0.8,
        intensity: 0.,
        fill: None,
        ..Default::default()
    };
    lighting::set(
        &mut d,
        &mirror,
        lighting::Surface {
            enabled: true,
            color: [0.9; 3],
            model: lighting::Model::MetallicRoughness,
            metallic: 1.,
            roughness: 0.04,
            ..Default::default()
        },
        light.clone(),
    )
    .unwrap();
    lighting::set(
        &mut d,
        &target,
        lighting::Surface {
            enabled: true,
            color: [1.; 3],
            texture: Some("reflection-uv-rgb".into()),
            roughness: 0.8,
            emission: 0.3,
            ..Default::default()
        },
        light,
    )
    .unwrap();
    let p = &mut d.composition_mut().render_engine.preview;
    p.environment_reflections = false;
    p.scene_reflections = true;
    p.reflection_samples = 4;
    adaptive(&mut d);
    let t = Time::new(0, 1).unwrap();
    let mut session = Session::new(d).unwrap();
    let (duplicate, commands) = editor::duplicate(session.document(), &target).unwrap();
    session.apply(session.revision(), &commands).unwrap();
    let mut scene = session.snapshot().document;
    let source_of = |d: &Document, id: &str| {
        d.composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .source
            .clone()
    };
    assert_eq!(source_of(&scene, &target), source_of(&scene, &duplicate));
    let original = scene
        .composition()
        .layers
        .iter()
        .find(|l| l.id == target)
        .unwrap()
        .object_transform
        .clone()
        .unwrap();
    let mut poses = Vec::new();
    for i in 0..3 {
        let l = scene
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == duplicate)
            .unwrap();
        let tr = l.object_transform.as_mut().unwrap();
        tr.position = [260., 112. + i as f64 * 12., 200.];
        tr.rotation[2] = i as f64 * 8.;
        tr.scale = [
            0.42 * (1. + i as f64 * 0.12),
            0.42 * (1. - i as f64 * 0.10),
            0.42,
        ];
        assert_eq!(
            scene
                .composition()
                .layers
                .iter()
                .find(|l| l.id == target)
                .unwrap()
                .object_transform
                .as_ref(),
            Some(&original)
        );
        scene.validate().unwrap();
        poses.push(scene.clone());
    }
    let colors = |im: &render::Image| {
        let r = im.pixels.iter().filter(|p| p[0] - p[2] > 0.1).count();
        let c = im.pixels.iter().filter(|p| p[2] - p[0] > 0.1).count();
        (r, c)
    };
    let mut baseline = Vec::new();
    gpu_scene::purge();
    for (pose, p) in poses.iter().enumerate() {
        let on = preview(p, t, 2, false).0;
        let mut off = p.clone();
        off.composition_mut()
            .render_engine
            .preview
            .scene_reflections = false;
        let off = preview(&off, t, 2, false).0;
        assert_eq!(
            colors(&off),
            (0, 0),
            "both textured grids genuinely off-camera"
        );
        let (red, cyan) = colors(&on);
        assert!(
            red > 5 && cyan > 5,
            "world ray path must show actual textured reflection"
        );
        baseline.push(on);
    }
    assert_ne!(
        baseline[0].pixels, baseline[2].pixels,
        "moving only duplicate moves real reflection"
    );
    gpu_scene::purge();
    for (i, p) in poses.iter().enumerate() {
        let (im, report, _) = preview(p, t, 2, true);
        assert!(
            counter(&report, "3D GPU local packet producer dispatch") > 0,
            "real local projected off-camera raster range"
        );
        if i > 0 {
            assert_eq!(counter(&report, "3D local source GPU upload bytes"), 0);
            assert_eq!(
                counter(&report, "3D local changed instance descriptor bytes"),
                96
            );
        }
        assert_eq!(
            im.pixels, baseline[i].pixels,
            "secondary ray texture and hit remain exact"
        );
    }
    // Replace both authored grids of pose zero with one hidden source and a
    // two-cell generator in the same scene. Compare the full reflected image.
    let mut generated = poses[0].clone();
    for l in &mut generated.composition_mut().layers {
        if l.id == target || l.id == duplicate {
            l.visible = false;
        }
    }
    let (mut generated, owner) = af::mograph3d::create(&generated, &target).unwrap();
    let array = &mut generated
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == owner)
        .unwrap()
        .modifiers[1];
    array.copies = 2;
    array.values.insert("x".into(), 0.);
    array.values.insert("y".into(), 40.);
    generated.validate().unwrap();
    let (actual, report, _) = preview(&generated, t, 2, true);
    evidence(&actual, "reflected");
    assert_eq!(
        actual.pixels, baseline[0].pixels,
        "off-camera reflected MoGraph targets"
    );
    assert!(counter(&report, "3D GPU local packet producer dispatch") > 0);
    let mut disabled = generated.clone();
    disabled
        .composition_mut()
        .render_engine
        .preview
        .scene_reflections = false;
    assert_eq!(colors(&preview(&disabled, t, 2, true).0), (0, 0));
    // Actual off-camera secondary rays also see animated Spotlight
    // illumination of the textured source. Use same two imported mesh
    // instances; no extra geometry or fake light image.
    let mut spot_poses = Vec::new();
    for (i, p) in poses.iter().enumerate() {
        let (mut lit, spot) = af::scene_lights::create(p, af::scene_lights::Kind::Spot).unwrap();
        let l = lit
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == spot)
            .unwrap();
        let o = l.object_transform.as_mut().unwrap();
        o.position = [260., 110., 100.];
        o.rotation = [0., 180. + i as f64 * 5., 0.];
        let s = l.light.as_mut().unwrap();
        s.distance = 200.;
        s.intensity = 2.;
        s.cone_angle = 100.;
        s.cone_feather = 25.;
        lit.composition_mut().render_engine.preview.direct_lights = true;
        lit.validate().unwrap();
        spot_poses.push(lit);
    }
    gpu_scene::purge();
    let lit_ref: Vec<_> = spot_poses
        .iter()
        .map(|p| preview(p, t, 2, false).0)
        .collect();
    // Check real direct illumination at secondary hit: toggle only the
    // direct-light pass while keeping the mirror and source transforms.
    let mut no_direct = spot_poses[0].clone();
    no_direct
        .composition_mut()
        .render_engine
        .preview
        .direct_lights = false;
    let no_direct = preview(&no_direct, t, 2, false).0;
    assert_ne!(
        no_direct.pixels, lit_ref[0].pixels,
        "Spotlight contributes at actual off-camera reflected hit"
    );
    let mut no_reflection = spot_poses[0].clone();
    no_reflection
        .composition_mut()
        .render_engine
        .preview
        .scene_reflections = false;
    assert_eq!(
        colors(&preview(&no_reflection, t, 2, false).0),
        (0, 0),
        "spotlit textured panels remain off-camera"
    );
    gpu_scene::purge();
    for (i,p) in spot_poses.iter().enumerate(){
        optical_fallback(p,t,2,&lit_ref[i]);
    }
}

#[test]
#[ignore = "native GPU and explicit AF_LOCAL_INSTANCE_DENSE_FIXTURE"]
fn spotlight_local_raster_mesh_and_dynamic_light_match_legacy_shaded() {
    use af::scene_lights::{self, Kind};
    let path = PathBuf::from(
        std::env::var_os("AF_LOCAL_INSTANCE_DENSE_FIXTURE")
            .expect("frozen actual furniture fixture"),
    );
    let mut d = storage::open(&path).unwrap();
    let t = Time::new(0, 1).unwrap();
    adaptive(&mut d);
    let id = d
        .composition()
        .layers
        .iter()
        .find(|l| l.name.contains("Original upholstered"))
        .unwrap()
        .id
        .clone();
    let base = af::evaluate::object_transform(
        d.composition().layers.iter().find(|l| l.id == id).unwrap(),
        t,
    )
    .unwrap()
    .unwrap();
    // Existing light layers remain but turn their radiance/shadows off so
    // all new direct-light/shadow changes come from the real Spotlight.
    for l in &mut d.composition_mut().layers {
        if let Some(s) = l.light.as_mut() {
            s.intensity = 0.;
            s.shadows = false;
        }
    }
    let (mut d, spot) = scene_lights::create(&d, Kind::Spot).unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == spot)
        .unwrap();
    let o = l.object_transform.as_mut().unwrap();
    o.position = [
        base.position[0],
        base.position[1] - 80.,
        base.position[2] + 300.,
    ];
    o.rotation = [15., 0., 0.];
    let s = l.light.as_mut().unwrap();
    s.intensity = 3.;
    s.distance = 800.;
    s.cone_angle = 60.;
    s.cone_feather = 35.;
    s.shadows = true;
    s.bias = 0.1;
    s.shadow_samples = 1;
    let q = &mut d.composition_mut().render_engine.preview;
    q.direct_lights = true;
    q.direct_shadows = true;
    q.scene_reflections = true;
    let mut poses = Vec::new();
    for k in 0..4 {
        let mut frame = d.clone();
        let o = frame
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .object_transform
            .as_mut()
            .unwrap();
        o.position[0] = base.position[0] + k as f64 * 8.;
        o.rotation[1] = base.rotation[1] + k as f64 * 4.;
        o.scale[0] = base.scale[0] * (1. + k as f64 * 0.06);
        let l = frame
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == spot)
            .unwrap();
        l.object_transform.as_mut().unwrap().rotation[1] = k as f64 * 6.;
        l.light.as_mut().unwrap().cone_angle = 60. - k as f64 * 6.;
        frame.validate().unwrap();
        poses.push(frame);
    }
    gpu_scene::purge();
    let old: Vec<_> = poses.iter().map(|p| preview(p, t, 4, false).0).collect();
    assert_ne!(
        old.first().unwrap().pixels,
        old.last().unwrap().pixels,
        "actual moved mesh and aimed cone must change Shaded image"
    );
    gpu_scene::purge();
    for (k,p) in poses.iter().enumerate(){ optical_fallback(p,t,4,&old[k]); }
    let mut off=poses[0].clone();
    off.composition_mut().render_engine.preview.direct_shadows=false;
    let (a,_,_)=preview(&off,t,4,false);
    optical_fallback(&off,t,4,&a);
    assert_ne!(a.pixels,old[0].pixels,"actual spotlight shadow contributes");
    let mut attenuated=poses[0].clone();
    attenuated.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap().light.as_mut().unwrap().distance=100.;
    let (a,_,_)=preview(&attenuated,t,4,false);
    optical_fallback(&attenuated,t,4,&a);
    assert_ne!(a.pixels,old[0].pixels);
    // New area emitter and advanced settings must retain exact old route.
    let (mut area,area_id)=scene_lights::create(&poses[0],Kind::Area).unwrap();
    let spot_layer=area.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();
    spot_layer.light.as_mut().unwrap().intensity=0.;
    let al=area.composition_mut().layers.iter_mut().find(|l|l.id==area_id).unwrap();
    al.object_transform.as_mut().unwrap().position=[base.position[0],base.position[1]-80.,base.position[2]+300.];
    al.object_transform.as_mut().unwrap().rotation=[15.,0.,0.];
    al.light.as_mut().unwrap().intensity=3.;
    let (a,_,_)=preview(&area,t,4,false);
    optical_fallback(&area,t,4,&a);
    let mut ao=poses[0].clone();
    ao.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap().light.as_mut().unwrap().intensity=0.;
    ao.composition_mut().render_engine.preview.geometry_ao=true;
    let (a,_,_)=preview(&ao,t,4,false);
    optical_fallback(&ao,t,4,&a);
    let mut gi=ao.clone();
    gi.composition_mut().render_engine.preview.geometry_ao=false;
    gi.composition_mut().render_engine.preview.diffuse_bounce=true;
    let (a,_,_)=preview(&gi,t,4,false);
    optical_fallback(&gi,t,4,&a);

}
mod generated_mesh {
    use super::*;
    use af::{
        curve3d::{self as cv, Curve, Knot},
        document::{Key, Layer, Track},
        modifiers::{self, Modifier},
        mograph::{self, Field, Node, Wire},
        mograph3d as mg, node_graph as graph, parenting3d as mat, scene3d, scene_lights,
        session::Command,
    };
    fn layer<'a>(d: &'a mut Document, id: &str) -> &'a mut Layer {
        d.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
    }
    fn time(i: i64) -> Time {
        Time::new(i, 1).unwrap()
    }
    fn final_image(d: &Document, t: Time, name: &str) -> render::Image {
        gpu_scene::take_used();
        let capture = af::profile_capture::begin();
        let frame = render::at_time_gpu_cancelable(d, t, &|| false).unwrap();
        let report = capture.finish_report();
        assert_eq!(
            counter(&report, "3D GPU local packet producer dispatch"),
            0,
            "Full quality must use the exact world path"
        );
        assert!(gpu_scene::take_used());
        if let Some(dir) = std::env::var_os("AF_MOGRAPH_EVIDENCE") {
            let path = PathBuf::from(dir);
            let image = af::export::gpu_image_bytes(
                &frame,
                af::export::ImageFormat::Png8,
                None,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap();
            std::fs::write(path.join(format!("{name}.png")), image).unwrap();
        }
        frame.readback_image().unwrap()
    }
    // A non-symmetric tessellated arrow with a narrow tail and an offset
    // head. Every triangle has area, including the small end of the tip.
    fn arrow() -> String {
        let mut obj = String::new();
        for y in 0..=8 {
            for (x, w) in [
                (-1., 0.14),
                (-0.7, 0.14),
                (-0.4, 0.14),
                (-0.1, 0.14),
                (0.19, 0.14),
                (0.2, 0.6),
                (0.45, 0.42),
                (0.75, 0.2),
                (1., 0.015),
            ] {
                let v = (y as f64 / 4. - 1.) * w + if x < 0.2 { 0.1 } else { 0. };
                obj.push_str(&format!("v {x} {v} 0\n"));
            }
        }
        for y in 0..8 {
            for x in 0..8 {
                let a = y * 9 + x + 1;
                let b = a + 1;
                let c = a + 10;
                let d = a + 9;
                obj.push_str(&format!("f {a} {b} {c}\nf {a} {c} {d}\n"));
            }
        }
        obj
    }
    struct Fixture {
        root: PathBuf,
        d: Document,
        owner: String,
        src: String,
        guide: String,
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
    fn fixture() -> Fixture {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("afs-generated-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let obj = root.join("Arrow.obj");
        std::fs::write(&obj, arrow()).unwrap();
        let mut d = editor::blank();
        let c = d.composition_mut();
        c.layers.clear();
        c.layer_order.clear();
        c.width = 640;
        c.height = 360;
        let (mut d, src) = primitives::add(&d, "cube").unwrap();
        let l = layer(&mut d, &src);
        l.visible = false;
        let tr = l.object_transform.as_mut().unwrap();
        tr.position = [90., 180., 0.];
        tr.rotation = [0.; 3];
        tr.scale = [0.43; 3];
        let id = l.source.clone().unwrap();
        *d.assets.iter_mut().find(|a| a.id == id).unwrap() =
            media::import(&obj, &root, id.clone()).unwrap();
        editor::feature(&mut d, "media-sources.v1");
        editor::feature(&mut d, "render-engine-properties.v1");
        lighting::set(
            &mut d,
            &src,
            lighting::Surface {
                enabled: true,
                color: [0.95, 0.22, 0.035],
                roughness: 0.8,
                ..Default::default()
            },
            lighting::Light {
                ambient: 0.55,
                ..Default::default()
            },
        )
        .unwrap();
        let (mut d, guide) = cv::create(&d).unwrap();
        let l = layer(&mut d, &guide);
        l.object_transform = Some(Default::default());
        let key = l.source.clone().unwrap();
        let mut a = Knot::new(1, [85., 230., -65.]);
        let mut b = Knot::new(2, [300., 100., 100.]);
        let mut c = Knot::new(3, [540., 215., -45.]);
        a.outgoing = [75., -60., 0.];
        b.incoming = [-80., 0., 0.];
        b.outgoing = [80., 0., 0.];
        c.incoming = [-90., -65., 0.];
        cv::store(
            &mut d,
            &key,
            Curve {
                knots: vec![a, b, c],
                closed: false,
                up: [0., 1., 0.],
            },
        )
        .unwrap();
        let (mut d, owner) = mg::create(&d, &src).unwrap();
        let l = layer(&mut d, &owner);
        let mut path = Modifier::new("path", "spline".into());
        path.copies = 4;
        path.node = Some(Node::Path {
            layer: guide.clone(),
            orient: true,
            wrap: false,
        });
        let mut field = Modifier::new("field", "weight".into());
        field.node = Some(Node::Field(Field::Spherical));
        field.values.insert("x".into(), 320.);
        field.values.insert("y".into(), 180.);
        field.values.insert("extent".into(), 220.);
        let mut op = Modifier::new("transform", "move".into());
        op.field_id = Some(field.id.clone());
        op.values.insert("y".into(), 50.);
        l.modifiers.truncate(1);
        l.modifiers.extend([path, field, op]);
        d.composition_mut().scene_samples = 1;
        let mut s = Session::new(d).unwrap();
        s.apply(
            s.revision(),
            &[Command::Track {
                layer: owner.clone(),
                value: Track {
                    property: modifiers::channel("weight", "x"),
                    interpolation: "linear".into(),
                    keys: vec![
                        Key {
                            time: time(0),
                            value: 100.into(),
                            tangents: None,
                        },
                        Key {
                            time: time(1),
                            value: 550.into(),
                            tangents: None,
                        },
                    ],
                },
            }],
        )
        .unwrap();
        Fixture {
            root,
            d: s.snapshot().document,
            owner,
            src,
            guide,
        }
    }
    #[test]
    fn four_placements_reopen_and_edit() {
        let f = fixture();
        let mut d = f.d.clone();
        let l = layer(&mut d, &f.owner);
        assert!(mograph::wires(l).contains(&Wire::Weight("weight", "move")));
        assert!(mograph::wires(l).contains(&Wire::Curve(&f.guide, "spline")));
        let poses = |d: &Document, t| mg::plan(d, &f.owner, t, mat::IDENTITY).unwrap().placements;
        let p = poses(&d, time(0));
        let q = poses(&d, time(1));
        assert_eq!(p.len(), 4);
        assert_ne!(p[0].rows, q[0].rows);
        assert!(p[1].world[11] > p[0].world[11] + 50.);
        let l = layer(&mut d, &f.guide).clone();
        let mut c = cv::get(&d, &l).unwrap();
        c.knots[1].anchor[2] += 40.;
        cv::store(&mut d, l.source.as_ref().unwrap(), c).unwrap();
        let mut s = Session::new(f.d.clone()).unwrap();
        s.apply(s.revision(), &[Command::ReplaceDocument { document: d }])
            .unwrap();
        let reopened = Document::parse(&s.snapshot().document.serialize().unwrap()).unwrap();
        let r = poses(&reopened, time(0));
        assert_ne!(p[1].rows, r[1].rows);
        for i in 0..4 {
            assert_eq!(p[i].identity, r[i].identity);
            assert_eq!(p[i].identity, q[i].identity);
        }
        s.undo(s.revision()).unwrap();
        assert_eq!(s.snapshot().document, f.d);
    }
    #[test]
    #[ignore = "native GPU lease required"]
    fn path_two_views_field_source_edit_and_graph() {
        let f = fixture();
        let mut d = f.d.clone();
        let t = time(0);
        let orig = final_image(&d, t, "arrow-front");
        assert!(orig.pixels.iter().filter(|p| p[3] > 0.5).count() > 1000);
        assert_eq!(
            d.composition().layers.len(),
            3,
            "source, curve and controller only"
        );
        let path = f.root.join("Arrows.afp");
        storage::atomic_write_new(&path, &storage::project_bytes(&d, &path).unwrap()).unwrap();
        let reopened = storage::open(&path).unwrap();
        assert_eq!(reopened, d);
        if let Some(out) = std::env::var_os("AF_MOGRAPH_EVIDENCE") {
            let dir = PathBuf::from(out).join(format!("Arrow-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&dir).unwrap();
            std::fs::copy(&path, dir.join("Arrows.afp")).unwrap();
            let mesh = d.assets.iter().find(|a| a.kind == "mesh").unwrap();
            let obj = std::path::Path::new(mesh.path.as_ref().unwrap());
            std::fs::copy(obj, dir.join(obj.file_name().unwrap())).unwrap();
            assert_eq!(
                orig.pixels,
                final_image(
                    &storage::open(&dir.join("Arrows.afp")).unwrap(),
                    t,
                    "arrow-portable"
                )
                .pixels
            );
            eprintln!("Portable scene {}", dir.display());
        }
        assert_eq!(
            orig.pixels,
            final_image(&reopened, t, "arrow-reopen").pixels
        );
        let mut via_node = d.clone();
        let mut g = graph::Graph::default();
        let mut src = graph::new_node(&g, "source");
        src.layer = Some(f.owner.clone());
        let id = src.id.clone();
        g.nodes.push(src);
        let mut out = graph::new_node(&g, "output");
        out.source = Some(id);
        g.nodes.push(out);
        g.enabled = true;
        graph::store(&mut via_node, &g);
        via_node.validate().unwrap();
        assert_eq!(orig.pixels, final_image(&via_node, t, "arrow-node").pixels);
        let (mut second, cam) = scene3d::add_camera(&d).unwrap();
        let tr = layer(&mut second, &cam).object_transform.as_mut().unwrap();
        let angle = 21_f64.to_radians();
        tr.position = [320. + 960. * angle.sin(), 180., 960. * angle.cos()];
        tr.rotation[1] = 21.;
        let second = scene3d::activate_camera(&second, Some(&cam)).unwrap();
        assert!(second
            .composition()
            .layers
            .iter()
            .any(|l| l.id == f.owner && l.visible));
        let view = final_image(&second, t, "arrow-side");
        assert_ne!(orig.pixels, view.pixels);
        assert!(view.pixels.iter().filter(|p| p[3] > 0.5).count() > 1000);
        let mut s = Session::new(d.clone()).unwrap();
        let mut edit = d.clone();
        layer(&mut edit, &f.src)
            .object_transform
            .as_mut()
            .unwrap()
            .scale = [0.24; 3];
        s.apply(s.revision(), &[Command::ReplaceDocument { document: edit }])
            .unwrap();
        assert_ne!(
            orig.pixels,
            final_image(s.document(), t, "arrow-smaller").pixels
        );
        s.undo(s.revision()).unwrap();
        assert_eq!(
            orig.pixels,
            final_image(s.document(), t, "arrow-undo").pixels
        );
        let guide = layer(&mut d, &f.guide).clone();
        let mut curve = cv::get(&d, &guide).unwrap();
        curve.knots[1].anchor[1] += 90.;
        cv::store(&mut d, guide.source.as_ref().unwrap(), curve).unwrap();
        assert_ne!(orig.pixels, final_image(&d, t, "arrow-edited").pixels);
        let mut d = f.d.clone();
        adaptive(&mut d);
        let before = preview(&d, t, 2, false).0;
        let after = preview(&d, time(1), 2, false).0;
        assert_ne!(before.pixels, after.pixels);
        gpu_scene::purge();
        let (first, r, _) = preview(&d, t, 2, true);
        evidence(&first, "arrows-shaded");
        eprintln!("{} mesh assets, {} placements, {} upload bytes, {} descriptor bytes, {} reused faces, {} dispatches", counter(&r,"MoGraph resolved immutable mesh assets"),counter(&r,"MoGraph submitted mesh occurrences"),counter(&r,"3D local source GPU upload bytes"),counter(&r,"3D local changed instance descriptor bytes"),counter(&r,"3D local instance template faces reused"),counter(&r,"3D GPU local packet producer dispatch"));
        compare(&before, &first, "arrows");
        assert_eq!(counter(&r, "MoGraph resolved immutable mesh assets"), 1);
        assert_eq!(counter(&r, "MoGraph submitted mesh occurrences"), 4);
        assert!(counter(&r, "3D GPU local packet producer dispatch") > 0);
        assert!(counter(&r, "3D local source GPU upload bytes") > 0);
        let (next, r, _) = preview(&d, time(1), 2, true);
        evidence(&next, "field-shaded");
        eprintln!("{} mesh assets, {} placements, {} upload bytes, {} descriptor bytes, {} reused faces, {} dispatches", counter(&r,"MoGraph resolved immutable mesh assets"),counter(&r,"MoGraph submitted mesh occurrences"),counter(&r,"3D local source GPU upload bytes"),counter(&r,"3D local changed instance descriptor bytes"),counter(&r,"3D local instance template faces reused"),counter(&r,"3D GPU local packet producer dispatch"));
        compare(&after, &next, "field");
        assert!(counter(&r, "3D GPU local packet producer dispatch") > 0);
        assert_eq!(counter(&r, "3D local source GPU upload bytes"), 0);
        assert!(counter(&r, "3D local changed instance descriptor bytes") > 0);
        assert_eq!(counter(&r, "3D local instance template faces reused"), 512);
        let fallback = render::with_local_instance_refusal_diagnostic(|| {
            render::at_time_gpu_preview_cancelable(&d, t, 2, &|| false)
        })
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!(
            before.pixels, fallback.pixels,
            "refused local submission must replan exact world raster"
        );
        layer(&mut d, &f.src).opacity = 0.55;
        let (translucent, r, _) = preview(&d, t, 2, true);
        assert_eq!(counter(&r, "3D GPU local packet producer dispatch"), 0);
        assert_eq!(translucent.pixels, preview(&d, t, 2, false).0.pixels);
        assert_ne!(translucent.pixels, before.pixels);
        let mut over = Modifier::new("array", "over".into());
        over.copies = 64;
        layer(&mut d, &f.owner).modifiers.push(over);
        let mut over = Modifier::new("array", "overflow".into());
        over.copies = 2;
        layer(&mut d, &f.owner).modifiers.push(over);
        assert!(d.validate().is_err());
    }

    #[test]
    #[ignore = "native GPU lease required"]
    fn array_world_control_depth_and_offscreen_shadow() {
        let f = fixture();
        let mut d = f.d.clone();
        let t = time(0);
        let mut array = Modifier::new("array", "row".into());
        array.copies = 4;
        array.values.insert("x".into(), 150.);
        layer(&mut d, &f.owner).modifiers =
            vec![layer(&mut d, &f.owner).modifiers[0].clone(), array];
        let array_image = final_image(&d, t, "array");
        let mut manual = d.clone();
        layer(&mut manual, &f.owner).visible = false;
        layer(&mut manual, &f.src).visible = true;
        let mut s = Session::new(manual).unwrap();
        for i in 1..4 {
            let (id, cmds) = editor::duplicate(s.document(), &f.src).unwrap();
            s.apply(s.revision(), &cmds).unwrap();
            let mut doc = s.snapshot().document;
            layer(&mut doc, &id)
                .object_transform
                .as_mut()
                .unwrap()
                .position[0] += i as f64 * 150.;
            s.apply(s.revision(), &[Command::ReplaceDocument { document: doc }])
                .unwrap();
        }
        assert_eq!(
            array_image.pixels,
            final_image(s.document(), t, "array-manual").pixels
        );
        let (mut d, wall) = primitives::add(&d, "cube").unwrap();
        let tr = layer(&mut d, &wall).object_transform.as_mut().unwrap();
        tr.position = [320., 180., -85.];
        tr.scale = [5., 4., 0.01];
        tr.rotation = [0.; 3];
        let (mut d, light) = scene_lights::create(&d, scene_lights::Kind::Point).unwrap();
        layer(&mut d, &light)
            .object_transform
            .as_mut()
            .unwrap()
            .position = [1030., 110., 500.];
        layer(&mut d, &light).light.as_mut().unwrap().shadows = true;
        editor::feature(&mut d, "render-engine-properties.v1");
        let p = &mut d.composition_mut().render_engine.preview;
        p.direct_lights = true;
        p.direct_shadows = true;
        p.scene_reflections = false;
        p.geometry_ao = false;
        adaptive(&mut d);
        let front = preview(&d, t, 2, false).0;
        let mut solo = d.clone();
        editor::feature(&mut solo, "layer-solo.v1");
        layer(&mut solo, &wall).solo = true;
        let wall_only = preview(&solo, t, 2, false).0;
        evidence(&front, "front");
        layer(&mut d, &f.src)
            .object_transform
            .as_mut()
            .unwrap()
            .position[2] = -170.;
        let behind = preview(&d, t, 2, false).0;
        evidence(&behind, "behind");
        assert_ne!(front.pixels, behind.pixels);
        assert_eq!(behind.pixels, wall_only.pixels, "solo must exclude MoGraph");
        layer(&mut d, &f.owner).visible = false;
        assert_eq!(behind.pixels, preview(&d, t, 2, false).0.pixels);
        layer(&mut d, &f.owner).visible = true;
        layer(&mut d, &f.src)
            .object_transform
            .as_mut()
            .unwrap()
            .position = [690., 180., 120.];
        layer(&mut d, &f.owner).modifiers[1].copies = 2;
        layer(&mut d, &f.owner).modifiers[1]
            .values
            .insert("x".into(), 75.);
        let on = preview(&d, t, 2, false).0;
        let local = preview(&d, t, 2, true).0;
        evidence(&local, "shadow");
        assert_eq!(on.pixels, local.pixels);
        d.composition_mut().render_engine.preview.direct_shadows = false;
        let off = preview(&d, t, 2, true).0;
        evidence(&off, "shadow-disabled");
        assert_ne!(on.pixels, off.pixels);
        layer(&mut d, &f.owner).visible = false;
        assert_eq!(
            off.pixels,
            preview(&d, t, 2, true).0.pixels,
            "only the shadow is in view"
        );
    }

    #[test]
    #[ignore = "native GPU lease required"]
    fn shipped_preview_two_angles_and_near_clip() {
        let f = fixture();
        let (mut tilted, cam) = scene3d::add_camera(&f.d).unwrap();
        let tr = layer(&mut tilted, &cam).object_transform.as_mut().unwrap();
        let a = 21_f64.to_radians();
        tr.position = [320. + 960. * a.sin(), 180., 960. * a.cos()];
        tr.rotation[1] = 21.;
        let tilted = scene3d::activate_camera(&tilted, Some(&cam)).unwrap();
        for (mut d, label) in [(f.d.clone(), "default-front"), (tilted, "default-side")] {
            adaptive(&mut d);
            let old = preview(&d, time(0), 2, false).0;
            let capture = af::profile_capture::begin();
            let actual = render::at_time_gpu_preview_cancelable(&d, time(0), 2, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            let r = capture.finish_report();
            assert_eq!(counter(&r, "3D GPU local packet producer dispatch"), 1);
            compare(&old, &actual, label);
            evidence(&actual, label);
            let capture = af::profile_capture::begin();
            let full = render::at_time_gpu_preview_cancelable(&d, time(0), 1, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            assert_eq!(
                counter(
                    &capture.finish_report(),
                    "3D GPU local packet producer dispatch"
                ),
                0
            );
            assert_eq!(full.pixels, preview(&d, time(0), 1, false).0.pixels);
        }
        let mut d = f.d.clone();
        adaptive(&mut d);
        let l = layer(&mut d, &f.owner);
        l.modifiers.truncate(1);
        let mut m = Modifier::new("array", "single".into());
        m.copies = 1;
        l.modifiers.push(m);
        let tr = layer(&mut d, &f.src).object_transform.as_mut().unwrap();
        tr.position = [320., 180., 957.];
        tr.rotation = [0., 50., 0.];
        tr.scale = [0.05; 3];
        let expected = preview(&d, time(0), 2, false).0;
        let (actual, r, _) = preview(&d, time(0), 2, true);
        assert_eq!(counter(&r, "3D GPU local packet producer dispatch"), 0);
        assert!(actual.pixels.iter().any(|p| p[3] > 0.5));
        assert_eq!(expected.pixels, actual.pixels);
        evidence(&actual, "near-clip");
    }
}
