//! Bounded branchable local stone groove. Evaluates actual radial geometry on
//! an already certified convex hull, not a texture or arbitrary mesh Boolean.
use super::*;
pub const FEATURE:&str="stone-fissure-groove.v1";
type P=[f64;2];
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct GrooveKnot{pub point:P,pub width:f64,pub depth:f64}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct GroovePath{pub knots:Vec<GrooveKnot>}
impl GrooveKnot{pub fn new(point:P,width:f64,depth:f64)->Self{Self{point,width,depth}}}
impl GroovePath{pub fn default_path()->Self{Self{knots:vec![GrooveKnot::new([-0.7,-0.5],10.,2.5),GrooveKnot::new([-0.28,-0.2],12.,5.),GrooveKnot::new([0.05,-0.32],8.,4.),GrooveKnot::new([0.5,0.1],6.,1.5)]}}}
pub(super) fn valid(paths:&[GroovePath],seed:u32,irregularity:f64,profile:f64)->bool{
    !paths.is_empty()&&paths.len()<=4&&paths.iter().map(|p|p.knots.len()).sum::<usize>()<=32&&seed<=65534&&(0. ..=1.).contains(&irregularity)&&(0.5..=2.5).contains(&profile)
      &&paths.iter().all(|p|(2..=12).contains(&p.knots.len())&&p.knots.iter().all(|k|k.point.iter().all(|x|(-1. ..=1.).contains(x))&&(2. ..=100.).contains(&k.width)&&(0.1..=100.).contains(&k.depth))
      &&p.knots.windows(2).all(|k|(k[0].point[0]-k[1].point[0]).hypot(k[0].point[1]-k[1].point[1])>=0.005))
}
#[derive(Clone,Copy)]struct Segment{a:P,b:P,width:[f64;2],depth:[f64;2],path:usize}
fn dot2(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]}
fn sub2(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1]]}
fn cross2(a:P,b:P,c:P)->f64{let a1=sub2(b,a);let b1=sub2(c,a);a1[0]*b1[1]-a1[1]*b1[0]}
fn nearest(p:P,a:P,b:P)->(f64,f64){let e=sub2(b,a);let t=(dot2(sub2(p,a),e)/dot2(e,e).max(1e-20)).clamp(0.,1.);((p[0]-a[0]-e[0]*t).hypot(p[1]-a[1]-e[1]*t),t)}
fn inside(p:P,t:[P;3])->bool{let s=cross2(t[0],t[1],t[2]);s.abs()>1e-10&&(0..3).all(|i|cross2(t[i],t[(i+1)%3],p)*s>=-1e-10)}
fn intersects(a:P,b:P,c:P,d:P)->bool{
    let o=[cross2(a,b,c),cross2(a,b,d),cross2(c,d,a),cross2(c,d,b)];
    o[0]*o[1]<=1e-14&&o[2]*o[3]<=1e-14&&(0..2).all(|i|a[i].min(b[i])<=c[i].max(d[i])+1e-9&&c[i].min(d[i])<=a[i].max(b[i])+1e-9)
}
fn tri_dist(t:[P;3],s:&Segment)->f64{
    if inside(s.a,t)||inside(s.b,t)||(0..3).any(|i|intersects(t[i],t[(i+1)%3],s.a,s.b)){return 0.}
    let mut d=f64::INFINITY;for i in 0..3{d=d.min(nearest(t[i],s.a,s.b).0).min(nearest(s.a,t[i],t[(i+1)%3]).0).min(nearest(s.b,t[i],t[(i+1)%3]).0);}d
}
fn edge(a:usize,b:usize)->(usize,usize){(a.min(b),a.max(b))}
fn mix(a:UV,b:UV)->UV{[(a[0]+b[0])*0.5,(a[1]+b[1])*0.5]}
fn smooth(x:f64)->f64{let x=x.clamp(0.,1.);x*x*(3.-2.*x)}
impl Mesh{
    fn groove_marks(&self,segments:&[Segment],front:f64,thickness:f64,coarse:bool)->BTreeSet<(usize,usize)>{
        let mut marks=BTreeSet::new();for f in &self.faces{
            let p=f.p.map(|i|self.points[i]);if p.iter().all(|p|p[2]<front-thickness*0.35){continue}
            let xy=p.map(|v|[v[0],v[1]]);let mut target=f64::INFINITY;
            for s in segments{
                // Exact segment-to-projected-triangle distance handles narrow
                // crossing paths even when no original vertex is in the groove.
                let w=s.width[0].min(s.width[1]);let limit=w*if coarse{0.82}else{0.42};
                if tri_dist(xy,s)<=s.width[0].max(s.width[1])*0.5+limit*0.6{target=target.min(limit);}
            }
            if !target.is_finite(){continue}
            // One deterministic longest edge per candidate; splitting is
            // propagated through every incident face, not only front faces.
            let (pair,length)=(0..3).map(|i|{let j=(i+1)%3;(edge(f.p[i],f.p[j]),len(sub(p[i],p[j])))})
                .max_by(|a,b|a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))).unwrap();
            if length>target{marks.insert(pair);}
        }marks
    }
    fn split_groove_edges(&mut self,marks:&BTreeSet<(usize,usize)>)->Result<()>{
        // Each manifold edge adds two triangles globally. No T-junctions.
        if self.faces.len().saturating_add(marks.len().saturating_mul(2))>MAX_FACES{return Err(invalid("Fissure local detail exceeds 8192 triangle budget; widen groove or shorten paths"))}
        let mut mid=BTreeMap::new();for &(a,b) in marks{let i=self.points.len();self.points.push(mul(add(self.points[a],self.points[b]),0.5));mid.insert((a,b),i);}
        let mut out=Vec::new();for f in self.faces.drain(..){
            let mut p=f.p;let mut u=f.uv;let mut e=std::array::from_fn::<_,3,_>(|i|mid.get(&edge(p[i],p[(i+1)%3])).copied());let n=e.iter().filter(|v|v.is_some()).count();
            if n==0{out.push(f);continue}
            let mut push=|p,uv|out.push(Face{p,uv,group:f.group,region:f.region});
            if n==3{let[a,b,c]=p;let[x,y,z]=u;let[ab,bc,ca]=e.map(Option::unwrap);let[xy,yz,zx]=[mix(x,y),mix(y,z),mix(z,x)];push([a,ab,ca],[x,xy,zx]);push([ab,b,bc],[xy,y,yz]);push([ca,bc,c],[zx,yz,z]);push([ab,bc,ca],[xy,yz,zx]);continue}
            while if n==1{e[0].is_none()}else{e[0].is_none()||e[1].is_none()}{p.rotate_left(1);u.rotate_left(1);e.rotate_left(1)}
            let[a,b,c]=p;let[x,y,z]=u;let ab=e[0].unwrap();let xy=mix(x,y);
            if n==1{push([a,ab,c],[x,xy,z]);push([ab,b,c],[xy,y,z]);}else{let bc=e[1].unwrap();let yz=mix(y,z);push([a,ab,c],[x,xy,z]);push([ab,bc,c],[xy,yz,z]);push([ab,b,bc],[xy,y,yz]);}
        }self.faces=out;Ok(())
    }
    pub(super) fn fissure(&mut self,step:&Step,center:V,span:f64,coarse:bool)->Result<()>{
        let Step::FissureGroove{paths,seed,irregularity,profile,..}=step else{unreachable!()};
        let(lo,hi)=bounds(&self.points);let thickness=hi[2]-lo[2];let point=|p:P|std::array::from_fn(|i|lo[i]+(p[i]+1.)*0.5*(hi[i]-lo[i]));
        let segments=paths.iter().enumerate().flat_map(|(i,p)|p.knots.windows(2).map(move|k|Segment{a:point(k[0].point),b:point(k[1].point),width:[k[0].width,k[1].width],depth:[k[0].depth,k[1].depth],path:i})).collect::<Vec<_>>();
        if segments.iter().any(|s|(s.a[0]-s.b[0]).hypot(s.a[1]-s.b[1])<0.25){return Err(invalid("Fissure knots must have at least 0.25 px local separation"))}
        let max_depth=segments.iter().flat_map(|s|s.depth).fold(0.,f64::max);
        let radius=self.points.iter().map(|p|len(sub(*p,center))).fold(f64::INFINITY,f64::min);
        // Plane support distance is the real minimum radius, not the
        // distance to an arbitrary coarse triangle vertex or face centroid.
        let support=self.faces.iter().map(|f|{let[a,b,c]=f.p.map(|i|self.points[i]);let n=cross(sub(b,a),sub(c,a));dot(n,sub(a,center))/len(n)}).fold(f64::INFINITY,f64::min);
        if max_depth>radius.min(support)*0.4||support<=0.{return Err(invalid("Fissure depth exceeds 40% of shortest safe interior radius"))}
        let start=self.faces.len();for _ in 0..32{let marks=self.groove_marks(&segments,hi[2],thickness,coarse);if marks.is_empty(){break}self.split_groove_edges(&marks)?;}
        if !self.groove_marks(&segments,hi[2],thickness,coarse).is_empty(){return Err(invalid("Fissure groove did not converge within bounded local detail; widen groove"))}
        let field=crate::object_field::Field{seed:*seed,frequency:7.,..Default::default()};field.validate()?;
        let old=self.points.clone();let mut witnesses=vec![0usize;paths.len()];let mut peaks=vec![0f64;paths.len()];
        for p in &mut self.points{
            let d=sub(*p,center);let l=len(d);let front=smooth(1.-(hi[2]-p[2])/(thickness*0.35));if front==0.{continue}
            let q=[p[0],p[1]];let noise=field.value(d.map(|x|(x/(span*0.5))as f32)) as f64;
            let mut depth=0f64;
            for s in &segments{let(dist,t)=nearest(q,s.a,s.b);let width=s.width[0]+(s.width[1]-s.width[0])*t;let z=s.depth[0]+(s.depth[1]-s.depth[0])*t;
                let ratio=(dist/(width*0.5)).clamp(0.,1.);let a=(1.-ratio).powf(*profile)*smooth((1.-ratio)*4.);
                // Smoothly taper at support; deterministic depth variation
                // is bounded below the authored depth. Branches combine by
                // max rather than summing depth at their intersection.
                let h=z*a*front*(1.-*irregularity*0.35*(1.-noise));
                if h>z*0.03{witnesses[s.path]+=1}peaks[s.path]=peaks[s.path].max(h/z);depth=depth.max(h);
            }
            *p=add(center,mul(d,1.-depth/l));
        }
        if witnesses.iter().any(|&n|n<3)||peaks.iter().any(|v|*v<if coarse{0.12}else{0.25}){return Err(invalid("Each fissure path must intersect the surviving front and have sampled actual groove depth; widen or move it"))}
        // New Fissure only: an actual steep fracture wall can turn past an
        // old plane's XY tangent without a fold, while the radial cone still
        // has a unique positive intersection. Certify the stronger relevant
        // invariant, not a stale projected-dot heuristic. The older Surface
        // Deform validator stays unchanged. Each source triangle subtends a
        // disjoint oriented cone of the convex hull; positive radial scaling
        // preserves its entire cone. Bound f32 rounding by the multilinear
        // determinant expansion, so the continuous rounding homotopy cannot
        // invert any cone. Together with the manifold certificate, degree-one
        // radial projection stays one-to-one (no global crossing/holes).
        for f in &self.faces{
            let q=f.p.map(|i|sub(self.points[i],center));let src=f.p.map(|i|sub(old[i],center));
            let r=f.p.map(|i|sub(self.points[i].map(|v|v as f32).map(f64::from),center));
            let scale=std::array::from_fn::<_,3,_>(|i|dot(q[i],src[i])/dot(src[i],src[i]));
            if scale.iter().any(|v|!v.is_finite()||*v<0.59||*v>1.000001)||(0..3).any(|i|len(sub(q[i],mul(src[i],scale[i])))>span*1e-9){return Err(invalid("Fissure left its certified positive radial cone"))}
            let det=dot(q[0],cross(q[1],q[2]));let expected=dot(src[0],cross(src[1],src[2]))*scale[0]*scale[1]*scale[2];
            let a=q.map(len);let e=std::array::from_fn::<_,3,_>(|i|len(sub(r[i],q[i])));
            let bound=e[0]*a[1]*a[2]+a[0]*e[1]*a[2]+a[0]*a[1]*e[2]+e[0]*e[1]*a[2]+e[0]*a[1]*e[2]+a[0]*e[1]*e[2]+e[0]*e[1]*e[2];
            if !det.is_finite()||expected<=0.||det<=bound*4.+1e-14||(det-expected).abs()>det*1e-8||dot(r[0],cross(r[1],r[2]))<det-bound*1.01-det*1e-12{return Err(invalid("Fissure could invert a real f32 radial facet; widen groove or reduce depth"))}
        }
        crate::profile_capture::count(if coarse{"3D fissure motion added faces"}else{"3D fissure final added faces"},(self.faces.len()-start)as u64);
        Ok(())
    }
}

