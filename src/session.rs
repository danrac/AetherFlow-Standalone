use crate::{
    document::{Document, Time, Track},
    error, Result,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
pub mod scoped;
static SESSION_ID: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub session_id: u64,
    pub revision: u64,
    pub document: Document,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    TimelineGroup {composition:String,edit:crate::timeline_groups::Edit},
    SetEditorialProxyOriginal {
        proxy: String,
        original: Option<String>,
    },
    CreateEditablePath {
        composition: String,
        asset: Box<crate::document::ProjectItem>,
        layer: Box<crate::document::Layer>,
        replace: bool,
    },
    ReassignLayerSource {
        composition: String,
        layer: String,
        source: String,
    },
    CreativeLayer {
        composition: String,
        layer: String,
        setting: crate::creative::LayerSetting,
    },
    InComposition {
        composition: String,
        command: Box<Command>,
    },
    CreateEditableText {
        composition: String,
        layer: Box<crate::document::Layer>,
        asset: Box<crate::creative::TextAsset>,
        #[serde(default)]
        replace: bool,
    },
    CreateNativeNull{composition:String,layer_id:String,asset_id:String,name:String,spatial:bool},
    SetAnchor3d{composition:String,layer:String,anchor:[f64;3],time:Time},
    SetRigging{composition:String,layer:String,constraints:Vec<crate::rigging::Constraint>},
    SetTwoBoneIk{composition:String,layer:String,constraint:Option<crate::ik::Constraint>},
    SetCubeUvPlacement{composition:String,layer:String,placements:Vec<crate::uv_placement::Placement>},
    ParentLayer {
        composition: String,
        layer: String,
        parent: Option<String>,
        time: Time,
    },
    CreativeCameraDofMethod{composition:String,layer:String,method:crate::scene_render_settings::DepthOfFieldMethod},
    CreativeRenderSettings {
        composition:String,
        settings:crate::creative::scene_controls::RenderSettingsPatch,
    },
    CreativeMappedTextMaterial {
        composition:String,
        material:Box<crate::creative::scene_controls::MappedTextMaterial>,
    },
    CreativeSurfaceSettings {
        composition:String,
        layer:String,
        settings:Box<crate::creative::scene_controls::SurfacePatch>,
    },
    CreativeLightLinkGroup{composition:String,settings:Box<crate::light_linking::Create>,group_id:String},
    CreativeCurve3d{composition:String,settings:Box<crate::creative::curve3d::Settings>,edit:bool},
    CreativeGraphMaterial{composition:String,settings:Box<crate::creative::graph_material::Settings>,workflow_id:String},
    CreativeAssignExistingMaterial{composition:String,material_id:String,layers:Vec<String>},
    CreativeMaterialInstanceVariation{composition:String,layer:String,value:Option<crate::material_instance_variation::Variation>},
    CreativeEditDeformation{composition:String,layer:String,asset_id:String,expected_source:String,expected_base:String,steps:Vec<crate::deformation::Step>},
    CreativeWorkflowEditAuthorizedExisting{composition:String,edit:Box<crate::creative::workflow::Edit>},
    CreativeWorkflowEdit{composition:String,edit:Box<crate::creative::workflow::Edit>},
    CreativeAttachStoneGraph{composition:String,layer:String,asset_id:String,expected_source:String,expected_base:crate::stone_modifiers::Source},
    CreativeEditRoundedEdgeRelief{composition:String,layer:String,asset_id:String,expected_source:String,expected_solid:crate::profile_solid::Solid,enabled:bool,linear_levels:Option<[u8;2]>},
    CreativeEditStoneModifiers{composition:String,layer:String,asset_id:String,expected_source:String,expected_base:crate::stone_modifiers::Source,steps:Vec<crate::stone_modifiers::Step>},
    CreativeProceduralHeight{
        composition:String,
        layer:String,
        settings:Box<crate::creative::procedural_height::Settings>,
        workflow_id:String,
    },
    SetCreativeStack {
        composition: String,
        layer: String,
        masks: Option<Vec<crate::document::Mask>>,
        effects: Option<Vec<crate::document::Effect>>,
    },
    DuplicateComposition {
        source: String,
        id: String,
        name: String,
    },
    RepairLowerThirdMasks {
        binding: crate::production::Binding,
        composition: String,
    },
    FitLowerThird {
        binding: crate::production::Binding,
        composition: String,
    },
    CreateComposition {
        id: String,
        name: String,
        width: u32,
        height: u32,
        fps: Time,
        duration: Time,
    },
    UpdateComposition {
        composition: String,
        patch: scoped::CompositionPatch,
    },
    RenameLayer {
        composition: String,
        layer: String,
        name: String,
    },
    SetLayerShape {
        composition: String,
        layer: String,
        shape: Option<crate::document::Shape>,
    },
    SetMaskShape {
        composition: String,
        layer: String,
        mask: String,
        shape: crate::document::Shape,
    },
    SetTextContent {
        value: crate::text::ContentEdit,
    },
    AddSceneLight {
        kind: crate::scene_lights::Kind,
    },
    LightSettings {
        layer: String,
        value: crate::scene_lights::Source,
    },
    AddLightController {},
    Transform3d {
        layer: String,
        position: [f64; 3],
        rotation: [f64; 3],
        scale: [f64; 3],
    },
    MaterialInstanceVariation{layer:String,value:Option<crate::material_instance_variation::Variation>},
    Material {
        layer: String,
        surface: crate::lighting::Surface,
        light: crate::lighting::Light,
    },
    SceneSamples {
        samples: u32,
    },
    TextMaterial {
        id: String,
        value: Option<crate::text3d::materials::Material>,
    },
    TextExtrusion {
        layer: String,
        value: Option<crate::text3d::Extrusion>,
    },
    CameraFromView {
        view: crate::editor_camera::Navigation,
    },
    CameraSolveApply {
        result: crate::camera_solve::Solve,
    },
    ActivateCamera {
        layer: Option<String>,
    },
    ProfileSolid { solid:crate::profile_solid::Solid },
    ModelCube { source:String,steps:Vec<crate::quad_model::Step> },
    ExtrudeShape { shape:String, depth:f64 },
    AddPrimitive {
        kind: String,
    },
    CreateNativeObject3d { object: Box<crate::primitives::ObjectSpec> },
    Expression {
        layer: String,
        property: String,
        value: Option<crate::expressions::Expression>,
    },
    Channels {
        layer: String,
        property: String,
        value: serde_json::Value,
        time: Time,
        force_key: bool,
    },
    Property {
        layer: String,
        property: String,
        value: serde_json::Value,
    },
    CompositionSettings {
        name: String,
        width: u32,
        height: u32,
        fps: Time,
        duration: Time,
    },
    LayerOrder {
        value: Vec<String>,
    },
    RemoveTrack {
        layer: String,
        property: String,
    },
    ReplaceDocument {
        document: Document,
    },
    AddSolid {
        value: Box<crate::document::Layer>,
    },
    RemoveLayer {
        layer: String,
    },
    Name {
        layer: String,
        value: String,
    },
    Color {
        layer: String,
        value: [f64; 4],
    },
    Size {
        layer: String,
        value: [f64; 2],
    },
    Visible {
        layer: String,
        value: bool,
    },
    Solo {
        layer: String,
        value: bool,
    },
    ScaleLink {
        layer: String,
        linked: bool,
    },
    Position {
        layer: String,
        value: [f64; 2],
    },
    Opacity {
        layer: String,
        value: f64,
    },
    Track {
        layer: String,
        value: Track,
    },
}
#[derive(Clone)]
struct Change {
    group: Option<u64>,
    label: String,
    before: Document,
    after: Document,
}
pub const HISTORY_LIMIT: usize = 64;
#[derive(Clone, Debug, serde::Serialize)]
pub struct History {
    pub revision: u64,
    pub current: usize,
    pub limit: usize,
    pub actions: Vec<String>,
}
/// The owner exposes cloned snapshots, never mutable references into its state.
pub struct Session {
    id: u64,
    revision: u64,
    document: Arc<Document>,
    undo: Vec<Change>,
    redo: Vec<Change>,
    saved: Option<Document>,
}
impl Session {
    pub fn new(document: Document) -> Result<Self> {
        document.validate()?;
        Ok(Self {
            id: SESSION_ID.fetch_add(1, Ordering::Relaxed),
            revision: 0,
            document: Arc::new(document),
            undo: vec![],
            redo: vec![],
            saved: None,
        })
    }
    pub fn activate(&mut self, id: &str) -> Result<()> {
        if !self.document.compositions.iter().any(|c| c.id == id) {
            return Err(error("MISSING_OBJECT", id, "composition not found"));
        }
        if self.document.composition().id != id {
            Arc::make_mut(&mut self.document).active_composition = Some(id.into());
            self.revision = self.next_revision()?;
        }
        Ok(())
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            session_id: self.id,
            revision: self.revision,
            document: self.document.as_ref().clone(),
        }
    }
    /// Read the current document on the session owner thread without cloning it.
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Share the immutable current revision with UI work that can change the session.
    pub fn shared_document(&self) -> Arc<Document> {
        Arc::clone(&self.document)
    }

    /// Return the stable identity for this editing session without cloning its document.
    pub fn session_id(&self) -> u64 {
        self.id
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn history(&self) -> History {
        History {
            revision: self.revision,
            current: self.undo.len(),
            limit: HISTORY_LIMIT,
            actions: self
                .undo
                .iter()
                .chain(self.redo.iter().rev())
                .map(|c| c.label.clone())
                .collect(),
        }
    }
    /// Navigate the retained linear history in one revision change, preserving redo.
    pub fn history_goto(&mut self, expected: u64, index: usize) -> Result<u64> {
        self.expect(expected)?;
        if index > self.undo.len() + self.redo.len() {
            return Err(error(
                "HISTORY_RANGE",
                "index",
                "History state is no longer retained",
            ));
        }
        if index == self.undo.len() {
            return Ok(self.revision);
        }
        let revision = self.next_revision()?;
        let active = self.document.composition().id.clone();
        while self.undo.len() > index {
            let c = self.undo.pop().unwrap();
            self.document = Arc::new(c.before.clone());
            self.redo.push(c);
        }
        while self.undo.len() < index {
            let c = self.redo.pop().unwrap();
            self.document = Arc::new(c.after.clone());
            self.undo.push(c);
        }
        if self.document.compositions.iter().any(|c| c.id == active) {
            Arc::make_mut(&mut self.document).active_composition = Some(active);
        }
        for c in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            c.group = None;
        }
        self.revision = revision;
        Ok(revision)
    }
    pub fn apply_named(&mut self, expected: u64, commands: &[Command], label: &str) -> Result<u64> {
        if label.trim().is_empty()
            || label.chars().count() > 160
            || label.chars().any(char::is_control)
        {
            return Err(error("INVALID_VALUE", "label", "Use a short action name"));
        }
        let before = self.revision;
        let revision = self.apply(expected, commands)?;
        if revision != before {
            if let Some(change) = self.undo.last_mut() {
                change.label = label.into();
            }
        }
        Ok(revision)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn dirty(&self) -> bool {
        self.saved.as_ref().is_none_or(|saved| {
            let current = self.document();
            if saved.active_composition == current.active_composition {
                return saved != current;
            }
            let mut saved = saved.clone();
            saved.active_composition = current.active_composition.clone();
            &saved != current
        })
    }
    pub fn current(&self, s: &Snapshot) -> bool {
        self.id == s.session_id && self.revision == s.revision
    }
    pub fn saved(&mut self, s: &Snapshot) -> bool {
        if self.current(s) {
            self.saved = Some(s.document.clone());
            true
        } else {
            false
        }
    }

    /// Adopt project-local bake paths after a successful save. This is a
    /// runtime/persistence rebase rather than an authoring edit: matching
    /// current and historical references move together without an undo entry,
    /// while the revision advances so old immutable render snapshots expire.
    pub fn saved_with_particle_bake_relocations(
        &mut self,
        snapshot: &Snapshot,
        relocations: &[crate::storage::ParticleBakeRelocation],
    ) -> bool {
        if !self.current(snapshot) {
            return false;
        }

        let mut rebased = self.document.as_ref().clone();
        let current_changed = relocate_particle_bakes(&mut rebased, relocations);
        let next_revision = if current_changed {
            match self.next_revision() {
                Ok(revision) => Some(revision),
                Err(_) => return false,
            }
        } else {
            None
        };

        if let Some(revision) = next_revision {
            self.document = Arc::new(rebased);
            self.revision = revision;
            for change in self.undo.iter_mut().chain(self.redo.iter_mut()) {
                change.group = None;
            }
        }
        for change in &mut self.undo {
            relocate_particle_bakes(&mut change.before, relocations);
            relocate_particle_bakes(&mut change.after, relocations);
        }
        for change in &mut self.redo {
            relocate_particle_bakes(&mut change.before, relocations);
            relocate_particle_bakes(&mut change.after, relocations);
        }
        self.saved = Some(self.document.as_ref().clone());
        true
    }
    fn expect(&self, revision: u64) -> Result<()> {
        if revision == self.revision {
            Ok(())
        } else {
            Err(error(
                "REVISION_CONFLICT",
                "expectedRevision",
                "query a fresh snapshot before editing",
            ))
        }
    }
    fn next_revision(&self) -> Result<u64> {
        self.revision.checked_add(1).ok_or_else(|| {
            error(
                "REVISION_OVERFLOW",
                "revision",
                "reopen document in a new session",
            )
        })
    }
    /// Explicit native shader-only transaction. This still runs the full
    /// invariant validator once; the narrow mutation cannot touch the scene,
    /// owner, assets, topology or material bindings and needs no full workflow
    /// synchronization or redundant ReplaceDocument validation.
    pub fn apply_shader_numeric(&mut self,expected:u64,edit:&crate::workflows::ShaderNumericChange)->Result<Option<u64>>{
        self.expect(expected)?;
        let Some(next)=crate::workflows::shader_numeric_candidate(&self.document,edit)?else{return Ok(None);};
        next.validate()?;
        if next==*self.document{return Ok(Some(self.revision));}
        let revision=self.next_revision()?;
        self.undo.push(Change{group:None,label:"Edit shader parameter".into(),before:self.document.as_ref().clone(),after:next.clone()});
        if self.undo.len()>HISTORY_LIMIT{self.undo.remove(0);}
        self.redo.clear();self.document=Arc::new(next);self.revision=revision;
        Ok(Some(revision))
    }
    /// Artist-triggered Project panel organization, not a render edit.
    /// This exact document candidate has already been validated by the
    /// existing folder planner. Do not route through ReplaceDocument
    /// normalization, which may materialize/repair unrelated legacy data.
    pub fn organize_project_folders(&mut self, expected:u64)->Result<(usize,usize)>{
        self.expect(expected)?;
        let (next,moved,skipped)=crate::capabilities::dispatch::prepare_auto_project_folders(&self.document)?;
        let Some(next)=next else{return Ok((0,skipped));};
        let revision=self.next_revision()?;
        self.undo.push(Change{group:None,label:"Organize Project".into(),before:self.document.as_ref().clone(),after:next.clone()});
        if self.undo.len()>HISTORY_LIMIT{self.undo.remove(0);}
        self.redo.clear();
        self.document=Arc::new(next);
        self.revision=revision;
        Ok((moved,skipped))
    }
    pub fn apply(&mut self, expected: u64, commands: &[Command]) -> Result<u64> {
        self.apply_grouped(expected, commands, None)
    }
    pub fn apply_grouped(
        &mut self,
        expected: u64,
        commands: &[Command],
        group: Option<u64>,
    ) -> Result<u64> {
        self.apply_grouped_editor(expected, commands, group, false)
    }
    /// Studio applies project-browser organization inside the same undoable edit.
    pub fn apply_grouped_editor(
        &mut self,
        expected: u64,
        commands: &[Command],
        group: Option<u64>,
        organize_project: bool,
    ) -> Result<u64> {
        self.expect(expected)?;
        if commands.len() > 4096 {
            return Err(error(
                "LIMIT_EXCEEDED",
                "commands",
                "batch exceeds 4096 commands",
            ));
        }
        let mut next = self.document.as_ref().clone();
        for command in commands {
            if crate::creative::apply(&mut next, command)? || scoped::apply(&mut next, command)? {
                crate::text_animation::enroll_masks(&mut next);
                continue;
            }
            let property = match command {
                Command::Property { property, .. } => Some(property.as_str()),
                Command::Track { value, .. } => Some(value.property.as_str()),
                _ => None,
            };
            if property.and_then(crate::scene_lights::property).is_some_and(|i|i>=9){crate::editor::feature(&mut next,crate::scene_lights::BARN_DOORS_FEATURE);}
            if let Command::Track{value,..}=command{
                if value.has_value_overshoot() && crate::document::permits_value_overshoot(&value.property) {
                    crate::editor::feature(&mut next, crate::document::VALUE_OVERSHOOT_FEATURE);
                }
                if crate::spatial_path::has_spatial(value){
                    crate::editor::feature(&mut next,crate::spatial_path::FEATURE);
                    crate::editor::feature(&mut next,"weighted-tangents.v1");
                }
                if value.property==crate::footage_time::PROPERTY{
                    crate::editor::feature(&mut next,crate::footage_time::FEATURE);
                    if value.interpolation!="linear"{crate::editor::feature(&mut next,"eased-tracks.v1");}
                    if value.interpolation=="weighted"||value.keys.iter().any(|k|k.tangents.is_some()){
                        crate::editor::feature(&mut next,"weighted-tangents.v1");
                    }
                    if value.has_side_modes(){crate::editor::feature(&mut next,"per-key-interpolation.v1");}
                }
            }
            if matches!(command,Command::Track{value,..} if value.property==crate::text_animation::PROPERTY) {
                crate::editor::feature(&mut next,crate::text_animation::FEATURE);
                crate::editor::feature(&mut next,"eased-tracks.v1");
            }
            if property.is_some_and(|p| ["rotation", "anchor", "scale"].contains(&p))
                && !next
                    .required_features
                    .iter()
                    .any(|f| f == "transform-2d.v1")
            {
                next.required_features.push("transform-2d.v1".into());
            }
            if property.is_some_and(|p| crate::document::object_property(p).is_some()) {
                crate::editor::feature(&mut next, "object-transform-3d.v1");
                crate::editor::feature(&mut next, "animated-3d.v1");
            }
            if property.is_some_and(|p| crate::channels::axis(p).is_some()) {
                crate::editor::feature(&mut next, "separate-dimensions.v1");
                crate::editor::feature(&mut next, "transform-2d.v1");
            }
            match command {
                Command::TimelineGroup{composition,edit}=>{crate::timeline_groups::apply(&mut next,composition,edit)?;continue;}
                Command::SetEditorialProxyOriginal { proxy, original } => {
                    let result = if let Some(original) = original {
                        crate::editorial_media::set_proxy_original(&mut next, proxy, original)
                    } else {
                        crate::editorial_media::clear_proxy_original(&mut next, proxy).map(|_| ())
                    };
                    result.map_err(|message| error("INVALID_EDITORIAL_SOURCE", proxy, &message))?;
                    continue;
                }
                Command::MaterialInstanceVariation{layer,value}=>{next=crate::material_instance_variation::set(&next,layer,value.clone())?;continue;}
                Command::Material {
                    layer,
                    surface,
                    light,
                } => {
                    if !next.composition().layers.iter().any(|l| &l.id == layer) {
                        return Err(error(
                            "MISSING_OBJECT",
                            layer,
                            "Layer not in active composition",
                        ));
                    }
                    if next.composition().layers.iter().any(|l|&l.id==layer && l.material.is_some()) {
                        let mut resolved=crate::lighting::surface(&next,layer).ok_or_else(||error("MISSING_MATERIAL",layer,"Shared material could not be resolved"))?;
                        // Shared attributes must be edited through their asset; per-instance
                        // geometry normals and composition light remain independent controls.
                        resolved.smooth=surface.smooth;
                        resolved.imported_normals=surface.imported_normals;
                        if &resolved!=surface {return Err(error("SHARED_MATERIAL",layer,"Edit the assigned shared material asset instead of the instance surface"));}
                    }
                    let mut stored=surface.clone();
                    if let Some(variation)=crate::material_instance_variation::get(&next,layer){
                        stored=crate::text3d::materials::get(&next,&variation.master).ok_or_else(||error("MISSING_MATERIAL",layer,"Material Instance master missing"))?.resolved(&next)?;
                        stored.smooth=surface.smooth;stored.imported_normals=surface.imported_normals;
                    }
                    crate::lighting::set(&mut next, layer, stored, light.clone())?;
                    continue;
                }
                Command::SceneSamples { samples } => {
                    next.composition_mut().scene_samples = *samples;
                    if *samples >= 16 {
                        crate::editor::feature(&mut next, "scene-quality.v1");
                    }
                    if *samples != 1 {
                        crate::editor::feature(&mut next, "scene-antialias.v1");
                    }
                    continue;
                }
                Command::TextMaterial { id, value } => {
                    next = crate::text3d::materials::set(&next, id, value.clone())?;
                    continue;
                }
                Command::TextExtrusion { layer, value } => {
                    next = crate::text3d::set(&next, layer, value.clone())?;
                    continue;
                }
                Command::AddSceneLight { kind } => {
                    next = crate::scene_lights::create(&next, *kind)?.0;
                    continue;
                }
                Command::LightSettings { layer, value } => {
                    if value.kind==crate::scene_lights::Kind::Ambient {crate::editor::feature(&mut next,"ambient-light.v1");}
                    if value.kind == crate::scene_lights::Kind::Area {
                        crate::editor::feature(&mut next,"area-light.v1");
                        if !value.area_shape.is_rectangle(){crate::editor::feature(&mut next,crate::scene_lights::AREA_SHAPES_FEATURE);}
                    }
                    if value.kind == crate::scene_lights::Kind::Spot {
                        if !value.barn_doors.is_default(){crate::editor::feature(&mut next,crate::scene_lights::BARN_DOORS_FEATURE);}
                        crate::editor::feature(&mut next, "spotlight.v1");
                    }
                    if value.softness > 0. {
                        crate::editor::feature(&mut next, "soft-shadows.v1");
                    }
                    let l = next
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| &l.id == layer && l.light.is_some())
                        .ok_or_else(|| error("MISSING_OBJECT", layer, "Light missing"))?;
                    l.light = Some(value.clone());
                    continue;
                }
                Command::AddLightController {} => {
                    next = crate::lighting::create_controller(&next)?.0;
                    continue;
                }
                Command::CameraFromView { view } => {
                    next = crate::editor_camera::create_from_view(&next, view)?.0;
                    continue;
                }
                Command::CameraSolveApply { result } => {
                    if result.source_revision != self.revision {
                        return Err(error(
                            "REVISION_CONFLICT",
                            "cameraSolve",
                            "Solve was analyzed against an older project revision",
                        ));
                    }
                    next = crate::camera_solve::apply(&next, result)?.0;
                    continue;
                }
                Command::ActivateCamera { layer } => {
                    next = crate::scene3d::activate_camera(&next, layer.as_deref())?;
                    continue;
                }
                Command::ProfileSolid{solid}=>{
                    next=crate::geometry::add_recipe(&next,crate::geometry::Geometry::Solid(solid.clone()))?.0;
                    continue;
                }
                Command::ModelCube{source,steps}=>{
                    next=crate::geometry::add_recipe(&next,crate::geometry::Geometry::Cube{source:source.clone(),steps:steps.clone()})?.0;
                    continue;
                }
                Command::ExtrudeShape{shape,depth}=>{
                    next=crate::geometry::add(&next,shape,*depth)?.0;
                    continue;
                }
                Command::AddPrimitive { kind } => {
                    next = crate::primitives::add(&next, kind)?.0;
                    continue;
                }
                Command::CreateNativeObject3d {object} => {
                    next=crate::primitives::create_object(&next,object)?;
                    continue;
                }
                Command::Expression {
                    layer,
                    property,
                    value,
                } => {
                    if property==crate::text_animation::PROPERTY {
                        crate::editor::feature(&mut next,crate::text_animation::EXPRESSION_FEATURE);
                    } else if !crate::expressions::PROPERTIES.contains(&property.as_str()) {
                        return Err(error(
                            "UNSUPPORTED_PROPERTY",
                            property,
                            "Scalar expression property required",
                        ));
                    }
                    let target = next
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == *layer)
                        .ok_or_else(|| error("MISSING_OBJECT", layer, "layer not found"))?;
                    if let Some(value) = value {
                        target.expressions.insert(property.clone(), value.clone());
                    } else {
                        target.expressions.remove(property);
                    }
                    crate::editor::feature(&mut next, "scalar-expressions.v1");
                    continue;
                }
                Command::Channels {
                    layer,
                    property,
                    value,
                    time,
                    force_key,
                } => {
                    let target = next
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == *layer)
                        .ok_or_else(|| error("MISSING_OBJECT", layer, "layer not found"))?;
                    crate::channels::edit(target, property, value, time.validated()?, *force_key)?;
                    crate::editor::feature(&mut next, "separate-dimensions.v1");
                    crate::editor::feature(&mut next, "transform-2d.v1");
                    continue;
                }
                Command::CompositionSettings {
                    name,
                    width,
                    height,
                    fps,
                    duration,
                } => {
                    let c = next.composition_mut();
                    c.name = name.clone();
                    let enrolled=crate::scene_render_settings::resize_projection(c,*width,*height)?;
                    c.fps = fps.validated()?;
                    c.duration = duration.validated()?;
                    if u64::from(*width) * u64::from(*height) > crate::document::MAX_PIXELS as u64 {
                        crate::editor::feature(&mut next, "gpu-large-canvas.v1");
                    }
                    if enrolled {crate::editor::feature(&mut next,crate::scene_render_settings::CAMERA_RESIZE_FEATURE);}
                    continue;
                }
                Command::LayerOrder { value } => {
                    next.composition_mut().layer_order = value.clone();
                    continue;
                }
                Command::ReplaceDocument { document } => {
                    let mut candidate=document.clone();
                    crate::light_linking::prune_deleted(&mut candidate,&next)?;
                    crate::uv_placement::prune_deleted(&mut candidate)?;
                    crate::stone_modifiers::enroll_curved_profiles(&mut candidate);
                    crate::text_animation::enroll_masks(&mut candidate);
                    candidate.validate()?;
                    next=candidate;
                    continue;
                }
                Command::AddSolid { value } => {
                    next.composition_mut().layer_order.push(value.id.clone());
                    next.composition_mut().layers.push(value.as_ref().clone());
                    continue;
                }
                Command::RemoveLayer { layer } => {
                    if !next.composition().layers.iter().any(|l| &l.id == layer) {
                        return Err(error("MISSING_OBJECT", layer, "layer not found"));
                    }
                    let target_composition = next.composition().id.clone();
                    if crate::light_graph::graph_member(&next,&target_composition,layer)
                        .map_err(|message|error("INVALID_WORKFLOW_BRIDGE",layer,&message))?.is_some(){
                        return Err(error("INVALID_WORKFLOW_BRIDGE",layer,"Disconnect the native Light Collection cable before removing its members"));
                    }
                    crate::light_linking::remove_layer_id(&mut next,&target_composition,layer)?;
                    crate::material_instance_variation::remove(&mut next,layer);
                    let bridges = crate::workflows::timeline_bridges(&next)
                        .map_err(|message| error("INVALID_WORKFLOW_BRIDGE", layer, &message))?;
                    if bridges.bridges.iter().any(|bridge| {
                        bridge.target_composition == target_composition && bridge.layer_id == *layer
                    }) {
                        next = crate::workflows::remove_timeline_layer(
                            &next,
                            &target_composition,
                            layer,
                        )
                        .map_err(|message| error("INVALID_WORKFLOW_BRIDGE", layer, &message))?;
                    }
                    next.composition_mut().layers.retain(|l| &l.id != layer);
                    next.composition_mut().layer_order.retain(|id| id != layer);
                    continue;
                }
                _ => {}
            }
            let mask_property = match command {
                Command::Property { property, .. } | Command::RemoveTrack { property, .. } => {
                    crate::mask_animation::address(property)
                }
                Command::Track { value, .. } => crate::mask_animation::address(&value.property),
                _ => None,
            };
            if matches!(mask_property,Some((_, "featherY"))) {
                crate::editor::feature(&mut next,crate::mask_animation::FEATURE_FEATHER_AXES);
            }
            if mask_property.is_some() {
                crate::editor::feature(&mut next, crate::mask_animation::FEATURE_IDENTITIES);
            }
            if matches!(command, Command::Track { value, .. } if crate::mask_animation::address(&value.property).is_some())
            {
                crate::editor::feature(&mut next, crate::mask_animation::FEATURE_ANIMATED);
            }
            if matches!(command, Command::Property { property, .. } if property == "edgeFeather") {
                crate::editor::feature(&mut next, "shape-edge-feather.v1");
            }
            if matches!(command, Command::Solo { value: true, .. }) {
                crate::editor::feature(&mut next, "layer-solo.v1");
            }
            if matches!(command, Command::ScaleLink { linked: false, .. }) {
                crate::editor::feature(&mut next, "scale-link.v1");
            }
            let target = match command {
                Command::Property { layer, .. }
                | Command::RemoveTrack { layer, .. }
                | Command::Name { layer, .. }
                | Command::Color { layer, .. }
                | Command::Size { layer, .. }
                | Command::Visible { layer, .. }
                | Command::Solo { layer, .. }
                | Command::ScaleLink { layer, .. }
                | Command::Position { layer, .. }
                | Command::Opacity { layer, .. }
                | Command::Track { layer, .. } => layer,
                _ => unreachable!(),
            };
            let layer = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| &l.id == target)
                .ok_or_else(|| error("MISSING_OBJECT", target, "layer not found"))?;
            let modifier_property = match command {
                Command::Property { property, .. } | Command::RemoveTrack { property, .. } => {
                    Some(property.as_str())
                }
                Command::Track { value, .. } => Some(value.property.as_str()),
                _ => None,
            };
            if let Some((id, p)) = modifier_property.and_then(crate::modifiers::address) {
                let m = layer
                    .modifiers
                    .iter_mut()
                    .find(|m| m.id == id)
                    .ok_or_else(|| error("MISSING_OBJECT", id, "Modifier missing"))?;
                match command {
                    Command::Property { value, .. } => {
                        let v = value
                            .as_f64()
                            .ok_or_else(|| error("INVALID_VALUE", p, "Expected scalar"))?;
                        m.values.insert(p.into(), v);
                    }
                    Command::RemoveTrack { .. } => m.tracks.retain(|t| t.property != p),
                    Command::Track { value, .. } => crate::modifiers::set_track(layer, value)?,
                    _ => unreachable!(),
                }
                if crate::mograph3d::generator(layer)&&layer.modifiers.iter().any(crate::mograph::uses_matrix3d){crate::editor::feature(&mut next,crate::mograph::MATRIX_3D_FEATURE);}
                continue;
            }
            match command {
                Command::Property {
                    property, value, ..
                } => {
                    if property==crate::text_animation::PROPERTY {return Err(error("UNSUPPORTED_PROPERTY",property,"Use an explicit Source Text Hold key or edit the source item"));}
                    crate::document::property_value(property, value)?;
                    if let Some((id, leaf)) = crate::mask_animation::address(property) {
                        crate::mask_animation::set_base_property(layer, id, leaf, value)?;
                        continue;
                    }
                    match property.as_str() {
                        "position" => layer.position = crate::document::position(value)?,
                        "opacity" => layer.opacity = crate::document::opacity(value)?,
                        "edgeFeather" => layer.edge_feather = value.as_f64().unwrap(),
                        "anchor" => layer.transform.anchor = crate::document::position(value)?,
                        "scale" => layer.transform.scale = crate::document::position(value)?,
                        "rotation" => layer.transform.rotation = value.as_f64().unwrap(),
                        _ => {
                            if crate::document::path_track_bounds(property).is_some() {
                                let style = layer.path_style.as_mut().ok_or_else(|| {
                                    error("INVALID_PROPERTY", property, "Not a path layer")
                                })?;
                                let value = value.as_f64().unwrap();
                                match property.as_str() {
                                    "pathTrimStart" => style.trim_start = value,
                                    "pathTrimEnd" => style.trim_end = value,
                                    "pathTrimOffset" => style.trim_offset = value,
                                    "pathTaperStartLength" => style.taper_start_length = value,
                                    "pathTaperEndLength" => style.taper_end_length = value,
                                    "pathStartTipWidth" => style.start_tip_width = value,
                                    "pathEndTipWidth" => style.end_tip_width = value,
                                    _ => unreachable!(),
                                }
                            } else if crate::scene_render_settings::camera_dof_bounds(property).is_some(){
                                let lens=layer.camera.as_mut().and_then(|c|c.depth_of_field.as_mut())
                                    .ok_or_else(||error("INVALID_PROPERTY",property,"Enable explicit Camera Depth of Field first"))?;
                                lens.set(property,value.as_f64().unwrap());
                            } else if let Some(i) = crate::scene_lights::property(property) {
                                let light = layer.light.as_mut().ok_or_else(|| {
                                    error("INVALID_PROPERTY", property, "Not a light layer")
                                })?;
                                if (i==8&&!light.area_shape.is_rectangle()) || ((7..=8).contains(&i) && light.kind!=crate::scene_lights::Kind::Area) || (i==4 && matches!(light.kind,crate::scene_lights::Kind::Area|crate::scene_lights::Kind::Ambient)) {
                                    return Err(error("INVALID_PROPERTY",property,"Incompatible light control"));
                                }
                                if ((5..=6).contains(&i)||i>=9) && light.kind != crate::scene_lights::Kind::Spot {
                                    return Err(error("INVALID_PROPERTY", property, "Cone controls require a Spotlight"));
                                }
                                crate::scene_lights::set(light, i, value.as_f64().unwrap());
                            } else if let Some((group, axis)) =
                                crate::document::object_property(property)
                            {
                                let tr =
                                    layer.object_transform.get_or_insert_with(Default::default);
                                let v = value.as_f64().unwrap();
                                match group {
                                    0 => tr.position[axis] = v,
                                    1 => tr.rotation[axis] = v,
                                    _ => tr.scale[axis] = v,
                                }
                            } else if let Some((base, axis)) = crate::channels::axis(property) {
                                if base == "position" {
                                    layer.position[axis] = value.as_f64().unwrap();
                                } else {
                                    layer.transform.scale[axis] = value.as_f64().unwrap();
                                }
                            } else {
                                unreachable!()
                            }
                        }
                    }
                }
                Command::RemoveTrack { property, .. } => {
                    if let Some((mask_id, _)) = crate::mask_animation::address(property) {
                        if layer
                            .masks
                            .iter()
                            .all(|mask| mask.id.as_deref() != Some(mask_id))
                        {
                            return Err(error(
                                "MISSING_OBJECT",
                                mask_id,
                                "mask track target not found",
                            ));
                        }
                    }
                    if !crate::document::PROPERTIES.contains(&property.as_str())
                        && crate::document::object_property(property).is_none()
                        && crate::channels::axis(property).is_none()
                        && crate::document::path_track_bounds(property).is_none()
                        && crate::mask_animation::address(property).is_none()
                        && property!=crate::text_animation::PROPERTY
                        && property!=crate::footage_time::PROPERTY
                    {
                        return Err(error("UNSUPPORTED_PROPERTY", property, "unsupported track"));
                    }
                    layer.tracks.retain(|t| &t.property != property);
                }
                Command::Name { value, .. } => layer.name = value.clone(),
                Command::Color { value, .. } => layer.color_linear = *value,
                Command::Size { value, .. } => layer.size = *value,
                Command::Visible { value, .. } => layer.visible = *value,
                Command::Solo { value, .. } => layer.solo = *value,
                Command::ScaleLink { linked, .. } => layer.scale_unlinked = !*linked,
                Command::Position { value, .. } => layer.position = *value,
                Command::Opacity { value, .. } => layer.opacity = *value,
                Command::Track { value, .. } => {
                    layer.tracks.retain(|t| t.property != value.property);
                    layer.tracks.push(value.clone());
                }
                _ => unreachable!(),
            }
        }
        crate::light_linking::prune_deleted(&mut next,&self.document)?;
        crate::uv_placement::prune_deleted(&mut next)?;
        crate::lighting::prune(&mut next);
        crate::footage_time::prune(&mut next);
        if let Some(catchers) = next
            .extensions
            .get_mut(crate::camera_solve::SHADOW_CATCHERS)
            .and_then(|value| value.as_object_mut())
        {
            catchers.retain(|id, _| {
                next.compositions
                    .iter()
                    .any(|comp| comp.layers.iter().any(|layer| &layer.id == id))
            });
        }
        if organize_project {
            crate::project_folders::organize_generated_items(&self.document, &mut next)?;
        }
        crate::timeline_groups::reconcile(&mut next)?;
        crate::stone_modifiers::enroll_curved_profiles(&mut next);
        crate::text_animation::enroll_masks(&mut next);
        next.validate()?;
        if next == *self.document {
            return Ok(self.revision);
        }
        let revision = self.next_revision()?;
        let change = Change {
            group,
            label: action_label(&self.document, &next, commands),
            before: self.document.as_ref().clone(),
            after: next.clone(),
        };
        if group.is_some()
            && self.redo.is_empty()
            && self.undo.last().is_some_and(|c| c.group == group)
        {
            self.undo.last_mut().unwrap().after = change.after;
        } else {
            self.undo.push(change);
        }
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.document = Arc::new(next);
        self.revision = revision;
        Ok(self.revision)
    }
    pub fn undo(&mut self, expected: u64) -> Result<u64> {
        self.expect(expected)?;
        if self.undo.is_empty() {
            return Err(error("NO_UNDO", "history", "nothing to undo"));
        }
        let revision = self.next_revision()?;
        let mut change = self.undo.pop().unwrap();
        change.group = None;
        let active = self.document.composition().id.clone();
        for c in &mut self.undo {
            c.group = None;
        }
        self.document = Arc::new(change.before.clone());
        if self.document.composition().id != active
            && self.document.compositions.iter().any(|c| c.id == active)
        {
            Arc::make_mut(&mut self.document).active_composition = Some(active);
        }
        self.redo.push(change);
        self.revision = revision;
        Ok(revision)
    }
    pub fn redo(&mut self, expected: u64) -> Result<u64> {
        self.expect(expected)?;
        if self.redo.is_empty() {
            return Err(error("NO_REDO", "history", "nothing to redo"));
        }
        let revision = self.next_revision()?;
        let mut change = self.redo.pop().unwrap();
        change.group = None;
        let active = self.document.composition().id.clone();
        self.document = Arc::new(change.after.clone());
        if self.document.composition().id != active
            && self.document.compositions.iter().any(|c| c.id == active)
        {
            Arc::make_mut(&mut self.document).active_composition = Some(active);
        }
        self.undo.push(change);
        self.revision = revision;
        Ok(revision)
    }
}

