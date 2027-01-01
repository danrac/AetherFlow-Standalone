//! An emitter behind the receiving face has exactly zero projected solid angle.
//! Two colored side walls make it reachable after one path continuation.
use aetherflow_headless::{
    document::{Document, Time},
    editor, gpu_scene, lighting, primitives, render,
    scene_render_settings::Passes,
    storage,
};
fn solid(doc: &mut Document, pos: [f64; 3], extent: [f64; 3], surface: lighting::Surface) {
    let (mut d, id) = primitives::add(doc, "cube").unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    let unit = l.size[0].min(l.size[1]) * 0.32;
    let t = l.object_transform.as_mut().unwrap();
    t.position = pos;
    t.rotation = [0.; 3];
    t.scale = extent.map(|v| v / unit);
    lighting::set(
        &mut d,
        &id,
        surface,
        lighting::Light {
            ambient: 0.,
            intensity: 0.,
            fill: None,
            ..Default::default()
        },
    )
    .unwrap();
    *doc = d;
}
fn scene(blocked: bool, mirror: bool, energy: f64, relay: bool) -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 128;
    c.height = 96;
    c.scene_samples = 1;
    let (z, s) = if mirror { (245., -1.) } else { (0., 1.) };
    let matte = |color| lighting::Surface {
        color,
        specular: 0.,
        ..Default::default()
    };
    solid(&mut d, [64., 48., z], [22., 44., 1.], matte([0.75; 3]));
    for x in [-1., 129.] {
        solid(
            &mut d,
            [x, 48., z + 74. * s],
            [1., 200., 70.],
            matte(if relay { [0.8, 0.4, 0.16] } else { [0.; 3] }),
        );
    }
    solid(
        &mut d,
        [64., 48., z - 25. * s],
        [190., 210., 1.],
        lighting::Surface {
            emission: energy,
            ..matte([1.; 3])
        },
    );
    if blocked {
        solid(
            &mut d,
            [64., 48., z - 12. * s],
            [240., 240., 1.],
            matte([0.; 3]),
        );
    }
    if mirror {
        // Camera at z=192. The entire receiver and emitter are behind it.
        solid(
            &mut d,
            [64., 48., 0.],
            [90., 80., 1.],
            lighting::Surface {
                model: lighting::Model::MetallicRoughness,
                color: [0.9; 3],
                metallic: 1.,
                roughness: 0.04,
                ..Default::default()
            },
        );
    }
    editor::feature(&mut d, "render-engine-properties.v1");
    let q = &mut d.composition_mut().render_engine;
    q.final_render.scene_reflections = mirror;
    q.final_render.environment_reflections = false;
    q.final_render.environment_diffuse = false;
    q.final_render.diffuse_bounce = true;
    q.final_render.transport_samples = 16;
    q.preview = q.final_render;
    d.validate().unwrap();
    d
}
#[test]
fn gi_depth_wire_default_bounds_roundtrip_and_independence() {
    let mut d = scene(false, false, 2., true);
    let original = d.serialize().unwrap();
    let p = serde_json::to_value(d.composition().render_engine).unwrap();
    assert!(p["preview"].get("diffuseBounceDepth").is_none());
    assert_eq!(
        storage::parse_project(&original)
            .unwrap()
            .composition()
            .render_engine
            .preview
            .diffuse_bounce_depth,
        1
    );
    for invalid in [0, 4, u32::MAX] {
        let mut bad = d.clone();
        bad.composition_mut()
            .render_engine
            .final_render
            .diffuse_bounce_depth = invalid;
        assert!(bad.validate().is_err());
        let mut bad = d.clone();
        bad.composition_mut().render_engine.preview.diffuse_bounce = false;
        bad.composition_mut()
            .render_engine
            .preview
            .diffuse_bounce_depth = invalid;
        assert!(bad.validate().is_err());
    }
    let q = &mut d.composition_mut().render_engine;
    q.preview.diffuse_bounce_depth = 2;
    q.preview.transport_samples = 4;
    q.final_render.diffuse_bounce_depth = 3;
    assert_eq!(q.final_render.transport_samples, 16);
    assert_eq!(storage::parse_project(&d.serialize().unwrap()).unwrap(), d);
    d.composition_mut().render_engine.preview = Passes {
        diffuse_bounce: false,
        diffuse_bounce_depth: 3,
        ..Default::default()
    };
    d.validate().unwrap();
}
fn draw(d: &Document, preview: bool, label: &str) -> Vec<[f32; 4]> {
    d.validate().unwrap();
    let time = Time::new(0, 1).unwrap();
    gpu_scene::take_used();
    let start = std::time::Instant::now();
    let frame = if preview {
        render::at_time_gpu_preview_cancelable(d, time, 1, &|| false)
    } else {
        render::at_time_gpu_cancelable(d, time, &|| false)
    }
    .unwrap();
    let image = frame.readback_image().unwrap();
    let elapsed = start.elapsed();
    assert!(gpu_scene::take_used());
    assert!(image.pixels.iter().flatten().all(|v| v.is_finite()));
    eprintln!("{label} 128x96 including readback {elapsed:?}");
    if let Some(dir) = std::env::var_os("AF_GI_IMAGES") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::write(
            dir.join(format!("{label}.png")),
            render::png_bytes(&image).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join(format!("{label}.afp")), d.serialize().unwrap()).unwrap();
    }
    image.pixels
}
fn roi(pixels: &[[f32; 4]], r: usize) -> [f64; 3] {
    let mut total = [0.; 3];
    for y in (48 - r)..(48 + r) {
        for x in (64 - r)..(64 + r) {
            let p = pixels[y * 128 + x];
            assert_eq!(p[3], 1.);
            for i in 0..3 {
                total[i] += p[i] as f64;
            }
        }
    }
    total.map(|v| v / ((2 * r) * (2 * r)) as f64)
}
#[test]
#[ignore = "requires native GPU"]
fn gi_depth_occluded_emitter_and_three_segment_color_bleed() {
    let mut d = scene(false, false, 2., true);
    let legacy = draw(&d, false, "depth-legacy");
    d.composition_mut()
        .render_engine
        .final_render
        .diffuse_bounce_depth = 1;
    assert_eq!(draw(&d, false, "depth-one"), legacy);
    assert_eq!(roi(&legacy, 16), [0.; 3]);
    d.composition_mut()
        .render_engine
        .final_render
        .diffuse_bounce_depth = 2;
    let two = draw(&d, false, "depth-two");
    let a = roi(&two, 16);
    eprintln!("two-bounce mean {a:?}");
    assert!(
        a[0] > 0.01 && (a[1] / a[0] - 0.5).abs() < 0.0001 && (a[2] / a[0] - 0.2).abs() < 0.0001
    );
    assert_eq!(draw(&d, true, "depth-preview-one"), legacy);
    d.composition_mut()
        .render_engine
        .preview
        .diffuse_bounce_depth = 2;
    d.composition_mut()
        .render_engine
        .final_render
        .diffuse_bounce_depth = 3;
    let three = draw(&d, false, "depth-three");
    assert_eq!(draw(&d, true, "depth-preview-two"), two);
    assert_eq!(draw(&d, false, "depth-three-warm"), three);
    let b = roi(&three, 16);
    eprintln!("three-bounce mean {b:?}");
    let expected = reference_red();
    eprintln!("independent projected radiance {expected:?}");
    assert!((a[0] - expected[0]).abs() < 0.02 && (b[0] - expected[1]).abs() < 0.025);
    for i in 0..3 {
        assert!(b[i] >= a[i] && b[i] <= 1.5);
    }
    // Third-event paths via the opposite wall have G/R=0.25, B/R=0.04.
    // The small side faces of the receiver can also relay a path with
    // G/R=0.5 and B/R=0.2. These mixture weights must agree.
    assert!(b[0] > a[0] + 0.001);
    let green = (b[1] - a[1]) / (b[0] - a[0]);
    let blue = (b[2] - a[2]) / (b[0] - a[0]);
    assert!((0.2499..0.4).contains(&green));
    assert!(((green - 0.25) / 0.25 - (blue - 0.04) / 0.16).abs() < 0.0001);
    for (block, energy, relay, label) in [
        (true, 2., true, "blocked"),
        (false, 0., true, "dark"),
        (false, 2., false, "absorber"),
    ] {
        let mut test = scene(block, false, energy, relay);
        test.composition_mut()
            .render_engine
            .final_render
            .diffuse_bounce_depth = 3;
        assert_eq!(roi(&draw(&test, false, label), 16), [0.; 3]);
    }
    d.composition_mut()
        .render_engine
        .final_render
        .diffuse_bounce = false;
    let off = draw(&d, false, "off-three");
    d.composition_mut()
        .render_engine
        .final_render
        .diffuse_bounce_depth = 1;
    assert_eq!(off, draw(&d, false, "off-one"));
    assert_eq!(roi(&off, 16), [0.; 3]);
}
#[test]
#[ignore = "requires native GPU"]
fn gi_depth_secondary_mirror_sees_the_relay() {
    let mut d = scene(false, true, 2., true);
    assert_eq!(roi(&draw(&d, false, "mirror-one"), 7), [0.; 3]);
    d.composition_mut()
        .render_engine
        .final_render
        .diffuse_bounce_depth = 2;
    let rgb = roi(&draw(&d, false, "mirror-two"), 7);
    eprintln!("mirror mean {rgb:?}");
    assert!(rgb[0] > 0.005 && rgb[0] > rgb[1] && rgb[1] > rgb[2]);
    d.composition_mut()
        .render_engine
        .final_render
        .scene_reflections = false;
    assert_eq!(roi(&draw(&d, false, "mirror-off"), 7), [0.; 3]);
}
// Independent deterministic reference for the receiver patch. The GPU uses a
// triangle BVH, a spiral first direction and a hashed continuation. Here the
// boxes are analytic slabs and all axes use a different random stream.
fn reference_red() -> [f64; 2] {
    type V = [f64; 3];
    fn entry(o: V, d: V, center: V, r: V) -> Option<(f64, usize)> {
        let (mut near, mut far, mut axis) = (0.0, 1e9f64, 0);
        for k in 0..3 {
            let a = (center[k] - r[k] - o[k]) / d[k];
            let b = (center[k] + r[k] - o[k]) / d[k];
            if a.min(b) > near {
                near = a.min(b);
                axis = k;
            }
            far = far.min(a.max(b));
        }
        (near < far && near > 0.01).then_some((near, axis))
    }
    let boxes = [
        ([64., 48., 0.], [22., 44., 1.], 0.75),
        ([-1., 48., 74.], [1., 200., 70.], 0.8),
        ([129., 48., 74.], [1., 200., 70.], 0.8),
        ([64., 48., -25.], [190., 210., 1.], 1.),
    ];
    let mut state = 1711u64;
    let mut draw = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 32) as f64 + 0.5) / 4294967296.
    };
    let mut sum = [0.; 2];
    const N: usize = 1 << 18;
    for _ in 0..N {
        let mut o = [
            64. + (draw() - 0.5) * 32. * 191. / 192.,
            48. + (draw() - 0.5) * 32. * 191. / 192.,
            1.01,
        ];
        let mut axis = 2;
        let mut sign = 1.;
        let mut throughput = 0.75;
        for segment in 0..3 {
            let u = draw();
            let phi = draw() * std::f64::consts::TAU;
            let mut d = [0.; 3];
            d[axis] = sign * (1. - u).sqrt();
            d[(axis + 1) % 3] = phi.cos() * u.sqrt();
            d[(axis + 2) % 3] = phi.sin() * u.sqrt();
            let mut best = 1e9;
            let mut chosen = None;
            for (j, &(center, r, _)) in boxes.iter().enumerate() {
                if let Some((distance, k)) = entry(o, d, center, r) {
                    if distance < best {
                        best = distance;
                        chosen = Some((j, k));
                    }
                }
            }
            let Some((j, k)) = chosen else { break };
            if j == 3 {
                assert!(segment > 0);
                for total in &mut sum[segment - 1..] {
                    *total += 2. * throughput;
                }
                break;
            }
            throughput *= boxes[j].2;
            axis = k;
            sign = -d[k].signum();
            for i in 0..3 {
                o[i] += d[i] * best;
            }
            o[axis] += 0.01 * sign;
        }
    }
    sum.map(|x| x / N as f64)
}

