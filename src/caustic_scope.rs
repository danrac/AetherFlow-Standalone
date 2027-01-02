//! Native bounded caustic authoring and diagnostic scope. Layer identities
//! and the receiver face pair resolve against actual evaluated world geometry.
use std::cell::{Cell,RefCell};
use crate::{document::Document,Result,error};
#[derive(Clone,Debug)]
pub struct Config{
    pub composition:String,pub caster:String,pub receiver:String,
    /// Actual native mesh triangle pair for one rectangular receiver face.
    pub receiver_faces:[u32;2],pub light_slot:u32,pub photon_grid:u32,pub chart_size:u32,
    /// Explicit diagnostic readback only, never live artist preview.
    pub capture_flux:bool,
}
#[derive(Clone,Debug)]
pub struct FluxProof{pub chart:u32,pub values:Vec<u32>,pub origin:[f32;3],pub u:[f32;3],pub v:[f32;3],pub emitted_quantum:u32}
thread_local!{
    static ACTIVE:RefCell<Option<Config>>=const{RefCell::new(None)};
    static USED:Cell<u32>=const{Cell::new(0)};
    static FLUX:RefCell<Option<FluxProof>>=const{RefCell::new(None)};
    static CAMERA_WATER:Cell<bool>=const{Cell::new(false)};
    static SUBMERGED_CUBE:RefCell<Option<String>>=const{RefCell::new(None)};
    static WATER:RefCell<Option<Option<crate::caustic_water::WaterField>>>=const{RefCell::new(None)};
}
fn fail(s:&str)->crate::Error{error("CAUSTIC_PROTOTYPE_REFUSED","scene3d",s)}
pub(crate) fn water()->Option<crate::caustic_water::WaterField>{WATER.with(|v|v.borrow().as_ref().and_then(Clone::clone))}
pub(crate) fn water_active()->bool{WATER.with(|v|v.borrow().is_some())}
/// First actual water tier: one certified open interface, one rectangular
/// diffuse receiver. Opaque nearest-hit geometry blocks photons; other
/// receiver charts remain unsupported, not a fake projected texture.
pub fn with_native_water_caustic_prototype<T>(doc:&Document,time:crate::document::Time,config:Config,render:impl FnOnce()->Result<T>)->Result<(T,Option<FluxProof>)>{
    if active()||water_active(){return Err(fail("Nested water caustics unsupported"));}
    // No separately evaluated or stale geometry: the actual render's native
    // prepass must certify and capture the selected layer before packing.
    if doc.composition().id!=config.composition||time.validated().is_err(){return Err(fail("Invalid selected native water composition/time"));}
    struct Reset;impl Drop for Reset{fn drop(&mut self){WATER.with(|v|*v.borrow_mut()=None);}}
    WATER.with(|v|*v.borrow_mut()=Some(None));let _reset=Reset;
    with_native_caustic_prototype(config,render)
}
/// One floor plus a wholly submerged native opaque cube. Separate scope
/// leaves prior one-chart closed-glass/water API and packet exact.
pub fn with_native_water_cube_caustic_prototype<T>(doc:&Document,time:crate::document::Time,config:Config,cube:&str,render:impl FnOnce()->Result<T>)->Result<(T,Option<FluxProof>)>{
    if active()||cube==config.caster||cube==config.receiver{return Err(fail("Invalid submerged cube identity"));}
    let l=doc.composition().layers.iter().find(|l|l.id==cube).ok_or_else(||fail("Missing submerged cube"))?;
    let a=l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).ok_or_else(||fail("Missing submerged cube native source"))?;
    let water_layer=doc.composition().layers.iter().find(|l|l.id==config.caster).ok_or_else(||fail("Missing native animated Water Surface"))?;
    let water_asset=water_layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).ok_or_else(||fail("Missing native Water Surface asset"))?;
    if !matches!(crate::geometry::recipe(water_asset),Some(crate::geometry::Geometry::WaterSurface(_))){return Err(fail("Multiple receivers require native animated rectangular Water Surface, not arbitrary imported open contour"));}
    if !a.primitive.as_ref().is_some_and(|p|p.kind=="cube"&&p.geometry.is_none()){return Err(fail("Only a native unmodified cube can own six submerged receiver charts"));}
    struct Reset;impl Drop for Reset{fn drop(&mut self){SUBMERGED_CUBE.with(|v|*v.borrow_mut()=None);}}
    SUBMERGED_CUBE.with(|v|*v.borrow_mut()=Some(cube.into()));let _reset=Reset;
    with_native_water_caustic_prototype(doc,time,config,render)
}
/// Experimental true camera-side refraction of the same native selected
/// animated water interface. Separate opt-in keeps forward-only proof intact.
pub fn with_native_water_camera_caustic_prototype<T>(doc:&Document,time:crate::document::Time,config:Config,cube:&str,render:impl FnOnce()->Result<T>)->Result<(T,Option<FluxProof>)>{
    if active()||camera_water(){return Err(fail("Nested camera water unsupported"));}
    struct Reset;impl Drop for Reset{fn drop(&mut self){CAMERA_WATER.with(|v|v.set(false));}}
    CAMERA_WATER.with(|v|v.set(true));let _reset=Reset;
    with_native_water_cube_caustic_prototype(doc,time,config,cube,render)
}
pub(crate) fn camera_water()->bool{CAMERA_WATER.with(Cell::get)}
pub(crate) fn submerged_cube()->Option<String>{SUBMERGED_CUBE.with(|v|v.borrow().clone())}
pub(crate) fn capture_water_frame(layer:&crate::document::Layer,surface:Option<&crate::lighting::Surface>,is_mesh:bool,opacity:f64,vertices:&[[f64;3]],faces:&[[usize;3]],normals:Option<&[[[f64;3];3]]>)->Result<()>{
    let mesh=crate::caustic_water::from_world(layer,surface,is_mesh,opacity,vertices,faces,normals)?;
    WATER.with(|v|{let mut v=v.borrow_mut();let field=v.as_mut().ok_or_else(||fail("Water scope missing"))?;
        if let Some(old)=field.as_ref(){if old.ior!=mesh.ior||old.packed_triangles()!=mesh.packed_triangles(){return Err(fail("Selected water geometry differs between native collection passes"));}}
        else{*field=Some(mesh);}Ok(())
    })
}
pub fn active()->bool{ACTIVE.with(|x|x.borrow().is_some())}
pub(crate) fn config()->Option<Config>{ACTIVE.with(|x|x.borrow().clone())}
pub(crate) fn record_flux(v:FluxProof){FLUX.with(|x|*x.borrow_mut()=Some(v));}
pub(crate) fn note_dispatched(){USED.with(|x|x.set(x.get()+1));}
pub fn with_native_caustic_prototype<T>(config:Config,render:impl FnOnce()->Result<T>)->Result<(T,Option<FluxProof>)>{
    if active()||config.caster==config.receiver||config.receiver_faces[0]==config.receiver_faces[1]||config.light_slot>=8{return Err(fail("Invalid isolated caustic selection"));}
    struct Reset;impl Drop for Reset{fn drop(&mut self){ACTIVE.with(|x|*x.borrow_mut()=None);USED.with(|x|x.set(0));FLUX.with(|x|*x.borrow_mut()=None);}}
    ACTIVE.with(|x|*x.borrow_mut()=Some(config));USED.with(|x|x.set(0));FLUX.with(|x|*x.borrow_mut()=None);let _reset=Reset;
    let result=render()?;
    if USED.with(|x|x.get())!=1{return Err(fail("Expected one actual native caustic scene dispatch; no silent fallback or partial result"));}
    let flux=FLUX.with(|x|x.borrow_mut().take());
    Ok((result,flux))
}
// The role is transient data on actual native secondary triangles. Each
// frame regenerates it from the named layer and native face order.
pub(crate) fn tag(doc:&Document,layer:&crate::document::Layer,face:usize,surface:Option<&crate::lighting::Surface>,dielectric:u32)->Result<Option<[u32;2]>>{
    ACTIVE.with(|active|{
    let config=active.borrow();let Some(c)=config.as_ref()else{return Ok(None);};
    if doc.composition().id!=c.composition{return Err(fail("Nested/multiple composition caustics unsupported"));}
    if layer.id==c.caster{
        if water_active(){return Err(fail("Open water must not enter the stock secondary packet"));}
        let Some(s)=surface else{return Err(fail("Selected caster has no actual native material"));};
        if dielectric==0||dielectric>=65536||!crate::scene_render_settings::closed_dielectric(doc,layer,s)
            ||s.transmission!=1.||s.transmission_roughness!=0.||!s.maps.is_empty()||s.subsurface!=0.||s.object_field.is_some()||s.color!=[1.;3]{
            return Err(fail("Caustic caster must be one certified native clear white closed dielectric, no rough/maps/SSS"));
        }
        return Ok(Some([1,face as u32]));
    }
    let cube=submerged_cube().as_deref()==Some(&layer.id);
    if layer.id==c.receiver||cube{
        let Some(s)=surface else{return Err(fail("Selected receiver has no actual native material"));};
        if dielectric!=0||s.transmission!=0.||s.subsurface!=0.||s.metallic!=0.||s.specular!=0.||s.texture.is_some()||!s.maps.is_empty()||s.object_field.is_some()
            ||layer.opacity!=1.||!layer.masks.is_empty()||!layer.modifiers.is_empty()||layer.effects.iter().any(|x|x.enabled){
            return Err(fail("Prototype receiver must be an unmasked native diffuse rectangular face"));
        }
        return Ok(Some([if cube{3}else{2},face as u32]));
    }
    Ok(None)
    })
}

