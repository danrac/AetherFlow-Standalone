// Native full-pixel region proof on an unchanged authorized portable project.
// No render settings changed, no save. GPU exclusive test only.
use aetherflow_headless::{document::Time,profile_capture,region_render::RegionRect,render,storage,gpu_scene};
use std::{path::PathBuf,time::{Duration,Instant}};
fn exact(a:&[[f32;4]],b:&[[f32;4]])->bool{
    a.len()==b.len()&&a.iter().zip(b).all(|(a,b)|a.iter().zip(b).all(|(x,y)|x.to_bits()==y.to_bits()))
}
fn crop(p:&[[f32;4]],w:usize,r:[u32;4])->Vec<[f32;4]>{
    (r[1] as usize..r[3] as usize).flat_map(|y|p[y*w+r[0] as usize..y*w+r[2] as usize].iter().copied()).collect()
}
fn save(out:&std::path::Path,name:&str,img:&render::Image){
    let raw:Vec<_>=img.pixels.iter().flatten().flat_map(|v|v.to_le_bytes()).collect();
    std::fs::write(out.join(format!("{name}.raw")),raw).unwrap();
    std::fs::write(out.join(format!("{name}.png")),render::png_bytes(img).unwrap()).unwrap();
}
#[test]
#[ignore="exclusive Metal actual saved full-pixel named stone region matched original complete camera, native source/atlas, light contribution"]
fn actual_wayobikal_full_pixel_nameplate_jamb_wide_region_exact(){
    let path=PathBuf::from(std::env::var_os("AF_WIDE_REGION_PROJECT").unwrap());
    let dir=PathBuf::from(std::env::var_os("AF_WIDE_REGION_OUTPUT").unwrap());
    assert!(!dir.exists());std::fs::create_dir(&dir).unwrap();
    let original=std::fs::read(&path).unwrap();let mut doc=storage::open(&path).unwrap();
    let guides:Vec<_>=doc.composition().layers.iter().filter(|l|l.guide_layer&&l.visible).map(|l|l.id.clone()).collect();
    assert_eq!(guides,vec!["reference-pip".to_string()]);
    for l in &mut doc.composition_mut().layers{if l.guide_layer{l.visible=false;}}
    doc.validate().unwrap();eprintln!("scratch only editor guide hidden: {guides:?}; original saved bytes untouched");
    assert_eq!((doc.composition().width,doc.composition().height),(1920,1080));
    let t=Time::new(0,1).unwrap(); let samples=doc.composition().scene_samples;
    let profile=profile_capture::begin();let start=Instant::now();let _=gpu_scene::take_used();
    let full=render::at_time_gpu_preview_cancelable(&doc,t,1,&||start.elapsed()>Duration::from_secs(240)).unwrap().readback_image().unwrap();
    let p=profile.finish_report();assert!(gpu_scene::take_used());assert_eq!((full.width,full.height),(1920,1080));
    let wide=p.counters.iter().any(|r|r.label=="3D exact wide atlas dispatch"&&r.sum>0);
    std::fs::write(dir.join("full-profile.json"),serde_json::to_vec_pretty(&p).unwrap()).unwrap();save(&dir,"full",&full);
    eprintln!("Full authored Preview divisor1 complete samples={samples} wide={wide} elapsed={:?}",start.elapsed());
    let mut rois=Vec::new();
    for (name,pixels) in [("nameplate",[330,290,500,470]),("jamb",[1110,220,1275,510])]{
        let rect=RegionRect::new(1920,1080,pixels).unwrap();let started=Instant::now();let _=gpu_scene::take_used();let profile=profile_capture::begin();
        let roi=render::at_time_gpu_preview_region_cancelable(&doc,t,rect,&||started.elapsed()>Duration::from_secs(90)).unwrap().readback_image().unwrap();
        let p=profile.finish_report();assert!(gpu_scene::take_used());assert_eq!([roi.width,roi.height],rect.extent());
        assert!(exact(&roi.pixels,&crop(&full.pixels,1920,pixels)),"full-pixel native ROI differs");
        let count=|label:&str|p.counters.iter().find(|r|r.label==label).map_or(0,|r|r.sum);
        assert!(count("3D region actual completed shading workgroups")<count("3D region full-frame baseline workgroups"));
        if wide{assert!(count("3D exact wide atlas dispatch")>0);}
        std::fs::write(dir.join(format!("{name}-profile.json")),serde_json::to_vec_pretty(&p).unwrap()).unwrap();
        save(&dir,name,&roi);eprintln!("{name} actual Full pixels {pixels:?}, native group {} / {}, halo {}, exact raw",count("3D region actual completed shading workgroups"),count("3D region full-frame baseline workgroups"),count("3D region native halo pixels"));
        rois.push((rect,roi));
    }
    // A nested scratch document disables one authored light known to be above
    // the scene, outside the chosen nameplate/jamb rectangles. This is only
    // a causal witness, not a change to the matched full/ROI qualification.
    let mut scratch=doc.clone();
    let outside=scratch.composition_mut().layers.iter_mut().find(|l|l.id=="solid-8"&&l.light.is_some()).expect("matching saved valid outside-light ID");
    assert!(outside.object_transform.as_ref().unwrap().position[1]<0.);
    let light=outside.light.as_mut().unwrap();assert!(light.intensity>0.);light.intensity=0.;
    let mut contribution=false;
    for (rect,reference) in &rois{
        let started=Instant::now();let changed=render::at_time_gpu_preview_region_cancelable(&scratch,t,*rect,&||started.elapsed()>Duration::from_secs(90)).unwrap().readback_image().unwrap();
        contribution|=!exact(&changed.pixels,&reference.pixels);
    }
    assert!(contribution,"chosen outside light must affect at least one matched actual ROI");
    assert_eq!(std::fs::read(&path).unwrap(),original,"no saved project edits");
    eprintln!("Outside light causal native ROI contribution verified, exact original project bytes preserved");
}
