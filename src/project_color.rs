//! Isolated working-primary pipeline foundation. Legacy authored RGB and
//! native contribution interchange remain linear 709/D65; explicitly selected
//! wide working primaries are used inside certified color compositing, never
//! merely relabeled output. GPU/3D/effects are fail-closed until qualified.
use crate::{document::{Document,Time},error,render::{self,Image,ImageRole},source_color::{self,Interpretation,Transform},color_finishing::{self,OutputProfile},Result};
use serde::{Deserialize,Serialize};

pub const FEATURE:&str="project-linear-working-space.v1";
pub const EXT:&str="org.aetherflow.project-linear-working-space";
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="kebab-case")]
pub enum WorkingSpace{
    #[default]
    LinearSrgb,
    SrgbEncoded,
    Rec709Encoded,
    LinearDisplayP3,
    LinearRec2020,
}
impl WorkingSpace{
    pub const ALL:[Self;5]=[Self::LinearSrgb,Self::SrgbEncoded,Self::Rec709Encoded,Self::LinearDisplayP3,Self::LinearRec2020];
    pub fn id(self)->&'static str{match self{Self::LinearSrgb=>"linear-srgb",Self::SrgbEncoded=>"srgb-encoded",Self::Rec709Encoded=>"rec709-encoded",Self::LinearDisplayP3=>"linear-display-p3",Self::LinearRec2020=>"linear-rec2020"}}
    pub fn label(self)->&'static str{match self{Self::LinearSrgb=>"Linear sRGB / Rec.709 · D65",Self::SrgbEncoded=>"sRGB IEC 61966-2-1 · encoded 2D processing",Self::Rec709Encoded=>"Rec.709 camera transfer · encoded 2D processing",Self::LinearDisplayP3=>"Linear Display P3 · D65",Self::LinearRec2020=>"Linear Rec.2020 · D65"}}
    pub fn encoded(self)->bool{matches!(self,Self::SrgbEncoded|Self::Rec709Encoded)}
    fn output_encoding(self)->OutputProfile{match self{Self::LinearSrgb=>OutputProfile::Linear709,Self::SrgbEncoded=>OutputProfile::Srgb,Self::Rec709Encoded=>OutputProfile::Rec709,Self::LinearDisplayP3=>OutputProfile::LinearP3,Self::LinearRec2020=>OutputProfile::Linear2020}}
    fn input_encoding(self)->Interpretation{match self{Self::LinearSrgb=>Interpretation::Linear709,Self::SrgbEncoded=>Interpretation::Srgb,Self::Rec709Encoded=>Interpretation::Rec709,Self::LinearDisplayP3=>Interpretation::LinearP3,Self::LinearRec2020=>Interpretation::Linear2020}}
}
#[derive(Clone,Copy,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
struct Settings{version:u32,working_space:WorkingSpace}
pub fn working_space(doc:&Document)->Result<WorkingSpace>{
    let Some(value)=doc.extensions.get(EXT)else{return Ok(WorkingSpace::LinearSrgb)};
    let s:Settings=serde_json::from_value(value.clone()).map_err(|e|error("INVALID_PROJECT_COLOR",EXT,&e.to_string()))?;
    if s.version!=1||s.working_space==WorkingSpace::LinearSrgb{return Err(error("INVALID_PROJECT_COLOR",EXT,"Invalid explicit project working-space settings"));}Ok(s.working_space)
}
pub(crate) fn active(doc:&Document)->bool{doc.extensions.contains_key(EXT)}
/// Named native primary conversion and (only in explicit encoded 2D
/// modes) native transfer encoding. Signed extension matches the existing
/// source decoder; no output clipping during processing.
pub fn from_canonical_rgb(space:WorkingSpace,linear709:[f32;3])->[f32;3]{
    if space==WorkingSpace::LinearSrgb{return linear709;}
    if space.encoded(){
        let encoded=color_finishing::reference_encode(space.output_encoding(),linear709.map(f32::abs));
        return std::array::from_fn(|i|encoded[i].copysign(linear709[i]));
    }
    color_finishing::reference_encode(space.output_encoding(),linear709)
}
pub fn to_canonical_rgb(space:WorkingSpace,working:[f32;3])->[f32;3]{
    if space==WorkingSpace::LinearSrgb{working}else{Transform::from_mode(space.input_encoding()).expect("native named source").oracle(working)}
}
fn color_sample(space:WorkingSpace,p:[f32;4],to_working:bool)->[f32;4]{
    let alpha=p[3];
    // Primary matrices commute with premultiplication; transfer curves do
    // not. Explicit encoded 2D processing converts straight color, then
    // premultiplies again. Never gamma-transform alpha.
    if alpha==0.{return [0.,0.,0.,alpha];}
    let rgb=if space.encoded(){[p[0]/alpha,p[1]/alpha,p[2]/alpha]}else{[p[0],p[1],p[2]]};
    let c=if to_working{from_canonical_rgb(space,rgb)}else{to_canonical_rgb(space,rgb)};
    let c=if space.encoded(){c.map(|v|v*alpha)}else{c};
    [c[0],c[1],c[2],alpha]
}
fn unsupported(path:&str,message:&str)->crate::Error{error("UNSUPPORTED_PROJECT_WORKING_SPACE",path,message)}
/// Initial certified scope: independent CPU 2D still/solid compositions,
/// explicit8/16/32 processing, no nonlinear color effects, no data role,
/// no nested comp, no active graph, no 3D. Reject unsupported additions at
/// document validation time, before any silent fixed-gamut render.
fn native_scene_scope(c:&crate::document::Composition)->bool{c.layers.iter().any(|l|l.scene_3d||l.camera.is_some()||l.light.is_some())}
fn certify(doc:&Document)->Result<()>{
    let space=working_space(doc)?;
    if !crate::precision::explicit(doc){return Err(unsupported(EXT,"Choose explicit 8, 16 or 32 bpc processing before selecting a new working encoding/primary basis"));}
    for c in &doc.compositions{
        if u64::from(c.width)*u64::from(c.height)>crate::document::MAX_PIXELS as u64||c.motion_blur.enabled
            ||crate::node_graph::get_for_composition(doc,&c.id).is_some_and(|g|g.enabled){
            return Err(unsupported(&c.id,"Working-space foundation supports bounded independent 2D compositions without motion blur or active node graphs"));
        }
        if native_scene_scope(c){
            if !space.encoded(){return Err(unsupported(&c.id,"Physical 3D lighting currently requires linear sRGB/Rec.709 primaries. Linear P3/2020 lighting is unqualified"));}
            // Same primaries, real native scene in canonical linear D65.
            // No per-layer encoded effects, precomps in material/source
            // slots, or interleaved 2D backdrop interaction in this pilot.
            for l in &c.layers{
                if !(l.scene_3d||l.camera.is_some()||l.light.is_some())||l.blend!="normal"||!l.effects.is_empty()||!l.masks.is_empty()||l.matte.is_some()||l.edge_feather!=0.
                    ||l.source.as_ref().is_some_and(|id|doc.compositions.iter().any(|child|&child.id==id)||doc.assets.iter().any(|a|&a.id==id&&a.kind=="video")){
                    return Err(unsupported(&l.id,"Encoded SDR scene boundary admits a pure native 3D composition; nest that scene into a 2D composite. Interleaved 2D, 3D layer effects, video and nested scene source planes are unqualified"));
                }
            }
            continue;
        }
        for l in &c.layers{
            if l.kind!="solid"||l.scene_3d||l.camera.is_some()||l.light.is_some()||l.object_transform.is_some()
                ||l.extrusion.is_some()||l.material.is_some()||l.effects.iter().any(|e|!working_effect_kind(&e.kind))||!l.modifiers.is_empty()
                ||l.matte.is_some()||!l.masks.is_empty()||l.edge_feather!=0.||l.shape.is_some()||l.path_style.is_some()
                ||crate::parenting::link(doc,&l.id).is_some()||crate::roto::attached(doc,l){
                return Err(unsupported(&l.id,"Working-space 2D pilot admits plain 2D solids/still sources only; unqualified effect packages, 3D, masks/mattes, vector styles and parenting are not qualified"));
            }
            if let Some(id)=l.source.as_ref(){
                if doc.compositions.iter().any(|child|&child.id==id){continue;}
                let item=doc.assets.iter().find(|a|&a.id==id).ok_or_else(||unsupported(&l.id,"Nested or unresolved sources are not qualified"))?;
                if item.kind=="solid"&&item.shape.is_none()&&item.path_geometry.is_none(){continue;}
                if item.kind=="video"&&crate::video_input_color::explicit(doc,id){continue;}
                if item.kind!="image"||!source_color::eligible(item)||source_color::interpretation(doc,id)==Interpretation::PreserveRgb{
                    return Err(unsupported(&l.id,"Select an ordinary color still; video, vector, numeric Preserve RGB and other source families are not qualified"));
                }
            }
        }
    }
    Ok(())
}
pub(crate) fn validate(doc:&Document)->Result<()>{
    let enrolled=doc.required_features.iter().any(|f|f==FEATURE);
    if active(doc)!=enrolled{return Err(error("INVALID_PROJECT_COLOR",EXT,"Project working-space feature and settings must agree"));}
    if active(doc){working_space(doc)?;certify(doc)?;}
    Ok(())
}
/// Certified native effects are basis-independent premultiplied operations
/// on selected working values, with no fixed luminance/color-space math.
/// Exact bundled shader/manifest admission checked at actual execution.
pub(crate) fn working_effect_kind(kind:&str)->bool{
    matches!(kind,"invert"|"studio.aetherflow.invert"|"blur"|"com.aetherflow.builtin.blur")
}
pub(crate) fn exact_working_effect_package(plugin:&crate::plugin_api::RegisteredPlugin,shader:&str)->bool{
    working_effect_kind(&plugin.manifest.id)&&crate::plugin_api::matches_shipped_gpu_effect(plugin,shader)
}
fn certify_effect_runtime(e:&crate::document::Effect)->Result<()>{
    let package=crate::plugin_api::external_replacement_for_legacy_effect(&e.kind).unwrap_or(&e.kind);
    let (plugin,enabled)=crate::plugin_api::external_effect_plugin(package).ok_or_else(||unsupported(&e.kind,"Certified working-color effect package is not installed"))?;
    let shader=crate::plugin_api::load_gpu_effect_shader(&plugin).map_err(|e|unsupported(package,&e.to_string()))?;
    if !enabled||!exact_working_effect_package(&plugin,&shader){return Err(unsupported(package,"Only exact enabled shipped Invert/Blur packages are certified in selected working space"));}
    Ok(())
}
fn working_cpu_effects(doc:&Document,image:&mut Image,effects:&[crate::document::Effect],cancelled:&dyn Fn()->bool)->Result<()>{
    for e in effects.iter().filter(|e|e.enabled){
        render::check_cancelled(cancelled)?;certify_effect_runtime(e)?;
        let e=crate::effects::animated(e,image.time);let a=e.amount as f32;
        if !a.is_finite()||!e.params.is_empty(){return Err(unsupported(&e.kind,"Unqualified sampled working-color effect parameters"));}
        match e.kind.as_str(){
            "invert"|"studio.aetherflow.invert" if (0. ..=1.).contains(&a)=>{
                for p in &mut image.pixels{for i in 0..3{p[i]=(p[i]*(1.-a)+(p[3]-p[i])*a).clamp(0.,p[3]);}}
            }
            "blur"|"com.aetherflow.builtin.blur" if (0. ..=100.).contains(&a)=>{
                image.pixels=crate::effects::blur(&image.pixels,image.width as usize,image.height as usize,a.round()as usize);
            }
            _=>return Err(unsupported(&e.kind,"Effect or sampled amount not certified")),
        }
        for p in &mut image.pixels{crate::precision::pixel(doc,p);}
    }
    Ok(())
}
// The established native source renderer isolates a parent layer by altering
// its transient composition view. Nested source render must recover the full
// original project (not that isolation or fixed SDR canonical clone). This
// scope is synchronous, thread-local, RAII-restored, never serialized.
thread_local!{static NESTED_PROJECT:std::cell::RefCell<Option<std::sync::Arc<Document>>>=const{std::cell::RefCell::new(None)};}
struct NestedScope(bool);
impl NestedScope{fn enter(doc:&Document)->Self{Self(NESTED_PROJECT.with(|p|{let mut p=p.borrow_mut();if p.is_some(){false}else{*p=Some(std::sync::Arc::new(doc.clone()));true}}))}}
impl Drop for NestedScope{fn drop(&mut self){if self.0{NESTED_PROJECT.with(|p|*p.borrow_mut()=None);}}}
pub(crate) fn child_document(doc:&Document,id:&str)->Document{
    let mut child=NESTED_PROJECT.with(|p|p.borrow().as_ref().map(|d|d.as_ref().clone())).unwrap_or_else(||doc.clone());
    child.active_composition=Some(id.to_owned());child
}
fn canonical_interchange(doc:&Document)->Document{
    let mut copy=doc.clone();copy.extensions.remove(EXT);copy.required_features.retain(|f|f!=FEATURE);copy
}
/// One project-owned edit; do not rewrite authored colors or per-comp legacy
/// serialization strings. Reverting to sRGB removes only the new feature
/// and setting. Document validation prevents editing into unsupported scope.
pub fn set(doc:&Document,space:WorkingSpace)->Result<Document>{
    if space==WorkingSpace::LinearSrgb{let copy=canonical_interchange(doc);copy.validate()?;return Ok(copy);}
    doc.validate()?;
    // Validate the requested candidate, never the old/default mode scope.
    let mut next=doc.clone();
    next.extensions.insert(EXT.into(),serde_json::to_value(Settings{version:1,working_space:space}).expect("typed project working space"));
    crate::editor::feature(&mut next,FEATURE);
    next.validate()?;Ok(next)
}
pub(crate) fn refuse_unqualified(doc:&Document,route:&str)->Result<()>{
    if active(doc){return Err(unsupported(route,"Selected project working primaries require the certified CPU color compositor. This render route is not yet qualified."));}Ok(())
}
/// Native layer contributions already contain decoded colors, spatial
/// coverage and alpha in the canonical interchange. Color operations in
/// this certified scope are compositing blends; evaluate those in the
/// explicit selected primary basis then convert once back at the existing
/// display/output boundary. Existing OutputProfile choice remains separate.
pub(crate) fn render_cpu(doc:&Document,time:Time,nesting:usize,cancelled:&dyn Fn()->bool)->Result<Image>{
    if nesting>=8{return Err(error("LIMIT_EXCEEDED","composition","nesting limit"));}
    validate(doc)?;let _scope=NestedScope::enter(doc);let space=working_space(doc)?;
    let time=time.validated()?;let c=doc.composition();
    if time.num<0||!time.compare(c.duration).is_lt(){return Err(error("TIME_OUT_OF_RANGE","time","composition range is [0,duration)"));}
    render::check_cancelled(cancelled)?;
    let mut canonical=canonical_interchange(doc);
    // Source decoding/filtering is performed in signed FP32 canonical
    // interchange before entering the selected working gamut. Integer
    // project precision quantizes only after conversion, not beforehand
    // in the smaller canonical gamut.
    crate::precision::set(&mut canonical,32)?;
    if native_scene_scope(c){
        // Existing same-primary physical scene renderer only. Convert the
        // whole scene result at compositor boundary, never light/shadow math.
        let mut image=render::at_time_inner_cancelable(&canonical,time,nesting,cancelled)?;
        for pixel in &mut image.pixels{*pixel=color_sample(space,*pixel,true);crate::precision::pixel(doc,pixel);*pixel=color_sample(space,*pixel,false);}
        return Ok(image);
    }
    let mut pixels=vec![[0.;4];c.width as usize*c.height as usize];
    for id in &c.layer_order{
        let l=c.layers.iter().find(|l|&l.id==id).ok_or_else(||unsupported(id,"Missing layer order reference"))?;
        if !crate::evaluate::layer_enabled_in_scope(doc,l,time){continue;}
        render::check_cancelled(cancelled)?;
        // Isolate source coverage without effects; run supported native
        // effects on selected working values before the layer blend.
        let slot=canonical.composition().layers.iter().position(|q|&q.id==id).expect("validated layer");
        let effects=std::mem::take(&mut canonical.composition_mut().layers[slot].effects);
        let result=render::render_layer_contribution_at_depth_cancelable(&canonical,&c.id,id,time,nesting,cancelled).map(|x|x.image);
        canonical.composition_mut().layers[slot].effects=effects;
        let mut contribution=result?;
        if contribution.role!=ImageRole::Color||contribution.pixels.len()!=pixels.len(){return Err(unsupported(id,"Color working compositor refused non-color/mismatched contribution"));}
        for p in &mut contribution.pixels{*p=color_sample(space,*p,true);crate::precision::pixel(doc,p);}
        contribution.time=l.render_time.unwrap_or(time);working_cpu_effects(doc,&mut contribution,&l.effects,cancelled)?;
        for (i,(dst,working_src)) in pixels.iter_mut().zip(contribution.pixels).enumerate(){
            if i.is_multiple_of(16_384){render::check_cancelled(cancelled)?;}
            render::blend_pixel(dst,working_src,&l.blend);
            crate::precision::pixel(doc,dst);
        }
    }
    for (i,p) in pixels.iter_mut().enumerate(){
        if i.is_multiple_of(16_384){render::check_cancelled(cancelled)?;}
        *p=color_sample(space,*p,false);
        if p.iter().any(|p|!p.is_finite()){return Err(unsupported(&c.id,"Nonfinite color in working-primary conversion"));}
    }
    Ok(Image{role:ImageRole::Color,width:c.width,height:c.height,time,pixels})
}