// A different room with a strict minimum of three diffuse events. The
// receiver sees only the right wall, whose inward-facing hemisphere cannot
// see the emitter beyond it. A lower left wall can see underneath the right
// wall. Neither that wall nor the emitter is above the receiver plane.
#[test]
#[ignore = "requires native GPU"]
fn gi_depth_third_event_only_and_blocked_control() {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 128;
    c.height = 96;
    c.scene_samples = 1;
    let matte = |color| lighting::Surface {
        color,
        specular: 0.,
        ..Default::default()
    };
    // Mask the right-facing receiver edge. Otherwise it forms a second
    // legitimate three-segment path that bypasses the colored left wall.
    solid(&mut d, [64., 48., 0.], [16., 240., 1.], matte([1.; 3]));
    solid(&mut d, [80.5, 48., 0.], [0.5, 241., 1.5], matte([0.; 3]));
    solid(
        &mut d,
        [120., 48., 72.],
        [1., 210., 76.],
        matte([1., 0.5, 0.25]),
    );
    solid(
        &mut d,
        [5., 48., -51.],
        [1., 210., 49.],
        matte([0.5, 0.8, 0.4]),
    );
    solid(
        &mut d,
        [146., 48., -105.],
        [1., 210., 92.],
        lighting::Surface {
            emission: 4.,
            ..matte([1.; 3])
        },
    );
    editor::feature(&mut d, "render-engine-properties.v1");
    let q = &mut d.composition_mut().render_engine;
    q.preview.diffuse_bounce = true;
    q.preview.diffuse_bounce_depth = 2;
    q.preview.transport_samples = 4;
    q.final_render = q.preview;
    q.final_render.transport_samples = 16;
    assert_eq!(roi(&draw(&d, false, "corner-two"), 13), [0.; 3]);
    d.composition_mut()
        .render_engine
        .final_render
        .diffuse_bounce_depth = 3;
    let three = draw(&d, false, "corner-three");
    let mean = roi(&three, 13);
    eprintln!("third-event-only RGB {mean:?}");
    assert!(
        mean[0] > 0.001
            && (mean[1] / mean[0] - 0.8).abs() < 0.0001
            && (mean[2] / mean[0] - 0.2).abs() < 0.0001
    );
    assert_eq!(roi(&draw(&d, true, "corner-preview-four"), 13), [0.; 3]);
    d.composition_mut()
        .render_engine
        .preview
        .diffuse_bounce_depth = 3;
    let preview = draw(&d, true, "corner-preview-depth-three");
    assert_ne!(preview, three);
    assert_eq!(draw(&d, false, "corner-repeated"), three);
    // Black cover between the lower left relay and the white source.
    solid(&mut d, [134., 48., -105.], [1., 225., 100.], matte([0.; 3]));
    assert_eq!(roi(&draw(&d, false, "corner-blocked"), 13), [0.; 3]);
}

