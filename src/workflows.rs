//! Project-level, portable node workflows. Editing never changes a composition.
use crate::{
    document::{Document, Effect, Time},
    editor, node_graph as graph,
    session::Command,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub const EXT: &str = "org.aetherflow.workflows";
type WResult<T> = Result<T, String>;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub node: String,
    pub port: String,
}
/// Typed edge from an image-producing workflow node into a Composition
/// Input's canonical timeline-layer socket. `connection_id` survives source
/// edits so the corresponding timeline instance keeps its authored state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineLink {
    pub connection_id: String,
    pub node: String,
    pub port: String,
}
/// A picture segment measured in integer ticks of the workflow's output FPS.
/// Source time advances at 1x in seconds, independently of source frame rate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub trim: u32,
    pub frames: u32,
}
/// Per-input timing adjustment for a duration-following Sequencer slot. The
/// offset is measured in the workflow output FPS; source in/out remains full.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequencerSlot {
    #[serde(default)]
    pub frame_offset: i64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct SequencerTiming {
    pub start: Time,
    pub end: Time,
    pub source_duration: Time,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub offset: [f64; 2],
    pub transform: crate::document::Transform,
    #[serde(default = "full_opacity")]
    pub opacity: f64,
}
fn full_opacity() -> f64 {
    1.
}
impl Default for Instance {
    fn default() -> Self {
        Self {
            offset: [0.; 2],
            transform: Default::default(),
            opacity: 1.,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<crate::lighting::Surface>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<crate::generation::Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maps: Option<crate::texture_maps::Settings>,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub position: [f32; 2],
    pub item: Option<String>,
    pub item_name: String,
    pub item_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_layer: Option<String>,
    pub effect: Option<Effect>,
    pub inputs: Vec<Option<Link>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeline_inputs: Vec<Option<TimelineLink>>,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub sequence_audio: bool,
    #[serde(default)]
    pub overlap_frames: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequencer_slots: Vec<SequencerSlot>,
    #[serde(default)]
    pub instance: Instance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_style: Option<crate::text::TextSource>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption_key: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: u32,
    pub nodes: Vec<Node>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub version: u32,
    pub workflows: Vec<Workflow>,
}

pub const TIMELINE_BRIDGES_EXT: &str = "org.aetherflow.workflow-timeline-bridges";
pub const TIMELINE_BRIDGES_FEATURE: &str = "workflow-timeline.v1";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineBridgeBook {
    pub version: u32,
    pub bridges: Vec<TimelineBridge>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineBridge {
    pub connection_id: String,
    pub workflow_id: String,
    pub target_node: String,
    pub input: usize,
    pub target_composition: String,
    pub source_node: String,
    pub source_port: String,
    pub generated_composition: String,
    pub layer_id: String,
    /// Optional one-layer wrapper that applies a graph-output instance which
    /// the generated graph composition cannot represent itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_composition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_layer: Option<String>,
    /// Digest of the upstream render semantics, excluding editor position.
    #[serde(default)]
    pub source_fingerprint: String,
    /// Workflow source node to stable child timeline layer identity.
    #[serde(default)]
    pub child_layers: std::collections::BTreeMap<String, String>,
}
impl Default for Book {
    fn default() -> Self {
        Self {
            version: 1,
            workflows: vec![new_workflow("workflow-1", "Workflow 1")],
        }
    }
}
pub fn new_workflow(id: &str, name: &str) -> Workflow {
    Workflow {
        id: id.into(),
        name: name.into(),
        width: 640,
        height: 360,
        fps: 24,
        frames: 96,
        nodes: vec![],
    }
}
pub fn read(doc: &Document) -> WResult<Book> {
    match doc.extensions.get(EXT) {
        Some(v) => {
            let mut book: Book = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
            // Legacy WAN nodes had no input sockets. New sockets are optional.
            for workflow in &mut book.workflows {
                for node in &mut workflow.nodes {
                    if matches!(
                        node.kind.as_str(),
                        "wan_video_generate" | "wan_fast_video_generate"
                    ) {
                        if let Some(settings) = &mut node.generation {
                            settings.video_workflow = Some(if node.kind == "wan_video_generate" {
                                crate::generation::VideoWorkflow::WanLegacy
                            } else {
                                crate::generation::VideoWorkflow::WanFast
                            });
                        }
                        node.kind = "video_generate".into();
                    }
                    if crate::generation::is_video_kind(&node.kind) && node.inputs.is_empty() {
                        let count = node
                            .generation
                            .as_ref()
                            .and_then(|s| crate::generation::video_provider(&node.kind, s))
                            .map_or(2, |p| p.inputs.len());
                        node.inputs.resize(count, None);
                    }
                }
            }
            Ok(book)
        }
        None => Ok(Book::default()),
    }
}

/// Reconcile legacy graph-output instances after opening a project. The caller
/// receives an in-memory migration candidate and must expose it as an unsaved,
/// undoable edit; this function never writes the source project.
pub fn reconcile_graph_output_instances_for_open(doc: &Document) -> WResult<Option<Document>> {
    let bridges = timeline_bridges(doc)?.bridges;
    let book = read(doc)?;
    let mut next = doc.clone();
    let mut changed = false;
    for bridge in bridges {
        let Some(workflow) = book
            .workflows
            .iter()
            .find(|workflow| workflow.id == bridge.workflow_id)
        else {
            continue;
        };
        let Some(source) = workflow
            .nodes
            .iter()
            .find(|node| node.id == bridge.source_node)
        else {
            continue;
        };
        if !graph_output_instance_kind(&source.kind)
            || source.instance == Instance::default()
            || bridge.instance_composition.is_some()
            || bridge.instance_layer.is_some()
        {
            continue;
        }
        next = connect_timeline_input(
            &next,
            &bridge.workflow_id,
            &bridge.target_node,
            bridge.input,
            &bridge.source_node,
            &bridge.source_port,
        )?;
        changed = true;
    }
    Ok(changed.then_some(next))
}
pub fn store(doc: &mut Document, book: &Book) -> WResult<()> {
    let bridges = timeline_bridges(doc)?.bridges;
    let mut next = doc.clone();
    store_raw(&mut next, book)?;
    if bridges.is_empty() {
        *doc = next;
        return Ok(());
    }
    let current = read(&next)?;
    for bridge in bridges {
        let link = current
            .workflows
            .iter()
            .find(|workflow| workflow.id == bridge.workflow_id)
            .and_then(|workflow| {
                workflow
                    .nodes
                    .iter()
                    .find(|node| node.id == bridge.target_node)
            })
            .and_then(|node| node.timeline_inputs.get(bridge.input))
            .and_then(Option::as_ref)
            .filter(|link| link.connection_id == bridge.connection_id)
            .ok_or(
                "Disconnect timeline layers through their socket before editing this workflow",
            )?;
        let workflow = current
            .workflows
            .iter()
            .find(|workflow| workflow.id == bridge.workflow_id)
            .unwrap();
        if !bridge_matches_target_settings(&next, &bridge)
            || timeline_source_fingerprint(&next, workflow, &link.node)?
                != bridge.source_fingerprint
        {
            let refreshed = connect_timeline_input(
                &next,
                &bridge.workflow_id,
                &bridge.target_node,
                bridge.input,
                &link.node,
                &link.port,
            )?;
            next = refreshed;
        }
    }
    *doc = next;
    Ok(())
}

fn bridge_matches_target_settings(doc: &Document, bridge: &TimelineBridge) -> bool {
    let find = |id: &str| doc.compositions.iter().find(|comp| comp.id == id);
    let (Some(target), Some(generated)) = (
        find(&bridge.target_composition),
        find(&bridge.generated_composition),
    ) else {
        return false;
    };
    (
        target.width,
        target.height,
        target.fps,
        target.duration,
        &target.working_space,
        &target.coverage,
    ) == (
        generated.width,
        generated.height,
        generated.fps,
        generated.duration,
        &generated.working_space,
        &generated.coverage,
    )
}

fn store_raw(doc: &mut Document, book: &Book) -> WResult<()> {
    check_with_canvas_feature(book, document_has_gpu_large_canvas(doc))?;
    if has_effect_formulas(book) {
        editor::feature(doc, "effect-expressions.v1");
    }
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|n| n.material.is_some())
    {
        editor::feature(doc, "material-node.v1");
    }
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|n| n.generation.is_some())
    {
        editor::feature(doc, "generation-nodes.v1");
    }
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|n| n.maps.is_some())
    {
        editor::feature(doc, "texture-maps.v1");
    }
    if book
        .workflows
        .iter()
        .flat_map(|w| &w.nodes)
        .any(|node| node.timeline_inputs.iter().any(Option::is_some))
    {
        editor::feature(doc, TIMELINE_BRIDGES_FEATURE);
    }
    doc.extensions.insert(
        EXT.into(),
        serde_json::to_value(book).map_err(|e| e.to_string())?,
    );
    editor::feature(doc, "workflows.v1");
    Ok(())
}

fn collect_composition_dependencies(
    doc: &Document,
    id: &str,
    depth: usize,
    visiting: &mut BTreeSet<String>,
    collected: &mut BTreeSet<String>,
) -> WResult<()> {
    const MAX_COMPOSITION_DEPTH: usize = 8;
    const MAX_COMPOSITION_COUNT: usize = 32;
    if depth > MAX_COMPOSITION_DEPTH {
        return Err("Timeline source composition nesting exceeds eight levels".into());
    }
    if visiting.contains(id) {
        return Err("Timeline source compositions contain a cycle".into());
    }
    if collected.contains(id) {
        return Ok(());
    }
    let composition = doc
        .compositions
        .iter()
        .find(|composition| composition.id == id)
        .ok_or("Timeline source composition no longer exists")?;
    visiting.insert(id.into());
    for child in composition
        .layers
        .iter()
        .filter_map(|layer| layer.source.as_deref())
    {
        if doc
            .compositions
            .iter()
            .any(|composition| composition.id == child)
        {
            collect_composition_dependencies(doc, child, depth + 1, visiting, collected)?;
        }
    }
    visiting.remove(id);
    collected.insert(id.into());
    if collected.len() > MAX_COMPOSITION_COUNT {
        return Err("Timeline source references too many compositions".into());
    }
    Ok(())
}

fn timeline_source_fingerprint(
    doc: &Document,
    workflow: &Workflow,
    source_node: &str,
) -> WResult<String> {
    let reachable = workflow_upstream_nodes(workflow, source_node);
    let nodes: Vec<_> = workflow
        .nodes
        .iter()
        .filter(|node| reachable.contains(&node.id))
        .map(|node| {
            let mut node = node.clone();
            node.position = [0.0, 0.0];
            node.timeline_inputs.clear();
            node
        })
        .collect();
    // Compilation also consumes workflow-level output settings. Keep them in
    // the bridge fingerprint so a rename or canvas/timing setting edit does
    // not leave the materialized timeline composition stale.
    // Bump this whenever the timeline bridge compiler changes output semantics.
    // Older saved fingerprints then refresh on the next workflow store instead
    // of silently keeping a graph compiled without output-instance handling.
    const BRIDGE_COMPILER_SEMANTICS: &str = "graph-output-instance-wrapper-v1";
    let mut bytes = serde_json::to_vec(&(
        BRIDGE_COMPILER_SEMANTICS,
        &workflow.name,
        workflow.width,
        workflow.height,
        workflow.fps,
        workflow.frames,
        &nodes,
        composition_dependency_fingerprint(doc, workflow, &reachable)?,
    ))
    .map_err(|error| error.to_string())?;
    for node in nodes.iter().filter(|node| node.object_layer.is_some()) {
        let layer = selected_object_layer(doc, node)?.ok_or("Selected layer is missing")?;
        bytes.extend(serde_json::to_vec(layer).map_err(|error| error.to_string())?);
    }
    let digest = crate::particle_bake::sha256(&bytes);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn composition_dependency_fingerprint(
    doc: &Document,
    workflow: &Workflow,
    reachable: &BTreeSet<String>,
) -> WResult<Vec<(crate::document::Composition, Option<graph::Graph>)>> {
    let mut collected = BTreeSet::new();
    for node in workflow
        .nodes
        .iter()
        .filter(|node| reachable.contains(&node.id))
        .filter(|node| matches!(node.kind.as_str(), "object" | "composition" | "precomp"))
    {
        let source = if node.object_layer.is_some() {
            selected_object_layer(doc, node)?.and_then(|layer| layer.source.as_deref())
        } else {
            node.item.as_deref()
        };
        if let Some(id) = source.filter(|id| {
            doc.compositions
                .iter()
                .any(|composition| composition.id == *id)
        }) {
            collect_composition_dependencies(doc, id, 1, &mut BTreeSet::new(), &mut collected)?;
        }
    }
    collected
        .into_iter()
        .map(|id| {
            let composition = doc
                .compositions
                .iter()
                .find(|composition| composition.id == id)
                .ok_or("Timeline source composition no longer exists")?
                .clone();
            let graph = graph::get_for_composition(doc, &id).map(|mut graph| {
                for node in &mut graph.nodes {
                    node.position = [0.0, 0.0];
                }
                graph
            });
            Ok((composition, graph))
        })
        .collect()
}

pub fn timeline_bridges(doc: &Document) -> WResult<TimelineBridgeBook> {
    match doc.extensions.get(TIMELINE_BRIDGES_EXT) {
        Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string()),
        None => Ok(TimelineBridgeBook {
            version: 1,
            bridges: vec![],
        }),
    }
}

