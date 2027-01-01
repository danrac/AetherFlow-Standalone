//! Explicit local source relink. No search, network, managed-file copy or
//! deletion. The Project item ID and all authored references stay unchanged.
use crate::{document::{Document,ProjectItem},error,media,Result};
use std::path::{Path,PathBuf};

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct OfflineItem{pub id:String,pub name:String,pub path:String,pub reason:String}
fn fail(s:impl AsRef<str>)->crate::Error{error("MEDIA_RELINK_ERROR","Project footage",s.as_ref())}
/// Only checks already linked file paths; never enumerates a directory.
pub fn offline_items(doc:&Document)->Vec<OfflineItem>{
    doc.assets.iter().filter_map(|item|{
        let path=item.path.as_ref()?;
        let p=Path::new(path);
        let reason=if !p.is_absolute(){"Unresolved relative path; open the saved project".into()}
            else{match std::fs::metadata(p){
                Ok(m) if !m.is_file()=>"Source is not a regular file".into(),
                Ok(_)=>match std::fs::File::open(p){Ok(_)=>return None,Err(e)=>format!("Source cannot be read: {e}")},
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>"Source file is missing".into(),
                Err(e)=>format!("Source unavailable: {e}"),
            }};
        Some(OfflineItem{id:item.id.clone(),name:item.name.clone(),path:path.clone(),reason})
    }).collect()
}
pub fn offline_summary(items:&[OfflineItem])->String{
    if items.is_empty(){return "All linked media are available".into();}
    let names=items.iter().take(4).map(|i|i.name.as_str()).collect::<Vec<_>>().join(", ");
    format!("{} unavailable source(s): {names}{}",items.len(),if items.len()>4{format!(" and {} more",items.len()-4)}else{String::new()})
}
pub fn eligible(item:&ProjectItem)->bool{
    item.path.is_some()&&matches!(item.kind.as_str(),"image"|"vector"|"video"|"audio")&&
        item.primitive.is_none()&&item.path_geometry.is_none()&&item.shape.is_none()
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Identity{MatchingFingerprint,DifferentContent,OriginalUnverified}
#[derive(Clone,Debug)]
pub struct Proposal{
    pub old:ProjectItem,pub candidate:ProjectItem,pub identity:Identity,
    pub fps:Option<f64>,pub original_fps:Option<f64>,pub warnings:Vec<String>,
    stamp:media::FingerprintFileIdentity,
    bound_fingerprints:Vec<String>,
}
impl Proposal{
    pub fn needs_identity_confirmation(&self)->bool{self.identity!=Identity::MatchingFingerprint}
}
fn inspection_match(old:&ProjectItem,new:&media::SourceInspection)->Result<()>{
    if old.kind!=new.item.kind{return Err(fail(format!("Selected file is {}; project item is {}",new.item.kind,old.kind)));}
    // Image items store the native import profile's raster extent, not
    // necessarily the original high-resolution photo dimensions.
    if old.kind!="audio"&&old.size!=new.item.size{
        return Err(fail(format!("Source dimensions differ: project {} × {}, selected {} × {}",old.size[0],old.size[1],new.item.size[0],new.item.size[1])));
    }
    if matches!(old.kind.as_str(),"video"|"audio"){
        match(old.duration,new.item.duration){
            (Some(a),Some(b)) if a.is_finite()&&b.is_finite()&&a>0.&&b>0.&&(a-b).abs()<=0.02=>{},
            _=>return Err(fail("Media duration differs or could not be verified; import as a separate item")),
        }
    }
    Ok(())
}
/// Existing analysis consumes source fingerprints rather than allowing a
/// technically similar but different clip to silently inherit old data.
fn bound_fingerprints(doc:&Document,id:&str)->Vec<String>{
    let mut expected=Vec::new();
    for t in crate::tracking::read(doc){if t.source==id{expected.push(t.source_fingerprint);}}
    for o in crate::roto::read(doc){if o.source==id{expected.push(o.fingerprint);}}
    for solve in crate::camera_solve::read(doc){
        if doc.compositions.iter().find(|c|c.id==solve.composition).and_then(|c|c.layers.iter().find(|l|l.id==solve.layer))
            .is_some_and(|l|l.source.as_deref()==Some(id)){expected.push(solve.source_fingerprint);}
    }
    expected.sort();expected.dedup();expected
}
fn stamp(path:&Path)->Result<media::FingerprintFileIdentity>{
    let meta=std::fs::metadata(path).map_err(|e|fail(e.to_string()))?;
    if !meta.is_file(){return Err(fail("Selected source must be a regular file"));}
    media::fingerprint_file_identity(&meta)
}
fn full_raster_size(item:&ProjectItem)->Option<[u32;2]>{
    if item.kind!="image"{return None;}
    let p=Path::new(item.path.as_deref()?);
    if p.extension().is_some_and(|e|e.eq_ignore_ascii_case("psd")||e.eq_ignore_ascii_case("pdf")||e.eq_ignore_ascii_case("ai")){return None;}
    media::decode_gpu_source(p).ok().map(|d|[d.width,d.height])
}
/// Probe the one operator-selected file in a background worker. Original bytes
/// are never modified. Cancellation is checked between the native probe and
/// content fingerprint stages.
pub fn prepare(doc:&Document,id:&str,path:&Path,cancelled:&dyn Fn()->bool)->Result<Proposal>{
    let old=doc.assets.iter().find(|a|a.id==id).filter(|a|eligible(a)).cloned().ok_or_else(||fail("Select an ordinary linked image, vector, video or audio item"))?;
    if !path.is_absolute(){return Err(fail("Choose an explicit local file"));}
    let path=path.canonicalize().map_err(|e|fail(e.to_string()))?;
    let initial=stamp(&path)?;
    if cancelled(){return Err(fail("Relink cancelled"));}
    let inspected=media::inspect_file_source(&path,id.to_owned())?;
    inspection_match(&old,&inspected)?;
    if cancelled(){return Err(fail("Relink cancelled"));}
    let expected=bound_fingerprints(doc,id);
    let old_path=PathBuf::from(old.path.as_ref().unwrap());
    let original_present=old_path.is_absolute()&&old_path.is_file();
    // With no known original identity, reading an entire 64-GiB candidate
    // cannot prove equality. Probe metadata and require explicit confirmation.
    let candidate_hash=if original_present||!expected.is_empty(){media::fingerprint_cancelable(&inspected.item,cancelled).ok()}else{None};
    if !expected.is_empty()&&candidate_hash.as_ref().is_none_or(|candidate|expected.iter().any(|v|v!=candidate)){
        return Err(fail("Selected content does not match existing point tracking, camera solve or Roto Brush measurements. Preserve the existing analysis; import the different clip as a new Project item."));
    }
    let mut warnings=Vec::new();
    let old_inspection=if original_present{media::inspect_file_source(&old_path,id.into()).ok()}else{None};
    let old_hash=if original_present{media::fingerprint_cancelable(&old,cancelled).ok()}else{None};
    if cancelled(){return Err(fail("Relink cancelled"));}
    if let Some(prior)=&old_inspection{
        if matches!(old.kind.as_str(),"video"|"audio")&&
            (prior.has_audio!=inspected.has_audio||prior.has_video!=inspected.has_video){
            return Err(fail("Selected audio/video track layout differs from the original"));
        }
        if old.kind=="video" {
            match(prior.fps,inspected.fps){
                (Some(a),Some(b)) if (a-b).abs()<=0.01_f64.max(a*0.0001)=>{},
                (Some(_),Some(_))=>return Err(fail("Selected video frame rate differs from original")),
                _=>warnings.push("Original or selected native frame rate could not be verified".into()),
            }
        }
        if let (Some(a),Some(b))=(full_raster_size(&prior.item),full_raster_size(&inspected.item)){
            if a!=b{return Err(fail(format!("Original raster resolution {} × {} differs from selected {} × {}",a[0],a[1],b[0],b[1])));}
        }
    }else{
        if old.kind=="image"{warnings.push("Stored import dimensions match; original full raster resolution is unavailable".into());}
        if old.kind=="video"{warnings.push("Original source frame rate and stream layout were not stored and cannot be verified while it is offline".into());}
    }
    let identity=if !expected.is_empty()||old_hash.as_ref().zip(candidate_hash.as_ref()).is_some_and(|(a,b)|a==b){Identity::MatchingFingerprint}
        else if old_hash.is_some()&&candidate_hash.is_some(){Identity::DifferentContent}
        else{Identity::OriginalUnverified};
    if crate::provenance::supported_render(&path){
        let old_sidecar=crate::provenance::sidecar_path(&old_path);
        let new_sidecar=crate::provenance::sidecar_path(&path);
        if new_sidecar.is_file(){
            if crate::provenance::read_xml_file(&new_sidecar).and_then(|xml|crate::provenance::Origin::from_xml(&xml)).is_ok(){
                warnings.push("Selected file has a valid-format adjacent AetherFlow origin packet; its source project is not opened or verified here".into());
            }else{warnings.push("Selected origin sidecar is invalid; it is not substituted or repaired".into());}
        }else if old_sidecar.is_file(){
            warnings.push("Original render has a separate origin sidecar; selected file does not. Relink will not copy its old provenance claims.".into());
        }else{
            warnings.push("Render-origin metadata is not transferred; only metadata present in the chosen file or its own sidecar can be used.".into());
        }
    }
    if identity!=Identity::MatchingFingerprint{
        warnings.push("This action changes the selected source for every instance. Content identity has not been established; review timing, color, proxy verification and linked effects.".into());
    }
    if stamp(&path)?!=initial{return Err(fail("Selected source changed during verification; choose it again"));}
    Ok(Proposal{old,candidate:inspected.item,identity,fps:inspected.fps,original_fps:old_inspection.and_then(|v|v.fps),warnings,stamp:initial,bound_fingerprints:expected})
}
/// Apply after explicit artist confirmation. Native item metadata and every
/// referenced ID, layer, mask, modifier, material, effect and node are preserved.
pub fn commit(doc:&Document,proposal:&Proposal,confirm_unverified:bool)->Result<Document>{
    if proposal.needs_identity_confirmation()&&!confirm_unverified{
        return Err(fail("Confirm use of the selected unverified/different source before relinking"));
    }
    let current=doc.assets.iter().find(|item|item.id==proposal.old.id).ok_or_else(||fail("Project item was removed"))?;
    if current!=&proposal.old{return Err(fail("Project item changed after inspection; locate it again"));}
    if bound_fingerprints(doc,&proposal.old.id)!=proposal.bound_fingerprints{return Err(fail("Analysis source identity changed after inspection; locate it again"));}
    let path=Path::new(proposal.candidate.path.as_deref().ok_or_else(||fail("Missing selected path"))?);
    if stamp(path)?!=proposal.stamp{return Err(fail("Selected file changed after inspection; locate it again"));}
    let mut next=doc.clone();
    let item=next.assets.iter_mut().find(|item|item.id==proposal.old.id).unwrap();
    item.path=proposal.candidate.path.clone();
    next.validate()?;
    Ok(next)
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{editor,storage,document::Time,session::{Session,Command}};
    fn root(label:&str)->PathBuf{
        let p=std::env::temp_dir().join(format!("afs-relink-{label}-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&p).unwrap();p.canonicalize().unwrap()
    }
    fn png(path:&Path,width:u32,height:u32,red:u8){
        image::RgbaImage::from_fn(width,height,|x,y|image::Rgba([red,x as u8*3,y as u8*4,255])).save(path).unwrap();
    }
    fn document(path:&Path)->Document{
        let mut d=editor::blank();d.composition_mut().width=32;d.composition_mut().height=24;
        let mut item=media::inspect_file_source(path,"relink-footage".into()).unwrap().item;item.name="Plate · stable ID".into();
        d.assets.push(item.clone());
        let l=&mut d.composition_mut().layers[0];l.source=Some(item.id.clone());l.position=[0.,0.];l.size=item.size;l.transform=Default::default();
        l.tracks=vec![crate::document::Track{property:"position".into(),interpolation:"linear".into(),keys:vec![
            crate::document::Key{time:Time::new(0,1).unwrap(),value:serde_json::json!([0.,0.]),tangents:None},
            crate::document::Key{time:Time::new(1,1).unwrap(),value:serde_json::json!([2.,3.]),tangents:None}
        ]}];
        let mut clone=l.clone();clone.id="another-instance".into();clone.name="Second instance".into();clone.position=[16.,0.];clone.tracks.clear();
        d.composition_mut().layer_order.push(clone.id.clone());d.composition_mut().layers.push(clone);
        for f in ["project-items.v1","media-sources.v1","transform-2d.v1"]{editor::feature(&mut d,f);}
        d.validate().unwrap();d
    }
    #[test]
    fn missing_relative_source_relink_preserves_instances_undo_reopen_collect(){
        let root=root("missing");let old=root.join("original.png");png(&old,8,6,120);
        let d=document(&old);let project=root.join("Project.afp");
        storage::atomic_write(&project,&storage::project_bytes(&d,&project).unwrap(),storage::Fault::None).unwrap();
        let serialized=storage::parse_project(&std::fs::read(&project).unwrap()).unwrap();
        assert_eq!(serialized.assets.iter().find(|a|a.id=="relink-footage").unwrap().path.as_deref(),Some("original.png"));
        let relocated=root.join("renamed.png");std::fs::rename(&old,&relocated).unwrap();
        let offline=storage::open(&project).unwrap();
        let pending=offline_items(&offline);assert_eq!(pending.len(),1);assert_eq!(pending[0].id,"relink-footage");
        let collect=root.join("collect");std::fs::create_dir(&collect).unwrap();
        let error=storage::stage_media(&offline,&collect,&std::sync::atomic::AtomicBool::new(false)).unwrap_err();
        assert_eq!(error.code,"MISSING_MEDIA");assert!(std::fs::read_dir(&collect).unwrap().next().is_none());
        let prepared=prepare(&offline,"relink-footage",&relocated,&||false).unwrap();
        assert_eq!(prepared.identity,Identity::OriginalUnverified);
        assert!(commit(&offline,&prepared,false).is_err());
        let fixed=commit(&offline,&prepared,true).unwrap();
        assert!(offline_items(&fixed).is_empty());
        assert_eq!(fixed.compositions,offline.compositions);
        assert_eq!(fixed.extensions,offline.extensions);
        let mut expected=offline.assets.clone();expected.iter_mut().find(|a|a.id=="relink-footage").unwrap().path=Some(relocated.display().to_string());
        assert_eq!(fixed.assets,expected);
        let mut session=Session::new(offline.clone()).unwrap();
        session.apply(0,&[Command::ReplaceDocument{document:fixed.clone()}]).unwrap();
        session.undo(1).unwrap();assert_eq!(session.snapshot().document,offline);
        session.redo(2).unwrap();assert_eq!(session.snapshot().document,fixed);
        let collected=storage::stage_media(&fixed,&collect,&std::sync::atomic::AtomicBool::new(false)).unwrap();
        let cpath=collect.join("Project.afp");storage::atomic_write(&cpath,&storage::project_bytes(&collected,&cpath).unwrap(),storage::Fault::None).unwrap();
        let reopened=storage::open(&cpath).unwrap();assert!(offline_items(&reopened).is_empty());assert_eq!(reopened.compositions,fixed.compositions);
        assert!(Path::new(reopened.assets.iter().find(|a|a.id=="relink-footage").unwrap().path.as_deref().unwrap()).starts_with(&collect));
        assert!(relocated.is_file());assert_eq!(storage::open(&project).unwrap(),offline,"original project bytes not rewritten by relink");
        let _=std::fs::remove_dir_all(root);
    }
    #[test]
    fn selected_replacement_confirmation_dimension_refusal_and_stale_file_guard(){
        let root=root("replace");let old=root.join("online.png");png(&old,8,6,30);
        let d=document(&old);
        let same=root.join("same.png");std::fs::copy(&old,&same).unwrap();
        let exact=prepare(&d,"relink-footage",&same,&||false).unwrap();
        assert_eq!(exact.identity,Identity::MatchingFingerprint);assert!(commit(&d,&exact,false).is_ok());
        let different=root.join("different.png");png(&different,8,6,200);
        let proposal=prepare(&d,"relink-footage",&different,&||false).unwrap();
        assert_eq!(proposal.identity,Identity::DifferentContent);assert!(commit(&d,&proposal,false).is_err());assert!(commit(&d,&proposal,true).is_ok());
        let wrong=root.join("wrong.png");png(&wrong,9,6,40);
        assert!(prepare(&d,"relink-footage",&wrong,&||false).is_err());
        assert!(prepare(&d,"relink-footage",&different,&||true).is_err());
        let mut changed=d.clone();changed.assets[0].name="Renamed after preparation".into();
        assert!(commit(&changed,&proposal,true).is_err());
        std::fs::remove_file(&different).unwrap();png(&different,8,6,1);
        assert!(commit(&d,&proposal,true).is_err());assert!(old.is_file()&&same.is_file());
        let _=std::fs::remove_dir_all(root);
    }
    #[test]
    fn moved_analysis_source_requires_matching_measured_fingerprint(){
        let root=root("bound");let old=root.join("original.png");png(&old,8,6,120);
        let mut d=document(&old);
        let fingerprint=media::fingerprint(d.assets.iter().find(|a|a.id=="relink-footage").unwrap()).unwrap();
        let tracker=crate::tracking::Tracker{version:1,id:"relink-bound-track".into(),name:"Existing tracked footage".into(),composition:d.composition().id.clone(),
            layer:d.composition().layers[0].id.clone(),source:"relink-footage".into(),source_fingerprint:fingerprint,source_revision:0,source_timing:None,
            composition_fps:d.composition().fps,reference:0,first:0,last:1,full_size:[8,6],analysis_size:[8,6],backend:"zncc-pyramid-v1".into(),min_correlation:0.8,min_margin:0.025,
            points:vec![crate::tracking::Point{id:"p".into(),name:"Point".into(),center:[4.,3.],offset:[0.;2],feature_radius:3.,search_radius:6.,anchors:vec![],samples:vec![]}],analyzed_ranges:vec![],binding:None};
        crate::tracking::store(&mut d,&[tracker]).unwrap();d.validate().unwrap();
        let same=root.join("moved.png");std::fs::rename(&old,&same).unwrap();
        let exact=prepare(&d,"relink-footage",&same,&||false).unwrap();
        assert_eq!(exact.identity,Identity::MatchingFingerprint);
        let mut changed=d.clone();changed.extensions.remove(crate::tracking::EXT);changed.validate().unwrap();
        assert!(commit(&changed,&exact,false).is_err(),"changing bound analysis after proposal must expire the source identity check");
        let relinked=commit(&d,&exact,false).unwrap();assert_eq!(relinked.extensions,d.extensions);
        let replacement=root.join("different.png");png(&replacement,8,6,18);
        let error=prepare(&d,"relink-footage",&replacement,&||false).unwrap_err();
        assert!(error.message.contains("tracking"));
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore="requires native video decoder and generated moving plate fixture"]
    fn native_video_source_relink_checks_actual_media_metadata(){
        let root=root("video");
        let fixture=std::env::var_os("AF_STABILIZATION_PLATE").map(PathBuf::from)
            .unwrap_or_else(||Path::new(env!("CARGO_MANIFEST_DIR")).join("out/tracking-keyer-demo/plate.mov"));
        assert!(fixture.is_file(),"generate existing tracking plate first");
        let old=root.join("source.mov");let selected=root.join("same.mov");
        std::fs::copy(&fixture,&old).unwrap();std::fs::copy(&fixture,&selected).unwrap();
        let before=media::inspect_file_source(&old,"video-source".into()).unwrap();
        assert_eq!(before.item.kind,"video");assert!(before.fps.is_some());assert!(before.item.duration.unwrap()>0.);
        let mut d=editor::blank();d.assets.push(before.item.clone());let l=&mut d.composition_mut().layers[0];
        l.source=Some("video-source".into());l.size=before.item.size;
        editor::feature(&mut d,"project-items.v1");editor::feature(&mut d,"media-sources.v1");d.validate().unwrap();
        let proposal=prepare(&d,"video-source",&selected,&||false).unwrap();
        assert_eq!(proposal.identity,Identity::MatchingFingerprint);
        assert_eq!(proposal.fps,before.fps);
        assert!(commit(&d,&proposal,false).is_ok());
        // Verify duration mismatch against the actual probe, not a guessed value.
        let mut mismatched=d.clone();mismatched.assets[0].duration=Some(before.item.duration.unwrap()+1.);
        assert!(prepare(&mismatched,"video-source",&selected,&||false).is_err());
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore="requires native GPU to verify actual reopened relink and collected project pixels"]
    fn gpu_relinked_and_collected_footage_is_pixel_exact(){
        let retained=std::env::var_os("AF_RELINK_FIXTURE_DIR").map(PathBuf::from);
        let root=retained.clone().unwrap_or_else(||root("gpu"));
        std::fs::create_dir_all(&root).unwrap();let root=root.canonicalize().unwrap();
        let old=root.join("original.png");png(&old,8,6,140);
        let d=document(&old);
        let read=|doc:&Document|crate::render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
        let before=read(&d);
        let moved=root.join("located.png");std::fs::rename(&old,&moved).unwrap();
        let proposal=prepare(&d,"relink-footage",&moved,&||false).unwrap();let fixed=commit(&d,&proposal,true).unwrap();
        assert_eq!(read(&fixed).pixels,before.pixels);
        let collected=root.join("Collected");std::fs::create_dir_all(&collected).unwrap();
        let packed=storage::stage_media(&fixed,&collected,&std::sync::atomic::AtomicBool::new(false)).unwrap();
        let project=collected.join("Project.afp");storage::atomic_write(&project,&storage::project_bytes(&packed,&project).unwrap(),storage::Fault::None).unwrap();
        assert_eq!(read(&storage::open(&project).unwrap()).pixels,before.pixels);
        if retained.is_some(){
            let offline_project=root.join("Missing Footage.afp");
            storage::atomic_write(&offline_project,&storage::project_bytes(&d,&offline_project).unwrap(),storage::Fault::None).unwrap();
        }else{let _=std::fs::remove_dir_all(root);}
    }
}