fn relocate_particle_bakes(
    document: &mut Document,
    relocations: &[crate::storage::ParticleBakeRelocation],
) -> bool {
    let mut changed = false;
    for effect in document
        .compositions
        .iter_mut()
        .flat_map(|composition| &mut composition.layers)
        .flat_map(|layer| &mut layer.effects)
    {
        let Some(reference) = effect.simulation_bake.as_mut() else {
            continue;
        };
        if let Some(relocation) = relocations.iter().find(|relocation| {
            reference.resolved_project_root == relocation.source_root
                && reference.path == relocation.source_path
                && reference.sidecar_sha256 == relocation.sidecar_sha256
        }) {
            let destination_root = Some(relocation.destination_root.clone());
            if reference.path != relocation.destination_path
                || reference.resolved_project_root != destination_root
            {
                reference.path.clone_from(&relocation.destination_path);
                reference.resolved_project_root = destination_root;
                changed = true;
            }
        }
    }
    changed
}

fn action_label(before: &Document, after: &Document, commands: &[Command]) -> String {
    if matches!(commands,[Command::TimelineGroup{..}]){return "Organize timeline group".into();}
    if matches!(commands,[Command::CreateNativeNull{..}]){return "Create Null".into();}
    if matches!(commands,[Command::SetRigging{..}]){return "Edit 3D rig constraints".into();}
    if matches!(commands,[Command::SetTwoBoneIk{..}]){return "Edit two-bone IK".into();}
    if matches!(commands,[Command::SetAnchor3d{..}]){return "Move 3D anchor point".into();}
    if matches!(commands,[Command::SetCubeUvPlacement{..}]){return "Edit Cube UV placement".into();}
    if matches!(commands,[Command::CreativeCameraDofMethod{..}]) {return "Change camera depth of field method".into();}
    if matches!(commands,[Command::CreativeRenderSettings{..}]) {return "Edit native render passes".into();}
    if matches!(commands,[Command::CreativeMappedTextMaterial{..}]) {return "Create and assign mapped text material".into();}
    if matches!(commands,[Command::CreativeSurfaceSettings{..}]) {return "Edit native mesh surface".into();}
    if matches!(commands,[Command::CreativeLightLinkGroup{..}]){return "Create Light Linking group".into();}
    if matches!(commands,[Command::CreativeWorkflowEdit{..}|Command::CreativeWorkflowEditAuthorizedExisting{..}]){return "Edit native Workflow".into();}
    if matches!(commands,[Command::CreativeAttachStoneGraph{..}]){return "Attach Stone Geometry Graph (fork source)".into();}
    if matches!(commands,[Command::CreativeEditRoundedEdgeRelief{..}]){return "Edit Rounded Edge Relief (fork source)".into();}
    if matches!(commands,[Command::CreativeEditStoneModifiers{..}]){return "Edit Stone Modifiers (fork source)".into();}
    if matches!(commands,[Command::CreativeEditDeformation{..}]){return "Edit Twist / Bend (fork source)".into();}
    if matches!(commands,[Command::CreativeGraphMaterial{..}]){return "Create and assign editable graph material".into();}
    if matches!(commands,[Command::CreativeMaterialInstanceVariation{..}]){return "Edit Material Instance variation".into();}
    if matches!(commands,[Command::CreativeAssignExistingMaterial{..}]){return "Assign existing editable graph material".into();}
    if matches!(commands,[Command::CreativeProceduralHeight{..}]) {return "Bind editable procedural Height".into();}
    if matches!(commands, [Command::AddSceneLight { .. }]) {
        return "Create light".into();
    }
    if matches!(commands, [Command::LightSettings { .. }]) {
        return "Edit light".into();
    }
    if matches!(commands,[Command::MaterialInstanceVariation{..}]){return "Edit Material Instance variation".into();}
    if matches!(commands, [Command::Material { .. }]) {
        return "Edit material or lighting".into();
    }
    if matches!(commands, [Command::SceneSamples { .. }]) {
        return "Change 3D antialiasing".into();
    }
    if matches!(commands, [Command::TextMaterial { .. }]) {
        return "Edit shared material".into();
    }
    if matches!(commands, [Command::TextExtrusion { .. }]) {
        return "Edit text geometry".into();
    }
    if matches!(commands, [Command::AddLightController {}]) {
        return "Create key light controller".into();
    }
    if matches!(commands, [Command::CameraFromView { .. }]) {
        return "Create camera from view".into();
    }
    if matches!(commands, [Command::CameraSolveApply { .. }]) {
        return "Apply 3D camera solve".into();
    }
    if matches!(commands, [Command::ActivateCamera { .. }]) {
        return "Select render camera".into();
    }
    let count = |d: &Document| d.compositions.iter().map(|c| c.layers.len()).sum::<usize>();
    if before.compositions.len() != after.compositions.len() {
        return "Change compositions".into();
    }
    if before.assets != after.assets {
        return "Edit project items".into();
    }
    if count(before) != count(after) {
        return if count(after) > count(before) {
            "Add layers"
        } else {
            "Remove layers"
        }
        .into();
    }
    if before.extensions != after.extensions {
        for (key, label) in [
            (crate::lighting::EXT, "Edit material or lighting"),
            (crate::workflows::EXT, "Edit node workflow"),
            (crate::precision::EXT, "Change project precision"),
        ] {
            if before.extensions.get(key) != after.extensions.get(key) {
                return label.into();
            }
        }
        return "Edit project settings or analysis".into();
    }
    for (a, b) in before.compositions.iter().zip(&after.compositions) {
        if a.layer_order != b.layer_order {
            return "Reorder layers".into();
        }
        for (a, b) in a.layers.iter().zip(&b.layers) {
            let action = if a.expressions != b.expressions {
                Some("Edit expression")
            } else if a.effects != b.effects {
                Some("Edit effects")
            } else if a.tracks != b.tracks {
                Some("Edit keyframes")
            } else if a.name != b.name {
                Some("Rename layer")
            } else if a.shape != b.shape || a.masks != b.masks {
                Some("Edit path or mask")
            } else if a != b {
                Some("Edit layer properties")
            } else {
                None
            };
            if let Some(action) = action {
                return format!("{action} · {}", b.name).chars().take(160).collect();
            }
        }
    }
    if commands.len() > 1 {
        format!("Edit batch · {} commands", commands.len())
    } else {
        "Edit composition".into()
    }
}

