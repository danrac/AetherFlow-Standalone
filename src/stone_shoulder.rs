//! Explicit bounded front-cap fracture shoulder. The authored rows are
//! actual mesh vertices, not a sampled normal texture or radial displacement.
use super::*;
fn xy(p:V)->UV{[p[0],p[1]]}
fn sub2(a:UV,b:UV)->UV{[a[0]-b[0],a[1]-b[1]]}
fn orient(a:UV,b:UV,c:UV)->f64{let u=sub2(b,a);let v=sub2(c,a);u[0]*v[1]-u[1]*v[0]}
fn length(p:UV)->f64{p[0].hypot(p[1])}
fn edge(a:usize,b:usize)->(usize,usize){(a.min(b),a.max(b))}
fn crossed(a:UV,b:UV,c:UV,d:UV,eps:f64)->bool{
    let(o,p,q,r)=(orient(a,b,c),orient(a,b,d),orient(c,d,a),orient(c,d,b));o*p<0.&&q*r<0.&&o.abs()>eps&&p.abs()>eps&&q.abs()>eps&&r.abs()>eps
}
fn point_seg(p:UV,a:UV,b:UV)->f64{
    let e=sub2(b,a);let q=sub2(p,a);let t=((e[0]*q[0]+e[1]*q[1])/(e[0]*e[0]+e[1]*e[1]).max(1e-20)).clamp(0.,1.);(q[0]-e[0]*t).hypot(q[1]-e[1]*t)
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct ShoulderRow{pub point:UV,pub section:Vec<[f64;2]>}
pub(super) fn valid(rows:&[ShoulderRow],smooth_seams:&[u8])->bool{
    if !(3..=12).contains(&rows.len()){return false}
    let cols=rows[0].section.len();if !(3..=9).contains(&cols)||smooth_seams.len()>cols-2||smooth_seams.iter().any(|&j|j==0||usize::from(j)>=cols-1)||smooth_seams.iter().collect::<BTreeSet<_>>().len()!=smooth_seams.len(){return false}
    rows.iter().enumerate().all(|(i,row)|row.point.iter().all(|x|(-1. ..=1.).contains(x))&&row.section.len()==cols&&row.section.iter().all(|s|(-100. ..=100.).contains(&s[0])&&(-100. ..=100.).contains(&s[1]))
       &&row.section[0][1]==0.&&row.section[cols-1][1]==0.
       &&(i!=0&&i+1!=rows.len()||row.section.iter().all(|s|s[1]==0.))
       &&row.section.windows(2).all(|s|s[1][0]-s[0][0]>=0.2))
      &&rows.windows(2).all(|r|length(sub2(r[1].point,r[0].point))>=0.005)
      &&rows.iter().flat_map(|r|&r.section).any(|s|s[1].abs()>0.01)
}
fn oriented(points:&[V],mut f:[usize;3],eps:f64)->Result<[usize;3]>{
    let a=orient(xy(points[f[0]]),xy(points[f[1]]),xy(points[f[2]]));
    if a.abs()<=eps||!a.is_finite(){return Err(invalid("Shoulder has a degenerate projected triangle"))}
    if a<0.{f.swap(1,2);}Ok(f)
}
fn adjacency(tris:&[[usize;3]])->BTreeMap<(usize,usize),Vec<usize>>{
    let mut a=BTreeMap::<_,Vec<_>>::new();for(i,f)in tris.iter().enumerate(){for j in 0..3{a.entry(edge(f[j],f[(j+1)%3])).or_default().push(i)}}a
}
fn add_point(points:&[V],tris:&mut Vec<[usize;3]>,id:usize,eps:f64)->Result<()>{
    let p=xy(points[id]);let adj=adjacency(tris);
    // Split at an existing interior edge only if exactly on it. The
    // authored patch vertices never lie on the original cap perimeter.
    if let Some((&(u,v),faces))=adj.iter().find(|((a,b),_)|{let q=xy(points[*a]);let r=xy(points[*b]);point_seg(p,q,r)<=1e-8}){
        if faces.len()!=2{return Err(invalid("Shoulder knot touches the cap perimeter"))}
        let mut sorted=faces.clone();sorted.sort_unstable_by(|a,b|b.cmp(a));
        for i in sorted{let f=tris.swap_remove(i);let w=*f.iter().find(|&&n|n!=u&&n!=v).unwrap();tris.push(oriented(points,[u,id,w],eps)?);tris.push(oriented(points,[id,v,w],eps)?);}
        return Ok(())
    }
    let idx=tris.iter().position(|f|(0..3).all(|j|orient(xy(points[f[j]]),xy(points[f[(j+1)%3]]),p)>eps)).ok_or_else(||invalid("Shoulder section cannot be safely inserted in surviving convex cap"))?;
    let [a,b,c]=tris.swap_remove(idx);for f in [[a,b,id],[b,c,id],[c,a,id]]{tris.push(oriented(points,f,eps)?)}Ok(())
}
fn recover(points:&[V],tris:&mut Vec<[usize;3]>,target:(usize,usize),locked:&BTreeSet<(usize,usize)>,eps:f64)->Result<()>{
    let (u,v)=target;let a=xy(points[u]);let b=xy(points[v]);
    // Bounded constrained flip. Every successful flip removes a strict
    // crossing of the requested straight edge, so progress is monotonic.
    for _ in 0..8192{
        let adj=adjacency(tris);if adj.contains_key(&target){return Ok(())}
        let mut chosen=None;
        for (&(x,y),fs) in &adj{
            if locked.contains(&(x,y))||fs.len()!=2||!crossed(a,b,xy(points[x]),xy(points[y]),eps){continue}
            let c=*tris[fs[0]].iter().find(|&&i|i!=x&&i!=y).unwrap();let d=*tris[fs[1]].iter().find(|&&i|i!=x&&i!=y).unwrap();
            if c==d||adj.contains_key(&edge(c,d))||!crossed(xy(points[x]),xy(points[y]),xy(points[c]),xy(points[d]),eps)||crossed(a,b,xy(points[c]),xy(points[d]),eps){continue}
            chosen=Some((fs[0],fs[1],x,y,c,d));break
        }
        let Some((i,j,x,y,c,d))=chosen else{return recover_cavity(points,tris,target,locked,eps)};
        tris[i]=oriented(points,[c,d,x],eps)?;tris[j]=oriented(points,[d,c,y],eps)?;
    }
    Err(invalid("Shoulder crease triangulation exceeds operation bound"))
}
// If a strictly monotonic flip is unavailable, recover the segment by
// retriangulating the two simple polygonal sides of the straight crossed
// triangle strip. Locked crease edges are never removed. This is a bounded
// planar constrained triangulation, not a solid Boolean.
fn recover_cavity(points:&[V],tris:&mut Vec<[usize;3]>,target:(usize,usize),locked:&BTreeSet<(usize,usize)>,eps:f64)->Result<()>{
    let (u,v)=target;let a=xy(points[u]);let b=xy(points[v]);let adj=adjacency(tris);let mut remove=BTreeSet::new();
    for (&(x,y),fs) in &adj{if crossed(a,b,xy(points[x]),xy(points[y]),eps){if locked.contains(&(x,y))||fs.len()!=2{return Err(invalid("Shoulder crease crosses a protected boundary"))}remove.extend(fs.iter().copied());}}
    if remove.is_empty(){return Err(invalid("Shoulder crease has no recoverable triangle corridor"))}
    let mut boundary=BTreeMap::<usize,Vec<usize>>::new();
    for (&(x,y),fs)in &adj{
        let n=fs.iter().filter(|f|remove.contains(f)).count();
        if n==1{boundary.entry(x).or_default().push(y);boundary.entry(y).or_default().push(x);}
        else if n==2&&locked.contains(&(x,y)){return Err(invalid("Shoulder crease would discard another protected segment"))}
    }
    if boundary.values().any(|n|n.len()!=2)||!boundary.contains_key(&u)||!boundary.contains_key(&v){return Err(invalid("Shoulder crease corridor boundary is not a single disk"))}
    let mut ring=vec![u];let mut prev=u;let mut curr=boundary[&u][0];
    while curr!=u{
        if ring.contains(&curr)||ring.len()>boundary.len(){return Err(invalid("Shoulder crease corridor has a repeated vertex"))}
        ring.push(curr);let next=*boundary[&curr].iter().find(|&&x|x!=prev).ok_or_else(||invalid("Broken shoulder corridor"))?;prev=curr;curr=next;
    }
    if ring.len()!=boundary.len(){return Err(invalid("Shoulder crease corridor has disconnected loops"))}
    // Every removed triangle vertex must be on the corridor boundary; a
    // straight segment cannot enclose an unrelated interior graph vertex.
    if remove.iter().flat_map(|&i|tris[i]).any(|id|!boundary.contains_key(&id)){return Err(invalid("Shoulder corridor contains an unrelated internal vertex"))}
    let mid=ring.iter().position(|&id|id==v).ok_or_else(||invalid("Shoulder corridor lacks target endpoint"))?;
    let left=ring[..=mid].to_vec();let mut right=ring[mid..].to_vec();right.push(u);
    let mut replacement=vec![];
    for mut side in [left,right]{
        if side.len()<3{return Err(invalid("Shoulder crease corridor is degenerate"))}
        let mut p=side.iter().map(|&id|xy(points[id])).collect::<Vec<_>>();
        let area=(0..p.len()).map(|i|orient(p[0],p[i],p[(i+1)%p.len()])).sum::<f64>();
        if area<0.{side.reverse();p.reverse();}
        let indices=crate::procedural_geometry::triangulate(&p).map_err(|_|invalid("Shoulder crease corridor cannot be safely triangulated"))?;
        for f in indices{replacement.push(oriented(points,f.map(|i|side[i]),eps)?);}
    }
    let mut next=tris.iter().enumerate().filter(|(i,_)|!remove.contains(i)).map(|(_,f)|*f).collect::<Vec<_>>();next.extend(replacement);
    if !adjacency(&next).contains_key(&target){return Err(invalid("Shoulder crease failed to recover exact edge"))}
    *tris=next;Ok(())
}
impl Mesh{
    pub(super) fn shoulder(&mut self,steps:&[&Step],planes:&[Plane],span:f64)->Result<()>{
        if steps.is_empty()||steps.len()>3{return Err(invalid("One to three disjoint authored shoulder patches required"))}
        let(lo,hi)=bounds(&self.points);let front=hi[2];let thickness=hi[2]-lo[2];let eps=span*span*1e-12;
        let cap:Vec<_>=self.faces.iter().filter(|f|f.region==Region::Front).cloned().collect();
        if cap.is_empty()||cap.iter().any(|f|f.group!=cap[0].group||f.p.iter().any(|&i|(self.points[i][2]-front).abs()>span*1e-7)){return Err(invalid("Fracture Shoulder requires one surviving planar +Z convex front cap"))}
        let base_group=cap[0].group;let chart=planes.get(base_group).ok_or_else(||invalid("Missing cap chart"))?.chart.clone();
        let cap_tris=cap.iter().map(|f|f.p).collect::<Vec<_>>();let perimeter=adjacency(&cap_tris).into_iter().filter(|(_,fs)|fs.len()==1).map(|(e,_)|e).collect::<BTreeSet<_>>();
        // Discard the original disposable cap fan center. It is not an
        // authored cross-section vertex and could otherwise land inside a
        // facet cell and split its actual slope. Re-triangulate only the
        // unchanged convex boundary, keeping its shared original vertex IDs.
        let mut neighbors=BTreeMap::<usize,Vec<usize>>::new();for &(a,b) in &perimeter{neighbors.entry(a).or_default().push(b);neighbors.entry(b).or_default().push(a);}
        if neighbors.len()<3||neighbors.values().any(|v|v.len()!=2){return Err(invalid("Shoulder surviving cap has invalid boundary"))}
        let start=*neighbors.keys().next().unwrap();let mut ring=vec![start];let mut prev=start;let mut next=neighbors[&start][0];
        while next!=start{if ring.contains(&next)||ring.len()>=neighbors.len(){return Err(invalid("Shoulder cap boundary is not a disk"))}ring.push(next);let n=*neighbors[&next].iter().find(|&&x|x!=prev).unwrap();prev=next;next=n;}
        if ring.len()!=neighbors.len(){return Err(invalid("Shoulder cap boundary contains another loop"))}
        let mut poly=ring.iter().map(|&id|xy(self.points[id])).collect::<Vec<_>>();let area=(0..poly.len()).map(|i|orient(poly[0],poly[i],poly[(i+1)%poly.len()])).sum::<f64>();if area<0.{ring.reverse();poly.reverse();}
        let mut tris=crate::procedural_geometry::triangulate(&poly).map_err(|_|invalid("Shoulder cannot triangulate convex cap boundary"))?.into_iter().map(|t|t.map(|i|ring[i])).collect::<Vec<_>>();
        let mut heights=BTreeMap::new();let mut ids=BTreeSet::new();
        let mut constraints=BTreeSet::new();let mut cells=BTreeMap::<[usize;3],usize>::new();
        let mut next_group=planes.len();
        for step in steps{
        let Step::FractureShoulder{rows,smooth_seams,..}=step else{unreachable!()};
        let centers=rows.iter().map(|row|std::array::from_fn(|i|lo[i]+(row.point[i]+1.)*0.5*(hi[i]-lo[i]))).collect::<Vec<UV>>();
        let n=rows.len();let m=rows[0].section.len();let mut grid=vec![vec![0usize;m];n];
        let group_base=next_group;next_group+=m-1;let mut band_groups=vec![group_base;m-1];
        for j in 1..m-1{band_groups[j]=if smooth_seams.contains(&(j as u8)){band_groups[j-1]}else{group_base+j};}
        for (i,row) in rows.iter().enumerate(){
            let t=if i==0{sub2(centers[1],centers[0])}else if i+1==n{sub2(centers[n-1],centers[n-2])}else{sub2(centers[i+1],centers[i-1])};let l=length(t);
            if l<0.25{return Err(invalid("Shoulder path reverses or knot spacing is too short"))}
            let normal=[-t[1]/l,t[0]/l];
            for(j,section)in row.section.iter().enumerate(){
                let [offset,h]=*section;if h.abs()>0.4*thickness{return Err(invalid("Shoulder height exceeds 40% of solid thickness"))}
                let p=[centers[i][0]+offset*normal[0],centers[i][1]+offset*normal[1],front];
                // Explicit zero-height outer ring remains inside the surviving
                // cap, never cuts through the bevel or touches the back.
                if perimeter.iter().any(|&(a,b)|point_seg(xy(p),xy(self.points[a]),xy(self.points[b]))<0.2){return Err(invalid("Shoulder section must remain at least 0.2px inside cap perimeter"))}
                if ids.iter().any(|&id|length(sub2(xy(self.points[id]),xy(p)))<0.05){return Err(invalid("Shoulder section vertices overlap"))}
                let id=self.points.len();self.points.push(p);ids.insert(id);grid[i][j]=id;heights.insert(id,h);
                add_point(&self.points,&mut tris,id,eps)?;
            }
        }
        // The row-coordinate orientation is positive through tangent then
        // left normal. Every grid triangle must have the same positive XY
        // orientation. Explicit strip edges recover every narrow bevel face.
        for i in 0..n-1{for j in 0..m-1{
            let [a,b,c,d]=[grid[i][j],grid[i+1][j],grid[i+1][j+1],grid[i][j+1]];
            for t in [[a,b,c],[a,c,d]]{
                if orient(xy(self.points[t[0]]),xy(self.points[t[1]]),xy(self.points[t[2]]))<=eps{return Err(invalid("Shoulder rows cross or fold in XY; narrow sections or soften path turn"))}
                for k in 0..3{constraints.insert(edge(t[k],t[(k+1)%3]));}let mut key=t;key.sort_unstable();if cells.insert(key,band_groups[j]).is_some(){return Err(invalid("Shoulder patch cells overlap"))}
            }
        }}
        }
        let all=constraints.iter().copied().collect::<Vec<_>>();
        // Detect any projected crossing or a vertex lying on a foreign
        // edge before constraint recovery, including actual f32 payload.
        let payload=self.points.iter().map(|p|p.map(|x|f64::from(x as f32))).collect::<Vec<_>>();
        for(i,&(a,b))in all.iter().enumerate(){
            for &(c,d) in &all[i+1..]{if [a,b].contains(&c)||[a,b].contains(&d){continue}if crossed(xy(payload[a]),xy(payload[b]),xy(payload[c]),xy(payload[d]),eps){return Err(invalid("Shoulder strip self-intersects"))}}
            if ids.iter().any(|&v|v!=a&&v!=b&&point_seg(xy(payload[v]),xy(payload[a]),xy(payload[b]))<span*1e-8){return Err(invalid("Shoulder crease touches a foreign row vertex"))}
        }
        let mut locked=perimeter.clone();
        for e in all{recover(&self.points,&mut tris,e,&locked,eps)?;locked.insert(e);}
        let found=tris.iter().filter(|f|{let mut k=**f;k.sort_unstable();cells.contains_key(&k)}).count();
        if found!=cells.len(){return Err(invalid("Shoulder explicit facet cell missing after triangulation"))}
        if tris.len()+self.faces.len()-cap.len()>MAX_FACES{return Err(invalid("Shoulder exceeds 8192 triangle budget"))}
        for (&id,&h) in &heights{self.points[id][2]+=h}
        // Solid remains a piecewise planar height graph over original XY.
        // Check strict lower-plane clearance on every actual f32 cap vertex.
        let mut rendered=Vec::new();
        // Explicit selectable normal seams. Adjacent bands remain distinct
        // by default, or share the same actual smoothing group across a
        // chosen internal column. Physical bevel geometry is unchanged.
        for f in tris{
            let p=f.map(|i|self.points[i].map(|x|f64::from(x as f32)));
            if orient(xy(p[0]),xy(p[1]),xy(p[2]))<=eps{return Err(invalid("Shoulder actual f32 facet folds"))}
            for q in p{for plane in planes.iter().filter(|p|p.n[2]< -1e-6){
                let lower=(plane.h-plane.n[0]*q[0]-plane.n[1]*q[1])/plane.n[2];if q[2]<=lower+span*1e-7{return Err(invalid("Shoulder violates lower hull clearance"))}
            }}
            let mut key=f;key.sort_unstable();let group=cells.get(&key).copied().unwrap_or(base_group);
            let uv=f.map(|i|chart.at([self.points[i][0],self.points[i][1],front]));
            // Separate smoothing group per actual authored cross-section
            // band: continuous along longitudinal curve, hard between the
            // real adjacent facets. No normal or color mask.
            rendered.push(Face{p:f,uv,group,region:Region::Front});
        }
        self.faces.retain(|f|f.region!=Region::Front);self.faces.extend(rendered);
        // Original disposable cap fan center is unused after conforming
        // retriangulation. Remove unused evaluation vertices only (source
        // identity stays intact); all corner streams and welded IDs follow.
        let mut used=vec![false;self.points.len()];for f in &self.faces{for &i in &f.p{used[i]=true;}}
        let mut map=vec![usize::MAX;self.points.len()];let mut points=Vec::new();
        for (i,p) in self.points.drain(..).enumerate(){if used[i]{map[i]=points.len();points.push(p);}}
        self.points=points;for f in &mut self.faces{f.p=f.p.map(|i|map[i]);}
        Ok(())
    }
}
