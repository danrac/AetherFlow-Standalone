//! Shared native rigid collection transform. Rotation convention matches
//! native scene lights and 3D objects (X, then Y, then Z); pivot is a parent
//! space point, not an authored member's local anchor. No keyframes are baked.
use serde::{Deserialize,Serialize};
use crate::{document::{ObjectTransform,Time},workflows::{Node,Workflow}};
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub struct Transform {
    pub pivot:[f64;3],
    pub translation:[f64;3],
    pub rotation:[f64;3],
}
pub const MOTION_PORTS:[&str;6]=["Position X","Position Y","Position Z","Rotation X","Rotation Y","Rotation Z"];
impl Transform{
    pub fn valid(&self)->bool{
        self.pivot.iter().chain(&self.translation).chain(&self.rotation).all(|x|x.is_finite()&&x.abs()<=1e6)
    }
    pub fn is_identity(&self)->bool {self.translation==[0.;3]&&self.rotation==[0.;3]}
    /// Sample connected motion channels with the existing native provider
    /// mode (additive, absolute, multiplication); missing/muted preserves base.
    pub fn sampled(&self,w:&Workflow,n:&Node,time:Time,first_motion:usize)->Result<Self,String>{
        let mut sampled=self.clone();
        for i in 0..6{
            if let Some(link)=n.inputs.get(first_motion+i).and_then(Option::as_ref){
                if let Some(mut m)=crate::motion_math::provider(w,link)?{
                    m.target=if i<3{crate::animation_nodes::Target::Position}else{crate::animation_nodes::Target::Rotation};
                    m.axis=[crate::animation_nodes::Axis::X,crate::animation_nodes::Axis::Y,crate::animation_nodes::Axis::Z][i%3];
                    let value=if i<3{&mut sampled.translation[i]}else{&mut sampled.rotation[i-3]};
                    *value=m.apply(*value,time.seconds(),true);
                }
            }
        }
        if !sampled.valid(){return Err("Collection Transform produced non-finite or out-of-range values".into())}
        Ok(sampled)
    }
    pub fn matrix(&self)->crate::parenting3d::Matrix{self.matrix_with_scale([1.;3])}
    /// Geometry/Object consumers may supply explicit scale. Light consumers
    /// use matrix() only, preserving physical emitter dimensions/intensity.
    pub fn matrix_with_scale(&self,scale:[f64;3])->crate::parenting3d::Matrix{
        crate::parenting3d::local(&ObjectTransform{position:self.translation,rotation:self.rotation,scale,anchor:self.pivot})
    }
    pub fn apply_vector(&self,v:[f64;3])->[f64;3]{rotate(v,self.rotation)}
    pub fn apply_point(&self,p:[f64;3])->[f64;3]{
        if self.is_identity(){return p}
        let r=self.apply_vector(std::array::from_fn(|i|p[i]-self.pivot[i]));
        std::array::from_fn(|i|self.pivot[i]+r[i]+self.translation[i])
    }
    pub fn apply_pose(&self,local:&ObjectTransform)->ObjectTransform{
        if self.is_identity(){return local.clone()}
        let mut world=local.clone();
        world.position=self.apply_point(local.position);
        if self.rotation==[0.;3]{return world;}
        // Compose orientations, not Euler component addition. The same
        // orthonormal basis is reconstructed in native scene_light emission,
        // area emitter corners, directional/spot cones and viewport markers.
        let x=self.apply_vector(rotate([1.,0.,0.],local.rotation));
        let y=self.apply_vector(rotate([0.,1.,0.],local.rotation));
        let z=self.apply_vector(rotate([0.,0.,1.],local.rotation));
        let cy=x[0].hypot(x[1]);
        let pitch=(-x[2]).atan2(cy);
        let (roll,yaw)=if cy>1e-10{(y[2].atan2(z[2]),x[1].atan2(x[0]))}
            else{(0.,(-y[0]).atan2(y[1]))};
        world.rotation=[roll.to_degrees(),pitch.to_degrees(),yaw.to_degrees()];
        world
    }
}
pub fn rotate(mut v:[f64;3],degrees:[f64;3])->[f64;3]{
    for (axis,(a,b)) in [(1,2),(2,0),(0,1)].into_iter().enumerate(){
        let (s,c)=degrees[axis].to_radians().sin_cos();
        (v[a],v[b])=(v[a]*c-v[b]*s,v[a]*s+v[b]*c);
    }
    v
}
#[cfg(test)]
mod tests{
    use super::*;
    fn near(a:[f64;3],b:[f64;3]){for i in 0..3{assert!((a[i]-b[i]).abs()<1e-8,"{a:?} != {b:?}")}}
    #[test]
    fn collection_pivot_orbits_position_without_changing_member_anchor_or_scale(){
        let local=ObjectTransform{position:[20.,10.,5.],rotation:[23.,40.,-16.],scale:[2.,3.,4.],anchor:[4.,8.,9.]};
        let transform=Transform{pivot:[10.,10.,5.],translation:[2.,3.,7.],rotation:[0.,0.,90.]};
        let world=transform.apply_pose(&local);
        near(world.position,[12.,23.,12.]);near(crate::parenting3d::point(transform.matrix(),local.position),world.position);assert_eq!(world.anchor,local.anchor);assert_eq!(world.scale,local.scale);
        for basis in [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]{
            near(rotate(basis,world.rotation),transform.apply_vector(rotate(basis,local.rotation)));
        }
        assert_eq!(Transform::default().apply_pose(&local),local);
    }
    #[test]
    fn collection_rotation_composes_exact_direction_and_area_basis_at_gimbal(){
        for angles in [[0.,90.,0.],[0.,-90.,0.],[20.,40.,80.],[12.,89.999,100.]]{
            let local=ObjectTransform{rotation:[0.,0.,0.],..Default::default()};
            let group=Transform{rotation:angles,..Default::default()};
            let world=group.apply_pose(&local);
            for basis in [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]{near(rotate(basis,world.rotation),group.apply_vector(basis));}
        }
    }
}
