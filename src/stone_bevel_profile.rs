//! Certified open monotone profiles; historical convex sections keep their exact hull path.
use super::*;
type P=[f64;2];
fn fail(msg:&str)->crate::Error{invalid(msg)}
fn sub2(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1]]}
fn cross2(a:P,b:P)->f64{a[0]*b[1]-a[1]*b[0]}
fn cubic(p:[P;4],t:f64)->P{let u=1.-t;std::array::from_fn(|i|u*u*u*p[0][i]+3.*u*u*t*p[1][i]+3.*u*t*t*p[2][i]+t*t*t*p[3][i])}
fn path(doc:&Document,id:&str)->Result<crate::path_geometry::Path>{
    use crate::{document::PathGeometryV1,curve3d};
    let asset=doc.assets.iter().find(|a|a.id==id).ok_or_else(||fail("Missing native bevel Profile source"))?;
    let p=if asset.kind=="shape"{
        asset.path_geometry.clone().ok_or_else(||fail("Use an editable open 2D Curve Profile"))?
    }else if asset.kind=="null"&&curve3d::profile_source(doc,id){
        let curves=curve3d::items(doc)?;let c=curves.get(id).ok_or_else(||fail("Missing native 3D Curve"))?;
        if c.closed||c.knots.iter().any(|k|!k.tracks.is_empty()){return Err(fail("Custom bevel requires a static open 3D Curve in local XY"));}
        let mut points=Vec::new();
        for k in &c.knots{for p in [k.anchor,curve3d::add(k.anchor,k.incoming),curve3d::add(k.anchor,k.outgoing)]{
            if p.iter().any(|v|!v.is_finite())||p[2].abs()>1e-8{return Err(fail("Custom bevel 3D Curve must be planar in local XY (Z=0)"));}
            points.push([p[0],p[1]]);
        }}
        PathGeometryV1{version:1,closed:false,points,geometry_modifiers:vec![]}
    }else{return Err(fail("Connect an open native 2D Curve Profile or planar native 3D Curve"));};
    if p.closed||!p.geometry_modifiers.is_empty(){return Err(fail("Custom bevel Profile must be open and use its authored cubic controls without path modifiers"));}
    p.as_path().map_err(|_|fail("Invalid native open cubic Profile"))
}
fn curvature_nonnegative(q:[P;4])->bool{
    let [a,b,c]=[sub2(q[1],q[0]),sub2(q[2],q[1]),sub2(q[3],q[2])];
    // Curvature numerator cross(D,D') is quadratic.
    let curv=|t:f64|{let u=1.-t;let d=[u*u*a[0]+2.*u*t*b[0]+t*t*c[0],u*u*a[1]+2.*u*t*b[1]+t*t*c[1]];
        let dd=[u*(b[0]-a[0])+t*(c[0]-b[0]),u*(b[1]-a[1])+t*(c[1]-b[1])];cross2(d,dd)};
    let f0=curv(0.);let f1=curv(1.);let mid=curv(0.5);let aa=2.*(f0+f1-2.*mid);let bb=f1-f0-aa;
    f0>=-1e-10&&f1>=-1e-10&&(aa<=0.||{let t=(-bb/(2.*aa)).clamp(0.,1.);curv(t)>=-1e-10})
}
/// Exact sign of a cubic derivative on [0,1]. Monotonicity of the
/// authored curve, not the control polygon alone, prevents reversal and
/// self-crossing while allowing legitimate inward decorative curvature.
fn monotone_axis(q:[f64;4],sign:f64)->bool{
    let [a,b,c]=std::array::from_fn(|i|(q[i+1]-q[i])*sign);
    let aa=a-2.*b+c;let bb=2.*(b-a);
    let min=a.min(c).min(if aa>0.{let t=(-bb/(2.*aa)).clamp(0.,1.);aa*t*t+bb*t+a}else{a.min(c)});
    min>=-1e-10
}
pub(super) fn sample(doc:&Document,id:&str,segments:u8)->Result<BevelProfileSample>{
    if !(2..=5).contains(&segments){return Err(fail("Custom bevel Resolution is 2–5 actual cross-section segments"));}
    let p=path(doc,id)?;
    if p.cubics.is_empty()||p.cubics.len()>usize::from(segments){return Err(fail("Use at most as many authored cubic spans as bevel segments"));}
    let start=p.cubics[0].p0;let end=p.cubics.last().unwrap().p3;
    let dx=start[0]-end[0];let dy=end[1]-start[1];
    if dx.abs()<1e-6||dy.abs()<1e-6{return Err(fail("Profile endpoints must differ on both local X and Y axes"));}
    let normalize=|p:P|[(p[0]-end[0])/dx,(p[1]-start[1])/dy];
    let count=p.cubics.len();let mut result=vec![];let mut prev_tangent:Option<P>=None;let mut legacy=true;
    for(i,c)in p.cubics.iter().enumerate(){
        let q=[c.p0,c.p1,c.p2,c.p3].map(normalize);
        if q.iter().flatten().any(|x|!x.is_finite())||!monotone_axis(q.map(|p|p[0]),-1.)||!monotone_axis(q.map(|p|p[1]),1.){
            return Err(fail("Custom bevel section must be an open monotone curve between face tangencies; no axis reversal or crossing"));
        }
        // Preserve exactly the R67 admitted convex definition and sampling.
        legacy&=!q.iter().any(|p|p.iter().any(|x|!(-1e-8..=1.+1e-8).contains(x))||p[0]+p[1]<1.-1e-8)
            &&!q.windows(2).any(|w|w[1][0]>w[0][0]+1e-10||w[1][1]<w[0][1]-1e-10)&&curvature_nonnegative(q);
        let first=q.windows(2).map(|w|sub2(w[1],w[0])).find(|v|v[0].hypot(v[1])>1e-9).ok_or_else(||fail("Degenerate bevel Profile span"))?;
        let last=q.windows(2).rev().map(|w|sub2(w[1],w[0])).find(|v|v[0].hypot(v[1])>1e-9).unwrap();
        legacy&=!prev_tangent.is_some_and(|p|cross2(p,first)< -1e-10);prev_tangent=Some(last);
        let n=usize::from(segments)/count+usize::from(i<usize::from(segments)%count);
        for j in 0..n{result.push(cubic(q,j as f64/n as f64));}
    }
    result.push([0.,1.]);result[0]=[1.,0.];
    if result.windows(2).any(|w|w[0][0]-w[1][0]<1e-8||w[1][1]-w[0][1]<1e-8){return Err(fail("Custom bevel samples must form distinct monotone segments; no duplicate or reversed samples"));}
    let turns=result.windows(3).map(|w|cross2(sub2(w[1],w[0]),sub2(w[2],w[1]))).collect::<Vec<_>>();
    if turns.iter().all(|x|x.abs()<=1e-8){return Err(fail("Custom bevel samples must retain the authored curvature; use one-segment chamfer for a straight line or raise Resolution"));}
    legacy&=turns.iter().all(|x|*x>1e-8);
    Ok(BevelProfileSample{points:result,requires_local:!legacy})
}
pub(super) fn evaluate(doc:&Document,base:&Arc<Evaluated>,scale:V,width:f64,segments:u8,id:&str,step:&str)->Result<Arc<Evaluated>>{
    let section=sample(doc,id,segments)?;
    let local_id=if section.requires_local{step}else{""};
    type Entry=(Arc<Evaluated>,V,f64,BevelProfileSample,String,Arc<Evaluated>);
    static CACHE:OnceLock<Mutex<Vec<Entry>>>=OnceLock::new();let cache=CACHE.get_or_init(Default::default);
    if let Some((_,_,_,_,_,g))=cache.lock().unwrap().iter().find(|(b,s,w,p,id,_)|Arc::ptr_eq(&b.mesh,&base.mesh)&&*s==scale&&*w==width&&*p==section&&id==local_id){return Ok(g.clone());}
    if section.requires_local{let g=Arc::new(crate::quad_model::raw_cube_profile_local(base,scale,step,width,&section.points)?);let mut c=cache.lock().unwrap();if c.len()>=8{c.remove(0);}c.push((base.clone(),scale,width,section,local_id.into(),g.clone()));return Ok(g);}
    let points=base.mesh.0.iter().map(|p|std::array::from_fn(|i|f64::from(p[i])*scale[i])).collect::<Vec<_>>();
    if points.len()!=8||base.mesh.1.len()!=12{return Err(fail("Custom bevel Profile requires raw native Cube"));}
    let(lo,hi)=bounds(&points);let center=mean(points.iter().copied());let half=std::array::from_fn::<_,3,_>(|i|(hi[i]-lo[i])*0.5);let span=extent(&points);
    if half.iter().any(|h|width>=*h*0.98){return Err(fail("Custom bevel amount would consume a cube face; reduce width"));}
    let mut planes=base_planes(base,&points)?;if planes.len()!=6{return Err(fail("Custom bevel needs six native planar Cube faces"));}
    // Twelve sets of support planes meet in actual convex clipped corners.
    for axis in 0..3{
        let a=(axis+1)%3;let b=(axis+2)%3;
        for sa in [-1.,1.]{for sb in [-1.,1.]{
            for p in section.points.windows(2){
                let d=sub2(p[1],p[0]);let l=d[0].hypot(d[1]);let n2=[d[1]/l,-d[0]/l];
                let mut n=[0.;3];n[a]=n2[0]*sa;n[b]=n2[1]*sb;
                let h=dot(n,center)+n2[0]*(half[a]-width)+n2[1]*(half[b]-width)+width*(n2[0]*p[0][0]+n2[1]*p[0][1]);
                planes.push(metric_plane(n,h,center,span)?);
            }
        }}
    }
    let hull=intersect(&planes,span,center)?;
    if hull.faces.len()!=planes.len(){return Err(fail("Custom bevel would remove a face or section facet; reduce width/resolution or revise curve"));}
    let g=Mesh::from_hull(hull,&planes).finish(base.center,base.side_tint)?;
    let mut c=cache.lock().unwrap();if c.len()>=8{c.remove(0);}c.push((base.clone(),scale,width,section,local_id.into(),g.clone()));Ok(g)
}
