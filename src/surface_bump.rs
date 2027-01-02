//! Opt-in surface differential bump. Numeric height is sampled at shading
//! time; no normal-map bake. Independent clean-room metric derivation.
use serde::{Deserialize,Serialize};
pub const FEATURE:&str="surface-gradient-bump.v1";
pub const RESIDUAL_FEATURE:&str="surface-gradient-bump-residual.v1";
pub const TRIPLANAR_FEATURE:&str="surface-gradient-bump-triplanar.v1";
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
pub struct Settings {
    #[serde(default="enabled_by_default",skip_serializing_if="enabled_is_default")]
    pub enabled:bool,
    /// Height offset magnitude in scene units, not texture pixels.
    pub distance:f64,
    /// Blend between the incoming normal and physically perturbed normal.
    pub strength:f64,
    /// Central-difference sample separation in selected mip texels.
    pub filter_width:f64,
    pub invert:bool,
}
fn enabled_by_default()->bool{true}
fn enabled_is_default(v:&bool)->bool{*v}
impl Default for Settings{fn default()->Self{Self{enabled:true,distance:1.,strength:1.,filter_width:1.,invert:false}}}
impl Settings {
    pub fn valid(self)->bool{(0. ..=100.).contains(&self.distance)&&(0. ..=1.).contains(&self.strength)&&(0.1 ..=8.).contains(&self.filter_width)}
    pub fn active(self)->bool{self.enabled&&self.valid()&&self.distance>0.&&self.strength>0.}
    pub fn pack(self)->[f32;3]{if !self.active(){return [0.;3];}[self.distance as f32*if self.invert{-1.}else{1.},self.strength as f32,self.filter_width as f32]}
}
type V=[f64;3];
fn dot(a:V,b:V)->f64{(0..3).map(|i|a[i]*b[i]).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn scale(a:V,s:f64)->V{a.map(|x|x*s)}
fn add(a:V,b:V)->V{std::array::from_fn(|i|a[i]+b[i])}
fn unit(a:V)->Option<V>{let len=dot(a,a).sqrt();(len.is_finite()&&len>1e-12).then(||scale(a,1./len))}
/// Reciprocal world tangent basis projected onto incoming shading normal.
/// Solves G·dP/du=dH/du, G·dP/dv=dH/dv, and G·N=0.
/// This preserves metric scaling and handedness; never normalize the
/// world derivatives before solving. Strength zero returns exact input.
pub fn perturb(n:V,geo:V,basis:[V;2],dh:[f64;2],settings:[f32;3])->V{
    let [distance,strength,_]=settings.map(f64::from);
    if distance==0.||strength<=0.||dh.iter().any(|x|!x.is_finite())||dh==[0.,0.]{return n;}
    let Some(base)=unit(n)else{return n};let [u,v]=basis;
    let a=cross(v,base);let b=cross(base,u);let det=dot(u,a);
    let limit=(dot(u,u)*dot(v,v)).sqrt()*1e-8;
    if !det.is_finite()||!limit.is_finite()||det.abs()<=limit.max(1e-12){return n;}
    let g=scale(add(scale(a,dh[0]),scale(b,dh[1])),1./det);
    let Some(q)=unit(add(base,scale(g,-distance)))else{return n};
    let Some(out)=unit(add(scale(base,1.-strength),scale(q,strength)))else{return n};
    // No shading-normal flip through the true surface. Preserve the incoming
    // normal for a singular or invalid perturbation; geometry stays unchanged.
    if dot(base,geo)*dot(out,geo)<=0.{return n;}out
}
/// Sample the existing resident numeric Height channel (raw alpha lane,
/// never premultiplied color). CPU renderer receives the original source UV
/// and uses the inverse linear mapping for symmetric transformed-UV taps.
pub(crate) fn sample_texture(n:V,geo:V,basis:[V;2],uv:[f64;2],texture:&crate::mesh_texture::Texture,lod:f64,settings:[f32;3])->V{
    sample_texture_residual(n,geo,basis,uv,texture,lod,settings,[0.;2])
}
/// Gradient of the actual geometry-realized normalized scalar field with
/// respect to the same transformed UV coordinates used by shader Height.
pub fn uv_gradient(uv:[[f64;2];3],realized:[f64;3])->Option<[f32;2]>{
    let a=[uv[1][0]-uv[0][0],uv[1][1]-uv[0][1]];
    let b=[uv[2][0]-uv[0][0],uv[2][1]-uv[0][1]];
    let h=[realized[1]-realized[0],realized[2]-realized[0]];
    let det=a[0]*b[1]-a[1]*b[0];
    if !det.is_finite()||det.abs()<1e-18{return None;}
    let q=[(h[0]*b[1]-h[1]*a[1])/det,(a[0]*h[1]-b[0]*h[0])/det].map(|v|v as f32);
    q.iter().all(|v|v.is_finite()&&v.abs()<=1e8).then_some(q)
}
pub(crate) fn sample_texture_residual(n:V,geo:V,basis:[V;2],uv:[f64;2],texture:&crate::mesh_texture::Texture,lod:f64,settings:[f32;3],realized:[f32;2])->V{

    if settings[0]==0.||settings[1]<=0.{return n;}
    let lod=lod.clamp(0.,texture.levels.len()as f64);
    let [_,w,h]=texture.level(lod.floor()as usize);let widths=[w,h].map(|v|v as f64);
    let (sin,cos)=texture.mapping.rotation_degrees.to_radians().sin_cos();
    let scale=texture.mapping.scale;
    if scale.iter().any(|x|x.abs()<1e-9){return n;}
    let inverse=|d:[f64;2]|[(d[0]*cos+d[1]*sin)/scale[0],(-d[0]*sin+d[1]*cos)/scale[1]];
    let delta=[settings[2]as f64*0.5/widths[0],settings[2]as f64*0.5/widths[1]];
    let derivative=std::array::from_fn(|i|{
        let mut d=[0.;2];d[i]=delta[i];let d=inverse(d);
        let lo=texture.sample_numeric_lod(std::array::from_fn(|j|uv[j]-d[j]),lod)[3] as f64;
        let hi=texture.sample_numeric_lod(std::array::from_fn(|j|uv[j]+d[j]),lod)[3] as f64;
        (hi-lo)/(2.*delta[i])
    });
    // Geometry already supplies its realized low-frequency/tapered slope.
    // Bump distance/strength controls only unresolved Height derivative.
    let derivative=if realized==[0.;2]{derivative}else{std::array::from_fn(|i|derivative[i]-f64::from(realized[i]))};
    perturb(n,geo,basis,derivative,settings)
}
/// Derivatives along the actual two triangle coordinates. Source position
/// and packed source normal interpolate in that same chart; finite
/// differences include blend-weight changes, not averaged RGB normals.
pub(crate) fn sample_triplanar(n:V,geo:V,points:[V;3],corners:[[f32;4];3],weights:[f64;3],texture:&crate::mesh_texture::Texture,settings:[f32;3],realized:[f32;3])->V{
    if settings[0]==0.||settings[1]<=0.{return n;}
    let src= corners.map(|v|[v[0],v[1],v[2]]);
    let ns=corners.map(|q|crate::triplanar::unpack_normal(q[3]));
    let bary=weights.map(|v|v as f32);
    let p: [f32;3]=std::array::from_fn(|i|(0..3).map(|j|src[j][i]*bary[j]).sum());
    let raw:[f32;3]=std::array::from_fn(|i|(0..3).map(|j|ns[j][i]*bary[j]).sum());
    let texel_rate=(texture.width as f32*texture.mapping.scale[0].abs()as f32).max(texture.height as f32*texture.mapping.scale[1].abs()as f32);
    let dh=std::array::from_fn(|k|{
        let i=k+1;let ep:[f32;3]=std::array::from_fn(|j|src[i][j]-src[0][j]);
        let en:[f32;3]=std::array::from_fn(|j|ns[i][j]-ns[0][j]);
        let rate=ep.iter().map(|v|v.abs()).fold(0f32,f32::max)*0.5*texel_rate;
        let step=(0.5*settings[2]/rate.max(1e-6)).clamp(1e-5,0.5);
        let offset=|sign:f32|crate::triplanar::sample(texture,std::array::from_fn(|j|p[j]+sign*step*ep[j]),
            std::array::from_fn(|j|raw[j]+sign*step*en[j]),true)[3];
        f64::from((offset(1.)-offset(-1.))/(2.*step) - (realized[i]-realized[0]))
    });
    let basis=std::array::from_fn(|i|std::array::from_fn(|j|points[i+1][j]-points[0][j]));
    perturb(n,geo,basis,dh,settings)
}
/// Animated Fractal Noise is still the exact certified stock generator.
/// Keyed opacity must remain fully opaque throughout the authored domain.
fn opaque_fractal(e:&crate::document::Effect)->bool{
    e.kind==crate::effects::FRACTAL_NOISE_ID&&e.enabled&&e.expressions.is_empty()
        &&crate::effects::valid(e)&&crate::effects::parameter(e,"opacity")==100.
        &&e.animation.get("opacity").is_none_or(|track|track.keys.iter().all(|key|key.value.as_f64()==Some(100.)))
}
/// Bounded live-composition route: one full-canvas opaque native solid with
/// precisely one certified Fractal Noise effect. No arbitrary alpha sources,
/// transforms, masks, parenting, external graph or shortened source domain.
fn opaque_fractal_composition(doc:&crate::document::Document,w:&crate::workflows::Workflow,node:&crate::workflows::Node)->bool{
    let Some(id)=node.item.as_deref()else{return false;};
    let Some(c)=doc.compositions.iter().find(|c|c.id==id)else{return false;};
    let [width,height]=crate::workflows::material_image_extent(w);
    if [c.width,c.height]!=[width,height]||c.working_space!="linear-srgb"||c.motion_blur.enabled||c.layers.len()!=1
        ||crate::node_graph::get_for_composition(doc,id).is_some()
        ||i128::from(c.duration.num)*i128::from(w.fps)<i128::from(c.duration.den)*i128::from(w.frames){return false;}
    let l=&c.layers[0];
    if l.effects.len()!=1||!opaque_fractal(&l.effects[0])||l.color_linear[3]!=1.
        ||c.layer_order.len()!=1||c.layer_order[0]!=l.id||crate::parenting::link(doc,&l.id).is_some(){return false;}
    let expected=crate::creative::solid(l.id.clone(),l.name.clone(),[width as f64,height as f64],[0.,0.],l.color_linear,None);
    let mut actual=l.clone();actual.effects.clear();actual==expected
}
/// The scalar height is the original resident image, not a baked RGB normal.
fn source(doc:&crate::document::Document,s:&crate::lighting::Surface)->crate::Result<()>{
    let fail=||crate::error("UNSUPPORTED_BUMP","Height","Shader Bump needs a source-free opaque stock Fractal Noise Image or one full-frame opaque live Fractal composition; animated numeric controls are allowed, opacity must remain 100 and expressions are not admitted");
    let reference=s.maps.workflow.get("Height").ok_or_else(fail)?;
    if s.maps.height.is_some()||s.maps.recipes.contains_key("Height"){return Err(fail());}
    let book=crate::workflows::read_material_book(doc).map_err(|_|fail())?;
    let (w,node,port)=crate::workflows::resolve_image_reference(&book,reference).map_err(|_|fail())?;
    if port!="Image"||node.muted||node.inputs.iter().any(Option::is_some)||node.timeline_inputs.iter().any(Option::is_some)||(node.kind!="composition"&&!node.timeline_inputs.is_empty())||node.motion.is_some()||node.instance!=crate::workflows::Instance::default()
        ||crate::workflows::material_image_extent(w).iter().any(|v|*v<2){return Err(fail());}
    let certified=if node.kind=="effect"&&node.item.is_none(){node.effect.as_ref().is_some_and(opaque_fractal)}
        else if node.kind=="composition"&&node.effect.is_none(){opaque_fractal_composition(doc,w,node)}else{false};
    if !certified{return Err(fail());}Ok(())
}
pub(crate) fn validate_model(doc:&crate::document::Document,s:&crate::lighting::Surface)->crate::Result<()>{
    let Some(b)=s.maps.bump else{return Ok(())};
    if !b.valid()||!doc.required_features.iter().any(|v|v==FEATURE){return Err(crate::error("INVALID_MATERIAL","Bump","Shader Bump requires bounded distance, strength, filter width, and surface-gradient-bump.v1"));}
    if !b.active()||!s.maps.has_height_source(){return Ok(());}
    if !s.enabled||s.model!=crate::lighting::Model::MetallicRoughness||s.mapping.has_transparent_border()||s.mapping.scale.iter().any(|v|v.abs()<1e-9)
        ||s.transmission!=0.||s.subsurface!=0.||s.emission!=0.||s.object_field.is_some(){return Err(crate::error("UNSUPPORTED_BUMP","Bump","Shader Bump first tier requires an opaque native PBR mesh with no transmission, subsurface or emission"));}
    if s.mapping.triplanar()&&(!doc.required_features.iter().any(|v|v==TRIPLANAR_FEATURE)||s.texture.is_none()||s.maps.workflow.contains_key("Image")){
        return Err(crate::error("UNSUPPORTED_BUMP","Bump","Triplanar shader Bump first tier needs an actual opaque native base still, Clamp/Repeat and triplanar-bump feature"));
    }
    if s.maps.displacement!=0.&&(!doc.required_features.iter().any(|v|v==RESIDUAL_FEATURE)
        ||s.maps.displacement_direction!=crate::lighting::DisplacementDirection::ClosedSurfaceNormal){
        return Err(crate::error("UNSUPPORTED_BUMP","Bump","Combined true Height and shader Bump requires residual-bump feature and certified Closed Surface Normal displacement"));
    }
    source(doc,s)
}
pub(crate) fn validate_runtime(doc:&crate::document::Document,s:&crate::lighting::Surface)->crate::Result<()>{
    if s.maps.active_bump().is_none(){return Ok(());}
    validate_model(doc,s)?;
    let id=crate::effects::FRACTAL_NOISE_ID;
    let fail=||crate::error("UNSUPPORTED_BUMP","Height","Enable the exact shipped stock Fractal Noise package before shading");
    let(plugin,enabled)=crate::plugin_api::external_effect_plugin(id).ok_or_else(fail)?;
    if !enabled{return Err(fail());}
    let shader=crate::plugin_api::load_gpu_effect_shader(&plugin).map_err(|_|fail())?;
    if !crate::plugin_api::matches_shipped_gpu_effect(&plugin,&shader){return Err(fail());}
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn projected_metric_linear_height_matches_reference_and_residual(){
        let width=128usize;let height=128usize;
        let texture=crate::mesh_texture::Texture{
            width,height,levels:vec![],uvs:vec![].into(),
            mapping:crate::mesh_texture::Mapping{projection:crate::mesh_texture::Projection::Triplanar,..Default::default()},
            pixels:(0..width*height).map(|i|[0.5,0.,1.,0.2+0.6*((i%width)as f32+0.5)/width as f32]).collect()
        };
        let pack=crate::triplanar::pack_normal([0.,0.,1.]);
        let corners=[[-0.5,-0.5,0.,pack],[0.5,-0.5,0.,pack],[-0.5,0.5,0.,pack]];
        let points=[[0.,0.,0.],[2.,0.,0.],[0.,4.,0.]];
        let n=[0.,0.,1.];let settings=Settings::default().pack();
        let a=sample_triplanar(n,n,points,corners,[0.4,0.3,0.3],&texture,settings,[0.;3]);
        let b=perturb(n,n,[[2.,0.,0.],[0.,4.,0.]],[0.3,0.],settings);
        assert!(a.iter().zip(b).all(|(a,b)|(a-b).abs()<1e-4),"{a:?} {b:?}");
        let residual=sample_triplanar(n,n,points,corners,[0.4,0.3,0.3],&texture,settings,[0.,0.3,0.]);
        assert!(residual.iter().zip(n).all(|(a,b)|(a-b).abs()<1e-4),"{residual:?}");
        let mut mirror=texture;mirror.mapping.scale=[-1.,1.];
        // Keep transformed UV address inside texture (offset 1) while reversing x.
        mirror.mapping.offset=[1.,0.];
        let mirrored=sample_triplanar(n,n,points,corners,[0.4,0.3,0.3],&mirror,settings,[0.;3]);
        assert!(mirrored[0]>0.1&&a[0]< -0.1&&(mirrored[2]-a[2]).abs()<1e-4);
    }

    #[test]
    fn resolution_metric_mirror_and_existing_normal_chain(){
        let n=[0.,0.,1.];let geo=n;
        let settings=Settings{distance:2.,..Default::default()}.pack();
        let max_error=std::cell::Cell::new(0.0f64);let close=|a:V,b:V|{let err=a.iter().zip(b).map(|(a,b)|(a-b).abs()).fold(0.,f64::max);max_error.set(max_error.get().max(err));assert!(err<2e-5,"{a:?} != {b:?}, f32 texture finite-difference error {err}");};
        let make=|w:usize,h:usize,mapping:crate::mesh_texture::Mapping|crate::mesh_texture::Texture{
            width:w,height:h,levels:vec![],uvs:vec![].into(),mapping,
            pixels:(0..w*h).map(|i|[0.5,0.,1.,(0.15+0.4*((i%w)as f64+0.5)/w as f64+0.2*(1.-((i/w)as f64+0.5)/h as f64))as f32]).collect()
        };
        let points=[[0.,0.,0.],[4.,0.,0.],[0.,8.,0.]];let uv=[[0.,0.],[1.,0.],[0.,1.]];
        let basis=crate::normal_map::basis(points,uv).unwrap();
        let target=unit([-0.2,-0.05,1.]).unwrap();
        for (w,h) in [(32,64),(128,128),(512,256)]{
            let mut t=make(w,h,Default::default());t.build_mips();
            close(sample_texture(n,geo,basis,[0.4,0.4],&t,0.,settings),target);
            close(sample_texture(n,geo,basis,[0.4,0.4],&t,2.,settings),target);
            let mirror=crate::mesh_texture::Mapping{scale:[-1.,1.],offset:[1.,0.],..Default::default()};
            let mirrored_basis=crate::normal_map::basis(points,uv.map(|q|mirror.transform(q))).unwrap();
            let m=make(w,h,mirror);
            close(sample_texture(n,geo,mirrored_basis,[0.4,0.4],&m,0.,settings),unit([0.2,-0.05,1.]).unwrap());
        }
        let base=crate::normal_map::apply(n,Some(basis),[0.65,0.45,0.98],1.,false);
        assert!(dot(base,n)>0.);
        assert_eq!(perturb(base,geo,basis,[0.,0.],settings),base);
        let chain=perturb(base,geo,basis,[0.4,0.2],settings);assert_ne!(chain,base);assert!(dot(chain,geo)>0.);
        assert_eq!(perturb(base,geo,basis,[0.4,0.2],[2.,0.,1.]),base);
        close(perturb(n,geo,basis,[0.4,0.2],[-2.,1.,1.]),unit([0.2,0.05,1.]).unwrap());
        eprintln!("Native CPU numeric texture metric normal maximum absolute component error {}",max_error.get());
    }
}
