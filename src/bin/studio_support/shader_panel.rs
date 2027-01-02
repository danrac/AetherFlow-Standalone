//! Project material browser: edit the native authored surface, never a copied shader.
use super::*;
use aetherflow_headless::{lighting, text3d::materials, workflows as wf};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Entry {
    Text(String),
    Graph(String, String),
    Layer(String),
    InheritedText(String, usize),
}
#[derive(Clone, Debug)]
struct Row {
    key: Entry,
    name: String,
    detail: String,
    usage: Vec<String>,
}
fn canonical_entry(doc:&Document,book:&wf::Book,key:Entry)->Entry{
    if let Entry::Text(id)=&key{
        if let Some(link)=materials::get(doc,id).and_then(|m|m.graph){
            if book.workflows.iter().any(|w|w.id==link.workflow&&w.nodes.iter().any(|n|n.id==link.node&&n.material.is_some()&&matches!(n.kind.as_str(),"material"|"mesh_material"))){
                return Entry::Graph(link.workflow,link.node);
            }
        }
    }
    key
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct LinkedGraph {
    pub(super) workflow:String,
    pub(super) name:String,
    roles:Vec<String>,
    nodes:Vec<String>,
    pub(super) modeling:bool,
}
impl LinkedGraph{
    /// All exact assigned shader node IDs; a single graph may drive several faces.
    pub(super) fn node_ids(&self)->&[String]{&self.nodes}
    pub(super) fn target_node(&self)->Option<&str>{
        // A shared workflow can drive multiple face shaders; do not silently
        // pick one of them. One Open Graph action still opens the true graph.
        (!self.modeling&&self.nodes.len()==1).then(||self.nodes[0].as_str())
    }
}
pub(super) fn layer_graph_links(doc:&Document,book:&wf::Book,layer:&Layer)->Vec<LinkedGraph>{
    if !layer.scene_3d&&layer.extrusion.is_none(){return vec![];}
    let mut out:Vec<LinkedGraph>=vec![];
    let mut add=|workflow:&wf::Workflow,role:String,node:Option<&str>,modeling:bool|{
        let index=out.iter().position(|v|v.workflow==workflow.id).unwrap_or_else(||{
            out.push(LinkedGraph{workflow:workflow.id.clone(),name:workflow.name.clone(),roles:vec![],nodes:vec![],modeling:false});out.len()-1
        });
        let row=&mut out[index];row.modeling|=modeling;
        if !row.roles.contains(&role){row.roles.push(role);}
        if let Some(node)=node{if !row.nodes.iter().any(|id|id==node){row.nodes.push(node.into());}}
    };
    if let Some(workflow)=layer.source.as_deref().and_then(|id|aetherflow_headless::modeling_nodes::source_workflow(doc,id)).and_then(|id|book.workflows.iter().find(|w|w.id==id)){
        add(workflow,"Modeling".into(),None,true);
    }
    let mut shader=|material:&str,role:&str|{
        let Some(m)=materials::get(doc,material)else{return};
        let Some(graph)=m.graph else{return};
        let Some(workflow)=book.workflows.iter().find(|w|w.id==graph.workflow)else{return};
        let Some(node)=workflow.nodes.iter().find(|n|n.id==graph.node&&n.material.is_some()&&matches!(n.kind.as_str(),"material"|"mesh_material"))else{return};
        let ports=wf::inputs(node).into_iter().zip(&node.inputs).filter_map(|(port,link)|{
            (link.is_some()&&matches!(port,"Image"|"Normal"|"Roughness"|"Metallic"|"Occlusion"|"Height"|"Material")).then_some(port)
        }).collect::<Vec<_>>();
        let assignment=if m.name==node.name{m.name}else{format!("{} / {}",m.name,node.name)};
        let role=if ports.is_empty(){format!("{role} · {assignment}")}else{format!("{role} · {assignment} ({})",ports.join(", "))};
        add(workflow,role,Some(&node.id),false);
    };
    if let Some(material)=layer.material.as_deref(){shader(material,"Shared shader");}
    if let Some(extrusion)=&layer.extrusion{
        for (region,material) in ["Front","Back","Sides","Bevel"].into_iter().zip(&extrusion.materials){
            if let Some(material)=material.as_deref(){shader(material,region);}
        }
    }
    out
}
fn reveal_request_id(session:u64)->egui::Id{egui::Id::new(("reveal-assigned-shader",session))}
fn rows(doc: &Document, book: &wf::Book) -> Vec<Row> {
    let mut named = materials::list(doc);
    named.entry(materials::DEFAULT_ID.into()).or_insert_with(materials::default_material);
    let mut result = Vec::new();
    let text_usage = |id: &str| {
        let mut usage = Vec::new();
        for c in &doc.compositions {
            for l in &c.layers {
                if l.material.as_deref() == Some(id) { usage.push(format!("{} / {}",c.name,l.name)); }
                if let Some(e) = &l.extrusion {
                    for (i, assigned) in e.materials.iter().enumerate() {
                        if assigned.as_deref() == Some(id) {
                            usage.push(format!(
                                "{} / {} · {}",
                                c.name,
                                l.name,
                                ["Front", "Back", "Sides", "Bevel"][i]
                            ));
                        }
                    }
                }
            }
        }
        usage
    };
    for (id, m) in &named {
        if canonical_entry(doc,book,Entry::Text(id.clone()))!=Entry::Text(id.clone()){continue;}
        result.push(Row {
            key: Entry::Text(id.clone()),
            name: m.name.clone(),
            detail: if m.graph.is_some() {
                "Shared · linked shader"
            } else {
                "Shared project material"
            }
            .into(),
            usage: text_usage(id),
        });
    }
    for w in &book.workflows {
        for n in &w.nodes {
            if !matches!(n.kind.as_str(), "material" | "mesh_material") || n.material.is_none() {
                continue;
            }
            let mut usage = Vec::new();
            for (id, m) in &named {
                if m.graph
                    .as_ref()
                    .is_some_and(|g| g.workflow == w.id && g.node == n.id)
                {
                    usage.extend(text_usage(id));
                }
            }
            for consumer in &w.nodes {
                if consumer
                    .inputs
                    .iter()
                    .flatten()
                    .any(|link| link.node == n.id)
                {
                    usage.push(format!("{} / {}", w.name, consumer.name));
                    // Include the faces of a Mesh Material that receives this shared Material.
                    if consumer.kind == "mesh_material"
                        && consumer
                            .inputs
                            .get(6)
                            .and_then(Option::as_ref)
                            .is_some_and(|l| l.node == n.id)
                    {
                        for (id, m) in &named {
                            if m.graph
                                .as_ref()
                                .is_some_and(|g| g.workflow == w.id && g.node == consumer.id)
                            {
                                usage.extend(text_usage(id));
                            }
                        }
                    }
                }
            }
            usage.sort();
            usage.dedup();
            result.push(Row {
                key: Entry::Graph(w.id.clone(), n.id.clone()),
                name: n.name.clone(),
                detail: format!(
                    "{} · {}",
                    w.name,
                    if n.kind == "material" {
                        "Shared Material"
                    } else {
                        "Mesh Material"
                    }
                ),
                usage,
            });
        }
    }
    // Ordinary authored surfaces are editable in the active composition. Text
    // region shaders above remain project-scoped and list every composition.
    for l in &doc.composition().layers {
        if l.material.is_none() && lighting::surface(doc, &l.id).is_some() {
            result.push(Row {
                key: Entry::Layer(l.id.clone()),
                name: l.name.clone(),
                detail: "Layer shader · active composition".into(),
                usage: vec![format!("{} / {}", doc.composition().name, l.name)],
            });
        }
    }
    result
}

#[derive(Clone, Debug, PartialEq)]
enum Edit {
    Text(materials::Material),
    Graph {
        name:String,
        surface: lighting::Surface,
        inputs: Vec<Option<wf::Link>>,
    },
    Layer(lighting::Surface),
}
#[derive(Clone)]
struct Draft {
    key: Entry,
    session: u64,
    revision: u64,
    original: Edit,
    value: Edit,
}

fn load_edit(doc: &Document, book: &wf::Book, key: &Entry) -> Option<Edit> {
    match key {
        Entry::Text(id) => if id == materials::DEFAULT_ID { Some(Edit::Text(materials::default_material())) } else { materials::list(doc).remove(id).map(Edit::Text) },
        Entry::Graph(w, n) => book
            .workflows
            .iter()
            .find(|x| &x.id == w)?
            .nodes
            .iter()
            .find(|x| &x.id == n)
            .and_then(|node| {
                Some(Edit::Graph {
                    name:node.name.clone(),
                    surface: node.material.clone()?,
                    inputs: node.inputs.clone(),
                })
            }),
        Entry::Layer(id) => lighting::surface(doc, id).map(Edit::Layer),
        Entry::InheritedText(..) => None,
    }
}

/// Produce only the intended native edit against a fresh validated document.
fn command(doc: &Document, key: &Entry, value: &Edit) -> Result<Command, String> {
    match (key, value) {
        (Entry::Text(id), Edit::Text(value)) => {
            materials::set(doc, id, Some(value.clone())).map_err(|e| e.to_string())?;
            Ok(Command::TextMaterial {
                id: id.clone(),
                value: Some(value.clone()),
            })
        }
        (Entry::Graph(w, n), Edit::Graph { name,surface, inputs }) => {
            let mut book = wf::read(doc)?;
            let workflow = book
                .workflows
                .iter_mut()
                .find(|x| &x.id == w)
                .ok_or("Missing shader workflow")?;
            let node = workflow
                .nodes
                .iter_mut()
                .find(|x| &x.id == n && x.material.is_some())
                .ok_or("Missing shader node")?;
            if inputs.len() != node.inputs.len() {
                return Err("Shader inputs changed; reopen the editor".into());
            }
            if name.trim().is_empty()||name.len()>256{return Err("Material name must contain 1–256 characters".into());}
            node.name=name.clone();
            node.material = Some(surface.clone());
            node.inputs = inputs.clone();
            let mut next = doc.clone();
            // Preserve the same graph and all its consumers. Native store refreshes timeline bridges.
            wf::store(&mut next, &book)?;
            next.validate().map_err(|e| e.to_string())?;
            Ok(Command::ReplaceDocument { document: next })
        }
        (Entry::Layer(id), Edit::Layer(surface)) => {
            let light = lighting::light(doc);
            let mut next = doc.clone();
            lighting::set(&mut next, id, surface.clone(), light.clone())
                .map_err(|e| e.to_string())?;
            Ok(Command::Material {
                layer: id.clone(),
                surface: surface.clone(),
                light,
            })
        }
        _ => Err("Shader selection changed".into()),
    }
}

/// Shared UV transform controls; these edit authored texture sampling, never
/// the layer's position, scale or rotation.
pub(super) fn texture_transform_fields(ui: &mut egui::Ui, surface: &mut lighting::Surface) {
    use aetherflow_headless::mesh_texture::Address;
    if surface.mapping.triplanar() {
        ui.strong("Texture Projection");
        ui.small("Object space · three planar projections · base and numeric maps");
        for (label,values,limit) in [("Projection Offset",&mut surface.mapping.offset,1024.),("Projection Scale",&mut surface.mapping.scale,64.)] {
            icons::property_row(ui,label,|ui|{
                let width=icons::property_field_width(ui.available_width(),2);
                for (axis,value) in values.iter_mut().enumerate(){
                    ui.add_sized([width,icons::PROPERTY_ROW_HEIGHT],icons::Number::new(value).prefix(["X ","Y "][axis]).range(-limit..=limit).speed(0.01));
                }
            });
        }
        ui.horizontal(|ui| {
            for (axis,label) in [(0,"Repeat X"),(1,"Repeat Y")] {
                let mut repeat=surface.mapping.edge(axis)==Address::Repeat;
                if ui.checkbox(&mut repeat,label).changed(){surface.mapping.set_repeat(axis,repeat);}
            }
        });
        ui.small("Bilinear clamp / repeat. Oriented tangent normal and certified closed geometry Height.");
        if ui.button("Reset Projection Transform").clicked(){
            surface.mapping=Default::default();
            surface.mapping.projection=aetherflow_headless::mesh_texture::Projection::Triplanar;
        }
        return;
    }
    let original = surface.mapping.clone();
    ui.strong("Texture Transform");
    ui.small("Shared UV space · all connected texture maps");
    for (label, values, limit) in [
        ("UV Offset", &mut surface.mapping.offset, 1024.),
        ("UV Scale", &mut surface.mapping.scale, 64.),
    ] {
        icons::property_row(ui, label, |ui| {
            let width = icons::property_field_width(ui.available_width(), 2);
            for (axis, value) in values.iter_mut().enumerate() {
                ui.add_sized(
                    [width, icons::PROPERTY_ROW_HEIGHT],
                    icons::Number::new(value)
                        .prefix(["X ", "Y "][axis])
                        .range(-limit..=limit)
                        .speed(0.01),
                );
            }
        });
    }
    icons::property_row(ui, "UV Rotation", |ui| {
        ui.add(
            icons::Number::new(&mut surface.mapping.rotation_degrees)
                .range(-3600. ..=3600.)
                .suffix("°")
                .speed(0.5),
        );
    });
    // Moving/scaling a previously/default-unmapped material is a new texture
    // placement; reveal the base material outside the placed tile by default.
    // Opening an existing legacy Clamp document alone never changes it.
    if original.is_default() && surface.mapping != original {
        surface.mapping.address = Address::Transparent;
    }
    ui.horizontal(|ui| {
        for (axis, label) in [(0, "Repeat X"), (1, "Repeat Y")] {
            let mut repeat = surface.mapping.edge(axis) == Address::Repeat;
            if ui.checkbox(&mut repeat, label).changed() {
                surface.mapping.set_repeat(axis, repeat);
            }
        }
    });
    icons::property_row(ui, "UV Edges", |ui| {
        let current = surface
            .mapping
            .axis_address
            .is_none()
            .then_some(surface.mapping.address);
        let mut chosen = current;
        egui::ComboBox::from_id_salt("shader-uv-address")
            .selected_text(match current {
                None => "Per-axis",
                Some(Address::Clamp) => "Legacy clamp",
                Some(Address::Repeat) => "Repeat both",
                Some(Address::Mirror) => "Mirror both",
                Some(Address::Transparent) => "Transparent border",
            })
            .show_ui(ui, |ui| {
                for (v, label) in [
                    (Address::Clamp, "Legacy clamp"),
                    (Address::Repeat, "Repeat both"),
                    (Address::Mirror, "Mirror both"),
                    (Address::Transparent, "Transparent border"),
                ] {
                    ui.selectable_value(&mut chosen, Some(v), label);
                }
            });
        if chosen != current {
            if let Some(mode) = chosen {
                surface.mapping.address = mode;
                surface.mapping.axis_address = None;
            }
        }
    });
    ui.small("Non-repeating texture areas reveal the base material when transparent borders are selected.");
    if ui.button("Reset UV Transform").clicked() {
        surface.mapping = Default::default();
    }
}

fn surface_fields(
    ui: &mut egui::Ui,
    surface: &mut lighting::Surface,
    model_locked: bool,
    text_surface: bool,
    assigned_to_text: bool,
    advanced_optics:bool,
) {
    surface_fields_impl(ui,surface,model_locked,text_surface,assigned_to_text,advanced_optics,None);
}
/// Ordinary Node Editor uses the very same native Material surface controls.
pub(super) fn workflow_surface_fields(
    ui:&mut egui::Ui,surface:&mut lighting::Surface,model_locked:bool,advanced_optics:bool,connected_maps:bool
){
    surface_fields_impl(ui,surface,model_locked,false,false,advanced_optics,Some(connected_maps));
}
fn surface_fields_impl(
    ui:&mut egui::Ui,surface:&mut lighting::Surface,model_locked:bool,text_surface:bool,
    assigned_to_text:bool,advanced_optics:bool,workflow_maps:Option<bool>
) {
    let before = surface.clone();
    if !model_locked {
        icons::material_model(ui, surface);
    } else {
        ui.small("Metallic / Roughness");
        for (name, value, range) in [
            ("Metallic", &mut surface.metallic, 0. ..=1.),
            ("IOR", &mut surface.ior, 1. ..=3.),
        ] {
            let response=icons::property_row(ui, name, |ui| {
                ui.add(icons::Number::new(value).range(range).speed(0.01))
            });
            #[cfg(test)]if name=="Metallic"{ui.data_mut(|d|d.insert_temp(egui::Id::new("shaded-thumbnail-metallic-control"),response.rect));}
            let _=response;
        }
        icons::dielectric_reflectivity(ui,surface);
    }
    if surface.model==lighting::Model::Holdout{return;}
    icons::property_row(ui, "Base color", |ui| {
        icons::color_picker(ui, &mut surface.color);
    });
    for (name, value, max) in [
        ("Roughness", &mut surface.roughness, 1.),
        ("Specular", &mut surface.specular, 1.),
        (
            "Emission",
            &mut surface.emission,
            if model_locked || workflow_maps.is_some() { 8. } else { 100. },
        ),
    ] {
        if name == "Specular" && surface.model == lighting::Model::MetallicRoughness {
            continue;
        }
        icons::property_row(ui, name, |ui| {
            let response = ui.add(icons::Number::new(value).range(0. ..=max).speed(0.01));
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::new(("shader-live-field-test",name)), response.rect));
            #[cfg(not(test))]
            let _ = response;
        });
    }
    if !advanced_optics{ui.small("Optical ports below are inactive in Fast Raster. Stored values are preserved.");}
    ui.add_enabled_ui(advanced_optics,|ui|{
    if !assigned_to_text {
        let scatter_editable=surface.enabled&&surface.metallic==0.&&surface.transmission==0.&&surface.emission==0.&&(!surface.mapping.has_transparent_border())&&surface.maps.displacement==0.;
        let response=icons::property_row(ui,"Subsurface",|ui|{
            ui.add_enabled(workflow_maps.is_none()||scatter_editable||surface.subsurface>0.,icons::Number::new(&mut surface.subsurface).range(0. ..=1.).speed(0.01))
                .on_hover_text("Single scattering inside an opaque native primitive. Opaque color, roughness, normal, metallic and occlusion maps support scattering on the dielectric fraction. No active relief, transparency, transmission or emission.")
        });
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("shader-live-field-test","Subsurface")),response.rect));
        let _=response;
        if workflow_maps.is_some()&&!scatter_editable{ui.small("Subsurface needs opaque coverage; metallic map controls dielectric fraction. No active displacement, emission or transmission.");}
        if surface.subsurface>0. {
            for (channel,value) in ["Red path","Green path","Blue path"].into_iter().zip(surface.scatter_radius.iter_mut()){
                let response=icons::property_row(ui,channel,|ui|{
                    ui.add(icons::Number::new(value).range(0.1..=10000.).speed(0.1)).on_hover_text("Mean free path in scene units")
                });
                #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("shader-live-field-test",channel)),response.rect));
                let _=response;
            }
        }
    }
    icons::property_row(ui, "Transmission", |ui| {
        let response=ui.add(icons::Number::new(&mut surface.transmission).range(0. ..=1.).speed(0.01))
            .on_hover_text("0 = opaque, 1 = full light transmission. IOR bends refracted rays; layer Opacity remains compositing alpha.");
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new(("shader-live-field-test","Transmission")),response.rect));
        #[cfg(not(test))]
        let _=response;
    });
    if !assigned_to_text && (surface.transmission_roughness>0. || (surface.transmission>0. && surface.model==lighting::Model::MetallicRoughness && surface.metallic==0.)) {
        icons::property_row(ui,"Rough entry",|ui|{
            let response=ui.add(icons::Number::new(&mut surface.transmission_roughness).range(0. ..=1.).speed(0.01));
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::new(("shader-live-field-test","Rough entry")),response.rect));
            #[cfg(not(test))]
            let _=response;
        });
        ui.small("Rough entry requires traced refraction in each render pass. With tracing off, this glass is opaque. Exit surfaces retain their existing normals.");
    }
    if surface.transmission > 0. {
        ui.small("Transmission does not change layer alpha. Enable the matching Preview / Final render pass. Traced refraction needs a closed native dielectric (metallic 0); other eligible surfaces use background transmission.");
    }
    });
    ui.separator();
    // The graph Inspector keeps its projection toggle immediately before
    // the same texture transform fields; other surfaces retain their layout.
    if workflow_maps.is_none(){texture_transform_fields(ui,surface);}
    // Never normalize a stored legacy material merely by painting the UI.
    // Only normalize an actual edit that requires the mapped PBR surface.
    if !model_locked && *surface != before
        && (!surface.maps.is_empty()
            || text_surface && (surface.texture.is_some()
                || !surface.mapping.is_default()
                || surface.filter != aetherflow_headless::mesh_texture::Filter::default()))
    {
        surface.model = lighting::Model::MetallicRoughness;
    }
}
pub(super) fn local_cavity_fields(ui:&mut egui::Ui,surface:&mut lighting::Surface){
    if !surface.maps.has_occlusion_source() {
        surface.maps.cavity_strength=None;
        return;
    }
    let mut active=surface.maps.cavity_strength.is_some();
    if ui.checkbox(&mut active,"Local Cavity (instead of baked AO)").changed(){
        surface.maps.cavity_strength=active.then_some(1.);
    }
    if let Some(v)=&mut surface.maps.cavity_strength {
        icons::property_row(ui,"Cavity strength",|ui|{ui.add(icons::Number::new(v).range(0. ..=1.).speed(0.01));});
        ui.small("Raw red channel · white open, black recess · no added direct shadows or geometry");
    }
}
fn map_fields(ui: &mut egui::Ui, doc: &Document, surface: &mut lighting::Surface) {
    if surface.model == lighting::Model::MetallicRoughness {
        for role in ["Image", "Normal", "Roughness", "Metallic", "Occlusion"] {
            super::text_geometry_ui::region_map_picker(ui, doc, surface, role);
        }
        local_cavity_fields(ui,surface);
    }
}
/// Material graph Height controls edit the real authored surface, not its
/// map generator or topology. A graph provider may be assigned to different
/// geometry, so retain the renderer's per-owner admission checks.
fn chip_cap_subdivision_fields(ui:&mut egui::Ui,surface:&mut lighting::Surface){
    let mut explicit=surface.maps.chip_cap_subdivisions.is_some();
    if ui.checkbox(&mut explicit,"Chip cap custom tessellation").changed(){surface.maps.chip_cap_subdivisions=explicit.then_some(2);}
    if let Some(n)=&mut surface.maps.chip_cap_subdivisions{icons::property_row(ui,"Chip cap subdivisions",|ui|ui.add(icons::Number::new(n).range(0..=4)));}
    if explicit{ui.small("Certified chip-stone cap only; 4× triangles per level, up to 32,768 per mesh within native scene budgets.");}
}
pub(super) fn material_graph_height_fields(ui:&mut egui::Ui,surface:&mut lighting::Surface,wired:bool){
    use lighting::DisplacementDirection as Direction;
    let connected=wired||surface.maps.has_height_source();
    let projected=surface.mapping.triplanar();
    let residual_closed=connected&&surface.maps.bump.is_some_and(|b|b.active());
    ui.separator();ui.strong("Geometry Displacement");
    ui.small(if wired{"Source: connected Displacement Map"}else if connected{"Source: authored displacement image"}else{"Connect a grayscale image to Displacement Map"});
    let direction=if (projected||residual_closed)&&connected{Direction::ClosedSurfaceNormal}else{surface.maps.displacement_direction};
    icons::property_row(ui,"Direction",|ui|{
        ui.label(match direction{Direction::WorldZ=>"World Z (legacy UV)",Direction::SurfaceNormal=>"Planar normal",Direction::ClosedSurfaceNormal=>"Closed outward normal"});
    });
    icons::property_row(ui,"Displacement Strength (px)",|ui|{
        let response=ui.add(icons::Number::new(&mut surface.maps.displacement).range(-100. ..=100.).speed(if projected{0.005}else{0.01}));
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("workflow-material-displacement-control"),response.rect));
        // Projection is the existing graph direction control. A newly wired
        // neutral Height can resolve to ClosedNormal without modifying the
        // stored node; an explicit amount edit must enroll that actual mode.
        if response.changed()&&(projected||residual_closed)&&connected{surface.maps.displacement_direction=Direction::ClosedSurfaceNormal;}
        response.on_hover_text("Signed actual geometry relief. Neutral gray gives zero displacement; zero amount disables relief.");
    });
    icons::property_row(ui,"Neutral (fixed)",|ui|ui.label("0.5 gray"));
    ui.small(if residual_closed{"True Height + shader Bump on one unmodified native Cube; the shader adds only unresolved map gradients to its actual displaced world-normal basis. Triplanar Bump requires an opaque RGB still Base Color connected; no independent Instance or SSS."}else if projected{"Uses shared Projection Offset / Scale and Repeat. Scalar-base Displacement Map alone supports direct opaque native geometry. Independent Instance requires its existing opaque Base Color path and raw Cube, bounded amount ±1."}else{"UV uses shared Offset / Scale / Rotation. Legacy World Z is not closed-normal relief. Enable Triplanar for certified closed geometry; scalar base can use Displacement Map alone (no other maps)."});
    if projected&&connected{chip_cap_subdivision_fields(ui,surface);}
    if !connected&&surface.maps.displacement!=0.{ui.weak("Displacement Map disconnected: strength retained, inactive.");}
    if surface.subsurface>0.||surface.transmission>0.||surface.emission>0.{ui.weak("Physical Height requires a compatible opaque material: active subsurface, transmission or emission may refuse relief.");}
}

