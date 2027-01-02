//! Bounded unprojected ray geometry; unlike raster triangles it retains
//! off-screen positions and an associated secondary material record.
use crate::{lighting::{Light, Surface, Model}, scene_lights::{Occluder, Resolved, TransparentOccluder}};

#[derive(Clone, Copy, Debug)]
pub(crate) struct ReflectionMaterial {
    pub base_color: [f64;3],
    pub bsdf:[f64;4],
    pub pbr:bool,
    pub emission: [f64;3],
    pub supported: bool,
    pub emission_follows_texture: bool,
}

pub(crate) const MAPPED_RAY_TAG:f32=512.;
pub(crate) fn mapped_ray_tagged(code:f32)->bool{(MAPPED_RAY_TAG..MAPPED_RAY_TAG+64.).contains(&code)}
pub(crate) fn mapped_surface_eligible(s:&Surface)->bool{
    if crate::lighting::emission_mask(s){return !s.mapping.triplanar()&&crate::lighting::emission_mask_compatible(s)}
    s.enabled&&s.model==Model::MetallicRoughness&&s.transmission==0.&&s.subsurface==0.
        &&s.emission==0.&&s.object_field.is_none()&&!s.mapping.triplanar()&&!s.mapping.has_transparent_border()
        &&s.maps.workflow.keys().all(|k|k=="Height"||s.maps.active_bump().is_some()&&matches!(k.as_str(),"Normal"|"Roughness"|"Metallic"|"Occlusion"))
        &&(s.texture.is_some()||!s.maps.is_empty())
}
impl ReflectionMaterial {
    /// After actual opacity/UV/atlas admission, shader maps occupy the
    /// auxiliary hit payload; do not reject a real material as black.
    pub fn from_mapped_surface(surface:&Surface)->Self{
        let mut s=surface.clone();s.maps=Default::default();Self::from_surface(Some(&s),true)
    }
    /// A compositor-unlit plane returns its actual source radiance. Encode as
    /// emission-only using the established native secondary packet, so no key
    /// or ambient light is incorrectly applied to a 2D image/solid.
    pub fn unlit(color:[f64;3],textured:bool)->Self{
        Self{base_color:[0.;3],bsdf:[1.,0.,1.5,0.],pbr:false,emission:color,supported:true,emission_follows_texture:textured}
    }
    pub fn from_surface(surface: Option<&Surface>, allow_texture:bool) -> Self {
        let Some(s)=surface.filter(|s|{
            // Closed height has already materialized in the exact world
            // triangle positions. Do not reject its secondary color/BSDF as
            // though a numeric shader map remained to be evaluated at hit.
            // Other scalar maps still require the separate ray material tier.
            let m=&s.maps;
            let consumed_closed_height=m.displacement_direction==crate::lighting::DisplacementDirection::ClosedSurfaceNormal
                &&m.has_height_displacement()&&m.normal.is_none()&&m.roughness.is_none()
                &&m.metallic.is_none()&&m.occlusion.is_none()&&m.workflow.keys().all(|k|k=="Height")
                &&m.recipes.keys().all(|k|k=="Height");
            s.enabled&&(s.texture.is_none()||allow_texture)&&(m.is_empty()||consumed_closed_height||s.mapping.triplanar())
        }) else {
            return Self{base_color:[0.;3],bsdf:[1.,0.,1.5,0.],pbr:false,emission:[0.;3],supported:false,emission_follows_texture:false};
        };
        Self {
            base_color:s.color,
            bsdf:[s.roughness,s.metallic,s.ior,s.specular],
            pbr:s.model==Model::MetallicRoughness,
            emission: if s.emission_color==[1.;3] {s.color.map(|v|v*s.emission)}
                else {s.emission_color.map(|v|v*s.emission)},
            supported:true,
            emission_follows_texture:s.emission_color==[1.;3],
        }
    }
}

