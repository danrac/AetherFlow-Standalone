//! A node's real native image branch in the existing Item Viewer and Inspector.
//! All state here is transient; selecting/soloing a socket never edits a graph.
use super::*;
use aetherflow_headless::{gpu_display::{GpuDisplayTexture,DisplayChannel}};
// Exact immutable project revision; UI observation never deep-copies the project.
pub(super) struct PaintSnapshot {
    pub(super) session_id:u64,
    pub(super) revision:u64,
    pub(super) document:std::sync::Arc<Document>,
}
impl PaintSnapshot {
    fn current(session:&aetherflow_headless::session::Session)->Self {
        Self {session_id:session.session_id(),revision:session.revision(),document:session.shared_document()}
    }
    #[cfg(test)]
    fn from_owned(snapshot:&aetherflow_headless::session::Snapshot)->Self {
        Self {session_id:snapshot.session_id,revision:snapshot.revision,document:std::sync::Arc::new(snapshot.document.clone())}
    }
}

#[derive(Clone,Debug,PartialEq,Eq)]
struct Target { workflow:String,node:String,port:String }
#[derive(Clone,Debug,PartialEq,Eq)]
enum Dependency {
    Whole{revision:u64,generation:u64,source_stamp:u64},
    Procedural(Vec<u8>),
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Key { session:u64, registry:Option<u64>, dependency:Dependency, target:Target, frame:i64, channel:DisplayChannel }
type Display=Arc<GpuDisplayTexture>;
#[derive(Clone,Debug,PartialEq,Eq)]
struct ShadedThumbnailScope{session:u64,registry:Option<u64>,source_stamp:u64,target:Target,frame:i64}
fn shade_thumbnail_image_rect(area:Rect,extent:[u32;2])->Rect{
    let size=egui::vec2(extent[0].max(1) as f32,extent[1].max(1) as f32);
    Rect::from_center_size(area.center(),size*(area.width()/size.x).min(area.height()/size.y))
}
type WorkerResult=Result<Display,String>;
struct Slot {
    key:Key,
    cancel:Arc<AtomicBool>,
    pending:Option<mpsc::Receiver<WorkerResult>>,
    result:Option<WorkerResult>,
}
impl Drop for Slot {fn drop(&mut self){self.cancel.store(true,Ordering::Release);}}
#[derive(Default)]
pub(super) struct PreviewState {
    seen:Option<(u64,String,Option<String>)>,
    inspector:Option<Target>,
    viewer:Option<Target>,
    pinned:bool,
    auto_item_route:bool,
    // Unlike shared-route ownership, this tracks automatically selected
    // content even in a separately docked Item. Explicit open/play/pin survives.
    viewer_automatic:bool,
    project_item:String,
    viewer_frame:i64,
    playback:Option<(std::time::Instant,i64)>,
    slots:Vec<Slot>,
    shaded_thumbnail:Option<(ShadedThumbnailScope,Display)>,
    map_batch:Option<MapBatch>,
    source_stamp:Option<(u64,u64,Instant,u64)>,
    committed_branch:Option<(u64,u64,Target,Option<wf::Workflow>)>,
    draft:Option<NumericDraft>,
    cancelled_drag:Option<NumericDraft>,
    #[cfg(test)] baseline_request:bool,
    zoom:f32,
    pan:egui::Vec2,
    channel:DisplayChannel,
}
/// Explicit native map conversion is a transient five-output preview batch.
/// The authored connection remains live; no image asset, bake or model job.
#[derive(Clone,Debug)]
struct MapBatch{
    session:u64,revision:u64,generation:u64,source_stamp:u64,registry:Option<u64>,
    workflow:String,node:String,frame:i64,result:std::collections::BTreeMap<String,Result<(),String>>,
}
impl MapBatch{
    fn matches(&self,snap:&PaintSnapshot,generation:u64,source_stamp:u64,registry:Option<u64>,target:&Target,frame:i64)->bool{
        self.session==snap.session_id&&self.revision==snap.revision&&self.generation==generation&&self.source_stamp==source_stamp
            &&self.registry==registry&&self.workflow==target.workflow&&self.node==target.node&&self.frame==frame
    }
    fn active(&self,key:&Key)->bool{
        self.session==key.session&&self.registry==key.registry&&self.workflow==key.target.workflow&&self.node==key.target.node&&self.frame==key.frame
            &&aetherflow_headless::texture_maps::PORTS.contains(&key.target.port.as_str())
    }
    fn next(&self)->Option<&'static str>{aetherflow_headless::texture_maps::PORTS.into_iter().find(|p|!self.result.contains_key(*p))}
    fn ready(&self)->usize{self.result.values().filter(|r|r.is_ok()).count()}
}
fn map_refresh_ready(w:&wf::Workflow,n:&wf::Node)->bool{
    if n.kind!="texture_maps"||n.muted||n.inputs.first().is_none_or(Option::is_none){return false;}
    let mut seen=std::collections::BTreeSet::new();let mut todo=vec![n.id.as_str()];
    while let Some(id)=todo.pop(){
        if !seen.insert(id){continue;}
        let Some(source)=w.nodes.iter().find(|v|v.id==id)else{return false};
        if matches!(source.kind.as_str(),"image_generate"|"hdri_generate"|"video_generate"|"wan_video_generate"|"wan_fast_video_generate")&&source.item.is_none(){return false;}
        todo.extend(source.inputs.iter().flatten().map(|l|l.node.as_str()));
    }
    true
}
/// Map selections on Material are inspection targets only; the underlying
/// typed input's actual native result is rendered, not a new graph socket.
fn material_preview_source(n:&wf::Node,port:&str)->Option<wf::Link>{
    if n.kind!="material"||!matches!(port,"Image"|"Normal"|"Roughness"|"Metallic"|"Height"|"Occlusion"|aetherflow_headless::lighting::EMISSION_MASK_ROLE){return None;}
    let i=wf::inputs(n).iter().position(|p|*p==port)?;
    n.inputs.get(i)?.clone()
}
#[derive(Clone)]
struct NumericDraft{session:u64,revision:u64,workflow:String,node:String,parameter:String,effect:aetherflow_headless::document::Effect}
impl PreviewState{
    pub(super) fn legacy_fixture(&self)->bool{
        #[cfg(test)] {return self.baseline_request;}
        #[cfg(not(test))] {false}
    }
    pub(super) fn apply_numeric_draft(&mut self,snap:&PaintSnapshot,w:&mut wf::Workflow,selected:Option<&str>,cancelled:bool){
        if self.draft.as_ref().is_some_and(|d|cancelled||d.session!=snap.session_id||d.revision!=snap.revision||d.workflow!=w.id||selected!=Some(d.node.as_str())){
            let old=self.draft.take();
            if cancelled{self.cancelled_drag=old.filter(|d|d.session==snap.session_id&&d.revision==snap.revision);}
        }
        if self.cancelled_drag.as_ref().is_some_and(|d|d.session!=snap.session_id||d.revision!=snap.revision){self.cancelled_drag=None;}
        if let Some(d)=self.draft.as_ref(){
            if let Some(n)=w.nodes.iter_mut().find(|n|n.id==d.node){n.effect=Some(d.effect.clone());}
        }
    }
    /// Number widgets can emit one final drag value after focus loss or
    /// Escape. Suppress that single abandoned parameter until mouse-up,
    /// without rolling back any unrelated edit.
    pub(super) fn discard_cancelled_numeric_edit(&mut self,snap:&PaintSnapshot,before:&wf::Book,after:&mut wf::Book,down:bool){
        let Some(d)=self.cancelled_drag.as_ref()else{return;};
        if d.session==snap.session_id&&d.revision==snap.revision{
            let old=before.workflows.iter().find(|w|w.id==d.workflow).and_then(|w|w.nodes.iter().find(|n|n.id==d.node)).and_then(|n|n.effect.as_ref());
            let new=after.workflows.iter_mut().find(|w|w.id==d.workflow).and_then(|w|w.nodes.iter_mut().find(|n|n.id==d.node)).and_then(|n|n.effect.as_mut());
            if let (Some(old),Some(new))=(old,new){if old.kind==new.kind{
                if let Some(v)=old.params.get(&d.parameter){new.params.insert(d.parameter.clone(),*v);}else{new.params.remove(&d.parameter);}
            }}
        }
        if !down{self.cancelled_drag=None;}
    }
    /// Only a sole numeric parameter of a source-free native stock noise may
    /// be drafted. All other graph mutations follow normal validated commit.
    pub(super) fn defer_numeric_edit(&mut self,snap:&PaintSnapshot,before:&wf::Book,after:&wf::Book,workflow:&str,selected:Option<&str>,parameter:Option<&str>,down:bool)->bool{
        #[cfg(test)] if self.baseline_request{return false;}
        if !down||self.cancelled_drag.is_some() {self.draft=None;return false;}
        let Some(node)=selected else{self.draft=None;return false;};
        let parameter=parameter.or_else(||self.draft.as_ref().filter(|d|d.workflow==workflow&&d.node==node).map(|d|d.parameter.as_str()));
        let Some(parameter)=parameter else{self.draft=None;return false;};
        let Some(w)=after.workflows.iter().find(|w|w.id==workflow)else{self.draft=None;return false;};
        let Some(new)=w.nodes.iter().find(|n|n.id==node).and_then(|n|n.effect.as_ref())else{self.draft=None;return false;};
        let target=Target{workflow:workflow.into(),node:node.into(),port:"Image".into()};
        let Some(branch)=isolated_procedural_branch(&snap.document,w,&target)else{self.draft=None;return false;};
        if !wf::stock_shader_numeric_effect(new)||!branch.nodes.iter().any(|n|n.id==node){
            self.draft=None;return false;
        }
        let mut expected=before.clone();
        let Some(old)=expected.workflows.iter_mut().find(|w|w.id==workflow).and_then(|w|w.nodes.iter_mut().find(|n|n.id==node)).and_then(|n|n.effect.as_mut())else{self.draft=None;return false;};
        if old.animation.contains_key(parameter)||old.expressions.contains_key(parameter){self.draft=None;return false;}
        let Some(value)=new.params.get(parameter).copied().filter(|v|v.is_finite())else{self.draft=None;return false;};
        old.params.insert(parameter.into(),value);
        if &expected!=after||before==after{self.draft=None;return false;}
        self.draft=Some(NumericDraft{session:snap.session_id,revision:snap.revision,workflow:workflow.into(),node:node.into(),parameter:parameter.into(),effect:new.clone()});
        true
    }
}
pub(super) fn material_provider(doc:&Document,workflow:&str)->bool{
    aetherflow_headless::text3d::materials::list(doc).values().any(|m|m.graph.as_ref().is_some_and(|g|g.workflow==workflow))
}
fn ports(node:&wf::Node)->Vec<&'static str>{
    // A Material is a shader resource, not an authored image socket. The
    // inspection-only sample invokes its real named graph on native geometry.
    if node.kind=="material" && node.material.is_some(){
        let mut ports=vec!["Shaded sample"];
        ports.extend(["Image","Normal","Roughness","Metallic","Height","Occlusion",aetherflow_headless::lighting::EMISSION_MASK_ROLE].into_iter().filter(|p|material_preview_source(node,p).is_some()));
        return ports;
    }
    // Leave existing composition/object editing and transform selection routes
    // intact. Only actual native image-producing graph nodes auto-solo here.
    if !matches!(node.kind.as_str(),"effect"|"render_3d_image"|"texture_maps"|"matte"|"composite"|"canvas"|"mesh_material"|"image_generate"|"hdri_generate"){return vec![];}
    wf::outputs(node).into_iter().filter(|port|*port=="Image"||aetherflow_headless::texture_maps::PORTS.contains(port)).collect()
}
/// Exact source-free native shader branch. No content, layer, material,
/// animation expression, custom effect or nondefault project color imports
/// are admitted. The same stock workflow compiler/render kernels are used,
/// only the unrelated project is absent from the disposable work document.
/// The witness is complete serialized reachable nodes and the canvas clock,
/// not a revision or a hash-only guess.
fn isolated_procedural_branch(doc:&Document,w:&wf::Workflow,target:&Target)->Option<wf::Workflow>{
    // Real source-free stock shader branches only: every reachable native
    // effect/port must be represented. External assets/comps and shaded
    // samples keep the existing full-document path. Frame, channel, source
    // extent and exact upstream settings are retained.
    let selected=w.nodes.iter().find(|n|n.id==target.node)?;
    if !ports(selected).contains(&target.port.as_str())||target.port=="Shaded sample"||
        aetherflow_headless::project_color::working_space(doc).ok()?!=aetherflow_headless::project_color::WorkingSpace::LinearSrgb{return None;}
    let mut found=std::collections::BTreeSet::new();let mut pending=vec![target.node.clone()];
    while let Some(id)=pending.pop(){
        if !found.insert(id.clone()){continue;}
        let n=w.nodes.iter().find(|n|n.id==id)?;
        if n.item.is_some()||n.object_layer.is_some()||n.motion.is_some()||n.motion_target_3d.is_some()||n.object_geometry||n.object_instances||n.object_mesh_instances||
            n.material.is_some()||n.agent.is_some()||n.generation.is_some()||n.modeling.is_some()||n.light_link.is_some()||
            n.primitive_source.is_some()||n.material_face_selection||!n.timeline_inputs.is_empty()||!n.segments.is_empty()||!n.sequencer_slots.is_empty()||n.caption_style.is_some()||!n.caption_key.is_empty(){return None;}
        match n.kind.as_str(){
            "effect"=>{
                let e=n.effect.as_ref()?;
                if !wf::stock_shader_numeric_effect(e){return None;}
                if n.inputs.first().is_none_or(Option::is_none){
                    if !matches!(e.kind.as_str(),"voronoi"|"gradient"|"turbulence_noise"|"com.aetherflow.builtin.gradient"|"com.aetherflow.builtin.voronoi-noise"|"com.aetherflow.builtin.turbulence-noise"|"com.aetherflow.builtin.fractal-noise"){return None;}
                    if w.nodes.iter().any(|other|other.id==format!("{}.pattern-base",n.id)){return None;}
                }
            },
            "texture_maps"|"composite"|"matte"|"canvas"=>{if n.effect.is_some(){return None;}},
            _=>return None,
        }
        pending.extend(n.inputs.iter().flatten().map(|l|l.node.clone()));
    }
    let mut branch=w.clone();
    branch.nodes.retain(|n|found.contains(&n.id));
    for n in &mut branch.nodes{n.position=[0.;2];}
    Some(branch)
}
fn isolated_branch_document(source:&Document,w:&wf::Workflow)->Result<Document,String>{
    let mut d=editor::blank();
    if aetherflow_headless::precision::explicit(source){
        aetherflow_headless::precision::set(&mut d,aetherflow_headless::precision::depth(source)).map_err(|e|e.to_string())?;
    }
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]})?;
    Ok(d)
}
impl Target {
    fn resolve<'a>(&self,book:&'a wf::Book)->Option<(&'a wf::Workflow,&'a wf::Node)>{
        let w=book.workflows.iter().find(|w|w.id==self.workflow)?;
        let n=w.nodes.iter().find(|n|n.id==self.node)?;
        ports(n).contains(&self.port.as_str()).then_some((w,n))
    }
}
impl PreviewState{
    fn observe(&mut self,session:u64,w:&wf::Workflow,selected:Option<&str>,frame:i64,project_item:&str)->bool{
        let seen=(session,w.id.clone(),selected.map(str::to_owned));
        if self.seen.as_ref()==Some(&seen){
            let selected_node=selected.and_then(|id|w.nodes.iter().find(|n|n.id==id));
            let valid=self.inspector.as_ref().is_some_and(|target|selected_node.is_some_and(|n|target.node==n.id&&ports(n).contains(&target.port.as_str())));
            if valid||self.inspector.is_none()&&selected_node.is_none_or(|n|ports(n).is_empty()){return false;}
        }
        if self.seen.as_ref().is_some_and(|old|old.0!=session){*self=Self::default();}
        self.seen=Some(seen);
        self.inspector=selected.and_then(|id|w.nodes.iter().find(|n|n.id==id)).and_then(|n|{
            let port=ports(n).first().copied()?;
            Some(Target{workflow:w.id.clone(),node:n.id.clone(),port:port.into()})
        });
        if self.shaded_thumbnail.as_ref().is_some_and(|(scope,_)|scope.session!=session||self.inspector.as_ref()!=Some(&scope.target)){self.shaded_thumbnail=None;}
        if self.pinned || self.playback.is_some(){self.retire_inactive_pending();return false;}
        if let Some(target)=self.inspector.clone(){
            self.viewer=Some(target);self.viewer_automatic=true;self.viewer_frame=frame;self.project_item=project_item.into();self.playback=None;self.zoom=1.;self.pan=egui::Vec2::ZERO;
            self.retire_inactive_pending();return true;
        }
        // An obsolete auto-selected node must not keep rendering after the
        // artist deselects it. Deliberately opened or pinned output remains.
        if self.viewer_automatic{self.close_viewer();}
        self.retire_inactive_pending();
        false
    }
    fn set_inspector_port(&mut self,port:&str){
        if let Some(target)=&mut self.inspector{
            target.port=port.into();
            if !self.pinned&&self.viewer.as_ref().is_some_and(|v|v.workflow==target.workflow&&v.node==target.node){self.viewer=Some(target.clone());}
        }
    }
    fn open_inspector(&mut self,frame:i64,project_item:&str)->bool{
        let Some(target)=self.inspector.clone()else{return false};
        if self.pinned&&self.viewer.as_ref()!=Some(&target){return false;}
        self.viewer=Some(target);self.viewer_automatic=false;self.viewer_frame=frame;self.project_item=project_item.into();self.playback=None;self.zoom=1.;self.pan=egui::Vec2::ZERO;self.retire_inactive_pending();true
    }
    fn retire_inactive_pending(&mut self){
        // Selection changes may leave no node output widget to poll again.
        // Cancel obsolete receivers immediately, not at the next request.
        self.slots.retain(|slot|slot.pending.is_none()
            ||self.inspector.as_ref()==Some(&slot.key.target)
            ||self.viewer.as_ref()==Some(&slot.key.target)
            ||self.map_batch.as_ref().is_some_and(|batch|batch.active(&slot.key)));
    }
    fn close_viewer(&mut self){self.viewer=None;self.pinned=false;self.playback=None;self.auto_item_route=false;self.viewer_automatic=false;self.retire_inactive_pending();}
    pub(super) fn cancel_requests(&mut self){self.slots.clear();self.shaded_thumbnail=None;self.playback=None;self.draft=None;self.cancelled_drag=None;self.map_batch=None;}
    fn file_stamp(&mut self,snap:&PaintSnapshot)->u64{
        use std::hash::{Hash,Hasher};
        if let Some((session,revision,last,stamp))=self.source_stamp{
            if session==snap.session_id&&revision==snap.revision&&last.elapsed()<Duration::from_millis(500){return stamp;}
        }
        // Same source-identity witness as native media cache (metadata, no
        // decoded pixels). Conservative all-project check, throttled so an
        // external relink/replacement cannot leave a stuck resident preview.
        let mut hash=std::collections::hash_map::DefaultHasher::new();
        for asset in snap.document.assets.iter().filter(|a|a.path.is_some()){
            asset.id.hash(&mut hash);
            if let Some(path)=&asset.path{
                aetherflow_headless::media::gpu_source_cache_key(std::path::Path::new(path)).unwrap_or_else(|e|e.to_string()).hash(&mut hash);
            }
        }
        let stamp=hash.finish();self.source_stamp=Some((snap.session_id,snap.revision,Instant::now(),stamp));stamp
    }
    fn cleanup(&mut self,snap:&PaintSnapshot,generation:u64,registry:Option<u64>,source_stamp:u64){
        self.slots.retain(|slot|{
            let current=slot.key.session==snap.session_id&&slot.key.registry==registry
                &&match &slot.key.dependency{Dependency::Whole{revision,generation:g,source_stamp:stamp}=>*revision==snap.revision&&*g==generation&&*stamp==source_stamp,Dependency::Procedural(_)=>true};
            let active=self.inspector.as_ref()==Some(&slot.key.target)||self.viewer.as_ref()==Some(&slot.key.target)||self.map_batch.as_ref().is_some_and(|batch|batch.active(&slot.key));
            // Preserve bounded completed textures when selection changes.
            // Cancel in-flight work for inactive targets, not resident output.
            current&&(active||matches!(slot.result,Some(Ok(_))))
        });
        #[cfg(test)]
        if self.baseline_request{self.slots.retain(|slot|self.inspector.as_ref()==Some(&slot.key.target)||self.viewer.as_ref()==Some(&slot.key.target));}
        self.prune_slots();
    }
    fn prune_slots(&mut self){
        let bytes=|s:&Slot|match &s.result{Some(Ok(t))=>u64::from(t.width())*u64::from(t.height())*4,_=>0};
        const LIMIT:u64=32*1024*1024;
        while self.slots.len()>24||self.slots.iter().map(bytes).sum::<u64>()>LIMIT{
            if let Some(i)=self.slots.iter().position(|s|matches!(s.result,Some(Ok(_)))&&self.inspector.as_ref()!=Some(&s.key.target)&&self.viewer.as_ref()!=Some(&s.key.target)){self.slots.remove(i);}
            else if let Some(i)=self.slots.iter().position(|s|s.result.is_some()){self.slots.remove(i);}
            else{break;}
        }
    }
}
#[cfg(test)]
fn render_output(doc:&Document,w:&wf::Workflow,target:&Target,frame:i64,cancelled:&dyn Fn()->bool)->WorkerResult{render_output_channel(doc,w,target,frame,DisplayChannel::Rgb,cancelled)}
fn render_output_channel(doc:&Document,w:&wf::Workflow,target:&Target,frame:i64,channel:DisplayChannel,cancelled:&dyn Fn()->bool)->WorkerResult{
    if frame<0||frame>=i64::from(w.frames){return Err("Node preview time is outside the workflow range".into());}
    let time=Time::new(frame,i64::from(w.fps)).map_err(|e|e.to_string())?;
    #[cfg(test)] let started=Instant::now();
    let source=if target.port=="Shaded sample"{
        use aetherflow_headless::text3d::materials::{Material,GraphSource};
        let node=w.nodes.iter().find(|n|n.id==target.node&&n.kind=="material").ok_or("Missing shader material")?;
        let graph=GraphSource{workflow:w.id.clone(),node:node.id.clone()};
        let material=Material{name:node.name.clone(),surface:node.material.clone().ok_or("Missing shader")?,graph:Some(graph.clone())};
        let surface=material.resolved(doc).map_err(|e|e.to_string())?;
        let mut sample=super::super::shader_panel::shader_preview_scene(doc,surface,Some(graph))?;
        let c=sample.composition_mut();c.fps=Time::new(i64::from(w.fps),1).map_err(|e|e.to_string())?;c.duration=Time::new(i64::from(w.frames),i64::from(w.fps)).map_err(|e|e.to_string())?;
        // Authored graph is evaluated at the requested workflow time, while
        // the selected native sample object stays active across that range.
        for l in &mut c.layers{l.timing=None;}
        aetherflow_headless::render::at_time_gpu_auxiliary_preview_cancelable(&sample,time,cancelled).map_err(|e|e.to_string())?
    }else{
        let n=w.nodes.iter().find(|n|n.id==target.node).ok_or("Missing selected node output")?;
        if let Some(link)=material_preview_source(n,&target.port){
            // Map roles are typed at connection time. A raw color Image source
            // is still its actual input image, not an invented rendered map.
            let port=link.port.as_str();
            wf::evaluate_image_branch_gpu_cancelable(doc,w,&link.node,port,time,cancelled)?
        }else{wf::evaluate_image_branch_gpu_cancelable(doc,w,&target.node,&target.port,time,cancelled)?}
    };
    #[cfg(test)] let source_elapsed=started.elapsed();
    let ratio=(768f64/source.width().max(source.height()).max(1) as f64).min(1.);
    let extent=[(source.width() as f64*ratio).round().max(1.) as u32,(source.height() as f64*ratio).round().max(1.) as u32];
    // prepare_canvas_sized preserves numeric roles (no sRGB conversion for
    // tangent normals/roughness/height) and never changes source evaluation.
    let result=aetherflow_headless::gpu_display::prepare_canvas_channel(&source,extent[0],extent[1],channel,cancelled).map(Arc::new).map_err(|e|e.to_string());
    #[cfg(test)] if std::env::var_os("AF_NODE_PREVIEW_TIMING").is_some(){eprintln!("render node={} {}x{} source_ms={:.3} display_ms={:.3}",target.node,source.width(),source.height(),source_elapsed.as_secs_f64()*1000.,started.elapsed().saturating_sub(source_elapsed).as_secs_f64()*1000.);}
    result
}
fn contain_node_preview(output:[f32;2],width:f32,height:f32)->egui::Vec2{
    let scale=(width/output[0].max(1.)).min(height/output[1].max(1.));
    egui::vec2(output[0]*scale,output[1]*scale)
}
impl Studio {
    pub(super) fn observe_workflow_node_preview(&mut self,w:&wf::Workflow){
        let selected=self.authoring.nodes.workflows.selected.clone();let frame=self.authoring.nodes.workflows.preview_frame;
        let state=&mut self.authoring.nodes.workflows.node_output;
        let shared_automatic=state.auto_item_route;
        let open=state.observe(self.session.session_id(),w,selected.as_deref(),frame,&self.project_selection);
        // Switching off an automatically selected Material retires its
        // observer even when the next selection has no image output at all.
        if shared_automatic&&state.viewer.is_none(){self.alpha.item_view=false;}
        // A shape from the earlier Inspector pass can still reference the
        // native texture ID in this egui frame. Keep that bounded registration
        // for the existing safe rebind/release path; no obsolete output is
        // eligible for painting or receiving a worker result after retirement.
        if open {self.show_node_item_route();}
    }
    fn shared_node_item_viewer_route(&self)->bool{
        !self.ux.split_item&&!self.alpha.item_window&&(!self.ux.panel_regions.contains_key("Item viewer")||self.ux.prefs.collapsed_panels.contains("Item viewer"))
    }
    pub(crate) fn automatic_node_item_hides_timeline(&self)->bool{
        let state=&self.authoring.nodes.workflows.node_output;
        self.alpha.item_view&&self.shared_node_item_viewer_route()&&state.auto_item_route&&state.viewer.is_some()
    }
    fn show_node_item_route(&mut self){
        // Reuse the dedicated Item viewer when it is already visible.
        if self.shared_node_item_viewer_route(){
            if !self.alpha.item_view{self.authoring.nodes.workflows.node_output.auto_item_route=true;}
            self.alpha.item_view=true;
        }
    }
    fn node_output_request(&mut self,ui:&egui::Ui,snap:&PaintSnapshot,w:&wf::Workflow,target:&Target,frame:i64,playing:bool,channel:DisplayChannel)->Option<WorkerResult>{
        if self.gpu_render_state.is_none(){return Some(Err("Native GPU display unavailable".into()));}
        let registry=aetherflow_headless::plugin_api::external_effect_generation();
        let generation=self.preview_cache.generation;
        let state=&mut self.authoring.nodes.workflows.node_output;
        let source_stamp=state.file_stamp(snap);
        // Derive the dependency from the committed workflow, never a live
        // Inspector draft. If anything is outside the closed source-free
        // contract retain the whole-document revision and source stamp.
        let branch=if let Some((session,revision,prior,branch))=state.committed_branch.as_ref().filter(|(session,revision,prior,_)|*session==snap.session_id&&*revision==snap.revision&&prior==target){
            let _=(session,revision,prior);branch.clone()
        }else{
            let branch=wf::read(&snap.document).ok().and_then(|book|target.resolve(&book).and_then(|(w,_)|isolated_procedural_branch(&snap.document,w,target)));
            state.committed_branch=Some((snap.session_id,snap.revision,target.clone(),branch.clone()));branch
        };
        // The only unpublished values admitted are the certified local
        // numeric draft above. Build a disposable branch and key from the
        // exact draft; the committed document and release validation remain
        // untouched.
        let branch=if let Some(d)=state.draft.as_ref().filter(|d|d.session==snap.session_id&&d.revision==snap.revision&&d.workflow==target.workflow){
            wf::read(&snap.document).ok().and_then(|book|{
                let (w,_)=target.resolve(&book)?;let mut w=w.clone();
                w.nodes.iter_mut().find(|n|n.id==d.node)?.effect=Some(d.effect.clone());
                isolated_procedural_branch(&snap.document,&w,target)
            })
        }else{branch};
        #[cfg(test)]
        let branch=if state.baseline_request{None}else{branch};
        let dependency=branch.as_ref().and_then(|b|serde_json::to_vec(&(b,aetherflow_headless::precision::explicit(&snap.document),aetherflow_headless::precision::depth(&snap.document))).ok()).map(Dependency::Procedural)
            .unwrap_or(Dependency::Whole{revision:snap.revision,generation,source_stamp});
        let isolated=matches!(dependency,Dependency::Procedural(_));
        let key=Key{session:snap.session_id,registry,dependency,target:target.clone(),frame,channel};
        state.cleanup(snap,generation,registry,source_stamp);
        for slot in &mut state.slots{
            if let Some(rx)=&slot.pending{
                match rx.try_recv(){
                    Ok(result)=>{slot.pending=None;slot.result=Some(result);}
                    Err(mpsc::TryRecvError::Disconnected)=>{slot.pending=None;slot.result=Some(Err("Node preview worker ended".into()));}
                    Err(mpsc::TryRecvError::Empty)=>{}
                }
            }
        }
        // Native shaded material samples are intentionally release-only
        // during pointer gestures. This does not change authored shader
        // edits or texture-map preview requests. Any superseded old work
        // is already retired by revision cleanup above.
        if target.port=="Shaded sample"&&ui.input(|i|i.pointer.primary_down()){
            ui.ctx().request_repaint_after(Duration::from_millis(30));
            return None;
        }
        // Even when the artist returns to an already resident key, retire
        // obsolete same-channel jobs immediately. Only matching key results
        // can reach either viewer.
        if !playing{state.slots.retain(|s|s.pending.is_none()||s.key.target!=*target||s.key.channel!=channel||s.key==key);}
        if let Some(i)=state.slots.iter().position(|s|s.key==key){
            let slot=state.slots.remove(i);
            if slot.pending.is_some(){ui.ctx().request_repaint_after(Duration::from_millis(30));}
            let result=slot.result.clone();state.slots.push(slot);state.prune_slots();return result;
        }
        if playing&&state.slots.iter().any(|s|s.key.target==*target&&s.pending.is_some()){
            ui.ctx().request_repaint_after(Duration::from_millis(30));return None;
        }
        // Exactly one frame per target, and at most the selected and pinned
        // targets. A new frame/selection cannot publish an older socket image.
        let active_channel=state.channel;
        state.slots.retain(|s|matches!(s.result,Some(Ok(_)))||s.key.target!=*target || (channel!=DisplayChannel::Rgb && s.key.channel==DisplayChannel::Rgb) || (channel==DisplayChannel::Rgb && s.key.channel!=DisplayChannel::Rgb && s.key.channel==active_channel));
        let (tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));
        state.slots.push(Slot{key,cancel:cancel.clone(),pending:Some(rx),result:None});
        // The source is always the committed snapshot, not an in-progress
        // inspector draft with an old revision cache key.
        let doc=Arc::clone(&snap.document);let target=target.clone();let ctx=ui.ctx().clone();let permits=self.render_epochs.clone();
        let _=w;
        std::thread::spawn(move||{
            let cancelled=||cancel.load(Ordering::Acquire);
            #[cfg(test)] let queued=Instant::now();
            let result=if let Some(_permit)=permits.acquire_preview_job(&cancelled){
                #[cfg(test)] if std::env::var_os("AF_NODE_PREVIEW_TIMING").is_some(){eprintln!("permit {} isolated={} queue_ms={:.3}",target.node,isolated,queued.elapsed().as_secs_f64()*1000.);}
                if cancelled(){Err("Node preview superseded".into())}else{
                    if let Some(branch)=branch.filter(|_|isolated){
                        isolated_branch_document(&doc,&branch).and_then(|detached|render_output_channel(&detached,&branch,&target,frame,channel,&cancelled))
                    }else{
                        wf::read(&doc).and_then(|book|{
                            let (w,_)=target.resolve(&book).ok_or_else(||"Selected node output is not in the committed workflow".to_owned())?;
                            render_output_channel(&doc,w,&target,frame,channel,&cancelled)
                        })
                    }
                }
            }else{Err("Node preview superseded".into())};
            let _=tx.send(result);ctx.request_repaint();
        });
        ui.ctx().request_repaint_after(Duration::from_millis(30));
        None
    }
    fn present_node_output(&mut self,output:Display,inspector:bool)->Result<egui::TextureId,String>{
        let gpu=self.gpu_render_state.as_ref().ok_or_else(||"Native node preview unavailable: no GPU display state".to_owned())?;
        let owner=if inspector{&mut self.native_node_inspector_preview}else{&mut self.native_node_item_preview};
        if let Some(current)=owner.as_ref().filter(|current|Arc::ptr_eq(&current.output,&output)){return Ok(current.id);}
        let mut renderer=gpu.renderer.write();
        let id=if let Some(current)=owner.as_ref(){
            renderer.update_egui_texture_from_wgpu_texture(&gpu.device,output.view(),eframe::wgpu::FilterMode::Linear,current.id);current.id
        }else{renderer.register_native_texture(&gpu.device,output.view(),eframe::wgpu::FilterMode::Linear)};
        *owner=Some(NativePreviewTexture{id,output});Ok(id)
    }
    fn map_batch_controls(&mut self,ui:&mut egui::Ui,w:&wf::Workflow,n:&wf::Node,snap:&PaintSnapshot,target:&Target,frame:i64){
        if n.kind!="texture_maps"{return;}
        let generation=self.preview_cache.generation;let registry=aetherflow_headless::plugin_api::external_effect_generation();
        let state=&mut self.authoring.nodes.workflows.node_output;let source_stamp=state.file_stamp(snap);
        if state.map_batch.as_ref().is_some_and(|b|!b.matches(snap,generation,source_stamp,registry,target,frame)){state.map_batch=None;}
        let ready=map_refresh_ready(w,n);
        let title=if state.map_batch.is_some(){"Refresh maps"}else{"Generate Texture Maps"};
        let response=ui.add_enabled(ready,egui::Button::new(title)).on_hover_text("Evaluate all five native map outputs at this frame. Live connections stay editable; no inference or baked files.");
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("generate-native-map-batch"),response.rect));
        if response.clicked(){
            state.slots.retain(|slot|slot.key.target.workflow!=w.id||slot.key.target.node!=n.id||!aetherflow_headless::texture_maps::PORTS.contains(&slot.key.target.port.as_str()));
            state.map_batch=Some(MapBatch{session:snap.session_id,revision:snap.revision,generation,source_stamp,registry,workflow:w.id.clone(),node:n.id.clone(),frame,result:Default::default()});
        }
        if !ready {ui.small("Connect a real image output first; generate the source image if it is still a placeholder.");return;}
        let next=state.map_batch.as_ref().and_then(MapBatch::next);
        if let Some(port)=next{
            let t=Target{workflow:w.id.clone(),node:n.id.clone(),port:port.into()};
            if let Some(result)=self.node_output_request(ui,snap,w,&t,frame,false,DisplayChannel::Rgb){
                if let Some(batch)=self.authoring.nodes.workflows.node_output.map_batch.as_mut(){batch.result.insert(port.into(),result.map(|_|()));}
                ui.ctx().request_repaint();
            }
        }
        let state=&mut self.authoring.nodes.workflows.node_output;
        if let Some(batch)=state.map_batch.as_ref(){
            ui.small(format!("{} / 5 maps ready · {}",batch.ready(),if batch.next().is_some(){"evaluating…"}else if batch.ready()==5{"live native outputs"}else{"some outputs unavailable"}));
            let rows:Vec<_>=aetherflow_headless::texture_maps::PORTS.into_iter().map(|p|(p,batch.result.get(p).cloned())).collect();
            let mut selected=None;
            for (port,result) in rows{
                let label=match &result{Some(Ok(()))=>format!("✓ {port}"),Some(Err(_))=>format!("! {port}"),None=>format!("… {port}")};
                let response=ui.selectable_label(target.port==port,label);
                let response=if let Some(Err(error))=result{response.on_hover_text(error)}else{response};
                if response.clicked(){selected=Some(port);}
            }
            if let Some(port)=selected{state.set_inspector_port(port);ui.ctx().request_repaint();}
        }
        ui.small("Height is a map, not displacement amount. Metallic at 0 produces black.");
    }
    pub(super) fn workflow_node_inspector_preview(&mut self,ui:&mut egui::Ui,w:&wf::Workflow,snap:&PaintSnapshot){
        let Some(mut target)=self.authoring.nodes.workflows.node_output.inspector.clone()else{
            if self.authoring.nodes.workflows.selected.as_ref().and_then(|id|w.nodes.iter().find(|n|n.id==*id)).is_some_and(|n|n.kind=="material"){
                ui.small("Material provider · select a connected texture or Mesh Material for a shaded image.");
            }
            return;
        };
        let Some(n)=w.nodes.iter().find(|n|n.id==target.node)else{return;};
        let frame=self.authoring.nodes.workflows.preview_frame.clamp(0,i64::from(w.frames).saturating_sub(1));
        self.map_batch_controls(ui,w,n,snap,&target,frame);
        if let Some(current)=self.authoring.nodes.workflows.node_output.inspector.clone(){target=current;}
        // Selecting a different node retires an incomplete batch.
        if self.authoring.nodes.workflows.node_output.map_batch.as_ref().is_some_and(|b|b.workflow!=target.workflow||b.node!=target.node){
            self.authoring.nodes.workflows.node_output.map_batch=None;
        }
        if ports(n).len()>1{
            let old=target.port.clone();
            egui::ComboBox::from_id_salt("inspector-node-output-port").selected_text(&target.port).show_ui(ui,|ui|{
                for port in ports(n){ui.selectable_value(&mut target.port,port.into(),port);}
            });
            if old!=target.port{self.authoring.nodes.workflows.node_output.set_inspector_port(&target.port);}
        }
        let result=self.node_output_request(ui,snap,w,&target,frame,false,DisplayChannel::Rgb);
        if target.port=="Shaded sample"{
            let scope=ShadedThumbnailScope{session:snap.session_id,registry:aetherflow_headless::plugin_api::external_effect_generation(),source_stamp:self.authoring.nodes.workflows.node_output.file_stamp(snap),target:target.clone(),frame};
            let state=&mut self.authoring.nodes.workflows.node_output;
            if state.shaded_thumbnail.as_ref().is_some_and(|(prior,_)|prior!=&scope){state.shaded_thumbnail=None;}
            if let Some(Ok(texture))=&result{state.shaded_thumbnail=Some((scope.clone(),texture.clone()));}
            let held=state.shaded_thumbnail.as_ref().map(|(_,texture)|texture.clone());
            let status=match &result{
                Some(Ok(_))=>None,
                Some(Err(_))=>Some(if held.is_some(){"Previous sample · update unavailable"}else{"Sample unavailable"}),
                None if ui.input(|i|i.pointer.primary_down())=>Some("Updates on release"),
                None=>Some("Rendering sample…"),
            };
            ui.small("Native shaded material sample");
            let side=ui.available_width().min(180.).max(1.);
            let(area,response)=ui.allocate_exact_size(egui::vec2(side,side),egui::Sense::click());
            let painter=ui.painter().with_clip_rect(area);painter.rect_filled(area,0.,Color32::from_gray(18));
            if let Some(output)=held{
                let fit=shade_thumbnail_image_rect(area,[output.width(),output.height()]);
                if let Ok(id)=self.present_node_output(output,true){painter.image(id,fit,Rect::from_min_max(egui::pos2(0.,0.),egui::pos2(1.,1.)),Color32::WHITE);}
                #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("shaded-thumbnail-fit-test"),fit));
            }
            if let Some(label)=status{
                let strip=Rect::from_min_max(egui::pos2(area.left(),(area.bottom()-22.).max(area.top())),area.right_bottom());
                painter.rect_filled(strip,0.,Color32::from_black_alpha(180));
                painter.text(strip.center(),egui::Align2::CENTER_CENTER,label,egui::FontId::proportional(11.),Color32::WHITE);
            }
            #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("shaded-thumbnail-area-test"),area));
            let response=if let Some(Err(e))=&result{response.on_hover_text(e)}else{response.on_hover_text("Open shaded sample in Item Viewer")};
            if response.clicked()&&self.authoring.nodes.workflows.node_output.open_inspector(frame,&self.project_selection){self.show_node_item_route();}
            ui.separator();return;
        }
        let width=ui.available_width().min(180.).max(1.);let height=(width*w.height as f32/w.width.max(1)as f32).min(124.).max(24.);
        ui.small(if target.port=="Shaded sample"{"Native shaded material sample"}else if n.kind=="mesh_material"{"Shaded mesh output"}else if n.kind=="material"&&target.port=="Height"{"Height / displacement source · independent of physical amount"}else if n.kind=="material"{"Connected material input preview"}else if target.port=="Image"{"Node image output"}else{"Raw texture data output"});
        match result{
            Some(Ok(output))=>{let output_size=[output.width()as f32,output.height()as f32];match self.present_node_output(output,true){
                Ok(texture)=>{let response=ui.add(egui::Image::new((texture,contain_node_preview(output_size,width,height))).sense(egui::Sense::click()));
                    if response.on_hover_text("Open node output in Item Viewer").clicked()&&self.authoring.nodes.workflows.node_output.open_inspector(frame,&self.project_selection){self.show_node_item_route();}
                }
                Err(e)=>{ui.small(e);}
            }},
            Some(Err(e))=>{ui.colored_label(Color32::LIGHT_RED,"Node output unavailable");ui.small(&e);}
            None=>{ui.horizontal(|ui|{ui.spinner();ui.small("Rendering node output…");});}
        }
        ui.separator();
    }
    /// The existing Item Viewer calls this route before project media. No new
    /// dock/window or authored viewer node is created.
    pub(crate) fn workflow_node_item_viewer(&mut self,ui:&mut egui::Ui,space:bool)->bool{
        if self.authoring.nodes.workflows.session!=self.session.session_id(){return false;}
        let Some(mut target)=self.authoring.nodes.workflows.node_output.viewer.clone()else{return false;};
        // Explicitly inspecting another Project item leaves an unpinned
        // node tab; a pinned node stays visible until Return to Project Item.
        if !self.authoring.nodes.workflows.node_output.pinned&&self.authoring.nodes.workflows.node_output.project_item!=self.project_selection{
            self.authoring.nodes.workflows.node_output.close_viewer();return false;
        }
        let snap=PaintSnapshot::current(&self.session);
        let Ok(book)=wf::read(&snap.document)else{return false;};
        let Some((w,n))=target.resolve(&book)else{
            self.authoring.nodes.workflows.node_output.close_viewer();return false;
        };
        ui.label(format!("{} · {}",n.name,if n.kind=="mesh_material"{"Shaded 3D"}else{target.port.as_str()}));
        let display_background=view_navigation::source_background(&snap.document,n.item.as_deref());
        let state=&mut self.authoring.nodes.workflows.node_output;
        let same_workflow=self.authoring.nodes.workflows.active==w.id;
        let last=i64::from(w.frames).saturating_sub(1);
        if let Some((start,first))=state.playback{
            state.viewer_frame=(first+(start.elapsed().as_secs_f64()*w.fps as f64)as i64)%(last+1).max(1);
            if same_workflow{self.authoring.nodes.workflows.preview_frame=state.viewer_frame;}
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }else if same_workflow{state.viewer_frame=self.authoring.nodes.workflows.preview_frame;}
        state.viewer_frame=state.viewer_frame.clamp(0,last);
        let chrome=super::super::transport::viewer_chrome(ui);
        let mut clock=super::super::transport::chrome_cell(ui,"node-item-clock",chrome.clock,false);
        super::super::transport::viewer_clock(&mut clock,state.viewer_frame,w.fps as f64);
        let mut range=super::super::transport::chrome_cell(ui,"node-item-range",chrome.range,true);
        super::super::transport::viewer_range(&mut range,0,last,w.fps as f64);
        let mut left=super::super::transport::chrome_cell(ui,"node-item-tools",chrome.left,false);
        let mut close=false;let mut unpin=false;
        super::super::transport::inline_viewer_tools(&mut left,|ui|{
            view_navigation::backdrop_button(ui,&mut self.viewer_checker,display_background);
            if ui.button("Project item").on_hover_text("Return to the existing Project Item viewer").clicked(){close=true;}
            let pin=ui.selectable_label(state.pinned,"Pin").on_hover_text("Keep this node and output socket visible while editing other nodes");
            if pin.clicked(){state.pinned=!state.pinned;unpin=!state.pinned;}
            if ui.button("Retry").on_hover_text("Retry the exact selected node output").clicked(){state.slots.retain(|s|s.key.target!=target);}
            if ports(n).len()>1{
                egui::ComboBox::from_id_salt("node-item-output-port").selected_text(&target.port).show_ui(ui,|ui|for port in ports(n){ui.selectable_value(&mut target.port,port.into(),port);});
            }
            if ui.button("Fit").clicked(){state.zoom=1.;state.pan=egui::Vec2::ZERO;}
            egui::ComboBox::from_id_salt("node-channel").selected_text(state.channel.label()).width(48.).show_ui(ui,|ui|{for c in [DisplayChannel::Rgb,DisplayChannel::Red,DisplayChannel::Green,DisplayChannel::Blue,DisplayChannel::Alpha]{ui.selectable_value(&mut state.channel,c,c.label());}});
        });
        if close{state.close_viewer();ui.ctx().request_repaint();return true;}
        if unpin&&state.inspector.as_ref()!=Some(&target){
            if let Some(selected)=state.inspector.clone(){state.viewer=Some(selected);state.viewer_automatic=true;state.viewer_frame=self.authoring.nodes.workflows.preview_frame;state.playback=None;state.retire_inactive_pending();}
            else{state.close_viewer();}
            ui.ctx().request_repaint();return true;
        }
        if state.viewer.as_ref()!=Some(&target){
            state.viewer=Some(target.clone());
            if state.inspector.as_ref().is_some_and(|v|v.workflow==target.workflow&&v.node==target.node){state.inspector=Some(target.clone());}
        }
        let mut right=super::super::transport::chrome_cell(ui,"node-item-play",chrome.right,false);
        let playing=state.playback.is_some();
        let action=right.add_enabled_ui(last>0,|ui|super::super::transport::viewer_playback_buttons(ui,playing,if playing{"Pause node output"}else{"Play node output"})).inner.or((space&&last>0).then_some(2));
        if let Some(action)=action{
            if action==2&&!playing{if state.viewer_frame>=last{state.viewer_frame=0;}state.viewer_automatic=false;state.playback=Some((std::time::Instant::now(),state.viewer_frame));}
            else{state.playback=None;state.viewer_frame=match action{0=>0,1=>(state.viewer_frame-1).max(0),3=>(state.viewer_frame+1).min(last),4=>last,_=>state.viewer_frame};}
        }
        let mut ruler=super::super::transport::chrome_cell(ui,"node-item-ruler",chrome.ruler,false);
        if super::super::alpha::scrub_strip_with_range(&mut ruler,&mut state.viewer_frame,last,w.fps as f64,false,false,&[],None){state.playback=None;}
        if same_workflow{self.authoring.nodes.workflows.preview_frame=state.viewer_frame;}
        let frame=state.viewer_frame;let playing=state.playback.is_some();
        ui.shrink_clip_rect(chrome.content);
        let (area,response)=ui.allocate_exact_size(chrome.content.size().max(egui::vec2(1.,1.)),egui::Sense::click_and_drag());
        let painter=ui.painter().with_clip_rect(area.intersect(chrome.content));
        let state=&mut self.authoring.nodes.workflows.node_output;
        if state.zoom<=0.{state.zoom=1.;}
        if response.hovered(){let scroll=ui.input(|i|i.smooth_scroll_delta.y);state.zoom=(state.zoom*(scroll*0.002).exp()).clamp(0.1,8.);}
        if response.dragged_by(egui::PointerButton::Middle){state.pan+=ui.input(|i|i.pointer.delta());}
        let zoom=state.zoom;let pan=state.pan;let channel=state.channel;
        painter.rect_filled(area,0.,Color32::from_gray(18));
        match self.node_output_request(ui,&snap,w,&target,frame,playing,channel){
            Some(Ok(output))=>{
                let extent=egui::vec2(output.width() as f32,output.height() as f32);
                let scale=(area.width()/extent.x).min(area.height()/extent.y)*zoom;
                let rect=Rect::from_center_size(area.center()+pan,extent*scale);
                view_navigation::paint_backdrop(&painter,rect,view_navigation::backdrop(self.viewer_checker,display_background));
                match self.present_node_output(output,false){
                    Ok(id)=>{painter.image(id,rect,Rect::from_min_max(egui::pos2(0.,0.),egui::pos2(1.,1.)),Color32::WHITE);}
                    Err(e)=>{painter.text(area.center(),egui::Align2::CENTER_CENTER,e,egui::FontId::proportional(12.),Color32::LIGHT_RED);}
                }
            }
            Some(Err(e))=>{painter.text(area.center(),egui::Align2::CENTER_CENTER,"Node output unavailable",egui::FontId::proportional(13.),Color32::LIGHT_RED);response.on_hover_text(e);}
            None=>{}
        }
        super::transport::viewer_render_activity(&painter,area,
            self.authoring.nodes.workflows.node_output.slots.iter().any(|slot|
                slot.key.target==target && slot.key.channel==channel && slot.pending.is_some()
                && !slot.cancel.load(Ordering::Acquire)));
        true
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn hollow_noise_fixture()->(Document,wf::Workflow,Target){
        let path=std::path::PathBuf::from(std::env::var_os("AF_NODE_PREVIEW_HOLLOW").unwrap());
        let d=storage::open(&path).unwrap();
        let book=wf::read(&d).unwrap();
        for w in book.workflows{
            for n in &w.nodes{
                if n.effect.as_ref().is_some_and(|e|matches!(e.kind.as_str(),"turbulence_noise"|"com.aetherflow.builtin.turbulence-noise"|"voronoi"|"com.aetherflow.builtin.voronoi-noise")&&n.inputs.iter().all(Option::is_none)){
                    let target=Target{workflow:w.id.clone(),node:n.id.clone(),port:"Image".into()};
                    if isolated_procedural_branch(&d,&w,&target).is_some(){return (d,w,target);}
                }
            }
        }
        panic!("No native standalone noise node in compatible HOLLOW fixture");
    }
    #[test]
    #[ignore="requires the explicit compatible saved HOLLOW fixture and isolated stock registry"]
    fn hollow_actual_procedural_dependency_and_branch_build(){
        let root=std::path::PathBuf::from(std::env::var_os("AF_NODE_PREVIEW_EFFECTS").unwrap());
        aetherflow_headless::plugin_api::configure_external_effects(root,["com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","studio.aetherflow.levels","com.aetherflow.builtin.gradient","studio.aetherflow.invert","studio.aetherflow.exposure","com.aetherflow.builtin.brightness-contrast"].into_iter().map(str::to_owned).collect()).unwrap();
        let (d,w,target)=hollow_noise_fixture();
        let branch=isolated_procedural_branch(&d,&w,&target).unwrap();
        let small=isolated_branch_document(&d,&branch).unwrap();
        let mut changed=w.clone();
        let selected=changed.nodes.iter_mut().find(|n|n.id==target.node).unwrap();
        selected.position[0]+=12.;
        assert_eq!(branch,isolated_procedural_branch(&d,&changed,&target).unwrap());
        changed.nodes.iter_mut().find(|n|n.id==target.node).unwrap().effect.as_mut().unwrap().amount*=0.9;
        assert_ne!(branch,isolated_procedural_branch(&d,&changed,&target).unwrap());
        let build=|doc:&Document,w:&wf::Workflow|{
            let mut w=w.clone();let mut output=wf::new_node(&w,"image_output");
            output.inputs=vec![Some(wf::Link{node:target.node.clone(),port:target.port.clone()})];
            let id=output.id.clone();w.nodes.push(output);
            let t=Instant::now();let (built,_)=wf::build_preview(doc,&w,&id).unwrap();
            (t.elapsed().as_secs_f64()*1000.,built.assets.len(),built.compositions.len())
        };
        for _ in 0..3{eprintln!("branch build full {:?} detached {:?}",build(&d,&w),build(&small,&branch));}
        assert!(small.assets.len()<d.assets.len());
    }
    fn display_bytes(texture:&Display)->Vec<u8>{
        use eframe::wgpu;
        let gpu=aetherflow_headless::gpu_context::shared().unwrap();
        let (width,height)=(texture.width(),texture.height());let stride=(width*4+255)&!255;
        let buffer=gpu.device.create_buffer(&wgpu::BufferDescriptor{label:Some("native node display proof"),size:u64::from(stride)*u64::from(height),usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
        let mut encoder=gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:texture.texture(),mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},wgpu::TexelCopyBufferInfo{buffer:&buffer,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:Some(height)}},wgpu::Extent3d{width,height,depth_or_array_layers:1});
        let submission=gpu.queue.submit([encoder.finish()]);let (tx,rx)=mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read,move|v|{let _=tx.send(v);});
        gpu.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(30))}).unwrap();rx.recv().unwrap().unwrap();
        let mapped=buffer.slice(..).get_mapped_range().unwrap();let bytes=mapped.chunks_exact(stride as usize).flat_map(|row|row[..width as usize*4].iter().copied()).collect();drop(mapped);buffer.unmap();bytes
    }
    #[test]
    #[ignore="native Metal exact source-free connected stock branch proof"]
    fn hollow_and_connected_stock_shader_branch_native_parity(){
        let root=std::path::PathBuf::from(std::env::var_os("AF_NODE_PREVIEW_EFFECTS").unwrap());
        aetherflow_headless::plugin_api::configure_external_effects(root,["com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","studio.aetherflow.levels","com.aetherflow.builtin.gradient","studio.aetherflow.invert","studio.aetherflow.exposure","com.aetherflow.builtin.brightness-contrast"].into_iter().map(str::to_owned).collect()).unwrap();
        let (d,w,_)=hollow_noise_fixture();
        let parity=|doc:&Document,w:&wf::Workflow,target:&Target,frame:i64|{
            let branch=isolated_procedural_branch(doc,w,target).unwrap();
            let small=isolated_branch_document(doc,&branch).unwrap();
            let time=Time::new(frame,i64::from(w.fps)).unwrap();
            let started=Instant::now();let original=wf::evaluate_image_branch_gpu_cancelable(doc,w,&target.node,&target.port,time,&||false).unwrap();let old=started.elapsed();
            let started=Instant::now();let detached=wf::evaluate_image_branch_gpu_cancelable(&small,&branch,&target.node,&target.port,time,&||false).unwrap();let new=started.elapsed();
            assert_eq!(original.role(),detached.role());
            assert_eq!(original.readback_image().unwrap().pixels,detached.readback_image().unwrap().pixels,"raw native connected shader parity {}",target.node);
            eprintln!("CONNECTED {} {} reachable={} raw exact {:.3}→{:.3}ms",target.node,target.port,branch.nodes.len(),old.as_secs_f64()*1000.,new.as_secs_f64()*1000.);
        };
        let mut qualified=std::collections::BTreeSet::new();
        for n in &w.nodes{
            let kind=n.kind.as_str();
            if !matches!(kind,"effect"|"composite"|"texture_maps")||qualified.contains(kind){continue;}
            for port in ports(n){
                let target=Target{workflow:w.id.clone(),node:n.id.clone(),port:port.into()};
                if isolated_procedural_branch(&d,&w,&target).is_some_and(|b|b.nodes.len()>1){
                    parity(&d,&w,&target,0);qualified.insert(kind);break;
                }
            }
        }
        assert!(qualified.contains("effect")&&qualified.contains("texture_maps"),"actual HOLLOW noise graph downstream connected scope");
        let mut fixture=wf::new_workflow("r62-native-shader-dag","R62 source-free shader DAG");fixture.width=96;fixture.height=64;fixture.fps=24;fixture.frames=12;
        let add=|w:&mut wf::Workflow,kind:&str,sources:Vec<(String,&str)>|{
            let mut n=wf::new_node(w,kind);
            for (i,(node,port)) in sources.into_iter().enumerate(){n.inputs[i]=Some(wf::Link{node,port:port.into()});}
            let id=n.id.clone();w.nodes.push(n);id
        };
        let noise=add(&mut fixture,"effect:turbulence_noise",vec![]);
        let gradient=add(&mut fixture,"effect:gradient",vec![]);
        let levels=add(&mut fixture,"effect:studio.aetherflow.levels",vec![(noise.clone(),"Image")]);
        let invert=add(&mut fixture,"effect:studio.aetherflow.invert",vec![(levels.clone(),"Image")]);
        let exposure=add(&mut fixture,"effect:studio.aetherflow.exposure",vec![(invert.clone(),"Image")]);
        let contrast=add(&mut fixture,"effect:com.aetherflow.builtin.brightness-contrast",vec![(exposure.clone(),"Image")]);
        let composite=add(&mut fixture,"composite",vec![(contrast.clone(),"Image"),(gradient.clone(),"Image")]);
        let matte=add(&mut fixture,"matte",vec![(composite.clone(),"Image"),(gradient.clone(),"Image")]);
        let canvas=add(&mut fixture,"canvas",vec![(matte.clone(),"Image")]);
        let maps=add(&mut fixture,"texture_maps",vec![(canvas.clone(),"Image")]);
        let mut full=d.clone();let mut book=wf::read(&full).unwrap();book.workflows.push(fixture.clone());wf::store(&mut full,&book).unwrap();
        // Each real stock stage and raw texture role uses the same exact
        // native evaluator, not a new shader approximation.
        for(node,port)in[(gradient.clone(),"Image"),(levels.clone(),"Image"),(invert,"Image"),(exposure,"Image"),(contrast,"Image"),(composite,"Image"),(matte,"Image"),(canvas,"Image"),(maps.clone(),"Normal"),(maps.clone(),"Roughness"),(maps.clone(),"Height")]{
            parity(&full,&fixture,&Target{workflow:fixture.id.clone(),node,port:port.into()},5);
        }
        let target=Target{workflow:fixture.id.clone(),node:levels,port:"Image".into()};
        let before=isolated_procedural_branch(&full,&fixture,&target).unwrap();let mut changed=fixture.clone();
        changed.nodes.iter_mut().find(|n|n.id==gradient).unwrap().effect.as_mut().unwrap().amount=0.5;
        assert_eq!(before,isolated_procedural_branch(&full,&changed,&target).unwrap(),"unrelated branch edit retains exact witness");
        changed.nodes.iter_mut().find(|n|n.id==noise).unwrap().effect.as_mut().unwrap().params.insert("scale".into(),31.);
        assert_ne!(before,isolated_procedural_branch(&full,&changed,&target).unwrap(),"upstream numeric edit invalidates descendant");
    }
    #[test]
    #[ignore="native GPU stock effect and actual numeric pointer edit latency"]
    fn hollow_native_noise_pointer_edit_and_settled_preview(){hollow_native_pointer(false);}
    #[test]
    #[ignore="native connected Levels real numeric pointer and validated release"]
    fn hollow_native_connected_levels_pointer_edit_and_settled_preview(){hollow_native_pointer(true);}
    fn hollow_native_pointer(levels:bool){
        use eframe::wgpu;
        let root=std::path::PathBuf::from(std::env::var_os("AF_NODE_PREVIEW_EFFECTS").unwrap());
        aetherflow_headless::plugin_api::configure_external_effects(root,["com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","studio.aetherflow.levels","com.aetherflow.builtin.gradient","studio.aetherflow.invert","studio.aetherflow.exposure","com.aetherflow.builtin.brightness-contrast"].into_iter().map(str::to_owned).collect()).unwrap();
        let(d,w,target)=hollow_noise_fixture();
        let target=if levels{
            w.nodes.iter().find_map(|n|if n.effect.as_ref().is_some_and(|e|e.kind=="studio.aetherflow.levels"){
                let t=Target{workflow:w.id.clone(),node:n.id.clone(),port:"Image".into()};
                isolated_procedural_branch(&d,&w,&t).is_some_and(|b|b.nodes.len()>1).then_some(t)
            }else{None}).expect("actual connected stock Levels in HOLLOW")
        }else{target};
        eprintln!("fixture workflow={} node={} dimensions={}x{}",w.name,target.node,w.width,w.height);
        let branch=isolated_procedural_branch(&d,&w,&target).unwrap();let small=isolated_branch_document(&d,&branch).unwrap();
        let prior=render_output(&d,&w,&target,0,&||false).unwrap();
        let next=render_output(&small,&branch,&target,0,&||false).unwrap();
        assert_eq!(display_bytes(&prior),display_bytes(&next),"matched native raw display output");
        if let Some(voronoi)=w.nodes.iter().find(|n|n.effect.as_ref().is_some_and(|e|e.kind=="com.aetherflow.builtin.voronoi-noise")&&n.inputs.iter().all(Option::is_none)){
            let vt=Target{workflow:w.id.clone(),node:voronoi.id.clone(),port:"Image".into()};
            let vb=isolated_procedural_branch(&d,&w,&vt).unwrap();let vd=isolated_branch_document(&d,&vb).unwrap();
            let v_old=render_output(&d,&w,&vt,0,&||false).unwrap();let v_new=render_output(&vd,&vb,&vt,0,&||false).unwrap();
            assert_eq!(display_bytes(&v_old),display_bytes(&v_new),"actual HOLLOW Voronoi display exact");
        }
        let gpu=aetherflow_headless::gpu_context::shared().unwrap();let backends=aetherflow_headless::gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));
        let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;
        for baseline in [true,false]{
            let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});
            let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
            let state=eframe::egui_wgpu::RenderState{instance,adapter:adapter.clone(),available_adapters:adapters.clone(),device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY};
            let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d.clone()).unwrap();s.show_splash=false;s.gpu_render_state=Some(state);
            s.authoring.nodes.workflows.session=s.session.session_id();s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.selected=Some(target.node.clone());s.authoring.nodes.workflows.node_output.baseline_request=baseline;
            s.ux.prefs.node_inspector_width=460.;
            let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
            let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1900.,1050.))),events,..Default::default()},|ui|s.node_editor(ui));};
            let current=|s:&Studio|s.native_node_inspector_preview.as_ref().map(|t|t.output.clone());
            let committed=|s:&Studio|{let b=wf::read(s.session.document()).unwrap();b.workflows.iter().find(|x|x.id==target.workflow).unwrap().nodes.iter().find(|n|n.id==target.node).unwrap().effect.as_ref().unwrap().clone()};
            let wait=|s:&mut Studio,old:Option<&Display>|{
                let start=Instant::now();loop{draw(s,vec![]);
                    if let Some(c)=current(s){if old.is_none_or(|o|!Arc::ptr_eq(o,&c)){return(c,start.elapsed());}}
                    assert!(start.elapsed()<Duration::from_secs(45),"Node preview timeout baseline={baseline}");
                    std::thread::sleep(Duration::from_millis(8));
                }
            };
            let (old,cold)=wait(&mut s,None);
            let param=if levels{"rgbGamma"}else{"scale"};let rect=ctx.data(|data|data.get_temp::<Rect>(egui::Id::new(("workflow-preview-param-rect",param)))).expect("actual scale control");
            let at=rect.center();let event=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
            let start=Instant::now();let before=committed(&s);let revision_before=s.session.revision();
            draw(&mut s,vec![egui::Event::PointerMoved(at),event(at,true)]);
            let drag=at+egui::vec2(if levels{10.}else{35.},0.);draw(&mut s,vec![egui::Event::PointerMoved(drag)]);
            let changed=committed(&s);
            let first_commit=start.elapsed();
            if changed!=before||!baseline{if !baseline{assert_eq!(s.session.revision(),revision_before,"draft does not author on drag");assert!(s.authoring.nodes.workflows.node_output.draft.is_some(),"actual numeric draft active");}
                let (_first,after)=wait(&mut s,Some(&old));eprintln!("baseline={baseline} drag commit_ms={:.3} first_preview_ms={:.3} cold_ms={:.3}",first_commit.as_secs_f64()*1000.,(first_commit+after).as_secs_f64()*1000.,cold.as_secs_f64()*1000.);
            }
            // Three rapid new values followed by release; latest value must
            // remain the actual settled texture, not an older worker result.
            let rapid=if levels{[16.,22.,28.]}else{[61.,94.,133.]};
            for dx in rapid{draw(&mut s,vec![egui::Event::PointerMoved(at+egui::vec2(dx,0.))]);}
            let pre_release=current(&s).unwrap();
            let released=Instant::now();draw(&mut s,vec![event(at+egui::vec2(rapid[2],0.),false)]);
            let final_effect=committed(&s);if !baseline{assert_eq!(s.session.revision(),revision_before+1,"one release commit");assert!(s.authoring.nodes.workflows.node_output.draft.is_none());}assert_ne!(before,final_effect,"real pointer changed authored noise parameter");
            let (settled,_)=wait(&mut s,Some(&pre_release));
            let settled_elapsed=released.elapsed();
            let snap=s.session.snapshot();let book=wf::read(&snap.document).unwrap();let (settled_workflow,_)=target.resolve(&book).unwrap();
            let expected=render_output(&snap.document,settled_workflow,&target,0,&||false).unwrap();
            assert_eq!(display_bytes(&settled),display_bytes(&expected),"settled latest native texture must exactly match committed final value");
            for _ in 0..5{draw(&mut s,vec![]);}
            assert_eq!(display_bytes(&current(&s).unwrap()),display_bytes(&expected),"late stale completion cannot replace final");
            eprintln!("baseline={baseline} release_settled_ms={:.3} cold_ms={:.3} scale_before={:?} scale_after={:?}",settled_elapsed.as_secs_f64()*1000.,cold.as_secs_f64()*1000.,before.params.get(param),final_effect.params.get(param));
            if !baseline{
                // One Undo and one Redo are enough to restore the exact edit.
                let authored=wf::read(s.session.document()).unwrap();
                s.session.undo(s.session.revision()).unwrap();
                assert_eq!(wf::read(s.session.document()).unwrap(),wf::read(&d).unwrap());
                s.session.redo(s.session.revision()).unwrap();
                assert_eq!(wf::read(s.session.document()).unwrap(),authored);
                for _ in 0..2{draw(&mut s,vec![]);}
                let revision=s.session.revision();
                let rect=ctx.data(|data|data.get_temp::<Rect>(egui::Id::new(("workflow-preview-param-rect",param)))).unwrap();
                let at=rect.center();let tip=at+egui::vec2(51.,0.);
                draw(&mut s,vec![egui::Event::PointerMoved(at),event(at,true)]);
                draw(&mut s,vec![egui::Event::PointerMoved(tip)]);
                assert!(s.authoring.nodes.workflows.node_output.draft.is_some());
                draw(&mut s,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
                draw(&mut s,vec![event(tip,false)]);
                assert_eq!(s.session.revision(),revision,"Escape aborts numeric draft without history");
                assert_eq!(wf::read(s.session.document()).unwrap(),authored);
                assert!(s.authoring.nodes.workflows.node_output.draft.is_none());
                draw(&mut s,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:false,repeat:false,modifiers:Default::default()}]);
                // Focus loss during another real pointer drag also cancels.
                let rect=ctx.data(|data|data.get_temp::<Rect>(egui::Id::new(("workflow-preview-param-rect",param)))).unwrap();
                let at=rect.center();let tip=at+egui::vec2(50.,0.);
                draw(&mut s,vec![egui::Event::PointerMoved(at),event(at,true)]);
                draw(&mut s,vec![egui::Event::PointerMoved(tip)]);
                assert!(s.authoring.nodes.workflows.node_output.draft.is_some());
                let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1900.,1050.))),focused:false,..Default::default()},|ui|s.node_editor(ui));
                draw(&mut s,vec![event(tip,false)]);
                assert_eq!(s.session.revision(),revision,"focus loss aborts without authored changes");
                assert_eq!(wf::read(s.session.document()).unwrap(),authored);
                eprintln!("exact one Undo/Redo; real Escape and focus loss pointer cancel pass");
                if levels{
                    let bar=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("r62-levels-input-handle-proof"))).expect("actual Levels input handle bar");
                    let from=egui::pos2(bar.left()+1.,bar.center().y);
                    let to=egui::pos2(bar.left()+bar.width()*0.25,bar.center().y);
                    let previous=committed(&s);let revision=s.session.revision();
                    draw(&mut s,vec![egui::Event::PointerMoved(from),event(from,true)]);
                    draw(&mut s,vec![egui::Event::PointerMoved(to)]);
                    assert_eq!(s.session.revision(),revision,"Levels handle must remain transient");
                    assert!(s.authoring.nodes.workflows.node_output.draft.is_some(),"actual connected Levels handle draft");
                    draw(&mut s,vec![event(to,false)]);
                    assert_eq!(s.session.revision(),revision+1);
                    assert_ne!(committed(&s),previous);
                    eprintln!("real connected Levels numeric and handle drafts one validated release commit");
                }
            }
        }
    }
    fn chart()->(Document,wf::Workflow,String,String){
        let mut d=editor::blank();
        let c=d.composition_mut();c.width=32;c.height=16;c.duration=Time::new(6,1).unwrap();
        let l=&mut c.layers[0];l.source=None;l.size=[32.,16.];l.position=[0.,0.];l.color_linear=[0.2,0.2,0.2,1.];l.tracks.clear();
        let mut high=l.clone();high.id="node-chart-high".into();high.position=[16.,0.];high.size=[16.,16.];high.color_linear=[0.8,0.8,0.8,1.];
        c.layer_order.push(high.id.clone());c.layers.push(high);
        let mut w=wf::new_workflow("preview-chart","Native node preview chart");w.width=32;w.height=16;w.fps=24;w.frames=144;
        let mut source=wf::new_node(&w,"composition");wf::bind(&d,&mut source,&d.composition().id).unwrap();let src=source.id.clone();w.nodes.push(source);
        let mut maps=wf::new_node(&w,"texture_maps");maps.inputs[0]=Some(wf::Link{node:src.clone(),port:"Layer".into()});let mid=maps.id.clone();w.nodes.push(maps);
        let mut effect=wf::new_node(&w,"effect:invert");effect.inputs[0]=Some(wf::Link{node:src,port:"Layer".into()});let effect_id=effect.id.clone();w.nodes.push(effect);
        editor::feature(&mut d,"color-effects.v1");
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        (d,w,mid,effect_id)
    }
    #[test]
    fn explicit_texture_maps_generate_pointer_and_all_result_states_no_document_edit(){
        let(d,w,map,_)=chart();let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.replace_project(d);let snap=studio.session.snapshot();
        studio.authoring.nodes.workflows.active=w.id.clone();studio.authoring.nodes.workflows.selected=Some(map.clone());
        studio.authoring.nodes.workflows.node_output.observe(snap.session_id,&w,Some(&map),0,"");
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(450.,700.));
        let draw=|studio:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|studio.workflow_node_inspector_preview(ui,&w,&PaintSnapshot::from_owned(&snap)));
        });out.textures_delta.clear();};
        draw(&mut studio,vec![]);let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("generate-native-map-batch"))).unwrap().center();
        let button=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        draw(&mut studio,vec![egui::Event::PointerMoved(p),button(true)]);draw(&mut studio,vec![button(false)]);
        for _ in 0..6{draw(&mut studio,vec![]);}
        let b=studio.authoring.nodes.workflows.node_output.map_batch.as_ref().expect("real Generate button creates batch");
        assert_eq!(b.result.len(),5);assert_eq!(b.ready(),0,"CPU/no GPU display must report actual failure, never fake success");
        assert!(b.result.values().all(|r|r.as_ref().err().is_some_and(|e|e.contains("GPU display unavailable"))));
        assert_eq!(studio.session.snapshot().document,snap.document);assert_eq!(studio.session.revision(),snap.revision);
        let mut batch=b.clone();batch.result.clear();
        for port in aetherflow_headless::texture_maps::PORTS{assert_eq!(batch.next(),Some(port));batch.result.insert(port.into(),Ok(()));}
        assert!(batch.next().is_none());assert_eq!(batch.ready(),5);
        let mut missing=w.clone();missing.nodes.iter_mut().find(|n|n.id==map).unwrap().inputs[0]=None;
        assert!(!map_refresh_ready(&missing,missing.nodes.iter().find(|n|n.id==map).unwrap()));
    }
    #[test]
    fn native_material_height_preview_uses_real_connected_data_independent_of_geometry_amount(){
        let(mut d,mut w,map,_)=chart();let mut mat=wf::new_node(&w,"material");
        let index=wf::inputs(&mat).iter().position(|p|*p=="Height").unwrap();
        mat.inputs[index]=Some(wf::Link{node:map.clone(),port:"Height".into()});
        assert_eq!(mat.material.as_ref().unwrap().maps.displacement,0.);
        assert_eq!(ports(&mat),vec!["Shaded sample","Height"]);
        let id=mat.id.clone();let link=material_preview_source(&mat,"Height").unwrap();assert_eq!(link.node,map);assert_eq!(link.port,"Height");w.nodes.push(mat);
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let t=Time::new(0,1).unwrap();let before=d.serialize().unwrap();
        let target=Target{workflow:w.id.clone(),node:id,port:"Height".into()};
        let book=wf::read(&d).unwrap();assert!(target.resolve(&book).is_some());
        let image=wf::evaluate_image_branch(&d,&w,&link.node,&link.port,t).unwrap();
        assert_eq!(image.role,aetherflow_headless::render::ImageRole::Height);assert!(image.pixels.windows(2).any(|p|p[0]!=p[1]));
        assert_eq!(contain_node_preview([32.,16.],180.,124.),egui::vec2(180.,90.));
        assert_eq!(contain_node_preview([16.,32.],180.,124.),egui::vec2(62.,124.));
        assert_eq!(d.serialize().unwrap(),before);
    }
    #[test]
    #[ignore="Exclusive native Metal lease; real Generate button completes five preview requests"]
    fn explicit_texture_maps_generate_native_pointer_all_five_ready(){
        use aetherflow_headless::{gpu_context,gpu_backend};use eframe::wgpu;
        let gpu=gpu_context::shared().unwrap();let backends=gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        let gpu_state=eframe::egui_wgpu::RenderState{instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,
            queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY};
        let(d,w,map,_)=chart();let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.replace_project(d);studio.gpu_render_state=Some(gpu_state);let snap=studio.session.snapshot();
        studio.authoring.nodes.workflows.active=w.id.clone();studio.authoring.nodes.workflows.selected=Some(map.clone());
        studio.authoring.nodes.workflows.node_output.observe(snap.session_id,&w,Some(&map),0,"");
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(450.,700.));
        let draw=|studio:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|studio.workflow_node_inspector_preview(ui,&w,&PaintSnapshot::from_owned(&snap)));
        });out.textures_delta.clear();};
        draw(&mut studio,vec![]);let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("generate-native-map-batch"))).unwrap().center();
        let button=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        draw(&mut studio,vec![egui::Event::PointerMoved(p),button(true)]);draw(&mut studio,vec![button(false)]);
        let deadline=Instant::now()+Duration::from_secs(12);
        while studio.authoring.nodes.workflows.node_output.map_batch.as_ref().is_some_and(|b|b.next().is_some())&&Instant::now()<deadline{
            std::thread::sleep(Duration::from_millis(16));draw(&mut studio,vec![]);
        }
        let state=&studio.authoring.nodes.workflows.node_output;let batch=state.map_batch.as_ref().unwrap();
        assert_eq!(batch.ready(),5,"Actual five GPU outputs: {:?}",batch.result);
        for port in aetherflow_headless::texture_maps::PORTS{
            assert!(state.slots.iter().any(|slot|slot.key.target.node==map&&slot.key.target.port==port&&matches!(slot.result,Some(Ok(_)))));
        }
        assert!(studio.native_node_inspector_preview.is_some());assert_eq!(studio.session.revision(),snap.revision);assert_eq!(studio.session.snapshot().document,snap.document);
    }
    #[test]
    #[ignore="Exclusive native Metal lease; actual material Height inspection and five maps"]
    fn native_material_height_and_explicit_maps_gpu_actual_outputs(){
        let(mut d,mut w,map,_)=chart();let mut mat=wf::new_node(&w,"material");let index=wf::inputs(&mat).iter().position(|p|*p=="Height").unwrap();
        mat.inputs[index]=Some(wf::Link{node:map.clone(),port:"Height".into()});let id=mat.id.clone();w.nodes.push(mat);
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let before=d.serialize().unwrap();
        let target=Target{workflow:w.id.clone(),node:id,port:"Height".into()};
        let result=render_output(&d,&w,&target,0,&||false).unwrap();assert_eq!((result.width(),result.height()),(32,16));
        for port in aetherflow_headless::texture_maps::PORTS{
            let target=Target{workflow:w.id.clone(),node:map.clone(),port:port.into()};
            let result=render_output(&d,&w,&target,0,&||false).unwrap();assert_eq!((result.width(),result.height()),(32,16));
        }
        assert_eq!(d.serialize().unwrap(),before);
    }
    #[test]
    fn node_output_selection_port_pin_does_not_change_authored_workflow(){
        let (d,w,map,fx)=chart();let before=d.serialize().unwrap();let mut state=PreviewState::default();
        assert!(state.observe(7,&w,Some(&map),143,"source"));
        assert_eq!(state.viewer.as_ref().unwrap().port,"Normal");state.set_inspector_port("Height");
        assert_eq!(state.viewer.as_ref().unwrap().port,"Height");state.pinned=true;
        assert!(!state.observe(7,&w,Some(&fx),143,"source"));
        assert_eq!(state.viewer.as_ref().unwrap().node,map);
        assert_eq!(state.inspector.as_ref().unwrap().node,fx);
        assert!(!state.open_inspector(143,"source"),"Pin prevents changing viewer target");
        state.close_viewer();assert!(state.viewer.is_none());assert!(state.open_inspector(143,"source"));
        assert_eq!(state.viewer.as_ref().unwrap().port,"Image");assert_eq!(d.serialize().unwrap(),before);
        state.pinned=true;assert!(state.observe(8,&w,Some(&map),1,"source"));assert!(!state.pinned,"Project switch must clear previous pin");
    }
    #[test]
    #[ignore="requires the explicit copied actual R71 Material-click recovery"]
    fn actual_recovered_material_pointer_retires_hidden_timeline_and_off_click_output(){
        let path=std::env::var_os("AF_R72_MATERIAL_CLICK_RECOVERY").expect("copied actual R71 material-click recovery");
        let d=storage::open(std::path::Path::new(&path)).unwrap();
        let w=wf::read(&d).unwrap().workflows.remove(0);
        let material=w.nodes.iter().find(|n|n.kind=="material").unwrap().id.clone();
        let geometry=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();
        let owner=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().object_layer.clone().unwrap();
        assert_eq!(aetherflow_headless::mograph3d::plan(&d,&owner,Time::new(0,1).unwrap(),aetherflow_headless::parenting3d::IDENTITY).unwrap().placements.len(),12);
        let(tx,requests)=mpsc::sync_channel(8);let(results,rx)=mpsc::sync_channel(8);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d.clone()).unwrap();
        s.authoring.nodes.workflows.session=s.session.session_id();s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
        s.ux.split_item=false;s.alpha.item_window=false;s.ux.panel_regions.remove("Item viewer");
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(2300.,1450.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|s.node_editor(ui));};
        let point_click=|s:&mut Studio,p:egui::Pos2|{for pressed in [true,false]{draw(s,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}draw(s,vec![]);};
        let click=|s:&mut Studio,node:&str|{draw(s,vec![]);let r=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("workflow-node-header-route-test",node)))).unwrap();
            point_click(s,r.center());assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(node));};
        let blank=|s:&mut Studio|{draw(s,vec![]);let r=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("workflow-node-route-canvas-test"))).unwrap();
            point_click(s,r.right_bottom()-egui::vec2(30.,30.));assert!(s.authoring.nodes.workflows.selected.is_none());};
        let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
            revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
            result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::WHITE]),"old hidden composition".into())};
        let pending=|s:&mut Studio|{
            let snap=s.session.snapshot();let target=s.authoring.nodes.workflows.node_output.viewer.clone().unwrap();
            let key=Key{session:snap.session_id,registry:None,dependency:Dependency::Whole{revision:snap.revision,generation:s.preview_cache.generation,source_stamp:0},target,frame:0,channel:DisplayChannel::Rgb};
            let(tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));
            s.authoring.nodes.workflows.node_output.slots.push(Slot{key,cancel:cancel.clone(),pending:Some(rx),result:None});(tx,cancel)
        };
        s.request_render(&ctx);let old=requests.try_recv().expect("visible Composition requests native preview");
        let cached=ctx.load_texture("prior authored frame",egui::ColorImage::new([1,1],vec![Color32::GRAY]),egui::TextureOptions::LINEAR);
        s.preview_cache.insert(0,cached);
        click(&mut s,&material);
        assert!(s.automatic_node_item_hides_timeline());
        results.send(ready(&old)).unwrap();s.request_render(&ctx);
        assert!(s.timeline_route_gate.is_suppressed());assert!(!s.render_epochs.is_work_current(old.ticket));
        assert!(requests.try_recv().is_err());assert!(s.shown.is_none());assert!(s.preview_cache.contains(0));
        let (obsolete_tx,obsolete_cancel)=pending(&mut s);
        blank(&mut s);assert!(!s.alpha.item_view);assert!(s.authoring.nodes.workflows.node_output.viewer.is_none());
        assert!(obsolete_cancel.load(Ordering::Acquire),"deselect retires automatic material work even with no next image widget");
        assert!(obsolete_tx.send(Err("late obsolete Material thumbnail".into())).is_err(),"obsolete receiver must be gone");
        s.frame=7;s.request_render(&ctx);let current=requests.try_recv().expect("return to visible Composition");
        assert!(!s.timeline_route_gate.is_suppressed());assert_eq!(current.frame,7);
        assert!(!s.render_epochs.is_scope_current(old.ticket));
        // Repeat through a typed Geometry selection instead of blank space.
        click(&mut s,&material);s.request_render(&ctx);assert!(!s.render_epochs.is_work_current(current.ticket));
        assert!(requests.try_recv().is_err());let (tx,cancel)=pending(&mut s);
        click(&mut s,&geometry);assert!(!s.alpha.item_view);assert!(cancel.load(Ordering::Acquire));assert!(tx.send(Err("late".into())).is_err());
        // A deliberate pin remains active even when no Material is selected.
        click(&mut s,&material);let (_tx,pinned)=pending(&mut s);
        s.authoring.nodes.workflows.node_output.pinned=true;blank(&mut s);
        assert!(s.alpha.item_view&&s.authoring.nodes.workflows.node_output.viewer.is_some());assert!(!pinned.load(Ordering::Acquire));
        s.request_render(&ctx);assert!(s.timeline_route_gate.is_suppressed());
        // Explicit Timeline transport is not preempted by selected node Item.
        s.playing=true;s.frame=8;s.request_render(&ctx);assert!(!s.timeline_route_gate.is_suppressed());assert_eq!(requests.try_recv().unwrap().frame,8);
        s.playing=false;s.request_render(&ctx);assert!(s.timeline_route_gate.is_suppressed());
        // Explicit RAM fill remains eligible with an auto Item covering Composition.
        s.cache_intent=preview::CacheIntent::RamFillAndPlay{first:0,last:4};s.cache_cursor=1;s.request_render(&ctx);
        assert!(!s.timeline_route_gate.is_suppressed());assert!(requests.try_recv().is_ok());
        s.cache_intent=preview::CacheIntent::Idle;s.request_render(&ctx);assert!(s.timeline_route_gate.is_suppressed());
        // Visible split Item does not hide the Timeline or invalidate its lane.
        s.authoring.nodes.workflows.node_output.pinned=false;
        s.authoring.nodes.workflows.node_output.close_viewer();s.alpha.item_view=false;s.ux.split_item=true;
        click(&mut s,&material);assert!(!s.automatic_node_item_hides_timeline());assert!(!s.alpha.item_view);
        s.frame=9;s.request_render(&ctx);assert!(!s.timeline_route_gate.is_suppressed());assert_eq!(requests.try_recv().unwrap().frame,9);
        // An explicitly opened output is intentional even after blank selection.
        let state=&mut s.authoring.nodes.workflows.node_output;
        assert!(state.open_inspector(0,&s.project_selection));let(_tx,explicit)=pending(&mut s);
        blank(&mut s);assert!(s.authoring.nodes.workflows.node_output.viewer.is_some());assert!(!explicit.load(Ordering::Acquire));
        assert_eq!(s.session.document(),&d);
        println!("Actual recovered 12-placement Material pointer in/off twice: hidden Timeline cancelled, obsolete output receiver dropped, prior authored cache retained, visible composition/split and explicit Timeline/cache/Item pin/open preserved.");
    }
    #[test]
    fn actual_material_to_geometry_branch_pointer_routes_and_delete_undo(){
        let mut d=editor::blank();let mut w=wf::new_workflow("qa-material-geometry-route","Material branch routes");
        let mut n=wf::new_node(&w,"primitive_source");n.position=[40.,50.];let raw=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"extrude_face");n.position=[280.,50.];let extrude=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"smooth_subdivision");n.position=[530.,50.];let smooth=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"material");n.position=[40.,260.];let material=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"set_material");n.position=[530.,260.];let set=n.id.clone();w.nodes.push(n);
        for(to,idx,from,port)in[(&extrude,0,&raw,"Geometry"),(&smooth,0,&extrude,"Geometry"),(&set,0,&extrude,"Geometry"),(&set,1,&material,"Material")]{
            wf::connect_in_document(&d,&mut w,to,idx,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();
        }
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d.clone()).unwrap();s.gpu_device_lost=Some("CPU-only real branch route test".into());
        s.authoring.nodes.workflows.session=s.session.session_id();s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1800.,1100.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|s.node_editor(ui));};
        let click=|s:&mut Studio,node:&str|{draw(s,vec![]);let r=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("workflow-node-header-route-test",node)))).unwrap();let p=r.center();
            for pressed in [true,false]{draw(s,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}draw(s,vec![]);assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(node));};
        click(&mut s,&material);assert!(s.alpha.item_view);assert!(s.authoring.nodes.workflows.node_output.auto_item_route);
        let snap=s.session.snapshot();let target=s.authoring.nodes.workflows.node_output.viewer.clone().unwrap();
        let key=Key{session:snap.session_id,registry:None,dependency:Dependency::Whole{revision:snap.revision,generation:0,source_stamp:0},target,frame:0,channel:DisplayChannel::Rgb};
        let(_tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));s.authoring.nodes.workflows.node_output.slots.push(Slot{key,cancel:cancel.clone(),pending:Some(rx),result:None});
        for id in [&extrude,&set,&smooth]{
            click(&mut s,id);assert!(!s.alpha.item_view);assert!(s.authoring.nodes.workflows.node_output.viewer.is_none());assert!(s.smart_viewer_is_node());
            let snap=s.session.snapshot();let graph=wf::read(&snap.document).unwrap().workflows.into_iter().find(|v|v.id==w.id).unwrap();
            assert!(super::super::geometry_inspection_source(&snap.document,&graph,id).is_ok());
        }
        assert!(cancel.load(Ordering::Acquire),"obsolete automatic material worker retired");
        click(&mut s,&material);assert!(s.alpha.item_view);
        s.authoring.nodes.workflows.node_output.pinned=true;click(&mut s,&smooth);assert!(s.alpha.item_view,"explicit pinned material Item remains");
        s.authoring.nodes.workflows.node_output.pinned=false;click(&mut s,&material);click(&mut s,&smooth);assert!(!s.alpha.item_view);
        let before=s.session.snapshot();s.delete_workflow_node();assert!(s.session.revision()>before.revision);s.history(false);assert_eq!(s.session.document(),&before.document);
        click(&mut s,&material);click(&mut s,&smooth);assert!(!s.alpha.item_view);assert!(s.smart_viewer_is_node());
    }
    #[test]
    #[ignore="exclusive native GPU; actual material / geometry branch route and pixels"]
    fn actual_material_geometry_branch_routes_native_pixels(){
        let mut d=editor::blank();let mut w=wf::new_workflow("qa-material-geometry-route","Material branch routes");
        let mut n=wf::new_node(&w,"primitive_source");n.position=[40.,50.];let raw=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"extrude_face");n.position=[280.,50.];let extrude=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"smooth_subdivision");n.position=[530.,50.];let smooth=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"material");n.position=[40.,260.];n.material.as_mut().unwrap().color=[0.85,0.12,0.10];let material=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"set_material");n.position=[530.,260.];let set=n.id.clone();w.nodes.push(n);
        for(to,idx,from,port)in[(&extrude,0,&raw,"Geometry"),(&smooth,0,&extrude,"Geometry"),(&set,0,&extrude,"Geometry"),(&set,1,&material,"Material")]{
            wf::connect_in_document(&d,&mut w,to,idx,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();
        }
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d.clone()).unwrap();
        let gpu=aetherflow_headless::gpu_context::shared().unwrap();let backends=aetherflow_headless::gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        s.gpu_render_state=Some(eframe::egui_wgpu::RenderState{instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY});
        s.authoring.nodes.workflows.session=s.session.session_id();s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(2200.,1100.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|root|{
            egui::Panel::left("branch-route-node-editor").exact_size(1400.).show(root,|ui|s.node_editor(ui));
            egui::CentralPanel::default().show(root,|ui|{if !s.alpha.item_view{s.node_canvas_viewer(ui);}});
        });};
        let click=|s:&mut Studio,node:&str|{draw(s,vec![]);let r=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("workflow-node-header-route-test",node)))).unwrap();let p=r.center();
            for pressed in [true,false]{draw(s,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}draw(s,vec![]);assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(node));};
        click(&mut s,&material);assert!(s.alpha.item_view);assert!(s.authoring.nodes.workflows.node_output.auto_item_route);
        let mut displays=vec![];
        let wait=|s:&mut Studio,id:&str|{
            let start=Instant::now();loop{draw(s,vec![]);
                let state=&s.authoring.nodes.workflows.canvas_state.geometry_inspection;
                if state.displayed.as_ref().is_some_and(|k|k.node==id&&k.revision==s.session.revision())&&state.texture.is_some(){
                    return display_bytes(&s.native_node_preview.as_ref().unwrap().output);
                }
                assert!(start.elapsed()<Duration::from_secs(15),"selected geometry native display {id}: {:?}",state.error);std::thread::sleep(Duration::from_millis(5));
            }
        };
        for id in [&extrude,&set,&smooth]{
            click(&mut s,id);assert!(!s.alpha.item_view);assert!(s.authoring.nodes.workflows.node_output.viewer.is_none());assert!(s.smart_viewer_is_node());
            let snap=s.session.snapshot();let graph=wf::read(&snap.document).unwrap().workflows.into_iter().find(|v|v.id==w.id).unwrap();
            assert!(super::super::geometry_inspection_source(&snap.document,&graph,id).is_ok());
            displays.push(wait(&mut s,id));
        }
        assert_ne!(displays[0],displays[1],"Set Material actual selected pixels differ from Extrude");assert_ne!(displays[0],displays[2],"Smooth actual selected pixels differ from Extrude");
        click(&mut s,&material);assert!(s.alpha.item_view);
        s.authoring.nodes.workflows.node_output.pinned=true;click(&mut s,&smooth);assert!(s.alpha.item_view,"explicit pinned material Item remains");
        s.authoring.nodes.workflows.node_output.pinned=false;click(&mut s,&material);click(&mut s,&smooth);assert!(!s.alpha.item_view);
        let before=s.session.snapshot();s.delete_workflow_node();assert!(s.session.revision()>before.revision);s.history(false);assert_eq!(s.session.document(),&before.document);
        click(&mut s,&material);click(&mut s,&smooth);assert!(!s.alpha.item_view);assert!(s.smart_viewer_is_node());assert_eq!(wait(&mut s,&smooth),displays[2],"exact restored selected branch pixels after delete/Undo");
    }
    fn shaded_thumbnail_pointer_fixture(native:bool){
        use aetherflow_headless::text3d::materials;
        let mut d=editor::blank();let mut w=wf::new_workflow("qa-shaded-thumbnail","Native shaded thumbnail");w.width=640;w.height=360;
        let mut n=wf::new_node(&w,"material");let node=n.id.clone();n.material.as_mut().unwrap().metallic=0.1;let surf=n.material.clone().unwrap();w.nodes.push(n);
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d=materials::set(&d,"qa-shaded-thumbnail-material",Some(materials::Material{name:"Native thumbnail material".into(),surface:surf,graph:Some(materials::GraphSource{workflow:w.id.clone(),node:node.clone()})})).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d).unwrap();
        if native{
            let gpu=aetherflow_headless::gpu_context::shared().unwrap();let backends=aetherflow_headless::gpu_backend::selected_backends().unwrap();
            let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
            let target_format=wgpu::TextureFormat::Rgba8Unorm;let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
            s.gpu_render_state=Some(eframe::egui_wgpu::RenderState{instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY});
        }
        s.authoring.nodes.workflows.session=s.session.session_id();s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.selected=Some(node.clone());s.ux.prefs.node_inspector_width=460.;
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1900.,1100.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|s.node_editor(ui));};
        draw(&mut s,vec![]);draw(&mut s,vec![]);
        let start=Instant::now();if native{while s.native_node_inspector_preview.is_none(){draw(&mut s,vec![]);assert!(start.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(6));}}
        let sample=s.native_node_inspector_preview.as_ref().map(|p|p.output.clone());
        let area=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("shaded-thumbnail-area-test"))).unwrap();assert_eq!(area.width(),area.height());
        let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("shaded-thumbnail-metallic-control"))).unwrap().center();
        let before=s.session.revision();let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
        draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);
        let mut current=p;for i in 1..=8{current=p+egui::vec2(i as f32*5.,0.);draw(&mut s,vec![egui::Event::PointerMoved(current)]);
            let now=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("shaded-thumbnail-area-test"))).unwrap();assert_eq!(now,area,"thumbnail never reflows during edit");
            if let Some(old)=&sample{assert!(Arc::ptr_eq(&s.native_node_inspector_preview.as_ref().unwrap().output,old));assert!(!s.authoring.nodes.workflows.node_output.slots.iter().any(|slot|slot.key.target.port=="Shaded sample"&&slot.pending.is_some()));}
        }
        assert!(s.session.revision()>before,"actual authored Metallic changed");
        draw(&mut s,vec![button(current,false)]);
        if let Some(old)=sample{
            let start=Instant::now();while Arc::ptr_eq(&s.native_node_inspector_preview.as_ref().unwrap().output,&old){draw(&mut s,vec![]);assert!(start.elapsed()<Duration::from_secs(30));std::thread::sleep(Duration::from_millis(6));}
            let fresh=s.native_node_inspector_preview.as_ref().unwrap().output.clone();assert_ne!(display_bytes(&old),display_bytes(&fresh));
            let fit=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("shaded-thumbnail-fit-test"))).unwrap();assert_eq!(fit.width(),fit.height());assert_eq!(fit,area);
            eprintln!("Native material sample retained throughout drag; release update {:.3}ms",start.elapsed().as_secs_f64()*1000.);
        }
    }
    #[test]
    fn material_thumbnail_actual_pointer_fixed_square_cpu(){shaded_thumbnail_pointer_fixture(false);}
    #[test]
    #[ignore="exclusive native GPU; actual material thumbnail release-only"]
    fn material_thumbnail_actual_pointer_release_native(){shaded_thumbnail_pointer_fixture(true);}
    #[test]
    fn node_output_stale_cancel_and_shared_request_identity(){
        let (d,w,map,_)=chart();let snap=Session::new(d).unwrap().snapshot();let mut state=PreviewState::default();
        state.observe(snap.session_id,&w,Some(&map),0,"");
        let target=state.viewer.clone().unwrap();assert_eq!(state.inspector,Some(target.clone()));
        let key=Key{session:snap.session_id,registry:None,dependency:Dependency::Whole{revision:snap.revision,generation:0,source_stamp:1},target,frame:0,channel:DisplayChannel::Rgb};
        let (tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));
        state.slots.push(Slot{key,cancel:cancel.clone(),pending:Some(rx),result:None});
        assert_eq!(state.slots.len(),1,"Same viewer/inspector key owns a single shared preview slot");
        state.cleanup(&PaintSnapshot::from_owned(&snap),0,None,2);assert!(cancel.load(Ordering::Acquire));assert!(state.slots.is_empty());assert!(tx.send(Err("stale".into())).is_err());
    }
    #[test]
    fn node_output_existing_item_route_native_panel_no_project_edit(){
        use aetherflow_headless::text3d::materials;
        let (mut d,mut w,map,_)=chart();
        let mut mat=wf::new_node(&w,"material");mat.inputs[5]=Some(wf::Link{node:map.clone(),port:"Height".into()});let node=mat.id.clone();let surf=mat.material.clone().unwrap();w.nodes.push(mat);
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        d=materials::set(&d,"node-preview-material",Some(materials::Material{name:"Editable preview graph".into(),surface:surf,graph:Some(materials::GraphSource{workflow:w.id.clone(),node})})).unwrap();
        assert!(material_provider(&d,&w.id));
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.replace_project(d.clone());
        let snap=studio.session.snapshot();
        studio.authoring.nodes.workflows.session=snap.session_id;
        studio.authoring.nodes.workflows.active=w.id.clone();studio.authoring.nodes.workflows.context=w.id.clone();
        studio.authoring.nodes.workflows.selected=Some(map.clone());studio.authoring.nodes.workflows.preview_frame=143;
        studio.ux.split_item=false;studio.alpha.item_window=false;
        let ctx=egui::Context::default();
        let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,700.))),..Default::default()},|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|studio.node_editor(ui));
        });
        assert!(studio.alpha.item_view,"Selecting an image-producing node opens the existing Item Viewer");
        assert_eq!(studio.authoring.nodes.workflows.node_output.viewer.as_ref().unwrap().node,map);
        let _=ctx.run_ui(Default::default(),|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|assert!(studio.workflow_node_item_viewer(ui,false)));
        });
        assert_eq!(studio.session.snapshot().document,snap.document,"Node solo must not create a saved Viewer or alter project data");
        assert_eq!(studio.session.revision(),snap.revision);
    }
    #[test]
    #[ignore="actual native Metal branch output and raw data display format"]
    fn node_output_texture_maps_native_gpu_late_frame(){
        let (d,w,map,_)=chart();let before=d.serialize().unwrap();
        let t=Time::new(143,24).unwrap();
        for (port,role) in [("Normal",aetherflow_headless::render::ImageRole::Normal),("Roughness",aetherflow_headless::render::ImageRole::Roughness),("Height",aetherflow_headless::render::ImageRole::Height)]{
            let target=Target{workflow:w.id.clone(),node:map.clone(),port:port.into()};
            let frame=wf::evaluate_image_branch_gpu_cancelable(&d,&w,&map,port,t,&||false).unwrap();
            assert_eq!(frame.role(),role);assert_eq!(frame.time(),t);
            let pixels=frame.readback_image().unwrap().pixels;
            assert!(pixels.windows(2).any(|p|p[0]!=p[1]),"actual nonflat derived map");
            let display=render_output(&d,&w,&target,143,&||false).unwrap();
            assert_eq!((display.width(),display.height()),(32,16));
            assert_eq!(display.texture().format(),eframe::wgpu::TextureFormat::Rgba8Unorm,"numeric display must not use sRGB conversion");
        }
        let target=Target{workflow:w.id.clone(),node:map,port:"Height".into()};
        assert!(render_output(&d,&w,&target,144,&||false).is_err());
        assert_eq!(d.serialize().unwrap(),before);
    }
}