// Directional facet: true height on the certified planar front cap. Unlike
// radial relief it preserves local XY, admits both signed incision and rise,
// and gives an explicit artist cross-section with asymmetric planar slopes.
pub(super) fn valid_facet(paths:&[GroovePath],section:&[[f64;2]],taper:f64)->bool{
    valid(paths,0,0.,1.)&&(3..=9).contains(&section.len())&&section.first()==Some(&[-1.,0.])&&section.last()==Some(&[1.,0.])
        &&section.iter().all(|p|(-1. ..=1.).contains(&p[0])&&(-1. ..=1.).contains(&p[1]))
        &&section.windows(2).all(|p|p[1][0]-p[0][0]>=0.08)
        &&section.iter().any(|p|p[1].abs()>=0.1)&&(0.05..=1.).contains(&taper)
}
fn cross_section(section:&[[f64;2]],x:f64)->f64{
    if x<=-1.||x>=1.{return 0.}
    for e in section.windows(2){if x<=e[1][0]{let t=(x-e[0][0])/(e[1][0]-e[0][0]);return e[0][1]+(e[1][1]-e[0][1])*t}}
    0.
}
struct FacetSegment{segment:Segment,start:f64,length:f64}
struct FacetPath{segments:Vec<FacetSegment>,length:f64}
impl Mesh{
    fn facet_marks(&self,paths:&[FacetPath],coarse:bool)->BTreeSet<(usize,usize)>{
        let mut marks=BTreeSet::new();
        for f in self.faces.iter().filter(|f|f.region==Region::Front){
            let p=f.p.map(|i|self.points[i]);let xy=p.map(|v|[v[0],v[1]]);
            let mut target=f64::INFINITY;
            for s in paths.iter().flat_map(|p|&p.segments).map(|s|&s.segment){
                let limit=s.width[0].min(s.width[1])*if coarse{0.34}else{0.16};
                if tri_dist(xy,s)<=s.width[0].max(s.width[1])*0.5+limit{target=target.min(limit)}
            }
            if !target.is_finite(){continue}
            let (pair,length)=(0..3).map(|i|{let j=(i+1)%3;(edge(f.p[i],f.p[j]),len(sub(p[i],p[j])))})
                .max_by(|a,b|a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))).unwrap();
            if length>target{marks.insert(pair);}
        }
        marks
    }
    pub(super) fn directional_facet(&mut self,step:&Step,planes:&[Plane],span:f64,coarse:bool)->Result<()>{
        let Step::DirectionalFacet{paths,section,taper,..}=step else{unreachable!()};
        let(lo,hi)=bounds(&self.points);let thickness=hi[2]-lo[2];let front=hi[2];
        if thickness<=1e-3{return Err(invalid("Directional Facet requires a thick planar-front solid"))}
        let cap=self.faces.iter().filter(|f|f.region==Region::Front).collect::<Vec<_>>();
        if cap.is_empty()||cap.iter().flat_map(|f|f.p).any(|i|(self.points[i][2]-front).abs()>span*1e-7){return Err(invalid("Directional Facet requires a surviving certified planar +Z front cap"))}
        // Original convex cap boundary is fixed exactly. The rest of the
        // convex solid is untouched, including all cut/chamfer faces. Shared
        // split edge IDs propagate to incident side faces before displacement.
        let mut edges=BTreeMap::<(usize,usize),usize>::new();
        for f in &cap{for i in 0..3{*edges.entry(edge(f.p[i],f.p[(i+1)%3])).or_default()+=1}}
        let border=edges.into_iter().filter(|(_,n)|*n==1).map(|((a,b),_)|[[self.points[a][0],self.points[a][1]],[self.points[b][0],self.points[b][1]]]).collect::<Vec<_>>();
        if border.len()<3{return Err(invalid("Directional Facet cap boundary is missing"))}
        let point=|p:P|std::array::from_fn(|i|lo[i]+(p[i]+1.)*0.5*(hi[i]-lo[i]));
        let mut authored=vec![];
        for (i,p) in paths.iter().enumerate(){
            let mut segments=vec![];let mut distance=0.;
            for k in p.knots.windows(2){
                let a=point(k[0].point);let b=point(k[1].point);let length=(a[0]-b[0]).hypot(a[1]-b[1]);
                if length<0.25{return Err(invalid("Facet path knots must be at least 0.25 local px apart"))}
                segments.push(FacetSegment{segment:Segment{a,b,width:[k[0].width,k[1].width],depth:[k[0].depth,k[1].depth],path:i},start:distance,length});distance+=length;
            }
            // Avoid ambiguous self-overlapping/reversing stroke direction.
            for e in segments.windows(2){let a=sub2(e[0].segment.b,e[0].segment.a);let b=sub2(e[1].segment.b,e[1].segment.a);if dot2(a,b)< -0.25*e[0].length*e[1].length{return Err(invalid("Facet paths cannot double back sharply"))}}
            authored.push(FacetPath{segments,length:distance});
        }
        let max_depth=paths.iter().flat_map(|p|&p.knots).map(|k|k.depth).fold(0.,f64::max);
        if max_depth>thickness*0.4{return Err(invalid("Directional Facet rise/depth exceeds 40% of solid thickness"))}
        let start=self.faces.len();
        for _ in 0..32{let marks=self.facet_marks(&authored,coarse);if marks.is_empty(){break}self.split_groove_edges(&marks)?}
        if !self.facet_marks(&authored,coarse).is_empty(){return Err(invalid("Directional Facet detail exceeds bounded refinement; widen or shorten paths"))}
        let ids=self.faces.iter().filter(|f|f.region==Region::Front).flat_map(|f|f.p).collect::<BTreeSet<_>>();
        let old=self.points.clone();let mut witnesses=vec![0;authored.len()];
        for i in ids{
            let p=self.points[i];let xy=[p[0],p[1]];
            let border_distance=border.iter().map(|b|nearest(xy,b[0],b[1]).0).fold(f64::INFINITY,f64::min);
            // Exact zero at the cap boundary, preserving welds and silhouette
            // seam. Interior z-only heights preserve the cap's XY projection.
            if border_distance<=span*1e-7{continue}
            let mut delta=0.;
            for (pi,path) in authored.iter().enumerate(){
                let (s,dist,t)=path.segments.iter().map(|s|{let(d,t)=nearest(xy,s.segment.a,s.segment.b);(s,d,t)}).min_by(|a,b|a.1.total_cmp(&b.1)).unwrap();
                let cell=&s.segment;let w=cell.width[0]+(cell.width[1]-cell.width[0])*t;
                if dist>=w*0.5{continue}
                let sign=cross2(cell.a,cell.b,xy).signum();let lateral=sign*dist/(w*0.5);
                let height=cell.depth[0]+(cell.depth[1]-cell.depth[0])*t;
                let along=s.start+s.length*t;
                let end_fade=smooth(along/(w* *taper)).min(smooth((path.length-along)/(w* *taper)));
                let border_fade=smooth(border_distance/(w*0.20).max(0.5));
                let h=height*cross_section(section,lateral)*end_fade*border_fade;
                if h.abs()>height*0.05{witnesses[pi]+=1;}
                delta+=h;
            }
            // Multiple grooves/ledges may overlap; capped sum is continuous
            // and does not create uncontrolled height amplification.
            self.points[i][2]+=delta.clamp(-max_depth,max_depth);
        }
        if witnesses.iter().any(|n|*n<3){return Err(invalid("Facet path missed the surviving cap or was undersampled; move or widen it"))}
        // Global self-intersection certificate: original cap is a convex
        // polygon with a triangulation and unchanged XY. Remaining upper
        // convex-hull facets project outside its interior; lower hull is a
        // convex piecewise plane z lower bound. At every cap vertex maintain
        // strict separation above each lower plane. By affine interpolation
        // this also holds throughout each triangle. Validate actual f32
        // output and positive oriented projected area, not just f64 intent.
        for f in self.faces.iter().filter(|f|f.region==Region::Front){
            let q=f.p.map(|i|self.points[i].map(|x|x as f32).map(f64::from));
            let a=f.p.map(|i|old[i].map(|x|x as f32).map(f64::from));
            let before=cross(sub(a[1],a[0]),sub(a[2],a[0]))[2];
            let after=cross(sub(q[1],q[0]),sub(q[2],q[0]))[2];
            if !after.is_finite()||before<=0.||after!=before||(0..3).any(|i|q[i][0]!=a[i][0]||q[i][1]!=a[i][1]){
                return Err(invalid("Directional Facet would invert projected cap triangles"))
            }
            for p in q{
                for plane in planes.iter().filter(|p|p.n[2]< -1e-6){
                    let lower=(plane.h-plane.n[0]*p[0]-plane.n[1]*p[1])/plane.n[2];
                    if p[2]<lower+span*1e-7{return Err(invalid("Directional Facet violates lower hull clearance; reduce depth or inset the stroke"))}
                }
            }
        }
        crate::profile_capture::count(if coarse{"3D directional facet motion added faces"}else{"3D directional facet final added faces"},(self.faces.len()-start)as u64);
        Ok(())
    }
}