#[derive(Clone,Debug,PartialEq)]
pub(crate) struct TriplanarNormalRay {
    pub normal_info:[f32;4],
    pub basis:[[f32;3];3],
    pub cpu_normal:Option<usize>,
}
#[derive(Clone,Debug,PartialEq)]
pub(crate) struct TriplanarRay {
    pub cavity:f32,
    pub normal:Option<std::sync::Arc<TriplanarNormalRay>>,
    pub local:[[f32;4];3], // xyz, packed local source corner normal
    pub data_info:[f32;4], // raw numeric RGBA, optional
    pub cpu_data:Option<usize>,
    pub bump:[f32;3],
    pub realized:[f32;3],
}
#[derive(Clone,Debug,PartialEq)]
pub(crate) struct MappedRay {
    pub normal_info:[f32;4],
    pub data_info:[f32;4],
    pub tangent:[[f32;3];2],
    pub has_basis:bool,
    pub bump:[f32;3],
    pub residual:[f32;2],
    /// 0 legacy baked map, 1..2 explicit cavity strength 0..1.
    pub cavity:f32,
    pub cpu_normal:Option<usize>,
    pub cpu_data:Option<usize>,
}
#[derive(Clone, Debug)]
pub(crate) struct ReflectionTriangle {
    pub caustic_tag:Option<[u32;2]>,
    pub receiver_mask:Option<u8>,
    pub receiver_sh0:Option<[f64;3]>,
    pub mapped:Option<std::sync::Arc<MappedRay>>,
    pub triplanar:Option<std::sync::Arc<TriplanarRay>>,
    pub points: Occluder,
    pub material: ReflectionMaterial,
    pub uv:[[f64;2];3],
    pub gpu_uv:[[f64;2];3],
    pub texture_info:[f32;4],
    pub texture_mapping:[f32;4],
    pub cpu_texture:Option<usize>,
    /// Nonzero only for a known closed dielectric shell (same instance id).
    pub dielectric_id:u32,
    pub mapped_scatter:Option<[f32;4]>,
    pub optical_info:Option<[f32;4]>,
    /// Independent emitted RGB times strength; fourth scalar-map lane holds mask.
    pub emission_mask:Option<[f32;3]>,
    pub dielectric_normals:Option<[[f64;3];3]>,
}
impl ReflectionTriangle {
    // Opt-in negative texture marker and otherwise unused UV/atlas words
    // carry the complete object-space field. Legacy packet stride stays exact.
    pub fn pack_object_field(&mut self,field:crate::object_field::Field,p:[[f32;3];3]){
        self.gpu_uv=[[p[0][0] as f64,p[0][1] as f64],[p[0][2] as f64,p[1][0] as f64],[p[1][1] as f64,p[1][2] as f64]];
        self.texture_info=[p[2][0],p[2][1],p[2][2],field.marker()];
        self.texture_mapping=field.params();
    }
    fn object_field(&self)->Option<(crate::object_field::Field,[[f32;3];3])>{
        (self.texture_info[3]<0.).then(||{
            let [frequency,color_contrast,roughness_contrast,bump]=self.texture_mapping;
            let u=self.gpu_uv.map(|p|p.map(|x|x as f32));
            (crate::object_field::Field{seed:(-self.texture_info[3]-1.) as u32,frequency,color_contrast,roughness_contrast,bump,displacement:0.},
             [[u[0][0],u[0][1],u[1][0]],[u[1][1],u[2][0],u[2][1]],self.texture_info[..3].try_into().unwrap()])
        })
    }
    pub fn new(points:Occluder,material:ReflectionMaterial)->Self {
        Self{caustic_tag:None,receiver_mask:None,receiver_sh0:None,mapped:None,triplanar:None,points,material,uv:[[0.;2];3],gpu_uv:[[0.;2];3],texture_info:[0.;4],texture_mapping:[0.;4],cpu_texture:None,dielectric_id:0,mapped_scatter:None,optical_info:None,emission_mask:None,dielectric_normals:None}
    }
}