#[cfg(test)]
#[test]
#[ignore="requires actual portable Review47 artist fixture and native Metal"]
fn real_graph_material_provider_sample_at_frame_143(){
    let _effects=super::super::enable_review47_stone_effects_for_tests();
    let path=std::env::var("AFS_REVIEW47_STONE_FIXTURE").unwrap();let doc=aetherflow_headless::storage::open(std::path::Path::new(&path)).unwrap();
    let b=wf::read(&doc).unwrap();let m=aetherflow_headless::text3d::materials::get(&doc,"grainBalanced-h-stone-1-2").unwrap();let g=m.graph.unwrap();let w=b.workflows.iter().find(|w|w.id==g.workflow).unwrap();
    let target=Target{workflow:g.workflow,node:g.node,port:"Shaded sample".into()};assert!(target.resolve(&b).is_some());
    let f=143.min(i64::from(w.frames)-1);let before=doc.serialize().unwrap();let img=render_output_channel(&doc,w,&target,f,DisplayChannel::Rgb,&||false).unwrap();assert_eq!((img.width(),img.height()),(256,256));assert_eq!(doc.serialize().unwrap(),before);
}

#[cfg(test)]
#[test]
fn actual_render3d_blur_node_item_transport_pointer_advances_native_clock(){
 let(mut d,cube)=aetherflow_headless::starter::default_cube().unwrap();let mut w=wf::new_workflow("render3d-transport","Native Render3D temporal item");
 let c=d.composition();w.width=c.width;w.height=c.height;w.fps=c.fps.num as u32;w.frames=(c.duration.seconds()*c.fps.seconds()).round()as u32;
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&cube)).unwrap();let raw=n.id.clone();w.nodes.push(n);
 let n=wf::new_node(&w,"animation_sine");let motion=n.id.clone();w.nodes.push(n);
 for axis in ["Position X","Position Y","Position Z"]{let n=w.nodes.iter().find(|n|n.id==raw).unwrap();let idx=wf::inputs(n).iter().position(|p|*p==axis).unwrap();wf::connect_in_document(&d,&mut w,&raw,idx,Some(wf::Link{node:motion.clone(),port:"Motion".into()})).unwrap();}
 let n=wf::new_node(&w,"render_3d_image");let pass=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"effect:blur");let blur=n.id.clone();w.nodes.push(n);
 wf::connect_in_document(&d,&mut w,&pass,0,Some(wf::Link{node:raw,port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&blur,0,Some(wf::Link{node:pass,port:"Image".into()})).unwrap();wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d.clone()).unwrap();s.show_splash=false;
 s.authoring.nodes.workflows.session=s.session.session_id();s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.selected=Some(blur.clone());s.authoring.nodes.workflows.preview_frame=0;
 assert!(s.authoring.nodes.workflows.node_output.observe(s.session.session_id(),&w,Some(&blur),0,&s.project_selection));
 let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,740.));let draw=|s:&mut Studio,events|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|ui|{assert!(s.workflow_node_item_viewer(ui,false));});};
 let click=|s:&mut Studio,label:&str|{let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("viewer-transport-button",label)))).unwrap().center();let button=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};draw(s,vec![egui::Event::PointerMoved(p),button(true)]);draw(s,vec![button(false)]);draw(s,vec![]);};
 draw(&mut s,vec![]);draw(&mut s,vec![]);click(&mut s,"Play node output");assert!(s.authoring.nodes.workflows.node_output.playback.is_some());
 std::thread::sleep(Duration::from_millis(85));draw(&mut s,vec![]);
 let frame=s.authoring.nodes.workflows.node_output.viewer_frame;assert!(frame>0);assert_eq!(s.authoring.nodes.workflows.preview_frame,frame);
 click(&mut s,"Pause node output");assert!(s.authoring.nodes.workflows.node_output.playback.is_none());assert_eq!(s.session.document(),&d);
}