#[test]
#[ignore = "requires native GPU"]
fn gi_depth_fixed_budget_timing() {
    let mut d = scene(false, false, 2., true);
    let t = Time::new(0, 1).unwrap();
    for samples in [4, 16] {
        for depth in 0..=3 {
            let p = &mut d.composition_mut().render_engine.final_render;
            p.diffuse_bounce = depth != 0;
            p.diffuse_bounce_depth = depth.max(1);
            p.transport_samples = samples;
            d.validate().unwrap();
            let mut times = vec![];
            let mut previous = None;
            for _ in 0..9 {
                gpu_scene::take_used();
                let start = std::time::Instant::now();
                let image = render::at_time_gpu_cancelable(&d, t, &|| false)
                    .unwrap()
                    .readback_image()
                    .unwrap();
                times.push(start.elapsed().as_secs_f64() * 1000.);
                assert!(gpu_scene::take_used());
                assert!(image.pixels.iter().flatten().all(|v| v.is_finite()));
                if let Some(last) = previous.as_ref() {
                    assert_eq!(last, &image.pixels);
                }
                previous = Some(image.pixels);
            }
            let first = times.remove(0);
            times.sort_by(f64::total_cmp);
            eprintln!("timing 128x96 samples {samples} depth {depth} first {first:.3} ms warm median {:.3} ms max {:.3} ms incl readback",(times[3]+times[4])*0.5,times[7]);
        }
    }
}

