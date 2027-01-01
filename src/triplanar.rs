//! Object-local three-plane image projection. No authored/generated UV atlas.
//! Local position is centered and normalized by largest source half extent.
//! Weights use source (not camera-facing) shading normals, abs(n)^4; oriented
//! negative-axis projections are consistent with outward tangent handedness.
use crate::mesh_texture::Texture;
pub const TAG:f32=256.;
pub const NORMAL_TAG:f32=320.;
pub fn tagged(code:f32)->bool{code>=TAG&&code<NORMAL_TAG+64.}
pub fn normal_tagged(code:f32)->bool{code>=NORMAL_TAG&&code<NORMAL_TAG+64.}
fn dot(a:[f32;3],b:[f32;3])->f32{a.into_iter().zip(b).map(|(x,y)|x*y).sum()}
fn cross(a:[f32;3],b:[f32;3])->[f32;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
pub fn valid_basis(b:[[f32;3];3])->bool{
    b.iter().flatten().all(|x|x.is_finite()&&x.abs()<=1.001)&&dot(b[0],cross(b[1],b[2])).abs()>1e-9
}
/// Scale-free affine columns. A common scale does not affect the resulting
/// inverse-transpose normal. Refuse singular/degenerate instances explicitly.
pub fn affine_basis(b:[[f64;3];3])->Option<[[f32;3];3]>{
    let scale=b.iter().map(|v|v.iter().map(|x|x*x).sum::<f64>().sqrt()).fold(0.,f64::max);
    if !scale.is_finite()||scale<=1e-12{return None;}
    let b=b.map(|v|v.map(|x|(x/scale) as f32));valid_basis(b).then_some(b)
}
/// A normal map stores tangent slopes, not sRGB color. Signs of negative
/// mapping scales flip the corresponding signed planar tangent. Positive
/// repetition changes frequency, not the authored tangent bump strength.
pub fn perturb(texture:&Texture,p:[f32;3],projection_normal:[f32;3],world_normal:[f64;3],basis:[[f32;3];3])->[f64;3]{
    let n=normalized(world_normal.map(|x|x as f32));
    let local=normalized(basis.map(|b|dot(n,b)));
    let w=weights(projection_normal);let uv=project(p,projection_normal);
    let sign=|x:f32|if x<0.{-1.}else{1.};
    let signs=projection_normal.map(sign);
    let mapping=texture.mapping.scale.map(|x|sign(x as f32));
    let mut g=[0f32;3];
    for i in 0..3{
        if w[i]<=0.{continue;}
        let q=texture.sample(uv[i]);
        // Empty graph Normal coverage is neutral; legacy numeric still maps
        // are explicitly opaque in data_pixels and resident upload.
        if q[3]<=1e-8{continue;}
        let z=(2.*q[2]-1.).max(0.1);
        let x=(2.*q[0]-1.)/z*w[i]*mapping[0];let y=(2.*q[1]-1.)/z*w[i]*mapping[1];
        let v=match i{0=>[0.,y,-signs[0]*x],1=>[x,0.,-signs[1]*y],_=>[signs[2]*x,y,0.]};
        for k in 0..3{g[k]+=v[k];}
    }
    if dot(g,g)<=1e-18{return world_normal;}
    let side=sign(dot(local,projection_normal));let axial=dot(g,local);
    let q=normalized(std::array::from_fn(|k|local[k]+side*(g[k]-local[k]*axial)));
    let cofactors=[cross(basis[1],basis[2]),cross(basis[2],basis[0]),cross(basis[0],basis[1])];
    let det=sign(dot(basis[0],cofactors[0]));
    normalized(std::array::from_fn(|k|det*(q[0]*cofactors[0][k]+q[1]*cofactors[1][k]+q[2]*cofactors[2][k]))).map(f64::from)
}
pub fn normalized(n:[f32;3])->[f32;3]{
    let len=n.iter().map(|x|x*x).sum::<f32>().sqrt();
    if len>1e-12{n.map(|x|x/len)}else{[0.,0.,1.]}
}
pub fn weights(n:[f32;3])->[f32;3]{
    let q=normalized(n).map(|x|{let x=x*x;x*x});let sum=q.iter().sum::<f32>();
    q.map(|x|x/sum)
}
pub fn project(p:[f32;3],n:[f32;3])->[[f64;2];3]{
    let [x,y,z]=p.map(f64::from);
    let sign=|x:f32|if x<0.{-1.}else{1.};
    [[-sign(n[0])*z,y],[x,-sign(n[1])*z],[sign(n[2])*x,y]].map(|q|q.map(|x|x*0.5+0.5))
}
// One 24-bit numeric float, 12 bits per octahedral coordinate; exactly
// representable, finite, independent of world transforms. Used by primary
// and secondary paths, including the CPU reference, to bound packet size.
pub fn pack_normal(n:[f32;3])->f32{
    let n=normalized(n);let inv=1./n.iter().map(|x|x.abs()).sum::<f32>();
    let mut x=n[0]*inv;let mut y=n[1]*inv;
    if n[2]<0.{let a=x;let b=y;x=(1.-b.abs())*if a>=0.{1.}else{-1.};y=(1.-a.abs())*if b>=0.{1.}else{-1.};}
    let pack=|v:f32|(((v.clamp(-1.,1.)*0.5+0.5)*4095.).round() as u32).min(4095);
    (pack(x)|(pack(y)<<12)) as f32
}
pub fn unpack_normal(p:f32)->[f32;3]{
    let q=p as u32;let mut x=(q&4095) as f32*(2./4095.)-1.;let mut y=(q>>12) as f32*(2./4095.)-1.;
    let z=1.-x.abs()-y.abs();
    if z<0.{let a=x;let b=y;x=(1.-b.abs())*if a>=0.{1.}else{-1.};y=(1.-a.abs())*if b>=0.{1.}else{-1.};}
    normalized([x,y,z])
}
pub fn valid_normal(p:f32)->bool{(0. ..=16777215.).contains(&p)&&p.fract()==0.}
pub fn sample(texture:&Texture,p:[f32;3],n:[f32;3],numeric:bool)->[f32;4]{
    let weights=weights(n);let projected=project(p,n);
    let mut out=[0.;4];
    for i in 0..3{
        if weights[i]<=0.{continue;}
        let s=if numeric{texture.sample_numeric_lod(projected[i],0.)}else{texture.sample(projected[i])};
        for j in 0..4{out[j]+=s[j]*weights[i];}
    }
    out
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn signed_normal_gradients_and_inverse_transpose_neutral(){
        let tex=|pixel:[f32;4],scale:[f64;2]|Texture{width:1,height:1,pixels:vec![pixel],levels:vec![],uvs:std::sync::Arc::new(Vec::new()),mapping:crate::mesh_texture::Mapping{projection:crate::mesh_texture::Projection::Triplanar,scale,..Default::default()}};
        let flat=tex([0.5,0.5,1.,1.],[1.,1.]);
        let tilt=tex([0.75,0.5,1.,1.],[1.,1.]);
        let flipped=tex([0.75,0.5,1.,1.],[-1.,1.]);
        let basis=affine_basis([[2.,0.,0.],[0.,-3.,0.],[0.,0.,1.]]).unwrap();
        let n=[0.,0.,1.];assert_eq!(perturb(&flat,[0.;3],[0.,0.,1.],n,basis),n);
        let a=perturb(&tilt,[0.;3],[0.,0.,1.],n,basis);
        let b=perturb(&flipped,[0.;3],[0.,0.,1.],n,basis);
        assert!(a[0]>0.20&&b[0]< -0.20&&(a[2]-b[2]).abs()<1e-6);
        let opposite=perturb(&tilt,[0.;3],[0.,0.,-1.],[0.,0.,-1.],basis);
        assert!(opposite[0]< -0.20&&opposite[2]<0.);
        assert!(affine_basis([[1.,0.,0.],[0.;3],[0.,0.,1.]]).is_none());
    }
    #[test]fn oriented_negative_axes_and_weights(){
        let p=[0.6,-0.2,0.4];
        let a=project(p,[1.,1.,1.]);let b=project(p,[-1.,-1.,-1.]);
        assert!((a[0][0]+b[0][0]-1.).abs()<1e-7);
        assert!((a[1][1]+b[1][1]-1.).abs()<1e-7);
        assert!((a[2][0]+b[2][0]-1.).abs()<1e-7);
        assert_eq!(weights([1.,0.,0.]),[1.,0.,0.]);
        assert!((weights([1.,1.,1.]).iter().sum::<f32>()-1.).abs()<1e-6);
        for n in [[1.,0.,0.],[0.,-1.,0.],[0.,0.,-1.],[0.4,-0.8,0.3]]{
            let p=pack_normal(n);assert!(valid_normal(p));
            let q=unpack_normal(p);let n=normalized(n);
            assert!(n.iter().zip(q).map(|(a,b)|a*b).sum::<f32>()>0.99999);
        }
    }
}
