use aetherflow_headless::{color_finishing::{self,OutputProfile},document::{Document,Time},editor,export,movie::{self,Codec},render,storage};
use std::{collections::BTreeSet,path::{Path,PathBuf},process::Command,sync::atomic::AtomicBool};
const W:u32=1024;const H:u32=64;
fn srgb_decode(v:f64)->f64{if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}}
fn transfer(v:f64,p:OutputProfile)->f64{
 if p==OutputProfile::Srgb {if v<=0.0031308{v*12.92}else{1.055*v.powf(1./2.4)-0.055}}
 else if v<0.018{v*4.5}else{1.099*v.powf(0.45)-0.099}
}
fn fixture(root:&Path)->Document {
 let mut src=image::Rgba32FImage::new(W,H);
 for (x,y,p) in src.enumerate_pixels_mut(){
    let v=x as f64/1023.;let l=srgb_decode(v) as f32;
    let a=if y<32{1.}else{v as f32};
    // Wide flat patches away from sample rows isolate channel order and
    // actual 709-matrix chroma conversion from 422 boundary subsampling.
    if (20..28).contains(&y)||(38..46).contains(&y){
        let color=match x/256{0=>[0.72,0.18,0.04],1=>[0.06,0.63,0.24],2=>[0.16,0.04,0.81],_=>[0.35,0.55,0.78]};
        *p=image::Rgba([color[0],color[1],color[2],if y<32{1.}else{0.5}]);
    }else{*p=image::Rgba([l,l,l,a]);}
 }
 let exr=root.join("Linear ramp.exr");src.save(&exr).unwrap();
 let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=W;c.height=H;
 let item=aetherflow_headless::media::import(&exr,&root.join("Media"),"linear-ramp".into()).unwrap();d.assets.push(item);
 for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
 aetherflow_headless::precision::set(&mut d,32).unwrap();aetherflow_headless::source_color::set(&mut d,"linear-ramp",aetherflow_headless::source_color::Interpretation::Linear709).unwrap();
 let (_,aetherflow_headless::session::Command::ReplaceDocument{document})=editor::instance(&d,"linear-ramp").unwrap()else{panic!()};d=document;d.validate().unwrap();d
}
fn decode(path:&Path,expected_fmt:&str,p:OutputProfile)->Vec<u16>{
 let meta=Command::new("ffprobe").args(["-v","error","-select_streams","v:0","-show_entries","stream=pix_fmt,bits_per_raw_sample,color_range,color_space,color_transfer,color_primaries","-of","json"]).arg(path).output().unwrap();assert!(meta.status.success());
 let typed:serde_json::Value=serde_json::from_slice(&meta.stdout).unwrap();let info=&typed["streams"][0];assert_eq!(info["pix_fmt"],expected_fmt);assert_eq!(info["color_range"],"tv");assert_eq!(info["color_space"],"bt709");assert_eq!(info["color_primaries"],"bt709");assert_eq!(info["color_transfer"],if p==OutputProfile::Srgb{"iec61966-2-1"}else{"bt709"});
 let r=Command::new("ffmpeg").args(["-v","error","-i"]).arg(path).args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgba64le","-"]).output().unwrap();assert!(r.status.success());assert_eq!(r.stdout.len(),(W*H*8)as usize);
 r.stdout.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect()
}
// Inspect actual codec Y' samples in their native legal range. RGB
// conversion via FFmpeg has distinct range scaling and rounding; it is a
// useful visual/alpha probe but not the independent video code-value oracle.
fn native_luma(path:&Path,fmt:&str,p:OutputProfile,row:u32,alpha:bool)->(usize,f64,f64){
 let r=Command::new("ffmpeg").args(["-v","error","-i"]).arg(path).args(["-frames:v","1","-f","rawvideo","-pix_fmt",fmt,"-"]).output().unwrap();assert!(r.status.success());
 let mul=if fmt=="yuv422p10le"{4.}else{16.};
 let mut levels=BTreeSet::new();let mut sum=0.;let mut max=0f64;
 for x in 0..W{let i=((row*W+x)*2)as usize;let code=u16::from_le_bytes([r.stdout[i],r.stdout[i+1]]);levels.insert(code);
   let v=x as f64/1023.;let l=srgb_decode(v);let target=(16.+219.*transfer(if row>=32&&!alpha{l*v}else{l},p))*mul;
   let error=(f64::from(code)-target).abs();sum+=error*error;max=max.max(error);
 }
 (levels.len(),(sum/W as f64).sqrt(),max)
}
fn rms(samples:&[u16],row:u32,p:OutputProfile,alpha:bool,high:bool)->(usize,f64,f64){
 let mut unique=BTreeSet::new();let mut sum=0.;let mut max=0f64;
 for x in 0..W{
   let i=((row*W+x)*4)as usize;let v=x as f64/1023.;let source=srgb_decode(v);
   let target=transfer(if row>=32&&!alpha{source*v}else{source},p)*65535.;
   let actual=f64::from(samples[i]);unique.insert(samples[i]);let err=(actual-target).abs();sum+=err*err;max=max.max(err);
   if row>=32 && alpha{assert!((f64::from(samples[i+3])-v*65535.).abs()<if high{40.}else{400.},"alpha {x}: {}",samples[i+3]);}
   if !alpha{assert_eq!(samples[i+3],65535);}
 }
 (unique.len(),(sum/W as f64).sqrt(),max)
}
#[test]
#[ignore="native actual ProRes high-bit gradients, metadata, alpha and same source legacy"]
fn native_high_bit_prores_preserves_fine_sdr_levels(){
 let root=std::env::var_os("AF_HIGHBIT_PROOFS").map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join(format!("highbit-proof-{}",uuid::Uuid::new_v4())));std::fs::create_dir(&root).unwrap();let mut d=fixture(&root);let stop=AtomicBool::new(false);
 let raw=render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
 let path=root.join("Editable Fine SDR Ramp.afp");storage::SaveTarget::new(path.clone()).unwrap().save(&d,storage::Fault::None).unwrap();d=storage::open(&path).unwrap();
 for p in [OutputProfile::Srgb,OutputProfile::Rec709]{
   color_finishing::set_output(&mut d,p).unwrap();
   for (legacy,high,fmt) in [(Codec::Prores422,Codec::Prores422High,"yuv422p10le"),(Codec::Prores4444,Codec::Prores4444High,"yuva444p12le")]{
     let stem=format!("{}-{}",p.id(),high.id());let seq=root.join(format!("{stem}-sequence"));
     let report=export::sequence_gpu_movie_intermediates_for_codec(&d,0,&seq,0,0,&stop,|_|{},high).unwrap();assert_eq!(report.movie_intermediate_depth,Some(16));
     let intermediate=image::open(seq.join("frame-000000.png")).unwrap().to_rgba16();let unique=(0..W).map(|x|intermediate.get_pixel(x,10).0[0]).collect::<BTreeSet<_>>();assert!(unique.len()>1010);
     let mut results=vec![];
     for c in [legacy,high]{
       let dest=root.join(format!("{}-{}.mov",p.id(),c.id()));let r=movie::video_only(&d,0,&dest,(0,0),c,&stop,|_|{}).unwrap();assert!(r.status.starts_with("complete"));assert_eq!(r.movie_intermediate_depth,c.high_bit().then_some(16));
       let decoded=decode(&dest,fmt,p);
       let opaque=rms(&decoded,10,p,c.preserves_alpha(),c.high_bit());let partial=rms(&decoded,50,p,c.preserves_alpha(),c.high_bit());
       eprintln!("{} {} decoded RGB64 opaque levels/rms/max {:?}, partial {:?}",p.id(),c.id(),opaque,partial);
       // Actual native codec RGB decode for asymmetric colored patches and
       // partial alpha; independent transfer oracle, interior patch centers.
       for (i,rgb) in [[0.72,0.18,0.04],[0.06,0.63,0.24],[0.16,0.04,0.81],[0.35,0.55,0.78]].into_iter().enumerate(){
          for row in [24usize,42]{
            let offset=(row*W as usize+i*256+128)*4;
            for k in 0..3{
              let linear=rgb[k]*if row==42&&!c.preserves_alpha(){0.5}else{1.};
              let expected=transfer(linear,p)*65535.;
              assert!((f64::from(decoded[offset+k])-expected).abs()<700.,"actual native {:?} {:?} colored patch {i} row {row} channel {k} actual={} expected={expected}",c,p,decoded[offset+k]);
            }
            if c.preserves_alpha(){let value=if row==42{32767.5}else{65535.};assert!((f64::from(decoded[offset+3])-value).abs()<if c.high_bit(){40.}else{400.});}
          }
       }
       let actual_y=native_luma(&dest,fmt,p,10,c.preserves_alpha());
       let actual_partial_y=native_luma(&dest,fmt,p,50,c.preserves_alpha());
       eprintln!("{} {} native legal Y code levels/rms/max {:?}, partial {:?}",p.id(),c.id(),actual_y,actual_partial_y);
       let im=image::ImageBuffer::<image::Rgba<u16>,Vec<u16>>::from_raw(W,H,decoded).unwrap();im.save(dest.with_extension("decoded.png")).unwrap();
       results.push((actual_y,actual_partial_y));
     }
     assert!(results[1].0.0>700,"meaningful >8-bit decoded levels");
     assert!(results[1].0.0>results[0].0.0+100,"actual codec must retain more independently distinguishable levels than old path");
     assert!(results[1].0.2<3.,"native legal Y code absolute error too large");
     assert!(results[1].0.1<results[0].0.1*0.5,"native high precision Y code must reduce RMS error");
     assert!(results[1].1.1<results[0].1.1,"native alpha/flatten code precision must improve");
   }
 }
 // Exposure may lift scene-linear values above 1 before the SDR rolloff.
 // Actual high-bit codec still preserves the tone exactly once.
 d.composition_mut().render_engine.tone_mapping=color_finishing::ToneMapping::from_ev(1.,true).unwrap();
 for marker in ["render-engine-properties.v1",color_finishing::TONE_FEATURE]{editor::feature(&mut d,marker);}
 let toned=root.join("rec709-prores4444-high-filmic.mov");
 let report=movie::video_only(&d,0,&toned,(0,0),Codec::Prores4444High,&stop,|_|{}).unwrap();
 assert_eq!(report.sdr_tone_mapping,Some(d.composition().render_engine.tone_mapping));
 let y=Command::new("ffmpeg").args(["-v","error","-i"]).arg(&toned).args(["-frames:v","1","-f","rawvideo","-pix_fmt","yuva444p12le","-"]).output().unwrap();assert!(y.status.success());
 let mut max=0f64;
 for x in 0..W{
   let v=srgb_decode(x as f64/1023.)*2.;let looked=if v>0.6{0.6+0.4*(v-0.6)/(0.4+v-0.6)}else{v};
   let target=(16.+219.*transfer(looked,OutputProfile::Rec709))*16.;let j=((10*W+x)*2)as usize;let code=u16::from_le_bytes([y.stdout[j],y.stdout[j+1]]);max=max.max((f64::from(code)-target).abs());
 }
 eprintln!("Actual high-bit Rec709 +1EV filmic native legal Y max error: {max} codes");
 assert!(max<4.);
 assert_eq!(raw.pixels,render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap().pixels);
}
#[test]
#[ignore="native high-bit ProRes with audio and source provenance"]
fn native_high_bit_prores_audio_does_not_reduce_precision_or_alpha(){
 let root=std::env::temp_dir().join(format!("highbit-audio-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();let mut d=fixture(&root);
 color_finishing::set_output(&mut d,OutputProfile::Rec709).unwrap();
 let a=root.join("Audio.wav");let samples:Vec<i16>=(0..4410).map(|i|((i as f64*440.*std::f64::consts::TAU/44100.).sin()*2000.)as i16).collect();let len=(samples.len()*2)as u32;
 let mut wav=vec![];wav.extend(b"RIFF");wav.extend((36+len).to_le_bytes());wav.extend(b"WAVEfmt ");wav.extend(16u32.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(44100u32.to_le_bytes());wav.extend(88200u32.to_le_bytes());wav.extend(2u16.to_le_bytes());wav.extend(16u16.to_le_bytes());wav.extend(b"data");wav.extend(len.to_le_bytes());for s in samples{wav.extend(s.to_le_bytes());}std::fs::write(&a,wav).unwrap();
 let mut with_audio=d.clone();let item=aetherflow_headless::media::import(&a,&root.join("Audio Media"),"audio".into()).unwrap();with_audio.assets.push(item);
 let (_,aetherflow_headless::session::Command::ReplaceDocument{document})=editor::instance(&with_audio,"audio").unwrap()else{panic!()};with_audio=document;
 let src=root.join("Audio Gradient.afp");storage::SaveTarget::new(src.clone()).unwrap().save(&with_audio,storage::Fault::None).unwrap();aetherflow_headless::provenance::attach(&mut with_audio,&src,true);
 for (c,fmt) in [(Codec::Prores422High,"yuv422p10le"),(Codec::Prores4444High,"yuva444p12le")]{
   let pure=root.join(format!("{}-silent.mov",c.id()));let audio=root.join(format!("{}-audio.mov",c.id()));let stop=AtomicBool::new(false);
   assert!(movie::video_only(&d,0,&pure,(0,1),c,&stop,|_|{}).unwrap().status.starts_with("complete"));
   assert!(movie::video_only(&with_audio,0,&audio,(0,1),c,&stop,|_|{}).unwrap().status.starts_with("complete"));
   let p=decode(&pure,fmt,OutputProfile::Rec709);let a=decode(&audio,fmt,OutputProfile::Rec709);assert_eq!(p,a,"audio remux must not alter actual decoded video or alpha");
   let meta=Command::new("ffprobe").args(["-v","error","-select_streams","a:0","-show_entries","stream=codec_type","-of","json"]).arg(&audio).output().unwrap();assert!(meta.status.success());let j:serde_json::Value=serde_json::from_slice(&meta.stdout).unwrap();assert_eq!(j["streams"][0]["codec_type"],"audio");
   let origin=aetherflow_headless::provenance::from_render(&audio).unwrap();assert!(origin.same_legacy(&aetherflow_headless::provenance::get(&with_audio).unwrap()));
   let opaque=rms(&a,10,OutputProfile::Rec709,c.preserves_alpha(),true);let alpha=rms(&a,50,OutputProfile::Rec709,c.preserves_alpha(),true);let baseline=rms(&p,10,OutputProfile::Rec709,c.preserves_alpha(),true);
   eprintln!("{} audio precise {:?} versus silent {:?}, alpha {:?}",c.id(),opaque,baseline,alpha);
   assert!(opaque.0>700 && opaque.0+20>=baseline.0 && opaque.1<=baseline.1+40.);
 }
}