/// True only for the synthetic solid backing a standalone pattern node in a
/// bridge-owned compiled composition. Its identity and graph provenance are
/// both checked so ordinary user solids with similar names remain assets.
pub fn is_generated_pattern_carrier(doc: &Document, layer_id: &str) -> bool {
    let Ok(bridges) = timeline_bridges(doc) else {
        return false;
    };
    let Ok(book) = read(doc) else { return false };
    bridges.bridges.iter().any(|bridge| {
        let Some(graph) = graph::get_for_composition(doc, &bridge.generated_composition) else {
            return false;
        };
        let Some(carrier) = graph.nodes.iter().find(|node| {
            node.kind == "source"
                && node.layer.as_deref() == Some(layer_id)
                && node.id.ends_with(".pattern-base")
        }) else {
            return false;
        };
        let owner_id = carrier.id.trim_end_matches(".pattern-base");
        book.workflows
            .iter()
            .find(|w| w.id == bridge.workflow_id)
            .and_then(|w| w.nodes.iter().find(|n| n.id == owner_id))
            .is_some_and(|owner| {
                standalone_pattern(owner) && owner.inputs.first().is_none_or(Option::is_none)
            })
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimelineEffectEdit {
    pub graph_node_id: String,
    pub before: Effect,
    pub after: Effect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimelineEffectOwner {
    pub workflow_id: String,
    pub node_id: String,
}

struct ResolvedTimelineEffectOwner {
    owner: TimelineEffectOwner,
    canonical: Effect,
    mirror: Effect,
}

fn resolve_timeline_effect_owner(
    doc: &Document,
    generated_composition: &str,
    graph_node_id: &str,
) -> WResult<Option<ResolvedTimelineEffectOwner>> {
    let bridge_book = timeline_bridges(doc)?;
    let bridges: Vec<_> = bridge_book
        .bridges
        .iter()
        .filter(|bridge| bridge.generated_composition == generated_composition)
        .collect();
    if bridges.is_empty() {
        return Ok(None);
    }
    if bridges.len() != 1 {
        return Err(
            "Generated composition has multiple workflow bridge owners; reconnect the workflow timeline input".into(),
        );
    }
    validate_timeline_bridges(doc).map_err(|error| error.to_string())?;
    let mirror = graph::get_for_composition(doc, generated_composition)
        .and_then(|graph| {
            graph
                .nodes
                .into_iter()
                .find(|node| node.id == graph_node_id && node.kind == "effect")
        })
        .and_then(|node| node.effect)
        .ok_or(
            "Generated workflow graph effect is missing; reconnect the workflow timeline input",
        )?;
    let book = read(doc)?;
    let bridge = bridges[0];
    let workflow = book
        .workflows
        .iter()
        .find(|workflow| workflow.id == bridge.workflow_id)
        .ok_or("Generated workflow effect has no canonical workflow owner")?;
    let reachable = workflow_upstream_nodes(workflow, &bridge.source_node);
    let node = workflow
        .nodes
        .iter()
        .find(|node| node.id == graph_node_id && node.kind == "effect")
        .filter(|node| reachable.contains(&node.id))
        .ok_or("Generated effect mirror has no reachable workflow owner; reconnect the workflow timeline input")?;
    let canonical = node
        .effect
        .clone()
        .ok_or("Generated effect mirror has no canonical workflow effect")?;
    Ok(Some(ResolvedTimelineEffectOwner {
        owner: TimelineEffectOwner {
            workflow_id: bridge.workflow_id.clone(),
            node_id: node.id.clone(),
        },
        canonical,
        mirror,
    }))
}

/// Resolve an inline effect in a generated timeline graph for Inspector
/// authoring. Returns `None` for ordinary/manual compositions and refuses
/// stale mirror state rather than enabling a key toggle against it.
pub fn timeline_effect_owner(
    doc: &Document,
    generated_composition: &str,
    graph_node_id: &str,
) -> WResult<Option<TimelineEffectOwner>> {
    let Some(resolved) = resolve_timeline_effect_owner(doc, generated_composition, graph_node_id)?
    else {
        return Ok(None);
    };
    if resolved.mirror != resolved.canonical {
        return Err(
            "Workflow effect mirror is stale; rebuild or reopen the timeline before editing".into(),
        );
    }
    Ok(Some(resolved.owner))
}

/// Apply edits from a generated timeline composition's inline effect mirrors
/// to its canonical workflow node, then rebuild the mirror through the normal
/// workflow store path. The composition/node pair is the persisted mirror
/// identity; bridge reachability proves that the graph node ID is owned by
/// the source workflow branch. Manual graphs deliberately return `Ok(None)`.
pub fn write_through_timeline_effect(
    doc: &Document,
    generated_composition: &str,
    edits: &[TimelineEffectEdit],
) -> WResult<Option<Document>> {
    if edits.is_empty() {
        return Ok(None);
    }
    let book = read(doc)?;
    let mut owners = BTreeMap::new();
    let mut edit_ids = BTreeSet::new();
    for edit in edits {
        if !edit_ids.insert(edit.graph_node_id.as_str()) {
            return Err("Duplicate generated effect edit identity".into());
        }
        let Some(resolved) =
            resolve_timeline_effect_owner(doc, generated_composition, &edit.graph_node_id)?
        else {
            return Ok(None);
        };
        if resolved.mirror != edit.after {
            return Err(format!(
                "Generated effect mirror {} does not match the edit candidate; rebuild or reopen the timeline before editing",
                edit.graph_node_id
            ));
        }
        let key = (resolved.owner.workflow_id, resolved.owner.node_id);
        owners.insert(key, edit);
    }
    let mut updated = book;
    for ((workflow_id, node_id), edit) in owners {
        let canonical = updated
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == workflow_id)
            .and_then(|workflow| workflow.nodes.iter_mut().find(|node| node.id == node_id))
            .and_then(|node| node.effect.as_mut())
            .ok_or("Generated effect mirror has no canonical workflow effect")?;
        if canonical != &edit.before {
            return Err(format!(
                "Workflow effect {} changed since this mirror was built; rebuild or reopen the timeline before editing",
                edit.graph_node_id
            ));
        }
        let mut canonical_after = edit.after.clone();
        canonical_after.id = canonical.id.clone();
        *canonical = canonical_after;
    }

    let mut next = doc.clone();
    store(&mut next, &updated)?;
    Ok(Some(next))
}

fn store_timeline_bridges(doc: &mut Document, bridges: &TimelineBridgeBook) -> WResult<()> {
    if bridges.bridges.is_empty() {
        doc.extensions.remove(TIMELINE_BRIDGES_EXT);
        doc.required_features
            .retain(|feature| feature != TIMELINE_BRIDGES_FEATURE);
    } else {
        doc.extensions.insert(
            TIMELINE_BRIDGES_EXT.into(),
            serde_json::to_value(bridges).map_err(|e| e.to_string())?,
        );
        editor::feature(doc, TIMELINE_BRIDGES_FEATURE);
    }
    Ok(())
}

fn validate_timeline_bridges(doc: &Document) -> crate::Result<()> {
    let book = read(doc).map_err(|e| crate::error("INVALID_WORKFLOW", EXT, &e))?;
    let linked: Vec<_> = book
        .workflows
        .iter()
        .flat_map(|workflow| {
            workflow
                .nodes
                .iter()
                .enumerate()
                .flat_map(move |(node_index, node)| {
                    node.timeline_inputs
                        .iter()
                        .enumerate()
                        .filter_map(move |(input, link)| {
                            link.as_ref()
                                .map(|link| (workflow, node_index, node, input, link))
                        })
                })
        })
        .collect();
    let has_extension = doc.extensions.contains_key(TIMELINE_BRIDGES_EXT);
    let has_feature = doc
        .required_features
        .iter()
        .any(|feature| feature == TIMELINE_BRIDGES_FEATURE);
    if linked.is_empty() && !has_extension {
        if has_feature {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                TIMELINE_BRIDGES_FEATURE,
                "timeline bridge feature has no bridge records",
            ));
        }
        return Ok(());
    }
    if !has_feature {
        return Err(crate::error(
            "MISSING_FEATURE",
            TIMELINE_BRIDGES_EXT,
            "workflow-timeline.v1 required",
        ));
    }
    let bridges = timeline_bridges(doc)
        .map_err(|e| crate::error("INVALID_WORKFLOW_BRIDGE", TIMELINE_BRIDGES_EXT, &e))?;
    if bridges.version != 1 || bridges.bridges.len() != linked.len() {
        return Err(crate::error(
            "INVALID_WORKFLOW_BRIDGE",
            TIMELINE_BRIDGES_EXT,
            &format!(
                "unsupported version {} or bridge/link count mismatch ({} records, {} links)",
                bridges.version,
                bridges.bridges.len(),
                linked.len()
            ),
        ));
    }
    let mut connection_ids = BTreeSet::new();
    let mut layer_ids = BTreeSet::new();
    let mut wrapper_ids = BTreeSet::new();
    let mut wrapper_layer_ids = BTreeSet::new();
    for bridge in &bridges.bridges {
        if !connection_ids.insert(bridge.connection_id.as_str())
            || !layer_ids.insert(bridge.layer_id.as_str())
            || bridge.connection_id.is_empty()
            || bridge.connection_id.len() > 128
            || bridge.layer_id.is_empty()
            || bridge.layer_id.len() > 128
        {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                TIMELINE_BRIDGES_EXT,
                "duplicate or invalid bridge identity",
            ));
        }
        let workflow = book
            .workflows
            .iter()
            .find(|workflow| workflow.id == bridge.workflow_id)
            .ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.workflow_id,
                    "workflow missing",
                )
            })?;
        let target = workflow
            .nodes
            .iter()
            .find(|node| node.id == bridge.target_node && node.kind == "composition")
            .ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.target_node,
                    "Composition Input missing",
                )
            })?;
        let linked_input = target
            .timeline_inputs
            .get(bridge.input)
            .and_then(Option::as_ref)
            .ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.connection_id,
                    "timeline socket missing",
                )
            })?;
        if linked_input.connection_id != bridge.connection_id
            || linked_input.node != bridge.source_node
            || linked_input.port != bridge.source_port
            || target.item.as_deref() != Some(bridge.target_composition.as_str())
        {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                &bridge.connection_id,
                "bridge identity does not match its workflow socket",
            ));
        }
        let target_comp = doc
            .compositions
            .iter()
            .find(|composition| composition.id == bridge.target_composition)
            .ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.target_composition,
                    "target composition missing",
                )
            })?;
        let render_source = bridge
            .instance_composition
            .as_deref()
            .unwrap_or(&bridge.generated_composition);
        if bridge.instance_composition.is_some() != bridge.instance_layer.is_some()
            || !target_comp.layers.iter().any(|layer| {
                layer.id == bridge.layer_id && layer.source.as_deref() == Some(render_source)
            })
            || !doc
                .compositions
                .iter()
                .any(|composition| composition.id == bridge.generated_composition)
        {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                &bridge.connection_id,
                "generated timeline layer or backing composition missing",
            ));
        }
        if let (Some(wrapper_id), Some(inner_layer_id)) = (
            bridge.instance_composition.as_deref(),
            bridge.instance_layer.as_deref(),
        ) {
            if wrapper_id.is_empty()
                || wrapper_id.len() > 128
                || inner_layer_id.is_empty()
                || inner_layer_id.len() > 128
                || !wrapper_ids.insert(wrapper_id)
                || !wrapper_layer_ids.insert(inner_layer_id)
                || layer_ids.contains(inner_layer_id)
                || inner_layer_id == bridge.layer_id
                || wrapper_id == bridge.generated_composition
                || wrapper_id == bridge.target_composition
                || !doc.compositions.iter().any(|wrapper| {
                    wrapper.id == wrapper_id
                        && wrapper.layers.len() == 1
                        && wrapper.layer_order.len() == 1
                        && wrapper.layer_order[0] == inner_layer_id
                        && wrapper.layers.iter().any(|layer| {
                            layer.id == inner_layer_id
                                && layer.source.as_deref()
                                    == Some(bridge.generated_composition.as_str())
                        })
                })
            {
                return Err(crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.connection_id,
                    "graph-output instance wrapper is missing or malformed",
                ));
            }
            let source_node = workflow
                .nodes
                .iter()
                .find(|node| node.id == bridge.source_node)
                .ok_or_else(|| {
                    crate::error(
                        "INVALID_WORKFLOW_BRIDGE",
                        &bridge.source_node,
                        "instance wrapper source node is missing",
                    )
                })?;
            let generated = doc
                .compositions
                .iter()
                .find(|composition| composition.id == bridge.generated_composition)
                .ok_or_else(|| {
                    crate::error(
                        "INVALID_WORKFLOW_BRIDGE",
                        &bridge.generated_composition,
                        "generated composition missing",
                    )
                })?;
            let wrapper = doc
                .compositions
                .iter()
                .find(|composition| composition.id == wrapper_id)
                .ok_or_else(|| {
                    crate::error(
                        "INVALID_WORKFLOW_BRIDGE",
                        wrapper_id,
                        "instance wrapper composition missing",
                    )
                })?;
            let inner = wrapper.layers.first().ok_or_else(|| {
                crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    wrapper_id,
                    "instance wrapper layer missing",
                )
            })?;
            let expected_position = [
                (wrapper.width as f64 - generated.width as f64) / 2.
                    + source_node.instance.offset[0],
                (wrapper.height as f64 - generated.height as f64) / 2.
                    + source_node.instance.offset[1],
            ];
            if wrapper.width != generated.width
                || wrapper.height != generated.height
                || inner.position != expected_position
                || inner.transform != source_node.instance.transform
                || inner.opacity != source_node.instance.opacity
            {
                return Err(crate::error(
                    "INVALID_WORKFLOW_BRIDGE",
                    &bridge.connection_id,
                    "graph-output wrapper does not match its canonical source instance",
                ));
            }
        }
    }
    for (workflow, _, node, input, link) in linked {
        let record = bridges.bridges.iter().find(|bridge| {
            bridge.workflow_id == workflow.id
                && bridge.target_node == node.id
                && bridge.input == input
                && bridge.connection_id == link.connection_id
        });
        if record.is_none() {
            return Err(crate::error(
                "INVALID_WORKFLOW_BRIDGE",
                &node.id,
                "timeline socket has no materialized bridge",
            ));
        }
    }
    Ok(())
}
fn has_effect_formulas(book: &Book) -> bool {
    book.workflows
        .iter()
        .flat_map(|workflow| &workflow.nodes)
        .filter_map(|node| node.effect.as_ref())
        .any(|effect| !effect.expressions.is_empty())
}

pub fn validate(doc: &Document) -> crate::Result<()> {
    if doc.extensions.contains_key(EXT) {
        if read(doc)
            .map_err(|e| crate::error("INVALID_WORKFLOW", EXT, &e))?
            .workflows
            .iter()
            .flat_map(|w| &w.nodes)
            .any(|n| n.material.is_some())
            && !doc
                .required_features
                .iter()
                .any(|f| f == "material-node.v1")
        {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "material-node.v1 required",
            ));
        }
        if read(doc)
            .map_err(|e| crate::error("INVALID_WORKFLOW", EXT, &e))?
            .workflows
            .iter()
            .flat_map(|w| &w.nodes)
            .any(|n| n.generation.is_some())
            && !doc
                .required_features
                .iter()
                .any(|f| f == "generation-nodes.v1")
        {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "generation-nodes.v1 required",
            ));
        }
        if !doc.required_features.iter().any(|f| f == "workflows.v1") {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "workflows.v1 required",
            ));
        }
        if read(doc)
            .map_err(|e| crate::error("INVALID_WORKFLOW", EXT, &e))?
            .workflows
            .iter()
            .flat_map(|w| &w.nodes)
            .any(|n| n.maps.is_some())
            && !doc.required_features.iter().any(|f| f == "texture-maps.v1")
        {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "texture-maps.v1 required",
            ));
        }
        let book = read(doc).map_err(|e| crate::error("INVALID_WORKFLOW", EXT, &e))?;
        if has_effect_formulas(&book)
            && !doc
                .required_features
                .iter()
                .any(|f| f == "effect-expressions.v1")
        {
            return Err(crate::error(
                "MISSING_FEATURE",
                EXT,
                "effect-expressions.v1 required",
            ));
        }
        check_with_canvas_feature(&book, document_has_gpu_large_canvas(doc))
            .map_err(|e| crate::error("INVALID_WORKFLOW", EXT, &e))?;
    }
    validate_timeline_bridges(doc)?;
    Ok(())
}
pub fn inputs(node: &Node) -> Vec<&'static str> {
    match node.kind.as_str() {
        "mesh_material" => vec![
            "Geometry",
            "Image",
            "Normal",
            "Roughness",
            "Metallic",
            "Occlusion",
            "Material",
            "Height",
        ],
        "object" | "text_input" | "material" | "captions" | "image_generate" | "hdri_generate" => {
            vec![]
        }
        "video_generate" | "wan_video_generate" | "wan_fast_video_generate" => node
            .generation
            .as_ref()
            .and_then(|s| crate::generation::video_provider(&node.kind, s))
            .map_or_else(
                || vec!["Image", "Text"],
                |p| p.inputs.iter().map(|i| i.port_type).collect(),
            ),
        "caption_style" | "caption_publish" => vec!["Captions"],
        "layer_transform" => vec!["Layer"],
        // Composition's generic inputs are read-only legacy overlays.
        "composition" => vec!["Image"; node.inputs.len()],
        "sequence" | "sequencer" | "layer_stack" | "precomp" => {
            vec!["Layer"; node.inputs.len()]
        }
        "scene" => (0..node.inputs.len())
            .map(|index| {
                if index % 2 == 0 {
                    "Geometry"
                } else {
                    "Material"
                }
            })
            .collect(),
        "composite" | "matte" => vec!["Image", "Image"],
        "audio_output" => vec!["Audio"],
        "geometry_output" => vec!["Geometry"],
        _ => vec!["Image"],
    }
}
pub fn outputs(node: &Node) -> Vec<&'static str> {
    match node.kind.as_str() {
        "mesh_material" => vec!["Image"],
        "material" => vec!["Material"],
        "scene" => vec!["Image"],
        "image_generate" | "hdri_generate" => vec!["Image"],
        "video_generate" | "wan_video_generate" | "wan_fast_video_generate" => {
            vec!["Layer", "Video"]
        }
        "texture_maps" => crate::texture_maps::PORTS.to_vec(),
        "captions" | "caption_style" => vec!["Captions"],
        // Project objects become layer instances at the node-graph boundary.
        // Their underlying pixels remain usable by image-processing nodes via
        // the Layer-to-Image compatibility rule below.
        "text_input" => vec!["Layer", "Text"],
        "object" => match node.item_kind.as_str() {
            "text" => vec!["Layer", "Text"],
            "audio" => vec!["Audio"],
            "video" => vec!["Layer", "Audio", "Video"],
            "mesh" => vec!["Layer", "Geometry"],
            _ => vec!["Layer"],
        },
        "composition" | "sequence" | "sequencer" | "layer_stack" | "precomp"
        | "layer_transform" => vec!["Layer"],
        "effect" | "composite" | "matte" | "canvas" => vec!["Image"],
        _ => vec![],
    }
}

/// Layer outputs carry an object instance, including image and video media.
/// Image-processing nodes may consume the rendered pixels of that instance.
fn port_compatible(input: &str, output: &str) -> bool {
    input == output
        || (input == "Image" && output == "Layer")
        || (input == "Layer" && output == "Image")
}

pub fn source_has_port(node: &Node, port: &str) -> bool {
    outputs(node).contains(&port)
        // Read old saved connections; new Object nodes expose Layer only.
        || (port == "Image" && outputs(node).contains(&"Layer"))
}

/// Change workflow atomically; occupied incompatible slots are never discarded.
pub fn select_video_workflow(
    node: &mut Node,
    workflow: crate::generation::VideoWorkflow,
) -> WResult<()> {
    if !crate::generation::is_video_kind(&node.kind) {
        return Err("Select a Video Generation node".into());
    }
    let provider = crate::generation::VIDEO_PROVIDERS
        .iter()
        .find(|p| p.id == workflow)
        .unwrap();
    for (index, link) in node.inputs.iter().enumerate() {
        if link.is_some()
            && provider
                .inputs
                .get(index)
                .is_none_or(|input| !input.supported)
        {
            return Err("Disconnect incompatible inputs before changing video workflow".into());
        }
    }
    let settings = node.generation.as_mut().ok_or("Video settings missing")?;
    settings.video_workflow = Some(workflow);
    node.kind = "video_generate".into();
    node.inputs.resize(provider.inputs.len(), None);
    // Keep authored controls and versions. Unsupported recipes remain editable and
    // generation readiness reports their incompatibility without losing values.
    Ok(())
}

