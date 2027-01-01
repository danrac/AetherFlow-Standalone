use aetherflow_headless::{document::{Time,Document},gpu_output::*,render,storage};
use std::{fs,path::Path,time::Instant,sync::atomic::AtomicBool,collections::HashSet,hash::{DefaultHasher,Hash,Hasher}};
fn main()->Result<(),Box<dyn std::error::Error>>{
let out=std::env::args().nth(1).unwrap();
for variant in std::env::args().skip(2){
let volume=variant!="hearth";
let mut d:Document=storage::open(Path::new(if volume{"review/full.aetherflow.json"}else{"review/hearth.aetherflow.json"}))?;
let c=d.composition_mut();
if volume{
 let l=c.layers.iter_mut().find(|l|l.light.is_some()).unwrap();
 l.object_transform.as_mut().unwrap().rotation[1]=-78.;
 l.light.as_mut().unwrap().intensity=1.7;
 let e=&mut c.layers.iter_mut().find(|l|!l.effects.is_empty()).unwrap().effects[0];
 for (k,v) in [("opacity",13.),("ambient",0.065),("shadow",if variant=="off"{0.}else{1.})]{e.params.insert(k.into(),v);}
 if variant=="coarse"{e.params.insert("shadow_steps".into(),6.);}
 if variant=="fine"{e.params.insert("shadow_steps".into(),40.);}
}
c.name=format!("Plume • {variant}");
d.validate()?;
fs::write(format!("{out}/{variant}.aetherflow.json"),serde_json::to_vec_pretty(&d)?)?;
let mut hashes=vec![];
for f in (0..96).chain([24,87,1,95]){
 let start=Instant::now();
 let frame=render::at_time_gpu_preview_cancelable(&d,Time::new(f,24)?,1,&||false)?;
 frame.wait_for_gpu_completion()?;
 let ms=start.elapsed().as_secs_f64()*1000.;
 let image=pack_rgba(&frame,OutputOptions{format:OutputFormat::Rgba8,byte_order:ByteOrder::LittleEndian,transfer:TransferEncoding::Srgb,alpha:AlphaMode::Straight,alpha_zero_rgb:AlphaZeroRgb::Zero},&AtomicBool::new(false))?;
 let mut h=DefaultHasher::new();image.bytes.hash(&mut h);
 println!("{variant} {f} {ms:.4} {} {:.4}",h.finish(),start.elapsed().as_secs_f64()*1000.);
 if hashes.len()==96{assert_eq!(hashes[f as usize],h.finish());continue}
 hashes.push(h.finish());
 fs::write(format!("{out}/{variant}-{f:02}.rgba"),image.bytes)?;
}
println!("{variant} distinct {}",hashes.iter().collect::<HashSet<_>>().len());
}
Ok(())
}
