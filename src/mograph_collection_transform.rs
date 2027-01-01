//! Native non-destructive group transform of typed spatial collections.
//! Consumer placement is applied first in world order; a shared source-local
//! transform changes each selected provider before placement. Material buckets
//! never carry a transform or acquire implicit geometric coordinates.
use serde::{Deserialize,Serialize};
use crate::{collection_transform::Transform,document::Time,workflows::{Node,Workflow},parenting3d as mat};
pub const FEATURE:&str="mograph-collection-transform.v1";
pub const THREE:&str="geometry_collection_transform";
pub const TWO:&str="object_collection_transform";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpatialTransform{pub rigid:Transform,pub scale:[f64;3]}
impl Default for SpatialTransform{fn default()->Self{Self{rigid:Transform::default(),scale:[1.;3]}}}
pub fn kind(n:&Node)->bool{matches!(n.kind.as_str(),THREE|TWO)}
pub fn ports(n:&Node)->Vec<&'static str>{
    if n.kind==THREE{vec!["Geometry Collection","Position X","Position Y","Position Z","Rotation X","Rotation Y","Rotation Z","Scale X","Scale Y","Scale Z"]}
    else{vec!["Object Collection","Position X","Position Y","Rotation Z","Scale X","Scale Y"]}
}
pub fn validate(n:&Node)->Result<(),String>{
    if kind(n)!=n.collection_spatial_transform.is_some(){return Err("Invalid spatial Collection Transform settings".into())}
    if let Some(s)=&n.collection_spatial_transform{
        if !s.rigid.valid()||s.scale.iter().any(|v|!v.is_finite()||!(0.000001..=1000.).contains(v))
            ||n.kind==TWO&&(s.rigid.pivot[2]!=0.||s.rigid.translation[2]!=0.||s.rigid.rotation[..2]!=[0.;2]||s.scale[2]!=1.){
            return Err("Spatial Collection Transform requires finite positive scales and matching 2D/3D axes".into())
        }
    }
    Ok(())
}
pub fn sample(w:&Workflow,n:&Node,time:Time)->Result<mat::Matrix,String>{
    validate(n)?;
    let s=n.collection_spatial_transform.as_ref().ok_or("Missing spatial Collection Transform")?;
    if n.muted{return Ok(mat::IDENTITY)}
    let spatial=n.kind==THREE;
    let mut rigid=s.rigid.clone();let mut scale=s.scale;
    if spatial{rigid=rigid.sampled(w,n,time,1)?;}
    else{
        // Same native Motion semantics with only legal 2D channels.
        use crate::animation_nodes::{Target,Axis};
        for(i,(target,axis))in [(Target::Position,Axis::X),(Target::Position,Axis::Y),(Target::Rotation,Axis::Z)].into_iter().enumerate(){
            if let Some(link)=n.inputs.get(i+1).and_then(Option::as_ref){
                if let Some(mut m)=crate::motion_math::provider(w,link)?{
                    m.target=target;m.axis=axis;
                    let value=if i<2{&mut rigid.translation[i]}else{&mut rigid.rotation[2]};
                    *value=m.apply(*value,time.seconds(),false);
                }
            }
        }
    }
    let first=if spatial{7}else{4};
    for (i,axis)in [crate::animation_nodes::Axis::X,crate::animation_nodes::Axis::Y,crate::animation_nodes::Axis::Z].into_iter().enumerate().take(if spatial{3}else{2}){
        if let Some(link)=n.inputs.get(first+i).and_then(Option::as_ref){
            if let Some(mut m)=crate::motion_math::provider(w,link)?{
                m.target=crate::animation_nodes::Target::Scale;m.axis=axis;
                scale[i]=m.apply(scale[i],time.seconds(),spatial);
            }
        }
    }
    if !rigid.valid()||scale.iter().any(|x|!x.is_finite()||!(0.000001..=1000.).contains(x)){return Err("Animated Collection Transform exceeds legal affine bounds".into())}
    Ok(rigid.matrix_with_scale(scale))
}
