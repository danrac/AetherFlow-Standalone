use aetherflow_headless::{
    color_finishing::{self,OutputProfile,ProofView,ToneMapping},
    document::{Document,Time},editor,export::{self,ImageFormat},
    gpu_display, gpu_frame::GpuFrame,render::{self,Image,ImageRole},storage,
};
use std::{path::{Path,PathBuf},sync::atomic::AtomicBool};
const WIDTH:u32=256;const HEIGHT:u32=64;
const VALUES:[f32;8]=[0.,0.18,0.6,1.,2.,4.,8.,16.];
fn patches()->Image{
    let mut pixels=vec![];
    for y in 0..HEIGHT{for x in 0..WIDTH{
        let v=VALUES[(x/32)as usize];
        let (rgb,a)=match y/16 {
            0=>([v;3],1.),
            1=>([v,v*0.5,v*0.2],1.),
            2=>([v,v*0.5,v*0.2],0.5),
            _=>([0.;3],0.),
        };
        pixels.push([rgb[0]*a,rgb[1]*a,rgb[2]*a,a]);
    }}
    Image{role:ImageRole::Color,width:WIDTH,height:HEIGHT,time:Time::new(0,1).unwrap(),pixels}
}
fn oracle(rgb:[f32;3],ev:f64,filmic:bool)->[f64;3]{
    let out=rgb.map(|v|f64::from(v)*2f64.powf(ev));
    let max=out.into_iter().fold(0.,f64::max);
    if filmic&&max>0.6{
        let delta=max-0.6;
        let y=0.6+0.4*delta/(0.4+delta);
        out.map(|v|v/max*y)
    }else{out}
}
fn srgb(l:f64)->f64{if l<=0.0031308 {12.92*l}else{1.055*l.powf(1./2.4)-0.055}}
fn rec709(l:f64)->f64{if l<0.018{4.5*l}else{1.099*l.powf(0.45)-0.099}}
fn q(x:f64,n:f64)->i64{(x.clamp(0.,1.)*n).round()as i64}
fn output_dir(name:&str)->PathBuf{
    let p=std::env::var_os("AF_TONE_PROOFS").map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join(format!("tone-proofs-{}",uuid::Uuid::new_v4()))).join(name);
    std::fs::create_dir_all(&p).unwrap();p
}
fn read_display(frame:&GpuFrame,display:&gpu_display::GpuDisplayTexture)->Vec<u8>{
    let context=frame.context();let row=display.width()*4;let stride=row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)*wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf=context.device.create_buffer(&wgpu::BufferDescriptor{label:Some("native SDR display proof"),size:u64::from(stride)*u64::from(display.height()),usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
    let mut cmd=context.device.create_command_encoder(&Default::default());
    cmd.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:display.texture(),mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},
        wgpu::TexelCopyBufferInfo{buffer:&buf,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:Some(display.height())}},
        wgpu::Extent3d{width:display.width(),height:display.height(),depth_or_array_layers:1});
    let submitted=context.queue.submit([cmd.finish()]);let (tx,rx)=std::sync::mpsc::channel();
    buf.slice(..).map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
    context.device.poll(wgpu::PollType::Wait{submission_index:Some(submitted),timeout:Some(std::time::Duration::from_secs(30))}).unwrap();
    rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap().unwrap();
    let m=buf.slice(..).get_mapped_range().unwrap();let mut out=vec![];
    for y in 0..display.height()as usize{let start=y*stride as usize;out.extend_from_slice(&m[start..start+row as usize]);}
    out
}
#[test]
#[ignore="actual native GPU display and SDR encoded patches"]
fn native_sdr_tone_display_and_export_match_hdr_color_alpha_patches(){
    let out=output_dir("Patches");let source=patches();let frame=GpuFrame::upload_image(&source,32,true).unwrap();
    let stop=AtomicBool::new(false);let tone=ToneMapping::from_ev(0.,true).unwrap();
    let plain=gpu_display::prepare_sized(&frame,WIDTH,HEIGHT,Some([0.;3]),&||false).unwrap();
    let legacy=gpu_display::prepare_sized_with_tone(&frame,WIDTH,HEIGHT,Some([0.;3]),ProofView::Legacy,ToneMapping::default(),&||false).unwrap();
    let old=read_display(&frame,&plain);assert_eq!(old,read_display(&frame,&legacy));
    image::RgbaImage::from_raw(WIDTH,HEIGHT,old).unwrap().save(out.join("Viewer Legacy.png")).unwrap();
    let mut results=vec![];
    for (name,look) in [("Legacy",ToneMapping::default()),("Filmic",tone),("Exposure minus 1",ToneMapping::from_ev(-1.,false).unwrap()),("Exposure plus 1 Filmic",ToneMapping::from_ev(1.,true).unwrap())]{
        let display=gpu_display::prepare_sized_with_tone(&frame,WIDTH,HEIGHT,Some([0.;3]),ProofView::Legacy,look,&||false).unwrap();
        let displayed=read_display(&frame,&display);
        let detail=gpu_display::prepare_viewport_frame_with_tone(&frame,[0.,0.],1.,Some([0.;3]),ProofView::Legacy,look,&||false).unwrap();
        assert_eq!(read_display(&frame,&detail),displayed);
        image::RgbaImage::from_raw(WIDTH,HEIGHT,displayed.clone()).unwrap().save(out.join(format!("Viewer {name}.png"))).unwrap();
        for fmt in [ImageFormat::Png8,ImageFormat::Png16,ImageFormat::Tiff8,ImageFormat::Tiff16]{
          for profile in [OutputProfile::Srgb,OutputProfile::DisplayP3,OutputProfile::Rec709]{
            let bytes=export::gpu_image_bytes_profile_tone(&frame,fmt,profile,look,None,&stop).unwrap();
            let path=out.join(format!("{name}-{}-{}.{}",profile.id(),fmt.label().replace(' ',"-"),fmt.extension()));
            std::fs::write(&path,&bytes).unwrap();
            let im=image::open(&path).unwrap().to_rgba16();
            let eight=matches!(fmt,ImageFormat::Png8|ImageFormat::Tiff8);let levels=if eight{255.}else{65535.};
            let mut sample=vec![];
            for y in [8,24,40,56]{for i in 0..8{
                let x=i*32+16;let a=source.pixels[(y*WIDTH+x)as usize][3];
                let prem=source.pixels[(y*WIDTH+x)as usize];let straight=if a>0.{[prem[0]/a,prem[1]/a,prem[2]/a]}else{[0.;3]};
                let expected=oracle(straight,look.exposure_ev(),look.filmic);
                let encoded=match profile{OutputProfile::DisplayP3=>[
                    0.8224619687*expected[0]+0.1775380313*expected[1],0.03319419885*expected[0]+0.9668058011*expected[1],
                    0.01708263072*expected[0]+0.07239744066*expected[1]+0.9105199286*expected[2]].map(srgb),
                    OutputProfile::Rec709=>expected.map(rec709),_=>expected.map(srgb)};
                let p=im.get_pixel(x,y).0;let actual=p.map(|v|if eight {i64::from(v/257)}else{i64::from(v)});
                for k in 0..3{assert!((actual[k]-q(encoded[k],levels)).abs()<=if eight{1}else{3},"{name} {profile:?} {fmt:?} {x},{y}: {actual:?} expected {encoded:?}");}
                assert!((actual[3]-q(f64::from(a),levels)).abs()<=1);
                if profile==OutputProfile::Srgb&&fmt==ImageFormat::Png8{
                    let j=((y*WIDTH+x)*4)as usize;
                    for k in 0..3{
                      // Legacy clamps after compositing background; opted-in
                      // display clips straight SDR before compositing UI black.
                      let linear=if look.is_default(){expected[k]}else{expected[k].clamp(0.,1.)};
                      let display_expected=q(srgb(linear*f64::from(a)),255.);
                      assert!((i64::from(displayed[j+k])-display_expected).abs()<=1,"display vs SDR oracle {name} {x},{y}");
                      if a==1.{assert!((i64::from(displayed[j+k])-actual[k]).abs()<=1);}
                    }
                    if y==8{sample.push(actual[0]);}
                }
            }}
            if profile==OutputProfile::Srgb&&fmt==ImageFormat::Png8{results.push((name,sample));}
          }
        }
    }
    println!("Actual SDR eight grayscale patch values {results:?}");
    assert_eq!(results[0].1[3..],vec![255;5]);assert!(results[1].1[3..].windows(2).all(|v|v[0]<v[1]));
    for profile in [OutputProfile::Legacy,OutputProfile::Linear709,OutputProfile::LinearP3,OutputProfile::Linear2020]{
        let off=export::gpu_image_bytes_profile(&frame,ImageFormat::Exr32,profile,None,&stop).unwrap();
        let on=export::gpu_image_bytes_profile_tone(&frame,ImageFormat::Exr32,profile,tone,None,&stop).unwrap();
        assert_eq!(off,on,"raw float EXR untouched");
    }
    let numeric=Image{role:ImageRole::Height,..source.clone()};let data=GpuFrame::upload_image(&numeric,32,true).unwrap();
    assert_eq!(export::gpu_image_bytes_profile(&data,ImageFormat::Png16,OutputProfile::Legacy,None,&stop).unwrap(),
        export::gpu_image_bytes_profile_tone(&data,ImageFormat::Png16,OutputProfile::Legacy,tone,None,&stop).unwrap());
    assert_eq!(frame.readback_image().unwrap().pixels,source.pixels);
}
fn fixture(root:&Path)->Document{
    let source=patches();let exr=root.join("Scene Linear HDR Test.exr");
    let straight=source.pixels.iter().flat_map(|p|{let a=p[3];if a>0.{[p[0]/a,p[1]/a,p[2]/a,a]}else{[0.;4]}}).collect::<Vec<_>>();
    image::Rgba32FImage::from_raw(WIDTH,HEIGHT,straight).unwrap().save(&exr).unwrap();
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=WIDTH;c.height=HEIGHT;
    let item=aetherflow_headless::media::import(&exr,&root.join("Media"),"linear-hdr".into()).unwrap();d.assets.push(item);
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    aetherflow_headless::precision::set(&mut d,32).unwrap();aetherflow_headless::source_color::set(&mut d,"linear-hdr",aetherflow_headless::source_color::Interpretation::Linear709).unwrap();
    let (_,aetherflow_headless::session::Command::ReplaceDocument{document})=editor::instance(&d,"linear-hdr").unwrap()else{panic!()};d=document;
    d.validate().unwrap();d
}
#[test]
#[ignore="native actual authored composition, still sequence and movie encoders"]
fn native_sdr_tone_composition_sequence_exr_and_movie_proof(){
    let out=output_dir("Composition");let base=fixture(&out);
    let stop=AtomicBool::new(false);let draw=|d:&Document|render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap();
    let source=draw(&base).readback_image().unwrap();let original=patches();let err=source.pixels.iter().zip(original.pixels).flat_map(|(a,b)|[0,1,2,3].map(|i|(a[i]-b[i]).abs())).fold(0f32,f32::max);
    assert!(err<0.001,"actual EXR ingest {err}");
    let mut d=base.clone();let tone=ToneMapping::from_ev(0.,true).unwrap();d.composition_mut().render_engine.tone_mapping=tone;
    for f in ["render-engine-properties.v1",color_finishing::TONE_FEATURE]{editor::feature(&mut d,f);}
    let mut invalid=d.clone();invalid.required_features.retain(|f|f!=color_finishing::TONE_FEATURE);assert!(invalid.validate().is_err());
    let path=out.join("Editable Tone Mapping Chart.afp");storage::SaveTarget::new(path.clone()).unwrap().save(&d,storage::Fault::None).unwrap();d=storage::open(&path).unwrap();
    assert_eq!(draw(&d).readback_image().unwrap().pixels,source.pixels,"composition look never modifies authored linear render");
    let display=gpu_display::prepare_sized_with_tone(&draw(&d),WIDTH,HEIGHT,Some([0.;3]),ProofView::Legacy,tone,&||false).unwrap();
    let actual=read_display(&draw(&d),&display);image::RgbaImage::from_raw(WIDTH,HEIGHT,actual.clone()).unwrap().save(out.join("Actual Composition Viewer.png")).unwrap();
    color_finishing::set_output(&mut d,OutputProfile::Srgb).unwrap();export::set_image_format(&mut d,ImageFormat::Png8);
    let seq=out.join("SDR PNG Sequence");let report=export::sequence_gpu(&d,0,&seq,0,0,&stop,|_|{}).unwrap();assert_eq!(report.status,"complete");assert_eq!(report.sdr_tone_mapping,Some(tone));
    let png=image::open(seq.join("frame-000000.png")).unwrap().to_rgba8();
    for i in 0..8{let x=i*32+16;assert!(actual[((8*WIDTH+x)*4)as usize].abs_diff(png.get_pixel(x,8).0[0])<=1);}
    let mut raw=d.clone();export::set_image_format(&mut raw,ImageFormat::Exr32);color_finishing::set_output(&mut raw,OutputProfile::Linear709).unwrap();
    let report=export::sequence_gpu(&raw,0,&out.join("Raw EXR Sequence"),0,0,&stop,|_|{}).unwrap();assert_eq!(report.sdr_tone_mapping,None);
    let raw_image=image::open(out.join("Raw EXR Sequence/frame-000000.exr")).unwrap().to_rgba32f();
    for i in 0..8{assert!((raw_image.get_pixel(i*32+16,8).0[0]-VALUES[i as usize]).abs()<0.001);}
    let intermediate=out.join("Native Movie Intermediates");export::sequence_gpu_movie_intermediates(&d,0,&intermediate,0,0,&stop,|_|{}).unwrap();
    assert_eq!(std::fs::read(intermediate.join("frame-000000.png")).unwrap(),std::fs::read(seq.join("frame-000000.png")).unwrap());
    // Actual codecs (not just intermediate metadata). Gray patch centers
    // avoid chroma subsampling ambiguity; lossy codec tolerance explicit.
    for profile in [OutputProfile::Srgb,OutputProfile::Rec709]{
      let mut movie=d.clone();color_finishing::set_output(&mut movie,profile).unwrap();
      for codec in aetherflow_headless::movie::Codec::ALL{
        let dest=out.join(format!("{}-{}.{}",profile.id(),codec.id(),codec.extension()));
        let result=aetherflow_headless::movie::video_only(&movie,0,&dest,(0,0),codec,&stop,|_|{}).unwrap();
        assert!(result.status.starts_with("complete"));assert_eq!(result.sdr_tone_mapping,Some(tone));
        let decoded=std::process::Command::new("ffmpeg").args(["-v","error","-i"]).arg(&dest).args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgba","-"]).output().unwrap();
        assert!(decoded.status.success());assert_eq!(decoded.stdout.len(),(WIDTH*HEIGHT*4)as usize);
        let mut samples=vec![];
        for i in 0..8{let x=i*32+16;let j=((8*WIDTH+x)*4)as usize;let v=decoded.stdout[j];let lin=oracle([VALUES[i as usize];3],0.,true)[0];
            let expect=q(if profile==OutputProfile::Rec709{rec709(lin)}else{srgb(lin)},255.);
            assert!((i64::from(v)-expect).abs()<=12,"codec {codec:?} {profile:?} patch {i} actual {v} expected {expect}");samples.push(v);
        }
        println!("Actual SDR codec {codec:?} {profile:?} gray patch centers {samples:?}");
        assert!(samples[4]<samples[7]);
        image::RgbaImage::from_raw(WIDTH,HEIGHT,decoded.stdout).unwrap().save(dest.with_extension("decoded.png")).unwrap();
      }
    }
}