/// Native direct-layer displacement controls. Only a still Height image is
/// admitted to the explicitly certified normal modes; named/shared and text
/// materials retain their existing contract. Never change a stored surface
/// merely by opening the panel.
fn direct_relief_fields(ui:&mut egui::Ui,doc:&Document,layer_id:&str,surface:&mut lighting::Surface) {
    use lighting::DisplacementDirection as Direction;
    let Some(layer)=doc.composition().layers.iter().find(|l|l.id==layer_id)else{return};
    let Some(item)=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id))else{return};
    if item.kind!="mesh"||!layer.scene_3d||layer.material.is_some()||layer.extrusion.is_some(){return}
    if item.primitive.as_ref().is_some_and(|p|p.geometry.is_some())&&lighting::closed_relief_limit(doc,layer).is_none(){return}
    if surface.mapping.triplanar()&&lighting::closed_relief_limit(doc,layer).is_none(){
        ui.small("Triplanar Height requires a certified closed native primitive or Bevel/Rounded Bevel Profile.");
        return;
    }
    ui.separator();ui.strong("Geometry Displacement");
    // Explicit project image picker; no arbitrary paths, no implicit workflow
    // relink. Choosing None clears amount/direction together.
    let prior=surface.maps.height.clone();
    let graph_height=surface.maps.workflow.get("Height").cloned();
    let mut selected=prior.clone();
    let label=prior.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id))
        .map(|a|a.name.as_str()).unwrap_or(if graph_height.is_some(){"Live graph height"}else{"None"});
    let mut choose_none=false;
    icons::property_row(ui,"Height source",|ui|{
        egui::ComboBox::from_id_salt(("direct-height-source",layer_id)).selected_text(label).show_ui(ui,|ui|{
            if ui.selectable_label(prior.is_none()&&graph_height.is_none(),"None").clicked(){selected=None;choose_none=true;}
            for a in doc.assets.iter().filter(|a|a.kind=="image"){
                ui.selectable_value(&mut selected,Some(a.id.clone()),&a.name);
            }
        });
    });
    if selected!=prior||choose_none&&graph_height.is_some(){
        surface.maps.height=selected;
        surface.maps.workflow.remove("Height");
        surface.maps.recipes.remove("Height");
        if surface.maps.height.is_none(){surface.maps.displacement=0.;surface.maps.displacement_direction=Direction::WorldZ;}
        else if surface.mapping.triplanar()||item.primitive.as_ref().is_some_and(|p|p.geometry.is_some()){
            surface.maps.displacement_direction=Direction::ClosedSurfaceNormal;
        }
    }
    if surface.maps.height.is_none(){
        if graph_height.is_some(){ui.small("Height is driven by a live graph. Select an image for certified surface-normal relief.");}
        return
    }
    let closed=lighting::closed_relief_limit(doc,layer);
    let choice=surface.maps.displacement_direction;
    icons::property_row(ui,"Direction",|ui|{
        egui::ComboBox::from_id_salt(("direct-height-direction",layer_id))
            .selected_text(match choice{Direction::WorldZ=>"World Z (legacy)",Direction::SurfaceNormal=>"Planar normal",Direction::ClosedSurfaceNormal=>"Closed outward normal"})
            .show_ui(ui,|ui|{
                if !surface.mapping.triplanar()&&item.primitive.as_ref().is_none_or(|p|p.geometry.is_none()){ui.selectable_value(&mut surface.maps.displacement_direction,Direction::WorldZ,"World Z (legacy)");}
                if closed.is_some(){ui.selectable_value(&mut surface.maps.displacement_direction,Direction::ClosedSurfaceNormal,"Closed outward normal");}
                else if !surface.mapping.triplanar()&&item.primitive.is_none(){ui.selectable_value(&mut surface.maps.displacement_direction,Direction::SurfaceNormal,"Planar normal");}
            });
    });
    let limit=if surface.maps.displacement_direction==Direction::ClosedSurfaceNormal{
        closed.unwrap_or(0.)
    }else{100.};
    // Mode change can invalidate an old huge World-Z amount. Native command
    // must be atomic; clamp only this explicit gesture, never when painting.
    if choice!=surface.maps.displacement_direction{surface.maps.displacement=surface.maps.displacement.clamp(-limit,limit);}
    icons::property_row(ui,"Amount",|ui|{
        ui.add(icons::Number::new(&mut surface.maps.displacement).range(-limit..=limit).speed(if limit<1.{0.002}else{0.01}))
            .on_hover_text("Actual geometric height, not bump shading. Neutral gray is zero relief.");
    });
    if surface.maps.displacement_direction==Direction::ClosedSurfaceNormal{
        ui.small("Watertight closed relief · hard rims pinned, smooth seams welded");
        if lighting::is_chip_height_source(item){chip_cap_subdivision_fields(ui,surface);}
    }
}
fn graph_socket_fields(
    ui: &mut egui::Ui,
    workflow: &wf::Workflow,
    node: &wf::Node,
    inputs: &mut [Option<wf::Link>],
) {
    if !matches!(node.kind.as_str(),"mesh_material"|"material"){return;}
    ui.separator();
    ui.strong("Live map connections");
    for (index, role) in wf::inputs(node).into_iter().enumerate() {
        if !matches!(
            role,
            "Image" | "Normal" | "Roughness" | "Metallic" | "Occlusion" | "Height" | "Material" | lighting::SSS_STRENGTH_ROLE | lighting::SSS_TINT_ROLE | lighting::EMISSION_MASK_ROLE
        ) {
            continue;
        }
        let Some(current) = inputs.get_mut(index) else {
            continue;
        };
        let mut options = Vec::new();
        for source in &workflow.nodes {
            if source.id == node.id {
                continue;
            }
            // Expose typed map sockets or raw image objects from this workflow.
            if role == "Material" {
                if source.kind == "material" {
                    options.push((
                        wf::Link {
                            node: source.id.clone(),
                            port: "Material".into(),
                        },
                        source.name.clone(),
                    ));
                }
                continue;
            }
            let port=wf::shader_image_source_port(source,role);
            if let Some(port) = port {
                options.push((
                    wf::Link {
                        node: source.id.clone(),
                        port: port.into(),
                    },
                    format!("{} · {}", source.name, port),
                ));
            }
        }
        let name = current
            .as_ref()
            .map(|l| {
                format!(
                    "{} · {}",
                    workflow
                        .nodes
                        .iter()
                        .find(|n| n.id == l.node)
                        .map_or(l.node.as_str(), |n| n.name.as_str()),
                    l.port
                )
            })
            .unwrap_or_else(|| "None".into());
        icons::property_row(ui, if role == "Image" { "Albedo" } else { role }, |ui| {
            egui::ComboBox::from_id_salt(("shader-socket", index))
                .selected_text(name)
                .show_ui(ui, |ui| {
                    ui.selectable_value(current, None, "None");
                    for (link, label) in options {
                        ui.selectable_value(current, Some(link), label);
                    }
                });
        });
    }
    ui.small("Existing raw image and named map outputs. Other graph branches remain intact.");
}

/// A standard sphere uses the *native* PBR renderer, never UI-painted shading.
fn preview_surface(
    doc: &Document,
    book: &wf::Book,
    key: &Entry,
) -> Result<lighting::Surface, String> {
    match key {
        Entry::Text(id) if id == materials::DEFAULT_ID => Ok(materials::default_material().surface),
        Entry::Text(id) => materials::list(doc)
            .get(id)
            .ok_or("Missing text material")?
            .resolved(doc)
            .map_err(|e| e.to_string()),
        Entry::Graph(w, n) => {
            let node = book
                .workflows
                .iter()
                .find(|x| &x.id == w)
                .and_then(|x| x.nodes.iter().find(|x| &x.id == n))
                .ok_or("Missing material node")?;
            if matches!(node.kind.as_str(),"mesh_material"|"material") {
                materials::Material {
                    name: node.name.clone(),
                    surface: node.material.clone().ok_or("Missing material")?,
                    graph: Some(materials::GraphSource {
                        workflow: w.clone(),
                        node: n.clone(),
                    }),
                }
                .resolved(doc)
                .map_err(|e| e.to_string())
            } else {
                node.material.clone().ok_or("Missing material".into())
            }
        }
        Entry::Layer(id) => lighting::surface(doc, id).ok_or("Missing material".into()),
        Entry::InheritedText(id, region) => {
            let layer = doc
                .composition()
                .layers
                .iter()
                .find(|l| &l.id == id && l.extrusion.is_some())
                .ok_or("Missing text geometry")?;
            Ok(aetherflow_headless::text3d::surfaces(doc, layer).0[*region].clone())
        }
    }
}

/// Material resolution runs against the original document. The preview renderer
/// then needs only the resolved surface and its reachable source resources,
/// not all of the artist's compositions, lights, text or project history.
fn preview_document(doc: &Document, surface: &lighting::Surface) -> Result<(Document, bool), String> {
    preview_document_for_graph(doc,surface,None)
}
fn preview_document_for_graph(doc: &Document, surface: &lighting::Surface, graph:Option<&materials::GraphSource>) -> Result<(Document, bool), String> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut ids: BTreeSet<String> = surface.texture.iter().chain(surface.maps.ids()).cloned().collect();
    let mut selected: BTreeMap<String,BTreeSet<String>> = BTreeMap::new();
    let book = if surface.maps.workflow.is_empty() && graph.is_none() { None } else { Some(wf::read(doc)?) };
    let mut complex = false;
    if let Some(book) = &book {
        for reference in surface.maps.workflow.values() {
            let (workflow,source,_port)=wf::resolve_image_reference(book,reference)?;
            let id=source.id.as_str();
            let visited=selected.entry(workflow.id.clone()).or_default();
            let mut stack=vec![id.to_owned()];
            while let Some(id)=stack.pop() {
                if !visited.insert(id.clone()) {continue;}
                let n=workflow.nodes.iter().find(|n|n.id==id).ok_or("Missing shader preview upstream node")?;
                // These graph inputs need project-owned comp/layer/3D or text
                // metadata beyond the ordinary image branch. Never flatten,
                // guess or strip that context. Preserve the previous native
                // rendering route when it has room for the scratch comps.
                if n.object_layer.is_some() || n.timeline_inputs.iter().any(Option::is_some)
                    || matches!(n.kind.as_str(),"composition"|"text_input"|"scene"|"mesh_material"|"material"|"agent"|"resource_ref"|"captions"|"caption_style"|"caption_publish") {
                    complex=true;
                }
                if let Some(item)= &n.item {
                    if doc.compositions.iter().any(|c|c.id==*item) {
                        complex=true;
                    } else if let Some(asset)=doc.assets.iter().find(|a|a.id==*item) {
                        if !matches!(asset.kind.as_str(),"image"|"video"|"solid"|"vector") {complex=true;}
                        ids.insert(item.clone());
                    } else {
                        return Err(format!("Shader preview map source {item} is missing; relink its image"));
                    }
                }
                stack.extend(n.inputs.iter().flatten().map(|link|link.node.clone()));
            }
        }
    }
    if let Some(graph)=graph {
        // Keep the actual authored Material root. Its typed image dependencies
        // were collected from the resolved surface, not recreated as a direct map.
        let book=book.as_ref().ok_or("Missing shader preview graph")?;
        let workflow=book.workflows.iter().find(|w|w.id==graph.workflow).ok_or("Missing shader preview workflow")?;
        let root=workflow.nodes.iter().find(|n|n.id==graph.node).ok_or("Missing shader preview material root")?;
        let visited=selected.entry(workflow.id.clone()).or_default();
        let mut stack=vec![root.id.clone()];
        while let Some(id)=stack.pop(){if !visited.insert(id.clone()){continue;}let node=workflow.nodes.iter().find(|n|n.id==id).ok_or("Missing graph input")?;
            if node.id!=root.id && (node.object_layer.is_some() || node.timeline_inputs.iter().any(Option::is_some) || matches!(node.kind.as_str(),"composition"|"text_input"|"scene"|"agent"|"resource_ref")){complex=true;}
            if let Some(item)=&node.item { if doc.compositions.iter().any(|c|c.id==*item){complex=true;}else{ids.insert(item.clone());} }
            stack.extend(node.inputs.iter().flatten().map(|link|link.node.clone()));
        }
    }
    if complex {
        // Compatibility for genuinely composition-backed graph input. The old
        // renderer appended the sphere and at least one workflow branch comp.
        // At the cap, report the exact dependency scope rather than an invalid
        // 33rd comp or a fake thumbnail.
        if doc.compositions.len() >= 31 || doc.assets.len() >= 255 {
            return Err("This composition-backed shader map needs a detached composition dependency preview; the project is at its preview workspace limit. Scene rendering is unchanged.".into());
        }
        return Ok((doc.clone(),true));
    }

    let mut scratch = editor::blank();
    scratch.assets.clear();
    scratch.composition_mut().layers.clear();
    scratch.composition_mut().layer_order.clear();
    scratch.extensions.clear();
    // Preserve versioned feature interpretation for the real graph/material
    // renderer, including texture roles and working precision. The settings
    // below are the only retained project-wide extension values needed here.
    for feature in &doc.required_features {editor::feature(&mut scratch,feature);}
    // Render in the project's actual numeric working precision (no display
    // proof or output-profile transform in a material thumbnail).
    if let Some(value)=doc.extensions.get(aetherflow_headless::precision::EXT) {
        scratch.extensions.insert(aetherflow_headless::precision::EXT.into(),value.clone());
    }
    for id in &ids {
        let item=doc.assets.iter().find(|a|a.id==*id)
            .ok_or_else(||format!("Shader preview map source {id} is missing; relink its image"))?;
        // Storage::open already resolves file-backed relative paths against the
        // owning .afp folder. Clone the actual runtime item, not a reimported
        // texture or a guessed path; no source file or source ID is changed.
        scratch.assets.push(item.clone());
    }
    if let Some(mut source_color)=doc.extensions.get(aetherflow_headless::source_color::EXT).cloned() {
        if let Some(items)=source_color.get_mut("items").and_then(|v|v.as_object_mut()) {
            items.retain(|id,_|ids.contains(id));
            if !items.is_empty() {scratch.extensions.insert(aetherflow_headless::source_color::EXT.into(),source_color);}
        }
    }
    scratch.document_id=editor::unique_layer_id(doc);
    let cid=editor::unique_layer_id(&scratch);
    scratch.composition_mut().id=cid.clone();
    scratch.active_composition=Some(cid);
    if let Some(book)=book {
        let mut branches=wf::Book{version:book.version,workflows:vec![]};
        for mut workflow in book.workflows {
            if let Some(visited)=selected.get(&workflow.id) {
                workflow.nodes.retain(|n|visited.contains(&n.id));
                branches.workflows.push(workflow);
            }
        }
        // Native graph builder appends a temporary output socket. No artist
        // nodes, inactive graph branches or timeline bridges are copied.
        wf::store(&mut scratch,&branches)?;
    }
    scratch.validate().map_err(|e|e.to_string())?;
    Ok((scratch,false))
}

pub(super) fn shader_preview_scene(doc: &Document, mut surface: lighting::Surface, graph:Option<materials::GraphSource>) -> Result<Document, String> {
    use aetherflow_headless::{editor, primitives};
    // A native isolated holdout has transparent output; report it as such
    // rather than inventing a lit sphere or rendering invisible thumbnails.
    if surface.model==lighting::Model::Holdout{return Err("Alpha / Holdout · transparent geometry matte".into());}
    let (mut d,requires_context)=preview_document_for_graph(doc,&surface,graph.as_ref())?;
    // A dependency-only scratch starts with one empty composition; the older
    // comp-backed fallback intentionally retains its original refs and adds
    // a disposable comp only when admitted.
    if !requires_context {
        let c=d.composition_mut();
        c.name="Native Shader Sample".into(); c.width=256; c.height=256;
    } else {
        let mut c=editor::blank().composition().clone();
        c.id=editor::unique_layer_id(&d); c.name="Native Shader Sample".into();
        c.layers.clear();c.layer_order.clear();c.width=256;c.height=256;
        d.active_composition=Some(c.id.clone());d.compositions.push(c);
    }
    editor::feature(&mut d,"composition-instances.v1");
    let closed_height=surface.maps.displacement_direction==lighting::DisplacementDirection::ClosedSurfaceNormal && surface.maps.displacement!=0.;
    // Cube is certified and has a larger safe relief budget than a sphere.
    // Never turn off an authored Height branch or clamp its strength.
    let relief_shape=if closed_height || surface.object_field.is_some_and(|f|f.displacement!=0.){"cube"}else{"sphere"};
    let (mut d, id) = primitives::add(&d, relief_shape).map_err(|e| e.to_string())?;
    if surface.transmission_roughness>0. {
        editor::feature(&mut d,"render-engine-properties.v1");
        d.composition_mut().render_engine.final_render.scene_refraction=true;
    }
    let layer = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    let tr = layer.object_transform.as_mut().unwrap();
    tr.scale = [0.62; 3];
    tr.rotation = [0., 20., 0.];
    // Normals belong to the preview sphere geometry, not the authored mesh.
    surface.smooth = true;
    surface.imported_normals = false;
    let local = if graph.is_some(){lighting::Surface{smooth:!closed_height,..Default::default()}}else{surface.clone()};
    lighting::set(
        &mut d,
        &id,
        local,
        lighting::Light {
            direction: [-0.5, -0.55, 0.8],
            intensity: 1.7,
            ambient: 0.35,
            fill: Some(lighting::Directional {
                direction: [0.6, 0.35, 0.7],
                intensity: 0.65,
                color: [1.; 3],
            }),
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    if let Some(graph)=graph {
        let mid=editor::unique_layer_id(&d);
        let material=materials::Material{name:"Native shader inspection".into(),surface:lighting::Surface::default(),graph:Some(graph)};
        d=materials::set(&d,&mid,Some(material)).map_err(|e|e.to_string())?;
        d=materials::assign(&d,&[id],None,&mid).map_err(|e|e.to_string())?;
    }
    d.validate().map_err(|e| e.to_string())?;
    Ok(d)
}
fn sphere_preview(doc: &Document, surface: lighting::Surface) -> Result<Vec<u8>, String> {
    sphere_preview_with_graph(doc,surface,None,&std::sync::atomic::AtomicBool::new(false))
}
fn sphere_preview_with_graph(doc:&Document,surface:lighting::Surface,graph:Option<materials::GraphSource>,cancel:&std::sync::atomic::AtomicBool)->Result<Vec<u8>,String>{
    use aetherflow_headless::{export,render};
    let cancelled=||cancel.load(std::sync::atomic::Ordering::Acquire);
    if cancelled(){return Err("Shader preview superseded".into());}
    let d=shader_preview_scene(doc,surface,graph)?;
    let frame = render::at_time_gpu_auxiliary_preview_cancelable(
        &d,
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
        &cancelled,
    )
    .map_err(|e| e.to_string())?;
    if cancelled(){return Err("Shader preview superseded".into());}
    let bytes = export::gpu_image_bytes(
        &frame,
        export::ImageFormat::Png8,
        None,
        cancel,
    )
    .map_err(|e| e.to_string())?;
    if cancelled(){return Err("Shader preview superseded".into());}
    let decoded = image::load_from_memory(&bytes)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    if decoded.dimensions() != (256, 256) {
        return Err("Unexpected sphere preview dimensions".into());
    }
    Ok(decoded.into_raw())
}

#[derive(Clone)]
enum PreviewResult {
    Ready(egui::TextureHandle),
    Unavailable(String),
}
struct PreviewJob {
    revision: (u64, u64),
    key: Entry,
    receiver: mpsc::Receiver<Result<Vec<u8>, String>>,
    cancel:std::sync::Arc<std::sync::atomic::AtomicBool>,
}
#[derive(Default)]
pub(super) struct PreviewCache {
    revision: (u64, u64),
    cache: std::collections::HashMap<Entry, PreviewResult>,
    order: std::collections::VecDeque<Entry>,
    job: Option<PreviewJob>,
}
impl PreviewCache {
    pub(super) fn cancel_pending(&mut self){
        // Keep the receiver until the real worker has exited; don't start
        // another shader job while stale native work is still draining.
        if let Some(job)=self.job.as_ref(){job.cancel.store(true,std::sync::atomic::Ordering::Release);}
    }
    fn poll(&mut self, ctx: &egui::Context, revision: (u64, u64)) {
        // Revision covers the effective surface, all image assets and graph
        // node versions (including undo/redo and document replacement).
        if self.revision != revision {
            self.cancel_pending();
            self.revision = revision;
            self.cache.clear();
            self.order.clear();
        }
        let Some(job) = &self.job else { return };
        let result = match job.receiver.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Shader preview worker stopped".into()),
        };
        let job = self.job.take().unwrap();
        if job.revision != revision || job.cancel.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let result = match result {
            Ok(p) => PreviewResult::Ready(ctx.load_texture(
                "Native shader sample",
                egui::ColorImage::from_rgba_unmultiplied([256, 256], &p),
                egui::TextureOptions::LINEAR,
            )),
            Err(e) => PreviewResult::Unavailable(e),
        };
        // Bounded by count; a shared 256px preview serves both list and hero.
        if self.order.len() >= 64 {
            if let Some(old) = self.order.pop_front() {
                self.cache.remove(&old);
            }
        }
        self.order.push_back(job.key.clone());
        self.cache.insert(job.key, result);
    }
    fn request(&mut self, ctx: &egui::Context, doc: &Document, book: &wf::Book, key: &Entry) {
        if self.job.is_some() || self.cache.contains_key(key) {
            return;
        }
        let surface = match preview_surface(doc, book, key) {
            Ok(s) => s,
            Err(e) => {
                if self.order.len() >= 64 {
                    if let Some(old) = self.order.pop_front() {
                        self.cache.remove(&old);
                    }
                }
                self.order.push_back(key.clone());
                self.cache
                    .insert(key.clone(), PreviewResult::Unavailable(e));
                return;
            }
        };
        let graph=match key {Entry::Graph(w,n)=>Some(materials::GraphSource{workflow:w.clone(),node:n.clone()}),Entry::Text(id)=>materials::get(doc,id).and_then(|m|m.graph),Entry::Layer(id)=>doc.compositions.iter().flat_map(|c|&c.layers).find(|l|&l.id==id).and_then(|l|l.material.as_ref()).and_then(|id|materials::get(doc,id)).and_then(|m|m.graph),_=>None};
        let doc = doc.clone();
        let (ctx, revision, key) = (ctx.clone(), self.revision, key.clone());
        let (tx, rx) = mpsc::channel();
        let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_cancel=cancel.clone();
        std::thread::spawn(move || {
            let _ = tx.send(sphere_preview_with_graph(&doc, surface, graph,&worker_cancel));
            ctx.request_repaint();
        });
        self.job = Some(PreviewJob {
            revision,
            key,
            receiver: rx,
            cancel,
        });
    }
    fn image(&self, ui: &mut egui::Ui, key: &Entry, size: f32) {
        let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
        ui.painter()
            .rect_filled(r, 3., egui::Color32::from_gray(30));
        let status = match self.cache.get(key) {
            Some(PreviewResult::Ready(t)) => {
                ui.painter().image(
                    t.id(),
                    r,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    egui::Color32::WHITE,
                );
                return;
            }
            Some(PreviewResult::Unavailable(e)) => {
                ui.interact(
                    r,
                    ui.id().with("shader-preview-unavailable"),
                    egui::Sense::hover(),
                )
                .on_hover_text(e);
                if size < 65. {
                    "N/A"
                } else {
                    "Preview unavailable"
                }
            }
            None => {
                if size < 65. {
                    "…"
                } else {
                    "Rendering preview…"
                }
            }
        };
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            status,
            egui::FontId::proportional(if size < 65. { 10. } else { 12. }),
            egui::Color32::GRAY,
        );
    }
}

