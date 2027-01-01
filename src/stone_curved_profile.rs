//! Certified bounded true local profile sampling for Stone's convex
//! half-space stack. Original native cubic source remains authored; this
//! ephemeral polygon is only the solver's bounded planar facet input.
use super::*;
use crate::document::PathGeometryV1;
use crate::path_geometry::{Cubic,Path};
type P=[f64;2];
const MAX_SIDE_PLANES:usize=14;
fn psub(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1]]}
fn pdot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]}
fn pcross(a:P,b:P)->f64{a[0]*b[1]-a[1]*b[0]}
fn plen(a:P)->f64{a[0].hypot(a[1])}
fn pmid(a:P,b:P)->P{[(a[0]+b[0])*0.5,(a[1]+b[1])*0.5]}
fn fail(msg:&str)->crate::Error{invalid(msg)}
pub(super) fn legacy_straight(path:&Path)->bool{
    (4..=8).contains(&path.cubics.len())&&!path.cubics.iter().any(|c|{
        let v=psub(c.p3,c.p0);let l=pdot(v,v);if l<=1e-9{return true}
        let t=[c.p1,c.p2].map(|q|{let w=psub(q,c.p0);(pcross(w,v).abs()/l,pdot(w,v)/l)});
        t.iter().any(|(e,u)|*e>1e-8||!(-1e-8..=1.+1e-8).contains(u))||t[0].1>t[1].1+1e-8
    })
}
/// True curve convexity: derivative×second-derivative is quadratic.
/// Check its extrema, monotone chord projection, and directed joins.
/// A fine native simple-contour pass independently certifies topology.
fn certify(path:&Path)->Result<()>{
    if !path.closed||!(3..=14).contains(&path.cubics.len()){return Err(fail("Curved Stone requires one closed 3–14 knot convex contour"))}
    crate::procedural_geometry::simple_contour(path,0.1).map_err(|_|fail("Curved Stone profile must be simple and closed"))?;
    // Determine original winding from signed cubic line integral: exact
    // cubic polynomial moments via three-point Gaussian quadrature.
    let gauss=[(-0.7745966692414834,5./9.),(0.,8./9.),(0.7745966692414834,5./9.)];
    let mut signed=0.;
    for c in &path.cubics{
        let d=[psub(c.p1,c.p0),psub(c.p2,c.p1),psub(c.p3,c.p2)];
        for (x,w) in gauss{let t=(x+1.)*0.5;let u=1.-t;
            let p=std::array::from_fn(|i|u*u*u*c.p0[i]+3.*u*u*t*c.p1[i]+3.*u*t*t*c.p2[i]+t*t*t*c.p3[i]);
            let v=std::array::from_fn(|i|3.*(u*u*d[0][i]+2.*u*t*d[1][i]+t*t*d[2][i]));
            signed+=pcross(p,v)*w*0.5;
        }
    }
    if !signed.is_finite()||signed.abs()<1e-5{return Err(fail("Curved Stone profile enclosed area collapsed"))}
    let sign=signed.signum();
    for (i,c) in path.cubics.iter().enumerate(){
        let chord=psub(c.p3,c.p0);let l=plen(chord);
        if l<0.1{return Err(fail("Curved Stone anchors need distinct stable corners"))}
        let d=[psub(c.p1,c.p0),psub(c.p2,c.p1),psub(c.p3,c.p2)];
        if d.iter().any(|&v|pdot(v,chord)< -l*l*1e-10){return Err(fail("Curved Stone cubic reverses along its chord; shorten the handles"))}
        let a=d[0];let b=std::array::from_fn(|j|2.*(d[1][j]-d[0][j]));let cc=std::array::from_fn(|j|d[2][j]-2.*d[1][j]+d[0][j]);
        let q=[pcross(a,b)*sign,2.*pcross(a,cc)*sign,pcross(b,cc)*sign];
        let value=|t:f64|q[0]+q[1]*t+q[2]*t*t;
        let tol=l*l*1e-10;
        if value(0.)< -tol||value(1.)< -tol||(q[2].abs()>1e-20&&{let t=-q[1]/(2.*q[2]);t>0.&&t<1.&&value(t)< -tol}){
            return Err(fail("Curved Stone outline has an actual concave/inflecting cubic; no convex-hull replacement"));
        }
        let next=path.cubics[(i+1)%path.cubics.len()];
        let prev=d.iter().rev().copied().find(|v|plen(*v)>1e-8).ok_or_else(||fail("Curved Stone has zero tangent"))?;
        let forward=[psub(next.p1,next.p0),psub(next.p2,next.p1),psub(next.p3,next.p2)].into_iter().find(|v|plen(*v)>1e-8).ok_or_else(||fail("Curved Stone has zero next tangent"))?;
        let scale=plen(prev)*plen(forward);
        if pcross(prev,forward)*sign< -scale*1e-9||pdot(prev,forward)< -scale*(1.-1e-8){return Err(fail("Curved Stone outline has a concave or reversing anchor turn"))}
    }
    Ok(())
}
/// Adaptive de Casteljau subdivision: control-hull distance to its
/// finite chord bounds the entire cubic-to-chord error. Preserve all
/// original anchors, never replace the contour by a convex hull.
fn flatten(c:Cubic,error:f64,level:usize,out:&mut Vec<P>)->Result<()>{
    let chord=psub(c.p3,c.p0);let l=pdot(chord,chord);
    if l<=1e-20{return Err(fail("Curved Stone sampling collapsed a chord"))}
    let distance=|p:P|{let d=psub(p,c.p0);let t=(pdot(d,chord)/l).clamp(0.,1.);plen([d[0]-chord[0]*t,d[1]-chord[1]*t])};
    if distance(c.p1).max(distance(c.p2))<=error{
        out.push(c.p3);if out.len()>MAX_SIDE_PLANES+1{return Err(fail("Curved Stone side plane budget exceeded; simplify the profile or reduce curvature"));}return Ok(())
    }
    if level>=12{return Err(fail("Curved Stone adaptive bound did not converge"))}
    let p01=pmid(c.p0,c.p1);let p12=pmid(c.p1,c.p2);let p23=pmid(c.p2,c.p3);
    let p012=pmid(p01,p12);let p123=pmid(p12,p23);let mid=pmid(p012,p123);
    flatten(Cubic{p0:c.p0,p1:p01,p2:p012,p3:mid},error,level+1,out)?;
    flatten(Cubic{p0:mid,p1:p123,p2:p23,p3:c.p3},error,level+1,out)
}
fn sample(path:&Path,min_error:f64)->Result<(Vec<P>,f64)>{
    certify(path)?;
    let bbox=path.cubics.iter().flat_map(|c|[c.p0,c.p1,c.p2,c.p3]).fold(([f64::INFINITY;2],[f64::NEG_INFINITY;2]),|(a,b),q|([a[0].min(q[0]),a[1].min(q[1])],[b[0].max(q[0]),b[1].max(q[1])]));
    let span=plen(psub(bbox.1,bbox.0));
    let max_error=(span*0.015).min(3.).max(0.05);
    let mut error=min_error.max(0.25).min(max_error);
    loop{
        let mut points=vec![path.cubics[0].p0];
        let ok=path.cubics.iter().all(|c|flatten(*c,error,0,&mut points).is_ok());
        if ok{
            points.pop();
            if !(3..=MAX_SIDE_PLANES).contains(&points.len()){return Err(fail("Curved Stone contour has invalid sampled side count"))}
            return Ok((points,error));
        }
        if error>=max_error{return Err(fail("Curved Stone cannot meet bounded outline error within 14 side planes; simplify handles or use ordinary Extrude Profile"))}
        error=(error*1.5).min(max_error);
    }
}
/// Internal sampled input shares exact source/time path cache. The actual
/// original Shape or Curve3D source is never replaced or serialized as a mesh.
pub(super) fn evaluate(path:&PathGeometryV1,size:P,depth:f64,min_error:f64)->Result<Arc<Evaluated>>{
    type Entry=(PathGeometryV1,P,f64,f64,Arc<Evaluated>);static CACHE:OnceLock<Mutex<Vec<Entry>>>=OnceLock::new();
    let cache=CACHE.get_or_init(Default::default);
    if let Some((_,_,_,_,g))=cache.lock().unwrap().iter().find(|(p,s,d,e,_)|p==path&&*s==size&&*d==depth&&*e==min_error){return Ok(g.clone())}
    let original=path.as_path().map_err(|_|fail("Curved Stone needs an editable cubic path"))?;
    let(points,_error)=sample(&original,min_error)?;
    let pts=points.into_iter().map(|p|[p[0],-p[1]]).collect::<Vec<_>>();
    let contour=Path{closed:true,cubics:pts.iter().zip(pts.iter().cycle().skip(1)).take(pts.len()).map(|(&a,&b)|Cubic{p0:a,p1:a,p2:b,p3:b}).collect()};
    let m=crate::procedural_geometry::extrude(&[contour],depth,0.1).map_err(|e|fail(&format!("Curved Stone sampled native prism failed topology ({e:?})")))?;
    let result=Arc::new(Evaluated{lineage:vec![],mesh:Arc::new((m.vertices,m.faces)),uvs:Arc::new(m.uvs.into_iter().map(Some).collect()),regions:m.regions,normals:m.normals,side_tint:[1.;3],center:[size[0]*0.5,-size[1]*0.5]});
    let mut c=cache.lock().unwrap();if c.len()>=8{c.remove(0);}c.push((path.clone(),size,depth,min_error,result.clone()));Ok(result)
}
