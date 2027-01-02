//! Native MoGraph adapter for the regular graph interaction primitives. The
//! document modifier stack is the sole evaluation graph. No Workflow Book.
use super::graph_canvas_common as canvas_ui;
use super::*;
use aetherflow_headless::{
    modifiers::Modifier,
    mograph::{self, Field, FieldBlend, Node, Source, Wire,InstanceChain,InstanceEdge,InstanceTarget},
};
use std::collections::{BTreeMap, BTreeSet};
const LAYOUT: &str = "org.aetherflow.mograph-graph-layout";
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Port {
    Content,
    Instances,
    Weight,
    Curve,
    Surface,
}
impl Port {
    fn label(self) -> &'static str {
        match self {
            Self::Content => "Content",
            Self::Instances => "Instances",
            Self::Weight => "Weight",
            Self::Curve => "Curve",
            Self::Surface=>"Surface",
        }
    }
    fn color(self) -> Color32 {
        match self {
            Self::Weight => Color32::from_rgb(236, 172, 94),
            Self::Curve => Color32::from_rgb(132, 179, 245),
            Self::Surface=>Color32::from_rgb(132,179,245),
            Self::Content => Color32::from_rgb(110, 193, 148),
            Self::Instances => Color32::from_rgb(101, 210, 174),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Edge {
    from: String,
    to: String,
    port: Port,
}
#[derive(Clone)]
struct Card {
    id: String,
    name: String,
    inputs: Vec<Port>,
    outputs: Vec<Port>,
    position: [f32; 2],
}
fn modifier_id(id: &str) -> String {
    format!("modifier:{id}")
}
fn modifier_key(key: &str) -> Option<&str> {
    key.strip_prefix("modifier:")
}
fn surface_id(id:&str)->String{format!("surface:{id}")}
fn curve_id(id: &str) -> String {
    format!("curve:{id}")
}
fn source_name(doc: &Document, s: &Source) -> String {
    match s {
        Source::Layer(id) | Source::Mesh(id) => doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == *id)
            .map(|l| l.name.clone())
            .unwrap_or_else(|| id.clone()),
        Source::Item(id) => doc
            .assets
            .iter()
            .find(|a| a.id == *id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| id.clone()),
    }
}
fn layout_position(doc: &Document, owner: &str, id: &str) -> Option<[f32; 2]> {
    let value = doc
        .extensions
        .get(LAYOUT)?
        .get(&doc.composition().id)?
        .get(owner)?
        .get(id)?;
    let p: [f32; 2] = serde_json::from_value(value.clone()).ok()?;
    p.iter()
        .all(|v| v.is_finite() && v.abs() <= 1e6)
        .then_some(p)
}
fn write_layout(doc: &mut Document, owner: &str, positions: &BTreeMap<String, [f32; 2]>) -> bool {
    if positions
        .values()
        .flatten()
        .any(|v| !v.is_finite() || v.abs() > 1e6)
    {
        return false;
    }
    let comp = doc.composition().id.clone();
    let root = doc
        .extensions
        .entry(LAYOUT.into())
        .or_insert_with(|| serde_json::json!({}));
    let Some(root) = root.as_object_mut() else {
        return false;
    };
    let comp = root.entry(comp).or_insert_with(|| serde_json::json!({}));
    let Some(comp) = comp.as_object_mut() else {
        return false;
    };
    let owner = comp
        .entry(owner.to_owned())
        .or_insert_with(|| serde_json::json!({}));
    let Some(owner) = owner.as_object_mut() else {
        return false;
    };
    for (id, position) in positions {
        owner.insert(id.clone(), serde_json::json!(position));
    }
    true
}
fn graph(doc: &Document, layer: &Layer) -> (Vec<Card>, Vec<Edge>) {
    let Some(source) = mograph::source(layer) else {
        return (vec![], vec![]);
    };
    let mut cards = vec![Card {
        id: "content".into(),
        name: source_name(doc, source),
        inputs: vec![],
        outputs: vec![Port::Content],
        position: [20., 40.],
    }];
    let mut stage = 1u32;
    let mut field = 0u32;
    let mut curves = BTreeSet::new();let mut surfaces=BTreeSet::new();
    for m in &layer.modifiers {
        let field_node = mograph::is_field(m);
        let mut inputs = if field_node {
            vec![]
        } else if m.kind == "input" {
            vec![Port::Content]
        } else {
            vec![Port::Instances]
        };
        if matches!(m.kind.as_str(), "transform" | "randomize"|"field-stack")||mograph::is_distribution(m) {
            inputs.push(Port::Weight);
        }
        if let Some(Node::Path { layer: guide, .. }) = &m.node {
            inputs.push(Port::Curve);
            curves.insert(guide.clone());
        }
        if let Some(Node::Surface{layer})=&m.node{inputs.push(Port::Surface);surfaces.insert(layer.clone());}
        let (position, name) = if field_node {
            let x = [240. + field as f32 * 220., 220.];
            field += 1;
            (
                x,
                match m.node {
                    Some(Node::Field(k)) => format!("{k:?} Field"),
                    Some(Node::FieldStack{..})=>"Field Stack".into(),
                    _ => m.kind.clone(),
                },
            )
        } else {
            let x = [20. + stage as f32 * 220., 40.];
            stage += 1;
            (
                x,
                match m.kind.as_str() {
                    "input" => "Input".into(),
                    "array"=>"Instance · Array".into(),
                    "grid" => "Instance · Matrix".into(),
                    "radial" => "Instance · Radial".into(),
                    "surface"=>match m.surface_placement.as_ref().map(|p|p.mode).unwrap_or_default(){mograph::SurfaceMode::Area=>"Instance · Surface",mograph::SurfaceMode::Vertices=>"Instance · Vertices",mograph::SurfaceMode::FaceCenters=>"Instance · Face Centers"}.into(),
                    "path" => "Path Distribution".into(),
                    _ => m.kind.clone(),
                },
            )
        };
        cards.push(Card {
            id: modifier_id(&m.id),
            name,
            inputs,
            outputs: vec![if field_node {
                Port::Weight
            } else {
                Port::Instances
            }],
            position,
        });
    }
    for (i, guide) in curves.into_iter().enumerate() {
        let name = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == guide)
            .map(|l| l.name.clone())
            .unwrap_or_else(|| guide.clone());
        cards.push(Card {
            id: curve_id(&guide),
            name,
            inputs: vec![],
            outputs: vec![Port::Curve],
            position: [20. + i as f32 * 220., -140.],
        });
    }
    for(i,id)in surfaces.into_iter().enumerate(){
        let name=doc.composition().layers.iter().find(|l|l.id==id).map(|l|l.name.clone()).unwrap_or_else(||id.clone());
        cards.push(Card{id:surface_id(&id),name,inputs:vec![],outputs:vec![Port::Surface],position:[20.+i as f32*220.,-300.]});
    }
    cards.push(Card {
        id: "output".into(),
        name: if layer.scene_3d {
            "Instances 3D".into()
        } else {
            "Instances 2D".into()
        },
        inputs: vec![Port::Instances],
        outputs: vec![],
        position: [20. + stage as f32 * 220., 40.],
    });
    let edges = mograph::wires(layer)
        .into_iter()
        .map(|wire| match wire {
            Wire::Content(_, to) => Edge {
                from: "content".into(),
                to: modifier_id(to),
                port: Port::Content,
            },
            Wire::Instances(from, to) => Edge {
                from: modifier_id(from),
                to: modifier_id(to),
                port: Port::Instances,
            },
            Wire::Weight(from, to) => Edge {
                from: modifier_id(from),
                to: modifier_id(to),
                port: Port::Weight,
            },
            Wire::Curve(from, to) => Edge {
                from: curve_id(from),
                to: modifier_id(to),
                port: Port::Curve,
            },
            Wire::Surface(from,to)=>Edge{from:surface_id(from),to:modifier_id(to),port:Port::Surface},
            Wire::Output(from) => Edge {
                from: modifier_id(from),
                to: "output".into(),
                port: Port::Instances,
            },
        })
        .collect();
    for c in &mut cards {
        if let Some(p) = layout_position(doc, &layer.id, &c.id) {
            c.position = p;
        }
    }
    (cards, edges)
}
pub(super) fn card_name(doc:&Document,owner:&Layer,id:&str)->Option<String>{
    graph(doc,owner).0.into_iter().find(|card|card.id==id).map(|card|card.name)
}
#[derive(Clone)]
struct Plug {
    node: String,
    port: Port,
    revision: u64,
}
#[derive(Clone)]
struct InputPull{edge:Edge,revision:u64,start:egui::Pos2}
struct Drag {
    revision: u64,
    delta: egui::Vec2,
}
#[derive(Default)]
pub(super) struct State {
    route: Option<(u64, String, String)>,
    pub(super) primary: Option<String>,
    pub(super) fit_requested: bool,
    reveal_requested: Option<String>,
    pub(super) search: String,
    selected: BTreeSet<String>,
    selected_edges: BTreeSet<Edge>,
    views: BTreeMap<(String, String), ([f32; 2], f32)>,
    drag: Option<Drag>,
    connection: Option<Plug>,
    input_pull: Option<InputPull>,
    marquee: Option<egui::Pos2>,
    clipboard: Option<((u64, String, String), Vec<Modifier>)>,
}
impl State {
    pub(super) fn cancel(&mut self) {
        self.route = None;
        self.primary = None;
        self.selected.clear();
        self.selected_edges.clear();
        self.drag = None;
        self.connection = None;
        self.input_pull = None;
        self.marquee = None;
        self.fit_requested = false;
        self.reveal_requested=None;
    }
    pub(super) fn reveal_card(&mut self,session:u64,composition:&str,owner:&str,id:&str){
        self.enter(session,composition,owner);
        self.primary=Some(id.into());self.selected.clear();self.selected.insert(id.into());
        self.selected_edges.clear();self.reveal_requested=Some(id.into());
    }
    fn enter(&mut self, session: u64, comp: &str, owner: &str) {
        let key = (session, comp.to_owned(), owner.to_owned());
        if self.route.as_ref() != Some(&key) {
            self.cancel();
            self.route = Some(key);
        }
    }
    pub(super) fn selected_modifier(&self) -> Option<&str> {
        self.primary.as_deref().and_then(modifier_key)
    }
    pub(super) fn scoped_selected_modifier(&self,session:u64,comp:&str,owner:&str)->Option<&str>{
        let (s,c,o)=self.route.as_ref()?;
        (*s==session&&c==comp&&o==owner).then(||self.selected_modifier()).flatten()
    }
    pub(super) fn graph_position(
        &self,
        comp: &str,
        owner: &str,
        area: Rect,
        point: egui::Pos2,
    ) -> [f32; 2] {
        let (pan, zoom) = self
            .views
            .get(&(comp.to_owned(), owner.to_owned()))
            .copied()
            .unwrap_or(([0.; 2], 1.));
        let p = (point - area.min - egui::vec2(pan[0], pan[1])) / zoom;
        [p.x, p.y]
    }
}
fn stage(m:&Modifier)->bool{!mograph::is_field(m)}
fn native_target(to:&str)->Result<InstanceTarget,String>{
    if to=="output"{Ok(InstanceTarget::Output)}
    else{modifier_key(to).map(|id|InstanceTarget::Stage(id.into())).ok_or_else(||"Use a typed Instances input or Output".into())}
}
fn native_edge(edge:&Edge)->Result<InstanceEdge,String>{
    if edge.port!=Port::Instances{return Err("Select an Instances wire".into());}
    Ok(InstanceEdge{from:modifier_key(&edge.from).ok_or("Invalid instance source")?.into(),target:native_target(&edge.to)?})
}
fn editable_chain(stack:&[Modifier])->Result<InstanceChain,String>{
    stack.first().and_then(|m|m.instance_chain.clone()).map_or_else(||InstanceChain::legacy(stack).map_err(|e|e.to_string()),Ok)
}
fn connect(stack:&mut Vec<Modifier>,from:&str,to:&str,port:Port)->Result<(),String>{
    let from=modifier_key(from).ok_or("Use the Input or Path Inspector to change its actual source")?;
    let a=stack.iter().position(|m|m.id==from).ok_or("Source modifier no longer exists")?;
    match port{
        Port::Weight=>{
            let to=modifier_key(to).ok_or("Invalid field target")?;
            let b=stack.iter().position(|m|m.id==to).ok_or("Target modifier no longer exists")?;
            if a==b||!mograph::is_field(&stack[a]){return Err("Incompatible native MoGraph ports".into());}
            let leaf=matches!(stack[a].node,Some(Node::Field(_)));
            if let Some(Node::FieldStack{sources,..})=&mut stack[b].node{
                if !leaf{return Err("Field Stack accepts individual Fields; nested stacks are unsupported".into());}
                if !sources.iter().any(|id|id==from){
                    if sources.len()>=8{return Err("Field Stack admits at most eight fields".into());}
                    sources.push(from.into());
                }
                return Ok(());
            }
            if !(matches!(stack[b].kind.as_str(),"transform"|"randomize")||mograph::is_distribution(&stack[b])){return Err("Incompatible native MoGraph ports".into());}
            stack[b].field_id=Some(from.into());Ok(())
        }
        Port::Instances if stage(&stack[a])=>{
            let target=native_target(to)?;let mut chain=editable_chain(stack)?;
            chain.connect(stack,from,target).map_err(|e|e.to_string())?;
            stack[0].instance_chain=Some(chain);Ok(())
        }
        _=>Err("Incompatible native MoGraph ports".into()),
    }
}
fn disconnect(stack:&mut[Modifier],edge:&Edge)->Result<(),String>{
    if edge.port==Port::Instances{
        let e=native_edge(edge)?;let mut chain=editable_chain(stack)?;
        chain.disconnect(&e).map_err(|e|e.to_string())?;chain.validate(stack).map_err(|e|e.to_string())?;
        stack[0].instance_chain=Some(chain);return Ok(())
    }
    if edge.port!=Port::Weight{return Err("Native Input content and Path guide are required; change their source in Inspector".into());}
    let from=modifier_key(&edge.from).ok_or("Invalid field")?;
    let to=modifier_key(&edge.to).ok_or("Invalid target")?;
    let m=stack.iter_mut().find(|m|m.id==to).ok_or("Target no longer exists")?;
    if let Some(Node::FieldStack{sources,..})=&mut m.node{if let Some(i)=sources.iter().position(|id|id==from){sources.remove(i);m.field_layers.remove(from);return Ok(());}return Err("Connection changed; select current wire".into());}
    if m.field_id.as_deref()!=Some(from){return Err("Connection changed; select current wire".into());}
    m.field_id=None;Ok(())
}
fn insert_stage(stack:&mut[Modifier],id:&str,edge:&Edge)->Result<(),String>{
    let e=native_edge(edge)?;let mut chain=editable_chain(stack)?;
    chain.insert(stack,modifier_key(id).ok_or("Select a native modifier stage")?,&e).map_err(|e|e.to_string())?;
    stack[0].instance_chain=Some(chain);Ok(())
}
fn remove(stack: &mut Vec<Modifier>, ids: &BTreeSet<String>) -> Result<(), String> {
    if ids.iter().any(|id| {
        modifier_key(id).is_none()
            || stack
                .first()
                .is_some_and(|m| modifier_key(id) == Some(m.id.as_str()))
    }) {
        return Err("Input, source and output are required nodes".into());
    }
    let removed = ids
        .iter()
        .filter_map(|id| modifier_key(id))
        .collect::<BTreeSet<_>>();
    stack.retain(|m| !removed.contains(m.id.as_str()));
    for m in stack {
        if let Some(Node::FieldStack{sources,..})=&mut m.node{sources.retain(|id|!removed.contains(id.as_str()));m.field_layers.retain(|id,_|sources.contains(id));}
        if m.field_id.as_deref().is_some_and(|id| removed.contains(id)) {
            m.field_id = None;
        }
    }
    Ok(())
}
fn clone_selection(stack: &mut Vec<Modifier>, items: &[Modifier]) -> BTreeSet<String> {
    let mut mapping = BTreeMap::new();
    let mut copies = vec![];
    for source in items
        .iter()
        .filter(|m| !matches!(m.node, Some(Node::Input(_))))
    {
        let mut n = 1;
        let id = loop {
            let id = format!("{}-copy-{n}", source.id);
            if !stack.iter().any(|m| m.id == id) && !mapping.values().any(|v| v == &id) {
                break id;
            }
            n += 1;
        };
        mapping.insert(source.id.clone(), id.clone());
        let mut m = source.clone();
        m.id = id;
        copies.push(m);
    }
    for m in &mut copies {
        if let Some(Node::FieldStack{sources,..})=&mut m.node{
            for id in sources{if let Some(new)=mapping.get(id){*id=new.clone();}}
            m.field_layers=std::mem::take(&mut m.field_layers).into_iter().map(|(id,value)|(mapping.get(&id).cloned().unwrap_or(id),value)).collect();
        }
        if let Some(field) = m.field_id.as_mut() {
            if let Some(new) = mapping.get(field) {
                *field = new.clone();
            }
        }
    }
    let ids = copies.iter().map(|m| modifier_id(&m.id)).collect();
    stack.extend(copies);
    ids
}
pub(super) fn base_library_entries()->Vec<(String,String,&'static str)>{
    let mut items = vec![];
    for (kind, label) in [
        ("instance", "Instance"),
        ("transform", "Transform"),
        ("drift", "Drift"),
        ("wiggle", "Wiggle"),
        ("randomize", "Randomize"),
    ] {
        items.push((kind.into(), label.into(), "Instances"));
    }
    for (kind, label) in [
        ("field:spherical", "Spherical Field"),
        ("field:linear", "Linear Field"),
        ("field:noise", "Noise Field"),
        ("field-stack","Field Stack"),
    ] {
        items.push((kind.into(), label.into(), "Fields"));
    }
    items
}
pub(super) fn library_entries(
    doc:&Document,layer:&Layer,query:&str
)->Vec<(String,String,&'static str)> {
    let mut items=base_library_entries();
    for l in &doc.composition().layers {
        let available = if layer.scene_3d {
            aetherflow_headless::mograph3d::guide(doc, doc.composition(), &l.id).is_some()
        } else {
            mograph::path_source(doc, doc.composition(), &l.id).is_some()
        };
        if available {
            items.push((
                format!("path:{}", l.id),
                format!("Path Distribution · {}", l.name),
                "Instances",
            ));
        }
    }
    let words = query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    items.retain(|(kind, label, category)| {
        let search = format!("{kind} {label} {category} {}",if kind=="instance"{"array matrix grid surface repeat"}else{""}).to_lowercase();
        words.iter().all(|w| search.contains(w))
    });
    items
}
fn make_modifier(stack: &[Modifier], kind: &str) -> Option<Modifier> {
    let (base, node) = match kind {
        "instance"=>("array",None),
        "array" | "transform" | "drift" | "wiggle" => (kind, None),
        "grid" => ("grid", Some(Node::Grid { rows: 2 })),
        "randomize" => ("randomize", Some(Node::Randomize)),
        "field:spherical" => ("field", Some(Node::Field(Field::Spherical))),
        "field:linear" => ("field", Some(Node::Field(Field::Linear))),
        "field:noise" => ("field", Some(Node::Field(Field::Noise))),
        "field-stack"=>("field-stack",Some(Node::FieldStack{sources:vec![],blend:FieldBlend::Multiply})),
        _ if kind.starts_with("path:") => (
            "path",
            Some(Node::Path {
                layer: kind[5..].into(),
                orient: true,
                wrap: false,
            }),
        ),
        _ => return None,
    };
    let mut n = 1;
    while stack.iter().any(|m| m.id == format!("{base}-{n}")) {
        n += 1;
    }
    let mut m = Modifier::new(base, format!("{base}-{n}"));
    if matches!(base, "grid" | "randomize") {
        let d = if base == "grid" { 100. } else { 20. };
        m.values.insert("x".into(), d);
        m.values.insert("y".into(), d);
    }
    m.node = node;
    Some(m)
}
impl Studio {
    fn mograph_doc_edit(
        &mut self,
        owner: &str,
        revision: u64,
        edit: impl FnOnce(&mut Vec<Modifier>) -> Result<(), String>,
    ) -> bool {
        if self.session.revision() != revision || self.active_mograph_owner() != Some(owner) {
            self.status = "MoGraph changed; retry on the current graph".into();
            return false;
        }
        let mut doc = self.session.snapshot().document;
        let Some(layer) = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == owner)
        else {
            return false;
        };
        let previous=layer.modifiers.clone();
        if let Err(error) = edit(&mut layer.modifiers) {
            self.status = error;
            return false;
        }
        if let Err(error)=mograph::reconcile_instance_stack(&previous,&mut layer.modifiers){self.status=error.to_string();return false;}
        if layer.modifiers.first().is_some_and(|m|m.instance_chain.is_some()){editor::feature(&mut doc,mograph::INSTANCE_CHAIN_FEATURE);}
        if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(mograph::uses_unified){editor::feature(&mut doc,mograph::UNIFIED_INSTANCE_FEATURE);}
        if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(|m|!m.field_layers.is_empty()){editor::feature(&mut doc,mograph::FIELD_LAYER_FEATURE);}
        if let Err(error) = doc.validate() {
            self.status = error.to_string();
            return false;
        }
        let before = self.session.revision();
        self.apply(vec![Command::ReplaceDocument { document: doc }]);
        self.session.revision() != before
    }
    pub(super) fn add_mograph_graph_node(
        &mut self,
        owner: &str,
        kind: &str,
        position: Option<[f32; 2]>,
    ) {
        self.add_mograph_graph_node_on_wire(owner,kind,position,None);
    }
    fn add_mograph_graph_node_on_wire(&mut self,owner:&str,kind:&str,position:Option<[f32;2]>,insert:Option<Edge>){
        let revision = self.session.revision();
        let Some(layer) = self
            .session
            .shared_document()
            .composition()
            .layers
            .iter()
            .find(|l| l.id == owner)
            .cloned()
        else {
            return;
        };
        let Some(m) = make_modifier(&layer.modifiers, kind) else {
            return;
        };
        let key = modifier_id(&m.id);
        let mut doc = self.session.snapshot().document;
        if self.active_mograph_owner() != Some(owner) || self.session.revision() != revision {
            return;
        }
        {
            let target=doc.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
            let previous=target.modifiers.clone();
            let is_stage=stage(&m);target.modifiers.push(m);
            if let Some(edge)=insert.filter(|_|is_stage){
                // For legacy stack migration use the pre-add authored chain,
                // not the implicit sequence that already includes the new node.
                if target.modifiers[0].instance_chain.is_none(){
                    target.modifiers[0].instance_chain=match InstanceChain::legacy(&previous){Ok(c)=>Some(c),Err(e)=>{self.status=e.to_string();return;}};
                }
                if let Err(e)=insert_stage(&mut target.modifiers,&key,&edge){self.status=e;return;}
            }
            if let Err(e)=mograph::reconcile_instance_stack(&previous,&mut target.modifiers){self.status=e.to_string();return;}
            if target.modifiers[0].instance_chain.is_some(){editor::feature(&mut doc,mograph::INSTANCE_CHAIN_FEATURE);}
        }
        if let Some(p) = position {
            if !write_layout(&mut doc, owner, &BTreeMap::from([(key.clone(), p)])) {
                self.status = "Invalid graph layout".into();
                return;
            }
        }
        if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(mograph::uses_unified){editor::feature(&mut doc,mograph::UNIFIED_INSTANCE_FEATURE);}
        if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(|m|!m.field_layers.is_empty()){editor::feature(&mut doc,mograph::FIELD_LAYER_FEATURE);}
        if let Err(e) = doc.validate() {
            self.status = e.to_string();
            return;
        }
        self.apply(vec![Command::ReplaceDocument { document: doc }]);
        if self.session.revision() != revision {
            let state = &mut self.authoring.nodes.workflows.mograph_graph;
            state.selected = BTreeSet::from([key.clone()]);
            state.primary = Some(key);
        }
    }
    pub(super) fn select_all_mograph_graph_nodes(&mut self) {
        let Some(owner) = self.active_mograph_owner().map(str::to_owned) else {
            return;
        };
        let snap = self.session.snapshot();
        let Some(layer) = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == owner)
        else {
            return;
        };
        let state = &mut self.authoring.nodes.workflows.mograph_graph;
        state.enter(snap.session_id, &snap.document.composition().id, &owner);
        state.selected = layer
            .modifiers
            .iter()
            .filter(|m| !matches!(m.node, Some(Node::Input(_))))
            .map(|m| modifier_id(&m.id))
            .collect();
        state.primary = state.selected.iter().next().cloned();
        state.selected_edges.clear();
    }
    pub(super) fn deselect_mograph_graph_nodes(&mut self) {
        let state = &mut self.authoring.nodes.workflows.mograph_graph;
        state.selected.clear();
        state.selected_edges.clear();
        state.primary = None;
        state.connection = None;
        state.input_pull = None;
        state.drag = None;
        state.marquee = None;
    }
    pub(super) fn delete_mograph_graph_selection(&mut self) {
        let Some(owner) = self.active_mograph_owner().map(str::to_owned) else {
            return;
        };
        let state = &self.authoring.nodes.workflows.mograph_graph;
        let (nodes, edges) = (state.selected.clone(), state.selected_edges.clone());
        if nodes.is_empty() && edges.is_empty() {
            return;
        }
        let rev = self.session.revision();
        if self.mograph_doc_edit(&owner, rev, |stack| {
            for e in &edges {
                disconnect(stack, e)?;
            }
            if !nodes.is_empty() {
                remove(stack, &nodes)?;
            }
            Ok(())
        }) {
            let state = &mut self.authoring.nodes.workflows.mograph_graph;
            state.selected.clear();
            state.selected_edges.clear();
            state.primary = None;
        }
    }
    pub(super) fn copy_mograph_graph_selection(&mut self) {
        let Some(owner) = self.active_mograph_owner().map(str::to_owned) else {
            return;
        };
        let snap = self.session.snapshot();
        let state = &mut self.authoring.nodes.workflows.mograph_graph;
        let layer = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == owner)
            .unwrap();
        let items = layer
            .modifiers
            .iter()
            .filter(|m| {
                state.selected.contains(&modifier_id(&m.id))
                    && !matches!(m.node, Some(Node::Input(_)))
            })
            .cloned()
            .collect::<Vec<_>>();
        if items.is_empty() {
            self.status = "Select editable MoGraph modifier nodes to copy".into();
            return;
        }
        state.clipboard = Some((
            (
                snap.session_id,
                snap.document.composition().id.clone(),
                owner,
            ),
            items,
        ));
    }
    pub(super) fn paste_mograph_graph_selection(&mut self) {
        let Some(owner) = self.active_mograph_owner().map(str::to_owned) else {
            return;
        };
        let snap = self.session.snapshot();
        let current = (
            snap.session_id,
            snap.document.composition().id.clone(),
            owner.clone(),
        );
        let Some((route, items)) = self
            .authoring
            .nodes
            .workflows
            .mograph_graph
            .clipboard
            .clone()
        else {
            self.status = "Copy MoGraph modifiers first".into();
            return;
        };
        if route != current {
            self.status = "Paste modifiers into the controller they came from".into();
            return;
        }
        let mut ids = BTreeSet::new();
        if self.mograph_doc_edit(&owner, snap.revision, |stack| {
            ids = clone_selection(stack, &items);
            Ok(())
        }) {
            let s = &mut self.authoring.nodes.workflows.mograph_graph;
            s.primary = ids.iter().next().cloned();
            s.selected = ids;
        }
    }
    pub(super) fn duplicate_mograph_graph_selection(&mut self) {
        let Some(owner) = self.active_mograph_owner().map(str::to_owned) else {
            return;
        };
        let snap = self.session.snapshot();
        let layer = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == owner)
            .unwrap();
        let items = layer
            .modifiers
            .iter()
            .filter(|m| {
                self.authoring
                    .nodes
                    .workflows
                    .mograph_graph
                    .selected
                    .contains(&modifier_id(&m.id))
                    && !matches!(m.node, Some(Node::Input(_)))
            })
            .cloned()
            .collect::<Vec<_>>();
        if items.is_empty() {
            self.status = "Select editable MoGraph modifier nodes to duplicate".into();
            return;
        }
        let mut ids = BTreeSet::new();
        if self.mograph_doc_edit(&owner, snap.revision, |stack| {
            ids = clone_selection(stack, &items);
            Ok(())
        }) {
            let s = &mut self.authoring.nodes.workflows.mograph_graph;
            s.primary = ids.iter().next().cloned();
            s.selected = ids;
        }
    }
    /// Same node graph navigation, cards, click-select and wire hit testing as
    /// workflows; native typed actions are committed to the modifier stack.
    pub(super) fn mograph_graph_canvas(&mut self, ui: &mut egui::Ui, layer: &Layer, area: Rect) {
        let snap = self.session.snapshot();
        let (cards, edges) = graph(&snap.document, layer);
        let route = (
            snap.session_id,
            snap.document.composition().id.clone(),
            layer.id.clone(),
        );
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("mograph-graph", &route.1, &route.2))
                .max_rect(area),
        );
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        let p = ui.painter().clone();
        p.rect_filled(area, 0., Color32::from_rgb(17, 20, 26));
        let library_drag = self.authoring.nodes.workflows.library_drag.clone();
        let state = &mut self.authoring.nodes.workflows.mograph_graph;
        state.enter(route.0, &route.1, &route.2);
        if state.input_pull.as_ref().is_some_and(|pull|pull.revision!=snap.revision||!edges.contains(&pull.edge)){state.input_pull=None;}
        state
            .selected
            .retain(|id| cards.iter().any(|c| &c.id == id));
        state.selected_edges.retain(|e| edges.contains(e));
        if state
            .primary
            .as_ref()
            .is_some_and(|id| !state.selected.contains(id))
        {
            state.primary = state.selected.iter().next().cloned();
        }
        let fit = std::mem::take(&mut state.fit_requested);
        let reveal=state.reveal_requested.take();
        let nav = state
            .views
            .entry((route.1.clone(), route.2.clone()))
            .or_insert(([0.; 2], 1.));
        if fit||reveal.is_some() {
            if let Some(fit) = canvas_ui::frame_all(
                area,
                cards.iter().filter(|c|reveal.as_ref().is_none_or(|id|id==&c.id)).map(|c| {
                    Rect::from_min_size(
                        egui::pos2(c.position[0], c.position[1]),
                        egui::vec2(
                            180.,
                            40. + c.inputs.len().max(c.outputs.len()).max(1) as f32 * 22.,
                        ),
                    )
                }),
            ) {
                *nav = fit;
            }
        }
        let (background, hand, origin, zoom) = canvas_ui::navigation(&ui, area, &p, nav);
        let mut library_add = None;
        if let Some(kind) = library_drag.as_ref() {
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                p.text(
                    pos,
                    egui::Align2::LEFT_BOTTOM,
                    kind,
                    egui::FontId::proportional(12.),
                    Color32::LIGHT_BLUE,
                );
                if ui.input(|i| i.pointer.primary_released()) && area.contains(pos) {
                    let xy = (pos - origin) / zoom;
                    library_add = Some((kind.clone(), [xy.x, xy.y]));
                }
            }
        }
        let mut rects = BTreeMap::new();
        for c in &cards {
            let delta = state
                .drag
                .as_ref()
                .filter(|_| state.selected.contains(&c.id))
                .map_or(egui::Vec2::ZERO, |d| d.delta);
            let position = egui::vec2(c.position[0], c.position[1]) + delta;
            let rows = c.inputs.len().max(c.outputs.len()).max(1);
            rects.insert(
                c.id.clone(),
                Rect::from_min_size(
                    origin + position * zoom,
                    egui::vec2(180., 40. + rows as f32 * 22.) * zoom,
                ),
            );
        }
        let socket = |id: &str, port: Port, left: bool| -> Option<egui::Pos2> {
            let c = cards.iter().find(|c| c.id == id)?;
            let ports = if left { &c.inputs } else { &c.outputs };
            let i = ports.iter().position(|v| *v == port)?;
            let r = rects.get(id)?;
            Some(canvas_ui::socket_anchor(*r,i,left,zoom))
        };
        let mut painted = vec![];
        for e in &edges {
            if let (Some(a), Some(b)) =
                (socket(&e.from, e.port, false), socket(&e.to, e.port, true))
            {
                let curve = canvas_ui::wire_curve(a, b, zoom);
                let selected = state.selected_edges.contains(e);
                if state.input_pull.as_ref().is_none_or(|pull|pull.edge!=*e){
                    p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        curve,false,Color32::TRANSPARENT,
                        egui::Stroke::new(if selected{3.5}else{1.7},if selected{Color32::WHITE}else{e.port.color()}),
                    ));
                }
                painted.push((e.clone(), canvas_ui::wire_points(curve)));
            }
        }
        let mut connect_action = None;
        let mut disconnect_action = None;
        let mut reconnect_action=None;
        let mut release_on_input=false;
        let mut delete = false;
        let mut duplicate = false;
        let mut add = false;
        let mut field_clicked=false;
        let mut mute_toggle=None;
        for c in &cards {
            let r = rects[&c.id];
            // Only operations that have a native independent enable switch
            // use this action. Keep required Input/Output and all placement
            // generators (Array/Matrix/Surface/Radial/Path) intact.
            let mutable=modifier_key(&c.id).and_then(|id|layer.modifiers.iter().find(|m|m.id==id))
                .filter(|m|matches!(m.kind.as_str(),"transform"|"randomize"|"drift"|"wiggle"|"field"|"field-stack"));
            let reserve=if mutable.is_some(){50.*zoom}else{0.};
            let response = canvas_ui::node_header_reserved(
                &ui,&p,r,zoom,&c.id,&c.name,state.selected.contains(&c.id),reserve,
            );
            if let Some(m)=mutable{
                let mute_rect=Rect::from_min_max(egui::pos2(r.right()-reserve+3.*zoom,r.top()+3.*zoom),egui::pos2(r.right()-4.*zoom,r.top()+24.*zoom));
                let mute=ui.interact(mute_rect,ui.id().with((&c.id,"native-modifier-mute")),egui::Sense::click());
                let muted_color=Color32::from_rgb(220,188,137);
                p.rect_filled(mute_rect,3.,if mute.hovered(){Color32::from_rgb(74,79,90)}else{Color32::from_rgb(38,43,52)});
                p.rect_stroke(mute_rect,3.,egui::Stroke::new(1.,if !m.enabled{muted_color}else{Color32::from_gray(110)}),egui::StrokeKind::Inside);
                p.text(mute_rect.center(),egui::Align2::CENTER_CENTER,if m.enabled{"Mute"}else{"Muted"},egui::FontId::proportional(9.5*zoom),if m.enabled{Color32::from_gray(219)}else{muted_color});
                #[cfg(test)]ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("native-mograph-mute-tile-test",c.id.as_str())),mute_rect));
                if mute.clicked()&&!hand{mute_toggle=Some((m.id.clone(),!m.enabled));}
                mute.on_hover_text(if m.enabled{"Mute this modifier without removing settings or wires"}else{"Unmute this modifier"});
            }
            #[cfg(test)] ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("native-mograph-header-test",c.id.as_str())),response.rect));
            if response.clicked() {
                field_clicked=modifier_key(&c.id).is_some_and(|id|layer.modifiers.iter().any(|m|m.id==id&&matches!(m.node,Some(Node::Field(_)))));
                state.selected_edges.clear();
                canvas_ui::click_select(
                    &mut state.selected,
                    &mut state.primary,
                    &c.id,
                    ui.input(|i| i.modifiers),
                );
            }
            if response.drag_started() && !hand {
                state.selected_edges.clear();
                state.primary = Some(c.id.clone());
                if !state.selected.contains(&c.id) {
                    state.selected.clear();
                    state.selected.insert(c.id.clone());
                }
                state.drag = Some(Drag {
                    revision: snap.revision,
                    delta: egui::Vec2::ZERO,
                });
            }
            if response.dragged() && !hand {
                if let Some(d) = state.drag.as_mut() {
                    d.delta = response.total_drag_delta().unwrap_or_default() / zoom;
                }
            }
            response.context_menu(|ui| {
                if ui.button("Delete node").clicked() {
                    state.selected = BTreeSet::from([c.id.clone()]);
                    state.primary = Some(c.id.clone());
                    state.selected_edges.clear();
                    delete = true;
                    ui.close();
                }
                if ui.button("Duplicate node").clicked() {
                    state.selected = BTreeSet::from([c.id.clone()]);
                    state.primary = Some(c.id.clone());
                    duplicate = true;
                    ui.close();
                }
            });
            for (left, ports) in [(true, &c.inputs), (false, &c.outputs)] {
                for &port in ports {
                    let point = socket(&c.id, port, left).unwrap();
                    #[cfg(test)] ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("native-instance-port-test",c.id.as_str(),port.label(),left)),point));
                    p.circle_filled(point, 5. * zoom, port.color());
                    p.text(
                        point + egui::vec2(if left { 10. * zoom } else { -10. * zoom }, 0.),
                        if left {
                            egui::Align2::LEFT_CENTER
                        } else {
                            egui::Align2::RIGHT_CENTER
                        },
                        port.label(),
                        egui::FontId::proportional(10. * zoom),
                        Color32::from_gray(190),
                    );
                    let pin = ui.interact(
                        Rect::from_center_size(point, egui::vec2(16., 16.) * zoom),
                        ui.id().with((&c.id, left, port as u8)),
                        egui::Sense::click_and_drag(),
                    );
                    if left&&pin.drag_started()&&matches!(port,Port::Instances|Port::Weight){
                        if let Some(edge)=edges.iter().find(|e|e.to==c.id&&e.port==port){
                            let start=ui.input(|i|i.pointer.press_origin()).unwrap_or(point);
                            state.input_pull=Some(InputPull{edge:edge.clone(),revision:snap.revision,start});
                            state.connection=None;state.drag=None;state.marquee=None;
                        }
                    }
                    if left&&ui.input(|i|i.pointer.primary_released())&&ui.ctx().pointer_hover_pos().is_some_and(|p|pin.rect.contains(p)){
                        release_on_input=true;
                        if let Some(pull)=state.input_pull.as_ref().filter(|p|p.revision==snap.revision&&p.edge.port==port&&p.edge.to!=c.id){
                            reconnect_action=Some((pull.edge.clone(),c.id.clone()));
                        }
                    }
                    if !left && (pin.drag_started() || pin.clicked()) {
                        state.input_pull=None;
                        state.connection = Some(Plug {
                            node: c.id.clone(),
                            port,
                            revision: snap.revision,
                        });
                    }
                    if left && matches!(port,Port::Instances|Port::Weight) && pin.double_clicked() {
                        if let Some(e) = edges.iter().find(|e| e.to == c.id && e.port == port) {
                            disconnect_action = Some(e.clone());
                        }
                    }
                    if left && state.input_pull.is_none()
                        && (pin.clicked()
                            || (pin.contains_pointer()
                                && ui.input(|i| i.pointer.primary_released())))
                    {
                        if let Some(src) = state.connection.take().filter(|src| {
                            src.revision == snap.revision && src.port == port && src.node != c.id
                        }) {
                            connect_action = Some((src.node, c.id.clone(), port));
                        }
                    }
                    if left && matches!(port,Port::Instances|Port::Weight) {
                        pin.context_menu(|ui| {
                            if let Some(e) = edges.iter().find(|e| e.to == c.id && e.port == port) {
                                if ui.button("Disconnect").clicked() {
                                    disconnect_action = Some(e.clone());
                                    ui.close();
                                }
                            }
                        });
                    }
                }
            }
        }
        if let Some(src) = state.connection.as_ref() {
            if let (Some(a), Some(b)) = (
                socket(&src.node, src.port, false),
                ui.ctx().pointer_hover_pos(),
            ) {
                let curve=canvas_ui::wire_curve(a,b,zoom);
                #[cfg(test)]ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("native-mograph-pending-wire-test"),curve));
                p.add(egui::epaint::CubicBezierShape::from_points_stroke(curve,false,Color32::TRANSPARENT,egui::Stroke::new(1.7,src.port.color())));
            }
        }
        if let Some(pull)=state.input_pull.as_ref(){
            if let(Some(a),Some(b))=(socket(&pull.edge.from,pull.edge.port,false),ui.ctx().pointer_hover_pos()){
                let curve=canvas_ui::wire_curve(a,b,zoom);
                #[cfg(test)]ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("native-mograph-input-pull-test"),curve));
                p.add(egui::epaint::CubicBezierShape::from_points_stroke(curve,false,Color32::TRANSPARENT,egui::Stroke::new(1.7,pull.edge.port.color())));
            }
            ui.ctx().request_repaint();
        }
        let nearest_insert_wire=|point:egui::Pos2,exclude:Option<&str>|{
            painted.iter().filter(|(e,_)|e.port==Port::Instances&&exclude.is_none_or(|id|e.from!=id&&e.to!=id))
                .filter_map(|(e,points)|{let d=canvas_ui::wire_distance(points,point);(d<=15.).then_some((d,e.clone()))})
                .min_by(|a,b|a.0.total_cmp(&b.0)).map(|(_,e)|e)
        };
        let mut layout_insert:Option<(String,Edge)>=None;
        let mut layout = None;
        if ui.input(|i| i.pointer.primary_released()) {
            if let Some(pull)=state.input_pull.take(){
                if pull.revision==snap.revision&&ui.input(|i|i.focused&&!i.key_pressed(egui::Key::Escape))
                    &&reconnect_action.is_none()&&!release_on_input&&ui.ctx().pointer_hover_pos().is_some_and(|q|area.contains(q)&&q.distance(pull.start)>3.){
                    disconnect_action=Some(pull.edge);
                }
            }
            if let Some(d) = state.drag.take() {
                if d.revision == snap.revision
                    && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape))
                    && d.delta.length_sq() > 0.
                {
                    if state.selected.len()==1{
                        if let Some(id)=state.selected.iter().next().filter(|id|modifier_key(id).is_some_and(|key|layer.modifiers.iter().any(|m|m.id==key&&stage(m)&&!matches!(m.node,Some(Node::Input(_)))))){
                            if let Some(point)=ui.ctx().pointer_hover_pos().filter(|p|area.contains(*p)){
                                if let Some(edge)=nearest_insert_wire(point,Some(id)){layout_insert=Some((id.clone(),edge));}
                            }
                        }
                    }
                    layout = Some(
                        cards
                            .iter()
                            .filter(|c| state.selected.contains(&c.id))
                            .map(|c| {
                                (
                                    c.id.clone(),
                                    [c.position[0] + d.delta.x, c.position[1] + d.delta.y],
                                )
                            })
                            .collect::<BTreeMap<_, _>>(),
                    );
                }
            }
            // A clicked output may remain armed for a click-to-connect; a drag
            // released outside a port cancels instead of editing a different route.
            if connect_action.is_none()
                && ui.input(|i| {
                    // InputState already holds the exclusive egui Context guard.
                    // A release and next press can arrive in one frame, so
                    // press_origin is not always None here. Never reacquire
                    // Context from within this input transaction.
                    i.pointer.press_origin().zip(i.pointer.hover_pos())
                        .is_some_and(|(q,end)|q.distance(end)>3.)
                })
            {
                state.connection = None;
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            state.drag = None;
            state.connection = None;
            state.input_pull=None;
            state.marquee = None;
            layout = None;layout_insert=None;connect_action=None;disconnect_action=None;reconnect_action=None;
        }
        if hand {
            state.marquee = None;
        }
        if !hand && background.drag_started() {
            if let Some(start) = ui
                .input(|i| i.pointer.press_origin())
                .filter(|point| !rects.values().any(|r| r.contains(*point)))
            {
                state.marquee = Some(start);
            }
        }
        if let Some(start) = state.marquee {
            if let Some(end) = ui.ctx().pointer_hover_pos() {
                let selection = Rect::from_two_pos(start, end);
                p.rect_stroke(
                    selection,
                    0.,
                    egui::Stroke::new(1., Color32::LIGHT_BLUE),
                    egui::StrokeKind::Inside,
                );
                if ui.input(|i| i.pointer.primary_released()) {
                    if !ui.input(|i| i.modifiers.shift) {
                        state.selected.clear();
                        state.selected_edges.clear();
                    }
                    let ids = rects
                        .iter()
                        .filter(|(_, r)| selection.intersects(**r))
                        .map(|(id, _)| id.clone())
                        .collect::<Vec<_>>();
                    if ids.is_empty() {
                        for (e, points) in &painted {
                            if points
                                .windows(2)
                                .any(|q| selection.intersects(Rect::from_two_pos(q[0], q[1])))
                            {
                                state.selected_edges.insert(e.clone());
                            }
                        }
                    } else {
                        state.selected_edges.clear();
                        state.selected.extend(ids);
                    }
                    state.primary = state.selected.iter().next().cloned();
                    state.marquee = None;
                }
            }
        } else if background.clicked() && !hand {
            if let Some(pos) = ui
                .ctx()
                .pointer_hover_pos()
                .filter(|pos| !rects.values().any(|r| r.contains(*pos)))
            {
                let edge = painted
                    .iter()
                    .filter_map(|(e, points)| {
                        let d = canvas_ui::wire_distance(points, pos);
                        (d <= 6.).then_some((d, e))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, e)| e.clone());
                let shift = ui.input(|i| i.modifiers.shift);
                if !shift {
                    state.selected_edges.clear();
                }
                if let Some(e) = edge {
                    if shift && state.selected_edges.contains(&e) {
                        state.selected_edges.remove(&e);
                    } else {
                        state.selected_edges.insert(e);
                    }
                }
                state.selected.clear();
                state.primary = None;
            }
        }
        background.context_menu(|ui| {
            if ui.button("Add Node…").clicked() {
                add = true;
                ui.close();
            }
            if ui.button("Frame All").clicked() {
                state.fit_requested = true;
                ui.close();
            }
        });
        p.rect_stroke(
            area,
            3.,
            egui::Stroke::new(1., Color32::from_rgb(65, 70, 83)),
            egui::StrokeKind::Inside,
        );
        if field_clicked&&state.selected_modifier().is_some_and(|id|layer.modifiers.iter().any(|m|m.id==id&&matches!(m.node,Some(Node::Field(_))))){
            if self.selected!=layer.id{self.select_layer(&layer.id);}
            self.alpha.tool=alpha::Tool::Select;
            self.ux.selected_panel="Node Editor".into();
        }
        self.authoring.nodes.workflows.canvas_drop = Some((area, ui.layer_id()));
        if ui.input(|i| {
            i.pointer.primary_released() || i.key_pressed(egui::Key::Escape) || !i.focused
        }) {
            self.authoring.nodes.workflows.library_drag = None;
        }
        if let Some((kind, position)) = library_add {
            let insertion=ui.ctx().pointer_hover_pos().and_then(|p|nearest_insert_wire(p,None));
            self.add_mograph_graph_node_on_wire(&layer.id,&kind,Some(position),insertion);
        } else if let Some((edge,target))=reconnect_action{
            self.mograph_doc_edit(&layer.id,snap.revision,|stack|{
                disconnect(stack,&edge)?;
                connect(stack,&edge.from,&target,edge.port)
            });
        } else if let Some((from, to, port)) = connect_action {
            self.mograph_doc_edit(&layer.id, snap.revision, |stack| {
                connect(stack, &from, &to, port)
            });
        } else if let Some(edge) = disconnect_action {
            self.mograph_doc_edit(&layer.id, snap.revision, |stack| disconnect(stack, &edge));
        } else if let Some((id,enabled))=mute_toggle{
            self.mograph_doc_edit(&layer.id,snap.revision,|stack|{
                let m=stack.iter_mut().find(|m|m.id==id&&matches!(m.kind.as_str(),"transform"|"randomize"|"drift"|"wiggle"|"field"|"field-stack")).ok_or("Modifier unavailable")?;
                m.enabled=enabled;Ok(())
            });
        } else if delete {
            self.delete_mograph_graph_selection();
        } else if duplicate {
            self.duplicate_mograph_graph_selection();
        } else if let Some(positions) = layout {
            if self.session.revision() == snap.revision {
                let mut doc=snap.document;
                if let Some((id,edge))=layout_insert{
                    let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==layer.id).unwrap();
                    if let Err(e)=insert_stage(&mut l.modifiers,&id,&edge){self.status=e;return;}
                    editor::feature(&mut doc,mograph::INSTANCE_CHAIN_FEATURE);
                }
                if write_layout(&mut doc,&layer.id,&positions){
                    if let Err(e)=doc.validate(){self.status=e.to_string();return;}
                    self.apply(vec![Command::ReplaceDocument{document:doc}]);
                }
            }
        } else if add {
            self.authoring.nodes.workflows.canvas_keyboard_focus = true;
            self.ux.selected_panel = "Node Editor".into();
            self.open_context_picker(ui.ctx());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_graph_ports_stack_and_layout_are_not_workflows() {
        let mut doc = editor::blank();
        let owner = mograph::create(&mut doc, Source::Layer("solid-blue".into())).unwrap();
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == owner)
            .unwrap();
        layer
            .modifiers
            .push(Modifier::new("transform", "move".into()));
        let mut field = Modifier::new("field", "field".into());
        field.node = Some(Node::Field(Field::Linear));
        layer.modifiers.push(field);
        connect(
            &mut layer.modifiers,
            "modifier:field",
            "modifier:move",
            Port::Weight,
        )
        .unwrap();
        assert_eq!(layer.modifiers[2].field_id.as_deref(), Some("field"));
        assert!(connect(
            &mut layer.modifiers,
            "modifier:field",
            "modifier:array-1",
            Port::Instances
        )
        .is_err());
        assert!(remove(
            &mut layer.modifiers,
            &BTreeSet::from(["modifier:input".into()])
        )
        .is_err());
        let edge = Edge {
            from: "modifier:field".into(),
            to: "modifier:move".into(),
            port: Port::Weight,
        };
        disconnect(&mut layer.modifiers, &edge).unwrap();
        assert_eq!(layer.modifiers[2].field_id, None);
        connect(
            &mut layer.modifiers,
            "modifier:field",
            "modifier:move",
            Port::Weight,
        )
        .unwrap();
        let copies = vec![layer.modifiers[2].clone(), layer.modifiers[3].clone()];
        let dup = clone_selection(&mut layer.modifiers, &copies);
        assert_eq!(dup.len(), 2);
        let copied = layer
            .modifiers
            .iter()
            .find(|m| m.id == "move-copy-1")
            .unwrap();
        assert_eq!(copied.field_id.as_deref(), Some("field-copy-1"));
        doc.validate().unwrap();
        let book_before = aetherflow_headless::workflows::read(&doc).unwrap();
        assert!(write_layout(
            &mut doc,
            &owner,
            &BTreeMap::from([("modifier:move".into(), [127., -20.])])
        ));
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == owner)
            .unwrap();
        let (nodes, edges) = graph(&doc, layer);
        assert_eq!(
            nodes
                .iter()
                .find(|n| n.id == "modifier:move")
                .unwrap()
                .position,
            [127., -20.]
        );
        assert!(edges.contains(&edge));
        assert_eq!(
            aetherflow_headless::workflows::read(&doc).unwrap(),
            book_before
        );
        let path = std::env::temp_dir().join(format!(
            "af-mograph-graph-layout-{}.afp",
            uuid::Uuid::new_v4()
        ));
        aetherflow_headless::storage::SaveTarget::new(path.clone())
            .unwrap()
            .save(&doc, aetherflow_headless::storage::Fault::None)
            .unwrap();
        let reopened = aetherflow_headless::storage::open(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            layout_position(&reopened, &owner, "modifier:move"),
            Some([127., -20.])
        );
    }
    #[test]
    fn native_mograph_visible_modifier_mute_pointer_preserves_distribution_and_undo(){
        use aetherflow_headless::{document::Time,modifiers,render};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        let mut d=editor::blank();
        let c=d.composition_mut();c.width=160;c.height=96;
        let src=&mut c.layers[0];src.visible=false;src.size=[12.,10.];src.position=[30.,25.];src.color_linear=[1.,0.25,0.1,1.];let source=src.id.clone();
        let owner=mograph::create(&mut d,Source::Layer(source)).unwrap();
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].values.insert("x".into(),25.);
        let mut transform=Modifier::new("transform","move".into());transform.values.insert("x".into(),12.);transform.values.insert("rotation".into(),30.);l.modifiers.push(transform);
        d.validate().unwrap();studio.apply(vec![Command::ReplaceDocument{document:d}]);assert!(studio.open_mograph_controller(&owner));
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let run=|studio:&mut Studio,events:Vec<egui::Event>|{
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1250.,650.))),events,..Default::default()},|ui|{
                let l=studio.layer().unwrap();let area=ui.available_rect_before_wrap();studio.mograph_graph_canvas(ui,&l,area);
            });
        };
        let time=Time::new(0,1).unwrap();let before=studio.session.snapshot();let layer=|d:&Document|d.composition().layers.iter().find(|l|l.id==owner).unwrap().clone();
        let active=modifiers::instances(&layer(&before.document),time,[30.,25.]).unwrap();let active_pixels=render::at_time(&before.document,time).unwrap().pixels;
        run(&mut studio,vec![]);run(&mut studio,vec![]);
        let rect=|id:&str|ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("native-mograph-mute-tile-test",id))));
        assert!(rect("modifier:input").is_none()&&rect("modifier:array-1").is_none());
        let click=|studio:&mut Studio,pos:egui::Pos2|{
            let ptr=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
            run(studio,vec![egui::Event::PointerMoved(pos)]);run(studio,vec![ptr(true)]);run(studio,vec![ptr(false)]);run(studio,vec![]);
        };
        click(&mut studio,rect("modifier:move").unwrap().center());
        let muted=studio.session.snapshot();assert_eq!(muted.revision,before.revision+1);
        let mut expected=layer(&before.document);expected.modifiers.last_mut().unwrap().enabled=false;assert_eq!(layer(&muted.document),expected);
        assert!(!mograph::stage_executes(&expected,"move"));assert!(mograph::stage_executes(&expected,"array-1"));
        let off=modifiers::instances(&expected,time,[30.,25.]).unwrap();assert_eq!(off.len(),active.len());assert_ne!(off,active);
        assert_ne!(render::at_time(&muted.document,time).unwrap().pixels,active_pixels);
        assert_eq!(Document::parse(&muted.document.serialize().unwrap()).unwrap(),muted.document);
        click(&mut studio,rect("modifier:move").unwrap().center());
        assert_eq!(studio.session.revision(),muted.revision+1);
        assert_eq!(layer(studio.session.document()),layer(&before.document));assert_eq!(render::at_time(studio.session.document(),time).unwrap().pixels,active_pixels);
        studio.history(false);assert_eq!(studio.session.document(),&muted.document);studio.history(false);assert_eq!(studio.session.document(),&before.document);
    }

    #[test]
    fn actual_graph_multi_select_drag_commits_one_layout_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut d = editor::blank();
        let owner = mograph::create(&mut d, Source::Layer("solid-blue".into())).unwrap();
        d.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == owner)
            .unwrap()
            .modifiers
            .push(Modifier::new("transform", "move".into()));
        s.apply(vec![Command::ReplaceDocument { document: d }]);
        assert!(s.open_mograph_controller(&owner));
        let before = s.session.snapshot();
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events: Vec<egui::Event>| {
            let mut origin = egui::Pos2::ZERO;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1250., 650.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let l = s.layer().unwrap();
                    let area = ui.available_rect_before_wrap();
                    origin = area.min;
                    s.mograph_graph_canvas(ui, &l, area);
                },
            );
            origin
        };
        let origin = run(&mut s, vec![]);
        let a = origin + egui::vec2(485., 53.);
        let b = origin + egui::vec2(705., 53.);
        let button = |pos, pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let click = |s: &mut Studio, p, mods| {
            run(
                s,
                vec![
                    egui::Event::ModifiersChanged(mods),
                    egui::Event::PointerMoved(p),
                    button(p, true, mods),
                ],
            );
            run(s, vec![button(p, false, mods)]);
        };
        click(&mut s, a, egui::Modifiers::NONE);
        click(&mut s, b, egui::Modifiers::SHIFT);
        assert_eq!(s.authoring.nodes.workflows.mograph_graph.selected.len(), 2);
        let delta = egui::vec2(54., 36.);
        run(
            &mut s,
            vec![
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                egui::Event::PointerMoved(a),
                button(a, true, egui::Modifiers::NONE),
            ],
        );
        run(&mut s, vec![egui::Event::PointerMoved(a + delta)]);
        assert_eq!(s.session.revision(), before.revision);
        run(
            &mut s,
            vec![button(a + delta, false, egui::Modifiers::NONE)],
        );
        let after = s.session.snapshot();
        assert_ne!(after.document, before.document);
        assert_eq!(after.revision, before.revision + 1);
        let pa = layout_position(&after.document, &owner, "modifier:array-1").unwrap();
        let pb = layout_position(&after.document, &owner, "modifier:move").unwrap();
        assert!((pa[0] - 460. - (pb[0] - 680.)).abs() < 0.01);
        assert!((pa[1] - pb[1]).abs() < 0.01);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
    }
}