/// Width/height are independent: the list can collapse without hiding
/// attributes, and the preview divider never overlaps its controls.
fn shader_rects(
    rect: egui::Rect,
    collapsed: bool,
    fraction: f32,
) -> (egui::Rect, egui::Rect, egui::Rect, egui::Rect) {
    let narrow = rect.width() < 340.;
    let gap = 6.;
    let list = if collapsed {
        0.
    } else if narrow {
        (rect.height() * 0.34).clamp(84., 235.).min((rect.height()-112.).max(55.))
    } else {
        (rect.width() * 0.34).clamp(125., 250.)
    };
    let l = if narrow {
        egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), list))
    } else {
        egui::Rect::from_min_size(rect.min, egui::vec2(list, rect.height()))
    };
    let right = if collapsed {
        rect
    } else if narrow {
        egui::Rect::from_min_max(egui::pos2(rect.left(), l.bottom() + gap), rect.max)
    } else {
        egui::Rect::from_min_max(egui::pos2(l.right() + gap, rect.top()), rect.max)
    };
    let h = (right.height() * fraction).clamp(42., (right.height() - 60.).max(42.));
    let upper = egui::Rect::from_min_size(right.min, egui::vec2(right.width(), h));
    let divider = egui::Rect::from_min_size(
        egui::pos2(right.left(), upper.bottom()),
        egui::vec2(right.width(), gap),
    );
    let lower = egui::Rect::from_min_max(
        egui::pos2(right.left(), divider.bottom()),
        right.max.max(egui::pos2(right.left(), divider.bottom())),
    );
    (l, upper, divider, lower)
}

fn new_material_identity(doc:&Document)->(String,String) {
    let names=materials::list(doc);
    let i=(1..).find(|i|!names.contains_key(&format!("material-{i}"))).unwrap();
    (format!("material-{i}"),format!("Material {i}"))
}
impl Studio {
    pub(super) fn assign_material_entry(&mut self,key:&Entry,targets:&[String],region:Option<usize>) {
        let snap=self.session.snapshot();
        let doc=&snap.document;
        let mut next=doc.clone();
        editor::feature(&mut next,materials::FEATURE);
        let material = match key {
            Entry::Text(id)=>id.clone(),
            Entry::Layer(layer)=>{
                let Some(mut surface)=lighting::surface(doc,layer) else {return};
                surface.smooth=false;surface.imported_normals=false;
                let (id,_) = new_material_identity(doc);
                let name=doc.composition().layers.iter().find(|l|&l.id==layer).map(|l|l.name.clone()).unwrap_or_else(||"Material".into());
                match materials::set(&next,&id,Some(materials::Material{name,surface,graph:None})){
                    Ok(d)=>next=d,Err(e)=>{self.status=e.to_string();return;}
                }
                id
            }
            Entry::Graph(workflow,node)=>{
                let Ok(book)=wf::read(doc) else{return};
                let Some(n)=book.workflows.iter().find(|w|&w.id==workflow).and_then(|w|w.nodes.iter().find(|n|&n.id==node)) else{return};
                if let Some(id)=materials::graph_bindings(doc,workflow,node).into_iter().next(){id}else{
                    let (id,_)=new_material_identity(doc);
                    let Some(surface)=n.material.clone()else{return};
                    match materials::set(&next,&id,Some(materials::Material{name:n.name.clone(),surface,graph:Some(materials::GraphSource{workflow:workflow.clone(),node:node.clone()})})){
                        Ok(d)=>next=d,Err(e)=>{self.status=e.to_string();return;}
                    }
                    id
                }
            }
            _=>return,
        };
        let mut ids=targets.to_vec();
        if let Entry::Layer(layer)=key {
            if !ids.contains(layer) && doc.composition().layers.iter().any(|l|&l.id==layer && materials::assignable(doc,l) && l.extrusion.is_none()) { ids.push(layer.clone()); }
        }
        match materials::assign(&next,&ids,region,&material) {
            Ok(document)=>self.apply(vec![Command::ReplaceDocument{document}]),
            Err(e)=>self.status=e.to_string(),
        }
    }

