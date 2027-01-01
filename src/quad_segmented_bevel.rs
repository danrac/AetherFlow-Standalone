//! Native terminal segmented bevel. Clip each original quad independently,
//! preserving cap identity and UV seams, then weld the physical bevel hull
//! with exact seam subdivision. No arbitrary imported mesh admission.
use super::*;
fn sub(a:P,b:P)->P{add(a,mul(b,-1.))}
fn dot(a:P,b:P)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn len(a:P)->f64{dot(a,a).sqrt()}
type UV=[f64;2];
type Corner=(P,UV);
fn interp(a:UV,b:UV,t:f64)->UV{std::array::from_fn(|i|a[i]+(b[i]-a[i])*t)}
fn weld(points:&mut Vec<P>,p:P,tol:f64)->usize{
    if let Some(i)=points.iter().position(|q|len(sub(*q,p))<=tol){i}else{let i=points.len();points.push(p);i}
}
fn clip(poly:Vec<Corner>,n:P,h:f64,tol:f64)->Vec<Corner>{
    if poly.is_empty(){return poly;}let mut out=vec![];
    for (a,b)in poly.iter().zip(poly.iter().cycle().skip(1)).take(poly.len()){
        let da=dot(n,a.0)-h;let db=dot(n,b.0)-h;let inside_a=da<=tol;let inside_b=db<=tol;
        if inside_a{out.push(*a)}
        if inside_a!=inside_b{let t=(da/(da-db)).clamp(0.,1.);out.push((mix(a.0,b.0,t),interp(a.1,b.1,t)));}
    }
    out
}
type Ring=(Vec<(usize,UV)>,P,Lineage);
fn rings(cage:Cage,step:&str,width:f64,section:&[[f64;2]],circular:bool)->Result<(Vec<P>,Vec<Ring>,f64)>{
    let span=cage.p.iter().map(|p|len(*p)).fold(1.,f64::max);let tol=span*2e-7;
    let quads=cage.q.iter().map(|q|q.v).collect::<Vec<_>>();
    let (planes,hull,facets,generalized)=crate::stone_modifiers::convex_section_hull(&cage.p,&quads,width,section,circular)?;
    let mut points=hull.clone();let mut polygons:Vec<(Vec<(usize,UV)>,P,Lineage)>=vec![];
    let mut original=BTreeSet::new();
    for q in &cage.q{
        let p=q.v.map(|i|cage.p[i]);let n=normal([p[0],p[1],p[2]])?;
        let face=planes.iter().position(|(v,h)|dot(*v,n)>1.-1e-8&&(dot(n,p[0])-h).abs()<tol).ok_or_else(||invalid("Missing clipped source plane"))?;
        original.insert(face);
        // For a nonorthogonal/tapered face, preserve the renderer's two
        // native affine triangle UV charts, not an invented quad-average.
        // The diagonal is merely a chart seam, never a physical bevel edge.
        let pieces=if generalized{vec![[0,1,2].into_iter().map(|i|(p[i],q.uv[i])).collect(),[0,2,3].into_iter().map(|i|(p[i],q.uv[i])).collect()]}else{vec![p.into_iter().zip(q.uv).collect::<Vec<_>>()]};
        let before=polygons.len();
        for mut poly in pieces{
            for (v,h) in &planes{poly=clip(poly,*v,*h,tol);}
            let mut ring=vec![];
            for (p,uv)in poly{let i=weld(&mut points,p,tol);if ring.last().is_none_or(|(j,_)|*j!=i){ring.push((i,uv));}}
            if ring.len()>1&&ring[0].0==ring.last().unwrap().0{ring.pop();}
            if ring.len()<3{if generalized{continue;}return Err(invalid("Segmented bevel would erase an authored face region; reduce width"));}
            polygons.push((ring,n,q.id.clone()));
        }
        if polygons.len()==before{return Err(invalid("Segmented bevel would erase an authored face region; reduce width"));}
    }
    for (i,f) in facets{
        if original.contains(&i){continue;}
        let n=planes[i].0;let u=norm(sub(hull[f[1]],hull[f[0]]))?;let v=cross(n,u);let o=hull[f[0]];
        let ring=f.into_iter().map(|j|{let p=sub(hull[j],o);(j,[dot(p,u)/width,dot(p,v)/width])}).collect();
        polygons.push((ring,n,Lineage{root:Face::Top,generated:Some((step.into(),0))}));
    }
    // Original coplanar UV seam points may bisect a physical hull edge.
    // Split the same edge on both adjacent polygons, then fan triangulate.
    let mut expanded=vec![];
    for (ring,n,id) in polygons{
       let mut edges=vec![];
       for (a,b)in ring.iter().zip(ring.iter().cycle().skip(1)).take(ring.len()){
          let u=sub(points[b.0],points[a.0]);let ll=dot(u,u);if ll<=tol*tol{return Err(invalid("Degenerate segmented bevel boundary"));}
          edges.push(*a);
          let mut mids=points.iter().enumerate().filter_map(|(i,p)|{
             let t=dot(sub(*p,points[a.0]),u)/ll;
             (t>tol/ll.sqrt()&&t<1.-tol/ll.sqrt()&&len(sub(*p,mix(points[a.0],points[b.0],t)))<=tol).then_some((t,i))
          }).collect::<Vec<_>>();mids.sort_by(|a,b|a.0.total_cmp(&b.0));for(t,i)in mids{edges.push((i,interp(a.1,b.1,t)));}
       }
       expanded.push((edges,n,id));
    }
    Ok((points,expanded,tol))
}
pub(super) fn evaluate(cage:Cage,step:&str,width:f64,section:&[[f64;2]],circular:bool)->Result<Evaluated>{
    let(points,polygons,tol)=rings(cage,step,width,section,circular)?;
    let mut mesh=Mesh::empty();mesh.vertices=points.iter().map(|p|p.map(|x|x as f32)).collect();let mut ids=vec![];
    for (edges,n,id) in polygons{
       let center=mul(edges.iter().map(|(i,_)|points[*i]).fold([0.;3],add),1./edges.len()as f64);
       let uv=std::array::from_fn(|k|edges.iter().map(|(_,uv)|uv[k]).sum::<f64>()/edges.len()as f64);
       let c=mesh.vertices.len();mesh.vertices.push(center.map(|x|x as f32));
       for (a,b)in edges.iter().zip(edges.iter().cycle().skip(1)).take(edges.len()){
          if dot(cross(sub(points[a.0],center),sub(points[b.0],center)),n)<=tol*tol{return Err(invalid("Segmented bevel triangulation inverted or collapsed"));}
          mesh.push([c,a.0,b.0],[n;3],[uv,a.1,b.1],if id.generated.is_some(){Region::Side}else{Region::Front});
          ids.push(id.clone());
       }
    }
    mesh.validate_closed_prism().map_err(|_|invalid("Segmented bevel requires a welded outward native shell"))?;
    Ok(Evaluated{mesh:Arc::new((mesh.vertices,mesh.faces)),normals:mesh.normals,regions:mesh.regions,uvs:Arc::new(mesh.uvs.into_iter().map(Some).collect()),lineage:ids,center:[0.;2],side_tint:[1.;3]})
}

