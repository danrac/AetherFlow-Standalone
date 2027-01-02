//! First exact accepted-frame dependency certificate. No GPU work, no new
//! permissions, no private source serialization or file delivery. The owner
//! MUST supply its existing whole-project read authorization before capture.
//! Capture only on a render worker, before and after the actual authored
//! preview and again before/after display preparation.
use crate::{document::{Document,Effect,Time},scene_stage_cache::{file_witnesses_bounded,FileWitness}};
use std::{path::Path,collections::BTreeSet};
const MAX_ACCEPTED_SOURCE_BYTES:u64=8*1024*1024;
const MAX_ACCEPTED_TOTAL_BYTES:u64=24*1024*1024;
fn accepted_files(doc:&Document)->Option<Vec<FileWitness>>{
    file_witnesses_bounded(doc,MAX_ACCEPTED_SOURCE_BYTES,MAX_ACCEPTED_TOTAL_BYTES,true)
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Dependencies{
    files:Vec<FileWitness>,
    registry:u64,
    stock:Vec<(String,[u8;32])>,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Route{
    /// Match ordinary preview only. An interactive native projected raster is
    /// never interchangeable, even if its extent and samples happen to match.
    OrdinaryAuthored,
    /// Same exact authored Auto viewport request: native reduced projection.
    NativeProjected,
    /// Same Auto request but the actual production/solo draft requires its
    /// existing ordinary full-then-reduced compatibility route.
    AutoCompatibilityOrdinary,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Demand{
    pub session:u64,pub revision:u64,pub composition:String,pub time:Time,
    pub frame:i64,pub divisor:u32,pub route:Route,pub extent:[u32;2],
}
impl Demand{
    pub(super) fn ordinary(session:u64,revision:u64,doc:&Document,frame:i64,divisor:u32)->Option<Self>{
        let comp=doc.composition();let time=crate::evaluate::frame_time(comp,frame).ok()?;
        let extent=crate::render::RenderTarget::for_composition(comp,divisor).ok()?.extent;
        Some(Self{session,revision,composition:comp.id.clone(),time,frame,divisor,route:Route::OrdinaryAuthored,extent})
    }
    pub(super) fn authored_viewer(session:u64,revision:u64,doc:&Document,frame:i64,divisor:u32)->Option<Self>{
        let mut d=Self::ordinary(session,revision,doc,frame,divisor)?;
        if divisor>1&&doc.composition().layers.iter().any(|l|l.scene_3d&&l.visible){
            // Match the render entry's production Guide removal and actual
            // solo scope on the *staged draft*, not the pre-edit Viewer.
            let production=crate::guide_layer::production(doc);let clean=production.as_ref().unwrap_or(doc);
            let solo=crate::evaluate::solo_render_scope(clean);let actual=solo.as_ref().unwrap_or(clean);
            d.route=if !crate::project_color::active(actual)&&crate::render::adaptive_native_3d_supported(actual){
                Route::NativeProjected
            }else{Route::AutoCompatibilityOrdinary};
        }
        Some(d)
    }
    pub(super) fn for_route(session:u64,revision:u64,doc:&Document,frame:i64,divisor:u32,route:Route)->Option<Self>{
        match route{Route::OrdinaryAuthored=>Self::ordinary(session,revision,doc,frame,divisor),Route::NativeProjected|Route::AutoCompatibilityOrdinary=>Self::authored_viewer(session,revision,doc,frame,divisor)}
    }
    /// The successful owner commit alone advances this exact revision. The
    /// caller separately compares the complete immutable candidate Document,
    /// including visibility, camera, tracks and render-engine passes.
    pub(super) fn committed(mut self,session:u64,revision:u64)->Option<Self>{
        if self.session!=session||self.revision.checked_add(1)!=Some(revision){return None;}
        self.revision=revision;Some(self)
    }
}
/// Immutable owner-scoped witness. Production integration must retain only
/// the native raw GPU frame captured between equal before/after witnesses;
/// this certificate itself contains no pixels and cannot authorize a commit.
#[derive(Clone,Debug)]
pub(super) struct Witness{
    pub demand:Demand,
    document:std::sync::Arc<Document>,
    dependencies:Dependencies,
}
impl Witness{
    pub(super) fn capture(demand:Demand,document:std::sync::Arc<Document>,authorized:bool,cancelled:&dyn Fn()->bool)->Option<Self>{
        if Demand::for_route(demand.session,demand.revision,&document,demand.frame,demand.divisor,demand.route)?!=demand{return None;}
        let dependencies=capture(&document,demand.time,authorized,cancelled)?;
        Some(Self{demand,document,dependencies})
    }
    pub(super) fn committed(mut self,session:u64,revision:u64,document:&Document)->Option<Self>{
        if self.document.as_ref()!=document{return None;}
        self.demand=self.demand.committed(session,revision)?;
        Some(self)
    }
    pub(super) fn identity_current(&self)->bool{
        crate::plugin_api::external_effect_generation()==Some(self.dependencies.registry)
            &&self.dependencies.files.iter().all(FileWitness::identity_current)
    }
    /// Filesystem timestamps can collide (including deliberate same-mtime
    /// replacements). Never treat metadata-only idle checks as a proof.
    pub(super) fn content_current(&self)->bool{
        self.identity_current()&&accepted_files(&self.document).is_some_and(|files|files==self.dependencies.files)
            &&crate::plugin_api::external_effect_generation()==Some(self.dependencies.registry)
    }
    pub(super) fn content_interval(&self)->std::time::Duration{
        let bytes=self.dependencies.files.iter().map(FileWitness::byte_len).sum::<u64>();
        std::time::Duration::from_millis(if bytes<=1024*1024{1000}else{2000})
    }
    pub(super) fn same_capture(&self,other:&Self)->bool{
        self.demand==other.demand&&self.document==other.document&&self.dependencies==other.dependencies
    }
    pub(super) fn owner_matches(&self,demand:&Demand,document:&Document)->bool{
        &self.demand==demand&&self.document.as_ref()==document
    }
    pub(super) fn still_current(&self,demand:&Demand,document:&Document,authorized:bool,cancelled:&dyn Fn()->bool)->bool{
        self.owner_matches(demand,document)&&capture(document,demand.time,authorized,cancelled).is_some_and(|v|v==self.dependencies)
    }
}
fn effect(e:&Effect,ids:&mut BTreeSet<String>)->Option<()>{
    if e.simulation_bake.is_some()||e.sprite_source.is_some()||e.emitter_source.is_some()
        ||e.curve_emitter.is_some()||e.particle_appearance.is_some()||e.particle_over_life.is_some()
        ||!e.rain_inputs.is_empty()||!e.expressions.is_empty(){return None;}
    // Rev50 uses this exact native stock family. Unknown CPU/external plugins
    // and other media-backed or stateful effects are not certified here.
    match e.kind.as_str(){
        // The artist's existing native layer Effect menu stores legacy
        // Exposure as "exposure". Its actual GPU dispatch resolves this
        // exact enrolled replacement. Hash that canonical package, not a
        // guessed alias or arbitrary external effect.
        "exposure"=>{
            let package=crate::plugin_api::external_replacement_for_legacy_effect(&e.kind)?;
            if package!=crate::plugin_api::BUILTIN_EXPOSURE_ID{return None;}
            if e.enabled{ids.insert(package.into());}
        },
        "com.aetherflow.builtin.fractal-noise"|"com.aetherflow.builtin.voronoi-noise"|
        "com.aetherflow.builtin.gradient"|"com.aetherflow.builtin.turbulence-noise"|
        "com.aetherflow.builtin.grid"|
        "studio.aetherflow.levels"|"studio.aetherflow.invert"|
        "studio.aetherflow.exposure"|"com.aetherflow.builtin.brightness-contrast"=>{
            if e.enabled{ids.insert(e.kind.clone());}
        },
        _=>return None,
    }
    Some(())
}
pub(super) fn capture(doc:&Document,time:Time,authorized_whole_project:bool,cancelled:&dyn Fn()->bool)->Option<Dependencies>{
    // A full document comparison does not authorize reading unrelated files.
    // Refuse before any filesystem or registry IO.
    if !authorized_whole_project||cancelled(){return None;}
    // Known dependency domains for this first actual native scene. Unknown
    // extension records may hide a file, remote source or mutable job state.
    if !doc.extensions.keys().all(|k|matches!(k.as_str(),
        "org.aetherflow.creative-workflow-scope"|"org.aetherflow.geometry-material-bindings"|
        "org.aetherflow.live-geometry-output-layers"|"org.aetherflow.object-layer-geometry"|
        "org.aetherflow.project-browser"|"org.aetherflow.source-color"|
        "org.aetherflow.surface-lighting"|"org.aetherflow.text"|"org.aetherflow.text-materials"|
        "org.aetherflow.workflows"|"org.aetherflow.layer-labels"|
        crate::uv_placement::EXT)){return None;}
    // Cube-face chart transforms consume only authored finite per-face
    // affines and native cube topology. Explicitly run the native validator;
    // a future/unknown chart or shared geometry route cannot be certified.
    if crate::uv_placement::validate(doc).is_err(){return None;}
    for a in &doc.assets{
        if a.duration.is_some(){return None;}
        match (&*a.kind,&a.path){
            ("image"|"text",Some(path))=>{
                let p=Path::new(path);
                if !p.is_absolute()||p.canonicalize().ok().as_deref()!=Some(p){return None;}
            },
            ("mesh",None) if a.primitive.is_some()=>{},
            ("solid"|"shape",None)=>{},
            _=>return None
        }
    }
    let book=crate::workflows::read(doc).ok()?;
    // Only the no-workflow, non-nested active native composition can
    // ignore unrelated composition render domains. With no composition
    // graph (extension admission above), no workflow and no active layer
    // source pointing into another composition, the renderer cannot enter
    // those timelines through these paths. Whole-document equality, asset
    // hashing and authorization still apply, even to other compositions.
    let isolated=book.workflows.iter().all(|w|w.nodes.is_empty())
        &&!doc.extensions.contains_key("org.aetherflow.object-layer-geometry")
        &&!doc.extensions.contains_key("org.aetherflow.live-geometry-output-layers")
        &&!doc.extensions.contains_key("org.aetherflow.geometry-material-bindings")
        &&doc.assets.iter().all(|a|a.primitive.as_ref().is_none_or(|p|p.geometry.is_none()))
        &&!doc.composition().layers.iter().any(|l|l.source.as_ref().is_some_and(|id|doc.compositions.iter().any(|c|&c.id==id)));
    let checked_comps=doc.compositions.iter().filter(|c|!isolated||c.id==doc.composition().id);
    // Font outlines generated at non-base Source Text keys depend on actual
    // installed fonts and a separate decoder cache. Do not fingerprint or
    // open arbitrary metadata font paths. The native text renderer uses its
    // existing portable SVG (no font read) only when current sampled content
    // exactly equals authored source content. Keep this narrow frame-local
    // certificate: no nested comp or temporal remap/motion-blur ambiguity.
    if crate::node_graph::active(doc)||checked_comps.clone().any(|c|c.motion_blur.enabled)
        ||checked_comps.clone().flat_map(|c|&c.layers).any(|l|l.source.as_ref().is_some_and(|id|doc.compositions.iter().any(|c|&c.id==id))){return None;}
    let mut ids=BTreeSet::new();
    for c in checked_comps{for l in &c.layers{
        if crate::text_animation::dynamic(l){
            if c.id!=doc.composition().id||l.timing.is_some()||l.render_time.is_some(){return None;}
            let source=l.source.as_deref().and_then(|id|crate::text::source(doc,id))?;
            if crate::text_animation::evaluated_at(doc,l,time).ok().as_deref()!=Some(source.content.as_str()){return None;}
        }
        if !matches!(l.kind.as_str(),"solid"|"shape"|"mesh"|"light"|"camera"|"adjustment"|"null")
            ||!l.modifiers.is_empty()||!l.animation_nodes.is_empty()||!l.expressions.is_empty()
            ||l.render_time.is_some(){return None;}
        for e in &l.effects{effect(e,&mut ids)?;}
    }}
    for n in book.workflows.iter().flat_map(|w|&w.nodes){
        if n.agent.is_some()||n.generation.is_some()||n.motion.is_some()||n.density_target.is_some()
            ||n.target_geometry_stage.is_some()||n.object_instances||n.object_mesh_instances
            ||n.timeline_inputs.iter().any(Option::is_some)
            ||!matches!(n.kind.as_str(),"object"|"effect"|"composite"|"matte"|"edge_bevel"|
                "geometry_output"|"fracture_chip"|"texture_maps"|"material"|"set_material"|
                "boolean_geometry"|"image_output"|"profile_extrude"|"extrude_face"|
                "inset_face"|"smooth_subdivision"|"face_selection"|"primitive_source"){
            return None;
        }
        if let Some(e)=&n.effect{effect(e,&mut ids)?;}
    }
    let registry=crate::plugin_api::external_effect_generation()?;
    let mut stock=Vec::new();
    for id in ids{
        if cancelled(){return None;}
        let (registered,true)=crate::plugin_api::external_effect_plugin(&id)? else{return None;};
        let shader=crate::plugin_api::load_gpu_effect_shader(&registered).ok()?;
        if !crate::plugin_api::matches_shipped_gpu_effect(&registered,&shader){return None;}
        stock.push((id,crate::particle_bake::sha256(shader.as_bytes())));
    }
    if cancelled(){return None;}
    // Existing bounded opened-file identity and exact bytes hash, including
    // PNG APNG rejection, path-only SVG, inode/ctime, and postread replacement
    // check. All 20 collected still/outline dependencies (including hidden
    // Guide) must match or the accepted source is discarded.
    let files=accepted_files(doc)?;
    if cancelled()||crate::plugin_api::external_effect_generation()!=Some(registry){return None;}
    Some(Dependencies{files,registry,stock})
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn accepted_demand_never_relabels_quarter_as_half_or_other_owner(){
        let d=crate::editor::blank();
        let q=Demand::ordinary(1,4,&d,0,4).unwrap();
        let committed=q.clone().committed(1,5).unwrap();
        assert_eq!(committed,Demand::ordinary(1,5,&d,0,4).unwrap());
        assert_ne!(committed,Demand::ordinary(1,5,&d,0,2).unwrap());
        assert!(q.clone().committed(2,5).is_none());assert!(q.clone().committed(1,6).is_none());
        let mut interactive=committed.clone();interactive.route=Route::NativeProjected;assert_ne!(interactive,committed);interactive.route=Route::AutoCompatibilityOrdinary;assert_ne!(interactive,committed);
    }
    #[cfg(unix)]
    #[test]
    fn accepted_still_file_and_visibility_change_never_match(){
        let root=std::env::temp_dir().canonicalize().unwrap().join(format!("accepted-frame-witness-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let path=root.join("still.png");
        let write=|v|image::RgbaImage::from_pixel(2,2,image::Rgba([v,0,0,255])).save(&path).unwrap();
        write(12u8);
        let mut d=crate::editor::blank();
        d.assets.push(crate::document::ProjectItem{
            path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),
            duration:None,id:"still".into(),name:"still".into(),kind:"image".into(),size:[2.,2.],color_linear:[1.;4]
        });
        let demand=Demand::ordinary(1,4,&d,0,1).unwrap();
        let witness=Witness::capture(demand,std::sync::Arc::new(d.clone()),true,&||false).unwrap().committed(1,5,&d).unwrap();
        let current=Demand::ordinary(1,5,&d,0,1).unwrap();
        assert!(witness.still_current(&current,&d,true,&||false));
        let mut changed=d.clone();changed.composition_mut().layers[0].visible=false;
        assert!(!witness.still_current(&current,&changed,true,&||false));
        write(29u8);
        assert!(!witness.still_current(&current,&d,true,&||false));
        assert!(!witness.still_current(&current,&d,false,&||false));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn accepted_openexr_hash_refuses_same_mtime_rewrite_and_symlink(){
        let root=std::env::temp_dir().canonicalize().unwrap().join(format!("accepted-exr-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let path=root.join("environment.exr");
        let write=|v:f32|{
            use exr::prelude::{Image,Encoding,SpecificChannels,WritableImage};
            Image::from_encoded_channels((16,8),Encoding::SMALL_LOSSLESS,
                SpecificChannels::rgba(|_|(v,0.3f32,0.2f32,1.0f32))).write().to_file(&path).unwrap();
        };
        write(1.5f32);
        // Only the exact accepted tier can admit this EXR. Unchanged
        // scene-stage cache policy still declines it.
        let mut d=crate::editor::blank();
        d.assets.push(crate::document::ProjectItem{
            path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),
            duration:None,id:"environment".into(),name:"environment".into(),kind:"image".into(),size:[16.,8.],color_linear:[1.;4]
        });
        assert!(crate::scene_stage_cache::file_witnesses(&d).is_none());
        let t=Time::new(0,1).unwrap();
        let demand=Demand::ordinary(1,4,&d,0,1).unwrap();
        let witness=Witness::capture(demand.clone(),std::sync::Arc::new(d.clone()),true,&||false).expect("single-part scanline EXR witness");
        assert!(witness.still_current(&demand,&d,true,&||false));
        let old_mtime=std::fs::metadata(&path).unwrap().modified().unwrap();
        write(2.0f32);
        std::fs::File::options().write(true).open(&path).unwrap().set_times(std::fs::FileTimes::new().set_modified(old_mtime)).unwrap();
        assert!(!witness.still_current(&demand,&d,true,&||false));
        assert!(!witness.content_current());
        let valid=root.join("replacement.exr");
        std::fs::rename(&path,&valid).unwrap();std::os::unix::fs::symlink(&valid,&path).unwrap();
        assert!(capture(&d,t,true,&||false).is_none());
        std::fs::remove_file(&path).unwrap();std::fs::rename(&valid,&path).unwrap();
        // Version flag advertising tiled/multipart/deep formats is outside
        // the single scanline tier, even if a viewer could open the file.
        let mut bytes=std::fs::read(&path).unwrap();bytes[5]|=2;std::fs::write(&path,bytes).unwrap();
        assert!(capture(&d,t,true,&||false).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn accepted_isolated_active_comp_declines_actual_nested_or_motion_and_revokes_all_document_changes(){
        let mut d=crate::editor::blank();
        let mut unrelated=d.composition().clone();unrelated.id="other-c".into();
        unrelated.name="Other temporal composition".into();
        unrelated.layers.clear();unrelated.layer_order.clear();unrelated.motion_blur.enabled=true;
        d.compositions.push(unrelated);crate::editor::feature(&mut d,"motion-blur.v1");
        d.validate().unwrap();
        let demand=Demand::ordinary(1,4,&d,0,1).unwrap();
        let witness=Witness::capture(demand.clone(),std::sync::Arc::new(d.clone()),true,&||false).expect("unused unrelated motion comp");
        assert!(witness.still_current(&demand,&d,true,&||false));
        let mut changed=d.clone();changed.compositions[1].motion_blur.enabled=false;
        assert!(!witness.still_current(&demand,&changed,true,&||false));
        let mut nested=d.clone();nested.composition_mut().layers[0].source=Some("other-c".into());
        assert!(capture(&nested,demand.time,true,&||false).is_none());
        d.composition_mut().motion_blur.enabled=true;
        assert!(capture(&d,demand.time,true,&||false).is_none());
    }
    #[test]
    fn accepted_raw_cube_chart_validates_authored_affines(){
        let (d,id)=crate::primitives::add(&crate::editor::blank(),"cube").unwrap();
        let mut row=crate::uv_placement::Placement::identity(crate::quad_model::Face::Front);
        row.scale=[1.5,1.];row.offset=[0.1,-0.2];
        let d=crate::uv_placement::assign(&d,&d.composition().id,&id,vec![row]).unwrap();
        let t=Time::new(0,1).unwrap();
        assert!(capture(&d,t,true,&||false).is_some());
        let mut malformed=d;
        malformed.extensions.get_mut(crate::uv_placement::EXT).unwrap()[id][0]["scale"]=serde_json::json!([0.,1.]);
        assert!(capture(&malformed,t,true,&||false).is_none());
    }
    #[test]
    fn unauthorized_or_unknown_dependency_refuses_before_io(){
        let mut d=crate::editor::blank();
        assert!(capture(&d,Time::new(0,1).unwrap(),false,&||false).is_none());assert!(capture(&d,Time::new(0,1).unwrap(),true,&||true).is_none());
        d.extensions.insert("unverified.external-source".into(),serde_json::json!("/do/not/open"));
        assert!(capture(&d,Time::new(0,1).unwrap(),true,&||false).is_none());
    }
}
