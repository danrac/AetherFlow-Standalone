//! Opt-in exact resident 3D/compositing boundary. This is a frame contribution
//! cache, NOT a world-space GI or irradiance cache. A changed camera, viewport,
//! time, lighting, scene geometry, material or any uncertain dependency misses.
//! Static source tier admits background-independent native mesh/text groups
//! with exact Q4 graph witnesses and bounded still-file content identities.
//! The ordinary renderer remains the default and fallback.
use crate::{
    document::{Document,Layer,Time},
    gpu_frame::GpuFrame, Result,
};
use std::{path::Path,collections::BTreeMap,sync::{Arc,Mutex,OnceLock,atomic::{AtomicU64,Ordering}}};

pub(crate) const REQUEST:&str="org.aetherflow.resident-scene-stage-cache";
const MAX_ENTRIES:usize=4;
const MAX_BYTES:usize=64*1024*1024;
const MAX_KEY:usize=2*1024*1024;
static EPOCH:AtomicU64=AtomicU64::new(0);
#[derive(Clone,Debug,PartialEq,Eq)]
struct Key{bytes:Vec<u8>,time:Time,nesting:usize,preview:bool,group:Vec<String>,sources:Vec<FileWitness>,registry:u64,branches:Vec<Vec<u8>>}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct FileWitness{path:String,identity:String,digest:[u8;32],bytes:u64}
impl FileWitness{
    pub(crate) fn byte_len(&self)->u64{self.bytes}
    pub(crate) fn identity_current(&self)->bool{
        let path=Path::new(&self.path);
        path.canonicalize().ok().as_deref()==Some(path)&&crate::media::gpu_source_cache_key(path).ok().as_deref()==Some(self.identity.as_str())
    }
}
const MAX_SOURCE_BYTES:u64=64*1024*1024;
const MAX_TOTAL_SOURCE_BYTES:u64=128*1024*1024;
struct Entry{epoch:u64,key:Key,frame:GpuFrame,bytes:usize}
static CACHE:OnceLock<Mutex<Vec<Entry>>>=OnceLock::new();

/// Host-owned disposable render clone only. Do not serialize this flag as an
/// artist-facing quality/project change, and do not automatically enable it
/// before exact native qualification.
pub(crate) fn request(doc:&mut Document){
    let id=doc.composition().id.clone();doc.extensions.insert(REQUEST.into(),serde_json::Value::String(id));
}
fn requested(doc:&Document)->bool{doc.extensions.get(REQUEST).and_then(serde_json::Value::as_str)==Some(doc.composition().id.as_str())}
/// Studio's inexpensive positive preflight on a disposable preview clone.
/// The native stage certificate remains authoritative on the worker: no file
/// IO, graph evaluation or device acquisition occurs on the UI thread.
pub(crate) fn configure_preview_request(doc:&mut Document,enabled:bool)->bool{
    doc.extensions.remove(REQUEST);
    if crate::render_3d_image::has_binding(doc)||!enabled||!(crate::render::adaptive_native_3d_supported(doc)||full_post_preview_supported(doc))
        ||!doc.composition().layers.iter().any(|l|l.visible&&(compositor_only(l,doc)||post_adjustment_only(l,doc))){return false;}
    request(doc);true
}

