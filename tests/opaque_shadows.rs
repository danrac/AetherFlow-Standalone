use aetherflow_headless::{
    document::Time,
    gpu_scene, render, scene3d,
    scene_lights::{self, Kind},
    session::{Command, Session},
    storage,
};

#[test]
#[ignore = "requires a native Metal or DX12 device"]
fn dense_opaque_shadows_render_through_studio_gpu_preview() {
    check_dense_shadows(Kind::Directional);
    check_dense_shadows(Kind::Point);
}

fn check_dense_shadows(kind: Kind) {
    let mut doc = storage::open(std::path::Path::new("examples/native-primitives.afp")).unwrap();
    let layers = &mut doc.composition_mut().layers;
    for (name, position, scale) in [
        ("3D cube", [320., 180., 0.], [3., 3., 0.05]),
        ("3D sphere", [285., 165., 90.], [0.45; 3]),
        ("3D cylinder", [400., 198., 95.], [0.35; 3]),
    ] {
        let layer = layers.iter_mut().find(|layer| layer.name == name).unwrap();
        let transform = layer.object_transform.as_mut().unwrap();
        transform.position = position;
        transform.rotation = [0.; 3];
        transform.scale = scale;
    }
    // 2 × 3,968 triangles, plus the 12-triangle receiver.
    for item in doc.assets.iter_mut().filter(|item| item.id != "solid-1") {
        let primitive = item.primitive.as_mut().unwrap();
        primitive.kind = "sphere".into();
        primitive.segments = 64;
    }
    let (mut doc, id) = scene_lights::create(&doc, kind).unwrap();
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    let transform = layer.object_transform.as_mut().unwrap();
    transform.rotation = [0., 35., 0.];
    if kind != Kind::Directional {
        transform.position = [440., 130., 300.];
    }
    if kind==Kind::Area {layer.light.as_mut().unwrap().intensity=4.;}
    let mut settings = layer.light.clone().unwrap();
    settings.shadows = true;
    if !matches!(kind,Kind::Directional|Kind::Area) {
        settings.softness = 18.;
        settings.shadow_samples = 4;
    }
    let mut session = Session::new(doc).unwrap();
    let time = Time::new(0, 1).unwrap();
    let preview = |doc: &aetherflow_headless::document::Document| {
        gpu_scene::take_used();
        let result = render::at_time_gpu_preview_cancelable(doc, time, 4, &|| false)
            .expect("native 3D preview failed");
        assert!(
            gpu_scene::take_used(),
            "preview missed native scene renderer"
        );
        result.readback_image().unwrap()
    };
    let unshadowed = preview(&session.snapshot().document);
    session
        .apply(
            session.revision(),
            &[Command::LightSettings {
                layer: id,
                value: settings,
            }],
        )
        .unwrap();
    let shadowed_doc = session.snapshot().document;
    let start = std::time::Instant::now();
    let shadowed = preview(&shadowed_doc);
    if kind==Kind::Area {
        spot_image("area-shadow-on",&shadowed);
        spot_image("area-shadow-off",&unshadowed);
    }
    if kind == Kind::Spot {
        spot_image("shadow-on",&shadowed);
        spot_image("shadow-off",&unshadowed);
    }
    eprintln!(
        "Quarter-res shadow preview including readback: {:.1} ms",
        start.elapsed().as_secs_f64() * 1000.
    );
    assert!(shadowed.pixels.iter().flatten().all(|v| v.is_finite()));
    assert!(
        shadowed
            .pixels
            .iter()
            .zip(&unshadowed.pixels)
            .filter(|(a, b)| b[0] - a[0] > 0.1)
            .count()
            > 50,
        "caster shadows must actually darken the receiver"
    );
    let warm_start = std::time::Instant::now();
    assert_eq!(preview(&shadowed_doc).pixels, shadowed.pixels);
    eprintln!(
        "{kind:?} warm preview + readback: {:.1} ms",
        warm_start.elapsed().as_secs_f64() * 1000.
    );

    // Compare bounded crop pixels to the independent CPU triangle traversal.
    // The crop retains world geometry and shadow distances, not resized meshes.
    let mut cropped = shadowed_doc.clone();
    cropped.extensions.insert(
        "org.aetherflow.viewport-projection".to_owned(),
        serde_json::json!({"composition":cropped.composition().id,"view":[190.,75.,0.2,640.,360.]}),
    );
    cropped.composition_mut().width = 56;
    cropped.composition_mut().height = 42;
    let c = cropped.composition();
    let layers: Vec<_> = c
        .layer_order
        .iter()
        .filter_map(|id| {
            c.layers
                .iter()
                .find(|layer| layer.id == *id && layer.scene_3d)
        })
        .collect();
    let mut cpu = vec![[0.; 4]; 56 * 42];
    let mut gpu = cpu.clone();
    scene3d::composite_cpu(&cropped, &layers, time, &mut cpu, 0).unwrap();
    gpu_scene::take_used();
    scene3d::composite(&cropped, &layers, time, &mut gpu, 0).unwrap();
    assert!(gpu_scene::take_used());
    let mut max = 0.0_f32;
    let mut total = 0.0;
    for (a, b) in cpu.iter().flatten().zip(gpu.iter().flatten()) {
        max = max.max((a - b).abs());
        total += (a - b).abs() as f64;
    }
    let mean = total / (cpu.len() * 4) as f64;
    eprintln!("{kind:?} CPU oracle vs Metal: max {max}, mean {mean}");
    assert!(
        max < 0.002 && mean < 0.00005,
        "shadow crop differs from independent triangle traversal"
    );

    // Master switches operate on preview and final independently, without
    // altering the authored light or its shadow settings.
    let mut configured = shadowed_doc.clone();
    aetherflow_headless::editor::feature(&mut configured, "render-engine-properties.v1");
    configured.composition_mut().render_engine.preview.direct_shadows = false;
    assert_eq!(preview(&configured).pixels, unshadowed.pixels);
    let final_on = render::at_time_gpu_cancelable(&configured, time, &|| false).unwrap().readback_image().unwrap();
    configured.composition_mut().render_engine.final_render.direct_shadows = false;
    let final_off = render::at_time_gpu_cancelable(&configured, time, &|| false).unwrap().readback_image().unwrap();
    assert!(final_on.pixels.iter().zip(&final_off.pixels).filter(|(a,b)| b[0]-a[0]>0.1).count()>50);
    configured.composition_mut().render_engine.preview.direct_lights = false;
    let unlit = preview(&configured);
    assert_ne!(unlit.pixels, unshadowed.pixels);
    assert!(configured.composition().layers.iter().any(|l| l.light.as_ref().is_some_and(|l| l.shadows)));
    let encoded = serde_json::to_vec(&configured).unwrap();
    let reopened: aetherflow_headless::document::Document = serde_json::from_slice(&encoded).unwrap();
    reopened.validate().unwrap();
    assert_eq!(preview(&reopened).pixels, unlit.pixels);
    let mut undo = Session::new(shadowed_doc.clone()).unwrap();
    undo.apply(undo.revision(), &[Command::ReplaceDocument {document: reopened}]).unwrap();
    undo.undo(undo.revision()).unwrap();
    assert_eq!(preview(&undo.snapshot().document).pixels, shadowed.pixels);
    undo.redo(undo.revision()).unwrap();
    assert_eq!(preview(&undo.snapshot().document).pixels, unlit.pixels);
    let full = render::at_time_gpu_cancelable(&shadowed_doc, time, &|| false).unwrap();
    assert_eq!((full.width(), full.height()), (640, 360));
    assert!(gpu_scene::take_used());
    if kind == Kind::Directional {
        if let Some(directory) = std::env::var_os("AFS_OPAQUE_SHADOW_ARTIFACTS") {
            let directory = std::path::PathBuf::from(directory);
            let path = directory.join("Opaque Shadow Test.afp");
            std::fs::write(&path, storage::project_bytes(&shadowed_doc, &path).unwrap()).unwrap();
            let reopened = storage::open(&path).unwrap();
            assert_eq!(preview(&reopened).pixels, shadowed.pixels);
            std::fs::write(
                directory.join("Shadows Off.png"),
                render::png_bytes(&unshadowed).unwrap(),
            )
            .unwrap();
            std::fs::write(
                directory.join("Shadows On.png"),
                render::png_bytes(&shadowed).unwrap(),
            )
            .unwrap();
        }
    }
    session.undo(session.revision()).unwrap();
    assert_eq!(
        preview(&session.snapshot().document).pixels,
        unshadowed.pixels
    );
}