// Interior cap incision: independent geometric certificate, not a relaxation
// of the radial determinant test. A convex surviving +Z cap has a simple XY
// triangulation, which is retained exactly; only interior heights may change.
impl Mesh{
    fn planar_fissure_marks(&self,segments:&[Segment],coarse:bool)->BTreeSet<(usize,usize)>{
        let mut marks=BTreeSet::new();
        for f in self.faces.iter().filter(|f|f.region==Region::Front){
            let p=f.p.map(|i|self.points[i]);let xy=p.map(|v|[v[0],v[1]]);
            let mut target=f64::INFINITY;
            for s in segments{
                let w=s.width[0].min(s.width[1]);let limit=w*if coarse{0.45}else{0.24};
                // Extra margin covers the bounded seeded width perturbation.
                if tri_dist(xy,s)<=s.width[0].max(s.width[1])*0.56+limit{
                    target=target.min(limit);
                }
            }
            if !target.is_finite(){continue}
            let (pair,length)=(0..3).map(|i|{let j=(i+1)%3;(edge(f.p[i],f.p[j]),len(sub(p[i],p[j])))})
                .max_by(|a,b|a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))).unwrap();
            if length>target{marks.insert(pair);}
        }
        marks
    }
    /// Interior diagonal optimization on the native local cap only. A
    /// centroid fan over short curved/beveled boundary facets contains
    /// extreme projected slivers; longest-edge bisection alone preserves
    /// them. Flip shared diagonals only inside a convex quadrilateral,
    /// retaining border edges, actual vertices, UV chart and orientation.
    fn improve_planar_cap(&mut self)->Result<()>{
        let xy=|v:V|[f64::from(v[0] as f32),f64::from(v[1] as f32)];
        let points=self.points.iter().copied().map(xy).collect::<Vec<_>>();
        let quality=|p:[usize;3]|{
            let[a,b,c]=p.map(|i|points[i]);let area=cross2(a,b,c);
            let e=[sub2(b,a),sub2(c,b),sub2(a,c)];
            area/e.iter().map(|&v|dot2(v,v)).sum::<f64>().max(1e-20)
        };
        let mut uv=BTreeMap::<usize,UV>::new();
        for f in self.faces.iter().filter(|f|f.region==Region::Front){
            for i in 0..3{if let Some(prior)=uv.insert(f.p[i],f.uv[i]){
                if (0..2).any(|k|(prior[k]-f.uv[i][k]).abs()>1e-5){return Err(invalid("Planar Fissure cannot optimize a split front UV chart"))}
            }}
        }
        for _ in 0..24{
            let mut edges=BTreeMap::<(usize,usize),Vec<(usize,usize)>>::new();
            for (fi,f) in self.faces.iter().enumerate().filter(|(_,f)|f.region==Region::Front){
                for j in 0..3{edges.entry(edge(f.p[j],f.p[(j+1)%3])).or_default().push((fi,j));}
            }
            let mut touched=BTreeSet::new();let mut flips=0;
            for ((a,b),adj) in &edges{
                if adj.len()!=2{continue}
                let[(i,j),(k,l)]=[adj[0],adj[1]];
                if touched.contains(&i)||touched.contains(&k){continue}
                let f=&self.faces[i];let g=&self.faces[k];
                if f.group!=g.group{continue}
                // f=(u,v,c), g=(v,u,d) in outward winding.
                let [u,v,c]=[f.p[j],f.p[(j+1)%3],f.p[(j+2)%3]];
                let [vv,uu,d]=[g.p[l],g.p[(l+1)%3],g.p[(l+2)%3]];
                if u!=uu||v!=vv||c==d||edges.contains_key(&edge(c,d))||edge(u,v)!=(*a,*b){continue}
                let (p,q)=([c,u,d],[c,d,v]);
                let old=quality(f.p).min(quality(g.p));
                let new=quality(p).min(quality(q));
                // Strict projected-positive convex quad and improvement;
                // never trade a valid triangle for zero/negative area.
                if new<=0.||new<=old*1.00001+1e-10{continue}
                let group=f.group;
                self.faces[i]=Face{p,uv:p.map(|v|uv[&v]),group,region:Region::Front};
                self.faces[k]=Face{p:q,uv:q.map(|v|uv[&v]),group,region:Region::Front};
                touched.insert(i);touched.insert(k);flips+=1;
            }
            if flips==0{break}
        }
        Ok(())
    }
    pub(super) fn planar_fissure(&mut self,step:&Step,planes:&[Plane],span:f64,coarse:bool)->Result<()>{
        let Step::FissureGroove{paths,seed,irregularity,profile,..}=step else{unreachable!()};
        let(lo,hi)=bounds(&self.points);let front=hi[2];let thickness=front-lo[2];
        if thickness<=1e-3{return Err(invalid("Planar Fissure needs a thick closed solid"))}
        let cap=self.faces.iter().filter(|f|f.region==Region::Front).collect::<Vec<_>>();
        if cap.is_empty()||cap.iter().flat_map(|f|f.p).any(|i|(self.points[i][2]-front).abs()>span*1e-7){
            return Err(invalid("Planar Fissure requires a surviving certified planar +Z front cap"))
        }
        let mut edges=BTreeMap::<(usize,usize),usize>::new();
        for f in &cap{for i in 0..3{*edges.entry(edge(f.p[i],f.p[(i+1)%3])).or_default()+=1}}
        let border=edges.into_iter().filter(|(_,n)|*n==1)
            .map(|((a,b),_)|[[self.points[a][0],self.points[a][1]],[self.points[b][0],self.points[b][1]]]).collect::<Vec<_>>();
        if border.len()<3{return Err(invalid("Planar Fissure cap boundary is missing"))}
        let point=|p:P|std::array::from_fn(|i|lo[i]+(p[i]+1.)*0.5*(hi[i]-lo[i]));
        let segments=paths.iter().enumerate().flat_map(|(i,p)|p.knots.windows(2).map(move|k|Segment{
            a:point(k[0].point),b:point(k[1].point),width:[k[0].width,k[1].width],depth:[k[0].depth,k[1].depth],path:i})).collect::<Vec<_>>();
        if segments.iter().any(|s|(s.a[0]-s.b[0]).hypot(s.a[1]-s.b[1])<0.25){
            return Err(invalid("Planar Fissure knots must have at least 0.25 px local separation"))
        }
        let max_depth=segments.iter().flat_map(|s|s.depth).fold(0.,f64::max);
        if max_depth>thickness*0.4{return Err(invalid("Planar Fissure incision exceeds 40% of solid thickness"))}
        let start=self.faces.len();
        for _ in 0..32{
            let marks=self.planar_fissure_marks(&segments,coarse);
            if marks.is_empty(){break}
            self.split_groove_edges(&marks)?;
            self.improve_planar_cap()?;
        }
        if !self.planar_fissure_marks(&segments,coarse).is_empty(){
            return Err(invalid("Planar Fissure detail exceeds bounded local refinement; widen or shorten paths"))
        }
        let ids=self.faces.iter().filter(|f|f.region==Region::Front).flat_map(|f|f.p).collect::<BTreeSet<_>>();
        let side_ids=self.faces.iter().filter(|f|f.region!=Region::Front).flat_map(|f|f.p).collect::<BTreeSet<_>>();
        let old=self.points.clone();
        let field=crate::object_field::Field{seed:*seed,frequency:7.,..Default::default()};field.validate()?;
        let mut witnesses=vec![0usize;paths.len()];let mut peaks=vec![0f64;paths.len()];
        for i in ids{
            // Shared vertices on every cap/side edge remain exactly fixed,
            // even when the local refinement adds a new shared midpoint.
            if side_ids.contains(&i){continue}
            let p=old[i];let xy=[p[0],p[1]];
            let border_distance=border.iter().map(|b|nearest(xy,b[0],b[1]).0).fold(f64::INFINITY,f64::min);
            if border_distance<=span*1e-7{continue}
            let noise=f64::from(field.value([(xy[0]-lo[0]) as f32/(span as f32*0.5),(xy[1]-lo[1]) as f32/(span as f32*0.5),0.]));
            let mut depth=0f64;
            for s in &segments{
                let(dist,t)=nearest(xy,s.a,s.b);
                let w=s.width[0]+(s.width[1]-s.width[0])*t;
                let z=s.depth[0]+(s.depth[1]-s.depth[0])*t;
                // Seeded coherent width/depth variation respects the authored
                // support, vanishes outside it, and keeps branching by max.
                let half=w*0.5*(1.-*irregularity*0.18*(1.-noise));
                let ratio=(dist/half).clamp(0.,1.);
                let fade=smooth(border_distance/(w*0.20).max(0.5));
                let h=z*(1.-ratio).powf(*profile)*smooth((1.-ratio)*4.)*fade*(1.-*irregularity*0.35*(1.-noise));
                if h>z*0.03{witnesses[s.path]+=1}
                peaks[s.path]=peaks[s.path].max(h/z);
                depth=depth.max(h);
            }
            self.points[i][2]-=depth;
        }
        if witnesses.iter().any(|&n|n<3)||peaks.iter().any(|v|*v<if coarse{0.12}else{0.25}){
            return Err(invalid("Each Planar Fissure path must intersect the surviving cap and have sampled actual depth"))
        }
        // Cap is a single-valued graph over the original XY triangle mesh.
        // Convex lower-hull planes give a piecewise-affine bound for the
        // interior. Strict separation at every cap vertex proves separation
        // over the whole triangle; the fixed perimeter and unchanged side
        // weld preclude crossing side facets.
        for f in self.faces.iter().filter(|f|f.region==Region::Front){
            let q=f.p.map(|i|self.points[i].map(|x|x as f32).map(f64::from));
            let a=f.p.map(|i|old[i].map(|x|x as f32).map(f64::from));
            let normal=cross(sub(q[1],q[0]),sub(q[2],q[0]));
            let before=cross(sub(a[1],a[0]),sub(a[2],a[0]))[2];
            if !normal[2].is_finite()||before<=0.||normal[2]!=before||(0..3).any(|i|q[i][0]!=a[i][0]||q[i][1]!=a[i][1]){
                return Err(invalid("Planar Fissure would invert projected f32 cap triangles"))
            }
            if normal[0].hypot(normal[1])>3.*normal[2]{
                return Err(invalid("Planar Fissure exceeds 3:1 actual cap slope; widen or reduce depth"))
            }
            for p in q{
                for plane in planes.iter().filter(|p|p.n[2]< -1e-6){
                    let lower=(plane.h-plane.n[0]*p[0]-plane.n[1]*p[1])/plane.n[2];
                    if p[2]<lower+span*1e-7{return Err(invalid("Planar Fissure violates lower hull clearance; reduce depth or inset the stroke"))}
                }
            }
        }
        if side_ids.iter().any(|&i|self.points[i]!=old[i]){return Err(invalid("Planar Fissure changed a shared side vertex"))}
        crate::profile_capture::count(if coarse{"3D planar fissure motion added faces"}else{"3D planar fissure final added faces"},(self.faces.len()-start)as u64);
        Ok(())
    }
}
