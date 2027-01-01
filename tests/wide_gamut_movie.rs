use aetherflow_headless::{color_finishing::{self,OutputProfile},document::{Document,Time},editor,export,gpu_media,media,movie::{self,Codec},render,storage};
use std::{path::{Path,PathBuf},process::Command,sync::atomic::AtomicBool};
const W:u32=512;const H:u32=64;
const PATCHES:[[f64;3];8]=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.],[0.90,0.05,0.02],[0.05,0.90,0.10],[0.10,0.10,0.90],[0.30,0.50,0.80],[0.18,0.18,0.18]];
fn p3_to_709(p:[f64;3])->[f64;3]{[1.224940176*p[0]-0.224940176*p[1],-0.042056955*p[0]+1.042056955*p[1],-0.019637554*p[0]-0.078636046*p[1]+1.098273600*p[2]]}
fn srgb(v:f64)->f64{let v=v.clamp(0.,1.);if v<=0.0031308{12.92*v}else{1.055*v.powf(1./2.4)-0.055}}
fn fixture(root:&Path)->Document{
 let mut src=image::Rgba32FImage::new(W,H);
 for (x,y,p) in src.enumerate_pixels_mut(){let rgb=PATCHES[(x/64)as usize].map(|v|v as f32);*p=image::Rgba([rgb[0],rgb[1],rgb[2],if y<32{1.}else{0.5}]);}
 let exr=root.join("Native Linear P3 Chart.exr");src.save(&exr).unwrap();
 let mut d=editor::blank();let c=d.composition_mut();c.width=W;c.height=H;c.layers.clear();c.layer_order.clear();
 d.assets.push(media::import(&exr,&root.join("Media"),"linear-p3".into()).unwrap());
 for feature in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,feature);}
 aetherflow_headless::precision::set(&mut d,32).unwrap();
 aetherflow_headless::source_color::set(&mut d,"linear-p3",aetherflow_headless::source_color::Interpretation::LinearP3).unwrap();
 let (_,aetherflow_headless::session::Command::ReplaceDocument{document})=editor::instance(&d,"linear-p3").unwrap()else{panic!()};d=document;color_finishing::set_output(&mut d,OutputProfile::DisplayP3).unwrap();d.validate().unwrap();d
}
fn probe(path:&Path,codec:Codec,p3:bool)->Vec<u16>{
 let info=Command::new("ffprobe").args(["-v","error","-select_streams","v:0","-show_entries","stream=pix_fmt,color_space,color_transfer,color_primaries,color_range","-of","json"]).arg(path).output().unwrap();assert!(info.status.success());let j:serde_json::Value=serde_json::from_slice(&info.stdout).unwrap();let s=&j["streams"][0];let fmt=if codec.preserves_alpha(){"yuva444p12le"}else{"yuv422p10le"};
 assert_eq!(s["pix_fmt"],fmt);assert_eq!(s["color_space"],"bt709");assert_eq!(s["color_range"],"tv");assert_eq!(s["color_transfer"],"iec61966-2-1");assert_eq!(s["color_primaries"],if p3{"smpte432"}else{"bt709"});
 let raw=Command::new("ffmpeg").args(["-v","error","-i"]).arg(path).args(["-frames:v","1","-f","rawvideo","-pix_fmt",fmt,"-"]).output().unwrap();assert!(raw.status.success());raw.stdout.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect()
}
fn check_native_codes(yuv:&[u16],codec:Codec,p3:bool)->f64{
 let full=(W*H)as usize;let stride=if codec.preserves_alpha(){W as usize}else{W as usize/2};let chroma=stride*H as usize;let mul=if codec.preserves_alpha(){16.}else{4.};let mut max=0f64;
 for (i,color) in PATCHES.into_iter().enumerate(){for row in [10usize,50]{
   let a=if row==50&&!codec.preserves_alpha(){0.5}else{1.};
   let linear=if p3{color}else{p3_to_709(color).map(|v|v.clamp(0.,1.))};
   let [r,g,b]=linear.map(|v|srgb(v*a));let l=0.2126*r+0.7152*g+0.0722*b;
   let expected=[(16.+219.*l)*mul,(128.+224.*(b-l)/(2.*(1.-0.0722)))*mul,(128.+224.*(r-l)/(2.*(1.-0.2126)))*mul];
   let x=i*64+32;let p=row*W as usize+x;let u=row*stride+if codec.preserves_alpha(){x}else{x/2};
   let actual=[yuv[p],yuv[full+u],yuv[full+chroma+u]];
   for k in 0..3{max=max.max((f64::from(actual[k])-expected[k]).abs());}
   if codec.preserves_alpha(){let alpha=yuv[full+2*chroma+p];let expect=if row==50{2048.}else{4095.};assert!((f64::from(alpha)-expect).abs()<=2.,"actual decoded alpha={alpha}");}
 }}
 max
}
#[test]
#[ignore="actual native P3 EXR source, GPU gamut transform, ProRes codec, and tagged P3 reimport"]
fn native_p3_sdr_movie_preserves_outside_srgb_gamut_and_roundtrip(){
 let root=std::env::var_os("AF_P3_PROOFS").map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join(format!("native-p3-{}",uuid::Uuid::new_v4())));std::fs::create_dir(&root).unwrap();let mut d=fixture(&root);let path=root.join("Editable Native P3 Chart.afp");storage::SaveTarget::new(path.clone()).unwrap().save(&d,storage::Fault::None).unwrap();d=storage::open(&path).unwrap();
 for codec in Codec::ALL{assert!(!OutputProfile::DisplayP3.supports_movie_codec(codec));assert!(movie::video_only(&d,0,&root.join(format!("refused-{}.{}",codec.id(),codec.extension())),(0,0),codec,&AtomicBool::new(false),|_|{}).is_err());}
 let frame=render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap();let raw=frame.readback_image().unwrap();for i in 0..8{let actual=raw.pixels[(10*W as usize+i*64+32)as usize];let expected=p3_to_709(PATCHES[i]);for k in 0..3{assert!((f64::from(actual[k])-expected[k]).abs()<0.0002);}}
 assert!(raw.pixels[(10*W+32)as usize][0]>1.2);assert!(raw.pixels[(10*W+32)as usize][1]<0.);
 let stop=AtomicBool::new(false);
 for codec in [Codec::Prores422High,Codec::Prores4444High] {
    let staging=root.join(format!("{}-P3-Sequence",codec.id()));let report=export::sequence_gpu_movie_intermediates_for_codec(&d,0,&staging,0,0,&stop,|_|{},codec).unwrap();assert_eq!(report.output_color_profile,Some("display-p3"));assert_eq!(report.movie_intermediate_depth,Some(16));
    let png=image::open(staging.join("frame-000000.png")).unwrap().to_rgba16();
    for (i,v) in PATCHES.into_iter().enumerate(){let p=png.get_pixel(i as u32*64+32,10);for k in 0..3{assert!((f64::from(p.0[k])-srgb(v[k])*65535.).abs()<8.,"actual target-gamut PNG16 {i} channel{k}");}}
    let dest=root.join(format!("display-p3-{}.mov",codec.id()));let report=movie::video_only(&d,0,&dest,(0,0),codec,&stop,|_|{}).unwrap();assert!(report.status.starts_with("complete"),"{}",report.status);
    let sample=probe(&dest,codec,true);let max=check_native_codes(&sample,codec,true);println!("{} P3 legal YUV oracle max error {max} native codes",codec.id());assert!(max<6.);
    // A deliberately narrowed sRGB delivery is a separate genuine encode,
    // not relabeling the exact same RGB values under P3 metadata.
    let mut narrowed=d.clone();color_finishing::set_output(&mut narrowed,OutputProfile::Srgb).unwrap();let narrow_dest=root.join(format!("srgb-{}.mov",codec.id()));movie::video_only(&narrowed,0,&narrow_dest,(0,0),codec,&stop,|_|{}).unwrap();
    let narrow=probe(&narrow_dest,codec,false);let max=check_native_codes(&narrow,codec,false);println!("{} sRGB legal YUV oracle max error {max} native codes",codec.id());assert!(max<6.);
    assert_ne!(sample,narrow);
    let (decoded,key)=media::decode_gpu_video_source_with_key(&dest,Time::new(0,1).unwrap()).unwrap();
    assert!(gpu_media::upload_video_frame_cached(&key,&decoded,W,H,Time::new(0,1).unwrap(),32,false,&||false).is_err(),"tagged P3 may not silently enter legacy working mode");
    let imported=gpu_media::upload_video_frame_cached(&key,&decoded,W,H,Time::new(0,1).unwrap(),32,true,&||false).unwrap().readback_image().unwrap();
    let mut max=0f64;
    for (i,c) in PATCHES.into_iter().enumerate(){for row in [10usize,50]{
       let a=if row==50{0.5}else{1.};let expected=p3_to_709(c).map(|v|v*a);
       let p=imported.pixels[row*W as usize+i*64+32];
       for k in 0..3{max=max.max((f64::from(p[k])-expected[k]).abs());}
       assert!((f64::from(p[3])-if codec.preserves_alpha(){a}else{1.}).abs()<0.002);
    }}
    println!("{} actual P3 tagged movie reimport ({}) max scene-linear error {max}",codec.id(),decoded.decoder);assert!(max<0.012);
    assert!(imported.pixels[(10*W+32)as usize][0]>1.19);assert!(imported.pixels[(10*W+32)as usize][1]<0.);
    if codec==Codec::Prores422High{
        let mismatch=root.join("refused-P3-Rec709-transfer.mov");
        let m=Command::new("ffmpeg").args(["-v","error","-i"]).arg(&dest).args(["-c","copy","-color_primaries","smpte432","-color_trc","bt709","-colorspace","bt709"]).arg(&mismatch).output().unwrap();assert!(m.status.success());
        let meta=Command::new("ffprobe").args(["-v","error","-select_streams","v:0","-show_entries","stream=color_transfer,color_primaries","-of","json"]).arg(&mismatch).output().unwrap();
        let j:serde_json::Value=serde_json::from_slice(&meta.stdout).unwrap();assert_eq!(j["streams"][0]["color_primaries"],"smpte432");assert_eq!(j["streams"][0]["color_transfer"],"bt709");
        let (decoded,key)=media::decode_gpu_video_source_with_key(&mismatch,Time::new(0,1).unwrap()).unwrap();
        assert!(gpu_media::upload_video_frame_cached(&key,&decoded,W,H,Time::new(0,1).unwrap(),32,true,&||false).is_err(),"mismatched tagged P3 transfer must refuse");
    }

 }
 // Actual authored native audio mix retains selected wide primaries and
 // does not reinterpret or reduce the native high-precision video samples.
 let mut with_audio=d.clone();let audio=root.join("Tone.wav");
 let samples:Vec<i16>=(0..4410).map(|i|((i as f64*440.*std::f64::consts::TAU/44100.).sin()*2000.)as i16).collect();
 let len=(samples.len()*2)as u32;let mut wav=vec![];wav.extend(b"RIFF");wav.extend((36+len).to_le_bytes());wav.extend(b"WAVEfmt ");wav.extend(16u32.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(1u16.to_le_bytes());wav.extend(44100u32.to_le_bytes());wav.extend(88200u32.to_le_bytes());wav.extend(2u16.to_le_bytes());wav.extend(16u16.to_le_bytes());wav.extend(b"data");wav.extend(len.to_le_bytes());for sample in samples{wav.extend(sample.to_le_bytes());}std::fs::write(&audio,wav).unwrap();
 with_audio.assets.push(media::import(&audio,&root.join("Audio Media"),"native-tone-audio".into()).unwrap());
 let (_,aetherflow_headless::session::Command::ReplaceDocument{document})=editor::instance(&with_audio,"native-tone-audio").unwrap()else{panic!()};with_audio=document;
 let saved=root.join("P3 Chart with Audio.afp");storage::SaveTarget::new(saved.clone()).unwrap().save(&with_audio,storage::Fault::None).unwrap();aetherflow_headless::provenance::attach(&mut with_audio,&saved,true);
 for codec in [Codec::Prores422High,Codec::Prores4444High]{
    let actual=root.join(format!("display-p3-{}-audio.mov",codec.id()));let report=movie::video_only(&with_audio,0,&actual,(0,0),codec,&stop,|_|{}).unwrap();assert!(report.status.starts_with("complete"));
    let original=root.join(format!("display-p3-{}.mov",codec.id()));assert_eq!(probe(&actual,codec,true),probe(&original,codec,true),"P3 audio remux exact full native YUV/alpha");
    let info=Command::new("ffprobe").args(["-v","error","-select_streams","a:0","-show_entries","stream=codec_type","-of","json"]).arg(&actual).output().unwrap();let j:serde_json::Value=serde_json::from_slice(&info.stdout).unwrap();assert_eq!(j["streams"][0]["codec_type"],"audio");
    let origin=aetherflow_headless::provenance::from_render(&actual).unwrap();assert!(origin.same_legacy(&aetherflow_headless::provenance::get(&with_audio).unwrap()));
 }
 assert_eq!(raw.pixels,render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap().pixels);
}
#[test]
#[ignore="actual native GPU packed P3 source and untouched numeric/analysis upload modes"]
fn native_tagged_p3_packed_color_is_signed_and_numeric_bypasses(){
 use std::sync::Arc;use gpu_media::{AlphaMode,ChannelOrder,DecodedRaster};use media::{DecodedVideoFrame,DecodedVideoPixels};
 let time=Time::new(0,1).unwrap();let bytes:[u8;8]=[255,255,0,0,0,0,0,128];
 let make=|transfer|DecodedVideoFrame{pixels:DecodedVideoPixels::Packed(Arc::new(DecodedRaster{source_color:None,width:1,height:1,channels:4,sample_bits:16,transfer_srgb:true,source_transfer:transfer,source_primaries:3,channel_order:ChannelOrder::Native,alpha_mode:AlphaMode::Straight,bytes:Arc::from(bytes)})),pts:time,full_size:[1,1],pixel_aspect:1.,rotation_degrees:0,display_size:[1,1],decoder:"native-p3-packed-proof".into()};
 let d=make(3);let key=format!("p3-packed-{}",uuid::Uuid::new_v4());
 assert!(gpu_media::upload_video_frame_cached(&key,&d,1,1,time,32,false,&||false).is_err());
 assert!(gpu_media::upload_video_frame_cached(&key,&make(1),1,1,time,32,true,&||false).is_err());
 let actual=gpu_media::upload_video_frame_cached(&key,&d,1,1,time,32,true,&||false).unwrap().readback_image().unwrap().pixels[0];let alpha=32768./65535.;
 for (a,e) in actual.into_iter().zip([1.224940176*alpha,-0.042056955*alpha,-0.019637554*alpha,alpha]){assert!((f64::from(a)-e).abs()<0.0001);}
 let data=gpu_media::upload_video_frame_numeric_cached(&key,&d,1,1,time,16,false,&||false).unwrap().readback_image().unwrap().pixels[0];assert_eq!(data,[1.,0.,0.,1.]);
 let analysis=gpu_media::upload_video_frame_analysis_cached(&key,&d,1,1,time,32,false,&||false).unwrap().readback_image().unwrap().pixels[0];assert!((analysis[0]-1.).abs()<0.0001&&analysis[1]==0.&&analysis[2]==0.&&(f64::from(analysis[3])-alpha).abs()<0.0001);
}