pub fn new_node(w: &Workflow, kind: &str) -> Node {
    let mut i = 1;
    while w.nodes.iter().any(|n| n.id == format!("node-{i}")) {
        i += 1;
    }
    let effect = kind.strip_prefix("effect:").map(crate::effects::new_effect);
    let kind = if effect.is_some() { "effect" } else { kind };
    let legacy_workflow = match kind {
        "wan_video_generate" => Some(crate::generation::VideoWorkflow::WanLegacy),
        "wan_fast_video_generate" => Some(crate::generation::VideoWorkflow::WanFast),
        _ => None,
    };
    let kind = if legacy_workflow.is_some() {
        "video_generate"
    } else {
        kind
    };
    let name = effect
        .as_ref()
        .map_or_else(
            || {
                std::borrow::Cow::Borrowed(match kind {
                    "image_generate" => "Image Generator",
                    "hdri_generate" => "HDRI Generator",
                    "video_generate" | "wan_video_generate" | "wan_fast_video_generate" => {
                        "Video Generation"
                    }
                    "texture_maps" => "Generate Texture Maps",
                    "mesh_material" => "Mesh Material",
                    "material" => "Material",
                    "scene" => "Shared 3D Scene",
                    "captions" => "Caption Source",
                    "caption_style" => "Caption Style",
                    "caption_publish" => "Publish Captions",
                    "object" => "Object",
                    "text_input" => "Text Input",
                    "layer_transform" => "Layer Transform",
                    "composition" => "Composition Input",
                    "sequence" => "Picture Sequence",
                    "sequencer" => "Sequencer",
                    "layer_stack" => "Layer Stack",
                    "precomp" => "Pre-comp",
                    "canvas" => "Composition",
                    "render_output" => "Render",
                    "image_output" => "Viewer",
                    "composite" => "Composite",
                    "matte" => "Matte",
                    "audio_output" => "Audio Output",
                    "geometry_output" => "3D Output",
                    _ => "Image Output",
                })
            },
            |effect| crate::effects::display_name(&effect.kind),
        )
        .into_owned();
    let mut n = Node {
        material: ["mesh_material", "material"]
            .contains(&kind)
            .then(|| crate::lighting::Surface {
                color: [1.; 3],
                model: crate::lighting::Model::MetallicRoughness,
                smooth: true,
                ..Default::default()
            }),
        generation: [
            "image_generate",
            "hdri_generate",
            "video_generate",
            "wan_video_generate",
            "wan_fast_video_generate",
        ]
        .contains(&kind)
        .then(|| {
            if crate::generation::is_video_kind(kind) {
                crate::generation::Settings {
                    width: 832,
                    height: 480,
                    video: Some(Default::default()),
                    video_workflow: Some(
                        legacy_workflow.unwrap_or(crate::generation::VideoWorkflow::WanFast),
                    ),
                    ..Default::default()
                }
            } else {
                Default::default()
            }
        }),
        maps: (kind == "texture_maps").then(Default::default),
        id: format!("node-{i}"),
        name,
        kind: kind.into(),
        position: [
            40. + (w.nodes.len() % 3) as f32 * 220.,
            45. + (w.nodes.len() / 3) as f32 * 130.,
        ],
        item: None,
        item_name: String::new(),
        item_kind: String::new(),
        object_layer: None,
        effect,
        inputs: if kind == "sequence"
            || kind == "sequencer"
            || kind == "layer_stack"
            || kind == "precomp"
        {
            vec![None; 3]
        } else if kind == "scene" || crate::generation::is_video_kind(kind) {
            vec![None; 2]
        } else {
            vec![]
        },
        timeline_inputs: if kind == "composition" {
            vec![None]
        } else {
            vec![]
        },
        segments: if kind == "sequence" {
            vec![
                Segment {
                    trim: 0,
                    frames: 24
                };
                3
            ]
        } else {
            vec![]
        },
        sequence_audio: false,
        overlap_frames: 0,
        sequencer_slots: if kind == "sequencer" {
            vec![SequencerSlot::default(); 3]
        } else {
            vec![]
        },
        instance: Instance::default(),
        caption_style: if kind == "caption_style" {
            Some(crate::text::TextSource {
                size: 48.,
                alignment: "middle".into(),
                ..Default::default()
            })
        } else {
            None
        },
        caption_key: if kind == "caption_publish" {
            format!(
                "publication-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            )
        } else {
            String::new()
        },
        mode: if kind == "matte" {
            "alpha"
        } else if kind == "captions" {
            "current"
        } else {
            "normal"
        }
        .into(),
    };
    n.inputs = vec![None; inputs(&n).len()];
    n
}
pub fn bind(doc: &Document, node: &mut Node, id: &str) -> WResult<()> {
    if node.item.as_deref() != Some(id) && node.timeline_inputs.iter().any(Option::is_some) {
        return Err(
            "Disconnect this Composition Input's timeline layers before rebinding it".into(),
        );
    }
    let (name, kind) = if let Some(a) = doc.assets.iter().find(|a| a.id == id) {
        (a.name.clone(), a.kind.clone())
    } else if let Some(c) = doc.compositions.iter().find(|c| c.id == id) {
        (c.name.clone(), "composition".into())
    } else {
        return Err("Project item no longer exists".into());
    };
    if ["composition", "precomp", "captions", "caption_publish"].contains(&node.kind.as_str())
        && kind != "composition"
    {
        return Err("Choose a composition for this input".into());
    }
    if node.kind == "text_input" && kind != "text" {
        return Err("Choose an editable text asset".into());
    }
    if node.item.as_deref() != Some(id) {
        node.object_layer = None;
    }
    node.item = Some(id.into());
    node.item_name = name.clone();
    node.item_kind = kind;
    node.name = name;
    Ok(())
}

/// Layers that can be evaluated independently of the source composition's
/// camera, parent chain, and track-matte stack.
pub fn object_layer_supported(doc: &Document, layer: &crate::document::Layer) -> bool {
    !layer.scene_3d
        && layer.camera.is_none()
        && layer.light.is_none()
        && layer.matte.is_none()
        && layer.kind != "null"
        && crate::parenting::link(doc, &layer.id).is_none()
        && !layer.source.as_deref().is_some_and(|id| {
            doc.assets
                .iter()
                .any(|item| item.id == id && item.kind == "audio")
        })
}

fn selected_object_layer<'a>(
    doc: &'a Document,
    node: &Node,
) -> WResult<Option<&'a crate::document::Layer>> {
    let Some(id) = node.object_layer.as_deref() else {
        return Ok(None);
    };
    let layer = doc
        .compositions
        .iter()
        .find(|comp| Some(&comp.id) == node.item.as_ref())
        .and_then(|comp| comp.layers.iter().find(|layer| layer.id == id))
        .ok_or_else(|| format!("Choose a replacement layer for {}", node.name))?;
    if !object_layer_supported(doc, layer) {
        return Err("The selected layer needs its source composition to render".into());
    }
    Ok(Some(layer))
}

fn add_bound_layer(doc: &mut Document, node: &Node, source: &str) -> WResult<String> {
    if let Some(mut layer) = selected_object_layer(doc, node)?.cloned() {
        layer.id = editor::unique_layer_id(doc);
        let id = layer.id.clone();
        let duration = doc.composition().duration;
        if layer.timing.is_none()
            && layer
                .tracks
                .iter()
                .flat_map(|track| &track.keys)
                .any(|key| key.time.compare(duration).is_gt())
        {
            let zero = Time::new(0, 1).map_err(|error| error.to_string())?;
            layer.timing = Some(crate::document::LayerTiming {
                start: zero,
                in_point: zero,
                out_point: duration,
            });
            editor::feature(doc, "layer-timing.v1");
        }
        if let Some(timing) = &mut layer.timing {
            if timing.in_point.compare(duration).is_ge() {
                return Err("The selected layer starts outside the output duration".into());
            }
            if timing.out_point.compare(duration).is_gt() {
                timing.out_point = duration;
            }
        }
        let composition = doc.composition_mut();
        composition.layers.push(layer);
        composition.layer_order.push(id.clone());
        return Ok(id);
    }
    let (id, Command::ReplaceDocument { document }) =
        editor::instance(doc, source).map_err(|error| error.to_string())?
    else {
        unreachable!()
    };
    *doc = document;
    Ok(id)
}

fn apply_instance_transform(layer: &mut crate::document::Layer, node: &Node) {
    for axis in 0..2 {
        layer.position[axis] += node.instance.offset[axis];
    }
    if node.object_layer.is_some() {
        let mut transform = node.instance.clone();
        transform.offset = [0.; 2];
        apply_layer_transform(layer, &transform);
    } else {
        layer.transform = node.instance.transform.clone();
        layer.opacity = node.instance.opacity;
    }
}

fn apply_layer_transform(layer: &mut crate::document::Layer, instance: &Instance) {
    for axis in 0..2 {
        layer.position[axis] += instance.offset[axis];
        layer.transform.anchor[axis] += instance.transform.anchor[axis];
        layer.transform.scale[axis] *= instance.transform.scale[axis];
    }
    layer.transform.rotation += instance.transform.rotation;
    layer.opacity *= instance.opacity;
}

fn direct_visual_source(node: &Node) -> bool {
    matches!(
        node.kind.as_str(),
        "object"
            | "text_input"
            | "composition"
            | "image_generate"
            | "hdri_generate"
            | "video_generate"
            | "wan_video_generate"
            | "wan_fast_video_generate"
    )
}

fn add_time(left: Time, right: Time) -> WResult<Time> {
    Time::wide(
        left.num as i128 * right.den as i128 + right.num as i128 * left.den as i128,
        left.den as i128 * right.den as i128,
    )
    .map_err(|error| error.to_string())
}

/// Resolve the exact duration-following schedule for a Sequencer node.
/// Offsets are relative to each slot's natural cumulative start and expressed
/// in workflow-output frames. A negative start is retained so the source is
/// naturally clipped by the generated composition's time-zero boundary.
pub fn sequencer_schedule(
    doc: &Document,
    workflow: &Workflow,
    node: &Node,
) -> WResult<Vec<SequencerTiming>> {
    if node.kind != "sequencer"
        || node.inputs.is_empty()
        || node.inputs.len() > 8
        || node.sequencer_slots.len() != node.inputs.len()
        || workflow.fps == 0
    {
        return Err("Sequencer inputs or timing settings are invalid".into());
    }
    let mut cursor = Time::new(0, 1).map_err(|error| error.to_string())?;
    let mut schedule = Vec::with_capacity(node.inputs.len());
    for (link, slot) in node.inputs.iter().zip(&node.sequencer_slots) {
        if !(-216000..=216000).contains(&slot.frame_offset) {
            return Err("Sequencer frame offset exceeds 216000 frames".into());
        }
        let link = link.as_ref().ok_or("Connect every Sequencer input")?;
        let source_node = workflow
            .nodes
            .iter()
            .find(|source| source.id == link.node && source.kind == "composition")
            .ok_or("Sequencer accepts Composition Input sources in this version")?;
        let source_id = source_node
            .item
            .as_deref()
            .ok_or("Relink Sequencer source")?;
        let source = doc
            .compositions
            .iter()
            .find(|composition| composition.id == source_id)
            .ok_or("Sequencer source composition no longer exists")?;
        let source_duration = source
            .duration
            .validated()
            .map_err(|error| error.to_string())?;
        if source_duration.num <= 0 {
            return Err("Sequencer source composition duration must be positive".into());
        }
        let offset =
            Time::new(slot.frame_offset, workflow.fps as i64).map_err(|error| error.to_string())?;
        let start = add_time(cursor, offset)?;
        let end = add_time(start, source_duration)?;
        schedule.push(SequencerTiming {
            start,
            end,
            source_duration,
        });
        cursor = add_time(cursor, source_duration)?;
    }
    let zero = Time::new(0, 1).map_err(|error| error.to_string())?;
    let duration = schedule
        .iter()
        .map(|timing| timing.end)
        .max_by(|left, right| left.compare(*right))
        .ok_or("Sequencer has no inputs")?;
    if duration.compare(zero).is_le() || duration.seconds() > 3600. {
        return Err("Sequencer output duration must be positive and at most one hour".into());
    }
    Ok(schedule)
}

pub fn sequencer_duration(schedule: &[SequencerTiming]) -> WResult<Time> {
    schedule
        .iter()
        .map(|timing| timing.end)
        .max_by(|left, right| left.compare(*right))
        .filter(|duration| duration.num > 0 && duration.seconds() <= 3600.)
        .ok_or_else(|| "Sequencer output duration must be positive and at most one hour".into())
}

/// Move a Sequencer slot while keeping its source connection and frame offset
/// attached as one authored item.
pub fn reorder_sequencer_slots(node: &mut Node, from: usize, to: usize) -> WResult<()> {
    if node.kind != "sequencer"
        || node.inputs.len() != node.sequencer_slots.len()
        || from >= node.inputs.len()
        || to >= node.inputs.len()
    {
        return Err("Invalid Sequencer slot reorder".into());
    }
    if from != to {
        let input = node.inputs.remove(from);
        node.inputs.insert(to, input);
        let slot = node.sequencer_slots.remove(from);
        node.sequencer_slots.insert(to, slot);
    }
    Ok(())
}

/// Move a Pre-comp input row while keeping each source connection attached to
/// its row. Empty slots are movable too, so users can rearrange connections
/// before the nested stack is complete.
pub fn reorder_precomp_inputs(node: &mut Node, from: usize, to: usize) -> WResult<()> {
    if node.kind != "precomp" || from >= node.inputs.len() || to >= node.inputs.len() {
        return Err("Invalid Pre-comp input reorder".into());
    }
    if from != to {
        let input = node.inputs.remove(from);
        node.inputs.insert(to, input);
    }
    Ok(())
}

fn reachable_nodes(w: &Workflow, start: &str) -> WResult<BTreeSet<String>> {
    let mut reachable = BTreeSet::new();
    visit(w, start, &mut BTreeSet::new(), &mut reachable, true)?;
    Ok(reachable)
}

fn validate_timeline_source(
    doc: &Document,
    w: &Workflow,
    source: &str,
) -> WResult<BTreeSet<String>> {
    let reachable = reachable_nodes(w, source)?;
    if reachable.len() >= 64 {
        return Err("Timeline source graph is too large to add its output socket".into());
    }
    for id in &reachable {
        let node = w
            .nodes
            .iter()
            .find(|node| &node.id == id)
            .ok_or("Missing source node")?;
        match node.kind.as_str() {
            "object" | "text_input" => {
                let id = node
                    .item
                    .as_deref()
                    .ok_or_else(|| format!("Relink Object input: {}", node.item_name))?;
                if doc.compositions.iter().any(|comp| comp.id == id) {
                    selected_object_layer(doc, node)?;
                } else if !doc.assets.iter().any(|item| {
                    item.id == id
                        && matches!(
                            item.kind.as_str(),
                            "image" | "video" | "solid" | "vector" | "text" | "mesh"
                        )
                }) {
                    return Err("Choose a visual project item for this timeline layer".into());
                }
            }
            "effect" | "composite" | "matte" | "canvas" | "sequence" | "layer_stack" | "scene"
            | "mesh_material" | "layer_transform" => {}
            "precomp" => {
                // A Pre-comp stack is editable in place; spare/empty sockets are
                // valid so users can disconnect or reorder layers without
                // invalidating the whole graph.
            }
            "image_generate"
            | "hdri_generate"
            | "video_generate"
            | "wan_video_generate"
            | "wan_fast_video_generate" => {
                let selected = node
                    .item
                    .as_deref()
                    .ok_or("Generate an output in this node's inspector first")?;
                let is_selected_version = node
                    .generation
                    .as_ref()
                    .is_some_and(|settings| settings.versions.iter().any(|v| v.asset == selected));
                if !is_selected_version {
                    return Err(
                        "Select a saved generated version in this node's inspector first".into(),
                    );
                }
                let asset = doc
                    .assets
                    .iter()
                    .find(|asset| asset.id == selected)
                    .ok_or("Selected generated version is missing")?;
                if asset.kind
                    != if crate::generation::is_video_kind(&node.kind) {
                        "video"
                    } else {
                        "image"
                    }
                {
                    return Err("Selected generated version is not a visual image asset".into());
                }
            }
            "composition" => {
                node.item
                    .as_deref()
                    .filter(|source| doc.compositions.iter().any(|comp| &comp.id == source))
                    .ok_or("Relink Composition Input source")?;
            }
            "sequencer" => {
                if node.inputs.is_empty() || node.inputs.iter().any(Option::is_none) {
                    return Err("Connect every Sequencer input".into());
                }
            }
            _ => {
                return Err(format!(
                    "{} cannot feed a Composition Input timeline layer yet",
                    node.name
                ));
            }
        }
    }
    Ok(reachable)
}

fn stack_for_timeline_input(graph: &graph::Graph) -> WResult<Option<String>> {
    if !graph.enabled {
        return Ok(None);
    }
    let mut outputs = graph.nodes.iter().filter(|node| node.kind == "output");
    let output = outputs
        .next()
        .ok_or("Enabled composition graph has no output")?;
    if outputs.next().is_some() {
        return Err("Enabled composition graph has multiple outputs".into());
    }
    fn walk<'a>(
        graph: &'a graph::Graph,
        id: &str,
        seen: &mut BTreeSet<String>,
        stacks: &mut Vec<&'a str>,
    ) {
        if !seen.insert(id.to_owned()) {
            return;
        }
        if let Some(node) = graph.nodes.iter().find(|node| node.id == id) {
            if node.kind == "composition_stack" {
                stacks.push(&node.id);
            }
            for input in [&node.source, &node.secondary].into_iter().flatten() {
                walk(graph, input, seen, stacks);
            }
        }
    }
    let mut stacks = Vec::new();
    walk(graph, &output.id, &mut BTreeSet::new(), &mut stacks);
    if stacks.len() != 1 {
        return Err(
            "Enable a single reachable Timeline Stack before connecting workflow layers".into(),
        );
    }
    Ok(stacks.first().map(|id| (*id).to_owned()))
}

