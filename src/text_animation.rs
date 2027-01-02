//! Per-instance Source Text. Literal keys are discrete strings; dynamic
//! outlines are generated in memory from the authorized native font catalog.
//! Static source assets and other instances are never replaced by sampling.
use crate::{document::{Document,Layer,Time,Track,Key},error,Result};
use std::{sync::{Arc,Mutex,OnceLock},collections::VecDeque,path::{Path,PathBuf}};

pub const PROPERTY:&str="sourceText";
pub const FEATURE:&str="source-text-keys.v1";
pub const MASK_FEATURE:&str="animated-text-masks.v1";
/// Only native authored text layers with no independent outer shape; masks
/// are stored in the base text layer coordinate frame, not a keyed glyph crop.
pub fn enroll_masks(doc:&mut Document){
    if doc.compositions.iter().flat_map(|c|&c.layers).any(|l|dynamic(l)&&!l.masks.is_empty()){crate::editor::feature(doc,MASK_FEATURE);}
}
pub const EXPRESSION_FEATURE:&str="source-text-expressions.v1";
const MAX_TEXT:usize=16384;
const MAX_OUTLINE:usize=4*1024*1024;
const OUTLINE_CACHE_BYTES:usize=16*1024*1024;
const GPU_CACHE_BYTES:u64=64*1024*1024;
fn bad(msg:impl std::fmt::Display)->crate::Error {error("SOURCE_TEXT_ERROR",PROPERTY,&msg.to_string())}
pub fn valid_string(value:&serde_json::Value)->Result<()>{
    let s=value.as_str().ok_or_else(||bad("Source Text requires a string"))?;
    if s.len()>MAX_TEXT||s.chars().any(|c|c.is_control()&&!matches!(c,'\n'|'\r'|'\t')) {return Err(bad("Source Text must be at most 16,384 UTF-8 bytes; only newline, carriage return and tab controls are allowed"));}
    Ok(())
}
pub fn eligible(doc:&Document,layer:&Layer)->bool {
    !layer.scene_3d && layer.extrusion.is_none() && (layer.masks.is_empty() || layer.shape.is_none()) &&
        layer.source.as_deref().is_some_and(|id|doc.assets.iter().any(|a|a.id==id&&a.kind=="text"&&a.path_geometry.is_none()&&a.shape.is_none()&&a.primitive.is_none())&&crate::text::source(doc,id).is_some())
}
pub fn tracked(layer:&Layer)->bool {layer.tracks.iter().any(|t|t.property==PROPERTY)}
pub fn expression_enabled(layer:&Layer)->bool {layer.expressions.get(PROPERTY).is_some_and(|e|e.enabled)}
pub fn dynamic(layer:&Layer)->bool {tracked(layer)||expression_enabled(layer)}
fn source(doc:&Document,layer:&Layer)->Result<crate::text::TextSource> {
    if !eligible(doc,layer){return Err(bad("Source Text animation requires native editable 2D text; a masked text layer cannot carry a separate outer shape"));}
    layer.source.as_deref().and_then(|id|crate::text::source(doc,id)).ok_or_else(||bad("Text metadata is missing"))
}
pub fn authored_at(doc:&Document,layer:&Layer,time:Time)->Result<String>{
    let base=source(doc,layer)?;
    if let Some(track)=layer.tracks.iter().find(|t|t.property==PROPERTY){
        let value=crate::evaluate::sample(track,layer.render_time.unwrap_or(time))?;
        valid_string(&value)?;
        Ok(value.as_str().unwrap().to_owned())
    } else {Ok(base.content)}
}
pub fn evaluated_at(doc:&Document,layer:&Layer,time:Time)->Result<String>{
    let time=layer.render_time.unwrap_or(time);
    let authored=authored_at(doc,layer,time)?;
    let Some(expression)=layer.expressions.get(PROPERTY).filter(|e|e.enabled) else {return Ok(authored);};
    let fps=doc.composition().fps;
    let n=time.num as i128*fps.num as i128;
    let d=time.den as i128*fps.den as i128;
    let frame=(n.div_euclid(d)).try_into().map_err(|_|bad("Source Text frame overflow"))?;
    let result=crate::expressions::evaluate_text_source(layer,expression,time,frame,&authored)?;
    valid_string(&serde_json::json!(&result))?;
    Ok(result)
}
/// Explicit, atomic timeline edit. The original item and text style remain
/// untouched. A first key extends backwards according to ordinary Hold rules.
pub fn key_command(doc:&Document,layer:&Layer,time:Time,content:&str)->Result<crate::session::Command>{
    source(doc,layer)?;
    let value=serde_json::json!(content);valid_string(&value)?;
    let mut track=layer.tracks.iter().find(|t|t.property==PROPERTY).cloned().unwrap_or(Track{property:PROPERTY.into(),interpolation:"hold".into(),keys:vec![]});
    let time=time.validated()?;
    if let Some(key)=track.keys.iter_mut().find(|k|k.time.compare(time).is_eq()){key.value=value;}
    else{track.keys.push(Key{time,value,tangents:None});track.keys.sort_by(|a,b|a.time.compare(b.time));}
    Ok(crate::session::Command::Track{layer:layer.id.clone(),value:track})
}
pub fn toggle_key(doc:&Document,layer:&Layer,time:Time)->Result<Vec<crate::session::Command>>{
    if let Some(track)=layer.tracks.iter().find(|t|t.property==PROPERTY) {
        if track.keys.iter().any(|k|k.time.compare(time).is_eq()){
            let mut next=track.clone();next.keys.retain(|k|!k.time.compare(time).is_eq());
            return Ok(vec![if next.keys.is_empty(){crate::session::Command::RemoveTrack{layer:layer.id.clone(),property:PROPERTY.into()}}
                else{crate::session::Command::Track{layer:layer.id.clone(),value:next}}]);
        }
    }
    Ok(vec![key_command(doc,layer,time,&authored_at(doc,layer,time)?)?])
}
/// Renderer never accepts an expression-provided path. Dynamic text only uses
/// the native platform font directories already exposed in the Font panel.
fn approved_font(path:&Path)->Result<(PathBuf,std::fs::Metadata)>{
    let canonical=path.canonicalize().map_err(|_|bad("Dynamic text font is missing; choose an installed font"))?;
    let mut roots=if cfg!(target_os="windows"){vec![PathBuf::from("C:/Windows/Fonts")]}
        else{vec![PathBuf::from("/System/Library/Fonts"),PathBuf::from("/Library/Fonts")]};
    if let Some(home)=std::env::var_os("HOME"){roots.push(PathBuf::from(home).join("Library/Fonts"));}
    let approved=roots.into_iter().filter_map(|r|r.canonicalize().ok()).any(|r|canonical.starts_with(r));
    if !approved || !canonical.extension().and_then(|x|x.to_str()).is_some_and(|x|matches!(x.to_ascii_lowercase().as_str(),"ttf"|"otf"|"ttc")){
        return Err(bad("Dynamic text requires a font in the native installed-font catalog"));
    }
    let meta=std::fs::metadata(&canonical).map_err(|_|bad("Cannot read installed text font"))?;
    if !meta.is_file()||meta.len()>64*1024*1024{return Err(bad("Dynamic text font must be a regular file at most 64 MiB"));}
    Ok((canonical,meta))
}
/// Native text source can participate in a live material only when its
/// portable outline and the installed face have an explicit bounded identity.
/// The existing project item remains the transitive permission principal.
pub(crate) fn material_source_identity(doc:&Document,asset:&crate::document::ProjectItem)->Option<(String,String)>{
    if asset.kind!="text"||asset.path_geometry.is_some()||asset.shape.is_some()||asset.primitive.is_some(){return None;}
    let style=crate::text::source(doc,&asset.id)?;
    let svg=Path::new(asset.path.as_deref()?);
    if !svg.extension()?.to_str()?.eq_ignore_ascii_case("svg"){return None;}
    let metadata=std::fs::metadata(svg).ok()?;
    if !metadata.is_file()||metadata.len()==0||metadata.len()>2*1024*1024{return None;}
    let (font,_)=approved_font(Path::new(&style.font)).ok()?;
    Some((crate::media::gpu_source_cache_key(svg).ok()?,crate::media::gpu_source_cache_key(&font).ok()?))
}
#[derive(Debug)]
pub(crate) struct Outline {key:String,pub bytes:Vec<u8>,pub size:[f64;2],pub offset:[f64;2]}
type OutlineCache=VecDeque<Arc<Outline>>;
type FrameCache=VecDeque<(String,u8,bool,Arc<crate::gpu_frame::GpuFrame>,u64)>;
static OUTLINES:OnceLock<Mutex<OutlineCache>>=OnceLock::new();
static FRAMES:OnceLock<Mutex<FrameCache>>=OnceLock::new();
pub(crate) fn purge(){
    if let Some(c)=OUTLINES.get(){if let Ok(mut c)=c.lock(){c.clear();}}
    if let Some(c)=FRAMES.get(){if let Ok(mut c)=c.lock(){c.clear();}}
}
fn view_origin(svg:&str)->Result<[f64;2]>{
    let parsed=roxmltree::Document::parse(svg).map_err(|e|bad(e))?;
    let Some(v)=parsed.root_element().attribute("viewBox") else {return Ok([0.;2]);};
    let vals=v.split_whitespace().map(str::parse::<f64>).collect::<std::result::Result<Vec<_>,_>>().map_err(|e|bad(e))?;
    if vals.len()!=4||vals.iter().any(|v|!v.is_finite()){return Err(bad("Invalid text outline viewBox"));}
    Ok([vals[0],vals[1]])
}
pub(crate) fn outline_at(doc:&Document,layer:&Layer,time:Time,cancelled:&dyn Fn()->bool)->Result<Option<Arc<Outline>>>{
    if !dynamic(layer){return Ok(None);}
    let mut base=source(doc,layer)?;
    let content=evaluated_at(doc,layer,time)?;
    // Identical authored content uses the existing portable static SVG,
    // including when the original font is unavailable.
    if content==base.content{return Ok(None);}
    if cancelled(){return Err(error("RENDER_SUPERSEDED",PROPERTY,"Text preview cancelled"));}
    let (font,meta)=approved_font(Path::new(&base.font))?;
    base.font=font.to_string_lossy().into_owned();
    let extent=[doc.composition().width,doc.composition().height];
    let modified=meta.modified().ok().and_then(|t|t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t|t.as_nanos());
    let serial=serde_json::to_string(&base).map_err(|e|bad(e))?;
    let identity=crate::media::gpu_source_cache_key(&font)?;
    let key=format!("{serial}|{}|{}|{}|{modified:?}|{identity}|{content}",extent[0],extent[1],meta.len());
    let cache=OUTLINES.get_or_init(Default::default);
    if let Ok(mut c)=cache.lock(){if let Some(i)=c.iter().position(|v|v.key==key){
        let value=c.remove(i).unwrap();c.push_back(value.clone());return Ok(Some(value));}}
    let (base_svg,_)=crate::text::outlined_text_with_size(&base,extent[0],extent[1]).map_err(bad)?;
    let base_origin=view_origin(&base_svg)?;
    let mut draft=base;draft.set_content(content);
    let (svg,size)=crate::text::outlined_text_with_size(&draft,extent[0],extent[1]).map_err(bad)?;
    if svg.len()>MAX_OUTLINE{return Err(bad("Generated dynamic outline exceeds 4 MiB"));}
    let origin=view_origin(&svg)?;
    let value=Arc::new(Outline{key,bytes:svg.into_bytes(),size,offset:[origin[0]-base_origin[0],origin[1]-base_origin[1]]});
    if cancelled(){return Err(error("RENDER_SUPERSEDED",PROPERTY,"Text preview cancelled"));}
    if let Ok(mut c)=cache.lock(){
        while c.len()>=64 || c.iter().map(|v|v.bytes.len()+v.key.len()).sum::<usize>()+value.bytes.len()+value.key.len()>OUTLINE_CACHE_BYTES {
            if c.pop_front().is_none(){break;}
        }
        c.push_back(value.clone());
    }
    Ok(Some(value))
}
/// Editor picking and caret placement use the same local origin and size
/// as the actual dynamic GPU outline; no duplicate guessed width.
pub fn layout_at(doc:&Document,layer:&Layer,time:Time)->Result<([f64;2],[f64;2])>{
    if let Some(outline)=outline_at(doc,layer,time,&||false)? {Ok((outline.offset,outline.size))}
    else {Ok(([0.,0.],crate::evaluate::source_material(doc,layer).0))}
}
/// The temporary composition editor contains keyed authored text, never
/// modifies the shared static item or types into an evaluated expression.
pub fn edit_draft(doc:&Document,layer:&Layer,time:Time)->Result<crate::text::TextSource>{
    let mut draft=source(doc,layer)?;
    if expression_enabled(layer){return Err(bad("Source Text is generated by an expression. Edit or disable the expression first."));}
    let content=authored_at(doc,layer,time)?;
    if draft.content!=content{draft.set_content(content);}
    Ok(draft)
}
pub(crate) fn resident_outline(outline:&Arc<Outline>,time:Time,depth:u8,hdr:bool,cancelled:&dyn Fn()->bool)->Result<crate::gpu_frame::GpuFrame>{
    if cancelled(){return Err(error("RENDER_SUPERSEDED",PROPERTY,"Text preview cancelled"));}
    let context=crate::gpu_context::shared().map_err(bad)?;
    let cache=FRAMES.get_or_init(Default::default);
    if let Ok(mut c)=cache.lock(){if let Some(i)=c.iter().position(|(key,d,h,f,_)|*key==outline.key&&*d==depth&&*h==hdr&&Arc::ptr_eq(&f.context(),&context)){
        let item=c.remove(i).unwrap();let frame=item.3.with_time(time)?;c.push_back(item);return Ok(frame);}}
    let frame=crate::gpu_svg::render_outlined_svg(&outline.bytes,time,depth,hdr,cancelled)?;
    let bytes=u64::from(frame.width())*u64::from(frame.height())*16;
    if bytes<=GPU_CACHE_BYTES {if let Ok(mut c)=cache.lock(){
        while c.len()>=16 || c.iter().map(|v|v.4).sum::<u64>()+bytes>GPU_CACHE_BYTES {
            if c.pop_front().is_none(){break;}
        }
        c.push_back((outline.key.clone(),depth,hdr,Arc::new(frame.with_time(time)?),bytes));
    }}
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_text_discrete_sample_not_numeric_interpolation(){
        let t=Track{property:PROPERTY.into(),interpolation:"hold".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:serde_json::json!("9"),tangents:None},
            Key{time:Time::new(1,1).unwrap(),value:serde_json::json!("10"),tangents:None},
        ]};
        assert_eq!(crate::evaluate::sample(&t,Time::new(23,24).unwrap()).unwrap(),"9");
        assert_eq!(crate::evaluate::sample(&t,Time::new(1,1).unwrap()).unwrap(),"10");
        assert_eq!(crate::evaluate::sample(&t,Time::new(9,1).unwrap()).unwrap(),"10");
        let mut invalid=t;invalid.interpolation="linear".into();
        assert!(crate::evaluate::sample(&invalid,Time::new(1,2).unwrap()).is_err());
        assert!(valid_string(&serde_json::json!(42)).is_err());
        assert!(valid_string(&serde_json::json!("A\u{0}")).is_err());
    }
    #[test]
    #[ignore="requires native GPU and installed Arial font"]
    fn gpu_source_text_keys_render_hold_expression_and_undo(){
        let directory=std::env::temp_dir().join(format!("aetherflow-source-text-{}",std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let base=crate::text::TextSource{content:"9".into(),size:22.,..Default::default()};
        let (svg,size)=crate::text::outlined_text_with_size(&base,128,64).unwrap();
        let path=directory.join("base.svg");std::fs::write(&path,svg).unwrap();
        let mut asset=crate::media::import(&path,&directory,"source-text-fixture".into()).unwrap();
        asset.kind="text".into();asset.size=size;
        let mut doc=crate::editor::blank();
        doc.composition_mut().width=128;doc.composition_mut().height=64;
        doc.assets.push(asset);
        let layer=&mut doc.composition_mut().layers[0];
        layer.source=Some("source-text-fixture".into());layer.size=size;
        let id=layer.id.clone();
        for feature in ["project-items.v1","media-sources.v1","live-text.v1"]{crate::editor::feature(&mut doc,feature);}
        doc.extensions.insert(crate::text::EXT.into(),serde_json::json!({"source-text-fixture":base}));
        doc.validate().unwrap();
        let zero=Time::new(0,1).unwrap();let one=Time::new(1,24).unwrap();
        let two=Time::new(2,24).unwrap();let three=Time::new(3,24).unwrap();
        let read=|d:&Document,t|crate::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
        let before=read(&doc,zero);
        let mut session=crate::session::Session::new(doc).unwrap();
        let snap=session.snapshot();
        let layer=&snap.document.composition().layers[0];
        let first=key_command(&snap.document,layer,zero,"9").unwrap();
        session.apply(session.revision(),&[first]).unwrap();
        let snap=session.snapshot();
        let second=key_command(&snap.document,&snap.document.composition().layers[0],two,"10").unwrap();
        session.apply(session.revision(),&[second]).unwrap();
        let snap=session.snapshot();let d=&snap.document;let l=&d.composition().layers[0];
        assert_eq!(authored_at(d,l,one).unwrap(),"9");
        assert_eq!(authored_at(d,l,two).unwrap(),"10");
        assert_eq!(crate::text::source(d,"source-text-fixture").unwrap().content,"9");
        let a=read(d,one);let b=read(d,two);let c=read(d,three);
        assert_eq!(before.pixels,a.pixels);assert_ne!(a.pixels,b.pixels);assert_eq!(b.pixels,c.pixels);
        assert!(a.pixels.iter().any(|p|p[3]>0.)&&b.pixels.iter().any(|p|p[3]>0.));
        let reopened=Document::parse(&serde_json::to_vec(d).unwrap()).unwrap();
        assert_eq!(reopened.composition().layers[0].tracks,l.tracks);
        let expression=crate::session::Command::Expression{layer:id.clone(),property:PROPERTY.into(),
            value:Some(crate::expressions::Expression{version:2,enabled:true,source:"\"#\" + value".into()})};
        session.apply(session.revision(),&[expression]).unwrap();
        let snap=session.snapshot();let d=&snap.document;
        assert_eq!(evaluated_at(d,&d.composition().layers[0],two).unwrap(),"#10");
        assert_ne!(read(d,two).pixels,b.pixels);
        session.undo(session.revision()).unwrap();
        let snap=session.snapshot();
        assert_eq!(evaluated_at(&snap.document,&snap.document.composition().layers[0],two).unwrap(),"10");
        let _=std::fs::remove_dir_all(directory);
    }
}
