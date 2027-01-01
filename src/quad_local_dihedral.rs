//! Bounded local signed-dihedral bevel on authored native cube faces. Uses
//! triangle charts only where a face is actually nonplanar, never a global hull.
use super::*;
fn sub(a:P,b:P)->P{add(a,mul(b,-1.))}
fn dot(a:P,b:P)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn len(a:P)->f64{dot(a,a).sqrt()}
type Tex=[f64;2];
type Sample=(P,Tex);
type Ring=(Vec<usize>,Vec<Tex>,Lineage);
struct FacePoly { v:Vec<usize>, n:P, id:Lineage, charts:Vec<Vec<Sample>> }
fn lerp(a:Tex,b:Tex,t:f64)->Tex{std::array::from_fn(|i|a[i]+(b[i]-a[i])*t)}
fn weld(points:&mut Vec<P>,p:P,tol:f64)->usize{if let Some(i)=points.iter().position(|q|len(sub(*q,p))<=tol){i}else{let i=points.len();points.push(p);i}}
fn clip(poly:Vec<Sample>,n:P,h:f64,tol:f64)->Vec<Sample>{
 let mut out=vec![];
 for (a,b) in poly.iter().zip(poly.iter().cycle().skip(1)).take(poly.len()){
  let da=dot(n,a.0)-h;let db=dot(n,b.0)-h;let ia=da>=-tol;let ib=db>=-tol;
  if ia{out.push(*a)} if ia!=ib{let t=(da/(da-db)).clamp(0.,1.);out.push((mix(a.0,b.0,t),lerp(a.1,b.1,t)));}
 }
 out
}
pub(super) fn needs_local(cage:&Cage)->Result<bool>{
 let span=cage.p.iter().map(|p|len(*p)).fold(1.,f64::max);let tol=span*1e-7;
 for q in &cage.q{let p=q.v.map(|i|cage.p[i]);let n=normal([p[0],p[1],p[2]])?;
  if dot(n,sub(p[3],p[0])).abs()>tol||cage.p.iter().any(|p2|dot(n,sub(*p2,p[0]))>tol){return Ok(true);}
 }
 Ok(false)
}
pub(super) fn build(cage:Cage,step:&str,width:f64,section:&[[f64;2]],circular:bool)->Result<Cage>{
 let span=cage.p.iter().map(|p|len(*p)).fold(1.,f64::max);let tol=span*1e-7;
 let mut faces=vec![];
 for q in &cage.q{
  let p=q.v.map(|i|cage.p[i]);let n=normal([p[0],p[1],p[2]])?;
  // A genuinely warped strip has two authored renderer triangles joined
  // by its real crease. Do not smooth or flatten its source geometry.
  if dot(n,sub(p[3],p[0])).abs()>tol {
   for t in [[0,1,2],[0,2,3]]{faces.push(FacePoly{v:t.map(|i|q.v[i]).to_vec(),n:normal(t.map(|i|p[i]))?,id:q.id.clone(),charts:vec![t.map(|i|(p[i],q.uv[i])).to_vec()]});}
  }else{faces.push(FacePoly{v:q.v.to_vec(),n,id:q.id.clone(),charts:vec![[0,1,2].map(|i|(p[i],q.uv[i])).to_vec(),[0,2,3].map(|i|(p[i],q.uv[i])).to_vec()]});}
 }
 local_build(cage.p,faces,step,width,section,circular)
}
fn local_build(source:Vec<P>,faces:Vec<FacePoly>,step:&str,width:f64,section:&[[f64;2]],circular:bool)->Result<Cage>{
 let span=source.iter().map(|p|len(*p)).fold(1.,f64::max);let tol=span*1e-7;
 let mut edges=BTreeMap::<Edge,Vec<(usize,usize)>>::new();
 for (i,f) in faces.iter().enumerate(){
  for j in 0..f.v.len(){edges.entry(edge(f.v[j],f.v[(j+1)%f.v.len()])).or_default().push((i,j));}
 }
 // Signed physical dihedral; strict local radial offset R*tan(theta/2).
 // Coplanar authored seams keep the existing positive flat strip approach.
 let mut widths=BTreeMap::<Edge,(f64,f64,f64)>::new();
 for (e,es) in &edges{
  let [(li,lj),(ri,rj)]=es.as_slice()else{return Err(invalid("Local bevel requires a two-face manifold edge"));};
  let l=&faces[*li];let r=&faces[*ri];let a=l.v[*lj];let b=l.v[(*lj+1)%l.v.len()];
  if r.v[*rj]!=b||r.v[(*rj+1)%r.v.len()]!=a{return Err(invalid("Local bevel input has inconsistent face orientation"));}
  let c=dot(l.n,r.n).clamp(-1.,1.);
  let theta=c.acos();let other=r.v.iter().find(|i|**i!=a&&**i!=b).ok_or_else(||invalid("Missing adjacent source point"))?;
  let reflex=dot(l.n,sub(source[*other],source[a]))>tol;
  if theta<1e-6{widths.insert(*e,(width,0.,1.));}
  else {
   if theta<0.001||theta>std::f64::consts::PI-0.01{return Err(invalid("Local bevel dihedral is too shallow or narrow"));}
   widths.insert(*e,(width*(theta*0.5).tan(),theta,if reflex{-1.}else{1.}));
  }
 }
 let mut points=vec![];let mut polygons:Vec<Ring>=vec![];let mut insets=vec![];
 for f in &faces{
  let count=f.v.len();let p=f.v.iter().map(|i|source[*i]).collect::<Vec<_>>();
  let mut index=vec![];let mut planes=vec![];
  for i in 0..count{
   let j=(i+1)%count;let k=(i+count-1)%count;
   let forward=sub(p[j],p[i]);let back=sub(p[k],p[i]);let lf=len(forward);let lb=len(back);let u=norm(forward)?;let v=norm(back)?;
   let sine=len(cross(u,v));if sine<1e-6||dot(cross(u,v),f.n)<=0.{return Err(invalid("Local bevel requires convex authored face corners"));}
   let w1=widths[&edge(f.v[i],f.v[k])].0;let w2=widths[&edge(f.v[i],f.v[j])].0;
   let a=w1/sine;let b=w2/sine;
   if a>=lf*0.49||b>=lb*0.49{return Err(invalid("Local bevel width consumes a source edge; reduce width"));}
   let pos=add(p[i],add(mul(u,a),mul(v,b)));let inward=cross(f.n,u);
   planes.push((inward,dot(inward,p[i])+w2));index.push(weld(&mut points,pos,tol));
  }
  if index.len()!=count||index.iter().enumerate().any(|(i,x)|index[..i].contains(x)){return Err(invalid("Local bevel inset collapsed"));}
  for &i in &index{if planes.iter().any(|(n,h)|dot(*n,points[i])<h-tol*4.){return Err(invalid("Local bevel inset crosses a source edge"));}}
  insets.push(index);
  for chart in &f.charts{
   let mut poly=chart.clone();
   for (n,h) in &planes{poly=clip(poly,*n,*h,tol);}
   let mut ring=vec![];let mut uv=vec![];
   for (p,q) in poly{let i=weld(&mut points,p,tol);if ring.last()!=Some(&i){ring.push(i);uv.push(q);}}
   if ring.len()>1&&ring.first()==ring.last(){ring.pop();uv.pop();}
   if ring.len()>=3{polygons.push((ring,uv,f.id.clone()));}
  }
 }
 let lineage=Lineage{root:Face::Top,generated:Some((step.into(),0))};
 let mut corners=vec![BTreeMap::<usize,usize>::new();source.len()];
 for (e,es) in &edges{
  let [(li,lj),(ri,rj)]=es.as_slice()else{unreachable!()};
  let l=&faces[*li];let r=&faces[*ri];let a=l.v[*lj];let b=l.v[(*lj+1)%l.v.len()];
  let la=insets[*li][*lj];let lb=insets[*li][(*lj+1)%l.v.len()];
  let rbi=insets[*ri][*rj];let rai=insets[*ri][(*rj+1)%r.v.len()];
  let (d,theta,sign)=widths[e];let mut aa=vec![la];let mut bb=vec![lb];
  if theta>0.{
   let ax=norm(sub(source[b],source[a]))?;let reject=|p:P|sub(p,mul(ax,dot(p,ax)));
   let nl=l.n;let nr=r.n;let c=dot(nl,nr);let t=norm(sub(nr,mul(nl,c)))?;
   let other=norm(sub(nl,mul(nr,c)))?;
   let sample=|left:P,right:P,k:usize|->Result<P>{
    let s=section[k];let fraction=k as f64/(section.len()-1)as f64;
    let o=if circular{
     let cl=sub(left,mul(nl,sign*width));let cr=sub(right,mul(nr,sign*width));
     if len(reject(sub(cl,cr)))>tol*8.{return Err(invalid("Local bevel tangency mismatch"));}
     add(mix(cl,cr,fraction),mul(add(mul(nl,(theta*fraction).cos()),mul(t,(theta*fraction).sin())),sign*width))
    }else{
     let origin_l=add(left,mul(t,sign*d));let origin_r=add(right,mul(other,sign*d));
     if len(reject(sub(origin_l,origin_r)))>tol*8.{return Err(invalid("Local custom bevel tangent origin mismatch"));}
     sub(mix(origin_l,origin_r,fraction),mul(add(mul(t,1.-s[1]),mul(other,1.-s[0])),sign*d))
    };Ok(o)
   };
   for k in 1..section.len()-1{let pa=sample(points[la],points[rai],k)?;let pb=sample(points[lb],points[rbi],k)?;aa.push(weld(&mut points,pa,tol));bb.push(weld(&mut points,pb,tol));}
  }
  aa.push(rai);bb.push(rbi);let n=aa.len()-1;
  for k in 0..n{
   let v0=k as f64/n as f64;let v1=(k+1)as f64/n as f64;
   polygons.push((vec![bb[k],aa[k],aa[k+1],bb[k+1]],vec![[1.,v0],[0.,v0],[0.,v1],[1.,v1]],lineage.clone()));
   if corners[a].insert(aa[k+1],aa[k]).is_some()||corners[b].insert(bb[k],bb[k+1]).is_some(){return Err(invalid("Local bevel corner has duplicate directed edge"));}
  }
 }
 for fan in corners{
  let Some((&first,_))=fan.first_key_value()else{return Err(invalid("Missing local bevel vertex fan"));};let mut ring=vec![first];let mut next=fan[&first];
  while next!=first{if ring.contains(&next)||ring.len()>=fan.len(){return Err(invalid("Nonmanifold local bevel fan"));}ring.push(next);next=*fan.get(&next).ok_or_else(||invalid("Open local bevel corner"))?;}
  if ring.len()!=fan.len()||ring.len()<3{return Err(invalid("Local bevel corner fan incomplete"));}
  let center=mul(ring.iter().map(|i|points[*i]).fold([0.;3],add),1./ring.len()as f64);
  let area=ring.iter().zip(ring.iter().cycle().skip(1)).take(ring.len()).map(|(a,b)|cross(sub(points[*a],center),sub(points[*b],center))).fold([0.;3],add);
  let n=norm(area)?;let origin=points[ring[0]];let u=norm(sub(points[ring[1]],origin))?;let v=cross(n,u);
  let uv=ring.iter().map(|i|{let p=sub(points[*i],origin);[dot(p,u)/width,dot(p,v)/width]}).collect();
  polygons.push((ring,uv,lineage.clone()));
 }
 // Insert all original affine-chart cuts into their neighboring boundaries,
 // then construct a local oriented triangle fan. No T-junctions.
 let mut patches:Vec<(Vec<usize>,Vec<Tex>,Lineage)>=vec![];
 for (ring,uv,id) in polygons{
  let mut expanded=vec![];let mut tex=vec![];
  for i in 0..ring.len(){let j=(i+1)%ring.len();let a=points[ring[i]];let b=points[ring[j]];let d=sub(b,a);let ll=dot(d,d);if ll<=tol*tol{return Err(invalid("Collapsed local bevel boundary"));}
   expanded.push(ring[i]);tex.push(uv[i]);
   let mut mids=points.iter().enumerate().filter_map(|(k,p)|{let t=dot(sub(*p,a),d)/ll;(t>tol/ll.sqrt()&&t<1.-tol/ll.sqrt()&&len(sub(*p,mix(a,b,t)))<=tol).then_some((t,k))}).collect::<Vec<_>>();
   mids.sort_by(|a,b|a.0.total_cmp(&b.0));for(t,k)in mids{expanded.push(k);tex.push(lerp(uv[i],uv[j],t));}
  }
  let center=mul(expanded.iter().map(|i|points[*i]).fold([0.;3],add),1./expanded.len()as f64);
  let uv_c:Tex=std::array::from_fn(|k|tex.iter().map(|v|v[k]).sum::<f64>()/tex.len()as f64);
  let area=expanded.iter().zip(expanded.iter().cycle().skip(1)).take(expanded.len()).map(|(a,b)|cross(sub(points[*a],center),sub(points[*b],center))).collect::<Vec<_>>();
  let n=norm(area.iter().copied().fold([0.;3],add))?;
  if area.iter().all(|v|dot(*v,n)>tol*tol)&&expanded.iter().all(|i|dot(n,sub(points[*i],center)).abs()<tol){
   patches.push((expanded,tex,id));
  }else if area.iter().any(|v|dot(*v,n)<=tol*tol){
   // Concave local corner disk: triangulate oriented projection, preserving
   // actual 3D boundary; the final exact shell intersection test must pass.
   let mut todo=(0..expanded.len()).collect::<Vec<_>>();
   let orient=|a:usize,b:usize,c:usize|dot(cross(sub(points[expanded[b]],points[expanded[a]]),sub(points[expanded[c]],points[expanded[a]])),n);
   while todo.len()>3{
    let mut ear=None;
    for i in 0..todo.len(){let a=todo[(i+todo.len()-1)%todo.len()];let b=todo[i];let c=todo[(i+1)%todo.len()];if orient(a,b,c)<=tol*tol{continue;}
     if todo.iter().any(|x|*x!=a&&*x!=b&&*x!=c&&orient(a,b,*x)>=-tol*tol&&orient(b,c,*x)>=-tol*tol&&orient(c,a,*x)>=-tol*tol){continue;}
     ear=Some((i,[a,b,c]));break;
    }
    let(i,t)=ear.ok_or_else(||invalid("Local projected corner cannot be triangulated without an inverted or crossed ear"))?;
    patches.push((t.map(|i|expanded[i]).to_vec(),t.map(|i|tex[i]).to_vec(),id.clone()));todo.remove(i);
   }
   let t=[todo[0],todo[1],todo[2]];if orient(t[0],t[1],t[2])<=tol*tol{return Err(invalid("Local projected corner has degenerate final ear"));}
   patches.push((t.map(|i|expanded[i]).to_vec(),t.map(|i|tex[i]).to_vec(),id.clone()));
  }else{
   let c=points.len();points.push(center);
   for i in 0..expanded.len(){let j=(i+1)%expanded.len();patches.push((vec![expanded[i],expanded[j],c],vec![tex[i],tex[j],uv_c],id.clone()));}
  }
 }
 let mut mid=BTreeMap::new();let mut q=vec![];
 for (v,uv,id) in patches{
  let c=points.len();points.push(mul(v.iter().map(|i|points[*i]).fold([0.;3],add),1./v.len()as f64));let tc:Tex=std::array::from_fn(|k|uv.iter().map(|u|u[k]).sum::<f64>()/v.len()as f64);
  for i in 0..v.len(){let j=(i+1)%v.len();let k=(i+v.len()-1)%v.len();let mut m=|a,b|*mid.entry(edge(a,b)).or_insert_with(||{let i=points.len();points.push(avg([points[a],points[b]]));i});
   let a=m(v[i],v[j]);let b=m(v[k],v[i]);q.push(Quad{v:[v[i],a,c,b],uv:[uv[i],lerp(uv[i],uv[j],0.5),tc,lerp(uv[k],uv[i],0.5)],id:id.clone()});
  }
 }
 if points.len()>MAX_VERTICES||q.len()>MAX_FACES/2{return Err(invalid("Local dihedral bevel triangle/vertex budget exceeded"));}
 let result=Cage{p:points,q};let actual=Cage{p:result.p.clone(),q:result.q.clone()}.finish(0.)?;certify_smoothed_caps(&actual)?;
 Ok(result)
}

