//! Project default for newly imported still color inputs. Existing asset
//! interpretation is frozen at import, independent of working/output gamut
//! and precision. Unsupported explicit metadata remains unresolved rather
//! than silently being replaced with the default.
use crate::{document::Document,error,source_color::{self,Interpretation,MetadataState},Result};
use serde::{Deserialize,Serialize};
use std::path::Path;
pub const FEATURE:&str="project-assumed-still-color.v1";
pub const EXT:&str="org.aetherflow.project-assumed-still-color";
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="kebab-case")]
pub enum AssumedInputSpace{
    #[default]
    Legacy,
    Srgb,
    Rec709,
    LinearSrgb,
}
impl AssumedInputSpace{
    pub const ALL:[Self;4]=[Self::Legacy,Self::Srgb,Self::Rec709,Self::LinearSrgb];
    pub fn label(self)->&'static str{match self{Self::Legacy=>"Legacy import (unchanged)",Self::Srgb=>"sRGB IEC 61966-2-1",Self::Rec709=>"Rec.709 (camera transfer)",Self::LinearSrgb=>"Linear sRGB / Rec.709"}}
    fn interpretation(self)->Interpretation{match self{Self::Legacy=>Interpretation::Legacy,Self::Srgb=>Interpretation::Srgb,Self::Rec709=>Interpretation::Rec709,Self::LinearSrgb=>Interpretation::Linear709}}
}
#[derive(Clone,Copy,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
struct Settings{version:u32,assumed_input:AssumedInputSpace}
pub fn get(doc:&Document)->Result<AssumedInputSpace>{
    let Some(v)=doc.extensions.get(EXT)else{return Ok(AssumedInputSpace::Legacy)};
    let s:Settings=serde_json::from_value(v.clone()).map_err(|e|error("INVALID_ASSUMED_INPUT",EXT,&e.to_string()))?;
    if s.version!=1||s.assumed_input==AssumedInputSpace::Legacy{return Err(error("INVALID_ASSUMED_INPUT",EXT,"Invalid explicit assumed still color"));}Ok(s.assumed_input)
}
pub fn active(doc:&Document)->bool{doc.extensions.contains_key(EXT)}
pub(crate) fn validate(doc:&Document)->Result<()>{
    if active(doc)!=doc.required_features.iter().any(|f|f==FEATURE){return Err(error("INVALID_ASSUMED_INPUT",EXT,"Assumption settings and feature must agree"));}
    get(doc)?;Ok(())
}
/// Project-owned edit. Never rewrite source ids/profile assignments.
pub fn set(doc:&Document,space:AssumedInputSpace)->Result<Document>{
    let mut next=doc.clone();
    if space==AssumedInputSpace::Legacy{
        next.extensions.remove(EXT);next.required_features.retain(|f|f!=FEATURE);
    }else{
        next.extensions.insert(EXT.into(),serde_json::to_value(Settings{version:1,assumed_input:space}).expect("typed assumption"));
        crate::editor::feature(&mut next,FEATURE);
    }
    next.validate()?;Ok(next)
}
/// Only called by actual PreparedImport install, after allocating a fresh
/// source id. Existing or relinked items never enter this route.
pub(crate) fn apply_new_import(doc:&mut Document,id:&str)->Result<()>{apply_new_import_with_video_witness(doc,id,None)}
pub(crate) fn apply_new_import_with_video_witness(doc:&mut Document,id:&str,video_metadata:Option<crate::video_input_color::SourceMetadata>)->Result<()>{
    let assumption=get(doc)?;
    if assumption==AssumedInputSpace::Legacy{return Ok(());}
    let Some(item)=doc.assets.iter().find(|a|a.id==id)else{return Err(error("INVALID_REFERENCE",id,"Imported source missing"));};
    if item.kind=="video"{
        let profile=match assumption{AssumedInputSpace::Srgb=>crate::video_input_color::SdrProfile::Srgb,AssumedInputSpace::Rec709=>crate::video_input_color::SdrProfile::Rec709,AssumedInputSpace::LinearSrgb=>crate::video_input_color::SdrProfile::Linear709,AssumedInputSpace::Legacy=>unreachable!()};
        return crate::video_input_color::assign_import(doc,id,profile,video_metadata);
    }
    if !source_color::eligible(item)||source_color::interpretation(doc,id)!=Interpretation::Legacy{return Ok(());}
    let path=Path::new(item.path.as_deref().unwrap());
    let exr=path.extension().is_some_and(|x|x.eq_ignore_ascii_case("exr"));
    let mode=match source_color::detect(path){
        Ok(d) if d.metadata==MetadataState::Recognized=>Interpretation::Embedded,
        Ok(d) if d.metadata==MetadataState::Absent=>{
            // An encoded SDR fallback cannot safely reinterpret an
            // untagged float EXR. Keep it unresolved until a linear
            // explicit profile is chosen (or select LinearSrgb default).
            if exr&&assumption!=AssumedInputSpace::LinearSrgb{Interpretation::Embedded}else{assumption.interpretation()}
        },
        // Unknown explicit metadata and bounded inspection failure both
        // preserve unresolved embedded interpretation. Native resolve()
        // refuses color pixels until explicit named source override.
        _=>Interpretation::Embedded,
    };
    source_color::assign_import_mode(doc,id,mode)
}
/// Tell import UI about unresolved tags/unsupported video assumption.
pub fn import_notice(doc:&Document,id:&str)->Option<String>{
    if !active(doc){return None;}
    let item=doc.assets.iter().find(|a|a.id==id)?;
    if item.kind=="video"{
        return match crate::video_input_color::mode(doc,id){crate::video_input_color::Mode::Embedded=>match crate::video_input_color::cached_detect_source(item){Some(crate::video_input_color::SourceMetadata::Recognized(_))=>None,_=>Some(format!("{}: embedded raw SDR video profile unresolved; choose a supported source override",item.name))},crate::video_input_color::Mode::Legacy=>Some(format!("{}: raw video source interpretation unavailable; legacy decoding remains unchanged",item.name)),_=>None};
    }
    if source_color::eligible(item)&&source_color::interpretation(doc,id)==Interpretation::Embedded{
        if let Err(e)=source_color::resolve(doc,item){return Some(format!("{}: {}. Choose an explicit source profile in Properties.",item.name,e.message));}
    }
    None
}

