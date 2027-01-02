//! Native geometry recipe from an explicitly connected analytic density field.
//! Unsupported simulated/frozen states fail; no baked mesh or source mutation.
use crate::{document::{Effect,Time},geometry, fog_density_cpu::Fog,volume_meshing::Controls,volume_mesh_cache::{Cache,FieldKey,MeshKey}};
use std::sync::{Arc,Mutex,OnceLock};
pub const KIND:&str="volume_to_mesh";
pub const FEATURE:&str="native-volume-to-mesh.v1";
#[derive(Clone,Debug,PartialEq,serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Settings{pub threshold:f64,pub resolution:u8,pub smoothing:u8}
impl Default for Settings{fn default()->Self{Self{threshold:0.42,resolution:16,smoothing:0}}}
impl Settings{pub fn validate(&self)->Result<(),String>{if !self.threshold.is_finite()||!(0.00001..=3.).contains(&self.threshold)||!(4..=32).contains(&self.resolution)||self.smoothing>4{return Err("Volume to Mesh threshold 0.00001–3, resolution 4–32, smoothing 0–4".into())}Ok(())}}
#[derive(Clone,Debug,PartialEq,serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Recipe{pub workflow:String,pub field:String,pub effect:Effect,pub extent:[u32;2],pub settings:Settings}
impl Recipe{
 fn get(&self,k:&str)->f64{self.effect.params.get(k).copied().unwrap_or_else(||crate::volume::CONTROLS.iter().find(|p|p.0==k).unwrap().2)}
 pub fn validate(&self)->Result<(),String>{
  self.settings.validate()?;
  if self.workflow.is_empty()||self.field.is_empty()||self.workflow.len()>256||self.field.len()>256||self.extent.iter().any(|&v|v==0||v>16384)||self.effect.kind!=crate::volume::KIND||!self.effect.enabled||!crate::effects::valid(&self.effect)||!self.effect.animation.is_empty()||!self.effect.expressions.is_empty()||self.effect.simulation_bake.is_some()||self.get("source_shape")!=3.||crate::atmos_cache::enabled(&self.effect,"freeze_state")||crate::atmos_cache::enabled(&self.effect,"freeze_frame"){return Err("Volume to Mesh first tier requires active analytic procedural fog (source shape 3), static field controls, no frozen/advection state".into());}
  Ok(())
 }
 fn fog(&self,time:Time)->Result<Fog,String>{
  let time=time.validated().map_err(|e|e.to_string())?;
  let num=i128::from(time.num)*24;let den=i128::from(time.den);
  let tick=((num.div_euclid(den) as f64+num.rem_euclid(den) as f64/den as f64)*(self.get("time_scale")as f32 as f64)).floor().max(0.);
  if tick>172800.{return Err("Volume mesh time exceeds native fog clock".into());}
  Ok(Fog{seed:self.get("seed")as u32,grid:self.get("grid")as u8,tick:tick as u32,evolution:self.get("evolution")as f32,scale:self.get("scale")as f32,wind:self.get("wind")as f32,buoyancy:self.get("buoyancy")as f32,shear:self.get("shear")as f32,swirl:self.get("swirl")as f32,width:self.get("width")as f32,source:self.get("source")as f32})
 }
 // Relative to the authored default native output layer position
 // (composition center). Keep actual volume world domain and native Y-up.
 fn oriented(&self,p:[f64;3],normal:bool)->[f64;3]{
  let mut p=p;for (a,b,k) in [(1,2,"pitch"),(2,0,"yaw"),(0,1,"bank")]{let (s,c)=(self.get(k) as f32 as f64).to_radians().sin_cos();(p[a],p[b])=(c*p[a]-s*p[b],s*p[a]+c*p[b]);}
  if !normal{p[0]+=self.extent[0]as f64*(self.get("center_x")/100.-0.5);p[1]+=self.extent[1]as f64*(self.get("center_y")/100.-0.5);p[2]+=self.get("center_z");}
  p[1]=-p[1];p
 }
}
pub fn evaluate(r:&Recipe,time:Time)->crate::Result<Arc<geometry::Evaluated>>{
 r.validate().map_err(|e|geometry::invalid(&e))?;let fog=r.fog(time).map_err(|e|geometry::invalid(&e))?;
 // Cache exact authored recipe identity and native tick. Mesh-space domain
 // extent is keyed independently; orientation is applied to evaluated output.
 let source_id=serde_json::to_string(&(&r.workflow,&r.field,&r.effect)).map_err(|e|geometry::invalid(&e.to_string()))?;
 let h=r.extent[1]as f64*r.get("span")/100.;
 let half=[h*r.get("aspect_x")*0.5,h*0.5,h*r.get("aspect_z")*0.5];
 let key=MeshKey{field:FieldKey{source_id,recipe_digest:[0;32],fog},n:r.settings.resolution as usize,bounds:[half.map(|v|-v),half],c:Controls{iso:r.settings.threshold,smoothing:r.settings.smoothing},orientation_digest:[0;32]};
 type Memo=Mutex<(Cache,Vec<(Recipe,u32,Arc<geometry::Evaluated>)>)>;
 static MEMO:OnceLock<Memo>=OnceLock::new();let mut memo=MEMO.get_or_init(||Mutex::new((Cache::new(24*1024*1024),vec![]))).lock().map_err(|_|geometry::invalid("Volume mesh cache lock"))?;
 if let Some((_,_,m))=memo.1.iter().find(|(v,t,_)|v==r&&*t==fog.tick){return Ok(m.clone());}
 let mesh=memo.0.mesh(&key).map_err(geometry::invalid)?;
 if mesh.triangles.is_empty(){return Err(geometry::invalid("Volume iso-surface is empty; change threshold or inspect the editable field (native empty mesh publication not qualified)"));}
 let positions=mesh.positions.iter().map(|&p|r.oriented(p,false).map(|x|x as f32)).collect();
 let triangles:Vec<_>=mesh.triangles.iter().map(|t|[t[0],t[2],t[1]]).collect();
 let normals=triangles.iter().map(|t|t.map(|i|r.oriented(mesh.normals[i],true))).collect();
 // Stable XY local volume coordinates; use physical triplanar or an explicit
 // downstream UV placement when authoring surface maps.
 let uv=triangles.iter().map(|t|Some(t.map(|i|[(mesh.positions[i][0]/half[0]+1.)*0.5,(mesh.positions[i][1]/half[1]+1.)*0.5]))).collect();
 let count=triangles.len();let result=Arc::new(geometry::Evaluated{lineage:vec![],mesh:Arc::new((positions,triangles)),normals,uvs:Arc::new(uv),regions:vec![crate::procedural_geometry::Region::Front;count],side_tint:[1.;3],center:[0.;2]});
 if memo.1.len()>=2{memo.1.remove(0);}memo.1.push((r.clone(),fog.tick,result.clone()));Ok(result)
}
