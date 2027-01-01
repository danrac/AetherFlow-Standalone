use aetherflow_headless::{color_finishing::{self,OutputProfile,ToneMapping},document::{Document,Time},editor,export,gpu_media,media,movie::{self,Codec},render,storage};
use std::{path::{Path,PathBuf},process::Command,sync::atomic::AtomicBool};
const W:u32=512;const H:u32=64;
const PQ_VALUES:[f64;8]=[0.,0.18,0.6,1.,2.,4.,8.,16.];
const HLG_VALUES:[f64;8]=[0.,0.05,0.18,0.6,1.,2.,3.,4.5];
fn source_rgb(v:f64,y:usize,hlg:bool)->[f64;3]{
 if y<16{[v;3]}else if y<48{if hlg{[v*0.5,v*0.35,v*0.2]}else{[v,v*0.5,v*0.2]}}else{[0.;3]}
}
fn alpha(y:usize)->f64{if y<32{1.}else if y<48{0.5}else{0.}}
fn to709(v:[f64;3])->[f64;3]{[1.660491002108*v[0]-0.587641138789*v[1]-0.072849863320*v[2],-0.124550474522*v[0]+1.132899897126*v[1]-0.008349422604*v[2],-0.018150763355*v[0]-0.100578898008*v[1]+1.118729661363*v[2]]}
fn encode_signal(v:[f64;3],hlg:bool)->[f64;3]{
 if !hlg{return v.map(|z|{let p=(z*203./10000.).powf(2610./16384.);((3424./4096.+2413./128.*p)/(1.+2392./128.*p)).powf(2523./32.)})}
 let d=v.map(|x|x*203./1000.);let ld=0.2627*d[0]+0.678*d[1]+0.0593*d[2];if ld<=0.{return [0.;3]}
 let l=ld.powf(1./1.2);let a=0.17883277f64;let b=1.-4.*a;let c=0.5-a*(4.*a).ln();
 d.map(|v|{let scene=v/l.powf(0.2);if scene<=1./12.{(3.*scene).sqrt()}else{a*(12.*scene-b).ln()+c}})
}
fn fixture(root:&Path,hlg:bool,invalid:Option<[f64;3]>)->Document{
 let values=if hlg{HLG_VALUES}else{PQ_VALUES};let mut src=image::Rgba32FImage::new(W,H);
 for (x,y,p) in src.enumerate_pixels_mut(){let rgb=invalid.unwrap_or_else(||source_rgb(values[(x/64)as usize],y as usize,hlg)).map(|x|x as f32);*p=image::Rgba([rgb[0],rgb[1],rgb[2],alpha(y as usize)as f32]);}
 let exr=root.join("Linear Rec2020 Source.exr");src.save(&exr).unwrap();
 let mut d=editor::blank();let comp=d.composition_mut();comp.width=W;comp.height=H;comp.layers.clear();comp.layer_order.clear();
 d.assets.push(media::import(&exr,&root.join("Media"),"linear2020-source".into()).unwrap());for feature in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,feature);}
 aetherflow_headless::precision::set(&mut d,32).unwrap();aetherflow_headless::source_color::set(&mut d,"linear2020-source",aetherflow_headless::source_color::Interpretation::Linear2020).unwrap();
 let (_,aetherflow_headless::session::Command::ReplaceDocument{document})=editor::instance(&d,"linear2020-source").unwrap()else{panic!()};d=document;
 color_finishing::set_output(&mut d,if hlg{OutputProfile::Rec2020Hlg}else{OutputProfile::Rec2020Pq}).unwrap();
 // Contrasting SDR look is intentionally active: HDR delivery MUST bypass.
 let mut look=ToneMapping::from_ev(-1.,true).unwrap();look.gamut_compression=true;d.composition_mut().render_engine.tone_mapping=look;for feature in ["render-engine-properties.v1",color_finishing::TONE_FEATURE,color_finishing::GAMUT_FEATURE]{editor::feature(&mut d,feature);}
 d.validate().unwrap();d
}
fn probe(dest:&Path,hlg:bool)->Vec<u16>{
 let m=Command::new("ffprobe").args(["-v","error","-select_streams","v:0","-show_entries","stream=pix_fmt,profile,color_space,color_transfer,color_primaries,color_range,chroma_location","-of","json"]).arg(dest).output().unwrap();assert!(m.status.success());let j:serde_json::Value=serde_json::from_slice(&m.stdout).unwrap();let s=&j["streams"][0];
 for (key,v) in [("pix_fmt","yuv420p10le"),("profile","Main 10"),("color_space","bt2020nc"),("color_primaries","bt2020"),("color_range","tv"),("chroma_location","center"),("color_transfer",if hlg{"arib-std-b67"}else{"smpte2084"})]{assert_eq!(s[key],v);}
 let raw=Command::new("ffmpeg").args(["-v","error","-i"]).arg(dest).args(["-frames:v","1","-f","rawvideo","-pix_fmt","yuv420p10le","-"]).output().unwrap();assert!(raw.status.success());raw.stdout.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect()
}
fn yuv_oracle(v:[f64;3],hlg:bool)->[f64;3]{let [r,g,b]=encode_signal(v,hlg);let y=0.2627*r+0.678*g+0.0593*b;[64.+876.*y,512.+896.*(b-y)/(2.*(1.-0.0593)),512.+896.*(r-y)/(2.*(1.-0.2627))]}
fn add_audio(d:&Document,root:&Path)->Document{
 let path=root.join("Tone.wav");let samples:Vec<i16>=(0..4410).map(|i|((i as f64*440.*std::f64::consts::TAU/44100.).sin()*2000.)as i16).collect();let len=(samples.len()*2)as u32;
 let mut wav=vec![];wav.extend(b"RIFF");wav.extend((36+len).to_le_bytes());wav.extend(b"WAVEfmt ");wav.extend(16u32.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(44100u32.to_le_bytes());wav.extend(88200u32.to_le_bytes());wav.extend(2u16.to_le_bytes());wav.extend(16u16.to_le_bytes());wav.extend(b"data");wav.extend(len.to_le_bytes());for sample in samples{wav.extend(sample.to_le_bytes());}std::fs::write(&path,wav).unwrap();
 let mut d=d.clone();d.assets.push(media::import(&path,&root.join("Audio Media"),"native-hdr-audio".into()).unwrap());let (_,aetherflow_headless::session::Command::ReplaceDocument{document})=editor::instance(&d,"native-hdr-audio").unwrap()else{panic!()};document
}
#[test]
#[ignore="actual native Main10 HDR codec, Metal transfer, alpha, native HDR reimport and audio/provenance"]
fn native_main10_hdr_pq_hlg_absolute_signal_and_roundtrip(){
 let root=std::env::var_os("AF_HDR_MOVIE_PROOFS").map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join(format!("native-hdr-{}",uuid::Uuid::new_v4())));std::fs::create_dir(&root).unwrap();let stop=AtomicBool::new(false);
 for hlg in [false,true]{
   let scene=root.join(if hlg{"HLG"}else{"PQ"});std::fs::create_dir(&scene).unwrap();let mut d=fixture(&scene,hlg,None);let codec=if hlg{Codec::HevcHlg}else{Codec::HevcPq};let profile=codec.hdr_profile().unwrap();let values=if hlg{HLG_VALUES}else{PQ_VALUES};
   for legacy in Codec::DELIVERY_OPTIONS{assert_eq!(profile.supports_movie_codec(legacy),legacy==codec);}
   assert!(!profile.supports_image(export::ImageFormat::Png16));
   let path=scene.join("Editable HDR Scene.afp");storage::SaveTarget::new(path.clone()).unwrap().save(&d,storage::Fault::None).unwrap();d=storage::open(&path).unwrap();
   let raw=render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(raw.pixels[(8*W+7*64+32)as usize][0]>1.);
   let staging=scene.join("Raw Linear Rec2020 EXR32");let r=export::sequence_gpu_movie_intermediates_for_codec(&d,0,&staging,0,0,&stop,|_|{},codec).unwrap();assert_eq!(r.output_color_profile,Some("linear2020"));assert_eq!(r.movie_intermediate_depth,Some(32));assert_eq!(r.hdr_delivery,profile.hdr_delivery());assert!(r.sdr_tone_mapping.is_none());
   let exr=image::open(staging.join("frame-000000.exr")).unwrap().to_rgba32f();
   for (i,v) in values.into_iter().enumerate(){for row in [8usize,24,40,56]{let p=exr.get_pixel(i as u32*64+32,row as u32).0;let expected=source_rgb(v,row,hlg);for k in 0..3{assert!((f64::from(p[k])-expected[k]).abs()<0.001);}assert!((f64::from(p[3])-alpha(row)).abs()<0.0001);}}
   let dest=scene.join("Native Main10 HDR.mp4");let r=movie::video_only(&d,0,&dest,(0,0),codec,&stop,|_|{}).unwrap();assert!(r.status.starts_with("complete"));assert_eq!(r.output_color_profile,Some(profile.id()));assert_eq!(r.hdr_delivery,profile.hdr_delivery());assert!(r.sdr_tone_mapping.is_none());
   let enc=probe(&dest,hlg);let size=(W*H)as usize;let chroma=size/4;let mut max=0f64;let mut patches=vec![];
   for (i,v) in values.into_iter().enumerate(){for row in [8usize,24,40,56]{let x=i*64+32;let y=row*W as usize+x;let uv=row/2*(W as usize/2)+x/2;let expected=yuv_oracle(source_rgb(v,row,hlg).map(|z|z*alpha(row)),hlg);let actual=[enc[y],enc[size+uv],enc[size+chroma+uv]];for k in 0..3{max=max.max((f64::from(actual[k])-expected[k]).abs());}if row==8{patches.push(actual[0]);}}}
   println!("{} actual Main10 neutral legal Y codes {:?}, max independent YUV code error {max}",profile.id(),patches);assert!(max<4.);assert!(patches.windows(2).all(|a|a[0]<a[1]));
   let (decoded,key)=media::decode_gpu_video_source_with_key(&dest,Time::new(0,1).unwrap()).unwrap();assert!(gpu_media::upload_video_frame_cached(&key,&decoded,W,H,Time::new(0,1).unwrap(),32,false,&||false).is_err());
   let imported=gpu_media::upload_video_frame_cached(&key,&decoded,W,H,Time::new(0,1).unwrap(),32,true,&||false).unwrap().readback_image().unwrap();let mut err=0f64;
   for (i,v) in values.into_iter().enumerate(){for row in [8usize,24,40,56]{let p=imported.pixels[row*W as usize+i*64+32];let expected=to709(source_rgb(v,row,hlg).map(|z|z*alpha(row)));for k in 0..3{err=err.max((f64::from(p[k])-expected[k]).abs());assert!((f64::from(p[k])-expected[k]).abs()<0.015+expected[k].abs()*0.025,"HDR reimport {i} {row} {k} {:?} {:?}",p,expected);}assert_eq!(p[3],1.);}}
   println!("{} native HDR source reimport {} max scene-linear error {err}",profile.id(),decoded.decoder);assert!(imported.pixels[(8*W+7*64+32)as usize][0]>1.);
   let mut with_audio=add_audio(&d,&scene);let saved=scene.join("HDR with Audio.afp");storage::SaveTarget::new(saved.clone()).unwrap().save(&with_audio,storage::Fault::None).unwrap();aetherflow_headless::provenance::attach(&mut with_audio,&saved,true);let audio_dest=scene.join("Native Main10 HDR Audio.mp4");assert!(movie::video_only(&with_audio,0,&audio_dest,(0,0),codec,&stop,|_|{}).unwrap().status.starts_with("complete"));assert_eq!(probe(&audio_dest,hlg),enc,"audio mix exact native HDR 10-bit samples");
   let origin=aetherflow_headless::provenance::from_render(&audio_dest).unwrap();assert!(origin.same_legacy(&aetherflow_headless::provenance::get(&with_audio).unwrap()));
   let a=Command::new("ffprobe").args(["-v","error","-select_streams","a:0","-show_entries","stream=codec_type","-of","json"]).arg(&audio_dest).output().unwrap();let j:serde_json::Value=serde_json::from_slice(&a.stdout).unwrap();assert_eq!(j["streams"][0]["codec_type"],"audio");
   assert_eq!(raw.pixels,render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap().pixels);
 }
}
#[test]
#[ignore="actual native HDR range refusal, no clipped output"]
fn native_hdr_delivery_refuses_invalid_domain_and_legacy_precision(){
 let root=std::env::temp_dir().join(format!("hdr-refusals-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&root).unwrap();let stop=AtomicBool::new(false);
 for (i,hlg,invalid) in [(0,false,[60.;3]),(1,true,[6.;3]),(2,false,[-0.2,0.2,0.3])]{
    let scene=root.join(format!("case{i}"));std::fs::create_dir(&scene).unwrap();let mut d=fixture(&scene,hlg,Some(invalid));let codec=if hlg{Codec::HevcHlg}else{Codec::HevcPq};let out=scene.join("Must not exist.mp4");let err=movie::video_only(&d,0,&out,(0,0),codec,&stop,|_|{}).unwrap_err();println!("native HDR refusal: {} {}",err.code,err.message);assert_eq!(err.code,"HDR_SIGNAL_REFUSED");assert!(!out.exists());
    aetherflow_headless::precision::set(&mut d,16).unwrap();let err=movie::video_only(&d,0,&out,(0,0),codec,&stop,|_|{}).unwrap_err();assert_eq!(err.code,"HDR_WORKING_PRECISION_REQUIRED");assert!(!out.exists());
    assert!(movie::video_only(&d,0,&out,(0,0),Codec::Hevc,&stop,|_|{}).is_err());assert!(!out.exists());
 }
}