// Sparse, typed, composition-owned authoring. Off and Fast Raster preserve
// all selections. No selection from name guessing or mutable light ordinal.
pub const FEATURE:&str="native-water-caustics.v1";
const EXT:&str="org.aetherflow.water-caustics";
#[derive(Clone,Debug,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Authoring{
 pub enabled:bool,
 pub water:String,
 pub floor:String,
 pub submerged_cube:String,
 pub light:String,
 pub photon_grid:u32,
}
impl Default for Authoring{fn default()->Self{Self{enabled:false,water:String::new(),floor:String::new(),submerged_cube:String::new(),light:String::new(),photon_grid:128}}}
impl Authoring{
 fn valid(&self)->bool{
  let ids=[&self.water,&self.floor,&self.submerged_cube,&self.light];
  let populated=ids.iter().filter(|x|!x.is_empty()).count();
  let distinct=ids.iter().filter(|x|!x.is_empty()).collect::<std::collections::BTreeSet<_>>().len()==populated;
  ids.iter().all(|id|id.len()<=256)&&distinct&&(!self.enabled||populated==4)&&[128,256].contains(&self.photon_grid)
 }
}
type Book=std::collections::BTreeMap<String,Authoring>;
fn read_authored(doc:&Document)->Result<Book>{
 doc.extensions.get(EXT).map_or(Ok(Book::new()),|v|serde_json::from_value(v.clone()).map_err(|_|fail("Invalid typed Water Caustics authoring")))
}
pub fn authored(doc:&Document,composition:&str)->Authoring{
 read_authored(doc).ok().and_then(|mut b|b.remove(composition)).unwrap_or_default()
}
pub(crate) fn validate_authored(doc:&Document)->Result<()>{
 let book=read_authored(doc)?;
 if book.len()>32||(!book.is_empty()&&!doc.required_features.iter().any(|f|f==FEATURE))||book.iter().any(|(id,c)|id.is_empty()||id.len()>256||!c.valid()){
  return Err(fail("Water Caustics requires a bounded distinct layer selection and native-water-caustics.v1"));
 }Ok(())
}
pub fn set_authored(doc:&mut Document,composition:&str,settings:Authoring)->Result<()>{
 if !doc.compositions.iter().any(|c|c.id==composition)||!settings.valid(){return Err(fail("Choose distinct native Water, Floor, submerged Cube and directional light"));}
 let mut book=read_authored(doc)?;
 if settings==Authoring::default(){book.remove(composition);}else{book.insert(composition.into(),settings);}
 if book.is_empty(){doc.extensions.remove(EXT);}else{
  doc.extensions.insert(EXT.into(),serde_json::to_value(book).map_err(|_|fail("Invalid authored caustic selection"))?);
  crate::editor::feature(doc,FEATURE);
 }Ok(())
}
pub fn candidates(doc:&Document,composition:&str,kind:&str)->Vec<(String,String)>{
 let Some(c)=doc.compositions.iter().find(|c|c.id==composition)else{return vec![]};
 c.layers.iter().filter(|l|{
  if kind=="light"{return l.light.as_ref().is_some_and(|s|s.kind==crate::scene_lights::Kind::Directional);}
  let item=l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id));
  if kind=="water"{return item.is_some_and(|a|matches!(crate::geometry::recipe(a),Some(crate::geometry::Geometry::WaterSurface(_))));}
  item.and_then(|a|a.primitive.as_ref()).is_some_and(|p|p.kind=="cube"&&p.geometry.is_none())
 }).map(|l|(l.id.clone(),l.name.clone())).collect()
}
pub fn requested(doc:&Document)->bool{authored(doc,&doc.composition().id).enabled}
pub fn effective(doc:&Document)->bool{requested(doc)&&doc.composition().render_engine.engine==crate::scene_render_settings::Engine::Advanced3d&&!crate::scene_render_settings::layout_active(doc)&&!crate::scene_render_settings::hardware_active(doc)}
pub(crate) fn with_authored<T>(doc:&Document,time:crate::document::Time,nesting:usize,render:impl FnOnce()->Result<T>)->Result<T>{
 if active()||!effective(doc){return render();}
 let s=authored(doc,&doc.composition().id);
 let pass=crate::scene_render_settings::effective(doc);
 if nesting!=0||crate::motion_blur::active(doc)||crate::scene_render_settings::effective_lens(doc,time)?.radius!=0.
  ||crate::scene_render_settings::wireframe_requested(doc)||crate::node_graph::active(doc)||crate::render_3d_image::has_binding(doc)
  ||!pass.scene_refraction||!pass.direct_lights||!pass.direct_shadows||pass.diffuse_bounce||pass.scene_reflections||pass.geometry_ao
  ||pass.wavefront_diffuse_gi||pass.wavefront_banded_residency||pass.environment_reflections||pass.environment_diffuse||pass.reflection_denoise{
   return Err(fail("Water Caustics first native tier requires one Advanced 3D scene, Scene Refraction and Direct Lights/Shadows on; turn off GI, AO, environment and reflection passes, wireframe, motion blur and DOF"));
 }
 let comp=doc.composition();
 for (kind,id) in [("water",&s.water),("floor",&s.floor),("cube",&s.submerged_cube),("light",&s.light)]{
  if !candidates(doc,&comp.id,kind).iter().any(|(k,_)|k==id){return Err(fail("A selected Water Caustics source is missing or no longer the certified native type. Rebind in Render Settings."));}
 }
 let lights=crate::scene_lights::resolved_with_ids(doc,time)?;
 let slot=lights.iter().position(|(id,l)|id==&s.light&&l.source.kind==crate::scene_lights::Kind::Directional).ok_or_else(||fail("Selected directional light is not active at this time"))?;
 // The floor's +Z native cube face is selected explicitly in this tier;
 // native per-frame world/camera checks reject nonrectangular or clipped.
 let cfg=Config{composition:comp.id.clone(),caster:s.water,receiver:s.floor,receiver_faces:[2,3],light_slot:slot as u32,photon_grid:s.photon_grid,chart_size:s.photon_grid,capture_flux:false};
 with_native_water_camera_caustic_prototype(doc,time,cfg,&s.submerged_cube,render).map(|(v,_)|v)
}
