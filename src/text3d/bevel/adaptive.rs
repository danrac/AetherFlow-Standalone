//! Bounded, topology-preserving variable-width inward bevel. The old strict
//! path is unchanged. Width only decreases locally, and an infeasible outline
//! is refused rather than silently emitting intersecting/collapsed rings.
use super::{Point,Result,fail,inside,sub,cross,area,intersects,Bevel};
use crate::text3d::BevelReport;
const MIN_WIDTH:f64=0.01;
const MAX_POINTS:usize=2048;
const MAX_PASSES:usize=24;
fn dot(a:Point,b:Point)->f64{a[0]*b[0]+a[1]*b[1]}
fn add(a:Point,b:Point)->Point{[a[0]+b[0],a[1]+b[1]]}
fn scale(a:Point,k:f64)->Point{[a[0]*k,a[1]*k]}
fn len(a:Point)->f64{a[0].hypot(a[1])}
fn lerp(a:Point,b:Point,t:f64)->Point{add(a,scale(sub(b,a),t))}
#[derive(Clone,Copy)]struct Vertex{ci:usize,i:usize}
#[derive(Clone,Copy)]struct Edge{a:Vertex,b:Vertex}
fn get<T:Copy>(s:&[Vec<T>],v:Vertex)->T{s[v.ci][v.i]}
fn bounds(points:&[Point])->[f64;4]{let mut r=[f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY];for p in points{for k in 0..2{r[k]=r[k].min(p[k]);r[k+2]=r[k+2].max(p[k]);}}r}
fn overlap(a:[f64;4],b:[f64;4])->bool{(0..2).all(|i|a[i]<=b[i+2]+1e-7&&b[i]<=a[i+2]+1e-7)}
fn same(a:Vertex,b:Vertex)->bool{a.ci==b.ci&&a.i==b.i}
fn shares(a:Edge,b:Edge)->bool{same(a.a,b.a)||same(a.a,b.b)||same(a.b,b.a)||same(a.b,b.b)}
fn edges(c:&[Vec<Point>])->Vec<Edge>{c.iter().enumerate().flat_map(|(ci,c)| (0..c.len()).map(move |i|Edge{a:Vertex{ci,i},b:Vertex{ci,i:(i+1)%c.len()}})).collect()}
fn subdivide(input:&[Vec<Point>],width:f64)->Result<Vec<Vec<Point>>>{
    // Collinear samples let thick stem interiors retain a wide bevel even
    // when small serifs at their ends cannot. Outer silhouette stays exact.
    let original_count=input.iter().map(Vec::len).sum::<usize>();if original_count>MAX_POINTS{return Err(fail("Adaptive bevel outline exceeds 2048 contour points"));}
    let perimeter=input.iter().flat_map(|c|c.iter().zip(c.iter().cycle().skip(1)).take(c.len())).map(|(a,b)|len(sub(*a,*b))).sum::<f64>();
    if original_count==MAX_POINTS{return Ok(input.to_vec());}
    let step=(width*0.6).clamp(2.,12.).max(perimeter/(MAX_POINTS-original_count)as f64);
    let mut output=Vec::new();let mut total=0usize;
    for c in input{let mut out=Vec::new();for i in 0..c.len(){let a=c[i];let b=c[(i+1)%c.len()];let n=(len(sub(b,a))/step).ceil().max(1.) as usize;
        total=total.saturating_add(n);if total>MAX_POINTS{return Err(fail("Adaptive bevel exceeds 2048 contour samples; reduce outline complexity"));}
        for j in 0..n{out.push(lerp(a,b,j as f64/n as f64));}
    }output.push(out);}Ok(output)
}
/// First nonincident boundary along this unit-width miter. Opposing inward
/// rings retain positive separation after both take at most 42% of the local
/// first crossing. Later exact intersection checks cover oblique/opposing
/// directions for which this conservative one-ray estimate is insufficient.
fn first_boundary(contours:&[Vec<Point>],all:&[Edge],v:Vertex,d:Point)->f64{
    let p=get(contours,v);let mut nearest=f64::INFINITY;
    for &e in all{if same(e.a,v)||same(e.b,v){continue;}let a=get(contours,e.a);let b=get(contours,e.b);let seg=sub(b,a);let det=cross(d,seg);if det.abs()<1e-12{continue;}
        let offset=sub(a,p);let t=cross(offset,seg)/det;let u=cross(offset,d)/det;
        if t>1e-6&&(-1e-9..=1.+1e-9).contains(&u){nearest=nearest.min(t);}
    }nearest
}
/// Orientation of three vertices moving linearly through all profile rings.
/// Quadratic roots partition the continuous interval into regions with a
/// constant segment-intersection sign; check roots and every open interval.
#[derive(Clone,Copy)]struct Moving{p:Point,q:Point}
impl Moving{fn at(self,t:f64)->Point{lerp(self.p,self.q,t)}}
fn orientation_poly(a:Moving,b:Moving,c:Moving)->[f64;3]{let u=sub(b.p,a.p);let v=sub(c.p,a.p);let du=sub(sub(b.q,b.p),sub(a.q,a.p));let dv=sub(sub(c.q,c.p),sub(a.q,a.p));[cross(u,v),cross(du,v)+cross(u,dv),cross(du,dv)]}
// Canonicalize roundoff roots at ring endpoints. The exact 0 and 1 are
// always inserted; retaining 0.9999999999999999 instead of 1 would falsely
// classify an intentional shared ring vertex as an interior crossing.
fn root(t:f64,out:&mut Vec<f64>){if t.is_finite()&&t>1e-12&&t<1.-1e-12{out.push(t);}}
fn roots([c,b,a]:[f64;3],out:&mut Vec<f64>){let eps=1e-14*(a.abs()+b.abs()+c.abs()).max(1.);if a.abs()<=eps{if b.abs()>eps{root(-c/b,out);}return;}
    let disc=b*b-4.*a*c;if disc<0.{return;}let d=disc.sqrt();let q=-0.5*(b+if b>=0.{d}else{-d});if q.abs()<=eps{root(-b/(2.*a),out);}else{root(q/a,out);root(c/q,out);}}