#[cfg(test)]
mod timeline_bridge_lifecycle_tests {
    use super::*;

    #[test]
    fn remove_layer_command_disconnects_owned_timeline_bridge_and_undoes_atomically() {
        let mut doc = crate::editor::blank();
        crate::editor::materialize_sources(&mut doc).unwrap();
        let target = doc.composition().id.clone();
        let mut workflow =
            crate::workflows::new_workflow("session-delete-flow", "Session Delete Flow");
        let mut composition = crate::workflows::new_node(&workflow, "composition");
        crate::workflows::bind(&doc, &mut composition, &target).unwrap();
        composition.timeline_inputs = vec![None];
        let target_node = composition.id.clone();
        workflow.nodes.push(composition);
        let mut source = crate::workflows::new_node(&workflow, "object");
        crate::workflows::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_node = source.id.clone();
        workflow.nodes.push(source);
        crate::workflows::store(
            &mut doc,
            &crate::workflows::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        let connected = crate::workflows::connect_timeline_input(
            &doc,
            "session-delete-flow",
            &target_node,
            0,
            &source_node,
            "Image",
        )
        .unwrap();
        let owner = crate::workflows::timeline_bridges(&connected)
            .unwrap()
            .bridges[0]
            .layer_id
            .clone();
        let mut session = Session::new(connected.clone()).unwrap();
        session
            .apply(
                session.revision(),
                &[Command::RemoveLayer {
                    layer: owner.clone(),
                }],
            )
            .unwrap();
        let deleted = session.snapshot().document;
        assert!(crate::workflows::timeline_bridges(&deleted)
            .unwrap()
            .bridges
            .is_empty());
        let workflow = crate::workflows::read(&deleted).unwrap();
        let composition_node = workflow.workflows[0]
            .nodes
            .iter()
            .find(|node| node.kind == "composition")
            .unwrap();
        assert!(composition_node
            .timeline_inputs
            .first()
            .is_none_or(Option::is_none));
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, connected);
    }
}

