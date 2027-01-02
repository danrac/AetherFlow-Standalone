//! Revision-scoped, CPU-only spatial inspection. No rendering, media loading,
//! project writes or approval/commit authority. Cages are conservative
//! evaluated editor geometry only, not polygon collision or visibility proof.
use crate::{document::{Document,Layer,Time,ObjectTransform},error,Result};
use serde::{Deserialize,Serialize};
use std::collections::{BTreeSet,BTreeMap};

const MAX_ROWS:usize=4096;
const MAX_PAGE:usize=32;
const MAX_PAIR_TESTS:usize=100_000;
const MAX_PAIRS:usize=64;
fn fail(message:&str)->crate::Error{error("INVALID_ARGUMENTS","spatialBlueprint",message)}
fn check(cancelled:&dyn Fn()->bool)->Result<()>{if cancelled(){Err(error("CANCELLED","spatialBlueprint","Spatial query cancelled"))}else{Ok(())}}
fn limit()->usize{24}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="lowercase")]
pub enum Plane{XY,#[default] XZ,YZ}
impl Plane{fn axes(self)->[usize;2]{match self{Self::XY=>[0,1],Self::XZ=>[0,2],Self::YZ=>[1,2]}}}
#[derive(Clone,Debug,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct ProposedMove{
    pub layer_ids:Vec<String>,
    /// Hypothetical world-space translation of selected occurrence cages.
    /// Not an authored transform operation or a parent-propagation preview.
    pub world_delta:[f64;3],
    #[serde(default)]pub obstacle_layer_ids:Vec<String>,
    #[serde(default)]pub clearance:f64,
}
#[derive(Clone,Debug,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Input{
    pub frame:i64,
    #[serde(default)]pub include_inactive:bool,
    #[serde(default)]pub include_2d:bool,
    #[serde(default)]pub plane:Plane,
    #[serde(default)]pub layer_ids:Vec<String>,
    #[serde(default)]pub bounds:Option<[f64;6]>,
    #[serde(default)]pub offset:usize,
    #[serde(default="limit")]pub limit:usize,
    #[serde(default)]pub proposed_move:Option<ProposedMove>,
}
#[derive(Clone,Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Aabb {min:[f64;3],max:[f64;3]}
impl Aabb{
    fn from_points(points:&[[f64;3]])->Option<Self>{
        if points.is_empty()||points.iter().flatten().any(|v|!v.is_finite()){return None}
        let (mut min,mut max)=([f64::INFINITY;3],[f64::NEG_INFINITY;3]);
        for v in points{for i in 0..3{min[i]=min[i].min(v[i]);max[i]=max[i].max(v[i]);}}
        Some(Self{min,max})
    }
    fn shifted(&self,d:[f64;3])->Self{Self{min:std::array::from_fn(|i|self.min[i]+d[i]),max:std::array::from_fn(|i|self.max[i]+d[i])}}
    fn intersects(&self,other:&Self)->bool{(0..3).all(|i|self.min[i]<=other.max[i]&&other.min[i]<=self.max[i])}
    fn volume_overlap(&self,other:&Self)->bool{(0..3).all(|i|self.min[i]<other.max[i]&&other.min[i]<self.max[i])}
    fn distance(&self,other:&Self)->f64{(0..3).map(|i|(self.min[i]-other.max[i]).max(other.min[i]-self.max[i]).max(0.).powi(2)).sum::<f64>().sqrt()}
    fn contains_bounds(&self)->bool{(0..3).all(|i|self.min[i].is_finite()&&self.max[i].is_finite()&&self.min[i]<=self.max[i])}
}
#[derive(Clone,Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Obb {center:[f64;3],axes:[[f64;3];3],half_extents:[f64;3]}
fn orthogonal_box(p:&[[f64;3]])->Option<Obb>{
    // Native cube corner order 0,1,2,3 bottom; 4,5,6,7 top.
    if p.len()!=8{return None}
    let axis=[1usize,3,4].map(|j|std::array::from_fn::<_,3,_>(|i|p[j][i]-p[0][i]));
    let length=axis.map(|v|v.iter().map(|x|x*x).sum::<f64>().sqrt());
    if length.iter().any(|v|*v<=1e-9){return None}
    let unit:[[f64;3];3]=std::array::from_fn(|j|axis[j].map(|x|x/length[j]));
    for i in 0..3{for j in i+1..3{if (0..3).map(|k|unit[i][k]*unit[j][k]).sum::<f64>().abs()>1e-7{return None}}}
    let center=std::array::from_fn(|i|(p[0][i]+p[6][i])*0.5);
    Some(Obb{center,axes:unit,half_extents:length.map(|v|v*0.5)})
}
fn hull(points:&[[f64;3]],plane:Plane)->Vec<[f64;2]>{
    let [i,j]=plane.axes();
    let mut v:Vec<[f64;2]>=points.iter().map(|p|[p[i],p[j]]).collect();
    v.sort_by(|a,b|a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));v.dedup();
    if v.len()<3{return v}
    fn cross(a:[f64;2],b:[f64;2],c:[f64;2])->f64{(b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])}
    let chain=|it:Vec<[f64;2]>|{let mut out=Vec::new();for p in it{while out.len()>1&&cross(out[out.len()-2],out[out.len()-1],p)<=0.{out.pop();}out.push(p);}out};
    let mut a=chain(v.clone());v.reverse();let mut b=chain(v);a.pop();b.pop();a.extend(b);a
}
#[derive(Clone,Debug,Serialize)]
#[serde(rename_all="camelCase")]
struct Row{
    layer_id:String,occurrence_id:String,ordinal:Option<usize>,name:String,kind:String,
    source_layer_id:Option<String>,source_id:Option<String>,parent_id:Option<String>,
    active:bool,visible:bool,opacity:f64,editable_layer:bool,
    evaluated_pose:Option<ObjectTransform>,world_pivot:Option<[f64;3]>,
    occurrence_world_affine:Option<[f64;16]>,source_delay_seconds:Option<f64>,
    bounds_kind:&'static str,conservative_geometry_cage:bool,reason:Option<&'static str>,
    world_aabb:Option<Aabb>,obb:Option<Obb>,footprint:Vec<[f64;2]>,
    projected_bounds:Option<[f64;4]>,projection_status:&'static str,
}
fn safe_recipe(g:&crate::geometry::Geometry)->bool {
    // No imported meshes, arbitrary media-bearing displacements, remeshing
    // or recursive Boolean assets. These native recipes evaluate only
    // authored in-document geometry. Unknown recipes stay unresolved.
    matches!(g,crate::geometry::Geometry::Cube{..}|crate::geometry::Geometry::Solid(_)|crate::geometry::Geometry::Shape(_)|crate::geometry::Geometry::StoneModifiers(_)|crate::geometry::Geometry::WaterSurface(_))
}
fn native_cage_source(doc:&Document,l:&Layer,override_id:Option<&str>)->bool{
    if l.extrusion.is_some(){return false} // outline/font source not read
    let Some(id)=override_id.or(l.source.as_deref())else{return l.kind=="solid"&&l.shape.is_none()};
    doc.assets.iter().find(|a|a.id==id).is_some_and(|a|a.path.is_none()&&
      ((a.kind=="mesh"&&a.primitive.is_some()&&crate::geometry::recipe(a).is_none_or(safe_recipe))
       ||(a.kind=="solid"&&a.path_geometry.is_none())))
}
fn no_relief(doc:&Document,l:&Layer)->bool{
    crate::lighting::surface(doc,&l.id).is_none_or(|s|!s.enabled||(!s.maps.has_height_displacement()&&s.object_field.is_none_or(|f|f.displacement==0.)))
}
fn static_native_cage(doc:&Document,l:&Layer)->bool{
    native_cage_source(doc,l,None)&&l.scene_3d&&l.matte.is_none()&&l.masks.is_empty()&&l.effects.iter().all(|e|!e.enabled)
        &&l.edge_feather==0.&&no_relief(doc,l)&&!crate::roto::attached(doc,l)
}
fn row(doc:&Document,l:&Layer,time:Time,active:bool)->Row{
    let parent_id=crate::parenting3d::link(doc,&l.id).and_then(|p|p.parent).or_else(||crate::parenting::link(doc,&l.id).and_then(|p|p.parent));
    Row{layer_id:l.id.clone(),occurrence_id:l.id.clone(),ordinal:None,name:l.name.clone(),kind:if crate::mograph3d::generator(l){"instanceController".into()}else{l.kind.clone()},source_layer_id:None,source_id:l.source.clone(),parent_id,
        active,visible:l.visible,opacity:crate::evaluate::layer_values(l,time).map_or(l.opacity,|v|v.1),editable_layer:true,
        evaluated_pose:if l.scene_3d{crate::rigging::evaluated_transform(doc,l,time).ok().flatten()}else{None},world_pivot:None,occurrence_world_affine:None,source_delay_seconds:None,
        bounds_kind:"unresolved",conservative_geometry_cage:false,reason:None,world_aabb:None,obb:None,footprint:vec![],projected_bounds:None,projection_status:"notEvaluated"}
}
// Cache native projection state once per immutable query instead of
// evaluating the same camera/rig for every corner of a dense city.
struct Projection{position:[f64;3],rotation:Option<[(f64,f64);3]>,focal:f64,offset:[f64;2],canvas:[u32;2],pose:Option<ObjectTransform>}
impl Projection{
    fn new(doc:&Document,time:Time)->Result<Self>{
        let c=doc.composition();let cam=crate::scene_render_settings::active_camera(doc,time);
        let pose=cam.map(|l|crate::rigging::evaluated_transform(doc,l,time)).transpose()?.flatten();
        let position=pose.as_ref().map_or(crate::scene_render_settings::implicit_camera_position(c,f64::from(c.width),f64::from(c.height)),|v|v.position);
        let rotation=pose.as_ref().map(|v|v.rotation.map(|r|(-r).to_radians().sin_cos()));
        let lens=cam.and_then(|l|l.camera.as_ref());
        Ok(Self{position,rotation,focal:lens.map_or(f64::from(c.width.max(c.height))*1.5,|v|v.zoom),offset:lens.map_or([0.;2],|v|v.projection_offset),canvas:[c.width,c.height],pose})
    }
    fn project(&self,mut p:[f64;3])->Option<[f64;2]>{
        for i in 0..3{p[i]-=self.position[i];}
        if let Some(rotation)=self.rotation{for (axis,(a,b)) in [(1,2),(2,0),(0,1)].into_iter().enumerate().rev(){
            let(s,c)=rotation[axis];let x=p[a]*c-p[b]*s;p[b]=p[a]*s+p[b]*c;p[a]=x;
        }}
        if p[2]>-1.{return None}
        Some([f64::from(self.canvas[0])*0.5+self.offset[0]+p[0]*self.focal/-p[2],
            f64::from(self.canvas[1])*0.5+self.offset[1]+p[1]*self.focal/-p[2]])
    }
}
fn populate(projection:&Projection,row:&mut Row,points:Vec<[f64;3]>,pivot:[f64;3],plane:Plane,kind:&'static str,conservative:bool){
    row.world_pivot=pivot.iter().all(|x|x.is_finite()).then_some(pivot);
    row.world_aabb=Aabb::from_points(&points);row.bounds_kind=kind;
    row.conservative_geometry_cage=conservative&&row.world_aabb.is_some();
    if row.world_aabb.is_none(){row.reason=Some("emptyOrUnsupportedCage");return}
    row.obb=orthogonal_box(&points);
    row.footprint=hull(&points,plane);
    let p=points.iter().map(|p|projection.project(*p)).collect::<Vec<_>>();
    {
        if p.iter().all(|v|v.is_some_and(|v|v.iter().all(|f|f.is_finite()))){
            let (mut lo,mut hi)=([f64::INFINITY;2],[f64::NEG_INFINITY;2]);
            for p in p.into_iter().flatten(){for i in 0..2{lo[i]=lo[i].min(p[i]);hi[i]=hi[i].max(p[i]);}}
            row.projected_bounds=Some([lo[0],lo[1],hi[0],hi[1]]);row.projection_status="projectedCageNotVisibility";
        }else{row.projection_status="incompleteNearPlane";}
    }
}
fn mograph_budget(l:&Layer)->Option<usize>{
    let stages=crate::mograph::execution_stages(l).ok().flatten()?;
    // Surface distribution can inspect external source mesh or density maps.
    // First native CPU blueprint certifies array/grid/radial/path transforms
    // and native scalar fields, refusing unauthorized media density inputs.
    if stages.iter().any(|m|m.enabled&&(m.kind=="surface"||m.surface_density_map.is_some()||m.surface_density_workflow.is_some())){return None}
    stages.iter().filter(|m|m.enabled).try_fold(1usize,|n,m|n.checked_mul(crate::mograph::copies(m)as usize)).filter(|n|*n<=MAX_ROWS)
}
fn native_cage(doc:&Document,l:&Layer,time:Time,geometry_time:Time,asset_override:Option<&str>)->Result<(Vec<[f64;3]>,[f64;3])>{
    // The selected actual asset may differ from the source prototype. Match
    // the native renderer's selected provider, normalization and source scale.
    let mut work=l.clone();if let Some(id)=asset_override{work.source=Some(id.into());}
    let (mut points,_,pivot)=crate::scene3d::base_selection_geometry_with_item(doc,&work,time,geometry_time,asset_override)?;
    if work.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).is_some_and(crate::primitives::is_plane)&&points.len()==8{
        // Native plane's exact authored geometry is z=0, not the editor's
        // cube-like selection handles. Collapse opposite local-z corners.
        points=(0..4).map(|i|std::array::from_fn(|j|(points[i][j]+points[i+4][j])*0.5)).collect();
    }
    Ok((points,pivot))
}
fn occurrences(doc:&Document,l:&Layer,time:Time,plane:Plane,projection:&Projection,cancelled:&dyn Fn()->bool)->Result<Vec<Row>>{
    let active=crate::evaluate::layer_enabled_in_scope(doc,l,time)&&!l.guide_layer;
    let mut base=row(doc,l,time,active);
    if l.camera.is_some()||l.light.is_some()||(l.kind=="null"&&!crate::mograph3d::generator(l)){
        base.bounds_kind="controlNotGeometry";
        base.world_pivot=crate::scene3d::selection_geometry(doc,l,time).ok().map(|v|v.2);
        return Ok(vec![base])
    }
    if !l.scene_3d {
        // This is a useful 2D blueprint layer rectangle, never a physical
        // 3D obstacle or a mask/texture coverage guarantee.
        let world=crate::parenting::world(doc,l,time)?;
        let size=crate::evaluate::source_material(doc,l).0;
        let p=|v:[f64;2]|{let [x,y]=crate::parenting::point(world,v);[x,y,0.]};
        let points=vec![p([0.,0.]),p([size[0],0.]),p(size),p([0.,size[1]])];
        populate(projection,&mut base,points,p(crate::evaluate::transform(l,time)?.anchor),plane,"2dTransformCage",false);
        // Ordinary 2D layer coordinates already are composition canvas
        // coordinates; the 3D camera must not be applied to them.
        base.projected_bounds=base.world_aabb.as_ref().map(|b|[b.min[0],b.min[1],b.max[0],b.max[1]]);
        base.projection_status="2dCanvasCageNotPixelCoverage";
        return Ok(vec![base])
    }
    if crate::mograph3d::generator(l) {
        if !active{base.reason=Some("inactiveControllerNotExpanded");return Ok(vec![base])}
        if mograph_budget(l).is_none(){base.reason=Some("unsupportedOrOversizeInstanceDistribution");return Ok(vec![base])}
        let batch=match crate::mograph3d::plan(doc,&l.id,time,crate::parenting3d::IDENTITY){Ok(v)=>v,Err(_)=>{base.reason=Some("instancePlannerUnavailable");return Ok(vec![base])}};
        let collection=crate::mograph_collections::owner(doc,&l.id,time)?;
        let asset_override=crate::mograph_geometry::override_item(doc,&l.id);
        let mut result=Vec::new();
        // Per-call native geometry cache only. Key binds the selected source,
        // selected asset and exact sampled source clock. Never retained across
        // a project edit, session, revision, frame, or permission change.
        let mut cages:BTreeMap<(String,Option<String>,i64,i64),(Vec<[f64;3]>,[f64;3])>=BTreeMap::new();
        for mut placement in batch.placements{
            check(cancelled)?;
            if result.len()>=MAX_ROWS{return Err(error("LIMIT_EXCEEDED","spatialBlueprint","Too many evaluated instance rows"));}
            if let Some(c)=&collection{placement.apply_collection(c.transform)?;}
            let (source,selected)=collection.as_ref().and_then(|c|c.geometry_choice(&placement.identity,placement.ordinal)).unwrap_or((batch.source_layer,asset_override));
            let mut r=base.clone();r.occurrence_id=placement.identity.clone();r.ordinal=Some(placement.ordinal);r.editable_layer=false;
            r.occurrence_world_affine=Some(placement.world);r.source_delay_seconds=placement.source_delay;r.opacity=placement.opacity;
            if !doc.composition().layers.iter().any(|l|l.id==source.id){r.reason=Some("sourceOutsideCompositionScope");result.push(r);continue;}
            r.source_layer_id=Some(source.id.clone());r.source_id=selected.map(str::to_owned).or_else(||source.source.clone());
            if !native_cage_source(doc,source,selected){r.reason=Some("unsupportedNativeOrExternalSource");result.push(r);continue;}
            let (sampled,sample)=crate::mograph::source_sample_at_delay(source,time,placement.source_delay.unwrap_or(0.))?;
            let key=(source.id.clone(),selected.map(str::to_owned),sample.num,sample.den);
            if !cages.contains_key(&key){
                let src=crate::rigging::evaluated_transform(doc,&sampled,sample)?.unwrap_or_default();
                let (points,_)=native_cage(doc,&sampled,sample,time,selected)?;
                cages.insert(key.clone(),(points,src.position));
            }else{crate::profile_capture::count("Blueprint per-query source cage hits",1);}
            let (points,position)=&cages[&key];
            let points=points.iter().map(|v|crate::parenting3d::point(placement.world,crate::curve3d::sub(*v,*position))).collect();
            let pivot=crate::parenting3d::point(placement.world,[0.;3]);
            let choice=collection.as_ref().and_then(|c|c.material_choice(&placement.identity,placement.ordinal));
            let no_collection_relief=choice.is_none_or(|(_,s)|!s.maps.has_height_displacement()&&s.object_field.is_none_or(|f|f.displacement==0.));
            // Existing editor cage is not proven conservative when prototype
            // hierarchy, displaced instance provider or alternative asset
            // normalization can differ. Keep geometry information, but the
            // spatial query must label incomplete clearance coverage.
            let certified=static_native_cage(doc,source)&&source.modifiers.is_empty()&&crate::parenting3d::link(doc,&source.id).is_none()
                &&!crate::mograph_spatial_publication::member(doc,&source.id)&&selected.is_none()
                &&no_collection_relief&&!crate::geometry_material::instance_whole_override(doc,&l.id);
            populate(projection,&mut r,points,pivot,plane,"nativeInstanceEditorCage",certified);
            if !certified{r.reason=Some("instanceCageNotCertifiedConservative");}
            result.push(r);
        }
        if result.is_empty(){base.bounds_kind="emptyController";result.push(base);}
        return Ok(result)
    }
    if !native_cage_source(doc,l,None){base.reason=Some("unsupportedNativeOrExternalSource");return Ok(vec![base])}
    // Ordinary modifier aggregate remains useful, but an individual
    // occurrence needs native provenance rather than an invented editable ID.
    if !l.modifiers.is_empty()&&mograph_budget(l).is_none(){base.reason=Some("unsupportedOrOversizeModifierDistribution");return Ok(vec![base])}
    let (points,pivot)=if l.modifiers.is_empty(){
        let (mut points,mut pivot)=native_cage(doc,l,time,time,None)?;
        if crate::parenting3d::link(doc,&l.id).is_some(){
            let m=crate::parenting3d::correction_without_spatial(doc,l,time)?;
            for p in &mut points{*p=crate::parenting3d::point(m,*p);}pivot=crate::parenting3d::point(m,pivot);
        }
        if crate::mograph_spatial_publication::member(doc,&l.id){
            let m=crate::mograph_spatial_publication::correction(doc,&l.id,time)?;
            for p in &mut points{*p=crate::parenting3d::point(m,*p);}pivot=crate::parenting3d::point(m,pivot);
        } (points,pivot)
    }else{let (points,_,pivot)=crate::scene3d::selection_geometry(doc,l,time)?;(points,pivot)};
    let certified=static_native_cage(doc,l)&&l.modifiers.is_empty()&&!crate::mograph_spatial_publication::member(doc,&l.id);
    populate(projection,&mut base,points,pivot,plane,if l.modifiers.is_empty(){"nativeEditorCage"}else{"modifierAggregateCage"},certified);
    if !certified{base.reason=Some("geometryCageNotCertifiedConservative");}
    Ok(vec![base])
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
struct Pair{moving_layer_id:String,moving_occurrence_id:String,obstacle_layer_id:String,obstacle_occurrence_id:String,
    before_overlap:bool,after_overlap:bool,after_contact_or_overlap:bool,after_distance:f64,conservative_both:bool}
fn selected(ids:&BTreeSet<String>,id:&str)->bool{ids.is_empty()||ids.contains(id)}
fn valid_ids(doc:&Document,ids:&[String],max:usize)->bool{
    ids.len()<=max&&ids.iter().all(|id|!id.is_empty()&&id.len()<=128&&doc.composition().layers.iter().any(|l|l.id==*id))
        &&ids.iter().collect::<BTreeSet<_>>().len()==ids.len()
}
pub fn inspect(doc:&Document,input:&Input,cancelled:&dyn Fn()->bool)->Result<serde_json::Value>{
    use serde_json::json;
    let _all=crate::profile_capture::scope("Blueprint CPU query");
    let validation=crate::profile_capture::scope("Blueprint / query validation");
    let c=doc.composition();let time=crate::evaluate::frame_time(c,input.frame)?;
    if !(1..=MAX_PAGE).contains(&input.limit)||!valid_ids(doc,&input.layer_ids,64){return Err(fail("Select a page of 1..32 rows and up to 64 unique native layer IDs."))}
    let filter=input.bounds.map(|b|Aabb{min:[b[0],b[1],b[2]],max:[b[3],b[4],b[5]]});
    if filter.as_ref().is_some_and(|b|!b.contains_bounds()){return Err(fail("Finite ordered bounds are required."))}
    let query=input.proposed_move.as_ref();
    if let Some(q)=query{
        if q.layer_ids.is_empty()||!valid_ids(doc,&q.layer_ids,16)||!valid_ids(doc,&q.obstacle_layer_ids,64)
            ||!q.world_delta.iter().all(|x|x.is_finite()&&x.abs()<=1e6)||!q.clearance.is_finite()||!(0.0..=1e5).contains(&q.clearance){
            return Err(fail("Move query requires 1..16 selected layers, optional 64 obstacle IDs, bounded finite world delta and clearance."));
        }
        if q.obstacle_layer_ids.iter().any(|id|q.layer_ids.contains(id)){return Err(fail("Moving and obstacle IDs must be disjoint."))}
    }
    let ids=input.layer_ids.iter().cloned().collect::<BTreeSet<_>>();
    drop(validation);
    let evaluation=crate::profile_capture::scope("Blueprint / evaluated cages and native placements");
    let indexed:BTreeMap<_,_>=c.layers.iter().map(|l|(l.id.as_str(),l)).collect();
    let projection=Projection::new(doc,time)?;
    let mut rows=Vec::new();
    for id in &c.layer_order{
        check(cancelled)?;
        let l=*indexed.get(id.as_str()).ok_or_else(||fail("Missing authored layer order."))?;
        if !l.scene_3d&&!input.include_2d{continue}
        if query.is_none()&&!selected(&ids,id){continue}
        let active=crate::evaluate::layer_enabled_in_scope(doc,l,time)&&!l.guide_layer;
        if !active&&!input.include_inactive{continue}
        let mut next=occurrences(doc,l,time,input.plane,&projection,cancelled)?;
        if rows.len().checked_add(next.len()).is_none_or(|n|n>MAX_ROWS){return Err(error("LIMIT_EXCEEDED","spatialBlueprint","Evaluated blueprint exceeds 4096 rows. Select fewer layer IDs or inspect separately."))}
        rows.append(&mut next);
    }
    drop(evaluation);
    let collisions=crate::profile_capture::scope("Blueprint / broad-phase clearance candidates");
    let mut collision=None;
    if let Some(q)=query{
        let moving=q.layer_ids.iter().cloned().collect::<BTreeSet<_>>();
        let obstacles=q.obstacle_layer_ids.iter().cloned().collect::<BTreeSet<_>>();
        let usable=|r:&Row|r.active&&r.bounds_kind!="2dTransformCage"&&r.bounds_kind!="controlNotGeometry"&&r.bounds_kind!="emptyController";
        let ms=rows.iter().filter(|r|usable(r)&&moving.contains(&r.layer_id)).collect::<Vec<_>>();
        let os=rows.iter().filter(|r|usable(r)&&!moving.contains(&r.layer_id)&&selected(&obstacles,&r.layer_id)).collect::<Vec<_>>();
        let missing_move=q.layer_ids.iter().filter(|id|!ms.iter().any(|r|&r.layer_id==*id)).count();
        let missing_obstacles=q.obstacle_layer_ids.iter().filter(|id|!os.iter().any(|r|&r.layer_id==*id)).count();
        let unresolved=ms.iter().chain(os.iter()).filter(|r|!r.conservative_geometry_cage).count()+missing_move+missing_obstacles;
        if ms.len().checked_mul(os.len()).is_none_or(|n|n>MAX_PAIR_TESTS){return Err(error("LIMIT_EXCEEDED","spatialBlueprint","Narrow the moving/obstacle query to at most 100,000 candidate pairs."))}
        let mut pairs=Vec::new();let mut count=0usize;let mut tested=0usize;
        for a in &ms{check(cancelled)?;let Some(b)=a.world_aabb.as_ref()else{continue};let moved=b.shifted(q.world_delta);
            for o in &os{let Some(other)=o.world_aabb.as_ref()else{continue};tested+=1;
                let distance=moved.distance(other);let intersects=moved.intersects(other);
                if !intersects&&distance>q.clearance{continue}
                count+=1;if pairs.len()<MAX_PAIRS{pairs.push(Pair{moving_layer_id:a.layer_id.clone(),moving_occurrence_id:a.occurrence_id.clone(),obstacle_layer_id:o.layer_id.clone(),obstacle_occurrence_id:o.occurrence_id.clone(),
                    before_overlap:b.volume_overlap(other),after_overlap:moved.volume_overlap(other),after_contact_or_overlap:intersects,after_distance:distance,conservative_both:a.conservative_geometry_cage&&o.conservative_geometry_cage});}
            }
        }
        collision=Some(json!({"mode":"hypotheticalWorldTranslationOfCagesOnly","worldDelta":q.world_delta,"clearance":q.clearance,"pairCount":count,"testedPairs":tested,
            "returnedPairs":pairs,"omittedPairCount":count.saturating_sub(MAX_PAIRS),"unresolvedCoverageCount":unresolved,
            "status":if count>0{"candidateOverlapOrClearance"}else if unresolved>0{"incompleteCoverage"}else{"noOverlapAmongSurveyedConservativeCages"},
            "scope":"Broad-phase AABB candidates; not mesh collision, intended-contact, occlusion or parent/constraint edit proof. Prepare actual native transforms and inspect their scratch blueprint to verify authored effects."}));
    }
    drop(collisions);
    let _page=crate::profile_capture::scope("Blueprint / response page and camera");
    let unknown=rows.iter().filter(|r|r.active&&r.bounds_kind=="unresolved").count();
    let mut filtered=rows.into_iter().filter(|r|selected(&ids,&r.layer_id)&&filter.as_ref().is_none_or(|b|r.world_aabb.as_ref().is_none_or(|a|a.intersects(b)))).collect::<Vec<_>>();
    if input.offset>filtered.len(){return Err(fail("Offset exceeds filtered blueprint rows."))}
    let total=filtered.len();let n=(total-input.offset).min(input.limit);
    let page=filtered.drain(input.offset..input.offset+n).collect::<Vec<_>>();
    let camera=crate::scene_render_settings::active_camera(doc,time);
    let camera_row=json!({"layerId":camera.map(|l|&l.id),"camera":camera.and_then(|l|l.camera.as_ref()),"evaluatedPose":projection.pose,
      "implicitPosition":if camera.is_none(){Some(crate::scene_render_settings::implicit_camera_position(c,f64::from(c.width),f64::from(c.height)))}else{None},
      "implicitFocal":if camera.is_none(){Some(f64::from(c.width.max(c.height))*1.5)}else{None}});
    Ok(json!({"compositionId":c.id,"frame":input.frame,"time":time,"worldUnits":"Authored scene pixels, x right, y down, z depth; XY/XZ/YZ are selectable world planes",
       "canvas":[c.width,c.height],"footprintPlane":input.plane,"camera":camera_row,"rows":page,"offset":input.offset,"returnedCount":n,"totalRows":total,"unresolvedSurveyRows":unknown,"nextOffset":(input.offset+n<total).then_some(input.offset+n),
       "collision":collision,"evidence":"Read-only evaluated editor cages. No rendered pixels, true mesh collision, visual approval or command authority. Unknown geometry stays unresolved.",
       "nativeRoutes":{"poseEdit":"creative.edit transform3d on an existing authored layer; occurrenceId is not an editable layer ID. Inspect actual pending previewId for evaluated hierarchy or rig effects.","visualReview":"Use Layout inspection for cheap visual placement context, exact Preview for lighting/material/design and detail.","commit":"Existing explicit quickCommitEligible and grant rules are unchanged. This blueprint does not create a visual or collision approval receipt; no ordinary commit can use it as rendered evidence."}}))
}


#[cfg(test)]
mod projection_tests {
    #[test]
    fn cached_projection_is_native_exact_for_camera_and_implicit_view(){
        use super::*;
        let original=crate::editor::blank();
        let (mut explicit,id)=crate::scene3d::create_camera(&original).unwrap();
        let l=explicit.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        l.object_transform.as_mut().unwrap().rotation=[2.,-4.,7.];
        let t=Time::new(0,1).unwrap();
        for d in [&original,&explicit]{
            let p=Projection::new(d,t).unwrap();
            for xyz in [[0.,0.,0.],[300.,800.,-120.],[900.,300.,90.],[800.,500.,10_000.]]{
                assert_eq!(p.project(xyz),crate::scene3d::project_point(d,xyz,t).unwrap());
            }
        }
    }
}