fn precise_intersects(a:Point,b:Point,c:Point,d:Point)->bool{
    let point_on=|p:Point,x:Point,y:Point|{let seg=sub(y,x);let l=len(seg);if l<=1e-9{return len(sub(p,x))<=1e-8;}let v=sub(p,x);cross(seg,v).abs()<=1e-8*l&&dot(v,seg)>=-1e-8*l&&dot(sub(p,y),seg)<=1e-8*l};
    if len(sub(b,a))<=1e-9{return point_on(a,c,d);}if len(sub(d,c))<=1e-9{return point_on(c,a,b);}intersects(a,b,c,d)
}
fn moving_intersects_impl(a:Moving,b:Moving,c:Moving,d:Moving,open:bool)->bool{
    if !overlap(bounds(&[a.p,b.p,a.q,b.q]),bounds(&[c.p,d.p,c.q,d.q])){return false;}
    let mut ts=vec![0.,1.];for (p,q,r) in [(a,b,c),(a,b,d),(c,d,a),(c,d,b)]{roots(orientation_poly(p,q,r),&mut ts);}
    // Collinear events can overlap without an orientation sign change; axis
    // endpoint crossings supply the missing intervals in that degenerate case.
    for p in [a,b]{for q in [c,d]{for k in 0..2{let v=(p.q[k]-p.p[k])-(q.q[k]-q.p[k]);if v.abs()>1e-12{root((q.p[k]-p.p[k])/v,&mut ts);}}}}
    ts.sort_by(f64::total_cmp);ts.dedup_by(|a,b|(*a-*b).abs()<1e-12);
    // Only the adjacent-strip pairs have a permitted contact at each ring.
    // Classify roots within the segment predicate's 1e-7 parameter tolerance
    // as that ring event. Nonadjacent edges retain closed endpoint checks;
    // actual interior sign intervals and exact ring topology remain tested.
    let test=|t|(!open||t>1e-7&&t<1.-1e-7)&&precise_intersects(a.at(t),b.at(t),c.at(t),d.at(t));
    ts.iter().copied().any(|t|test(t))||ts.windows(2).any(|p|test((p[0]+p[1])*0.5))
}
fn moving_intersects(a:Moving,b:Moving,c:Moving,d:Moving)->bool{moving_intersects_impl(a,b,c,d,false)}
fn adjacent_overlap(a:Moving,b:Moving,c:Moving)->bool{
    let mut ts=vec![0.,1.];roots(orientation_poly(a,b,c),&mut ts);ts.sort_by(f64::total_cmp);
    let test=|t|{let p=sub(a.at(t),b.at(t));let q=sub(c.at(t),b.at(t));let denom=(len(p)*len(q)).max(1.);cross(p,q).abs()<=1e-8*denom&&dot(p,q)>1e-8};
    ts.iter().copied().any(|t|test(t))||ts.windows(2).any(|p|test((p[0]+p[1])*0.5))
}
/// Each emitted quad is two triangles along the same diagonal used by
/// bevel::build. Its intermediate cross section is two moving segments, not
/// a single ideal bilinear edge. Certify these actual faceted strips too.
fn split_strip(a:Moving,b:Moving,r0:f64,r1:f64)->[(Moving,Moving);2]{
    let a0=a.at(r0);let b0=b.at(r0);let a1=a.at(r1);let b1=b.at(r1);
    let x=Moving{p:a0,q:a1};let diag=Moving{p:a0,q:b1};let y=Moving{p:b0,q:b1};[(x,diag),(diag,y)]
}
fn strips_conflict(a:Moving,b:Moving,c:Moving,d:Moving,profile:&Bevel)->bool{
    for step in 0..profile.segments{let r0=1.-profile.sample(step as f64/profile.segments as f64)[1];let r1=1.-profile.sample((step+1)as f64/profile.segments as f64)[1];
        let left=split_strip(a,b,r0,r1);let right=split_strip(c,d,r0,r1);
        for (a,b) in left{for (c,d) in right{if moving_intersects(a,b,c,d){return true;}}}
    }false
}
fn adjacent_strips_conflict(a:Moving,b:Moving,c:Moving,profile:&Bevel)->bool{
    for step in 0..profile.segments{let r0=1.-profile.sample(step as f64/profile.segments as f64)[1];let r1=1.-profile.sample((step+1)as f64/profile.segments as f64)[1];
        let [(x,ad),(_,joint)]=split_strip(a,b,r0,r1);let [(_,bd),(_,y)]=split_strip(b,c,r0,r1);
        if adjacent_overlap(x,ad,joint)||adjacent_overlap(ad,joint,bd)||adjacent_overlap(joint,bd,y){return true;}
        // Endpoints intentionally share the join when a diagonal segment
        // collapses at a ring. Interior crossings elsewhere are forbidden.
        if moving_intersects_impl(x,ad,joint,bd,true)||moving_intersects_impl(x,ad,bd,y,true)||moving_intersects_impl(ad,joint,bd,y,true){return true;}
    }false
}
fn reduce(factors:&mut [Vec<f64>],v:Vertex,f:f64){factors[v.ci][v.i]=factors[v.ci][v.i].min(f.clamp(0.05,0.95));}
fn reduce_edge(factors:&mut [Vec<f64>],e:Edge,f:f64){reduce(factors,e.a,f);reduce(factors,e.b,f);}
fn taper(c:&[Vec<Point>],widths:&mut [Vec<f64>]){for (ci,contour) in c.iter().enumerate(){let n=contour.len();for _ in 0..2{for i in 0..n{let j=(i+1)%n;let max=0.8*len(sub(contour[j],contour[i]));widths[ci][j]=widths[ci][j].min(widths[ci][i]+max);}for i in (0..n).rev(){let j=(i+n-1)%n;let max=0.8*len(sub(contour[j],contour[i]));widths[ci][j]=widths[ci][j].min(widths[ci][i]+max);}}}}
/// Regularize the adaptive transition across the actual contour arc length.
/// The monotone width envelope never lifts collision-limited widths. This is
/// a width-target refinement, not a replacement for the native full geometry
/// certificate. The original outer contour and subdivision remain exact.
fn smooth_taper(c:&[Vec<Point>],widths:&mut [Vec<f64>]){
    taper(c,widths);
    const SLOPE:f64=0.15;const CURVATURE:f64=0.02;
    for (ci,p) in c.iter().enumerate(){let w=&mut widths[ci];let n=p.len();
        let length=(0..n).map(|i|len(sub(p[(i+1)%n],p[i]))).collect::<Vec<_>>();
        let limit=|w:&mut [f64]|{for _ in 0..2{for i in 0..n{let j=(i+1)%n;w[j]=w[j].min(w[i]+SLOPE*length[i]);}for i in (0..n).rev(){let j=(i+n-1)%n;w[j]=w[j].min(w[i]+SLOPE*length[j]);}}};
        limit(w);
        // Arc-length weighted interpolation avoids favoring short, densely
        // sampled outline edges. Never increase a constrained local width.
        for _ in 0..12{let old=w.to_vec();for i in 0..n{let a=(i+n-1)%n;let b=(i+1)%n;let x=length[a];let y=length[i];
            let avg=(old[a]*y+old[b]*x)/(x+y).max(1e-12);let bound=avg+CURVATURE*x*y*0.5;w[i]=old[i].min(bound);
        }limit(w);}
    }
}
pub(super) fn solve(source:&[Vec<Point>],evenodd:bool,profile:&Bevel,regularized:bool)->Result<(Vec<Vec<Point>>,Vec<Vec<Point>>,Vec<Vec<bool>>,BevelReport)>{
    let requested=profile.width;let c=subdivide(source,requested)?;
    // Near the existing 2,048-sample geometry ceiling, avoid a second full
    // quadratic ring solve for a cosmetic profile. The caller still runs
    // and certifies the exact legacy adaptive path; this is not a bypass.
    if regularized&&c.iter().map(Vec::len).sum::<usize>()>MAX_POINTS*7/8{return Err(fail("Regularized bevel transition exceeds conservative contour work budget"));}
    let all=edges(&c);let mut dirs=Vec::new();let mut orientation=Vec::new();let mut inward=Vec::new();
    for contour in &c{if contour.len()<3{return Err(fail("Adaptive bevel requires valid closed glyph contours"));}let mut normals=Vec::new();let mut lefts=Vec::new();for i in 0..contour.len(){let a=contour[i];let b=contour[(i+1)%contour.len()];let e=sub(b,a);let length=len(e);if length<1e-7{return Err(fail("Adaptive bevel has degenerate outline edge"));}let n=[-e[1]/length,e[0]/length];let mid=lerp(a,b,0.5);let left=inside(&c,evenodd,add(mid,scale(n,1e-5)));let right=inside(&c,evenodd,add(mid,scale(n,-1e-5)));if left==right{return Err(fail("Adaptive bevel needs non-overlapping filled glyph contours"));}normals.push(scale(n,if left{1.}else{-1.}));lefts.push(left);}
        let mut d=Vec::new();for i in 0..contour.len(){let a=normals[(i+contour.len()-1)%contour.len()];let b=normals[i];let sum=add(a,b);let sumlen=len(sum);if sumlen<1e-5{return Err(fail("Adaptive bevel cannot resolve a reversing cusp"));}let denom=1.+dot(a,b);let miter=(sumlen/denom.max(1e-12)).min(4.);d.push(scale(sum,miter/sumlen));}
        inward.push(normals);dirs.push(d);orientation.push(lefts);
    }
    let mut widths=c.iter().map(|v|vec![requested;v.len()]).collect::<Vec<_>>();
    for ci in 0..c.len(){for i in 0..c[ci].len(){let v=Vertex{ci,i};let available=first_boundary(&c,&all,v,dirs[ci][i]);widths[ci][i]=widths[ci][i].min(0.42*available);}}
    for _pass in 0..MAX_PASSES{
        if regularized{smooth_taper(&c,&mut widths);}else{taper(&c,&mut widths);}
        if widths.iter().flatten().any(|w|!w.is_finite()||*w<MIN_WIDTH){return Err(fail("Adaptive bevel cannot preserve an outline feature at the minimum 0.01 px width"));}
        let inset=c.iter().enumerate().map(|(ci,points)|points.iter().enumerate().map(|(i,p)|add(*p,scale(dirs[ci][i],widths[ci][i]))).collect::<Vec<_>>()).collect::<Vec<_>>();
        let mut factors=c.iter().map(|v|vec![1.;v.len()]).collect::<Vec<_>>();
        for ci in 0..c.len(){for i in 0..c[ci].len(){if !inside(&c,evenodd,inset[ci][i]){reduce(&mut factors,Vertex{ci,i},0.5);}}
            if area(&c[ci])*area(&inset[ci])<=0.{for i in 0..c[ci].len(){reduce(&mut factors,Vertex{ci,i},0.5);}}
        }
        let mut swept=Vec::with_capacity(all.len());
        for &e in &all{let a=get(&c,e.a);let b=get(&c,e.b);let p=get(&inset,e.a);let q=get(&inset,e.b);let d=sub(b,a);let len2=dot(d,d);let direction=dot(d,sub(q,p));
            // Positive front-facing strip projection at all four corners.
            // ds varies linearly across profile, dt across edge; determinant
            // is bilinear, so four positive corners certify the entire
            // projected ribbon cannot fold toward its own cap. This also
            // keeps analytic profile endpoint normals in the correct hemisphere.
            let inner=sub(q,p);let va=sub(a,p);let vb=sub(b,q);let sign=if orientation[e.a.ci][e.a.i]{-1.}else{1.};
            if [sign*cross(d,va),sign*cross(d,vb),sign*cross(inner,va),sign*cross(inner,vb)].iter().any(|v|*v<=1e-10){reduce_edge(&mut factors,e,0.65);}
            if direction<=0.05*len2{let loss=(len2-direction).max(1e-15);reduce_edge(&mut factors,e,0.85*len2/loss);}
            if !inside(&c,evenodd,lerp(p,q,0.5)){reduce_edge(&mut factors,e,0.5);}
            // An inset edge cannot cut across the original boundary between
            // its endpoints. Check against all authored contour edges.
            let bb=bounds(&[p,q]);for &o in &all{let x=get(&c,o.a);let y=get(&c,o.b);if overlap(bb,bounds(&[x,y]))&&intersects(p,q,x,y){reduce_edge(&mut factors,e,0.55);break;}}
            let pd=sub(q,p);let l=len(pd);if l<1e-7{reduce_edge(&mut factors,e,0.5);}else{let n=[-pd[1]/l,pd[0]/l];let m=lerp(p,q,0.5);let left=inside(&inset,evenodd,add(m,scale(n,1e-5)));let right=inside(&inset,evenodd,add(m,scale(n,-1e-5)));if left!=orientation[e.a.ci][e.a.i]||right==left{reduce_edge(&mut factors,e,0.6);}}
            swept.push((Moving{p:a,q:p},Moving{p:b,q},bounds(&[a,b,p,q])));
        }
        // Adjacent edges may share exactly one endpoint but cannot become
        // collinear in the same direction (folded/retraced edge).
        for ci in 0..c.len(){let n=c[ci].len();for i in 0..n{let p=(i+n-1)%n;let q=(i+1)%n;let mv=|j:usize|Moving{p:c[ci][j],q:inset[ci][j]};if adjacent_overlap(mv(p),mv(i),mv(q))||adjacent_strips_conflict(mv(p),mv(i),mv(q),profile){for j in [p,i,q]{reduce(&mut factors,Vertex{ci,i:j},0.65);}}}}
        for (i,&e) in all.iter().enumerate(){let (a,b,bb)=swept[i];for (j,&other) in all.iter().enumerate().skip(i+1){if shares(e,other)||!overlap(bb,swept[j].2){continue;}let (x,y,_)=swept[j];if moving_intersects(a,b,x,y)||strips_conflict(a,b,x,y,profile){reduce_edge(&mut factors,e,0.65);reduce_edge(&mut factors,other,0.65);}}}
        if factors.iter().flatten().all(|v|*v==1.){
            // Actual perpendicular width on both adjacent strips, rather
            // than miter-vector length or a claimed uniform requested width.
            let mut report=BevelReport::new(requested);
            for ci in 0..c.len(){let n=c[ci].len();for i in 0..n{let d=sub(inset[ci][i],c[ci][i]);let a=dot(d,inward[ci][(i+n-1)%n]);let b=dot(d,inward[ci][i]);if a.min(b)<=1e-4{return Err(fail("Adaptive bevel miter would leave a subpixel-degenerate strip"));}report.observe(a,b);}}
            return Ok((c,inset,orientation,report));
        }
        for ci in 0..c.len(){for i in 0..c[ci].len(){widths[ci][i]*=factors[ci][i];}}
    }
    Err(fail("Adaptive bevel could not certify nonintersecting glyph rings within 24 local passes; use a smaller width or simpler outline"))
}

