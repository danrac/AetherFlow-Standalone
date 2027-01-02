//! Non-destructive stable native Cube face chart transforms. Each two-triangle
//! island shares one affine and all material channels sample the same corners.
use crate::{document::{Document,Layer},error,media::CornerUvs,quad_model::{Face,FACES},Result};
use serde::{Deserialize,Serialize};
use std::{collections::BTreeMap,sync::Arc};
pub const EXT:&str="org.aetherflow.cube-face-uv-placement.v1";
pub const FEATURE:&str="cube-face-uv-placement.v1";
fn bad(message:&str)->crate::Error{error("INVALID_UV_PLACEMENT",EXT,message)}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Placement{pub face:Face,pub scale:[f64;2],pub offset:[f64;2],pub rotation_degrees:f64}
impl Placement{
    pub fn identity(face:Face)->Self{Self{face,scale:[1.;2],offset:[0.;2],rotation_degrees:0.}}
    pub fn valid(&self)->bool{self.scale.iter().all(|v|v.is_finite()&&v.abs()>=0.0001&&v.abs()<=64.)&&self.offset.iter().all(|v|v.is_finite()&&v.abs()<=1024.)&&self.rotation_degrees.is_finite()&&self.rotation_degrees.abs()<=3600.}
    pub fn transform(&self,uv:[f64;2])->[f64;2]{
        if *self==Self::identity(self.face){return uv;}
        // Transform the incoming chart around UV .5. Negative scale flips just
        // this island; global material placement/address still follows.
        let [u,v]=[(uv[0]-0.5)*self.scale[0],(uv[1]-0.5)*self.scale[1]];
        let (sin,cos)=self.rotation_degrees.to_radians().sin_cos();
        [u*cos-v*sin+0.5+self.offset[0],u*sin+v*cos+0.5+self.offset[1]]
    }
    pub fn label(face:Face)->&'static str{match face{Face::Back=>"Back (−Z)",Face::Front=>"Front (+Z)",Face::Bottom=>"Bottom (−Y local mesh)",Face::Top=>"Top (+Y local mesh)",Face::Left=>"Left (−X)",Face::Right=>"Right (+X)"}}
}
type Book=BTreeMap<String,Vec<Placement>>;
fn read(doc:&Document)->Result<Book>{doc.extensions.get(EXT).map_or(Ok(Book::new()),|v|serde_json::from_value(v.clone()).map_err(|_|bad("Malformed cube UV placement book")))}
pub fn placements(doc:&Document,id:&str)->Vec<Placement>{doc.extensions.get(EXT).and_then(|v|v.get(id)).and_then(|v|serde_json::from_value(v.clone()).ok()).unwrap_or_default()}
pub fn eligible(doc:&Document,layer:&Layer)->bool{
    layer.scene_3d&&layer.extrusion.is_none()&&layer.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.primitive.as_ref().is_some_and(|p|p.kind=="cube"&&p.geometry.is_none())))
        &&!crate::mograph3d::generator(layer)&&crate::face_materials::slots(doc,&layer.id).is_empty()
        &&crate::lighting::surface(doc,&layer.id).is_none_or(|s|!s.mapping.triplanar()&&s.maps.displacement==0.&&s.maps.displacement_direction.is_default()&&s.maps.bump.is_none())
}
fn check(doc:&Document,layer:&Layer,rows:&[Placement])->Result<()>{
    if !eligible(doc,layer)||rows.is_empty()||rows.len()>6{return Err(bad("UV face placement first tier requires a native raw Cube, UV projection, whole-object material and no active geometry displacement or shader Bump"));}
    // A direct object chart cannot silently become a different Collection
    // provider chart. First tier keeps independent native meshes editable.
    if doc.compositions.iter().flat_map(|c|&c.layers).any(|l|matches!(crate::mograph::source(l),Some(crate::mograph::Source::Mesh(id))if id==&layer.id)){
        return Err(bad("A MoGraph source needs shared geometry UV placement; use an independent native Cube first"));
    }
    if let Ok(book)=crate::workflows::read(doc){
        for w in &book.workflows{for bucket in w.nodes.iter().filter(|n|n.kind=="geometry_collection"){
            for wire in bucket.inputs.iter().flatten(){if let Some(provider)=w.nodes.iter().find(|n|n.id==wire.node){
                if crate::mograph_collection_geometry::root(w,provider).ok().is_some_and(|(root,_)|root.object_layer.as_deref()==Some(layer.id.as_str())){
                    return Err(bad("Collection source UV editing is not admitted in this independent-object tier"));
                }
            }}
        }}
    }
    let mut seen=[false;6];for row in rows{
        let i=FACES.iter().position(|f|*f==row.face).unwrap();if seen[i]||!row.valid(){return Err(bad("One bounded nonsingular affine per native Cube face"));}seen[i]=true;
    }Ok(())
}
pub(crate) fn validate(doc:&Document)->Result<()>{
    let book=read(doc)?;if book.is_empty(){return Ok(());}
    if !doc.required_features.iter().any(|f|f==FEATURE)||book.len()>256{return Err(bad("Cube UV placement feature and bounded object count required"));}
    for(id,rows)in book{
        let l=doc.compositions.iter().flat_map(|c|&c.layers).find(|l|l.id==id).ok_or_else(||bad("Cube UV placement layer missing"))?;
        check(doc,l,&rows)?;
    }Ok(())
}
pub fn assign(doc:&Document,composition:&str,layer:&str,mut rows:Vec<Placement>)->Result<Document>{
    let c=doc.compositions.iter().find(|c|c.id==composition).ok_or_else(||bad("Composition missing"))?;
    let l=c.layers.iter().find(|l|l.id==layer).ok_or_else(||bad("Layer not in selected composition"))?;
    if !rows.is_empty(){check(doc,l,&rows)?;}
    rows.retain(|r|*r!=Placement::identity(r.face));
    rows.sort_by_key(|r|FACES.iter().position(|f|*f==r.face).unwrap());
    let mut d=doc.clone();let mut book=read(&d)?;
    if rows.is_empty(){book.remove(layer);}else{book.insert(layer.into(),rows);crate::editor::feature(&mut d,FEATURE);}
    if book.is_empty(){d.extensions.remove(EXT);}else{d.extensions.insert(EXT.into(),serde_json::to_value(book).map_err(|_|bad("Invalid UV placement values"))?);}
    d.validate()?;Ok(d)
}
/// Preserve all unedited source corners, geometric vertices and base material.
/// Raw cube face order is exactly FACES, two triangles per native side.
pub(crate) fn apply(doc:&Document,layer:&Layer,uvs:Arc<CornerUvs>)->Result<Arc<CornerUvs>>{
    if doc.extensions.get(EXT).and_then(|b|b.get(&layer.id)).is_none(){return Ok(uvs);}
    let rows=placements(doc,&layer.id);
    if uvs.len()!=12||uvs.iter().any(Option::is_none)||rows.is_empty(){return Err(bad("Cube chart topology no longer matches native 12 triangles"));}
    let mut out=(*uvs).clone();for row in rows{
        let index=FACES.iter().position(|f|*f==row.face).unwrap()*2;
        for i in index..index+2{out[i]=out[i].map(|corners|corners.map(|uv|row.transform(uv)));}
    }Ok(Arc::new(out))
}
/// Removing a native layer clears only its own UV placement; Undo restores it
/// via the same document journal. No extension changes for legacy documents.
pub(crate) fn prune_deleted(doc:&mut Document)->Result<()>{
    if !doc.extensions.contains_key(EXT){return Ok(());}
    let mut book=read(doc)?;book.retain(|id,_|doc.compositions.iter().any(|c|c.layers.iter().any(|l|l.id==*id)));
    if book.is_empty(){doc.extensions.remove(EXT);}else{doc.extensions.insert(EXT.into(),serde_json::to_value(book).map_err(|_|bad("Invalid UV placements"))?);}
    Ok(())
}
/// Inspector/MCP readback of actual source-corner charts (not a rendered
/// image or guessed proxy). Two triangles in each stable native face order.
pub fn chart(doc:&Document,layer:&Layer)->Result<Arc<CornerUvs>>{
    if !eligible(doc,layer){return Err(bad("Native Cube chart unavailable for this object"));}
    crate::mesh_texture::coordinates(doc,layer,crate::document::Time{num:0,den:1})
}