/// The same actual native layer source evaluator and existing GPU blend
/// kernels, with explicit resident color-space/precision boundaries.
pub(crate) fn render_gpu(doc:&Document,time:Time,nesting:usize,cancelled:&dyn Fn()->bool)->Result<crate::gpu_frame::GpuFrame>{
    if nesting>=8{return Err(error("LIMIT_EXCEEDED","composition","nesting limit"));}
    validate(doc)?;let _scope=NestedScope::enter(doc);let space=working_space(doc)?;let time=time.validated()?;let c=doc.composition();
    if time.num<0||!time.compare(c.duration).is_lt(){return Err(error("TIME_OUT_OF_RANGE","time","composition range is [0,duration)"));}
    render::check_cancelled(cancelled)?;
    let mut canonical=canonical_interchange(doc);crate::precision::set(&mut canonical,32)?;
    let depth=crate::precision::depth(doc)as u8;
    if native_scene_scope(c){
        let scene=render::at_time_gpu_depth_cancelable(&canonical,time,nesting,cancelled)?;
        let working=crate::gpu_project_color::convert(&scene,space,true,depth,cancelled)?;
        return crate::gpu_project_color::convert(&working,space,false,32,cancelled);
    }
    let mut canvas=crate::gpu_compositor::GpuCanvas::new(c.width,c.height,time,depth,depth==32)?;
    for id in &c.layer_order{
        let l=c.layers.iter().find(|l|&l.id==id).ok_or_else(||unsupported(id,"Missing layer order reference"))?;
        if !crate::evaluate::layer_enabled_in_scope(doc,l,time){continue;}
        render::check_cancelled(cancelled)?;
        let mut source=l.clone();source.effects.clear();
        let frame=render::gpu_layer_frame_depth(&canonical,&source,time,nesting,render::RenderTarget::full(c),cancelled)?.ok_or_else(||unsupported(id,"No resident native 2D contribution"))?;
        let mut working=crate::gpu_project_color::convert(&frame,space,true,depth,cancelled)?;
        let effects=l.effects.iter().filter(|e|e.enabled).cloned().collect::<Vec<_>>();
        if !effects.is_empty(){working=crate::gpu_effects::apply_exact_working_chain_frame(&working,&effects,depth as u32,cancelled)?.0;}
        canvas.blend_frame(&working,&l.blend,cancelled)?;
    }
    // After quantized working math, preserve signed HDR canonical values
    // for downstream display/output; do not clamp them in smaller gamut.
    crate::gpu_project_color::convert(&canvas.finish()?,space,false,32,cancelled)
}