/// Reconstruct actual connected coplanar authored face regions from the
/// native indexed mesh. Renderer-only diagonals disappear within a region;
/// original triangle UV charts remain separate during clipping.
pub(super) fn build_mesh(base:&Evaluated,step:&str,width:f64,section:&[[f64;2]],circular:bool)->Result<Cage>{
 let p=base.mesh.0.iter().map(|v|v.map(f64::from)).collect::<Vec<_>>();
 let f=&base.mesh.1;let span=p.iter().map(|v|len(*v)).fold(1.,f64::max);let tol=span*1e-7;
 if f.len()>1024||base.lineage.len()!=f.len()||base.uvs.len()!=f.len()||base.regions.len()!=f.len(){return Err(invalid("Mesh Edge Bevel needs at most 1024 native source triangles with complete face lineage and UVs"));}
 let mut normals=vec![];let mut edges=BTreeMap::<Edge,Vec<usize>>::new();
 for(i,t)in f.iter().enumerate(){
  if base.regions[i]!=(if base.lineage[i].generated.is_some(){Region::Side}else{Region::Front}){return Err(invalid("Mesh Edge Bevel requires native root/side material regions"));}
  normals.push(normal(t.map(|i|p[i]))?);
  for(a,b)in[(t[0],t[1]),(t[1],t[2]),(t[2],t[0])]{edges.entry(edge(a,b)).or_default().push(i);}
 }
 let mut groups=(0..f.len()).collect::<Vec<_>>();
 fn root(groups:&[usize],mut i:usize)->usize{while groups[i]!=i{i=groups[i];}i}
 for pair in edges.values(){let [a,b]=pair.as_slice()else{return Err(invalid("Mesh Edge Bevel requires a closed two-face manifold"));};
  if base.lineage[*a]==base.lineage[*b]&&dot(normals[*a],normals[*b])>1.-1e-8&&dot(normals[*a],sub(p[f[*b][0]],p[f[*a][0]])).abs()<tol*2.{let a=root(&groups,*a);let b=root(&groups,*b);groups[b]=a;}
 }
 let groups=groups.iter().enumerate().map(|(i,_)|root(&groups,i)).collect::<Vec<_>>();
 let mut members=BTreeMap::<usize,Vec<usize>>::new();for(i,g)in groups.iter().enumerate(){members.entry(*g).or_default().push(i);}
 // Count physical incident regions; collinear points at a junction cannot
 // be discarded merely because one face projects as a straight line.
 let mut incidents=vec![BTreeSet::new();p.len()];for(i,t)in f.iter().enumerate(){for &v in t{incidents[v].insert(groups[i]);}}
 let mut polys=vec![];
 for (g,triangles) in members{
  let n=normals[triangles[0]];let origin=p[f[triangles[0]][0]];
  let mut next=BTreeMap::new();let mut incoming=BTreeSet::new();let mut charts=vec![];
  for i in triangles{
   if dot(n,normals[i])<1.-1e-8||f[i].iter().any(|v|dot(n,sub(p[*v],origin)).abs()>tol*4.){return Err(invalid("Mesh Edge Bevel coplanar face group deviates from its authored plane"));}
   let t=f[i];let uv=base.uvs[i].ok_or_else(||invalid("Mesh Edge Bevel missing original UV chart"))?;
   charts.push((0..3).map(|j|(p[t[j]],uv[j])).collect());
   for(a,b)in[(t[0],t[1]),(t[1],t[2]),(t[2],t[0])]{
    let pair=&edges[&edge(a,b)];if pair.iter().all(|k|groups[*k]==g){continue;}
    if next.insert(a,b).is_some()||!incoming.insert(b){return Err(invalid("Mesh Edge Bevel face has a branching boundary"));}
   }
  }
  let (&start,_)=next.first_key_value().ok_or_else(||invalid("Mesh Edge Bevel face has no outer ring"))?;
  let mut ring=vec![start];let mut v=next[&start];while v!=start{if ring.contains(&v)||ring.len()>=next.len(){return Err(invalid("Mesh Edge Bevel face boundary is not a disk"));}ring.push(v);v=*next.get(&v).ok_or_else(||invalid("Mesh Edge Bevel face boundary is open"))?;}
  if ring.len()!=next.len(){return Err(invalid("Mesh Edge Bevel face has multiple loops or holes"));}
  loop{let drop=(0..ring.len()).find(|&i|{let a=p[ring[(i+ring.len()-1)%ring.len()]];let b=p[ring[i]];let c=p[ring[(i+1)%ring.len()]];let u=sub(b,a);let v=sub(c,b);incidents[ring[i]].len()==2&&dot(u,v)>0.&&len(cross(u,v))<=tol*len(u).max(len(v))*4.});if let Some(i)=drop{ring.remove(i);if ring.len()<3{return Err(invalid("Mesh Edge Bevel face collapsed"));}}else{break}}
  polys.push(FacePoly{v:ring,n,id:base.lineage[g].clone(),charts});
 }
 let used=polys.iter().flat_map(|q|q.v.iter().copied()).collect::<BTreeSet<_>>();let mut source=vec![];let mut remap=BTreeMap::new();
 for i in used{remap.insert(i,source.len());source.push(p[i]);}
 for q in &mut polys{for v in &mut q.v{*v=remap[v];}}
 local_build(source,polys,step,width,section,circular)
}
