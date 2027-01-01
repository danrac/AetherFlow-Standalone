use aetherflow_headless as af;
use af::{document::{Document,Time},lighting,editor,media,primitives,render};
use std::{path::{Path,PathBuf},fmt::Write};
fn grid(path:&Path,n:usize){
    let mut out=String::new();
    for y in 0..=n{for x in 0..=n{
        let u=x as f64/n as f64;let v=y as f64/n as f64;
        // Real planar indexed source; all 100k+ faces share continuous
        // geometry and an exact normal. No duplicated scene controllers.
        writeln!(out,"v {} {} 0",2.*u-1.,2.*v-1.).unwrap();
    }}
    out.push_str("vn 0 0 1\n");
    for y in 0..n{for x in 0..n{
        let a=y*(n+1)+x+1;let b=a+1;let d=a+n+1;let c=d+1;
        writeln!(out,"f {a}//1 {b}//1 {c}//1\nf {a}//1 {c}//1 {d}//1").unwrap();
    }}
    std::fs::write(path,out).unwrap();
}
fn scene(root:&Path,n:usize)->(Document,String){
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=640;c.height=480;c.scene_samples=1;
    let(mut d,id)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let source=l.source.clone().unwrap();
    let pose=l.object_transform.as_mut().unwrap();pose.position=[320.,240.,0.];pose.scale=[0.9,0.9,1.];pose.rotation=[0.;3];
    let path=root.join(format!("grid-{n}.obj"));grid(&path,n);
    let item=media::import(&path,root,source.clone()).unwrap();
    let geometry=media::mesh_geometry(Path::new(item.path.as_ref().unwrap())).unwrap();
    assert_eq!(geometry.1.len(),2*n*n);assert_eq!(geometry.0.len(),(n+1)*(n+1));
    *d.assets.iter_mut().find(|a|a.id==source).unwrap()=item;
    editor::feature(&mut d,"media-sources.v1");editor::feature(&mut d,"render-engine-properties.v1");
    lighting::set(&mut d,&id,lighting::Surface{color:[0.25,0.5,0.75],roughness:0.6,specular:0.,imported_normals:true,..Default::default()},lighting::Light{ambient:1.,intensity:0.,..Default::default()}).unwrap();
    let p=&mut d.composition_mut().render_engine.preview;p.scene_reflections=false;p.geometry_ao=false;p.direct_shadows=false;
    render::request_adaptive_native_viewport(&mut d);d.validate().unwrap();(d,id)
}
fn count(r:&af::profile_capture::CaptureReport,label:&str)->u64{r.counters.iter().find(|c|c.label==label).map_or(0,|c|c.sum)}
fn compare(a:&render::Image,b:&render::Image){
    assert_eq!((a.width,a.height),(b.width,b.height));
    let mut max=0f32;let mut sum=0f64;
    for(a,b)in a.pixels.iter().zip(&b.pixels){
        assert_eq!(a[3].to_bits(),b[3].to_bits(),"actual unchanged coverage");
        for i in 0..3{let d=(a[i]-b[i]).abs();assert!(d.is_finite());max=max.max(d);sum+=d as f64;}
    }
    let mean=sum/(a.pixels.len()*3)as f64;
    assert!(max<=2e-4&&mean<=1e-6,"actual local native tolerance max={max} mean={mean}");
    eprintln!("actual RGB max {max:.6e}, mean {mean:.6e}");
}
fn save(root:&Path,name:&str,d:&Document,image:&render::Image){
    std::fs::write(root.join(format!("{name}.afp")),d.serialize().unwrap()).unwrap();
    let bytes=image.pixels.iter().flatten().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>();
    std::fs::write(root.join(format!("{name}.raw")),bytes).unwrap();
    std::fs::write(root.join(format!("{name}.png")),af::export::image_bytes(image,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
}
#[test]
#[ignore="exclusive native Metal expanded visible proof"]
fn actual_native_105800_face_imported_mesh_visible_final_preview_local_and_warm_move(){
    let root=std::env::var_os("AFS_WIDE_VISIBLE_PROOF").map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join(format!("wide-visible-{}",std::process::id())));
    std::fs::create_dir_all(&root).unwrap();
    let(d,id)=scene(&root,230);let time=Time::new(0,1).unwrap();
    let final_draw=|d:&Document|{
        af::gpu_scene::take_used();let trace=af::profile_capture::begin();
        let im=render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();
        assert!(af::gpu_scene::take_used());(im,trace.finish_report())
    };
    let (full,full_report)=final_draw(&d);
    assert!(count(&full_report,"3D visible raster triangle records")>=100_000,"actual native visible records not world-only");
    assert!(count(&full_report,"3D expanded visible raster faces")>=100_000);
    assert!(full.pixels.iter().filter(|p|p[3]>0.5).count()>10_000);
    assert_eq!(final_draw(&Document::parse(&d.serialize().unwrap()).unwrap()).0.pixels,full.pixels);
    save(&root,"dense-final",&d,&full);
    let preview=|d:&Document,local:bool|{
        af::gpu_scene::take_used();let trace=af::profile_capture::begin();
        let draw=||render::at_time_gpu_preview_cancelable(d,time,2,&||false);
        let frame=if local{render::with_local_instance_projection_diagnostic(draw)}else{render::with_legacy_world_projection_diagnostic(draw)}.unwrap();
        let im=frame.readback_image().unwrap();assert!(af::gpu_scene::take_used());(im,trace.finish_report())
    };
    let (reference,reference_report)=preview(&d,false);
    let (local,local_report)=preview(&d,true);
    assert!(count(&reference_report,"3D visible raster triangle records")>=105_800);
    assert!(count(&local_report,"3D expanded visible raster faces")>=105_800);
    assert!(count(&local_report,"3D local instance uncached visible faces")>=105_800,"large source must still schedule producer when 96MiB template refuses retention");
    assert!(count(&local_report,"3D GPU local packet producer dispatch")>0);
    compare(&reference,&local);
    save(&root,"dense-preview-local",&d,&local);
    let mut moved=d.clone();moved.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position[0]+=15.;
    let (warm,report)=preview(&moved,true);
    assert!(count(&report,"3D GPU local packet producer dispatch")>0);
    assert_eq!(count(&report,"3D local source GPU upload bytes"),0,"same immutable large source stays resident despite CPU template cap");
    assert_eq!(count(&report,"3D local changed instance descriptor bytes"),96);
    assert_ne!(warm.pixels,local.pixels);compare(&preview(&moved,false).0,&warm);
    save(&root,"dense-preview-moved",&moved,&warm);
    let (small,_)=scene(&root,64);let (legacy,_)=final_draw(&small);save(&root,"legacy-final",&small,&legacy);
    eprintln!("actual 105800 source+visible native faces and warm local move; existing 96MiB cache cap unchanged");
}