/// Separate disconnected filled components for cap triangulation. Adaptive
/// contour subdivision creates extra slab events; cutting every unrelated
/// glyph at every event wastes triangles. Counter belongs to the nearest
/// enclosing filled outer contour; nested islands remain independent.
/// This preserves the exact certified inset polygon union and winding rule.
pub(super) fn cap_groups(inset:&[Vec<Point>],orientations:&[Vec<bool>])->Result<Vec<Vec<Vec<Point>>>>{
    let mut outer=Vec::new();let mut holes=Vec::new();
    for (i,c) in inset.iter().enumerate(){let left=orientations[i][0];if orientations[i].iter().any(|v|*v!=left){return Err(fail("Adaptive glyph contour changes filled side"));}
        if (area(c)>0.)==left{outer.push(i);}else{holes.push(i);}}
    let mut groups=outer.iter().map(|&i|vec![i]).collect::<Vec<_>>();
    for h in holes{let p=inset[h][0];let g=outer.iter().enumerate().filter(|(_,i)|inside(std::slice::from_ref(&inset[**i]),true,p)).min_by(|(_,a),(_,b)|area(&inset[**a]).abs().total_cmp(&area(&inset[**b]).abs())).map(|(g,_)|g).ok_or_else(||fail("Adaptive counter lost enclosing glyph contour"))?;groups[g].push(h);}
    if groups.is_empty(){return Err(fail("Adaptive bevel has no filled cap"));}
    Ok(groups.into_iter().map(|indices|indices.into_iter().map(|i|{
        // Remove only numerically collinear forward vertices from the cap
        // boundary. Profile/side strips keep every source sample. This does
        // not simplify a curve or move a cap edge, only avoid redundant slabs.
        let mut c=inset[i].clone();let mut changed=true;
        while changed&&c.len()>3{changed=false;let mut next=Vec::new();for j in 0..c.len(){let a=sub(c[j],c[(j+c.len()-1)%c.len()]);let b=sub(c[(j+1)%c.len()],c[j]);if dot(a,b)>0.&&cross(a,b).abs()<=1e-12*(len(a)*len(b)).max(1.){changed=true;}else{next.push(c[j]);}}if next.len()<3{break;}c=next;}c
    }).collect()).collect())
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn continuous_intersections_are_not_only_ring_endpoint_checks(){
        let a=Moving{p:[-1.,0.],q:[-1.,0.]};let b=Moving{p:[1.,0.],q:[1.,0.]};let c=Moving{p:[-3.,-1.],q:[3.,-1.]};let d=Moving{p:[-3.,1.],q:[3.,1.]};
        assert!(!precise_intersects(a.p,b.p,c.p,d.p));assert!(!precise_intersects(a.q,b.q,c.q,d.q));assert!(moving_intersects(a,b,c,d));
        let c=Moving{p:[-3.,2.],q:[3.,2.]};let d=Moving{p:[-3.,3.],q:[3.,3.]};assert!(!moving_intersects(a,b,c,d));
    }
    #[test]fn adaptive_strips_check_adjacent_collinear_overlap(){
        let a=Moving{p:[-1.,0.],q:[-1.,1.]};let b=Moving{p:[0.,0.],q:[0.,1.]};let c=Moving{p:[1.,0.],q:[1.,1.]};
        assert!(!adjacent_overlap(a,b,c));let c=Moving{p:[1.,0.],q:[-0.8,1.]};assert!(adjacent_overlap(a,b,c));
        let profile=Bevel{adaptive:true,width:1.,depth:1.,segments:4,..Default::default()};let c=Moving{p:[1.,0.],q:[1.,1.]};assert!(!adjacent_strips_conflict(a,b,c,&profile));
    }
}
