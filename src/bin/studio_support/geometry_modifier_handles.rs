//! A selected modifier's authored scalar handle. Projection uses the exact
//! native inspection mesh and camera; no stored/document gizmo geometry.
use super::*;
use aetherflow_headless::{deformation::{self,Anchor,Kind},geometry,modeling_nodes::Settings,stone_modifiers::Step};
#[derive(Clone,Copy,Debug,PartialEq)]
pub(super) enum ModifierValue { Twist(f64), Bevel(f64) }
impl ModifierValue{
    pub(super) fn of(n:&wf::Node)->Option<Self>{
        if n.muted{return None;}
        match n.modeling.as_ref()?{
            Settings::Deform{step} if n.kind=="twist_geometry"&&step.kind==Kind::Twist=>Some(Self::Twist(step.angle)),
            Settings::StoneModifier{step:Step::EdgeBevel{width,bypass:false,..}} if n.kind=="edge_bevel"=>Some(Self::Bevel(*width)),
            _=>None,
        }
    }
    pub(super) fn label(self)->&'static str {match self{Self::Twist(_)=>"Twist angle",Self::Bevel(_)=>"Bevel width"}}
    pub(super) fn set(self,n:&mut wf::Node)->Result<(),String>{
        if Self::of(n).is_none(){return Err("Selected native modifier changed".into());}
        match (self,n.modeling.as_mut()){
            (Self::Twist(v),Some(Settings::Deform{step}))=>step.angle=v,
            (Self::Bevel(v),Some(Settings::StoneModifier{step:Step::EdgeBevel{width,..}}))=>*width=v,
            _=>return Err("Selected native modifier type changed".into())
        }
        aetherflow_headless::modeling_nodes::validate(n)
    }
}
type V=[f64;3];
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn mul(a:V,k:f64)->V{a.map(|x|x*k)}
#[derive(Clone,Debug)]
pub(super) struct ProjectedModifier {
    pub(super) value:ModifierValue,
    pub(super) center:egui::Pos2,
    pub(super) point:egui::Pos2,
    pub(super) ring:Vec<egui::Pos2>,
    // Exact screen derivative of the inward width axis (scene pixels per unit).
    pub(super) delta:egui::Vec2,
}
impl ProjectedModifier{
    fn dist_to_ring(&self,p:egui::Pos2)->Option<f64>{
        if self.ring.len()<3{return None;}
        // Projected perspective ellipse: choose closest continuous segment,
        // then invert the segment parameter. Dense samples (5°) preserve
        // stable winding and do not assume the view is orthographic.
        self.ring.iter().enumerate().map(|(i,a)|{
            let b=self.ring[(i+1)%self.ring.len()];let delta=b-*a;
            let t=if delta.length_sq()>1e-6{((p-*a).dot(delta)/delta.length_sq()).clamp(0.,1.)}else{0.};
            (((*a+delta*t)-p).length_sq(),360.*(i as f64+t as f64)/self.ring.len()as f64)
        }).min_by(|a,b|a.0.total_cmp(&b.0)).map(|(_,theta)|theta)
    }
    pub(super) fn drag_value(&self,origin:egui::Pos2,p:egui::Pos2,last:&mut Option<f64>,total:&mut f64)->ModifierValue{
        match self.value{
            ModifierValue::Bevel(width)=>{
                let d=if self.delta.length_sq()>1e-8{(p-origin).dot(self.delta)/self.delta.length_sq()}else{0.};
                ModifierValue::Bevel((width+d as f64).clamp(0.1,100.))
            }
            ModifierValue::Twist(angle)=>{
                if let Some(theta)=self.dist_to_ring(p+(self.point-origin)){
                    let previous=last.unwrap_or_else(||self.dist_to_ring(self.point).unwrap_or(theta));
                    *total+=(theta-previous+180.).rem_euclid(360.)-180.;*last=Some(theta);
                }
                ModifierValue::Twist((angle+*total).clamp(-360.,360.))
            }
        }
    }
}
/// Derive the manipulator frame from the single visible native mesh after
/// workflow lowering, using the same scene3d projection as the actual image.
pub(super) fn project(scene:&Document,time:Time,node:&wf::Node)->Option<ProjectedModifier>{
    let value=ModifierValue::of(node)?;
    let mut layers=scene.composition().layers.iter().filter(|l|l.visible&&l.source.as_ref().is_some_and(|id|scene.assets.iter().any(|a|a.id==*id&&a.kind=="mesh")));
    let (Some(l),None)=(layers.next(),layers.next())else{return None};
    if !l.spatial_coordinates||!l.modifiers.is_empty()||aetherflow_headless::parenting3d::link(scene,&l.id).is_some(){return None;}
    let item=scene.assets.iter().find(|a|Some(&a.id)==l.source.as_ref())?;
    let mesh=geometry::evaluate(scene,geometry::recipe(item)?,time).ok()?;
    let obj=evaluate::object_transform(l,time).ok()??;
    let scale=aetherflow_headless::primitives::source_scale(item);
    let project=|v:V|->Option<egui::Pos2>{
        let p=std::array::from_fn(|i|((v[i]-mesh.center.get(i).copied().unwrap_or(0.))*scale[i]-obj.anchor[i])*obj.scale[i]);
        let p=deformation::rotate(p,obj.rotation,false);
        let world=[obj.position[0]+obj.anchor[0]+p[0],obj.position[1]-obj.anchor[1]-p[1],obj.position[2]+obj.anchor[2]+p[2]];
        let q=aetherflow_headless::scene3d::project_point(scene,world,time).ok()??;
        Some(egui::pos2(q[0]as f32,q[1]as f32))
    };
    let in_view=|p:egui::Pos2|p.x.is_finite()&&p.y.is_finite()&&(12.0..=500.0).contains(&p.x)&&(12.0..=500.0).contains(&p.y);
    let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
    for v in &mesh.mesh.0{for i in 0..3{lo[i]=lo[i].min(v[i]as f64);hi[i]=hi[i].max(v[i]as f64);}}
    if (0..3).any(|i|!lo[i].is_finite()||!hi[i].is_finite()){return None;}
    let mid=mul(add(lo,hi),0.5);
    match value{
        ModifierValue::Twist(angle)=>{
            let Some(Settings::Deform{step})=node.modeling.as_ref()else{return None};
            // Moving range limit of the independent locator (not world Y).
            // Radius from actual evaluated mesh in locator space.
            let y=if step.anchor==Anchor::Lower{step.upper}else{step.lower};
            let radius=mesh.mesh.0.iter().map(|v|deformation::rotate(sub(v.map(f64::from),step.position),step.rotation,true)).map(|v|v[0].hypot(v[2])).fold(0.,f64::max)*0.85;
            if radius<0.1{return None;}
            let at=|a:f64|{let(s,c)=a.to_radians().sin_cos();project(add(step.position,deformation::rotate([radius*c,y,-radius*s],step.rotation,false)))};
            let center=project(add(step.position,deformation::rotate([0.,y,0.],step.rotation,false)))?;
            let ring=(0..72).map(|i|at(i as f64*5.)).collect::<Option<Vec<_>>>()?;
            let point=at(angle)?;
            // A near-edge-on ring has ambiguous angles; refuse the handle
            // rather than changing the wrong axis or interpreting a line.
            let area=ring.iter().enumerate().map(|(i,p)|{let a=*p-center;let b=ring[(i+1)%ring.len()]-center;a.x*b.y-a.y*b.x}).sum::<f32>().abs()*0.5;
            let extent=ring.iter().map(|p|p.distance(center)).fold(0.,f32::max);
            if extent<12.||area<extent*extent*0.20||!in_view(point)||!in_view(center){return None;}
            Some(ProjectedModifier{value,center,point,ring,delta:egui::Vec2::ZERO})
        }
        ModifierValue::Bevel(width)=>{
            // Global native bevel width direction, not an invented individual
            // edge selection. Position on the projected true mesh bounds;
            // choose the largest well-visible inward local axis.
            let mut best=None::<(f32,ProjectedModifier)>;
            for axis in 0..3{for sign in [-1.,1.]{
                let span=hi[axis]-lo[axis];if span<=2.*width+1.{continue;}
                let outward=std::array::from_fn(|i|if i==axis{sign}else{0.});
                let edge=add(mid,mul(outward,span*0.5));let at=|v:f64|project(sub(edge,mul(outward,v)));
                let (Some(center),Some(point),Some(next))=(at(0.),at(width),at(width+1.))else{continue};
                let delta=next-point;if delta.length_sq()<0.05||!in_view(center)||!in_view(point){continue;}
                let score=delta.length_sq();let item=ProjectedModifier{value,center,point,ring:vec![],delta};
                if best.as_ref().is_none_or(|(s,_)|score>*s){best=Some((score,item));}
            }}
            best.map(|(_,p)|p)
        }
    }
}