#[derive(Default)]
pub(crate) struct ReflectionCollection {
    pub geometry:Vec<ReflectionTriangle>,
    pub textures:Vec<crate::mesh_texture::Texture>,
}
fn dot(a:[f64;3],b:[f64;3])->f64 {a.iter().zip(b).map(|(a,b)|a*b).sum()}
fn sub(a:[f64;3],b:[f64;3])->[f64;3] {std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:[f64;3],b:[f64;3])->[f64;3] {
    [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]
}
fn unit(a:[f64;3])->[f64;3] {let m=dot(a,a).sqrt().max(1e-12);a.map(|v|v/m)}
pub(crate) fn intersection(origin:[f64;3], direction:[f64;3], limit:f64, bias:f64, tri:&Occluder)->Option<(f64,f64,f64)> {
    let e1=sub(tri[1],tri[0]);let e2=sub(tri[2],tri[0]);let h=cross(direction,e2);
    let det=dot(e1,h);if det.abs()<1e-9 {return None;}
    let delta=sub(origin,tri[0]);let u=dot(delta,h)/det;
    if !(0. ..=1.).contains(&u) {return None;}
    let q=cross(delta,e1);let v=dot(direction,q)/det;
    if v<0. || u+v>1. {return None;}
    let t=dot(e2,q)/det;
    (t>bias && t<limit).then_some((t,u,v))
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn ray_radiance(
    point:[f64;3], direction:[f64;3], geometric:[f64;3],
    triangles:&[ReflectionTriangle], textures:&[crate::mesh_texture::Texture], light:&Light, lights:&[Resolved],
    environment:&crate::environment::Coefficients, opaque:&[Occluder], transparent:&[TransparentOccluder]
)->Option<[f64;3]> {
    let g=unit(geometric);
    let direction=unit(direction);
    if dot(direction,g)<=0. {return None;}
    let origin=std::array::from_fn(|i|point[i]+g[i]*0.01);
    ray_radiance_origin(origin,direction,triangles,textures,light,lights,environment,opaque,transparent)
}
#[allow(clippy::too_many_arguments)]
fn ray_radiance_origin(origin:[f64;3],direction:[f64;3],triangles:&[ReflectionTriangle],textures:&[crate::mesh_texture::Texture],light:&Light,lights:&[Resolved],
    environment:&crate::environment::Coefficients,opaque:&[Occluder],transparent:&[TransparentOccluder])->Option<[f64;3]> {
    let mut nearest=1e12;
    let mut hit=None;
    for tri in triangles {
        if tri.dielectric_id!=0 {continue;}
        if let Some((t,u,v))=intersection(origin,direction,nearest,0.01,&tri.points){nearest=t;hit=Some((tri,u,v));}
    }
    let (hit,u,v)=hit?;
    if !hit.material.supported {return None;}
    let p=std::array::from_fn(|i|origin[i]+nearest*direction[i]);
    let mut n=unit(cross(sub(hit.points[1],hit.points[0]),sub(hit.points[2],hit.points[0])));
    let to_origin=direction.map(|x|-x);
    if dot(n,to_origin)<0. {n=n.map(|x|-x);}
    let tri_sample=hit.triplanar.as_ref().map(|tri|{
        let p=std::array::from_fn(|i|((1.-u-v)*tri.local[0][i] as f64+u*tri.local[1][i] as f64+v*tri.local[2][i] as f64) as f32);
        let ns=tri.local.map(|l|crate::triplanar::unpack_normal(l[3]));
        let n=crate::triplanar::normalized(std::array::from_fn(|i|((1.-u-v)*ns[0][i] as f64+u*ns[1][i] as f64+v*ns[2][i] as f64) as f32));
        (p,n)
    });
    if tri_sample.is_some() {
        if let Some(ns)=hit.dielectric_normals{
            n=unit(std::array::from_fn(|i|ns[0][i]*(1.-u-v)+ns[1][i]*u+ns[2][i]*v));
            if dot(n,to_origin)<0.{n=n.map(|x|-x);}
        }
        if let Some((p,projection))=tri_sample{
            if let Some(binding)=hit.triplanar.as_ref().and_then(|tri|tri.normal.as_ref()){
                if let Some(texture)=binding.cpu_normal.and_then(|i|textures.get(i)){
                    n=crate::triplanar::perturb(texture,p,projection,n,binding.basis);
                    if dot(n,to_origin)<0.{n=n.map(|x|-x);}
                }
            }
        }
    }
    if let Some(tri)=&hit.triplanar{if tri.bump[0]!=0.{
        if let Some(tex)=tri.cpu_data.and_then(|i|textures.get(i)){
            let geo=unit(cross(sub(hit.points[1],hit.points[0]),sub(hit.points[2],hit.points[0])));
            n=crate::surface_bump::sample_triplanar(n,geo,hit.points,tri.local,[1.-u-v,u,v],tex,tri.bump,tri.realized);
        }
    }}
    let uv=std::array::from_fn(|i|(1.-u-v)*hit.uv[0][i]+u*hit.uv[1][i]+v*hit.uv[2][i]);
    if let Some(mapped)=&hit.mapped{
        if let Some(ns)=hit.dielectric_normals{n=unit(std::array::from_fn(|i|ns[0][i]*(1.-u-v)+ns[1][i]*u+ns[2][i]*v));}
        if let Some(texture)=mapped.cpu_normal.and_then(|i|textures.get(i)){if texture.mapping.covered(uv)&&mapped.has_basis{
            let basis=Some(mapped.tangent.map(|v|v.map(f64::from)));
            let value=texture.sample(uv);
            if value[3]>1e-8{n=crate::normal_map::apply(n,basis,[value[0],value[1],value[2]],1.,false);}
        }}
        if mapped.bump[0]!=0.&&mapped.has_basis{
            if let Some(texture)=mapped.cpu_data.and_then(|i|textures.get(i)){
                let geo=unit(cross(sub(hit.points[1],hit.points[0]),sub(hit.points[2],hit.points[0])));
                n=crate::surface_bump::sample_texture_residual(n,geo,mapped.tangent.map(|v|v.map(f64::from)),uv,texture,0.,mapped.bump,mapped.residual);
            }
        }
        if dot(n,to_origin)<0.{n=n.map(|x|-x);}
    }
    let texel=hit.cpu_texture.and_then(|idx|textures.get(idx)).map_or([1.;4],|texture|{
        if let Some((p,n))=tri_sample{return crate::triplanar::sample(texture,p,n,false);}

        let uv=std::array::from_fn(|i|(1.-u-v)*hit.uv[0][i]+u*hit.uv[1][i]+v*hit.uv[2][i]);
        texture.sample(uv)
    });
    let object_sample=hit.object_field().map(|(field,corners)|{
        let point=std::array::from_fn(|i|((1.-u-v)*corners[0][i] as f64+u*corners[1][i] as f64+v*corners[2][i] as f64) as f32);
        (field,corners,field.sample(point))
    });
    if let Some((field,corners,sample))=object_sample {
        if let Some(ns)=hit.dielectric_normals {
            n=unit(std::array::from_fn(|i|ns[0][i]*(1.-u-v)+ns[1][i]*u+ns[2][i]*v));
            if dot(n,to_origin)<0.{n=n.map(|x|-x);}
        }
        n=field.perturb(n,hit.points,corners,sample);
    }
    let multiplier=object_sample.map_or(1.,|(field,_,sample)|field.multiplier(sample));
    let color=std::array::from_fn(|i|hit.material.base_color[i]*texel[i] as f64*multiplier);
    // First secondary tier: diffuse/emissive radiance at an actual closest
    // world-space hit; no recursive specular, textured hit or dielectric.
    let params=hit.material.bsdf;
    let tri_maps=tri_sample.and_then(|(p,n)|hit.triplanar.as_ref().and_then(|tri|tri.cpu_data)
        .and_then(|id|textures.get(id)).map(|t|crate::triplanar::sample(t,p,n,true)));
    let maps=tri_maps.or_else(||hit.mapped.as_ref().and_then(|m|m.cpu_data).and_then(|i|textures.get(i))
        .and_then(|texture|texture.mapping.covered(uv).then(||texture.sample_numeric_lod(uv,0.))));
    let secondary=Surface{enabled:true,model:if hit.material.pbr {Model::MetallicRoughness}else{Model::Conventional},
        roughness:maps.map_or(object_sample.map_or(params[0],|(field,_,sample)|field.roughness(params[0],sample)),|v|v[0] as f64),metallic:maps.map_or(params[1],|v|v[1] as f64),ior:params[2],specular:params[3],..Default::default()};
    let raw_visibility=maps.map_or(1.,|m|m[2] as f64);
    let cavity=hit.mapped.as_ref().map(|m|m.cavity).or_else(||hit.triplanar.as_ref().map(|m|m.cavity)).unwrap_or(0.);
    let occlusion=if cavity>0.{1.-f64::from(cavity-1.)*(1.-raw_visibility)}else{raw_visibility};
    let shaded_light=Light{ambient:light.ambient*occlusion,..light.clone()};
    let mut radiance=crate::lighting::shade_color(&secondary,&shaded_light,n,to_origin,color);
    let direct=crate::scene_lights::contribution_with_transparent_mask(&secondary,p,n,to_origin,color,lights,opaque,transparent,hit.receiver_mask);
    let linked_env=hit.receiver_sh0.map(|sh0|{let mut e=*environment;e[0]=sh0;e});
    let env=crate::environment::evaluate(linked_env.as_ref().unwrap_or(environment),n,to_origin).map(|v|v*occlusion);
    let diffuse=if hit.material.pbr {crate::pbr::indirect(&secondary,color,n,to_origin,env,[0.;3])}
        else {std::array::from_fn(|i|env[i]*color[i])};
    for i in 0..3 {radiance[i]+=direct[i]+diffuse[i]+hit.material.emission[i]*if hit.material.emission_follows_texture {texel[i] as f64}else{1.};}
    Some(radiance)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn reflected_radiance(
    point:[f64;3],normal:[f64;3],view:[f64;3],geometric:[f64;3],
    triangles:&[ReflectionTriangle],textures:&[crate::mesh_texture::Texture],light:&Light,lights:&[Resolved],
    environment:&crate::environment::Coefficients,opaque:&[Occluder],transparent:&[TransparentOccluder]
)->Option<[f64;3]> {
    let n=unit(normal);let v=unit(view);
    let direction=unit(std::array::from_fn(|i|2.*dot(n,v)*n[i]-v[i]));
    ray_radiance(point,direction,geometric,triangles,textures,light,lights,environment,opaque,transparent)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn ggx_specular(
    surface:&Surface,color:[f64;3],point:[f64;3],normal:[f64;3],view:[f64;3],geometric:[f64;3],samples:u32,
    triangles:&[ReflectionTriangle],textures:&[crate::mesh_texture::Texture],light:&Light,lights:&[Resolved],
    environment:&crate::environment::Coefficients,reflection:Option<&crate::environment::ReflectionMap>,
    opaque:&[Occluder],transparent:&[TransparentOccluder]
)->Option<[f64;3]> {
    let mut result=[0.;3];let mut hit_any=false;
    let phase=crate::pbr::ray_phase(point);
    for i in 0..samples {
        let u=(i as f64+0.5)/samples as f64;
        let v=(phase+i as f64*0.61803398875).fract();
        let Some((direction,weight))=crate::pbr::sample_ggx_reflection(surface,color,normal,view,u,v) else {continue;};
        if dot(direction,geometric)<=0. {continue;}
        let hit=ray_radiance(point,direction,geometric,triangles,textures,light,lights,environment,opaque,transparent);
        hit_any|=hit.is_some();
        let radiance=hit.unwrap_or_else(||reflection.map_or([0.;3],|r|r.evaluate(direction,direction,0.)));
        for j in 0..3 {result[j]+=weight[j]*radiance[j]/samples as f64;}
    }
    // If no real scene hit participated, keep the established environment
    // reflection result rather than changing legacy IBL on an empty scene.
    hit_any.then_some(result)
}


// Exact smooth dielectric refraction, matching WGSL's refract convention.
fn refract_direction(i:[f64;3],n:[f64;3],eta:f64)->Option<[f64;3]> {
    let ni=dot(n,i);
    let k=1.-eta*eta*(1.-ni*ni);
    if k<0. {None}else{Some(unit(std::array::from_fn(|j|eta*i[j]-(eta*ni+k.sqrt())*n[j])))}
}
fn reflect_direction(i:[f64;3],n:[f64;3])->[f64;3] {unit(std::array::from_fn(|j|i[j]-2.*dot(i,n)*n[j]))}
fn dielectric_fresnel(ci:f64,ct:f64,ei:f64,et:f64)->f64 {
    let rs=(ei*ci-et*ct)/(ei*ci+et*ct).max(1e-8);
    let rp=(et*ci-ei*ct)/(et*ci+ei*ct).max(1e-8);
    ((rs*rs+rp*rp)*0.5).clamp(0.,1.)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn refracted_radiance(point:[f64;3],view:[f64;3],normal:[f64;3],geometric:[f64;3],ior:f64,shell:u32,
    triangles:&[ReflectionTriangle],textures:&[crate::mesh_texture::Texture],light:&Light,lights:&[Resolved],
    environment:&crate::environment::Coefficients,reflection:Option<&crate::environment::ReflectionMap>,
    opaque:&[Occluder],transparent:&[TransparentOccluder])->[f64;3] {
    let geo=unit(geometric);let mut entry=unit(normal);let incident=unit(view.map(|x|-x));
    if dot(entry,incident)>0. {entry=entry.map(|x|-x);}
    if dot(entry,geo)<=0. {entry=geo;}
    let outside=|o,d| ray_radiance_origin(o,d,triangles,textures,light,lights,environment,opaque,transparent)
        .unwrap_or_else(||reflection.map_or([0.;3],|m|m.evaluate(d,d,0.)));
    let off=|p:[f64;3],n:[f64;3],v:f64|std::array::from_fn(|j|p[j]+n[j]*v);
    let mut initial=refract_direction(incident,entry,1./ior);
    if initial.is_some_and(|d|dot(d,geo)>=0.) {entry=geo;initial=refract_direction(incident,entry,1./ior);}
    let mut reflected_direction=reflect_direction(incident,entry);
    if dot(reflected_direction,geo)<=0. {reflected_direction=reflect_direction(incident,geo);}
    let reflected=outside(off(point,geo,0.02),reflected_direction);
    let Some(mut inside)=initial else{return reflected;};
    let f=dielectric_fresnel((-dot(incident,entry)).max(0.),(-dot(inside,entry)).max(0.),1.,ior);
    let mut result=reflected.map(|v|v*f);let mut energy=1.-f;let mut origin=off(point,geo,-0.02);
    for _ in 0..3 {
        let mut nearest=1e12;let mut hit=None;
        for tri in triangles.iter().filter(|t|t.dielectric_id==shell) {
            if let Some((t,u,v))=intersection(origin,inside,nearest,0.01,&tri.points){nearest=t;hit=Some((tri,u,v));}
        }
        let Some((tri,u,v))=hit else {break;};
        let q=off(origin,inside,nearest);
        let mut geo=unit(cross(sub(tri.points[1],tri.points[0]),sub(tri.points[2],tri.points[0])));
        if dot(geo,inside)>0. {geo=geo.map(|x|-x);}
        let raw=unit(cross(sub(tri.points[1],tri.points[0]),sub(tri.points[2],tri.points[0])));
        let mut n=tri.dielectric_normals.map_or(raw,|ns|unit(std::array::from_fn(|j|ns[0][j]*(1.-u-v)+ns[1][j]*u+ns[2][j]*v)));
        if let Some(normal_map)=tri.cpu_texture.and_then(|index|textures.get(index)) {
            let uv=std::array::from_fn(|i|tri.uv[0][i]*(1.-u-v)+tri.uv[1][i]*u+tri.uv[2][i]*v);
            if normal_map.mapping.covered(uv) {
                let basis=crate::normal_map::basis(tri.points,tri.uv.map(|v|normal_map.mapping.transform(v)));
                let texel=normal_map.sample(uv);
                if texel[3]>1e-8{n=crate::normal_map::apply(n,basis,[texel[0],texel[1],texel[2]],1.,false);}
            }
        }
        if dot(n,inside)>0. {n=n.map(|x|-x);}
        if dot(n,geo)<=0. {n=geo;}
        let mut exit=refract_direction(inside,n,ior);
        if exit.is_some_and(|d|dot(d,geo)>=0.) {n=geo;exit=refract_direction(inside,n,ior);}
        if let Some(direction)=exit {
            let f=dielectric_fresnel((-dot(inside,n)).max(0.),(-dot(direction,n)).max(0.),ior,1.);
            let rgb=outside(off(q,geo,-0.02),direction);
            for j in 0..3 {result[j]+=energy*(1.-f)*rgb[j];}
            energy*=f;
        }
        if energy<0.001 {break;}
        let reflected=reflect_direction(inside,n);
        inside=if dot(reflected,geo)>0. {reflected}else{reflect_direction(inside,geo)};
        origin=off(q,geo,0.02);
    }
    result
}

#[cfg(test)]
mod dielectric_tests {
    use super::*;
    #[test]
    fn exit_only_tangent_map_changes_actual_secondary_hit() {
        // Entry normal, shell geometry and target stay fixed. Change only
        // the normal map on the physical exit face and the hit moves to
        // the other colored half of the real target plane.
        let glass=ReflectionMaterial::from_surface(Some(&Surface{transmission:1.,..Default::default()}),false);
        let red=ReflectionMaterial::from_surface(Some(&Surface{color:[1.,0.,0.],emission:1.,..Default::default()}),false);
        let cyan=ReflectionMaterial::from_surface(Some(&Surface{color:[0.,1.,1.],emission:1.,..Default::default()}),false);
        let quad=|x0:f64,x1:f64,y0:f64,y1:f64,z:f64,m:ReflectionMaterial|[
            ReflectionTriangle::new([[x0,y0,z],[x1,y0,z],[x1,y1,z]],m),
            ReflectionTriangle::new([[x0,y0,z],[x1,y1,z],[x0,y1,z]],m)
        ];
        let mut geometry=Vec::new();
        for z in [0.,-1.] {let mut f=quad(-2.,2.,-2.,2.,z,glass);for t in &mut f {t.dielectric_id=1;}geometry.extend(f);}
        geometry.extend(quad(-10.,0.2,-10.,10.,-5.,red));geometry.extend(quad(0.2,10.,-10.,10.,-5.,cyan));
        let normal_map=crate::mesh_texture::Texture{levels:vec![],mapping:Default::default(),width:1,height:1,
            pixels:vec![[0.65,0.5,1.,1.]],uvs:std::sync::Arc::new(vec![])};
        let textures=[normal_map];
        let light=Light{ambient:0.,intensity:0.,fill:None,..Default::default()};
        let cast=|g:&[ReflectionTriangle]|refracted_radiance([0.,0.,0.],[0.,0.,1.],[0.,0.,1.],[0.,0.,1.],1.5,1,g,&textures,&light,&[],&[[0.;3];9],None,&[],&[]);
        let clear=cast(&geometry);
        geometry[2].uv=[[0.,0.],[1.,0.],[1.,1.]];geometry[3].uv=[[0.,0.],[1.,1.],[0.,1.]];
        geometry[2].cpu_texture=Some(0);geometry[3].cpu_texture=Some(0);
        let scratch=cast(&geometry);
        assert!(clear[0]>0.8 && clear[2]<0.1,"clear path {clear:?}");
        assert!(scratch[2]>0.8 && scratch[0]<0.1,"exit-only scratch path {scratch:?}");
    }
    #[test]
    fn two_interface_snell_and_total_internal_reflection() {
        let n=[0.,0.,1.];let i=unit([0.6,0.,-0.8]);
        let inside=refract_direction(i,n,1./1.5).unwrap();
        assert!((inside[0]-0.4).abs()<1e-12);
        let outside=refract_direction(inside,n,1.5).unwrap();
        assert!(outside.iter().zip(i).all(|(a,b)|(a-b).abs()<1e-12));
        assert!(refract_direction(unit([0.8,0.,-0.6]),n,1.5).is_none());
        assert!((dielectric_fresnel(1.,1.,1.,1.5)-0.04).abs()<1e-12);
    }
}