const GAMUT_COLORS:[[f32;3];8]=[[1.4,-0.1,0.05],[0.1,1.1,-0.1],[-0.1,0.3,1.3],[0.25,0.5,0.75],[1.22494,-0.042057,-0.019638],[0.2,0.2,0.2],[1.4,1.4,1.4],[-0.2,-0.2,-0.2]];
fn independent_target(v:[f32;3],p:OutputProfile)->([f64;3],[f64;3]){
 let c=v.map(f64::from);if p==OutputProfile::DisplayP3{([0.8224619687*c[0]+0.1775380313*c[1],0.03319419885*c[0]+0.9668058011*c[1],0.01708263072*c[0]+0.07239744066*c[1]+0.9105199286*c[2]],[0.2289745641,0.6917385218,0.0792869141])}else{(c,[0.2126390059,0.7151686788,0.0721923154])}
}
fn independent_fit(c:[f64;3],w:[f64;3])->[f64;3]{
 let y=c.into_iter().zip(w).map(|(a,b)|a*b).sum::<f64>();if y<=0.{return [0.;3]}if y>=1.{return [1.;3]}
 let low=c.into_iter().fold(f64::INFINITY,f64::min);let high=c.into_iter().fold(f64::NEG_INFINITY,f64::max);
 let factor=1./1f64.max((high-y)/(1.-y)).max((y-low)/y);
 c.map(|v|y+(v-y)*factor)
}
fn decode_sdr(v:f64,p:OutputProfile)->f64{
 if p==OutputProfile::Rec709{if v<0.081{v/4.5}else{((v+0.099)/1.099).powf(1./0.45)}}
 else if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}
}
#[test]
#[ignore="actual native target gamut compression, Viewer, editable still and high-bit movie output"]
fn native_sdr_gamut_fit_preserves_luminance_hue_and_movie_viewer_consistency(){
 let out=output_dir("Gamut");let exr=out.join("Signed Gamut Test.exr");let mut source=image::Rgba32FImage::new(WIDTH,HEIGHT);
 for (x,y,p) in source.enumerate_pixels_mut(){let v=GAMUT_COLORS[(x/32)as usize];*p=image::Rgba([v[0],v[1],v[2],if y<32{1.}else{0.5}]);}
 source.save(&exr).unwrap();let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=WIDTH;c.height=HEIGHT;
 d.assets.push(aetherflow_headless::media::import(&exr,&out.join("Media"),"signed-gamut".into()).unwrap());
 for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}aetherflow_headless::precision::set(&mut d,32).unwrap();aetherflow_headless::source_color::set(&mut d,"signed-gamut",aetherflow_headless::source_color::Interpretation::Linear709).unwrap();
 let (_,aetherflow_headless::session::Command::ReplaceDocument{document})=editor::instance(&d,"signed-gamut").unwrap()else{panic!()};d=document;
 let mut tone=ToneMapping::default();tone.gamut_compression=true;d.composition_mut().render_engine.tone_mapping=tone;
 for f in ["render-engine-properties.v1",color_finishing::TONE_FEATURE,color_finishing::GAMUT_FEATURE]{editor::feature(&mut d,f);}
 let path=out.join("Editable SDR Gamut Fit.afp");storage::SaveTarget::new(path.clone()).unwrap().save(&d,storage::Fault::None).unwrap();d=storage::open(&path).unwrap();
 let frame=render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap();let raw=frame.readback_image().unwrap();let stop=AtomicBool::new(false);
 for i in 0..8{let x=i*32+16;for k in 0..3{assert!((raw.pixels[8*WIDTH as usize+x][k]-GAMUT_COLORS[i][k]).abs()<0.0001);}}
 let displayed=read_display(&frame,&gpu_display::prepare_sized_with_tone(&frame,WIDTH,HEIGHT,Some([0.;3]),ProofView::Legacy,tone,&||false).unwrap());image::RgbaImage::from_raw(WIDTH,HEIGHT,displayed.clone()).unwrap().save(out.join("Actual Gamut Fit Viewer.png")).unwrap();
 let legacy=read_display(&frame,&gpu_display::prepare_sized_with_tone(&frame,WIDTH,HEIGHT,Some([0.;3]),ProofView::Legacy,ToneMapping::default(),&||false).unwrap());image::RgbaImage::from_raw(WIDTH,HEIGHT,legacy).unwrap().save(out.join("Actual Clip Viewer.png")).unwrap();
 for proof in [ProofView::DisplayP3,ProofView::Rec709Gamma24]{
   let display=read_display(&frame,&gpu_display::prepare_sized_with_tone(&frame,WIDTH,HEIGHT,Some([0.;3]),proof,tone,&||false).unwrap());
   let detail=read_display(&frame,&gpu_display::prepare_viewport_frame_with_tone(&frame,[0.,0.],1.,Some([0.;3]),proof,tone,&||false).unwrap());assert_eq!(display,detail);
   for (i,c) in GAMUT_COLORS.into_iter().enumerate(){
      let (target,w)=independent_target(c,if proof==ProofView::DisplayP3{OutputProfile::DisplayP3}else{OutputProfile::Rec709});let fit=independent_fit(target,w);
      let expected=if proof==ProofView::DisplayP3{
         let rgb=[1.224940176*fit[0]-0.224940176*fit[1],-0.042056955*fit[0]+1.042056955*fit[1],-0.019637554*fit[0]-0.078636046*fit[1]+1.0982736*fit[2]];
         independent_fit(rgb,[0.2126390059,0.7151686788,0.0721923154])
      }else{fit.map(|x|rec709(x).clamp(0.,1.).powf(2.4))};
      let j=(8*WIDTH as usize+i*32+16)*4;
      for k in 0..3{assert!((i64::from(display[j+k])-q(srgb(expected[k]),255.)).abs()<=1);}
   }
 }
 let mut errors=vec![];
 for p in [OutputProfile::Srgb,OutputProfile::DisplayP3,OutputProfile::Rec709]{
   let off=export::gpu_image_bytes_profile(&frame,ImageFormat::Png16,p,None,&stop).unwrap();let on=export::gpu_image_bytes_profile_tone(&frame,ImageFormat::Png16,p,tone,None,&stop).unwrap();let cpu=export::image_bytes_profile_tone(&raw,ImageFormat::Png16,p,tone,None).unwrap();
   std::fs::write(out.join(format!("{}-clip.png",p.id())),&off).unwrap();std::fs::write(out.join(format!("{}-fit.png",p.id())),&on).unwrap();
   let off=image::load_from_memory(&off).unwrap().to_rgba16();let on=image::load_from_memory(&on).unwrap().to_rgba16();let cpu=image::load_from_memory(&cpu).unwrap().to_rgba16();
   let tiff=export::gpu_image_bytes_profile_tone(&frame,ImageFormat::Tiff16,p,tone,None,&stop).unwrap();assert_eq!(on,image::load_from_memory(&tiff).unwrap().to_rgba16());
   let mut before_err=0f64;let mut after_err=0f64;
   for (i,v) in GAMUT_COLORS.into_iter().enumerate(){let (target,w)=independent_target(v,p);let expected=independent_fit(target,w);let y=target.into_iter().zip(w).map(|(a,b)|a*b).sum::<f64>().clamp(0.,1.);
      for row in [8u32,40]{let x=i as u32*32+16;let a=if row==8{1.}else{0.5};let new=on.get_pixel(x,row).0;let prior=off.get_pixel(x,row).0;let cp=cpu.get_pixel(x,row).0;
        for k in 0..3{let enc=if p==OutputProfile::Rec709{rec709(expected[k])}else{srgb(expected[k])};assert!((i64::from(new[k])-q(enc,65535.)).abs()<4);assert!(new[k].abs_diff(cp[k])<4);}
        assert_eq!(new[3],prior[3]);assert_eq!(new[3],q(a,65535.)as u16);
        if i==3||i==5{assert_eq!(new,prior,"in-gamut samples unchanged");}
        let lum=|c:[u16;4]|(0..3).map(|k|decode_sdr(f64::from(c[k])/65535.,p)*w[k]).sum::<f64>();
        if row==8{before_err=before_err.max((lum(prior)-y).abs());after_err=after_err.max((lum(new)-y).abs());}
      }
   }
   println!("{} max SDR target luminance error clipping {:.6} fit {:.6}",p.id(),before_err,after_err);assert!(after_err<0.0003);assert!(after_err<before_err*0.02);errors.push((p,before_err,after_err));
   if p==OutputProfile::Srgb{let eight=export::gpu_image_bytes_profile_tone(&frame,ImageFormat::Png8,p,tone,None,&stop).unwrap();let pixels=image::load_from_memory(&eight).unwrap().to_rgba8();for i in 0..8{let x=i*32+16;let j=((8*WIDTH+x)*4)as usize;for k in 0..3{assert!(displayed[j+k].abs_diff(pixels.get_pixel(x,8).0[k])<=1);}}}
   if p!=OutputProfile::Rec709{
      color_finishing::set_output(&mut d,p).unwrap();let dest=out.join(format!("{}-fit-prores4444.mov",p.id()));
      let report=aetherflow_headless::movie::video_only(&d,0,&dest,(0,0),aetherflow_headless::movie::Codec::Prores4444High,&stop,|_|{}).unwrap();
      assert_eq!(report.sdr_tone_mapping,Some(tone));
      let decoded=std::process::Command::new("ffmpeg").args(["-v","error","-i"]).arg(&dest).args(["-frames:v","1","-f","rawvideo","-pix_fmt","yuva444p12le","-"]).output().unwrap();assert!(decoded.status.success());let size=(WIDTH*HEIGHT)as usize;let codes:Vec<u16>=decoded.stdout.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect();let mut max=0f64;
      for (i,c) in GAMUT_COLORS.into_iter().enumerate(){let (target,w)=independent_target(c,p);let [r,g,b]=independent_fit(target,w).map(srgb);let l=0.2126*r+0.7152*g+0.0722*b;let expected=[(16.+219.*l)*16.,(128.+224.*(b-l)/(2.*(1.-0.0722)))*16.,(128.+224.*(r-l)/(2.*(1.-0.2126)))*16.];let index=8*WIDTH as usize+i*32+16;for k in 0..3{max=max.max((f64::from(codes[index+k*size])-expected[k]).abs());}}
      println!("{} high-bit actual codec gamut fit YUV error {max}",p.id());assert!(max<5.);
   }
 }
 assert_eq!(errors.len(),3);let plain=export::gpu_image_bytes_profile(&frame,ImageFormat::Exr32,OutputProfile::Linear2020,None,&stop).unwrap();let mapped=export::gpu_image_bytes_profile_tone(&frame,ImageFormat::Exr32,OutputProfile::Linear2020,tone,None,&stop).unwrap();assert_eq!(plain,mapped);
 let numeric=Image{role:ImageRole::Height,..raw.clone()};let num=GpuFrame::upload_image(&numeric,32,true).unwrap();assert_eq!(export::gpu_image_bytes_profile(&num,ImageFormat::Png16,OutputProfile::Legacy,None,&stop).unwrap(),export::gpu_image_bytes_profile_tone(&num,ImageFormat::Png16,OutputProfile::Legacy,tone,None,&stop).unwrap());
 assert_eq!(raw.pixels,render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap().pixels);
}