    pub(super) fn material_delete_ui(&mut self,ctx:&egui::Context){
        let Some((session,revision,id,opened))=self.material_delete.take()else{return};
        let snap=self.session.snapshot();
        let Some(m)=materials::list(&snap.document).remove(&id)else{return};
        if (snap.session_id,snap.revision)!=(session,revision){self.status="Project changed; please retry material deletion.".into();return;}
        let first=ctx.cumulative_frame_nr()==opened;
        let modal=egui::Modal::new(egui::Id::new("material-delete-confirmation")).show(ctx,|ui|{
            ui.set_width(340.);
            ui.heading("Delete Material?");
            ui.label(format!("Are you sure you want to delete {} from the project? Objects using it will revert to the default material.",m.name));
            if m.graph.is_some(){ui.small("The source shader node remains in the Node Editor; all its shared binding aliases are removed.");}
            // Consume Enter/Escape before widgets. A held Enter from opening
            // cannot authorize a destructive action; Cancel owns initial focus.
            let mut enter=false;let mut escape=false;
            ui.input_mut(|i|i.events.retain(|event|{
                match event{
                    egui::Event::Key{key:egui::Key::Enter,pressed:true,repeat,..}=>{enter|=!*repeat&&!first;false}
                    egui::Event::Key{key:egui::Key::Escape,pressed:true,..}=>{escape=true;false}
                    _=>true
                }
            }));
            ui.horizontal(|ui|{
                let cancel=ui.button("Cancel");
                let delete=ui.button("Delete");
                if first {cancel.request_focus();}
                let cancel=escape||cancel.clicked()||(enter&&cancel.has_focus());
                let confirm=delete.clicked()||(enter&&delete.has_focus());
                (confirm&&!cancel,cancel)
            }).inner
        });
        let (confirm,cancel)=modal.inner;
        if confirm || cancel || modal.should_close() {
            // Keep a closing key's autorepeat inside the modal scope until
            // its physical release, even though the next frame has no dialog.
            for key in [egui::Key::Enter,egui::Key::Escape] {
                if ctx.input(|i|i.key_down(key)) {
                    ctx.data_mut(|d|d.insert_temp(egui::Id::new(("material-modal-held",key)),true));
                }
            }
        }
        if confirm {
            let deleted=if let Some(link)=m.graph.as_ref(){materials::delete_graph_bindings(&snap.document,&link.workflow,&link.node)}else{materials::delete(&snap.document,&id)};
            match deleted {
                Ok(document)=>self.apply(vec![Command::ReplaceDocument{document}]),
                Err(e)=>self.status=e.to_string(),
            }
        } else if !cancel && !modal.should_close(){self.material_delete=Some((session,revision,id,opened));}
    }
}
impl Studio {
    fn shader_jump_to_node(&mut self, workflow: &str, node: &str) {
        if let Err(e)=self.open_linked_workflow(workflow,Some(node)){self.status=e;}
    }
    pub(super) fn selected_layer_graph_links(&mut self,ui:&mut egui::Ui,layer_id:&str){
        let snap=self.session.snapshot();
        let Some(layer)=snap.document.composition().layers.iter().find(|l|l.id==layer_id)else{return};
        let Ok(book)=wf::read(&snap.document)else{return};
        let links=layer_graph_links(&snap.document,&book,layer);
        if links.is_empty(){return;}
        ui.group(|ui|{
            ui.strong("Linked Graphs");
            for link in links{
                ui.push_id(&link.workflow,|ui|{
                    ui.horizontal_wrapped(|ui|{
                        let width=(ui.available_width()-86.).max(20.);
                        ui.add_sized([width,18.],egui::Label::new(&link.name).truncate()).on_hover_text(&link.name);
                        if ui.small_button("Open Graph").on_hover_text("Open the linked authored workflow in Node Editor").clicked(){
                            if let Err(e)=self.open_linked_workflow(&link.workflow,link.target_node()){self.status=e;}
                        }
                    });
                    for role in &link.roles{ui.add(egui::Label::new(egui::RichText::new(role).small()).wrap());}
                });
            }
        });
    }
    fn reveal_shader_entry(&mut self,ctx:&egui::Context,key:&Entry)->Result<(),String>{
        let snap=self.session.snapshot();
        let book=wf::read(&snap.document)?;
        let key=canonical_entry(&snap.document,&book,key.clone());
        if !rows(&snap.document,&book).iter().any(|r|r.key==key){
            return Err("Assigned shader is not present in the material library".into());
        }
        self.shader_open=true;
        self.ux.prefs.hidden_panels.remove("Shaders");
        self.ux.prefs.collapsed_panels.remove("Shaders");
        if self.ux.maximized_panel.as_deref().is_some_and(|name|name!="Shaders"){self.ux.maximized_panel=None;}
        self.ux.selected_panel="Shaders".into();
        ctx.data_mut(|data|data.insert_temp(reveal_request_id(snap.session_id),key));
        ctx.request_repaint();
        Ok(())
    }
    pub(super) fn shader_panel(&mut self, ui: &mut egui::Ui) {
        let snap = self.session.snapshot();
        let doc = &snap.document;
        let book = match wf::read(doc) {
            Ok(book) => book,
            Err(e) => {
                ui.colored_label(egui::Color32::YELLOW, e);
                return;
            }
        };
        let rows = rows(doc, &book);
        ui.heading("Materials");
        if !doc.composition().render_engine.engine.supports(aetherflow_headless::scene_render_settings::Capability::Transmission) {
            ui.small("Fast Raster: Transmission and Subsurface scattering are inactive in this composition. Material graphs and authored values remain preserved for Advanced 3D.");
        }
        if ui.button("+ New Material").clicked() {
            let mut next = doc.clone();
            editor::feature(&mut next,materials::FEATURE);
            let (id,name) = new_material_identity(&next);
            let mut m = materials::default_material();
            m.name = name;
            match materials::set(&next,&id,Some(m)) {
                Ok(document) => { self.apply(vec![Command::ReplaceDocument{document}]);
                    ui.data_mut(|d|d.insert_temp(ui.id().with(("shader-panel-selection",snap.session_id)),Entry::Text(id))); }
                Err(e) => self.status=e.to_string(),
            }
            return;
        }
        if rows.is_empty() {
            ui.label("No authored shaders. Add a face material or a Material node.");
            return;
        }
        let id = ui.id().with(("shader-panel-selection", snap.session_id));
        let search_id = id.with("search");
        let collapsed_id = id.with("collapsed");
        let divider_id = id.with("divider");
        let reveal=ui.ctx().data_mut(|data|{
            let request=data.get_temp::<Entry>(reveal_request_id(snap.session_id));
            data.remove::<Entry>(reveal_request_id(snap.session_id));request
        }).map(|key|canonical_entry(doc,&book,key)).filter(|key|rows.iter().any(|r|&r.key==key));
        if let Some(key)=&reveal{
            ui.data_mut(|data|{
                data.insert_temp(id,key.clone());
                data.insert_temp(search_id,String::new());
                data.insert_temp(collapsed_id,false);
            });
        }
        let mut collapsed = ui
            .data_mut(|d| d.get_temp::<bool>(collapsed_id))
            .unwrap_or(false);
        ui.horizontal(|ui| {
            if ui
                .button(if collapsed {
                    "Show material list"
                } else {
                    "Hide material list"
                })
                .clicked()
            {
                collapsed = !collapsed;
            }
            ui.small("Preview · native shaded sample (closed Height uses certified cube)");
        });
        ui.data_mut(|d| d.insert_temp(collapsed_id, collapsed));
        let mut fraction = ui
            .data_mut(|d| d.get_temp::<f32>(divider_id))
            .unwrap_or(0.44);
        let mut selected = ui
            .data_mut(|d| d.get_temp::<Entry>(id))
            .map(|key|canonical_entry(doc,&book,key))
            .filter(|key| rows.iter().any(|r| &r.key == key))
            .unwrap_or_else(|| rows[0].key.clone());
        let (rect, _) = ui.allocate_exact_size(
            ui.available_size().max(egui::vec2(110., 160.)),
            egui::Sense::hover(),
        );
        let (list, upper, divider, lower) = shader_rects(rect.shrink(5.), collapsed, fraction);
        for section in [list,upper,lower] {
            if section.is_positive() { ui.painter().rect_stroke(section,4.,egui::Stroke::new(1.,ui.visuals().widgets.noninteractive.bg_stroke.color),egui::StrokeKind::Inside); }
        }
        let (list,upper,lower)=(list.shrink(7.),upper.shrink(7.),lower.shrink(7.));
        self.shader_previews
            .poll(ui.ctx(), (snap.session_id, snap.revision));
        self.shader_previews
            .request(ui.ctx(), doc, &book, &selected);
        if !collapsed {
            let mut left = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("shader-library")
                    .max_rect(list),
            );
            left.set_clip_rect(left.clip_rect().intersect(list));
            let mut search = left
                .data_mut(|d| d.get_temp::<String>(search_id))
                .unwrap_or_default();
            left.add(
                egui::TextEdit::singleline(&mut search)
                    .hint_text("Find shader…")
                    .desired_width(list.width()),
            );
            left.data_mut(|d| d.insert_temp(search_id, search.clone()));
            let needle = search.to_lowercase();
            let visible: Vec<_> = rows
                .iter()
                .filter(|r| {
                    needle.is_empty()
                        || r.name.to_lowercase().contains(&needle)
                        || r.detail.to_lowercase().contains(&needle)
                        || r.usage.iter().any(|x| x.to_lowercase().contains(&needle))
                })
                .collect();
            let mut scroll=egui::ScrollArea::vertical().id_salt("shader-list");
            if let Some(index)=reveal.as_ref().and_then(|key|visible.iter().position(|r|&r.key==key)){
                // The list is virtualized; explicitly bring the canonical row
                // into view rather than selecting an invisible filtered row.
                scroll=scroll.vertical_scroll_offset(index as f32*(74.+left.spacing().item_spacing.y));
            }
            scroll.show_rows(&mut left, 74., visible.len(), |ui, range| {
                    for i in range {
                        let row = visible[i];
                        let response = ui.horizontal(|ui| {
                            self.shader_previews.request(ui.ctx(), doc, &book, &row.key);
                            self.shader_previews.image(ui, &row.key, 58.);
                            ui.add(egui::Label::new(&row.name).truncate()).on_hover_text(&row.name);
                        }).response;
                        let row_response = ui.interact(response.rect, id.with(("material-row",&row.key)),egui::Sense::click_and_drag());
                        if selected == row.key || row_response.hovered() {
                            ui.painter().rect_stroke(response.rect.expand(2.),4.,egui::Stroke::new(1.,ui.visuals().selection.stroke.color),egui::StrokeKind::Inside);
                        }
                        if row_response.clicked() { selected=row.key.clone(); }
                        row_response.dnd_set_drag_payload(row.key.clone());
                        let targets: Vec<_> = self.selected_ids().into_iter().filter(|key| doc.composition().layers.iter().any(|l|l.id == *key && materials::assignable(doc,l))).collect();
                        row_response.context_menu(|ui| {
                            if ui.add_enabled(!targets.is_empty(),egui::Button::new("Assign Material (All Faces)")).clicked() {
                                self.assign_material_entry(&row.key,&targets,None); ui.close();
                            }
                            if ui.add_enabled(!targets.is_empty(),egui::Button::new("Remove Material (All Faces)")).clicked() {
                                self.assign_material_entry(&Entry::Text(materials::DEFAULT_ID.into()),&targets,None); ui.close();
                            }
                            let binding=match &row.key {
                                Entry::Text(material) if material!=materials::DEFAULT_ID=>Some(material.clone()),
                                Entry::Graph(w,n)=>materials::graph_bindings(doc,w,n).into_iter().next(),
                                _=>None,
                            };
                            if let Some(material)=binding{
                                let label=if matches!(row.key,Entry::Graph(..)){"Delete Material Binding…"}else{"Delete Material…"};
                                if ui.button(label).clicked(){self.material_delete=Some((snap.session_id,snap.revision,material,ui.ctx().cumulative_frame_nr()));ui.close();}
                            }
                        });
                    }
                });
        }
        {
            let mut hero = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("shader-hero")
                    .max_rect(upper),
            );
            hero.set_clip_rect(hero.clip_rect().intersect(upper));
            hero.vertical_centered(|ui| {
                let size = (upper.width() - 10.).min(upper.height() - 24.).max(24.);
                self.shader_previews.image(ui, &selected, size);
                if let Some(PreviewResult::Unavailable(e)) =
                    self.shader_previews.cache.get(&selected)
                {
                    ui.small(e);
                }
            });
        }
        let response = ui.interact(divider, id.with("splitter"), egui::Sense::drag());
        if response.dragged() {
            fraction =
                (fraction + response.drag_delta().y / rect.height().max(1.)).clamp(0.20, 0.72);
            ui.data_mut(|d| d.insert_temp(divider_id, fraction));
        }
        ui.painter().rect_filled(
            divider,
            0.,
            if response.hovered() {
                egui::Color32::GRAY
            } else {
                egui::Color32::from_gray(48)
            },
        );
        let mut attributes = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("shader-attributes")
                .max_rect(lower),
        );
        attributes.set_clip_rect(attributes.clip_rect().intersect(lower));
        let ui = &mut attributes;
        ui.strong("Material Attributes");
        egui::ScrollArea::vertical()
            .id_salt("shader-attribute-scroll")
            .show(ui, |ui| {
                ui.data_mut(|data| data.insert_temp(id, selected.clone()));
                let Some(row) = rows.iter().find(|r| r.key == selected) else {
                    return;
                };
                self.shader_attributes(ui, &snap, &book, row, id);
            });
    }

    /// Authoritative material attribute editor shared by Shader browser and
    /// object Properties. Both commit native commands, never copied shaders.
    fn shader_attributes(
        &mut self,
        ui: &mut egui::Ui,
        snap: &aetherflow_headless::session::Snapshot,
        book: &wf::Book,
        row: &Row,
        id: egui::Id,
    ) {
        let doc = &snap.document;
        if row.key == Entry::Text(materials::DEFAULT_ID.into()) {
            ui.label("Default Matte");
            ui.small("Protected neutral matte surface; cannot be edited or deleted.");
            return;
        }
        let selected = row.key.clone();
        let draft_id = id.with("draft");
        let Some(original) = load_edit(doc, book, &selected) else {
            return;
        };
        let prior = ui.data_mut(|data| data.get_temp::<Draft>(draft_id));
        let stale = prior.as_ref().is_some_and(|p| {
            p.key == selected && p.revision != snap.revision && p.value != p.original
        });
        let mut draft = prior
            .filter(|p| {
                p.session == snap.session_id && p.revision == snap.revision && p.key == selected
            })
            .unwrap_or(Draft {
                key: selected.clone(),
                session: snap.session_id,
                revision: snap.revision,
                original: original.clone(),
                value: original,
            });
        if stale {
            ui.colored_label(
                egui::Color32::YELLOW,
                "Project changed; unfinished material name refreshed.",
            );
        }
        ui.separator();
        ui.strong(&row.name);
        ui.collapsing(
            format!("Assignments / references ({})", row.usage.len()),
            |ui| {
                if row.usage.is_empty() {
                    ui.small("Not assigned");
                }
                for usage in &row.usage {
                    ui.label(usage);
                }
            },
        );
        ui.small("Material values update live · Cmd+Z to undo");
        let mut jump: Option<(String, String)> = None;
        // Numeric fields already preview continuously during a drag and
        // submit valid typed values on Enter/Tab/focus loss. Text names
        // alone keep a local edit until submitted; an empty intermediate
        // name must never invalidate the authoritative shared material.
        let mut pending_name = None;
        match (&row.key, &mut draft.value) {
            (Entry::Text(material_id), Edit::Text(m)) => {
                icons::property_row(ui, "Name", |ui| {
                    let response = ui.text_edit_singleline(&mut m.name);
                    let active = response.has_focus() || response.lost_focus();
                    let enter = active && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let escape = active && ui.input(|i| i.key_pressed(egui::Key::Escape));
                    let Edit::Text(original) = &draft.original else { unreachable!() };
                    if escape {
                        m.name.clone_from(&original.name);
                        response.surrender_focus();
                    } else if response.has_focus() && !enter {
                        pending_name = Some(m.name.clone());
                        m.name.clone_from(&original.name);
                    } else if m.name.trim().is_empty() {
                        m.name.clone_from(&original.name);
                    }
                });
                if let Some(link) = &m.graph {
                    ui.label(
                        "Live linked material; this face assignment does not duplicate the shader.",
                    );
                    if ui.button("Edit source shader").clicked() {
                        ui.data_mut(|data| {
                            data.insert_temp(
                                id,
                                Entry::Graph(link.workflow.clone(), link.node.clone()),
                            );
                            data.remove::<Draft>(draft_id);
                        });
                        return;
                    }
                    if ui.button("Open in Node Editor").clicked() {
                        jump = Some((link.workflow.clone(), link.node.clone()));
                    }
                    match m.resolved(doc) {
                        Ok(s) if s.model==lighting::Model::Holdout=>{ui.small("Resolved · Alpha / Holdout");}
                        Ok(s) => {
                            ui.small(format!(
                                "Resolved · Roughness {:.2} · Metallic {:.2}",
                                s.roughness, s.metallic
                            ));
                        }
                        Err(e) => {
                            ui.colored_label(egui::Color32::YELLOW, e.to_string());
                        }
                    }
                } else {
                    surface_fields(ui, &mut m.surface, false, true, materials::used_on_text_region(doc,material_id),doc.composition().render_engine.engine.supports(aetherflow_headless::scene_render_settings::Capability::Transmission));
                    if m.surface.model!=lighting::Model::Holdout{map_fields(ui, doc, &mut m.surface);}
                }
            }
            (Entry::Graph(w, n), Edit::Graph { name,surface, inputs }) => {
                icons::property_row(ui,"Name",|ui|{
                    let response=ui.text_edit_singleline(name);let active=response.has_focus()||response.lost_focus();
                    let enter=active&&ui.input(|i|i.key_pressed(egui::Key::Enter));let escape=active&&ui.input(|i|i.key_pressed(egui::Key::Escape));
                    let Edit::Graph{name:original,..}=&draft.original else{unreachable!()};
                    if escape{name.clone_from(original);response.surrender_focus();}
                    else if response.has_focus()&&!enter{pending_name=Some(name.clone());name.clone_from(original);}
                    else if name.trim().is_empty(){name.clone_from(original);}
                });
                let workflow = book.workflows.iter().find(|x| &x.id == w).unwrap();
                let node = workflow.nodes.iter().find(|x| &x.id == n).unwrap();
                ui.horizontal_wrapped(|ui|{
                    ui.add(egui::Label::new(&workflow.name).truncate()).on_hover_text(&workflow.name);
                    if ui.button("Open in Node Editor").clicked() {jump=Some((w.clone(),n.clone()));}
                });
                let shared = if node.kind == "mesh_material" {
                    inputs
                        .get(6)
                        .and_then(Option::as_ref)
                        .map(|l| l.node.clone())
                } else {
                    None
                };
                if let Some(shared) = shared {
                    ui.small("Shader values are driven by a shared Material node.");
                    if ui.button("Edit shared shader").clicked() {
                        ui.data_mut(|data| {
                            data.insert_temp(id, Entry::Graph(w.clone(), shared));
                            data.remove::<Draft>(draft_id);
                        });
                        return;
                    }
                } else {
                    let mut tri=surface.mapping.triplanar();
                    let base_slot=if node.kind=="material"{0}else{1};let height_slot=if node.kind=="material"{5}else{7};
                    let can_project=inputs.get(base_slot).is_some_and(Option::is_some)&&surface.enabled&&surface.model==lighting::Model::MetallicRoughness
                        &&surface.transmission==0.&&surface.emission==0.&&surface.object_field.is_none()
                        &&surface.filter.is_default()&&surface.mapping.rotation_degrees==0.&&!surface.mapping.has_mirror()&&!surface.mapping.has_transparent_border()
                        &&(surface.maps.displacement==0.||surface.maps.displacement_direction==lighting::DisplacementDirection::ClosedSurfaceNormal);
                    if ui.add_enabled(tri||can_project,egui::Checkbox::new(&mut tri,"Triplanar image projection")).changed(){
                        surface.mapping.projection=if tri{aetherflow_headless::mesh_texture::Projection::Triplanar}else{aetherflow_headless::mesh_texture::Projection::Uv};
                        if !tri&&surface.maps.displacement_direction==lighting::DisplacementDirection::ClosedSurfaceNormal{surface.maps.displacement=0.;surface.maps.displacement_direction=lighting::DisplacementDirection::WorldZ;}
                    }
                    if node.kind=="material"{material_graph_height_fields(ui,surface,inputs.get(height_slot).is_some_and(Option::is_some));}
                    else if tri&&inputs.get(height_slot).is_some_and(Option::is_some){
                        ui.small("Height uses native closed outward-normal geometry; assignment is checked per object.");
                        icons::property_row(ui,"Geometry displacement",|ui|{
                            let r=ui.add(icons::Number::new(&mut surface.maps.displacement).range(-1. ..=1.).speed(0.005));
                            if r.changed(){surface.maps.displacement_direction=lighting::DisplacementDirection::ClosedSurfaceNormal;}
                        });
                    }
                    surface_fields(ui, surface, node.kind!="material"||inputs.iter().any(Option::is_some), false, false,doc.composition().render_engine.engine.supports(aetherflow_headless::scene_render_settings::Capability::Transmission));
                }
                graph_socket_fields(ui, workflow, node, inputs);
            }
            (Entry::Layer(_), Edit::Layer(surface)) => {
                ui.checkbox(&mut surface.enabled, "Use authored shader");
                let mut tri=surface.mapping.triplanar();
                let mesh=if let Entry::Layer(id)=&row.key {
                    doc.composition().layers.iter().find(|l|&l.id==id)
                        .and_then(|l|l.source.as_ref()).is_some_and(|id|doc.assets.iter().any(|a|&a.id==id&&a.kind=="mesh"))
                }else{false};
                let supported=mesh&&surface.enabled&&surface.model==lighting::Model::MetallicRoughness
                    &&surface.texture.is_some()&&surface.object_field.is_none()&&surface.transmission==0.
                    &&surface.subsurface==0.&&surface.emission==0.
                    &&((!surface.maps.has_height_source()&&surface.maps.displacement==0.)
                        ||(surface.maps.height.is_some()&&surface.maps.displacement_direction==lighting::DisplacementDirection::ClosedSurfaceNormal))
                    &&surface.maps.workflow.is_empty()&&surface.maps.recipes.is_empty()&&surface.filter.is_default()
                    &&surface.mapping.rotation_degrees==0.&&!surface.mapping.has_mirror()&&!surface.mapping.has_transparent_border();
                if ui.add_enabled(tri||supported,egui::Checkbox::new(&mut tri,"Triplanar image projection")).changed(){
                    surface.mapping.projection=if tri{aetherflow_headless::mesh_texture::Projection::Triplanar}else{aetherflow_headless::mesh_texture::Projection::Uv};
                }

                ui.add_enabled_ui(surface.enabled, |ui| {
                    surface_fields(ui, surface, false, false, false,doc.composition().render_engine.engine.supports(aetherflow_headless::scene_render_settings::Capability::Transmission));
                });
                if surface.mapping.triplanar(){
                    let old=surface.maps.normal.clone();let mut selected=old.clone();
                    let name=old.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).map(|a|a.name.as_str()).unwrap_or("None");
                    icons::property_row(ui,"Projected normal",|ui|{
                        egui::ComboBox::from_id_salt("direct-triplanar-normal-map").selected_text(name).show_ui(ui,|ui|{
                            ui.selectable_value(&mut selected,None,"None");
                            for item in doc.assets.iter().filter(|a|a.kind=="image"){ui.selectable_value(&mut selected,Some(item.id.clone()),&item.name);}
                        });
                    });
                    if selected!=old{surface.maps.normal=selected;surface.maps.workflow.remove("Normal");surface.maps.recipes.remove("Normal");}
                }
                if let Entry::Layer(layer) = &row.key {
                    let mesh = surface.model!=lighting::Model::Holdout && doc
                        .composition()
                        .layers
                        .iter()
                        .find(|l| &l.id == layer)
                        .and_then(|l| l.source.as_ref())
                        .is_some_and(|id| {
                            doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh")
                        });
                    if mesh {
                        let field_eligible=surface.enabled&&surface.model==lighting::Model::MetallicRoughness
                            &&surface.texture.is_none()&&surface.maps.is_empty()&&surface.transmission==0.
                            &&surface.subsurface==0.&&surface.emission==0.
                            &&surface.mapping.is_default()&&surface.filter.is_default()
                            &&doc.composition().layers.iter().find(|l|&l.id==layer).is_some_and(|l|
                                l.scene_3d&&l.extrusion.is_none()&&l.material.is_none()&&l.opacity>=1.
                                &&l.effects.iter().all(|e|!e.enabled)&&l.masks.is_empty()&&l.matte.is_none()
                                &&l.tracks.iter().all(|t|t.property!="opacity")
                                &&l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).is_some_and(|a|
                                    a.kind=="mesh"));
                        let mut active=surface.object_field.is_some();
                        if ui.add_enabled(field_eligible||active,egui::Checkbox::new(&mut active,"Object-space field (3D)")).changed(){
                            surface.object_field=active.then(Default::default);
                        }
                        if let Some(field)=&mut surface.object_field {
                            ui.small("Shared 3D scalar drives color, roughness, bump and optional native relief.");
                            icons::property_row(ui,"Seed",|ui|{ui.add(icons::Number::new(&mut field.seed).range(0..=65534).speed(1.));});
                            for (name,value,range) in [("Frequency",&mut field.frequency,0.125..=64.),("Color contrast",&mut field.color_contrast,0. ..=1.),("Roughness contrast",&mut field.roughness_contrast,0. ..=1.),("Bump (px)",&mut field.bump,-20. ..=20.)]{
                                icons::property_row(ui,name,|ui|{ui.add(icons::Number::new(value).range(range).speed(0.01));});
                            }
                            let relief_limit=doc.composition().layers.iter().find(|l|&l.id==layer).filter(|l|l.spatial_coordinates&&l.modifiers.is_empty())
                                .and_then(|l|lighting::closed_relief_limit(doc,l).map(|limit|limit*l.size[0].min(l.size[1])*0.32)).map(|v|v.min(100.));
                            if let Some(limit)=relief_limit {
                                icons::property_row(ui,"Displacement (px)",|ui|{ui.add(icons::Number::new(&mut field.displacement).range(-limit..=limit).speed(0.05));});
                                ui.small("Actual welded geometry; amplitude peak-to-peak. Hard edges taper to preserve the closed surface.");
                            }else{ui.small("Geometry displacement requires a certified native cube, sphere, cylinder or static convex Bevel Profile.");}
                        } else if surface.model == lighting::Model::MetallicRoughness {
                            map_fields(ui, doc, surface);
                            direct_relief_fields(ui,doc,layer,surface);
                        } else {
                            super::text_geometry_ui::region_map_picker(ui, doc, surface, "Image");
                        }
                    }
                }
                ui.small("Additional lighting and surface controls remain in Properties.");
                if let Entry::Layer(layer) = &row.key {
                    if ui.button("Select layer").clicked() {
                        self.select_layer(layer);
                    }
                }
            }
            _ => (),
        }
        if let Some((workflow, node)) = jump {
            self.shader_jump_to_node(&workflow, &node);
        }
        // Apply only a real validated difference. The same grouped Session
        // transaction used by ordinary inspector values preserves exactly
        // one Undo for a continuous primary-pointer gesture (including the
        // color-picker popup). Each changed value advances the project
        // revision, invalidating the composition and material preview.
        if draft.value != draft.original {
            if self.flush_fields()
                && self.session.session_id() == draft.session
                && self.session.revision() == draft.revision
            {
                match command(self.session.document(), &draft.key, &draft.value) {
                    Ok(cmd) => {
                        self.apply(vec![cmd]);
                        if self.session.revision() != draft.revision {
                            ui.ctx().request_repaint();
                        }
                    }
                    Err(e) => {
                        self.status = e.clone();
                        ui.colored_label(egui::Color32::YELLOW, e);
                    }
                }
            } else {
                self.status = "Material changed elsewhere; current shader refreshed.".into();
                pending_name = None;
            }
        }
        // Rebase only an unfinished name on the actual post-edit document.
        // Never retain a stale parameter draft that could overwrite Undo,
        // a sibling panel's edit, graph changes, or a replacement project.
        if let Some(name) = pending_name {
            let current = self.session.snapshot();
            if let Ok(book) = wf::read(&current.document) {
                if let Some(original)=load_edit(&current.document,&book,&selected){
                    let mut value=original.clone();
                    match &mut value{Edit::Text(m)=>m.name=name,Edit::Graph{name:n,..}=>*n=name,Edit::Layer(_)=>return}
                    ui.data_mut(|d|d.insert_temp(draft_id,Draft{key:selected,session:current.session_id,revision:current.revision,original,value}));
                    return;
                }
            }
        }
        ui.data_mut(|d| d.remove::<Draft>(draft_id));
    }

    pub(super) fn properties_material(&mut self, ui: &mut egui::Ui, layer_id: &str) {
        let snap = self.session.snapshot();
        let doc = &snap.document;
        let Some(layer) = doc.composition().layers.iter().find(|l| l.id == layer_id) else {
            return;
        };
        let existing = lighting::surface(doc, layer_id);
        if layer.extrusion.is_none() && existing.is_none() {
            return;
        }
        let card_scope=self.properties_layer_scope(layer_id);
        // Same Properties card as Transform: bounded header, collapsed by
        // default, scoped to the actual layer and remembered only in session.
        // Do not read shader graph rows or request a preview until opened.
        let scope = ui.id().with(("assigned-shader", snap.session_id, layer_id));
        super::properties_layout::section(ui,&card_scope,super::properties_layout::Section::AssignedMaterial,"Assigned Material",true,|ui|{
            let book=match wf::read(doc){Ok(book)=>book,Err(e)=>{ui.label(e);return;}};
            let rows=rows(doc,&book);
            let assigned=if let Some(extrusion)=&layer.extrusion{
                let region_id=scope.with("region");
                let mut region=ui.data_mut(|d|d.get_temp::<usize>(region_id)).unwrap_or(0).min(3);
                let names=materials::list(doc);
                let labels=["Front","Back","Sides","Bevel"].into_iter().enumerate().map(|(i,label)|{
                    let name=extrusion.materials[i].as_ref().and_then(|id|{
                        let key=canonical_entry(doc,&book,Entry::Text(id.clone()));
                        rows.iter().find(|r|r.key==key).map(|r|r.name.as_str()).or_else(||names.get(id).map(|m|m.name.as_str()))
                    }).unwrap_or("Inherited");
                    format!("{label} — {name}")
                }).collect::<Vec<_>>();
                icons::property_row(ui,"Text region",|ui|{
                    egui::ComboBox::from_id_salt("shader-region").selected_text(&labels[region]).show_ui(ui,|ui|{
                        for (i,label) in labels.iter().enumerate(){
                            ui.selectable_value(&mut region,i,label);
                        }
                    });
                });
                ui.data_mut(|d|d.insert_temp(region_id,region));
                match &extrusion.materials[region]{
                    Some(id)=>Entry::Text(id.clone()),
                    None if region<2&&existing.as_ref().is_some_and(|s|s.enabled)=>Entry::Layer(layer_id.into()),
                    None=>Entry::InheritedText(layer_id.into(),region),
                }
            }else if let Some(id)=&layer.material { Entry::Text(id.clone()) }else{Entry::Layer(layer_id.into())};
            let assigned=canonical_entry(doc,&book,assigned);
            let region=layer.extrusion.as_ref().map(|_|ui.data_mut(|d|d.get_temp::<usize>(scope.with("region"))).unwrap_or(0).min(3));
            if materials::assignable(doc,layer) {
                egui::ComboBox::from_id_salt(scope.with("assign")).selected_text("Assign Material…").show_ui(ui,|ui|{
                    for row in rows.iter().filter(|r|matches!(r.key,Entry::Text(_)|Entry::Graph(..))) {
                        if ui.selectable_label(row.key==assigned,&row.name).clicked() {
                            self.assign_material_entry(&row.key,&[layer_id.into()],region);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui|{
                    if ui.button("Remove Material").clicked() {self.assign_material_entry(&Entry::Text(materials::DEFAULT_ID.into()),&[layer_id.into()],region);}
                    let revealable=rows.iter().any(|row|row.key==assigned);
                    if ui.add_enabled(revealable,egui::Button::new("Reveal in Shader Panel")).on_hover_text("Select the actual assigned material in the existing shader library").clicked(){
                        if let Err(e)=self.reveal_shader_entry(ui.ctx(),&assigned){self.status=e;}
                    }
                    let graph=if let Entry::Graph(workflow,node)=&assigned{Some((workflow,node))}else{None};
                    if ui.add_enabled(graph.is_some(),egui::Button::new("Reveal in Node Editor")).on_hover_text(if graph.is_some(){"Open the exact assigned shader workflow and its Material node"}else{"This assigned material has no authored node graph"}).clicked(){
                        if let Some((workflow,node))=graph{if let Err(e)=self.open_linked_workflow(workflow,Some(node)){self.status=e;}}
                    }
                });
            }
            let row=rows.iter().find(|r|r.key==assigned);
            if let Some(row)=row {ui.strong(&row.name);} else {ui.strong("Inherited text surface");}
            if let Some(master)=layer.material.as_deref(){
                use aetherflow_headless::material_instance_variation as variation;
                if let Ok((current,controls))=variation::controls(doc,layer_id,master){
                    ui.collapsing("Material Instance",|ui|{
                        ui.small("Overrides this object only. Master shader and preview stay unchanged.");
                        let draft_id=scope.with("native-material-instance-draft");
                        let mut draft=ui.data(|d|d.get_temp::<(u64,variation::Variation)>(draft_id)).filter(|(rev,v)|*rev==snap.revision&&v.master==master).map(|(_,v)|v).unwrap_or_else(||current.clone());
                        let mut scale_enabled=draft.projection_scale.is_some();
                        if ui.checkbox(&mut scale_enabled,"Override projection scale").changed(){draft.projection_scale=scale_enabled.then(||existing.as_ref().map_or([1.;2],|s|s.mapping.scale));}
                        if let Some(scale)=draft.projection_scale.as_mut(){for (axis,name) in ["Scale X","Scale Y"].into_iter().enumerate(){icons::property_row(ui,name,|ui|{ui.add(egui::DragValue::new(&mut scale[axis]).range(-64.0..=64.0).speed(0.02));});}}
                        for control in &controls{
                            ui.push_id((&control.node,&control.parameter),|ui|{
                                let mut value=draft.parameters.get(&control.node).and_then(|p|p.get(&control.parameter)).copied().unwrap_or(control.value);
                                let mut active=draft.parameters.get(&control.node).is_some_and(|p|p.contains_key(&control.parameter));
                                ui.horizontal(|ui|{
                                    ui.checkbox(&mut active,format!("{} · {}",control.node_name,control.parameter));
                                    if active{ui.add(egui::DragValue::new(&mut value).range(control.minimum..=control.maximum).speed(if control.integer{1.}else{0.01}));}
                                });
                                if active{if control.integer{value=value.round();}draft.parameters.entry(control.node.clone()).or_default().insert(control.parameter.clone(),value);}
                                else if let Some(p)=draft.parameters.get_mut(&control.node){p.remove(&control.parameter);}
                            });
                        }
                        draft.parameters.retain(|_,p|!p.is_empty());
                        ui.horizontal(|ui|{
                            if ui.add_enabled(draft!=current,egui::Button::new("Apply variation")).clicked(){
                                let value=if draft.projection_scale.is_some()||!draft.parameters.is_empty(){Some(draft.clone())}else{None};
                                self.apply(vec![Command::MaterialInstanceVariation{layer:layer_id.into(),value}]);
                            }
                            if ui.add_enabled(current.projection_scale.is_some()||!current.parameters.is_empty(),egui::Button::new("Reset to master")).clicked(){
                                self.apply(vec![Command::MaterialInstanceVariation{layer:layer_id.into(),value:None}]);
                            }
                        });
                        ui.data_mut(|d|d.insert_temp(draft_id,(snap.revision,draft)));
                    });
                }
            }
            self.shader_previews.poll(ui.ctx(),(snap.session_id,snap.revision));
            self.shader_previews.request(ui.ctx(),doc,&book,&assigned);
            ui.vertical_centered(|ui|{
                let size=(ui.available_width()-12.).clamp(64.,160.);
                self.shader_previews.image(ui,&assigned,size);
                if let Some(PreviewResult::Unavailable(e))=self.shader_previews.cache.get(&assigned){ui.small(e);}
            });
            ui.separator();
            ui.strong("Material Attributes");
            let Some(row)=row else {
                ui.small("This region inherits the native text surface. Choose or create a shared material in Text Geometry → Face materials to edit independently.");
                return;
            };
            let mut targets=vec![row.key.clone()];
            if let Entry::Graph(workflow,node)=&assigned{
                if let Some(node)=book.workflows.iter().find(|w|&w.id==workflow).and_then(|w|w.nodes.iter().find(|n|&n.id==node)){
                    if node.kind=="mesh_material"{
                        if let Some(shared)=node.inputs.get(6).and_then(Option::as_ref){targets.push(Entry::Graph(workflow.clone(),shared.node.clone()));}
                    }
                }
            }
            targets.retain(|target|rows.iter().any(|r|&r.key==target));
            let edit_id=scope.with(("edit",assigned.clone()));
            let mut edit=ui.data_mut(|d|d.get_temp::<Entry>(edit_id)).filter(|e|targets.contains(e)).unwrap_or_else(||targets.last().unwrap().clone());
            if targets.len()>1{
                let label=|key:&Entry| rows.iter().find(|r|&r.key==key).map(|r|format!("{} · {}",r.name,r.detail)).unwrap_or_default();
                icons::property_row(ui,"Edit source",|ui|{
                    egui::ComboBox::from_id_salt("assigned-shader-source").selected_text(label(&edit)).show_ui(ui,|ui|{
                        for target in &targets{ui.selectable_value(&mut edit,target.clone(),label(target));}
                    });
                });
                ui.small("Preview shows the assigned surface including its linked maps; edits affect this actual shared shader.");
            }
            ui.data_mut(|d|d.insert_temp(edit_id,edit.clone()));
            if let Some(row)=rows.iter().find(|r|r.key==edit){self.shader_attributes(ui,&snap,&book,row,edit_id);}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aetherflow_headless::{document::ProjectItem, editor, text, text3d};

    fn fixture() -> (Document, String, String, String) {
        let mut doc = editor::blank();
        doc.assets.push(ProjectItem {
            id: "test-shader-text".into(),
            name: "O".into(),
            kind: "text".into(),
            size: [100., 100.],
            color_linear: [1.; 4],
            path: Some(format!(
                "{}/examples/text3d/counter.svg",
                env!("CARGO_MANIFEST_DIR")
            )),
            primitive: None,
            path_geometry: None,
            shape: None,
            duration: None,
        });
        for feature in ["project-items.v1", "media-sources.v1", "live-text.v1"] {
            editor::feature(&mut doc, feature);
        }
        doc.extensions.insert(text::EXT.into(),serde_json::json!({"test-shader-text":text::TextSource{content:"O".into(),..Default::default()}}));
        let (id, Command::ReplaceDocument { document }) =
            editor::instance(&doc, "test-shader-text").unwrap()
        else {
            panic!()
        };
        doc = document;
        let mut workflow = wf::new_workflow("shader-graph", "Shader graph");
        let mut node = wf::new_node(&workflow, "material");
        node.material.as_mut().unwrap().smooth = false;
        let mat_id = node.id.clone();
        workflow.nodes.push(node);
        let mut node = wf::new_node(&workflow, "mesh_material");
        node.material.as_mut().unwrap().smooth = false;
        let mesh_id = node.id.clone();
        workflow.nodes.push(node);
        wf::connect_in_document(
            &doc,
            &mut workflow,
            &mesh_id,
            6,
            Some(wf::Link {
                node: mat_id.clone(),
                port: "Material".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        doc = materials::set(
            &doc,
            "face",
            Some(materials::Material {
                name: "Front shader".into(),
                surface: lighting::Surface {
                    model: lighting::Model::MetallicRoughness,
                    ..Default::default()
                },
                graph: Some(materials::GraphSource {
                    workflow: "shader-graph".into(),
                    node: mesh_id.clone(),
                }),
            }),
        )
        .unwrap();
        let mut e = text3d::Extrusion::default();
        e.materials[0] = Some("face".into());
        doc = text3d::set(&doc, &id, Some(e)).unwrap();
        (doc, id, mat_id, mesh_id)
    }

    #[test]
    fn linked_graph_list_deduplicates_workflow_and_retains_all_face_assignments(){
        let (mut d,layer,provider,mesh)=fixture();
        let mut alias=materials::get(&d,"face").unwrap();alias.name="Back alias".into();
        d=materials::set(&d,"linked-back",Some(alias)).unwrap();
        d=materials::assign(&d,&[layer.clone()],Some(1),"linked-back").unwrap();
        let second=materials::Material{name:"Bevel provider".into(),surface:lighting::Surface::default(),graph:Some(materials::GraphSource{workflow:"shader-graph".into(),node:provider.clone()})};
        d=materials::set(&d,"linked-bevel",Some(second)).unwrap();
        d=materials::assign(&d,&[layer.clone()],Some(3),"linked-bevel").unwrap();
        let book=wf::read(&d).unwrap();let l=d.composition().layers.iter().find(|l|l.id==layer).unwrap();
        let links=layer_graph_links(&d,&book,l);
        assert_eq!(links.len(),1,"Two graph nodes and three assignments share one actual workflow");
        assert_eq!(links[0].workflow,"shader-graph");assert_eq!(links[0].name,"Shader graph");
        for role in ["Front","Back","Bevel"]{assert!(links[0].roles.iter().any(|r|r.starts_with(role)));}
        assert!(links[0].roles.iter().any(|r|r.contains("(Material)")),"Connected shared provider port is identified");
        assert!(links[0].nodes.contains(&mesh)&&links[0].nodes.contains(&provider));
        assert_eq!(links[0].target_node(),None,"One Open Graph for multiple assigned nodes does not choose an arbitrary face");
    }

    #[test]
    fn linked_graph_open_and_reveal_assigned_shader_native_navigation_no_history(){
        use aetherflow_headless::{geometry,modeling_nodes,stone_modifiers::{Source,Stack,Step}};
        let (d,shape,_)=aetherflow_headless::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[220.,150.]).unwrap();
        let (mut d,layer)=geometry::add_recipe(&d,geometry::Geometry::StoneModifiers(Stack{source:Source::Profile{shape,depth:65.},steps:vec![Step::chip(),Step::bevel()]})).unwrap();
        editor::materialize_sources(&mut d).unwrap();
        let asset=d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
        let (mut d,geometry_graph)=modeling_nodes::attach_source_graph(&d,&asset).unwrap();
        let mut w=wf::new_workflow("assigned-stone-shader-graph","Native shared stone shader workflow");
        let n=wf::new_node(&w,"material");let shader_node=n.id.clone();let surface=n.material.clone().unwrap();w.nodes.push(n);
        let mut book=wf::read(&d).unwrap();book.workflows.push(w.clone());wf::store(&mut d,&book).unwrap();
        let material=materials::Material{name:"Stone alias".into(),surface,graph:Some(materials::GraphSource{workflow:w.id.clone(),node:shader_node.clone()})};
        d=materials::set(&d,"stone-backlink-material",Some(material)).unwrap();
        d=materials::assign(&d,&[layer.clone()],None,"stone-backlink-material").unwrap();
        let book=wf::read(&d).unwrap();let links=layer_graph_links(&d,&book,d.composition().layers.iter().find(|l|l.id==layer).unwrap());
        assert_eq!(links.len(),2);assert_eq!(links[0].workflow,geometry_graph);assert_eq!(links[0].roles,vec!["Modeling"]);
        assert_eq!(links[1].workflow,w.id);assert_eq!(links[1].target_node(),Some(shader_node.as_str()));
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.session=Session::new(d.clone()).unwrap();studio.ensure_selection();studio.sync_fields();studio.select_layer(&layer);
        let revision=studio.session.revision();let session=studio.session.session_id();let ctx=egui::Context::default();
        studio.ux.prefs.hidden_panels.insert("Node Editor".into());studio.ux.prefs.collapsed_panels.insert("Node Editor".into());
        studio.ux.prefs.hidden_panels.insert("Shaders".into());studio.ux.prefs.collapsed_panels.insert("Shaders".into());
        let seed=|studio:&mut Studio|{
            studio.shader_previews.revision=(session,revision);
            for row in rows(&d,&book){studio.shader_previews.cache.insert(row.key,PreviewResult::Unavailable("UI navigation fixture".into()));}
        };
        fn points(shape:&egui::Shape,label:&str,out:&mut Vec<egui::Pos2>){
            match shape{egui::Shape::Text(t) if t.galley.text()==label=>out.push(t.pos+t.galley.size()*0.5),egui::Shape::Vec(children)=>for child in children{points(child,label,out)},_=>()}
        }
        let frame=|studio:&mut Studio,events:Vec<egui::Event>,properties:bool|{
            seed(studio);
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(460.,760.))),events,..Default::default()},|ui|{
                if properties{studio.properties_material(ui,&layer);}else{studio.selected_layer_graph_links(ui,&layer);}
            });
            let mut hits=vec![];
            for shape in &out.shapes{points(&shape.shape,if properties{"Reveal in Shader Panel"}else{"Open Graph"},&mut hits);}
            out.textures_delta.clear();hits
        };
        let pointer=|point:egui::Pos2,pressed:bool|vec![egui::Event::PointerMoved(point),egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}];
        let hits=frame(&mut studio,vec![],false);assert_eq!(hits.len(),2);
        frame(&mut studio,pointer(hits[0],true),false);frame(&mut studio,pointer(hits[0],false),false);
        assert_eq!(studio.authoring.nodes.workflows.active,geometry_graph);
        assert!(studio.authoring.nodes.workflows.selected.is_none());
        assert!(!studio.ux.prefs.hidden_panels.contains("Node Editor")&&!studio.ux.prefs.collapsed_panels.contains("Node Editor"));
        frame(&mut studio,pointer(hits[1],true),false);frame(&mut studio,pointer(hits[1],false),false);
        assert_eq!(studio.authoring.nodes.workflows.active,w.id);assert_eq!(studio.authoring.nodes.workflows.selected.as_deref(),Some(shader_node.as_str()));
        assert_eq!(studio.selected,layer);
        let card=studio.properties_layer_scope(&layer);
        frame(&mut studio,vec![],true);
        let header=super::properties_layout::section_geometry(&ctx,&card,super::properties_layout::Section::AssignedMaterial).unwrap().1.center();
        frame(&mut studio,pointer(header,true),true);frame(&mut studio,pointer(header,false),true);
        let hits=frame(&mut studio,vec![],true);assert_eq!(hits.len(),1);
        seed(&mut studio);
        let out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(460.,760.))),..Default::default()},|ui|{studio.properties_material(ui,&layer);});
        let mut node_hits=vec![];for shape in &out.shapes{points(&shape.shape,"Reveal in Node Editor",&mut node_hits);}
        assert_eq!(node_hits.len(),1);studio.ux.prefs.hidden_panels.insert("Node Editor".into());studio.ux.prefs.collapsed_panels.insert("Node Editor".into());studio.authoring.nodes.workflows.active=geometry_graph.clone();
        frame(&mut studio,pointer(node_hits[0],true),true);frame(&mut studio,pointer(node_hits[0],false),true);
        assert_eq!(studio.authoring.nodes.workflows.active,w.id);assert_eq!(studio.authoring.nodes.workflows.selected.as_deref(),Some(shader_node.as_str()));assert_eq!(studio.selected,layer);assert_eq!(studio.session.revision(),revision);assert_eq!(studio.session.document(),&d);
        let hits=frame(&mut studio,vec![],true);assert_eq!(hits.len(),1);
        frame(&mut studio,pointer(hits[0],true),true);frame(&mut studio,pointer(hits[0],false),true);
        let expected=Entry::Graph(w.id.clone(),shader_node.clone());
        assert!(studio.shader_open&&!studio.ux.prefs.hidden_panels.contains("Shaders")&&!studio.ux.prefs.collapsed_panels.contains("Shaders"));
        assert_eq!(ctx.data(|data|data.get_temp::<Entry>(reveal_request_id(session))),Some(expected.clone()));
        let mut panel_id=egui::Id::NULL;seed(&mut studio);
        let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,700.))),..Default::default()},|ui|{
            panel_id=ui.id().with(("shader-panel-selection",session));
            ui.data_mut(|data|{
                data.insert_temp(panel_id.with("search"),"nonmatching old filter".to_owned());
                data.insert_temp(panel_id.with("collapsed"),true);
            });
            studio.shader_panel(ui);
        });
        assert_eq!(ctx.data(|data|data.get_temp::<Entry>(panel_id)),Some(expected));
        assert_eq!(ctx.data(|data|data.get_temp::<String>(panel_id.with("search"))),Some(String::new()));
        assert_eq!(ctx.data(|data|data.get_temp::<bool>(panel_id.with("collapsed"))),Some(false));
        assert!(ctx.data(|data|data.get_temp::<Entry>(reveal_request_id(session))).is_none());
        assert_eq!(studio.session.revision(),revision);assert_eq!(studio.session.document(),&d);
        assert_eq!(studio.selected,layer);
    }


    #[test]
    fn native_holdout_shader_and_graph_provider_model_menu_single_undo(){
        let (mut doc,target)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        doc=materials::set(&doc,"native-matte",Some(materials::Material{name:"Matte".into(),surface:lighting::Surface::default(),graph:None})).unwrap();
        let mut w=wf::new_workflow("holdout-native-graph","Matte provider");
        let mut n=wf::new_node(&w,"material");n.material.as_mut().unwrap().smooth=false;let node=n.id.clone();w.nodes.push(n);
        let mut book=wf::read(&doc).unwrap();book.workflows.push(w);wf::store(&mut doc,&book).unwrap();
        for key in [Entry::Text("native-matte".into()),Entry::Graph("holdout-native-graph".into(),node.clone())]{
            let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.session=Session::new(doc.clone()).unwrap();
            studio.assign_material_entry(&key,&[target.clone()],None);let before=studio.session.snapshot().document;
            let ctx=egui::Context::default();let id=egui::Id::new("native-holdout-model");
            let frame=|s:&mut Studio,events:Vec<egui::Event>|{
                let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(760.,1100.))),events,..Default::default()},|ui|{
                    if ui.input(|i|i.pointer.primary_pressed()){s.history_gesture=Some(ui.ctx().cumulative_frame_nr());}
                    else if !ui.input(|i|i.pointer.primary_down()||i.pointer.primary_released()){s.history_gesture=None;}
                    s.history_user_phase=true;
                    let snap=s.session.snapshot();let book=wf::read(&snap.document).unwrap();
                    let row=rows(&snap.document,&book).into_iter().find(|r|r.key==key).unwrap();
                    s.shader_attributes(ui,&snap,&book,&row,id);
                });out.textures_delta.clear();out
            };
            fn find(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{
                match shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),egui::Shape::Vec(v)=>v.iter().find_map(|s|find(s,label)),_=>None}
            }
            let _=frame(&mut studio,vec![]);let out=frame(&mut studio,vec![]);
            let p=out.shapes.iter().find_map(|s|find(&s.shape,"Conventional").or_else(||find(&s.shape,"Metallic / Roughness"))).expect("visible native model dropdown");
            let click=|studio:&mut Studio,p:egui::Pos2|{
                let button=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
                let _=frame(studio,vec![egui::Event::PointerMoved(p),button(true)]);let _=frame(studio,vec![button(false)]);frame(studio,vec![])
            };
            let out=click(&mut studio,p);
            let p=out.shapes.iter().find_map(|s|find(&s.shape,"Alpha / Holdout")).expect("visible native holdout option");
            let _=click(&mut studio,p);let after=studio.session.snapshot().document;
            assert_eq!(lighting::surface(&after,&target).unwrap().model,lighting::Model::Holdout);
            assert!(materials::list(&after).values().any(|m|m.resolved(&after).is_ok_and(|s|s.model==lighting::Model::Holdout)));
            studio.history(false);assert_eq!(studio.session.snapshot().document,before);
            studio.history(true);assert_eq!(studio.session.snapshot().document,after);
        }
    }

    #[test]
    fn native_local_cavity_shader_toggle_keeps_source_and_single_undo(){
        let (mut doc,a)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let dir=std::env::temp_dir().join(format!("afs-cavity-ui-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path=dir.join("mask.png");image::GrayImage::from_pixel(4,4,image::Luma([96])).save(&path).unwrap();
        doc.assets.push(aetherflow_headless::media::import(&path,&dir,"ui-cavity-map".into()).unwrap());
        editor::feature(&mut doc,"media-sources.v1");
        doc=materials::set(&doc,"ui-cavity",Some(materials::Material{name:"Stone".into(),graph:None,surface:lighting::Surface{
            model:lighting::Model::MetallicRoughness,maps:lighting::Maps{occlusion:Some("ui-cavity-map".into()),..Default::default()},..Default::default()
        }})).unwrap();
        doc=materials::assign(&doc,&[a],None,"ui-cavity").unwrap();
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.session=aetherflow_headless::session::Session::new(doc.clone()).unwrap();
        let ctx=egui::Context::default();let id=egui::Id::new("local-cavity-ui");
        let frame=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(760.,1100.))),events,..Default::default()},|ui|{
                if ui.input(|i|i.pointer.primary_pressed()){s.history_gesture=Some(ui.ctx().cumulative_frame_nr());}
                else if !ui.input(|i| i.pointer.primary_down()||i.pointer.primary_released()){s.history_gesture=None;}
                s.history_user_phase=true;
                let snap=s.session.snapshot();let book=wf::read(&snap.document).unwrap();
                let row=rows(&snap.document,&book).into_iter().find(|r|r.key==Entry::Text("ui-cavity".into())).unwrap();
                s.shader_attributes(ui,&snap,&book,&row,id);
            });out.textures_delta.clear();out
        };
        fn find(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{
            match shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),
                egui::Shape::Vec(v)=>v.iter().find_map(|s|find(s,label)),_=>None}
        }
        let _=frame(&mut studio,vec![]);let out=frame(&mut studio,vec![]);
        assert_eq!(studio.session.revision(),0);
        let p=out.shapes.iter().find_map(|s|find(&s.shape,"Local Cavity (instead of baked AO)")).expect("native checkbox");
        let button=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        let _=frame(&mut studio,vec![egui::Event::PointerMoved(p),button(true)]);let _=frame(&mut studio,vec![button(false)]);
        let after=studio.session.snapshot().document;
        let maps=&materials::list(&after)["ui-cavity"].surface.maps;
        assert_eq!(maps.cavity_strength,Some(1.));assert_eq!(maps.occlusion.as_deref(),Some("ui-cavity-map"));
        assert!(after.required_features.iter().any(|f|f==lighting::CAVITY_FEATURE));
        let revision=studio.session.revision();let _=frame(&mut studio,vec![]);assert_eq!(revision,studio.session.revision());
        studio.history(false);assert_eq!(studio.session.snapshot().document,doc);
        studio.history(true);assert_eq!(studio.session.snapshot().document,after);
        let _=std::fs::remove_dir_all(dir);
    }

    // Exercise the shared attributes editor with actual egui pointer input,
    // revision changes and gesture history. No direct property command in the
    // test's edit path; Shader and Assigned Material use this same function.
    fn live_material_gesture_fixture(field:&str) -> (Document, Document, Document) {
        let (doc, a) = aetherflow_headless::primitives::add(&editor::blank(), "cube").unwrap();
        let (mut doc, b) = aetherflow_headless::primitives::add(&doc, "sphere").unwrap();
        let width = doc.composition().width as f64;
        for (id, x) in [(&a, width * 0.30), (&b, width * 0.70)] {
            doc.composition_mut().layers.iter_mut().find(|l| &l.id == id).unwrap()
                .object_transform.as_mut().unwrap().position[0] = x;
        }
        let rough=field=="Rough entry";
        let doc = materials::set(&doc, "live-shared", Some(materials::Material {
            name: "Live shared".into(),
            surface: lighting::Surface { color: [0.18, 0.05, 0.03], emission: 0.1, transmission:if rough{1.}else{0.},
                model: lighting::Model::MetallicRoughness, ..Default::default() },
            graph: None,
        })).unwrap();
        let mut doc = materials::assign(&doc, &[a.clone(), b.clone()], None, "live-shared").unwrap();
        let transmission=field=="Transmission"||rough;
        if transmission {
            // Explicit optical render passes, not a compositing-opacity change.
            let c=doc.composition_mut();
            c.render_engine.preview.scene_refraction=true;c.render_engine.final_render.scene_refraction=true;
            editor::feature(&mut doc,"render-engine-properties.v1");
        }
        let value=|doc:&Document|{
            let s=materials::list(doc)["live-shared"].surface.clone();
            if rough{s.transmission_roughness}else if transmission{s.transmission}else{s.emission}
        };
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = aetherflow_headless::session::Session::new(doc.clone()).unwrap();
        let ctx = egui::Context::default();
        let id = egui::Id::new("live-shader-editor");
        let frame = |s: &mut Studio, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(760.,900.))),
                events, ..Default::default()
            }, |ui| {
                // The production history phase uses this pointer lifetime.
                if ui.input(|i| i.pointer.primary_pressed()) {
                    s.history_gesture = Some(ui.ctx().cumulative_frame_nr());
                } else if !ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
                    s.history_gesture = None;
                }
                s.history_user_phase = true;
                let snap = s.session.snapshot();
                let book = wf::read(&snap.document).unwrap();
                let row = rows(&snap.document,&book).into_iter()
                    .find(|r| r.key == Entry::Text("live-shared".into())).unwrap();
                s.shader_attributes(ui,&snap,&book,&row,id);
            });
            out.textures_delta.clear();
        };
        frame(&mut studio, vec![]);
        let initial = studio.session.revision();
        frame(&mut studio, vec![]);
        assert_eq!(studio.session.revision(), initial, "repainting must not edit");
        let start = ctx.data(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("shader-live-field-test",field)))).unwrap().center();
        let button = |pos,pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE
        };
        frame(&mut studio,vec![egui::Event::PointerMoved(start),button(start,true)]);
        let mid = start + egui::vec2(25.,0.);
        frame(&mut studio,vec![egui::Event::PointerMoved(mid)]);
        let mid_doc = studio.session.snapshot().document;
        assert!(studio.session.revision() > initial);
        assert!(value(&mid_doc)>value(&doc),"real authoring document updates before pointer release");
        if transmission {
            for feature in ["transmission-material.v1","screen-refraction.v1","transparent-shadows.v1","colored-transparent-shadows.v1"] {
                assert!(mid_doc.required_features.iter().any(|f|f==feature),"missing {feature}");
            }
            for id in [&a,&b]{let l=mid_doc.composition().layers.iter().find(|l|&l.id==id).unwrap();assert_eq!(l.opacity,1.);}
        }
        assert_eq!(lighting::surface(&mid_doc,&a),lighting::surface(&mid_doc,&b));
        let end = start + egui::vec2(70.,0.);
        frame(&mut studio,vec![egui::Event::PointerMoved(end)]);
        let end_doc = studio.session.snapshot().document;
        assert!(value(&end_doc)>value(&mid_doc));
        assert_eq!(lighting::surface(&end_doc,&a),lighting::surface(&end_doc,&b));
        frame(&mut studio,vec![button(end,false)]);
        let final_revision = studio.session.revision();
        frame(&mut studio,vec![]);
        assert_eq!(studio.session.revision(),final_revision,"no redundant release/paint edit");
        studio.history(false);
        assert_eq!(studio.session.snapshot().document,doc,"one Undo restores entire drag");
        studio.history(true);
        assert_eq!(studio.session.snapshot().document,end_doc,"Redo restores final value");
        // Native project serialization must retain the two shared identities.
        let dir = std::env::temp_dir().join(format!("afs-live-material-{}-{}",std::process::id(),uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("shared.afp");
        storage::atomic_write(&file,&storage::project_bytes(&end_doc,&file).unwrap(),storage::Fault::None).unwrap();
        let reopened = storage::open(&file).unwrap();
        assert_eq!(reopened,end_doc);
        let _ = std::fs::remove_dir_all(dir);
        (doc,mid_doc,end_doc)
    }

    #[test]
    fn optics_rough_drag_undo_and_reopen(){
        let (_,_,after)=live_material_gesture_fixture("Rough entry");
        assert!(after.required_features.iter().any(|f|f=="rough-entry.v1"));
    }
    #[test]
    fn shader_live_pointer_drag_updates_shared_material_and_single_undo() {
        live_material_gesture_fixture("Emission");
    }

    #[test]
    #[ignore = "native GPU live shader gesture proof"]
    fn shader_live_pointer_drag_changes_native_render_before_release() {
        let (before,mid,after) = live_material_gesture_fixture("Emission");
        let render = |doc: &Document| {
            let frame = aetherflow_headless::render::at_time_gpu_cancelable(
                doc, aetherflow_headless::document::Time::new(0,1).unwrap(), &|| false).unwrap();
            aetherflow_headless::export::gpu_image_bytes(&frame,
                aetherflow_headless::export::ImageFormat::Png8,None,
                &std::sync::atomic::AtomicBool::new(false)).unwrap()
        };
        let a = render(&before);
        let b = render(&mid);
        let c = render(&after);
        assert_ne!(a,b,"actual native composition responds before release");
        assert_ne!(b,c,"subsequent live value changes native pixels");
    }

    #[test]
    fn shared_transmission_live_pointer_updates_two_objects_and_single_undo() {
        live_material_gesture_fixture("Transmission");
    }

    #[test]
    #[ignore="native GPU proof: shared material optical transmission, unchanged alpha"]
    fn shared_transmission_live_pointer_changes_native_glass_and_pass_toggle() {
        let (before,mid,after)=live_material_gesture_fixture("Transmission");
        let render=|d:&Document|aetherflow_headless::render::at_time_gpu_cancelable(d,
            aetherflow_headless::document::Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
        let a=render(&before);let b=render(&mid);let c=render(&after);
        assert!(a.pixels.iter().zip(&b.pixels).any(|(x,y)|x[..3]!=y[..3]));
        assert!(b.pixels.iter().zip(&c.pixels).any(|(x,y)|x[..3]!=y[..3]));
        assert!(a.pixels.iter().zip(&c.pixels).all(|(x,y)|x[3]==y[3]),"material transmission is not layer transparency");
        let mut off=after.clone();off.composition_mut().render_engine.final_render.scene_refraction=false;
        off.composition_mut().render_engine.final_render.background_transmission=false;
        let d=render(&off);assert!(c.pixels.iter().zip(&d.pixels).any(|(x,y)|x[..3]!=y[..3]),"explicit scene pass toggles change real glass output");
        assert!(c.pixels.iter().zip(&d.pixels).all(|(x,y)|x[3]==y[3]));
    }

    #[test]
    fn graph_material_transmission_updates_assigned_region_and_enrolls_native_features() {
        let (doc,id,mat_id,mesh_id)=fixture();
        let book=wf::read(&doc).unwrap();
        let entry=Entry::Graph("shader-graph".into(),mat_id.clone());
        let mut edit=load_edit(&doc,&book,&entry).unwrap();
        let Edit::Graph{surface,inputs:_,..}=&mut edit else{panic!()};
        surface.transmission=0.65;surface.ior=1.45;
        let Command::ReplaceDocument{document:changed}=command(&doc,&entry,&edit).unwrap() else{panic!()};
        for f in ["transmission-material.v1","screen-refraction.v1","transparent-shadows.v1","colored-transparent-shadows.v1"]{
            assert!(changed.required_features.iter().any(|v|v==f),"missing {f}");
            assert!(!doc.required_features.iter().any(|v|v==f),"read-only baseline changed");
        }
        let next_book=wf::read(&changed).unwrap();
        let old_mesh=book.workflows[0].nodes.iter().find(|n|n.id==mesh_id).unwrap();
        let new_mesh=next_book.workflows[0].nodes.iter().find(|n|n.id==mesh_id).unwrap();
        assert_eq!(new_mesh.inputs,old_mesh.inputs,"preserve graph linkage");
        let layer=changed.composition().layers.iter().find(|l|l.id==id).unwrap();
        let surfaces=text3d::surfaces(&changed,layer).0;
        assert_eq!(surfaces[0].transmission,0.65);assert_eq!(surfaces[0].ior,1.45);
        assert_eq!(surfaces[1].transmission,0.);
        assert_eq!(layer.opacity,doc.composition().layers.iter().find(|l|l.id==id).unwrap().opacity);
        assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        let mut bad=edit.clone();if let Edit::Graph{surface,..}=&mut bad{surface.transmission=1.1;}
        assert!(command(&doc,&entry,&bad).is_err());
    }

    #[test]
    fn shared_material_browser_context_and_viewport_drop() {
        let (doc,a)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let (mut doc,b)=aetherflow_headless::primitives::add(&doc,"sphere").unwrap();
        let width=doc.composition().width as f64;
        for (id,x) in [(&a,width*0.25),(&b,width*0.75)] {
            let l=doc.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
            l.object_transform.as_mut().unwrap().position[0]=x;
        }
        let doc=materials::set(&doc,"cherry",Some(materials::Material{
            name:"Cherry Red".into(),surface:lighting::Surface{color:[0.9,0.01,0.02],..Default::default()},graph:None
        })).unwrap();
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        studio.session=aetherflow_headless::session::Session::new(doc).unwrap();
        studio.authoring.views.enabled=true;
        studio.authoring.views.full_view=Some(1);
        studio.select_layer(&a);
        let ctx=egui::Context::default();
        let frame=|s:&mut Studio,events:Vec<egui::Event>,wide:bool|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,720.))),events,..Default::default()},|root|{
                // Model-free layout/interaction fixture. Preview pixels are tested
                // independently using the real native GPU sphere/render path.
                let snap=s.session.snapshot();
                s.shader_previews.revision=(snap.session_id,snap.revision);
                for row in rows(&snap.document,&wf::read(&snap.document).unwrap()) {
                    s.shader_previews.cache.insert(row.key,PreviewResult::Unavailable("Fixture only".into()));
                }
                let bounds=root.available_rect_before_wrap();
                let split=if wide {440.}else{310.};
                let left=egui::Rect::from_min_size(bounds.min,egui::vec2(split,bounds.height()));
                let mut panel=root.new_child(egui::UiBuilder::new().id_salt("material-test-left").max_rect(left));
                panel.set_clip_rect(left);
                s.shader_panel(&mut panel);
                let right=egui::Rect::from_min_max(egui::pos2(left.right()+8.,bounds.top()),bounds.max);
                let mut view=root.new_child(egui::UiBuilder::new().id_salt("material-test-view").max_rect(right));
                view.set_clip_rect(right);
                let d=s.session.snapshot().document;
                s.four_views(&mut view,&ctx,&d);
            });
            out.textures_delta.clear();out
        };
        fn find(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{
            match shape {egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),
                egui::Shape::Vec(items)=>items.iter().find_map(|v|find(v,label)),_=>None}
        }
        let label=|out:&egui::FullOutput,name:&str|out.shapes.iter().find_map(|s|find(&s.shape,name));
        let button=|p,button,pressed|egui::Event::PointerButton{pos:p,button,pressed,modifiers:egui::Modifiers::NONE};
        let _=frame(&mut studio,vec![],true);
        let first=frame(&mut studio,vec![],true);
        let row=label(&first,"Cherry Red").expect("actual material name painted");
        assert!(label(&first,"Shared project material").is_none());
        let _=frame(&mut studio,vec![egui::Event::PointerMoved(row),button(row,egui::PointerButton::Secondary,true)],true);
        let _=frame(&mut studio,vec![button(row,egui::PointerButton::Secondary,false)],true);
        let menu=frame(&mut studio,vec![],true);
        let assign=label(&menu,"Assign Material (All Faces)").expect("actual material context action");
        let _=frame(&mut studio,vec![egui::Event::PointerMoved(assign),button(assign,egui::PointerButton::Primary,true)],true);
        let _=frame(&mut studio,vec![button(assign,egui::PointerButton::Primary,false)],true);
        assert_eq!(studio.session.document().composition().layers.iter().find(|l|l.id==a).unwrap().material.as_deref(),Some("cherry"));
        studio.deselect_layers();
        let narrow=frame(&mut studio,vec![],false);
        let row=label(&narrow,"Cherry Red").expect("material name remains visible at narrow width");
        let view=studio.authoring.views.navigation[1].viewport.unwrap().0;
        let d=studio.session.document();let c=d.composition();
        let focal=c.width.max(c.height) as f64*1.5;
        let scale=(view.width()/((c.width.max(c.height) as f64+focal)*1.25) as f32)
            .min(view.height()/((c.width.max(c.height) as f64+focal)*1.25) as f32);
        let pivot=aetherflow_headless::scene3d::selection_geometry(d,c.layers.iter().find(|l|l.id==b).unwrap(),studio.time()).unwrap().2;
        let dest=view.center()+egui::vec2((pivot[0]-c.width as f64/2.)as f32,(pivot[1]-c.height as f64/2.)as f32)*scale;
        let _=frame(&mut studio,vec![egui::Event::PointerMoved(row),button(row,egui::PointerButton::Primary,true)],false);
        let _=frame(&mut studio,vec![egui::Event::PointerMoved(dest)],false);
        assert!(egui::DragAndDrop::payload::<Entry>(&ctx).is_some(),"actual material row starts drag");
        let _=frame(&mut studio,vec![button(dest,egui::PointerButton::Primary,false)],false);
        assert_eq!(studio.session.document().composition().layers.iter().find(|l|l.id==b).unwrap().material.as_deref(),Some("cherry"));
        studio.history(false);
        assert_eq!(studio.session.document().composition().layers.iter().find(|l|l.id==b).unwrap().material,None);
    }

    #[test]
    fn shared_material_text_region_remove_does_not_delete_other_faces_or_graph() {
        let (doc,id,_,mesh_id)=fixture();
        let doc=materials::assign(&doc,&[id.clone()],Some(2),"face").unwrap();
        let doc=materials::assign(&doc,&[id.clone()],Some(3),"face").unwrap();
        let removed=materials::assign(&doc,&[id.clone()],Some(2),materials::DEFAULT_ID).unwrap();
        let layer=removed.composition().layers.iter().find(|l|l.id==id).unwrap();
        let faces=&layer.extrusion.as_ref().unwrap().materials;
        assert_eq!(faces[0].as_deref(),Some("face"));
        assert_eq!(faces[1],None);
        assert_eq!(faces[2].as_deref(),Some(materials::DEFAULT_ID));
        assert_eq!(faces[3].as_deref(),Some("face"));
        let deleted=materials::delete(&removed,"face").unwrap();
        let layer=deleted.composition().layers.iter().find(|l|l.id==id).unwrap();
        let faces=&layer.extrusion.as_ref().unwrap().materials;
        assert_eq!(faces[0].as_deref(),Some(materials::DEFAULT_ID));
        assert_eq!(faces[1],None);assert_eq!(faces[2].as_deref(),Some(materials::DEFAULT_ID));
        assert_eq!(faces[3].as_deref(),Some(materials::DEFAULT_ID));
        assert!(wf::read(&deleted).unwrap().workflows.iter().flat_map(|w|&w.nodes).any(|n|n.id==mesh_id));
        let actual=text3d::surfaces(&deleted,layer).0;
        assert_eq!(actual[0],materials::default_material().surface);assert_eq!(actual[3],actual[0]);
    }

    #[test]
    fn shared_material_modal_focus_and_atomic_remove_delete() {
        let (doc,a)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let (doc,b)=aetherflow_headless::primitives::add(&doc,"sphere").unwrap();
        let (doc,c)=aetherflow_headless::primitives::add(&doc,"cube").unwrap();
        let red=lighting::Surface{color:[1.,0.02,0.01],..Default::default()};
        let doc=materials::set(&doc,"red",Some(materials::Material{name:"Red".into(),surface:red.clone(),graph:None})).unwrap();
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        studio.session=aetherflow_headless::session::Session::new(doc).unwrap();
        studio.assign_material_entry(&Entry::Text("red".into()),&[a.clone(),b.clone()],None);
        let assigned=studio.session.snapshot().document;
        assert_eq!(lighting::surface(&assigned,&a).unwrap().color,red.color);
        studio.assign_material_entry(&Entry::Text(materials::DEFAULT_ID.into()),&[a.clone()],None);
        assert_eq!(lighting::surface(studio.session.document(),&b).unwrap().color,red.color);
        studio.history(false);
        assert_eq!(studio.session.snapshot().document,assigned);
        let ctx=egui::Context::default();
        let key=|key,repeat|egui::Event::Key{key,physical_key:Some(key),pressed:true,repeat,modifiers:egui::Modifiers::NONE};
        let release=|key|egui::Event::Key{key,physical_key:Some(key),pressed:false,repeat:false,modifiers:egui::Modifiers::NONE};
        let frame=|studio:&mut Studio,events:Vec<egui::Event>,open:bool|{
            let mut output=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,600.))),events,..Default::default()},|ui|{
                let ctx=ui.ctx();
                if open {let s=studio.session.snapshot();studio.material_delete=Some((s.session_id,s.revision,"red".into(),ctx.cumulative_frame_nr()));}
                studio.app_shortcuts(ctx);
                studio.material_delete_ui(ctx);
            });
            output.textures_delta.clear();
        };
        frame(&mut studio,vec![],true);
        frame(&mut studio,vec![key(egui::Key::Escape,false)],false);
        frame(&mut studio,vec![release(egui::Key::Escape)],false);
        assert!(studio.material_delete.is_none());
        assert_eq!(studio.session.snapshot().document,assigned);
        // Opening Enter and held repeats cannot delete anything.
        frame(&mut studio,vec![key(egui::Key::Enter,false)],true);
        assert!(studio.material_delete.is_some());
        frame(&mut studio,vec![key(egui::Key::Enter,true)],false);
        assert!(studio.material_delete.is_some());
        frame(&mut studio,vec![release(egui::Key::Enter),key(egui::Key::Escape,false)],false);
        frame(&mut studio,vec![release(egui::Key::Escape)],false);
        frame(&mut studio,vec![],true);
        // Explicitly select Delete using real keyboard navigation.
        frame(&mut studio,vec![key(egui::Key::Tab,false)],false);
        frame(&mut studio,vec![release(egui::Key::Tab)],false);
        frame(&mut studio,vec![key(egui::Key::Enter,false)],false);
        assert!(studio.material_delete.is_none());
        let deleted=studio.session.snapshot().document;
        assert!(!materials::list(&deleted).contains_key("red"));
        assert_eq!(lighting::surface(&deleted,&a).unwrap().color,materials::default_material().surface.color);
        assert_eq!(lighting::surface(&deleted,&b).unwrap().color,materials::default_material().surface.color);
        assert_eq!(lighting::surface(&deleted,&c),lighting::surface(&assigned,&c));
        studio.history(false);assert_eq!(studio.session.snapshot().document,assigned);
        studio.history(true);assert_eq!(studio.session.snapshot().document,deleted);
    }

    #[test]
    fn fresh_graph_shader_assignment_preserves_geometry_owned_normals(){
        let (mut doc,id)=aetherflow_headless::primitives::add(&editor::blank(),"sphere").unwrap();
        let old=lighting::surface(&doc,&id).unwrap().smooth;
        let mut book=wf::read(&doc).unwrap();let mut w=wf::new_workflow("fresh-provider","Fresh graph provider");let n=wf::new_node(&w,"material");assert!(n.material.as_ref().unwrap().smooth);let node=n.id.clone();w.nodes.push(n);book.workflows.push(w);wf::store(&mut doc,&book).unwrap();
        let key=Entry::Graph("fresh-provider".into(),node.clone());let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.session=Session::new(doc.clone()).unwrap();
        studio.assign_material_entry(&key,&[id.clone()],None);let d=studio.session.snapshot().document;let ids=materials::graph_bindings(&d,"fresh-provider",&node);assert_eq!(ids.len(),1);assert_eq!(d.composition().layers.iter().find(|l|l.id==id).unwrap().material.as_ref(),ids.first());assert_eq!(lighting::surface(&d,&id).unwrap().smooth,old);assert!(wf::read(&d).unwrap().workflows.last().unwrap().nodes[0].material.as_ref().unwrap().smooth);
        studio.history(false);assert_eq!(studio.session.snapshot().document,doc);studio.history(true);assert_eq!(studio.session.snapshot().document,d);
    }

    #[test]
    fn graph_material_identity_legacy_aliases_one_visible_row_and_atomic_assignment_delete(){
        let (doc,layer,mat,mesh)=fixture();let link=materials::GraphSource{workflow:"shader-graph".into(),node:mesh.clone()};
        let mut alias=materials::get(&doc,"face").unwrap();alias.name="Legacy alias".into();
        let doc=materials::set(&doc,"legacy-duplicate",Some(alias)).unwrap();
        let doc=materials::assign(&doc,&[layer.clone()],Some(1),"legacy-duplicate").unwrap();
        let book=wf::read(&doc).unwrap();let key=Entry::Graph(link.workflow.clone(),link.node.clone());
        let list=rows(&doc,&book);
        assert_eq!(list.iter().filter(|r|r.key==key).count(),1);
        assert_eq!(canonical_entry(&doc,&book,Entry::Text("legacy-duplicate".into())),key);
        assert!(!list.iter().any(|r|matches!(&r.key,Entry::Text(id) if id=="face"||id=="legacy-duplicate")));
        let usage=&list.iter().find(|r|r.key==key).unwrap().usage;
        assert!(usage.iter().any(|u|u.ends_with("· Front"))&&usage.iter().any(|u|u.ends_with("· Back")));
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.session=aetherflow_headless::session::Session::new(doc.clone()).unwrap();
        studio.assign_material_entry(&key,&[layer.clone()],Some(2));
        let assigned=studio.session.snapshot().document;
        assert_eq!(materials::graph_bindings(&assigned,&link.workflow,&link.node),vec!["face","legacy-duplicate"]);
        assert_eq!(assigned.composition().layers.iter().find(|l|l.id==layer).unwrap().extrusion.as_ref().unwrap().materials[2].as_deref(),Some("face"));
        let mut edit=load_edit(&assigned,&wf::read(&assigned).unwrap(),&key).unwrap();
        let Edit::Graph{name,..}=&mut edit else{panic!()};*name="Unified Graph Shader".into();
        studio.apply(vec![command(&assigned,&key,&edit).unwrap()]);
        let renamed=studio.session.snapshot().document;
        let provider=Entry::Graph(link.workflow.clone(),mat);
        let mut provider_edit=load_edit(&renamed,&wf::read(&renamed).unwrap(),&provider).unwrap();
        let Edit::Graph{surface,..}=&mut provider_edit else{panic!()};surface.roughness=0.37;
        studio.apply(vec![command(&renamed,&provider,&provider_edit).unwrap()]);
        let renamed=studio.session.snapshot().document;
        for id in ["face","legacy-duplicate"]{let m=materials::get(&renamed,id).unwrap();assert_eq!(m.name,"Unified Graph Shader");assert_eq!(m.resolved(&renamed).unwrap().roughness,0.37);}
        let deleted=materials::delete_graph_bindings(&renamed,&link.workflow,&link.node).unwrap();
        assert!(materials::graph_bindings(&deleted,&link.workflow,&link.node).is_empty());
        let faces=&deleted.composition().layers.iter().find(|l|l.id==layer).unwrap().extrusion.as_ref().unwrap().materials;
        assert!(faces[..3].iter().all(|v|v.as_deref()==Some(materials::DEFAULT_ID)));
        assert!(rows(&deleted,&wf::read(&deleted).unwrap()).iter().any(|r|r.key==key));
        studio.apply(vec![Command::ReplaceDocument{document:deleted.clone()}]);studio.history(false);assert_eq!(studio.session.snapshot().document,renamed);
        studio.history(true);assert_eq!(studio.session.snapshot().document,deleted);
        let removed=wf::remove_workflow_node(&renamed,&link.workflow,&link.node).unwrap();
        assert!(materials::graph_bindings(&removed,&link.workflow,&link.node).is_empty());
        assert!(!rows(&removed,&wf::read(&removed).unwrap()).iter().any(|r|r.key==key));
    }

    #[test]
    fn shows_face_assignments_and_shared_graph_edits_are_undoable() {
        let (doc, _, mat_id, mesh_id) = fixture();
        let book = wf::read(&doc).unwrap();
        let list = rows(&doc, &book);
        let key = Entry::Graph("shader-graph".into(), mat_id);
        assert!(!list.iter().any(|r|r.key==Entry::Text("face".into())));
        assert_eq!(canonical_entry(&doc,&book,Entry::Text("face".into())),Entry::Graph("shader-graph".into(),mesh_id.clone()));
        let face = list.iter().find(|r| r.key == Entry::Graph("shader-graph".into(),mesh_id.clone())).unwrap();
        assert!(face.usage.iter().any(|s| s.ends_with("· Front")));
        let graph = list.iter().find(|r| r.key == key).unwrap();
        assert!(graph.usage.iter().any(|s| s.ends_with("· Front")));
        let mut edit = load_edit(&doc, &book, &key).unwrap();
        if let Edit::Graph { surface, .. } = &mut edit {
            surface.roughness = 0.27;
        }
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = aetherflow_headless::session::Session::new(doc.clone()).unwrap();
        studio.apply(vec![command(&doc, &key, &edit).unwrap()]);
        let edited = studio.session.snapshot().document;
        assert_eq!(
            materials::list(&edited)["face"]
                .resolved(&edited)
                .unwrap()
                .roughness,
            0.27
        );
        let changed = wf::read(&edited).unwrap();
        let original_mesh = book.workflows[0]
            .nodes
            .iter()
            .find(|n| n.id == mesh_id)
            .unwrap();
        let changed_mesh = changed.workflows[0]
            .nodes
            .iter()
            .find(|n| n.id == mesh_id)
            .unwrap();
        assert_eq!(original_mesh.inputs, changed_mesh.inputs);
        studio.history(false);
        let restored = studio.session.snapshot().document;
        assert_eq!(
            materials::list(&restored)["face"]
                .resolved(&restored)
                .unwrap()
                .roughness,
            materials::list(&doc)["face"]
                .resolved(&doc)
                .unwrap()
                .roughness
        );
        studio.history(true);
        let redone = studio.session.snapshot().document;
        assert_eq!(
            materials::list(&redone)["face"]
                .resolved(&redone)
                .unwrap()
                .roughness,
            0.27
        );
    }

    fn fill_preview_fixture_to_cap(d:&mut Document) {
        editor::feature(d,"composition-instances.v1");
        let mut c=editor::blank().composition().clone();c.layers.clear();c.layer_order.clear();
        while d.compositions.len()<32 {
            c.id=editor::unique_layer_id(d);c.name=format!("Unrelated comp {}",d.compositions.len());
            d.compositions.push(c.clone());
        }
        d.validate().unwrap();
    }

    #[test]
    fn shader_preview_document_detaches_from_full_project_and_only_copies_maps() {
        let (mut d,_,_,_)=fixture();
        let missing=ProjectItem{id:"unrelated-missing-image".into(),name:"Missing source unrelated to this shader".into(),
            kind:"image".into(),size:[16.,16.],color_linear:[1.;4],path:Some("/nonexistent/afs-preview-unrelated.png".into()),
            primitive:None,path_geometry:None,shape:None,duration:None};
        d.assets.push(missing);editor::feature(&mut d,"media-sources.v1");
        fill_preview_fixture_to_cap(&mut d);
        let before=d.clone();
        let (scratch,context)=preview_document(&d,&lighting::Surface::default()).unwrap();
        assert!(!context);assert_eq!(scratch.compositions.len(),1);assert!(scratch.assets.is_empty());
        assert!(scratch.composition().layers.is_empty());
        assert_eq!(d,before);scratch.validate().unwrap();
    }

    #[test]
    #[ignore="requires native GPU"]
    fn native_subsurface_swatch() {
        let doc=aetherflow_headless::editor::blank();
        let a=sphere_preview(&doc,lighting::Surface::default()).unwrap();
        let b=sphere_preview(&doc,lighting::Surface{subsurface:1.,..Default::default()}).unwrap();
        assert_ne!(a,b);
    }
    #[test]
    fn native_shader_previews_at_full_composition_capacity_mapped_glass_and_graph() {
        use aetherflow_headless::source_color::{self,Interpretation};
        let (mut d,_,_,mesh_id)=fixture();
        let temp=std::env::temp_dir().join(format!("afs-detached-shader-preview-{}",std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        let png=temp.join("checker.png");
        image::ImageBuffer::from_fn(16,16,|x,y|if (x/4+y/4)%2==0 {
            image::Rgba([225_u8,60,35,255])
        }else{image::Rgba([25_u8,190,220,255])}).save(&png).unwrap();
        d.assets.push(aetherflow_headless::media::import(&png,&temp,"detached-checker".into()).unwrap());
        editor::feature(&mut d,"media-sources.v1");
        source_color::set(&mut d,"detached-checker",Interpretation::DisplayP3).unwrap();
        let mut book=wf::read(&d).unwrap();
        let w=&mut book.workflows[0];
        let mut source=wf::new_node(w,"object");wf::bind(&d,&mut source,"detached-checker").unwrap();
        let sid=source.id.clone();w.nodes.push(source);
        // Actual workflow-image branch, not a direct item alias.
        let mut map=wf::new_node(w,"texture_maps");let mid=map.id.clone();map.inputs[0]=Some(wf::Link{node:sid.clone(),port:"Layer".into()});w.nodes.push(map);
        wf::connect_in_document(&d,w,&mesh_id,1,Some(wf::Link{node:sid,port:"Layer".into()})).unwrap();
        // Base color is bound to the exact P3 file-backed item. A normal map
        // reference uses the live graph output rather than a baked proxy.
        wf::store(&mut d,&book).unwrap();
        let material=Entry::Graph("shader-graph".into(),mesh_id.clone());
        let mapped=preview_surface(&d,&book,&material).unwrap();
        assert_eq!(mapped.texture.as_deref(),Some("detached-checker"));
        let mut graph=mapped.clone();graph.maps.workflow.insert("Normal".into(),format!("workflow:{mid}:Normal"));
        let mut glass=lighting::Surface{model:lighting::Model::MetallicRoughness,transmission:0.98,ior:1.5,roughness:0.04,color:[0.95,0.97,1.],..Default::default()};
        let plain=lighting::Surface::default();
        let expected:Vec<_>=[&plain,&mapped,&graph,&glass].into_iter().map(|s|sphere_preview(&d,s.clone()).unwrap()).collect();
        // The actual detached doc includes only the referenced map source and
        // preserves its interpretation; unreachable material/graph nodes are out.
        let (scratch,context)=preview_document(&d,&graph).unwrap();assert!(!context);assert_eq!(scratch.assets.len(),1);
        assert_eq!(scratch.assets[0].id,"detached-checker");assert_eq!(source_color::interpretation(&scratch,"detached-checker"),Interpretation::DisplayP3);
        let dependency=wf::read(&scratch).unwrap();assert_eq!(dependency.workflows[0].nodes.len(),2);
        d.assets.push(ProjectItem{id:"unrelated-broken-source".into(),name:"Unrelated broken".into(),kind:"image".into(),
            size:[16.,16.],color_linear:[1.;4],path:Some("/nonexistent/afs-detached-unrelated.png".into()),primitive:None,path_geometry:None,shape:None,duration:None});
        fill_preview_fixture_to_cap(&mut d);
        let frozen=d.clone();
        for (s,before) in [&plain,&mapped,&graph,&glass].into_iter().zip(expected.iter()) {
            let pixels=sphere_preview(&d,s.clone()).unwrap();
            assert_eq!(&pixels,before,"project load must not alter preview");
            assert!(pixels.chunks_exact(4).any(|p|p[3]>0),"actual rendered sphere coverage");
        }
        assert_eq!(d,frozen);
        assert_ne!(expected[0],expected[1]);assert_ne!(expected[1],expected[2]);assert_ne!(expected[0],expected[3]);
        glass.ior=1.33;
        // Glass is a real native optical surface, not a UI-painted placeholder.
        assert!(sphere_preview(&d,glass).unwrap().iter().any(|&x|x!=0));
        // Actual Shader panel at the full limit and after editing a shared
        // material. Pointer-select the named row, render through the native
        // worker, then check the live panel cache invalidates on edit/Undo.
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        studio.session=Session::new(d.clone()).unwrap();studio.selected=studio.session.snapshot().document.composition().layers[0].id.clone();studio.sync_fields();
        let ctx=egui::Context::default();
        let paint=|s:&mut Studio,events| {
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,650.))),events,..Default::default()},|ui|s.shader_panel(ui));
            out.textures_delta.clear();out
        };
        let out=paint(&mut studio,vec![]);
        fn row_point(shape:&egui::Shape)->Option<egui::Pos2>{
            match shape{
                egui::Shape::Text(t) if t.galley.text()=="Mesh Material"=>Some(t.pos+t.galley.size()*0.5),
                egui::Shape::Vec(children)=>children.iter().find_map(row_point),
                _=>None
            }
        }
        let row=out.shapes.iter().find_map(|shape|row_point(&shape.shape)).expect("visible mapped material row");
        for pressed in [true,false] {paint(&mut studio,vec![egui::Event::PointerMoved(row),egui::Event::PointerButton{pos:row,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        let wait=|studio:&mut Studio|{
            let start=std::time::Instant::now();
            loop {
                paint(studio,vec![]);
                if let Some(v)=studio.shader_previews.cache.get(&material){match v{PreviewResult::Ready(t)=>return t.id(),PreviewResult::Unavailable(e)=>panic!("Full project thumbnail unavailable: {e}")}}
                assert!(start.elapsed()<std::time::Duration::from_secs(15),"shader preview timed out");
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        };
        let first=wait(&mut studio);
        assert_eq!(studio.session.snapshot().document,d);
        let mut edited=d.clone();let mut new_book=wf::read(&edited).unwrap();let w=&mut new_book.workflows[0];let mesh=w.nodes.iter_mut().find(|n|n.id==mesh_id).unwrap();mesh.inputs[1]=None;mesh.inputs[6]=None;mesh.material.as_mut().unwrap().color=[0.02,0.9,0.1];wf::store(&mut edited,&new_book).unwrap();
        studio.apply(vec![Command::ReplaceDocument{document:edited.clone()}]);
        assert_ne!(wait(&mut studio),first);
        assert_ne!(sphere_preview(&edited,preview_surface(&edited,&wf::read(&edited).unwrap(),&material).unwrap()).unwrap(),expected[1]);
        studio.history(false);
        assert_eq!(studio.session.snapshot().document,d);
        assert_eq!(sphere_preview(&studio.session.snapshot().document,mapped).unwrap(),expected[1]);
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore="Optional actual signed Review17 acceptance artifact via AF_SHADER_PREVIEW_ACCEPTANCE"]
    fn native_shader_previews_exact_review17_acceptance_artifact(){
        let path=std::env::var_os("AF_SHADER_PREVIEW_ACCEPTANCE").expect("set AF_SHADER_PREVIEW_ACCEPTANCE to the read-only acceptance project");
        let doc=storage::open(std::path::Path::new(&path)).unwrap();
        assert_eq!(doc.compositions.len(),32);
        let before=doc.clone();let book=wf::read(&doc).unwrap();
        for (id,m) in materials::list(&doc) {
            let key=Entry::Text(id);
            let s=preview_surface(&doc,&book,&key).unwrap();
            let rgba=sphere_preview(&doc,s).unwrap_or_else(|e|panic!("{}: {e}",m.name));
            assert_eq!(rgba.len(),256*256*4);
            assert!(rgba.chunks_exact(4).any(|p|p[3]>0),"{} contains real sphere pixels",m.name);
        }
        assert_eq!(doc,before);
    }

    #[test]
    fn gpu_sphere_preview_respects_shader_and_live_map_connections() {
        let (mut doc, _, mat_id, mesh_id) = fixture();
        let graph_key = Entry::Graph("shader-graph".into(), mesh_id.clone());
        let prior = doc.clone();
        let base = sphere_preview(
            &doc,
            preview_surface(&doc, &wf::read(&doc).unwrap(), &graph_key).unwrap(),
        )
        .unwrap();
        assert_eq!(doc, prior);
        let pixel = |x: usize, y: usize| &base[(y * 256 + x) * 4..(y * 256 + x) * 4 + 4];
        assert_ne!(
            pixel(128, 128),
            pixel(0, 0),
            "native sphere must be visible"
        );
        let mut changed = wf::read(&doc).unwrap();
        changed.workflows[0]
            .nodes
            .iter_mut()
            .find(|n| n.id == mat_id)
            .unwrap()
            .material
            .as_mut()
            .unwrap()
            .color = [0.15, 0.75, 0.2];
        wf::store(&mut doc, &changed).unwrap();
        let green =
            sphere_preview(&doc, preview_surface(&doc, &changed, &graph_key).unwrap()).unwrap();
        assert_ne!(green, base);
        let dir = std::env::temp_dir().join(format!("afs-shader-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("map.png");
        image::ImageBuffer::from_fn(16, 16, |x, y| {
            if (x / 4 + y / 4) % 2 == 0 {
                image::Rgba([255u8, 80, 20, 255])
            } else {
                image::Rgba([10u8, 20, 250, 255])
            }
        })
        .save(&path)
        .unwrap();
        doc.assets
            .push(aetherflow_headless::media::import(&path, &dir, "preview-map".into()).unwrap());
        editor::feature(&mut doc, "media-sources.v1");
        let w = &mut changed.workflows[0];
        let mut node = wf::new_node(w, "object");
        wf::bind(&doc, &mut node, "preview-map").unwrap();
        let source = node.id.clone();
        w.nodes.push(node);
        wf::connect_in_document(
            &doc,
            w,
            &mesh_id,
            1,
            Some(wf::Link {
                node: source.clone(),
                port: "Layer".into(),
            }),
        )
        .unwrap();
        wf::store(&mut doc, &changed).unwrap();
        let mapped =
            sphere_preview(&doc, preview_surface(&doc, &changed, &graph_key).unwrap()).unwrap();
        assert_ne!(
            mapped, green,
            "linked image should change the rendered sphere"
        );
        assert_eq!(
            mapped,
            sphere_preview(
                &doc,
                preview_surface(&doc, &changed, &Entry::Text("face".into())).unwrap()
            )
            .unwrap()
        );
        // Apply each authored sampling change independently through the same
        // command path as Material Attributes. All graph links and geometry
        // must remain identical and both sphere and actual 3D text respond.
        let gpu_text = |d: &Document| {
            let f = aetherflow_headless::render::at_time_gpu_cancelable(
                d,
                aetherflow_headless::document::Time::new(0, 1).unwrap(),
                &|| false,
            )
            .unwrap();
            aetherflow_headless::export::gpu_image_bytes(
                &f,
                aetherflow_headless::export::ImageFormat::Png8,
                None,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap()
        };
        let before = gpu_text(&doc);
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = aetherflow_headless::session::Session::new(doc.clone()).unwrap();
        let shared = Entry::Graph("shader-graph".into(), mat_id.clone());
        for (name, mapping) in [
            (
                "offset",
                aetherflow_headless::mesh_texture::Mapping {
                    offset: [0.19, -0.12],
                    ..Default::default()
                },
            ),
            (
                "scale",
                aetherflow_headless::mesh_texture::Mapping {
                    scale: [1.7, 0.6],
                    ..Default::default()
                },
            ),
            (
                "rotation",
                aetherflow_headless::mesh_texture::Mapping {
                    rotation_degrees: 37.,
                    ..Default::default()
                },
            ),
        ] {
            let mut edit = load_edit(&doc, &changed, &shared).unwrap();
            let Edit::Graph { surface, .. } = &mut edit else {
                panic!()
            };
            surface.mapping = mapping;
            studio.apply(vec![command(&doc, &shared, &edit).unwrap()]);
            let edited = studio.session.snapshot().document;
            assert_ne!(
                gpu_text(&edited),
                before,
                "{name} must affect actual extruded text"
            );
            let graph = wf::read(&edited).unwrap();
            assert_ne!(
                sphere_preview(
                    &edited,
                    preview_surface(&edited, &graph, &graph_key).unwrap()
                )
                .unwrap(),
                mapped,
                "{name} must affect sphere"
            );
            assert_eq!(
                edited.compositions, doc.compositions,
                "{name} may not alter geometry or assignments"
            );
            assert_eq!(
                graph.workflows[0]
                    .nodes
                    .iter()
                    .map(|n| &n.inputs)
                    .collect::<Vec<_>>(),
                changed.workflows[0]
                    .nodes
                    .iter()
                    .map(|n| &n.inputs)
                    .collect::<Vec<_>>()
            );
            let reopened = Document::parse(&edited.serialize().unwrap()).unwrap();
            assert_eq!(gpu_text(&edited), gpu_text(&reopened));
            if name == "rotation" {
                let mut unversioned = edited.clone();
                unversioned
                    .required_features
                    .retain(|f| f != "texture-uv-rotation.v1");
                assert!(unversioned.validate().is_err());
            }
            studio.history(false);
            assert_eq!(studio.session.snapshot().document, doc);
            assert_eq!(gpu_text(&studio.session.snapshot().document), before);
            studio.history(true);
            assert_eq!(studio.session.snapshot().document, edited);
            studio.history(false);
        }
        use aetherflow_headless::mesh_texture::{Address, Mapping};
        let mut mapping = Mapping {
            address: Address::Transparent,
            scale: [1.4, 1.6],
            offset: [0.25, 0.39],
            ..Default::default()
        };
        let render_mapping = |mapping: Mapping| {
            let mut changed = changed.clone();
            changed.workflows[0]
                .nodes
                .iter_mut()
                .find(|n| n.id == mat_id)
                .unwrap()
                .material
                .as_mut()
                .unwrap()
                .mapping = mapping;
            let mut d = doc.clone();
            wf::store(&mut d, &changed).unwrap();
            (
                sphere_preview(&d, preview_surface(&d, &changed, &graph_key).unwrap()).unwrap(),
                gpu_text(&d),
            )
        };
        let neither = render_mapping(mapping.clone());
        mapping.set_repeat(0, true);
        assert_eq!(mapping.edge(0), Address::Repeat);
        assert_eq!(mapping.edge(1), Address::Transparent);
        let repeat_x = render_mapping(mapping.clone());
        mapping.set_repeat(0, false);
        mapping.set_repeat(1, true);
        assert_eq!(mapping.edge(0), Address::Transparent);
        assert_eq!(mapping.edge(1), Address::Repeat);
        let repeat_y = render_mapping(mapping.clone());
        assert_ne!(neither.0, repeat_x.0);
        assert_ne!(neither.0, repeat_y.0);
        assert_ne!(repeat_x.0, repeat_y.0);
        assert_ne!(neither.1, repeat_x.1);
        assert_ne!(neither.1, repeat_y.1);
        assert_ne!(repeat_x.1, repeat_y.1);
        // Albedo completely outside the non-repeating tile must reveal the
        // underlying PBR response and preserve the sphere's silhouette.
        let outside = render_mapping(Mapping {
            address: Address::Transparent,
            offset: [2., 2.],
            ..Default::default()
        });
        assert_eq!(outside.0, green);
        let mut with_data = changed.clone();
        let w = &mut with_data.workflows[0];
        for i in [2, 3, 4, 5] {
            wf::connect_in_document(
                &doc,
                w,
                &mesh_id,
                i,
                Some(wf::Link {
                    node: source.clone(),
                    port: "Image".into(),
                }),
            )
            .unwrap();
        }
        w.nodes
            .iter_mut()
            .find(|n| n.id == mat_id)
            .unwrap()
            .material
            .as_mut()
            .unwrap()
            .mapping = Mapping {
            address: Address::Transparent,
            offset: [2., 2.],
            ..Default::default()
        };
        let mut all_maps = doc.clone();
        wf::store(&mut all_maps, &with_data).unwrap();
        assert_eq!(
            sphere_preview(
                &all_maps,
                preview_surface(&all_maps, &with_data, &graph_key).unwrap()
            )
            .unwrap(),
            green,
            "uncovered data and normal channels must retain authored base shading"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn texture_transform_controls_paint_and_defaults_stay_legacy() {
        let ctx = egui::Context::default();
        let mut surface = lighting::Surface::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(440., 420.),
                )),
                ..Default::default()
            },
            |ui| texture_transform_fields(ui, &mut surface),
        );
        fn gather(shape: &egui::Shape, text: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => text.push(t.galley.text().to_owned()),
                egui::Shape::Vec(children) => {
                    for child in children {
                        gather(child, text)
                    }
                }
                _ => (),
            }
        }
        let mut text = Vec::new();
        for shape in &out.shapes {
            gather(&shape.shape, &mut text);
        }
        out.textures_delta.clear();
        for label in [
            "Texture Transform",
            "UV Offset",
            "UV Scale",
            "UV Rotation",
            "Repeat X",
            "Repeat Y",
            "Reset UV Transform",
        ] {
            assert!(
                text.iter().any(|t| t == label),
                "missing visible control {label}: {text:?}"
            );
        }
        assert_eq!(
            surface.mapping,
            aetherflow_headless::mesh_texture::Mapping::default()
        );
        let legacy: aetherflow_headless::mesh_texture::Mapping = serde_json::from_value(
            serde_json::json!({"address":"clamp","scale":[2.,3.],"offset":[0.1,0.2]}),
        )
        .unwrap();
        assert_eq!(legacy.transform([0.25, 0.5]), [0.6, 1.7]);
        assert!(!serde_json::to_value(&legacy)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("rotationDegrees"));
        let rotated = aetherflow_headless::mesh_texture::Mapping {
            rotation_degrees: 90.,
            ..Default::default()
        };
        let uv = rotated.transform([1., 0.5]);
        assert!((uv[0] - 0.5).abs() < 1e-12 && (uv[1] - 1.).abs() < 1e-12);
    }
    #[test]
    fn closed_normal_displacement_direct_shader_controls_do_not_change_authored_surface_on_paint(){
        let (mut doc,id)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let root=std::env::temp_dir().join(format!("closed-displacement-ui-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let png=root.join("Relief.png");image::GrayImage::from_pixel(4,4,image::Luma([192])).save(&png).unwrap();
        doc.assets.push(aetherflow_headless::media::import(&png,&root,"height-fixture".into()).unwrap());
        let mut surface=lighting::Surface{model:lighting::Model::MetallicRoughness,..Default::default()};
        surface.maps.height=Some("height-fixture".into());
        surface.maps.displacement_direction=lighting::DisplacementDirection::ClosedSurfaceNormal;
        surface.maps.displacement=0.1;
        let before=surface.clone();let ctx=egui::Context::default();
        let out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(400.,260.))),..Default::default()},|ui|direct_relief_fields(ui,&doc,&id,&mut surface));
        fn gather(shape:&egui::Shape,text:&mut Vec<String>){match shape{egui::Shape::Text(t)=>text.push(t.galley.text().to_owned()),egui::Shape::Vec(v)=>for child in v{gather(child,text)},_=>()}}
        let mut text=Vec::new();for shape in &out.shapes{gather(&shape.shape,&mut text)}
        for label in ["Geometry Displacement","Height source","Direction","Closed outward normal","Amount"]{
            assert!(text.iter().any(|x|x==label),"missing direct relief control {label}: {text:?}");
        }
        assert_eq!(surface,before);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn preview_split_and_stale_worker_results() {
        for width in [300., 900.] {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 500.));
            let (list, preview, divider, attrs) = shader_rects(rect, false, 0.44);
            assert!(!list.intersects(preview));
            assert_eq!(preview.bottom(), divider.top());
            assert_eq!(divider.bottom(), attrs.top());
            assert!(attrs.width() > 100. && attrs.height() > 60.);
            let (_, full, _, _) = shader_rects(rect, true, 0.3);
            assert_eq!(full.width(), rect.width());
        }
        let mut cache = PreviewCache::default();
        cache.revision=(1,1);
        let (tx, rx) = mpsc::channel();
        let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        cache.job = Some(PreviewJob {
            revision: (1, 1),
            key: Entry::Text("a".into()),
            receiver: rx,
            cancel:cancel.clone(),
        });
        cache.poll(&egui::Context::default(), (1,2));
        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
        assert!(cache.job.is_some(),"prior worker remains in flight");
        tx.send(Err("stale".into())).unwrap();
        cache.poll(&egui::Context::default(), (1, 2));
        assert!(cache.cache.is_empty() && cache.job.is_none());

    }

    #[test]
    fn assigned_material_card_native_pointer_scope_assignment_removal_and_undo(){
        use super::super::properties_layout::{self as layout,Section};
        let (d,a)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let(mut d,b)=aetherflow_headless::primitives::add(&d,"sphere").unwrap();
        editor::materialize_sources(&mut d).unwrap();
        d=materials::set(&d,"card-cherry",Some(materials::Material{name:"Card Cherry".into(),surface:lighting::Surface{color:[0.9,0.03,0.1],..Default::default()},graph:None})).unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d.clone()).unwrap();s.select_layer(&a);s.sync_fields();
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        fn find(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{match shape{
            egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),
            egui::Shape::Vec(v)=>v.iter().find_map(|s|find(s,label)),_=>None
        }}
        let frame=|s:&mut Studio,events:Vec<egui::Event>,seed:bool|{
            let snap=s.session.snapshot();
            if seed{
                // No GPU in this UI-only gate. Real native shader preview
                // generation remains covered by its existing integration test.
                s.shader_previews.revision=(snap.session_id,snap.revision);
                s.shader_previews.cache.clear();
                for row in rows(&snap.document,&wf::read(&snap.document).unwrap()){
                    s.shader_previews.cache.insert(row.key,PreviewResult::Unavailable("UI material card fixture".into()));
                }
            }else{s.shader_previews.cache.clear();}
            let id=s.selected.clone();
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(540.,1500.))),events,..Default::default()},|ui|{
                s.properties_material(ui,&id);
            });out.textures_delta.clear();out
        };
        let painted=|out:&egui::FullOutput,label:&str|out.shapes.iter().find_map(|s|find(&s.shape,label));
        let click=|s:&mut Studio,p:egui::Pos2|{
            for pressed in [true,false]{frame(s,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],true);}
            frame(s,vec![],true)
        };
        let scope_a=s.properties_layer_scope(&a);
        let closed=frame(&mut s,vec![],false);
        assert!(!layout::section_geometry(&ctx,&scope_a,Section::AssignedMaterial).unwrap().2);
        assert!(painted(&closed,"Assign Material…").is_none());assert!(s.shader_previews.job.is_none());
        let header=layout::section_geometry(&ctx,&scope_a,Section::AssignedMaterial).unwrap().1.center();
        let open=click(&mut s,header);
        assert!(layout::section_geometry(&ctx,&scope_a,Section::AssignedMaterial).unwrap().2);
        assert!(painted(&open,"Material Attributes").is_some());
        let revision=s.session.revision();assert_eq!(s.session.document(),&d);
        s.select_layer(&b);
        let other=frame(&mut s,vec![],false);let scope_b=s.properties_layer_scope(&b);
        assert!(!layout::section_geometry(&ctx,&scope_b,Section::AssignedMaterial).unwrap().2);
        assert!(painted(&other,"Assign Material…").is_none()&&s.shader_previews.job.is_none());
        s.select_layer(&a);let open=frame(&mut s,vec![],true);
        assert!(layout::section_geometry(&ctx,&scope_a,Section::AssignedMaterial).unwrap().2);
        let dropdown=painted(&open,"Assign Material…").unwrap();
        let choices=click(&mut s,dropdown);
        let choice=painted(&choices,"Card Cherry").expect("actual assigned material picker entry");
        let assigned=click(&mut s,choice);
        assert_eq!(s.session.revision(),revision+1);
        assert_eq!(s.session.document().composition().layers.iter().find(|l|l.id==a).unwrap().material.as_deref(),Some("card-cherry"));
        assert_eq!(s.session.document().composition().layers.iter().find(|l|l.id==b),d.composition().layers.iter().find(|l|l.id==b));
        let assigned_doc=s.session.snapshot().document;
        assert_eq!(Document::parse(&assigned_doc.serialize().unwrap()).unwrap(),assigned_doc);
        let remove=painted(&assigned,"Remove Material").unwrap();
        click(&mut s,remove);assert_eq!(s.session.revision(),revision+2);
        assert_eq!(s.session.document().composition().layers.iter().find(|l|l.id==a).unwrap().material.as_deref(),Some(materials::DEFAULT_ID));
        assert!(materials::get(s.session.document(),"card-cherry").is_some());
        s.history(false);assert_eq!(s.session.document(),&assigned_doc);
        s.history(false);assert_eq!(s.session.document(),&d);
        frame(&mut s,vec![],true);let header=layout::section_geometry(&ctx,&scope_a,Section::AssignedMaterial).unwrap().1.center();
        click(&mut s,header);let closed=frame(&mut s,vec![],false);
        assert!(!layout::section_geometry(&ctx,&scope_a,Section::AssignedMaterial).unwrap().2);
        assert!(painted(&closed,"Material Attributes").is_none()&&s.shader_previews.job.is_none());
        assert_eq!(s.session.document(),&d);
    }

    #[test]
    fn properties_uses_shared_preview_and_region_material_editor() {
        let (mut doc, text_id, mat_id, mesh_id) = fixture();
        // Different explicit shared material on sides, leaving the back and
        // bevel inherited. Named regions must retain their exact assignments.
        let side = materials::Material {
            name: "Oxidized Metal".into(),
            surface: lighting::Surface {
                color: [0.3, 0.15, 0.05],
                emission: 42.,
                model: lighting::Model::MetallicRoughness,
                ..Default::default()
            },
            graph: None,
        };
        doc = materials::set(&doc, "side", Some(side)).unwrap();
        let mut extrusion = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == text_id)
            .unwrap()
            .extrusion
            .clone()
            .unwrap();
        extrusion.materials[2] = Some("side".into());
        doc = text3d::set(&doc, &text_id, Some(extrusion.clone())).unwrap();
        let (mut doc, sphere_id) = aetherflow_headless::primitives::add(&doc, "sphere").unwrap();
        let mut bright = lighting::surface(&doc, &sphere_id).unwrap();
        bright.emission = 68.;
        let light = lighting::light(&doc);
        lighting::set(&mut doc, &sphere_id, bright, light).unwrap();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = aetherflow_headless::session::Session::new(doc.clone()).unwrap();
        studio.select_layer(&text_id);
        studio.sync_fields();
        let ctx = egui::Context::default();
        fn gather(
            shape: &egui::Shape,
            text: &mut Vec<String>,
            positions: &mut std::collections::BTreeMap<String, egui::Pos2>,
        ) {
            match shape {
                egui::Shape::Text(t) => {
                    let value = t.galley.text().to_owned();
                    positions.insert(value.clone(), t.pos + t.galley.size() * 0.5);
                    text.push(value);
                }
                egui::Shape::Vec(children) => {
                    for c in children {
                        gather(c, text, positions)
                    }
                }
                _ => (),
            }
        }
        let positions = std::cell::RefCell::new(std::collections::BTreeMap::new());
        let render_events = |s: &mut Studio, browser: bool, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 2000.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if browser {
                        s.shader_panel(ui);
                    } else {
                        s.inspector_ui(ui);
                    }
                },
            );
            let mut labels = Vec::new();
            positions.borrow_mut().clear();
            for shape in &out.shapes {
                gather(&shape.shape, &mut labels, &mut positions.borrow_mut());
            }
            out.textures_delta.clear();
            labels
        };
        let render = |s: &mut Studio, browser: bool| render_events(s, browser, vec![]);
        let click = |s: &mut Studio, label: &str| {
            let pos = *positions
                .borrow()
                .get(label)
                .unwrap_or_else(|| panic!("Missing widget {label}"));
            for pressed in [true, false] {
                render_events(
                    s,
                    false,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            render(s, false)
        };
        // The Properties template now opens per-layer material cards deliberately.
        super::properties_layout::set_section_open_for_test(&ctx,&studio.properties_layer_scope(&text_id),super::properties_layout::Section::AssignedMaterial,true);
        let face = Entry::Graph("shader-graph".into(),mesh_id);
        let wait_preview = |s: &mut Studio, key: &Entry| {
            let started = std::time::Instant::now();
            loop {
                let labels = render(s, false);
                if let Some(result) = s.shader_previews.cache.get(key) {
                    match result {
                        PreviewResult::Ready(texture) => return (texture.id(), labels),
                        PreviewResult::Unavailable(e) => panic!("Assigned sphere unavailable: {e}"),
                    }
                }
                assert!(
                    started.elapsed() < std::time::Duration::from_secs(10),
                    "Assigned preview worker timed out"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        let (texture, labels) = wait_preview(&mut studio, &face);
        for label in [
            "▾  Assigned Material",
            "Front — Mesh Material",
            "Material Attributes",
            "UV Rotation",
            "Repeat X",
            "Repeat Y",
            "Material values update live · Cmd+Z to undo",
        ] {
            assert!(
                labels.iter().any(|x| x == label),
                "Missing Properties label {label}"
            );
        }
        // Open the real dropdown and choose a different assigned region
        // using pointer events, not injected selection state.
        let choices = click(&mut studio, "Front — Mesh Material");
        assert!(
            choices.iter().any(|x| x == "Sides — Oxidized Metal"),
            "dropdown did not expose the named side assignment"
        );
        click(&mut studio, "Sides — Oxidized Metal");
        let (side_texture, side_labels) = wait_preview(&mut studio, &Entry::Text("side".into()));
        assert_ne!(side_texture, texture);
        assert!(side_labels.iter().any(|x| x == "Sides — Oxidized Metal"));
        assert_eq!(
            materials::list(studio.session.document())["side"]
                .surface
                .emission,
            42.
        );
        let choices = click(&mut studio, "Sides — Oxidized Metal");
        assert!(choices.iter().any(|x| x == "Front — Mesh Material"));
        click(&mut studio, "Front — Mesh Material");
        let (switched, _) = wait_preview(&mut studio, &face);
        assert_eq!(switched, texture);
        // The Shader browser opens the same named material; it must reuse the
        // exact texture handle, not queue a duplicate rendering path.
        render(&mut studio, true);
        match &studio.shader_previews.cache[&face] {
            PreviewResult::Ready(t) => assert_eq!(t.id(), texture),
            _ => panic!(),
        }
        let book = wf::read(&doc).unwrap();
        let key = Entry::Graph("shader-graph".into(), mat_id);
        let mut edit = load_edit(&doc, &book, &key).unwrap();
        let Edit::Graph { surface, .. } = &mut edit else {
            panic!()
        };
        surface.color = [0.8, 0.1, 0.2];
        studio.apply(vec![command(&doc, &key, &edit).unwrap()]);
        let (changed, _) = wait_preview(&mut studio, &face);
        assert_ne!(changed, texture);
        let edited = studio.session.snapshot().document;
        assert_eq!(
            edited
                .composition()
                .layers
                .iter()
                .find(|l| l.id == text_id)
                .unwrap()
                .extrusion
                .as_ref()
                .unwrap()
                .materials,
            extrusion.materials
        );
        studio.history(false);
        assert_eq!(studio.session.snapshot().document, doc);
        let (restored, _) = wait_preview(&mut studio, &face);
        assert_ne!(restored, changed);
        studio.select_layer(&sphere_id);
        studio.sync_fields();
        super::properties_layout::set_section_open_for_test(&ctx,&studio.properties_layer_scope(&sphere_id),super::properties_layout::Section::AssignedMaterial,true);
        let (_, labels) = wait_preview(&mut studio, &Entry::Layer(sphere_id));
        assert!(labels.iter().any(|x| x.ends_with("Assigned Material")));
        assert!(labels.iter().any(|x| x == "UV Rotation"));
        let layer = studio.selected.clone();
        assert_eq!(
            lighting::surface(studio.session.document(), &layer)
                .unwrap()
                .emission,
            68.
        );
        // Native commands permit legacy per-layer/text values to 100;
        // graph material validation remains bounded by its existing schema.
        let mut direct = lighting::surface(studio.session.document(), &layer).unwrap();
        direct.emission = 100.;
        assert!(command(
            studio.session.document(),
            &Entry::Layer(layer),
            &Edit::Layer(direct)
        )
        .is_ok());
        let mut named = materials::list(studio.session.document())["side"].clone();
        named.surface.emission = 100.;
        assert!(command(
            studio.session.document(),
            &Entry::Text("side".into()),
            &Edit::Text(named)
        )
        .is_ok());
        let mut graph_edit = load_edit(&doc, &book, &key).unwrap();
        if let Edit::Graph { surface, .. } = &mut graph_edit {
            surface.emission = 9.;
        }
        assert!(command(&doc, &key, &graph_edit).is_err());
    }
    #[test]
    fn shader_window_toggle_dock_and_float_route() {
        let (doc, _, _, _) = fixture();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = aetherflow_headless::session::Session::new(doc.clone()).unwrap();
        studio.ux.prefs = Default::default();
        studio.toggle_authoring_panel("shaders");
        assert!(studio
            .panel_visibility()
            .iter()
            .any(|(key, _, open)| key == "shaders" && *open));
        let ctx = egui::Context::default();
        let render = |s: &mut Studio| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1500., 1000.),
                    )),
                    ..Default::default()
                },
                |ui| s.docked_workspace(ui, &ctx, &doc, 96),
            );
            out.textures_delta.clear();
        };
        studio.dock_panel_edge("Shaders", "right");
        render(&mut studio);
        render(&mut studio);
        assert!(studio.ux.panel_regions.contains_key("Shaders"));
        studio.dock_panel_edge("Shaders", "floating");
        render(&mut studio);
        assert!(studio.ux.panel_regions.contains_key("Shaders"));
        studio.toggle_authoring_panel("shaders");
        render(&mut studio);
        assert!(!studio.ux.panel_regions.contains_key("Shaders"));
    }
}