/// Same exact clipped polygons, but split each with the native shared-edge
/// midpoint / center stencil to produce an all-quad Catmull–Clark cage.
pub(super) fn quad_cage(cage:Cage,step:&str,width:f64,section:&[[f64;2]],circular:bool)->Result<Cage>{
    let(mut points,polygons,tol)=rings(cage,step,width,section,circular)?;
    let mut mid=BTreeMap::new();let mut quads=vec![];
    for (ring,n,id) in polygons{
        let center=mul(ring.iter().map(|(i,_)|points[*i]).fold([0.;3],add),1./ring.len()as f64);
        let uv:UV=std::array::from_fn(|k|ring.iter().map(|(_,uv)|uv[k]).sum::<f64>()/ring.len()as f64);
        let c=points.len();points.push(center);
        for i in 0..ring.len(){
            let a=ring[i];let b=ring[(i+1)%ring.len()];let e=ring[(i+ring.len()-1)%ring.len()];
            if dot(cross(sub(points[a.0],center),sub(points[b.0],center)),n)<=tol*tol{return Err(invalid("Segmented bevel quad split requires positive planar face area"));}
            let mut midpoint=|a,b|*mid.entry(edge(a,b)).or_insert_with(||{let i=points.len();points.push(avg([points[a],points[b]]));i});
            let next=midpoint(a.0,b.0);let prev=midpoint(e.0,a.0);
            quads.push(Quad{v:[a.0,next,c,prev],uv:[a.1,interp(a.1,b.1,0.5),uv,interp(e.1,a.1,0.5)],id:id.clone()});
        }
    }
    if points.len()>MAX_VERTICES||quads.len()>MAX_FACES/2{return Err(invalid("Segmented bevel quad budget exceeded"));}
    let result=Cage{p:points,q:quads};
    // The zero-smoothing split itself must certify as a real closed native
    // shell before any refinement. No repair or hidden triangulation fallback.
    Cage{p:result.p.clone(),q:result.q.clone()}.finish(0.)?;
    Ok(result)
}
