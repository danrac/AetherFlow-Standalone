#[path="geometry_modifier_handles.rs"]
mod geometry_modifier_handles;
use geometry_modifier_handles::{ModifierValue,ProjectedModifier};
// Dedicated workflow viewer. Only gesture drafts and display caches live here.
/// The same frame routine used by the live NodeCanvas request path. Timestamp
/// readback is opt-in because it synchronizes the queue.
pub(super) fn render_node_canvas_preview_frame(
    doc: &aetherflow_headless::document::Document,
    time: aetherflow_headless::document::Time,
    divisor: u32,
    display_extent: [u32; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<
    (
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
        super::PreviewWorkerReport,
    ),
    String,
> {
    use std::time::Instant;

    let divisor = divisor.max(1);
    let total_started = Instant::now();
    let resource_context = aetherflow_headless::gpu_context::shared().ok();
    let resource_baseline = resource_context
        .as_ref()
        .and_then(|context| context.reset_gpu_resource_high_water().ok());
    let (timestamp_scope, pass_timestamp_scope, timestamp_capability, pass_timestamp_capability) =
        if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some() {
            let context =
                aetherflow_headless::gpu_context::shared().map_err(|error| error.to_string())?;
            let queue_status = context.queue_timestamp_status();
            let pass_status = context.pass_timestamp_status();
            (
                context
                    .begin_gpu_queue_timestamp_scope()
                    .map_err(|error| error.to_string())?,
                context
                    .begin_gpu_pass_timestamp_scope()
                    .map_err(|error| error.to_string())?,
                queue_status,
                pass_status,
            )
        } else {
            (None, None, "disabled", "disabled")
        };
    aetherflow_headless::gpu_effects::clear_reports();
    aetherflow_headless::gpu_particles::clear_reports();
    aetherflow_headless::gpu_graph_ops::clear_dispatch_reports();
    aetherflow_headless::gpu_compositor::clear_canvas_extent_reports();
    aetherflow_headless::media::reset_gpu_media_source_counters();
    aetherflow_headless::gpu_mask_pages::reset_mask_rasterization_telemetry(
        std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some(),
    );
    aetherflow_headless::render::reset_gpu_vector_frame_cache_stats();
    let source_counters_before = aetherflow_headless::media::gpu_media_source_counters();
    let render_started = Instant::now();
    let frame =
        aetherflow_headless::render::at_time_gpu_preview_cancelable(doc, time, divisor, cancelled)
            .map_err(|error| error.to_string())?;
    let render_wall_ms = render_started.elapsed().as_secs_f64() * 1000.0;
    let mask_rasterization =
        aetherflow_headless::gpu_mask_pages::take_mask_rasterization_telemetry();
    let source_counters = aetherflow_headless::media::gpu_media_source_counters();
    let target = [
        doc.composition().width.div_ceil(divisor),
        doc.composition().height.div_ceil(divisor),
    ];
    let display_started = Instant::now();
    let display_extent = [
        display_extent[0].clamp(1, frame.width()),
        display_extent[1].clamp(1, frame.height()),
    ];
    let display = aetherflow_headless::gpu_display::prepare_canvas_sized(
        &frame,
        display_extent[0],
        display_extent[1],
        cancelled,
    )
    .map_err(|error| error.to_string())?;
    let display_wall_ms = display_started.elapsed().as_secs_f64() * 1000.0;
    let pass_timestamp_report = match pass_timestamp_scope {
        Some(scope) => scope.finish().map_err(|error| error.to_string())?,
        None => aetherflow_headless::gpu_context::GpuPassTimestampReport::default(),
    };
    let gpu_queue_ms = match timestamp_scope {
        Some(scope) => Some(scope.finish().map_err(|error| error.to_string())?),
        None => None,
    };
    let frame_bytes = u64::from(frame.width()) * u64::from(frame.height()) * 16;
    let display_bytes = u64::from(display.width()) * u64::from(display.height()) * 4;
    let effect_reports = aetherflow_headless::gpu_effects::take_reports();
    let particle_reports = aetherflow_headless::gpu_particles::take_reports();
    let graph_reports = aetherflow_headless::gpu_graph_ops::take_dispatch_reports();
    let canvas_extents = aetherflow_headless::gpu_compositor::take_canvas_extent_reports();
    let effect_stage_wall_ms = effect_reports
        .iter()
        .map(|report| report.elapsed_ms)
        .sum::<f64>();
    let gpu_timing = match (std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS"), gpu_queue_ms) {
        (None, _) => "disabled".to_owned(),
        (Some(_), Some(milliseconds)) => format!("{milliseconds:.3}ms queue interval"),
        (Some(_), None) => format!("unavailable ({timestamp_capability})"),
    };
    let pass_gpu_timing = if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_none() {
        "disabled".to_owned()
    } else if pass_timestamp_capability == "enabled" {
        format!(
            "{} pass samples, {} dropped",
            pass_timestamp_report.samples.len(),
            pass_timestamp_report.dropped
        )
    } else {
        format!("unavailable ({pass_timestamp_capability})")
    };
    let resource_usage = resource_context
        .as_ref()
        .and_then(|context| context.gpu_resource_usage().ok());
    let resource_fields = match (resource_baseline, resource_usage) {
        (Some(baseline), Some(current)) => (
            "shared-device interval of live wrapper-owned texture descriptor bytes (format+mips); concurrent requests contribute; excludes unwrapped textures, queue-retained resources after wrapper drop, and driver residency; transient admission reservations reported separately and may overlap".to_owned(),
            baseline.tracked_textures.current_bytes,
            current.tracked_textures.current_bytes,
            current.tracked_textures.peak_bytes,
            current.tracked_textures
                .peak_bytes
                .saturating_sub(baseline.tracked_textures.current_bytes),
            current.tracked_textures.tracked_texture_count,
            baseline.transient_reservations.current_bytes,
            current.transient_reservations.current_bytes,
            current.transient_reservations.peak_bytes,
            current.transient_reservations
                .peak_bytes
                .saturating_sub(baseline.transient_reservations.current_bytes),
            current.transient_reservations.reservation_count,
        ),
        _ => (
            "unavailable".to_owned(),
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ),
    };
    let status = format!(
        "node-canvas target {}×{} · render {:.2}ms · display {:.2}ms · total {:.2}ms · queue GPU {} · per-pass GPU {} · logical frame lower bound {}B + display {}B",
        target[0],
        target[1],
        render_wall_ms,
        display_wall_ms,
        total_started.elapsed().as_secs_f64() * 1000.0,
        gpu_timing,
        pass_gpu_timing,
        frame_bytes,
        display_bytes,
    );
    let telemetry = super::PreviewWorkerTelemetry {
        preview_context:None,
        target_extent: target,
        display_extent: [display.width(), display.height()],
        source_frame_reused: false,
        graph_dispatches: graph_reports
            .iter()
            .map(|report| super::PreviewGraphDispatchTelemetry {
                width: report.width,
                height: report.height,
                mode: report.mode,
            })
            .collect(),
        canvas_extents: canvas_extents
            .iter()
            .map(|&(width, height)| [width, height])
            .collect(),
        effect_dispatches: effect_reports
            .iter()
            .map(|report| super::PreviewEffectDispatchTelemetry {
                extent: [report.width, report.height],
                effects: report.effects.clone(),
                effect_passes: report.effect_passes,
                precision_passes: report.precision_passes,
                upload_bytes: report.upload_bytes,
                readback_bytes: report.readback_bytes,
                completion_waited: report.completion_waited,
                elapsed_ms: report.elapsed_ms,
            })
            .collect(),
        particle_dispatches: particle_reports
            .iter()
            .map(|report| super::PreviewParticleDispatchTelemetry {
                effect_id: report.effect_id.clone(),
                particle_count: report.particle_count,
                effect_passes: report.effect_passes,
                precision_passes: report.precision_passes,
                upload_bytes: report.upload_bytes,
                readback_bytes: report.readback_bytes,
                elapsed_ms: report.elapsed_ms,
            })
            .collect(),
        render_wall_ms,
        display_wall_ms,
        effect_stage_wall_ms,
        total_wall_ms: total_started.elapsed().as_secs_f64() * 1000.0,
        gpu_queue_interval_ms: gpu_queue_ms,
        gpu_timestamp_status: gpu_timing,
        gpu_pass_timings: pass_timestamp_report
            .samples
            .into_iter()
            .map(|sample| super::PreviewGpuPassTiming {
                label: sample.label,
                elapsed_ms: sample.elapsed_ms,
            })
            .collect(),
        gpu_pass_timestamps_dropped: pass_timestamp_report.dropped,
        gpu_pass_timestamp_status: if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_none() {
            "disabled".to_owned()
        } else if pass_timestamp_capability == "enabled" {
            "enabled".to_owned()
        } else {
            format!("unavailable ({pass_timestamp_capability})")
        },
        mask_rasterization,
        source: super::PreviewSourceTelemetry {
            image_decode_cache_hits: source_counters.image_decode_cache_hits,
            image_decode_cache_misses: source_counters.image_decode_cache_misses,
            decoded_image_bytes: source_counters.decoded_image_bytes,
            image_decode_time_us: source_counters.image_decode_time_us,
            video_decode_calls: source_counters.video_decode_calls,
            video_decode_cache_hits: source_counters
                .video_decode_cache_hits
                .saturating_sub(source_counters_before.video_decode_cache_hits),
            video_decode_cache_misses: source_counters
                .video_decode_cache_misses
                .saturating_sub(source_counters_before.video_decode_cache_misses),
            decoded_video_bytes: source_counters.decoded_video_bytes,
            video_frame_decode_time_us: source_counters.video_frame_decode_time_us,
            native_artwork_renders: source_counters.native_artwork_renders,
            helper_transfer_bytes: source_counters.helper_transfer_bytes,
            imported_vector_frame_cache_hits: aetherflow_headless::render::gpu_vector_frame_cache_stats().hits,
            imported_vector_frame_cache_misses: aetherflow_headless::render::gpu_vector_frame_cache_stats().misses,
            gpu_upload_cache_and_queue_bytes: "unavailable: gpu_media does not expose upload-cache hit/miss or queue-byte counters".to_owned(),
        },
        logical_frame_bytes: frame_bytes,
        display_bytes,
        resource_accounting_scope: resource_fields.0,
        tracked_texture_baseline_bytes: resource_fields.1,
        tracked_texture_current_bytes: resource_fields.2,
        tracked_texture_peak_bytes: resource_fields.3,
        tracked_texture_peak_delta_bytes: resource_fields.4,
        tracked_texture_count: resource_fields.5,
        transient_reservation_baseline_bytes: resource_fields.6,
        transient_reservation_current_bytes: resource_fields.7,
        transient_reservation_peak_bytes: resource_fields.8,
        transient_reservation_peak_delta_bytes: resource_fields.9,
        transient_reservation_count: resource_fields.10,
    };
    Ok((
        Arc::new(display),
        super::PreviewWorkerReport { status, telemetry },
    ))
}

type PendingCanvasPreview = mpsc::Receiver<(
    String,
    Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
)>;

#[derive(Clone, PartialEq)]
struct SourceLayerRoute {
    session: u64,
    revision: u64,
    workflow: String,
    node: String,
    composition: String,
    time: Time,
}
struct SourceLayerDrag {
    route: SourceLayerRoute,
    layer: String,
    origin: egui::Pos2,
    screen_to_parent: parenting::Matrix,
    scale: f32,
}
fn source_node_route<'a>(w: &'a wf::Workflow, id: &'a str) -> Option<&'a str> {
    let node = w.nodes.iter().find(|node| node.id == id && node.kind == "composition" && !node.muted)?;
    if node.instance != Default::default() || node.inputs.iter().any(Option::is_some)
        || node.timeline_inputs.iter().any(Option::is_some) {
        return None;
    }
    node.item.as_deref()
}

/// Explicit geometry selection, not the first arbitrary graph output.
fn selected_geometry_node<'a>(w:&'a wf::Workflow,selected:Option<&str>)->Option<&'a wf::Node>{
    let n=w.nodes.iter().find(|n|Some(n.id.as_str())==selected)?;
    (n.kind=="geometry_output"||wf::outputs(n).contains(&"Geometry")).then_some(n)
}

/// A Profile is a construction dependency, not itself a renderable mesh.
/// Find its reachable terminal native Geometry results using actual typed
/// links. Only Profile/Collection and Geometry edges count; image/Motion or
/// instance outputs are not silently treated as geometry. Multiple terminal
/// branches require an explicit, transient viewer choice.
fn selected_profile_geometry_targets<'a>(w:&'a wf::Workflow,selected:Option<&str>)->Option<(&'a wf::Node,Vec<&'a wf::Node>)>{
    let profile=w.nodes.iter().find(|n|Some(n.id.as_str())==selected&&n.curve_profile.is_some())?;
    if profile.muted{return Some((profile,vec![]));}
    let mut queue=vec![(profile.id.as_str(),false)];
    let mut seen=std::collections::BTreeSet::new();
    let mut leaves=std::collections::BTreeSet::new();
    while let Some((id,is_geometry))=queue.pop(){
        if !seen.insert((id,is_geometry)){continue;}
        let mut next=false;
        for node in &w.nodes{
            // A muted Profile source/constructor has no compatible Profile
            // to Geometry pass-through. Muted downstream unary Geometry
            // modifiers still expose a typed native Geometry result.
            let reachable=node.inputs.iter().flatten().any(|link|link.node==id&&if is_geometry{link.port=="Geometry"}else{matches!(link.port.as_str(),"Profile"|"Profile Collection")});
            if !reachable{continue;}
            if selected_geometry_node(w,Some(&node.id)).is_some()&&(!node.muted||is_geometry){
                queue.push((node.id.as_str(),true));next=true;
            }else if !is_geometry&&!node.muted&&wf::outputs(node).contains(&"Profile Collection"){
                queue.push((node.id.as_str(),false));next=true;
            }
        }
        if is_geometry&&!next{leaves.insert(id);}
    }
    Some((profile,w.nodes.iter().filter(|n|leaves.contains(n.id.as_str())).collect()))
}
fn selected_geometry_view_route(w:&wf::Workflow,selected:Option<&str>)->bool{
    selected_geometry_node(w,selected).is_some()||selected_profile_geometry_targets(w,selected).is_some()
}

/// Resolve the actual authored output owner first. For an intermediate typed
/// branch, compile only a disposable 3D Output via the native workflow path.
fn geometry_inspection_owner(doc:&Document,w:&wf::Workflow,node:&str)->Option<(String,String)>{
    let n=selected_geometry_node(w,Some(node))?;
    if n.kind=="geometry_output" {
        if let Some(owner)=aetherflow_headless::live_geometry_output::owner(doc,&w.id,node){
            return Some((owner.composition,owner.layer));
        }
        if let Some(owner)=aetherflow_headless::modeling_nodes::object_geometry_inspection_owner(doc,&w.id,node)
            .or_else(||aetherflow_headless::geometry_material::direct_inspection_owner(doc,&w.id,node)){
            return Some(owner);
        }
    }
    if n.object_geometry && n.kind!="geometry_output"{
        if let (Some(comp),Some(layer))=(&n.item,&n.object_layer){
            return Some((comp.clone(),layer.clone()));
        }
    }
    None
}
/// Geometry inspection has its own exact source/comp clock. A native live
/// owner uses its composition rate and trim; unowned compiled geometry uses
/// the workflow clock, never the active Timeline's playhead.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct GeometryClock{rate:Time,last:i64,fit_frame:i64,temporal:bool}
impl GeometryClock{
    fn time(self,frame:i64)->Time{Time::wide((frame.clamp(0,self.last)as i128)*(self.rate.den as i128),self.rate.num as i128).unwrap_or(Time{num:0,den:1})}
    fn frame(self,time:Time)->i64{(time.seconds()*self.rate.seconds()).round()as i64}
}
fn geometry_asset_temporal(doc:&Document,id:&str,depth:u8)->bool{
    if depth>=16{return true;}
    let Some(asset)=doc.assets.iter().find(|a|a.id==id)else{return false;};
    if asset.path_geometry.as_ref().is_some_and(|p|p.geometry_modifiers.iter().any(|m|m.enabled&&!m.tracks.is_empty())){return true;}
    if aetherflow_headless::curve3d::profile_source(doc,id)&&aetherflow_headless::curve3d::items(doc).is_ok_and(|items|items.get(id).is_some_and(|c|c.knots.iter().any(|k|!k.tracks.is_empty()))){return true;}
    aetherflow_headless::geometry::recipe(asset).is_some_and(|g|geometry_recipe_temporal(doc,g,depth+1))
}
fn geometry_recipe_temporal(doc:&Document,g:&aetherflow_headless::geometry::Geometry,depth:u8)->bool{
    use aetherflow_headless::{geometry::{Geometry,Modifier},boolean_geometry::Operand,deformation::Source as D,stone_modifiers::Source as S,profile_collection::Operation};
    if depth>=16{return true;}
    let asset=|id:&str|geometry_asset_temporal(doc,id,depth+1);
    let recipe=|g:&Geometry|geometry_recipe_temporal(doc,g,depth+1);
    match g{
        Geometry::WaterSurface(_)|Geometry::VolumeToMesh(_)=>true,
        Geometry::ProfileCollection(r)=>matches!(&r.operation,Operation::Extrude{animation:Some(_),..})||r.members.iter().any(|m|asset(&m.source)),
        Geometry::Boolean(r)=>[&r.a,&r.b].into_iter().any(|o|match o{Operand::Asset(id)=>asset(id),Operand::Recipe(g)=>recipe(g)}),
        Geometry::Solid(r)=>asset(&r.shape)||r.guide.as_deref().is_some_and(asset),
        Geometry::Shape(r)=>asset(&r.shape)||r.modifiers.iter().any(|m|matches!(m,Modifier::Extrude{animation:Some(_),..})),
        Geometry::Deform(r)=>match &r.source{D::Native{source}=>asset(source),D::Recipe{geometry}=>recipe(geometry)},
        Geometry::StoneModifiers(r)=>match &r.source{S::Cube{source}|S::Profile{shape:source,..}=>asset(source)},
        Geometry::CellTerraces(r)=>asset(&r.shape),
        Geometry::Remesh(r)=>recipe(&r.source),
        Geometry::MeshModifiers(r)=>recipe(&r.source),
        Geometry::Cube{source,..}=>asset(source),
    }
}
fn geometry_layer_temporal(doc:&Document,c:&aetherflow_headless::document::Composition,l:&Layer,depth:u8)->bool{
    if depth>=16{return true;}
    !l.tracks.is_empty()||!l.animation_nodes.is_empty()||l.expressions.values().any(|e|e.enabled)
        ||l.modifiers.iter().any(|m|m.enabled&&(!m.tracks.is_empty()||matches!(m.kind.as_str(),"drift"|"wiggle")))
        ||l.timing.as_ref().is_some_and(|t|t.start.num!=0||t.in_point.num!=0||t.out_point.compare(c.duration).is_lt())
        ||l.source.as_deref().is_some_and(|id|geometry_asset_temporal(doc,id,0))
        ||aetherflow_headless::lighting::surface(doc,&l.id).is_some_and(|s|!s.maps.workflow.is_empty())
        ||aetherflow_headless::parenting3d::link(doc,&l.id).and_then(|p|p.parent)
            .and_then(|id|c.layers.iter().find(|v|v.id==id)).is_some_and(|p|geometry_layer_temporal(doc,c,p,depth+1))
}
#[derive(Debug,PartialEq,Eq)]
enum GeometryMotionOwner{None,Unique(String,String),Ambiguous}
/// Traverse only actual Geometry input chains, not profile, material, motion
/// or other dependency links. A multi-source branch cannot borrow one pose.
fn geometry_upstream_motion_owner(doc:&Document,w:&wf::Workflow,node:&str)->GeometryMotionOwner{
    let mut seen=std::collections::BTreeSet::new();let mut todo=vec![node.to_owned()];let mut owners=std::collections::BTreeSet::new();let mut branched=false;let mut local=false;
    while let Some(id)=todo.pop(){
        if !seen.insert(id.clone()){continue;}
        let Some(n)=w.nodes.iter().find(|n|n.id==id)else{return GeometryMotionOwner::Ambiguous;};
        if n.object_geometry&&!n.muted{
            if let Some((comp,layer))=geometry_inspection_owner(doc,w,&id){owners.insert((comp,layer));continue;}
        }
        let inputs=n.inputs.iter().flatten().filter(|link|link.port=="Geometry").collect::<Vec<_>>();
        if inputs.len()>1{branched=true;}
        if inputs.is_empty(){local=true;}
        todo.extend(inputs.into_iter().map(|link|link.node.clone()));
    }
    if owners.is_empty(){GeometryMotionOwner::None}
    else if owners.len()==1&&!branched&&!local{let(c,l)=owners.into_iter().next().unwrap();GeometryMotionOwner::Unique(c,l)}
    else{GeometryMotionOwner::Ambiguous}
}
fn geometry_layer_clock(doc:&Document,comp:&str,layer:&str)->Option<GeometryClock>{
    let c=doc.compositions.iter().find(|c|c.id==comp)?;
    let l=c.layers.iter().find(|l|l.id==layer)?;
    let last=evaluate::frame_count(c).unwrap_or(1).saturating_sub(1).max(0);
    let fit_frame=l.timing.as_ref().map_or(0,|t|{
        let first=if t.in_point.compare(t.start).is_lt(){t.start}else{t.in_point};
        let n=first.num as i128*c.fps.num as i128;let d=first.den as i128*c.fps.den as i128;
        i64::try_from((n.max(0)+d-1)/d).unwrap_or(last).clamp(0,last)
    });
    Some(GeometryClock{rate:c.fps,last,fit_frame,temporal:last>0&&geometry_layer_temporal(doc,c,l,0)})
}
fn geometry_clock(doc:&Document,w:&wf::Workflow,node:&str)->GeometryClock{
    if let Some((comp,layer))=geometry_inspection_owner(doc,w,node){
        if let Some(clock)=geometry_layer_clock(doc,&comp,&layer){return clock;}
    }
    // Native geometry inputs can animate independently of the unique source
    // instance motion; preserve its exact rational composition clock.
    let mut seen=std::collections::BTreeSet::new();let mut todo=vec![node.to_owned()];let mut temporal=false;
    while let Some(id)=todo.pop(){
        if !seen.insert(id.clone()){continue;}
        let Some(n)=w.nodes.iter().find(|n|n.id==id)else{continue;};
        if !n.muted{
            temporal|=matches!(&n.modeling,Some(aetherflow_headless::modeling_nodes::Settings::ProfileExtrude{animation:Some(_),..}|aetherflow_headless::modeling_nodes::Settings::WaterSurface{..}))
                ||n.item.as_deref().is_some_and(|id|geometry_asset_temporal(doc,id,0));
            if n.object_geometry{
                if let (Some(comp),Some(layer))=(&n.item,&n.object_layer){
                    temporal|=doc.compositions.iter().find(|c|&c.id==comp).and_then(|c|c.layers.iter().find(|l|&l.id==layer)).and_then(|l|l.source.as_deref()).is_some_and(|id|geometry_asset_temporal(doc,id,0));
                }
            }
        }
        todo.extend(n.inputs.iter().flatten().map(|l|l.node.clone()));
    }
    if let GeometryMotionOwner::Unique(comp,layer)=geometry_upstream_motion_owner(doc,w,node){
        if let Some(mut clock)=geometry_layer_clock(doc,&comp,&layer){clock.temporal|=clock.last>0&&temporal;return clock;}
    }
    let last=(w.frames as i64).saturating_sub(1).max(0);
    GeometryClock{rate:Time{num:w.fps as i64,den:1},last,fit_frame:0,temporal:last>0&&temporal}
}
fn geometry_inspection_source_raw(doc:&Document,w:&wf::Workflow,node:&str)->Result<(Document,String,String),String>{
    let n=selected_geometry_node(w,Some(node)).ok_or("Select a typed Geometry node")?;
    if let Some((comp,layer))=geometry_inspection_owner(doc,w,node){return Ok((doc.clone(),comp,layer));}
    let mut preview=w.clone();
    let output=if n.kind=="geometry_output"{node.to_owned()}else{
        if preview.nodes.len()>=wf::MAX_WORKFLOW_NODES{return Err("Geometry inspection at the 128-node workflow limit: select its existing 3D Output".into());}
        let sink=wf::new_node(&preview,"geometry_output");let id=sink.id.clone();preview.nodes.push(sink);
        wf::connect_in_document(doc,&mut preview,&id,0,Some(wf::Link{node:node.into(),port:"Geometry".into()}))?;
        id
    };
    let (built,comp)=wf::build_preview(doc,&preview,&output)?;
    let c=built.compositions.iter().find(|c|c.id==comp).ok_or("Native geometry preview composition missing")?;
    let mut layers=c.layers.iter().filter(|l|l.scene_3d&&l.object_transform.is_some()&&l.source.as_ref().is_some_and(|id|built.assets.iter().any(|a|a.id==*id&&a.kind=="mesh")));
    let layer=layers.next().ok_or("Geometry preview has no actual native mesh")?.id.clone();
    if layers.next().is_some(){return Err("Geometry preview has more than one native mesh; select its specific live 3D Output".into());}
    Ok((built,comp,layer))
}

/// Apply only the original evaluated native Object Transform and parent
/// correction to the disposable derived mesh, never copying animation node
/// owners or authored keyframes onto a second layer. The source project and
/// native derived recipe/material stay intact.
fn inherit_geometry_sample_pose(doc:&Document,source_comp:&str,source_layer:&str,built:&mut Document,comp:&str,layer:&str,time:Time)->Result<(),String>{
    let c=doc.compositions.iter().find(|c|c.id==source_comp).ok_or("Source Object Layer composition missing")?;
    let original=c.layers.iter().find(|l|l.id==source_layer).ok_or("Source Object Layer missing")?;
    let pose=if !aetherflow_headless::rigging::owns(doc,&original.id){evaluate::object_transform(original,time)}
        else if doc.composition().id==source_comp{aetherflow_headless::rigging::evaluated_transform(doc,original,time)}
        else{let mut scoped=doc.clone();scoped.active_composition=Some(source_comp.to_owned());aetherflow_headless::rigging::evaluated_transform(&scoped,original,time)}
        .map_err(|e|e.to_string())?.ok_or("Source Object Layer has no native pose")?;
    let correction=if aetherflow_headless::parenting3d::link(doc,source_layer).is_none(){aetherflow_headless::parenting3d::IDENTITY}
        else if doc.composition().id==source_comp{aetherflow_headless::parenting3d::correction(doc,original,time).map_err(|e|e.to_string())?}
        else{let mut owner_doc=doc.clone();owner_doc.active_composition=Some(source_comp.to_owned());aetherflow_headless::parenting3d::correction(&owner_doc,original,time).map_err(|e|e.to_string())?};
    let preview=built.compositions.iter_mut().find(|c|c.id==comp).ok_or("Derived geometry composition missing")?;
    preview.fps=c.fps;preview.duration=c.duration;
    let target=preview.layers.iter_mut().find(|l|l.id==layer).ok_or("Derived native mesh missing")?;
    // Native lowering must not also drive the new object independently.
    if target.tracks.iter().any(|t|aetherflow_headless::document::object_property(&t.property).is_some())||!target.animation_nodes.is_empty(){return Err("Derived preview already has independent Motion bindings".into());}
    target.object_transform=Some(pose);target.timing=original.timing.clone();
    if correction!=aetherflow_headless::parenting3d::IDENTITY{
        editor::feature(built,aetherflow_headless::parenting3d::FEATURE);
        let links=built.extensions.entry(aetherflow_headless::parenting3d::EXT.into()).or_insert_with(||serde_json::json!({})).as_object_mut().ok_or("Invalid native parent map")?;
        links.insert(layer.to_owned(),serde_json::to_value(aetherflow_headless::parenting3d::Link{parent:None,offset:correction}).map_err(|e|e.to_string())?);
    }
    Ok(())
}
fn geometry_inspection_source(doc:&Document,w:&wf::Workflow,node:&str)->Result<(Document,String,String),String>{
    let (mut built,comp,layer)=geometry_inspection_source_raw(doc,w,node)?;
    if geometry_inspection_owner(doc,w,node).is_none(){
        if let GeometryMotionOwner::Unique(source_comp,source_layer)=geometry_upstream_motion_owner(doc,w,node){
            inherit_geometry_sample_pose(doc,&source_comp,&source_layer,&mut built,&comp,&layer,Time::new(0,1).unwrap())?;
        }
    }
    Ok((built,comp,layer))
}

/// Closed certificate for a static, graph-owned native Cube modeling branch.
/// The actual native primitive spec and complete upstream graph are the only
/// dependencies. No material/source layer/animation/other project object is
/// implicitly replaced or imported. Anything else stays on the full route.
fn isolated_cube_geometry_branch(doc:&Document,w:&wf::Workflow,node:&str)->Option<wf::Workflow>{
    isolated_cube_geometry_branch_policy(doc,w,node,false)
}
fn isolated_cube_geometry_branch_policy(doc:&Document,w:&wf::Workflow,node:&str,modifier_draft:bool)->Option<wf::Workflow>{
    use aetherflow_headless::{modeling_nodes::Settings,primitive_workflow::{self,Kind},stone_modifiers::Step};
    let target=selected_geometry_node(w,Some(node))?;
    if !(matches!(target.kind.as_str(),"extrude_face"|"smooth_subdivision")||modifier_draft&&matches!(target.kind.as_str(),"twist_geometry"|"edge_bevel"))
        ||aetherflow_headless::project_color::working_space(doc).ok()?!=aetherflow_headless::project_color::WorkingSpace::LinearSrgb{return None;}
    let mut reachable=std::collections::BTreeSet::new();let mut waiting=vec![node.to_owned()];let mut primitive_count=0;
    while let Some(id)=waiting.pop(){
        if !reachable.insert(id.clone()){continue;}
        let n=w.nodes.iter().find(|n|n.id==id)?;
        // A newly authored embedded Cube face operation has a trailing
        // optional override socket. Only an unwired override preserves the
        // already-certified pure branch; connected overrides and new cap
        // settings still require full geometry inspection.
        let optional_face=aetherflow_headless::modeling_nodes::optional_face_override(n);
        if optional_face&&n.inputs[1].is_some(){return None;}
        if n.muted||n.object_layer.is_some()||n.object_geometry||n.object_instances||n.object_mesh_instances||n.density_target.is_some()
            ||n.effect.is_some()||n.material.is_some()||n.maps.is_some()||n.light_link.is_some()||n.motion.is_some()||n.motion_target_3d.is_some()
            ||n.agent.is_some()||n.generation.is_some()||n.curve_profile.is_some()||n.material_face_selection||!n.timeline_inputs.is_empty()
            ||!n.segments.is_empty()||!n.sequencer_slots.is_empty()||n.caption_style.is_some()||!n.caption_key.is_empty()
            ||n.instance!=Default::default()||n.inputs.len()!=wf::inputs(n).len()||n.inputs.iter().enumerate().any(|(i,link)|link.is_none()&&!(optional_face&&i==1)){return None;}
        if let Some(spec)=&n.primitive_source{
            if n.kind!="object"||n.mode!="primitiveSource"||n.modeling.is_some()||!n.inputs.is_empty()||spec.kind!=Kind::Cube{return None;}
            if !serde_json::to_value(spec).ok()?.as_object()?.keys().all(|k|matches!(k.as_str(),"kind"|"dimensions"|"segments"|"color")){return None;}
            let asset_id=n.item.as_deref()?;let asset=doc.assets.iter().find(|a|a.id==asset_id)?;
            if primitive_workflow::owner(doc,asset_id)!=Some((w.id.clone(),n.id.clone())){return None;}
            let expected=spec.asset(doc,asset_id,&asset.name).ok()?;
            if asset.kind!="mesh"||asset.path.is_some()||asset.primitive!=expected.primitive||asset.size!=expected.size
                ||asset.color_linear!=expected.color_linear||asset.shape.is_some()||asset.path_geometry.is_some()||asset.duration.is_some(){return None;}
            primitive_count+=1;
        }else{
            let certified_modifier=modifier_draft&&n.id==node&&match (n.kind.as_str(),n.modeling.as_ref()){
                ("twist_geometry",Some(Settings::Deform{step}))=>step.kind==aetherflow_headless::deformation::Kind::Twist&&step.validate().is_ok()
                    &&serde_json::to_value(step).ok()?.as_object()?.keys().all(|k|matches!(k.as_str(),"id"|"kind"|"position"|"rotation"|"lower"|"upper"|"angle"|"anchor"|"subdivisions"|"inputScale")),
                ("edge_bevel",Some(Settings::StoneModifier{step:Step::EdgeBevel{profile:None,bypass:false,..}}))=>n.mode!="customBevelProfile"&&n.inputs.len()==1,
                _=>false,
            };
            if n.item.is_some()||!(certified_modifier||matches!((n.kind.as_str(),n.modeling.as_ref()),
                ("extrude_face",Some(Settings::ExtrudeFace{..}))|
                ("smooth_subdivision",Some(Settings::SmoothSubdivision{..}))|
                ("inset_face",Some(Settings::InsetFace{..}))|
                ("face_selection",Some(Settings::FaceSelection{..})))){return None;}
            // Fail closed on future authored modeling controls (e.g. per-face
            // overrides) until that new native route receives its own proof.
            let allowed:&[&str]=match n.kind.as_str(){
                "extrude_face"|"inset_face"=>&["kind","amount","faces"],
                "smooth_subdivision"=>&["kind","levels","smoothing","crease"],
                "face_selection"=>&["kind","faces"],
                "twist_geometry"|"edge_bevel" if certified_modifier=>&["kind","step"],
                _=>return None,
            };
            if !serde_json::to_value(n.modeling.as_ref()?).ok()?.as_object()?.keys().all(|k|allowed.contains(&k.as_str())){return None;}
        }
        for (input,link) in wf::inputs(n).into_iter().zip(n.inputs.iter().flatten()){
            let source=w.nodes.iter().find(|v|v.id==link.node)?;
            if link.port!=input||!wf::outputs(source).contains(&link.port.as_str()){return None;}
            waiting.push(link.node.clone());
        }
    }
    if primitive_count!=1{return None;}
    let mut branch=w.clone();branch.nodes.retain(|n|reachable.contains(&n.id));Some(branch)
}
fn isolated_cube_inspection_source(doc:&Document,w:&wf::Workflow,node:&str)->Option<(Document,String,String)>{
    let branch=isolated_cube_geometry_branch(doc,w,node)?;
    let mut blank=editor::blank();
    if aetherflow_headless::precision::explicit(doc){
        aetherflow_headless::precision::set(&mut blank,aetherflow_headless::precision::depth(doc)).ok()?;
    }
    // Same native workflow compiler, authored stable node/source IDs, real
    // geometry evaluator. A rejected compile is not a preview approximation.
    geometry_inspection_source(&blank,&branch,node).ok()
}
// The selected branch and framing are independent of orbit, Layout,
// wireframe and inspection light. Exact revision/time and source/registry
// witnesses are conservative: any authored edit invalidates, even unrelated.
type GeometrySources=Arc<Vec<(String,String)>>;
fn geometry_sources(doc:&Document)->GeometrySources{
    Arc::new(doc.assets.iter().filter_map(|a|{
        let path=a.path.as_deref()?;
        let identity=aetherflow_headless::media::gpu_source_cache_key(std::path::Path::new(path)).unwrap_or_else(|e|format!("{path}:{e}"));
        Some((a.id.clone(),identity))
    }).collect())
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct GeometryDependency{
    session:u64,revision:u64,workflow:String,node:String,time:Time,
    sources:GeometrySources,registry:Option<u64>,
}
impl GeometryDependency{
    fn generation_eq(&self,other:&Self)->bool{
        self.session==other.session&&self.revision==other.revision&&self.registry==other.registry&&self.sources==other.sources
    }
    fn current_sources(&self,doc:&Document)->bool{
        self.registry==aetherflow_headless::plugin_api::external_effect_generation()&&self.sources==geometry_sources(doc)
    }
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct GeometryPreviewKey{dependency:GeometryDependency,orbit:String}
impl GeometryPreviewKey{
    // Only camera motion is allowed to present a progressive pose. The key
    // encodes yaw/pitch/dolly first and light/shaded/wireframe last.
    fn camera_compatible(&self,other:&Self)->bool{
        if self.dependency!=other.dependency{return false;}
        let style=|k:&str|k.strip_prefix("|orbit:").and_then(|s|s.splitn(4,':').nth(3)).map(str::to_owned);
        style(&self.orbit).is_some_and(|x|style(&other.orbit).as_ref()==Some(&x))
    }
    fn can_finish(&self,current:&Self,dragging:bool)->bool{
        self==current||(dragging&&self.camera_compatible(current))
    }
}

// One native root cap, projected from the exact finished inspector scene.
#[derive(Clone,Debug)]
struct ProjectedCap {
    face:aetherflow_headless::quad_model::Face,
    center:[f64;2],
    distance:[f64;2],
    scale:[f64;2],
    roll:[f64;2],
    distance_delta:[f64;2],
    scale_delta:[f64;2],
    roll_delta:[f64;2],
}
fn projected_native_caps(scene:&Document,layer:&str,time:Time)->Vec<ProjectedCap>{
    use aetherflow_headless::{geometry,quad_model::FACES,primitives,scene3d};
    let inner=||->Option<Vec<ProjectedCap>>{
        let l=scene.composition().layers.iter().find(|l|l.id==layer)?;
        if !l.spatial_coordinates||!l.modifiers.is_empty()||aetherflow_headless::parenting3d::link(scene,layer).is_some(){return None;}
        let item=scene.assets.iter().find(|a|Some(&a.id)==l.source.as_ref())?;
        let g=geometry::recipe(item)?;
        if !matches!(g,geometry::Geometry::Cube{..}){return None;}
        let evaluated=geometry::evaluate(scene,g,time).ok()?;
        let obj=evaluate::object_transform(l,time).ok()??;
        let scale=primitives::source_scale(item);
        let rotations=obj.rotation.map(|r|r.to_radians().sin_cos());
        let project=|v:[f64;3]|->Option<[f64;2]>{
            let mut p=std::array::from_fn::<_,3,_>(|i|((v[i]-evaluated.center.get(i).copied().unwrap_or(0.))*scale[i]-obj.anchor[i])*obj.scale[i]);
            for(axis,(a,b))in[(1,2),(2,0),(0,1)].into_iter().enumerate(){let(s,c)=rotations[axis];let x=p[a]*c-p[b]*s;p[b]=p[a]*s+p[b]*c;p[a]=x;}
            let world=[obj.position[0]+obj.anchor[0]+p[0],obj.position[1]-obj.anchor[1]-p[1],obj.position[2]+obj.anchor[2]+p[2]];
            scene3d::project_point(scene,world,time).ok()?
        };
        let add=|a:[f64;3],b:[f64;3]|std::array::from_fn(|i|a[i]+b[i]);
        let mul=|a:[f64;3],k:f64|a.map(|v|v*k);
        let sub=|a:[f64;3],b:[f64;3]|add(a,mul(b,-1.));
        let dif=|a:[f64;2],b:[f64;2]|[a[0]-b[0],a[1]-b[1]];
        let mut out=Vec::new();
        for face in FACES{
            let mut tris=evaluated.mesh.1.iter().zip(&evaluated.lineage).filter(|(_,id)|id.root==face&&id.generated.is_none()).map(|(t,_)|*t);
            let (Some(a),Some(b),None)=(tris.next(),tris.next(),tris.next())else{continue};
            let ids=if a[0]==b[0]&&a[2]==b[1]{[a[0],a[1],a[2],b[2]]}else{continue;};
            let pts=ids.map(|i|evaluated.mesh.0[i].map(f64::from));
            let center=mul(pts.into_iter().fold([0.;3],add),0.25);
            let u=sub(pts[1],pts[0]);let v=sub(pts[3],pts[0]);
            let n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];
            let len=(n.into_iter().map(|x|x*x).sum::<f64>()).sqrt();
            if len<=1e-8{continue;}let unit=mul(n,1./len);
            let span=(u.into_iter().map(|x|x*x).sum::<f64>()).sqrt();
            let radial=sub(pts[2],center);let roll_r=mul(sub(pts[3],pts[0]),0.45);
            let cross=[unit[1]*roll_r[2]-unit[2]*roll_r[1],unit[2]*roll_r[0]-unit[0]*roll_r[2],unit[0]*roll_r[1]-unit[1]*roll_r[0]];
            let distance_world=add(center,mul(unit,(span*0.65).max(10.)));
            let scale_world=add(center,mul(radial,0.8));let roll_world=add(center,roll_r);
            let (Some(c),Some(d),Some(s),Some(r),Some(dd),Some(sd),Some(rd))=(project(center),project(distance_world),project(scale_world),project(roll_world),project(add(distance_world,unit)),project(add(scale_world,mul(radial,0.008))),project(add(roll_world,mul(cross,1f64.to_radians()))))else{continue};
            out.push(ProjectedCap{face,center:c,distance:d,scale:s,roll:r,distance_delta:dif(dd,d),scale_delta:dif(sd,s),roll_delta:dif(rd,r)});
        }
        Some(out)
    };
    inner().unwrap_or_default()
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum CapHandle{Distance,Scale,Roll,Inset}
struct CapGesture{
    revision:u64,key:GeometryPreviewKey,face:aetherflow_headless::quad_model::Face,handle:CapHandle,
    start:aetherflow_headless::quad_model::CapTransform,delta:egui::Vec2,origin:egui::Pos2,
}
fn projected_handle_delta(cap:&ProjectedCap,handle:CapHandle,size:f32,value:&aetherflow_headless::quad_model::CapTransform)->egui::Vec2{
    let delta=match handle{CapHandle::Distance=>cap.distance_delta,CapHandle::Scale=>cap.scale_delta.map(|v|v*100./value.scale),CapHandle::Roll=>cap.roll_delta,CapHandle::Inset=>cap.scale_delta.map(|v|-v*100./value.scale)};
    egui::vec2(delta[0]as f32,delta[1]as f32)*(size/512.)
}
fn apply_cap_drag(g:&CapGesture,screen:egui::Vec2)->aetherflow_headless::quad_model::CapTransform{
    let mut value=g.start.clone();
    let d=if g.delta.length_sq()>1e-8{screen.dot(g.delta)/g.delta.length_sq()}else{0.};
    match g.handle{
        CapHandle::Inset=>{value.scale=(value.scale-d as f64).clamp(0.1,0.999);}
        CapHandle::Distance=>{value.distance=(value.distance+d as f64).clamp(0.1,1000.);}
        CapHandle::Scale=>{value.scale=(value.scale+d as f64).clamp(0.05,aetherflow_headless::quad_model::CAP_SCALE_MAX);}
        CapHandle::Roll=>{
            // Numeric domain only. Actual candidate mesh certification
            // decides whether a flared/rotated cap intersects others.
            value.roll=(value.roll+d as f64).clamp(-45.,45.);
        }
    }
    value
}
// Actual native cap edit in an isolated candidate. This is the same graph
// mutation/owner synchronization used on release, not an overlay deformation.
fn cap_draft_candidate(doc:&Document,workflow:&str,node:&str,value:&aetherflow_headless::quad_model::CapTransform,inset:bool)->Result<Document,String>{
    let mut d=doc.clone();
    let mut book=wf::read(&d)?;
    let n=book.workflows.iter_mut().find(|w|w.id==workflow).and_then(|w|w.nodes.iter_mut().find(|n|n.id==node)).ok_or("Native cap node changed")?;
    if inset{aetherflow_headless::modeling_nodes::set_cap_inset(n,aetherflow_headless::quad_model::CapInset{face:value.face,amount:(1.-value.scale).clamp(0.001,0.9)})?;}
    else{aetherflow_headless::modeling_nodes::set_cap_transform(n,value.clone())?;}
    wf::store(&mut d,&book)?;
    d.validate().map_err(|e|e.to_string())?;
    Ok(d)
}
fn cap_draft_work<T>(doc:&Document,w:&wf::Workflow,dep:&GeometryDependency,base_cache:&Arc<std::sync::Mutex<GeometryPreparedCache>>,orbit:alpha::ItemOrbit,value:&aetherflow_headless::quad_model::CapTransform,inset:bool,cancelled:&dyn Fn()->bool,render:impl FnOnce(&Document,Time)->Result<T,String>)->Result<(Document,T),String>{
    native_geometry_draft_work(doc,w,dep,base_cache,orbit,||cap_draft_candidate(doc,&w.id,&dep.node,value,inset),cancelled,render)
}
fn modifier_candidate(doc:&Document,workflow:&str,node:&str,value:ModifierValue,time:Time)->Result<Document,String>{
    let mut d=doc.clone();let mut book=wf::read(&d)?;
    let n=book.workflows.iter_mut().find(|w|w.id==workflow).and_then(|w|w.nodes.iter_mut().find(|n|n.id==node)).ok_or("Selected modifier changed")?;
    value.set(n)?;wf::store(&mut d,&book)?;d.validate().map_err(|e|e.to_string())?;
    // Evaluate the selected native branch even if it has no live output.
    // Reject geometry errors before release can create a history entry.
    let graph=wf::read(&d)?.workflows.into_iter().find(|w|w.id==workflow).ok_or("Selected workflow changed")?;
    let (scene,comp,layer)=geometry_inspection_source(&d,&graph,node)?;
    let c=scene.compositions.iter().find(|c|c.id==comp).ok_or("Native modifier preview missing")?;
    let l=c.layers.iter().find(|l|l.id==layer).ok_or("Native modifier layer missing")?;
    let asset=scene.assets.iter().find(|a|Some(&a.id)==l.source.as_ref()).ok_or("Native modifier mesh missing")?;
    let recipe=aetherflow_headless::geometry::recipe(asset).ok_or("Native modifier recipe missing")?;
    aetherflow_headless::geometry::evaluate(&scene,recipe,time).map_err(|e|e.to_string())?;
    Ok(d)
}
fn profile_draft_candidate(doc:&Document,workflow:&str,profile:&str,value:&aetherflow_headless::curve_profile_workflow::Spec)->Result<Document,String>{
    value.check()?;
    let mut d=doc.clone();let mut book=wf::read(&d)?;
    let node=book.workflows.iter_mut().find(|w|w.id==workflow).and_then(|w|w.nodes.iter_mut().find(|n|n.id==profile)).ok_or("Selected Curve Profile changed")?;
    if node.muted||node.curve_profile.is_none(){return Err("Selected Curve Profile unavailable".into());}
    node.curve_profile=Some(value.clone());wf::store(&mut d,&book)?;
    d.validate().map_err(|e|e.to_string())?;
    Ok(d)
}
fn native_geometry_draft_work<T>(doc:&Document,w:&wf::Workflow,dep:&GeometryDependency,base_cache:&Arc<std::sync::Mutex<GeometryPreparedCache>>,orbit:alpha::ItemOrbit,candidate:impl FnOnce()->Result<Document,String>,cancelled:&dyn Fn()->bool,render:impl FnOnce(&Document,Time)->Result<T,String>)->Result<(Document,T),String>{
    if cancelled(){return Err("Cap draft superseded".into())}
    // Reference cache is immutable for the exact authored revision, and
    // draft samples must not share its cache key or contaminate its outputs.
    let reference=prepared_geometry(doc,w,dep,base_cache)?;
    let candidate=candidate()?;
    if cancelled(){return Err("Cap draft superseded".into())}
    let book=wf::read(&candidate)?;
    let graph=book.workflows.iter().find(|q|q.id==w.id).ok_or("Native cap workflow changed")?;
    let fresh=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));
    let base=prepared_geometry_policy(&candidate,graph,dep,&fresh,false)?;
    let (scene,t)=base.scene_with_reference(orbit,&reference)?;
    if cancelled(){return Err("Cap draft superseded".into())}
    let image=render(&scene,t)?;
    if !dep.current_sources(doc)||cancelled(){return Err("Cap draft superseded".into())}
    Ok((candidate,image))
}
fn projected_modifier_draft_scene(doc:&Document,w:&wf::Workflow,dep:&GeometryDependency,reference:&alpha::PreparedMeshInspection,orbit:alpha::ItemOrbit,value:ModifierValue)->Option<(Document,Time)>{
    if geometry_inspection_owner(doc,w,&dep.node).is_some()||geometry_clock(doc,w,&dep.node).temporal{return None;}
    let mut branch=isolated_cube_geometry_branch_policy(doc,w,&dep.node,true)?;
    let node=branch.nodes.iter_mut().find(|n|n.id==dep.node)?;value.set(node).ok()?;
    let mut blank=editor::blank();
    if aetherflow_headless::precision::explicit(doc){aetherflow_headless::precision::set(&mut blank,aetherflow_headless::precision::depth(doc)).ok()?;}
    let(source,comp,layer)=geometry_inspection_source(&blank,&branch,&dep.node).ok()?;
    let base=alpha::prepare_owned_mesh_inspection(source,&comp,&std::collections::BTreeSet::from([layer]),dep.time).ok()?;
    base.scene_with_reference(orbit,reference).ok()
}
fn modifier_draft_work<T>(doc:&Document,w:&wf::Workflow,dep:&GeometryDependency,base_cache:&Arc<std::sync::Mutex<GeometryPreparedCache>>,orbit:alpha::ItemOrbit,value:ModifierValue,cancelled:&dyn Fn()->bool,render:impl FnOnce(&Document,Time)->Result<T,String>)->Result<(Option<Document>,T),String>{
    if cancelled(){return Err("Modifier draft superseded".into());}
    let reference=prepared_geometry(doc,w,dep,base_cache)?;
    if let Some((scene,t))=projected_modifier_draft_scene(doc,w,dep,&reference,orbit,value){
        if cancelled(){return Err("Modifier draft superseded".into());}
        let output=render(&scene,t)?;
        if cancelled()||!dep.current_sources(doc){return Err("Modifier draft superseded".into());}
        // This is a real selected branch preview, not an authored candidate.
        // Always run the full native validated commit on release.
        return Ok((None,output));
    }
    native_geometry_draft_work(doc,w,dep,base_cache,orbit,||modifier_candidate(doc,&w.id,&dep.node,value,dep.time),cancelled,render).map(|(d,r)|(Some(d),r))
}
struct DraftPending<V,P,D=Document>{
    receiver:mpsc::Receiver<(V,Result<(D,(GeometryDisplay,P)),String>)>,
    cancel:Arc<AtomicBool>,
}
struct DraftState<V,P,D=Document>{
    pending:Option<DraftPending<V,P,D>>,
    submitted:Option<V>,
    accepted:Option<(V,D)>,
    texture:Option<egui::TextureId>,
    projected:P,
    error:Option<String>,
}
impl<V,P:Default,D> Default for DraftState<V,P,D>{fn default()->Self{Self{pending:None,submitted:None,accepted:None,texture:None,projected:P::default(),error:None}}}
type CapDraftState=DraftState<aetherflow_headless::quad_model::CapTransform,Vec<ProjectedCap>>;
type CapDraftPending=DraftPending<aetherflow_headless::quad_model::CapTransform,Vec<ProjectedCap>>;
type ModifierDraftState=DraftState<ModifierValue,Option<ProjectedModifier>,Option<Document>>;
type ProfileDraftState=DraftState<aetherflow_headless::curve_profile_workflow::Spec,(),()>;
struct ModifierGesture{key:GeometryPreviewKey,projection:ProjectedModifier,origin:egui::Pos2,last:Option<f64>,total:f64,value:ModifierValue}
impl<V,P:Default,D> DraftState<V,P,D>{
    fn cancel(&mut self){
        if let Some(pending)=self.pending.take(){pending.cancel.store(true,Ordering::Release);}
        *self=Self::default();
    }
    fn poll(&mut self)->Option<(V,Result<(D,(GeometryDisplay,P)),String>)>{
        match self.pending.as_ref()?.receiver.try_recv(){
            Ok(result)=>{self.pending=None;Some(result)}
            Err(mpsc::TryRecvError::Disconnected)=>{self.pending=None;self.submitted=None;None}
            Err(mpsc::TryRecvError::Empty)=>None,
        }
    }
}
type GeometryDisplay=Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>;
type GeometryRender=(GeometryDisplay,Vec<ProjectedCap>,Option<ProjectedModifier>);
type GeometryPending=mpsc::Receiver<(GeometryPreviewKey,Result<GeometryRender,String>)>;
#[derive(Default)]
struct GeometryPreparedCache{
    entries:Vec<(GeometryDependency,Arc<alpha::PreparedMeshInspection>,usize,bool)>,
    #[cfg(test)] builds:usize,
    #[cfg(test)] hits:usize,
    #[cfg(test)] pure_builds:usize,
}
impl GeometryPreparedCache{
    fn get(&mut self,key:&GeometryDependency,allow_pure:bool)->Option<Arc<alpha::PreparedMeshInspection>>{
        self.entries.retain(|(k,_,_,_)|k.generation_eq(key));
        let i=self.entries.iter().position(|(k,_,_,pure)|k==key&&(allow_pure||!*pure))?;
        let entry=self.entries.remove(i);let value=entry.1.clone();self.entries.push(entry);
        #[cfg(test)] {self.hits+=1;}
        Some(value)
    }
    fn used_pure(&self,key:&GeometryDependency)->bool{self.entries.iter().any(|(k,_,_,pure)|k==key&&*pure)}
    fn insert(&mut self,key:GeometryDependency,base:Arc<alpha::PreparedMeshInspection>,pure:bool){
        #[cfg(test)] {self.builds+=1;if pure{self.pure_builds+=1;}}
        // The native document already has its own guards. Bound optional
        // retention by serialized working-set bytes AND at most four bases.
        // This is not a claim of exact process RSS.
        struct Size(usize);
        impl std::io::Write for Size{
            fn write(&mut self,b:&[u8])->std::io::Result<usize>{self.0=self.0.saturating_add(b.len());Ok(b.len())}
            fn flush(&mut self)->std::io::Result<()>{Ok(())}
        }
        let mut size=Size(0);if serde_json::to_writer(&mut size,&base.document).is_err()||size.0>8*1024*1024{return;}
        self.entries.retain(|(k,_,_,_)|k.generation_eq(&key)&&k!=&key);
        while self.entries.len()>=4||self.entries.iter().map(|(_,_,n,_)|*n).sum::<usize>()+size.0>32*1024*1024{self.entries.remove(0);}
        self.entries.push((key,base,size.0,pure));
    }
}
fn prepared_geometry(doc:&Document,w:&wf::Workflow,dep:&GeometryDependency,cache:&Arc<std::sync::Mutex<GeometryPreparedCache>>)->Result<Arc<alpha::PreparedMeshInspection>,String>{
    prepared_geometry_policy(doc,w,dep,cache,true)
}
fn prepared_geometry_policy(doc:&Document,w:&wf::Workflow,dep:&GeometryDependency,cache:&Arc<std::sync::Mutex<GeometryPreparedCache>>,allow_pure:bool)->Result<Arc<alpha::PreparedMeshInspection>,String>{
    if !dep.current_sources(doc){return Err("Geometry preview source or effect registry changed".into());}
    if let Some(hit)=cache.lock().ok().and_then(|mut c|c.get(dep,allow_pure)){return Ok(hit);}
    let mut pure=false;
    let clock=geometry_clock(doc,w,&dep.node);
    let fit=clock.time(clock.fit_frame);
    let base=if let Some((comp,layer))=geometry_inspection_owner(doc,w,&dep.node){
        if clock.temporal{alpha::prepare_owned_mesh_inspection_clock(doc.clone(),&comp,&std::collections::BTreeSet::from([layer]),dep.time,fit,true)?}
        else{alpha::prepare_mesh_inspection(doc,&comp,&std::collections::BTreeSet::from([layer]),dep.time)?}
    }else{
        // Candidate only: admitted pure source-free graph branch can avoid
        // validating unrelated scenes/materials. Every nonadmitted or failed
        // candidate returns to the unchanged full native document route.
        let isolated=allow_pure.then(||isolated_cube_inspection_source(doc,w,&dep.node)).flatten()
            .and_then(|(source,comp,layer)|alpha::prepare_owned_mesh_inspection(source,&comp,&std::collections::BTreeSet::from([layer]),dep.time).ok());
        if let Some(base)=isolated{pure=true;base}else{
            let (mut source,comp,layer)=geometry_inspection_source_raw(doc,w,&dep.node)?;
            let ids=std::collections::BTreeSet::from([layer.clone()]);
            if let GeometryMotionOwner::Unique(source_comp,source_layer)=geometry_upstream_motion_owner(doc,w,&dep.node){
                // Fit at the source's first active authored sample, separately
                // from current evaluated pose, so orbit does not follow motion.
                let reference=if clock.temporal&&fit!=dep.time{
                    let cached=cache.lock().ok().and_then(|c|c.entries.iter().find(|(k,_,_,_)|k.generation_eq(dep)&&k.workflow==dep.workflow&&k.node==dep.node).map(|(_,base,_,_)|base.clone()));
                    if let Some(reference)=cached{Some(reference)}else{
                        let mut reference=source.clone();
                        inherit_geometry_sample_pose(doc,&source_comp,&source_layer,&mut reference,&comp,&layer,fit)?;
                        Some(Arc::new(alpha::prepare_owned_mesh_inspection_clock(reference,&comp,&ids,fit,fit,true)?))
                    }
                }else{None};
                inherit_geometry_sample_pose(doc,&source_comp,&source_layer,&mut source,&comp,&layer,dep.time)?;
                let mut current=alpha::prepare_owned_mesh_inspection_clock(source,&comp,&ids,dep.time,dep.time,clock.temporal)?;
                if let Some(reference)=reference{current.adopt_reference_navigation(&reference);}
                current
            }else if clock.temporal{alpha::prepare_owned_mesh_inspection_clock(source,&comp,&ids,dep.time,fit,true)?}
            else{alpha::prepare_owned_mesh_inspection(source,&comp,&ids,dep.time)?}
        }
    };
    let base=Arc::new(base);
    if !dep.current_sources(doc){return Err("Geometry preview source or effect registry changed".into());}
    if let Ok(mut c)=cache.lock(){c.insert(dep.clone(),base.clone(),pure);}
    Ok(base)
}
fn geometry_preview_work<T>(
    doc:&Document,w:&wf::Workflow,dep:&GeometryDependency,cache:&Arc<std::sync::Mutex<GeometryPreparedCache>>,
    orbit:alpha::ItemOrbit,cancelled:&dyn Fn()->bool,render:impl Fn(&Document,Time)->Result<T,String>,
)->Result<T,String>{
    let render_base=|base:Arc<alpha::PreparedMeshInspection>|{
        if cancelled(){return Err("Geometry preview superseded".into());}
        let(scene,t)=base.scene(orbit)?;
        if cancelled(){return Err("Geometry preview superseded".into());}
        let output=render(&scene,t)?;
        if !dep.current_sources(doc){return Err("Geometry preview source or effect registry changed".into());}
        Ok(output)
    };
    let result=prepared_geometry(doc,w,dep,cache).and_then(&render_base);
    // The optional small document is only an optimization. A native scope
    // rejection retries the original full document once. Do not repeat
    // cancellation, device-loss, memory or queue-timeout errors.
    if result.as_ref().err().is_some_and(|e|e.starts_with("UNSUPPORTED")||e.starts_with("INVALID")||e.starts_with("MISSING")||e.starts_with("GPU_SCENE_UNSUPPORTED"))
        &&!cancelled()&&dep.current_sources(doc)&&cache.lock().is_ok_and(|c|c.used_pure(dep)){
        return prepared_geometry_policy(doc,w,dep,cache,false).and_then(render_base);
    }
    result
}
#[derive(Default)]
struct GeometryInspectionState{
    scope:String,
    orbit:alpha::ItemOrbit,
    key:Option<GeometryPreviewKey>,
    pending:Option<GeometryPending>,
    cap_projection:Option<(GeometryPreviewKey,Vec<ProjectedCap>)>,
    cap_outputs:Vec<(GeometryPreviewKey,Vec<ProjectedCap>)>,
    cap_drag:Option<CapGesture>,
    cap_draft:CapDraftState,
    modifier_projection:Option<(GeometryPreviewKey,ProjectedModifier)>,
    modifier_outputs:Vec<(GeometryPreviewKey,ProjectedModifier)>,
    modifier_drag:Option<ModifierGesture>,
    modifier_draft:ModifierDraftState,
    modifier_release_hold:Option<(GeometryPreviewKey,egui::TextureId)>,
    profile_source:Option<String>,
    profile_draft:ProfileDraftState,
    profile_draft_key:Option<GeometryPreviewKey>,
    // A real displayed transient mesh is never labeled as committed geometry.
    profile_held_draft:bool,
    profile_held_key:Option<GeometryPreviewKey>,

    cancel:Option<Arc<AtomicBool>>,
    texture:Option<egui::TextureId>,
    displayed:Option<GeometryDependency>,
    error:Option<String>,
    bases:Arc<std::sync::Mutex<GeometryPreparedCache>>,
    outputs:Vec<(GeometryPreviewKey,GeometryDisplay)>,
    source_stamp:Option<(u64,u64,Instant,GeometrySources)>,
    clock:Option<(u64,GeometryClock)>,
    frame:i64,
    playback:Option<(Instant,i64)>,
}
impl GeometryInspectionState{
    fn cancel(&mut self){if let Some(c)=self.cancel.take(){c.store(true,Ordering::Release);}self.pending=None;self.key=None;self.cap_draft.cancel();self.modifier_draft.cancel();self.modifier_release_hold=None;self.profile_draft.cancel();self.profile_draft_key=None;}
    fn scope(&mut self,scope:&str){
        if self.scope!=scope{
            self.cancel();self.scope=scope.into();
            self.orbit.reset_camera();
            self.texture=None;self.displayed=None;self.error=None;self.profile_held_draft=false;self.profile_held_key=None;
            self.cap_projection=None;self.cap_drag=None;self.modifier_projection=None;self.modifier_drag=None;
            self.clock=None;self.frame=0;self.playback=None;
        }
    }
    fn finish_profile_draft(&mut self){
        if self.profile_draft_key.take().is_some(){
            self.profile_draft.cancel();
            // The shared renderer texture ID may now contain the last real
            // transient image. Restore exact authored pixels using the cache
            // or a fresh worker before exposing committed state/gizmos.
            if self.profile_held_draft{self.key=None;self.displayed=None;}
        }
    }
    fn set_profile_source(&mut self,source:Option<&str>){
        if self.profile_source.as_deref()!=source{
            self.finish_profile_draft();self.profile_source=source.map(str::to_owned);
            self.cap_projection=None;self.cap_drag=None;self.cap_draft.cancel();
            self.modifier_projection=None;self.modifier_drag=None;self.modifier_draft.cancel();
        }
    }
    fn cancel_normal_for_profile(&mut self){
        if let Some(c)=self.cancel.take(){c.store(true,Ordering::Release);}
        self.pending=None;self.key=None;
    }
    fn profile_hold_compatible(&self,shown:&GeometryDependency,dep:&GeometryDependency)->bool{
        self.profile_source.is_some()&&shown.session==dep.session&&shown.workflow==dep.workflow&&shown.node==dep.node
            &&shown.registry==dep.registry&&shown.sources==dep.sources&&shown.time==dep.time
    }
    fn clock(&mut self,doc:&Document,w:&wf::Workflow,n:&wf::Node,revision:u64)->GeometryClock{
        if let Some((r,c))=self.clock{if r==revision{return c;}}
        let c=geometry_clock(doc,w,&n.id);
        if self.clock.is_none(){self.frame=c.fit_frame;}
        self.frame=self.frame.clamp(0,c.last);
        if !c.temporal{self.playback=None;self.frame=c.fit_frame;}
        self.clock=Some((revision,c));c
    }
    fn toggle_playback(&mut self){
        if let Some((_,c))=self.clock{
            if c.temporal&&self.playback.take().is_none(){
                if self.frame>=c.last{self.frame=0;}
                self.playback=Some((Instant::now(),self.frame));
            }
        }
    }
    fn tick(&mut self,clock:GeometryClock){
        // Do not churn/cancel one in-flight frame every display tick. Once
        // that precise frame completes, skip only to the latest clock frame.
        if self.pending.is_none(){
            if let Some((started,first))=self.playback{
                self.frame=(first+(started.elapsed().as_secs_f64()*clock.rate.seconds())as i64)%(clock.last+1);
            }
        }
    }
    /// A completion must advance playback BEFORE the next orbit request is
    /// enqueued. Otherwise every draw sees a pending camera request at the
    /// same temporal key and the timeline remains frozen throughout orbit.
    fn advance_completed_playback(&mut self,clock:GeometryClock)->bool{
        let previous=self.frame;
        self.tick(clock);
        self.frame!=previous
    }
    fn dependency(&mut self,doc:&Document,session:u64,revision:u64,w:&wf::Workflow,n:&wf::Node,time:Time)->GeometryDependency{
        let sources=self.source_stamp.as_ref().filter(|(s,r,checked,_)|*s==session&&*r==revision&&checked.elapsed()<Duration::from_millis(500)).map(|(_,_,_,source)|source.clone()).unwrap_or_else(||{
            let source=geometry_sources(doc);self.source_stamp=Some((session,revision,Instant::now(),source.clone()));source
        });
        let dep=GeometryDependency{session,revision,workflow:w.id.clone(),node:n.id.clone(),time,sources,registry:aetherflow_headless::plugin_api::external_effect_generation()};
        self.outputs.retain(|(k,_)|k.dependency.generation_eq(&dep));
        self.cap_outputs.retain(|(k,_)|self.outputs.iter().any(|(q,_)|q==k));self.modifier_outputs.retain(|(k,_)|self.outputs.iter().any(|(q,_)|q==k));
        if self.profile_held_key.as_ref().is_some_and(|held|{
            let shown=&held.dependency;
            shown.session!=dep.session||shown.workflow!=dep.workflow||shown.node!=dep.node||shown.registry!=dep.registry||shown.sources!=dep.sources||shown.time!=dep.time
        }){
            self.texture=None;self.displayed=None;self.profile_held_draft=false;self.profile_held_key=None;
        }
        if self.displayed.as_ref().is_some_and(|shown|shown!=&dep&&!(self.playback.is_some()&&shown.generation_eq(&dep)&&shown.workflow==dep.workflow&&shown.node==dep.node)&&!self.profile_hold_compatible(shown,&dep)){
            self.texture=None;self.displayed=None;self.profile_held_draft=false;self.profile_held_key=None;
        }
        dep
    }
    #[cfg(test)]
    fn poll_result(&mut self,key:&GeometryPreviewKey)->Option<Result<GeometryRender,String>>{
        self.poll_progressive_result(key,false).map(|(_,result)|result)
    }
    fn poll_progressive_result(&mut self,key:&GeometryPreviewKey,dragging:bool)->Option<(GeometryPreviewKey,Result<GeometryRender,String>)>{
        let rx=self.pending.as_ref()?;
        match rx.try_recv(){
            Ok((done,result))=>{
                let cancelled=self.cancel.as_ref().is_some_and(|c|c.load(Ordering::Acquire));
                self.pending=None;self.cancel=None;
                if !cancelled&&done.can_finish(key,dragging)&&(done==*key||result.is_ok()){Some((done,result))}else{self.key=None;None}
            }
            Err(mpsc::TryRecvError::Disconnected)=>{self.pending=None;self.cancel=None;self.key=None;None}
            Err(mpsc::TryRecvError::Empty)=>None
        }
    }
    fn cancel_superseded_pose(&self,key:&GeometryPreviewKey,dragging:bool){
        if self.pending.is_some()&&!self.key.as_ref().is_some_and(|queued|queued.can_finish(key,dragging)){
            if let Some(cancel)=&self.cancel{cancel.store(true,Ordering::Release);}
        }
    }
    fn get_output(&mut self,key:&GeometryPreviewKey)->Option<GeometryDisplay>{
        let i=self.outputs.iter().position(|(k,_)|k==key)?;
        let entry=self.outputs.remove(i);let output=entry.1.clone();self.outputs.push(entry);Some(output)
    }
    fn store_output(&mut self,key:GeometryPreviewKey,output:GeometryDisplay){
        self.outputs.retain(|(k,_)|k!=&key&&k.dependency.generation_eq(&key.dependency));
        // The native render is 512x512 RGBA8 display; retain at most four
        // exact views, including selected branches revisited at reset orbit.
        let bytes=|t:&GeometryDisplay|u64::from(t.width())*u64::from(t.height())*4;
        if bytes(&output)>8*1024*1024{return;}
        while self.outputs.len()>=4||self.outputs.iter().map(|(_,t)|bytes(t)).sum::<u64>()+bytes(&output)>8*1024*1024{self.outputs.remove(0);}
        self.outputs.push((key,output));
        self.cap_outputs.retain(|(k,_)|self.outputs.iter().any(|(q,_)|q==k));self.modifier_outputs.retain(|(k,_)|self.outputs.iter().any(|(q,_)|q==k));
    }
    fn accept_caps(&mut self,key:GeometryPreviewKey,caps:Vec<ProjectedCap>){
        self.cap_projection=Some((key.clone(),caps.clone()));
        self.cap_outputs.retain(|(k,_)|k!=&key&&self.outputs.iter().any(|(q,_)|q==k));
        if self.outputs.iter().any(|(k,_)|k==&key){self.cap_outputs.push((key,caps));}
    }
    fn accept_modifier(&mut self,key:GeometryPreviewKey,modifier:Option<ProjectedModifier>){
        self.modifier_projection=modifier.clone().map(|m|(key.clone(),m));
        self.modifier_outputs.retain(|(k,_)|k!=&key&&self.outputs.iter().any(|(q,_)|q==k));
        if let Some(m)=modifier{if self.outputs.iter().any(|(k,_)|k==&key){self.modifier_outputs.push((key,m));}}
    }
    fn cached_caps(&mut self,key:&GeometryPreviewKey){
        self.modifier_projection=self.modifier_outputs.iter().find(|(k,_)|k==key).cloned();
        self.cap_projection=self.cap_outputs.iter().find(|(k,_)|k==key).cloned();
    }
}
#[derive(Default)]
struct CanvasState {
    cache: preview::Cache,
    cache_scene: String,
    pending_frame: i64,
    zoom: f32,
    display_extent: [u32; 2],
    workflow: String,
    playback: Option<(std::time::Instant, i64)>,
    pan: egui::Vec2,
    texture: Option<egui::TextureId>,
    requested: String,
    pending_scene: String,
    pending_work_scope: String,
    pending: Option<PendingCanvasPreview>,
    pending_cancel: Option<Arc<AtomicBool>>,
    displayed_frame: Option<i64>,
    drag: Option<CanvasDrag>,
    source_selection: Option<(String, String)>,
    source_drag: Option<SourceLayerDrag>,
    source_document: Option<(u64, u64, String, Arc<Document>)>,
    selected: std::collections::BTreeSet<String>,
    primary_seen: Option<String>,
    marquee: Option<CanvasMarquee>,
    workflow_book_cache: WorkflowBookCache,
    preview_build_cache: PreviewBuildCache,
    geometry_inspection: GeometryInspectionState,
    profile_view_choice:Option<(u64,String,String,String)>,
}
impl CanvasState {
    fn cache_scope(&mut self, scene: &str) {
        if self.cache_scene != scene {
            if let Some(cancel) = self.pending_cancel.take() {
                cancel.store(true, Ordering::Release);
            }
            self.pending = None;
            self.pending_work_scope.clear();
            self.cache.purge();
            self.cache.set_budget(256);
            self.cache_scene = scene.into();
            self.requested.clear();
            self.displayed_frame = None;
        }
    }

    fn cancel_pending(&mut self) {
        if let Some(cancel) = self.pending_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        self.pending = None;
        self.pending_work_scope.clear();
    }

    fn cancel_for_route_exit(&mut self) {
        self.geometry_inspection.cancel();
        self.geometry_inspection.cap_drag=None;self.geometry_inspection.cap_projection=None;self.geometry_inspection.modifier_drag=None;self.geometry_inspection.modifier_projection=None;self.geometry_inspection.modifier_draft.cancel();
        self.geometry_inspection.playback=None;
        self.cancel_pending();
        self.requested.clear();
    }
}

#[derive(Default)]
struct WorkflowBookCache {
    key: Option<(u64, u64)>,
    value: Option<Result<Arc<wf::Book>, String>>,
}
impl WorkflowBookCache {
    fn peek(&self,key:(u64,u64))->Option<&wf::Book>{
        (self.key==Some(key)).then_some(())?;
        self.value.as_ref()?.as_ref().ok().map(Arc::as_ref)
    }
    fn get_or_load(
        &mut self,
        key: (u64, u64),
        load: impl FnOnce() -> Result<wf::Book, String>,
    ) -> Result<Arc<wf::Book>, String> {
        if self.key != Some(key) || self.value.is_none() {
            let book = load().map(Arc::new);
            self.key = Some(key);
            self.value = Some(book);
        }
        self.value.as_ref().unwrap().clone()
    }
}

#[derive(Default)]
struct PreviewBuildCache {
    key: String,
    value: Option<Result<Arc<PreviewBuild>, String>>,
}
struct PreviewBuild {
    workflow: wf::Workflow,
    document: aetherflow_headless::document::Document,
}
impl PreviewBuildCache {
    fn get_or_build(
        &mut self,
        key: String,
        build: impl FnOnce() -> Result<PreviewBuild, String>,
    ) -> Result<Arc<PreviewBuild>, String> {
        if self.key != key || self.value.is_none() {
            self.key = key;
            self.value = Some(build().map(Arc::new));
        }
        self.value.as_ref().unwrap().clone()
    }
}
struct CanvasMarquee {
    revision: u64,
    origin: egui::Pos2,
    initial: std::collections::BTreeSet<String>,
    primary: Option<String>,
    additive: bool,
    subtract: bool,
}
struct CanvasDrag {
    revision: u64,
    book: wf::Book,
    node: String,
    origin: egui::Pos2,
    initial: wf::Instance,
    pivot: egui::Pos2,
    mode: u8,
    members: Vec<(String, wf::Instance)>,
}
fn smart_viewer_uses_node(mode: ux::SmartViewerMode, focus: &str) -> bool {
    match mode {
        ux::SmartViewerMode::Auto => focus == "Node Editor",
        ux::SmartViewerMode::Timeline => false,
        ux::SmartViewerMode::NodeEditor => true,
    }
}

fn paint_transparency_background(painter:&egui::Painter,image_rect:Rect,_scale:f32,solid:Option<[u8;3]>){
    view_navigation::paint_backdrop(painter,image_rect,solid);
    let clip=image_rect.intersect(painter.clip_rect());
    if clip.is_positive(){painter.rect_stroke(clip,0.,egui::Stroke::new(1.,Color32::from_gray(150)),egui::StrokeKind::Inside);}
}
fn preview_output(
    workflow: &wf::Workflow,
    selected_comp: Option<&str>,
) -> Option<(wf::Workflow, String)> {
    let mut preview = workflow.clone();
    if let Some(source) = selected_comp.filter(|id| {
        workflow
            .nodes
            .iter()
            .any(|node| node.id == *id && node.kind == "composition")
    }) {
        let id = if let Some(viewer) = preview
            .nodes
            .iter_mut()
            .find(|node| node.kind == "image_output")
        {
            viewer.inputs[0] = Some(wf::Link {
                node: source.into(),
                port: "Layer".into(),
            });
            viewer.id.clone()
        } else {
            if preview.nodes.len() >= wf::MAX_WORKFLOW_NODES {
                return None;
            }
            let mut viewer = wf::new_node(&preview, "image_output");
            viewer.name = "Viewer".into();
            viewer.inputs[0] = Some(wf::Link {
                node: source.into(),
                port: "Layer".into(),
            });
            let id = viewer.id.clone();
            preview.nodes.push(viewer);
            id
        };
        Some((preview, id))
    } else {
        let id = workflow
            .nodes
            .iter()
            .find(|node| node.kind == "image_output")?
            .id
            .clone();
        Some((preview, id))
    }
}
fn preview_output_id(workflow: &wf::Workflow, selected_comp: Option<&str>) -> Option<String> {
    if selected_comp.is_some_and(|id| {
        workflow
            .nodes
            .iter()
            .any(|node| node.id == id && node.kind == "composition")
    }) {
        return workflow
            .nodes
            .iter()
            .find(|node| node.kind == "image_output")
            .map(|node| node.id.clone())
            .or_else(|| {
                (workflow.nodes.len() < wf::MAX_WORKFLOW_NODES).then(|| wf::new_node(workflow, "image_output").id)
            });
    }
    workflow
        .nodes
        .iter()
        .find(|node| node.kind == "image_output")
        .map(|node| node.id.clone())
}
fn ensure_viewer(w: &mut wf::Workflow) {
    if !w.nodes.iter().any(|n| n.kind == "image_output") && w.nodes.len() < wf::MAX_WORKFLOW_NODES {
        let mut viewer = wf::new_node(w, "image_output");
        viewer.name = "Viewer".into();
        w.nodes.push(viewer);
    }
}
fn canvas_source_order(
    w: &wf::Workflow,
    id: &str,
    out: &mut Vec<String>,
    depth: usize,
    frame: i64,
    seen: &mut std::collections::BTreeSet<String>,
) {
    if depth > 64 || !seen.insert(id.into()) {
        return;
    }
    let Some(n) = w.nodes.iter().find(|n| n.id == id) else {
        return;
    };
    if n.kind == "object" || n.kind == "composition" {
        out.push(n.id.clone());
    }
    if n.kind == "sequence" {
        let mut cursor = 0i64;
        for (i, (segment, link)) in n.segments.iter().zip(&n.inputs).enumerate() {
            if i > 0 {
                cursor -= n.overlap_frames as i64;
            }
            let end = cursor + segment.frames as i64;
            if frame >= cursor && frame < end {
                if let Some(link) = link {
                    canvas_source_order(w, &link.node, out, depth + 1, frame, seen);
                }
            }
            cursor = end;
        }
    } else {
        for link in n.inputs.iter().flatten() {
            canvas_source_order(w, &link.node, out, depth + 1, frame, seen);
        }
    }
}
impl Studio {
    pub(super) fn smart_viewer_is_node(&self) -> bool {
        // MoGraph is a projection of a real composition modifier stack, not
        // a Workflow Book provider. Both Follow Focus and pinned Node graph
        // show its actual evaluated composition using the ordinary time/transport.
        // Otherwise the stale active workflow can blank the viewer or edit it.
        if self.active_mograph_owner().is_some()||self.normal_workflow_field().is_some(){return false;}
        // A selected bound Curve3D node edits the actual native guide in the
        // current 3D composition; independent pixel viewer has no curve mesh.
        if self.ramp_pick_viewer.is_none()&&self.selected_curve_guide_layer().is_some(){return false;}
        // A specifically selected typed Geometry result opens its independent
        // native orbit inspector in Follow Focus or pinned Node Viewer.
        if self.ramp_pick_viewer.is_none()&&self.authoring.live_layer.is_none()
            &&smart_viewer_uses_node(self.ux.prefs.smart_viewer_mode,&self.ux.viewer_focus)
            &&{
                let selected=|book:&wf::Book|book.workflows.iter().find(|w|w.id==self.authoring.nodes.workflows.active)
                    .is_some_and(|w|selected_geometry_view_route(w,self.authoring.nodes.workflows.selected.as_deref()));
                self.authoring.nodes.workflows.canvas_state.workflow_book_cache.peek((self.session.session_id(),self.session.revision()))
                    .map_or_else(||wf::shared_book(self.session.document()).is_ok_and(|b|selected(&b)),selected)
            }{
            return true;
        }
        // In Follow Focus, a live Geometry graph edits the native timeline
        // object. Show that active composition, not its independent output's
        // empty auto-created Viewer. Explicit Node Viewer remains available.
        if self.ramp_pick_viewer.is_none()&&self.ux.prefs.smart_viewer_mode==ux::SmartViewerMode::Auto{
            let doc=self.session.document();
            // A selected native Light/Collection/Transform is authoring the
            // attached scene, not an independent Image Viewer. Follow Focus
            // keeps the actual lit Composition visible; explicit Node Viewer
            // and other selected image/geometry branches retain their routes.
            if doc.required_features.iter().any(|f|f==aetherflow_headless::light_graph::FEATURE)
                && wf::timeline_bridges(doc).is_ok_and(|b|b.bridges.iter().any(|row|
                    !row.native_lights.is_empty()&&row.workflow_id==self.authoring.nodes.workflows.active&&row.target_composition==doc.composition().id))
                && wf::shared_book(doc).is_ok_and(|b|b.workflows.iter().find(|w|w.id==self.authoring.nodes.workflows.active)
                    .and_then(|w|w.nodes.iter().find(|n|Some(&n.id)==self.authoring.nodes.workflows.selected.as_ref()))
                    .is_some_and(|n|n.light_graph.is_some()||n.kind=="composition"&&n.item.as_ref()==Some(&doc.composition().id))){
                return false;
            }
            // Direct Collection publication is a native timeline attachment,
            // not a generated pixel sink. Follow Focus shows the real
            // animated group; explicit Node Viewer/another shader stays separate.
            if doc.required_features.iter().any(|f|f==aetherflow_headless::mograph_spatial_publication::FEATURE){
                if let (Some(id),Ok(bridges),Ok(book))=(&self.authoring.nodes.workflows.selected,wf::timeline_bridges(doc),wf::shared_book(doc)){
                    if let Some(w)=book.workflows.iter().find(|w|w.id==self.authoring.nodes.workflows.active){
                        let attached=bridges.bridges.iter().filter(|b|!b.native_spatial_members.is_empty()&&b.workflow_id==w.id&&b.target_composition==doc.composition().id).any(|b|{
                            let mut cur=b.source_node.as_str();
                            for _ in 0..=8{
                                if cur==id.as_str(){return true;}
                                let Some(n)=w.nodes.iter().find(|n|n.id==cur&&aetherflow_headless::mograph_collection_transform::kind(n))else{break};
                                let Some(link)=n.inputs.first().and_then(Option::as_ref)else{break};
                                cur=&link.node;
                            }
                            false
                        });
                        if attached{return false;}
                    }
                }
            }
            if aetherflow_headless::live_geometry_output::workflow_in_composition(doc,&self.authoring.nodes.workflows.active,&doc.composition().id){return false;}
            if aetherflow_headless::workflows::shared_book(doc).is_ok_and(|book|book.workflows.iter().any(|w|
                w.id==self.authoring.nodes.workflows.active&&w.nodes.iter().any(|n|n.object_mesh_instances&&n.item.as_ref()==Some(&doc.composition().id))
            )){return false;}
            if doc.extensions.contains_key(aetherflow_headless::modeling_nodes::OBJECT_LAYER_GEOMETRY_EXT)
                && aetherflow_headless::workflows::shared_book(doc).is_ok_and(|book|book.workflows.iter().any(|w|
                    w.id==self.authoring.nodes.workflows.active
                    &&w.nodes.iter().any(|n|n.object_geometry&&n.item.as_ref()==Some(&doc.composition().id))
                    &&w.nodes.iter().any(|n|n.kind=="geometry_output"&&aetherflow_headless::modeling_nodes::object_geometry_applied(doc,&w.id,&n.id))
                )){return false;}
        }
        self.ramp_pick_viewer.unwrap_or_else(|| {
            self.authoring.live_layer.is_none()
                && smart_viewer_uses_node(self.ux.prefs.smart_viewer_mode, &self.ux.viewer_focus)
        })
    }

    pub(super) fn cancel_node_canvas_pending_for_route_exit(&mut self) {
        self.authoring
            .nodes
            .workflows
            .canvas_state
            .cancel_for_route_exit();
    }

    #[cfg(test)]
    pub(super) fn node_viewer_playing(&self) -> bool {
        let state=&self.authoring.nodes.workflows.canvas_state;state.playback.is_some()||state.geometry_inspection.playback.is_some()
    }

    pub(super) fn toggle_node_viewer_playback(&mut self) {
        let workflow = &mut self.authoring.nodes.workflows;
        let state = &mut workflow.canvas_state;
        if !state.geometry_inspection.scope.is_empty(){
            state.geometry_inspection.toggle_playback();return;
        }
        if state.playback.take().is_none() {
            state.playback = Some((std::time::Instant::now(), workflow.preview_frame));
        }
    }

    pub(super) fn smart_viewer_canvas_focused(&self) -> bool {
        self.smart_viewer_is_node() && self.ux.hover_panel == "Composition"
    }

    fn selected_workflow_node_ids(
        &self,
        workflow: &wf::Workflow,
    ) -> std::collections::BTreeSet<String> {
        let state = &self.authoring.nodes.workflows;
        let mut selected: std::collections::BTreeSet<String> = state
            .selected_nodes
            .iter()
            .filter(|id| workflow.nodes.iter().any(|node| &node.id == *id))
            .cloned()
            .collect();
        if selected.is_empty() {
            if let Some(id) = &state.selected {
                if workflow.nodes.iter().any(|node| &node.id == id) {
                    selected.insert(id.clone());
                }
            }
        }
        if self.smart_viewer_canvas_focused()
            && self.authoring.nodes.workflows.canvas_state.workflow == workflow.id
        {
            let canvas = &self.authoring.nodes.workflows.canvas_state.selected;
            if !canvas.is_empty() {
                selected = canvas
                    .iter()
                    .filter(|id| workflow.nodes.iter().any(|node| &node.id == *id))
                    .cloned()
                    .collect();
            }
        }
        selected
    }

    pub(super) fn copy_workflow_nodes(&mut self) {
        if self.authoring.nodes.workflows.attached_mograph.is_some(){self.copy_mograph_graph_selection();return;}
        if self.authoring.nodes.workflows.legacy {
            return;
        }
        let snapshot = self.session.snapshot();
        let Ok(book) = wf::read(&snapshot.document) else {
            return;
        };
        let Some(workflow) = book
            .workflows
            .iter()
            .find(|workflow| workflow.id == self.authoring.nodes.workflows.active)
        else {
            return;
        };
        let selected = self.selected_workflow_node_ids(workflow);
        if selected.is_empty() {
            self.status = "Select one or more nodes to copy".into();
            return;
        }
        let nodes = workflow
            .nodes
            .iter()
            .filter(|node| selected.contains(&node.id))
            .cloned()
            .collect::<Vec<_>>();
        self.authoring.nodes.workflow_clipboard =
            Some((snapshot.session_id, workflow.id.clone(), nodes, 0));
        self.status = format!(
            "{} node{} copied",
            selected.len(),
            if selected.len() == 1 { "" } else { "s" }
        );
    }

    pub(super) fn paste_workflow_nodes(&mut self) {
        if self.authoring.nodes.workflows.attached_mograph.is_some(){self.paste_mograph_graph_selection();return;}
        let Some((session, workflow_id, nodes, paste_count)) =
            self.authoring.nodes.workflow_clipboard.clone()
        else {
            self.status = "Copy nodes from this workflow before pasting".into();
            return;
        };
        let snapshot = self.session.snapshot();
        if session != snapshot.session_id {
            self.status = "Copy nodes from the current project before pasting".into();
            return;
        }
        let Ok(mut book) = wf::read(&snapshot.document) else {
            return;
        };
        let Some(workflow) = book
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == self.authoring.nodes.workflows.active)
        else {
            return;
        };
        if workflow.id != workflow_id {
            self.status = "Paste nodes into the workflow they were copied from".into();
            return;
        }
        if workflow.nodes.len() + nodes.len() > wf::MAX_WORKFLOW_NODES {
            self.status = "Workflow node limit: 128".into();
            return;
        }
        let copies = clone_workflow_nodes(workflow, &nodes, (paste_count as f32 + 1.) * 36.);
        let ids = copies
            .iter()
            .map(|node| node.id.clone())
            .collect::<std::collections::BTreeSet<_>>();
        workflow.nodes.extend(copies);
        self.authoring.nodes.workflows.selected = ids.iter().next_back().cloned();
        self.authoring.nodes.workflows.selected_nodes = ids;
        self.authoring.nodes.workflow_clipboard.as_mut().unwrap().3 += 1;
        self.save_workflows(&book);
        self.status = "Nodes pasted · Cmd+Z to undo".into();
    }

    pub(super) fn duplicate_workflow_nodes(&mut self) {
        if self.authoring.nodes.workflows.attached_mograph.is_some(){self.duplicate_mograph_graph_selection();return;}
        if self.authoring.nodes.workflows.legacy {
            return;
        }
        let snapshot = self.session.snapshot();
        let Ok(mut book) = wf::read(&snapshot.document) else {
            return;
        };
        let Some(workflow) = book
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == self.authoring.nodes.workflows.active)
        else {
            return;
        };
        let selected = self.selected_workflow_node_ids(workflow);
        if selected.is_empty() {
            self.status = "Select one or more nodes to duplicate".into();
            return;
        }
        if workflow.nodes.len() + selected.len() > wf::MAX_WORKFLOW_NODES {
            self.status = "Workflow node limit: 128".into();
            return;
        }
        let originals = workflow
            .nodes
            .iter()
            .filter(|node| selected.contains(&node.id))
            .cloned()
            .collect::<Vec<_>>();
        let copies = clone_workflow_nodes(workflow, &originals, 36.);
        let ids = copies
            .iter()
            .map(|node| node.id.clone())
            .collect::<std::collections::BTreeSet<_>>();
        workflow.nodes.extend(copies);
        self.authoring.nodes.workflows.selected = ids.iter().next_back().cloned();
        self.authoring.nodes.workflows.selected_nodes = ids;
        self.save_workflows(&book);
        self.status = "Nodes duplicated · Cmd+Z to undo".into();
    }

    pub(super) fn drop_workflow_items(&mut self, ids: &[String], point: egui::Pos2) {
        let d = self.session.snapshot().document;
        let Ok(mut book) = wf::read(&d) else { return };
        let active = self.authoring.nodes.workflows.active.clone();
        let Some(w) = book.workflows.iter_mut().find(|w| w.id == active) else {
            return;
        };
        if w.nodes.len() + ids.len() > wf::MAX_WORKFLOW_NODES {
            self.status = "Workflow node limit: 128".into();
            return;
        }
        let (pan, zoom) = self
            .authoring
            .nodes
            .workflows
            .views
            .get(&active)
            .copied()
            .unwrap_or(([0.; 2], 1.));
        let origin = self
            .authoring
            .nodes
            .workflows
            .canvas_drop
            .map(|(r, _)| r.min)
            .unwrap_or_default();
        for (i, id) in ids.iter().enumerate() {
            let mut n = wf::new_node(w, "object");
            if let Err(e) = wf::bind(&d, &mut n, id) {
                self.status = e;
                return;
            }
            n.position = [
                (point.x - origin.x - pan[0]) / zoom,
                (point.y - origin.y - pan[1]) / zoom + i as f32 * 100.,
            ];
            w.nodes.push(n);
        }
        self.save_workflows(&book);
    }
    fn node_source_layer_bounds_button(&mut self, ui: &mut egui::Ui) {
        if icons::button(ui, icons::Icon::LayerBounds, self.ux.prefs.show_layer_bounds,
            "Show layer bounds").clicked()
        {
            self.ux.prefs.show_layer_bounds = !self.ux.prefs.show_layer_bounds;
            self.save_preferences();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn edit_node_source_layers(
        &mut self, ui: &egui::Ui, response: &egui::Response, original: &Document,
        state: &mut CanvasState, route: SourceLayerRoute, wrapper: parenting::Matrix,
        image: Rect, viewport: Rect, scale: f32, accepts_input: bool,
    ) {
        if state.source_document.as_ref().is_none_or(|(session, revision, comp, _)|
            *session != route.session || *revision != route.revision || comp != &route.composition)
        {
            let mut doc = original.clone();
            doc.active_composition = Some(route.composition.clone());
            state.source_document = Some((route.session, route.revision, route.composition.clone(), Arc::new(doc)));
        }
        let doc = state.source_document.as_ref().unwrap().3.clone();
        let comp = doc.composition();
        let to_screen = |point| {
            let q = parenting::point(wrapper, point);
            image.min + egui::vec2(q[0] as f32, q[1] as f32) * scale
        };
        let visible = |l: &Layer| !l.scene_3d && l.object_transform.is_none() && l.camera.is_none()
            && l.light.is_none() && l.kind != "adjustment" && !workspace::is_audio(&doc, l)
            && evaluate::layer_active(l, route.time) && evaluate::layer_enabled_in_scope(&doc,l,route.time);
        let accepts_input = accepts_input && !self.dialog_open();
        if !accepts_input || state.source_drag.as_ref().is_some_and(|drag| drag.route != route)
            || ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused)
        {
            state.source_drag = None;
        }
        let hit = |p: egui::Pos2| -> Option<&Layer> {
            if !viewport.contains(p) || !image.contains(p) || scale <= 0. { return None; }
            let point = parenting::point(parenting::inverse(wrapper).ok()?,
                [f64::from((p.x - image.left()) / scale), f64::from((p.y - image.top()) / scale)]);
            comp.layer_order.iter().rev().filter_map(|id| comp.layers.iter().find(|l| &l.id == id))
                .filter(|l| visible(l)).find(|l| {
                    let local = parenting::world(&doc, l, route.time).and_then(parenting::inverse).ok()
                        .map(|inverse| parenting::point(inverse, point));
                    let (size, _) = evaluate::material(&doc, l);
                    local.is_some_and(|q| q[0] >= 0. && q[1] >= 0.
                        && q[0] < size[0] && q[1] < size[1] && render::coverage(l, q))
                })
        };
        if accepts_input && (response.clicked() || response.drag_started_by(egui::PointerButton::Primary)) {
            if let Some(pos) = response.interact_pointer_pos() {
                let origin = if response.drag_started() {
                    ui.input(|i| i.pointer.press_origin()).unwrap_or(pos - response.total_drag_delta().unwrap_or(Vec2::ZERO))
                } else { pos };
                let selected = hit(origin);
                state.source_selection = selected.map(|layer| (route.composition.clone(), layer.id.clone()));
                if response.drag_started() {
                    if let Some(layer) = selected {
                        if layer.tracks.iter().any(|t| matches!(t.property.as_str(), "position" | "positionX" | "positionY"))
                            || !layer.expressions.is_empty()
                        {
                            self.status = "Position animation and expressions are read-only here. Edit them in Composition.".into();
                        } else if let Ok(inverse) = parenting::correction(&doc, layer, route.time)
                            .map(|parent| parenting::multiply(wrapper, parent)).and_then(parenting::inverse)
                        {
                            state.source_drag = Some(SourceLayerDrag { route: route.clone(), layer: layer.id.clone(), origin,
                                screen_to_parent: inverse, scale });
                            state.playback = None;
                        }
                    }
                }
            }
        }
        let moved = state.source_drag.as_ref().and_then(|drag| {
            let p = ui.input(|i| i.pointer.latest_pos())?;
            let delta = (p - drag.origin) / drag.scale;
            let a = parenting::point(drag.screen_to_parent, [0., 0.]);
            let b = parenting::point(drag.screen_to_parent, [f64::from(delta.x), f64::from(delta.y)]);
            Some((drag.layer.clone(), [b[0] - a[0], b[1] - a[1]], p - drag.origin))
        });
        let painter = ui.painter().with_clip_rect(image.intersect(viewport).intersect(ui.clip_rect()));
        for layer in comp.layers.iter().filter(|l| visible(l)) {
            let selected = state.source_selection.as_ref().is_some_and(|(c, l)| c == &route.composition && l == &layer.id);
            if !self.ux.prefs.show_layer_bounds && !selected { continue; }
            if let Ok(world) = parenting::world(&doc, layer, route.time) {
                let ([w, h], _) = evaluate::source_material(&doc, layer);
                let offset = moved.as_ref().filter(|(id, _, _)| id == &layer.id)
                    .map_or(Vec2::ZERO, |(_, _, screen)| *screen);
                painter.add(egui::Shape::closed_line(
                    [[0., 0.], [w, 0.], [w, h], [0., h]].map(|q| to_screen(parenting::point(world, q)) + offset).to_vec(),
                    egui::Stroke::new(1., if selected { Color32::LIGHT_BLUE } else { Color32::from_white_alpha(100) }),
                ));
            }
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            state.source_drag = None;
            if let Some((id, delta, distance)) = moved.filter(|(_, _, p)| p.length() >= 2.) {
                let _ = distance;
                if let Some(layer) = comp.layers.iter().find(|l| l.id == id && visible(l)) {
                    let result = self.session.apply(route.revision, &[Command::InComposition {
                        composition: route.composition,
                        command: Box::new(Command::Position { layer: id, value: [layer.position[0] + delta[0], layer.position[1] + delta[1]] }),
                    }]);
                    if let Err(err) = result { self.status = err.to_string(); }
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    fn geometry_node_viewer(&mut self,ui:&mut egui::Ui,doc:Arc<Document>,session:u64,revision:u64,w:&wf::Workflow,n:&wf::Node,state:&mut GeometryInspectionState){
        let scope=format!("{session}:{}:{}",w.id,n.id);state.scope(&scope);
        let profile_node=state.profile_source.as_deref().and_then(|id|w.nodes.iter().find(|n|n.id==id&&n.curve_profile.is_some()));
        let profile_edit=profile_node.and_then(|profile|{
            let spec=profile.curve_profile.as_ref()?;
            let id=egui::Id::new(("native-2d-profile",session,&w.id,&profile.id));
            curve_profile_editor::active_draft(ui.ctx(),id,revision,spec)
                .filter(|value|value!=spec||state.profile_draft.submitted.is_some()).map(|value|(profile.id.clone(),value))
        });
        if profile_edit.is_none(){state.finish_profile_draft();}
        if profile_node.is_some(){
            // A derived result is view-only while Profile Inspector owns the
            // edit; never expose another node's cap or modifier handles.
            state.cap_projection=None;state.modifier_projection=None;
            state.cap_drag=None;state.modifier_drag=None;
            if profile_edit.is_some(){state.playback=None;}
        }

        if ui.input(|i|!i.focused||i.key_pressed(egui::Key::Escape)||!i.pointer.primary_down()&&!i.pointer.primary_released()){
            if self.authoring.nodes.workflows.inspector_modifier_draft.take().is_some(){state.modifier_draft.cancel();state.key=None;}
        }
        let inspector_modifier=self.authoring.nodes.workflows.inspector_modifier_draft.as_ref().filter(|d|profile_node.is_none()&&d.current(session,revision,&w.id,&n.id)).cloned();
        if inspector_modifier.is_some(){state.playback=None;}
        let clock=state.clock(&doc,w,n,revision);
        state.tick(clock);
        ui.horizontal(|ui|{
            ui.label(format!("{} · Native 3D Geometry",n.name));
            if let Some(profile)=profile_node{ui.small(format!("Editing {} → derived preview",profile.name));}
            if geometry_inspection_owner(&doc,w,&n.id).is_none()&&geometry_upstream_motion_owner(&doc,w,&n.id)==GeometryMotionOwner::Ambiguous{ui.small("Multiple Geometry sources · source Motion not inherited");}


            if state.modifier_release_hold.is_some(){ui.small("Refining geometry · showing actual draft");}
            if clock.temporal{
                if let Some(shown)=state.displayed.as_ref().map(|d|clock.frame(d.time)).filter(|f|*f!=state.frame){
                    ui.small(format!("Showing frame {shown} · preparing {}",state.frame));
                }
            }
        });
        let chrome=super::transport::viewer_chrome(ui);
        if clock.temporal{
            let mut timecode=super::transport::chrome_cell(ui,"node-geometry-clock",chrome.clock,false);
            super::transport::viewer_clock(&mut timecode,state.frame,clock.rate.seconds());
            let mut range=super::transport::chrome_cell(ui,"node-geometry-range",chrome.range,true);
            super::transport::viewer_range(&mut range,0,clock.last,clock.rate.seconds());
            let mut right=super::transport::chrome_cell(ui,"node-geometry-playback",chrome.right,false);
            let playing=state.playback.is_some();
            if let Some(action)=super::transport::viewer_playback_buttons(&mut right,playing,if playing{"Pause geometry preview"}else{"Play geometry preview (Space)"}){
                if action==2&&!playing{state.toggle_playback();}
                else{state.playback=None;state.frame=match action{0=>0,1=>(state.frame-1).max(0),3=>(state.frame+1).min(clock.last),4=>clock.last,_=>state.frame};}
            }
            let mut ruler=super::transport::chrome_cell(ui,"node-geometry-ruler",chrome.ruler,false);
            let cached=state.outputs.iter().filter(|(k,_)|k.dependency.node==n.id&&k.dependency.workflow==w.id&&k.dependency.revision==revision).map(|(k,_)|clock.frame(k.dependency.time)).collect::<Vec<_>>();
            if alpha::scrub_strip_with_range(&mut ruler,&mut state.frame,clock.last,clock.rate.seconds(),false,false,&cached,None){state.playback=None;}
            #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("node-geometry-viewer-ruler"),chrome.ruler));
            if state.playback.is_some(){ui.ctx().request_repaint_after(Duration::from_millis(16));}
        }
        let mut tools=super::transport::chrome_cell(ui,"node-geometry-tools",chrome.left,false);
        super::transport::inline_viewer_tools(&mut tools,|ui|{
            if icons::viewer_tool_button(ui,icons::Icon::Fit,false,"Reset orbit and zoom").clicked(){state.orbit.reset_camera();}
            let shaded=ui.selectable_value(&mut state.orbit.shaded,true,"Shaded");
            let layout=ui.selectable_value(&mut state.orbit.shaded,false,"Layout");
            let wire=icons::button(ui,icons::Icon::WireSphere,state.orbit.wireframe,"Actual native topology · inspection only");
            if wire.clicked(){state.orbit.wireframe=!state.orbit.wireframe;}
            #[cfg(test)]
            ui.data_mut(|d|d.insert_temp(egui::Id::new("node-geometry-viewer-style-rects"),(shaded.rect,layout.rect,wire.rect)));
            #[cfg(not(test))]
            let _=(shaded,layout,wire);
            if state.orbit.shaded{state.orbit.light_control(ui);}
            ui.small("Drag to orbit · Scroll to dolly");
            view_navigation::backdrop_button(ui,&mut self.viewer_checker,None);
            if profile_node.is_none()&&(matches!(n.kind.as_str(),"extrude_face"|"inset_face")||state.modifier_projection.is_some()){
                self.viewer_3d_controls_button(ui,state.cap_drag.is_some()||state.modifier_drag.is_some());
            }
        });
        ui.shrink_clip_rect(chrome.content);
        let time=clock.time(state.frame);
        let mut dependency=state.dependency(&doc,session,revision,w,n,time);
        let previous_key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};
        if self.gpu_device_lost.is_some()&&state.displayed.is_some(){state.cap_projection=None;state.cap_drag=None;state.modifier_projection=None;state.modifier_drag=None;}
        let area=ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let size=area.width().min(area.height()).max(1.);
        let cap_rect=Rect::from_center_size(area.center(),egui::vec2(size,size));
        let key_face=egui::Id::new(("active-native-cap",&w.id,&n.id));
        let inset=n.kind=="inset_face";
        let eligible=if profile_node.is_none()&&(n.kind=="extrude_face"||inset){aetherflow_headless::modeling_nodes::active_extrusion_faces(w,n).unwrap_or_default()}else{vec![]};
        let active=ui.data(|d|d.get_temp::<aetherflow_headless::quad_model::Face>(key_face)).filter(|f|eligible.contains(f)).or_else(||eligible.first().copied());
        if let Some(face)=active{ui.data_mut(|d|d.insert_temp(key_face,face));}
        if state.cap_drag.as_ref().is_some_and(|g|g.revision!=revision||g.key!=previous_key||Some(g.face)!=active)||ui.input(|i|i.key_pressed(egui::Key::Escape)||!i.focused){
            if state.cap_drag.take().is_some(){state.cap_draft.cancel();state.key=None;state.texture=None;state.displayed=None;}
        }
        let cap=state.cap_projection.as_ref().filter(|(k,_)|self.viewport_3d_controls&&k==&previous_key).and_then(|(_,caps)|caps.iter().find(|c|Some(c.face)==active)).cloned();
        let mut cap_uses_pointer=state.cap_drag.is_some();
        if let Some(ref cap)=cap{
            let to_screen=|p:[f64;2]|cap_rect.min+egui::vec2(p[0]as f32,p[1]as f32)*(size/512.);
            let current=if inset{aetherflow_headless::modeling_nodes::cap_inset(n,cap.face).map(|v|aetherflow_headless::quad_model::CapTransform{face:v.face,distance:1.,scale:1.-v.amount,roll:0.})}else{aetherflow_headless::modeling_nodes::cap_transform(n,cap.face)};
            if let Some(value)=current{
                let handles=if inset{vec![(CapHandle::Inset,cap.scale)]}else{vec![(CapHandle::Distance,cap.distance),(CapHandle::Scale,cap.scale),(CapHandle::Roll,cap.roll)]};
                let press_handle=ui.input(|i|i.pointer.press_origin().filter(|_|i.pointer.primary_pressed())).and_then(|p|handles.iter().filter(|(h,q)|projected_handle_delta(cap,*h,size,&value).length_sq()>=1e-5&&Rect::from_center_size(to_screen(*q),egui::vec2(20.,20.)).contains(p)).min_by(|a,b|p.distance_sq(to_screen(a.1)).total_cmp(&p.distance_sq(to_screen(b.1)))).map(|(h,_)|*h));
                for (handle,point) in handles{
                    let delta=projected_handle_delta(cap,handle,size,&value);
                    if delta.length_sq()<1e-5{continue;}
                    let pos=to_screen(point);let hit=Rect::from_center_size(pos,egui::vec2(20.,20.));
                    let _r=ui.interact(hit,ui.id().with(("native-cap-handle",n.id.as_str(),handle as u8)),egui::Sense::drag()).on_hover_text(format!("{handle:?} · active {:?}",cap.face));
                    if state.cap_drag.is_none()&&press_handle==Some(handle){
                        if let Some(origin)=ui.input(|i|i.pointer.press_origin().filter(|p|i.pointer.primary_pressed()&&hit.contains(*p))){
                            state.playback=None;state.cap_draft.cancel();state.cap_drag=Some(CapGesture{revision,key:previous_key.clone(),face:cap.face,handle,start:value.clone(),delta,origin});cap_uses_pointer=true;
                        }
                    }
                    if state.cap_drag.as_ref().is_some_and(|g|g.handle==handle)&&ui.input(|i|i.pointer.primary_released()){
                        let released=ui.input(|i|i.pointer.latest_pos());
                        if let Some(g)=state.cap_drag.take().filter(|g|g.handle==handle&&g.revision==self.session.revision()){
                            let v=apply_cap_drag(&g,released.map_or(Vec2::ZERO,|p|p-g.origin));
                            if v!=g.start{
                                // A completed exact final sample can have arrived since
                                // the last UI paint. Reuse it without another
                                // full graph synchronization on pointer release.
                                if let Some((value,Ok((d,_))))=state.cap_draft.poll(){state.cap_draft.accepted=Some((value,d));}
                                let outcome=state.cap_draft.accepted.take().filter(|(value,_)|value==&v).map(|(_,d)|Ok(d)).unwrap_or_else(||cap_draft_candidate(&doc,&w.id,&n.id,&v,inset));
                                match outcome{Ok(d)=>{if let Err(e)=self.session.apply(revision,&[Command::ReplaceDocument{document:d}]){self.status=e.to_string();}},Err(e)=>self.status=e}
                                ui.ctx().request_repaint();
                            }
                        }
                        state.cap_draft.cancel();state.key=None;state.texture=None;state.displayed=None;
                        cap_uses_pointer=true;
                    }
                    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("native-cap-handle-test",handle as u8)),hit));
                }
            }
        }
        let mut modifier_uses_pointer=state.modifier_drag.is_some()||inspector_modifier.is_some();
        if state.modifier_drag.as_ref().is_some_and(|g|g.key!=previous_key)||ui.input(|i|!i.focused||i.key_pressed(egui::Key::Escape)){
            if state.modifier_drag.take().is_some(){state.modifier_draft.cancel();state.key=None;}
        }
        let to_native=|p:egui::Pos2|egui::pos2((p.x-cap_rect.min.x)*512./size,(p.y-cap_rect.min.y)*512./size);
        let to_screen=|p:egui::Pos2|cap_rect.min+p.to_vec2()*(size/512.);
        if let Some((_,projection))=state.modifier_projection.as_ref().filter(|(k,_)|self.viewport_3d_controls&&profile_node.is_none()&&k==&previous_key){
            let hit=Rect::from_center_size(to_screen(projection.point),egui::vec2(22.,22.));
            let _=ui.interact(hit,ui.id().with(("native-modifier-handle",&n.id)),egui::Sense::drag()).on_hover_text(projection.value.label());
            if !cap_uses_pointer&&state.modifier_drag.is_none()&&inspector_modifier.is_none(){
                if let Some(origin)=ui.input(|i|i.pointer.press_origin().filter(|p|i.pointer.primary_pressed()&&hit.contains(*p))){
                    state.playback=None;state.modifier_draft.cancel();
                    state.modifier_drag=Some(ModifierGesture{key:previous_key.clone(),projection:projection.clone(),origin:to_native(origin),last:None,total:0.,value:projection.value});
                    modifier_uses_pointer=true;
                }
            }
            #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("native-modifier-handle-test"),hit));
        }
        if let Some(g)=state.modifier_drag.as_mut(){
            if let Some(pos)=ui.input(|i|i.pointer.latest_pos()){
                g.value=g.projection.drag_value(g.origin,to_native(pos),&mut g.last,&mut g.total);
            }
            if ui.input(|i|i.pointer.primary_released()){
                let g=state.modifier_drag.take().unwrap();modifier_uses_pointer=true;
                if g.key.dependency.revision==self.session.revision()&&g.value!=g.projection.value{
                    if let Some((value,Ok((d,_))))=state.modifier_draft.poll(){state.modifier_draft.accepted=Some((value,d));}
                    let outcome=state.modifier_draft.accepted.take().filter(|(v,_)|*v==g.value).and_then(|(_,d)|d).map(Ok).unwrap_or_else(||modifier_candidate(&doc,&w.id,&n.id,g.value,g.key.dependency.time));
                    match outcome{Ok(d)=>if let Err(e)=self.session.apply(revision,&[Command::ReplaceDocument{document:d}]){self.status=e.to_string()},Err(e)=>self.status=e}
                    ui.ctx().request_repaint();
                }
                state.modifier_draft.cancel();state.key=None;
            }
        }
        if !cap_uses_pointer&&!modifier_uses_pointer&&state.orbit.interact(ui,chrome.content){ui.ctx().request_repaint();}
        if !dependency.sources.is_empty(){ui.ctx().request_repaint_after(Duration::from_millis(500));}
        let mut key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};
        if state.modifier_release_hold.as_ref().is_some_and(|(held,_)|held!=&key){state.modifier_release_hold=None;}
        if self.gpu_device_lost.is_some(){state.cancel();state.outputs.clear();state.cap_outputs.clear();state.modifier_outputs.clear();state.texture=None;state.displayed=None;state.profile_held_draft=false;state.profile_held_key=None;}
        // The live edit runs exactly one real native worker at a time.
        // Accept completed intermediate samples during a continuous drag
        // rather than cancelling every pointer event; then render latest.
        let requested_modifier=inspector_modifier.as_ref().map(|d|(d.value,d.base))
            .or_else(||state.modifier_drag.as_ref().map(|g|(g.value,g.projection.value)));
        if let Some((profile_id,value))=profile_edit.as_ref(){
            if self.gpu_device_lost.is_none(){
                if state.profile_draft_key.as_ref()!=Some(&key){
                    state.profile_draft.cancel();state.profile_draft_key=Some(key.clone());state.error=None;
                    state.cancel_normal_for_profile();
                }
                if let Some((done,result))=state.profile_draft.poll(){
                    match result{
                        Ok(((),(image,())))=>match self.present_node_canvas_gpu_preview(image){
                            Ok(id)=>{state.texture=Some(id);state.displayed=None;state.profile_held_draft=true;state.profile_held_key=Some(key.clone());state.profile_draft.texture=Some(id);state.profile_draft.accepted=Some((done,()));state.profile_draft.error=None;}
                            Err(e)=>state.profile_draft.error=Some(e),
                        },
                        Err(e)=>state.profile_draft.error=Some(e),
                    }
                }
                // Fast intrinsic refusal can be labeled immediately. Actual
                // downstream native geometry is evaluated by the bounded worker.
                if value.check().is_ok()&&state.profile_draft.pending.is_none()&&state.profile_draft.submitted.as_ref()!=Some(value){
                    let (tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));
                    state.profile_draft.pending=Some(DraftPending{receiver:rx,cancel:cancel.clone()});state.profile_draft.submitted=Some(value.clone());state.profile_draft.error=None;
                    let doc=doc.clone();let w=w.clone();let dep=dependency.clone();let orbit=state.orbit;let bases=state.bases.clone();
                    let profile=profile_id.clone();let value=value.clone();let ctx=ui.ctx().clone();let preview_jobs=self.render_epochs.clone();
                    std::thread::spawn(move||{
                        let cancelled=||cancel.load(Ordering::Acquire);
                        let result=if let Some(_permit)=preview_jobs.acquire_preview_job(&cancelled){
                            native_geometry_draft_work(&doc,&w,&dep,&bases,orbit,||profile_draft_candidate(&doc,&w.id,&profile,&value),&cancelled,|scene,t|{
                                render_node_canvas_preview_frame(scene,t,2,[512,512],&cancelled).map(|(image,_)|(image,()))
                            }).map(|(_,image)|((),image))
                        }else{Err("Profile draft superseded".into())};
                        let _=tx.send((value,result));ctx.request_repaint();
                    });
                }
                if state.profile_draft.pending.is_some(){ui.ctx().request_repaint_after(Duration::from_millis(16));}
            }
        }else if let Some((value,base_value))=requested_modifier{
            if self.gpu_device_lost.is_none(){
                if let Some((value,result))=state.modifier_draft.poll(){
                    match result{
                        Ok((candidate,(image,projection)))=>match self.present_node_canvas_gpu_preview(image){
                            Ok(id)=>{state.modifier_draft.texture=Some(id);state.modifier_draft.projected=projection;state.modifier_draft.accepted=Some((value,candidate));state.modifier_draft.error=None;}
                            Err(e)=>state.modifier_draft.error=Some(e),
                        },Err(e)=>state.modifier_draft.error=Some(e),
                    }
                }
                if (value!=base_value||state.modifier_draft.submitted.is_some())&&state.modifier_draft.pending.is_none()&&state.modifier_draft.submitted!=Some(value){
                    let (tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));
                    state.modifier_draft.pending=Some(DraftPending{receiver:rx,cancel:cancel.clone()});state.modifier_draft.submitted=Some(value);
                    let doc=doc.clone();let w=w.clone();let dep=dependency.clone();let orbit=state.orbit;let bases=state.bases.clone();
                    let ctx=ui.ctx().clone();let preview_jobs=self.render_epochs.clone();
                    std::thread::spawn(move||{
                        let cancelled=||cancel.load(Ordering::Acquire);
                        let result=if let Some(_permit)=preview_jobs.acquire_preview_job(&cancelled){
                            modifier_draft_work(&doc,&w,&dep,&bases,orbit,value,&cancelled,|scene,t|{
                                let mut n=w.nodes.iter().find(|n|n.id==dep.node).cloned().ok_or("Selected modifier changed")?;
                                value.set(&mut n)?;let projection=geometry_modifier_handles::project(scene,t,&n);
                                render_node_canvas_preview_frame(scene,t,2,[512,512],&cancelled).map(|(image,_)|(image,projection))
                            })
                        }else{Err("Modifier draft superseded".into())};
                        let _=tx.send((value,result));ctx.request_repaint();
                    });
                }
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }else if let Some(g)=state.cap_drag.as_ref(){
            if self.gpu_device_lost.is_none(){
                if let Some((value,result))=state.cap_draft.poll(){
                    match result{
                        Ok((candidate,(image,caps)))=>match self.present_node_canvas_gpu_preview(image){
                            Ok(id)=>{state.cap_draft.texture=Some(id);state.cap_draft.projected=caps;state.cap_draft.accepted=Some((value,candidate));state.cap_draft.error=None;}
                            Err(e)=>state.cap_draft.error=Some(e),
                        },
                        Err(e)=>state.cap_draft.error=Some(e),
                    }
                }
                if let Some(pos)=ui.input(|i|i.pointer.latest_pos()){
                    let value=apply_cap_drag(g,pos-g.origin);
                    let needed=value!=g.start||state.cap_draft.submitted.is_some();
                    if needed&&state.cap_draft.pending.is_none()&&state.cap_draft.submitted.as_ref()!=Some(&value){
                        let (tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));
                        state.cap_draft.pending=Some(CapDraftPending{receiver:rx,cancel:cancel.clone()});
                        state.cap_draft.submitted=Some(value.clone());
                        let doc=doc.clone();let w=w.clone();let dep=dependency.clone();let orbit=state.orbit;let bases=state.bases.clone();
                        let ctx=ui.ctx().clone();let preview_jobs=self.render_epochs.clone();
                        std::thread::spawn(move||{
                            let cancelled=||cancel.load(Ordering::Acquire);
                            let result=if let Some(_permit)=preview_jobs.acquire_preview_job(&cancelled){
                                cap_draft_work(&doc,&w,&dep,&bases,orbit,&value,inset,&cancelled,|scene,t|{
                                    let mut layers=scene.composition().layers.iter().filter(|l|l.visible&&l.source.as_ref().is_some_and(|id|scene.assets.iter().any(|a|a.id==*id&&a.kind=="mesh")));
                                    let caps=match(layers.next(),layers.next()){(Some(layer),None)=>projected_native_caps(scene,&layer.id,t),_=>vec![]};
                                    render_node_canvas_preview_frame(scene,t,2,[512,512],&cancelled).map(|(image,_)|(image,caps))
                                })
                            }else{Err("Cap draft superseded".into())};
                            let _=tx.send((value,result));ctx.request_repaint();
                        });
                    }
                }
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }else if !cap_uses_pointer&&!modifier_uses_pointer{
        // A continuous pointer orbit may outrun the renderer. Let the sole
        // compatible request finish, show its actual pose, then submit latest.
        // Exact graph/time/style invalidation and released-pointer settlement
        // still reject every superseded result; cap hit data only follows exact
        // camera keys.
        let orbit_dragging=!cap_uses_pointer&&state.orbit.dragging();
        if let Some((done,result))=state.poll_progressive_result(&key,orbit_dragging){
            if self.gpu_device_lost.is_none(){match result{
                Ok((output,caps,modifier))=>{
                    state.store_output(done.clone(),output.clone());
                    match self.present_node_canvas_gpu_preview(output){Ok(id)=>{state.texture=Some(id);state.displayed=Some(done.dependency.clone());state.profile_held_draft=false;state.profile_held_key=None;if done==key{state.modifier_release_hold=None;}if done==key{state.accept_caps(done.clone(),caps);state.accept_modifier(done,modifier);}else{state.cap_projection=None;state.cap_drag=None;state.modifier_projection=None;}state.error=None;},Err(e)=>{state.cap_projection=None;state.modifier_projection=None;state.error=Some(e);}}
                },
                Err(e)=>{state.error=Some(e);if profile_node.is_none()&&!state.profile_held_draft{state.texture=None;state.displayed=None;}state.modifier_release_hold=None;state.cap_projection=None;state.cap_drag=None;state.modifier_projection=None;}
            }}
        }
        // Retire the true completed authored frame, then advance current
        // playback to the latest time before scheduling a new orbit request.
        // Live cap/modifier/Inspector drafts own their own held-pointer clock.
        if self.gpu_device_lost.is_none()&&!cap_uses_pointer&&!modifier_uses_pointer&&inspector_modifier.is_none()&&state.advance_completed_playback(clock){
            dependency=state.dependency(&doc,session,revision,w,n,clock.time(state.frame));
            key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};
            state.cap_projection=None;state.cap_drag=None;state.modifier_projection=None;
            ui.ctx().request_repaint();
        }
        // Keep one in-flight job. During a compatible continuous orbit it
        // finishes rather than being starved by incoming pointer events.
        // After release (or an incompatible change), settle the exact key.
        state.cancel_superseded_pose(&key,orbit_dragging);
        if state.pending.is_none()&&state.key.as_ref()!=Some(&key)&&self.gpu_device_lost.is_none(){
            state.key=Some(key.clone());state.error=None;
            if let Some(output)=state.get_output(&key){
                match self.present_node_canvas_gpu_preview(output){Ok(id)=>{state.texture=Some(id);state.displayed=Some(dependency.clone());state.profile_held_draft=false;state.profile_held_key=None;state.modifier_release_hold=None;state.cached_caps(&key);},Err(e)=>{state.cap_projection=None;state.modifier_projection=None;state.error=Some(e);}}
            }else{
                let (tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);
                let cancel=Arc::new(AtomicBool::new(false));state.cancel=Some(cancel.clone());
                let w=w.clone();let orbit=state.orbit;let bases=state.bases.clone();
                let ctx=ui.ctx().clone();let preview_jobs=self.render_epochs.clone();let worker_key=key.clone();
                std::thread::spawn(move||{
                    let cancelled=||cancel.load(Ordering::Acquire);
                    let result=if let Some(_permit)=preview_jobs.acquire_preview_job(&cancelled){
                        if cancelled(){Err("Geometry preview superseded".into())}else{
                            geometry_preview_work(&doc,&w,&dependency,&bases,orbit,&cancelled,|scene,t|{
                                let caps=if w.nodes.iter().find(|n|n.id==dependency.node).is_some_and(|n|matches!(n.kind.as_str(),"extrude_face"|"inset_face")){
                                    // Prepared inspection contains exactly one visible native mesh.
                                    // Refuse ambiguity instead of projecting another object.
                                    let mut layers=scene.composition().layers.iter().filter(|l|l.visible&&l.source.as_ref().is_some_and(|id|scene.assets.iter().any(|a|a.id==*id&&a.kind=="mesh")));
                                    match(layers.next(),layers.next()){(Some(layer),None)=>projected_native_caps(scene,&layer.id,t),_=>vec![]}
                                }else{vec![]};
                                let modifier=w.nodes.iter().find(|n|n.id==dependency.node).and_then(|n|geometry_modifier_handles::project(scene,t,n));
                                render_node_canvas_preview_frame(scene,t,1,[512,512],&cancelled).map(|(image,_)|(image,caps,modifier))
                            })
                        }
                    }else{Err("Geometry preview superseded".into())};
                    let _=tx.send((worker_key,result));ctx.request_repaint();
                });
            }
        }
        if state.pending.is_some(){ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));}
        }
        let area=ui.available_rect_before_wrap().intersect(ui.clip_rect());let painter=ui.painter().with_clip_rect(area);
        let size=area.width().min(area.height()).max(1.);let rect=Rect::from_center_size(area.center(),egui::vec2(size,size));
        painter.rect_filled(area,0.,Color32::from_gray(18));
        paint_transparency_background(&painter,rect,size/512.,view_navigation::backdrop(self.viewer_checker,None));
        if let Some(texture)=state.modifier_draft.texture.or(state.cap_draft.texture).or_else(||state.modifier_release_hold.as_ref().map(|(_,texture)|*texture)).or(state.texture){painter.image(texture,rect,Rect::from_min_max(egui::pos2(0.,0.),egui::pos2(1.,1.)),Color32::WHITE);}
        let projected=if !self.viewport_3d_controls||profile_node.is_some()||state.profile_held_draft{None}else if state.cap_draft.texture.is_some(){Some(&state.cap_draft.projected)}else{state.cap_projection.as_ref().filter(|(k,_)|k==&key).map(|(_,caps)|caps)};
        if let Some(cap)=projected.and_then(|caps|caps.iter().find(|c|Some(c.face)==active)){
            let screen=|p:[f64;2]|rect.min+egui::vec2(p[0]as f32,p[1]as f32)*(size/512.);
            let center=screen(cap.center);painter.circle_filled(center,4.,Color32::WHITE);
            for (point,color,label) in if inset{vec![(cap.scale,Color32::LIGHT_BLUE,"Inset")]}else{vec![(cap.distance,Color32::LIGHT_GREEN,"Distance"),(cap.scale,Color32::LIGHT_BLUE,"Scale"),(cap.roll,Color32::from_rgb(255,181,80),"Roll")]}{
                let p=screen(point);painter.line_segment([center,p],egui::Stroke::new(1.5,color));painter.circle_filled(p,6.,color);painter.text(p+egui::vec2(8.,-7.),egui::Align2::LEFT_BOTTOM,label,egui::FontId::proportional(11.),color);
            }
        }
        let modifier=if !self.viewport_3d_controls||profile_node.is_some()||state.profile_held_draft{None}else if state.modifier_draft.texture.is_some(){state.modifier_draft.projected.as_ref()}else{state.modifier_projection.as_ref().filter(|(k,_)|k==&key).map(|(_,p)|p)};
        if let Some(m)=modifier{
            let screen=|p:egui::Pos2|rect.min+p.to_vec2()*(size/512.);
            let color=match m.value{ModifierValue::Twist(_)=>Color32::from_rgb(255,181,80),ModifierValue::Bevel(_)=>Color32::LIGHT_BLUE};
            if !m.ring.is_empty(){painter.add(egui::Shape::closed_line(m.ring.iter().map(|p|screen(*p)).collect(),egui::Stroke::new(1.5,color)));}
            painter.line_segment([screen(m.center),screen(m.point)],egui::Stroke::new(1.5,color));
            painter.circle_filled(screen(m.point),6.,color);
            let label=match m.value{ModifierValue::Twist(v)=>format!("Twist {v:.1}°"),ModifierValue::Bevel(v)=>format!("Bevel {v:.2}")};
            painter.text(screen(m.point)+egui::vec2(8.,-7.),egui::Align2::LEFT_BOTTOM,label,egui::FontId::proportional(11.),color);
        }
        let profile_notice=if let Some((_,value))=profile_edit.as_ref(){
            if let Err(e)=value.check(){Some(format!("Invalid Curve Profile: {e}"))}
            else if state.profile_draft.submitted.as_ref()==Some(value)&&state.profile_draft.error.is_some(){Some(format!("Invalid downstream geometry: {}",state.profile_draft.error.as_deref().unwrap_or_default()))}
            else if state.profile_draft.accepted.as_ref().is_some_and(|(shown,_)|shown==value){Some("Live native Profile draft · not committed".to_owned())}
            else{Some("Updating Profile preview".to_owned())}
        }else if state.profile_held_draft{Some("Restoring committed Geometry".to_owned())}
        else if profile_node.is_some()&&state.displayed.as_ref().is_some_and(|shown|shown!=&key.dependency){
            Some(if state.error.is_some(){"Invalid downstream Geometry".to_owned()}else{"Updating Profile geometry".to_owned()})
        }else{None};
        if let Some(mut notice)=profile_notice{
            if state.texture.is_some()&&!notice.starts_with("Live native"){notice.push_str(" · showing last valid mesh");}
            painter.text(rect.left_top()+egui::vec2(8.,8.),egui::Align2::LEFT_TOP,notice,egui::FontId::proportional(12.),Color32::LIGHT_YELLOW);
        }
        super::transport::viewer_render_activity(&painter,area,
            (state.pending.is_some() && state.cancel.as_ref().is_some_and(|c|!c.load(Ordering::Acquire)))
            || state.profile_draft.pending.as_ref().is_some_and(|p|!p.cancel.load(Ordering::Acquire))
            || state.modifier_draft.pending.as_ref().is_some_and(|p|!p.cancel.load(Ordering::Acquire))
            || state.cap_draft.pending.as_ref().is_some_and(|p|!p.cancel.load(Ordering::Acquire)));
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("profile-derived-view-test"),(state.profile_source.clone(),n.id.clone(),state.profile_held_draft,state.displayed.clone(),state.texture)));
        if let Some(error)=state.modifier_draft.error.as_ref(){ui.label(error);}
        if let Some(error)=state.cap_draft.error.as_ref().or(state.error.as_ref()){ui.label(error);}
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(egui::Id::new("node-geometry-viewer-orbit-rect"),chrome.content));
    }

    pub(super) fn node_canvas_viewer(&mut self, ui: &mut egui::Ui) {
        let session=self.session.session_id();
        let revision=self.session.revision();
        let shared=self.session.shared_document();
        if self.authoring.nodes.workflows.session != session {
            self.authoring.nodes.workflows.canvas_state.cancel_for_route_exit();
            self.authoring.nodes.workflows = State {
                session,
                ..Default::default()
            };
        }
        let mut state = std::mem::take(&mut self.authoring.nodes.workflows.canvas_state);
        let book = match state
            .workflow_book_cache
            .get_or_load((session, revision), || {
                wf::read(&shared).map_err(|error| error.to_string())
            }) {
            Ok(book) => book,
            Err(_) => {
                ui.label("Cannot read workflows");
                self.authoring.nodes.workflows.canvas_state = state;
                return;
            }
        };
        let mut book = std::borrow::Cow::Borrowed(book.as_ref());
        let active = self.authoring.nodes.workflows.active.clone();
        let wi = book
            .workflows
            .iter()
            .position(|w| w.id == active)
            .unwrap_or(0);
        self.authoring.nodes.workflows.active = book.workflows[wi].id.clone();
        if self.ramp_pick_viewer.is_none(){
            let graph=&book.workflows[wi];
            let selected=self.authoring.nodes.workflows.selected.as_deref();
            let profile_route=selected_profile_geometry_targets(graph,selected);
            let mut profile_source=None;
            let target=if let Some((profile,targets))=profile_route{
                profile_source=Some(profile.id.as_str());
                if targets.len()==1{state.profile_view_choice=None;targets.first().copied()}
                else{
                    let mut chosen=state.profile_view_choice.as_ref().filter(|(s,w,p,n)|*s==session&&w==&graph.id&&p==&profile.id&&targets.iter().any(|t|&t.id==n)).map(|(_,_,_,n)|n.clone());
                    if targets.is_empty(){ui.label("Connect this Curve Profile to a native Geometry operation to inspect its mesh.");}
                    else{
                        ui.label("This Profile feeds several Geometry branches. Choose a preview; the Profile Inspector stays selected.");
                        egui::ComboBox::from_id_salt(("profile-geometry-preview",session,&graph.id,&profile.id)).selected_text(chosen.as_ref().and_then(|id|targets.iter().find(|n|&n.id==id).map(|n|n.name.as_str())).unwrap_or("Choose geometry…")).show_ui(ui,|ui|{
                            for n in &targets{ui.selectable_value(&mut chosen,Some(n.id.clone()),format!("{} · {}",n.name,n.id));}
                        });
                    }
                    state.profile_view_choice=chosen.as_ref().map(|n|(session,graph.id.clone(),profile.id.clone(),n.clone()));
                    chosen.as_ref().and_then(|id|targets.into_iter().find(|n|&n.id==id))
                }
            }else{state.profile_view_choice=None;selected_geometry_node(graph,selected)};
            if let Some(node)=target{
                state.cancel_pending();
                state.source_drag=None;state.drag=None;state.marquee=None;
                state.playback=None;
                self.playback_metrics.sync(None);
                state.geometry_inspection.set_profile_source(profile_source);
                self.geometry_node_viewer(ui,shared,session,revision,graph,node,&mut state.geometry_inspection);
                self.authoring.nodes.workflows.canvas_state=state;
                return;
            }else if profile_source.is_some(){
                state.cancel_pending();state.geometry_inspection.cancel();state.geometry_inspection.scope("");
                state.geometry_inspection.set_profile_source(None);
                self.authoring.nodes.workflows.canvas_state=state;
                return;
            }
        }
        state.geometry_inspection.cancel();
        state.geometry_inspection.scope("");
        state.geometry_inspection.set_profile_source(None);state.profile_view_choice=None;
        let snap=self.session.snapshot();

        if !aetherflow_headless::modeling_nodes::linked_workflow(&snap.document,&book.workflows[wi].id) && !node_output_preview::material_provider(&snap.document,&book.workflows[wi].id) && !book.workflows[wi]
            .nodes
            .iter()
            .any(|node| node.kind == "image_output")
            && book.workflows[wi].nodes.len() < wf::MAX_WORKFLOW_NODES
        {
            let mut normalized = book.as_ref().clone();
            ensure_viewer(&mut normalized.workflows[wi]);
            self.save_workflows(&normalized);
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        if state.workflow != book.workflows[wi].id {
            state.cancel_pending();
            let workflow_book_cache = std::mem::take(&mut state.workflow_book_cache);
            let geometry_inspection=std::mem::take(&mut state.geometry_inspection);
            state = CanvasState {
                workflow: book.workflows[wi].id.clone(),
                playback: state.workflow.is_empty().then_some(state.playback).flatten(),
                workflow_book_cache,geometry_inspection,
                ..Default::default()
            };
        }
        let primary = self.authoring.nodes.workflows.selected.clone();
        if state.primary_seen != primary {
            state.selected.clear();
            if let Some(id) = &primary {
                state.selected.insert(id.clone());
            }
            state.primary_seen = primary;
        }
        state.selected.retain(|id| {
            book.workflows[wi]
                .nodes
                .iter()
                .any(|n| &n.id == id && (n.kind == "object" || n.kind == "composition"))
        });
        if state.zoom <= 0. {
            state.zoom = 1.;
        }
        if state
            .drag
            .as_ref()
            .is_some_and(|d| d.revision != snap.revision)
        {
            state.drag = None;
        }
        if state
            .marquee
            .as_ref()
            .is_some_and(|d| d.revision != snap.revision)
        {
            state.marquee = None;
        }
        if let Some((start, first)) = state.playback {
            self.authoring.nodes.workflows.preview_frame = (first
                + (start.elapsed().as_secs_f64() * book.workflows[wi].fps as f64) as i64)
                % book.workflows[wi].frames as i64;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        if let Some(d) = &state.drag {
            book = std::borrow::Cow::Owned(d.book.clone());
        }
        let w = &book.workflows[wi];
        let workflow_scope = format!(
            "node-viewer:{}:{}",
            w.id,
            self.authoring
                .nodes
                .workflows
                .selected
                .as_deref()
                .unwrap_or("output")
        );
        let selected_comp = self
            .authoring
            .nodes
            .workflows
            .selected
            .as_deref()
            .and_then(|id| w.nodes.iter().find(|node| node.id == id))
            .filter(|node| node.kind == "composition")
            .map(|node| node.id.clone());
        let source_comp=selected_comp.as_deref().and_then(|id|w.nodes.iter().find(|node|node.id==id)).and_then(|node|node.item.as_deref());
        let display_background=view_navigation::source_background(&snap.document,source_comp);
        let node_trace_spec = if self.playback_metrics.enabled() && !self.authoring.views.enabled {
            state
                .playback
                .map(|(started, initial_frame)| playback_metrics::PlaybackSpec {
                    route: playback_metrics::ViewerRoute::NodeCanvas,
                    viewer_target: format!(
                        "{}:{}",
                        book.workflows[wi].id,
                        selected_comp.as_deref().unwrap_or("graph-output")
                    ),
                    session: snap.session_id,
                    revision: snap.revision,
                    width: book.workflows[wi].width,
                    height: book.workflows[wi].height,
                    fps_num: book.workflows[wi].fps,
                    fps_den: 1,
                    divisor: preview::divisor(self.ux.prefs.preview_divisor),
                    range_first: 0,
                    range_last: book.workflows[wi].frames.saturating_sub(1) as i64,
                    initial_frame,
                    cached_frames_at_start: state.cache.frame_count(),
                    started,
                })
        } else {
            None
        };
        let node_trace_active = node_trace_spec.is_some();
        self.playback_metrics.sync(node_trace_spec);
        let scene = format!(
            "{}:{}:{}:{}:{}:{}",
            snap.session_id,
            snap.revision,
            self.preview_cache.generation,
            self.ux.prefs.preview_divisor,
            selected_comp.as_deref().unwrap_or("graph-output"),
            w.id
        );
        state.cache_scope(&scene);
        ui.horizontal(|ui| {
            let preview_name = selected_comp
                .as_deref()
                .and_then(|id| w.nodes.iter().find(|node| node.id == id))
                .map(|node| format!("{} · Composition", node.name))
                .unwrap_or_else(|| book.workflows[wi].name.clone());
            ui.label(preview_name);
            ui.small(format!("{} cached", state.cache.frame_count()))
                .on_hover_text(
                    "Visited-frame cache · 256 MiB limit · cleared by Purge Entire Cache",
                );
        });
        let chrome = super::transport::viewer_chrome(ui);
        let mut clock = super::transport::chrome_cell(ui, "node-clock", chrome.clock, false);
        super::transport::viewer_clock(&mut clock, self.authoring.nodes.workflows.preview_frame, w.fps as f64);
        let mut range = super::transport::chrome_cell(ui, "node-range", chrome.range, true);
        super::transport::viewer_range(&mut range,0,w.frames.saturating_sub(1) as i64,w.fps as f64);
        let mut left = super::transport::chrome_cell(ui, "node-tools", chrome.left, false);
        super::transport::inline_viewer_tools(&mut left, |ui| {
            view_navigation::backdrop_button(ui,&mut self.viewer_checker,display_background);
            self.composition_viewer_options(ui, Some((&mut state.zoom, &mut state.pan)), Some(&workflow_scope));
            if selected_comp.is_some() {
                self.node_source_layer_bounds_button(ui);
            }
        });
        let mut right = super::transport::chrome_cell(ui, "node-playback", chrome.right, false);
                    let playing = state.playback.is_some();
                    if let Some(action) = super::transport::viewer_playback_buttons(
                        &mut right, playing, if playing { "Pause graph preview" } else { "Play graph preview (Space)" },
                    ) {
                        let frame = &mut self.authoring.nodes.workflows.preview_frame;
                        let last = w.frames.saturating_sub(1) as i64;
                        if action == 2 && !playing {
                            if *frame >= last { *frame = 0; }
                            state.playback = Some((std::time::Instant::now(), *frame));
                        } else {
                            state.playback = None;
                            *frame = match action {
                                0 => 0,
                                1 => (*frame - 1).max(0),
                                3 => (*frame + 1).min(last),
                                4 => last,
                                _ => *frame,
                            };
                        }
                    }

        let mut ruler = super::transport::chrome_cell(ui, "node-ruler", chrome.ruler, false);
        if alpha::scrub_strip_with_range(
            &mut ruler, &mut self.authoring.nodes.workflows.preview_frame,
            w.frames.saturating_sub(1) as i64, w.fps as f64, false, false, &state.cache.cached_frames(), None,
        ) { state.playback = None; }
        ui.shrink_clip_rect(chrome.content);
        // Preview a selected Composition Input directly, without adding a persistent
        // output node or modifying the saved workflow. Other selections show the graph's
        // normal Viewer output as before.
        let Some(output_id) = preview_output_id(w, selected_comp.as_deref()) else {
            ui.label("Viewer output is missing");
            state.texture = None;
            state.requested.clear();
            self.playback_metrics.sync(None);
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        };
        let drag_state = state
            .drag
            .as_ref()
            .map(|_| serde_json::to_string(w).unwrap_or_default())
            .unwrap_or_default();
        let build_key = format!(
            "{}:{}:{}:{}:{}:{}",
            snap.session_id,
            snap.revision,
            w.id,
            selected_comp.as_deref().unwrap_or("graph-output"),
            output_id,
            drag_state
        );
        let built = state.preview_build_cache.get_or_build(build_key, || {
            let (preview_workflow, built_output) = preview_output(w, selected_comp.as_deref())
                .ok_or_else(|| "Viewer output is missing".to_owned())?;
            if built_output != output_id {
                return Err("Viewer output changed while preparing the preview".into());
            }
            let (document, _) = wf::build_preview(&snap.document, &preview_workflow, &output_id)
                .map_err(|error| error.to_string())?;
            Ok(PreviewBuild {
                workflow: preview_workflow,
                document,
            })
        });
        let built = match built {
            Ok(built) => built,
            Err(error) => {
                ui.label(error);
                state.texture = None;
                state.requested.clear();
                self.playback_metrics.sync(None);
                self.authoring.nodes.workflows.canvas_state = state;
                return;
            }
        };
        if self.authoring.views.enabled && self.ramp_pick_viewer.is_none() {
            let ctx = ui.ctx().clone();
            self.four_views(ui, &ctx, &built.document);
            self.playback_metrics.sync(None);
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        let frame = self
            .authoring
            .nodes
            .workflows
            .preview_frame
            .clamp(0, w.frames as i64 - 1);
        let available = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let viewport = rulers::content(available, self.authoring.guides.rulers);
        let divisor = preview::divisor(self.ux.prefs.preview_divisor).max(1);
        let frame_extent = [w.width.div_ceil(divisor), w.height.div_ceil(divisor)];
        let display_extent = preview::display_extent(
            frame_extent,
            [w.width, w.height],
            [viewport.width(), viewport.height()],
            state.zoom,
            ui.ctx().pixels_per_point(),
            divisor,
        );
        if state.display_extent != display_extent {
            state.cache.clear_frames();
            state.displayed_frame = None;
            state.requested.clear();
            state.display_extent = display_extent;
        }
        let key = format!(
            "{}:{}:{}:{}:{}:{}:{}x{}",
            snap.session_id,
            snap.revision,
            frame,
            self.ux.prefs.preview_divisor,
            selected_comp.as_deref().unwrap_or("graph-output"),
            drag_state,
            display_extent[0],
            display_extent[1],
        );
        let work_scope = format!(
            "{}:{}:{}:{}:{}:{}:{}x{}",
            snap.session_id,
            snap.revision,
            self.ux.prefs.preview_divisor,
            selected_comp.as_deref().unwrap_or("graph-output"),
            drag_state,
            w.id,
            display_extent[0],
            display_extent[1],
        );

        if let Some(texture) = state.cache.get_gpu(frame) {
            if state.displayed_frame != Some(frame) {
                match self.present_node_canvas_gpu_preview(texture) {
                    Ok(id) => {
                        state.texture = Some(id);
                        state.displayed_frame = Some(frame);
                    }
                    Err(error) => self.status = error,
                }
            }
            if state.displayed_frame == Some(frame) {
                self.playback_metrics.select_texture(
                    frame,
                    Some(frame),
                    playback_metrics::TextureSource::NodeCacheGpu,
                    std::time::Instant::now(),
                );
            }
            state.requested = key.clone();
        }
        if let Some(rx) = &state.pending {
            let received = rx.try_recv();
            if matches!(received, Err(mpsc::TryRecvError::Disconnected)) {
                state.pending = None;
                state.pending_cancel = None;
                self.status = "Node preview worker disconnected".into();
            } else if let Ok((done, result)) = received {
                state.pending = None;
                state.pending_cancel = None;
                if state.pending_scene == scene && state.pending_work_scope == work_scope {
                    match result {
                        Ok(output) => {
                            state.cache.insert_gpu(state.pending_frame, output.clone());
                            ui.ctx().request_repaint();
                            if done == key
                                || (state.playback.is_some()
                                    && state.cache.get_gpu(frame).is_none())
                            {
                                match self.present_node_canvas_gpu_preview(output) {
                                    Ok(id) => {
                                        state.texture = Some(id);
                                        state.displayed_frame = Some(state.pending_frame);
                                        self.playback_metrics.select_texture(
                                            state.pending_frame,
                                            Some(frame),
                                            playback_metrics::TextureSource::NodeFreshGpu,
                                            std::time::Instant::now(),
                                        );
                                    }
                                    Err(error) => {
                                        self.playback_metrics.record_error(
                                            "texture_selection_error",
                                            &error,
                                            std::time::Instant::now(),
                                        );
                                        self.status = error;
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            self.playback_metrics.record_error(
                                playback_metrics::trace_error_code(&e, "node_render_error"),
                                &e,
                                std::time::Instant::now(),
                            );
                            self.status = e;
                        }
                    }
                }
            }
        }
        // During playback, finish and cache a valid same-scene render for its
        // requested frame. Canceling it every display tick repeatedly starts
        // fresh GPU work while the previous renderer is still unwinding.
        let keep_playback_job = state.playback.is_some()
            && state.pending_scene == scene
            && state.pending_work_scope == work_scope;
        if state.pending.is_some() && state.requested != key && !keep_playback_job {
            state.cancel_pending();
        }
        if state.pending.is_none() && state.requested != key {
            state.requested = key.clone();
            state.pending_scene = scene;
            state.pending_work_scope = work_scope;
            state.pending_frame = frame;
            let (tx, rx) = mpsc::sync_channel(1);
            state.pending = Some(rx);
            let cancel = Arc::new(AtomicBool::new(false));
            state.pending_cancel = Some(cancel.clone());
            let render_doc = Arc::new(built.document.clone());
            let ctx = ui.ctx().clone();
            let preview_jobs = self.render_epochs.clone();
            let quality = preview::divisor(self.ux.prefs.preview_divisor);
            std::thread::spawn(move || {
                let is_cancelled = || cancel.load(Ordering::Acquire);
                let Some(_preview_permit) = preview_jobs.acquire_preview_job(&is_cancelled) else {
                    let _ = tx.send((key, Err("preview render superseded".into())));
                    ctx.request_repaint();
                    return;
                };
                let result = if is_cancelled() {
                    Err("preview render superseded".into())
                } else {
                    evaluate::frame_time(render_doc.composition(), frame)
                        .map_err(|e| e.to_string())
                        .and_then(|time| {
                            render_node_canvas_preview_frame(
                                &render_doc,
                                time,
                                quality.max(1),
                                display_extent,
                                &is_cancelled,
                            )
                        })
                        .map(|(output, report)| {
                            if std::env::var_os("AFS_PREVIEW_GPU_TIMESTAMPS").is_some() {
                                eprintln!("preview profile: {}", report.status);
                            }
                            output
                        })
                        .map_err(|e| e.to_string())
                };
                let _ = tx.send((key, result));
                ctx.request_repaint();
            });
        }
        if state.pending.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        let (area, response) = ui.allocate_exact_size(
            ui.available_rect_before_wrap().intersect(ui.clip_rect()).size().max(egui::vec2(1., 1.)),
            egui::Sense::click_and_drag(),
        );
        let painter = ui.painter().with_clip_rect(area);
        let viewport = rulers::content(area, self.authoring.guides.rulers);
        let temporary_hand=view_navigation::space_hand_canvas(ui,viewport,"node-canvas-output",view_navigation::HandTap::Node);
        state.pan+=temporary_hand.delta;
        if response.hovered() && !temporary_hand.busy {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            state.zoom = (state.zoom * (scroll * 0.002).exp()).clamp(0.1, 8.);
        }
        let hand = ui.input(|i| i.pointer.middle_down() || (i.modifiers.alt && i.key_down(egui::Key::Space)));
        if !temporary_hand.busy && (response.dragged_by(egui::PointerButton::Middle) || (response.dragged() && hand)) {
            state.pan += ui.input(|i| i.pointer.delta());
        }
        let scale = (viewport.width() / w.width as f32)
            .min(viewport.height() / w.height as f32)
            .min(1.5)
            * state.zoom;
        let rect = Rect::from_center_size(
            viewport.center() + state.pan,
            egui::vec2(w.width as f32, w.height as f32) * scale,
        );
        painter.rect_filled(area, 0., Color32::from_gray(18));
        paint_transparency_background(&painter,rect,scale,view_navigation::backdrop(self.viewer_checker,display_background));
        if let Some(t) = &state.texture {
            painter.image(
                *t,
                rect,
                Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        self.comp_guides(ui, rect);
        self.paint_user_guides_scoped(ui, &built.document, &workflow_scope, rect.min, scale);
        super::transport::viewer_render_activity(&painter,viewport,
            state.pending.is_some() && state.pending_cancel.as_ref().is_some_and(|c|!c.load(Ordering::Acquire)));
        if temporary_hand.busy {
            self.paint_rulers(ui,area,viewport,rect.min,scale);
            self.authoring.nodes.workflows.canvas_state=state;
            return;
        }
        let point_time = Time::new(frame, i64::from(w.fps));
        if point_time.as_ref().is_ok_and(|time| self.place_ramp_point(ui, &snap.document, Some((&w.id, &output_id)), *time, rect, viewport)) {
            state.playback = None;
            self.paint_rulers(ui, area, viewport, rect.min, scale);
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        let guide_busy = self.ruler_input_scoped(
            ui,
            &built.document,
            rulers::RulerInput {
                scope: &workflow_scope,
                outer: area,
                viewport,
                origin: rect.min,
                scale,
            },
        );
        self.paint_rulers(ui, area, viewport, rect.min, scale);
        if guide_busy {
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        if let Some(node_id) = selected_comp.as_deref() {
            let source = source_node_route(w, node_id);
            let source_ctx = source.and_then(|id| {
                let source = snap.document.compositions.iter().find(|comp| comp.id == id)?;
                let wrapper_id = built.document.extensions.get("org.aetherflow.node-instances.v1")?
                    .get(node_id)?.as_str()?;
                let wrapper = built.document.composition().layers.iter()
                    .find(|layer| layer.id == wrapper_id && layer.source.as_deref() == Some(id))?;
                let time = point_time.ok()?;
                if !evaluate::layer_enabled(wrapper, time) { return None; }
                let source_time = evaluate::source_time(wrapper, time).ok()?;
                if source_time.compare(source.duration).is_ge() { return None; }
                Some((id, source_time, parenting::world(&built.document, wrapper, time).ok()?))
            });
            if let Some((id, time, wrapper)) = source_ctx {
                let route = SourceLayerRoute { session: snap.session_id, revision: snap.revision, workflow: w.id.clone(),
                    node: node_id.to_owned(), composition: id.to_owned(), time };
                let exact = state.displayed_frame == Some(frame) && state.texture.is_some();
                let can_edit = exact && !hand && state.playback.is_none();
                self.edit_node_source_layers(ui, &response, &snap.document, &mut state, route,
                    wrapper, rect, viewport, scale, can_edit);
            } else {
                state.source_drag = None;
                let reason = if source.is_none() {
                    "Layer edit unavailable · Choose a direct Composition Input"
                } else {
                    "Layer edit unavailable · Go to a frame inside the source composition"
                };
                painter.text(viewport.left_top() + egui::vec2(12., 12.), egui::Align2::LEFT_TOP,
                    reason, egui::FontId::proportional(13.), Color32::WHITE);
            }
            self.authoring.nodes.workflows.canvas_state = state;
            return;
        }
        state.source_drag = None;
        let preview_workflow = &built.workflow;
        let built_document = &built.document;
        let map = built_document
            .extensions
            .get("org.aetherflow.node-instances.v1")
            .and_then(|v| v.as_object());
        let mut hit = None;
        let mut visible_bounds = vec![];
        let picking = response.interact_pointer_pos().map(|p| {
            if response.drag_started_by(egui::PointerButton::Primary) {
                p - response.drag_delta()
            } else {
                p
            }
        });
        let mut order = vec![];
        if let Some(viewer) = preview_workflow
            .nodes
            .iter()
            .find(|node| node.id == output_id)
        {
            canvas_source_order(
                preview_workflow,
                &viewer.id,
                &mut order,
                0,
                frame,
                &mut Default::default(),
            );
        }
        for n in order
            .iter()
            .rev()
            .filter_map(|id| preview_workflow.nodes.iter().find(|n| &n.id == id))
        {
            let layer = map
                .and_then(|m| m.get(&n.id))
                .and_then(|v| v.as_str())
                .and_then(|id| {
                    built_document
                        .composition()
                        .layers
                        .iter()
                        .find(|l| l.id == id)
                });
            let Some(l) = layer else { continue };
            let world = |p| {
                let p = evaluate::world(p, l.position, &l.transform);
                rect.min + egui::vec2(p[0] as f32, p[1] as f32) * scale
            };
            let corners = [[0., 0.], [l.size[0], 0.], l.size, [0., l.size[1]]].map(world);
            let bounds = Rect::from_points(&corners);
            visible_bounds.push((n.id.clone(), bounds.intersect(viewport)));
            let pivot = world(l.transform.anchor);
            let selected = state.selected.contains(&n.id);
            let handles = selected && state.selected.len() == 1;
            let rotate = (corners[0] + (corners[1] - corners[0]) * 0.5) - egui::vec2(0., 18.);
            if selected {
                for i in 0..4 {
                    painter.line_segment(
                        [corners[i], corners[(i + 1) % 4]],
                        egui::Stroke::new(1., Color32::LIGHT_BLUE),
                    );
                }
                if handles {
                    painter.circle_stroke(pivot, 5., egui::Stroke::new(1., Color32::YELLOW));
                    painter.circle_filled(corners[2], 4., Color32::LIGHT_BLUE);
                    painter.circle_stroke(rotate, 4., egui::Stroke::new(1., Color32::LIGHT_BLUE));
                }
            }
            if hit.is_none() {
                if let Some(p) = picking {
                    if handles && p.distance(pivot) < 9. {
                        hit = Some((n, 3, pivot));
                    } else if handles && p.distance(corners[2]) < 9. {
                        hit = Some((n, 1, pivot));
                    } else if handles && p.distance(rotate) < 9. {
                        hit = Some((n, 2, pivot));
                    } else if bounds.contains(p) {
                        hit = Some((n, 0, pivot));
                    }
                }
            }
        }
        if response.hovered()
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A))
        {
            state.selected = visible_bounds
                .iter()
                .filter(|(_, r)| r.is_positive())
                .map(|(id, _)| id.clone())
                .collect();
            self.authoring.nodes.workflows.selected = order
                .iter()
                .rev()
                .find(|id| state.selected.contains(*id))
                .cloned();
        }
        if !hand && response.clicked() {
            let additive = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            if let Some((n, _, _)) = &hit {
                if additive {
                    if !state.selected.insert(n.id.clone()) {
                        state.selected.remove(&n.id);
                    }
                } else {
                    state.selected.clear();
                    state.selected.insert(n.id.clone());
                }
                self.authoring.nodes.workflows.selected = if state.selected.contains(&n.id) {
                    Some(n.id.clone())
                } else {
                    state.selected.iter().next_back().cloned()
                };
            } else if !additive {
                state.selected.clear();
                self.authoring.nodes.workflows.selected = None;
            }
        }
        if !hand && response.drag_started_by(egui::PointerButton::Primary) {
            if let Some((n, mode, pivot)) = hit {
                if !state.selected.contains(&n.id) {
                    state.selected.clear();
                    state.selected.insert(n.id.clone());
                }
                self.authoring.nodes.workflows.selected = Some(n.id.clone());
                let members = w
                    .nodes
                    .iter()
                    .filter(|n| state.selected.contains(&n.id))
                    .map(|n| (n.id.clone(), n.instance.clone()))
                    .collect();
                state.drag = Some(CanvasDrag {
                    revision: snap.revision,
                    book: book.as_ref().clone(),
                    node: n.id.clone(),
                    origin: response.interact_pointer_pos().unwrap() - response.drag_delta(),
                    initial: n.instance.clone(),
                    pivot,
                    mode,
                    members,
                });
            } else {
                let modifiers = ui.input(|i| i.modifiers);
                state.marquee = Some(CanvasMarquee {
                    revision: snap.revision,
                    origin: response.interact_pointer_pos().unwrap() - response.drag_delta(),
                    initial: state.selected.clone(),
                    primary: self.authoring.nodes.workflows.selected.clone(),
                    additive: modifiers.shift || modifiers.command,
                    subtract: modifiers.alt,
                });
            }
        }
        if let Some(m) = &state.marquee {
            if let Some(p) = response.interact_pointer_pos() {
                let bounds = Rect::from_two_pos(m.origin, p).intersect(area);
                state.selected = if m.additive || m.subtract {
                    m.initial.clone()
                } else {
                    Default::default()
                };
                for (id, r) in &visible_bounds {
                    if r.is_positive() && bounds.intersects(*r) {
                        if m.subtract {
                            state.selected.remove(id);
                        } else {
                            state.selected.insert(id.clone());
                        }
                    }
                }
                self.authoring.nodes.workflows.selected = order
                    .iter()
                    .rev()
                    .find(|id| state.selected.contains(*id))
                    .cloned();
                painter.rect_filled(
                    bounds,
                    0.,
                    Color32::from_rgba_unmultiplied(100, 180, 240, 25),
                );
                painter.rect_stroke(
                    bounds,
                    0.,
                    egui::Stroke::new(1., Color32::LIGHT_BLUE),
                    egui::StrokeKind::Inside,
                );
                ui.ctx().request_repaint();
            }
        }
        if let Some(d) = &mut state.drag {
            if let Some(p) = response.interact_pointer_pos() {
                let delta = (p - d.origin) / scale;
                let n = d.book.workflows[wi]
                    .nodes
                    .iter_mut()
                    .find(|n| n.id == d.node)
                    .unwrap();
                n.instance = d.initial.clone();
                match d.mode {
                    1 => {
                        let ratio = (p.distance(d.pivot) / d.origin.distance(d.pivot).max(1.))
                            .clamp(0.01, 100.);
                        for a in 0..2 {
                            n.instance.transform.scale[a] =
                                (d.initial.transform.scale[a] * ratio as f64).clamp(0.001, 1000.);
                        }
                    }
                    2 => {
                        let a = p - d.pivot;
                        let b = d.origin - d.pivot;
                        n.instance.transform.rotation +=
                            ((a.y.atan2(a.x) - b.y.atan2(b.x)).to_degrees()) as f64;
                    }
                    3 => {
                        let angle = d.initial.transform.rotation.to_radians();
                        let (sin, cos) = angle.sin_cos();
                        let x = delta.x as f64;
                        let y = delta.y as f64;
                        n.instance.transform.anchor[0] +=
                            (cos * x + sin * y) / d.initial.transform.scale[0];
                        n.instance.transform.anchor[1] +=
                            (-sin * x + cos * y) / d.initial.transform.scale[1];
                        n.instance.offset[0] += x;
                        n.instance.offset[1] += y;
                    }
                    _ => {
                        n.instance.offset[0] += delta.x as f64;
                        n.instance.offset[1] += delta.y as f64;
                    }
                }
                if d.mode == 0 {
                    for (id, initial) in &d.members {
                        if let Some(n) = d.book.workflows[wi].nodes.iter_mut().find(|n| &n.id == id)
                        {
                            n.instance = initial.clone();
                            n.instance.offset[0] += delta.x as f64;
                            n.instance.offset[1] += delta.y as f64;
                        }
                    }
                }
            }
            ui.ctx().request_repaint();
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.drag = None;
            if let Some(m) = state.marquee.take() {
                state.selected = m.initial;
                self.authoring.nodes.workflows.selected = m.primary;
            }
        } else if response.drag_stopped() {
            state.marquee = None;
            if let Some(d) = state.drag.take() {
                if d.revision == self.session.revision() {
                    self.save_workflows(&d.book);
                }
            }
        }
        if node_trace_active {
            self.playback_metrics.observe(
                state.displayed_frame,
                Some(frame),
                state.cache.frame_count(),
                std::time::Instant::now(),
            );
        }
        state.primary_seen = self.authoring.nodes.workflows.selected.clone();
        self.authoring.nodes.workflows.canvas_state = state;
    }
}

fn clone_workflow_nodes(
    workflow: &wf::Workflow,
    originals: &[wf::Node],
    offset: f32,
) -> Vec<wf::Node> {
    let selected: std::collections::BTreeSet<_> =
        originals.iter().map(|node| node.id.clone()).collect();
    let mut reserved: std::collections::BTreeSet<String> =
        workflow.nodes.iter().map(|node| node.id.clone()).collect();
    let mut remap = std::collections::BTreeMap::new();
    for original in originals {
        let mut suffix = 1usize;
        let id = loop {
            let candidate = format!("node-copy-{suffix}");
            if reserved.insert(candidate.clone()) {
                break candidate;
            }
            suffix += 1;
        };
        remap.insert(original.id.clone(), id);
    }
    originals
        .iter()
        .map(|original| {
            let mut copy = original.clone();
            copy.id = remap[&original.id].clone();
            if copy.primitive_source.is_some(){copy.item=Some(aetherflow_headless::primitive_workflow::fresh_id());}
            if copy.curve_profile.is_some(){copy.item=Some(aetherflow_headless::curve_profile_workflow::fresh_id());}
            copy.name = format!("{} copy", original.name);
            copy.position[0] += offset;
            copy.position[1] += offset;
            for link in copy.inputs.iter_mut().flatten() {
                if selected.contains(&link.node) {
                    link.node = remap[&link.node].clone();
                }
            }
            for link in copy.timeline_inputs.iter_mut().flatten() {
                if selected.contains(&link.node) {
                    link.node = remap[&link.node].clone();
                }
            }
            copy
        })
        .collect()
}

#[cfg(test)]
mod canvas_tests {
    use super::{wf, PreviewBuildCache, WorkflowBookCache};

    #[test]
    fn explicit_native_primitive_node_copy_gets_fresh_owned_mesh_not_alias(){
        let mut d=aetherflow_headless::editor::blank();
        let mut w=wf::new_workflow("primitive-copy","Primitive copy");
        w.nodes.push(wf::new_node(&w,"primitive_source"));
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let old=w.nodes[0].item.clone();let n=d.assets.len();
        let copies=super::clone_workflow_nodes(&w,&w.nodes,36.);
        assert_ne!(copies[0].item,old);assert_eq!(copies[0].primitive_source,w.nodes[0].primitive_source);
        w.nodes.extend(copies);wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();
        assert_eq!(d.assets.len(),n+1);d.validate().unwrap();
    }

    #[test]
    fn smart_viewer_follows_editor_focus_or_respects_pinned_source() {
        assert!(!super::smart_viewer_uses_node(
            ux::SmartViewerMode::Auto,
            "Timeline"
        ));
        assert!(super::smart_viewer_uses_node(
            ux::SmartViewerMode::Auto,
            "Node Editor"
        ));
        assert!(!super::smart_viewer_uses_node(
            ux::SmartViewerMode::Timeline,
            "Node Editor"
        ));
        assert!(super::smart_viewer_uses_node(
            ux::SmartViewerMode::NodeEditor,
            "Timeline"
        ));
    }

    #[test]
    fn mograph_follow_focus_and_pinned_node_use_real_composition_clock(){
        let (tx,_)=std::sync::mpsc::sync_channel(1);let (_,rx)=std::sync::mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let mut doc=editor::blank();
        let owner=aetherflow_headless::mograph::create(&mut doc,aetherflow_headless::mograph::Source::Layer("solid-blue".into())).unwrap();
        s.apply(vec![Command::ReplaceDocument{document:doc}]);
        let before=s.session.snapshot();s.frame=12;
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;s.ux.viewer_focus="Node Editor".into();
        assert!(s.smart_viewer_is_node(),"ordinary workflow focus routes to its own Viewer");
        assert!(s.open_mograph_controller(&owner));assert!(!s.smart_viewer_is_node());
        assert!(!s.sync_preview_routes(),"real composition rendering must not be suppressed by graph focus");
        assert_eq!(s.frame,12);assert_eq!(s.session.revision(),before.revision);
        assert_eq!(s.session.snapshot().document,before.document);
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::NodeEditor;assert!(!s.smart_viewer_is_node());
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;assert!(!s.smart_viewer_is_node());
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;s.ux.viewer_focus="Timeline".into();assert!(!s.smart_viewer_is_node());
        // Native composition evaluation actually contains generated instances;
        // no standalone workflow provider was created by this route.
        let evaluated=aetherflow_headless::modifiers::expand(&before.document,s.time()).unwrap();
        assert!(evaluated.composition().layers.len()>before.document.composition().layers.len());
        s.authoring.nodes.workflows.attached_mograph=None;s.ux.viewer_focus="Node Editor".into();assert!(s.smart_viewer_is_node());
    }
    #[test]
    fn actual_node_viewer_created_comp_input_draws_bounds_and_drags_fitted_video() {
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        let source = doc.composition().id.clone();
        doc.composition_mut().width = 1920;
        doc.composition_mut().height = 1080;
        editor::feature(&mut doc, "project-items.v1");
        editor::feature(&mut doc, "media-sources.v1");
        editor::feature(&mut doc, "transform-2d.v1");
        doc.assets.push(aetherflow_headless::document::ProjectItem {
            path_geometry: None, primitive: None, shape: None,
            id: "synthetic-uhd-video".into(), name: "Synthetic UHD".into(), kind: "video".into(),
            size: [3840., 2160.], color_linear: [1.; 4], duration: Some(4.),
            path: Some("/tmp/afs-fixture-missing-not-user-media.mov".into()),
        });
        let layer = &mut doc.composition_mut().layers[0];
        layer.source = Some("synthetic-uhd-video".into());
        layer.position = [0.,0.];
        layer.transform.scale = [0.5,0.5];
        let layer_id = layer.id.clone();
        let mut workflow = wf::new_workflow("live-route", "Viewer");
        let mut input = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut input, &source).unwrap();
        let id = input.id.clone();
        workflow.nodes.push(input);
        let mut output = wf::new_node(&workflow, "image_output");
        output.inputs[0] = Some(wf::Link {node:id.clone(), port:"Layer".into()});
        workflow.nodes.push(output);
        wf::store(&mut doc, &wf::Book {version:1, workflows:vec![workflow]}).unwrap();
        studio.session = Session::new(doc).unwrap();
        studio.authoring.nodes.workflows.session = studio.session.snapshot().session_id;
        studio.authoring.nodes.workflows.selected = Some(id);
        studio.ux.prefs.show_layer_bounds = true;
        studio.ux.viewer_focus = "Node Editor".into();
        assert!(studio.smart_viewer_is_node());
        let ctx = egui::Context::default();
        let draw = |studio: &mut Studio, events| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.,560.))),
                events, ..Default::default()
            }, |ui| studio.node_canvas_viewer(ui));
            out.textures_delta.clear();
            out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Path(p) if p.closed && p.points.len() == 4 => {
                    let rect = Rect::from_points(&p.points);
                    (rect.width() > 200.).then_some(rect)
                }
                _ => None
            })
        };
        let bounds = draw(&mut studio, vec![]).expect("actual Node Viewer emits fitted footage box before picking a layer");
        // Supply an exact synthetic render receipt, not a live decoder/GPU frame.
        let state = &mut studio.authoring.nodes.workflows.canvas_state;
        state.cancel_pending();
        state.displayed_frame = Some(0);
        state.texture = Some(egui::TextureId::User(17));
        let start = bounds.center();
        let end = start + egui::vec2(35.,22.);
        let press = |pos, pressed| egui::Event::PointerButton { pos, pressed,
            button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE };
        draw(&mut studio, vec![egui::Event::PointerMoved(start), press(start,true)]);
        draw(&mut studio, vec![egui::Event::PointerMoved(start+egui::vec2(1.,1.))]);
        draw(&mut studio, vec![egui::Event::PointerMoved(end)]);
        draw(&mut studio, vec![press(end,false)]);
        let moved = studio.session.document().composition().layers.iter().find(|l| l.id == layer_id).unwrap();
        assert!(moved.position[0] > 20. && moved.position[1] > 15., "drag stayed inert: {:?}, status={}", moved.position, studio.status);
    }

    #[test]
    fn node_comp_source_drag_hits_top_layer_and_undoes_only_source_composition() {
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        let mut source = doc.composition().clone();
        source.id = "actual-source".into();
        source.width = 320;
        source.height = 240;
        let mut lower = source.layers[0].clone();
        lower.id = "lower-source".into();
        lower.position = [50., 50.];
        lower.size = [80., 60.];
        lower.transform = Default::default();
        let mut upper = lower.clone();
        upper.id = "upper-source".into();
        let mut hidden = upper.clone();
        hidden.id = "hidden-source".into();
        hidden.visible = false;
        source.layers = vec![lower, upper, hidden];
        source.layer_order = vec!["lower-source".into(), "upper-source".into(), "hidden-source".into()];
        doc.compositions.push(source);
        editor::feature(&mut doc, "composition-instances.v1");
        studio.session = Session::new(doc.clone()).unwrap();
        let mut w = wf::new_workflow("source-workflow", "Source workflow");
        let mut node = wf::new_node(&w, "composition");
        wf::bind(&doc, &mut node, "actual-source").unwrap();
        let node_id = node.id.clone();
        w.nodes.push(node);
        let (preview, output) = preview_output(&w, Some(&node_id)).unwrap();
        let (built, _) = wf::build(&doc, &preview, &output).unwrap();
        let wrapper_id = built.extensions["org.aetherflow.node-instances.v1"][&node_id].as_str().unwrap();
        let layer = built.composition().layers.iter().find(|l| l.id == wrapper_id).unwrap();
        let time = Time::new(0, 1).unwrap();
        let wrapper = parenting::world(&built, layer, time).unwrap();
        let mut state = CanvasState::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000., 780.));
        let image = screen;
        let scale = 0.7_f32;
        let q = parenting::point(wrapper, [70., 68.]);
        let start = image.min + egui::vec2(q[0] as f32, q[1] as f32) * scale;
        let end = start + egui::vec2(28., 14.);
        let draw = |studio: &mut Studio, state: &mut CanvasState, events| {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                let snapshot = studio.session.snapshot();
                let response = ui.allocate_rect(screen, egui::Sense::click_and_drag());
                studio.edit_node_source_layers(ui, &response, &snapshot.document, state,
                    SourceLayerRoute { session: snapshot.session_id, revision: snapshot.revision,
                        workflow: w.id.clone(), node: node_id.clone(), composition: "actual-source".into(), time },
                    wrapper, image, screen, scale, true);
            });
            out.textures_delta.clear();
            out.shapes.iter().filter(|shape| matches!(&shape.shape,
                egui::Shape::Path(path) if path.closed)).count()
        };
        studio.ux.prefs.show_layer_bounds = true;
        assert_eq!(draw(&mut studio, &mut state, vec![]), 2);
        studio.ux.prefs.show_layer_bounds = false;
        assert_eq!(draw(&mut studio, &mut state, vec![]), 0);
        let button = |pos, pressed| egui::Event::PointerButton { pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE };
        draw(&mut studio, &mut state, vec![egui::Event::PointerMoved(start), button(start, true)]);
        draw(&mut studio, &mut state, vec![egui::Event::PointerMoved(end)]);
        assert!(state.source_drag.is_some());
        assert_eq!(studio.session.document(), &doc, "no document edit before release");
        draw(&mut studio, &mut state, vec![button(end, false)]);
        let snapshot = studio.session.snapshot();
        assert_eq!(snapshot.document.composition().id, doc.composition().id);
        assert_eq!(snapshot.document.composition(), doc.composition());
        let source = snapshot.document.compositions.iter().find(|c| c.id == "actual-source").unwrap();
        assert_eq!(state.source_selection.as_ref().unwrap().1, "upper-source");
        assert_eq!(source.layers[0].position, [50., 50.]);
        assert!((source.layers[1].position[0] - 90.).abs() < 0.01);
        assert!((source.layers[1].position[1] - 70.).abs() < 0.01);
        studio.session.undo(snapshot.revision).unwrap();
        assert_eq!(studio.session.document(), &doc);
        w.nodes[0].instance.offset = [3., 4.];
        assert!(source_node_route(&w, &node_id).is_none());
    }

    #[test]
    fn selected_composition_preview_uses_a_temporary_layer_sink_without_mutating_workflow() {
        let mut workflow = wf::new_workflow("viewer-route", "Viewer route");
        let comp = wf::new_node(&workflow, "composition");
        let comp_id = comp.id.clone();
        workflow.nodes.push(comp);
        let viewer = wf::new_node(&workflow, "image_output");
        let viewer_id = viewer.id.clone();
        workflow.nodes.push(viewer);
        let original = workflow.clone();

        let (preview, sink_id) = super::preview_output(&workflow, Some(&comp_id)).unwrap();
        let sink = preview
            .nodes
            .iter()
            .find(|node| node.id == sink_id)
            .unwrap();
        assert_eq!(sink.kind, "image_output");
        assert_eq!(sink.inputs[0].as_ref().unwrap().node, comp_id);
        assert_eq!(sink.inputs[0].as_ref().unwrap().port, "Layer");
        assert_eq!(workflow.nodes.len(), original.nodes.len());
        assert_eq!(workflow.nodes, original.nodes);
        assert_eq!(
            super::preview_output_id(&workflow, Some(&comp_id)),
            Some(sink_id)
        );

        let (_, graph_sink) = super::preview_output(&workflow, None).unwrap();
        assert_eq!(graph_sink, viewer_id);
        assert_eq!(super::preview_output_id(&workflow, None), Some(viewer_id));
    }

    #[test]
    fn selected_composition_route_builds_mask_document_and_reuses_only_matching_scope() {
        use aetherflow_headless::{
            document::{Key, Mask, Shape, Time, Track},
            editor,
        };

        let mut document = editor::blank();
        document.composition_mut().width = 32;
        document.composition_mut().height = 24;
        document.composition_mut().fps = aetherflow_headless::document::Time::new(24, 1).unwrap();
        document.composition_mut().duration =
            aetherflow_headless::document::Time::new(3, 2).unwrap();
        for feature in [
            "shape-masks.v1",
            "bezier-paths.v1",
            "mask-identities.v1",
            "animated-masks.v1",
        ] {
            editor::feature(&mut document, feature);
        }
        let comp_id = document.composition().id.clone();
        let layer = &mut document.composition_mut().layers[0];
        let mask_id = "stable-canvas-route-mask";
        layer.masks.push(Mask {
            id: Some(mask_id.into()),
            name: Some("Canvas route contour".into()),
            shape: Shape {
                kind: "bezier".into(),
                points: vec![
                    [2., 2.],
                    [2., 2.],
                    [2., 2.],
                    [14., 2.],
                    [14., 2.],
                    [14., 2.],
                    [14., 10.],
                    [14., 10.],
                    [14., 10.],
                    [2., 10.],
                    [2., 10.],
                    [2., 10.],
                ],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/opacity"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.25),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.75),
                    tangents: None,
                },
            ],
        });
        document.validate().unwrap();

        let mut workflow = wf::new_workflow("selected-mask-route", "Selected mask route");
        workflow.width = 32;
        workflow.height = 24;
        workflow.fps = 24;
        workflow.frames = 36;
        let mut composition = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut composition, &comp_id).unwrap();
        let composition_id = composition.id.clone();
        workflow.nodes.push(composition);
        let original_nodes = workflow.nodes.clone();
        let (mut state, builds) = (PreviewBuildCache::default(), std::cell::Cell::new(0));
        let build_selected = |state: &mut PreviewBuildCache, revision: u64| {
            state
                .get_or_build(format!("session-19:{revision}:{composition_id}"), || {
                    builds.set(builds.get() + 1);
                    let (preview_workflow, output) =
                        super::preview_output(&workflow, Some(&composition_id)).ok_or_else(
                            || "selected Composition Input was not routable".to_owned(),
                        )?;
                    let (built, _) = wf::build(&document, &preview_workflow, &output)
                        .map_err(|error| error.to_string())?;
                    Ok(super::PreviewBuild {
                        workflow: preview_workflow,
                        document: built,
                    })
                })
                .unwrap()
        };
        let first = build_selected(&mut state, 7);
        let warm = build_selected(&mut state, 7);
        assert!(std::sync::Arc::ptr_eq(&first, &warm));
        assert_eq!(
            builds.get(),
            1,
            "same viewer scope reuses the built Composition Input route"
        );
        assert_eq!(
            workflow.nodes, original_nodes,
            "temporary Viewer routing must not edit the saved graph"
        );
        let mask_layer = first
            .document
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .find(|layer| {
                layer
                    .masks
                    .iter()
                    .any(|mask| mask.id.as_deref() == Some(mask_id))
            })
            .expect("built Composition Input retains its source mask");
        let mask = &mask_layer.masks[0];
        assert_eq!(mask.id.as_deref(), Some(mask_id));
        assert_eq!(mask.name.as_deref(), Some("Canvas route contour"));
        assert!(mask_layer.tracks.iter().any(|track| {
            track.property == format!("mask/{mask_id}/opacity") && track.keys.len() == 2
        }));
        let edited_revision = build_selected(&mut state, 8);
        assert!(!std::sync::Arc::ptr_eq(&first, &edited_revision));
        assert_eq!(
            builds.get(),
            2,
            "document revision invalidates selected preview build"
        );
    }

    #[test]
    #[ignore = "requires a native GPU; compares Studio Timeline and selected Composition Input workers"]
    fn native_timeline_and_selected_composition_preview_workers_match_scope_and_cache() {
        use aetherflow_headless::{
            document::{Key, Mask, Shape, Time, Track},
            editor,
        };

        let mut document = editor::blank();
        document.composition_mut().width = 32;
        document.composition_mut().height = 24;
        document.composition_mut().fps = aetherflow_headless::document::Time::new(24, 1).unwrap();
        document.composition_mut().duration =
            aetherflow_headless::document::Time::new(3, 2).unwrap();
        for feature in [
            "shape-masks.v1",
            "bezier-paths.v1",
            "mask-identities.v1",
            "animated-masks.v1",
        ] {
            editor::feature(&mut document, feature);
        }
        let comp_id = document.composition().id.clone();
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [32.0, 24.0];
        layer.position = [0.0, 0.0];
        let mask_id = "native-route-mask";
        layer.masks.push(Mask {
            id: Some(mask_id.into()),
            name: Some("Native route contour".into()),
            shape: Shape {
                kind: "bezier".into(),
                points: vec![
                    [2., 2.],
                    [2., 2.],
                    [2., 2.],
                    [14., 2.],
                    [14., 2.],
                    [14., 2.],
                    [14., 10.],
                    [14., 10.],
                    [14., 10.],
                    [2., 10.],
                    [2., 10.],
                    [2., 10.],
                ],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/opacity"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.2),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.8),
                    tangents: None,
                },
            ],
        });
        document.validate().unwrap();

        let mut workflow = wf::new_workflow("native-mask-route", "Native mask route");
        workflow.width = 32;
        workflow.height = 24;
        workflow.fps = 24;
        workflow.frames = 36;
        let mut composition = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut composition, &comp_id).unwrap();
        let composition_id = composition.id.clone();
        workflow.nodes.push(composition);
        let (preview_workflow, output) =
            super::preview_output(&workflow, Some(&composition_id)).unwrap();
        let (built, _) = wf::build(&document, &preview_workflow, &output).unwrap();
        assert!(
            built
                .compositions
                .iter()
                .flat_map(|composition| &composition.layers)
                .any(|layer| {
                    layer
                        .masks
                        .iter()
                        .any(|mask| mask.id.as_deref() == Some(mask_id))
                        && layer
                            .tracks
                            .iter()
                            .any(|track| track.property == format!("mask/{mask_id}/opacity"))
                }),
            "selected Composition Input build must retain the authored mask identity and track"
        );

        let time = Time::new(1, 2).unwrap();
        let (timeline_display, timeline_report) =
            crate::render_preview_worker_frame_with_display_extent(
                &document,
                time,
                1,
                [32, 24],
                &|| false,
            )
            .unwrap();
        let (canvas_display, canvas_report) =
            super::render_node_canvas_preview_frame(&built, time, 1, [32, 24], &|| false).unwrap();
        assert_eq!(
            [timeline_display.width(), timeline_display.height()],
            [canvas_display.width(), canvas_display.height()]
        );
        assert_eq!(timeline_report.telemetry.target_extent, [32, 24]);
        assert_eq!(canvas_report.telemetry.target_extent, [32, 24]);

        let mut state = super::CanvasState::default();
        state.cache_scope("native-session:revision-7:composition-input");
        state.cache.insert_gpu(12, canvas_display.clone());
        let warm = state.cache.get_gpu(12).unwrap();
        assert!(std::sync::Arc::ptr_eq(&canvas_display, &warm));
        state.cache_scope("native-session:revision-8:composition-input");
        assert!(
            state.cache.get_gpu(12).is_none(),
            "revision change drops cached Node frames"
        );
        state.cache_scope("new-session:revision-8:composition-input");
        assert!(
            state.cache.cached_frames().is_empty(),
            "session change starts a fresh Node scope"
        );
    }

    #[test]
    #[ignore = "requires a native GPU; exercises active Timeline/Node preview worker handoff"]
    fn native_selected_node_route_cancels_active_timeline_work_and_resumes_on_return() {
        use aetherflow_headless::{
            document::{Key, Mask, Shape, Time, Track},
            editor,
        };
        use std::time::{Duration, Instant};

        let _effect_registry = enable_example_gpu_effects_for_tests();

        struct CancelNodeOnDrop(Option<Arc<std::sync::atomic::AtomicBool>>);
        impl Drop for CancelNodeOnDrop {
            fn drop(&mut self) {
                if let Some(cancel) = self.0.take() {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                }
            }
        }

        let mut document = editor::blank();
        for feature in [
            "shape-masks.v1",
            "bezier-paths.v1",
            "mask-identities.v1",
            "animated-masks.v1",
            "image-effects.v1",
            "color-effects.v1",
            "gpu-large-canvas.v1",
        ] {
            editor::feature(&mut document, feature);
        }
        let composition = document.composition_mut();
        composition.name = "Native dual-view cancellation fixture".into();
        composition.width = 3840;
        composition.height = 2160;
        composition.fps = Time::new(24, 1).unwrap();
        composition.duration = Time::new(3, 2).unwrap();
        let layer = composition.layers.first_mut().unwrap();
        layer.name = "Animated mask source".into();
        layer.size = [3840.0, 2160.0];
        layer.position = [0.0, 0.0];
        let mask_id = "dual-route-mask";
        let points: Vec<_> = [
            [768.0, 475.0],
            [2458.0, 475.0],
            [2458.0, 1642.0],
            [768.0, 1642.0],
        ]
        .into_iter()
        .flat_map(|point| [point, point, point])
        .collect();
        let shape = Shape {
            kind: "bezier".into(),
            points,
        };
        let start_path = aetherflow_headless::mask_animation::path_value(&shape).unwrap();
        let mut end_shape = shape.clone();
        for point in &mut end_shape.points {
            point[0] += 384.0;
        }
        let end_path = aetherflow_headless::mask_animation::path_value(&end_shape).unwrap();
        layer.masks.push(Mask {
            id: Some(mask_id.into()),
            name: Some("Route stress contour".into()),
            shape,
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: -2.0,
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/path"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: start_path,
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: end_path,
                    tangents: None,
                },
            ],
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/opacity"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.35),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.9),
                    tangents: None,
                },
            ],
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/feather"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.0),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(6.0),
                    tangents: None,
                },
            ],
        });
        layer.tracks.push(Track {
            property: format!("mask/{mask_id}/expansion"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(-2.0),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(4.0),
                    tangents: None,
                },
            ],
        });
        let mut blur = aetherflow_headless::effects::default_effect(
            aetherflow_headless::plugin_api::BUILTIN_DIRECTIONAL_BLUR_ID,
        );
        blur.amount = 12.0;
        blur.params.insert("direction".into(), 0.0);
        let mut shadow = aetherflow_headless::effects::default_effect(
            aetherflow_headless::plugin_api::BUILTIN_DROP_SHADOW_ID,
        );
        shadow.amount = 60.0;
        shadow.params.insert("direction".into(), 130.0);
        shadow.params.insert("distance".into(), 18.0);
        shadow.params.insert("softness".into(), 7.0);
        layer.effects = vec![blur, shadow];
        let composition_id = composition.id.clone();

        let mut workflow = wf::new_workflow("dual-route", "Dual Route");
        workflow.width = 3840;
        workflow.height = 2160;
        workflow.fps = 24;
        workflow.frames = 36;
        let mut input = wf::new_node(&workflow, "composition");
        wf::bind(&document, &mut input, &composition_id).unwrap();
        let input_id = input.id.clone();
        workflow.nodes.push(input);
        let mut output = wf::new_node(&workflow, "image_output");
        output.inputs[0] = Some(wf::Link {
            node: input_id.clone(),
            port: "Layer".into(),
        });
        workflow.nodes.push(output);
        wf::store(
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        document.validate().unwrap();
        let (preview_workflow, preview_output) =
            super::preview_output(&workflow, Some(&input_id)).unwrap();
        let (built_preview, _) = wf::build(&document, &preview_workflow, &preview_output).unwrap();
        assert!(
            built_preview
                .compositions
                .iter()
                .flat_map(|composition| &composition.layers)
                .any(|layer| {
                    layer.masks.iter().any(|mask| mask.id.as_deref() == Some(mask_id))
                        && layer.tracks.iter().any(|track| {
                            track.property == format!("mask/{mask_id}/path")
                        })
                        && layer.tracks.iter().any(|track| {
                            track.property == format!("mask/{mask_id}/feather")
                        })
                        && layer.tracks.iter().any(|track| {
                            track.property == format!("mask/{mask_id}/expansion")
                        })
                        && layer.effects.iter().any(|effect| {
                            effect.kind == aetherflow_headless::plugin_api::BUILTIN_DIRECTIONAL_BLUR_ID
                        })
                        && layer.effects.iter().any(|effect| {
                            effect.kind == aetherflow_headless::plugin_api::BUILTIN_DROP_SHADOW_ID
                        })
                }),
            "the selected Composition Input build retains animated mask fields and both native GPU effects"
        );
        aetherflow_headless::plugin_api::reset_cpu_effect_worker_stats();
        aetherflow_headless::render::reset_cpu_pixel_path_counters();

        let context = egui::Context::default();
        let (senders, receiver, epochs) = crate::worker(context.clone());
        let mut studio = Studio::from_parts(senders, receiver, std::env::temp_dir());
        studio.render_epochs = epochs.clone();
        studio.replace_project(document);
        studio.ux.prefs.preview_divisor = 2;
        studio.preview_divisor = 2;
        studio.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::Timeline;
        studio.frame = 12;
        studio
            .preview_cache
            .reset_scope((studio.session.session_id(), studio.session.revision()));
        studio.preview_cache.warming = false;
        let preserved_texture = context.load_texture(
            "dual-route-preserved-timeline-frame",
            egui::ColorImage::new([1, 1], vec![egui::Color32::WHITE]),
            Default::default(),
        );
        studio.preview_cache.insert(5, preserved_texture);
        let preserved_generation = studio.preview_cache.generation;
        let snapshot = studio.session.snapshot();
        let ui_identity = (snapshot.session_id, snapshot.revision);
        let input_size = egui::vec2(1280.0, 760.0);
        let raw_input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, input_size)),
            ..Default::default()
        };
        let gpu = aetherflow_headless::gpu_context::shared().unwrap();
        let baseline = gpu.gpu_resource_usage().unwrap().transient_reservations;

        // First prove this real Studio state would request the uncached Timeline
        // playhead frame before changing viewer routes.
        let mut frame = context.run_ui(raw_input(), |ui| {
            studio.request_render_with_snapshot(ui.ctx(), &snapshot.document, ui_identity);
        });
        frame.textures_delta.clear();
        let active_ticket = epochs.ticket();
        assert_eq!(studio.requested, Some((ui_identity.0, ui_identity.1, 12)));
        assert!(!studio.timeline_route_gate.is_suppressed());

        // Wait for the real 4K-Half Timeline worker to acquire its shared GPU
        // reservation. At frame 12, animated feather/expansion sample 3px/1px.
        // This is a worker-start witness, not a timing sleep.
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut active_reservation = None;
        while Instant::now() < deadline {
            let usage = gpu.gpu_resource_usage().unwrap().transient_reservations;
            if usage.current_bytes > baseline.current_bytes
                || usage.reservation_count > baseline.reservation_count
            {
                active_reservation = Some(usage);
                break;
            }
            assert!(
                epochs.is_work_current(active_ticket),
                "Timeline work became stale before its GPU reservation was observed"
            );
            std::thread::yield_now();
        }
        assert!(
            active_reservation.is_some(),
            "expected active Timeline GPU work before switching viewers; baseline={baseline:?}, final={:?}",
            gpu.gpu_resource_usage().unwrap().transient_reservations
        );

        // Match the production update order: Timeline scheduling runs before
        // the docked Composition panel starts/updates its selected Node preview.
        studio.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::NodeEditor;
        studio.ux.hover_panel = "Composition".into();
        studio.authoring.nodes.workflows.session = ui_identity.0;
        studio.authoring.nodes.workflows.active = workflow.id.clone();
        studio.authoring.nodes.workflows.selected = Some(input_id);
        studio.authoring.nodes.workflows.preview_frame = 12;
        let ticket_before_route = epochs.ticket();
        assert!(studio.sync_preview_routes());
        let mut frame = context.run_ui(raw_input(), |ui| {
            let current = studio.session.snapshot();
            studio.request_render_with_snapshot(
                ui.ctx(),
                &current.document,
                (current.session_id, current.revision),
            );
            studio.node_canvas_viewer(ui);
        });
        frame.textures_delta.clear();
        assert_eq!(studio.authoring.nodes.workflows.preview_frame, 12);
        let mut node_cleanup = CancelNodeOnDrop(
            studio
                .authoring
                .nodes
                .workflows
                .canvas_state
                .pending_cancel
                .clone(),
        );
        assert!(studio.timeline_route_gate.is_suppressed());
        assert!(!epochs.is_work_current(ticket_before_route));
        assert_eq!(studio.requested, None);
        assert_eq!(studio.background_requested, None);
        assert_eq!(studio.preview_cache.generation, preserved_generation);
        assert!(studio.preview_cache.contains(5));

        // The first Node paint publishes its viewer rectangle. Let the shared
        // Timeline scheduler observe that final display extent once before
        // checking that subsequent suppressed ticks keep a stable ticket.
        let current = studio.session.snapshot();
        studio.request_render_with_snapshot(
            &context,
            &current.document,
            (current.session_id, current.revision),
        );
        let suppressed_ticket = epochs.ticket();
        let node_deadline = Instant::now() + Duration::from_secs(60);
        while studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .get_gpu(12)
            .is_none()
            && Instant::now() < node_deadline
        {
            let mut frame = context.run_ui(raw_input(), |ui| {
                let current = studio.session.snapshot();
                studio.request_render_with_snapshot(
                    ui.ctx(),
                    &current.document,
                    (current.session_id, current.revision),
                );
                studio.node_canvas_viewer(ui);
            });
            frame.textures_delta.clear();
            if node_cleanup.0.is_none() {
                node_cleanup.0 = studio
                    .authoring
                    .nodes
                    .workflows
                    .canvas_state
                    .pending_cancel
                    .clone();
            }
            assert_eq!(
                epochs.ticket(),
                suppressed_ticket,
                "suppressed ticks must not churn Timeline epochs"
            );
            assert_eq!(studio.requested, None);
            assert_eq!(studio.background_requested, None);
            std::thread::yield_now();
        }
        let node_state = &studio.authoring.nodes.workflows.canvas_state;
        assert!(
            node_state.cache.get_gpu(12).is_some(),
            "the selected Composition Input worker must finish and cache frame 12; status={}",
            studio.status
        );
        assert!(node_state.pending.is_none());
        assert!(
            studio.status.find("GPU_RESOURCE_BUDGET").is_none(),
            "{}",
            studio.status
        );
        assert!(
            studio.preview_cache.contains(5),
            "viewer handoff preserves completed in-scope Timeline cache"
        );
        assert!(
            studio.shown.is_none(),
            "a late Timeline completion must not become the current shown frame"
        );
        assert!(studio.native_preview_key.is_none());

        // The in-scope Timeline cache above was preserved at Half quality.
        // Now reproduce the reported Node Full/frame-24 route; quality change
        // invalidates the prior cache scope, and the endpoint samples feather
        // 6px / expansion 4px while both native GPU effects remain attached.
        let half_timeline_generation = studio.preview_cache.generation;
        let half_node_generation = studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .generation;
        studio.ux.prefs.preview_divisor = 1;
        studio.authoring.nodes.workflows.preview_frame = 24;
        let full_node_deadline = Instant::now() + Duration::from_secs(60);
        let mut full_quality_ticket = None;
        while studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .get_gpu(24)
            .is_none()
            && Instant::now() < full_node_deadline
        {
            let mut frame = context.run_ui(raw_input(), |ui| {
                let current = studio.session.snapshot();
                studio.request_render_with_snapshot(
                    ui.ctx(),
                    &current.document,
                    (current.session_id, current.revision),
                );
                studio.node_canvas_viewer(ui);
            });
            frame.textures_delta.clear();
            if node_cleanup.0.is_none() {
                node_cleanup.0 = studio
                    .authoring
                    .nodes
                    .workflows
                    .canvas_state
                    .pending_cancel
                    .clone();
            }
            let current_ticket = epochs.ticket();
            if let Some(settled) = full_quality_ticket {
                assert_eq!(current_ticket, settled);
            } else {
                full_quality_ticket = Some(current_ticket);
            }
            assert_eq!(studio.requested, None);
            assert_eq!(studio.background_requested, None);
            std::thread::yield_now();
        }
        let full_node_state = &studio.authoring.nodes.workflows.canvas_state;
        assert!(
            full_node_state.cache.get_gpu(24).is_some(),
            "the selected Composition Input Full preview must finish frame 24; status={}",
            studio.status
        );
        assert!(
            full_node_state.cache.generation > half_node_generation,
            "Node quality change should invalidate its prior Half cache"
        );
        assert!(
            studio.preview_cache.generation > half_timeline_generation,
            "Timeline quality change should invalidate its old Half cache scope"
        );
        assert!(studio.timeline_route_gate.is_suppressed());
        assert_eq!(studio.requested, None);
        assert_eq!(studio.background_requested, None);
        assert!(
            studio.status.find("GPU_RESOURCE_BUDGET").is_none(),
            "{}",
            studio.status
        );
        assert_eq!(
            aetherflow_headless::plugin_api::cpu_effect_worker_stats(),
            Default::default()
        );
        assert_eq!(
            aetherflow_headless::render::cpu_pixel_path_counters(),
            Default::default()
        );

        // Exercise a full Node playback cache at Full quality while advancing
        // the playhead faster than the GPU can finish each requested frame.
        // Frame-only changes must keep a valid same-scene worker alive; the
        // shared admission permit must prevent canceled route workers from
        // overlapping any replacement render.
        studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .clear_frames();
        studio.authoring.nodes.workflows.canvas_state.playback = Some((Instant::now(), 0));
        for frame_id in 0..8 {
            studio.authoring.nodes.workflows.preview_frame = frame_id;
            studio.authoring.nodes.workflows.canvas_state.playback =
                Some((Instant::now(), frame_id));
            let mut frame = context.run_ui(raw_input(), |ui| {
                let current = studio.session.snapshot();
                studio.request_render_with_snapshot(
                    ui.ctx(),
                    &current.document,
                    (current.session_id, current.revision),
                );
                studio.node_canvas_viewer(ui);
            });
            frame.textures_delta.clear();
        }
        for frame_id in 0..36 {
            let deadline = Instant::now() + Duration::from_secs(90);
            while studio
                .authoring
                .nodes
                .workflows
                .canvas_state
                .cache
                .get_gpu(frame_id)
                .is_none()
                && Instant::now() < deadline
            {
                studio.authoring.nodes.workflows.preview_frame = frame_id;
                studio.authoring.nodes.workflows.canvas_state.playback =
                    Some((Instant::now(), frame_id));
                let mut frame = context.run_ui(raw_input(), |ui| {
                    let current = studio.session.snapshot();
                    studio.request_render_with_snapshot(
                        ui.ctx(),
                        &current.document,
                        (current.session_id, current.revision),
                    );
                    studio.node_canvas_viewer(ui);
                });
                frame.textures_delta.clear();
                assert!(
                    studio.status.find("GPU_RESOURCE_BUDGET").is_none(),
                    "Node Full playback frame {frame_id}: {}",
                    studio.status
                );
                std::thread::yield_now();
            }
            assert!(
                studio
                    .authoring
                    .nodes
                    .workflows
                    .canvas_state
                    .cache
                    .get_gpu(frame_id)
                    .is_some(),
                "Node Full playback must cache frame {frame_id}; status={}",
                studio.status
            );
        }
        studio.authoring.nodes.workflows.canvas_state.playback = None;
        assert_eq!(epochs.preview_job_counts(), (0, 1));
        assert!(
            studio
                .authoring
                .nodes
                .workflows
                .canvas_state
                .cache
                .cached_frames()
                .iter()
                .all(|frame_id| (0..36).contains(frame_id)),
            "playback cache must contain only the expected 36-frame range"
        );
        for frame_id in 0..36 {
            assert!(studio
                .authoring
                .nodes
                .workflows
                .canvas_state
                .cache
                .get_gpu(frame_id)
                .is_some());
        }

        // Start a second Node render, then leave while its receiver is still
        // pending. The route exit cancels it and clears its key without losing
        // the completed frame-24 cache entry.
        let frame_24 = studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .get_gpu(24)
            .expect("Full frame 24 remains cached")
            .clone();
        studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .clear_frames();
        studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .insert_gpu(24, frame_24);
        studio.authoring.nodes.workflows.preview_frame = 25;
        let mut frame = context.run_ui(raw_input(), |ui| {
            studio.node_canvas_viewer(ui);
        });
        frame.textures_delta.clear();
        let node_cancel = studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .pending_cancel
            .clone()
            .expect("frame 25 should start a pending Node render");
        node_cleanup.0 = Some(node_cancel.clone());

        // Returning to Timeline re-enables foreground work; use an uncached
        // frame so this proves scheduling resumes instead of hitting the seed.
        studio.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::Timeline;
        studio.frame = 6;
        let current = studio.session.snapshot();
        studio.request_render_with_snapshot(
            &context,
            &current.document,
            (current.session_id, current.revision),
        );
        assert!(node_cancel.load(std::sync::atomic::Ordering::Acquire));
        assert!(studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .pending
            .is_none());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .requested
            .is_empty());
        assert!(studio
            .authoring
            .nodes
            .workflows
            .canvas_state
            .cache
            .get_gpu(24)
            .is_some());
        assert_eq!(studio.requested, Some((ui_identity.0, ui_identity.1, 6)));
        let resume_deadline = Instant::now() + Duration::from_secs(60);
        while !studio.preview_cache.contains(6) && Instant::now() < resume_deadline {
            let current = studio.session.snapshot();
            studio.request_render_with_snapshot(
                &context,
                &current.document,
                (current.session_id, current.revision),
            );
            assert!(!studio.timeline_route_gate.is_suppressed());
            if studio.preview_cache.contains(6) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(
            studio.preview_cache.contains(6),
            "Timeline foreground rendering must resume after leaving Node preview; status={}",
            studio.status
        );
        assert!(
            studio.status.find("GPU_RESOURCE_BUDGET").is_none(),
            "{}",
            studio.status
        );
        assert_eq!(
            aetherflow_headless::plugin_api::cpu_effect_worker_stats(),
            Default::default()
        );
        assert_eq!(
            aetherflow_headless::render::cpu_pixel_path_counters(),
            Default::default()
        );
    }

    #[test]
    fn idle_viewer_inputs_reuse_workflow_parse_and_built_preview() {
        let document = aetherflow_headless::editor::blank();
        let expected_book = wf::read(&document).unwrap();
        let mut book_cache = WorkflowBookCache::default();
        let mut book_reads = 0;
        let first = book_cache
            .get_or_load((17, 4), || {
                book_reads += 1;
                Ok(expected_book.clone())
            })
            .unwrap();
        let second = book_cache
            .get_or_load((17, 4), || {
                book_reads += 1;
                Ok(expected_book.clone())
            })
            .unwrap();
        assert_eq!(book_reads, 1);
        assert_eq!(first, second);
        book_cache
            .get_or_load((17, 5), || {
                book_reads += 1;
                Ok(expected_book.clone())
            })
            .unwrap();
        assert_eq!(book_reads, 2, "a changed revision reloads the book");
        let mut failed_reads = 0;
        let mut failed_cache = WorkflowBookCache::default();
        assert!(failed_cache
            .get_or_load((17, 6), || {
                failed_reads += 1;
                Err("invalid workflow book".into())
            })
            .is_err());
        assert!(failed_cache
            .get_or_load((17, 6), || {
                failed_reads += 1;
                Err("invalid workflow book".into())
            })
            .is_err());
        assert_eq!(failed_reads, 1, "a stable parse failure is cached");

        let mut preview_cache = PreviewBuildCache::default();
        let mut builds = 0;
        let workflow = expected_book.workflows[0].clone();
        let first = preview_cache
            .get_or_build("17:5:workflow:output:drag-a".into(), || {
                builds += 1;
                Ok(super::PreviewBuild {
                    workflow: workflow.clone(),
                    document: document.clone(),
                })
            })
            .unwrap();
        let second = preview_cache
            .get_or_build("17:5:workflow:output:drag-a".into(), || {
                builds += 1;
                Ok(super::PreviewBuild {
                    workflow: workflow.clone(),
                    document: document.clone(),
                })
            })
            .unwrap();
        assert_eq!(builds, 1);
        assert!(std::sync::Arc::ptr_eq(&first, &second));
        preview_cache
            .get_or_build("17:5:workflow:output:drag-b".into(), || {
                builds += 1;
                Ok(super::PreviewBuild {
                    workflow: workflow.clone(),
                    document: document.clone(),
                })
            })
            .unwrap();
        assert_eq!(builds, 2, "a changed drag fingerprint rebuilds preview");
        preview_cache
            .get_or_build("17:6:workflow:output:drag-b".into(), || {
                builds += 1;
                Ok(super::PreviewBuild {
                    workflow: workflow.clone(),
                    document: document.clone(),
                })
            })
            .unwrap();
        assert_eq!(builds, 3, "a changed document revision rebuilds preview");
    }

    #[test]
    fn node_cache_scope_reuses_frames_and_rejects_old_revisions_and_purges() {
        let mut state = super::CanvasState::default();
        let ctx = egui::Context::default();
        state.cache_scope("session1:revision1:purge0:workflow");
        let texture = ctx.load_texture(
            "fixture",
            egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]),
            Default::default(),
        );
        state.cache.insert(4, texture);
        state.requested = "frame4".into();
        state.cache_scope("session1:revision1:purge0:workflow");
        assert!(state.cache.get(4).is_some());
        assert_eq!(state.requested, "frame4");
        assert_eq!(state.cache.bytes, 16);
        let cancel = Arc::new(AtomicBool::new(false));
        state.pending_cancel = Some(cancel.clone());
        let (sender, receiver) = mpsc::sync_channel(1);
        drop(sender);
        state.pending = Some(receiver);
        state.cache_scope("session1:revision2:purge0:workflow");
        assert!(cancel.load(Ordering::Acquire));
        assert!(state.pending.is_none());
        assert!(state.cache.get(4).is_none());
        assert!(state.requested.is_empty());
        let texture = ctx.load_texture(
            "session-change-fixture",
            egui::ColorImage::new([1, 1], vec![egui::Color32::WHITE]),
            Default::default(),
        );
        state.cache.insert(9, texture);
        state.cache_scope("session2:revision2:purge0:workflow");
        assert!(
            state.cache.get(9).is_none(),
            "a new session invalidates old viewer frames"
        );
        let generation = state.cache.generation;
        state.cache_scope("session2:revision2:purge1:workflow");
        assert!(state.cache.generation > generation);
        assert_eq!(state.cache.budget, 256 * 1024 * 1024);
    }

    #[test]
    fn leaving_node_view_cancels_pending_request_preserves_cache_and_allows_return_frame() {
        let mut state = super::CanvasState::default();
        let context = egui::Context::default();
        state.cache_scope("session:revision:node-view");
        state.cache.insert(
            4,
            context.load_texture(
                "node-route-exit-cache",
                egui::ColorImage::new([1, 1], vec![egui::Color32::WHITE]),
                Default::default(),
            ),
        );
        state.selected.insert("selected-composition".into());
        state.displayed_frame = Some(4);
        state.requested = "frame-5-request".into();

        let cancel = Arc::new(AtomicBool::new(false));
        let (_sender, receiver) = mpsc::sync_channel(1);
        state.pending = Some(receiver);
        state.pending_cancel = Some(cancel.clone());

        state.cancel_for_route_exit();

        assert!(cancel.load(Ordering::Acquire));
        assert!(state.pending.is_none());
        assert!(state.pending_cancel.is_none());
        assert!(state.requested.is_empty());
        assert!(state.cache.get(4).is_some());
        assert_eq!(state.displayed_frame, Some(4));
        assert!(state.selected.contains("selected-composition"));
        assert_ne!(state.requested, "frame-5-request");
    }

    use super::*;
    #[test]
    fn workflow_nodes_copy_paste_and_duplicate_remap_only_internal_links_and_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut document = editor::blank();
        let mut workflow = wf::new_workflow("copy", "Copy Test");
        let source = wf::new_node(&workflow, "object");
        workflow.nodes.push(source.clone());
        let mut effect = wf::new_node(&workflow, "effect:blur");
        effect.inputs[0] = Some(wf::Link {
            node: source.id.clone(),
            port: "Image".into(),
        });
        workflow.nodes.push(effect.clone());
        let mut viewer = wf::new_node(&workflow, "image_output");
        viewer.inputs[0] = Some(wf::Link {
            node: effect.id.clone(),
            port: "Image".into(),
        });
        workflow.nodes.push(viewer.clone());
        wf::store(
            &mut document,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        studio.replace_project(document.clone());
        let baseline = studio.session.snapshot().document;
        studio.authoring.nodes.workflows.active = "copy".into();
        studio.authoring.nodes.workflows.selected_nodes =
            [source.id.clone(), effect.id.clone()].into_iter().collect();
        studio.authoring.nodes.workflows.selected = Some(effect.id.clone());
        studio.ux.hover_panel = "Node Editor".into();
        let ctx = egui::Context::default();

        studio.dispatch("copy", &ctx);
        studio.dispatch("paste", &ctx);
        let pasted = studio.session.snapshot().document;
        let pasted_workflow = &wf::read(&pasted).unwrap().workflows[0];
        assert_eq!(pasted_workflow.nodes.len(), 5);
        let selected = &studio.authoring.nodes.workflows.selected_nodes;
        assert_eq!(selected.len(), 2);
        let new_source = pasted_workflow
            .nodes
            .iter()
            .find(|node| selected.contains(&node.id) && node.kind == "object")
            .unwrap();
        let new_effect = pasted_workflow
            .nodes
            .iter()
            .find(|node| selected.contains(&node.id) && node.kind == "effect")
            .unwrap();
        assert_ne!(new_source.id, source.id);
        assert_ne!(new_effect.id, effect.id);
        assert_eq!(new_effect.inputs[0].as_ref().unwrap().node, new_source.id);
        assert_eq!(
            pasted_workflow
                .nodes
                .iter()
                .find(|node| node.id == viewer.id)
                .unwrap()
                .inputs[0]
                .as_ref()
                .unwrap()
                .node,
            effect.id,
            "pasting does not rewire existing downstream nodes"
        );
        assert_eq!(
            new_source.position,
            [source.position[0] + 36., source.position[1] + 36.]
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, baseline);

        studio.authoring.nodes.workflows.selected_nodes =
            [source.id.clone(), effect.id.clone()].into_iter().collect();
        studio.authoring.nodes.workflows.selected = Some(effect.id.clone());
        studio.dispatch("duplicate", &ctx);
        let duplicated = studio.session.snapshot().document;
        assert_eq!(wf::read(&duplicated).unwrap().workflows[0].nodes.len(), 5);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, baseline);

        studio.ux.hover_panel = "Timeline".into();
        studio.ux.selected = ["solid-blue".to_owned()].into_iter().collect();
        studio.dispatch("duplicate", &ctx);
        let timeline_duplicate = studio.session.snapshot().document;
        assert_eq!(timeline_duplicate.composition().layers.len(), 2);
        assert_eq!(
            wf::read(&timeline_duplicate).unwrap().workflows[0]
                .nodes
                .len(),
            3
        );
    }

    #[test]
    fn viewer_multi_selection_moves_local_instances_and_cancels_atomically() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        doc.assets[0].size = [80., 80.];
        let mut w = wf::new_workflow("group", "Group");
        w.width = 400;
        w.height = 300;
        for x in [-80., 80.] {
            let mut n = wf::new_node(&w, "object");
            wf::bind(&doc, &mut n, &doc.assets[0].id).unwrap();
            n.instance.offset = [x, 0.];
            w.nodes.push(n);
        }
        let mut stack = wf::new_node(&w, "layer_stack");
        stack.inputs.truncate(2);
        for (i, id) in ["node-1", "node-2"].iter().enumerate() {
            stack.inputs[i] = Some(wf::Link {
                node: (*id).into(),
                port: "Image".into(),
            });
        }
        w.nodes.push(stack);
        let mut viewer = wf::new_node(&w, "image_output");
        viewer.inputs[0] = Some(wf::Link {
            node: "node-3".into(),
            port: "Image".into(),
        });
        w.nodes.push(viewer);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![w],
            },
        )
        .unwrap();
        s.replace_project(doc.clone());
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, mut events: Vec<egui::Event>, modifiers| {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400., 340.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.node_canvas_viewer(ui),
            );
            out.textures_delta.clear();
        };
        let button = |pos, pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let left = egui::pos2(130., 168.);
        let right = egui::pos2(270., 168.);
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        run(&mut s, vec![], Default::default());
        let revision = s.session.revision();
        let from = egui::pos2(65., 120.);
        let to = egui::pos2(330., 235.);
        for events in [
            vec![
                egui::Event::PointerMoved(from),
                button(from, true, Default::default()),
            ],
            vec![egui::Event::PointerMoved(to)],
            vec![button(to, false, Default::default())],
        ] {
            run(&mut s, events, Default::default());
        }
        assert_eq!(
            s.authoring.nodes.workflows.canvas_state.selected.len(),
            2,
            "marquee selects both"
        );
        assert_eq!(
            s.session.revision(),
            revision,
            "selection is not a document edit"
        );
        let alt = egui::Modifiers {
            alt: true,
            ..Default::default()
        };
        let end = egui::pos2(155., 235.);
        run(
            &mut s,
            vec![egui::Event::PointerMoved(from), button(from, true, alt)],
            alt,
        );
        run(&mut s, vec![egui::Event::PointerMoved(end)], alt);
        assert_eq!(
            s.authoring.nodes.workflows.canvas_state.selected.len(),
            1,
            "Alt marquee subtracts"
        );
        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: alt,
            }],
            alt,
        );
        run(&mut s, vec![button(end, false, alt)], alt);
        assert_eq!(
            s.authoring.nodes.workflows.canvas_state.selected.len(),
            2,
            "Escape restores selection"
        );
        let background = egui::pos2(30., 300.);
        for pressed in [true, false] {
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(background),
                    button(background, pressed, Default::default()),
                ],
                Default::default(),
            );
        }
        let command = egui::Modifiers {
            command: true,
            ..Default::default()
        };
        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: command,
            }],
            command,
        );
        assert_eq!(
            s.authoring.nodes.workflows.canvas_state.selected.len(),
            2,
            "select all visible instances"
        );
        for pressed in [true, false] {
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(background),
                    button(background, pressed, Default::default()),
                ],
                Default::default(),
            );
        }
        for (point, mods) in [(left, egui::Modifiers::default()), (right, shift)] {
            for pressed in [true, false] {
                run(
                    &mut s,
                    vec![
                        egui::Event::PointerMoved(point),
                        button(point, pressed, mods),
                    ],
                    mods,
                );
            }
        }
        assert_eq!(s.authoring.nodes.workflows.canvas_state.selected.len(), 2);
        let revision = s.session.revision();
        let end = left + egui::vec2(25., 12.);
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(left),
                button(left, true, Default::default()),
            ],
            Default::default(),
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(end)],
            Default::default(),
        );
        run(
            &mut s,
            vec![button(end, false, Default::default())],
            Default::default(),
        );
        assert_eq!(s.session.revision(), revision + 1);
        let after = s.session.snapshot().document;
        assert_eq!(after.assets, doc.assets);
        assert_eq!(after.compositions, doc.compositions);
        let w = wf::read(&after).unwrap().workflows.remove(0);
        let a = w.nodes[0].instance.offset;
        let b = w.nodes[1].instance.offset;
        assert!((b[0] - a[0] - 160.).abs() < 1e-6);
        assert!((b[1] - a[1]).abs() < 1e-6);
        assert!(a[0] > -60. && a[1] > 10.);
        let reopened =
            aetherflow_headless::document::Document::parse(&serde_json::to_vec(&after).unwrap())
                .unwrap();
        let build = |d: &aetherflow_headless::document::Document| {
            let w = wf::read(d).unwrap().workflows.remove(0);
            wf::build(d, &w, "node-4").unwrap().0
        };
        let rendered = render::at_frame(&build(&after), 0).unwrap();
        assert_eq!(
            rendered.pixels,
            render::at_frame(&build(&reopened), 0).unwrap().pixels
        );
        assert_ne!(
            rendered.pixels,
            render::at_frame(&build(&doc), 0).unwrap().pixels
        );
        // A second group drag is disposable until release; Escape cancels all members.
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(end),
                button(end, true, Default::default()),
            ],
            Default::default(),
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(end + egui::vec2(20., 10.))],
            Default::default(),
        );
        run(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            Default::default(),
        );
        run(
            &mut s,
            vec![button(end, false, Default::default())],
            Default::default(),
        );
        assert_eq!(s.session.snapshot().document, after);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
        s.ux.prefs.smart_viewer_mode = ux::SmartViewerMode::NodeEditor;
        // This regression calls the unified graph-preview body directly, so give it
        // the same composition-panel focus that the docked smart viewer normally has.
        s.ux.hover_panel = "Composition".into();
        s.delete_workflow_node();
        let deleted = s.session.snapshot().document;
        assert_eq!(deleted.assets, doc.assets);
        assert_eq!(deleted.compositions, doc.compositions);
        let nodes = wf::read(&deleted).unwrap().workflows.remove(0).nodes;
        assert_eq!(nodes.len(), 2);
        assert!(nodes.iter().any(|n| n.kind == "image_output"));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
        // Background click clears both selected instances without authoring an edit.
        for pressed in [true, false] {
            let p = egui::pos2(30., 300.);
            run(
                &mut s,
                vec![
                    egui::Event::PointerMoved(p),
                    button(p, pressed, Default::default()),
                ],
                Default::default(),
            );
        }
        assert!(s.authoring.nodes.workflows.canvas_state.selected.is_empty());
    }
    #[test]
    fn viewer_drag_edits_local_instance_in_one_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        doc.assets[0].size = [100., 100.];
        let mut w = wf::new_workflow("viewer", "Viewer Test");
        w.width = 400;
        w.height = 300;
        let mut object = wf::new_node(&w, "object");
        wf::bind(&doc, &mut object, &doc.assets[0].id).unwrap();
        w.nodes.push(object);
        let mut viewer = wf::new_node(&w, "image_output");
        viewer.inputs[0] = Some(wf::Link {
            node: "node-1".into(),
            port: "Image".into(),
        });
        w.nodes.push(viewer);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![w],
            },
        )
        .unwrap();
        s.replace_project(doc.clone());
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400., 340.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| s.node_canvas_viewer(ui),
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![]);
        let revision = s.session.revision();
        let start = egui::pos2(205., 168.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut s,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(start + egui::vec2(30., 15.))],
        );
        run(&mut s, vec![button(start + egui::vec2(30., 15.), false)]);
        let after = s.session.snapshot().document;
        assert_eq!(after.assets, doc.assets);
        assert_eq!(after.compositions, doc.compositions);
        assert_eq!(s.session.revision(), revision + 1);
        assert!(
            wf::read(&after).unwrap().workflows[0].nodes[0]
                .instance
                .offset[0]
                > 20.
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
        s.authoring.nodes.workflows.selected = Some("node-2".into());
        s.delete_workflow_node();
        assert_eq!(s.session.snapshot().document, doc);
        let revision = s.session.revision();
        s.drop_workflow_items(
            &[doc.assets[0].id.clone(), doc.assets[0].id.clone()],
            egui::pos2(20., 30.),
        );
        assert_eq!(s.session.revision(), revision + 1);
        let inserted = s.session.snapshot().document;
        assert_eq!(inserted.assets, doc.assets);
        assert_eq!(inserted.compositions, doc.compositions);
        assert_eq!(wf::read(&inserted).unwrap().workflows[0].nodes.len(), 4);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
    }
}


#[cfg(test)]
mod geometry_inspection_tests{
    use super::*;
    fn profile_route_fixture()->(Document,wf::Workflow,String,String,String){
        let mut d=editor::blank();let mut w=wf::new_workflow("dependent-profile","Derived Profile viewer");
        let mut n=wf::new_node(&w,"curve_profile_2d");n.position=[40.,70.];let profile=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"fill_profile");n.position=[330.,70.];let fill=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"geometry_output");n.position=[630.,70.];let out=n.id.clone();w.nodes.push(n);
        wf::connect_in_document(&d,&mut w,&fill,0,Some(wf::Link{node:profile.clone(),port:"Profile".into()})).unwrap();
        wf::connect_in_document(&d,&mut w,&out,0,Some(wf::Link{node:fill.clone(),port:"Geometry".into()})).unwrap();
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let(d,_)=aetherflow_headless::live_geometry_output::create(&d,&w.id,&out).unwrap();
        (d,w,profile,fill,out)
    }
    #[test]
    fn actual_profile_dependency_terminal_route_and_ambiguity_cpu(){
        let(d,mut w,profile,fill,out)=profile_route_fixture();
        let targets=|w:&wf::Workflow|selected_profile_geometry_targets(w,Some(&profile)).unwrap().1.iter().map(|n|n.id.clone()).collect::<Vec<_>>();
        assert_eq!(targets(&w),vec![out.clone()]);assert!(selected_geometry_node(&w,Some(&profile)).is_none());
        let n=wf::new_node(&w,"profile_extrude");let other=n.id.clone();w.nodes.push(n);
        wf::connect_in_document(&d,&mut w,&other,0,Some(wf::Link{node:profile.clone(),port:"Profile".into()})).unwrap();
        assert_eq!(targets(&w),vec![out.clone(),other.clone()],"branch ambiguity must not select a hidden target");
        w.nodes.iter_mut().find(|n|n.id==profile).unwrap().muted=true;assert!(targets(&w).is_empty());
        w.nodes.iter_mut().find(|n|n.id==profile).unwrap().muted=false;
        w.nodes.iter_mut().find(|n|n.id==out).unwrap().inputs[0]=None;
        assert_eq!(targets(&w),vec![fill,other]);
    }
    #[test]
    fn actual_profile_pointer_derived_view_and_native_valid_invalid_draft_cpu(){
        let(d,w,profile,_,out)=profile_route_fixture();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.replace_project(d);s.gpu_device_lost=Some("CPU-only selected Profile route".into());
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.session=s.session.session_id();
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1700.,1000.));
        let editor=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|s.node_editor(ui));};
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        editor(&mut s,vec![]);editor(&mut s,vec![]);
        let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("workflow-node-header-route-test",profile.as_str())))).unwrap().center();
        editor(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);editor(&mut s,vec![button(p,false)]);editor(&mut s,vec![]);
        assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(profile.as_str()));
        assert!(s.smart_viewer_is_node());assert!(!s.alpha.item_view);
        let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,..Default::default()},|ui|s.node_canvas_viewer(ui));
        let route=ctx.data(|d|d.get_temp::<(Option<String>,String,bool,Option<GeometryDependency>,Option<egui::TextureId>)>(egui::Id::new("profile-derived-view-test"))).expect("actual derived native viewer");
        assert_eq!(route.0,Some(profile.clone()));assert_eq!(route.1,out);
        assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(profile.as_str()),"viewer cannot retarget Inspector");
        editor(&mut s,vec![]);editor(&mut s,vec![]);
        let before=s.session.snapshot();let doc=&before.document;let graph=wf::read(doc).unwrap().workflows.into_iter().find(|g|g.id==w.id).unwrap();
        let authored=graph.nodes.iter().find(|n|n.id==profile).unwrap().curve_profile.as_ref().unwrap().clone();
        let id=egui::Id::new(("native-2d-profile",before.session_id,&w.id,&profile));
        let points=||ctx.data(|d|d.get_temp::<(Rect,Vec<[egui::Pos2;3]>)>(id.with("curve-profile-test"))).unwrap();
        let a=points().1[0][0];let to=a+egui::vec2(12.,-7.);
        editor(&mut s,vec![egui::Event::PointerMoved(a),button(a,true)]);editor(&mut s,vec![egui::Event::PointerMoved(a+(to-a)*0.5)]);editor(&mut s,vec![egui::Event::PointerMoved(to)]);
        let value=curve_profile_editor::active_draft(&ctx,id,before.revision,&authored).expect("real transient profile pointer edit");
        assert_ne!(value,authored);assert_eq!(s.session.revision(),before.revision);
        let time=Time::new(0,1).unwrap();let dep=dep(doc,&graph,&out,before.revision,time);let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));
        let orbit=alpha::ItemOrbit::default();
        let base=prepared_geometry(doc,&graph,&dep,&cache).unwrap().scene(orbit).unwrap().0;
        let(candidate,draft)=native_geometry_draft_work(doc,&graph,&dep,&cache,orbit,||profile_draft_candidate(doc,&w.id,&profile,&value),&||false,|scene,_|Ok(scene.clone())).unwrap();
        let mesh=|d:&Document|{let l=d.composition().layers.iter().find(|l|l.visible&&l.source.as_ref().is_some_and(|id|d.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))).unwrap();let asset=d.assets.iter().find(|a|Some(&a.id)==l.source.as_ref()).unwrap();aetherflow_headless::primitives::source_geometry_at(d,asset,time).unwrap()};
        assert_ne!(mesh(&base),mesh(&draft),"actual native downstream mesh changes while pointer held");
        let mut invalid=value.clone();invalid.knots[0].anchor=[5000.,0.];
        assert!(native_geometry_draft_work(doc,&graph,&dep,&cache,orbit,||profile_draft_candidate(doc,&w.id,&profile,&invalid),&||false,|_,_|Ok(())).is_err());
        assert_eq!(s.session.document(),doc,"draft/invalid never changes authored document");
        editor(&mut s,vec![button(to,false)]);editor(&mut s,vec![]);
        assert_eq!(s.session.revision(),before.revision+1);assert_eq!(s.session.document(),&candidate);
        assert!(curve_profile_editor::active_draft(&ctx,id,before.revision,&authored).is_none());
        s.history(false);assert_eq!(s.session.document(),doc);
    }
    #[test]
    #[ignore="exclusive native GPU: actual Profile pointer live draft and invalid native mesh hold"]
    fn native_profile_derived_actual_pointer_pixels_hold_invalid_and_restore(){
        let(d,w,profile,_,out)=profile_route_fixture();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        let gpu=aetherflow_headless::gpu_context::shared().unwrap();let backends=aetherflow_headless::gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        s.gpu_render_state=Some(eframe::egui_wgpu::RenderState{instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY});
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.session=s.session.session_id();
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(2360.,1200.));
        let run=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|root|{
            egui::Panel::left("profile-editor-proof").exact_size(1500.).show(root,|ui|s.node_editor(ui));
            egui::CentralPanel::default().show(root,|ui|{if !s.alpha.item_view{s.node_canvas_viewer(ui);}});
        });};
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        run(&mut s,vec![]);run(&mut s,vec![]);
        let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("workflow-node-header-route-test",profile.as_str())))).unwrap().center();
        run(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);run(&mut s,vec![button(p,false)]);run(&mut s,vec![]);
        assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(profile.as_str()));
        let before=s.session.snapshot();
        let wait_committed=|s:&mut Studio|{
            let started=Instant::now();loop{run(s,vec![]);let state=&s.authoring.nodes.workflows.canvas_state.geometry_inspection;
                if !state.profile_held_draft&&state.displayed.as_ref().is_some_and(|shown|shown.node==out&&shown.revision==s.session.revision())&&state.texture.is_some(){return s.native_node_preview.as_ref().unwrap().output.clone();}
                assert!(started.elapsed()<Duration::from_secs(10),"actual derived committed output: {:?}",state.error);std::thread::sleep(Duration::from_millis(4));
            }
        };
        let pixels=|texture:&GeometryDisplay|{
            let(width,height)=(texture.width(),texture.height());let stride=(width*4+255)&!255;
            let buffer=gpu.device.create_buffer(&wgpu::BufferDescriptor{label:Some("native Profile draft and restore"),size:u64::from(stride)*u64::from(height),usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
            let mut encoder=gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            encoder.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:texture.texture(),mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},wgpu::TexelCopyBufferInfo{buffer:&buffer,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:Some(height)}},wgpu::Extent3d{width,height,depth_or_array_layers:1});
            let submission=gpu.queue.submit([encoder.finish()]);let(tx,rx)=mpsc::channel();buffer.slice(..).map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
            gpu.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();rx.recv().unwrap().unwrap();
            let mapped=buffer.slice(..).get_mapped_range().unwrap();let bytes=mapped.chunks_exact(stride as usize).flat_map(|row|row[..width as usize*4].iter().copied()).collect::<Vec<_>>();drop(mapped);buffer.unmap();bytes
        };
        let original=wait_committed(&mut s);assert!(original.width()>0&&original.height()>0);let original_pixels=pixels(&original);
        assert!(original_pixels.chunks_exact(4).any(|p|p[3]>0));
        let id=egui::Id::new(("native-2d-profile",before.session_id,&w.id,&profile));
        let points=ctx.data(|d|d.get_temp::<(Rect,Vec<[egui::Pos2;3]>)>(id.with("curve-profile-test"))).unwrap().1;
        let graph=wf::read(s.session.document()).unwrap().workflows[0].clone();let authored=graph.nodes.iter().find(|n|n.id==profile).unwrap().curve_profile.as_ref().unwrap().clone();
        let a=points[0][0];let to=a+egui::vec2(12.,-7.);
        run(&mut s,vec![egui::Event::PointerMoved(a),button(a,true)]);run(&mut s,vec![egui::Event::PointerMoved(a+(to-a)*0.5)]);run(&mut s,vec![egui::Event::PointerMoved(to)]);
        let value=curve_profile_editor::active_draft(&ctx,id,before.revision,&authored).expect("held actual profile value");
        let started=Instant::now();let live=loop{run(&mut s,vec![]);let state=&s.authoring.nodes.workflows.canvas_state.geometry_inspection;
            if state.profile_held_draft&&state.profile_draft.accepted.as_ref().is_some_and(|(v,_)|v==&value){break s.native_node_preview.as_ref().unwrap().output.clone();}
            assert!(started.elapsed()<Duration::from_secs(10),"actual held profile draft: {:?}",state.profile_draft.error);std::thread::sleep(Duration::from_millis(4));
        };
        assert!(!Arc::ptr_eq(&original,&live));assert_eq!(s.session.revision(),before.revision);
        let live_pixels=pixels(&live);assert_ne!(live_pixels,original_pixels,"actual native held profile mesh pixels changed");
        let bad=points[2][0]-egui::vec2(20.,0.);
        run(&mut s,vec![egui::Event::PointerMoved(bad)]);
        let invalid=curve_profile_editor::active_draft(&ctx,id,before.revision,&authored).expect("held invalid actual pointer");
        assert!(invalid.check().is_err(),"invalid pointer must create a genuinely refused contour");
        for _ in 0..4{run(&mut s,vec![]);let state=&s.authoring.nodes.workflows.canvas_state.geometry_inspection;
            assert!(state.profile_held_draft&&state.displayed.is_none()&&state.profile_draft.pending.is_none());
            assert!(Arc::ptr_eq(&live,&s.native_node_preview.as_ref().unwrap().output),"last actual valid GPU texture retained, not presented as authored");
            assert!(state.cap_projection.is_none()&&state.modifier_projection.is_none());
        }
        run(&mut s,vec![button(bad,false)]);run(&mut s,vec![]);
        assert_eq!(s.session.document(),&before.document,"invalid release did not modify authored graph");
        assert_eq!(s.session.revision(),before.revision);
        let restored=wait_committed(&mut s);assert!(Arc::ptr_eq(&original,&restored),"exact original committed native display restored from cache");
        assert_eq!(pixels(&restored),original_pixels,"exact actual committed raw display bytes restored");
    }
    #[test]
    fn profile_last_valid_texture_policy_preserves_only_compatible_target_cpu(){
        let(d,w,profile,_,out)=profile_route_fixture();let n=w.nodes.iter().find(|n|n.id==out).unwrap();let time=Time::new(0,1).unwrap();
        let mut state=GeometryInspectionState::default();state.scope("fixture");state.set_profile_source(Some(&profile));
        let a=state.dependency(&d,1,1,&w,n,time);state.displayed=Some(a.clone());state.texture=Some(egui::TextureId::User(17));state.key=Some(GeometryPreviewKey{dependency:a.clone(),orbit:state.orbit.key()});
        let b=state.dependency(&d,1,2,&w,n,time);assert_ne!(a,b);assert_eq!(state.displayed,Some(a.clone()));assert_eq!(state.texture,Some(egui::TextureId::User(17)));
        state.profile_draft_key=Some(GeometryPreviewKey{dependency:b,orbit:state.orbit.key()});state.profile_held_draft=true;
        state.finish_profile_draft();assert!(state.key.is_none()&&state.displayed.is_none());assert!(state.profile_held_draft&&state.texture.is_some(),"actual prior transient remains labeled until committed replacement");
        state.scope("different-target");assert!(state.texture.is_none()&&!state.profile_held_draft);
    }

    #[test]
    fn actual_forked_extrude_set_material_and_smooth_preview_independent_native_branches(){
        let(mut d,cube)=aetherflow_headless::starter::default_cube().unwrap();let mut w=wf::new_workflow("forked-native-preview","Independent geometry branches");
        let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&cube)).unwrap();let src=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"extrude_face");let ext=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"material");n.material.as_mut().unwrap().color=[0.9,0.12,0.03];let mat=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"set_material");let set=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"smooth_subdivision");let smooth=n.id.clone();w.nodes.push(n);
        for(to,i,from,port)in[(&ext,0,&src,"Geometry"),(&set,0,&ext,"Geometry"),(&set,1,&mat,"Material"),(&smooth,0,&ext,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let before=d.clone();let t=Time::new(0,1).unwrap();
        let inspect=|id:&str|{let(dd,c,l)=geometry_inspection_source(&d,&w,id).unwrap();let layer=dd.compositions.iter().find(|x|x.id==c).unwrap().layers.iter().find(|v|v.id==l).unwrap();
            let asset=dd.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();let g=aetherflow_headless::primitives::source_geometry_at(&dd,asset,t).unwrap();let color=aetherflow_headless::lighting::surface(&dd,&l).unwrap().color;(g,color)};
        let (a,ac)=inspect(&set);let(b,bc)=inspect(&smooth);assert_ne!(a,b);assert!(b.1.len()>a.1.len());assert_eq!(ac,[0.9,0.12,0.03]);assert_ne!(ac,bc);
        assert_ne!(dep(&d,&w,&set,1,t),dep(&d,&w,&smooth,1,t));assert_eq!(d,before);
    }
    fn fixture()->(Document,wf::Workflow,String,String,String){
        let mut d=aetherflow_headless::editor::blank();let mut w=wf::new_workflow("inspect-native-geometry","Inspect native geometry");
        let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"smooth_subdivision");let smooth=n.id.clone();w.nodes.push(n);
        let mut m=wf::new_node(&w,"material");m.material.as_mut().unwrap().color=[0.2,0.6,0.1];let mat=m.id.clone();w.nodes.push(m);
        let n=wf::new_node(&w,"set_material");let set=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"geometry_output");let raw=n.id.clone();w.nodes.push(n);
        let mut wire=|to:&str,i,from:&str,port:&str|wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap();
        wire(&smooth,0,&src,"Geometry");wire(&set,0,&smooth,"Geometry");wire(&set,1,&mat,"Material");wire(&out,0,&set,"Geometry");wire(&raw,0,&src,"Geometry");
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let (d,_)=aetherflow_headless::live_geometry_output::create(&d,&w.id,&out).unwrap();let (d,_)=aetherflow_headless::live_geometry_output::create(&d,&w.id,&raw).unwrap();
        (d,w,out,raw,smooth)
    }
    fn extrude_fixture(mut d:Document)->(Document,wf::Workflow,String,String){
        let mut w=wf::new_workflow("native-extrude-smooth-inspection","Native Extrude → Smooth");
        let mut n=wf::new_node(&w,"primitive_source");let spec=n.primitive_source.as_mut().unwrap();spec.dimensions=[150.,210.,95.];spec.color=[0.18,0.5,0.8];let src=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"extrude_face");let extrude=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"smooth_subdivision");let smooth=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
        wf::connect_in_document(&d,&mut w,&extrude,0,Some(wf::Link{node:src,port:"Geometry".into()})).unwrap();
        wf::connect_in_document(&d,&mut w,&smooth,0,Some(wf::Link{node:extrude.clone(),port:"Geometry".into()})).unwrap();
        wf::connect_in_document(&d,&mut w,&out,0,Some(wf::Link{node:smooth.clone(),port:"Geometry".into()})).unwrap();
        let mut book=wf::read(&d).unwrap();book.workflows.push(w.clone());wf::store(&mut d,&book).unwrap();
        let w=wf::read(&d).unwrap().workflows.into_iter().find(|v|v.id==w.id).unwrap();
        (d,w,extrude,smooth)
    }
    fn dep(d:&Document,w:&wf::Workflow,node:&str,revision:u64,time:Time)->GeometryDependency{
        GeometryDependency{session:17,revision,workflow:w.id.clone(),node:node.into(),time,sources:geometry_sources(d),registry:aetherflow_headless::plugin_api::external_effect_generation()}
    }
    fn old_scene(d:&Document,w:&wf::Workflow,node:&str,orbit:alpha::ItemOrbit,time:Time)->(Document,Time){
        let(source,comp,layer)=geometry_inspection_source(d,w,node).unwrap();
        alpha::inspection_mesh_scene(&source,&comp,&std::collections::BTreeSet::from([layer]),orbit,time).unwrap()
    }
    fn explicit_faces_fixture(mut d:Document)->(Document,wf::Workflow,String,String){
        let mut w=wf::new_workflow("native-explicit-face-smooth-inspection","Native Explicit Face Selection");
        let mut n=wf::new_node(&w,"primitive_source");let spec=n.primitive_source.as_mut().unwrap();spec.dimensions=[140.,165.,110.];spec.color=[0.12,0.55,0.8];let src=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"face_selection");let faces=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"extrude_face");let ext=n.id.clone();
        n.modeling=Some(aetherflow_headless::modeling_nodes::Settings::ExtrudeFace{amount:48.,faces:None});n.inputs.resize(2,None);w.nodes.push(n);
        let n=wf::new_node(&w,"smooth_subdivision");let smooth=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
        for(to,i,from,port) in [(&faces,0,&src,"Geometry"),(&ext,0,&src,"Geometry"),(&ext,1,&faces,"Face Selection"),(&smooth,0,&ext,"Geometry"),(&out,0,&smooth,"Geometry")]{
            wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();
        }
        let mut book=wf::read(&d).unwrap();book.workflows.push(w.clone());wf::store(&mut d,&book).unwrap();
        let w=wf::read(&d).unwrap().workflows.into_iter().find(|v|v.id==w.id).unwrap();(d,w,ext,smooth)
    }
    fn assert_exact_inspection_geometry(a:&Document,b:&Document,time:Time){
        use aetherflow_headless::{geometry,lighting,primitives,scene3d,scene_render_settings,precision,project_color};
        fn selected(d:&Document)->&Layer{let mut ls=d.composition().layers.iter().filter(|l|l.visible&&l.scene_3d&&l.source.as_ref().is_some_and(|id|d.assets.iter().any(|a|a.id==*id&&a.kind=="mesh")));let first=ls.next().unwrap();assert!(ls.next().is_none());first}
        let la=selected(a);let lb=selected(b);
        let asset_a=a.assets.iter().find(|v|Some(&v.id)==la.source.as_ref()).unwrap();
        let asset_b=b.assets.iter().find(|v|Some(&v.id)==lb.source.as_ref()).unwrap();
        assert_eq!(primitives::source_geometry_at(a,asset_a,time).unwrap(),primitives::source_geometry_at(b,asset_b,time).unwrap());
        let ga=geometry::evaluate(a,geometry::recipe(asset_a).unwrap(),time).unwrap();
        let gb=geometry::evaluate(b,geometry::recipe(asset_b).unwrap(),time).unwrap();
        assert_eq!(ga.mesh,gb.mesh);assert_eq!(ga.lineage,gb.lineage);assert_eq!(ga.uvs,gb.uvs);assert_eq!(ga.regions,gb.regions);
        assert_eq!(ga.normals,gb.normals);assert_eq!(ga.side_tint,gb.side_tint);assert_eq!(ga.center,gb.center);
        assert_eq!(la.object_transform,lb.object_transform);assert_eq!(la.size,lb.size);assert_eq!(la.opacity,lb.opacity);assert_eq!(la.blend,lb.blend);
        assert_eq!(lighting::surface(a,&la.id),lighting::surface(b,&lb.id));
        assert_eq!(scene3d::selection_geometry(a,la,time).unwrap(),scene3d::selection_geometry(b,lb,time).unwrap());
        let camera=|d:&Document|{let l=d.composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).unwrap();(l.camera.clone(),l.object_transform.clone())};
        assert_eq!(camera(a),camera(b));assert_eq!(lighting::light(a),lighting::light(b));
        let ca=a.composition();let cb=b.composition();assert_eq!((ca.width,ca.height,ca.fps,ca.duration,ca.scene_samples,&ca.working_space,&ca.coverage),(cb.width,cb.height,cb.fps,cb.duration,cb.scene_samples,&cb.working_space,&cb.coverage));
        assert_eq!(ca.render_engine,cb.render_engine);assert_eq!(precision::depth(a),precision::depth(b));assert_eq!(precision::explicit(a),precision::explicit(b));
        assert_eq!(project_color::working_space(a).unwrap(),project_color::working_space(b).unwrap());
        assert_eq!(scene_render_settings::layout_requested(a),scene_render_settings::layout_requested(b));assert_eq!(scene_render_settings::wireframe_requested(a),scene_render_settings::wireframe_requested(b));
    }
    #[test]
    fn actual_pure_cube_extrude_smooth_first_selection_and_edit_native_exact(){
        let base=std::env::var_os("AF_GEOMETRY_INSPECTION_HEAVY").map(|p|storage::open(std::path::Path::new(&p)).unwrap()).unwrap_or_else(editor::blank);
        for explicit in [false,true]{
            let(d,w,ext,smooth)=if explicit{explicit_faces_fixture(base.clone())}else{extrude_fixture(base.clone())};
            let original=d.serialize().unwrap();
            let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));
            let t=Time::new(0,1).unwrap();let mut layout=alpha::ItemOrbit::default();layout.shaded=false;
            let mut shaded=alpha::ItemOrbit::default().with_test_light(73.);shaded.yaw=145.;shaded.wireframe=true;
            for(n,view)in[(&ext,layout),(&smooth,shaded),(&smooth,layout)]{
                assert!(isolated_cube_geometry_branch(&d,&w,n).is_some());
                let start=Instant::now();let expected=old_scene(&d,&w,n,view,t);let old_ms=start.elapsed().as_secs_f64()*1000.;
                let start=Instant::now();let actual=prepared_geometry(&d,&w,&dep(&d,&w,n,1,t),&cache).unwrap().scene(view).unwrap();let new_ms=start.elapsed().as_secs_f64()*1000.;
                assert_eq!(expected.1,actual.1);assert_exact_inspection_geometry(&expected.0,&actual.0,t);
                eprintln!("PURE actual {n}, explicit={explicit}, full={old_ms:.3}ms native isolated={new_ms:.3}ms");
            }
            assert_eq!(cache.lock().unwrap().pure_builds,2);
            // Actual upstream edit: recompile selected descendant instead
            // of showing the cached pre-edit geometry.
            let mut edit=d.clone();let mut edited=w.clone();
            if let Some(aetherflow_headless::modeling_nodes::Settings::ExtrudeFace{amount,..})=&mut edited.nodes.iter_mut().find(|n|n.id==ext).unwrap().modeling{*amount+=24.;}else{panic!();}
            let mut book=wf::read(&edit).unwrap();*book.workflows.iter_mut().find(|w|w.id==edited.id).unwrap()=edited.clone();wf::store(&mut edit,&book).unwrap();
            let unedited=prepared_geometry(&d,&w,&dep(&d,&w,&smooth,1,t),&cache).unwrap();
            let start=Instant::now();let expected=old_scene(&edit,&edited,&smooth,layout,t);let old_ms=start.elapsed().as_secs_f64()*1000.;
            let start=Instant::now();let updated=prepared_geometry(&edit,&edited,&dep(&edit,&edited,&smooth,2,t),&cache).unwrap();let actual=updated.scene(layout).unwrap();let new_ms=start.elapsed().as_secs_f64()*1000.;
            assert!(!Arc::ptr_eq(&unedited,&updated));assert_exact_inspection_geometry(&expected.0,&actual.0,t);
            assert_ne!(unedited.document,updated.document);assert_eq!(cache.lock().unwrap().pure_builds,3);
            eprintln!("PURE actual upstream edited explicit={explicit} full={old_ms:.3}ms isolated={new_ms:.3}ms");
            assert_eq!(d.serialize().unwrap(),original);
        }
    }
    #[test]
    fn pure_cube_geometry_certificate_rejects_bound_material_muted_and_other_dependencies(){
        let(d,w,ext,smooth)=extrude_fixture(editor::blank());
        assert!(isolated_cube_geometry_branch(&d,&w,&smooth).is_some());
        let mut edited=w.clone();edited.nodes.iter_mut().find(|n|n.id==ext).unwrap().muted=true;
        assert!(isolated_cube_geometry_branch(&d,&edited,&smooth).is_none());
        let mut edited=w.clone();edited.nodes.iter_mut().find(|n|n.id==ext).unwrap().motion_target_3d=Some(true);
        assert!(isolated_cube_geometry_branch(&d,&edited,&smooth).is_none());
        let mut edited=w.clone();let source=edited.nodes.iter_mut().find(|n|n.primitive_source.is_some()).unwrap();source.object_layer=Some("external".into());
        assert!(isolated_cube_geometry_branch(&d,&edited,&smooth).is_none());
        let mut invalid=d.clone();let id=w.nodes.iter().find(|n|n.primitive_source.is_some()).unwrap().item.as_ref().unwrap();
        invalid.assets.iter_mut().find(|a|&a.id==id).unwrap().primitive.as_mut().unwrap().source.as_mut().unwrap().scale[0]+=0.1;
        assert!(isolated_cube_geometry_branch(&invalid,&w,&smooth).is_none(),"stale native source recipe");
        let(d,w,out,_,_)=fixture();let set=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let t=Time::new(0,1).unwrap();
        for node in [&set,&out]{
            assert!(isolated_cube_geometry_branch(&d,&w,node).is_none());let orbit=alpha::ItemOrbit::default();
            let actual=prepared_geometry(&d,&w,&dep(&d,&w,node,1,t),&cache).unwrap().scene(orbit).unwrap();
            assert_eq!(actual,old_scene(&d,&w,node,orbit,t),"actual material/live output full native fallback");
        }
        assert_eq!(cache.lock().unwrap().pure_builds,0);
        // Actual valid raw native Project Source (not graph-owned) with
        // modeling downstream; preserve full authored source route.
        let(mut d,l)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();let asset=d.composition().layers.iter().find(|n|n.id==l).unwrap().source.clone().unwrap();
        let mut w=wf::new_workflow("bound-native-cube","Bound native project cube");
        let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,&asset).unwrap();let src=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"extrude_face");let ext=n.id.clone();w.nodes.push(n);
        wf::connect_in_document(&d,&mut w,&ext,0,Some(wf::Link{node:src,port:"Geometry".into()})).unwrap();wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        assert!(isolated_cube_geometry_branch(&d,&w,&ext).is_none());
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
        assert_eq!(prepared_geometry(&d,&w,&dep(&d,&w,&ext,1,t),&cache).unwrap().scene(orbit).unwrap(),old_scene(&d,&w,&ext,orbit,t));assert_eq!(cache.lock().unwrap().pure_builds,0);
    }
    #[test]
    fn pure_cube_worker_native_scope_refusal_retries_exact_full_once_not_device_failure(){
        let(d,w,_,smooth)=extrude_fixture(editor::blank());let t=Time::new(0,1).unwrap();let dependency=dep(&d,&w,&smooth,1,t);
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
        let calls=std::cell::Cell::new(0);
        let scene=geometry_preview_work(&d,&w,&dependency,&cache,orbit,&||false,|scene,_|{
            calls.set(calls.get()+1);
            if cache.lock().unwrap().used_pure(&dependency){Err("UNSUPPORTED_TEST_SCOPE at fixture: synthetic native admission refusal".into())}else{Ok(scene.clone())}
        }).unwrap();
        assert_eq!(calls.get(),2);assert!(!cache.lock().unwrap().used_pure(&dependency));assert_eq!(scene,old_scene(&d,&w,&smooth,orbit,t).0);
        let again=geometry_preview_work(&d,&w,&dependency,&cache,orbit,&||false,|scene,_|{calls.set(calls.get()+1);Ok(scene.clone())}).unwrap();
        assert_eq!(calls.get(),3);assert_eq!(again,scene);
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let calls=std::cell::Cell::new(0);
        let failed=geometry_preview_work::<Document>(&d,&w,&dependency,&cache,orbit,&||false,|_,_|{calls.set(calls.get()+1);Err("GPU_DEVICE_ERROR at render: synthetic device fault".into())});
        assert!(failed.is_err());assert_eq!(calls.get(),1,"no retry on GPU loss");
    }
    #[test]
    fn pure_cube_isolated_preserves_explicit_native_precision(){
        for bpc in [8,16,32]{
            let mut base=editor::blank();aetherflow_headless::precision::set(&mut base,bpc).unwrap();
            let(d,w,_,smooth)=extrude_fixture(base);let t=Time::new(0,1).unwrap();let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
            let actual=prepared_geometry(&d,&w,&dep(&d,&w,&smooth,1,t),&cache).unwrap().scene(orbit).unwrap();
            let expected=old_scene(&d,&w,&smooth,orbit,t);
            assert_exact_inspection_geometry(&expected.0,&actual.0,t);assert_eq!(cache.lock().unwrap().pure_builds,1);
        }
    }
    #[test]
    #[ignore="Native Metal pure branch exact raw qualification, explicit GPU lease required"]
    fn actual_pure_cube_geometry_native_final_raw_parity(){
        let base=std::env::var_os("AF_GEOMETRY_INSPECTION_HEAVY").map(|p|storage::open(std::path::Path::new(&p)).unwrap()).unwrap_or_else(editor::blank);
        for explicit in [false,true]{
            let(d,w,ext,smooth)=if explicit{explicit_faces_fixture(base.clone())}else{extrude_fixture(base.clone())};
            let original=d.serialize().unwrap();let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let t=Time::new(0,1).unwrap();
            let mut layout=alpha::ItemOrbit::default();layout.shaded=false;
            let mut wire=layout;wire.yaw=145.;wire.wireframe=true;let shaded=alpha::ItemOrbit::default().with_test_light(73.);
            let render=|doc:&Document|aetherflow_headless::render::at_time_gpu_preview_cancelable(doc,t,1,&||false).unwrap().readback_image().unwrap().pixels;
            for(n,view)in[(&ext,layout),(&smooth,wire),(&smooth,shaded)]{
                let start=Instant::now();let expected=old_scene(&d,&w,n,view,t);let baseline=render(&expected.0);let old_ms=start.elapsed().as_secs_f64()*1000.;
                let start=Instant::now();let actual=prepared_geometry(&d,&w,&dep(&d,&w,n,1,t),&cache).unwrap().scene(view).unwrap();let candidate=render(&actual.0);let new_ms=start.elapsed().as_secs_f64()*1000.;
                assert!(baseline.iter().any(|p|p[3]>0.));assert_eq!(baseline,candidate,"native raw full vs isolated exact");eprintln!("PURE actual full native render {n} explicit={explicit} {old_ms:.3}ms -> {new_ms:.3}ms");
            }
            let mut edit=d.clone();let mut edited=w.clone();
            if let Some(aetherflow_headless::modeling_nodes::Settings::ExtrudeFace{amount,..})=&mut edited.nodes.iter_mut().find(|n|n.id==ext).unwrap().modeling{*amount+=24.;}
            let mut book=wf::read(&edit).unwrap();*book.workflows.iter_mut().find(|w|w.id==edited.id).unwrap()=edited.clone();wf::store(&mut edit,&book).unwrap();
            let expected=old_scene(&edit,&edited,&smooth,layout,t);let actual=prepared_geometry(&edit,&edited,&dep(&edit,&edited,&smooth,2,t),&cache).unwrap().scene(layout).unwrap();
            assert_eq!(render(&expected.0),render(&actual.0),"actual edited descendant native raw parity");
            assert_eq!(cache.lock().unwrap().pure_builds,3);assert_eq!(d.serialize().unwrap(),original);
        }
    }
    #[test]
    fn actual_extrude_smooth_native_cached_preparation_parity_switch_edit_and_time(){
        let base=std::env::var_os("AF_GEOMETRY_INSPECTION_HEAVY").map(|p|{
            storage::open(std::path::Path::new(&p)).unwrap()
        }).unwrap_or_else(editor::blank);
        let(d,w,extrude,smooth)=extrude_fixture(base);
        let original=d.serialize().unwrap();
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));
        let t=Time::new(0,1).unwrap();let dependency=dep(&d,&w,&smooth,1,t);
        let orbit_a=alpha::ItemOrbit::default();
        let mut orbit_b=orbit_a;orbit_b.yaw=145.;orbit_b.shaded=false;
        let mut orbit_c=orbit_b.with_test_light(73.);orbit_c.wireframe=true;orbit_c.yaw=200.;
        let mut times_old=vec![];let mut times_new=vec![];
        let mut prepared=None;
        for orbit in [orbit_a,orbit_b,orbit_c,orbit_a,orbit_b,orbit_c]{
            let start=Instant::now();let expected=old_scene(&d,&w,&smooth,orbit,t);times_old.push(start.elapsed().as_secs_f64()*1000.);
            let start=Instant::now();let cached=prepared_geometry_policy(&d,&w,&dependency,&cache,false).unwrap();let actual=cached.scene(orbit).unwrap();times_new.push(start.elapsed().as_secs_f64()*1000.);
            assert_eq!(actual,expected,"same full native authored temporary scene, material and camera/light flags");
            if let Some(previous)=&prepared{assert!(Arc::ptr_eq(previous,&cached));}
            prepared=Some(cached);
        }
        let source=prepared.unwrap();let stats=cache.lock().unwrap();assert_eq!(stats.builds,1);assert_eq!(stats.hits,5);drop(stats);
        eprintln!("GEOMETRY native old full preparation ms {:?}; candidate first+same-node orbit/layout/wireframe ms {:?}",times_old,times_new);
        let start=Instant::now();let old_ext=old_scene(&d,&w,&extrude,orbit_a,t);let old_switch=start.elapsed().as_secs_f64()*1000.;
        let start=Instant::now();let ext=prepared_geometry_policy(&d,&w,&dep(&d,&w,&extrude,1,t),&cache,false).unwrap();let ext_scene=ext.scene(orbit_a).unwrap();let switch_ms=start.elapsed().as_secs_f64()*1000.;
        assert_eq!(ext_scene,old_ext);assert_ne!(ext.document,source.document);
        let start=Instant::now();let reselected=prepared_geometry_policy(&d,&w,&dependency,&cache,false).unwrap();let reselect_ms=start.elapsed().as_secs_f64()*1000.;
        assert!(Arc::ptr_eq(&source,&reselected));eprintln!("GEOMETRY switch old={old_switch:.3}ms new={switch_ms:.3}ms, reselect exact cached base ms={reselect_ms:.3} (without rerender)");
        let frame=Time::new(1,24).unwrap();let timed=prepared_geometry_policy(&d,&w,&dep(&d,&w,&smooth,1,frame),&cache,false).unwrap();assert!(!Arc::ptr_eq(&source,&timed));
        assert_eq!(timed.scene(orbit_b).unwrap(),old_scene(&d,&w,&smooth,orbit_b,frame));
        let mut edit=d.clone();let mut edited=w.clone();
        if let Some(aetherflow_headless::modeling_nodes::Settings::ExtrudeFace{amount,..})=&mut edited.nodes.iter_mut().find(|n|n.id==extrude).unwrap().modeling{*amount+=24.;}else{panic!("real extrude control");}
        let mut book=wf::read(&edit).unwrap();*book.workflows.iter_mut().find(|w|w.id==edited.id).unwrap()=edited.clone();wf::store(&mut edit,&book).unwrap();
        let start=Instant::now();let expected_edit=old_scene(&edit,&edited,&smooth,orbit_a,t);let old_edit=start.elapsed().as_secs_f64()*1000.;
        let start=Instant::now();let next=prepared_geometry_policy(&edit,&edited,&dep(&edit,&edited,&smooth,2,t),&cache,false).unwrap();let edit_scene=next.scene(orbit_a).unwrap();let edit_ms=start.elapsed().as_secs_f64()*1000.;
        assert!(!Arc::ptr_eq(&source,&next));assert_eq!(edit_scene,expected_edit);
        assert_ne!(next.document,source.document);assert_eq!(cache.lock().unwrap().entries.len(),1);
        eprintln!("GEOMETRY actual upstream edit old={old_edit:.3}ms new={edit_ms:.3}ms");
        assert_eq!(d.serialize().unwrap(),original);
    }
    #[test]
    fn native_geometry_dependency_external_file_replacement_invalidates_same_revision(){
        let(mut d,w,extrude,_)=extrude_fixture(editor::blank());
        let dir=std::env::temp_dir().join(format!("geometry-source-witness-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&dir).unwrap();
        let source=dir.join("source.png");let replacement=dir.join("replace.png");
        // A real filesystem identity witness; no media decode required here.
        std::fs::write(&source,b"old").unwrap();
        d.assets.push(aetherflow_headless::document::ProjectItem{id:"external-source-witness".into(),name:"Source witness".into(),kind:"image".into(),path:Some(source.to_string_lossy().into_owned()),size:[1.;2],color_linear:[1.;4],duration:None,shape:None,path_geometry:None,primitive:None});
        let n=w.nodes.iter().find(|n|n.id==extrude).unwrap();let t=Time::new(0,1).unwrap();let mut state=GeometryInspectionState::default();
        let original=state.dependency(&d,1,1,&w,n,t);assert!(original.current_sources(&d));
        std::fs::write(&replacement,b"new").unwrap();std::fs::rename(&replacement,&source).unwrap();
        assert!(!original.current_sources(&d),"Worker must not publish a replaced source under the old key");
        std::thread::sleep(Duration::from_millis(510));
        let changed=state.dependency(&d,1,1,&w,n,t);assert_ne!(changed,original);assert!(changed.current_sources(&d));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn actual_orbit_pointer_paces_one_compatible_worker_until_release(){
        let(d,w,_,smooth)=extrude_fixture(editor::blank());let t=Time::new(0,1).unwrap();
        let dependency=dep(&d,&w,&smooth,1,t);
        let mut state=GeometryInspectionState::default();
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(700.,500.));
        let ctx=egui::Context::default();let center=screen.center();
        let draw=|state:&mut GeometryInspectionState,events:Vec<egui::Event>|{
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|root|{
                egui::CentralPanel::default().show(root,|ui|{state.orbit.interact(ui,ui.available_rect_before_wrap());});
            });
            let key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};
            state.cancel_superseded_pose(&key,state.orbit.dragging());key
        };
        let initial=draw(&mut state,vec![]);
        let(_tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));state.pending=Some(rx);state.key=Some(initial.clone());state.cancel=Some(cancel.clone());
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        draw(&mut state,vec![egui::Event::PointerMoved(center),button(center,true)]);
        let mut latest=initial.clone();
        for i in 1..=8{
            latest=draw(&mut state,vec![egui::Event::PointerMoved(center+egui::vec2(i as f32*8.,i as f32))]);
            assert!(state.orbit.dragging());assert_ne!(latest,initial);assert!(initial.can_finish(&latest,true));
            assert!(state.pending.is_some());assert!(!cancel.load(Ordering::Acquire),"continuous orbit must not cancel its only worker");
        }
        // Time, revision, external registry/source state or display style
        // cannot masquerade as a progressive camera completion.
        let mut changed=latest.clone();changed.dependency.time=Time::new(1,30).unwrap();assert!(!initial.can_finish(&changed,true));
        let mut changed=latest.clone();changed.dependency.revision+=1;assert!(!initial.can_finish(&changed,true));
        let mut changed=latest.clone();changed.dependency.registry=Some(u64::MAX);assert!(!initial.can_finish(&changed,true));
        let mut mode=state.orbit;mode.shaded=!mode.shaded;let changed=GeometryPreviewKey{dependency:dependency.clone(),orbit:mode.key()};assert!(!initial.can_finish(&changed,true));
        let released=draw(&mut state,vec![button(center+egui::vec2(64.,8.),false)]);
        assert_eq!(released,latest);assert!(!state.orbit.dragging());assert!(cancel.load(Ordering::Acquire));assert!(!initial.can_finish(&released,false));assert!(released.can_finish(&released,false));
    }
    #[test]
    #[ignore="Native GPU lease required; real progressive orbit display completions"]
    fn native_geometry_orbit_progressive_display_and_exact_release(){
        let(d,w,node,_,_)=animated_owner_fixture();let t=geometry_clock(&d,&w,&node).time(30);
        let dependency=dep(&d,&w,&node,1,t);
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));
        let mut state=GeometryInspectionState::default();let mut old=alpha::ItemOrbit::default();old.shaded=false;
        let make_key=|orbit:alpha::ItemOrbit|GeometryPreviewKey{dependency:dependency.clone(),orbit:orbit.key()};
        let native=|orbit:alpha::ItemOrbit|{
            let(scene,t)=prepared_geometry(&d,&w,&dependency,&cache).unwrap().scene(orbit).unwrap();
            render_node_canvas_preview_frame(&scene,t,1,[512,512],&||false).unwrap().0
        };
        let a=make_key(old);let mut latest=old;latest.yaw+=20.;let b=make_key(latest);
        let tex_a=native(old);let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.key=Some(a.clone());state.cancel=Some(Arc::new(AtomicBool::new(false)));
        tx.send((a.clone(),Ok((tex_a.clone(),vec![],None)))).unwrap();
        let(done,output)=state.poll_progressive_result(&b,true).unwrap();let(tex,_,_)=output.unwrap();
        assert_eq!(done,a);assert!(Arc::ptr_eq(&tex,&tex_a));assert_eq!(state.key,Some(a.clone()));assert!(state.pending.is_none());
        state.store_output(done.clone(),tex);assert!(state.get_output(&b).is_none());assert!(Arc::ptr_eq(&state.get_output(&a).unwrap(),&tex_a));
        // A valid image for the earlier orbit is not an exact final release.
        let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.key=Some(a.clone());state.cancel=Some(Arc::new(AtomicBool::new(false)));
        tx.send((a,Ok((tex_a,vec![],None)))).unwrap();assert!(state.poll_progressive_result(&b,false).is_none());assert!(state.key.is_none());
        let tex_b=native(latest);let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.key=Some(b.clone());state.cancel=Some(Arc::new(AtomicBool::new(false)));
        tx.send((b.clone(),Ok((tex_b.clone(),vec![],None)))).unwrap();
        let(done,output)=state.poll_progressive_result(&b,false).unwrap();assert_eq!(done,b);assert!(Arc::ptr_eq(&output.unwrap().0,&tex_b));
    }
    #[test]
    #[ignore="Native exclusive GPU lease required; matched real worker cadence"]
    fn native_geometry_sustained_pointer_cadence_before_after(){
        use std::sync::{Mutex,atomic::AtomicUsize};
        let gpu=aetherflow_headless::gpu_context::shared().unwrap();
        let readback=|tex:&GeometryDisplay|{
            let stride=tex.width()*4;let size=u64::from(stride)*u64::from(tex.height());
            let buffer=gpu.device.create_buffer(&wgpu::BufferDescriptor{label:Some("settled orbit pixels"),size,usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
            let mut encoder=gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor{label:Some("settled orbit copy")});
            encoder.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:tex.texture(),mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},wgpu::TexelCopyBufferInfo{buffer:&buffer,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:Some(tex.height())}},wgpu::Extent3d{width:tex.width(),height:tex.height(),depth_or_array_layers:1});
            let submission=gpu.queue.submit([encoder.finish()]);let(tx,rx)=mpsc::channel();buffer.slice(..).map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
            gpu.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();rx.recv().unwrap().unwrap();let pixels=buffer.slice(..).get_mapped_range().unwrap().to_vec();buffer.unmap();pixels
        };
        let run=|d:&Document,w:&wf::Workflow,node:&str,t:Time,paced:bool|{
            let d=Arc::new(d.clone());let w=Arc::new(w.clone());let dependency=dep(&d,&w,node,1,t);
            let mut state=GeometryInspectionState::default();state.orbit.shaded=false;
            let mut renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,wgpu::TextureFormat::Rgba8Unorm,Default::default());
            let mut id=None;let mut displayed=None::<(GeometryPreviewKey,GeometryDisplay)>;
            let jobs=Arc::new(AtomicUsize::new(0));let metrics=Arc::new(Mutex::new(Vec::<(bool,f64)>::new()));
            let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,650.));let center=screen.center();
            let mut step=|events:Vec<egui::Event>,drag:bool,state:&mut GeometryInspectionState|{
                let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|{state.orbit.interact(ui,ui.available_rect_before_wrap());});});
                let key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};let allow=paced&&state.orbit.dragging();
                let completed=state.poll_progressive_result(&key,allow);
                let mut update=false;
                if let Some((done,result))=completed{let (out,caps,_modifier)=result.unwrap();assert!(caps.is_empty());state.store_output(done.clone(),out.clone());
                    if let Some(id)=id{renderer.update_egui_texture_from_wgpu_texture(&gpu.device,out.view(),wgpu::FilterMode::Linear,id);}
                    else{id=Some(renderer.register_native_texture(&gpu.device,out.view(),wgpu::FilterMode::Linear));}
                    displayed=Some((done,out));update=true;
                }
                state.cancel_superseded_pose(&key,allow);
                if state.pending.is_none()&&state.key.as_ref()!=Some(&key){
                    state.key=Some(key.clone());let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);let cancel=Arc::new(AtomicBool::new(false));state.cancel=Some(cancel.clone());
                    let doc=d.clone();let workflow=w.clone();let dep=dependency.clone();let cache=state.bases.clone();let key=key.clone();let orbit=state.orbit;let jobs=jobs.clone();let metrics=metrics.clone();
                    jobs.fetch_add(1,Ordering::AcqRel);
                    std::thread::spawn(move||{let start=Instant::now();let cancelled=||cancel.load(Ordering::Acquire);
                        let result=geometry_preview_work(&doc,&workflow,&dep,&cache,orbit,&cancelled,|scene,t|render_node_canvas_preview_frame(scene,t,1,[512,512],&cancelled).map(|(image,_)|(image,vec![],None)));
                        metrics.lock().unwrap().push((result.is_ok(),start.elapsed().as_secs_f64()*1000.));let _=tx.send((key,result));});
                }
                let exact=displayed.as_ref().is_some_and(|(k,_)|k==&key);let _=drag;(update,exact)
            };
            // Warm first exact native image, pipeline and prepared scene; both
            // policy runs start at the same rendered pose and preserved time.
            let start=Instant::now();while !step(vec![],false,&mut state).1{assert!(start.elapsed()<Duration::from_secs(10));std::thread::sleep(Duration::from_millis(2));}
            let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
            step(vec![egui::Event::PointerMoved(center),button(center,true)],true,&mut state);
            let started=Instant::now();let mut arrivals=Vec::new();let mut end=started;
            let mut final_pos=center;
            for i in 1..=60{
                let deadline=started+Duration::from_secs_f64(i as f64/60.);if let Some(wait)=deadline.checked_duration_since(Instant::now()){std::thread::sleep(wait);}
                final_pos=center+egui::vec2(i as f32*3.,(i as f32*0.12).sin()*25.);
                if step(vec![egui::Event::PointerMoved(final_pos)],true,&mut state).0{arrivals.push(started.elapsed().as_secs_f64()*1000.);}
                end=Instant::now();
            }
            let release=Instant::now();let mut exact=step(vec![button(final_pos,false)],false,&mut state).1;
            while !exact{assert!(release.elapsed()<Duration::from_secs(10));std::thread::sleep(Duration::from_millis(2));exact=step(vec![],false,&mut state).1;}
            let settled=release.elapsed().as_secs_f64()*1000.;drop(step);
            let display=displayed.unwrap();assert_eq!(display.0.orbit,state.orbit.key());assert!(state.pending.is_none());
            let mut gaps=vec![];let mut prev=0.;for x in &arrivals{gaps.push(*x-prev);prev=*x;}gaps.push((end-started).as_secs_f64()*1000.-prev);
            let longest=gaps.into_iter().fold(0.,f64::max);
            let measurements=metrics.lock().unwrap();let success=measurements.iter().filter(|(ok,_)|*ok).count();
            eprintln!("CADENCE paced={paced} drag_ms={:.2} updates={} first_ms={:?} max_gap_ms={longest:.2} exact_release_ms={settled:.2} jobs={} worker_success={success} native_worker_ms={:?}",(end-started).as_secs_f64()*1000.,arrivals.len(),arrivals.first(),jobs.load(Ordering::Acquire),measurements.iter().map(|(_,ms)|*ms).fold(0.,f64::max));
            (arrivals.len(),longest,settled,readback(&display.1))
        };
        for animated in [false,true]{
            let(d,w,node,t)=if animated{let(d,w,n,_,_)=animated_owner_fixture();let t=geometry_clock(&d,&w,&n).time(30);(d,w,n,t)}
                else{let(d,w,_,n)=extrude_fixture(editor::blank());(d,w,n,Time::new(0,1).unwrap())};
            let old=run(&d,&w,&node,t,false);let new=run(&d,&w,&node,t,true);
            assert_eq!(old.3,new.3,"exact native settled display pixels");assert!(new.0>old.0+15,"sustained real display cadence must materially improve");
            eprintln!("CADENCE SUMMARY animated={animated} update_count {} -> {}, maximum_gap_ms {:.2} -> {:.2}, release_ms {:.2} -> {:.2}, exact {} display bytes",old.0,new.0,old.1,new.1,old.2,new.2,new.3.len());
        }
    }
    // Test-only artist workflow: a fresh native Default Cube and one bound
    // Object Layer; create the Sine via the actual searchable library drag
    // and wire the actual typed graph sockets using native pointer events.
    // The cadence proof consumes the exact committed document from Studio.
    fn actual_pointer_wired_sine_xyz_fixture()->(Document,wf::Workflow,String){
        let(mut d,cube)=aetherflow_headless::starter::default_cube().unwrap();
        let comp=d.composition().id.clone();
        d.composition_mut().fps=Time::new(30000,1001).unwrap();
        d.composition_mut().duration=Time::new(4,1).unwrap();
        let mut w=wf::new_workflow("actual-pointer-sine-xyz","Actual Sine XYZ");
        let mut object=wf::new_node(&w,"object_layer");
        wf::bind(&d,&mut object,&comp).unwrap();wf::bind_object_layer(&d,&mut object,Some(&cube)).unwrap();
        object.position=[475.,65.];let node=object.id.clone();w.nodes.push(object);
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.replace_project(d);
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();
        s.authoring.nodes.workflows.session=s.session.snapshot().session_id;s.authoring.nodes.workflows.legacy=false;
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let run=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1600.,1000.))),events,..Default::default()},|ui|s.node_editor(ui));out.textures_delta.clear();
        };
        let button=|p,pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let drag=|s:&mut Studio,from:egui::Pos2,to:egui::Pos2|{
            run(s,vec![egui::Event::PointerMoved(from),button(from,true)]);
            run(s,vec![egui::Event::PointerMoved(from+(to-from)*0.5)]);
            run(s,vec![egui::Event::PointerMoved(to)]);run(s,vec![button(to,false)]);run(s,vec![]);
        };
        s.authoring.nodes.workflows.search="Sine Motion".into();run(&mut s,vec![]);
        let entry=ctx.data(|data|data.get_temp::<(Rect,Rect)>(egui::Id::new(("workflow-library-entry-hit-test","animation_sine")))).expect("actual Sine Motion library row").0.center();
        let canvas=s.authoring.nodes.workflows.canvas_drop.expect("native graph drop region").0;
        let before=s.session.revision();drag(&mut s,entry,canvas.min+egui::vec2(100.,100.));
        assert_eq!(s.session.revision(),before+1,"one native Sine creation");
        let book=wf::read(s.session.document()).unwrap();
        let sine=book.workflows[0].nodes.iter().find(|n|n.kind=="animation_sine").expect("library-created Sine").id.clone();
        s.authoring.nodes.workflows.search.clear();run(&mut s,vec![]);
        let port=|id:&str,label:&str,left:bool|ctx.data(|data|data.get_temp::<egui::Pos2>(egui::Id::new(("workflow-port-test",id,label,left)))).expect("actual native typed Motion socket");
        for axis in ["Position X","Position Y","Position Z"]{
            let before=s.session.revision();
            drag(&mut s,port(&sine,"Motion",false),port(&node,axis,true));
            assert_eq!(s.session.revision(),before+1,"actual pointer wire to {axis}");
            let book=wf::read(s.session.document()).unwrap();
            let target=book.workflows[0].nodes.iter().find(|n|n.id==node).unwrap();
            let index=wf::inputs(target).iter().position(|p|*p==axis).unwrap();
            let link=target.inputs[index].as_ref().expect("native committed Sine axis wire");
            assert_eq!(link.node,sine);assert_eq!(link.port,"Motion");
        }
        let authored=s.session.document().clone();authored.validate().unwrap();
        let book=wf::read(&authored).unwrap();let workflow=book.workflows[0].clone();
        let layer=authored.composition().layers.iter().find(|l|l.id==cube).unwrap();
        assert_eq!(layer.animation_nodes.len(),3,"all three actual native motion bindings");
        let p0=evaluate::object_transform(layer,Time::new(0,1).unwrap()).unwrap().unwrap().position;
        let p1=evaluate::object_transform(layer,Time::new(1,4).unwrap()).unwrap().unwrap().position;
        for i in 0..3{assert!((p1[i]-p0[i]-40.).abs()<1e-7,"Sine default +40 world units on native axis {i}");}
        let reopened=Document::parse(&authored.serialize().unwrap()).unwrap();assert_eq!(reopened,authored);
        eprintln!("Actual native library Sine created, three XYZ pointer wires committed; evaluated authored native positions {p0:?} -> {p1:?}");
        (authored,workflow,node)
    }
    fn actual_pointer_wired_sine_smooth_fixture()->(Document,wf::Workflow,String,String){
        let(d,w,object)=actual_pointer_wired_sine_xyz_fixture();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.replace_project(d);s.gpu_device_lost=Some("CPU-only actual Smooth library/wire".into());
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.session=s.session.session_id();s.authoring.nodes.workflows.legacy=false;
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1800.,1100.));
        let run=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|s.node_editor(ui));};
        let button=|p,pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let drag=|s:&mut Studio,from:egui::Pos2,to:egui::Pos2|{run(s,vec![egui::Event::PointerMoved(from),button(from,true)]);run(s,vec![egui::Event::PointerMoved(from+(to-from)*0.5)]);run(s,vec![egui::Event::PointerMoved(to)]);run(s,vec![button(to,false)]);run(s,vec![]);};
        s.authoring.nodes.workflows.search="Smooth Subdivision".into();run(&mut s,vec![]);run(&mut s,vec![]);
        let entry=ctx.data(|d|d.get_temp::<(Rect,Rect)>(egui::Id::new(("workflow-library-entry-hit-test","smooth_subdivision")))).expect("actual Smooth library row").0.center();
        let canvas=s.authoring.nodes.workflows.canvas_drop.unwrap().0;let before=s.session.revision();drag(&mut s,entry,canvas.min+egui::vec2(780.,270.));assert_eq!(s.session.revision(),before+1);
        let book=wf::read(s.session.document()).unwrap();let smooth=book.workflows[0].nodes.iter().find(|n|n.kind=="smooth_subdivision").unwrap().id.clone();
        s.authoring.nodes.workflows.search.clear();run(&mut s,vec![]);
        let port=|id:&str,label:&str,left:bool|ctx.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("workflow-port-test",id,label,left)))).unwrap();
        let before=s.session.revision();drag(&mut s,port(&object,"Geometry",false),port(&smooth,"Geometry",true));assert_eq!(s.session.revision(),before+1);
        let node=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("workflow-node-header-route-test",smooth.as_str())))).unwrap().center();
        run(&mut s,vec![egui::Event::PointerMoved(node),button(node,true)]);run(&mut s,vec![button(node,false)]);run(&mut s,vec![]);
        assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(smooth.as_str()));
        let d=s.session.document().clone();let graph=wf::read(&d).unwrap().workflows[0].clone();
        assert_eq!(graph.nodes.iter().find(|n|n.id==smooth).unwrap().inputs[0].as_ref().unwrap().node,object);
        assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
        (d,graph,smooth,object)
    }
    #[test]
    fn actual_sine_xyz_smooth_inherits_source_pose_clock_and_native_transport_cpu(){
        let(d,w,smooth,source)=actual_pointer_wired_sine_smooth_fixture();
        let before=d.serialize().unwrap();let GeometryMotionOwner::Unique(comp,layer)=geometry_upstream_motion_owner(&d,&w,&smooth)else{panic!("unique typed source");};
        let original=d.compositions.iter().find(|c|c.id==comp).unwrap().layers.iter().find(|l|l.id==layer).unwrap();
        assert_eq!(original.animation_nodes.len(),3);
        let clock=geometry_clock(&d,&w,&smooth);assert!(clock.temporal);assert_eq!(clock.rate,Time::new(30000,1001).unwrap());assert_eq!(clock,geometry_clock(&d,&w,&source));
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
        let at=|f:i64|{let t=clock.time(f);prepared_geometry(&d,&w,&dep(&d,&w,&smooth,1,t),&cache).unwrap().scene(orbit).unwrap()};
        let(a,ta)=at(0);let(b,tb)=at(8);
        let mesh=|doc:&Document|doc.composition().layers.iter().find(|l|l.visible&&l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))).unwrap().clone();
        let (ma,mb)=(mesh(&a),mesh(&b));
        assert_ne!(ma.object_transform,mb.object_transform);
        assert_eq!(evaluate::object_transform(&ma,ta).unwrap(),evaluate::object_transform(original,ta).unwrap());
        assert_eq!(evaluate::object_transform(&mb,tb).unwrap(),evaluate::object_transform(original,tb).unwrap());
        assert!(ma.animation_nodes.is_empty()&&mb.animation_nodes.is_empty()&&ma.tracks.is_empty()&&mb.tracks.is_empty(),"no duplicate authored motion keys/owners");
        assert_eq!(a.composition().fps,clock.rate);assert_eq!(b.composition().duration,d.composition().duration);
        let camera=|doc:&Document|doc.composition().layers.iter().find(|l|l.visible&&l.camera.is_some()).unwrap().object_transform.clone();
        assert_eq!(camera(&a),camera(&b),"fixed camera fit, not refit to moving source");
        assert_eq!(d.serialize().unwrap(),before);
        let mut ambiguous=w.clone();let mut n=wf::new_node(&ambiguous,"primitive_source");let local=n.id.clone();ambiguous.nodes.push(n.clone());
        n=wf::new_node(&ambiguous,"boolean_geometry");let id=n.id.clone();n.inputs[0]=Some(wf::Link{node:smooth.clone(),port:"Geometry".into()});n.inputs[1]=Some(wf::Link{node:local,port:"Geometry".into()});ambiguous.nodes.push(n);
        assert_eq!(geometry_upstream_motion_owner(&d,&ambiguous,&id),GeometryMotionOwner::Ambiguous);
        // Actual Object Viewer transport pointer events on the selected Smooth.
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.selected=Some(smooth.clone());s.authoring.nodes.workflows.session=s.session.session_id();
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::NodeEditor;s.gpu_device_lost=Some("CPU-only actual Smooth transport".into());
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,620.));
        let draw=|s:&mut Studio,events|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|ui|s.node_canvas_viewer(ui));};
        let click=|s:&mut Studio,p|{let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};draw(s,vec![egui::Event::PointerMoved(p),event(true)]);draw(s,vec![event(false)]);};
        let snap=s.session.snapshot();draw(&mut s,vec![]);draw(&mut s,vec![]);
        let play=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("viewer-transport-button","Play geometry preview (Space)")))).unwrap().center();click(&mut s,play);assert!(s.node_viewer_playing());
        s.authoring.nodes.workflows.canvas_state.geometry_inspection.playback=Some((Instant::now()-Duration::from_millis(800),0));draw(&mut s,vec![]);
        assert!(s.authoring.nodes.workflows.canvas_state.geometry_inspection.frame>=23);
        let pause=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("viewer-transport-button","Pause geometry preview")))).unwrap().center();click(&mut s,pause);assert!(!s.node_viewer_playing());
        let ruler=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("node-geometry-viewer-ruler"))).unwrap();click(&mut s,ruler.center());draw(&mut s,vec![]);
        let state=&s.authoring.nodes.workflows.canvas_state.geometry_inspection;assert!((state.frame-60).abs()<=3);
        assert_eq!(state.clock.unwrap().1.rate,Time::new(30000,1001).unwrap());assert_eq!(s.session.revision(),snap.revision);assert_eq!(s.session.document(),&snap.document);
    }
    #[test]
    #[ignore="exclusive native GPU: actual Sine XYZ downstream Smooth rendered poses"]
    fn native_downstream_smooth_sine_actual_pixels_and_camera(){
        let(d,w,smooth,_)=actual_pointer_wired_sine_smooth_fixture();let clock=geometry_clock(&d,&w,&smooth);
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let mut orbit=alpha::ItemOrbit::default();orbit.shaded=false;
        let render=|f:i64,orbit:alpha::ItemOrbit|{let t=clock.time(f);geometry_preview_work(&d,&w,&dep(&d,&w,&smooth,1,t),&cache,orbit,&||false,|scene,t|aetherflow_headless::render::at_time_gpu_preview_cancelable(scene,t,1,&||false).map_err(|e|e.to_string())?.readback_image().map(|image|image.pixels).map_err(|e|e.to_string())).unwrap()};
        let a=render(0,orbit);let b=render(8,orbit);assert!(a.iter().any(|p|p[3]>0.));assert!(b.iter().any(|p|p[3]>0.));assert_ne!(a,b,"actual downstream Sine pose changes pixels");assert_eq!(render(0,orbit),a);
        orbit.yaw+=40.;assert_ne!(render(8,orbit),b);
    }
    #[test]
    fn actual_library_sine_xyz_pointer_wires_are_native_animated_geometry(){
        let(d,w,node)=actual_pointer_wired_sine_xyz_fixture();
        let clock=geometry_clock(&d,&w,&node);assert!(clock.temporal);assert_eq!(clock.rate,Time::new(30000,1001).unwrap());
    }
    #[test]
    #[ignore="Native exclusive GPU lease required; matched real worker cadence"]
    fn native_geometry_sustained_playback_orbit_cadence_before_after(){
        use std::sync::{Mutex,atomic::AtomicUsize};
        let gpu=aetherflow_headless::gpu_context::shared().unwrap();
        let readback=|tex:&GeometryDisplay|{
            let stride=tex.width()*4;let size=u64::from(stride)*u64::from(tex.height());
            let buffer=gpu.device.create_buffer(&wgpu::BufferDescriptor{label:Some("settled orbit pixels"),size,usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
            let mut encoder=gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor{label:Some("settled orbit copy")});
            encoder.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:tex.texture(),mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},wgpu::TexelCopyBufferInfo{buffer:&buffer,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:Some(tex.height())}},wgpu::Extent3d{width:tex.width(),height:tex.height(),depth_or_array_layers:1});
            let submission=gpu.queue.submit([encoder.finish()]);let(tx,rx)=mpsc::channel();buffer.slice(..).map_async(wgpu::MapMode::Read,move|r|{let _=tx.send(r);});
            gpu.device.poll(wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();rx.recv().unwrap().unwrap();let pixels=buffer.slice(..).get_mapped_range().unwrap().to_vec();buffer.unmap();pixels
        };
        let run=|d:&Document,w:&wf::Workflow,node:&str,t:Time,advance:bool|{
            let d=Arc::new(d.clone());let w=Arc::new(w.clone());let clock=geometry_clock(&d,&w,node);assert!(clock.temporal);
            let mut state=GeometryInspectionState::default();state.orbit.shaded=false;state.frame=clock.frame(t);
            let mut renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,wgpu::TextureFormat::Rgba8Unorm,Default::default());
            let mut id=None;let mut displayed=None::<(GeometryPreviewKey,GeometryDisplay)>;let mut shown_times=Vec::<Time>::new();
            let jobs=Arc::new(AtomicUsize::new(0));let metrics=Arc::new(Mutex::new(Vec::<(bool,f64)>::new()));
            let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,650.));let center=screen.center();
            let mut step=|events:Vec<egui::Event>,drag:bool,state:&mut GeometryInspectionState|{
                let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|{state.orbit.interact(ui,ui.available_rect_before_wrap());});});
                state.tick(clock);let mut dependency=dep(&d,&w,node,1,clock.time(state.frame));let mut key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};let allow=state.orbit.dragging();
                let completed=state.poll_progressive_result(&key,allow);
                let mut update=false;
                if let Some((done,result))=completed{let (out,caps,modifier)=result.unwrap();assert!(caps.is_empty());assert!(modifier.is_none());state.store_output(done.clone(),out.clone());
                    if let Some(id)=id{renderer.update_egui_texture_from_wgpu_texture(&gpu.device,out.view(),wgpu::FilterMode::Linear,id);}
                    else{id=Some(renderer.register_native_texture(&gpu.device,out.view(),wgpu::FilterMode::Linear));}
                    if drag{shown_times.push(done.dependency.time);}displayed=Some((done,out));update=true;
                }
                if advance&&state.advance_completed_playback(clock){dependency=dep(&d,&w,node,1,clock.time(state.frame));key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};}
                state.cancel_superseded_pose(&key,allow);
                if state.pending.is_none()&&state.key.as_ref()!=Some(&key){
                    state.key=Some(key.clone());let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);let cancel=Arc::new(AtomicBool::new(false));state.cancel=Some(cancel.clone());
                    let doc=d.clone();let workflow=w.clone();let dep=dependency.clone();let cache=state.bases.clone();let key=key.clone();let orbit=state.orbit;let jobs=jobs.clone();let metrics=metrics.clone();
                    jobs.fetch_add(1,Ordering::AcqRel);
                    std::thread::spawn(move||{let start=Instant::now();let cancelled=||cancel.load(Ordering::Acquire);
                        let result=geometry_preview_work(&doc,&workflow,&dep,&cache,orbit,&cancelled,|scene,t|render_node_canvas_preview_frame(scene,t,1,[512,512],&cancelled).map(|(image,_)|(image,vec![],None)));
                        metrics.lock().unwrap().push((result.is_ok(),start.elapsed().as_secs_f64()*1000.));let _=tx.send((key,result));});
                }
                let exact=displayed.as_ref().is_some_and(|(k,_)|k==&key);let _=drag;(update,exact)
            };
            // Warm first exact native image, pipeline and prepared scene; both
            // policy runs start at the same rendered pose and preserved time.
            let start=Instant::now();while !step(vec![],false,&mut state).1{assert!(start.elapsed()<Duration::from_secs(10));std::thread::sleep(Duration::from_millis(2));}
            let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
            state.playback=Some((Instant::now(),state.frame));step(vec![egui::Event::PointerMoved(center),button(center,true)],true,&mut state);
            let started=Instant::now();let mut arrivals=Vec::new();let mut end=started;
            let mut final_pos=center;
            for i in 1..=60{
                let deadline=started+Duration::from_secs_f64(i as f64/60.);if let Some(wait)=deadline.checked_duration_since(Instant::now()){std::thread::sleep(wait);}
                final_pos=center+egui::vec2(i as f32*3.,(i as f32*0.12).sin()*25.);
                if step(vec![egui::Event::PointerMoved(final_pos)],true,&mut state).0{arrivals.push(started.elapsed().as_secs_f64()*1000.);}
                end=Instant::now();
            }
            state.playback=None;state.frame=60;let release=Instant::now();let mut exact=step(vec![button(final_pos,false)],false,&mut state).1;
            while !exact{assert!(release.elapsed()<Duration::from_secs(10));std::thread::sleep(Duration::from_millis(2));exact=step(vec![],false,&mut state).1;}
            let settled=release.elapsed().as_secs_f64()*1000.;drop(step);
            let display=displayed.unwrap();assert_eq!(display.0.orbit,state.orbit.key());assert!(state.pending.is_none());
            let mut gaps=vec![];let mut prev=0.;for x in &arrivals{gaps.push(*x-prev);prev=*x;}gaps.push((end-started).as_secs_f64()*1000.-prev);
            let longest=gaps.into_iter().fold(0.,f64::max);
            let measurements=metrics.lock().unwrap();let success=measurements.iter().filter(|(ok,_)|*ok).count();
            eprintln!("MIXED advance={advance} drag_ms={:.2} updates={} first_ms={:?} max_gap_ms={longest:.2} exact_release_ms={settled:.2} jobs={} worker_success={success} native_worker_ms={:?}",(end-started).as_secs_f64()*1000.,arrivals.len(),arrivals.first(),jobs.load(Ordering::Acquire),measurements.iter().map(|(_,ms)|*ms).fold(0.,f64::max));
            let unique=shown_times.iter().enumerate().filter(|(i,t)|!shown_times[..*i].contains(t)).count();
            eprintln!("MIXED unique authored times={unique}, first={:?}, last={:?}",shown_times.first(),shown_times.last());
            (arrivals.len(),longest,settled,readback(&display.1),unique)
        };
        let(d,w,node)=actual_pointer_wired_sine_xyz_fixture();
        let clock=geometry_clock(&d,&w,&node);let t=clock.time(15);
        let old=run(&d,&w,&node,t,false);let new=run(&d,&w,&node,t,true);
        assert_eq!(old.3,new.3,"paused exact latest camera and frame60 display bytes");
        assert!(old.4<=2,"R65 keeps rendering the same time while orbiting");
        assert!(new.4>=15,"new scheduler must present many distinct authored times while rotating");
        eprintln!("MIXED SUMMARY pose updates {} -> {}; authored distinct times {} -> {}; longest gap {:.2} -> {:.2}ms; exact pause/scrub {:.2} -> {:.2}ms; {} identical bytes",old.0,new.0,old.4,new.4,old.1,new.1,old.2,new.2,new.3.len());
    }
    #[test]
    fn combined_playback_orbit_clock_advances_immediately_after_worker_retirement(){
        let(d,w,node,_,_)=animated_owner_fixture();let clock=geometry_clock(&d,&w,&node);
        let mut state=GeometryInspectionState::default();state.frame=15;
        let (_tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);
        state.playback=Some((Instant::now()-Duration::from_millis(700),15));
        // Exact R65 ordering freezes at 15 if every draw begins pending.
        state.tick(clock);assert_eq!(state.frame,15);
        assert!(!state.advance_completed_playback(clock));
        state.pending=None;
        state.orbit.yaw+=12.;
        assert!(state.advance_completed_playback(clock));let first=state.frame;assert!(first>=35);
        let (_tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.orbit.yaw+=20.;
        state.playback=Some((Instant::now()-Duration::from_millis(1100),15));
        state.tick(clock);assert_eq!(state.frame,first);
        state.pending=None;assert!(state.advance_completed_playback(clock));assert!(state.frame>=47);
        // Pause/scrub keeps the actual chosen frame. Never turn an old
        // temporal render into a compatible camera-only completion.
        state.playback=None;state.frame=23;assert!(!state.advance_completed_playback(clock));assert_eq!(state.frame,23);
        let old=GeometryPreviewKey{dependency:dep(&d,&w,&node,1,clock.time(first)),orbit:alpha::ItemOrbit::default().key()};
        let latest=GeometryPreviewKey{dependency:dep(&d,&w,&node,1,clock.time(state.frame)),orbit:state.orbit.key()};
        assert!(!old.can_finish(&latest,true));
    }
    #[test]
    fn native_geometry_preview_latest_key_cancellation_and_disconnected_worker(){
        let(d,w,extrude,smooth)=extrude_fixture(editor::blank());let t=Time::new(0,1).unwrap();
        let old=GeometryPreviewKey{dependency:dep(&d,&w,&extrude,1,t),orbit:alpha::ItemOrbit::default().key()};
        let new=GeometryPreviewKey{dependency:dep(&d,&w,&smooth,1,t),orbit:alpha::ItemOrbit::default().key()};
        let mut state=GeometryInspectionState::default();
        let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.key=Some(old.clone());
        state.cancel=Some(Arc::new(AtomicBool::new(false)));
        tx.send((old.clone(),Err("stale old worker".into()))).unwrap();
        assert!(state.poll_result(&new).is_none());assert!(state.pending.is_none()&&state.key.is_none());
        let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.key=Some(new.clone());state.cancel=Some(Arc::new(AtomicBool::new(true)));
        tx.send((new.clone(),Err("cancelled same key".into()))).unwrap();
        assert!(state.poll_result(&new).is_none());assert!(state.pending.is_none()&&state.key.is_none());
        let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.key=Some(new.clone());state.cancel=Some(Arc::new(AtomicBool::new(false)));
        assert!(state.poll_result(&new).is_none());assert!(state.pending.is_some());
        tx.send((new.clone(),Err("current native worker result".into()))).unwrap();
        assert!(matches!(state.poll_result(&new),Some(Err(e))if e=="current native worker result"));
        let(tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.key=Some(new.clone());drop(tx);
        assert!(state.poll_result(&new).is_none());assert!(state.pending.is_none()&&state.key.is_none());
    }
    #[test]
    fn native_geometry_viewer_draws_share_revision_and_keep_prepared_cache_across_selection(){
        let(d,w,extrude,smooth)=extrude_fixture(editor::blank());
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.selected=Some(extrude.clone());s.authoring.nodes.workflows.session=s.session.session_id();
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::NodeEditor;
        s.gpu_device_lost=Some("CPU-only actual native UI fixture".into());
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(700.,500.));
        let draw=|s:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.node_canvas_viewer(ui));});out.textures_delta.clear();};
        let original=s.session.shared_document();let revision=s.session.revision();
        draw(&mut s,vec![]);let cache=s.authoring.nodes.workflows.canvas_state.geometry_inspection.bases.clone();
        let key=dep(&original,&w,&extrude,revision,Time::new(0,1).unwrap());
        let base=prepared_geometry(&original,&w,&key,&cache).unwrap();assert_eq!(cache.lock().unwrap().pure_builds,1);
        let mut times=vec![];for _ in 0..8{let started=Instant::now();assert!(s.smart_viewer_is_node());draw(&mut s,vec![]);times.push(started.elapsed().as_secs_f64()*1000.);}
        s.authoring.nodes.workflows.selected=Some(smooth.clone());draw(&mut s,vec![]);
        assert!(Arc::ptr_eq(&cache,&s.authoring.nodes.workflows.canvas_state.geometry_inspection.bases));
        s.authoring.nodes.workflows.selected=Some(extrude);draw(&mut s,vec![]);
        assert!(Arc::ptr_eq(&base,&prepared_geometry(&original,&w,&key,&cache).unwrap()));
        assert!(Arc::ptr_eq(&original,&s.session.shared_document()));assert_eq!(s.session.revision(),revision);
        eprintln!("GEOMETRY actual native unchanged UI redraw ms {:?}",times);
    }
    #[test]
    #[ignore="Native Metal geometry inspector parity/timing; explicit GPU lease required"]
    fn actual_cached_extrude_smooth_layout_and_orbit_native_raw_parity(){
        let(d,w,extrude,smooth)=extrude_fixture(editor::blank());let before=d.serialize().unwrap();
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let t=Time::new(0,1).unwrap();
        let mut layout=alpha::ItemOrbit::default();layout.shaded=false;
        let mut orbit=layout;orbit.yaw=145.;orbit.wireframe=true;
        let render=|scene:&Document|aetherflow_headless::render::at_time_gpu_preview_cancelable(scene,t,1,&||false).unwrap().readback_image().unwrap().pixels;
        for(node,view) in [(&extrude,layout),(&smooth,layout),(&smooth,orbit),(&extrude,layout)]{
            let start=Instant::now();let baseline=old_scene(&d,&w,node,view,t).0;let raw=render(&baseline);let old_ms=start.elapsed().as_secs_f64()*1000.;
            let start=Instant::now();let scene=prepared_geometry_policy(&d,&w,&dep(&d,&w,node,1,t),&cache,false).unwrap().scene(view).unwrap().0;let candidate=render(&scene);let new_ms=start.elapsed().as_secs_f64()*1000.;
            assert_eq!(raw,candidate);assert!(candidate.iter().any(|p|p[3]>0.5));eprintln!("GEOMETRY native {node}, orbit={} old={old_ms:.3}ms exact cached={new_ms:.3}ms",view.key());
        }
        // Exercise the actual GPU display cache object with the same native
        // render + display preparation used by the live worker, not a mock.
        let dependency=dep(&d,&w,&smooth,1,t);
        let scene=prepared_geometry_policy(&d,&w,&dependency,&cache,false).unwrap().scene(layout).unwrap().0;
        let key=GeometryPreviewKey{dependency:dependency.clone(),orbit:layout.key()};
        let start=Instant::now();
        let(display,report)=render_node_canvas_preview_frame(&scene,t,1,[512,512],&||false).unwrap();
        eprintln!("GEOMETRY actual worker render/display {:.3}ms, native renderer {:.3}ms",start.elapsed().as_secs_f64()*1000.,report.telemetry.render_wall_ms);
        let mut state=GeometryInspectionState::default();
        state.scope("first");state.store_output(key.clone(),display.clone());state.scope("other");state.scope("first");
        let start=Instant::now();let cached=state.get_output(&key).unwrap();assert!(Arc::ptr_eq(&cached,&display));eprintln!("GEOMETRY resident exact display reselect {:.3}ms",start.elapsed().as_secs_f64()*1000.);
        let mut different=key.clone();different.dependency.revision+=1;assert!(state.get_output(&different).is_none());
        assert_eq!(d.serialize().unwrap(),before);
    }
    #[test]
    fn exact_selected_live_output_and_intermediate_geometry_are_non_destructive(){
        let(d,w,out,raw,smooth)=fixture();
        let before=d.serialize().unwrap();
        for node in [&out,&raw]{
            let owner=aetherflow_headless::live_geometry_output::owner(&d,&w.id,node).unwrap();
            let (src,c,l)=geometry_inspection_source(&d,&w,node).unwrap();assert_eq!(src,d);assert_eq!((c.clone(),l.clone()),(owner.composition.clone(),owner.layer.clone()));
            let original=d.compositions.iter().find(|c|c.id==owner.composition).unwrap().layers.iter().find(|x|x.id==owner.layer).unwrap();
            let (view,_)=alpha::inspection_mesh_scene(&src,&c,&std::collections::BTreeSet::from([l.clone()]),Default::default(),Time::new(0,1).unwrap()).unwrap();
            let target=view.composition().layers.iter().find(|x|x.id==l).unwrap();
            assert_eq!(target.source,original.source);assert_eq!(target.material,original.material);
            assert_eq!(view.composition().layers.iter().filter(|x|x.visible&&x.source.as_ref().is_some_and(|id|view.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))).count(),1);
        }
        let (ephemeral,c,l)=geometry_inspection_source(&d,&w,&smooth).unwrap();
        assert_ne!(c,d.composition().id);
        let layer=ephemeral.composition().layers.iter().find(|x|x.id==l).unwrap();
        assert!(layer.scene_3d);let item=ephemeral.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();
        assert_eq!(aetherflow_headless::primitives::source_geometry_at(&ephemeral,item,Time::new(0,1).unwrap()).unwrap().1.len(),192);
        assert_eq!(d.serialize().unwrap(),before);
    }
    fn animated_owner_fixture()->(Document,wf::Workflow,String,String,String){
        use aetherflow_headless::{animation_nodes::Mode,document::LayerTiming};
        let(mut d,l)=aetherflow_headless::starter::default_cube().unwrap();
        let c=d.composition().id.clone();d.composition_mut().fps=Time::new(30000,1001).unwrap();d.composition_mut().duration=Time::new(4,1).unwrap();editor::feature(&mut d,"layer-timing.v1");
        // Native source comp differs from the active Timeline clock below.
        d.composition_mut().layers.iter_mut().find(|v|v.id==l).unwrap().timing=Some(LayerTiming{start:Time::new(1,2).unwrap(),in_point:Time::new(1,2).unwrap(),out_point:Time::new(3,1).unwrap()});
        let mut other=d.composition().clone();other.id="other-view-clock".into();other.name="Other Timeline".into();other.fps=Time::new(24,1).unwrap();other.layers.clear();other.layer_order.clear();
        d.compositions.push(other);d.active_composition=Some("other-view-clock".into());editor::feature(&mut d,"composition-instances.v1");
        let mut w=wf::new_workflow("animated-native-owner","Animated 3D Object");
        let mut object=wf::new_node(&w,"object_layer");wf::bind(&d,&mut object,&c).unwrap();wf::bind_object_layer(&d,&mut object,Some(&l)).unwrap();
        let id=object.id.clone();w.nodes.push(object);
        for(port,from,to)in[("Position X",0.,45.),("Rotation Y",0.,70.),("Scale Z",1.,1.6)]{
            let mut node=wf::new_node(&w,"animation_linear");let motion=node.motion.as_mut().unwrap();motion.mode=Mode::Absolute;
            // Position stays centered at the source authored cube origin.
            if port=="Position X"{motion.from=960.;motion.to=1005.;}else{motion.from=from;motion.to=to;}
            motion.start=0.;motion.end=3.;let src=node.id.clone();w.nodes.push(node);
            let i=wf::inputs(w.nodes.iter().find(|n|n.id==id).unwrap()).iter().position(|p|*p==port).unwrap();
            wf::connect_in_document(&d,&mut w,&id,i,Some(wf::Link{node:src,port:"Motion".into()})).unwrap();
        }
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();
        (d,w,id,c,l)
    }
    #[test]
    fn geometry_animation_exact_owner_clock_pose_trim_stable_camera_no_authoring(){
        let(d,w,node,comp,layer)=animated_owner_fixture();let before=d.serialize().unwrap();
        let clock=geometry_clock(&d,&w,&node);assert!(clock.temporal);assert_eq!(clock.rate,Time::new(30000,1001).unwrap());assert_eq!(clock.last,119);assert_eq!(clock.fit_frame,15);
        let t0=clock.time(15);let t1=clock.time(60);assert_eq!(t0,Time::new(1001,2000).unwrap());assert_eq!(t1,Time::new(1001,500).unwrap());
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));
        let a=prepared_geometry(&d,&w,&dep(&d,&w,&node,1,t0),&cache).unwrap();let b=prepared_geometry(&d,&w,&dep(&d,&w,&node,1,t1),&cache).unwrap();
        let(va,ta)=a.scene(Default::default()).unwrap();let(vb,tb)=b.scene(Default::default()).unwrap();
        assert_eq!((ta,tb),(t0,t1));assert_eq!(va.composition().id,comp);assert_eq!(vb.composition().id,comp);
        let l=|v:&Document|v.composition().layers.iter().find(|l|l.id==layer).unwrap().clone();
        let original=d.compositions.iter().find(|c|c.id==comp).unwrap().layers.iter().find(|l|l.id==layer).unwrap();
        assert_eq!(l(&va).timing,original.timing);assert_eq!(l(&vb).timing,original.timing);assert_eq!(l(&va).animation_nodes.len(),3);
        let p0=evaluate::object_transform(&l(&va),ta).unwrap().unwrap();let p1=evaluate::object_transform(&l(&vb),tb).unwrap().unwrap();
        assert_ne!(p0.position,p1.position);assert_ne!(p0.rotation,p1.rotation);assert_ne!(p0.scale,p1.scale);
        assert_eq!(p1,evaluate::object_transform(original,t1).unwrap().unwrap());
        assert!(!evaluate::layer_enabled(&l(&va),Time::new(0,1).unwrap()));assert!(evaluate::layer_enabled(&l(&va),ta));
        let camera=|v:&Document|v.composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).unwrap().clone();
        assert_eq!(camera(&va),camera(&vb),"view does not follow the moving object between ticks");
        assert_eq!(d.serialize().unwrap(),before);assert_eq!(d.composition().id,"other-view-clock");
        // At high authored FPS, don't perpetually cancel the exact enqueued
        // frame before its native worker can return.
        let mut state=GeometryInspectionState::default();state.frame=15;state.playback=Some((Instant::now()-Duration::from_millis(900),15));
        let(_tx,rx)=mpsc::sync_channel(1);state.pending=Some(rx);state.tick(clock);assert_eq!(state.frame,15);
        state.pending=None;state.tick(clock);assert!(state.frame>=41);

    }
    #[test]
    #[ignore="Native GPU lease required; actual animation viewer frames"]
    fn geometry_animation_actual_gpu_exact_owner_samples_and_restore(){
        let(d,w,node,_,_)=animated_owner_fixture();let before=d.serialize().unwrap();let clock=geometry_clock(&d,&w,&node);
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));
        let render=|f:i64|{
            let time=clock.time(f);let p=prepared_geometry(&d,&w,&dep(&d,&w,&node,1,time),&cache).unwrap();
            let(scene,t)=p.scene(Default::default()).unwrap();
            aetherflow_headless::render::at_time_gpu_preview_cancelable(&scene,t,1,&||false).unwrap().readback_image().unwrap()
        };
        let a=render(15);let b=render(60);assert!(a.pixels.iter().any(|p|p[3]>0.));assert!(b.pixels.iter().any(|p|p[3]>0.));assert_ne!(a.pixels,b.pixels);assert_eq!(render(15).pixels,a.pixels);
        let trimmed=render(0);assert!(trimmed.pixels.iter().all(|p|p[3]==0.));
        assert_eq!(d.serialize().unwrap(),before);
        if let Some(dir)=std::env::var_os("AFS_GEOMETRY_PLAYBACK_PROOF_DIR"){
            let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
            for(name,image)in[("frame15",&a),("frame60",&b),("before-trim",&trimmed)]{
                let bytes=aetherflow_headless::export::image_bytes(image,aetherflow_headless::export::ImageFormat::Png8,None).unwrap();std::fs::write(dir.join(format!("{name}.png")),bytes).unwrap();
            }
        }
    }
    #[test]
    fn geometry_animation_actual_play_pause_scrub_pointer_uses_owner_rate(){
        let(d,w,node,_,_)=animated_owner_fixture();let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.selected=Some(node);s.authoring.nodes.workflows.session=s.session.session_id();
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::NodeEditor;s.frame=41;
        assert!(s.smart_viewer_is_node());s.gpu_device_lost=Some("pointer-only test; no GPU lease".into());
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,620.));
        let draw=|s:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.node_canvas_viewer(ui));});out.textures_delta.clear();};
        let click=|s:&mut Studio,p|{let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};draw(s,vec![egui::Event::PointerMoved(p),event(true)]);draw(s,vec![event(false)]);};
        let snap=s.session.snapshot();draw(&mut s,vec![]);let orbit=s.authoring.nodes.workflows.canvas_state.geometry_inspection.orbit.key();
        assert_eq!(s.authoring.nodes.workflows.canvas_state.geometry_inspection.frame,15);
        let play=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("viewer-transport-button","Play geometry preview (Space)")))).unwrap().center();click(&mut s,play);
        assert!(s.node_viewer_playing());
        s.authoring.nodes.workflows.canvas_state.geometry_inspection.playback=Some((Instant::now()-Duration::from_millis(800),15));
        draw(&mut s,vec![]);assert!(s.authoring.nodes.workflows.canvas_state.geometry_inspection.frame>=38);
        let pause=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("viewer-transport-button","Pause geometry preview")))).unwrap().center();click(&mut s,pause);assert!(!s.node_viewer_playing());
        let ruler=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("node-geometry-viewer-ruler"))).unwrap();click(&mut s,ruler.center());draw(&mut s,vec![]);
        let state=&s.authoring.nodes.workflows.canvas_state.geometry_inspection;assert!((state.frame-60).abs()<=3);
        assert_eq!(state.clock.unwrap().1.rate,Time::new(30000,1001).unwrap());assert_eq!(state.orbit.key(),orbit);
        assert_eq!(s.frame,41);assert_eq!(s.session.revision(),snap.revision);assert_eq!(s.session.snapshot().document,snap.document);
        s.toggle_node_viewer_playback();assert!(s.node_viewer_playing());s.cancel_node_canvas_pending_for_route_exit();assert!(!s.node_viewer_playing());
    }
    #[test]
    fn geometry_animation_real_extrude_depth_uses_workflow_clock(){
        use aetherflow_headless::document::{Track,Key};
        let(mut d,shape,_)=aetherflow_headless::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[80.,60.]).unwrap();
        let mut w=wf::new_workflow("native-animated-profile","Animated native profile");
        let mut src=wf::new_node(&w,"project_source");wf::bind(&d,&mut src,&shape).unwrap();let id=src.id.clone();w.nodes.push(src);
        let mut ext=wf::new_node(&w,"profile_extrude");let ext_id=ext.id.clone();
        ext.modeling=Some(aetherflow_headless::modeling_nodes::Settings::ProfileExtrude{depth:10.,animation:Some(Track{property:"depth".into(),interpolation:"linear".into(),keys:vec![Key{time:Time::new(0,1).unwrap(),value:serde_json::json!(10.),tangents:None},Key{time:Time::new(1,1).unwrap(),value:serde_json::json!(80.),tangents:None}]}),side_tint:[1.;3]});w.nodes.push(ext);
        wf::connect_in_document(&d,&mut w,&ext_id,0,Some(wf::Link{node:id,port:"Profile".into()})).unwrap();
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let clock=geometry_clock(&d,&w,&ext_id);assert!(clock.temporal);assert_eq!(clock.rate,Time::new(w.fps as i64,1).unwrap());
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));
        let frames=[0,w.fps as i64].map(|f|prepared_geometry(&d,&w,&dep(&d,&w,&ext_id,1,clock.time(f)),&cache).unwrap());
        let mesh=|base:&alpha::PreparedMeshInspection|{
            let d=&base.document;let l=d.composition().layers.iter().find(|l|l.visible&&l.scene_3d&&l.source.is_some()).unwrap();let a=d.assets.iter().find(|a|Some(&a.id)==l.source.as_ref()).unwrap();
            let(_,time)=base.scene(Default::default()).unwrap();aetherflow_headless::primitives::source_geometry_at(d,a,time).unwrap()
        };
        assert_ne!(mesh(&frames[0]),mesh(&frames[1]));
    }

    fn modifier_handle_fixture(kind:&str)->(Document,wf::Workflow,String,String){
        let(mut d,_)=aetherflow_headless::starter::default_cube().unwrap();
        let mut w=wf::new_workflow("native-modifier-handles","Native Modifier Handles");
        let mut n=wf::new_node(&w,"primitive_source");n.primitive_source.as_mut().unwrap().dimensions=[140.,160.,120.];let src=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,kind);
        if kind=="twist_geometry"{if let Some(aetherflow_headless::modeling_nodes::Settings::Deform{step})=&mut n.modeling{step.rotation=[30.,0.,0.];step.lower=-65.;step.upper=65.;step.angle=25.;step.subdivisions=3;}}
        else{ModifierValue::Bevel(5.).set(&mut n).unwrap();}
        let modifier=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
        for(to,from)in[(&modifier,&src),(&out,&modifier)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(d,_)=aetherflow_headless::live_geometry_output::create(&d,&w.id,&out).unwrap();
        (d,w,modifier,out)
    }
    #[test]
    #[ignore="exclusive native GPU; actual scalar Inspector pointer and projected draft parity"]
    fn native_inspector_scalar_draft_actual_pointer_display_cadence(){
        use aetherflow_headless::{gpu_context,gpu_backend};
        let gpu=gpu_context::shared().unwrap();let backends=gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        for(kind,field)in [("twist_geometry","geometry-numeric-angle-rect"),("edge_bevel","geometry-numeric-bevel-rect")]{
            let base=std::env::var_os("AF_GEOMETRY_INSPECTION_HEAVY").map(|p|storage::open(std::path::Path::new(&p)).unwrap()).unwrap_or_else(editor::blank);
            let mut d=base;let mut w=wf::new_workflow("qa-live-scalar-actual","Native scalar actual");
            let mut raw=wf::new_node(&w,"primitive_source");raw.position=[30.,40.];raw.primitive_source.as_mut().unwrap().dimensions=[160.,180.,130.];let source=raw.id.clone();w.nodes.push(raw);
            let mut n=wf::new_node(&w,kind);n.position=[310.,40.];let node=n.id.clone();w.nodes.push(n);let mut out=wf::new_node(&w,"geometry_output");out.position=[590.,40.];let sink=out.id.clone();w.nodes.push(out);
            wf::connect_in_document(&d,&mut w,&node,0,Some(wf::Link{node:source,port:"Geometry".into()})).unwrap();wf::connect_in_document(&d,&mut w,&sink,0,Some(wf::Link{node:node.clone(),port:"Geometry".into()})).unwrap();
            let mut book=wf::read(&d).unwrap();book.workflows.push(w.clone());wf::store(&mut d,&book).unwrap();let w=wf::read(&d).unwrap().workflows.into_iter().find(|x|x.id==w.id).unwrap();
            let target_format=wgpu::TextureFormat::Rgba8Unorm;let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
            let state=eframe::egui_wgpu::RenderState{instance:instance.clone(),adapter:adapter.clone(),available_adapters:adapters.clone(),device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY};
            let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d.clone()).unwrap();s.gpu_render_state=Some(state);
            s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.selected=Some(node.clone());s.authoring.nodes.workflows.session=s.session.session_id();s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::NodeEditor;
            let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(2100.,1100.));
            let draw=|s:&mut Studio,events:Vec<egui::Event>|{let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|root|{
                egui::Panel::left("actual-native-geometry-inspector").exact_size(1400.).show(root,|ui|s.node_editor(ui));
                egui::CentralPanel::default().show(root,|ui|s.node_canvas_viewer(ui));
            });out.textures_delta.clear();};
            draw(&mut s,vec![]);let warm=Instant::now();
            while s.authoring.nodes.workflows.canvas_state.geometry_inspection.texture.is_none(){draw(&mut s,vec![]);assert!(warm.elapsed()<Duration::from_secs(10),"actual base geometry preview: {}",s.status);std::thread::sleep(Duration::from_millis(4));}
            let before=s.session.snapshot();let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(field))).unwrap().center();
            let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
            draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);
            let started=Instant::now();let mut poses=vec![];let mut current=p;let mut last=None;let mut gaps=vec![];let mut prior=started;
            for i in 1..=60{let deadline=started+Duration::from_secs_f64(i as f64/60.);if let Some(wait)=deadline.checked_duration_since(Instant::now()){std::thread::sleep(wait);}
                current=p+egui::vec2(i as f32*1.5,0.);draw(&mut s,vec![egui::Event::PointerMoved(current)]);
                let state=&s.authoring.nodes.workflows.canvas_state.geometry_inspection;
                if state.modifier_draft.texture.is_some(){if let Some((value,_))=state.modifier_draft.accepted.as_ref(){
                    if last!=Some(*value){poses.push(*value);gaps.push(prior.elapsed().as_secs_f64()*1000.);prior=Instant::now();last=Some(*value);}
                }}
                assert_eq!(s.session.revision(),before.revision);
            }
            let desired=s.authoring.nodes.workflows.inspector_modifier_draft.as_ref().unwrap().value;
            assert!(poses.len()>=3,"actual native scalar updates {} for {kind}: {}",poses.len(),s.status);
            let drag_elapsed=started.elapsed().as_secs_f64()*1000.;
            let dep=dep(&before.document,&w,&node,1,Time::new(0,1).unwrap());
            let release=Instant::now();draw(&mut s,vec![button(current,false)]);
            let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1);assert_eq!(after.document,modifier_candidate(&before.document,&w.id,&node,desired,dep.time).unwrap());
            let committed=Instant::now();while s.authoring.nodes.workflows.canvas_state.geometry_inspection.displayed.as_ref().is_none_or(|k|k.revision!=after.revision){draw(&mut s,vec![]);assert!(committed.elapsed()<Duration::from_secs(10));std::thread::sleep(Duration::from_millis(4));}
            let exact_release_ms=release.elapsed().as_secs_f64()*1000.;
let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
            let raw=|scene:&Document,t:Time|Ok(aetherflow_headless::render::at_time_gpu_preview_cancelable(scene,t,1,&||false).unwrap().readback_image().unwrap().pixels);
            // Separate raw parity gate uses the exact same camera/quality for
            // projected selected branch and prior full native draft.
            let(_,full)=native_geometry_draft_work(&before.document,&w,&dep,&cache,orbit,||modifier_candidate(&before.document,&w.id,&node,desired,dep.time),&||false,raw).unwrap();
            let(commit,projected)=modifier_draft_work(&before.document,&w,&dep,&cache,orbit,desired,&||false,raw).unwrap();assert!(commit.is_none());assert_eq!(full,projected,"actual native raw full vs projected");
            eprintln!("SCALAR ACTUAL {kind}: {} registered native draft updates over60 pointer inputs, elapsed {:.3}ms, longest gap {:.3}ms, exact release+display {:.3}ms",poses.len(),drag_elapsed,gaps.into_iter().fold(0.,f64::max),exact_release_ms);
        }
    }
    #[test]
    fn projected_scalar_draft_real_native_selected_mesh_matches_full_candidate(){
        for kind in ["twist_geometry","edge_bevel"]{
            let mut d=std::env::var_os("AF_GEOMETRY_INSPECTION_HEAVY").map(|p|storage::open(std::path::Path::new(&p)).unwrap()).unwrap_or_else(editor::blank);
            let mut w=wf::new_workflow("qa-projected-scalar-draft","Native projected scalar");let mut n=wf::new_node(&w,"primitive_source");n.primitive_source.as_mut().unwrap().dimensions=[160.,180.,130.];let raw=n.id.clone();w.nodes.push(n);
            let n=wf::new_node(&w,kind);let id=n.id.clone();w.nodes.push(n);wf::connect_in_document(&d,&mut w,&id,0,Some(wf::Link{node:raw,port:"Geometry".into()})).unwrap();
            let mut book=wf::read(&d).unwrap();book.workflows.push(w.clone());wf::store(&mut d,&book).unwrap();let w=wf::read(&d).unwrap().workflows.into_iter().find(|x|x.id==w.id).unwrap();
            let dep=dep(&d,&w,&id,1,Time::new(0,1).unwrap());let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let reference=prepared_geometry(&d,&w,&dep,&cache).unwrap();
            let orbit=alpha::ItemOrbit::default();let capture=|scene:&Document,t|Ok((scene.clone(),t));
            let value=match ModifierValue::of(w.nodes.iter().find(|n|n.id==id).unwrap()).unwrap(){ModifierValue::Twist(v)=>ModifierValue::Twist(v+15.),ModifierValue::Bevel(v)=>ModifierValue::Bevel(v+2.)};
            let start=Instant::now();let (_,full)=native_geometry_draft_work(&d,&w,&dep,&cache,orbit,||modifier_candidate(&d,&w.id,&id,value,dep.time),&||false,capture).unwrap();let full_ms=start.elapsed().as_secs_f64()*1000.;
            let start=Instant::now();let (commit,projected)=modifier_draft_work(&d,&w,&dep,&cache,orbit,value,&||false,capture).unwrap();let fast_ms=start.elapsed().as_secs_f64()*1000.;
            assert!(commit.is_none(),"projected preview never accepted as full commit");assert_eq!(full.1,projected.1);assert_exact_inspection_geometry(&full.0,&projected.0,full.1);
            assert!(projected_modifier_draft_scene(&d,&w,&dep,&reference,orbit,value).is_some());
            eprintln!("MODIFIER PROJECTED {kind} full {:.3}ms -> scoped {:.3}ms",full_ms,fast_ms);
        }
    }
    #[test]
    fn actual_inspector_scalar_draft_pointer_heavy_one_commit_and_escape(){
        for(kind,field)in [("twist_geometry","geometry-numeric-angle-rect"),("edge_bevel","geometry-numeric-bevel-rect")]{
            let mut d=std::env::var_os("AF_GEOMETRY_INSPECTION_HEAVY").map(|p|storage::open(std::path::Path::new(&p)).unwrap()).unwrap_or_else(editor::blank);
            let mut w=wf::new_workflow("native-modifier-inspector-draft","Native modifier draft");let mut raw=wf::new_node(&w,"primitive_source");
            raw.position=[30.,40.];raw.primitive_source.as_mut().unwrap().dimensions=[160.,180.,130.];let source=raw.id.clone();w.nodes.push(raw);
            let mut n=wf::new_node(&w,kind);n.position=[310.,40.];let node=n.id.clone();w.nodes.push(n);
            let mut out=wf::new_node(&w,"geometry_output");out.position=[590.,40.];let output=out.id.clone();w.nodes.push(out);
            wf::connect_in_document(&d,&mut w,&node,0,Some(wf::Link{node:source,port:"Geometry".into()})).unwrap();
            wf::connect_in_document(&d,&mut w,&output,0,Some(wf::Link{node:node.clone(),port:"Geometry".into()})).unwrap();
            let mut book=wf::read(&d).unwrap();book.workflows.push(w.clone());wf::store(&mut d,&book).unwrap();let w=wf::read(&d).unwrap().workflows.into_iter().find(|x|x.id==w.id).unwrap();
            let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
            s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.selected=Some(node.clone());s.authoring.nodes.workflows.session=s.session.session_id();s.gpu_device_lost=Some("CPU-only actual pointer fixture".into());
            let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
            let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1500.,1100.));
            let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|s.node_editor(ui));};
            draw(&mut s,vec![]);draw(&mut s,vec![]);
            let before=s.session.snapshot();let t=Time::new(0,1).unwrap();
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(field))).unwrap().center();
            let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
            draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);
            let mut timings=vec![];let mut current=p;
            for i in 1..=8{current=p+egui::vec2(i as f32*5.,0.);let start=Instant::now();draw(&mut s,vec![egui::Event::PointerMoved(current)]);timings.push(start.elapsed().as_secs_f64()*1000.);assert_eq!(s.session.revision(),before.revision,"uncommitted draft pointer {kind}: {}",s.status);}
            let draft=s.authoring.nodes.workflows.inspector_modifier_draft.clone().expect("actual scalar draft");assert_ne!(draft.base,draft.value);
            let start=Instant::now();let exact=modifier_candidate(&before.document,&w.id,&node,draft.value,t).unwrap();let worker_ms=start.elapsed().as_secs_f64()*1000.;
            let state=&mut s.authoring.nodes.workflows.canvas_state.geometry_inspection;state.modifier_draft.accepted=Some((draft.value,Some(exact.clone())));
            let release=Instant::now();draw(&mut s,vec![button(current,false)]);let release_ms=release.elapsed().as_secs_f64()*1000.;
            let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1);assert_eq!(after.document,exact);
            assert!(s.authoring.nodes.workflows.inspector_modifier_draft.is_none());assert_eq!(aetherflow_headless::storage::parse_project(&after.document.serialize().unwrap()).unwrap(),after.document);
            s.history(false);assert_eq!(s.session.document(),&before.document);s.history(true);assert_eq!(s.session.document(),&after.document);
            eprintln!("SCALAR DRAFT {kind} actual UI pointer ms {:?}; background exact candidate {:.3}ms; one release {:.3}ms",timings,worker_ms,release_ms);
            draw(&mut s,vec![]);let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(field))).unwrap().center();draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);draw(&mut s,vec![egui::Event::PointerMoved(p+egui::vec2(20.,0.))]);
            draw(&mut s,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);assert!(s.authoring.nodes.workflows.inspector_modifier_draft.is_none());assert_eq!(s.session.document(),&after.document);
        }
    }
    #[test]
    fn native_modifier_handle_real_preview_mesh_and_fixed_camera(){
        for kind in ["edge_bevel","twist_geometry"]{
            let(d,w,id,out)=modifier_handle_fixture(kind);let time=Time::new(0,1).unwrap();let dep=dep(&d,&w,&id,8,time);
            let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
            let base=prepared_geometry(&d,&w,&dep,&cache).unwrap();let(scene,t)=base.scene(orbit).unwrap();
            let n=w.nodes.iter().find(|n|n.id==id).unwrap();
            let old=geometry_modifier_handles::project(&scene,t,n).expect("real native projected handle");
            let capture=|scene:&Document,t:Time|{
                let l=scene.composition().layers.iter().find(|l|l.visible&&l.source.as_ref().is_some_and(|id|scene.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))).unwrap();
                let a=scene.assets.iter().find(|a|Some(&a.id)==l.source.as_ref()).unwrap();
                let g=aetherflow_headless::geometry::evaluate(scene,aetherflow_headless::geometry::recipe(a).unwrap(),t).unwrap();
                let cam=scene.composition().layers.iter().find(|l|l.visible&&l.camera.is_some()).unwrap();
                Ok((g.mesh.clone(),cam.object_transform.clone(),cam.camera.clone()))
            };
            let before=capture(&scene,t).unwrap();let original=d.serialize().unwrap();
            let values=if kind=="edge_bevel"{[ModifierValue::Bevel(6.),ModifierValue::Bevel(8.),ModifierValue::Bevel(10.)]}else{[ModifierValue::Twist(35.),ModifierValue::Twist(45.),ModifierValue::Twist(60.)]};
            for value in values{
                let(candidate,after)=native_geometry_draft_work(&d,&w,&dep,&cache,orbit,||modifier_candidate(&d,&w.id,&id,value,time),&||false,capture).unwrap();
                assert_ne!(after.0,before.0);assert_eq!(after.1,before.1);assert_eq!(after.2,before.2);
                assert_eq!(aetherflow_headless::live_geometry_output::owner(&candidate,&w.id,&out),aetherflow_headless::live_geometry_output::owner(&d,&w.id,&out));
                assert_eq!(d.serialize().unwrap(),original);
            }
            let invalid=if kind=="edge_bevel"{ModifierValue::Bevel(101.)}else{ModifierValue::Twist(361.)};
            assert!(modifier_candidate(&d,&w.id,&id,invalid,time).is_err());let mut muted=n.clone();muted.muted=true;
            assert!(geometry_modifier_handles::project(&scene,t,&muted).is_none());assert!(old.point.x.is_finite());
        }
    }
    #[test]
    #[ignore="Exclusive native GPU lease required; actual modifier draft pixels"]
    fn native_modifier_handle_actual_gpu_draft_pixels_and_restore(){
        for kind in ["edge_bevel","twist_geometry"]{
            let(d,w,id,out)=modifier_handle_fixture(kind);let original=d.serialize().unwrap();let time=Time::new(0,1).unwrap();
            let dep=dep(&d,&w,&id,8,time);let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
            let base=prepared_geometry(&d,&w,&dep,&cache).unwrap();let(scene,t)=base.scene(orbit).unwrap();
            let render=|scene:&Document,t:Time|aetherflow_headless::render::at_time_gpu_preview_cancelable(scene,t,1,&||false).map_err(|e|e.to_string())?.readback_image().map_err(|e|e.to_string());
            let reference=render(&scene,t).unwrap();assert!(reference.pixels.iter().any(|p|p[3]>0.));
            let values=if kind=="edge_bevel"{[ModifierValue::Bevel(8.),ModifierValue::Bevel(12.)]}else{[ModifierValue::Twist(45.),ModifierValue::Twist(60.)]};
            for value in values{
                let(candidate,actual)=native_geometry_draft_work(&d,&w,&dep,&cache,orbit,||modifier_candidate(&d,&w.id,&id,value,time),&||false,render).unwrap();
                let changed=actual.pixels.iter().zip(&reference.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0);assert_eq!(d.serialize().unwrap(),original);
                assert_eq!(aetherflow_headless::live_geometry_output::owner(&candidate,&w.id,&out),aetherflow_headless::live_geometry_output::owner(&d,&w.id,&out));
                println!("{kind} native actual fixed-camera draft changed {changed} pixels");
            }
            assert_eq!(render(&scene,t).unwrap().pixels,reference.pixels);
        }
    }
    #[test]
    #[ignore="Exclusive native Metal lease; actual held pointer draft registered texture"]
    fn native_modifier_handle_held_pointer_presents_native_gpu_texture_and_one_undo(){
        use aetherflow_headless::{gpu_context,gpu_backend};use eframe::wgpu;
        let gpu=gpu_context::shared().unwrap();let backends=gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        let gpu_state=eframe::egui_wgpu::RenderState{instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,
            queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY};
        for kind in ["edge_bevel","twist_geometry"]{
            let(d,w,id,_)=modifier_handle_fixture(kind);let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
            s.gpu_device_lost=Some("CPU setup before actual pointer test".into());
            let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,720.));let mut state=GeometryInspectionState::default();
            let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
            let draw=|s:&mut Studio,state:&mut GeometryInspectionState,events|{
                let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|w|w.id=="native-modifier-handles").unwrap();let n=w.nodes.iter().find(|n|n.id==id).unwrap();
                ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.geometry_node_viewer(ui,Arc::new(snap.document.clone()),snap.session_id,snap.revision,w,n,state));})
            };
            draw(&mut s,&mut state,vec![]);let before=s.session.snapshot();let n=w.nodes.iter().find(|n|n.id==id).unwrap();
            let time=Time::new(0,1).unwrap();let dependency=state.dependency(&before.document,before.session_id,before.revision,&w,n,time);
            let key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};
            let(scene,t)=prepared_geometry(&before.document,&w,&dependency,&state.bases).unwrap().scene(state.orbit).unwrap();
            let projection=geometry_modifier_handles::project(&scene,t,n).unwrap();
            state.modifier_projection=Some((key.clone(),projection.clone()));state.key=Some(key);
            s.gpu_render_state=Some(gpu_state.clone());s.gpu_device_lost=None;draw(&mut s,&mut state,vec![]);
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("native-modifier-handle-test"))).unwrap().center();
            let r=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("node-geometry-viewer-orbit-rect"))).unwrap();let k=r.width().min(r.height())/512.;
            let q=match projection.value{ModifierValue::Bevel(_)=>p+projection.delta*3.*k,ModifierValue::Twist(a)=>{let i=((a+20.).rem_euclid(360.)/5.).round()as usize%projection.ring.len();p+(projection.ring[i]-projection.point)*k}};
            draw(&mut s,&mut state,vec![egui::Event::PointerMoved(p),button(p,true)]);draw(&mut s,&mut state,vec![egui::Event::PointerMoved(q)]);
            assert!(state.modifier_drag.is_some());assert_eq!(s.session.revision(),before.revision);
            let deadline=Instant::now()+Duration::from_secs(8);
            while state.modifier_draft.texture.is_none()&&Instant::now()<deadline{std::thread::sleep(Duration::from_millis(15));draw(&mut s,&mut state,vec![]);}
            assert!(state.modifier_draft.texture.is_some(),"{} actual pending texture: {:?}",kind,state.modifier_draft.error);
            let (accepted_value,held_document)=state.modifier_draft.accepted.as_ref().unwrap();
            assert_eq!(*accepted_value,state.modifier_drag.as_ref().unwrap().value,"displayed actual native draft matches held scalar");
            let candidate=modifier_candidate(&before.document,&w.id,&id,*accepted_value,time).unwrap();
            if let Some(held_document)=held_document{assert_eq!(held_document,&candidate);}
            assert_ne!(candidate,before.document);assert_eq!(s.session.revision(),before.revision);
            assert!(state.modifier_draft.projected.is_some());draw(&mut s,&mut state,vec![button(q,false)]);
            assert_eq!(s.session.revision(),before.revision+1);assert_eq!(s.session.snapshot().document,candidate);
            s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
            println!("{kind} actual held native GPU draft texture presented; release exact one Undo");
        }
    }
    #[test]
    fn native_modifier_handle_actual_pointer_once_undo_and_escape(){
        for kind in ["edge_bevel","twist_geometry"]{
            let(d,w,id,out)=modifier_handle_fixture(kind);let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
            s.gpu_device_lost=Some("CPU real projection pointer fixture".into());
            let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,720.));let mut state=GeometryInspectionState::default();
            let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
            let draw=|s:&mut Studio,state:&mut GeometryInspectionState,events|{
                let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|w|w.id=="native-modifier-handles").unwrap();let n=w.nodes.iter().find(|n|n.id==id).unwrap();
                ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.geometry_node_viewer(ui,Arc::new(snap.document.clone()),snap.session_id,snap.revision,w,n,state));})
            };
            let refresh=|s:&mut Studio,state:&mut GeometryInspectionState|{
                let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|w|w.id=="native-modifier-handles").unwrap();let n=w.nodes.iter().find(|n|n.id==id).unwrap();
                let time=Time::new(0,1).unwrap();let (src,c,l)=geometry_inspection_source(&snap.document,w,&id).unwrap();
                let(scene,t)=alpha::inspection_mesh_scene(&src,&c,&std::collections::BTreeSet::from([l]),state.orbit,time).unwrap();
                let projection=geometry_modifier_handles::project(&scene,t,n).expect("real visible modifier handle");
                state.scope(&format!("{}:{}:{}",snap.session_id,w.id,id));
                state.modifier_projection=Some((GeometryPreviewKey{dependency:state.dependency(&snap.document,snap.session_id,snap.revision,w,n,time),orbit:state.orbit.key()},projection));
            };
            draw(&mut s,&mut state,vec![]);refresh(&mut s,&mut state);draw(&mut s,&mut state,vec![]);
            let before=s.session.snapshot();let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("native-modifier-handle-test"))).unwrap().center();
            let m=state.modifier_projection.as_ref().unwrap().1.clone();
            let r=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("node-geometry-viewer-orbit-rect"))).unwrap();let k=r.width().min(r.height())/512.;
            let q=match m.value{ModifierValue::Bevel(_)=>p+m.delta*3.*k,ModifierValue::Twist(a)=>{let i=((a+20.).rem_euclid(360.)/5.).round()as usize%m.ring.len();p+(m.ring[i]-m.point)*k}};
            draw(&mut s,&mut state,vec![egui::Event::PointerMoved(p),button(p,true)]);
            assert!(state.modifier_drag.is_some());draw(&mut s,&mut state,vec![egui::Event::PointerMoved(q)]);assert_eq!(s.session.revision(),before.revision);
            assert_ne!(state.modifier_drag.as_ref().unwrap().value,m.value);
            draw(&mut s,&mut state,vec![button(q,false)]);
            let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1,"{} pointer commit: {}",kind,s.status);
            assert_eq!(aetherflow_headless::live_geometry_output::owner(&after.document,&w.id,&out),aetherflow_headless::live_geometry_output::owner(&before.document,&w.id,&out));
            s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
            refresh(&mut s,&mut state);draw(&mut s,&mut state,vec![]);
            let before=s.session.snapshot();
            draw(&mut s,&mut state,vec![egui::Event::PointerMoved(p),button(p,true)]);draw(&mut s,&mut state,vec![egui::Event::PointerMoved(q)]);
            draw(&mut s,&mut state,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
            draw(&mut s,&mut state,vec![button(q,false)]);assert_eq!(s.session.revision(),before.revision);assert_eq!(s.session.snapshot().document,before.document);
        }
    }
    #[test]
    fn cap_draft_worker_native_mesh_changes_and_camera_fixed_without_authored_revision(){
        use aetherflow_headless::{modeling_nodes as mn,quad_model::{Face,CapTransform},geometry};
        for inset in [false,true]{
            let(mut d,w,ext,_)=extrude_fixture(editor::blank());
            let mut w=w;let n=w.nodes.iter_mut().find(|n|n.id==ext).unwrap();
            if inset{
                n.kind="inset_face".into();n.name="Inset Faces".into();n.modeling=Some(mn::Settings::InsetFace{amount:0.2,faces:Some(vec![Face::Top])});
            }
            let mut book=wf::read(&d).unwrap();*book.workflows.iter_mut().find(|q|q.id==w.id).unwrap()=w.clone();wf::store(&mut d,&book).unwrap();
            let before=d.serialize().unwrap();let t=Time::new(0,1).unwrap();let dep=dep(&d,&w,&ext,1,t);
            let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
            let ref_base=prepared_geometry(&d,&w,&dep,&cache).unwrap();let (ref_scene,_)=ref_base.scene(orbit).unwrap();
            let capture=|scene:&Document,t:Time|{
                let l=scene.composition().layers.iter().find(|l|l.visible&&l.source.as_ref().is_some_and(|id|scene.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))).unwrap();
                let a=scene.assets.iter().find(|a|Some(&a.id)==l.source.as_ref()).unwrap();
                let g=geometry::evaluate(scene,geometry::recipe(a).unwrap(),t).unwrap();
                let c=scene.composition().layers.iter().find(|l|l.visible&&l.camera.is_some()).unwrap();
                Ok((g.mesh.clone(),projected_native_caps(scene,&l.id,t),(c.camera.clone(),c.object_transform.clone())))
            };
            let reference=capture(&ref_scene,t).unwrap();
            let mut results=vec![];
            for amount in if inset{vec![0.6,0.45,0.25]}else{vec![75.,100.,125.]}{
                let v=CapTransform{face:Face::Top,distance:if inset{1.}else{amount},scale:if inset{amount}else{1.35},roll:if inset{0.}else{10.}};
                let start=Instant::now();let(candidate,output)=cap_draft_work(&d,&w,&dep,&cache,orbit,&v,inset,&||false,&capture).unwrap();
                assert_ne!(output.0,reference.0);assert_eq!(output.2,reference.2,"draft camera must not refit");
                assert_eq!(output.1.len(),6);assert_ne!(output.1.iter().find(|c|c.face==Face::Top).unwrap().scale,reference.1.iter().find(|c|c.face==Face::Top).unwrap().scale);
                assert_eq!(candidate,cap_draft_candidate(&d,&w.id,&ext,&v,inset).unwrap());
                assert_eq!(d.serialize().unwrap(),before);results.push(output.0);
                eprintln!("Native cap draft inset={inset} real candidate/mesh/projection {:.2}ms",start.elapsed().as_secs_f64()*1000.);
            }
            assert_ne!(results[0],results[1]);assert_ne!(results[1],results[2]);assert!(Arc::ptr_eq(&ref_base,&prepared_geometry(&d,&w,&dep,&cache).unwrap()));
        }
        let mut state=CapDraftState::default();let (_tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));
        state.pending=Some(CapDraftPending{receiver:rx,cancel:cancel.clone()});state.cancel();assert!(cancel.load(Ordering::Acquire));assert!(state.pending.is_none()&&state.accepted.is_none());
    }

    #[test]
    fn actual_artist_cap_draft_live_downstream_owner_and_framing(){
        use aetherflow_headless::{modeling_nodes as mn,quad_model::Face,geometry};
        let Some(path)=std::env::var_os("AF_LIVE_CAP_ARTIST")else{return};
        let d=aetherflow_headless::storage::open(std::path::Path::new(&path)).unwrap();
        let before=d.serialize().unwrap();let book=wf::read(&d).unwrap();
        let (w,n)=book.workflows.iter().find_map(|w|w.nodes.iter().find(|n|n.kind=="extrude_face").map(|n|(w,n))).unwrap();
        let t=Time::new(0,1).unwrap();let dep=dep(&d,w,&n.id,1,t);let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
        let reference=prepared_geometry(&d,w,&dep,&cache).unwrap().scene(orbit).unwrap().0;
        let mesh=|scene:&Document,t|{let l=scene.composition().layers.iter().find(|l|l.visible&&l.source.as_ref().is_some_and(|id|scene.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))).unwrap();let a=scene.assets.iter().find(|a|Some(&a.id)==l.source.as_ref()).unwrap();Ok(geometry::evaluate(scene,geometry::recipe(a).unwrap(),t).unwrap().mesh.clone())};
        let original=mesh(&reference,t).unwrap();
        let mut previous=original.clone();
        for distance in [35.,50.,65.]{
            let mut v=mn::cap_transform(n,Face::Top).unwrap();v.distance=distance;v.scale=1.2;
            let started=Instant::now();let(candidate,current)=cap_draft_work(&d,w,&dep,&cache,orbit,&v,false,&||false,&mesh).unwrap();
            assert_ne!(current,previous);previous=current;
            assert_eq!(d.serialize().unwrap(),before);assert_eq!(candidate.composition().id,d.composition().id);
            let b=wf::read(&candidate).unwrap();let updated=b.workflows.iter().find(|q|q.id==w.id).unwrap().nodes.iter().find(|q|q.id==n.id).unwrap();
            assert_eq!(mn::cap_transform(updated,Face::Top).unwrap().distance,distance);
            eprintln!("R65 actual artist Extrude+Smooth+Set Material+Instance draft native {:.2}ms",started.elapsed().as_secs_f64()*1000.);
        }
    }
    #[test]
    #[ignore="Native GPU lease required; actual cap draft preview before commit"]
    fn actual_cap_draft_native_gpu_changes_while_authored_document_unchanged(){
        use aetherflow_headless::quad_model::{Face,CapTransform};
        let(d,w,ext,_)=extrude_fixture(editor::blank());let before=d.serialize().unwrap();let t=Time::new(0,1).unwrap();let dep=dep(&d,&w,&ext,1,t);
        let cache=Arc::new(std::sync::Mutex::new(GeometryPreparedCache::default()));let orbit=alpha::ItemOrbit::default();
        let (reference,_)=prepared_geometry(&d,&w,&dep,&cache).unwrap().scene(orbit).unwrap();
        let render=|scene:&Document,t:Time|aetherflow_headless::render::at_time_gpu_preview_cancelable(scene,t,2,&||false).map(|v|v.readback_image().unwrap().pixels).map_err(|e|e.to_string());
        let prior=render(&reference,t).unwrap();let mut prev=prior.clone();
        for depth in [65.,90.,115.]{
            let v=CapTransform{face:Face::Top,distance:depth,scale:0.65,roll:10.};
            let start=Instant::now();let(_,raw)=cap_draft_work(&d,&w,&dep,&cache,orbit,&v,false,&||false,&render).unwrap();
            assert_ne!(prev,raw);assert_eq!(d.serialize().unwrap(),before);prev=raw;
            eprintln!("Native real cap draft GPU sample depth={depth} {:.2}ms",start.elapsed().as_secs_f64()*1000.);
        }
        assert_eq!(render(&reference,t).unwrap(),prior);
    }
    #[test]
    #[ignore="Native GPU lease required; actual expanded cap held scale pointer"]
    fn actual_expanded_cap_scale_pointer_while_held_native_draft_and_one_release(){
        use aetherflow_headless::{modeling_nodes as mn,quad_model::Face};
        let(d,w,ext,_)=extrude_fixture(editor::blank());let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        let mut state=GeometryInspectionState::default();let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,720.));
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let draw=|s:&mut Studio,state:&mut GeometryInspectionState,events|{
            let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|x|x.id==w.id).unwrap();let n=w.nodes.iter().find(|n|n.id==ext).unwrap();
            ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.geometry_node_viewer(ui,Arc::new(snap.document.clone()),snap.session_id,snap.revision,w,n,state));})
        };
        s.gpu_device_lost=Some("CPU-only setup before exact native worker".into());draw(&mut s,&mut state,vec![]);
        let before=s.session.snapshot();let n=w.nodes.iter().find(|n|n.id==ext).unwrap();let time=geometry_clock(&before.document,&w,&ext).time(state.frame);
        let dependency=state.dependency(&before.document,before.session_id,before.revision,&w,n,time);
        let key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};
        let (scene,t)=prepared_geometry(&before.document,&w,&dependency,&state.bases).unwrap().scene(state.orbit).unwrap();
        let l=scene.composition().layers.iter().find(|l|l.visible&&l.source.as_ref().is_some_and(|id|scene.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))).unwrap();
        let caps=projected_native_caps(&scene,&l.id,t);
        state.cap_projection=Some((key.clone(),caps));state.key=Some(key);
        ctx.data_mut(|d|d.insert_temp(egui::Id::new(("active-native-cap",&w.id,&ext)),Face::Top));
        s.gpu_device_lost=None;draw(&mut s,&mut state,vec![]);
        let start=mn::cap_transform(n,Face::Top).unwrap();
        let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("native-cap-handle-test",CapHandle::Scale as u8)))).unwrap().center();
        let cap=state.cap_projection.as_ref().unwrap().1.iter().find(|c|c.face==Face::Top).unwrap();
        let q=p+projected_handle_delta(cap,CapHandle::Scale,650.,&start)*0.35;
        draw(&mut s,&mut state,vec![egui::Event::PointerMoved(p),button(p,true)]);
        draw(&mut s,&mut state,vec![egui::Event::PointerMoved(q)]);
        assert_eq!(s.session.revision(),before.revision);assert!(state.cap_drag.is_some());
        let pending=state.cap_draft.pending.take().expect("actual pointer movement enqueued a native mesh draft");
        let result=pending.receiver.recv_timeout(Duration::from_secs(8)).unwrap();
        let (candidate,(image,projected))=result.1.as_ref().unwrap();
        assert_eq!((image.width(),image.height()),(256,256),"actual half-resolution held native texture");
        let book=wf::read(candidate).unwrap();let edited=book.workflows.iter().find(|x|x.id==w.id).unwrap().nodes.iter().find(|n|n.id==ext).unwrap();let expanded=mn::cap_transform(edited,Face::Top).unwrap();assert!(expanded.scale>1.,"actual held authoring result must cross 100%: {:?}",expanded);
        assert_ne!(projected.iter().find(|c|c.face==Face::Top).unwrap().scale,state.cap_projection.as_ref().unwrap().1.iter().find(|c|c.face==Face::Top).unwrap().scale);
        let prior=aetherflow_headless::render::at_time_gpu_preview_cancelable(&scene,t,2,&||false).unwrap().readback_image().unwrap();
        let (_,raw)=cap_draft_work(&before.document,&w,&dependency,&state.bases,state.orbit,&expanded,false,&||false,|scene:&Document,t:Time|aetherflow_headless::render::at_time_gpu_preview_cancelable(scene,t,2,&||false).map(|v|v.readback_image().unwrap()).map_err(|e|e.to_string())).unwrap();assert_eq!((raw.width,raw.height),(256,256));let changed=raw.pixels.iter().zip(&prior.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0);
        eprintln!("Actual held scale {} changed {} native pixels, pre-release authored rev {}",expanded.scale,changed,before.revision);
        assert_ne!(*candidate,before.document);
        // Offscreen Studio has no window GPU presenter. Return the actual
        // worker result to the release handler, which must reuse and commit
        // exactly the native candidate once, not create a second draft.
        let (tx,rx)=mpsc::sync_channel(1);tx.send(result).unwrap();
        state.cap_draft.pending=Some(CapDraftPending{receiver:rx,cancel:pending.cancel});
        draw(&mut s,&mut state,vec![button(q,false)]);
        assert_eq!(s.session.revision(),before.revision+1);assert!(state.cap_draft.pending.is_none());
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }

    #[test]
    #[ignore="Native GPU lease required; actual UI pointer schedules real pre-release draft"]
    fn actual_cap_pointer_while_held_schedules_native_draft_and_one_release(){
        use aetherflow_headless::{modeling_nodes as mn,quad_model::Face};
        let(d,w,ext,_)=extrude_fixture(editor::blank());let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        let mut state=GeometryInspectionState::default();let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,720.));
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let draw=|s:&mut Studio,state:&mut GeometryInspectionState,events|{
            let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|x|x.id==w.id).unwrap();let n=w.nodes.iter().find(|n|n.id==ext).unwrap();
            ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.geometry_node_viewer(ui,Arc::new(snap.document.clone()),snap.session_id,snap.revision,w,n,state));})
        };
        s.gpu_device_lost=Some("CPU-only setup before exact native worker".into());draw(&mut s,&mut state,vec![]);
        let before=s.session.snapshot();let n=w.nodes.iter().find(|n|n.id==ext).unwrap();let time=geometry_clock(&before.document,&w,&ext).time(state.frame);
        let dependency=state.dependency(&before.document,before.session_id,before.revision,&w,n,time);
        let key=GeometryPreviewKey{dependency:dependency.clone(),orbit:state.orbit.key()};
        let (scene,t)=prepared_geometry(&before.document,&w,&dependency,&state.bases).unwrap().scene(state.orbit).unwrap();
        let l=scene.composition().layers.iter().find(|l|l.visible&&l.source.as_ref().is_some_and(|id|scene.assets.iter().any(|a|a.id==*id&&a.kind=="mesh"))).unwrap();
        let caps=projected_native_caps(&scene,&l.id,t);
        state.cap_projection=Some((key.clone(),caps));state.key=Some(key);
        ctx.data_mut(|d|d.insert_temp(egui::Id::new(("active-native-cap",&w.id,&ext)),Face::Top));
        s.gpu_device_lost=None;draw(&mut s,&mut state,vec![]);
        let start=mn::cap_transform(n,Face::Top).unwrap();
        let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("native-cap-handle-test",CapHandle::Distance as u8)))).unwrap().center();
        let cap=state.cap_projection.as_ref().unwrap().1.iter().find(|c|c.face==Face::Top).unwrap();
        let q=p+projected_handle_delta(cap,CapHandle::Distance,650.,&start)*25.;
        draw(&mut s,&mut state,vec![egui::Event::PointerMoved(p),button(p,true)]);
        draw(&mut s,&mut state,vec![egui::Event::PointerMoved(q)]);
        assert_eq!(s.session.revision(),before.revision);assert!(state.cap_drag.is_some());
        let pending=state.cap_draft.pending.take().expect("actual pointer movement enqueued a native mesh draft");
        let result=pending.receiver.recv_timeout(Duration::from_secs(8)).unwrap();
        let (candidate,(image,projected))=result.1.as_ref().unwrap();
        assert_eq!((image.width(),image.height()),(256,256),"actual half-resolution held native texture");
        assert_ne!(projected.iter().find(|c|c.face==Face::Top).unwrap().center,state.cap_projection.as_ref().unwrap().1.iter().find(|c|c.face==Face::Top).unwrap().center);
        assert_ne!(*candidate,before.document);
        // Offscreen Studio has no window GPU presenter. Return the actual
        // worker result to the release handler, which must reuse and commit
        // exactly the native candidate once, not create a second draft.
        let (tx,rx)=mpsc::sync_channel(1);tx.send(result).unwrap();
        state.cap_draft.pending=Some(CapDraftPending{receiver:rx,cancel:pending.cancel});
        draw(&mut s,&mut state,vec![button(q,false)]);
        assert_eq!(s.session.revision(),before.revision+1);assert!(state.cap_draft.pending.is_none());
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }
    #[test]
    fn native_extrude_cap_projection_pointer_changes_one_active_face_once(){
        use aetherflow_headless::{modeling_nodes as mn,quad_model::{Face,CapTransform}};
        let(mut d,_)=aetherflow_headless::starter::default_cube().unwrap();
        let mut w=wf::new_workflow("cap-gizmo","Native Cap Gizmo");
        let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"extrude_face");n.modeling=Some(mn::Settings::ExtrudeFace{amount:48.,faces:Some(vec![Face::Top,Face::Front])});
        mn::enable_independent_caps(&mut n).unwrap();mn::set_cap_transform(&mut n,CapTransform{face:Face::Top,distance:35.,scale:0.65,roll:10.}).unwrap();
        let ext=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
        for(to,from)in[(&ext,&src),(&out,&ext)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(d,b)=aetherflow_headless::live_geometry_output::create(&d,&w.id,&out).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        s.gpu_device_lost=Some("CPU exact projected cap pointer fixture".into());
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,720.));
        let mut state=GeometryInspectionState::default();
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let draw=|s:&mut Studio,state:&mut GeometryInspectionState,events|{
            let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|w|w.id=="cap-gizmo").unwrap();let n=w.nodes.iter().find(|n|n.id==ext).unwrap();
            ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.geometry_node_viewer(ui,Arc::new(snap.document.clone()),snap.session_id,snap.revision,w,n,state));})
        };
        let refresh=|s:&mut Studio,state:&mut GeometryInspectionState|{
            let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|w|w.id=="cap-gizmo").unwrap();
            let (src,c,l)=geometry_inspection_source(&snap.document,w,&ext).unwrap();let time=s.time();
            let(scene,t)=alpha::inspection_mesh_scene(&src,&c,&std::collections::BTreeSet::from([l.clone()]),state.orbit,time).unwrap();
            let caps=projected_native_caps(&scene,&l,t);assert_eq!(caps.len(),6,"actual native cap projection");
            let scope=format!("{}:{}:{}",snap.session_id,w.id,ext);state.scope(&scope);
            state.cap_projection=Some((GeometryPreviewKey{dependency:state.dependency(&snap.document,snap.session_id,snap.revision,w,w.nodes.iter().find(|n|n.id==ext).unwrap(),time),orbit:state.orbit.key()},caps));
        };
        // Establish viewer scope then provide real worker-equivalent projected
        // mesh record; no GPU texture or fake geometry is manufactured by test.
        draw(&mut s,&mut state,vec![]);refresh(&mut s,&mut state);
        ctx.data_mut(|d|d.insert_temp(egui::Id::new(("active-native-cap",&w.id,&ext)),Face::Top));
        for handle in [CapHandle::Distance,CapHandle::Scale,CapHandle::Roll]{
            refresh(&mut s,&mut state);draw(&mut s,&mut state,vec![]);
            let before=s.session.snapshot();let old=wf::read(&before.document).unwrap();let old_node=old.workflows[0].nodes.iter().find(|n|n.id==ext).unwrap();
            let start=mn::cap_transform(old_node,Face::Top).unwrap();let other=mn::cap_transform(old_node,Face::Front).unwrap();
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("native-cap-handle-test",handle as u8)))).unwrap().center();
            let cap=state.cap_projection.as_ref().unwrap().1.iter().find(|c|c.face==Face::Top).unwrap();
            let delta=projected_handle_delta(cap,handle,650.,&start);
            let wanted=match handle{CapHandle::Distance=>12.,CapHandle::Scale=>0.65,CapHandle::Roll=>14.,CapHandle::Inset=>unreachable!()};
            let q=p+delta*wanted;
            draw(&mut s,&mut state,vec![egui::Event::PointerMoved(p),button(p,true)]);
            draw(&mut s,&mut state,vec![egui::Event::PointerMoved(q)]);
            assert_eq!(s.session.revision(),before.revision,"pointer movement is a transient draft");
            draw(&mut s,&mut state,vec![button(q,false)]);
            let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1,"actual {handle:?} pointer drag must commit once: {} p={p:?} q={q:?}",s.status);
            let book=wf::read(&after.document).unwrap();let n=book.workflows[0].nodes.iter().find(|n|n.id==ext).unwrap();
            let new=mn::cap_transform(n,Face::Top).unwrap();assert_ne!(new,start,"active face edited");
            if handle==CapHandle::Scale{assert!(new.scale>1.,"actual viewport scale crosses 100%");}
            assert_eq!(mn::cap_transform(n,Face::Front).unwrap(),other,"inactive face unchanged");
            assert_eq!(aetherflow_headless::live_geometry_output::owner(&after.document,"cap-gizmo",&out),Some(b.clone()));
            s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
        }
    }
    #[test]
    fn native_inset_cap_projection_pointer_changes_one_active_face_once(){
        use aetherflow_headless::{modeling_nodes as mn,quad_model::{Face,CapTransform,CapInset}};
        let(mut d,_)=aetherflow_headless::starter::default_cube().unwrap();
        let mut w=wf::new_workflow("cap-gizmo","Native Cap Gizmo");
        let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
        let mut n=wf::new_node(&w,"inset_face");n.modeling=Some(mn::Settings::InsetFace{amount:0.2,faces:Some(vec![Face::Top,Face::Front])});
        mn::enable_independent_insets(&mut n).unwrap();mn::set_cap_inset(&mut n,CapInset{face:Face::Top,amount:0.35}).unwrap();
        let ext=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
        for(to,from)in[(&ext,&src),(&out,&ext)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(d,b)=aetherflow_headless::live_geometry_output::create(&d,&w.id,&out).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        s.gpu_device_lost=Some("CPU exact projected cap pointer fixture".into());
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,720.));
        let mut state=GeometryInspectionState::default();
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let draw=|s:&mut Studio,state:&mut GeometryInspectionState,events|{
            let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|w|w.id=="cap-gizmo").unwrap();let n=w.nodes.iter().find(|n|n.id==ext).unwrap();
            ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.geometry_node_viewer(ui,Arc::new(snap.document.clone()),snap.session_id,snap.revision,w,n,state));})
        };
        let refresh=|s:&mut Studio,state:&mut GeometryInspectionState|{
            let snap=s.session.snapshot();let b=wf::read(&snap.document).unwrap();let w=b.workflows.iter().find(|w|w.id=="cap-gizmo").unwrap();
            let (src,c,l)=geometry_inspection_source(&snap.document,w,&ext).unwrap();let time=s.time();
            let(scene,t)=alpha::inspection_mesh_scene(&src,&c,&std::collections::BTreeSet::from([l.clone()]),state.orbit,time).unwrap();
            let caps=projected_native_caps(&scene,&l,t);assert_eq!(caps.len(),6,"actual native cap projection");
            let scope=format!("{}:{}:{}",snap.session_id,w.id,ext);state.scope(&scope);
            state.cap_projection=Some((GeometryPreviewKey{dependency:state.dependency(&snap.document,snap.session_id,snap.revision,w,w.nodes.iter().find(|n|n.id==ext).unwrap(),time),orbit:state.orbit.key()},caps));
        };
        // Establish viewer scope then provide real worker-equivalent projected
        // mesh record; no GPU texture or fake geometry is manufactured by test.
        draw(&mut s,&mut state,vec![]);refresh(&mut s,&mut state);
        ctx.data_mut(|d|d.insert_temp(egui::Id::new(("active-native-cap",&w.id,&ext)),Face::Top));
        for handle in [CapHandle::Inset]{
            refresh(&mut s,&mut state);draw(&mut s,&mut state,vec![]);
            let before=s.session.snapshot();let old=wf::read(&before.document).unwrap();let old_node=old.workflows[0].nodes.iter().find(|n|n.id==ext).unwrap();
            let start=mn::cap_inset(old_node,Face::Top).unwrap();let other=mn::cap_inset(old_node,Face::Front).unwrap();
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("native-cap-handle-test",handle as u8)))).unwrap().center();
            let cap=state.cap_projection.as_ref().unwrap().1.iter().find(|c|c.face==Face::Top).unwrap();
            let delta=projected_handle_delta(cap,handle,650.,&CapTransform{face:start.face,distance:1.,scale:1.-start.amount,roll:0.});
            let wanted=0.2;
            let q=p+delta*wanted;
            draw(&mut s,&mut state,vec![egui::Event::PointerMoved(p),button(p,true)]);
            draw(&mut s,&mut state,vec![egui::Event::PointerMoved(q)]);
            assert_eq!(s.session.revision(),before.revision,"pointer movement is a transient draft");
            draw(&mut s,&mut state,vec![button(q,false)]);
            let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1,"actual {handle:?} pointer drag must commit once: {} p={p:?} q={q:?}",s.status);
            let book=wf::read(&after.document).unwrap();let n=book.workflows[0].nodes.iter().find(|n|n.id==ext).unwrap();
            let new=mn::cap_inset(n,Face::Top).unwrap();assert_ne!(new,start,"active face edited");
            assert_eq!(mn::cap_inset(n,Face::Front).unwrap(),other,"inactive face unchanged");
            assert_eq!(aetherflow_headless::live_geometry_output::owner(&after.document,"cap-gizmo",&out),Some(b.clone()));
            s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
        }
    }
    #[test]
    fn real_selected_geometry_viewer_pointer_orbit_follow_focus_and_pin(){
        let(d,w,out,raw,_)=fixture();let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();s.authoring.nodes.workflows.selected=Some(out.clone());s.authoring.nodes.workflows.session=s.session.snapshot().session_id;
        s.ux.viewer_focus="Node Editor".into();s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;
        assert!(s.smart_viewer_is_node());s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;assert!(!s.smart_viewer_is_node());s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::NodeEditor;assert!(s.smart_viewer_is_node());
        s.gpu_device_lost=Some("native event-only pointer fixture".into());
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(700.,500.));
        let draw=|s:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.node_canvas_viewer(ui));});out.textures_delta.clear();};
        let snap=s.session.snapshot();draw(&mut s,vec![]);let key=s.authoring.nodes.workflows.canvas_state.geometry_inspection.orbit.key();
        let area=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("node-geometry-viewer-orbit-rect"))).unwrap();let p=area.center();let q=p+egui::vec2(70.,24.);
        let click=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        draw(&mut s,vec![egui::Event::PointerMoved(p),click(p,true)]);draw(&mut s,vec![egui::Event::PointerMoved(q)]);draw(&mut s,vec![click(q,false)]);
        assert_ne!(s.authoring.nodes.workflows.canvas_state.geometry_inspection.orbit.key(),key);
        s.authoring.nodes.workflows.selected=Some(raw);draw(&mut s,vec![]);assert_eq!(s.authoring.nodes.workflows.canvas_state.geometry_inspection.orbit.key(),key);
        assert_eq!(s.session.revision(),snap.revision);assert_eq!(s.session.snapshot().document,snap.document);
    }
    #[test]
    fn geometry_viewer_layout_wireframe_persist_on_actual_graph_pointer_selection(){
        let mut d=aetherflow_headless::editor::blank();
        let mut w=wf::new_workflow("style-selection","Inspect geometry style");
        let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"extrude_face");let ext=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"smooth_subdivision");let smooth=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"material");let mat=n.id.clone();w.nodes.push(n);
        let n=wf::new_node(&w,"image_output");w.nodes.push(n);
        let mut wire=|to:&str,from:&str|wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.into(),port:"Geometry".into()})).unwrap();
        wire(&ext,&src);wire(&smooth,&ext);wire(&out,&smooth);
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let(d,_)=aetherflow_headless::live_geometry_output::create(&d,&w.id,&out).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.replace_project(d);
        s.authoring.nodes.workflows.active=w.id.clone();s.authoring.nodes.workflows.context=w.id.clone();
        s.authoring.nodes.workflows.session=s.session.session_id();s.authoring.nodes.workflows.legacy=false;
        s.gpu_device_lost=Some("native event-only pointer fixture".into());
        let snap=s.session.snapshot();
        let graph=egui::Context::default();let viewer=egui::Context::default();
        let graph_rect=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1600.,780.));
        let view_rect=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(700.,500.));
        let draw_graph=|s:&mut Studio,events|{let mut f=graph.run_ui(egui::RawInput{screen_rect:Some(graph_rect),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.node_editor(ui));});f.textures_delta.clear();};
        let draw_view=|s:&mut Studio,events|{let mut f=viewer.run_ui(egui::RawInput{screen_rect:Some(view_rect),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.node_canvas_viewer(ui));});f.textures_delta.clear();};
        let events=|p,pressed|vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}];
        let select=|s:&mut Studio,id:&str,port:&str,left:bool|{
            draw_graph(s,vec![]);
            let p=graph.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("workflow-port-test",id,port,left)))).unwrap();
            // Header lies 27px high above first port row (40px from top).
            let p=p+egui::vec2(if left{75.}else{-75.},-28.);
            draw_graph(s,vec![egui::Event::PointerMoved(p)]);
            draw_graph(s,events(p,true));draw_graph(s,events(p,false));
            assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(id));
            draw_view(s,vec![]);
        };
        let click_style=|s:&mut Studio,index:usize|{
            draw_view(s,vec![]);
            let r=viewer.data(|d|d.get_temp::<(Rect,Rect,Rect)>(egui::Id::new("node-geometry-viewer-style-rects"))).unwrap();
            let p=[r.0,r.1,r.2][index].center();
            draw_view(s,vec![egui::Event::PointerMoved(p)]);draw_view(s,events(p,true));draw_view(s,events(p,false));
        };
        let style=|s:&Studio|{let o=s.authoring.nodes.workflows.canvas_state.geometry_inspection.orbit;(o.shaded,o.wireframe)};
        select(&mut s,&ext,"Geometry",false);assert_eq!(style(&s),(true,false));
        click_style(&mut s,1);click_style(&mut s,2);assert_eq!(style(&s),(false,true));
        select(&mut s,&smooth,"Geometry",false);assert_eq!(style(&s),(false,true));
        select(&mut s,&out,"Geometry",true);assert_eq!(style(&s),(false,true));
        click_style(&mut s,0);assert_eq!(style(&s),(true,true));
        select(&mut s,&ext,"Geometry",false);assert_eq!(style(&s),(true,true));
        // Material route clears geometry identity and stale render, not viewport mode.
        select(&mut s,&mat,"Material",false);assert_eq!(style(&s),(true,true));
        select(&mut s,&smooth,"Geometry",false);assert_eq!(style(&s),(true,true));
        click_style(&mut s,2);assert_eq!(style(&s),(true,false));
        select(&mut s,&ext,"Geometry",false);assert_eq!(style(&s),(true,false));
        assert_eq!(s.session.snapshot().document,snap.document);assert_eq!(s.session.revision(),snap.revision);
    }
    #[test]
    #[ignore="Actual native Metal selected geometry orbit and material inspection; explicit GPU lease required"]
    fn selected_geometry_actual_native_orbit_changes_pixels_without_export_mutation(){
        let(d,w,out,_,_)=fixture();let before=d.serialize().unwrap();
        let (src,c,l)=geometry_inspection_source(&d,&w,&out).unwrap();let ids=std::collections::BTreeSet::from([l]);
        let t=Time::new(0,1).unwrap();let a=alpha::inspection_mesh_scene(&src,&c,&ids,Default::default(),t).unwrap().0;
        let mut orbit=alpha::ItemOrbit::default();orbit.yaw=145.;orbit.wireframe=true;
        let b=alpha::inspection_mesh_scene(&src,&c,&ids,orbit,t).unwrap().0;
        let render=|d:&Document|aetherflow_headless::render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap().pixels;
        assert_ne!(render(&a),render(&b));assert_eq!(d.serialize().unwrap(),before);
    }
}