#[cfg(test)]
mod particle_bake_relocation_tests {
    use super::*;
    use crate::{document::Time, particle_bake::ParticleBakeRef, storage::ParticleBakeRelocation};
    use std::path::PathBuf;

    fn document_with_bake(root: PathBuf) -> (Document, String) {
        let mut document = Document::parse(include_bytes!(
            "../examples/particle-system-v1-demo.aetherflow.json"
        ))
        .unwrap();
        if !document
            .required_features
            .iter()
            .any(|feature| feature == "particle-bake.v1")
        {
            document.required_features.push("particle-bake.v1".into());
        }
        let layer = document
            .compositions
            .iter_mut()
            .flat_map(|composition| &mut composition.layers)
            .find(|layer| {
                layer
                    .effects
                    .iter()
                    .any(|effect| effect.kind == "particles")
            })
            .unwrap();
        let reference = ParticleBakeRef {
            path: "Particle Cache/particle-old.afspb".into(),
            format_version: 1,
            algorithm_version: crate::particle_bake::ALGORITHM_VERSION,
            start_frame: 0,
            end_frame_exclusive: 2,
            fps: Time::new(24, 1).unwrap(),
            width: 8,
            height: 8,
            fingerprint_sha256: "11".repeat(32),
            binding_fingerprint_sha256: None,
            sidecar_sha256: "22".repeat(32),
            frozen: true,
            resolved_project_root: Some(root),
        };
        layer
            .effects
            .iter_mut()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .simulation_bake = Some(reference);
        let layer_id = layer.id.clone();
        document.validate().unwrap();
        (document, layer_id)
    }