#[cfg(test)]
mod exact_review47_material_preview_regressions {
    use super::*;
    fn source()->Document{
        let path=std::env::var("AFS_REVIEW47_STONE_FIXTURE").expect("set exact portable project path");
        aetherflow_headless::storage::open(std::path::Path::new(&path)).expect("open exact artist project")
    }
    fn material(doc:&Document,id:&str)->(lighting::Surface,materials::GraphSource){
        let m=materials::get(doc,id).expect("named material");(m.resolved(doc).unwrap(),m.graph.unwrap())
    }
    #[test]
    #[ignore="requires original portable Review47 artist fixture; no GPU"]
    fn exact_two_closed_height_graphs_keep_identity_and_native_height(){
        let doc=source();let before=serde_json::to_vec(&doc).unwrap();
        for id in ["grainBalanced-h-stone-1-2","procedural-fine-grain-relief"]{
            let (surface,graph)=material(&doc,id);let amount=surface.maps.displacement;assert!(amount>0.);
            let preview=shader_preview_scene(&doc,surface,Some(graph.clone())).unwrap();
            let layer=preview.composition().layers.iter().find(|l|l.scene_3d&&l.material.is_some()).unwrap();
            assert_eq!(materials::get(&preview,layer.material.as_deref().unwrap()).unwrap().graph,Some(graph));
            assert_eq!(lighting::surface(&preview,&layer.id).unwrap().maps.displacement,amount);
            assert_eq!(preview.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap().primitive.as_ref().unwrap().kind,"cube");
            preview.validate().unwrap();
        }
        assert_eq!(serde_json::to_vec(&doc).unwrap(),before);
    }
    #[test]
    #[ignore="requires Metal and exact portable Review47 artist fixture"]
    fn exact_two_closed_height_graphs_native_shader_cache_user_route(){
        let _effects=enable_review47_stone_effects_for_tests();
        let doc=source();let book=wf::read(&doc).unwrap();let ctx=egui::Context::default();let mut cache=PreviewCache::default();
        cache.revision=(1,1);
        for id in ["grainBalanced-h-stone-1-2","procedural-fine-grain-relief"]{
            let (_,graph)=material(&doc,id);let key=Entry::Graph(graph.workflow,graph.node);
            cache.request(&ctx,&doc,&book,&key);
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(120);
            loop{cache.poll(&ctx,(1,1));if let Some(result)=cache.cache.get(&key){match result{PreviewResult::Ready(_)=>break,PreviewResult::Unavailable(e)=>panic!("{id}: {e}")}}
                assert!(std::time::Instant::now()<deadline,"native thumbnail deadline for {id}");std::thread::sleep(std::time::Duration::from_millis(20));}
        }
    }
}