#[cfg(test)]
mod instance_wire_tests{
    use super::*;
    fn fixture()->(Studio,String){
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.gpu_device_lost=Some("offscreen native pointer test".into());
        let mut d=editor::blank();let owner=mograph::create(&mut d,Source::Layer("solid-blue".into())).unwrap();
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
        let mut turn=Modifier::new("transform","turn".into());turn.values.insert("rotation".into(),45.);
        l.modifiers.extend([turn,Modifier::new("drift","drift".into())]);d.validate().unwrap();
        s.apply(vec![Command::ReplaceDocument{document:d}]);assert!(s.open_mograph_controller(&owner));
        (s,owner)
    }
    fn button(pos:egui::Pos2,pressed:bool)->egui::Event{egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}}
    fn run(s:&mut Studio,ctx:&egui::Context,events:Vec<egui::Event>)->egui::Pos2{
        let mut origin=egui::Pos2::ZERO;
        let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1550.,650.))),events,..Default::default()},|ui|{
            let l=s.layer().unwrap();let area=ui.available_rect_before_wrap();origin=area.min;s.mograph_graph_canvas(ui,&l,area);
        });origin
    }
    fn click(s:&mut Studio,ctx:&egui::Context,p:egui::Pos2){
        run(s,ctx,vec![egui::Event::PointerMoved(p),button(p,true)]);run(s,ctx,vec![button(p,false)]);
    }
    fn drag(s:&mut Studio,ctx:&egui::Context,from:egui::Pos2,to:egui::Pos2){
        run(s,ctx,vec![egui::Event::PointerMoved(from),button(from,true)]);
        run(s,ctx,vec![egui::Event::PointerMoved(from+(to-from)*0.3)]);
        run(s,ctx,vec![egui::Event::PointerMoved(to)]);
        run(s,ctx,vec![button(to,false)]);
    }
    fn stages(s:&Studio)->Option<Vec<String>>{mograph::execution_stages(&s.layer().unwrap()).unwrap().map(|v|v.iter().map(|m|m.id.clone()).collect())}
    #[test]
    fn actual_mograph_coalesced_release_press_outside_canvas_no_context_reentry(){
        let(mut s,_)=fixture();let ctx=egui::Context::default();
        let before=s.session.snapshot();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1550.,650.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>,expect_coalesced:bool|{
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|ui|{
                if expect_coalesced{assert!(ui.input(|i|i.pointer.primary_released()&&i.pointer.press_origin().is_some()),"actual egui release and another press coalesced in this input frame");}
                let l=s.layer().unwrap();let area=Rect::from_min_size(ui.available_rect_before_wrap().min,egui::vec2(1100.,600.));
                s.mograph_graph_canvas(ui,&l,area);
                // Real sibling widget outside the graph in the same viewport;
                // reproduces rapid render-settings/panel clicks without GPU.
                ui.put(Rect::from_min_size(egui::pos2(1250.,160.),egui::vec2(220.,80.)),egui::Button::new("Other dock panel"));
            });
        };
        draw(&mut s,vec![],false);draw(&mut s,vec![],false);
        let pin=ctx.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("native-instance-port-test","modifier:array-1","Instances",false)))).unwrap();
        draw(&mut s,vec![egui::Event::PointerMoved(pin),button(pin,true)],false);
        draw(&mut s,vec![button(pin,false)],false);
        assert!(s.authoring.nodes.workflows.mograph_graph.connection.is_some(),"ordinary output click arms connection");
        let p=egui::pos2(1280.,190.);let q=egui::pos2(1320.,190.);let r=q+egui::vec2(18.,0.);
        draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)],false);
        eprintln!("native coalesced graph input frame begins");
        draw(&mut s,vec![button(p,false),egui::Event::PointerMoved(q),button(q,true),egui::Event::PointerMoved(r)],true);
        eprintln!("native coalesced graph input frame returned");
        assert!(s.authoring.nodes.workflows.mograph_graph.connection.is_none(),"moved new press cancels armed connection exactly as intended");
        draw(&mut s,vec![button(r,false)],false);draw(&mut s,vec![],false);
        assert_eq!(s.session.revision(),before.revision);assert_eq!(s.session.snapshot().document,before.document);
    }
    #[test]
    fn actual_field_stack_clone_disconnect_remove_preserve_stable_controls(){
        use mograph::FieldLayerSettings;
        let mut input=Modifier::new("input","input".into());input.node=Some(Node::Input(Source::Layer("solid-blue".into())));let mut stack=vec![input];
        let mut first=Modifier::new("field","first".into());first.node=Some(Node::Field(Field::Spherical));
        let mut second=Modifier::new("field","second".into());second.node=Some(Node::Field(Field::Linear));
        let mut mask=Modifier::new("field-stack","mask".into());mask.node=Some(Node::FieldStack{sources:vec!["first".into(),"second".into()],blend:FieldBlend::Multiply});
        let setting=FieldLayerSettings{weight:0.35,inverted:true};mask.set_field_layer("first".into(),setting).unwrap();
        stack.extend([first.clone(),second.clone(),mask.clone()]);
        let selected=clone_selection(&mut stack,&[first,mask]);
        assert!(selected.contains("modifier:mask-copy-1"));
        let duplicated=stack.iter().find(|m|m.id=="mask-copy-1").unwrap();
        assert!(matches!(&duplicated.node,Some(Node::FieldStack{sources,..})if sources==&["first-copy-1".to_string(),"second".to_string()]));
        assert_eq!(duplicated.field_layers.get("first-copy-1"),Some(&setting));assert!(!duplicated.field_layers.contains_key("first"));
        disconnect(&mut stack,&Edge{from:"modifier:first-copy-1".into(),to:"modifier:mask-copy-1".into(),port:Port::Weight}).unwrap();
        assert!(stack.iter().find(|m|m.id=="mask-copy-1").unwrap().field_layers.is_empty());
        assert_eq!(stack.iter().find(|m|m.id=="mask").unwrap().field_layers.get("first"),Some(&setting));
        remove(&mut stack,&BTreeSet::from(["modifier:first".into()])).unwrap();
        let original=stack.iter().find(|m|m.id=="mask").unwrap();
        assert!(original.field_layers.is_empty());assert!(matches!(&original.node,Some(Node::FieldStack{sources,..})if sources==&["second".to_string()]));
    }
    #[test]
    fn actual_field_stack_graph_pins_append_and_undo(){
        let(mut s,owner)=fixture();
        s.add_mograph_graph_node(&owner,"field:spherical",Some([20.,240.]));
        s.add_mograph_graph_node(&owner,"field:linear",Some([250.,240.]));
        s.add_mograph_graph_node(&owner,"field-stack",Some([480.,240.]));
        let ctx=egui::Context::default();run(&mut s,&ctx,vec![]);
        let pin=|node:&str,left:bool|ctx.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("native-instance-port-test",node,"Weight",left)))).unwrap();
        let a=pin("modifier:field-1",false);let b=pin("modifier:field-stack-1",true);
        drag(&mut s,&ctx,a,b);run(&mut s,&ctx,vec![]);
        let before=s.session.snapshot();
        let a=pin("modifier:field-2",false);let b=pin("modifier:field-stack-1",true);
        drag(&mut s,&ctx,a,b);run(&mut s,&ctx,vec![]);
        assert_eq!(s.session.revision(),before.revision+1);
        let l=s.layer().unwrap();let stack=l.modifiers.iter().find(|m|m.id=="field-stack-1").unwrap();
        assert!(matches!(&stack.node,Some(Node::FieldStack{sources,..})if sources==&["field-1".to_string(),"field-2".to_string()]));
        assert!(mograph::wires(&l).contains(&Wire::Weight("field-1","field-stack-1")));
        assert!(mograph::wires(&l).contains(&Wire::Weight("field-2","field-stack-1")));
        let a=pin("modifier:field-stack-1",false);let b=pin("modifier:array-1",true);
        drag(&mut s,&ctx,a,b);
        let l=s.layer().unwrap();assert_eq!(l.modifiers[1].field_id.as_deref(),Some("field-stack-1"));
        assert!(mograph::field_affects(&l,&l.modifiers[1],"field-1"));
        s.session.undo(s.session.revision()).unwrap();
        assert!(s.layer().unwrap().modifiers[1].field_id.is_none());
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }
    #[test]
    fn native_selected_instance_edge_delete_pull_disconnect_output_reconnect_undo(){
        let(mut s,_)=fixture();let ctx=egui::Context::default();let origin=run(&mut s,&ctx,vec![]);let before=s.session.snapshot();
        let p=|x,y|origin+egui::vec2(x,y);
        // Actual shared wire hit test, not fabricated edge selection.
        click(&mut s,&ctx,p(660.,80.));
        assert!(s.authoring.nodes.workflows.mograph_graph.selected_edges.contains(&Edge{from:"modifier:array-1".into(),to:"modifier:turn".into(),port:Port::Instances}));
        assert!(s.authoring.nodes.workflows.mograph_graph.selected.is_empty());s.delete_workflow_node();
        assert_eq!(s.session.revision(),before.revision+1);assert_eq!(stages(&s),None);assert_eq!(s.layer().unwrap().modifiers.len(),4);
        assert!(s.session.document().required_features.contains(&mograph::INSTANCE_CHAIN_FEATURE.into()));
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
        run(&mut s,&ctx,vec![]);
        // Grab occupied Instances input and release on empty canvas.
        let from=p(680.,80.);let to=p(680.,170.);let rev=s.session.revision();
        run(&mut s,&ctx,vec![egui::Event::PointerMoved(from),button(from,true)]);
        run(&mut s,&ctx,vec![egui::Event::PointerMoved(p(680.,115.))]);
        assert!(s.authoring.nodes.workflows.mograph_graph.input_pull.is_some());
        run(&mut s,&ctx,vec![egui::Event::PointerMoved(to)]);assert_eq!(s.session.revision(),rev);
        let source=ctx.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("native-instance-port-test","modifier:array-1","Instances",false)))).unwrap();
        let pull=ctx.data(|d|d.get_temp::<[egui::Pos2;4]>(egui::Id::new("native-mograph-input-pull-test"))).unwrap();
        assert_eq!(pull,canvas_ui::wire_curve(source,to,1.));
        run(&mut s,&ctx,vec![button(to,false)]);assert_eq!(s.session.revision(),rev+1);assert_eq!(stages(&s),None);
        let rev=s.session.revision();
        run(&mut s,&ctx,vec![egui::Event::PointerMoved(source),button(source,true)]);
        let mid=p(665.,140.);
        run(&mut s,&ctx,vec![egui::Event::PointerMoved(mid)]);
        let pending=ctx.data(|d|d.get_temp::<[egui::Pos2;4]>(egui::Id::new("native-mograph-pending-wire-test"))).unwrap();
        assert_eq!(pending,canvas_ui::wire_curve(source,mid,1.));
        run(&mut s,&ctx,vec![egui::Event::PointerMoved(from)]);
        run(&mut s,&ctx,vec![button(from,false)]);
        assert_eq!(s.session.revision(),rev+1);assert_eq!(stages(&s),Some(vec!["array-1".into(),"turn".into(),"drift".into()]));
        // Required Output endpoint card survives a real occupied-socket pull.
        let rev=s.session.revision();drag(&mut s,&ctx,p(1120.,80.),p(1120.,170.));
        assert_eq!(s.session.revision(),rev+1);assert_eq!(stages(&s),None);
        let l=s.layer().unwrap();assert!(mograph::explicit_chain(&l).unwrap().output.is_none());
        assert!(graph(s.session.document(),&l).0.iter().any(|c|c.id=="output"));
        drag(&mut s,&ctx,p(1080.,80.),p(1120.,80.));assert_eq!(stages(&s),Some(vec!["array-1".into(),"turn".into(),"drift".into()]));
    }
    #[test]
    fn native_library_drop_inserts_on_wire_and_header_drop_reorders_same_native_chain(){
        let(mut s,owner)=fixture();let ctx=egui::Context::default();let origin=run(&mut s,&ctx,vec![]);
        let p=|x,y|origin+egui::vec2(x,y);let before=s.session.snapshot();
        // Existing library drag uses the real visible Instances cable.
        s.authoring.nodes.workflows.library_drag=Some("wiggle".into());
        let target=p(660.,80.);
        run(&mut s,&ctx,vec![egui::Event::PointerMoved(target),button(target,true)]);
        run(&mut s,&ctx,vec![button(target,false)]);
        assert_eq!(s.session.revision(),before.revision+1);
        assert_eq!(stages(&s),Some(vec!["array-1".into(),"wiggle-1".into(),"turn".into(),"drift".into()]));
        assert_eq!(s.layer().unwrap().modifiers.len(),5);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
        run(&mut s,&ctx,vec![]);
        // Move Drift header onto Input→Array wire, which inserts it earlier
        // in the true native path and updates layout in one transaction.
        let rev=s.session.revision();drag(&mut s,&ctx,p(925.,53.),p(440.,80.));
        assert_eq!(s.session.revision(),rev+1);
        assert_eq!(stages(&s),Some(vec!["drift".into(),"array-1".into(),"turn".into()]));
        assert!(layout_position(s.session.document(),&owner,"modifier:drift").is_some());
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }
}