    fn relocation(source_root: PathBuf, destination_root: PathBuf) -> ParticleBakeRelocation {
        ParticleBakeRelocation {
            source_root: Some(source_root),
            source_path: "Particle Cache/particle-old.afspb".into(),
            sidecar_sha256: "22".repeat(32),
            destination_root,
            destination_path: "Particle Cache/particle-new.afspb".into(),
        }
    }

    fn reference(document: &Document) -> &ParticleBakeRef {
        document
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .flat_map(|layer| &layer.effects)
            .find_map(|effect| effect.simulation_bake.as_ref())
            .unwrap()
    }

    #[test]
    fn save_rebase_preserves_clean_baseline_and_relocates_same_bake_undo_history() {
        let source_root = PathBuf::from("/tmp/particle-save-as-source");
        let destination_root = PathBuf::from("/tmp/particle-save-as-destination");
        let (document, layer_id) = document_with_bake(source_root.clone());
        let mut session = Session::new(document).unwrap();
        let initial = session.snapshot();
        session.saved(&initial);
        session
            .apply(
                session.revision(),
                &[Command::Name {
                    layer: layer_id,
                    value: "renamed particle layer".into(),
                }],
            )
            .unwrap();
        let snapshot = session.snapshot();
        let history_len = session.history().current;
        let revision = snapshot.revision;

        assert!(session.saved_with_particle_bake_relocations(
            &snapshot,
            &[relocation(source_root.clone(), destination_root.clone())],
        ));
        assert_eq!(session.revision(), revision + 1);
        assert_eq!(session.history().current, history_len);
        assert!(!session.dirty());
        assert_eq!(
            reference(&session.snapshot().document).path,
            "Particle Cache/particle-new.afspb"
        );
        assert_eq!(
            reference(&session.snapshot().document).resolved_project_root,
            Some(destination_root.clone())
        );

        session.undo(session.revision()).unwrap();
        assert_eq!(
            reference(&session.snapshot().document).path,
            "Particle Cache/particle-new.afspb"
        );
        assert_eq!(
            reference(&session.snapshot().document).resolved_project_root,
            Some(destination_root.clone())
        );
        session.redo(session.revision()).unwrap();
        assert_eq!(
            reference(&session.snapshot().document).path,
            "Particle Cache/particle-new.afspb"
        );
        assert_eq!(
            reference(&session.snapshot().document).resolved_project_root,
            Some(destination_root)
        );
        assert!(!session.dirty());
    }