#[cfg(test)]
mod workflow_surface_optical_eligibility_tests{
 use super::*;
 #[test]
 fn actual_shader_numeric_controls_use_range_appropriate_pointer_scaling(){
  for field in ["Roughness","Metallic","Red path"]{
   let mut s=lighting::Surface{model:lighting::Model::MetallicRoughness,roughness:0.,metallic:0.,subsurface:if field=="Red path"{0.5}else{0.},scatter_radius:[0.1,10.,5.],..Default::default()};
   let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
   let draw=|s:&mut lighting::Surface,mut events:Vec<egui::Event>,modifiers|{events.insert(0,egui::Event::ModifiersChanged(modifiers));let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,900.))),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|workflow_surface_fields(ui,s,true,true,false));});out.textures_delta.clear();};
   let hook=if field=="Metallic"{egui::Id::new("shaded-thumbnail-metallic-control")}else{egui::Id::new(("shader-live-field-test",field))};
   let value=|s:&lighting::Surface|match field{"Roughness"=>s.roughness,"Metallic"=>s.metallic,_=>s.scatter_radius[0]};
   let drag=|s:&mut lighting::Surface,delta:f32,mods:egui::Modifiers,expected:f64|{
    draw(s,vec![],egui::Modifiers::NONE);draw(s,vec![],egui::Modifiers::NONE);
    let p=ctx.data(|d|d.get_temp::<egui::Rect>(hook)).unwrap().center();let q=p+egui::vec2(delta,0.);
    let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:mods};
    let old=value(s);draw(s,vec![egui::Event::PointerMoved(p),button(p,true)],mods);assert_eq!(value(s),old,"press alone never jumps");
    draw(s,vec![egui::Event::PointerMoved(q)],mods);assert!((value(s)-expected).abs()<1e-8,"{field} held drag expected {expected}, got {}",value(s));
    draw(s,vec![button(q,false)],mods);assert!((value(s)-expected).abs()<1e-8,"release no extra delta");
   };
   if field=="Red path"{
    drag(&mut s,100.,egui::Modifiers::NONE,100.1);
    drag(&mut s,100.,egui::Modifiers{alt:true,..Default::default()},1100.1);
    drag(&mut s,20.,egui::Modifiers{shift:true,..Default::default()},1102.1);
   }else{
    drag(&mut s,20.,egui::Modifiers::NONE,0.1);
    drag(&mut s,20.,egui::Modifiers{shift:true,..Default::default()},0.11);
    drag(&mut s,200.,egui::Modifiers::NONE,1.);
   }
  }
 }

 #[test]
 fn actual_workflow_mapped_subsurface_is_editable_but_fast_raster_preserves_values(){
  for (maps,advanced) in [(true,true),(false,false)]{
   let mut s=lighting::Surface{model:lighting::Model::MetallicRoughness,..Default::default()};
   let original=s.clone();let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
   let draw=|s:&mut lighting::Surface,events|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(650.,850.))),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|workflow_surface_fields(ui,s,maps,advanced,maps));});};
   draw(&mut s,vec![]);draw(&mut s,vec![]);
   let p=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("shader-live-field-test","Subsurface")))).unwrap().center();let q=p+egui::vec2(60.,0.);
   let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
   draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);draw(&mut s,vec![egui::Event::PointerMoved(q)]);draw(&mut s,vec![button(q,false)]);if maps&&advanced{assert!(s.subsurface>0.); }else{assert_eq!(s,original);}
   if !advanced{s.subsurface=0.5;let stored=s.clone();draw(&mut s,vec![]);assert_eq!(s,stored,"Fast Raster preserves authored optical settings");}
  }
 }
}