#[test]
#[ignore = "requires native GPU"]
fn textured_custom_mesh_casts_opaque_shadows_without_promoting_alpha_textures() {
    use aetherflow_headless::{editor, lighting, media, primitives};
    let root=std::env::temp_dir().join(format!("afs-custom-shadow-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let mut doc=editor::blank();
    let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let (d, floor)=primitives::add(&doc,"cube").unwrap();
    let (mut d, card)=primitives::add(&d,"cube").unwrap();
    let source=d.composition().layers.iter().find(|l|l.id==card).unwrap().source.clone().unwrap();
    let mesh=std::fs::canonicalize("examples/mesh-texture/quad.obj").unwrap();
    let mut item=media::import(&mesh,&root,source.clone()).unwrap();item.id=source.clone();
    *d.assets.iter_mut().find(|a|a.id==source).unwrap()=item;
    for (id,position,scale) in [(&floor,[128.,72.,0.],[3.,3.,0.01]),(&card,[90.,72.,64.],[0.5;3])]{
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
        let t=l.object_transform.as_mut().unwrap();t.position=position;t.rotation=[0.;3];t.scale=scale;
    }
    for alpha in [false,true]{
        let path=root.join(if alpha{"alpha.png"}else{"rgb.png"});
        if alpha {image::RgbaImage::from_fn(8,8,|x,_|image::Rgba([180,120,80,if x<4{0}else{255}])).save(&path).unwrap();}
        else {image::RgbImage::from_pixel(8,8,image::Rgb([180,120,80])).save(&path).unwrap();}
        let t=media::import(&path,&root,if alpha{"alpha".into()}else{"rgb".into()}).unwrap();d.assets.push(t);
    }
    editor::feature(&mut d,"media-sources.v1");
    let (mut d,key)=scene_lights::create(&d,Kind::Directional).unwrap();
    let light=d.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap();light.object_transform.as_mut().unwrap().rotation=[0.,-45.,0.];light.light.as_mut().unwrap().intensity=1.4;
    let mat=lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.6,..Default::default()};
    lighting::set(&mut d,&floor,mat.clone(),Default::default()).unwrap();
    let draw=|d:&aetherflow_headless::document::Document|render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap().pixels;
    for (texture,expected) in [("rgb",true),("alpha",false)]{
        lighting::set(&mut d,&card,lighting::Surface{texture:Some(texture.into()),..mat.clone()},Default::default()).unwrap();
        d.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap().light.as_mut().unwrap().shadows=false;let off=draw(&d);
        d.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap().light.as_mut().unwrap().shadows=true;let on=draw(&d);
        let count=off.iter().zip(&on).filter(|(a,b)|a[0]-b[0]>0.025).count();
        eprintln!("{texture}: {count} darkened pixels");
        assert_eq!(count>30,expected,"{texture}: expected only proven opaque still mesh to enter opaque shadow collector");
        assert!(off.iter().zip(&on).all(|(a,b)|a[3]==b[3]));
        // Direct GPU screen records: actual imported mesh, mapped alpha,
        // real native shadows, cap-one fallback, and preserved Final.
        let preview=|doc:&aetherflow_headless::document::Document|{
            let cap=aetherflow_headless::profile_capture::begin();
            let img=render::at_time_gpu_preview_cancelable(doc,Time::new(0,1).unwrap(),4,&||false).unwrap().readback_image().unwrap();
            let proof=cap.finish_report();let n=proof.counters.iter().find(|c|c.label=="3D GPU projected raster source faces").map_or(0,|c|c.sum);
            (img,n)
        };
        let mut baseline=d.clone();render::request_cpu_projected_preview(&mut baseline);
        let mut gpu=baseline.clone();render::request_gpu_projected_preview(&mut gpu);
        let (cpu,zero)=preview(&baseline);let (native,count)=preview(&gpu);
        assert_eq!(zero,0);assert!(count>=2,"actual mesh GPU screen-record path");
        let max=cpu.pixels.iter().flatten().zip(native.pixels.iter().flatten()).map(|(a,b)|(a-b).abs()).fold(0f32,f32::max);
        eprintln!("GPU projected {texture}: {count} source faces, max channel {max}");
        assert!(max<0.002,"reduced preview channel tolerance");
        let mut auto=d.clone();render::request_adaptive_native_viewport(&mut auto);
        let (auto_native,auto_count)=preview(&auto);
        assert_eq!(auto_count,count);assert!(auto_native.pixels==native.pixels,"actual Auto marker uses qualified GPU route");
        let mut overflow=baseline.clone();render::request_ordered_gpu_bins_preview(&mut overflow,0x80000001);
        let (full_scan,count2)=preview(&overflow);assert_eq!(count2,count);
        assert!(full_scan.pixels==native.pixels,"ordered GPU-only overflow complete source-order scan");
        assert!(draw(&gpu)==on,"diagnostic marker independent of Final");
        // Deliberately cross the default camera near plane. This layer must
        // stay on the exact CPU clipping path, not silently lose geometry.
        let mut near=baseline.clone();let t=near.composition_mut().layers.iter_mut().find(|l|l.id==card).unwrap().object_transform.as_mut().unwrap();
        t.position=[128.,72.,383.];t.rotation=[0.,35.,0.];
        let (clipped,_) = preview(&near);
        render::request_gpu_projected_preview(&mut near);
        let (fallback,n)=preview(&near);assert_eq!(n,count-2,"near-crossing imported card is not admitted; front floor retains GPU path");
        let near_max=fallback.pixels.iter().flatten().zip(clipped.pixels.iter().flatten()).map(|(a,b)|(a-b).abs()).fold(0f32,f32::max);
        assert!(near_max<0.002,"mixed near-clipped CPU and front GPU fallback tolerance");
        // The all-incompatible near plane case should retain exact pixels.
        near.composition_mut().layers.iter_mut().find(|l|l.id==floor).unwrap().object_transform.as_mut().unwrap().position[2]=383.;
        let (all_near,n)=preview(&near);assert_eq!(n,0);
        render::request_ordered_gpu_bins_preview(&mut near,0);
        let (cpu_near,_)=preview(&near);assert!(all_near.pixels==cpu_near.pixels);
    }
}

#[test]
#[ignore = "requires real furniture scene fixture and native GPU"]
fn furniture_textured_mesh_shadow_and_floor_clip_diagnostic() {
    use aetherflow_headless::{lighting,export};
    use std::sync::atomic::AtomicBool;
    let root=std::path::PathBuf::from(std::env::var("AF_FURNITURE_LIGHT_EVIDENCE").unwrap());
    let path=std::path::PathBuf::from(std::env::var("AF_FURNITURE_LIT_PROJECT").unwrap());
    let original=storage::open(&path).unwrap();
    let key=original.composition().layers.iter().find(|l|l.light.is_some()).unwrap().id.clone();
    let mut tiled=original.clone();
    let floor=original.composition().layers.iter().find(|l|l.id=="floor").unwrap().clone();
    let mat=lighting::surface(&original,"floor").unwrap();let light=lighting::light(&original);
    let comp=tiled.composition_mut();comp.layers.retain(|l|l.id!="floor");let index=comp.layer_order.iter().position(|id|id=="floor").unwrap();comp.layer_order.remove(index);
    // Keep exact original 2400×2400 floor footprint and height; split into
    // smaller triangles as an explicit diagnostic of the near-plane reject.
    for z in 0..8 {for x in 0..8 {
        let mut tile=floor.clone();tile.id=format!("floor-{x}-{z}");tile.name=format!("Floor receiver tile {x}-{z}");tile.size=[300.;2];tile.spatial_anchor=[150.;2];tile.transform.anchor=[150.;2];let t=tile.object_transform.as_mut().unwrap();t.position[0]+=x as f64*300.-1050.;t.position[2]+=z as f64*300.-1050.;
        let id=tile.id.clone();tiled.composition_mut().layers.push(tile);tiled.composition_mut().layer_order.insert(index,id.clone());
        lighting::set(&mut tiled,&id,mat.clone(),light.clone()).unwrap();
    }}
    lighting::prune(&mut tiled);
    let time=Time::new(24,24).unwrap();
    let mut results=vec![];
    let mut untiled_frames=None;
    for (name,mut doc) in [("original",original),("tiled",tiled)]{
        let mut frames=vec![];
        for shadows in [false,true]{
            doc.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap().light.as_mut().unwrap().shadows=shadows;
            doc.validate().unwrap();let start=std::time::Instant::now();let f=render::at_time_gpu_cancelable(&doc,time,&||false).unwrap();f.wait_for_gpu_completion().unwrap();let pixels=f.readback_image().unwrap().pixels;
            std::fs::write(root.join(format!("{name}-shadow-{shadows}.png")),export::gpu_image_bytes(&f,export::ImageFormat::Png8,None,&AtomicBool::new(false)).unwrap()).unwrap(); eprintln!("{name} shadow={shadows} elapsed {:?}",start.elapsed());frames.push(pixels);
        }
        let changed=frames[0].iter().zip(&frames[1]).filter(|(a,b)|a!=b).count();
        let darkened=frames[0].iter().zip(&frames[1]).filter(|(a,b)|a[0]-b[0]>0.025).count();
        assert!(frames[0].iter().zip(&frames[1]).all(|(a,b)|a[3]==b[3]));
        eprintln!("{name}: {changed} changed, {darkened} visibly darkened");
        results.push(serde_json::json!({"layout":name,"changed":changed,"darkened":darkened}));
        if name=="original" {
            untiled_frames=Some(frames.clone());
            storage::SaveTarget::new(root.join("Furniture - native near clip and mesh shadows.afp")).unwrap().save(&doc,storage::Fault::None).unwrap();
        } else {
            assert!(darkened>100,"tile floor should receive visible shadows");
            // Both representations must show the exact same original floor
            // under the fixed camera. Near-plane clipping may alter boundary
            // antialiasing but must agree on interior support pixels.
            let native=untiled_frames.as_ref().unwrap();
            let p=500*960+480;
            for i in 0..2 { for c in 0..4 { assert!((native[i][p][c]-frames[i][p][c]).abs()<0.005,"native vs tessellated receiver at interior, shadow {i} channel {c}"); } }
            let floor_delta=native[0].iter().zip(&frames[0]).filter(|(a,b)|(a[0]-b[0]).abs()>0.01).count();
            eprintln!("native/tessellated no-shadow representation: {floor_delta} pixels differ beyond 0.01");
            assert!(floor_delta<5000,"near-cropped full floor must match same-footprint tessellation closely");
            storage::SaveTarget::new(root.join("Furniture - tiled floor and shadow diagnostic.afp")).unwrap().save(&doc,storage::Fault::None).unwrap();
        }
    }
    std::fs::write(root.join("furniture-shadow-diagnostic.json"),serde_json::to_vec_pretty(&results).unwrap()).unwrap();
}

#[test]
#[ignore = "requires native GPU"]
fn actual_geometry_ambient_occlusion_near_contact_without_direct_lights() {
    use aetherflow_headless::{editor,lighting,primitives};
    let mut doc=editor::blank();
    let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let (d,floor)=primitives::add(&doc,"cube").unwrap();
    let (mut d,cube)=primitives::add(&d,"cube").unwrap();
    for (id,position,scale) in [(&floor,[128.,72.,0.],[3.,3.,0.01]),(&cube,[128.,72.,34.],[0.30;3])] {
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
        let t=l.object_transform.as_mut().unwrap();t.position=position;t.rotation=[0.;3];t.scale=scale;
    }
    let light=lighting::Light{ambient:0.75,intensity:0.,fill:None,..Default::default()};
    let mat=lighting::Surface{enabled:true,color:[0.70,0.70,0.70],model:lighting::Model::MetallicRoughness,roughness:0.7,..Default::default()};
    lighting::set(&mut d,&floor,mat.clone(),light.clone()).unwrap();
    lighting::set(&mut d,&cube,lighting::Surface{color:[0.65,0.25,0.10],..mat},light).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    let q=&mut d.composition_mut().render_engine.final_render;
    q.direct_lights=false;q.direct_shadows=false;q.ao_radius=80;q.ao_samples=16;
    let draw=|d:&aetherflow_headless::document::Document| {
        let start=std::time::Instant::now();
        let i=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
        eprintln!("AO native draw {:.1} ms",start.elapsed().as_secs_f64()*1000.);
        i
    };
    let off=draw(&d);
    d.composition_mut().render_engine.final_render.geometry_ao=true;
    let on=draw(&d);
    // Independent CPU world-triangle ray traversal is the reference for
    // native AO; preserve strict bounded numerical agreement.
    let c=d.composition();
    let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|l.id==*id)).collect();
    let mut cpu=vec![[0.;4]; c.width as usize*c.height as usize];
    scene3d::composite_cpu(&d,&layers,Time::new(0,1).unwrap(),&mut cpu,0).unwrap();
    let max=on.pixels.iter().flatten().zip(cpu.iter().flatten())
        .map(|(x,y)|(x-y).abs()).fold(0_f32,f32::max);
    eprintln!("AO independent CPU max delta {max}");
    assert!(max<3e-6);
    assert!(off.pixels.iter().zip(&on.pixels).all(|(a,b)|a[3]==b[3]));
    let near=off.pixels.iter().zip(&on.pixels).enumerate().filter(|(i,(a,b))| {
        let x=*i%256;let y=*i/256;
        let floor_color=(a[0]-a[1]).abs()<0.001 && (a[1]-a[2]).abs()<0.001;
        floor_color && x.abs_diff(128)<80 && y.abs_diff(72)<64 && a[0]-b[0]>0.015
    }).count();
    eprintln!("AO nearby visible receiver darkened pixels: {near}");
    assert!(near>20,"AO must affect the receiving surface outside the foreground cube");
    let far=off.pixels.iter().zip(&on.pixels).enumerate().filter(|(i,(a,b))| {
        let x=*i%256; x.abs_diff(128)>105 && (a[0]-b[0]).abs()>0.005
    }).count();
    eprintln!("AO far-field changed pixels: {far}");
    assert_eq!(far,0,"AO must not globally self-shadow an unobstructed receiver");
    // Radius reduction excludes non-contact geometry consistently, then
    // direct-light and shadow switches remain untouched.
    d.composition_mut().render_engine.final_render.ao_radius=1;
    let narrow=draw(&d);
    let narrow_count=off.pixels.iter().zip(&narrow.pixels).filter(|(a,b)|a[0]-b[0]>0.015).count();
    assert!(narrow_count<near,"finite radius should not globally darken surface");
    d.composition_mut().render_engine.final_render.ao_radius=80;
    let reopened:aetherflow_headless::document::Document=serde_json::from_slice(&serde_json::to_vec(&d).unwrap()).unwrap();
    reopened.validate().unwrap();
    assert_eq!(draw(&reopened).pixels,on.pixels);
    let mut session=Session::new(reopened).unwrap();
    let mut disabled=d.clone();disabled.composition_mut().render_engine.final_render.geometry_ao=false;
    session.apply(session.revision(),&[Command::ReplaceDocument{document:disabled}]).unwrap();
    assert_eq!(draw(&session.snapshot().document).pixels,off.pixels);
    session.undo(session.revision()).unwrap();
    assert_eq!(draw(&session.snapshot().document).pixels,on.pixels);
    let preview=render::at_time_gpu_preview_cancelable(&d,Time::new(0,1).unwrap(),1,&||false).unwrap().readback_image().unwrap();
    // Preview direct master differs because defaults retain true; no lights
    // exist and ambient-only source has zero direct energy.
    assert_eq!(preview.pixels,off.pixels);
    if let Some(dir)=std::env::var_os("AF_AO_PROOF_DIR") {
        let dir=std::path::PathBuf::from(dir);
        std::fs::write(dir.join("Geometry-AO-Off.png"),render::png_bytes(&off).unwrap()).unwrap();
        std::fs::write(dir.join("Geometry-AO-On.png"),render::png_bytes(&on).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "requires native GPU"]
fn sharp_scene_reflection_sees_offscreen_real_geometry_and_is_independent() {
    use aetherflow_headless::{editor,lighting,primitives};
    let mut doc=editor::blank();
    let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let (d,mirror)=primitives::add(&doc,"cube").unwrap();
    let (mut d,target)=primitives::add(&d,"cube").unwrap();
    for (id,position,scale) in [(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])] {
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
        let t=l.object_transform.as_mut().unwrap();t.position=position;t.rotation=[0.;3];t.scale=scale;
    }
    let light=lighting::Light{ambient:0.55,intensity:0.,fill:None,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{
        enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,
        roughness:0.04,..Default::default()
    },light.clone()).unwrap();
    lighting::set(&mut d,&target,lighting::Surface{
        enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,
        roughness:0.8,emission:0.4,..Default::default()
    },light).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    let q=&mut d.composition_mut().render_engine;
    q.preview.environment_reflections=false;q.final_render.environment_reflections=false;
    q.final_render.direct_shadows=false;q.final_render.direct_lights=false;
    let time=Time::new(0,1).unwrap();
    let draw=|d:&aetherflow_headless::document::Document|render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();
    let red_centroid=|im:&render::Image| {
        let (mut count,mut sx,mut sy)=(0usize,0usize,0usize);
        for (i,p) in im.pixels.iter().enumerate(){
            if p[0]-p[1]>0.07 && p[0]-p[2]>0.07 {count+=1;sx+=i%256;sy+=i/256;}
        }
        (count,sx as f64/count.max(1) as f64,sy as f64/count.max(1) as f64)
    };
    let off=draw(&d);
    assert_eq!(red_centroid(&off).0,0,"fixture secondary object must be off-camera");
    d.composition_mut().render_engine.final_render.scene_reflections=true;
    let visibility_capture=aetherflow_headless::profile_capture::begin();
    let on=draw(&d);
    let visibility=visibility_capture.finish_report();
    assert!(visibility.counters.iter().any(|c|c.label=="3D offscreen raster records skipped"&&c.sum>0));
    assert!(visibility.counters.iter().any(|c|c.label=="3D reflection and refraction faces"&&c.sum>=24));

    let a=red_centroid(&on);
    eprintln!("Reflected off-screen object pixels={}, centroid=({:.1},{:.1})",a.0,a.1,a.2);
    assert!(a.0>50 && a.1>160. && a.1<250.,"mirror must see actual off-camera object");
    // Same real off-camera geometry converted to Holdout must disappear
    // from secondary transport as if hidden, while direct geometry remains
    // unchanged. Its old non-holdout image is the positive reflection proof.
    let mut holdout=d.clone();
    let light=lighting::light(&holdout);
    lighting::set(&mut holdout,&target,lighting::Surface{model:lighting::Model::Holdout,..Default::default()},light).unwrap();
    let capture=aetherflow_headless::profile_capture::begin();
    let holdout_image=draw(&holdout);let report=capture.finish_report();
    assert_eq!(red_centroid(&holdout_image).0,0);
    assert_eq!(holdout_image.pixels,off.pixels,"a Holdout does not enter the reflection ray scene");
    assert!(report.counters.iter().any(|c|c.label=="3D reflection and refraction faces"&&c.sum==12));

    assert!(off.pixels.iter().zip(&on.pixels).all(|(a,b)|a[3]==b[3]));
    let c=d.composition();
    let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|l.id==*id)).collect();
    let mut cpu=vec![[0.;4]; c.width as usize*c.height as usize];
    scene3d::composite_cpu(&d,&layers,time,&mut cpu,0).unwrap();
    let max=on.pixels.iter().flatten().zip(cpu.iter().flatten()).map(|(x,y)|(x-y).abs()).fold(0_f32,f32::max);
    eprintln!("Single-bounce CPU oracle max delta {max}");
    assert!(max<3e-6);
    let mut moved=d.clone();
    moved.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().position[1]+=48.;
    let moved_image=draw(&moved);
    let b=red_centroid(&moved_image);
    assert!(b.0>50 && (b.2-a.2).abs()>20.,"reflection tracks a moved actual object");
    moved.composition_mut().render_engine.final_render.scene_reflections=false;
    assert_eq!(draw(&moved).pixels,off.pixels,"off-screen movement cannot alter disabled reflection");
    let preview=render::at_time_gpu_preview_cancelable(&d,time,1,&||false).unwrap().readback_image().unwrap();
    assert_eq!(preview.pixels,off.pixels);
    let reopened:aetherflow_headless::document::Document=serde_json::from_slice(&serde_json::to_vec(&d).unwrap()).unwrap();
    assert_eq!(draw(&reopened).pixels,on.pixels);
    let mut session=Session::new(reopened).unwrap();
    session.apply(session.revision(),&[Command::ReplaceDocument{document:moved}]).unwrap();
    assert_eq!(draw(&session.snapshot().document).pixels,off.pixels);
    session.undo(session.revision()).unwrap();
    assert_eq!(draw(&session.snapshot().document).pixels,on.pixels);
    if let Some(dir)=std::env::var_os("AF_REFLECTION_PROOF_DIR") {
        let dir=std::path::PathBuf::from(dir);
        for (name,image) in [("Scene-Reflection-Off.png",off),("Scene-Reflection-On.png",on),("Scene-Reflection-Moved.png",moved_image)] {
            std::fs::write(dir.join(name),render::png_bytes(&image).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "requires native GPU"]
fn scene_reflection_uses_actual_opaque_rgb_mesh_uv_not_flat_material_color() {
    use aetherflow_headless::{editor,lighting,media,primitives};
    let root=std::env::temp_dir().join(format!("afs-reflected-uv-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let mut doc=editor::blank();
    let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let (d,mirror)=primitives::add(&doc,"cube").unwrap();
    let (mut d,target)=primitives::add(&d,"cube").unwrap();
    let source=d.composition().layers.iter().find(|l|l.id==target).unwrap().source.clone().unwrap();
    let mesh=std::fs::canonicalize("examples/mesh-texture/quad.obj").unwrap();
    let item=media::import(&mesh,&root,source.clone()).unwrap();
    *d.assets.iter_mut().find(|a|a.id==source).unwrap()=item;
    let texture=root.join("Texture.png");
    image::RgbImage::from_fn(8,8,|x,y|if x<4 {image::Rgb([200,29+y as u8*5,40])}else{image::Rgb([20,180,220-y as u8*5])}).save(&texture).unwrap();
    d.assets.push(media::import(&texture,&root,"reflection-uv-rgb".into()).unwrap());
    editor::feature(&mut d,"media-sources.v1");
    for (id,position,scale) in [(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.5;3])] {
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
        let t=l.object_transform.as_mut().unwrap();t.position=position;t.rotation=[0.;3];t.scale=scale;
    }
    let light=lighting::Light{ambient:0.8,intensity:0.,fill:None,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],
        model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,&target,lighting::Surface{enabled:true,color:[1.;3],
        texture:Some("reflection-uv-rgb".into()),roughness:0.8,emission:0.3,..Default::default()},light).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    d.composition_mut().render_engine.final_render.environment_reflections=false;
    let time=Time::new(0,1).unwrap();
    let draw=|d:&aetherflow_headless::document::Document|render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();
    let colors=|im:&render::Image|{
        let r=im.pixels.iter().filter(|p|p[0]-p[2]>0.1).count();
        let c=im.pixels.iter().filter(|p|p[2]-p[0]>0.1).count();
        (r,c)
    };
    let off=draw(&d);
    assert_eq!(colors(&off),(0,0),"offscreen textured mesh must not appear directly");
    d.composition_mut().render_engine.final_render.scene_reflections=true;
    let on=draw(&d);
    let (red,cyan)=colors(&on);
    eprintln!("Actual RGB UV reflection red={red} cyan={cyan}");
    assert!(red>30 && cyan>30,"mirror must retain actual two-color texture, not flat secondary material");
    assert!(off.pixels.iter().zip(&on.pixels).all(|(a,b)|a[3]==b[3]));
    let c=d.composition();
    let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|l.id==*id)).collect();
    let mut cpu=vec![[0.;4]; c.width as usize*c.height as usize];
    scene3d::composite_cpu(&d,&layers,time,&mut cpu,0).unwrap();
    let max=on.pixels.iter().flatten().zip(cpu.iter().flatten()).map(|(x,y)|(x-y).abs()).fold(0_f32,f32::max);
    eprintln!("Textured reflection CPU oracle max delta {max}");
    assert!(max<0.0001);
    // The texture coordinates themselves, not a flat proxy, follow
    // artist UV rotation in the secondary intersection.
    let mut rotated=d.clone();
    let mut material=lighting::surface(&rotated,&target).unwrap();
    material.mapping.rotation_degrees=90.;
    let light=lighting::light(&rotated);
    lighting::set(&mut rotated,&target,material,light).unwrap();
    let rotated_image=draw(&rotated);
    assert_ne!(rotated_image.pixels,on.pixels);
    let (rr,rc)=colors(&rotated_image);
    assert!(rr>30 && rc>30);
    // Real GGX rays: roughness controls angular spread across the mirror.
    // Compare the identical scene and actual texture with 32 deterministic
    // final samples, not a screen-space blur of the polished frame.
    let mut rough=d.clone();
    let mut material=lighting::surface(&rough,&mirror).unwrap();
    material.roughness=0.42;
    let light=lighting::light(&rough);
    lighting::set(&mut rough,&mirror,material,light).unwrap();
    rough.composition_mut().render_engine.final_render.reflection_samples=32;
    let rough_image=draw(&rough);
    let chroma=|p:&[f32;4]|(p[0]-p[2]).abs();
    let spread=on.pixels.iter().zip(&rough_image.pixels).filter(|(a,b)|chroma(a)<0.005 && chroma(b)>0.015).count();
    let peak_sharp=on.pixels.iter().map(chroma).fold(0_f32,f32::max);
    let peak_rough=rough_image.pixels.iter().map(chroma).fold(0_f32,f32::max);
    eprintln!("GGX rough spread={spread}, polished peak={peak_sharp}, rough peak={peak_rough}");
    assert!(spread>100 && peak_rough<peak_sharp*0.9);
    assert!(on.pixels.iter().zip(&rough_image.pixels).all(|(a,b)|a[3]==b[3]));
    // Same independent world-space CPU transport and sample sequence.
    let c=rough.composition();
    let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|l.id==*id)).collect();
    let mut rough_cpu=vec![[0.;4]; c.width as usize*c.height as usize];
    scene3d::composite_cpu(&rough,&layers,time,&mut rough_cpu,0).unwrap();
    let mut max=0_f32;let mut total=0_f64;
    for (a,b) in rough_image.pixels.iter().flatten().zip(rough_cpu.iter().flatten()){
        let delta=(a-b).abs();max=max.max(delta);total+=delta as f64;
    }
    let mean=total/(rough_cpu.len()*4) as f64;
    eprintln!("GGX sampled CPU oracle max {max}, mean {mean}");
    assert!(mean<0.0002 && max<0.08);
    // Distinct real sample counts for preview/final quality, not aliases.
    rough.composition_mut().render_engine.preview.scene_reflections=true;
    rough.composition_mut().render_engine.preview.reflection_samples=4;
    let preview4=render::at_time_gpu_preview_cancelable(&rough,time,1,&||false).unwrap().readback_image().unwrap();
    assert_ne!(preview4.pixels,rough_image.pixels);
    assert_eq!(draw(&rough).pixels,rough_image.pixels);
    rough.composition_mut().render_engine.preview.reflection_samples=32;
    let preview32=render::at_time_gpu_preview_cancelable(&rough,time,1,&||false).unwrap().readback_image().unwrap();
    assert_eq!(preview32.pixels,rough_image.pixels);
    let mut high=rough.clone();
    high.composition_mut().render_engine.final_render.reflection_samples=256;
    let high_image=draw(&high);
    let grain=|image:&render::Image|image.pixels.chunks_exact(256)
        .flat_map(|row|row.windows(2)).map(|pair|(chroma(&pair[0])-chroma(&pair[1])).abs() as f64).sum::<f64>();
    let grain32=grain(&rough_image);let grain256=grain(&high_image);
    eprintln!("Glossy adjacent-pixel chroma variance proxy 32-ray {grain32}, 256-ray {grain256}");
    assert!(grain256<grain32*0.8);
    // Lower-cost rough-specular-only guided filter vs raw 8/32/256 rays.
    // The test scene has a genuinely traced off-camera textured reflector;
    // no direct source pixels can confuse the specular energy measurement.
    let mut low=rough.clone();
    low.composition_mut().render_engine.final_render.reflection_samples=8;
    let start=std::time::Instant::now();
    let raw8=draw(&low);
    let raw8_ms=start.elapsed().as_secs_f64()*1000.;
    low.composition_mut().render_engine.final_render.reflection_denoise=true;
    let start=std::time::Instant::now();
    let filtered8=draw(&low);
    let filtered8_ms=start.elapsed().as_secs_f64()*1000.;
    let (raw8_grain,filtered8_grain)=(grain(&raw8),grain(&filtered8));
    let error=|im:&render::Image|im.pixels.iter().zip(&high_image.pixels).flat_map(|(a,b)|a.iter().zip(b)).map(|(x,y)|(x-y).abs() as f64).sum::<f64>();
    let energy=|im:&render::Image|im.pixels.iter().map(|p|p[0] as f64+p[1] as f64+p[2] as f64).sum::<f64>();
    let raw_energy=energy(&raw8);let filtered_energy=energy(&filtered8);let reference_energy=energy(&high_image);
    eprintln!("Reflection denoise: 8 raw grain {raw8_grain}, 8 guided {filtered8_grain}, 32 raw {grain32}, 256 raw {grain256}; errors {} -> {}; energy {raw_energy} -> {filtered_energy}, reference {reference_energy}; times {raw8_ms:.2} -> {filtered8_ms:.2} ms",
        error(&raw8),error(&filtered8));
    assert!(filtered8_grain<raw8_grain*0.6 && filtered8_grain<grain32);
    assert!(error(&filtered8)<error(&raw8)*0.8);
    assert!((filtered_energy-reference_energy).abs()/reference_energy<0.12,"guided filter must retain reflected energy");
    assert!(raw8.pixels.iter().zip(&filtered8.pixels).all(|(a,b)|a[3]==b[3]));
    let mut sharp_denoise=d.clone();sharp_denoise.composition_mut().render_engine.final_render.reflection_denoise=true;
    assert_eq!(draw(&sharp_denoise).pixels,on.pixels,"sharp receiver must remain unfiltered");
    sharp_denoise.composition_mut().render_engine.final_render.scene_reflections=false;
    assert_eq!(draw(&sharp_denoise).pixels,off.pixels,"disabled scene reflections must remain exact");
    let mut dielectric=d.clone();
    let mut material=lighting::surface(&dielectric,&mirror).unwrap();
    material.metallic=0.;material.ior=1.5;
    let light=lighting::light(&dielectric);
    lighting::set(&mut dielectric,&mirror,material.clone(),light.clone()).unwrap();
    let dielectric_image=draw(&dielectric);
    material.ior=2.0;
    lighting::set(&mut dielectric,&mirror,material,light).unwrap();
    let high_ior=draw(&dielectric);
    let peak_dielectric=dielectric_image.pixels.iter().map(chroma).fold(0_f32,f32::max);
    let peak_high_ior=high_ior.pixels.iter().map(chroma).fold(0_f32,f32::max);
    eprintln!("Dielectric IOR1.5 peak {peak_dielectric}, IOR2 peak {peak_high_ior}, polished metal {peak_sharp}");
    assert!(peak_high_ior>peak_dielectric*1.6 && peak_sharp>peak_high_ior*2.);
    // Roughness map participates in the very same traced lobe; it is not
    // discarded in favor of a separate reflection blur control.
    let roughness=root.join("Roughness.png");
    image::RgbImage::from_pixel(8,8,image::Rgb([164;3])).save(&roughness).unwrap();
    rough.assets.push(media::import(&roughness,&root,"roughness-reflection-map".into()).unwrap());
    let mut material=lighting::surface(&rough,&mirror).unwrap();
    material.roughness=0.04;material.maps.roughness=Some("roughness-reflection-map".into());
    let light=lighting::light(&rough);
    lighting::set(&mut rough,&mirror,material,light).unwrap();
    let mapped=draw(&rough);
    let mapped_spread=on.pixels.iter().zip(&mapped.pixels).filter(|(a,b)|chroma(a)<0.005 && chroma(b)>0.015).count();
    eprintln!("Mapped roughness spread {mapped_spread}");
    assert!(mapped_spread>100);
    // Receiver normal map changes real reflected ray direction; a metallic
    // map changes Fresnel/diffuse balance rather than only direct-light look.
    let mut normal=d.clone();
    let normal_path=root.join("Normal.png");
    image::RgbImage::from_pixel(8,8,image::Rgb([137,128,255])).save(&normal_path).unwrap();
    normal.assets.push(media::import(&normal_path,&root,"normal-reflection-map".into()).unwrap());
    let mut material=lighting::surface(&normal,&mirror).unwrap();
    material.maps.normal=Some("normal-reflection-map".into());
    let light=lighting::light(&normal);
    lighting::set(&mut normal,&mirror,material,light).unwrap();
    let normal_image=draw(&normal);
    let centroid=|im:&render::Image|{
        let mut count=0_usize;let mut x=0_usize;let mut y=0_usize;
        for (i,p) in im.pixels.iter().enumerate(){if chroma(p)>0.075 {count+=1;x+=i%256;y+=i/256;}}
        (count,x as f64/count.max(1) as f64,y as f64/count.max(1) as f64)
    };
    let n0=centroid(&on);let n1=centroid(&normal_image);
    eprintln!("Mapped normal moves reflected centroid {n0:?} -> {n1:?}");
    assert!(n1.0>100 && ((n1.1-n0.1).abs()+(n1.2-n0.2).abs())>5.);
    let mut metalmap=d.clone();
    let metallic_path=root.join("Metallic.png");
    image::RgbImage::from_pixel(8,8,image::Rgb([0;3])).save(&metallic_path).unwrap();
    metalmap.assets.push(media::import(&metallic_path,&root,"metallic-reflection-map".into()).unwrap());
    let mut material=lighting::surface(&metalmap,&mirror).unwrap();
    material.maps.metallic=Some("metallic-reflection-map".into());
    let light=lighting::light(&metalmap);
    lighting::set(&mut metalmap,&mirror,material,light).unwrap();
    let metalmap_image=draw(&metalmap);
    let mapped_metal_peak=metalmap_image.pixels.iter().map(chroma).fold(0_f32,f32::max);
    eprintln!("Metallic map zero peak {mapped_metal_peak}, metal scalar peak {peak_sharp}");
    assert!(mapped_metal_peak<peak_sharp*0.15);
    if let Some(dir)=std::env::var_os("AF_REFLECTION_PROOF_DIR") {
        let dir=std::path::PathBuf::from(dir);
        for (name,image) in [("Textured-Reflection-Off.png",off),("Textured-Reflection-On.png",on),
            ("Textured-Reflection-UV-Rotated.png",rotated_image),("PBR-Reflection-Rough.png",rough_image),
            ("PBR-Reflection-Dielectric.png",dielectric_image),("PBR-Reflection-High-IOR.png",high_ior),
            ("PBR-Reflection-Mapped-Roughness.png",mapped),("PBR-Reflection-Rough-256.png",high_image),
            ("PBR-Reflection-Rough-Preview4.png",preview4),("PBR-Reflection-Rough-8-Raw.png",raw8),
            ("PBR-Reflection-Rough-8-Guided.png",filtered8),("PBR-Reflection-Mapped-Normal.png",normal_image),
            ("PBR-Reflection-Mapped-Metallic.png",metalmap_image)] {
            std::fs::write(dir.join(name),render::png_bytes(&image).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "requires native GPU: actual closed medium with entry/exit ray interfaces"]
fn closed_dielectric_refracts_real_textured_geometry_and_independent_toggles() {
    use aetherflow_headless::{editor,lighting,media,primitives};
    let root=std::env::temp_dir().join(format!("afs-dielectric-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let mut doc=editor::blank();
    let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let (d,target)=primitives::add(&doc,"cube").unwrap();
    let (mut d,glass)=primitives::add(&d,"cube").unwrap();
    let source=d.composition().layers.iter().find(|l|l.id==target).unwrap().source.clone().unwrap();
    let mesh=std::fs::canonicalize("examples/mesh-texture/quad.obj").unwrap();
    *d.assets.iter_mut().find(|a|a.id==source).unwrap()=media::import(&mesh,&root,source.clone()).unwrap();
    let texture=root.join("Texture.png");
    image::RgbImage::from_fn(64,64,|x,y|if ((x/8)+(y/12))%2==0 {image::Rgb([230,48,35])}else{image::Rgb([12,169,228])}).save(&texture).unwrap();
    d.assets.push(media::import(&texture,&root,"dielectric-rgb".into()).unwrap());
    editor::feature(&mut d,"media-sources.v1");
    for (id,position,scale,rotation) in [(&target,[128.,72.,-60.],[3.,3.,0.1],[0.;3]),(&glass,[128.,72.,100.],[0.80,0.85,0.45],[0.,32.,0.])] {
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();let t=l.object_transform.as_mut().unwrap();
        t.position=position;t.scale=scale;t.rotation=rotation;
    }
    let light=lighting::Light{ambient:0.9,intensity:0.,fill:None,..Default::default()};
    lighting::set(&mut d,&target,lighting::Surface{color:[1.;3],texture:Some("dielectric-rgb".into()),roughness:0.8,emission:0.2,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,&glass,lighting::Surface{color:[0.85;3],model:lighting::Model::MetallicRoughness,transmission:1.,ior:1.5,roughness:0.04,..Default::default()},light).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    for q in [&mut d.composition_mut().render_engine.final_render]{q.background_transmission=false;q.environment_reflections=false;q.scene_reflections=false;}
    d.composition_mut().render_engine.preview=d.composition().render_engine.final_render;
    let time=Time::new(0,1).unwrap();
    let draw=|d:&aetherflow_headless::document::Document| {
        gpu_scene::take_used();
        let image=render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();
        assert!(gpu_scene::take_used());image
    };
    let off=draw(&d);
    d.composition_mut().render_engine.final_render.scene_refraction=true;
    let on=draw(&d);
    let roi=|im:&render::Image| (40..104).flat_map(|y|(90..166).map(move |x|im.pixels[y*256+x])).collect::<Vec<_>>();
    let red=|p:&[f32;4]|p[0]-p[2]>0.1;
    let cyan=|p:&[f32;4]|p[2]-p[0]>0.1;
    let a=roi(&off);let b=roi(&on);
    eprintln!("Dielectric ROI off red/cyan {}/{}; on red/cyan {}/{}",a.iter().filter(|p|red(p)).count(),a.iter().filter(|p|cyan(p)).count(),b.iter().filter(|p|red(p)).count(),b.iter().filter(|p|cyan(p)).count());
    assert!(b.iter().filter(|p|red(p)).count()>a.iter().filter(|p|red(p)).count()+100);
    assert!(b.iter().filter(|p|cyan(p)).count()>a.iter().filter(|p|cyan(p)).count()+100);
    assert!(off.pixels.iter().zip(&on.pixels).all(|(a,b)|a[3]==b[3]));
    let mut ior=d.clone();let mut surface=lighting::surface(&ior,&glass).unwrap();
    surface.ior=1.0;let light=lighting::light(&ior);
    lighting::set(&mut ior,&glass,surface,light).unwrap();
    let neutral=draw(&ior);
    let changed=roi(&neutral).iter().zip(&b).filter(|(a,b)|(a[0]-b[0]).abs()+(a[2]-b[2]).abs()>0.12).count();
    eprintln!("Actual IOR dependent changed pixels in ROI={changed}");assert!(changed>100);
    let c=d.composition();let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|l.id==*id)).collect();
    let mut cpu=vec![[0.;4];c.width as usize*c.height as usize];
    scene3d::composite_cpu(&d,&layers,time,&mut cpu,0).unwrap();
    let mut max=0_f32;let mut total=0_f64;
    for (a,b) in on.pixels.iter().flatten().zip(cpu.iter().flatten()){let delta=(a-b).abs();max=max.max(delta);total+=delta as f64;}
    let mean=total/(cpu.len()*4) as f64;eprintln!("Dielectric CPU oracle max={max}, mean={mean}");
    if let Some(dir)=std::env::var_os("AF_REFLECTION_PROOF_DIR") {
        let dir=std::path::PathBuf::from(dir);
        for (label,image) in [("Closed-Dielectric-Off.png",&off),("Closed-Dielectric-IOR15.png",&on),("Closed-Dielectric-IOR10.png",&neutral)] {
            std::fs::write(dir.join(label),render::png_bytes(image).unwrap()).unwrap();
        }
    }
    assert!(mean<0.001 && max<0.15);
    assert_eq!(render::at_time_gpu_preview_cancelable(&d,time,1,&||false).unwrap().readback_image().unwrap().pixels,off.pixels);
    let reopened:aetherflow_headless::document::Document=serde_json::from_slice(&serde_json::to_vec(&d).unwrap()).unwrap();
    assert_eq!(draw(&reopened).pixels,on.pixels);
    let mut session=Session::new(reopened).unwrap();
    let mut switched=d.clone();switched.composition_mut().render_engine.final_render.scene_refraction=false;
    session.apply(session.revision(),&[Command::ReplaceDocument{document:switched}]).unwrap();
    assert_eq!(draw(&session.snapshot().document).pixels,off.pixels);
    session.undo(session.revision()).unwrap();assert_eq!(draw(&session.snapshot().document).pixels,on.pixels);
    // Scratch normal data directly changes the camera rays at both medium
    // boundaries, not a post-image overlay. At transmission=1 the local
    // surface shading is not mixed in, so a change proves traced radiance.
    let scratch_path=root.join("Glass-scratch-normal.png");
    image::RgbImage::from_fn(64,64,|x,y|{
        let line=(x+2*y)%23;
        if line==0 {image::Rgb([175,116,246])}else if line==1 {image::Rgb([81,139,244])}else{image::Rgb([128,128,255])}
    }).save(&scratch_path).unwrap();
    let rough_path=root.join("Glass-local-roughness.png");
    image::RgbImage::from_fn(64,64,|x,y|image::Rgb([if (x+2*y)%23<2 {160}else{21};3])).save(&rough_path).unwrap();
    let mut scratch=d.clone();
    scratch.assets.push(media::import(&scratch_path,&root,"scratch-normal".into()).unwrap());
    scratch.assets.push(media::import(&rough_path,&root,"scratch-roughness".into()).unwrap());
    let mut material=lighting::surface(&scratch,&glass).unwrap();
    material.maps.normal=Some("scratch-normal".into());material.maps.roughness=Some("scratch-roughness".into());
    let light=lighting::light(&scratch);lighting::set(&mut scratch,&glass,material,light).unwrap();
    let mapped=draw(&scratch);
    let mapped_roi=roi(&mapped);
    let diff=mapped_roi.iter().zip(&b).filter(|(a,b)|(a[0]-b[0]).abs()+(a[2]-b[2]).abs()>0.08).count();
    eprintln!("Scratch mapped dielectric changed {diff} ROI pixels, red/cyan {}/{}",mapped_roi.iter().filter(|p|red(p)).count(),mapped_roi.iter().filter(|p|cyan(p)).count());
    assert!(diff>100 && mapped_roi.iter().filter(|p|red(p)).count()>100 && mapped_roi.iter().filter(|p|cyan(p)).count()>100);
    assert!(mapped.pixels.iter().zip(&on.pixels).all(|(a,b)|a[3]==b[3]));
    let c=scratch.composition();let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|l.id==*id)).collect();
    let mut cpu=vec![[0.;4];c.width as usize*c.height as usize];
    scene3d::composite_cpu(&scratch,&layers,time,&mut cpu,0).unwrap();
    let mean=mapped.pixels.iter().flatten().zip(cpu.iter().flatten()).map(|(a,b)|(a-b).abs() as f64).sum::<f64>()/(cpu.len()*4) as f64;
    eprintln!("Mapped dielectric CPU oracle mean={mean}");assert!(mean<0.0015);
    let mut disabled=scratch.clone();disabled.composition_mut().render_engine.final_render.scene_refraction=false;
    let map_off=draw(&disabled);
    assert!(roi(&map_off).iter().filter(|p|red(p)||cyan(p)).count()<100,"mapped glass must still depend on real traced route");
    let reopened:aetherflow_headless::document::Document=serde_json::from_slice(&serde_json::to_vec(&scratch).unwrap()).unwrap();
    assert_eq!(draw(&reopened).pixels,mapped.pixels);
    if let Some(dir)=std::env::var_os("AF_REFLECTION_PROOF_DIR") {
        let dir=std::path::PathBuf::from(dir);
        std::fs::write(dir.join("Closed-Dielectric-Scratch-Mapped.png"),render::png_bytes(&mapped).unwrap()).unwrap();
        std::fs::write(dir.join("Closed-Dielectric-Scratch-Refraction-Off.png"),render::png_bytes(&map_off).unwrap()).unwrap();
    }
    // The same editable medium may be a low-tessellation sphere. Smooth
    // authored corner normals must reach its actual second interface.
    let mut sphere=d.clone();let id=sphere.composition().layers.iter().find(|l|l.id==glass).unwrap().source.clone().unwrap();
    let primitive=sphere.assets.iter_mut().find(|a|a.id==id).unwrap().primitive.as_mut().unwrap();
    primitive.kind="sphere".into();primitive.segments=32;
    let mut surface=lighting::surface(&sphere,&glass).unwrap();surface.smooth=false;
    let light=lighting::light(&sphere);lighting::set(&mut sphere,&glass,surface.clone(),light.clone()).unwrap();
    let faceted=draw(&sphere);
    surface.smooth=true;lighting::set(&mut sphere,&glass,surface,light).unwrap();
    let smooth=draw(&sphere);
    assert!(smooth.pixels.iter().zip(&faceted.pixels).all(|(a,b)|a[3]==b[3]));
    let diff=smooth.pixels.iter().zip(&faceted.pixels).filter(|(a,b)|(a[0]-b[0]).abs()+(a[2]-b[2]).abs()>0.04).count();
    eprintln!("Smooth dielectric interfaces changed {diff} pixels");assert!(diff>100);
    let c=sphere.composition();let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|l.id==*id)).collect();
    let mut cpu=vec![[0.;4];c.width as usize*c.height as usize];
    scene3d::composite_cpu(&sphere,&layers,time,&mut cpu,0).unwrap();
    let mean=smooth.pixels.iter().flatten().zip(cpu.iter().flatten()).map(|(a,b)|(a-b).abs() as f64).sum::<f64>()/(cpu.len()*4) as f64;
    eprintln!("Smooth dielectric CPU oracle mean={mean}");
    assert!(mean<0.0015,"smooth medium transport must agree with CPU");
    if let Some(dir)=std::env::var_os("AF_REFLECTION_PROOF_DIR") {
        let dir=std::path::PathBuf::from(dir);
        std::fs::write(dir.join("Closed-Dielectric-Sphere-Faceted.png"),render::png_bytes(&faceted).unwrap()).unwrap();
        std::fs::write(dir.join("Closed-Dielectric-Sphere-Smooth.png"),render::png_bytes(&smooth).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "native GPU: actual reduced 3D raster tile extent and mixed composition compatibility"]
fn adaptive_native_projection_tiles_camera_alpha_and_effect_fallback() {
    use aetherflow_headless::{editor,effects,lighting,primitives,profile_capture};
    aetherflow_headless::plugin_api::configure_external_effects(std::path::PathBuf::from(std::env::var_os("AETHERFLOW_EFFECTS_BUNDLE").expect("test effect bundle")),["studio.aetherflow.invert".to_string()].into()).unwrap();
    let mut doc=editor::blank();
    // Keep the existing native 2D background, add native sphere and camera.
    let (d,ball)=primitives::add(&doc,"sphere").unwrap();doc=d;
    let t=doc.composition_mut().layers.iter_mut().find(|l|l.id==ball).unwrap().object_transform.as_mut().unwrap();
    t.position=[320.,180.,80.];t.scale=[0.65;3];t.rotation=[0.;3];
    let light=lighting::light(&doc);
    lighting::set(&mut doc,&ball,lighting::Surface{color:[0.82,0.15,0.055],roughness:0.55,model:lighting::Model::MetallicRoughness,smooth:true,..Default::default()},light).unwrap();
    let (d,cam)=scene3d::create_camera(&doc).unwrap();doc=scene3d::activate_camera(&d,Some(&cam)).unwrap();
    // A translucent authored 2D overlay with a real native layer effect.
    let mut overlay=doc.composition().layers.iter().find(|l|!l.scene_3d && l.kind=="solid").unwrap().clone();
    overlay.id=editor::unique_layer_id(&doc);overlay.name="Adaptive translucent color overlay".into();
    overlay.source=None;overlay.position=[24.,24.];overlay.size=[104.,80.];overlay.opacity=0.55;overlay.color_linear=[0.14,0.65,0.25,1.];
    overlay.effects=vec![effects::new_effect("invert")];overlay.tracks.clear();editor::center_new_layer_anchor(&mut overlay);
    doc.composition_mut().layer_order.push(overlay.id.clone());doc.composition_mut().layers.push(overlay.clone());
    editor::feature(&mut doc,"transform-2d.v1");
    editor::feature(&mut doc,"color-effects.v1");
    doc.validate().unwrap();
    let time=Time::new(0,1).unwrap();
    let draw=|d:&aetherflow_headless::document::Document,q:u32|{
        let capture=profile_capture::begin();
        let image=render::at_time_gpu_preview_cancelable(d,time,q,&||false).unwrap().readback_image().unwrap();
        (image,capture.finish_report())
    };
    let stock=draw(&doc,4); // ordinary manual preview remains unchanged
    let mut work=doc.clone();render::request_cpu_projected_preview(&mut work);
    assert!(render::adaptive_native_3d_supported(&work));
    let (native,profile)=draw(&work,4);
    let count=|p:&profile_capture::CaptureReport,label:&str|p.counters.iter().find(|c|c.label==label).map(|c|c.sum).unwrap_or(0);
    let full_tiles=doc.composition().width.div_ceil(16)*doc.composition().height.div_ceil(16);
    let quarter_tiles=native.width.div_ceil(16)*native.height.div_ceil(16);
    eprintln!("Manual raster tiles {} vs actual adaptive native {} (output {}x{})",count(&stock.1,"3D raster tiles"),count(&profile,"3D raster tiles"),native.width,native.height);
    assert_eq!(count(&stock.1,"3D raster tiles"),full_tiles as u64);
    assert_eq!(count(&profile,"3D raster tiles"),quarter_tiles as u64);
    assert_eq!(count(&profile,"3D adaptive native reduced projection requests"),1);
    assert_eq!((native.width,native.height),(doc.composition().width.div_ceil(4),doc.composition().height.div_ceil(4)));
    // GPU ordered references now feed the real raster without diagnostic
    // readback. Constrained-cap tiles use the exact CPU list instead.
    let mut ordered=work.clone();render::request_ordered_gpu_bins_preview(&mut ordered,0);
    let (gpu_bins,bin_proof)=draw(&ordered,4);
    assert_eq!(count(&bin_proof,"3D diagnostic GPU ordered bins dispatched"),1);
    assert!(count(&bin_proof,"3D diagnostic GPU bin refs per tile")>1);
    assert!(count(&bin_proof,"3D GPU-only tile references omitted from CPU packet")>0);
    assert!(gpu_bins.pixels==native.pixels,"ordered native GPU bin raster must match existing exact proxy");
    let mut overflow=work.clone();render::request_ordered_gpu_bins_preview(&mut overflow,1);
    let (fallback_bins,overflow_proof)=draw(&overflow,4);
    assert_eq!(count(&overflow_proof,"3D diagnostic GPU ordered bins dispatched"),1);
    assert_eq!(count(&overflow_proof,"3D diagnostic GPU bin refs per tile"),1);
    assert_eq!(count(&overflow_proof,"3D GPU-only tile references omitted from CPU packet"),0);
    assert!(fallback_bins.pixels==native.pixels,"overflow must consume complete legacy tile references");
    // True Auto reuses immutable source faces, with a tiny per-layer
    // camera table. Camera motion must change pixels, not invalidate them.
    let mut auto=doc.clone();render::request_adaptive_native_viewport(&mut auto);
    gpu_scene::purge();
    let (cold,capture)=draw(&auto,4);
    assert!(count(&capture,"3D GPU projected raster source faces")>=128);
    let (warm,capture)=draw(&auto,4);assert!(cold.pixels==warm.pixels);
    assert!(count(&capture,"3D GPU static source faces reused")>=128);
    assert_eq!(count(&capture,"3D GPU per-layer camera parameter upload bytes"),96);
    auto.composition_mut().layers.iter_mut().find(|l|l.id==cam).unwrap().object_transform.as_mut().unwrap().position[0]+=30.;
    let (moved,capture)=draw(&auto,4);
    assert!(moved.pixels!=warm.pixels);
    assert!(count(&capture,"3D GPU static source faces reused")>=128);
    gpu_scene::purge();
    assert!(draw(&auto,4).0.pixels==moved.pixels);
    let mut surface=lighting::surface(&auto,&ball).unwrap();surface.color=[0.05,0.82,0.25];let light=lighting::light(&auto);
    lighting::set(&mut auto,&ball,surface,light).unwrap();
    let (changed,capture)=draw(&auto,4);
    assert!(changed.pixels!=moved.pixels);
    assert!(count(&capture,"3D GPU static face template cache miss")>=1);
    gpu_scene::purge();assert!(draw(&auto,4).0.pixels==changed.pixels);

    // A transient diagnostic must not silently change the authored final.
    let final_capture=profile_capture::begin();
    let diagnostic_final=render::at_time_gpu_cancelable(&ordered,time,&||false).unwrap().readback_image().unwrap();
    let final_profile=final_capture.finish_report();
    assert_eq!(count(&final_profile,"3D diagnostic GPU ordered bins dispatched"),0);
    assert!(diagnostic_final.pixels==render::at_time_gpu_cancelable(&doc,time,&||false).unwrap().readback_image().unwrap().pixels);
    let reference=stock.0;
    // Native quarter samples and a box average differ at triangle edges.
    // In the overlay interior and other flat regions they must agree.
    let x=12usize;let y=12usize;let i=y*native.width as usize+x;
    eprintln!("Mixed translucent overlay native {:?}, box reference {:?}",native.pixels[i],reference.pixels[i]);
    assert!(native.pixels[i].iter().zip(reference.pixels[i]).all(|(a,b)|(a-b).abs()<0.025));
    assert!(native.pixels.iter().zip(&reference.pixels).all(|(a,b)|(a[3]-b[3]).abs()<0.025));
    let mut transparent=work.clone();
    for l in &mut transparent.composition_mut().layers {if !l.scene_3d && l.id!=overlay.id {l.visible=false;}}
    let (alpha,_)=draw(&transparent,4);
    eprintln!("True proxy isolated overlay alpha={}, empty corner={}",alpha.pixels[i][3],alpha.pixels[0][3]);
    assert!((alpha.pixels[i][3]-0.55).abs()<0.001 && alpha.pixels[0][3]==0.);
    let mut moved=work.clone();
    moved.composition_mut().layers.iter_mut().find(|l|l.id==cam).unwrap().object_transform.as_mut().unwrap().position[0]+=40.;
    let (motion,_)=draw(&moved,4);
    assert!(motion.pixels.iter().zip(&native.pixels).filter(|(a,b)|(a[0]-b[0]).abs()>0.03).count()>100);
    let mut fallback=work.clone();editor::feature(&mut fallback,"adjustment-layers.v1");
    fallback.composition_mut().layers.iter_mut().find(|l|l.id==overlay.id).unwrap().kind="adjustment".into();
    assert!(!render::adaptive_native_3d_supported(&fallback));
    let (_,proof)=draw(&fallback,4);
    assert_eq!(count(&proof,"Adaptive full-render compatibility fallback"),1);
    assert_eq!(count(&proof,"3D raster tiles"),full_tiles as u64);
    let final_a=render::at_time_gpu_cancelable(&doc,time,&||false).unwrap().readback_image().unwrap();
    let final_b=render::at_time_gpu_cancelable(&work,time,&||false).unwrap().readback_image().unwrap();
    assert_eq!(final_a.pixels,final_b.pixels);
    if let Some(dir)=std::env::var_os("AF_ADAPTIVE_PROOF_DIR"){
        let dir=std::path::PathBuf::from(dir);
        for (name,image) in [("True-Proxy-Box-Reference.png",&reference),("True-Proxy-Native.png",&native),("True-Proxy-Camera-Moved.png",&motion)]{
            std::fs::write(dir.join(name),render::png_bytes(image).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "requires a native Metal or DX12 device"]
fn spotlight_dense_occlusion_matches_reference_and_pass_switches() {
    check_dense_shadows(Kind::Spot);
}

#[test]
#[ignore = "requires a native Metal or DX12 device"]
fn spotlight_primary_feather_and_reflected_panel_follow_aim() {check_primary_feather_and_reflected_panel_follow_aim(Kind::Spot);}
#[test]
#[ignore="requires native GPU"]
fn area_primary_rolloff_and_reflected_panel_follow_aim() {check_primary_feather_and_reflected_panel_follow_aim(Kind::Area);}
fn check_primary_feather_and_reflected_panel_follow_aim(kind:Kind) {
    use aetherflow_headless::{editor, lighting, primitives};
    let mut doc = editor::blank();
    let c = doc.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 256;
    c.height = 144;
    let (d, mirror) = primitives::add(&doc, "cube").unwrap();
    let (mut d, target) = primitives::add(&d, "cube").unwrap();
    for (id, position, scale) in [
        (&mirror, [128., 72., 0.], [3., 3., 0.01]),
        (&target, [245., 72., 200.], [0.25; 3]),
    ] {
        let l = d
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| &l.id == id)
            .unwrap();
        let t = l.object_transform.as_mut().unwrap();
        t.position = position;
        t.rotation = [0.; 3];
        t.scale = scale;
    }
    let dark = lighting::Light {
        ambient: 0.,
        intensity: 0.,
        fill: None,
        ..Default::default()
    };
    let diffuse = lighting::Surface {
        enabled: true,
        color: [0.6; 3],
        specular: 0.,
        ..Default::default()
    };
    lighting::set(&mut d, &mirror, diffuse.clone(), dark.clone()).unwrap();
    lighting::set(
        &mut d,
        &target,
        lighting::Surface {
            color: [0.82, 0.04, 0.02],
            ..diffuse
        },
        dark.clone(),
    )
    .unwrap();
    editor::feature(&mut d, "render-engine-properties.v1");
    let (mut d, id) = scene_lights::create(&d, kind).unwrap();
    let aim = |d: &mut aetherflow_headless::document::Document, x: f64, angle: f64| {
        let l = d
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        let t = l.object_transform.as_mut().unwrap();
        t.position = [x, 72., 100.];
        t.rotation = [0., angle, 0.];
        let s = l.light.as_mut().unwrap();
        if kind==Kind::Area {s.area_width=100.;s.area_height=100.;return;}
        s.distance = 100.;
        s.cone_angle = 60.;
        s.cone_feather = 50.;
    };
    let time = Time::new(0, 1).unwrap();
    let draw = |d: &aetherflow_headless::document::Document| {
        gpu_scene::take_used();
        let image = render::at_time_gpu_cancelable(d, time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert!(gpu_scene::take_used());
        image
    };
    aim(&mut d, 128., 0.);
    let image = draw(&d);
    spot_image(if kind==Kind::Area {"area-beam"}else{"beam"},&image);
    let red = |x: usize| image.pixels[72 * 256 + x][0];
    eprintln!("inside {} feather {} outside {}",red(128),red(170),red(205));
    if kind==Kind::Area {assert!(red(128)>red(170) && red(170)>red(205) && red(205)>0.01);} else {assert!(red(128) > 0.45 && red(170) > 0.04 && red(170) < red(128) * 0.8 && red(205) < 0.001);}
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
        dark,
    )
    .unwrap();
    aim(&mut d, 245., 180.);
    let q = &mut d.composition_mut().render_engine;
    q.final_render.environment_reflections = false;
    q.final_render.scene_reflections = true;
    q.preview = q.final_render;
    q.preview.direct_lights = false;
    let red_pixels = |im: &render::Image| im.pixels.iter().filter(|p| p[0] - p[1] > 0.07).count();
    let lit = draw(&d);
    spot_image(if kind==Kind::Area {"area-mirror-on"}else{"mirror-on"},&lit);
    eprintln!("reflected red pixels {}",red_pixels(&lit));
    assert!(red_pixels(&lit) > 50);
    let preview = render::at_time_gpu_preview_cancelable(&d, time, 1, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    spot_image(if kind==Kind::Area {"area-mirror-preview-off"}else{"mirror-preview-off"},&preview);
    assert_eq!(red_pixels(&preview), 0);
    assert_eq!(draw(&d).pixels, lit.pixels);
    aim(&mut d, 245., if kind==Kind::Area {0.}else{90.});
    assert_eq!(red_pixels(&draw(&d)), 0);
    aim(&mut d, 245., 180.);
    d.composition_mut()
        .render_engine
        .final_render
        .scene_reflections = false;
    assert_eq!(red_pixels(&draw(&d)), 0);
}

#[test]
#[ignore = "requires a native Metal or DX12 device"]
fn spotlight_shades_transmitted_panel_at_the_hit_position() {check_shades_transmitted_panel_at_the_hit_position(Kind::Spot);}
#[test]
#[ignore="requires native GPU"]
fn area_shades_transmitted_panel_at_the_hit_position() {check_shades_transmitted_panel_at_the_hit_position(Kind::Area);}
fn check_shades_transmitted_panel_at_the_hit_position(kind:Kind) {
    use aetherflow_headless::{editor, lighting, primitives};
    let mut doc = editor::blank();
    let c = doc.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 256;
    c.height = 144;
    let (d, target) = primitives::add(&doc, "cube").unwrap();
    let (mut d, glass) = primitives::add(&d, "cube").unwrap();
    for (id, z, scale) in [
        (&target, -60., [3., 3., 0.01]),
        (&glass, 100., [0.8, 0.85, 0.25]),
    ] {
        let l = d
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| &l.id == id)
            .unwrap();
        let t = l.object_transform.as_mut().unwrap();
        t.position = [128., 72., z];
        t.rotation = [0.; 3];
        t.scale = scale;
    }
    let dark = lighting::Light {
        ambient: 0.,
        intensity: 0.,
        fill: None,
        ..Default::default()
    };
    lighting::set(
        &mut d,
        &target,
        lighting::Surface {
            enabled: true,
            color: [0.7, 0.01, 0.01],
            specular: 0.,
            ..Default::default()
        },
        dark.clone(),
    )
    .unwrap();
    lighting::set(
        &mut d,
        &glass,
        lighting::Surface {
            enabled: true,
            color: [1.; 3],
            model: lighting::Model::MetallicRoughness,
            transmission: 1.,
            ior: 1.5,
            roughness: 0.04,
            ..Default::default()
        },
        dark,
    )
    .unwrap();
    editor::feature(&mut d, "render-engine-properties.v1");
    let (mut d, id) = scene_lights::create(&d, kind).unwrap();
    let q = &mut d.composition_mut().render_engine.final_render;
    q.scene_refraction = true;
    q.background_transmission = false;
    q.environment_reflections = false;
    let time = Time::new(0, 1).unwrap();
    let draw = |angle: f64| {
        let mut scene = d.clone();
        let l = scene
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        let t = l.object_transform.as_mut().unwrap();
        // The emitter is behind the glass front face but ahead of the red panel.
        t.position = [128., 72., 0.];
        t.rotation = [0., angle, 0.];
        l.light.as_mut().unwrap().distance = 60.;
        gpu_scene::take_used();
        let image = render::at_time_gpu_cancelable(&scene, time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert!(gpu_scene::take_used());
        spot_image(if angle==0. {if kind==Kind::Area {"area-glass-on"}else{"glass-on"}} else {if kind==Kind::Area {"area-glass-off"}else{"glass-off"}},&image);
        let p = image.pixels[72 * 256 + 128];
        eprintln!("glass angle {angle} center {p:?}");
        p[0] - p[1]
    };
    assert!(draw(0.) > 0.2);
    assert!(draw(if kind==Kind::Area {180.}else{90.}).abs() < 0.001);
}

fn spot_image(name: &str, image: &render::Image) {
    if let Some(dir) = std::env::var_os("AF_SPOT_IMAGES") {
        std::fs::write(
            std::path::PathBuf::from(dir).join(format!("{name}.png")),
            render::png_bytes(image).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "requires a native Metal or DX12 device"]
fn spotlight_animated_aim_moves_native_beam_and_roundtrips() {
    use aetherflow_headless::{editor, lighting, primitives};
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 256;
    c.height = 144;
    let (mut d, id) = primitives::add(&d, "cube").unwrap();
    let t = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap();
    t.position = [128., 72., 0.];
    t.scale = [3., 3., 0.01];
    t.rotation = [0.; 3];
    lighting::set(
        &mut d,
        &id,
        lighting::Surface {
            enabled: true,
            specular: 0.,
            color: [0.8; 3],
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
    let (mut d, id) = scene_lights::create(&d, Kind::Spot).unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    l.object_transform.as_mut().unwrap().position = [128., 72., 100.];
    let light = l.light.as_mut().unwrap();
    light.distance = 100.;
    light.cone_angle = 30.;
    light.cone_feather = 50.;
    let mut session = Session::new(d).unwrap();
    for (second, angle) in [(0, 25.), (1, -25.)] {
        let d = session.snapshot().document;
        let l = d.composition().layers.iter().find(|l| l.id == id).unwrap();
        session
            .apply(
                session.revision(),
                &[editor::property(
                    l,
                    "objectRotationY",
                    serde_json::json!(angle),
                    Time::new(second, 1).unwrap(),
                    true,
                )],
            )
            .unwrap();
    }
    let doc = session.snapshot().document;
    let reopened = storage::parse_project(&doc.serialize().unwrap()).unwrap();
    if let Some(dir) = std::env::var_os("AF_SPOT_IMAGES") {
        std::fs::write(
            std::path::PathBuf::from(dir).join("animated-aim.afp"),
            doc.serialize().unwrap(),
        )
        .unwrap();
    }
    for (step, expected) in [(0, 83.), (1, 128.), (2, 173.)] {
        let t = Time::new(step, 2).unwrap();
        gpu_scene::take_used();
        let image = render::at_time_gpu_cancelable(&doc, t, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert!(gpu_scene::take_used());
        let (mut weight, mut x) = (0., 0.);
        for (i, p) in image.pixels.iter().enumerate() {
            weight += p[0];
            x += p[0] * ((i % 256) as f32 + 0.5);
        }
        eprintln!("animated beam {step}/2 centroid {}", x / weight);
        assert!((x / weight - expected).abs() < 6.);
        spot_image(&format!("animated-{step}"), &image);
        let preview = render::at_time_gpu_preview_cancelable(&reopened, t, 1, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!(image.pixels, preview.pixels);
    }
}

#[test]
#[ignore = "requires a native Metal or DX12 device"]
fn spotlight_particle_and_volume_render_paths_refuse_unsupported_lights() {check_particle_and_volume_render_paths_refuse_unsupported_lights(Kind::Spot);}
#[test]
#[ignore="requires native GPU"]
fn area_particle_and_volume_render_paths_refuse_unsupported_lights() {check_particle_and_volume_render_paths_refuse_unsupported_lights(Kind::Area);}
fn check_particle_and_volume_render_paths_refuse_unsupported_lights(emitter_kind:Kind) {
    use aetherflow_headless::{editor, effects};
    for kind in ["particles3d", "density3d"] {
        let (mut d, _) = scene_lights::create(&editor::blank(), emitter_kind).unwrap();
        for flag in ["color-effects.v1", "image-effects.v1"] {
            editor::feature(&mut d, flag);
        }
        d.composition_mut()
            .layers
            .iter_mut()
            .find(|l| !l.scene_3d)
            .unwrap()
            .effects
            .push(effects::default_effect(kind));
        d.validate().unwrap();
        let t = Time::new(1, 2).unwrap();
        for result in [
            render::at_time_gpu_cancelable(&d, t, &|| false),
            render::at_time_gpu_preview_cancelable(&d, t, 1, &|| false),
        ] {
            let err = result
                .err()
                .expect("unsupported emitter must never render a substitute");
            eprintln!("{kind} {err:?}");
            assert_eq!(err.code, "GPU_UNSUPPORTED");
            assert!(err.message.contains(if emitter_kind==Kind::Area {"Area"}else{"Spotlight"}));
        }
    }
}

#[test]
#[ignore = "requires a native Metal or DX12 device"]
fn spotlight_slot_eight_updates_in_projected_preview_and_preserves_final() {
    use aetherflow_headless::{editor, lighting, primitives};
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 256;
    c.height = 144;
    let (mut d, id) = primitives::add(&d, "cube").unwrap();
    let t = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap();
    t.position = [128., 72., 0.];
    t.scale = [3., 3., 0.01];
    t.rotation = [0.; 3];
    lighting::set(
        &mut d,
        &id,
        lighting::Surface {
            enabled: true,
            specular: 0.,
            color: [0.8; 3],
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
    for i in 0..7 {
        let kind = if i % 2 == 0 {
            Kind::Point
        } else {
            Kind::Directional
        };
        let (mut next, id) = scene_lights::create(&d, kind).unwrap();
        let light = next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .light
            .as_mut()
            .unwrap();
        light.color = [0., 0., 1.];
        light.intensity = 0.02;
        d = next;
    }
    let (mut d, id) = scene_lights::create(&d, Kind::Spot).unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    l.object_transform.as_mut().unwrap().position = [128., 72., 100.];
    let light = l.light.as_mut().unwrap();
    light.distance = 100.;
    light.color = [1., 0., 0.];
    light.cone_feather = 30.;
    let time = Time::new(0, 1).unwrap();
    let render = |doc: &aetherflow_headless::document::Document, div| {
        gpu_scene::take_used();
        let image = if div == 0 {
            render::at_time_gpu_cancelable(doc, time, &|| false)
        } else {
            render::at_time_gpu_preview_cancelable(doc, time, div, &|| false)
        }
        .unwrap()
        .readback_image()
        .unwrap();
        assert!(gpu_scene::take_used());
        image
    };
    let original = render(&d, 0);
    let mut projected = d.clone();
    render::request_gpu_projected_preview(&mut projected);
    let mut reference = d.clone();
    render::request_cpu_projected_preview(&mut reference);
    for degrees in [60., 18., 90., 60.] {
        for doc in [&mut projected, &mut reference] {
            doc.composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == id)
                .unwrap()
                .light
                .as_mut()
                .unwrap()
                .cone_angle = degrees;
        }
        let capture = aetherflow_headless::profile_capture::begin();
        let gpu = render(&projected, 2);
        let report = capture.finish_report();
        assert!(report
            .counters
            .iter()
            .any(|c| c.label == "3D GPU projected raster source faces" && c.sum > 0));
        let expected = render(&reference, 2);
        let max = gpu
            .pixels
            .iter()
            .flatten()
            .zip(expected.pixels.iter().flatten())
            .map(|(a, b)| (a - b).abs())
            .fold(0_f32, f32::max);
        let p = gpu.pixels[36 * 128 + 80];
        eprintln!("slot eight cone {degrees} projected delta {max} sample {p:?}");
        assert!(max < 0.001 && p[2] > 0.05 && (p[0] > 0.1) == (degrees > 18.));
    }
    assert_eq!(original.pixels, render(&projected, 0).pixels);
}

#[test]
#[ignore="requires native GPU"]
fn area_dense_shadows(){check_dense_shadows(Kind::Area);}

#[test]
#[ignore="actual native local cavity + broad geometric AO + CPU ray reference"]
fn native_local_cavity_preserves_direct_light_and_combines_broad_ao_conservatively(){
    use aetherflow_headless::{editor,lighting,primitives,media};
    let dir=std::env::temp_dir().join(format!("afs-cavity-ao-{}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path=dir.join("visibility.png");
    image::GrayImage::from_pixel(8,8,image::Luma([128])).save(&path).unwrap();
    let mut doc=editor::blank();let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let(d,floor)=primitives::add(&doc,"cube").unwrap();let(mut d,block)=primitives::add(&d,"cube").unwrap();
    d.assets.push(media::import(&path,&dir,"cavity-mask".into()).unwrap());
    editor::feature(&mut d,"media-sources.v1");
    for(id,position,scale)in[(&floor,[128.,72.,0.],[3.,3.,0.01]),(&block,[128.,72.,34.],[0.30;3])]{
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
        let t=l.object_transform.as_mut().unwrap();t.position=position;t.rotation=[0.;3];t.scale=scale;
    }
    let light=lighting::Light{ambient:0.75,intensity:0.,fill:None,..Default::default()};
    let mat=lighting::Surface{enabled:true,color:[0.70,0.70,0.70],model:lighting::Model::MetallicRoughness,roughness:0.7,..Default::default()};
    lighting::set(&mut d,&floor,mat.clone(),light.clone()).unwrap();
    lighting::set(&mut d,&block,lighting::Surface{color:[0.65,0.25,0.10],..mat.clone()},light.clone()).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    let p=&mut d.composition_mut().render_engine.final_render;
    p.direct_lights=false;p.direct_shadows=false;p.ao_radius=80;p.ao_samples=16;
    let draw=|d:&aetherflow_headless::document::Document|render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    let open=draw(&d);d.composition_mut().render_engine.final_render.geometry_ao=true;
    let broad=draw(&d);
    let mut legacy=d.clone();let mut local=d.clone();
    let mut mapped=mat.clone();mapped.maps.occlusion=Some("cavity-mask".into());
    lighting::set(&mut legacy,&floor,mapped.clone(),light.clone()).unwrap();
    mapped.maps.cavity_strength=Some(1.);
    lighting::set(&mut local,&floor,mapped,light.clone()).unwrap();
    let baked=draw(&legacy);let cavity=draw(&local);
    let vis=128./255.;
    let mut verified=0;let mut overlap=0;
    for i in 0..open.pixels.len(){
        let a=open.pixels[i];let b=broad.pixels[i];let c=cavity.pixels[i];let f=baked.pixels[i];
        assert_eq!(a[3],c[3]);assert_eq!(a[3],f[3]);
        if a[3]<0.999||a[0]<0.03||(a[0]-a[1]).abs()>0.001||(a[1]-a[2]).abs()>0.001{continue;}
        // Interior fully-covered floor pixels have exactly one receiver
        // surface. Ignore anti-aliased cube boundaries.
        if (f[0]-b[0]*vis).abs()>1e-4{continue;}
        assert!((c[0]-b[0].min(a[0]*vis)).abs()<1e-4);
        verified+=1;
        if b[0]<a[0]-0.015 && c[0]>f[0]+0.01{overlap+=1;}
    }
    assert!(verified>1000&&overlap>20,"actual true broad AO overlap {overlap} / {verified}");
    let c=local.composition();let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|l.id==*id)).collect();
    let mut cpu=vec![[0.;4];c.width as usize*c.height as usize];
    scene3d::composite_cpu(&local,&layers,Time::new(0,1).unwrap(),&mut cpu,0).unwrap();
    let max=cavity.pixels.iter().flatten().zip(cpu.iter().flatten()).map(|(a,b)|(a-b).abs()).fold(0_f32,f32::max);
    assert!(max<3e-6,"native/CPU cavity {max}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore="actual native GPU Spotlight barn doors direct, rotated, off-camera reflection and transmission"]
fn spotlight_barn_doors_native_directional_illumination_and_secondary(){
    use aetherflow_headless::{editor,lighting,primitives,scene_lights::{BarnDoors,BARN_DOORS_FEATURE}};
    let mut doc=editor::blank();let c=doc.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let (mut d,plane)=primitives::add(&doc,"cube").unwrap();
    let t=d.composition_mut().layers.iter_mut().find(|l|l.id==plane).unwrap().object_transform.as_mut().unwrap();
    t.position=[128.,72.,0.];t.rotation=[0.;3];t.scale=[3.,3.,0.01];
    let dark=lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()};
    lighting::set(&mut d,&plane,lighting::Surface{enabled:true,color:[0.6;3],specular:0.,..Default::default()},dark.clone()).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    let (mut d,spot)=scene_lights::create(&d,Kind::Spot).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();
    let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,100.];tr.rotation=[0.;3];
    let light=l.light.as_mut().unwrap();light.distance=100.;light.cone_angle=60.;light.cone_feather=0.;
    let time=Time::new(0,1).unwrap();
    let draw=|d:&aetherflow_headless::document::Document|{gpu_scene::take_used();let im=render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());im};
    let persist=|name:&str,doc:&aetherflow_headless::document::Document|{
        if let Some(root)=std::env::var_os("AF_SPOT_IMAGES"){
            let file=std::path::PathBuf::from(root).join(format!("{name}.afp"));
            storage::SaveTarget::new(file.clone()).unwrap().save(doc,storage::Fault::None).unwrap();
            assert_eq!(storage::open(&file).unwrap(),*doc);
            assert_eq!(draw(&storage::open(&file).unwrap()).pixels,draw(doc).pixels);
        }
    };
    let original=draw(&d);spot_image("barn-open",&original);persist("barn-open",&d);
    let mut work=d.clone();editor::feature(&mut work,BARN_DOORS_FEATURE);
    let set=|d:&mut aetherflow_headless::document::Document,doors:BarnDoors|d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap().light.as_mut().unwrap().barn_doors=doors;
    set(&mut work,BarnDoors{enabled:true,..Default::default()});assert_eq!(draw(&work).pixels,original.pixels);
    set(&mut work,BarnDoors{enabled:false,right:100.,top:100.,feather:5.,..Default::default()});assert_eq!(draw(&work).pixels,original.pixels);
    set(&mut work,BarnDoors{enabled:true,right:100.,..Default::default()});
    let one=draw(&work);spot_image("barn-right",&one);persist("barn-right",&work);
    let red=|im:&render::Image,x:usize,y:usize|im.pixels[y*256+x][0];
    assert!(red(&original,165,72)>0.1);assert!(red(&one,165,72)<1e-6);assert_eq!(red(&one,92,72),red(&original,92,72));
    set(&mut work,BarnDoors{enabled:true,right:50.,feather:5.,..Default::default()});
    let soft=draw(&work);spot_image("barn-soft-edge",&soft);persist("barn-soft-edge",&work);
    assert!((140..160).any(|x|{let q=red(&original,x,72);let r=red(&soft,x,72);q>0.1&&r>0.05*q&&r<0.95*q}),"visible independent angular blade feather");
    set(&mut work,BarnDoors{enabled:true,right:100.,top:100.,..Default::default()});
    let two=draw(&work);spot_image("barn-right-top",&two);persist("barn-right-top",&work);
    assert!(red(&two,105,49)<1e-6);assert!(red(&two,105,95)>0.1);
    set(&mut work,BarnDoors{enabled:true,right:100.,..Default::default()});
    work.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap().object_transform.as_mut().unwrap().rotation[2]=90.;
    let rotated=draw(&work);spot_image("barn-roll",&rotated);persist("barn-roll",&work);
    assert!(red(&rotated,128,110)<1e-6);assert!(red(&rotated,128,35)>0.1);
    // Light a receiver through a mirror hit, not the directly visible plane.
    let (mut mirror,target)=primitives::add(&d,"cube").unwrap();
    let t=mirror.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap();
    t.position=[245.,72.,200.];t.rotation=[0.;3];t.scale=[0.25;3];
    lighting::set(&mut mirror,&target,lighting::Surface{enabled:true,color:[0.82,0.04,0.02],specular:0.,..Default::default()},dark.clone()).unwrap();
    lighting::set(&mut mirror,&plane,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},dark.clone()).unwrap();
    let l=mirror.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[210.,72.,100.];tr.rotation=[0.,180.,0.];l.light.as_mut().unwrap().cone_angle=90.;
    let q=&mut mirror.composition_mut().render_engine.final_render;q.environment_reflections=false;q.scene_reflections=true;
    editor::feature(&mut mirror,BARN_DOORS_FEATURE);
    let red_pixels=|im:&render::Image|im.pixels.iter().filter(|p|p[0]-p[1]>0.07).count();
    let lit=draw(&mirror);spot_image("barn-mirror-open",&lit);persist("barn-mirror-open",&mirror);assert!(red_pixels(&lit)>50);
    set(&mut mirror,BarnDoors{enabled:true,left:100.,..Default::default()});
    let blocked=draw(&mirror);spot_image("barn-mirror-closed",&blocked);persist("barn-mirror-closed",&mirror);assert_eq!(red_pixels(&blocked),0);
    // A real secondary refraction hit at the center: beam origin offset
    // right of the glass makes central target local -X.
    let (mut glass,target)=primitives::add(&d,"cube").unwrap();
    for (id,z,scale) in [(&target,-60.,[3.,3.,0.01]),(&plane,100.,[0.8,0.85,0.25])]{
        let t=glass.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap().object_transform.as_mut().unwrap();t.position=[128.,72.,z];t.rotation=[0.;3];t.scale=scale;
    }
    lighting::set(&mut glass,&target,lighting::Surface{enabled:true,color:[0.7,0.01,0.01],specular:0.,..Default::default()},dark.clone()).unwrap();
    lighting::set(&mut glass,&plane,lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,transmission:1.,ior:1.5,roughness:0.04,..Default::default()},dark).unwrap();
    let l=glass.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[149.,72.,0.];tr.rotation=[0.;3];l.light.as_mut().unwrap().distance=60.;
    let q=&mut glass.composition_mut().render_engine.final_render;q.scene_refraction=true;q.background_transmission=false;q.environment_reflections=false;
    editor::feature(&mut glass,BARN_DOORS_FEATURE);
    let opened=draw(&glass);let center=|im:&render::Image|im.pixels[72*256+128][0]-im.pixels[72*256+128][1];assert!(center(&opened)>0.15);
    set(&mut glass,BarnDoors{enabled:true,left:100.,..Default::default()});
    let cut=draw(&glass);assert!(center(&cut).abs()<0.001);
    spot_image("barn-glass-open",&opened);spot_image("barn-glass-cut",&cut);persist("barn-glass-cut",&glass);
}
