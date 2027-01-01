//! Per-layer video time mapping. Composition key times are independent of source
//! sample times; ordinary transforms/effects stay on the composition clock.
use crate::{document::{Document,Key,Layer,Time,Track},error,session::Command,Result};

pub const PROPERTY:&str="sourceTime";
pub const FEATURE:&str="footage-time-remap.v1";
pub fn enabled(layer:&Layer)->bool{layer.tracks.iter().any(|t|t.property==PROPERTY)}

pub fn source_duration(doc:&Document,layer:&Layer)->Option<f64>{
    if layer.scene_3d||layer.camera.is_some()||layer.light.is_some(){return None;}
    let item=doc.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()&&a.kind=="video")?;
    let d=item.duration?;
    (d.is_finite()&&d>0.&&d<=86400.).then_some(d)
}
pub fn eligible(doc:&Document,layer:&Layer)->bool{
    source_duration(doc,layer).is_some()
        && !crate::roto::attached(doc,layer)
        && !crate::tracking::read(doc).iter().any(|t|t.layer==layer.id)
        && !crate::camera_solve::read(doc).iter().any(|t|t.layer==layer.id)
}
pub fn valid_value(value:&serde_json::Value)->Result<()>{
    if value.as_f64().is_some_and(|v|v.is_finite()&&(0.0..=86400.).contains(&v)){Ok(())}
    else{Err(error("INVALID_VALUE",PROPERTY,"Source Time is a finite nonnegative number of source seconds"))}
}
pub fn validate_track(doc:&Document,layer:&Layer,track:&Track)->Result<()>{
    let duration=source_duration(doc,layer).ok_or_else(||error("UNSUPPORTED_FEATURE",&layer.id,"Time Remapping currently supports 2D video layers with known duration"))?;
    if !eligible(doc,layer){return Err(error("UNSUPPORTED_FEATURE",&layer.id,"Time Remapping requires untracked, non-Roto 2D video footage"));}
    if !doc.required_features.iter().any(|f|f==FEATURE){return Err(error("MISSING_FEATURE",&layer.id,"Source Time requires footage-time-remap.v1"));}
    for k in &track.keys{
        valid_value(&k.value)?;
        if k.value.as_f64().unwrap()>=duration{return Err(error("INVALID_TIME",&layer.id,"Source Time keys must fall before source end"));}
    }
    Ok(())
}
/// Recover simple authored rational source timestamps from f64 seconds (e.g.
/// NTSC frame fractions) before falling back to a 1ns timebase. This avoids
/// truncation of exact fractional frame boundaries into the previous sample.
pub fn time_from_seconds(seconds:f64)->Result<Time>{
    if !seconds.is_finite()||!(0.0..=86400.).contains(&seconds){return Err(error("INVALID_TIME",PROPERTY,"Source seconds outside permitted range"));}
    let mut x=seconds;
    let (mut p0,mut q0,mut p1,mut q1)=(0_i128,1_i128,1_i128,0_i128);
    for _ in 0..32{
        let a=x.floor() as i128;
        let p=a*p1+p0;let q=a*q1+q0;
        if q>1_000_000_000||p>9_000_000_000_000_000||q<=0{break;}
        if ((p as f64/q as f64)-seconds).abs()<=f64::EPSILON*seconds.abs().max(1.)*2. {
            return Time::wide(p,q);
        }
        (p0,q0,p1,q1)=(p1,q1,p,q);
        let rest=x-a as f64;
        if rest<=f64::EPSILON{break;}
        x=1./rest;
    }
    Time::new((seconds*1_000_000_000.).round() as i64,1_000_000_000)
}
/// Value curve uses the ordinary numeric evaluator and exact composition clock.
/// Outside authored key range uses the endpoint, not a loop or black frame.
pub fn mapped_time(layer:&Layer,at:Time)->Result<Option<Time>>{
    let Some(track)=layer.tracks.iter().find(|t|t.property==PROPERTY) else{return Ok(None);};
    let value=crate::evaluate::sample(track,at)?;
    valid_value(&value)?;
    Ok(Some(time_from_seconds(value.as_f64().unwrap())?))
}
fn ordinary_time(layer:&Layer,at:Time)->Result<Time>{
    layer.timing.as_ref().map_or(Ok(at),|timing|crate::evaluate::subtract_time(at,timing.start))
}
fn key(at:Time,source:Time)->Key{Key{time:at,value:serde_json::json!(source.seconds()),tangents:None}}
/// First and last actually visible composition-frame samples, respecting the
/// original half-open layer trim and media duration. No automatic extension.
fn endpoints(doc:&Document,layer:&Layer)->Result<(Time,Time,Time,Time)>{
    let c=doc.composition();
    let duration=source_duration(doc,layer).ok_or_else(||error("UNSUPPORTED_FEATURE",&layer.id,"Video duration unavailable"))?;
    let count=crate::editor::timeline_frames(doc)?;
    let (first,last)=crate::editor::clip_frames(doc,layer);
    let valid=|frame:i64|->Result<Option<(Time,Time)>>{
        let t=crate::evaluate::frame_time(c,frame)?;
        let source=ordinary_time(layer,t)?;
        let active=layer.timing.as_ref().is_none_or(|x|t.compare(x.in_point).is_ge()&&t.compare(x.out_point).is_lt()&&t.compare(x.start).is_ge());
        Ok((active&&source.num>=0&&source.seconds()<duration).then_some((t,source)))
    };
    let lo=(first.ceil() as i64-1).clamp(0,count-1);
    let hi=(last.ceil() as i64).clamp(0,count-1);
    let mut a=None;let mut b=None;
    for f in lo..=hi{
        if let Some(sample)=valid(f)?{a.get_or_insert(sample);b=Some(sample);}
    }
    let ((ta,sa),(tb,sb))=a.zip(b).ok_or_else(||error("INVALID_TIME",&layer.id,"Layer has no visible media sample within the composition"))?;
    Ok((ta,tb,sa,sb))
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action {Enable,Freeze,Reverse,Disable}
pub fn command(doc:&Document,id:&str,at:Time,action:Action)->Result<Command>{
    let layer=doc.composition().layers.iter().find(|l|l.id==id).ok_or_else(||error("MISSING_OBJECT",id,"Layer missing"))?;
    if action==Action::Disable{
        return Ok(Command::RemoveTrack{layer:id.into(),property:PROPERTY.into()});
    }
    if !eligible(doc,layer){return Err(error("UNSUPPORTED_FEATURE",id,"Time Remapping requires untracked, non-Roto 2D video footage"));}
    if action==Action::Enable&&enabled(layer){
        return Ok(Command::Track{layer:id.into(),value:layer.tracks.iter().find(|t|t.property==PROPERTY).unwrap().clone()});
    }
    let (interpolation,keys)=match action {
        Action::Enable|Action::Reverse=>{
            let (ta,tb,sa,sb)=endpoints(doc,layer)?;
            let (first,last)=if action==Action::Reverse{(sb,sa)}else{(sa,sb)};
            ("linear",if ta==tb{vec![key(ta,first)]}else{vec![key(ta,first),key(tb,last)]})
        }
        Action::Freeze=>{
            // Use the source time visible at the selected playhead, including
            // any earlier remap. No model/decoder launch on the UI thread.
            let sampled=crate::evaluate::source_time(layer,at)?;
            let duration=source_duration(doc,layer).unwrap();
            if !crate::evaluate::layer_enabled(layer,at)||sampled.num<0||sampled.seconds()>=duration{
                return Err(error("INVALID_TIME",id,"Move the playhead to a visible frame of this footage"));
            }
            ("hold",vec![key(at,sampled)])
        }
        Action::Disable=>unreachable!(),
    };
    Ok(Command::Track{layer:id.into(),value:Track{property:PROPERTY.into(),interpolation:interpolation.into(),keys}})
}

pub const FRAME_MIX_FEATURE:&str="footage-frame-mix.v1";
pub const FRAME_MIX_EXT:&str="org.aetherflow.footage-frame-mix.v1";
pub fn frame_mix(doc:&Document,layer:&Layer)->bool{
    enabled(layer)&&layer.source.as_deref().is_some_and(|source|
        doc.extensions.get(FRAME_MIX_EXT).and_then(|v|v.get(&layer.id)).and_then(|v|v.as_str())==Some(source))
}
fn insert_mix(doc:&mut Document,layer:&str,source:&str){
    if let Some(map)=doc.extensions.entry(FRAME_MIX_EXT.into()).or_insert_with(||serde_json::json!({})).as_object_mut(){
        map.insert(layer.into(),serde_json::json!(source));
    }
    crate::editor::feature(doc,FRAME_MIX_FEATURE);
}
pub fn set_frame_mix(doc:&Document,id:&str,on:bool)->Result<Command>{
    let layer=doc.composition().layers.iter().find(|l|l.id==id).ok_or_else(||error("MISSING_OBJECT",id,"Layer missing"))?;
    if on&&(!enabled(layer)||!eligible(doc,layer)){return Err(error("UNSUPPORTED_FEATURE",id,"Enable Time Remapping first"));}
    let mut next=doc.clone();
    if on {insert_mix(&mut next,id,layer.source.as_deref().unwrap());}
    else if let Some(map)=next.extensions.get_mut(FRAME_MIX_EXT).and_then(|v|v.as_object_mut()){map.remove(id);}
    next.validate()?;
    Ok(Command::ReplaceDocument{document:next})
}
pub fn copy_frame_mix(before:&Document,next:&mut Document,from:&str,to:&str){
    if let Some(layer)=before.compositions.iter().flat_map(|c|&c.layers).find(|l|l.id==from){
        if frame_mix(before,layer){insert_mix(next,to,layer.source.as_deref().unwrap());}
    }
}
pub fn prune(doc:&mut Document){
    use std::collections::BTreeMap;
    let retained:BTreeMap<_,_>=doc.compositions.iter().flat_map(|c|&c.layers)
        .filter(|l|frame_mix(doc,l)).filter_map(|l|l.source.clone().map(|s|(l.id.clone(),serde_json::json!(s)))).collect();
    if retained.is_empty(){doc.extensions.remove(FRAME_MIX_EXT);}
    else{doc.extensions.insert(FRAME_MIX_EXT.into(),serde_json::to_value(retained).unwrap());}
}
pub fn validate_frame_mix(doc:&Document)->Result<()>{
    if let Some(value)=doc.extensions.get(FRAME_MIX_EXT){
        let map=value.as_object().ok_or_else(||error("INVALID_VALUE",FRAME_MIX_EXT,"Frame Mix must be an object mapping layer IDs to source IDs"))?;
        if map.len()>4096||!map.values().all(|v|v.as_str().is_some())||!doc.required_features.iter().any(|f|f==FRAME_MIX_FEATURE){
            return Err(error("INVALID_VALUE",FRAME_MIX_EXT,"Frame Mix requires a bounded source-ID mapping and footage-frame-mix.v1"));
        }
        // Ignore disconnected metadata until the editor prunes it; never
        // apply a toggle to an unrelated source or a disabled remap.
    }
    Ok(())
}

/// Frame Mix consumes the two exact presentation samples from a verified
/// native interval. Inputs are already scene-linear premultiplied GPU frames.
pub(crate) fn gpu_frame_mix(
    path:&std::path::Path,time:Time,depth:u8,hdr:bool,cancelled:&dyn Fn()->bool,
)->Result<std::sync::Arc<crate::gpu_frame::GpuFrame>>{
    let pair=crate::media::decode_verified_mix_samples(path,time,cancelled)?;
    let upload=|frame:&crate::media::DecodedVideoFrame,key:&str|{
        crate::gpu_media::upload_video_frame_cached(key,frame,frame.display_size[0],frame.display_size[1],time,depth,hdr,cancelled)
    };
    let lower=upload(&pair.lower,&pair.lower_key)?;
    if let Some((next,key,weight))=pair.upper{
        let upper=upload(&next,&key)?;
        Ok(std::sync::Arc::new(crate::gpu_graph_ops::mix_adjustment(&lower,&upper,weight,cancelled)?))
    }else{Ok(lower)}
}

/// Independent reference route: use the same verified PTS bracket but mix
/// the existing CPU-decoded straight linear sources in premultiplied light.
pub(crate) fn reference_frame_mix(
    item:&crate::document::ProjectItem,time:Time,
)->Result<std::sync::Arc<crate::media::Raster>>{
    let path=std::path::Path::new(item.path.as_deref().ok_or_else(||error("INVALID_REFERENCE",&item.id,"Missing footage"))?);
    let identity=crate::media::gpu_source_cache_key(path)?;
    let pair=crate::media::decode_verified_mix_samples(path,time,&||false)?;
    let a=crate::media::raster_object(item,pair.lower.pts,None)?;
    let Some((upper,_,w))=pair.upper else{
        if crate::media::gpu_source_cache_key(path)?!=identity{return Err(error("MEDIA_CHANGED_DURING_READ",&item.id,"Frame Mix footage changed"));}
        return Ok(a);
    };
    let b=crate::media::raster_object(item,upper.pts,None)?;
    if crate::media::gpu_source_cache_key(path)?!=identity{return Err(error("MEDIA_CHANGED_DURING_READ",&item.id,"Frame Mix footage changed"));}
    if (a.width,a.height)!=(b.width,b.height){return Err(error("FRAME_MIX_UNSUPPORTED",&item.id,"Adjacent frames have different extents"));}
    let fetch=|r:&crate::media::Raster,i:usize|-> [f32;4]{
        if let Some(linear)=&r.linear{return linear[i];}
        let p=&r.rgba[4*i..4*i+4];
        let linear=|v:u8|{let x=v as f32/255.;if x<=0.04045{x/12.92}else{((x+0.055)/1.055).powf(2.4)}};
        [linear(p[0]),linear(p[1]),linear(p[2]),p[3] as f32/255.]
    };
    let count=a.width as usize*a.height as usize;
    let mut linear=Vec::with_capacity(count);
    for i in 0..count{
        let x=fetch(&a,i);let y=fetch(&b,i);
        let alpha=x[3]*(1.-w)+y[3]*w;
        let mut pixel=[0.,0.,0.,alpha];
        if alpha>0.{for channel in 0..3{pixel[channel]=(x[channel]*x[3]*(1.-w)+y[channel]*y[3]*w)/alpha;}}
        linear.push(pixel);
    }
    // Renderer consumes linear; provide a correctly encoded RGBA proxy too.
    let mut rgba=Vec::with_capacity(count*4);
    for p in &linear{
        let srgb=|v:f32|{let v=v.clamp(0.,1.);((if v<=0.0031308{v*12.92}else{1.055*v.powf(1./2.4)-0.055})*255.).round() as u8};
        rgba.extend([srgb(p[0]),srgb(p[1]),srgb(p[2]),(p[3].clamp(0.,1.)*255.).round() as u8]);
    }
    Ok(std::sync::Arc::new(crate::media::Raster{width:a.width,height:a.height,rgba,linear:Some(linear)}))
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{document::{ProjectItem,TemporalTangents,TemporalMode},editor,evaluate,session::Session,storage};
    fn fixture(video:&std::path::Path)->(Document,String){
        let mut doc=editor::blank();
        let c=doc.composition_mut();
        c.width=64;c.height=64;c.fps=Time::new(4,1).unwrap();c.duration=Time::new(2,1).unwrap();
        c.layers.clear();c.layer_order.clear();
        doc.assets.push(ProjectItem{primitive:None,path_geometry:None,shape:None,path:Some(video.display().to_string()),duration:Some(1.5),id:"timing-video".into(),name:"Synthetic video".into(),kind:"video".into(),size:[64.,64.],color_linear:[1.;4]});
        editor::feature(&mut doc,"project-items.v1");
        editor::feature(&mut doc,"media-sources.v1");
        let (id,Command::ReplaceDocument{document})=editor::instance_at(&doc,"timing-video",0).unwrap()else{panic!("instance")};
        (document,id)
    }
    fn apply(s:&mut Session,id:&str,action:Action,t:Time){
        let cmd=command(s.document(),id,t,action).unwrap();
        s.apply(s.revision(),&[cmd]).unwrap();
    }
    fn layer<'a>(s:&'a Session,id:&str)->&'a Layer{s.document().composition().layers.iter().find(|l|l.id==id).unwrap()}
    #[test]
    fn source_time_reversal_hold_keys_and_history_are_independent_of_comp_timing(){
        let (doc,id)=fixture(std::path::Path::new("/tmp/afs-synthetic-timing-placeholder.mov"));
        let mut session=Session::new(doc.clone()).unwrap();
        let at=Time::new(1,2).unwrap();
        let before=layer(&session,&id).clone();
        assert_eq!(evaluate::source_time(&before,at).unwrap(),at);
        apply(&mut session,&id,Action::Enable,at);
        assert_eq!(evaluate::source_time(layer(&session,&id),at).unwrap(),at);
        let enabled_doc=session.document().clone();
        assert_eq!(layer(&session,&id).timing,before.timing);
        apply(&mut session,&id,Action::Reverse,at);
        let rev=layer(&session,&id);
        assert_eq!(evaluate::source_time(rev,Time::new(0,1).unwrap()).unwrap(),Time::new(5,4).unwrap());
        assert_eq!(evaluate::source_time(rev,Time::new(5,4).unwrap()).unwrap(),Time::new(0,1).unwrap());
        assert_eq!(evaluate::source_time(rev,at).unwrap(),Time::new(3,4).unwrap());
        apply(&mut session,&id,Action::Freeze,at);
        assert_eq!(evaluate::source_time(layer(&session,&id),Time::new(1,1).unwrap()).unwrap(),Time::new(3,4).unwrap());
        assert_eq!(layer(&session,&id).timing,before.timing);
        session.undo(session.revision()).unwrap();
        session.undo(session.revision()).unwrap();
        assert_eq!(session.document(),&enabled_doc);
        // Distinct Hold and weighted/Bezier use the same numerical source
        // track and graph contract; invalid source values fail atomically.
        let l=layer(&session,&id);
        let mut track=l.tracks.iter().find(|t|t.property==PROPERTY).unwrap().clone();
        track.keys[0].tangents=Some(TemporalTangents{outgoing_mode:Some(TemporalMode::Hold),..Default::default()});
        session.apply(session.revision(),&[Command::Track{layer:id.clone(),value:track}]).unwrap();
        assert_eq!(evaluate::source_time(layer(&session,&id),at).unwrap(),Time::new(0,1).unwrap());
        let before=session.document().clone();
        let bad=editor::property(layer(&session,&id),PROPERTY,serde_json::json!(2.0),at,true);
        assert!(session.apply(session.revision(),&[bad]).is_err());
        assert_eq!(session.document(),&before);
        assert_eq!(time_from_seconds(1001.0/30000.).unwrap(),Time::new(1001,30000).unwrap());
        assert_eq!(time_from_seconds(2002.0/30000.).unwrap(),Time::new(1001,15000).unwrap());
        apply(&mut session,&id,Action::Disable,at);
        assert_eq!(evaluate::source_time(layer(&session,&id),at).unwrap(),at);
        assert!(layer(&session,&id).tracks.iter().all(|t|t.property!=PROPERTY));
    }
    #[test]
    fn source_time_frame_mix_toggle_survives_duplicate_and_reopen_and_prunes_when_disabled(){
        let (doc,id)=fixture(std::path::Path::new("/tmp/afs-synthetic-timing-placeholder.mov"));
        let mut s=Session::new(doc).unwrap();
        let t=Time::new(0,1).unwrap();
        apply(&mut s,&id,Action::Enable,t);
        let cmd=set_frame_mix(s.document(),&id,true).unwrap();
        s.apply(s.revision(),&[cmd]).unwrap();
        assert!(frame_mix(s.document(),layer(&s,&id)));
        let (copy,commands)=editor::duplicate(s.document(),&id).unwrap();
        s.apply(s.revision(),&commands).unwrap();
        assert!(frame_mix(s.document(),layer(&s,&copy)));
        let parsed=Document::parse(&s.document().serialize().unwrap()).unwrap();
        assert_eq!(&parsed,s.document());
        apply(&mut s,&id,Action::Disable,t);
        assert!(!frame_mix(s.document(),layer(&s,&id)));
        assert!(frame_mix(s.document(),layer(&s,&copy)));
        assert!(s.document().extensions[FRAME_MIX_EXT].get(&id).is_none());
    }

    #[cfg(target_os="macos")]
    fn write_artist_fixture(video:&std::path::Path){
        let Some(root)=std::env::var_os("AF_RETIME_FIXTURE").map(std::path::PathBuf::from)else{return;};
        assert!(root.is_absolute());
        std::fs::create_dir_all(root.join("Media")).unwrap();
        let media=root.join("Media").join("Timing-Colors.mov");
        // Never overwrite an existing fixture/user file.
        let mut input=std::fs::File::open(video).unwrap();
        let mut output=std::fs::OpenOptions::new().create_new(true).write(true).open(&media).unwrap();
        std::io::copy(&mut input,&mut output).unwrap();output.sync_all().unwrap();
        let (mut doc,id)=fixture(&media);
        doc.composition_mut().name="Footage · Time Remap & Frame Mix".into();
        let mut session=Session::new(doc).unwrap();
        let zero=Time::new(0,1).unwrap();
        apply(&mut session,&id,Action::Enable,zero);
        let extend=editor::set_clip(session.document(),&id,0,8,0).unwrap();
        session.apply(session.revision(),&[extend]).unwrap();
        let mut track=Track{property:PROPERTY.into(),interpolation:"linear".into(),keys:vec![
            key(zero,zero),key(Time::new(1,2).unwrap(),Time::new(1,2).unwrap()),
            key(Time::new(1,1).unwrap(),Time::new(1,1).unwrap()),
            key(Time::new(5,4).unwrap(),Time::new(1,2).unwrap()),
            key(Time::new(7,4).unwrap(),Time::new(1,2).unwrap()),
        ]};
        track.keys[3].tangents=Some(TemporalTangents{outgoing_mode:Some(TemporalMode::Hold),..Default::default()});
        session.apply(session.revision(),&[Command::Track{layer:id.clone(),value:track}]).unwrap();
        let mix=set_frame_mix(session.document(),&id,true).unwrap();
        session.apply(session.revision(),&[mix]).unwrap();
        let project=root.join("Time-Remap-Frame-Mix.afp");
        storage::atomic_write_new(&project,&storage::project_bytes(session.document(),&project).unwrap()).unwrap();
        let doc=storage::open(&project).unwrap();
        assert!(frame_mix(&doc,doc.composition().layers.iter().find(|l|l.id==id).unwrap()));
        println!("AF_RETIME_FIXTURE {} · {}",project.display(),media.display());
    }
    #[cfg(target_os="macos")]
    #[test]
    #[ignore="requires ffmpeg, the native movie helper and Metal"]
    fn native_source_time_and_verified_frame_mix_render_known_silent_frames(){
        let root=std::env::temp_dir().join(format!("afs-time-remap-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let raw=root.join("colors.rgb");
        let video=root.join("colors.mov");
        let pixels=[[255u8,0,0],[0,255,0],[0,0,255]].into_iter().flat_map(|rgb|std::iter::repeat(rgb).take(64*64)).flatten().collect::<Vec<_>>();
        std::fs::write(&raw,pixels).unwrap();
        let output=std::process::Command::new("ffmpeg").args(["-hide_banner","-loglevel","error","-f","rawvideo","-pixel_format","rgb24","-video_size","64x64","-framerate","2","-i"]).arg(&raw)
            .args(["-frames:v","3","-an","-c:v","libx264","-pix_fmt","yuv420p","-bf","0","-g","1","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709"]).arg(&video).output().unwrap();
        assert!(output.status.success(),"{:?}",String::from_utf8_lossy(&output.stderr));
        let (doc,id)=fixture(&video);
        let mut session=Session::new(doc).unwrap();
        let draw=|doc:&Document,t:Time|{
            let frame=crate::render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();
            frame.pixels[32*64+32]
        };
        let zero=Time::new(0,1).unwrap();let half=Time::new(1,2).unwrap();let quarter=Time::new(1,4).unwrap();let one=Time::new(1,1).unwrap();
        let red=draw(session.document(),zero);
        let green=draw(session.document(),half);
        let blue=draw(session.document(),one);
        assert!(red[0]>0.8&&red[1]<0.1&&green[1]>0.8&&blue[2]>0.8);
        let helper=crate::movie::helper().expect("native afs-movie helper adjacent to test executable");
        let baseline_path=root.join("baseline.afp");
        storage::atomic_write(&baseline_path,&storage::project_bytes(session.document(),&baseline_path).unwrap(),storage::Fault::None).unwrap();
        let baseline_plan=std::process::Command::new(&helper).arg("audio-plan").arg(&baseline_path).output().unwrap();
        assert!(baseline_plan.status.success());
        let baseline_plan:serde_json::Value=serde_json::from_slice(&baseline_plan.stdout).unwrap();
        assert_eq!(baseline_plan.as_array().unwrap().len(),1);
        apply(&mut session,&id,Action::Enable,zero);
        let cmd=set_frame_mix(session.document(),&id,true).unwrap();
        session.apply(session.revision(),&[cmd]).unwrap();
        let blended=draw(session.document(),quarter);
        for i in 0..4{assert!((blended[i]-(red[i]+green[i])*0.5).abs()<0.02,"channel {i}: {blended:?} expected endpoints {red:?} / {green:?}");}
        let legacy=draw(session.document(),zero);
        assert_eq!(legacy,red);
        // Save/open preserves the same native source identity/mix.
        let p=root.join("timing.afp");
        storage::atomic_write(&p,&storage::project_bytes(session.document(),&p).unwrap(),storage::Fault::None).unwrap();
        assert_eq!(draw(&storage::open(&p).unwrap(),quarter),blended);
        let plan=std::process::Command::new(helper).arg("audio-plan").arg(&p).output().unwrap();
        assert!(plan.status.success(),"native audio plan: {}",String::from_utf8_lossy(&plan.stderr));
        let plan:serde_json::Value=serde_json::from_slice(&plan.stdout).unwrap();
        // Shared Swift plan is used by both mixAudio and playAudio.
        assert!(plan.as_array().is_some_and(|entries|entries.is_empty()),"{plan}");

        apply(&mut session,&id,Action::Freeze,half);
        assert_eq!(draw(session.document(),zero),green);
        apply(&mut session,&id,Action::Reverse,zero);
        assert_eq!(draw(session.document(),Time::new(5,4).unwrap()),red);
        // Last source interval has no following frame: verified terminal hold.
        assert_eq!(draw(session.document(),zero),blue);
        write_artist_fixture(&video);
    }
}