#[cfg(test)]
mod material_instance_variation_pointer_tests{
 use super::*;
 #[test]
 fn native_assigned_material_instance_pointer_apply_reset_one_undo(){
  use super::super::properties_layout::{self as layout,Section};
  let stock=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").unwrap());
  aetherflow_headless::plugin_api::configure_external_effects(stock,std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into()])).unwrap();
  let(mut d,owner)=aetherflow_headless::primitives::add(&aetherflow_headless::editor::blank(),"cube").unwrap();
  let mut w=wf::new_workflow("variant-master","Variant master");w.width=64;w.height=64;
  let mut noise=wf::new_node(&w,"effect:com.aetherflow.builtin.voronoi-noise");noise.name="Stone Noise".into();let nid=noise.id.clone();w.nodes.push(noise);
  let mut mat=wf::new_node(&w,"material");let mid=mat.id.clone();mat.inputs[0]=Some(wf::Link{node:nid.clone(),port:"Image".into()});let surface=mat.material.clone().unwrap();w.nodes.push(mat);wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
  d=materials::set(&d,"native-variation-master",Some(materials::Material{name:"Variant master".into(),surface,graph:Some(materials::GraphSource{workflow:w.id.clone(),node:mid})})).unwrap();d=materials::assign(&d,&[owner.clone()],None,"native-variation-master").unwrap();
  let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(d.clone()).unwrap();s.select_layer(&owner);s.sync_fields();
  let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
  fn find(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{match shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),egui::Shape::Vec(v)=>v.iter().find_map(|s|find(s,label)),_=>None}}
  let frame=|s:&mut Studio,events:Vec<egui::Event>|{
    let snap=s.session.snapshot();s.shader_previews.revision=(snap.session_id,snap.revision);s.shader_previews.cache.clear();
    for row in rows(&snap.document,&wf::read(&snap.document).unwrap()){s.shader_previews.cache.insert(row.key,PreviewResult::Unavailable("CPU pointer fixture".into()));}
    let id=s.selected.clone();ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(700.,1900.))),events,..Default::default()},|ui|s.properties_material(ui,&id))
  };
  let painted=|o:&egui::FullOutput,label:&str|o.shapes.iter().find_map(|s|find(&s.shape,label));
  let click=|s:&mut Studio,p:egui::Pos2|{for pressed in [true,false]{frame(s,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}frame(s,vec![])};
  frame(&mut s,vec![]);let scope=s.properties_layer_scope(&owner);let header=layout::section_geometry(&ctx,&scope,Section::AssignedMaterial).unwrap().1.center();let open=click(&mut s,header);
  let inner=painted(&open,"Material Instance").expect("actual native Material Instance card");let expanded=click(&mut s,inner);
  let seed=painted(&expanded,"Stone Noise · seed").expect("actual upstream seed control");let selected=click(&mut s,seed);
  assert_eq!(s.session.document(),&d);let apply=painted(&selected,"Apply variation").unwrap();let committed=click(&mut s,apply);
  let after=s.session.snapshot();assert_eq!(after.revision,1);assert!(aetherflow_headless::material_instance_variation::get(&after.document,&owner).unwrap().parameters.contains_key(&nid));assert_eq!(wf::read(&d).unwrap(),wf::read(&after.document).unwrap());
  let reset=painted(&committed,"Reset to master").unwrap();click(&mut s,reset);assert!(aetherflow_headless::material_instance_variation::get(s.session.document(),&owner).is_none());s.history(false);assert_eq!(s.session.document(),&after.document);s.history(false);assert_eq!(s.session.document(),&d);
 }
}