    #[test]
    fn stale_snapshot_cannot_rebase_current_or_historical_references() {
        let source_root = PathBuf::from("/tmp/particle-stale-source");
        let (document, layer_id) = document_with_bake(source_root.clone());
        let mut session = Session::new(document).unwrap();
        let stale = session.snapshot();
        session
            .apply(
                session.revision(),
                &[Command::Name {
                    layer: layer_id,
                    value: "newer edit".into(),
                }],
            )
            .unwrap();
        let before_document = session.snapshot().document;
        let before_history = session.history();
        let before_saved = session.saved.clone();
        let before_revision = session.revision();

        assert!(!session.saved_with_particle_bake_relocations(
            &stale,
            &[relocation(
                source_root.clone(),
                PathBuf::from("/tmp/particle-stale-destination"),
            )],
        ));
        assert_eq!(session.snapshot().document, before_document);
        assert_eq!(session.history().current, before_history.current);
        assert_eq!(session.revision(), before_revision);
        assert_eq!(session.saved, before_saved);
        assert_eq!(
            reference(&session.snapshot().document).resolved_project_root,
            Some(source_root)
        );
    }

    #[test]
    fn same_root_save_binds_unresolved_runtime_root_without_dirtying_history() {
        let destination_root = PathBuf::from("/tmp/particle-same-root-destination");
        let (mut document, layer_id) = document_with_bake(PathBuf::from("/tmp/unused"));
        let bake = document
            .compositions
            .iter_mut()
            .flat_map(|composition| &mut composition.layers)
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects
            .iter_mut()
            .find(|effect| effect.kind == "particles")
            .unwrap()
            .simulation_bake
            .as_mut()
            .unwrap();
        bake.resolved_project_root = None;
        let original_path = bake.path.clone();

        let mut session = Session::new(document).unwrap();
        let snapshot = session.snapshot();
        session.saved(&snapshot);
        let revision = session.revision();
        let history_len = session.history().current;
        let relocation = ParticleBakeRelocation {
            source_root: None,
            source_path: original_path.clone(),
            sidecar_sha256: "22".repeat(32),
            destination_root: destination_root.clone(),
            destination_path: original_path.clone(),
        };

        assert!(session.saved_with_particle_bake_relocations(&snapshot, &[relocation]));
        assert_eq!(session.revision(), revision + 1);
        assert_eq!(session.history().current, history_len);
        assert!(!session.dirty());
        let rebound_snapshot = session.snapshot();
        let rebound = reference(&rebound_snapshot.document);
        assert_eq!(rebound.path, original_path);
        assert_eq!(rebound.resolved_project_root, Some(destination_root));
    }