#[cfg(any(test,afs_assumed_input_diagnostic))]
mod tests{
    use super::*;use crate::{editor,media::PreparedImport,document::Time,render,session::{Command,Session},color_finishing::OutputProfile,export};
    fn t()->Time{Time::new(0,1).unwrap()}
    fn fixture()->Document{let mut d=editor::blank();d.assets.clear();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=2;c.height=2;d}
    fn write_png(path:&Path,tag:u8){
        let file=std::fs::File::create(path).unwrap();let mut e=png::Encoder::new(file,2,2);e.set_color(png::ColorType::Rgba);e.set_depth(png::BitDepth::Eight);
        if tag==1{e.set_source_srgb(png::SrgbRenderingIntent::Perceptual);}else if tag==2{e.set_source_gamma(png::ScaledFloat::new(0.33));}
        e.write_header().unwrap().write_image_data(&[128,128,128,255].repeat(4)).unwrap();
    }
    fn import(d:&Document,path:&Path,root:&Path)->(Document,String){
        let p=PreparedImport::prepare_with_input_color(path,&root.join("managed"),active(d)).unwrap();
        let (next,id,ids)=p.install(d).unwrap();assert_eq!(ids,[id.clone()]);p.commit();(next,id)
    }
    fn pixel(d:&Document,id:&str,depth:u32)->[f32;4]{
        let mut q=d.clone();crate::precision::set(&mut q,depth).unwrap();
        let (_id,Command::ReplaceDocument{document})=editor::instance(&q,id).unwrap()else{panic!()};
        let img=render::at_time(&document,t()).unwrap();img.pixels[0]
    }
    #[cfg_attr(test,test)]
    pub(super) fn bounded_exif_color_tags(){
        // TIFF IFD with EXIF ColorSpace A001, SHORT, one value.
        let le=[b'I',b'I',42,0,8,0,0,0,1,0,1,160,3,0,1,0,0,0,1,0,0,0,0,0,0,0];
        let be=[b'M',b'M',0,42,0,0,0,8,0,1,160,1,0,3,0,0,0,1,0,1,0,0,0,0,0,0];
        assert_eq!(source_color::exif_color_state(&le),MetadataState::Recognized);
        assert_eq!(source_color::exif_color_state(&be),MetadataState::Recognized);
        let mut unknown=le;unknown[18]=255;unknown[19]=255;assert_eq!(source_color::exif_color_state(&unknown),MetadataState::Unsupported);
        assert_eq!(source_color::exif_color_state(&[b'I',b'I',42,0,8,0,0,0,0,0,0,0,0,0]),MetadataState::Absent);
        assert_eq!(source_color::exif_color_state(&le[..16]),MetadataState::Unsupported);
        eprintln!("bounded EXIF color tags: both byte orders, unsupported, absent, truncated passed");
    }
    #[cfg_attr(test,test)]
    pub(super) fn actual_prepared_import_tagged_untagged_override_precision_and_save(){
        let root=std::env::temp_dir().join(format!("afs-assumed-color-{}",uuid::Uuid::new_v4()));std::fs::create_dir_all(&root).unwrap();
        let plain=root.join("plain.png");let tagged=root.join("tagged.png");let unsupported=root.join("gamma-tag.png");write_png(&plain,0);write_png(&tagged,1);write_png(&unsupported,2);
        assert_eq!(source_color::detect(&plain).unwrap().metadata,MetadataState::Absent);
        assert_eq!(source_color::detect(&tagged).unwrap().metadata,MetadataState::Recognized);
        assert_eq!(source_color::detect(&unsupported).unwrap().metadata,MetadataState::Unsupported);
        let initial=fixture();assert_eq!(set(&initial,AssumedInputSpace::Legacy).unwrap(),initial);
        let (legacy,old)=import(&initial,&plain,&root);assert_eq!(source_color::interpretation(&legacy,&old),Interpretation::Legacy);
        let with=set(&legacy,AssumedInputSpace::Rec709).unwrap();
        assert_eq!(source_color::interpretation(&with,&old),Interpretation::Legacy);
        let (with,tag)=import(&with,&tagged,&root);assert_eq!(source_color::interpretation(&with,&tag),Interpretation::Embedded);
        let (with,plain_id)=import(&with,&plain,&root);assert_eq!(source_color::interpretation(&with,&plain_id),Interpretation::Rec709);
        let x=128f64/255.;let srgb=((x+0.055)/1.055).powf(2.4);let rec709=((x+0.099)/1.099).powf(1./0.45);
        for depth in [8,16,32]{
            let quant=|v:f64|{if depth==32{v}else{let levels=if depth==8{255.}else{65535.};(v*levels).round()/levels}};
            let a=pixel(&with,&tag,depth);let b=pixel(&with,&plain_id,depth);
            assert!(a[..3].iter().all(|v|(*v as f64-quant(srgb)).abs()<2e-6),"{depth}bpc tagged sRGB {a:?}");
            assert!(b[..3].iter().all(|v|(*v as f64-quant(rec709)).abs()<2e-6),"{depth}bpc assumed Rec709 {b:?}");
            assert_eq!(a[3],1.);assert_eq!(b[3],1.);assert_ne!(a,b);
            eprintln!("actual imported/tagged sRGB vs assumed Rec709 {depth}bpc: {:?} vs {:?}",a,b);
        }
        let (mut with,unknown)=import(&with,&unsupported,&root);
        assert_eq!(source_color::interpretation(&with,&unknown),Interpretation::Embedded);
        let item=with.assets.iter().find(|a|a.id==unknown).unwrap();
        assert!(source_color::resolve(&with,item).is_err());assert!(import_notice(&with,&unknown).is_some());
        source_color::set(&mut with,&unknown,Interpretation::Srgb).unwrap();assert!(import_notice(&with,&unknown).is_none());
        let change=set(&with,AssumedInputSpace::Srgb).unwrap();
        assert_eq!(source_color::interpretation(&change,&old),Interpretation::Legacy);
        assert_eq!(source_color::interpretation(&change,&tag),Interpretation::Embedded);
        assert_eq!(source_color::interpretation(&change,&plain_id),Interpretation::Rec709);
        assert_eq!(source_color::interpretation(&change,&unknown),Interpretation::Srgb);
        let (mut change,new)=import(&change,&plain,&root);assert_eq!(source_color::interpretation(&change,&new),Interpretation::Srgb);
        source_color::set(&mut change,&plain_id,Interpretation::Legacy).unwrap();
        let change=set(&change,AssumedInputSpace::LinearSrgb).unwrap();assert_eq!(source_color::interpretation(&change,&plain_id),Interpretation::Legacy);
        let (change,linear)=import(&change,&plain,&root);assert_eq!(source_color::interpretation(&change,&linear),Interpretation::Linear709);
        let saved=root.join("project.afp");std::fs::write(&saved,change.serialize().unwrap()).unwrap();assert_eq!(crate::storage::open(&saved).unwrap(),change);
        let mut s=Session::new(change.clone()).unwrap();let off=set(&change,AssumedInputSpace::Legacy).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:off.clone()}]).unwrap();
        assert_eq!(source_color::interpretation(&off,&tag),Interpretation::Embedded);s.undo(s.revision()).unwrap();assert_eq!(s.snapshot().document,change);
        std::fs::remove_dir_all(root).unwrap();
        eprintln!("actual PreparedImport tagged/untagged/frozen-assumption/override/save/Undo passed");
    }
    #[cfg_attr(test,test)]
    pub(super) fn actual_profiled_wide_still_honors_icc_and_video_limitation(){
        let root=std::env::temp_dir().join(format!("afs-assumed-icc-{}",uuid::Uuid::new_v4()));std::fs::create_dir_all(&root).unwrap();
        let image=render::Image{role:render::ImageRole::Color,width:2,height:2,time:t(),pixels:vec![[0.2,0.4,0.6,1.];4]};
        let bytes=export::image_bytes_profile(&image,export::ImageFormat::Png16,OutputProfile::DisplayP3,None).unwrap();
        let path=root.join("tagged-p3.png");std::fs::write(&path,bytes).unwrap();
        let d=set(&fixture(),AssumedInputSpace::Rec709).unwrap();let(d,id)=import(&d,&path,&root);
        assert_eq!(source_color::interpretation(&d,&id),Interpretation::Embedded);
        let p=pixel(&d,&id,32);for i in 0..3{assert!((p[i]-image.pixels[0][i]).abs()<1e-4,"actual tagged Display P3 roundtrip {p:?}");}
        // No fake video assignment before its native transfer/metadata
        // paths are qualified; explicitly surfaced to importer.
        let mut d=d.clone();d.assets.push(crate::document::ProjectItem{id:"video-pending".into(),name:"Footage".into(),kind:"video".into(),size:[2.,2.],color_linear:[1.;4],path:None,primitive:None,path_geometry:None,shape:None,duration:Some(1.)});
        apply_new_import(&mut d,"video-pending").unwrap();assert_eq!(source_color::interpretation(&d,"video-pending"),Interpretation::Legacy);assert!(import_notice(&d,"video-pending").unwrap().contains("unavailable"));
        std::fs::remove_dir_all(root).unwrap();eprintln!("actual embedded P3 ICC honored; video assumption explicitly unavailable");
    }
}
#[cfg(afs_assumed_input_diagnostic)]
pub fn run_diagnostics(){tests::bounded_exif_color_tags();tests::actual_prepared_import_tagged_untagged_override_precision_and_save();tests::actual_profiled_wide_still_honors_icc_and_video_limitation();eprintln!("3/3 native assumed still input fixtures passed");}