#[test]
#[ignore = "native directional transport on multi-bounce test, blocked emitter and color conservation"]
fn directional_deeper_diffuse_guards_blocked_emitter_and_preserves_matte_relay(){
    let mut d=scene(false,false,2.,true);
    let enable=|d:&mut Document|{
        editor::feature(d,"directional-diffuse-transport.v1");
        d.composition_mut().render_engine.final_render.directional_diffuse_transport=true;
    };
    let mut means=Vec::new();
    for depth in 1..=3{
        d.composition_mut().render_engine.final_render.diffuse_bounce_depth=depth;
        let old=draw(&d,false,&format!("directional-old-depth{depth}"));
        let mut corrected=d.clone();enable(&mut corrected);
        let new=draw(&corrected,false,&format!("directional-new-depth{depth}"));
        assert_eq!(old,new,"flat conventional relay remains raw exact at depth {depth}");
        means.push(roi(&new,16));
    }
    assert_eq!(means[0],[0.;3]);assert!(means[1][0]>0.01&&means[2][0]>means[1][0]);
    for (block,energy,relay,label) in [(true,2.,true,"blocked"),(false,0.,true,"dark"),(false,2.,false,"absorber")]{
        let mut d=scene(block,false,energy,relay);
        d.composition_mut().render_engine.final_render.diffuse_bounce_depth=3;
        enable(&mut d);
        assert_eq!(roi(&draw(&d,false,label),16),[0.;3]);
    }
}
