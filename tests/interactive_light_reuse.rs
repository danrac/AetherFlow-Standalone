//! Actual cross-worker light-only explicit Interactive native projection.
use aetherflow_headless::{document::{Document,Time},profile_capture,render,storage,gpu_scene};
use std::{path::PathBuf,time::{Duration,Instant}};
fn actual(d:Document)->(Vec<[f32;4]>,u64,f64){
    std::thread::spawn(move||{
        let p=profile_capture::begin();let start=Instant::now();
        let f=render::at_time_gpu_interactive_preview_cancelable(&d,Time::new(0,1).unwrap(),4,&||start.elapsed()>Duration::from_secs(120)).unwrap();
        let im=f.readback_image().unwrap();assert_eq!([im.width,im.height],[480,270]);
        let report=p.finish_report();let hit=report.counters.iter().filter(|c|c.label=="3D cross-worker exact BVH cache hit"||c.label=="3D cross-worker exact opaque caster packet hit").map(|c|c.sum).sum();
        (im.pixels,hit,start.elapsed().as_secs_f64())
    }).join().unwrap()
}
#[test]
#[ignore="exclusive Metal actual read-only mixed native project; changed light and exact cold/warm/undo"]
fn actual_interactive_light_edit_shared_geometry_cross_worker_exact(){
    let path=PathBuf::from(std::env::var_os("AF_LIGHT_REUSE_PROJECT").unwrap());let original=std::fs::read(&path).unwrap();
    let d=storage::open(&path).unwrap();assert!(render::adaptive_native_3d_supported(&d));
    let mut changed=d.clone();let l=changed.composition_mut().layers.iter_mut().find(|l|l.id=="solid-51"&&l.light.is_some()).unwrap().light.as_mut().unwrap();let before=l.intensity;l.intensity*=0.55;assert!(before>0.);changed.validate().unwrap();
    gpu_scene::purge();let (base,_,base_seconds)=actual(d.clone());
    let (warm,hit,warm_seconds)=actual(changed.clone());assert_ne!(base,warm);assert!(hit>0,"actual changed light must reuse exact cross-worker acceleration");
    let (restored,undo_hit,_)=actual(d.clone());assert_eq!(restored,base);assert!(undo_hit>0);
    gpu_scene::purge();let (cold,_,cold_seconds)=actual(changed);assert_eq!(cold,warm);
    eprintln!("actual explicit Quarter native light-only: base {base_seconds:.3}s, changed warm {warm_seconds:.3}s vs cold {cold_seconds:.3}s, {hit} exact geometry packet/BVH hits, undo {undo_hit}, raw exact");
    assert_eq!(original,std::fs::read(&path).unwrap());
}