    #[test]
    fn no_op_save_updates_baseline_without_advancing_revision() {
        let (document, _) = document_with_bake(PathBuf::from("/tmp/no-op-save"));
        let mut session = Session::new(document).unwrap();
        let snapshot = session.snapshot();
        session.saved(&snapshot);
        let revision = session.revision();
        let history_len = session.history().current;

        assert!(session.saved_with_particle_bake_relocations(&snapshot, &[]));
        assert_eq!(session.revision(), revision);
        assert_eq!(session.history().current, history_len);
        assert!(!session.dirty());
    }
}

#[cfg(test)]
mod mask_track_remove_refusal_tests {
    use super::*;

    #[test]
    fn removing_a_track_for_a_missing_mask_refuses_without_session_changes() {
        let mut document = crate::editor::demo();
        let layer = &mut document.composition_mut().layers[0];
        layer.masks.push(crate::document::Mask {
            id: Some("mask-existing".into()),
            name: Some("Mask 1".into()),
            shape: crate::document::Shape {
                kind: "rectangle".into(),
                points: vec![[0., 0.], [10., 10.]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.,
            feather: 0.,
            feather_y: None,
            expansion: 0.,
        });
        crate::editor::feature(&mut document, "shape-masks.v1");
        crate::editor::feature(&mut document, crate::mask_animation::FEATURE_IDENTITIES);
        let mut session = Session::new(document.clone()).unwrap();
        let before = session.snapshot();
        let history_before = session.history();
        let error = session
            .apply(
                before.revision,
                &[Command::RemoveTrack {
                    layer: before.document.composition().layers[0].id.clone(),
                    property: crate::mask_animation::property("missing-mask", "opacity"),
                }],
            )
            .unwrap_err();
        assert_eq!(error.code, "MISSING_OBJECT");
        assert_eq!(session.snapshot().document, before.document);
        assert_eq!(session.revision(), before.revision);
        assert_eq!(session.history().current, history_before.current);
        assert_eq!(session.history().actions, history_before.actions);
        assert_eq!(
            session.snapshot().document.required_features,
            document.required_features
        );

        let unsupported = session
            .apply(
                before.revision,
                &[Command::RemoveTrack {
                    layer: before.document.composition().layers[0].id.clone(),
                    property: "mask/mask-existing/unknown".into(),
                }],
            )
            .unwrap_err();
        assert_eq!(unsupported.code, "UNSUPPORTED_PROPERTY");
        assert_eq!(session.snapshot().document, before.document);
        assert_eq!(session.history().current, history_before.current);
    }
}
