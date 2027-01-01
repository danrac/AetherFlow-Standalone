//! Actual segmented radius on a native raw convex cuboid. Every edge and
//! corner shares topological vertex identity, not f32 position welding.
use super::*;
#[derive(Clone,Copy,Debug,Eq,Ord,PartialEq,PartialOrd)]
struct VertexKey{corner:u8,weights:[u8;3]}
struct Builder {
    center:V,half:V,radius:f64,
    keys:BTreeMap<VertexKey,usize>,
    vertices:Vec<[f32;3]>,normals:Vec<V>,
    faces:Vec<[usize;3]>,uvs:Vec<Option<[[f64;2];3]>>,regions:Vec<Region>,
}
impl Builder{
    fn vertex(&mut self,key:VertexKey)->Result<usize>{
        if let Some(i)=self.keys.get(&key){return Ok(*i);}
        let signs=std::array::from_fn::<_,3,_>(|axis|if key.corner&(1<<axis)!=0{1.}else{-1.});
        let normal=unit(std::array::from_fn(|axis|signs[axis]*f64::from(key.weights[axis])))?;
        let p=std::array::from_fn(|axis|(self.center[axis]+signs[axis]*(self.half[axis]-self.radius)+self.radius*normal[axis])as f32);
        if p.iter().any(|v|!v.is_finite()){return Err(invalid("Rounded bevel vertex overflow"));}
        let i=self.vertices.len();self.vertices.push(p);self.normals.push(normal);self.keys.insert(key,i);Ok(i)
    }
    fn triangle(&mut self,keys:[VertexKey;3],mut uv:[[f64;2];3],region:Region)->Result<()>{
        let mut face=[self.vertex(keys[0])?,self.vertex(keys[1])?,self.vertex(keys[2])?];
        let [a,b,c]=face.map(|i|self.vertices[i].map(f64::from));
        let n=cross(sub(b,a),sub(c,a));
        let expected=face.iter().fold([0.;3],|s,&i|add(s,self.normals[i]));
        if !dot(n,expected).is_finite()||dot(n,expected).abs()<1e-10||uv.iter().flatten().any(|v|!v.is_finite()){
            return Err(invalid("Rounded bevel produced a degenerate facet; reduce resolution or use a larger width"));
        }
        if dot(n,expected)<0.{face.swap(1,2);uv.swap(1,2);}
        self.faces.push(face);self.uvs.push(Some(uv));self.regions.push(region);Ok(())
    }
    fn quad(&mut self,keys:[VertexKey;4],uv:[[f64;2];4],region:Region)->Result<()>{
        self.triangle([keys[0],keys[1],keys[2]],[uv[0],uv[1],uv[2]],region)?;
        self.triangle([keys[0],keys[2],keys[3]],[uv[0],uv[2],uv[3]],region)
    }
}
pub(super) fn evaluate(base:&Evaluated,points:&[V],radius:f64,segments:u8)->Result<Arc<Evaluated>>{
    if !(2..=12).contains(&segments)||points.len()!=8||base.mesh.1.len()!=12{return Err(invalid("Segmented Edge Bevel requires a certified raw Cube with 2–12 segments"));}
    let(lo,hi)=bounds(points);let center=mean(points.iter().copied());
    let half=std::array::from_fn::<_,3,_>(|i|(hi[i]-lo[i])*0.5);
    if !radius.is_finite()||radius<=0.||half.iter().any(|h|radius>=*h*0.98){return Err(invalid("Rounded bevel amount would consume a cube face; reduce width"));}
    let planes=base_planes(base,points)?;
    if planes.len()!=6||points.iter().any(|p|(0..3).any(|i|((p[i]-center[i]).abs()-half[i]).abs()>extent(points)*1e-7)){
        return Err(invalid("Segmented Edge Bevel requires the native rectangular cube cage"));
    }
    let mut b=Builder{center,half,radius,keys:BTreeMap::new(),vertices:vec![],normals:vec![],faces:vec![],uvs:vec![],regions:vec![]};
    let n=segments;
    let key=|corner,weights|VertexKey{corner,weights};
    // Six surviving native flat-face islands retain source planar UV charts.
    for axis in 0..3{
        let a=(axis+1)%3;let z=(axis+2)%3;
        for side in 0..=1u8{
            let mut weights=[0;3];weights[axis]=n;
            let corners=[side<<axis,(side<<axis)|(1<<a),(side<<axis)|(1<<a)|(1<<z),(side<<axis)|(1<<z)];
            let keys=corners.map(|c|key(c,weights));
            let mut uv=[[0.;2];4];
            let axis_normal=std::array::from_fn(|i|if i==axis{if side==0{-1.}else{1.}}else{0.});
            let plane=planes.iter().find(|p|dot(p.n,axis_normal)>1.-1e-8).ok_or_else(||invalid("Missing native cube planar UV chart"))?;
            for(i,k)in keys.into_iter().enumerate(){let v=b.vertex(k)?;uv[i]=plane.chart.at(b.vertices[v].map(f64::from));}
            b.quad(keys,uv,plane.region)?;
        }
    }
    // Twelve edge strips; radius samples lie on circular cross sections. The
    // corner simplex boundary uses identical integer weights and keys.
    for axis in 0..3{
        let a=(axis+1)%3;let z=(axis+2)%3;
        for sa in 0..=1u8{for sz in 0..=1u8{
            let c=(sa<<a)|(sz<<z);let other=c|(1<<axis);
            for j in 0..n{
                let w=|k:u8|{let mut x=[0;3];x[a]=n-k;x[z]=k;x};
                let uv_j=f64::from(j)/f64::from(n);let uv_k=f64::from(j+1)/f64::from(n);
                b.quad([key(c,w(j)),key(other,w(j)),key(other,w(j+1)),key(c,w(j+1))],[[0.,uv_j],[1.,uv_j],[1.,uv_k],[0.,uv_k]],Region::Side)?;
            }
        }}
    }
    // Eight octant corner patches, n×n triangles each, sharing their exact
    // boundary vertices with all incident cylindrical edges. Radial simplex
    // projection samples the spherical surface; no duplicate seams or holes.
    let k=|c,i,j|key(c,[i,j,n-i-j]);
    let uv=|p:VertexKey|[f64::from(p.weights[0])/f64::from(n),f64::from(p.weights[1])/f64::from(n)];
    for c in 0..8u8{for i in 0..n{for j in 0..n-i{
        let a=k(c,i,j);let x=k(c,i+1,j);let y=k(c,i,j+1);
        let p=[a,x,y];b.triangle(p,p.map(uv),Region::Side)?;
        if i+j+1<n{let p=[x,k(c,i+1,j+1),y];b.triangle(p,p.map(uv),Region::Side)?;}
    }}}
    if b.vertices.len()!=8*usize::from(n+1)*usize::from(n+2)/2||b.faces.len()!=12+24*usize::from(n)+8*usize::from(n).pow(2)||!manifold(&b.faces){
        return Err(invalid("Rounded bevel failed welded outward mesh certification"));
    }
    let normals=b.faces.iter().map(|f|f.map(|i|b.normals[i])).collect();
    Ok(Arc::new(Evaluated{lineage:vec![],mesh:Arc::new((b.vertices,b.faces)),uvs:Arc::new(b.uvs),regions:b.regions,normals,side_tint:base.side_tint,center:base.center}))
}