fn unique_workflow_node_id(w: &Workflow, prefix: &str) -> String {
    let mut suffix = 1usize;
    loop {
        let candidate = format!("{prefix}-{suffix}");
        if w.nodes.iter().all(|node| node.id != candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

fn stable_child_layers(
    doc: &Document,
    built: &Document,
    generated_id: &str,
    bridge: &TimelineBridge,
    reachable: &BTreeSet<String>,
) -> WResult<(
    crate::document::Composition,
    graph::Graph,
    std::collections::BTreeMap<String, String>,
)> {
    let mut composition = built
        .compositions
        .iter()
        .find(|composition| composition.id == generated_id)
        .cloned()
        .ok_or("Workflow build did not produce its composition")?;
    let mut child_layers = std::collections::BTreeMap::new();
    let compiled_map = built
        .extensions
        .get("org.aetherflow.node-instances.v1")
        .and_then(serde_json::Value::as_object);
    let mut child_graph = graph::get_for_composition(built, generated_id).unwrap_or_default();

    // A generated composition's source-layer effects are authored on the
    // materialized child layer, not on the inline Workflow effect node. Carry
    // them forward only when both the old graph and this new compiler result
    // prove the same Workflow node -> layer identity.
    let prior_composition = if bridge.generated_composition.is_empty() {
        None
    } else {
        Some(
            doc.compositions
                .iter()
                .find(|composition| composition.id == bridge.generated_composition)
                .ok_or(
                    "Cannot refresh workflow bridge: its previous generated composition is missing",
                )?,
        )
    };
    let prior_graph = prior_composition
        .and_then(|_| graph::get_for_composition(doc, &bridge.generated_composition));
    let mut prior_source_layers = BTreeMap::<String, String>::new();
    let mut prior_layer_owners = BTreeMap::<String, String>::new();
    let mut prior_effects = BTreeMap::<String, Vec<Effect>>::new();
    if let Some(prior_composition) = prior_composition {
        let has_effects = prior_composition
            .layers
            .iter()
            .any(|layer| !layer.effects.is_empty());
        if has_effects && prior_graph.is_none() {
            return Err(
                "Cannot safely refresh workflow bridge: child effect ownership is unavailable; reconnect the timeline input after exporting its layer effects".into(),
            );
        }
        if let Some(prior_graph) = prior_graph.as_ref() {
            for node in prior_graph
                .nodes
                .iter()
                .filter(|node| node.kind == "source")
            {
                let Some(layer_id) = node.layer.as_ref() else {
                    continue;
                };
                if !prior_composition
                    .layers
                    .iter()
                    .any(|layer| &layer.id == layer_id)
                {
                    continue;
                }
                if let Some(ledger_layer) = bridge.child_layers.get(&node.id) {
                    if ledger_layer != layer_id {
                        return Err(format!(
                            "Cannot safely refresh workflow child {}: its stored layer mapping is stale; reconnect the timeline input",
                            node.id
                        ));
                    }
                }
                if let Some(previous) =
                    prior_source_layers.insert(node.id.clone(), layer_id.clone())
                {
                    if previous != *layer_id {
                        return Err(format!(
                            "Cannot safely refresh workflow child {}: its generated source mapping is ambiguous; reconnect the timeline input",
                            node.id
                        ));
                    }
                }
                if let Some(previous) = prior_layer_owners.insert(layer_id.clone(), node.id.clone())
                {
                    if previous != node.id {
                        return Err(format!(
                            "Cannot safely refresh workflow layer {}: multiple generated source nodes claim it; reconnect the timeline input",
                            layer_id
                        ));
                    }
                }
            }
        }
        for (node_id, layer_id) in &bridge.child_layers {
            if !prior_composition
                .layers
                .iter()
                .any(|layer| &layer.id == layer_id)
            {
                continue;
            }
            if prior_source_layers.get(node_id) != Some(layer_id) {
                return Err(format!(
                    "Cannot safely refresh workflow child {node_id}: its stored layer mapping has no matching generated source; reconnect the timeline input"
                ));
            }
        }
        for layer in prior_composition
            .layers
            .iter()
            .filter(|layer| !layer.effects.is_empty())
        {
            let node_id = prior_layer_owners.get(&layer.id).ok_or_else(|| {
                format!(
                    "Cannot safely refresh workflow layer {}: its effect stack has no proven source owner; reconnect the timeline input after exporting its layer effects",
                    layer.id
                )
            })?;
            if bridge
                .child_layers
                .get(node_id)
                .is_some_and(|mapped| mapped != &layer.id)
            {
                return Err(format!(
                    "Cannot safely refresh workflow child {node_id}: its stored layer mapping is stale; reconnect the timeline input"
                ));
            }
            if reachable.contains(node_id) {
                let compiled_id = compiled_map
                    .and_then(|map| map.get(node_id))
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| {
                        format!(
                            "Cannot safely refresh workflow child {node_id}: its edited layer is no longer a compiled source; remove or export its layer effects first"
                        )
                    })?;
                let new_source_matches = child_graph.nodes.iter().any(|node| {
                    node.id == *node_id
                        && node.kind == "source"
                        && node.layer.as_deref() == Some(compiled_id)
                });
                if !new_source_matches
                    || !composition
                        .layers
                        .iter()
                        .any(|candidate| candidate.id == compiled_id)
                {
                    return Err(format!(
                        "Cannot safely refresh workflow child {node_id}: the new compiled source does not match its edited layer; reconnect the timeline input"
                    ));
                }
                prior_effects.insert(node_id.clone(), layer.effects.clone());
            }
        }
    }
    let mut remap = std::collections::BTreeMap::new();
    let mut used: BTreeSet<String> = doc
        .assets
        .iter()
        .map(|asset| asset.id.clone())
        .chain(std::iter::once(doc.document_id.clone()))
        .chain(
            doc.compositions
                .iter()
                .filter(|candidate| candidate.id != bridge.generated_composition)
                .flat_map(|composition| {
                    std::iter::once(composition.id.clone())
                        .chain(composition.layers.iter().map(|layer| layer.id.clone()))
                }),
        )
        .chain(
            built
                .compositions
                .iter()
                .filter(|composition| composition.id != generated_id)
                .flat_map(|composition| {
                    std::iter::once(composition.id.clone())
                        .chain(composition.layers.iter().map(|layer| layer.id.clone()))
                }),
        )
        .collect();
    used.insert(generated_id.to_owned());
    for node_id in reachable {
        let Some(old_id) = compiled_map
            .and_then(|map| map.get(node_id))
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        let stable = if let Some(stable) = bridge.child_layers.get(node_id) {
            stable.clone()
        } else if let Some(stable) = prior_source_layers.get(node_id) {
            stable.clone()
        } else {
            let mut serial = 1u64;
            loop {
                let candidate = format!("solid-{serial}");
                if used.insert(candidate.clone()) {
                    break candidate;
                }
                serial += 1;
            }
        };
        remap.insert(old_id.to_owned(), stable.clone());
        child_layers.insert(node_id.clone(), stable);
    }
    for layer in &mut composition.layers {
        if let Some(stable) = remap.get(&layer.id) {
            layer.id = stable.clone();
        }
    }
    for id in &mut composition.layer_order {
        if let Some(stable) = remap.get(id) {
            *id = stable.clone();
        }
    }
    for node in &mut child_graph.nodes {
        if let Some(layer) = node.layer.as_mut() {
            if let Some(stable) = remap.get(layer) {
                *layer = stable.clone();
            }
        }
        for binding in &mut node.layer_inputs {
            if let Some(stable) = remap.get(&binding.layer_id) {
                binding.layer_id = stable.clone();
            }
        }
    }
    let stable_effects: BTreeMap<_, _> = prior_effects
        .into_iter()
        .filter_map(|(node_id, effects)| {
            child_layers
                .get(&node_id)
                .map(|layer_id| (layer_id.clone(), effects))
        })
        .collect();
    for layer in &mut composition.layers {
        if let Some(effects) = stable_effects.get(&layer.id) {
            layer.effects = effects.clone();
        }
    }
    Ok((composition, child_graph, child_layers))
}

/// Materialize one Image connection from a workflow into a canonical timeline
/// layer on a bound Composition Input. Replacing a connection on the same
/// socket preserves the connection, child-composition and timeline-layer IDs.
pub fn connect_timeline_input(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    input: usize,
    source_node: &str,
    source_port: &str,
) -> WResult<Document> {
    if input >= 8 || !matches!(source_port, "Layer" | "Image") {
        return Err("Composition Layers accepts up to eight layer-compatible sources".into());
    }
    let mut next = doc.clone();
    let mut book = read(doc)?;
    let wi = book
        .workflows
        .iter()
        .position(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    let workflow = &mut book.workflows[wi];
    let target_index = workflow
        .nodes
        .iter()
        .position(|node| node.id == target_node && node.kind == "composition")
        .ok_or("Composition Input missing")?;
    let target_composition = workflow.nodes[target_index]
        .item
        .clone()
        .ok_or("Bind the Composition Input to a composition first")?;
    if !doc
        .compositions
        .iter()
        .any(|composition| composition.id == target_composition)
    {
        return Err("Bound composition no longer exists".into());
    }
    let source_index = workflow
        .nodes
        .iter()
        .position(|node| node.id == source_node)
        .ok_or("Source node missing")?;
    if !source_has_port(&workflow.nodes[source_index], source_port) {
        return Err("Source output socket does not exist".into());
    }
    let reachable = validate_timeline_source(doc, workflow, source_node)?;
    let mut bridges = timeline_bridges(doc)?;
    if bridges.version != 1 {
        return Err("Unsupported timeline bridge version".into());
    }
    let old_link = workflow.nodes[target_index]
        .timeline_inputs
        .get(input)
        .and_then(Option::as_ref)
        .cloned();
    let existing_index = bridges.bridges.iter().position(|bridge| {
        bridge.workflow_id == workflow_id
            && bridge.target_node == target_node
            && bridge.input == input
    });
    let connection_id = if let Some(link) = &old_link {
        if let Some(index) = existing_index {
            if bridges.bridges[index].connection_id != link.connection_id {
                return Err("Timeline socket bridge identity is inconsistent".into());
            }
        }
        link.connection_id.clone()
    } else {
        if existing_index.is_some() {
            return Err("Timeline bridge exists without its workflow socket".into());
        }
        let mut n = 1usize;
        while bridges
            .bridges
            .iter()
            .any(|bridge| bridge.connection_id == format!("timeline-bridge-{n}"))
        {
            n += 1;
        }
        format!("timeline-bridge-{n}")
    };
    let prior = existing_index.map(|index| bridges.bridges[index].clone());
    if prior
        .as_ref()
        .is_some_and(|bridge| bridge.target_composition != target_composition)
    {
        return Err("Disconnect this timeline layer before rebinding its Composition Input".into());
    }
    if workflow.nodes[target_index].timeline_inputs.len() <= input {
        workflow.nodes[target_index]
            .timeline_inputs
            .resize(input + 1, None);
    }
    workflow.nodes[target_index].timeline_inputs[input] = Some(TimelineLink {
        connection_id: connection_id.clone(),
        node: source_node.into(),
        port: source_port.into(),
    });
    let target = doc
        .compositions
        .iter()
        .find(|composition| composition.id == target_composition)
        .unwrap();
    let settings = (
        target.width,
        target.height,
        target.fps,
        target.duration,
        target.working_space.clone(),
        target.coverage.clone(),
    );
    let target_graph = graph::get_for_composition(doc, &target_composition).unwrap_or_default();
    let stack_id = stack_for_timeline_input(&target_graph)?;

    let mut branch = Workflow {
        id: workflow.id.clone(),
        name: workflow.name.clone(),
        width: settings.0,
        height: settings.1,
        fps: ((settings.2.num as f64 / settings.2.den as f64).round() as u32).clamp(1, 240),
        frames: ((settings.3.num as f64 / settings.3.den as f64)
            * ((settings.2.num as f64 / settings.2.den as f64).round()))
        .ceil()
        .clamp(1., 216000.) as u32,
        nodes: workflow
            .nodes
            .iter()
            .filter(|node| reachable.contains(&node.id))
            .cloned()
            .collect(),
    };
    for node in &mut branch.nodes {
        node.timeline_inputs.clear();
    }
    let mut sink = new_node(&branch, "render_output");
    sink.id = unique_workflow_node_id(&branch, &format!("bridge-output-{}", connection_id));
    sink.inputs = vec![Some(Link {
        node: source_node.into(),
        // A project object exposes its comp-instance as Layer, while the
        // temporary render sink consumes the source's pixels as Image.
        port: if source_port == "Layer" {
            "Layer"
        } else {
            source_port
        }
        .into(),
    })];
    let sink_id = sink.id.clone();
    branch.nodes.push(sink);
    // The ordinary workflow compiler validates its output document. A bridge
    // being refreshed must not carry the prior bridge ledger into this
    // temporary, timeline-link-free compilation document.
    let mut build_doc = doc.clone();
    build_doc.extensions.remove(TIMELINE_BRIDGES_EXT);
    build_doc
        .required_features
        .retain(|feature| feature != TIMELINE_BRIDGES_FEATURE);
    let (built, compiled_id) = build(&build_doc, &branch, &sink_id)?;
    let temporary = TimelineBridge {
        connection_id: connection_id.clone(),
        workflow_id: workflow_id.into(),
        target_node: target_node.into(),
        input,
        target_composition: target_composition.clone(),
        source_node: source_node.into(),
        source_port: source_port.into(),
        generated_composition: prior
            .as_ref()
            .map(|bridge| bridge.generated_composition.clone())
            .unwrap_or_default(),
        layer_id: prior
            .as_ref()
            .map(|bridge| bridge.layer_id.clone())
            .unwrap_or_default(),
        instance_composition: prior
            .as_ref()
            .and_then(|bridge| bridge.instance_composition.clone()),
        instance_layer: prior
            .as_ref()
            .and_then(|bridge| bridge.instance_layer.clone()),
        source_fingerprint: prior
            .as_ref()
            .map(|bridge| bridge.source_fingerprint.clone())
            .unwrap_or_default(),
        child_layers: prior
            .as_ref()
            .map(|bridge| bridge.child_layers.clone())
            .unwrap_or_default(),
    };
    let (mut generated, child_graph, child_layers) =
        stable_child_layers(doc, &built, &compiled_id, &temporary, &reachable)?;
    // Workflow sources such as Pre-comp create project compositions of their
    // own. The bridge stores the compiled output composition separately, so
    // retain any newly materialized nested compositions it references too.
    let nested_compositions: Vec<_> = built
        .compositions
        .iter()
        .filter(|composition| {
            composition.id != compiled_id
                && !next
                    .compositions
                    .iter()
                    .any(|existing| existing.id == composition.id)
        })
        .cloned()
        .collect();
    next.compositions.extend(nested_compositions);
    for feature in &built.required_features {
        editor::feature(&mut next, feature);
    }
    generated.id = if let Some(prior) = &prior {
        prior.generated_composition.clone()
    } else {
        compiled_id.clone()
    };
    generated.width = settings.0;
    generated.height = settings.1;
    generated.fps = settings.2;
    generated.duration = settings.3;
    generated.working_space = settings.4;
    generated.coverage = settings.5;
    if generated
        .layers
        .iter()
        .any(|layer| !layer.transform.is_default())
    {
        // The temporary workflow build owns its own feature list; this bridge
        // copies only its generated composition into the live project. Admit
        // the transform feature on the destination before validating it.
        editor::feature(&mut next, "transform-2d.v1");
    }
    let generated_id = generated.id.clone();
    if let Some(index) = next
        .compositions
        .iter()
        .position(|composition| composition.id == generated_id)
    {
        next.compositions[index] = generated;
    } else {
        next.compositions.push(generated);
    }
    if child_graph.nodes.is_empty() {
        next.extensions
            .get_mut(graph::EXT)
            .and_then(serde_json::Value::as_object_mut)
            .map(|graphs| graphs.remove(&compiled_id));
    } else {
        graph::store_for_composition(&mut next, &generated_id, &child_graph);
        if compiled_id != generated_id {
            if let Some(graphs) = next
                .extensions
                .get_mut(graph::EXT)
                .and_then(serde_json::Value::as_object_mut)
            {
                graphs.remove(&compiled_id);
            }
        }
    }
    let source_node_id = source_node.to_string();
    let source_node = &workflow.nodes[source_index];
    let wants_instance_wrapper = graph_output_instance_kind(&source_node.kind)
        && source_node.instance != Instance::default();
    let old_instance_composition = prior
        .as_ref()
        .and_then(|bridge| bridge.instance_composition.clone());
    let (instance_composition, instance_layer) = update_timeline_instance_wrapper(
        &mut next,
        &generated_id,
        source_node,
        prior.as_ref(),
        wants_instance_wrapper,
    )?;
    let render_source = instance_composition.as_deref().unwrap_or(&generated_id);
    let layer_id = if let Some(prior) = &prior {
        prior.layer_id.clone()
    } else {
        let active = next.active_composition.clone();
        next.active_composition = Some(target_composition.clone());
        let (layer_id, Command::ReplaceDocument { document }) =
            editor::centered_instance(&next, &generated_id).map_err(|error| error.to_string())?
        else {
            return Err("Could not create timeline instance".into());
        };
        next = document;
        next.active_composition = active;
        if let Some(layer) = next
            .compositions
            .iter_mut()
            .find(|composition| composition.id == target_composition)
            .and_then(|composition| {
                composition
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == layer_id)
            })
        {
            layer.name = workflow.nodes[source_index].name.clone();
            layer.source = Some(render_source.to_string());
        }
        if let Some(stack_id) = stack_id {
            let mut target_graph =
                graph::get_for_composition(&next, &target_composition).unwrap_or_default();
            let mut input_node = graph::new_node(&target_graph, "layer_input");
            let mut suffix = 1usize;
            loop {
                let candidate = format!("timeline-input-{}-{suffix}", connection_id);
                if target_graph.nodes.iter().all(|node| node.id != candidate) {
                    input_node.id = candidate;
                    break;
                }
                suffix += 1;
            }
            input_node.layer = Some(layer_id.clone());
            let input_node_id = input_node.id.clone();
            target_graph.nodes.push(input_node);
            let stack = target_graph
                .nodes
                .iter_mut()
                .find(|node| node.id == stack_id)
                .ok_or("Timeline Stack missing")?;
            stack.layer_inputs.push(graph::LayerInputBinding {
                layer_id: layer_id.clone(),
                node_id: input_node_id,
            });
            graph::store_for_composition(&mut next, &target_composition, &target_graph);
        }
        layer_id
    };
    if let Some(layer) = next
        .compositions
        .iter_mut()
        .find(|composition| composition.id == target_composition)
        .and_then(|composition| {
            composition
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
        })
    {
        // Only the source edge is bridge-owned. Position, transform, opacity,
        // timing, masks, effects, and all other user row edits remain intact.
        layer.source = Some(render_source.to_string());
    } else {
        return Err("Timeline bridge layer disappeared during update".into());
    }
    if let Some(old_wrapper) = old_instance_composition.as_deref() {
        if instance_composition.as_deref() != Some(old_wrapper)
            && !composition_is_referenced(&next, old_wrapper, Some(&connection_id))?
        {
            next.compositions
                .retain(|composition| composition.id != old_wrapper);
            if let Some(graphs) = next
                .extensions
                .get_mut(graph::EXT)
                .and_then(serde_json::Value::as_object_mut)
            {
                graphs.remove(old_wrapper);
            }
        }
    }
    editor::feature(&mut next, "composition-instances.v1");
    let record = TimelineBridge {
        connection_id,
        workflow_id: workflow_id.into(),
        target_node: target_node.into(),
        input,
        target_composition,
        source_node: source_node_id.clone(),
        source_port: source_port.into(),
        generated_composition: generated_id,
        layer_id,
        instance_composition,
        instance_layer,
        source_fingerprint: timeline_source_fingerprint(&next, workflow, &source_node_id)?,
        child_layers,
    };
    if let Some(index) = existing_index {
        bridges.bridges[index] = record;
    } else {
        bridges.bridges.push(record);
    }
    store_raw(&mut next, &book)?;
    store_timeline_bridges(&mut next, &bridges)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

fn graph_output_instance_kind(kind: &str) -> bool {
    matches!(
        kind,
        "effect" | "composite" | "matte" | "canvas" | "layer_stack"
    )
}

fn update_timeline_instance_wrapper(
    doc: &mut Document,
    generated_id: &str,
    source: &Node,
    prior: Option<&TimelineBridge>,
    wanted: bool,
) -> WResult<(Option<String>, Option<String>)> {
    let prior_ids = prior.and_then(|bridge| {
        bridge
            .instance_composition
            .as_deref()
            .zip(bridge.instance_layer.as_deref())
    });
    if let Some(bridge) = prior {
        if bridge.instance_composition.is_some() != bridge.instance_layer.is_some() {
            return Err("Timeline instance wrapper identity is incomplete".into());
        }
    }
    if !wanted {
        return Ok((None, None));
    }

    let base = doc
        .compositions
        .iter()
        .find(|composition| composition.id == generated_id)
        .cloned()
        .ok_or("Generated timeline composition missing")?;
    let (wrapper_id, inner_layer_id) = if let Some((wrapper_id, layer_id)) = prior_ids {
        (wrapper_id.to_string(), layer_id.to_string())
    } else {
        let wrapper_id = editor::unique_layer_id(doc);
        let mut wrapper = base.clone();
        wrapper.id = wrapper_id.clone();
        wrapper.name = format!("{} · Instance", source.name);
        wrapper.layers.clear();
        wrapper.layer_order.clear();
        doc.compositions.push(wrapper);
        let previous_active = doc.active_composition.clone();
        doc.active_composition = Some(wrapper_id.clone());
        let created = editor::instance(doc, generated_id).map_err(|error| error.to_string());
        let (inner_layer_id, Command::ReplaceDocument { document }) = created? else {
            return Err("Could not create graph-output instance wrapper".into());
        };
        *doc = document;
        doc.active_composition = previous_active;
        (wrapper_id, inner_layer_id)
    };

    let wrapper = doc
        .compositions
        .iter_mut()
        .find(|composition| composition.id == wrapper_id)
        .ok_or("Timeline instance wrapper composition missing")?;
    wrapper.name = format!("{} · Instance", source.name);
    wrapper.width = base.width;
    wrapper.height = base.height;
    wrapper.fps = base.fps;
    wrapper.duration = base.duration;
    wrapper.working_space = base.working_space;
    wrapper.coverage = base.coverage;
    let wrapper_size = [wrapper.width as f64, wrapper.height as f64];
    let inner = wrapper
        .layers
        .iter_mut()
        .find(|layer| layer.id == inner_layer_id)
        .ok_or("Timeline instance wrapper layer missing")?;
    inner.source = Some(generated_id.to_string());
    inner.position = [
        (wrapper_size[0] - base.width as f64) / 2. + source.instance.offset[0],
        (wrapper_size[1] - base.height as f64) / 2. + source.instance.offset[1],
    ];
    inner.transform = source.instance.transform.clone();
    inner.opacity = source.instance.opacity;
    editor::feature(doc, "composition-instances.v1");
    if !source.instance.transform.is_default() {
        editor::feature(doc, "transform-2d.v1");
    }
    Ok((Some(wrapper_id), Some(inner_layer_id)))
}

fn composition_is_referenced(
    doc: &Document,
    id: &str,
    replaced_connection: Option<&str>,
) -> WResult<bool> {
    Ok(doc.active_composition.as_deref() == Some(id)
        || doc
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .any(|layer| layer.source.as_deref() == Some(id))
        || read(doc)?
            .workflows
            .iter()
            .flat_map(|workflow| &workflow.nodes)
            .any(|node| node.item.as_deref() == Some(id))
        || timeline_bridges(doc)?.bridges.iter().any(|bridge| {
            Some(bridge.connection_id.as_str()) != replaced_connection
                && (bridge.generated_composition == id
                    || bridge.instance_composition.as_deref() == Some(id))
        }))
}

/// Remove a linked timeline layer and its workflow edge as one document edit.
pub fn disconnect_timeline_input(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    input: usize,
) -> WResult<Document> {
    let mut next = doc.clone();
    let mut book = read(doc)?;
    let workflow = book
        .workflows
        .iter_mut()
        .find(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    let node = workflow
        .nodes
        .iter_mut()
        .find(|node| node.id == target_node && node.kind == "composition")
        .ok_or("Composition Input missing")?;
    let link = node
        .timeline_inputs
        .get_mut(input)
        .and_then(Option::take)
        .ok_or("Timeline socket is not connected")?;
    let mut bridges = timeline_bridges(doc)?;
    let index = bridges
        .bridges
        .iter()
        .position(|bridge| bridge.connection_id == link.connection_id)
        .ok_or("Timeline bridge record missing")?;
    let bridge = bridges.bridges.remove(index);
    // A generated bridge output can be selected in the Composition viewer.
    // That editor selection is not an independent project owner: once the
    // connection is removed, return the viewer to its Composition Input.
    if next.active_composition.as_deref() == Some(bridge.generated_composition.as_str())
        || bridge
            .instance_composition
            .as_deref()
            .is_some_and(|id| next.active_composition.as_deref() == Some(id))
    {
        next.active_composition = Some(bridge.target_composition.clone());
    }
    let parenting = crate::parenting::active(doc)
        && (crate::parenting::link(doc, &bridge.layer_id).is_some()
            || doc
                .compositions
                .iter()
                .find(|composition| composition.id == bridge.target_composition)
                .is_some_and(|composition| {
                    composition.layers.iter().any(|layer| {
                        crate::parenting::link(doc, &layer.id)
                            .and_then(|link| link.parent)
                            .as_deref()
                            == Some(bridge.layer_id.as_str())
                    })
                }));
    if parenting {
        return Err(
            "Detach parenting relationships before disconnecting this timeline layer".into(),
        );
    }
    if let Some(composition) = next
        .compositions
        .iter_mut()
        .find(|composition| composition.id == bridge.target_composition)
    {
        composition
            .layers
            .retain(|layer| layer.id != bridge.layer_id);
        composition.layer_order.retain(|id| id != &bridge.layer_id);
    }
    if let Some(instance_composition) = bridge.instance_composition.as_deref() {
        if !composition_is_referenced(&next, instance_composition, Some(&bridge.connection_id))? {
            next.compositions
                .retain(|composition| composition.id != instance_composition);
            if let Some(graphs) = next
                .extensions
                .get_mut(graph::EXT)
                .and_then(serde_json::Value::as_object_mut)
            {
                graphs.remove(instance_composition);
            }
        }
    }
    let still_referenced = next
        .compositions
        .iter()
        .flat_map(|composition| &composition.layers)
        .any(|layer| layer.source.as_deref() == Some(bridge.generated_composition.as_str()))
        || next.active_composition.as_deref() == Some(bridge.generated_composition.as_str())
        || read(&next)?
            .workflows
            .iter()
            .flat_map(|workflow| &workflow.nodes)
            .any(|node| node.item.as_deref() == Some(bridge.generated_composition.as_str()));
    if !still_referenced {
        next.compositions
            .retain(|composition| composition.id != bridge.generated_composition);
        if let Some(graphs) = next
            .extensions
            .get_mut(graph::EXT)
            .and_then(serde_json::Value::as_object_mut)
        {
            graphs.remove(&bridge.generated_composition);
        }
    }
    if let Some(target_graph) = graph::get_for_composition(&next, &bridge.target_composition) {
        let mut target_graph = target_graph;
        let input_ids: BTreeSet<String> = target_graph
            .nodes
            .iter()
            .filter(|node| {
                node.kind == "layer_input"
                    && node.layer.as_deref() == Some(bridge.layer_id.as_str())
            })
            .map(|node| node.id.clone())
            .collect();
        target_graph
            .nodes
            .retain(|node| !input_ids.contains(&node.id));
        for node in &mut target_graph.nodes {
            node.layer_inputs
                .retain(|binding| binding.layer_id != bridge.layer_id);
        }
        graph::store_for_composition(&mut next, &bridge.target_composition, &target_graph);
    }
    store_raw(&mut next, &book)?;
    store_timeline_bridges(&mut next, &bridges)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Convert one persisted legacy Composition Input overlay into a canonical
/// editable timeline instance without changing the saved workflow on failure.
pub fn convert_overlay_to_timeline(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    overlay_input: usize,
    timeline_input: usize,
) -> WResult<Document> {
    let book = read(doc)?;
    let workflow = book
        .workflows
        .iter()
        .find(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    let target = workflow
        .nodes
        .iter()
        .find(|node| node.id == target_node && node.kind == "composition")
        .ok_or("Composition Input missing")?;
    let link = target
        .inputs
        .get(overlay_input)
        .and_then(Option::as_ref)
        .ok_or("Legacy overlay input is not connected")?
        .clone();
    let mut next = connect_timeline_input(
        doc,
        workflow_id,
        target_node,
        timeline_input,
        &link.node,
        &link.port,
    )?;
    let mut updated = read(&next)?;
    let target = updated
        .workflows
        .iter_mut()
        .find(|workflow| workflow.id == workflow_id)
        .and_then(|workflow| {
            workflow
                .nodes
                .iter_mut()
                .find(|node| node.id == target_node)
        })
        .ok_or("Composition Input missing")?;
    let overlay = target
        .inputs
        .get_mut(overlay_input)
        .ok_or("Legacy overlay input is missing")?;
    if overlay.as_ref() != Some(&link) {
        return Err("Legacy overlay changed during conversion".into());
    }
    *overlay = None;
    store(&mut next, &updated)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Remove a canonical parent layer and its workflow socket together when it
/// is owned by a timeline bridge. Ordinary duplicated layers are left alone.
pub fn remove_timeline_layer(
    doc: &Document,
    target_composition: &str,
    layer_id: &str,
) -> WResult<Document> {
    let bridges = timeline_bridges(doc)?;
    let Some(bridge) = bridges.bridges.iter().find(|bridge| {
        bridge.target_composition == target_composition && bridge.layer_id == layer_id
    }) else {
        return Ok(doc.clone());
    };
    disconnect_timeline_input(doc, &bridge.workflow_id, &bridge.target_node, bridge.input)
}

/// Delete one workflow node and atomically clear bridges it owns. Connections
/// from the deleted node are disconnected, leaving downstream sockets empty.
pub fn remove_workflow_node(doc: &Document, workflow_id: &str, node_id: &str) -> WResult<Document> {
    let mut next = doc.clone();
    let bridge_book = timeline_bridges(doc)?;
    let workflow_book = read(doc)?;
    let owned: Vec<(String, usize)> = bridge_book
        .bridges
        .into_iter()
        .filter_map(|bridge| {
            if bridge.workflow_id != workflow_id {
                return None;
            }
            let affects_bridge = bridge.target_node == node_id
                || workflow_book
                    .workflows
                    .iter()
                    .find(|workflow| workflow.id == workflow_id)
                    .is_some_and(|workflow| {
                        workflow_upstream_nodes(workflow, &bridge.source_node).contains(node_id)
                    });
            affects_bridge.then_some((bridge.target_node, bridge.input))
        })
        .collect();
    for (target, input) in owned {
        next = disconnect_timeline_input(&next, workflow_id, &target, input)?;
    }
    let mut book = read(&next)?;
    let workflow = book
        .workflows
        .iter_mut()
        .find(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    if !workflow.nodes.iter().any(|node| node.id == node_id) {
        return Err("Node missing".into());
    }
    workflow.nodes.retain(|node| node.id != node_id);
    for node in &mut workflow.nodes {
        for input in &mut node.inputs {
            if input.as_ref().is_some_and(|link| link.node == node_id) {
                *input = None;
            }
        }
        for input in &mut node.timeline_inputs {
            if input.as_ref().is_some_and(|link| link.node == node_id) {
                *input = None;
            }
        }
    }
    store_raw(&mut next, &book)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Reorder Composition Input socket values to match the canonical timeline
/// order for bridge-owned rows. Only occupied bridge sockets are permuted;
/// empty sockets and ordinary, unlinked timeline rows keep their positions.
/// Connection IDs and generated layer identities remain unchanged.
pub fn sync_timeline_input_order(doc: &Document, target_composition: &str) -> WResult<Document> {
    let mut next = doc.clone();
    let mut book = read(doc)?;
    let mut bridges = timeline_bridges(doc)?;
    let order: BTreeMap<_, _> = doc
        .compositions
        .iter()
        .find(|composition| composition.id == target_composition)
        .ok_or("Target composition missing")?
        .layer_order
        .iter()
        .enumerate()
        .map(|(index, layer_id)| (layer_id.clone(), index))
        .collect();

    let mut by_target = BTreeMap::<(String, String), Vec<usize>>::new();
    for (index, bridge) in bridges.bridges.iter().enumerate() {
        if bridge.target_composition == target_composition {
            by_target
                .entry((bridge.workflow_id.clone(), bridge.target_node.clone()))
                .or_default()
                .push(index);
        }
    }
    for ((workflow_id, target_node), bridge_indexes) in by_target {
        let workflow = book
            .workflows
            .iter_mut()
            .find(|workflow| workflow.id == workflow_id)
            .ok_or("Bridge workflow missing")?;
        let node = workflow
            .nodes
            .iter_mut()
            .find(|node| node.id == target_node && node.kind == "composition")
            .ok_or("Bridge Composition Input missing")?;
        let mut slots: Vec<_> = bridge_indexes
            .iter()
            .map(|index| bridges.bridges[*index].input)
            .collect();
        slots.sort_unstable();
        let mut links: Vec<_> = bridge_indexes
            .iter()
            .map(|index| {
                let bridge = &bridges.bridges[*index];
                let link = node
                    .timeline_inputs
                    .get(bridge.input)
                    .and_then(Option::as_ref)
                    .ok_or("Bridge socket link missing")?;
                if link.connection_id != bridge.connection_id {
                    return Err("Bridge socket identity mismatch".into());
                }
                Ok((
                    order.get(&bridge.layer_id).copied().unwrap_or(usize::MAX),
                    link.clone(),
                    *index,
                ))
            })
            .collect::<WResult<_>>()?;
        links.sort_by_key(|(rank, _, _)| *rank);
        for (slot, (_, link, bridge_index)) in slots.into_iter().zip(links) {
            if node.timeline_inputs.len() <= slot {
                node.timeline_inputs.resize(slot + 1, None);
            }
            node.timeline_inputs[slot] = Some(link);
            bridges.bridges[bridge_index].input = slot;
        }
    }
    store_raw(&mut next, &book)?;
    store_timeline_bridges(&mut next, &bridges)?;
    next.validate().map_err(|error| error.to_string())?;
    Ok(next)
}

/// Swap two rows in a Composition Input's visible canonical stack. Rows can be
/// either bridge-owned connected layers or existing layers in the bound
/// composition. Connected socket identities follow their layer IDs afterward.
pub fn reorder_composition_rows(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    from: usize,
    to: usize,
) -> WResult<Document> {
    if from == to {
        return Ok(doc.clone());
    }
    let book = read(doc)?;
    let node = book
        .workflows
        .iter()
        .find(|workflow| workflow.id == workflow_id)
        .and_then(|workflow| {
            workflow
                .nodes
                .iter()
                .find(|node| node.id == target_node && node.kind == "composition")
        })
        .ok_or("Composition Input missing")?;
    let composition_id = node.item.as_deref().ok_or("Bind a composition first")?;
    let mut reordered = doc.clone();
    let composition = reordered
        .compositions
        .iter_mut()
        .find(|composition| composition.id == composition_id)
        .ok_or("Bound composition missing")?;
    if from >= composition.layer_order.len() || to >= composition.layer_order.len() {
        return Err("Composition stack row is out of range".into());
    }
    let moved = composition.layer_order.remove(from);
    composition.layer_order.insert(to, moved);
    sync_timeline_input_order(&reordered, composition_id)
}

/// Swap two connected Composition Input sockets and their canonical timeline
/// rows. Retained for callers that address the older socket-index interface.
pub fn reorder_timeline_inputs(
    doc: &Document,
    workflow_id: &str,
    target_node: &str,
    from: usize,
    to: usize,
) -> WResult<Document> {
    if from == to {
        return Ok(doc.clone());
    }
    let book = read(doc)?;
    let workflow = book
        .workflows
        .iter()
        .find(|workflow| workflow.id == workflow_id)
        .ok_or("Workflow missing")?;
    let node = workflow
        .nodes
        .iter()
        .find(|node| node.id == target_node && node.kind == "composition")
        .ok_or("Composition Input missing")?;
    let first = node
        .timeline_inputs
        .get(from)
        .and_then(Option::as_ref)
        .ok_or("Source Layers socket is not connected")?;
    let second = node
        .timeline_inputs
        .get(to)
        .and_then(Option::as_ref)
        .ok_or("Destination Layers socket is not connected")?;
    let bridges = timeline_bridges(doc)?;
    let layer_for = |connection_id: &str| {
        bridges
            .bridges
            .iter()
            .find(|bridge| bridge.connection_id == connection_id)
            .map(|bridge| (bridge.target_composition.clone(), bridge.layer_id.clone()))
            .ok_or_else(|| "Timeline bridge record missing".to_string())
    };
    let (target_composition, first_layer) = layer_for(&first.connection_id)?;
    let (second_composition, second_layer) = layer_for(&second.connection_id)?;
    if target_composition != second_composition {
        return Err("Connected sockets target different compositions".into());
    }
    let mut reordered = doc.clone();
    let composition = reordered
        .compositions
        .iter_mut()
        .find(|composition| composition.id == target_composition)
        .ok_or("Target composition missing")?;
    let first_position = composition
        .layer_order
        .iter()
        .position(|layer_id| layer_id == &first_layer)
        .ok_or("First linked timeline row is missing")?;
    let second_position = composition
        .layer_order
        .iter()
        .position(|layer_id| layer_id == &second_layer)
        .ok_or("Second linked timeline row is missing")?;
    composition
        .layer_order
        .swap(first_position, second_position);
    sync_timeline_input_order(&reordered, &target_composition)
}

fn workflow_upstream_nodes(workflow: &Workflow, start: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut pending = vec![start.to_owned()];
    while let Some(id) = pending.pop() {
        if !found.insert(id.clone()) {
            continue;
        }
        if let Some(node) = workflow.nodes.iter().find(|node| node.id == id) {
            pending.extend(node.inputs.iter().flatten().map(|link| link.node.clone()));
            pending.extend(
                node.timeline_inputs
                    .iter()
                    .flatten()
                    .map(|link| link.node.clone()),
            );
        }
    }
    found
}
fn standalone_pattern(node: &Node) -> bool {
    node.effect.as_ref().is_some_and(|effect| {
        matches!(
            effect.kind.as_str(),
            "voronoi"
                | "gradient"
                | "turbulence_noise"
                | "com.aetherflow.builtin.voronoi-noise"
                | "com.aetherflow.builtin.gradient"
                | "com.aetherflow.builtin.turbulence-noise"
        )
    })
}

fn visit(
    w: &Workflow,
    id: &str,
    path: &mut BTreeSet<String>,
    done: &mut BTreeSet<String>,
    complete: bool,
) -> WResult<()> {
    if done.contains(id) {
        return Ok(());
    }
    if !path.insert(id.into()) {
        return Err("Connection would create a cycle".into());
    }
    let n = w.nodes.iter().find(|n| n.id == id).ok_or("Missing node")?;
    for (index, input) in n.inputs.iter().enumerate() {
        match input {
            Some(link) => {
                let from = w
                    .nodes
                    .iter()
                    .find(|n| n.id == link.node)
                    .ok_or("Missing connected node")?;
                if !source_has_port(from, &link.port)
                    || !(port_compatible(inputs(n)[index], &link.port)
                        || ["image_output", "render_output"].contains(&n.kind.as_str())
                            && crate::texture_maps::PORTS.contains(&link.port.as_str())
                        || n.kind == "mesh_material" && index >= 2 && link.port == "Image")
                {
                    return Err("Socket types do not match".into());
                }
                visit(w, &link.node, path, done, complete)?;
            }
            None if complete
                && n.kind != "composition"
                && n.kind != "precomp"
                && !crate::generation::is_video_kind(&n.kind)
                && !standalone_pattern(n)
                && !(n.kind == "mesh_material" && index > 0) =>
            {
                return Err(format!("Connect {} input", n.name));
            }
            None => (),
        }
    }
    for link in n.timeline_inputs.iter().flatten() {
        let from = w
            .nodes
            .iter()
            .find(|node| node.id == link.node)
            .ok_or("Missing timeline source node")?;
        if link.connection_id.is_empty()
            || link.connection_id.len() > 128
            || !link
                .connection_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
            || !source_has_port(from, &link.port)
            || !matches!(link.port.as_str(), "Image" | "Layer")
            || n.kind != "composition"
        {
            return Err(
                "Composition Layers sockets require a Composition Input and layer-compatible output".into(),
            );
        }
        visit(w, &link.node, path, done, complete)?;
    }
    path.remove(id);
    done.insert(id.into());
    Ok(())
}
pub fn check(book: &Book) -> WResult<()> {
    check_with_canvas_feature(book, false)
}

/// Validate a workflow using the canvas capability of its containing project.
/// Standalone workflow books and presets continue to use [`check`] and retain
/// the historical 2,073,600-pixel limit.
fn check_with_canvas_feature(book: &Book, gpu_large_canvas: bool) -> WResult<()> {
    if book.version != 1 || book.workflows.is_empty() || book.workflows.len() > 32 {
        return Err("Unsupported workflow format or workspace limit (32)".into());
    }
    let mut ids = BTreeSet::new();
    for w in &book.workflows {
        if w.id.is_empty()
            || !ids.insert(&w.id)
            || w.name.len() > 256
            || w.nodes.len() > 64
            || w.width == 0
            || w.height == 0
            || !workflow_canvas_is_admitted(w, gpu_large_canvas)
            || !(1..=240).contains(&w.fps)
            || w.frames == 0
            || w.frames > 216000
            || w.frames as f64 / w.fps as f64 > 3600.
        {
            return Err("Workflow names, nodes or output settings exceed limits".into());
        }
        let mut nodes = BTreeSet::new();
        let mut caption_owners = BTreeSet::new();
        for n in &w.nodes {
            if n.id.is_empty()
                || !nodes.insert(&n.id)
                || n.name.len() > 256
                || !n.position.iter().all(|v| v.is_finite() && v.abs() < 1e7)
                || ![
                    "texture_maps",
                    "mesh_material",
                    "material",
                    "scene",
                    "image_generate",
                    "hdri_generate",
                    "video_generate",
                    "wan_video_generate",
                    "wan_fast_video_generate",
                    "object",
                    "text_input",
                    "layer_transform",
                    "captions",
                    "caption_style",
                    "caption_publish",
                    "composition",
                    "sequence",
                    "sequencer",
                    "layer_stack",
                    "precomp",
                    "canvas",
                    "render_output",
                    "effect",
                    "composite",
                    "matte",
                    "image_output",
                    "audio_output",
                    "geometry_output",
                ]
                .contains(&n.kind.as_str())
                || (n.object_layer.is_some()
                    && (n.kind != "object" || n.item_kind != "composition"))
                || n.inputs.len() > 8
                || n.inputs.len() != inputs(n).len()
                || n.timeline_inputs.len() > 8
                || (!n.timeline_inputs.is_empty() && n.kind != "composition")
            {
                return Err("Invalid workflow node".into());
            }
            if n.kind == "caption_publish" && !caption_owners.insert(&n.caption_key) {
                return Err("Duplicate caption publication identity".into());
            }
            if n.caption_key.len() > 128
                || (n.kind == "caption_publish" && n.caption_key.is_empty())
                || (n.kind != "caption_publish" && !n.caption_key.is_empty())
            {
                return Err("Invalid caption publication identity".into());
            }
            if n.kind == "caption_style" {
                let style = n
                    .caption_style
                    .as_ref()
                    .ok_or("Caption Style settings missing")?;
                if !style.size.is_finite()
                    || !(1.0..=2048.0).contains(&style.size)
                    || !style.spacing.is_finite()
                    || style.spacing.abs() > 1000.
                    || !style.stroke_width.is_finite()
                    || !(0.0..=100.0).contains(&style.stroke_width)
                    || style.font.len() > 4096
                    || style.source.is_some()
                {
                    return Err("Invalid caption style".into());
                }
            } else if n.caption_style.is_some() {
                return Err("Caption style belongs to a Caption Style node".into());
            }
            if !n.instance.opacity.is_finite() || !(0.0..=1.0).contains(&n.instance.opacity) {
                return Err("Invalid instance opacity".into());
            }
            let tr = &n.instance.transform;
            if !n
                .instance
                .offset
                .iter()
                .chain(tr.anchor.iter())
                .all(|v| v.is_finite() && v.abs() <= 100000.)
                || !tr.rotation.is_finite()
                || tr.rotation.abs() > 100000.
                || !tr
                    .scale
                    .iter()
                    .all(|v| v.is_finite() && *v >= 0.001 && *v <= 1000.)
            {
                return Err("Invalid local instance transform".into());
            }
            if n.kind == "layer_stack" && n.inputs.is_empty() {
                return Err("Layer Stack needs an input".into());
            }
            if n.kind == "layer_transform" {
                if let Some(link) = n.inputs.first().and_then(Option::as_ref) {
                    let source = w
                        .nodes
                        .iter()
                        .find(|source| source.id == link.node)
                        .ok_or("Missing Layer Transform source")?;
                    if !direct_visual_source(source)
                        || (source.kind == "composition" && !source.inputs.is_empty())
                    {
                        return Err("Layer Transform needs a direct Object, Text Input, Composition Input, or generated image".into());
                    }
                }
            }
            if n.kind == "precomp" {
                if n.inputs.is_empty() {
                    return Err("Pre-comp needs at least one Layer input".into());
                }
                for link in n.inputs.iter().flatten() {
                    let source = w
                        .nodes
                        .iter()
                        .find(|source| source.id == link.node)
                        .ok_or("Missing Pre-comp layer source")?;
                    if !matches!(link.port.as_str(), "Layer" | "Image")
                        || !direct_visual_source(source)
                    {
                        return Err(
                            "Pre-comp accepts direct Object, Text Input, Composition Input, and generated image sources".into(),
                        );
                    }
                }
            }
            if n.kind == "sequence" {
                if n.segments.is_empty()
                    || n.segments.len() != n.inputs.len()
                    || n.segments.iter().any(|s| s.frames == 0 || s.trim > 216000)
                    || n.segments.iter().any(|s| n.overlap_frames > s.frames / 2)
                    || n.segments
                        .iter()
                        .map(|s| s.frames as u64)
                        .sum::<u64>()
                        .saturating_sub(
                            n.overlap_frames as u64 * n.segments.len().saturating_sub(1) as u64,
                        )
                        > w.frames as u64
                {
                    return Err(
                        "Sequence needs 1–8 positive segments fitting the output duration".into(),
                    );
                }
                for link in n.inputs.iter().flatten() {
                    let source = w
                        .nodes
                        .iter()
                        .find(|s| s.id == link.node)
                        .ok_or("Missing segment source")?;
                    if !direct_visual_source(source) || source.inputs.iter().any(Option::is_some) {
                        return Err("Sequence segments require direct project inputs; compose processing into a source composition first".into());
                    }
                }
            } else if n.kind == "sequencer" {
                if n.inputs.is_empty()
                    || n.sequencer_slots.len() != n.inputs.len()
                    || n.sequencer_slots
                        .iter()
                        .any(|slot| !(-216000..=216000).contains(&slot.frame_offset))
                    || !n.segments.is_empty()
                    || n.sequence_audio
                    || n.overlap_frames != 0
                {
                    return Err("Sequencer needs 1–8 inputs with bounded frame offsets".into());
                }
                for link in n.inputs.iter().flatten() {
                    let source = w
                        .nodes
                        .iter()
                        .find(|source| source.id == link.node)
                        .ok_or("Missing Sequencer source")?;
                    if source.kind != "composition" {
                        return Err("Sequencer currently accepts Composition Input sources".into());
                    }
                }
            } else if !n.sequencer_slots.is_empty()
                || !n.segments.is_empty()
                || n.sequence_audio
                || n.overlap_frames != 0
            {
                return Err("Segment settings belong to Sequence nodes".into());
            }
            if [
                "image_generate",
                "hdri_generate",
                "video_generate",
                "wan_video_generate",
                "wan_fast_video_generate",
            ]
            .contains(&n.kind.as_str())
                != n.generation.is_some()
                || n.generation.as_ref().is_some_and(|s| {
                    !s.valid() || (crate::generation::is_video_kind(&n.kind)) != s.video.is_some()
                })
            {
                return Err("Invalid generator settings".into());
            }
            if let Some(m) = &n.material {
                if !m
                    .color
                    .iter()
                    .all(|v| v.is_finite() && (0. ..=1.).contains(v))
                    || ![m.roughness, m.metallic, m.specular]
                        .iter()
                        .all(|v| v.is_finite() && (0. ..=1.).contains(v))
                    || !m.emission.is_finite()
                    || !(0. ..=8.).contains(&m.emission)
                    || !m.maps.displacement.is_finite()
                    || m.maps.displacement.abs() > 100.
                    || m.texture.is_some()
                    || !m.maps.recipes.is_empty()
                    || !m.maps.workflow.is_empty()
                    || m.maps.normal.is_some()
                    || m.maps.roughness.is_some()
                    || m.maps.metallic.is_some()
                    || m.maps.occlusion.is_some()
                    || m.maps.height.is_some()
                {
                    return Err(
                        "Invalid material controls; textures must use input connections".into(),
                    );
                }
            }
            if ["mesh_material", "material"].contains(&n.kind.as_str()) == n.material.is_none() {
                return Err("Invalid material node settings".into());
            }
            if (n.kind == "texture_maps") != n.maps.is_some()
                || n.maps.as_ref().is_some_and(|s| !s.valid())
            {
                return Err("Invalid texture-map settings".into());
            }
            if n.kind == "effect"
                && !n
                    .effect
                    .as_ref()
                    .is_some_and(|e| e.kind != "roto_brush" && crate::effects::valid(e))
            {
                return Err("Invalid effect".into());
            }
            if (n.kind == "composite" && !crate::document::BLEND_MODES.contains(&n.mode.as_str()))
                || (n.kind == "matte" && !crate::document::MATTE_MODES.contains(&n.mode.as_str()))
            {
                return Err("Invalid blend or matte mode".into());
            }
        }
        for n in &w.nodes {
            visit(w, &n.id, &mut BTreeSet::new(), &mut BTreeSet::new(), false)?;
        }
    }
    Ok(())
}

fn workflow_canvas_is_admitted(workflow: &Workflow, gpu_large_canvas: bool) -> bool {
    let pixels = u64::from(workflow.width) * u64::from(workflow.height);
    if gpu_large_canvas {
        workflow.width <= crate::document::MAX_GPU_CANVAS_DIMENSION
            && workflow.height <= crate::document::MAX_GPU_CANVAS_DIMENSION
            && pixels <= crate::document::MAX_GPU_CANVAS_PIXELS
    } else {
        pixels <= crate::document::MAX_PIXELS as u64
    }
}

fn document_has_gpu_large_canvas(doc: &Document) -> bool {
    doc.required_features
        .iter()
        .any(|feature| feature == "gpu-large-canvas.v1")
}
pub fn connect(w: &mut Workflow, to: &str, input: usize, link: Option<Link>) -> WResult<()> {
    connect_with_canvas_feature(w, to, input, link, false)
}

/// Connect nodes while preserving the containing project's declared canvas
/// capability. Use this from document-backed editors; standalone workflow
/// editing should keep using [`connect`].
pub fn connect_in_document(
    doc: &Document,
    w: &mut Workflow,
    to: &str,
    input: usize,
    link: Option<Link>,
) -> WResult<()> {
    connect_with_canvas_feature(w, to, input, link, document_has_gpu_large_canvas(doc))
}

fn connect_with_canvas_feature(
    w: &mut Workflow,
    to: &str,
    input: usize,
    link: Option<Link>,
    gpu_large_canvas: bool,
) -> WResult<()> {
    let mut next = w.clone();
    let n = next
        .nodes
        .iter_mut()
        .find(|n| n.id == to)
        .ok_or("Node missing")?;
    if link.is_some() && crate::generation::is_video_kind(&n.kind) {
        let provider = n
            .generation
            .as_ref()
            .and_then(|s| crate::generation::video_provider(&n.kind, s))
            .ok_or("Video workflow missing")?;
        if provider
            .inputs
            .get(input)
            .is_some_and(|slot| !slot.supported)
        {
            return Err("The selected video workflow does not support this input".into());
        }
    }
    let slot = n.inputs.get_mut(input).ok_or("Input missing")?;
    *slot = link;
    check_with_canvas_feature(
        &Book {
            version: 1,
            workflows: vec![next.clone()],
        },
        gpu_large_canvas,
    )?;
    *w = next;
    Ok(())
}
/// Presets contain graph/settings and source slots, never local paths or project IDs.
pub fn preset(w: &Workflow) -> WResult<Vec<u8>> {
    let mut w = w.clone();
    for n in &mut w.nodes {
        n.item = None;
        n.object_layer = None;
        n.timeline_inputs.clear();
        if let Some(style) = &mut n.caption_style {
            if !style.font.starts_with("/System/Library/Fonts/") {
                style.font.clear();
            }
            style.source = None;
            style.content.clear();
        }
    }
    serde_json::to_vec_pretty(
        &serde_json::json!({"format":"aetherflow.workflow","version":1,"workflow":w}),
    )
    .map_err(|e| e.to_string())
}
pub fn import(bytes: &[u8], doc: &Document) -> WResult<Workflow> {
    if bytes.len() > 1_048_576 {
        return Err("Workflow preset exceeds 1 MiB".into());
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Preset {
        format: String,
        version: u32,
        workflow: Workflow,
    }
    let p: Preset = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if p.format != "aetherflow.workflow" || p.version != 1 {
        return Err("Unsupported workflow preset".into());
    }
    let mut w = p.workflow;
    for n in &mut w.nodes {
        n.item = None;
        n.object_layer = None;
        n.timeline_inputs.clear();
        // Workflow packages have no project-owned generated assets. Keep the recipe,
        // never rebind retained version IDs to unrelated assets in another project.
        if let Some(settings) = n.generation.as_mut() {
            settings.versions.clear();
        }
        if [
            "object",
            "text_input",
            "composition",
            "image_generate",
            "hdri_generate",
            "video_generate",
            "wan_video_generate",
            "wan_fast_video_generate",
        ]
        .contains(&n.kind.as_str())
        {
            let matches: Vec<_> = doc
                .assets
                .iter()
                .filter(|a| a.name == n.item_name && a.kind == n.item_kind)
                .map(|a| a.id.clone())
                .chain(
                    doc.compositions
                        .iter()
                        .filter(|c| n.item_kind == "composition" && c.name == n.item_name)
                        .map(|c| c.id.clone()),
                )
                .collect();
            if matches.len() == 1 {
                n.item = matches.first().cloned();
            }
        }
    }
    check(&Book {
        version: 1,
        workflows: vec![w.clone()],
    })?;
    Ok(w)
}
/// Resolve the initial material workflow: image items or one Texture Maps stage.
/// No export, asset creation or inference occurs during this pure compilation.
fn material_surface(doc: &Document, w: &Workflow, n: &Node) -> WResult<crate::lighting::Surface> {
    fn image(doc: &Document, w: &Workflow, link: &Link) -> WResult<String> {
        let node = w
            .nodes
            .iter()
            .find(|v| v.id == link.node)
            .ok_or("Missing map source")?;
        if ["object", "image_generate", "hdri_generate"].contains(&node.kind.as_str()) {
            if !matches!(link.port.as_str(), "Image" | "Layer")
                || node.instance != Instance::default()
            {
                return Err(
                    "Material images require an untransformed image Object or generated image"
                        .into(),
                );
            }
            let id = node
                .item
                .as_ref()
                .ok_or("Generate or relink the material image first")?;
            if !doc.assets.iter().any(|a| &a.id == id && a.kind == "image") {
                return Err("Material input must be an image item".into());
            }
            return Ok(id.clone());
        }
        if outputs(node).contains(&link.port.as_str()) {
            return Ok(format!("workflow:{}:{}", node.id, link.port));
        }
        Err("Material input must provide an Image output".into())
    }
    let mut surface = n.material.clone().ok_or("Missing material settings")?;
    // A Material node is a reusable, typed value branch. Mesh Material keeps
    // its local controls as a fallback, while an explicit Material connection
    // supplies the shared authored surface for this instance.
    if let Some(link) = n.inputs.get(6).and_then(Option::as_ref) {
        let source = w
            .nodes
            .iter()
            .find(|v| v.id == link.node && v.kind == "material")
            .ok_or("Material input must connect a Material node")?;
        if link.port != "Material" {
            return Err("Material input must use the Material output".into());
        }
        surface = source
            .material
            .clone()
            .ok_or("Missing shared material settings")?;
    }
    let displacement = surface.maps.displacement;
    surface.model = crate::lighting::Model::MetallicRoughness;
    surface.texture = None;
    surface.maps = Default::default();
    surface.maps.displacement = displacement;
    for (index, role) in [
        "Image",
        "Normal",
        "Roughness",
        "Metallic",
        "Occlusion",
        "Height",
    ]
    .iter()
    .enumerate()
    {
        let input_index = if *role == "Height" { 7 } else { index + 1 };
        let Some(link) = &n.inputs[input_index] else {
            continue;
        };
        let source = w
            .nodes
            .iter()
            .find(|v| v.id == link.node)
            .ok_or("Missing material input")?;
        let id = if source.kind == "texture_maps" {
            if role == &"Image" || &link.port != role {
                return Err("Connect the matching Texture Maps output".into());
            }
            let input = source
                .inputs
                .first()
                .and_then(Option::as_ref)
                .ok_or("Connect the Texture Maps image")?;
            surface.maps.recipes.insert(
                (*role).into(),
                source.maps.clone().ok_or("Missing map recipe")?,
            );
            image(doc, w, input)?
        } else {
            image(doc, w, link)?
        };
        if id.starts_with("workflow:") {
            surface.maps.workflow.insert((*role).into(), id);
        } else {
            match *role {
                "Image" => surface.texture = Some(id),
                "Normal" => surface.maps.normal = Some(id),
                "Roughness" => surface.maps.roughness = Some(id),
                "Metallic" => surface.maps.metallic = Some(id),
                "Occlusion" => surface.maps.occlusion = Some(id),
                "Height" => surface.maps.height = Some(id),
                _ => unreachable!(),
            }
        }
    }
    Ok(surface)
}
/// Materialize only a chosen output in a new composition; other comps remain untouched.
pub fn build(doc: &Document, w: &Workflow, output: &str) -> WResult<(Document, String)> {
    let workflow_book = Book {
        version: 1,
        workflows: vec![w.clone()],
    };
    let needs_gpu_large_canvas =
        u64::from(w.width) * u64::from(w.height) > crate::document::MAX_PIXELS as u64;
    check_with_canvas_feature(&workflow_book, needs_gpu_large_canvas)?;
    let sink = w
        .nodes
        .iter()
        .find(|n| n.id == output && n.kind.ends_with("_output"))
        .ok_or("Select an output node")?;
    let mut reachable = BTreeSet::new();
    visit(w, output, &mut BTreeSet::new(), &mut reachable, true)?;
    // Inputs used only inside a Pre-comp are materialized into that nested
    // project composition instead of leaking duplicate source layers into
    // the workflow's output composition.
    let materialized_children: BTreeSet<String> = w
        .nodes
        .iter()
        .filter(|node| {
            reachable.contains(&node.id)
                && matches!(node.kind.as_str(), "precomp" | "layer_transform")
        })
        .flat_map(|node| node.inputs.iter().flatten().map(|link| link.node.clone()))
        .collect();
    let materialized_only_children: BTreeSet<String> = materialized_children
        .iter()
        .filter(|source_id| {
            !w.nodes
                .iter()
                .filter(|node| reachable.contains(&node.id))
                .any(|node| {
                    if matches!(node.kind.as_str(), "precomp" | "layer_transform") {
                        return false;
                    }
                    node.inputs
                        .iter()
                        .flatten()
                        .any(|link| &link.node == *source_id)
                        || node
                            .timeline_inputs
                            .iter()
                            .flatten()
                            .any(|link| &link.node == *source_id)
                })
        })
        .cloned()
        .collect();
    let mut next = doc.clone();
    if needs_gpu_large_canvas {
        editor::feature(&mut next, "gpu-large-canvas.v1");
    }
    store(
        &mut next,
        &Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )?;
    let mut c = editor::blank().compositions.remove(0);
    c.id = editor::unique_layer_id(&next);
    c.name = w.name.clone();
    c.width = w.width;
    c.height = w.height;
    c.fps = Time::new(w.fps as i64, 1).map_err(|e| e.to_string())?;
    c.duration = Time::new(w.frames as i64, w.fps as i64).map_err(|e| e.to_string())?;
    c.layers.clear();
    c.layer_order.clear();
    let cid = c.id.clone();
    next.compositions.push(c);
    editor::feature(&mut next, "composition-instances.v1");
    next.active_composition = Some(cid.clone());
    let mut g = graph::Graph {
        enabled: true,
        nodes: vec![],
    };
    for n in w.nodes.iter().filter(|n| reachable.contains(&n.id)) {
        let mut gn = graph::new_node(
            &g,
            match n.kind.as_str() {
                "object"
                | "text_input"
                | "composition"
                | "sequence"
                | "sequencer"
                | "precomp"
                | "layer_transform"
                | "image_generate"
                | "hdri_generate"
                | "video_generate"
                | "wan_video_generate"
                | "wan_fast_video_generate"
                | "mesh_material" => "source",
                "image_output" | "render_output" => "output",
                "canvas" | "material" => "passthrough",
                "scene" => "source",
                other => other,
            },
        );
        gn.id = n.id.clone();
        gn.name = n.name.clone();
        gn.position = n.position;
        gn.effect = n.effect.clone();
        gn.mode = n.mode.clone();
        gn.source = n.inputs.first().and_then(|l| {
            l.as_ref().map(|l| {
                if let Some(i) = crate::texture_maps::PORTS.iter().position(|p| *p == l.port) {
                    format!("{}.map.{i}", l.node)
                } else {
                    l.node.clone()
                }
            })
        });
        gn.secondary = n.inputs.get(1).and_then(|l| {
            l.as_ref().map(|l| {
                if let Some(i) = crate::texture_maps::PORTS.iter().position(|p| *p == l.port) {
                    format!("{}.map.{i}", l.node)
                } else {
                    l.node.clone()
                }
            })
        });
        if standalone_pattern(n) && gn.source.is_none() {
            let mut layer = editor::blank().compositions.remove(0).layers.remove(0);
            layer.id = editor::unique_layer_id(&next);
            layer.name = format!("{} base", n.name);
            layer.size = [f64::from(w.width), f64::from(w.height)];
            layer.color_linear = [0., 0., 0., 1.];
            let mut carrier = graph::new_node(&g, "source");
            carrier.id = format!("{}.pattern-base", n.id);
            if w.nodes.iter().any(|node| node.id == carrier.id) {
                return Err("Pattern source identity conflicts with an existing node".into());
            }
            carrier.layer = Some(layer.id.clone());
            gn.source = Some(carrier.id.clone());
            let composition = next.composition_mut();
            composition.layer_order.push(layer.id.clone());
            composition.layers.push(layer);
            g.nodes.push(carrier);
        }
        if n.kind == "texture_maps" {
            for (i, port) in crate::texture_maps::PORTS.iter().enumerate() {
                let mut map = gn.clone();
                map.id = format!("{}.map.{i}", n.id);
                map.kind = "texture_map".into();
                map.mode = (*port).into();
                map.maps = n.maps.clone();
                g.nodes.push(map);
            }
            continue;
        }
        if n.kind == "layer_transform" {
            let link = n.inputs[0]
                .as_ref()
                .ok_or("Connect a source to Layer Transform")?;
            let source_node = w
                .nodes
                .iter()
                .find(|source| source.id == link.node)
                .ok_or("Missing Layer Transform source")?;
            let source = source_node
                .item
                .as_deref()
                .ok_or("Relink Layer Transform source")?;
            let layer_id = add_bound_layer(&mut next, source_node, source)?;
            editor::feature(&mut next, "transform-2d.v1");
            let layer = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .expect("Layer Transform inserted its source layer");
            apply_instance_transform(layer, source_node);
            apply_layer_transform(layer, &n.instance);
            let map = next
                .extensions
                .entry("org.aetherflow.node-instances.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            map.as_object_mut()
                .ok_or("Invalid node instance map")?
                .insert(n.id.clone(), serde_json::json!(layer_id));
            gn.layer = Some(layer_id);
            gn.source = None;
        }
        if n.kind == "sequence" {
            // Compile to ordinary nested composition instances; no evaluator-side edits.
            let mut sequence = next.composition().clone();
            sequence.id = editor::unique_layer_id(&next);
            sequence.name = n.name.clone();
            sequence.layers.clear();
            sequence.layer_order.clear();
            let sequence_id = sequence.id.clone();
            next.compositions.push(sequence);
            next.active_composition = Some(sequence_id.clone());
            editor::feature(&mut next, "layer-timing.v1");
            let mut cursor = 0u32;
            for (index, (segment, link)) in n.segments.iter().zip(&n.inputs).enumerate() {
                if index > 0 {
                    cursor -= n.overlap_frames;
                }
                let link = link.as_ref().ok_or("Connect every sequence segment")?;
                let source_node = w
                    .nodes
                    .iter()
                    .find(|s| s.id == link.node)
                    .ok_or("Missing segment")?;
                let source = source_node.item.as_ref().ok_or("Relink sequence source")?;
                let end_source =
                    Time::new(segment.trim as i64 + segment.frames as i64, w.fps as i64)
                        .map_err(|e| e.to_string())?;
                if let Some(c) = next.compositions.iter().find(|c| &c.id == source) {
                    if end_source.compare(c.duration).is_gt() {
                        return Err("Sequence trim exceeds source composition duration".into());
                    }
                } else if let Some(a) = next.assets.iter().find(|a| &a.id == source) {
                    if !["image", "video", "solid", "vector", "text"].contains(&a.kind.as_str()) {
                        return Err(
                            "Picture Sequence requires image, video or composition sources".into(),
                        );
                    }
                    if a.duration.is_some_and(|d| end_source.seconds() > d) {
                        return Err("Sequence trim exceeds source media duration".into());
                    }
                }
                let id = add_bound_layer(&mut next, source_node, source)?;
                editor::feature(&mut next, "transform-2d.v1");
                let layer = next
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|l| l.id == id)
                    .unwrap();
                apply_instance_transform(layer, source_node);
                layer.timing = Some(crate::document::LayerTiming {
                    start: Time::new(cursor as i64 - segment.trim as i64, w.fps as i64)
                        .map_err(|e| e.to_string())?,
                    in_point: Time::new(cursor as i64, w.fps as i64).map_err(|e| e.to_string())?,
                    out_point: Time::new((cursor + segment.frames) as i64, w.fps as i64)
                        .map_err(|e| e.to_string())?,
                });
                if n.overlap_frames > 0 {
                    if index > 0 {
                        layer.tracks.push(crate::document::Track {
                            property: "opacity".into(),
                            interpolation: "linear".into(),
                            keys: [(cursor, 0.), (cursor + n.overlap_frames, 1.)]
                                .into_iter()
                                .map(|(f, v)| {
                                    Ok(crate::document::Key {
                                        tangents: None,
                                        time: Time::new(f as i64, w.fps as i64)
                                            .map_err(|e| e.to_string())?,
                                        value: serde_json::json!(v * source_node.instance.opacity),
                                    })
                                })
                                .collect::<WResult<Vec<_>>>()?,
                        });
                    }
                    if index + 1 < n.segments.len() {
                        let end = cursor + segment.frames;
                        let fades = next
                            .extensions
                            .entry("org.aetherflow.audio-fades.v1".into())
                            .or_insert_with(|| serde_json::json!({}));
                        fades.as_object_mut().ok_or("Invalid audio fades")?.insert(
                            id,
                            serde_json::json!([
                                (end - n.overlap_frames) as f64 / w.fps as f64,
                                end as f64 / w.fps as f64
                            ]),
                        );
                    }
                }
                cursor += segment.frames;
            }
            next.active_composition = Some(cid.clone());
            let (id, Command::ReplaceDocument { document }) =
                editor::instance(&next, &sequence_id).map_err(|e| e.to_string())?
            else {
                unreachable!()
            };
            next = document;
            gn.layer = Some(id);
            gn.source = None;
            gn.secondary = None;
        }
        if n.kind == "sequencer" {
            // A duration-following sequence is represented entirely by
            // ordinary composition instances with exact rational timing.
            let schedule = sequencer_schedule(doc, w, n)?;
            let duration = sequencer_duration(&schedule)?;
            let mut sequence = next.composition().clone();
            sequence.id = editor::unique_layer_id(&next);
            sequence.name = n.name.clone();
            sequence.duration = duration;
            sequence.layers.clear();
            sequence.layer_order.clear();
            let sequence_id = sequence.id.clone();
            next.compositions.push(sequence);
            next.active_composition = Some(sequence_id.clone());
            editor::feature(&mut next, "layer-timing.v1");
            let zero = Time::new(0, 1).map_err(|error| error.to_string())?;
            for (link, timing) in n.inputs.iter().zip(schedule) {
                if timing.end.compare(zero).is_le() {
                    return Err(
                        "A Sequencer slot ending before output time zero is invisible".into(),
                    );
                }
                let link = link.as_ref().ok_or("Connect every Sequencer input")?;
                let source_node = w
                    .nodes
                    .iter()
                    .find(|source| source.id == link.node && source.kind == "composition")
                    .ok_or("Sequencer accepts Composition Input sources in this version")?;
                let source = source_node
                    .item
                    .as_deref()
                    .ok_or("Relink Sequencer source")?;
                let (layer_id, Command::ReplaceDocument { document }) =
                    editor::instance(&next, source).map_err(|error| error.to_string())?
                else {
                    unreachable!()
                };
                next = document;
                let layer = next
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == layer_id)
                    .ok_or("Sequencer child layer missing")?;
                apply_instance_transform(layer, source_node);
                layer.timing = Some(crate::document::LayerTiming {
                    start: timing.start,
                    in_point: if timing.start.compare(zero).is_lt() {
                        zero
                    } else {
                        timing.start
                    },
                    out_point: timing.end,
                });
            }
            next.active_composition = Some(cid.clone());
            let (layer_id, Command::ReplaceDocument { document }) =
                editor::instance(&next, &sequence_id).map_err(|error| error.to_string())?
            else {
                unreachable!()
            };
            next = document;
            let output = next
                .compositions
                .iter_mut()
                .find(|composition| composition.id == cid)
                .ok_or("Workflow output composition missing")?;
            if duration.compare(output.duration).is_gt() {
                output.duration = duration;
            }
            let map = next
                .extensions
                .entry("org.aetherflow.node-instances.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            map.as_object_mut()
                .ok_or("Invalid node instance map")?
                .insert(n.id.clone(), serde_json::json!(layer_id));
            gn.layer = Some(layer_id);
            gn.source = None;
            gn.secondary = None;
        }
        if n.kind == "precomp" {
            let existing_precomp_id = n.item.as_deref().filter(|id| {
                next.compositions
                    .iter()
                    .any(|composition| composition.id == *id)
            });
            let (mut precomp, precomp_id) = if let Some(id) = existing_precomp_id {
                let composition = next
                    .compositions
                    .iter()
                    .find(|composition| composition.id == id)
                    .cloned()
                    .ok_or("Bound Pre-comp composition missing")?;
                (composition, id.to_owned())
            } else {
                let mut composition = next
                    .compositions
                    .iter()
                    .find(|composition| composition.id == cid)
                    .cloned()
                    .ok_or("Workflow output composition missing")?;
                composition.id = editor::unique_layer_id(&next);
                let id = composition.id.clone();
                (composition, id)
            };
            if existing_precomp_id.is_some() {
                if let Some(source) = n.inputs.iter().flatten().find_map(|link| {
                    w.nodes
                        .iter()
                        .find(|source| source.id == link.node)
                        .and_then(|source| source.item.as_deref())
                }) {
                    if source == precomp_id {
                        return Err("A Pre-comp cannot contain itself".into());
                    }
                }
                next.compositions
                    .retain(|composition| composition.id != precomp_id);
            }
            precomp.name = n.name.clone();
            precomp.layers.clear();
            precomp.layer_order.clear();
            next.compositions.push(precomp);
            next.active_composition = Some(precomp_id.clone());
            for link in n.inputs.iter().flatten() {
                let source_node = w
                    .nodes
                    .iter()
                    .find(|source| source.id == link.node)
                    .ok_or("Missing Pre-comp layer source")?;
                if !direct_visual_source(source_node) {
                    return Err(
                        "Pre-comp currently accepts Object and Composition Input layers".into(),
                    );
                }
                let source = source_node
                    .item
                    .as_deref()
                    .ok_or_else(|| format!("Relink Pre-comp layer: {}", source_node.name))?;
                let child_id = add_bound_layer(&mut next, source_node, source)?;
                let child = next
                    .compositions
                    .iter_mut()
                    .find(|composition| composition.id == precomp_id)
                    .and_then(|composition| {
                        composition
                            .layers
                            .iter_mut()
                            .find(|layer| layer.id == child_id)
                    })
                    .ok_or("Pre-comp child layer missing")?;
                child.name = source_node.name.clone();
                apply_instance_transform(child, source_node);
            }
            next.active_composition = Some(cid.clone());
            let (layer_id, Command::ReplaceDocument { document }) =
                editor::instance(&next, &precomp_id).map_err(|error| error.to_string())?
            else {
                return Err("Could not create Pre-comp instance".into());
            };
            next = document;
            let layer = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
                .ok_or("Pre-comp instance layer missing")?;
            layer.name = n.name.clone();
            for axis in 0..2 {
                layer.position[axis] += n.instance.offset[axis];
            }
            layer.transform = n.instance.transform.clone();
            layer.opacity = n.instance.opacity;
            let map = next
                .extensions
                .entry("org.aetherflow.node-instances.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            map.as_object_mut()
                .ok_or("Invalid node instance map")?
                .insert(n.id.clone(), serde_json::json!(layer_id));
            gn.kind = "source".into();
            gn.layer = Some(layer_id);
            gn.source = None;
            gn.secondary = None;
        }
        if n.kind == "scene" {
            let scene_id = editor::unique_layer_id(&next);
            let mut scene = next.composition().clone();
            scene.id = scene_id.clone();
            scene.name = format!("{} · Scene", n.name);
            scene.layers.clear();
            scene.layer_order.clear();
            next.compositions.push(scene);
            next.active_composition = Some(scene_id.clone());
            editor::feature(&mut next, "scene-3d.v1");
            for pair in n.inputs.chunks_exact(2) {
                let geometry = pair[0].as_ref().ok_or("Connect every scene geometry")?;
                let material = pair[1].as_ref().ok_or("Connect every scene material")?;
                let geometry_node = w
                    .nodes
                    .iter()
                    .find(|source| source.id == geometry.node && source.kind == "object")
                    .ok_or("Scene geometry must come from an Object node")?;
                let material_node = w
                    .nodes
                    .iter()
                    .find(|source| source.id == material.node && source.kind == "material")
                    .ok_or("Scene material must come from a Material node")?;
                if geometry.port != "Geometry"
                    || material.port != "Material"
                    || geometry_node.item_kind != "mesh"
                {
                    return Err("Scene pairs require mesh Geometry and Material outputs".into());
                }
                let source = geometry_node
                    .item
                    .as_ref()
                    .ok_or("Relink scene geometry Object")?;
                let (layer_id, cmd) = editor::instance(&next, source).map_err(|e| e.to_string())?;
                if let Command::ReplaceDocument { document } = cmd {
                    next = document;
                }
                next = crate::scene3d::toggle(&next, std::slice::from_ref(&layer_id), true)
                    .map_err(|e| e.to_string())?;
                editor::feature(&mut next, "object-transform-3d.v1");
                let layer = next
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == layer_id)
                    .ok_or("Scene layer missing")?;
                layer.object_transform = Some(Default::default());
                let shared = material_node
                    .material
                    .clone()
                    .ok_or("Missing scene material settings")?;
                let light = crate::lighting::light(&next);
                crate::lighting::set(&mut next, &layer_id, shared, light)
                    .map_err(|e| e.to_string())?;
            }
            next.active_composition = Some(cid.clone());
            let (wrapper, cmd) = editor::instance(&next, &scene_id).map_err(|e| e.to_string())?;
            if let Command::ReplaceDocument { document } = cmd {
                next = document;
            }
            gn.kind = "source".into();
            gn.layer = Some(wrapper);
            gn.source = None;
            gn.secondary = None;
        }
        if [
            "object",
            "text_input",
            "composition",
            "image_generate",
            "hdri_generate",
            "video_generate",
            "wan_video_generate",
            "wan_fast_video_generate",
            "mesh_material",
        ]
        .contains(&n.kind.as_str())
        {
            if materialized_only_children.contains(&n.id) {
                continue;
            }
            let geometry = if n.kind == "mesh_material" {
                let link = n.inputs[0].as_ref().ok_or("Connect mesh geometry")?;
                let node = w
                    .nodes
                    .iter()
                    .find(|v| v.id == link.node && v.kind == "object" && v.item_kind == "mesh")
                    .ok_or("Mesh Material currently accepts a mesh Object geometry output")?;
                Some(node)
            } else {
                None
            };
            let mut source = geometry.unwrap_or(n).item.clone().ok_or_else(|| {
                if n.generation.is_some() {
                    "Generate an image in this node's inspector first".into()
                } else {
                    format!("Relink Object input: {}", n.item_name)
                }
            })?;
            let mut bound = geometry.unwrap_or(n).clone();
            bind(&next, &mut bound, &source)?;
            if geometry.is_none() && outputs(&bound) != outputs(n) {
                return Err(format!("Relink changed input type: {}", n.name));
            }
            if sink.kind == "audio_output" && bound.item_kind == "video" {
                let mut a = next.assets.iter().find(|a| a.id == source).unwrap().clone();
                a.id = editor::unique_layer_id(&next);
                a.kind = "audio".into();
                a.name = format!("{} Audio", a.name);
                source = a.id.clone();
                next.assets.push(a);
            }
            let id = add_bound_layer(&mut next, &bound, &source)?;
            if sink.kind == "geometry_output" {
                next = crate::scene3d::toggle(&next, std::slice::from_ref(&id), true)
                    .map_err(|e| e.to_string())?;
            }
            editor::feature(&mut next, "transform-2d.v1");
            let layer = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == id)
                .unwrap();
            apply_instance_transform(layer, &bound);
            if n.kind == "mesh_material" {
                layer.scene_3d = true;
                layer.object_transform = Some(Default::default());
                editor::feature(&mut next, "object-transform-3d.v1");
                editor::feature(&mut next, "scene-3d.v1");
                gn.source = None;
                gn.secondary = None;
                let surface = material_surface(&next, w, n)?;
                let light = crate::lighting::light(&next);
                crate::lighting::set(&mut next, &id, surface, light).map_err(|e| e.to_string())?;
            }
            let map = next
                .extensions
                .entry("org.aetherflow.node-instances.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            map.as_object_mut()
                .ok_or("Invalid node instance map")?
                .insert(n.id.clone(), serde_json::json!(id));
            gn.layer = Some(id);
        }
        if sink.kind == "image_output" || sink.kind == "render_output" {
            if n.kind == "layer_stack" {
                let links: Vec<_> = n.inputs.iter().flatten().collect();
                let mut previous = links.first().ok_or("Connect Layer Stack")?.node.clone();
                for (i, link) in links.iter().enumerate().skip(1) {
                    let mut mix = graph::new_node(&g, "composite");
                    mix.id = format!("{}-stack-{i}", n.id);
                    mix.source = Some(previous);
                    mix.secondary = Some(link.node.clone());
                    previous = mix.id.clone();
                    g.nodes.push(mix);
                }
                gn.kind = "passthrough".into();
                gn.source = Some(previous);
                gn.secondary = None;
            }
            if n.kind == "composition" {
                let connected: Vec<_> = n.inputs.iter().flatten().collect();
                gn.source = None;
                gn.secondary = None;
                if !connected.is_empty() {
                    gn.id = format!("{}-composition-source", n.id);
                    let mut previous = gn.id.clone();
                    g.nodes.push(gn);
                    for (index, link) in connected.iter().enumerate() {
                        let mut mix = graph::new_node(&g, "composite");
                        mix.id = if index + 1 == connected.len() {
                            n.id.clone()
                        } else {
                            format!("{}-input-{index}", n.id)
                        };
                        mix.name = format!("{} · input {}", n.name, index + 1);
                        mix.source = Some(previous);
                        mix.secondary = Some(link.node.clone());
                        previous = mix.id.clone();
                        g.nodes.push(mix);
                    }
                    continue;
                }
            }
            g.nodes.push(gn);
        }
    }
    if sink.kind == "image_output" || sink.kind == "render_output" {
        graph::store(&mut next, &g);
    }
    let sequences: Vec<_> = w
        .nodes
        .iter()
        .filter(|n| reachable.contains(&n.id) && n.kind == "sequence")
        .collect();
    if !sequences.is_empty() {
        let audible: Vec<_> = sequences.iter().filter(|n| n.sequence_audio).collect();
        if !audible.is_empty() {
            if audible.len() != 1
                || sink
                    .inputs
                    .first()
                    .and_then(Option::as_ref)
                    .is_none_or(|l| l.node != audible[0].id)
            {
                return Err("Audio Sequence must connect directly to Viewer or Render; audio through image processing branches is not supported".into());
            }
            let source_layer = g
                .nodes
                .iter()
                .find(|n| n.id == audible[0].id)
                .and_then(|n| n.layer.clone())
                .ok_or("Missing sequence audio source")?;
            let policy = next
                .extensions
                .entry("org.aetherflow.audio-routing.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            policy
                .as_object_mut()
                .ok_or("Invalid sequence audio routing")?
                .insert(cid.clone(), serde_json::json!([source_layer]));
        } else {
            let policy = next
                .extensions
                .entry("org.aetherflow.picture-only.v1".into())
                .or_insert_with(|| serde_json::json!({}));
            policy
                .as_object_mut()
                .ok_or("Invalid picture-only audio policy")?
                .insert(cid.clone(), serde_json::Value::Bool(true));
        }
    }
    next.validate().map_err(|e| e.to_string())?;
    Ok((next, cid))
}

/// Evaluate one workflow image branch through the normal graph renderer. The
/// temporary output node is local to this evaluation and is never added to the
/// authored workflow.
pub fn evaluate_image_branch(
    doc: &Document,
    w: &Workflow,
    node_id: &str,
    port: &str,
    time: Time,
) -> WResult<crate::render::Image> {
    evaluate_image_branch_cancelable(doc, w, node_id, port, time, &|| false)
}

pub fn evaluate_image_branch_cancelable(
    doc: &Document,
    w: &Workflow,
    node_id: &str,
    port: &str,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> WResult<crate::render::Image> {
    if cancelled() {
        return Err("Workflow input render cancelled".into());
    }
    let mut branch = w.clone();
    let mut output = new_node(&branch, "image_output");
    output.inputs = vec![Some(Link {
        node: node_id.into(),
        port: port.into(),
    })];
    let output_id = output.id.clone();
    branch.nodes.push(output);
    let (built, composition) = build(doc, &branch, &output_id)?;
    if cancelled() {
        return Err("Workflow input render cancelled".into());
    }
    let mut isolated = built;
    isolated.active_composition = Some(composition);
    crate::render::at_time_cancelable(&isolated, time, cancelled).map_err(|e| e.to_string())
}

/// Strict resident-GPU evaluation of one workflow image branch, ending at the
/// requested source node/port and preserving the normal Workflow composition
/// semantics without a CPU pixel readback.
pub fn evaluate_image_branch_gpu_cancelable(
    doc: &Document,
    w: &Workflow,
    node_id: &str,
    port: &str,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> WResult<crate::gpu_frame::GpuFrame> {
    if cancelled() {
        return Err("Workflow input render cancelled".into());
    }
    let mut branch = w.clone();
    let mut output = new_node(&branch, "image_output");
    output.inputs = vec![Some(Link {
        node: node_id.into(),
        port: port.into(),
    })];
    let output_id = output.id.clone();
    branch.nodes.push(output);
    let (built, composition) = build(doc, &branch, &output_id)?;
    if cancelled() {
        return Err("Workflow input render cancelled".into());
    }
    let mut isolated = built;
    isolated.active_composition = Some(composition);
    crate::render::at_time_gpu_cancelable(&isolated, time, cancelled)
        .map_err(|error| error.to_string())
}

/// Build explicit render branches from one immutable source revision.
/// These share a time range; this is not a timed sequencer or Cartesian product.
pub fn render_batch(doc: &Document, workflow: &Workflow) -> WResult<Vec<(String, Document)>> {
    let outputs: Vec<_> = workflow
        .nodes
        .iter()
        .filter(|n| n.kind == "render_output")
        .collect();
    if outputs.is_empty() || outputs.len() > 32 {
        return Err("Choose between 1 and 32 Render outputs".into());
    }
    let safe = |name: &str| -> String {
        let s: String = name
            .chars()
            .take(48)
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if s.is_empty() {
            "Output".into()
        } else {
            s
        }
    };
    let mut result = vec![];
    for (index, output) in outputs.iter().enumerate() {
        let (mut document, _) = build(doc, workflow, &output.id)?;
        document.composition_mut().name = format!("{} · {}", workflow.name, output.name)
            .chars()
            .take(128)
            .collect();
        document.validate().map_err(|e| e.to_string())?;
        let name = format!(
            "{}-{:02}-{}",
            safe(&workflow.name),
            index + 1,
            safe(&output.name)
        );
        result.push((name, document));
    }
    Ok(result)
}

#[cfg(test)]
mod timeline_bridge_semantics_tests {
    use super::*;

    fn old_timeline_source_fingerprint(
        doc: &Document,
        workflow: &Workflow,
        source_node: &str,
    ) -> WResult<String> {
        let reachable = workflow_upstream_nodes(workflow, source_node);
        let nodes: Vec<_> = workflow
            .nodes
            .iter()
            .filter(|node| reachable.contains(&node.id))
            .map(|node| {
                let mut node = node.clone();
                node.position = [0.0, 0.0];
                node.timeline_inputs.clear();
                node
            })
            .collect();
        let bytes = serde_json::to_vec(&(
            &workflow.name,
            workflow.width,
            workflow.height,
            workflow.fps,
            workflow.frames,
            nodes,
            composition_dependency_fingerprint(doc, workflow, &reachable)?,
        ))
        .map_err(|error| error.to_string())?;
        let digest = crate::particle_bake::sha256(&bytes);
        Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    fn effect_bridge() -> (Document, Book, String, String, usize) {
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = new_workflow("bridge-semantics", "Bridge Semantics");
        let mut target = new_node(&workflow, "composition");
        bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        let mut source = new_node(&workflow, "object");
        bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut effect = new_node(&workflow, "effect:invert");
        effect.inputs = vec![Some(Link {
            node: source_id,
            port: "Image".into(),
        })];
        let effect_id = effect.id.clone();
        workflow.nodes.push(effect);
        let book = Book {
            version: 1,
            workflows: vec![workflow],
        };
        store(&mut doc, &book).unwrap();
        let doc =
            connect_timeline_input(&doc, "bridge-semantics", &target_id, 0, &effect_id, "Image")
                .unwrap();
        let book = read(&doc).unwrap();
        (doc, book, target_id, effect_id, 0)
    }

    #[test]
    fn old_bridge_fingerprint_refreshes_graph_output_instance_on_store() {
        let (mut doc, mut book, _target, source_id, _) = effect_bridge();
        let workflow = &mut book.workflows[0];
        let source = workflow
            .nodes
            .iter_mut()
            .find(|node| node.id == source_id)
            .unwrap();
        source.instance.offset = [30.0, 0.0];
        let old_fingerprint = old_timeline_source_fingerprint(&doc, workflow, &source_id).unwrap();
        store_raw(&mut doc, &book).unwrap();
        let mut bridges = timeline_bridges(&doc).unwrap();
        bridges.bridges[0].source_fingerprint = old_fingerprint.clone();
        store_timeline_bridges(&mut doc, &bridges).unwrap();

        store(&mut doc, &book).unwrap();

        let migrated = timeline_bridges(&doc).unwrap();
        let bridge = &migrated.bridges[0];
        let wrapper_id = bridge.instance_composition.as_deref().unwrap();
        let wrapper = doc
            .compositions
            .iter()
            .find(|composition| composition.id == wrapper_id)
            .unwrap();
        let inner = wrapper
            .layers
            .iter()
            .find(|layer| layer.id == bridge.instance_layer.as_deref().unwrap())
            .unwrap();
        assert_eq!(inner.position[0], 30.0);
        assert_ne!(bridge.source_fingerprint, old_fingerprint);
    }
}

#[cfg(test)]
mod composition_dependency_limit_tests {
    use super::*;

    fn document_with_composition_links(child_count: usize) -> (Document, String) {
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let asset_id = doc.assets[0].id.clone();
        let (_, Command::ReplaceDocument { document }) = editor::instance(&doc, &asset_id).unwrap()
        else {
            panic!("expected instance document edit");
        };
        doc = document;
        let root_id = doc.composition().id.clone();
        let root_template = doc.composition().clone();
        let link_template = doc.composition().layers[0].clone();
        let mut root = root_template.clone();
        root.layers.clear();
        root.layer_order.clear();
        doc.compositions
            .retain(|composition| composition.id != root_id);
        for index in 0..child_count {
            let child_id = format!("dependency-child-{index}");
            let mut child = root_template.clone();
            child.id = child_id.clone();
            child.name = child_id.clone();
            child.layers.clear();
            child.layer_order.clear();
            let mut link = link_template.clone();
            link.id = format!("dependency-link-{index}");
            link.source = Some(child_id);
            root.layer_order.push(link.id.clone());
            root.layers.push(link);
            doc.compositions.push(child);
        }
        doc.compositions.push(root);
        (doc, root_id)
    }

    #[test]
    fn composition_dependency_count_limit_accepts_32_and_refuses_33() {
        let (doc, root_id) = document_with_composition_links(31);
        let mut collected = BTreeSet::new();
        collect_composition_dependencies(&doc, &root_id, 1, &mut BTreeSet::new(), &mut collected)
            .unwrap();
        assert_eq!(collected.len(), 32);

        let (doc, root_id) = document_with_composition_links(32);
        let mut collected = BTreeSet::new();
        let error = collect_composition_dependencies(
            &doc,
            &root_id,
            1,
            &mut BTreeSet::new(),
            &mut collected,
        )
        .unwrap_err();
        assert!(error.contains("too many compositions"));
    }

    #[test]
    fn composition_dependency_depth_limit_accepts_8_and_refuses_9() {
        let (mut doc, root_id) = document_with_composition_links(1);
        let template = doc.compositions[0].clone();
        let link_template = doc.compositions.last().unwrap().layers[0].clone();
        let mut previous = root_id.clone();
        for index in 1..8 {
            let id = format!("depth-child-{index}");
            let mut child = template.clone();
            child.id = id.clone();
            child.name = id.clone();
            child.layers.clear();
            child.layer_order.clear();
            let mut link = link_template.clone();
            link.id = format!("depth-link-{index}");
            link.source = Some(id.clone());
            let parent = doc
                .compositions
                .iter_mut()
                .find(|composition| composition.id == previous)
                .unwrap();
            parent.layer_order = vec![link.id.clone()];
            parent.layers = vec![link];
            doc.compositions.push(child);
            previous = id;
        }
        let mut collected = BTreeSet::new();
        collect_composition_dependencies(&doc, &root_id, 1, &mut BTreeSet::new(), &mut collected)
            .unwrap();
        assert_eq!(collected.len(), 8);

        let id = "depth-child-8".to_string();
        let mut child = template;
        child.id = id.clone();
        child.name = id.clone();
        child.layers.clear();
        child.layer_order.clear();
        let mut link = link_template;
        link.id = "depth-link-8".into();
        link.source = Some(id.clone());
        let parent = doc
            .compositions
            .iter_mut()
            .find(|composition| composition.id == previous)
            .unwrap();
        parent.layer_order = vec![link.id.clone()];
        parent.layers = vec![link];
        doc.compositions.push(child);
        let error = collect_composition_dependencies(
            &doc,
            &root_id,
            1,
            &mut BTreeSet::new(),
            &mut BTreeSet::new(),
        )
        .unwrap_err();
        assert!(error.contains("nesting exceeds eight"));
    }
}
