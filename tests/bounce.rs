use aetherflow_headless::{document::Time, editor, lighting, primitives, render};
#[test]
#[ignore = "requires native GPU"]
fn off_axis_emitter_supplies_only_one_diffuse_bounce() {
    let draw = |energy, enabled, preview| {
        let mut d = editor::blank();
        let c = d.composition_mut();
        c.layers.clear();
        c.layer_order.clear();
        c.width = 128;
        c.height = 96;
        let (d, receiver) = primitives::add(&d, "cube").unwrap();
        let (mut d, wall) = primitives::add(&d, "cube").unwrap();
        for (id, pos, scale, color, emission) in [
            (&receiver, [64., 48., 0.], [1., 1., 0.01], [0.8; 3], 0.),
            (
                &wall,
                [94., 48., 45.],
                [0.01, 1., 0.4],
                [1., 0., 0.],
                energy,
            ),
        ] {
            let t = d
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| &l.id == id)
                .unwrap()
                .object_transform
                .as_mut()
                .unwrap();
            t.position = pos;
            t.rotation = [0.; 3];
            t.scale = scale;
            lighting::set(
                &mut d,
                id,
                lighting::Surface {
                    emission,
                    color,
                    specular: 0.,
                    ..Default::default()
                },
                lighting::Light {
                    ambient: 0.,
                    intensity: 0.,
                    fill: None,
                    ..Default::default()
                },
            )
            .unwrap();
        }
        editor::feature(&mut d, "render-engine-properties.v1");
        let q = &mut d.composition_mut().render_engine;
        q.final_render.diffuse_bounce = enabled;
        q.final_render.transport_samples = 16;
        d.validate().unwrap();
        aetherflow_headless::gpu_scene::take_used();
        let t = Time::new(0, 1).unwrap();
        let f = if preview {
            render::at_time_gpu_preview_cancelable(&d, t, 1, &|| false)
        } else {
            render::at_time_gpu_cancelable(&d, t, &|| false)
        }
        .unwrap();
        let result = f.readback_image().unwrap();
        assert!(aetherflow_headless::gpu_scene::take_used());
        if let Some(path) = std::env::var_os("AF_SPOT_IMAGES") {
            let dir = std::path::PathBuf::from(path);
            let label = format!("bounce-{energy}-{enabled}-{preview}");
            std::fs::write(
                dir.join(format!("{label}.png")),
                render::png_bytes(&result).unwrap(),
            )
            .unwrap();
            std::fs::write(dir.join(format!("{label}.afp")), d.serialize().unwrap()).unwrap();
            eprintln!(
                "{label} center {:?}",
                result.pixels[result.pixels.len() / 2 + result.width as usize / 2]
            );
        }
        if energy == 1. && enabled && !preview {
            // Independent projected-solid-angle integral across the receiver.
            // The front wall face is at x=94-1.024. Its bottom edge sits
            // above the receiver, so include that narrow emitting face too.
            let mut actual = 0.;
            let mut expected = 0.;
            for y in 40..56 {
                for x in 56..72 {
                    actual += result.pixels[128 * y + x][0] as f64;
                    let wx = 64. + (x as f64 + 0.5 - 64.) * (192. - 1.024) / 192.;
                    let wy = 48. + (y as f64 + 0.5 - 48.) * (192. - 1.024) / 192.;
                    for (x0, x1, z0, z1) in [
                        (94. - 1.024, 94. - 1.024, 45. - 40.96, 45. + 40.96),
                        (94. - 1.024, 94. + 1.024, 45. - 40.96, 45. - 40.96),
                    ] {
                        let dy = 204.8 / 96.;
                        let ds = ((x1 - x0) + (z1 - z0)) / 64.;
                        for a in 0..96 {
                            for b in 0..64 {
                                let t = (b as f64 + 0.5) / 64.;
                                let dx = x0 + (x1 - x0) * t - wx;
                                let dz = z0 + (z1 - z0) * t - 1.024;
                                let sy = 48. - 102.4 + (a as f64 + 0.5) * dy - wy;
                                let r2 = dx * dx + sy * sy + dz * dz;
                                let projected = if x0 == x1 { dx } else { dz };
                                expected += 0.8 * dz * projected * dy * ds
                                    / (std::f64::consts::PI * r2 * r2);
                            }
                        }
                    }
                }
            }
            eprintln!(
                "Cosine integral {} vs native region mean {}",
                expected / 256.,
                actual / 256.
            );
            assert!((actual - expected).abs() / 256. < 0.012);
        }
        result.pixels[48 * 128 + 64]
    };
    let lit = draw(1., true, false);
    assert!(lit[0] > 0.04 && lit[1] < 0.001 && lit[2] < 0.001);
    assert_eq!(draw(0., true, false), [0., 0., 0., 1.]);
    assert_eq!(draw(1., false, false), draw(1., true, true));
    assert_eq!(draw(1., false, false), [0., 0., 0., 1.]);
}

#[test]
#[ignore="native GI off-axis secondary hit obeys Spotlight shutters"]
fn barn_door_blocks_diffuse_bounce_without_leak(){
    use aetherflow_headless::{scene_lights::{self,Kind,BarnDoors,BARN_DOORS_FEATURE},gpu_scene};
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=128;c.height=96;
    let (d,receiver)=primitives::add(&d,"cube").unwrap();let (mut d,wall)=primitives::add(&d,"cube").unwrap();
    for (id,pos,scale,color) in [(&receiver,[64.,48.,0.],[1.,1.,0.01],[0.8;3]),(&wall,[94.,48.,45.],[0.01,1.,0.4],[1.,0.,0.])]{
        let tr=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap().object_transform.as_mut().unwrap();
        tr.position=pos;tr.rotation=[0.;3];tr.scale=scale;
        lighting::set(&mut d,id,lighting::Surface{color,specular:0.,..Default::default()},lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()}).unwrap();
    }
    let (mut d,spot)=scene_lights::create(&d,Kind::Spot).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();let tr=l.object_transform.as_mut().unwrap();
    tr.position=[64.,48.,100.];tr.rotation=[0.,-90.,0.];
    let s=l.light.as_mut().unwrap();s.distance=80.;s.cone_angle=170.;s.intensity=2.;
    editor::feature(&mut d,"render-engine-properties.v1");editor::feature(&mut d,BARN_DOORS_FEATURE);
    let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=true;q.transport_samples=16;
    let t=Time::new(0,1).unwrap();let draw=|d:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let i=render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());i.pixels[48*128+64]
    };
    let lit=draw(&d);assert!(lit[0]>0.005,"real diffuse bounce {lit:?}");
    let mut no_gi=d.clone();no_gi.composition_mut().render_engine.final_render.diffuse_bounce=false;let no=draw(&no_gi);
    assert_eq!(no,[0.,0.,0.,1.]);
    d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap().light.as_mut().unwrap().barn_doors=BarnDoors{enabled:true,left:100.,..Default::default()};
    let blocked=draw(&d);assert_eq!(blocked,no,"dark secondary source must not leak a diffuse bounce");
    editor::feature(&mut d,"directional-diffuse-transport.v1");
    d.composition_mut().render_engine.final_render.directional_diffuse_transport=true;
    assert_eq!(draw(&d),no,"directional diffuse must not leak a shuttered secondary source");
    d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap().light.as_mut().unwrap().barn_doors=BarnDoors::default();
    assert_eq!(draw(&d),lit,"directional diffuse preserves unblocked conventional source");

}