// Cross-worker exact BVH residency is opt-in on the same transient host
// request. Scoped rather than global: concurrent ordinary jobs retain their
// existing worker-local caches and never seed/read the shared tree pool.
thread_local!{static SHARED_BVH_REQUEST:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(crate) fn shared_bvh_requested()->bool{SHARED_BVH_REQUEST.with(std::cell::Cell::get)}
pub(crate) fn with_shared_bvh<T>(enabled:bool,f:impl FnOnce()->T)->T{
    struct Restore(bool);impl Drop for Restore{fn drop(&mut self){SHARED_BVH_REQUEST.with(|v|v.set(self.0));}}
    let _restore=Restore(SHARED_BVH_REQUEST.with(|v|v.replace(enabled)));f()
}

pub(crate) fn purge(){
    EPOCH.fetch_add(1,Ordering::SeqCst);
    if let Some(cache)=CACHE.get(){if let Ok(mut e)=cache.try_lock(){e.clear();}}
}

/// Strict positive classification: a simple standalone 2D solid compositor
/// layer cannot feed a native mesh, camera, light or graph source in this
/// admitted self-contained first tier. Keep its identity/order/range/solo,
/// blend and source reference in the key. Only pure compositor scalar/color
/// fields are normalized. Do not erase effects, masks, assets or extensions.
fn compositor_only(l:&Layer,doc:&Document)->bool{
    !l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&l.object_transform.is_none()
    &&l.kind=="solid"&&l.extrusion.is_none()&&l.material.is_none()
    &&l.effects.is_empty()&&l.masks.is_empty()&&l.matte.is_none()
    &&l.modifiers.is_empty()&&l.path_style.is_none()&&l.shape.is_none()
    &&l.source.as_ref().is_none_or(|id|doc.assets.iter().any(|a|&a.id==id&&a.kind=="solid"&&a.path.is_none()&&a.primitive.is_none()&&a.path_geometry.is_none()&&a.shape.is_none()))
}
/// Tail-only native 2D adjustment. Its stock numeric effects consume the
/// already composited canvas, never a scene source. Keep chain identity and
/// every other authoring/dependency field exact. Unknown/animated/resource
/// effects or any adjustment before a 3D member stay on the existing route.
fn post_effect_only(e:&crate::document::Effect)->bool{
    matches!(e.kind.as_str(),"invert"|"studio.aetherflow.invert"|"exposure"|"studio.aetherflow.exposure"
        |"brightness_contrast"|"com.aetherflow.builtin.brightness-contrast"|"levels"|"studio.aetherflow.levels"
        |"curves"|"studio.aetherflow.curves"|"blur"|"com.aetherflow.builtin.blur"
        |"com.aetherflow.builtin.gaussian-blur"|"com.aetherflow.builtin.fast-box-blur")
        &&e.animation.is_empty()&&e.expressions.is_empty()&&e.simulation_bake.is_none()
        &&e.sprite_source.is_none()&&e.emitter_source.is_none()&&e.curve_emitter.is_none()
        &&e.particle_appearance.is_none()&&e.particle_over_life.is_none()&&e.rain_inputs.is_empty()
}
fn post_adjustment_only(l:&Layer,doc:&Document)->bool{
    if crate::project_color::active(doc)||l.kind!="adjustment"||l.scene_3d||l.camera.is_some()
        ||l.light.is_some()||l.object_transform.is_some()||l.source.is_some()||l.extrusion.is_some()
        ||l.material.is_some()||l.matte.is_some()||!l.masks.is_empty()||l.shape.is_some()
        ||l.path_style.is_some()||!l.modifiers.is_empty()||l.edge_feather!=0.||l.motion_blur
        ||!l.expressions.is_empty()||!l.animation_nodes.is_empty()||l.render_time.is_some()
        ||l.blend!="normal"||l.effects.is_empty()||!l.effects.iter().all(post_effect_only)
    {return false;}
    let comp=doc.composition();
    let Some(position)=comp.layer_order.iter().position(|id|id==&l.id)else{return false;};
    if comp.layers.iter().any(|other|other.matte.as_ref().is_some_and(|m|m.layer==l.id)){return false;}
    // Actual canonical compositor order is back to front. A post effect is
    // admitted only after ALL native 3D/control members, even inactive ones.
    comp.layer_order[position+1..].iter().all(|id|comp.layers.iter().find(|other|&other.id==id).is_some_and(|other|!other.scene_3d))
}
/// Adjustment layers intentionally refuse the true reduced native raster.
/// Full parked preview is distinct: a certified tail adjustment can keep
/// the existing exact full raster and composite its effects afterwards.
fn full_post_preview_supported(doc:&Document)->bool{
    let layers=&doc.composition().layers;
    layers.iter().any(|l|l.visible&&l.scene_3d&&l.camera.is_none()&&l.light.is_none()&&l.kind!="null")
        &&layers.iter().any(|l|l.visible&&post_adjustment_only(l,doc))
        &&!crate::motion_blur::active(doc)&&!crate::node_graph::active(doc)&&!crate::modifiers::active(doc)
        &&!crate::render::composition_requires_authored_mask_sampling(doc)
        &&!layers.iter().any(|l|l.visible&&((l.kind=="adjustment"&&!post_adjustment_only(l,doc))
            ||l.edge_feather>0.||l.effects.iter().any(|e|e.enabled&&matches!(e.kind.as_str(),"particles3d"|"density3d"|"density_instance"|"rain_glass"))))
}
/// First static external raster tier: PNG (no APNG animation) and JPEG.
/// Bounded header inspection refuses renamed or malformed unknown sources.
fn static_raster(bytes:&[u8],extension:&str)->bool{
    match extension{
        "jpg"|"jpeg"=>image::guess_format(bytes).ok()==Some(image::ImageFormat::Jpeg),
        "png"=>{
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n"){return false;}
            let mut pos=8usize;let mut ihdr=false;let mut idat=false;
            while let Some(header)=bytes.get(pos..pos.saturating_add(8)){
                let len=u32::from_be_bytes(header[..4].try_into().unwrap())as usize;
                let kind=&header[4..8];
                let Some(end)=pos.checked_add(12).and_then(|x|x.checked_add(len))else{return false;};
                if end>bytes.len()||kind==b"acTL"||kind==b"fcTL"||kind==b"fdAT"{return false;}
                match kind{b"IHDR" if pos==8&&len==13=>ihdr=true,b"IDAT"=>idat=true,b"IEND"=>return ihdr&&idat&&len==0&&end==bytes.len(),_=>{}}
                pos=end;
            }
            false
        },
        _=>false
    }
}
/// Accepted-preview-only self-contained EXR tier. Require the same
/// single-part, non-tiled, non-deep scanline header used by native HDRI
/// imports; other EXR variants remain on the normal render path. The
/// actual native image decode and render must still succeed before any
/// frame can be retained. Header dimensions are bounded without allocating
/// a decoded frame; exact opened-file bytes and native decode identity
/// are compared by the surrounding witness.
fn accepted_static_exr(bytes:&[u8])->bool{
    if bytes.get(..8)!=Some(&[0x76,0x2f,0x31,0x01,2,0,0,0][..])
        ||image::guess_format(bytes).ok()!=Some(image::ImageFormat::OpenExr){return false;}
    image::ImageReader::with_format(std::io::Cursor::new(bytes),image::ImageFormat::OpenExr)
        .into_dimensions().is_ok_and(|(w,h)|w>0&&h>0&&w<=8192&&h<=8192&&u64::from(w)*u64::from(h)<=16*1024*1024)
}
/// An exact pre/post file witness. Native renderer opens the same still
/// assets or portable path-only text outline; no video, external SVG image,
/// font resolution, URL, or unknown decoder. Read bounded bytes through the
/// existing opened-file/path identity guard, then hash actual contents.
pub(crate) fn file_witnesses(doc:&Document)->Option<Vec<FileWitness>>{
    file_witnesses_bounded(doc,MAX_SOURCE_BYTES,MAX_TOTAL_SOURCE_BYTES,false)
}
/// Dedicated bounded strict revalidation for the accepted Viewer witness.
/// Existing 3D-stage cache keeps its original domains/limits unchanged.
pub(crate) fn file_witnesses_bounded(doc:&Document,max_source:u64,max_total:u64,strict_path:bool)->Option<Vec<FileWitness>>{
    let mut paths=BTreeMap::<String,u64>::new();
    for a in &doc.assets{
        let Some(path)=&a.path else{continue};
        let p=Path::new(path);
        let ext=p.extension()?.to_str()?.to_ascii_lowercase();
        let max=match a.kind.as_str(){
            "image" if a.duration.is_none()&&matches!(ext.as_str(),"png"|"jpg"|"jpeg")=>MAX_SOURCE_BYTES.min(max_source),
            "image" if strict_path&&a.duration.is_none()&&ext=="exr"=>MAX_SOURCE_BYTES.min(max_source),
            "text" if ext=="svg"=>(2*1024*1024).min(max_source),
            _=>return None
        };
        if let Some(v)=paths.get_mut(path){*v=(*v).min(max);}else{paths.insert(path.clone(),max);}
    }
    // Existing Q4 live decode identity has inode/ctime on Unix. On other
    // platforms cannot safely certify a same-size, restored-mtime rewrite
    // until the live decode/material cache also uses a content witness.
    #[cfg(not(unix))]
    if !paths.is_empty(){return None;}
    let mut total=0u64;let mut witnesses=Vec::new();
    for (path,max) in paths{
        let limit=if strict_path{max.min(max_total.checked_sub(total)?)}else{max};
        let (bytes,identity)=if strict_path{
            crate::media::read_gpu_source_bytes_with_key_nofollow(Path::new(&path),limit,"accepted Viewer source dependency").ok()?
        }else{crate::media::read_gpu_source_bytes_with_key(Path::new(&path),limit,"resident scene dependency").ok()?};
        total=total.checked_add(bytes.len()as u64)?;if total>max_total{return None;}
        let ext=Path::new(&path).extension()?.to_str()?.to_ascii_lowercase();
        if ext=="svg"{
            // Native text3d consumes path data directly, but do not enroll
            // an outline with external link/image/font/text semantics.
            let xml=std::str::from_utf8(&bytes).ok()?;
            let tree=roxmltree::Document::parse(xml).ok()?;
            if tree.descendants().filter(|n|n.is_element()).any(|n|!matches!(n.tag_name().name(),"svg"|"g"|"path")||n.attributes().any(|a|matches!(a.name(),"href"|"src"|"style")||a.value().to_ascii_lowercase().contains("url("))){return None;}
        }else if ext=="exr"&&strict_path{
            if !accepted_static_exr(&bytes){return None;}
        }else if !static_raster(&bytes,&ext){return None;}
        witnesses.push(FileWitness{path,identity,digest:crate::particle_bake::sha256(&bytes),bytes:bytes.len()as u64});
    }
    Some(witnesses)
}
fn surface_witness(doc:&Document,s:&crate::lighting::Surface,time:Time,registry:u64,branches:&mut Vec<Vec<u8>>)->Option<()>{
    if s.transmission!=0.||s.model==crate::lighting::Model::Holdout{return None;}
    for id in s.texture.iter().chain(s.maps.ids()){
        let a=doc.assets.iter().find(|a|&a.id==id&&a.kind=="image"&&a.path.is_some())?;let _=a;
    }
    if !s.maps.workflow.is_empty(){
        let book=crate::workflows::read_material_book(doc).ok()?;
        for (role,reference) in &s.maps.workflow{
            if crate::material_instance_variation::is_reference(reference){return None;}
            let (w,node,port)=crate::workflows::resolve_image_reference(&book,reference).ok()?;
            if !crate::workflows::image_source_role_compatible(&port,role){return None;}
            let mips=s.filter==crate::mesh_texture::Filter::Trilinear;
            // Some packed data and Height paths request no mips even when
            // the surface uses trilinear filtering. Witness both exact modes.
            branches.push(crate::workflows::static_scene_branch_witness(doc,w,&node.id,&port,role,time,false,registry)?);
            if mips{branches.push(crate::workflows::static_scene_branch_witness(doc,w,&node.id,&port,role,time,true,registry)?);}
        }
    }
    Some(())
}
fn opaque_native_source(doc:&Document,l:&Layer,time:Time,registry:u64,branches:&mut Vec<Vec<u8>>)->Option<()>{
    if l.camera.is_some()||l.light.is_some()||l.kind=="null"{return l.modifiers.is_empty().then_some(());}
    if !l.scene_3d||l.kind!="solid"||l.object_transform.is_none()
        ||l.matte.is_some()||!l.effects.is_empty()||!l.masks.is_empty()
        ||!l.modifiers.is_empty()||l.shape.is_some()||l.path_style.is_some()||l.blend!="normal"
        ||crate::camera_solve::is_shadow_catcher(doc,&l.id)||crate::roto::attached(doc,l)
        ||!crate::evaluate::layer_values(l,time).is_ok_and(|(_,opacity)|opacity==1.)
    {return None;}
    if let Some(e)=&l.extrusion{
        // Native extruded text geometry reads the already outlined portable
        // SVG bytes, not the system font. Its material slots must all resolve.
        let source=l.source.as_ref()?;
        doc.assets.iter().find(|a|&a.id==source&&a.kind=="text"&&a.path.is_some())?;
        let text=crate::text::source(doc,source)?;if text.color[3]!=255{return None;}
        for id in e.materials.iter().flatten(){
            crate::text3d::materials::get(doc,id)?.resolved(doc).ok()?;
        }
        let (surfaces,alpha)=crate::text3d::surfaces(doc,l);
        if alpha!=1.{return None;}
        for s in &surfaces{surface_witness(doc,s,time,registry,branches)?;}
    }else{
        doc.assets.iter().find(|a|Some(&a.id)==l.source.as_ref()&&a.kind=="mesh"&&a.primitive.is_some()&&a.path.is_none())?;
        if let Some(id)=&l.material{crate::text3d::materials::get(doc,id)?.resolved(doc).ok()?;}
        if let Some(s)=crate::lighting::authored_surface(doc,&l.id){surface_witness(doc,&s,time,registry,branches)?;}
        else if l.material.is_some(){return None;}
    }
    Some(())
}
fn stage_key(doc:&Document,layers:&[&Layer],time:Time,nesting:usize)->Option<Key>{
    if crate::rigging::active(doc){return None;}
    // Unknown dependency domains remain on exact live path. In particular
    // no external file identity guessing and no camera-dependent GI reuse
    // across frames. Refuse adaptive/diagnostic render routes in this tier.
    if crate::render_3d_image::has_binding(doc)||!requested(doc)||nesting!=0||layers.is_empty()
        ||doc.composition().layers.iter().any(|l|l.render_time.is_some()||(!l.scene_3d&&l.object_transform.is_some()))
        ||crate::motion_blur::active(doc)||crate::node_graph::active(doc)||crate::modifiers::active(doc)
        ||crate::lighting::light(doc).environment.is_some()
        ||crate::gpu_local_raster::explicit_diagnostic()||crate::gpu_local_raster::forced_refusal()
        ||crate::render::gpu_projected_this_preview()
        ||crate::scene_render_settings::layout_active(doc)||crate::scene_render_settings::hardware_active(doc)||crate::scene_render_settings::wireframe_active(doc).is_some()
        ||crate::lighting::inspection_light_requested(doc)
        ||!doc.composition().layers.iter().any(|l|compositor_only(l,doc)||post_adjustment_only(l,doc))
    {return None}
    // Lens/depth/optical sample scopes are not an independent compositor
    // post here. Even a legacy solid existing alongside a tail adjustment
    // must not seed/reuse this tier while a physical/hardware aperture is active.
    if doc.composition().layers.iter().any(|l|post_adjustment_only(l,doc))
        &&crate::scene_render_settings::effective_lens(doc,time).ok()?.radius!=0.{return None;}
    // 2D links cannot cross into native 3D by parenting validation.
    // Refuse actual parent relationships, but retain native viewport-generated
    // parentless affine offsets in the exact full-document key.
    if doc.extensions.get(crate::parenting::EXT).is_some_and(|v|v.as_object().is_none_or(|links|links.values().any(|l|l.get("parent").is_some_and(|p|!p.is_null())))){return None;}
    let registry=crate::plugin_api::external_effect_generation()?;
    let mut branches=Vec::new();
    for l in doc.composition().layers.iter().filter(|l|l.scene_3d){opaque_native_source(doc,l,time,registry,&mut branches)?;}
    if !layers.iter().all(|l|l.scene_3d){return None;}
    branches.sort();branches.dedup();
    let sources=file_witnesses(doc)?;
    let frame_bytes=(doc.composition().width as usize).checked_mul(doc.composition().height as usize)?.checked_mul(16)?;
    if frame_bytes>MAX_BYTES{return None}
    // Full exact document except narrowly proven compositor-only scalar
    // values. All 3D members, inactive casters, lights/cameras, asset recipes,
    // render settings, order, dimensions, viewport metadata and unknown
    // extensions remain exact. This is deliberately not a best-effort hash.
    let mut reduced=doc.clone();
    for original in doc.composition().layers.iter().filter(|l|compositor_only(l,doc)){
        let l=reduced.composition_mut().layers.iter_mut().find(|l|l.id==original.id)?;
        l.position=[0.;2];l.size=[1.;2];l.transform=Default::default();l.opacity=1.;
        l.color_linear=[0.;4];l.tracks.clear();l.expressions.clear();l.animation_nodes.clear();
    }
    // Only the certified post chain's numeric controls/bypass vary. Its
    // layer, effects' id/kind/order and all nonnumeric dependencies remain.
    // The actual compositor executes the edited adjustment on every hit.
    for original in doc.composition().layers.iter().filter(|l|post_adjustment_only(l,doc)){
        let l=reduced.composition_mut().layers.iter_mut().find(|l|l.id==original.id)?;
        for e in &mut l.effects{e.params.clear();e.amount=0.;e.enabled=false;}
    }
    let bytes=serde_json::to_vec(&reduced).ok()?;
    if bytes.len()>MAX_KEY{return None}
    Some(Key{bytes,time,nesting,preview:crate::scene_render_settings::preview_detail_active(),group:layers.iter().map(|l|l.id.clone()).collect(),sources,registry,branches})
}

pub(crate) fn render(
    doc:&Document,layers:&[&Layer],time:Time,nesting:usize,
    cancelled:&dyn Fn()->bool,live:impl FnOnce()->Result<GpuFrame>
)->Result<GpuFrame>{
    crate::render::check_cancelled(cancelled)?;
    // A host explicitly requesting interactive native projection may already
    // hold the exact shared geometry-only scope. Do not erase it when its
    // full-frame compositor stage is ineligible (e.g. mixed material/text).
    // Frame contribution admission still uses the unchanged strict key.
    let live=||with_shared_bvh(requested(doc)||shared_bvh_requested(),live);
    let Some(key)=stage_key(doc,layers,time,nesting)else{return live()};
    let epoch=EPOCH.load(Ordering::SeqCst);
    let cache=CACHE.get_or_init(Default::default);
    let hit=cache.lock().ok().and_then(|mut entries|{
        entries.retain(|e|e.epoch==epoch);
        let i=entries.iter().position(|e|e.key==key)?;
        let entry=entries.remove(i);let frame=entry.frame.clone();entries.push(entry);Some(frame)
    });
    if let Some(frame)=hit{
        let context=frame.context();
        // Never hold the cache lock while obtaining or validating the GPU
        // context. Purge/device-loss may run on another render worker.
        let current=crate::gpu_context::shared().ok();
        if current.is_some_and(|g|Arc::ptr_eq(&g,&context))&&context.ensure_healthy().is_ok()
            &&EPOCH.load(Ordering::SeqCst)==epoch
            &&stage_key(doc,layers,time,nesting).as_ref()==Some(&key)
            &&EPOCH.load(Ordering::SeqCst)==epoch{
            crate::profile_capture::count("3D resident stage cache hit",1);
            crate::render::check_cancelled(cancelled)?;
            return Ok(frame)
        }
        if let Ok(mut entries)=cache.lock(){entries.retain(|e|e.epoch==EPOCH.load(Ordering::SeqCst)&&e.key!=key);}
    }
    crate::profile_capture::count("3D resident stage cache miss",1);
    let frame=live()?;
    crate::render::check_cancelled(cancelled)?;
    if EPOCH.load(Ordering::SeqCst)!=epoch||stage_key(doc,layers,time,nesting).as_ref()!=Some(&key){return Ok(frame)}
    let bytes=(frame.width()as usize).saturating_mul(frame.height()as usize).saturating_mul(16).saturating_add(key.bytes.len()).saturating_add(key.branches.iter().map(Vec::len).sum::<usize>()).saturating_add(key.sources.iter().map(|s|s.path.len()+s.identity.len()+32).sum::<usize>());
    if bytes<=MAX_BYTES{
        if let Ok(mut entries)=cache.lock(){
            if EPOCH.load(Ordering::SeqCst)==epoch{
                entries.retain(|e|e.epoch==epoch&&e.key!=key);
                while !entries.is_empty()&&(entries.len()>=MAX_ENTRIES||entries.iter().map(|e|e.bytes).sum::<usize>()+bytes>MAX_BYTES){entries.remove(0);}
                entries.push(Entry{epoch,key,frame:frame.clone(),bytes});
                crate::profile_capture::count("3D resident stage cache retained bytes",entries.iter().map(|e|e.bytes).sum::<usize>()as u64);
            }
        }
    }
    Ok(frame)
}

#[cfg(any(test,afs_scene_stage_diagnostic))]
mod tests{
 use super::*;
 use crate::{editor,lighting,primitives,render};
 fn fixture()->(Document,String,String){
    let (mut d,mesh)=primitives::add(&editor::blank(),"cube").unwrap();
    let overlay=d.composition().layers.iter().find(|l|!l.scene_3d&&l.kind=="solid").unwrap().id.clone();
    d.composition_mut().layers.iter_mut().find(|l|l.id==overlay).unwrap().source=None;
    request(&mut d);d.validate().unwrap();(d,mesh,overlay)
 }
 fn for_mesh(doc:&Document,id:&str,t:Time)->Option<Key>{let layer=doc.composition().layers.iter().find(|l|l.id==id)?;stage_key(doc,&[layer],t,0)}
 #[cfg_attr(test,test)]
 pub(super) fn exact_stage_key_ignores_only_certified_compositor_scalar_edits(){
    let(d,id,overlay)=fixture();let time=Time::new(0,1).unwrap();let base=for_mesh(&d,&id,time).expect("native opaque fixture admits");
    let mut changed=d.clone();let l=changed.composition_mut().layers.iter_mut().find(|l|l.id==overlay).unwrap();l.color_linear=[0.9,0.2,0.1,1.];l.opacity=0.5;l.position[0]+=10.;l.transform.rotation=20.;
    assert_eq!(Some(base.clone()),for_mesh(&changed,&id,time));
    let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position[0]+=1.;assert_ne!(Some(base.clone()),for_mesh(&changed,&id,time));
    let mut changed=d.clone();let src=changed.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();changed.assets.iter_mut().find(|a|a.id==src).unwrap().primitive.as_mut().unwrap().segments+=1;assert_ne!(Some(base.clone()),for_mesh(&changed,&id,time));
    let mut changed=d.clone();changed.composition_mut().render_engine.final_render.transport_samples=9;assert_ne!(Some(base.clone()),for_mesh(&changed,&id,time));
    assert_ne!(Some(base.clone()),for_mesh(&d,&id,Time::new(1,24).unwrap()));
    let (camera_doc,_)=crate::scene3d::add_camera(&d).unwrap();assert_ne!(Some(base.clone()),for_mesh(&camera_doc,&id,time));
    let mut changed=d.clone();let light=lighting::light(&changed);let s=lighting::Surface{roughness:0.14,color:[0.5,0.1,0.3],..Default::default()};lighting::set(&mut changed,&id,s,light).unwrap();assert_ne!(Some(base.clone()),for_mesh(&changed,&id,time));
    let mut changed=d.clone();changed.composition_mut().width+=1;assert_ne!(Some(base.clone()),for_mesh(&changed,&id,time));let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().visible=false;assert_ne!(Some(base.clone()),for_mesh(&changed,&id,time));
    let mut changed=d.clone();changed.extensions.insert("org.aetherflow.viewport-projection".into(),serde_json::json!({"composition":d.composition().id,"view":[0,0,2,1280,720]}));assert_ne!(Some(base.clone()),for_mesh(&changed,&id,time));
    let mut changed=d.clone();changed.extensions.insert("unknown-render-dependency".into(),serde_json::json!(1));assert_ne!(Some(base),for_mesh(&changed,&id,time));
 }
 #[cfg_attr(test,test)]
 pub(super) fn uncertain_background_external_and_graph_inputs_never_admit(){
    let(d,id,overlay)=fixture();let t=Time::new(0,1).unwrap();
    let mut changed=d.clone();changed.extensions.remove(REQUEST);assert!(for_mesh(&changed,&id,t).is_none(),"legacy/default remains live");
    let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().opacity=0.8;assert!(for_mesh(&changed,&id,t).is_none());
    let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().render_time=Some(t);assert!(for_mesh(&changed,&id,t).is_none(),"unserialized effective time is refused");
    let mut changed=d.clone();changed.assets[0].path=Some("/unadmitted/external-media.png".into());assert!(for_mesh(&changed,&id,t).is_none());
    let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==overlay).unwrap().effects.push(crate::effects::default_effect("invert"));assert!(for_mesh(&changed,&id,t).is_none(),"no other compositor-only layer");
    let mut changed=d.clone();let mat=lighting::Surface{transmission:0.3,..Default::default()};
    // The low-level material API may reject optical features on a primitive
    // outside its certified feature gate; either refusal or key miss is safe.
    let light=lighting::light(&changed);if lighting::set(&mut changed,&id,mat,light).is_ok(){assert!(for_mesh(&changed,&id,t).is_none());}
 }
 #[cfg_attr(test,test)]
 #[cfg(unix)]
 pub(super) fn content_digest_and_identity_refuse_stale_static_files(){
    let(d,id,_)=fixture();let t=Time::new(0,1).unwrap();
    let path=std::env::temp_dir().join(format!("aetherflow-stage-{}.png",uuid::Uuid::new_v4()));
    image::RgbaImage::from_pixel(1,1,image::Rgba([255,0,0,255])).save(&path).unwrap();
    let mut d=d;d.assets.push(crate::document::ProjectItem{id:"stage-test-image".into(),name:"still".into(),kind:"image".into(),size:[1.,1.],color_linear:[1.;4],path:Some(path.to_string_lossy().into()),path_geometry:None,primitive:None,shape:None,duration:None});
    let base=for_mesh(&d,&id,t).expect("static source");let before=std::fs::metadata(&path).unwrap().modified().unwrap();
    let len=std::fs::metadata(&path).unwrap().len();
    image::RgbaImage::from_pixel(1,1,image::Rgba([0,0,255,255])).save(&path).unwrap();assert_eq!(len,std::fs::metadata(&path).unwrap().len());std::fs::File::options().write(true).open(&path).unwrap().set_modified(before).unwrap();
    let changed=for_mesh(&d,&id,t).unwrap();assert_ne!(base.sources[0].digest,changed.sources[0].digest);assert_ne!(base,changed);
    std::fs::remove_file(&path).unwrap();assert!(for_mesh(&d,&id,t).is_none());
    let mut d2=d;d2.assets.last_mut().unwrap().kind="video".into();assert!(for_mesh(&d2,&id,t).is_none());
 }
 fn append_post_adjustment(doc:&mut Document)->String{
    let mut l=editor::blank().composition().layers[0].clone();
    l.id=editor::unique_layer_id(doc);l.kind="adjustment".into();l.name="Native post adjustment".into();
    l.source=None;l.position=[0.;2];l.size=[doc.composition().width as f64,doc.composition().height as f64];l.color_linear=[0.;4];
    l.effects=vec![crate::effects::default_effect("invert")];l.effects[0].amount=0.25;
    let id=l.id.clone();doc.composition_mut().layer_order.push(id.clone());doc.composition_mut().layers.push(l);
    editor::feature(doc,"adjustment-layers.v1");editor::feature(doc,"color-effects.v1");id
 }
 #[cfg_attr(test,test)]
 pub(super) fn exact_tail_post_controls_only_keep_stage_key(){
    let(mut d,mesh,overlay)=fixture();d.composition_mut().layers.retain(|l|l.id!=overlay);d.composition_mut().layer_order.retain(|id|id!=&overlay);
    let post=append_post_adjustment(&mut d);d.validate().unwrap();
    let t=Time::new(0,1).unwrap();let base=for_mesh(&d,&mesh,t).expect("certified post stage admits");
    assert!(!crate::render::adaptive_native_3d_supported(&d),"actual adjustment keeps authored full raster");
    assert!(full_post_preview_supported(&d));let mut host=d.clone();host.extensions.remove(REQUEST);assert!(configure_preview_request(&mut host,true));
    let mut changed=d.clone();let e=&mut changed.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap().effects[0];e.amount=0.75;
    assert_eq!(Some(base.clone()),for_mesh(&changed,&mesh,t));
    changed.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap().effects[0].enabled=false;assert_eq!(Some(base.clone()),for_mesh(&changed,&mesh,t));
    let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap().effects[0]=crate::effects::default_effect("exposure");
    assert_ne!(Some(base.clone()),for_mesh(&changed,&mesh,t),"effect-chain identity exact");
    let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap().effects[0].kind="unknown-compositor-effect".into();
    assert!(for_mesh(&changed,&mesh,t).is_none());assert!(!configure_preview_request(&mut changed,true));
    let mut changed=d.clone();changed.composition_mut().layer_order.retain(|id|id!=&post);changed.composition_mut().layer_order.insert(0,post.clone());
    assert!(for_mesh(&changed,&mesh,t).is_none());assert!(!configure_preview_request(&mut changed,true));
    let mut changed=d.clone();changed.composition_mut().render_engine.final_render.lens.radius=10;
    assert!(for_mesh(&changed,&mesh,t).is_none(),"active aperture refused");
    let mut changed=d.clone();crate::precision::set(&mut changed,16).unwrap();assert_ne!(Some(base.clone()),for_mesh(&changed,&mesh,t),"working precision exact");
    let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==mesh).unwrap().object_transform.as_mut().unwrap().position[0]+=2.;
    assert_ne!(Some(base.clone()),for_mesh(&changed,&mesh,t));
    assert_ne!(Some(base),for_mesh(&d,&mesh,Time::new(1,24).unwrap()));
 }
 #[cfg_attr(test,test)]
 #[cfg_attr(test,ignore="actual recovered HOLLOW source, CPU eligibility only")]
 pub(super) fn actual_recovered_hollow_post_admission(){
    let input_source=std::env::var_os("AFS_REVIEW_RESIDENT_PROJECT").expect("Explicit local project fixture");
     let input=Path::new(&input_source);
    let effect_source=std::env::var_os("AFS_REVIEW_STOCK_EFFECTS").expect("Explicit stock effect directory");
     let effects=Path::new(&effect_source);
    let ids=["com.aetherflow.builtin.voronoi-noise","com.aetherflow.builtin.turbulence-noise","studio.aetherflow.levels","studio.aetherflow.invert"];
    crate::plugin_api::configure_external_effects(effects,ids.into_iter().map(str::to_owned).collect()).unwrap();
    let mut d=crate::storage::open(input).unwrap();let post=append_post_adjustment(&mut d);request(&mut d);d.validate().unwrap();let t=Time::new(0,1).unwrap();
    let mesh=d.composition().layers.iter().find(|l|l.scene_3d&&l.kind=="solid").unwrap().id.clone();
    let Some(base)=for_mesh(&d,&mesh,t)else{eprintln!("actual recovered HOLLOW remains safely refused by existing scene dependency certificate");return;};
    let mut changed=d.clone();changed.composition_mut().layers.iter_mut().find(|l|l.id==post).unwrap().effects[0].amount=0.8;
    assert_eq!(Some(base),for_mesh(&changed,&mesh,t));eprintln!("actual recovered HOLLOW tail adjustment eligible and independent key exact");
 }
 fn attached_hollow_fixture()->(Document,String,String){
    // Explicit native artist project, read-only. Only an isolated clone gains
    // a simple 2D overlay. No baked stand-in or modified source file.
    let project_source=std::env::var_os("AFS_REVIEW_ATTACHED_SCENE").expect("Explicit local project fixture");
     let effect_source=std::path::PathBuf::from(std::env::var_os("AFS_REVIEW_ATTACHED_EFFECTS").expect("Explicit stock effect directory"));
    let ids=["com.aetherflow.builtin.gradient","com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","studio.aetherflow.levels","studio.aetherflow.invert","studio.aetherflow.curves"];
    crate::plugin_api::configure_external_effects(&effect_source,ids.into_iter().map(str::to_owned).collect()).unwrap();
    let mut d=crate::storage::open(Path::new(&project_source)).unwrap();
    let mut overlay=editor::blank().composition().layers[0].clone();
    overlay.id=editor::unique_layer_id(&d);overlay.source=None;overlay.name="Stage certification overlay".into();overlay.size=[64.,64.];overlay.position=[810.,50.];overlay.color_linear=[0.8,0.1,0.3,1.];overlay.opacity=0.4;
    let overlay_id=overlay.id.clone();d.composition_mut().layer_order.push(overlay_id.clone());d.composition_mut().layers.push(overlay);
    request(&mut d);d.validate().unwrap();(d,"h-stone-0-2".into(),overlay_id)
 }
 #[cfg_attr(test,test)]
 #[cfg_attr(test,ignore="requires original authorized attached artist source files/effect packages; CPU-only exact admission")]
 pub(super) fn actual_hollow_stage_key_graph_file_light_projection_invalidation(){
    let(d,id,overlay)=attached_hollow_fixture();let t=Time::new(143,24).unwrap();
    let base=for_mesh(&d,&id,t).expect("actual HOLLOW branch witnesses admit");
    assert!(base.sources.len()>=30);assert!(base.branches.len()>20);
    // The host-only stage request must not invalidate the already qualified
    // material graph cache when startup/preview toggles this optimization.
    let mut default=d.clone();default.extensions.remove(REQUEST);
    let registry=crate::plugin_api::external_effect_generation().unwrap();
    let mut actual=Vec::new();let mut expected=Vec::new();
    for l in d.composition().layers.iter().filter(|l|l.scene_3d){opaque_native_source(&d,l,t,registry,&mut actual).unwrap();}
    for l in default.composition().layers.iter().filter(|l|l.scene_3d){opaque_native_source(&default,l,t,registry,&mut expected).unwrap();}
    assert_eq!(actual,expected,"Q4 static material branch keys exact with host stage request toggled");

    let mut changed=d.clone();let l=changed.composition_mut().layers.iter_mut().find(|l|l.id==overlay).unwrap();l.color_linear=[0.1,0.8,0.3,1.];l.opacity=0.2;l.position[0]+=4.;
    assert_eq!(Some(base.clone()),for_mesh(&changed,&id,t),"pure 2D edit keeps actual branch witnesses");
    let mut changed=d.clone();let l=changed.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();l.object_transform.as_mut().unwrap().position[0]+=10.;
    assert_ne!(Some(base.clone()),for_mesh(&changed,&id,t));
    let mut changed=d.clone();
    // Reachability witness rejects these branches rather than trusting a
    // mutable source-kind/timeline label. Actual HOLLOW image asset is now
    // an uncertified dynamic input; missing/dynamic files bypass entirely.
    let asset=changed.assets.iter_mut().find(|a|a.kind=="image").unwrap();asset.kind="video".into();
    assert!(for_mesh(&changed,&id,t).is_none());
    let mut changed=d.clone();let l=changed.composition_mut().layers.iter_mut().find(|l|l.camera.is_some()).unwrap();l.camera.as_mut().unwrap().zoom+=1.;
    assert_ne!(Some(base.clone()),for_mesh(&changed,&id,t));
    let mut changed=d.clone();let mut book=crate::workflows::read(&changed).unwrap();let e=book.workflows.iter_mut().flat_map(|w|&mut w.nodes).find_map(|n|n.effect.as_mut()).unwrap();e.amount*=0.9;crate::workflows::store(&mut changed,&book).unwrap();assert_ne!(Some(base.clone()),for_mesh(&changed,&id,t));
    let mut changed=d.clone();let stat=changed.composition().layers.iter().filter_map(|l|l.material.as_ref()).filter_map(|id|crate::text3d::materials::get(&changed,id)).find(|m|m.graph.is_some()).unwrap();
    let mut book=crate::workflows::read(&changed).unwrap();let g=stat.graph.unwrap();let n=book.workflows.iter_mut().find(|w|w.id==g.workflow).unwrap().nodes.iter_mut().find(|n|n.id==g.node).unwrap();n.material.as_mut().unwrap().roughness=0.21;crate::workflows::store(&mut changed,&book).unwrap();assert_ne!(Some(base.clone()),for_mesh(&changed,&id,t));
    let mut changed=d.clone();changed.extensions.insert("org.aetherflow.viewport-projection".into(),serde_json::json!({"composition":d.composition().id,"view":[0,0,2,1280,720]}));assert_ne!(Some(base.clone()),for_mesh(&changed,&id,t));
    assert_ne!(Some(base),for_mesh(&d,&id,Time::new(144,24).unwrap()));
 }
 #[cfg_attr(test,test)]
 #[cfg_attr(test,ignore="requires exclusive real native GPU lease and authorized actual HOLLOW source files")]
 pub(super) fn actual_hollow_stage_resident_reuse_after_compositor_edit(){
    let(mut d,_id,overlay)=attached_hollow_fixture();let t=Time::new(143,24).unwrap();
    // Native viewport region preserves original projection and exact live
    // materials; no resize/upscale. Root controls lease; this is not run by default.
    let draw=|doc:&Document|render::viewport_gpu_cancelable(doc,t,[797.,31.],2.,[340,212],&||false).unwrap().readback_image().unwrap();
    let mut default=d.clone();default.extensions.remove(REQUEST);
    let timed=|d:&Document,label:&str|{let start=std::time::Instant::now();let cap=crate::profile_capture::begin();let image=draw(d);let report=cap.finish_report();eprintln!("{label}: wall {:.3}s; profile {}",start.elapsed().as_secs_f64(),serde_json::to_string(&report).unwrap());(image,report)};
    let (a,_)=timed(&default,"HOLLOW cold default");
    let (b,report)=timed(&d,"HOLLOW warm seed");assert_eq!(a.pixels,b.pixels);assert!(report.counters.iter().any(|c|c.label=="3D resident stage cache miss"));
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==overlay).unwrap();l.color_linear=[0.1,0.8,0.3,1.];l.opacity=0.2;
    default=d.clone();default.extensions.remove(REQUEST);
    let (changed,_)=timed(&default,"HOLLOW warm live 2D edit");
    let (hit,report)=timed(&d,"HOLLOW resident 2D edit");assert_eq!(changed.pixels,hit.pixels);assert!(report.counters.iter().any(|c|c.label=="3D resident stage cache hit"));
    assert_ne!(hit.pixels,a.pixels,"2D overlay edit visibly changes output");
    let l=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();l.object_transform.as_mut().unwrap().position[0]+=10.;
    let (changed_light,report)=timed(&d,"HOLLOW light invalidation");assert!(report.counters.iter().any(|c|c.label=="3D resident stage cache miss"));
    default=d.clone();default.extensions.remove(REQUEST);let (expected,_)=timed(&default,"HOLLOW changed light live");assert_eq!(changed_light.pixels,expected.pixels);
 }
 #[cfg_attr(test,test)]
 #[cfg_attr(test,ignore="requires real native GPU; qualify exact frame output and dispatch before enabling host request")]
 pub(super) fn actual_resident_stage_hit_matches_live_after_2d_edit(){
    let(mut d,id,overlay)=fixture();let t=Time::new(0,1).unwrap();
    // Small GPU fixture; identical frame dimensions throughout.
    d.composition_mut().width=128;d.composition_mut().height=96;
    let background=d.composition_mut().layers.iter_mut().find(|l|l.id==overlay).unwrap();background.position=[0.;2];background.size=[128.,96.];background.color_linear=[0.2,0.3,0.4,1.];
    let source=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();source.object_transform.as_mut().unwrap().position=[64.,48.,0.];source.object_transform.as_mut().unwrap().scale=[0.2;3];
    let mut live=d.clone();live.extensions.remove(REQUEST);
    let draw=|doc:&Document|render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();
    let a=draw(&live);let cap=crate::profile_capture::begin();let b=draw(&d);let r=cap.finish_report();assert_eq!(a.pixels,b.pixels);assert!(r.counters.iter().any(|c|c.label=="3D resident stage cache miss"&&c.sum==1));
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==overlay).unwrap();l.color_linear=[1.,0.,0.,1.];l.opacity=0.5;
    let mut live=d.clone();live.extensions.remove(REQUEST);let expected=draw(&live);
    let cap=crate::profile_capture::begin();let actual=draw(&d);let r=cap.finish_report();assert_eq!(actual.pixels,expected.pixels);assert!(r.counters.iter().any(|c|c.label=="3D resident stage cache hit"&&c.sum==1));assert_ne!(actual.pixels,a.pixels);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.object_transform.as_mut().unwrap().position[0]+=8.;
    let cap=crate::profile_capture::begin();let changed=draw(&d);let r=cap.finish_report();assert!(r.counters.iter().any(|c|c.label=="3D resident stage cache miss"&&c.sum==1));let mut live=d.clone();live.extensions.remove(REQUEST);assert_eq!(changed.pixels,draw(&live).pixels);
 }
}

#[cfg(afs_scene_stage_diagnostic)]
pub(crate) fn diagnostic_cpu(){
    tests::exact_stage_key_ignores_only_certified_compositor_scalar_edits();
    tests::exact_tail_post_controls_only_keep_stage_key();
    tests::uncertain_background_external_and_graph_inputs_never_admit();
    #[cfg(unix)] tests::content_digest_and_identity_refuse_stale_static_files();
    tests::actual_hollow_stage_key_graph_file_light_projection_invalidation();
    tests::actual_recovered_hollow_post_admission();
    crate::gpu_scene::exact_world_bvh_survives_worker_replacement_without_old_material_records();
}
#[cfg(afs_scene_stage_diagnostic)]
pub(crate) fn diagnostic_gpu(){
    tests::actual_resident_stage_hit_matches_live_after_2d_edit();
    tests::actual_hollow_stage_resident_reuse_after_compositor_edit();
}