#[cfg(any(test,afs_project_working_color_diagnostic))]
mod tests{
    use super::*;use crate::{editor,export,session::{Session,Command}};
    fn t()->Time{Time::new(0,1).unwrap()}
    fn close(a:[f32;3],b:[f32;3]){for i in 0..3{assert!((a[i]-b[i]).abs()<3e-6,"RGB mismatch {a:?} {b:?}");}}
    #[cfg_attr(test,test)]
    pub(super) fn matrix_roundtrip_signed_alpha_and_existing_profile_reference(){
        for (space,red) in [(WorkingSpace::LinearDisplayP3,[1.2249402,-0.042056955,-0.019637554]),(WorkingSpace::LinearRec2020,[1.660491,-0.124550475,-0.018150763])]{
            close(to_canonical_rgb(space,[1.,0.,0.]),red);
            close(from_canonical_rgb(space,red),[1.,0.,0.]);
            for x in [[0.18;3],[-0.2,0.35,4.2],[1.5,-0.75,0.025],[0.,0.,0.]]{
                close(to_canonical_rgb(space,from_canonical_rgb(space,x)),x);
                let p=[x[0]*0.3,x[1]*0.3,x[2]*0.3,0.3];let q=color_sample(space,color_sample(space,p,true),false);
                close([q[0],q[1],q[2]],[p[0],p[1],p[2]]);assert_eq!(q[3].to_bits(),p[3].to_bits());
            }
        }
        // Existing source interpretation is not re-labeled as the target:
        // its signed canonical intermediate round trips through target P3.
        let decoded=Transform::from_mode(Interpretation::DisplayP3).unwrap().oracle([1.,0.,0.]);
        close(from_canonical_rgb(WorkingSpace::LinearDisplayP3,decoded),[1.,0.,0.]);
        eprintln!("named D65 primary reference, signed HDR, neutral and alpha roundtrip passed");
    }
    fn fixture()->Document{Document::parse(include_bytes!("../examples/two-solids.json")).unwrap()}
    fn multiply_reference(space:WorkingSpace)->[f32;3]{
        // Independent f64 reference from published D65 linear primary
        // transforms: opaque blue backdrop + half-alpha red Multiply.
        let (red,blue,back) = match space {
            WorkingSpace::LinearDisplayP3=>([0.8224619687,0.03319419885,0.01708263072],[0.,0.,0.9105199286],[[1.224940176,-0.224940176,0.],[-0.042056955,1.042056955,0.],[-0.019637554,-0.078636046,1.0982736]]),
            WorkingSpace::LinearRec2020=>([0.6274038959,0.0690972894,0.0163914389],[0.0433130657,0.0113623156,0.8955952532],[[1.660491002,-0.587641139,-0.072849863],[-0.124550475,1.132899897,-0.008349423],[-0.018150763,-0.100578898,1.118729661]]),
            _=>unreachable!(),
        };
        let w=std::array::from_fn::<f64,3,_>(|i|0.5*blue[i]+0.5*red[i]*blue[i]);
        std::array::from_fn(|i|(0..3).map(|j|back[i][j]*w[j]).sum::<f64>()as f32)
    }
    #[cfg_attr(test,test)]
    pub(super) fn actual_native_working_blends_differ_and_legacy_no_change(){
        let legacy=fixture();assert_eq!(set(&legacy,WorkingSpace::LinearSrgb).unwrap(),legacy);assert!(set(&legacy,WorkingSpace::LinearDisplayP3).is_err());
        let before=render::at_time(&legacy,t()).unwrap();let exact=render::at_time(&set(&legacy,WorkingSpace::LinearSrgb).unwrap(),t()).unwrap();assert_eq!(before.pixels,exact.pixels);
        let mut d=legacy.clone();crate::precision::set(&mut d,32).unwrap();
        d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-red").unwrap().blend="multiply".into();editor::feature(&mut d,"blend-mattes.v1");d.validate().unwrap();
        let mut actual=vec![];
        for space in [WorkingSpace::LinearDisplayP3,WorkingSpace::LinearRec2020]{
            let working=set(&d,space).unwrap();assert_eq!(working.compositions,d.compositions);
            let img=render::at_time(&working,t()).unwrap();
            let p=img.pixels[0];close([p[0],p[1],p[2]],multiply_reference(space));assert_eq!(p[3],1.);
            close([img.pixels[2][0],img.pixels[2][1],img.pixels[2][2]],[0.,0.,1.]);
            actual.push(p);
            assert_eq!(set(&working,WorkingSpace::LinearSrgb).unwrap(),d);
        }
        assert_ne!(actual[0],actual[1]);assert_ne!(actual[0],[0.,0.,0.5,1.]);
        eprintln!("actual native half-alpha red/blue Multiply in P3/2020, canonical output {:?}",actual);
    }
    #[cfg_attr(test,test)]
    pub(super) fn actual_color_still_source_to_working_to_png16_delivery(){
        let root=std::env::temp_dir().join(format!("afs-working-gamut-{}",uuid::Uuid::new_v4()));std::fs::create_dir_all(&root).unwrap();
        let path=root.join("wide-red.png");image::RgbaImage::from_pixel(2,2,image::Rgba([255,0,0,128])).save(&path).unwrap();
        let mut d=editor::blank();d.assets.clear();{let c=d.composition_mut();c.width=2;c.height=2;c.layers.clear();c.layer_order.clear();}
        let item=crate::media::import(&path,&root,"wide-red".into()).unwrap();d.assets.push(item);editor::feature(&mut d,"project-items.v1");editor::feature(&mut d,"media-sources.v1");
        crate::precision::set(&mut d,32).unwrap();source_color::set(&mut d,"wide-red",Interpretation::DisplayP3).unwrap();
        let (_id,Command::ReplaceDocument{document})=editor::instance(&d,"wide-red").unwrap()else{panic!()};
        let d=set(&document,WorkingSpace::LinearDisplayP3).unwrap();
        let canonical=Transform::from_mode(Interpretation::DisplayP3).unwrap().oracle([1.,0.,0.]);
        for depth in [8,16,32]{
            let mut precision=d.clone();crate::precision::set(&mut precision,depth).unwrap();precision.validate().unwrap();
            let img=render::at_time(&precision,t()).unwrap();let p=img.pixels[0];let alpha=128./255.;
            close([p[0],p[1],p[2]],canonical.map(|x|x*alpha));assert!((p[3]-alpha).abs()<1e-6);
            let png=export::image_bytes_profile(&img,export::ImageFormat::Png16,OutputProfile::DisplayP3,None).unwrap();
            let rgba=image::load_from_memory(&png).unwrap().to_rgba16();let sample=rgba.get_pixel(0,0).0;
            assert!(sample[0]>=65533&&sample[1]<=2&&sample[2]<=2&&sample[3]==32896,"P3 output not relabeling canonical RGB: {sample:?}");
            let display=export::image_bytes_profile(&img,export::ImageFormat::Png16,OutputProfile::Srgb,None).unwrap();
            assert_eq!(image::load_from_memory(&display).unwrap().to_rgba16().get_pixel(0,0).0[3],sample[3]);
            eprintln!("actual native Display P3 still → selected P3 {depth}bpc processing → P3 PNG16 {:?}",sample);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[cfg_attr(test,test)]
    pub(super) fn native_explicit_srgb_rec709_encoded_sdr_processing_depth(){
        let mut d=fixture();
        d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-blue").unwrap().color_linear=[0.,0.,0.,1.];
        d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-red").unwrap().color_linear=[0.18,0.18,0.18,1.];
        let mut observed=Vec::new();
        for depth in [8,16,32]{
            crate::precision::set(&mut d,depth).unwrap();
            for space in [WorkingSpace::SrgbEncoded,WorkingSpace::Rec709Encoded]{
                let working=set(&d,space).unwrap();let out=render::at_time(&working,t()).unwrap();let p=out.pixels[0];assert_eq!(p[3],1.);
                let s:f64=0.18;
                let encoded=if space==WorkingSpace::SrgbEncoded{1.055*s.powf(1./2.4)-0.055}else{1.099*s.powf(0.45)-0.099};
                let q=|v:f64|if depth==32{v}else{let levels=if depth==8{255.}else{65535.};(v*levels).round()/levels};
                let blend=q(q(encoded)*q(0.5));
                let reference=if space==WorkingSpace::SrgbEncoded{if blend<=0.04045{blend/12.92}else{((blend+0.055)/1.055).powf(2.4)}}else{if blend<=0.081{blend/4.5}else{((blend+0.099)/1.099).powf(1./0.45)}};
                assert!(p[..3].iter().all(|v|(*v as f64-reference).abs()<3e-6),"encoded {space:?} {depth} bpc reference {reference} vs {p:?}");
                observed.push((depth,space,p[0]));
            }
        }
        assert_ne!(observed[0].2,observed[1].2);assert_ne!(observed[0].2,observed[4].2);
        eprintln!("actual SDR working transfer/precision results {observed:?}; output/display still distinct");
    }
    #[cfg_attr(test,test)]
    pub(super) fn actual_native_resident_gpu_color_parity(){
        let mut d=fixture();crate::precision::set(&mut d,32).unwrap();
        d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-red").unwrap().blend="multiply".into();editor::feature(&mut d,"blend-mattes.v1");
        let mut count=0;
        for space in [WorkingSpace::SrgbEncoded,WorkingSpace::Rec709Encoded,WorkingSpace::LinearDisplayP3,WorkingSpace::LinearRec2020]{for depth in [8,16,32]{
            crate::precision::set(&mut d,depth).unwrap();let working=set(&d,space).unwrap();
            let cpu=render::at_time(&working,t()).unwrap();crate::gpu_frame::reset_cpu_image_upload_calls();
            let resident=render::at_time_gpu_cancelable(&working,t(),&||false).unwrap();assert_eq!(resident.depth(),32);assert!(resident.hdr());
            assert_eq!(crate::gpu_frame::cpu_image_upload_calls(),0,"native GPU no CPU frame fallback");let gpu=resident.readback_image().unwrap();
            let max=cpu.pixels.iter().zip(&gpu.pixels).flat_map(|(a,b)|a.iter().zip(b).map(|(x,y)|(x-y).abs())).fold(0f32,f32::max);
            assert!(max<0.00004,"{space:?}/{depth} native CPU/GPU {max} {:?} vs {:?}",cpu.pixels[0],gpu.pixels[0]);
            let preview=render::at_time_gpu_preview_cancelable(&working,t(),2,&||false).unwrap().readback_image().unwrap();
            let expected=crate::gpu_resample::resize_box(&resident,preview.width,preview.height,&||false).unwrap().readback_image().unwrap();assert_eq!(preview.pixels,expected.pixels);
            let view=render::viewport_gpu_cancelable(&working,t(),[0.,0.],1.,[cpu.width,cpu.height],&||false).unwrap().readback_image().unwrap();assert_eq!(view.pixels,gpu.pixels);
            count+=1;eprintln!("resident {space:?}/{depth}: max canonical CPU/GPU error {max:.8}, preview and viewport exact");
        }}
        assert_eq!(count,12);
        // Actual assumed input decoded still + working transfer + delivery;
        // no CPU pixel compositor or signed canonical clamp.
        let root=std::env::temp_dir().join(format!("afs-gpu-assumed-{}",uuid::Uuid::new_v4()));std::fs::create_dir_all(&root).unwrap();
        let path=root.join("untagged.png");image::RgbaImage::from_pixel(2,2,image::Rgba([128,64,200,128])).save(&path).unwrap();
        let mut q=editor::blank();q.assets.clear();{let c=q.composition_mut();c.width=2;c.height=2;c.layers.clear();c.layer_order.clear();}
        q=crate::assumed_input::set(&q,crate::assumed_input::AssumedInputSpace::Rec709).unwrap();let prepared=crate::media::PreparedImport::prepare_with_input_color(&path,&root,true).unwrap();
        let(q,id,_)=prepared.install(&q).unwrap();prepared.commit();assert_eq!(source_color::interpretation(&q,&id),Interpretation::Rec709);
        let(_id,Command::ReplaceDocument{document})=editor::instance(&q,&id).unwrap()else{panic!()};let mut q=document;
        for depth in [8,16,32]{crate::precision::set(&mut q,depth).unwrap();let working=set(&q,WorkingSpace::SrgbEncoded).unwrap();let cpu=render::at_time(&working,t()).unwrap();let g=render::at_time_gpu_cancelable(&working,t(),&||false).unwrap().readback_image().unwrap();
            for (a,b) in cpu.pixels.iter().zip(&g.pixels){for i in 0..4{assert!((a[i]-b[i]).abs()<0.00004,"assumed still {depth} {:?} {:?}",a,b);}}
            let png=export::image_bytes_profile(&g,export::ImageFormat::Png16,OutputProfile::Rec709,None).unwrap();let rgba=image::load_from_memory(&png).unwrap().to_rgba16();eprintln!("actual assumed Rec709 still / sRGB working {depth}bpc / Rec709 PNG16 {:?}",rgba.get_pixel(0,0).0);
        }
        std::fs::remove_dir_all(root).unwrap();eprintln!("12 working mode/depth preview/full/viewport parity + 3 actual assumed still/depth GPU frames passed");
    }
    fn close_images(a:&Image,b:&Image,tol:f32){assert_eq!([a.width,a.height],[b.width,b.height]);let max=a.pixels.iter().zip(&b.pixels).flat_map(|(a,b)|a.iter().zip(b).map(|(x,y)|(x-y).abs())).fold(0f32,f32::max);assert!(max<tol,"native image max delta {max}, {:?} vs {:?}",a.pixels[0],b.pixels[0]);}
    fn install_exact_effects(root:&std::path::Path){
        let src=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        for (name,shader) in [("external-invert","external_invert.wgsl"),("external-builtin-blur","blur.wgsl")]{let dest=root.join(name);std::fs::create_dir_all(&dest).unwrap();for file in ["aetherflow-effect.json",shader]{std::fs::copy(src.join(name).join(file),dest.join(file)).unwrap();}}
        crate::plugin_api::configure_external_effects(root,["studio.aetherflow.invert".into(),"com.aetherflow.builtin.blur".into()].into_iter().collect()).unwrap();
    }
    fn actual_effect_project()->Document{
        let mut d=fixture();d.composition_mut().layers.truncate(1);d.composition_mut().layer_order.truncate(1);
        let l=&mut d.composition_mut().layers[0];l.color_linear=[0.25,0.25,0.25,1.];
        let mut e=crate::effects::default_effect("studio.aetherflow.invert");e.amount=1.;l.effects.push(e);
        editor::feature(&mut d,"color-effects.v1");editor::feature(&mut d,"image-effects.v1");d.validate().unwrap();d
    }
    pub(super) fn actual_working_effect_and_nested(gpu:bool){
        let root=std::env::temp_dir().join(format!("afs-working-effects-{}",uuid::Uuid::new_v4()));install_exact_effects(&root);
        let mut d=actual_effect_project();let mut observed=Vec::new();
        for space in [WorkingSpace::SrgbEncoded,WorkingSpace::Rec709Encoded]{for depth in [8,16,32]{
            crate::precision::set(&mut d,depth).unwrap();let q=set(&d,space).unwrap();let a=render::at_time(&q,t()).unwrap();
            let encode=|v:f64|if space==WorkingSpace::SrgbEncoded{1.055*v.powf(1./2.4)-0.055}else{1.099*v.powf(0.45)-0.099};
            let decode=|v:f64|if space==WorkingSpace::SrgbEncoded{((v+0.055)/1.055).powf(2.4)}else{((v+0.099)/1.099).powf(1./0.45)};
            let quant=|v:f64|if depth==32{v}else{let n=if depth==8{255.}else{65535.};(v*n).round()/n};
            let expected=decode(quant(1.-quant(encode(0.25))));assert!((a.pixels[0][0]as f64-expected).abs()<3e-6,"{space:?}/{depth} actual working invert {} vs {expected}",a.pixels[0][0]);
            if gpu{crate::gpu_frame::reset_cpu_image_upload_calls();let g=render::at_time_gpu_cancelable(&q,t(),&||false).unwrap().readback_image().unwrap();assert_eq!(crate::gpu_frame::cpu_image_upload_calls(),0);close_images(&a,&g,4e-5);}
            observed.push(a.pixels[0][0]);
            // Working-value Blur operates on premultiplication/alpha coverage,
            // then actual effect precision boundary and parent blend.
            let mut chain=d.clone();let mut blur=crate::effects::default_effect("com.aetherflow.builtin.blur");blur.amount=1.;chain.composition_mut().layers[0].effects.push(blur);
            let q=set(&chain,space).unwrap();let b=render::at_time(&q,t()).unwrap();assert!(b.pixels[0][3]<1.&&b.pixels[0][3]>0.2);
            if gpu{let g=render::at_time_gpu_cancelable(&q,t(),&||false).unwrap().readback_image().unwrap();close_images(&b,&g,5e-5);}
            eprintln!("actual {:?}/{depth} working Invert {} and Blur corner {:?}; gpu={gpu}",space,a.pixels[0][0],b.pixels[0]);
            // Child source retains full project settings and native clock.
            // Parent layer effects are independently applied after child sampling.
            let mut nested=chain;let cid=nested.composition().id.clone();let mut child=nested.composition().clone();child.id="working-child".into();child.layers[0].id="working-child-solid".into();child.layer_order=vec!["working-child-solid".into()];
            nested.composition_mut().layers.clear();nested.composition_mut().layer_order.clear();nested.compositions.push(child);editor::feature(&mut nested,"composition-instances.v1");
            let(_id,Command::ReplaceDocument{document})=editor::instance(&nested,"working-child").unwrap()else{panic!()};let mut nested=set(&document,space).unwrap();
            // Verify child work stays nonlegacy through real nested source path.
            let mut solo=nested.clone();solo.active_composition=Some("working-child".into());let child=render::at_time(&solo,t()).unwrap();close_images(&child,&b,5e-5);
            let parent=render::at_time(&nested,t()).unwrap();close_images(&parent,&child,1e-4);
            let mut e=crate::effects::default_effect("studio.aetherflow.invert");e.amount=0.4;nested.composition_mut().layers[0].effects.push(e);nested.validate().unwrap();let with=render::at_time(&nested,t()).unwrap();assert_ne!(with.pixels,parent.pixels);
            if gpu{let g=render::at_time_gpu_cancelable(&nested,t(),&||false).unwrap().readback_image().unwrap();close_images(&with,&g,1e-4);}
            assert_eq!(nested.composition().id,cid);assert_eq!(working_space(&nested).unwrap(),space);
            assert_eq!(Document::parse(&nested.serialize().unwrap()).unwrap(),nested);
            assert!(NESTED_PROJECT.with(|p|p.borrow().is_none()),"nested context leaked");
        }}
        assert_ne!(observed[2],observed[5]);
        // Modified exact-name external package may not execute in a selected
        // working space, regardless of trust; registry can refuse even earlier.
        let mut q=actual_effect_project();crate::precision::set(&mut q,32).unwrap();let q=set(&q,WorkingSpace::SrgbEncoded).unwrap();
        let shader=root.join("external-invert/external_invert.wgsl");let original=std::fs::read_to_string(&shader).unwrap();std::fs::write(shader,original+"\n// changed package\n").unwrap();
        let configured=crate::plugin_api::configure_external_effects(&root,["studio.aetherflow.invert".into(),"com.aetherflow.builtin.blur".into()].into_iter().collect());
        if configured.is_ok(){assert!(render::at_time(&q,t()).is_err(),"modified package admitted to working CPU");if gpu{assert!(render::at_time_gpu_cancelable(&q,t(),&||false).is_err(),"modified package admitted to working GPU");}}
        let empty=root.join("empty");std::fs::create_dir_all(&empty).unwrap();crate::plugin_api::configure_external_effects(&empty,Default::default()).unwrap();std::fs::remove_dir_all(root).unwrap();
        eprintln!("6 actual working-space Invert/Blur and nested comp mode/depth fixtures, exact package refusal, gpu={gpu}");
    }
    pub(super) fn actual_same_primaries_scene_boundary(){
        let mut d=editor::blank();d.assets.clear();{let c=d.composition_mut();c.width=96;c.height=54;c.layers.clear();c.layer_order.clear();}
        let (mut d,id)=crate::primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[48.,27.,0.];tr.scale=[0.1;3];
        let mut mat=crate::lighting::surface(&d,&id).unwrap_or_default();mat.color=[0.28,0.41,0.62];mat.roughness=0.55;let light=crate::lighting::light(&d);crate::lighting::set(&mut d,&id,mat,light).unwrap();
        let nav=crate::editor_camera::Navigation{target:[48.,27.,0.],yaw:30.,pitch:20.,distance:100.,focal:Some(96.*1.5),..Default::default()};let(mut d,_)=crate::editor_camera::create_from_view(&d,&nav).unwrap();
        let(mut d,lid)=crate::scene_lights::create(&d,crate::scene_lights::Kind::Directional).unwrap();d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().object_transform.as_mut().unwrap().rotation=[35.,25.,0.];
        crate::precision::set(&mut d,32).unwrap();let cid=d.composition().id.clone();let _=crate::gpu_scene::take_used();let linear=render::at_time_gpu_cancelable(&d,t(),&||false).unwrap().readback_image().unwrap();assert!(crate::gpu_scene::take_used(),"actual native scene renderer not used");assert!(linear.pixels.iter().any(|p|p[3]>0.5&&p[0]>0.01),"real lit cube missing");assert!(linear.pixels.iter().any(|p|p[3]==0.));
        assert!(set(&d,WorkingSpace::LinearDisplayP3).is_err());assert!(set(&d,WorkingSpace::LinearRec2020).is_err());
        for space in [WorkingSpace::SrgbEncoded,WorkingSpace::Rec709Encoded]{for depth in [8,16,32]{
            crate::precision::set(&mut d,depth).unwrap();let q=set(&d,space).unwrap();let p=render::at_time_gpu_cancelable(&q,t(),&||false).unwrap().readback_image().unwrap();assert!(crate::gpu_scene::take_used());
            let mut reference=linear.clone();for pixel in &mut reference.pixels{*pixel=color_sample(space,*pixel,true);crate::precision::pixel(&q,pixel);*pixel=color_sample(space,*pixel,false);}
            close_images(&p,&reference,5e-5);
            // A native pure 3D child nests into a 2D working-space composite.
            let mut composite=d.clone();let mut parent=fixture().composition().clone();parent.id="working-scene-parent".into();parent.width=96;parent.height=54;parent.layers.truncate(1);parent.layer_order=vec!["working-background".into()];let backdrop=&mut parent.layers[0];backdrop.id="working-background".into();backdrop.color_linear=[0.18,0.18,0.18,1.];backdrop.size=[96.,54.];parent.name="2D working scene composite".into();
            composite.compositions.push(parent);composite.active_composition=Some("working-scene-parent".into());let(_i,Command::ReplaceDocument{document})=editor::instance(&composite,&cid).unwrap()else{panic!()};let q=set(&document,space).unwrap();
            let actual=render::at_time_gpu_cancelable(&q,t(),&||false).unwrap().readback_image().unwrap();assert!(crate::gpu_scene::take_used());
            let mut expected=linear.clone();let mut bg=color_sample(space,[0.18,0.18,0.18,1.],true);crate::precision::pixel(&q,&mut bg);
            for (dst,child) in expected.pixels.iter_mut().zip(reference.pixels.iter()){let mut src=color_sample(space,*child,true);crate::precision::pixel(&q,&mut src);let mut value=bg;render::blend_pixel(&mut value,src,"normal");crate::precision::pixel(&q,&mut value);*dst=color_sample(space,value,false);}
            close_images(&actual,&expected,1e-4);eprintln!("actual pure native scene to {space:?}/{depth} compositor boundary + nested 2D backdrop matched");
        }}
        let mut mixed=d.clone();let mut flat=fixture().composition().layers[0].clone();flat.id="mixed-direct-flat".into();mixed.composition_mut().layers.push(flat);mixed.composition_mut().layer_order.push("mixed-direct-flat".into());assert!(set(&mixed,WorkingSpace::SrgbEncoded).is_err());
        eprintln!("6 actual same-primary 3D→encoded SDR scene/composite boundary fixtures; mixed direct and physical wide-gamut refused");
    }
    #[cfg_attr(test,test)]
    pub(super) fn project_owner_undo_save_reopen_and_fail_closed_scope(){
        let mut d=fixture();crate::precision::set(&mut d,32).unwrap();
        let cid=d.composition().id.clone();
        color_finishing::set_proof(&mut d,&cid,color_finishing::ProofView::DisplayP3).unwrap();
        color_finishing::set_output(&mut d,OutputProfile::DisplayP3).unwrap();
        let selected=set(&d,WorkingSpace::LinearRec2020).unwrap();assert_eq!(working_space(&selected).unwrap(),WorkingSpace::LinearRec2020);
        assert_eq!(color_finishing::output(&selected),OutputProfile::DisplayP3);assert_eq!(color_finishing::proof(&selected,&cid),color_finishing::ProofView::DisplayP3);
        assert_eq!(Document::parse(&selected.serialize().unwrap()).unwrap(),selected);
        let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:selected.clone()}]).unwrap();
        assert_eq!(session.snapshot().document,selected);session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,d);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,selected);
        let mut integer=selected.clone();crate::precision::set(&mut integer,16).unwrap();integer.validate().unwrap();
        let mut bad=selected.clone();bad.extensions.remove(crate::precision::EXT);assert!(bad.validate().is_err());
        let mut bad=selected.clone();bad.composition_mut().motion_blur.enabled=true;assert!(bad.validate().is_err());
        let mut bad=selected.clone();bad.composition_mut().layers[0].scene_3d=true;assert!(matches!(bad.validate(),Err(e) if e.code=="UNSUPPORTED_PROJECT_WORKING_SPACE"));
        let (mut cube,_)=crate::starter::default_cube().unwrap();crate::precision::set(&mut cube,32).unwrap();assert!(set(&cube,WorkingSpace::LinearDisplayP3).is_err());
        let mut bad=selected.clone();bad.extensions.remove(EXT);assert!(bad.validate().is_err());
        assert!(render::render_layer_contribution_cancelable(&selected,&cid,"solid-blue",t(),&||false).is_err());
        eprintln!("one project owner, native Undo/redo/serialize, unsupported 3D/precision/motion/partial-render refusal passed");
    }
}
#[cfg(afs_project_working_color_diagnostic)]
pub fn run_diagnostics(){
    tests::matrix_roundtrip_signed_alpha_and_existing_profile_reference();
    tests::actual_native_working_blends_differ_and_legacy_no_change();
    tests::actual_color_still_source_to_working_to_png16_delivery();
    tests::native_explicit_srgb_rec709_encoded_sdr_processing_depth();
    tests::project_owner_undo_save_reopen_and_fail_closed_scope();
    eprintln!("5/5 native working-primary/transfer/depth CPU foundation fixtures passed");
}

#[cfg(afs_project_working_color_diagnostic)]
pub fn run_gpu_diagnostics(){tests::actual_native_resident_gpu_color_parity();}

#[cfg(afs_project_working_color_diagnostic)]
pub fn run_effect_nested_diagnostics(gpu:bool){tests::actual_working_effect_and_nested(gpu);}

#[cfg(afs_project_working_color_diagnostic)]
pub fn run_scene_boundary_diagnostics(){tests::actual_same_primaries_scene_boundary();}
