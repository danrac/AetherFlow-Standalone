//! Native package editor and explicit workflow-node execution over the live owner.
use super::*;
use aetherflow_headless::agents::{
    definitions::{self as defs, Package},
    nodes::{self, Context, Output},
};
use std::collections::BTreeMap;
pub(super) struct Active {
    pub key: (String, String),
    pub context: Context,
    pub types: Vec<defs::ResourceType>,
}
pub struct State {
    pub open: bool,
    session_id: Option<u64>,
    pub packages: Vec<Package>,
    draft: Package,
    selected: usize,
    root: Option<PathBuf>,
    message: String,
    delete_armed: bool,
    pub(super) active: Option<Active>,
    pub(super) outputs: BTreeMap<(String, String), Output>,
    statuses: BTreeMap<(String, String), String>,
    logs: BTreeMap<(String, String), String>,
    pub(super) allow_text_assets: bool,
}
impl Default for State {
    fn default() -> Self {
        let mut packages = defs::examples();
        packages.push(defs::lower_third_package());
        packages.push(defs::legacy_lower_third_package());
        Self {
            open: false,
            session_id: None,
            draft: packages[0].clone(),
            packages,
            selected: 0,
            root: None,
            message: String::new(),
            delete_armed: false,
            active: None,
            outputs: BTreeMap::new(),
            statuses: BTreeMap::new(),
            logs: BTreeMap::new(),
            allow_text_assets: false,
        }
    }
}
fn agent_tool_checkbox(ui:&mut egui::Ui,m:&mut defs::Manifest,tool:&str)->egui::Response {
    let mut checked=m.tools.iter().any(|t|t==tool);
    let response=ui.checkbox(&mut checked,tool);
    if response.changed() {if checked{m.tools.push(tool.into());}else{m.tools.retain(|t|t!=tool);}}
    response
}
impl Studio {
    fn retain_agent_node_log(&mut self, key: &(String, String)) {
        if let Some(run) = &self.capability_tools.agent {
            let log = serde_json::to_string_pretty(run.events()).unwrap_or_default();
            if log.len() <= 1_048_576 {
                if self.agent_manager.logs.len() >= 8 && !self.agent_manager.logs.contains_key(key)
                {
                    if let Some(old) = self.agent_manager.logs.keys().next().cloned() {
                        self.agent_manager.logs.remove(&old);
                    }
                }
                self.agent_manager.logs.insert(key.clone(), log);
            }
        }
    }

    pub(super) fn cancel_agent_node(&mut self) {
        if let Some(active) = self.agent_manager.active.take() {
            self.retain_agent_node_log(&active.key);
            self.agent_manager.outputs.remove(&active.key);
            self.agent_manager.statuses.insert(
                active.key,
                "Cancelled or superseded; explicitly Run to start again".into(),
            );
        }
    }
    pub(super) fn finish_agent_node(&mut self) {
        if let Some(active) = self.agent_manager.active.take() {
            self.retain_agent_node_log(&active.key);
            if let Some(run) = &self.capability_tools.agent {
                let mut output = nodes::completed(
                    &self.session,
                    &active.context,
                    run.events(),
                    run.message().into(),
                );
                output.types = active.types;
                self.agent_manager
                    .outputs
                    .insert(active.key.clone(), output);
                self.agent_manager.statuses.insert(
                    active.key,
                    "Completed; output references available at this revision".into(),
                );
            }
        }
    }
    pub(super) fn poll_agent_node(&mut self) {
        if self.agent_manager.session_id != Some(self.session.session_id()) {
            self.cancel_agent_node();
            self.agent_manager.outputs.clear();
            self.agent_manager.statuses.clear();
            self.agent_manager.logs.clear();
            self.agent_manager.session_id = Some(self.session.session_id());
        }
        self.agent_manager
            .outputs
            .retain(|_, output| output.current(&self.session));
        if let (Some(active), Some(run)) =
            (&self.agent_manager.active, &self.capability_tools.agent)
        {
            self.agent_manager.statuses.insert(
                active.key.clone(),
                format!("{:?}: {}", run.status(), run.message()),
            );
            match run.status() {
                aetherflow_headless::agents::Status::Complete => self.finish_agent_node(),
                aetherflow_headless::agents::Status::Failed
                | aetherflow_headless::agents::Status::Cancelled => {
                    if let Some(key) = self.agent_manager.active.as_ref().map(|a| a.key.clone()) {
                        self.retain_agent_node_log(&key);
                    }
                    self.agent_manager.active = None;
                }
                _ => {}
            }
        }
    }
    pub(super) fn start_agent_node(
        &mut self,
        workflow_id: &str,
        node_id: &str,
    ) -> Result<(), String> {
        // Called only by the explicit Run click after pending graph edits commit.
        if self.capability_agent_busy() {
            return Err("Finish or cancel the active agent / proposal first".into());
        }
        if !self.flush_fields() {
            return Err("Finish the current edit first".into());
        }
        let book = aetherflow_headless::workflows::read(self.session.document())?;
        let w = book
            .workflows
            .iter()
            .find(|w| w.id == workflow_id)
            .ok_or("Workflow disappeared")?;
        let node = w
            .nodes
            .iter()
            .find(|n| n.id == node_id)
            .ok_or("Node disappeared")?;
        let settings = node.agent.as_ref().ok_or("Select an Agent node")?;
        let package = self
            .agent_manager
            .packages
            .iter()
            .find(|p| p.key() == settings.package)
            .ok_or("Selected package version is unavailable; import it in Agent Manager")?
            .clone();
        let context = nodes::resolve(&self.session, w, node_id, &self.agent_manager.outputs)?;
        for (i, link) in node.inputs.iter().enumerate() {
            let kind = [
                defs::ResourceType::CompositionRef,
                defs::ResourceType::LayerRef,
                defs::ResourceType::AssetRef,
                defs::ResourceType::Data,
                defs::ResourceType::Text,
                defs::ResourceType::Image,
            ][i]
                .clone();
            if link.is_some() && !package.manifest.input_types.contains(&kind) {
                return Err("Package does not declare a connected input type".into());
            }
        }
        let prompt = nodes::prompt(&package, settings, &context)?;
        let text_approved = std::mem::take(&mut self.agent_manager.allow_text_assets);
        if package.manifest.permissions.text_assets && !text_approved {
            return Err("Approve text-asset writes for this run before starting".into());
        }
        let root = if package.manifest.permissions.text_assets {
            let path = aetherflow_headless::media::media_directory(&self.path);
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            Some(path.canonicalize().map_err(|e| e.to_string())?)
        } else {
            None
        };
        let grant = package.grant(
            &self.session,
            &context.composition,
            &context.layers,
            root.as_deref(),
        )?;
        let require_edit = settings.require_edit;
        if require_edit && package.manifest.report_contract.is_some() {
            return Err(
                "Validated brief reports are read-only; turn off Require a prepared edit".into(),
            );
        }
        if require_edit
            && !package
                .manifest
                .tools
                .iter()
                .any(|t| !matches!(t.as_str(), "composition.inspect" | "layer.inspect" | "project.revisionDelta"))
        {
            return Err("Task requires edits, but this package only enables inspection".into());
        }
        self.start_scoped_node_agent(
            grant,
            &package.manifest.model,
            &context.composition,
            prompt,
            package.limits(),
            require_edit,
        )?;
        if let Some(contract) = package.manifest.report_contract {
            self.capability_tools
                .agent
                .as_mut()
                .ok_or("Agent did not start")?
                .use_report_contract(contract)?;
        }
        if self.agent_manager.session_id != Some(self.session.session_id()) {
            self.agent_manager.outputs.clear();
            self.agent_manager.statuses.clear();
            self.agent_manager.logs.clear();
        }
        self.agent_manager.session_id = Some(self.session.session_id());
        let key = (workflow_id.into(), node_id.into());
        self.agent_manager.outputs.remove(&key);
        self.agent_manager.active = Some(Active {
            key: key.clone(),
            context,
            types: package.manifest.output_types.clone(),
        });
        self.agent_manager.statuses.insert(
            key,
            "Started explicitly; edits remain private until approval".into(),
        );
        self.agent_manager.allow_text_assets = false;
        Ok(())
    }
    /// Draw controls and return intent; the caller dispatches after graph saves.
    pub(super) fn agent_node_controls(
        &mut self,
        ui: &mut egui::Ui,
        workflow: &str,
        node: &mut aetherflow_headless::workflows::Node,
    ) -> bool {
        let Some(settings) = &mut node.agent else {
            return false;
        };
        ui.separator();
        ui.strong("Local Qwen Agent");
        egui::ComboBox::from_id_salt(("agent-package", &node.id))
            .selected_text(&settings.package)
            .width((ui.available_width() - 24.).max(30.))
            .show_ui(ui, |ui| {
                for package in &self.agent_manager.packages {
                    ui.selectable_value(
                        &mut settings.package,
                        package.key(),
                        format!("{} · {}", package.manifest.name, package.manifest.version),
                    );
                }
            });
        if ui.button("Agent Manager…").clicked() {
            self.agent_manager.open = true;
        }
        ui.add(
            egui::TextEdit::multiline(&mut settings.prompt)
                .desired_rows(4)
                .char_limit(2048)
                .hint_text("Task for connected resources"),
        );
        ui.checkbox(&mut settings.require_edit, "Require a prepared edit");
        ui.checkbox(
            &mut self.agent_manager.allow_text_assets,
            "Approve text-asset writes for this run",
        );
        ui.small("CompositionRef required. LayerRef narrows writable layers. References are checked against the live session. Local vision runs when required by the selected package; critiques are advisory.");
        let key = (workflow.into(), node.id.clone());
        let busy = self.capability_agent_busy();
        let start = ui
            .add_enabled(!busy, egui::Button::new("Run Agent"))
            .clicked();
        if self
            .agent_manager
            .active
            .as_ref()
            .is_some_and(|a| a.key == key)
        {
            if ui.button("Review prepared edit…").clicked() {
                self.capability_tools.open = true;
            }
            if ui.button("Cancel Agent").clicked() {
                self.stop_capability_tools();
            }
        }
        // Internal execution traces stay in agent_manager.logs, never in the artist Inspector.
        let output = self
            .agent_manager
            .outputs
            .get(&key)
            .filter(|o| o.current(&self.session));
        if let Some(status) = self.agent_manager.statuses.get(&key) {
            ui.label(if status.starts_with("Completed;") && output.is_none() {
                "Project changed; output references expired. Run Agent explicitly to refresh."
            } else {
                status.as_str()
            });
        }
        if let Some(output) = output {
            ui.collapsing("Structured result / references", |ui| {
                ui.monospace(serde_json::to_string_pretty(output).unwrap_or_default());
            });
        }
        start
    }
    pub(super) fn agent_manager_ui(&mut self, ctx: &egui::Context) {
        if !self.agent_manager.open {
            return;
        }
        let mut open = true;
        egui::Window::new("Agent Manager").open(&mut open).default_width(650.).show(ctx,|ui|{
            let state=&mut self.agent_manager;
            ui.label("Versioned local agents · no model training required");
            egui::ComboBox::from_id_salt("agent-manager-selection").selected_text(state.packages.get(state.selected).map_or("New agent",|p|p.manifest.name.as_str())).show_ui(ui,|ui|{
                for (index,p) in state.packages.iter().enumerate(){if ui.selectable_label(state.selected==index,p.key()).clicked(){state.selected=index;state.draft=p.clone();state.delete_armed=false;}}
            });
            ui.horizontal(|ui|{
                let new=ui.button("New").clicked();let duplicate=ui.button("Duplicate").clicked();
                if (new || duplicate) && state.packages.len()<64{
                    let mut p=state.draft.clone();let mut i=1;while state.packages.iter().any(|p|p.manifest.id==format!("custom-agent-{i}")){i+=1;}
                    p.manifest.id=format!("custom-agent-{i}");p.manifest.name=format!("Custom Agent {i}");p.manifest.version="1.0.0".into();state.packages.push(p.clone());state.selected=state.packages.len()-1;state.draft=p;
                }
                if ui.button("Import…").clicked(){if let Some(path)=rfd::FileDialog::new().add_filter("Agent package",&["json"]).pick_file(){
                    let result=(||{let file=std::fs::File::open(path).map_err(|e|e.to_string())?;use std::io::Read;let mut bytes=vec![];file.take(32769).read_to_end(&mut bytes).map_err(|e|e.to_string())?;Package::parse(&bytes)})();
                    match result{Ok(p)=>{if state.packages.iter().any(|v|v.key()==p.key()){state.message="Package version already loaded; duplicate or change version".into();}else if state.packages.len()<64{state.packages.push(p.clone());state.selected=state.packages.len()-1;state.draft=p;state.message="Imported as data; nothing executed".into();}},Err(e)=>state.message=e}
                }}
                if ui.button("Export…").clicked(){match state.draft.validate(){Ok(())=>{if let Some(path)=rfd::FileDialog::new().set_file_name(format!("{}.json",state.draft.key())).save_file(){state.message=std::fs::write(path,serde_json::to_vec_pretty(&state.draft).unwrap()).map_or_else(|e|e.to_string(),|_|"Exported package".into());}},Err(e)=>state.message=e}}
            });
            egui::ScrollArea::vertical().max_height(500.).show(ui,|ui|{
                let m=&mut state.draft.manifest;
                for (label,value) in [("Name",&mut m.name),("Package ID",&mut m.id),("Version",&mut m.version),("Description",&mut m.description),("Role",&mut m.role)] {ui.label(label);ui.text_edit_singleline(value);}
                egui::ComboBox::from_id_salt("agent-model").selected_text(&m.model).show_ui(ui,|ui|{for model in aetherflow_headless::agents::qwen::CREATIVE_MODELS {ui.selectable_value(&mut m.model,model.into(),model);}});
                ui.small("Approval: always · validation: latest scratch. Additional models require enrolled local providers.");
                {
                    use aetherflow_headless::agents::reports::Contract;
                    let label=match m.report_contract {
                        None=>"No structured report", Some(Contract::DesignBriefV1)=>"Design brief v1 (read only)",
                        Some(Contract::DesignBriefMeaningV1)=>"Meaning-only v1 (read only)",
                        Some(Contract::ContextAwareIntentV2)=>"Intent v2 draft (read only, experimental)",
                        Some(Contract::GeneralDesignV1)=>"General design plan (proposal data only)",
                        Some(Contract::StoryPlanV1)=>"Story plan (read-only proposal data)",
                        Some(Contract::CreativeWorkOrderV1)=>"Creative work order (read only)",
                    };
                    egui::ComboBox::from_id_salt("agent-report-contract").selected_text(label).show_ui(ui,|ui|{
                        for (value,label) in [(None,"No structured report"),
                            (Some(Contract::DesignBriefV1),"Design brief v1 (read only)"),
                            (Some(Contract::DesignBriefMeaningV1),"Meaning-only v1 (read only)"),
                            (Some(Contract::ContextAwareIntentV2),"Intent v2 draft (read only, experimental)")] {
                            ui.selectable_value(&mut m.report_contract,value,label);
                        }
                    });
                    if m.report_contract==Some(Contract::ContextAwareIntentV2) {
                        ui.small("Initial semantic draft. Context resolution, capability routing and production validation remain pending. Read-only permissions and inspection tools are required.");
                    }
                }
                ui.collapsing("Tools and Rust permissions",|ui|{
                    for tool in defs::TOOLS { let _ = agent_tool_checkbox(ui,m,tool); }
                    ui.checkbox(&mut m.permissions.creative,"Author entire connected compositions with general creative tools");
                    ui.checkbox(&mut m.permissions.lower_thirds,"Prepare scoped adaptive lower-thirds");
                    ui.checkbox(&mut m.permissions.rename,"Rename connected layers");ui.checkbox(&mut m.permissions.geometry,"Edit connected geometry / masks");ui.checkbox(&mut m.permissions.composition_settings,"Edit composition settings");ui.checkbox(&mut m.permissions.create_compositions,"Create compositions");ui.checkbox(&mut m.permissions.text_assets,"Generate text assets (separate per-run approval)");
                });
                ui.horizontal(|ui|{ui.label("Turns");ui.add(egui::DragValue::new(&mut m.max_steps).range(1..=if m.permissions.creative {128} else {32}));ui.label("Recoveries");ui.add(egui::DragValue::new(&mut m.max_recoveries).range(0..=4));ui.label("Seconds");ui.add(egui::DragValue::new(&mut m.timeout_seconds).range(1..=1200));});
                ui.collapsing("Input / output types",|ui|{for kind in [defs::ResourceType::CompositionRef,defs::ResourceType::LayerRef,defs::ResourceType::AssetRef,defs::ResourceType::Data,defs::ResourceType::Text,defs::ResourceType::Image] {
                    ui.horizontal(|ui|{ui.label(format!("{kind:?}"));for (label,types) in [("Input",&mut m.input_types),("Output",&mut m.output_types)] {let mut enabled=types.contains(&kind);if ui.checkbox(&mut enabled,label).changed(){if enabled{types.push(kind.clone());}else{types.retain(|k|k!=&kind);}}}});
                }});
                ui.label("INSTRUCTIONS.md");ui.add(egui::TextEdit::multiline(&mut state.draft.instructions).desired_rows(10).char_limit(6000));
            });
            if ui.button("Apply definition to this session").clicked(){match state.draft.validate(){Ok(())=>{if let Some(index)=state.packages.iter().position(|p|p.key()==state.draft.key()){state.packages[index]=state.draft.clone();state.selected=index;}else if state.packages.len()<64{state.packages.push(state.draft.clone());state.selected=state.packages.len()-1;}state.message="Definition applied; existing runs keep captured grants and instructions".into();},Err(e)=>state.message=e}}
            ui.horizontal(|ui|{
                if ui.button("Choose / reload library folder…").clicked(){if let Some(path)=rfd::FileDialog::new().pick_folder(){match path.canonicalize().map_err(|e|e.to_string()).and_then(|root|defs::load_library(&root).map(|p|(root,p))){Ok((root,packages))=>{state.root=Some(root);for p in packages{if let Some(old)=state.packages.iter_mut().find(|old|old.key()==p.key()){*old=p;}else if state.packages.len()<64{state.packages.push(p);}}state.message="Loaded versioned packages; no execution".into();},Err(e)=>state.message=e}}}
                if ui.button("Save version to library").clicked(){state.message=state.root.as_ref().ok_or("Choose a library folder first".to_string()).and_then(|root|state.draft.save(root)).map_or_else(|e|e,|_|"Saved manifest.json and INSTRUCTIONS.md".into());}
            });
            if let Some(root)=&state.root{ui.small(root.display().to_string());}
            ui.checkbox(&mut state.delete_armed,"Confirm deletion of selected definition and its saved version");
            if ui.add_enabled(state.delete_armed,egui::Button::new("Delete agent version")).clicked(){
                let p=state.packages[state.selected].clone();let result=if let Some(root)=&state.root{if root.join(p.key()).exists(){defs::delete(root,&p)}else{Ok(())}}else{Ok(())};
                match result{Ok(())=>{state.packages.remove(state.selected);if state.packages.is_empty(){state.packages.push(defs::examples().remove(0));}state.selected=0;state.draft=state.packages[0].clone();state.delete_armed=false;state.message="Deleted version; existing project references require another selection".into();},Err(e)=>state.message=e}
            }
            ui.label(&state.message);
        });
        self.agent_manager.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aetherflow_headless::{
        agents::{self, qwen::LocalQwen},
        capabilities::dispatch::Grant,
        session::Command,
        workflows as wf,
    };
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        Studio::from_parts(tx, rx, std::env::temp_dir())
    }
    #[test]
    fn actual_agent_tool_picker_delta_opt_in_stays_scoped_read_only() {
        use aetherflow_headless::capabilities::dispatch::{self,Invocation,Outcome};
        use std::sync::atomic::AtomicBool;
        let s=studio();let cid=s.session.document().composition().id.clone();
        assert!(defs::TOOLS.contains(&"project.revisionDelta"));
        let mut package=defs::examples().remove(0);
        let before=package.clone();
        let ctx=egui::Context::default();
        let mut rect=egui::Rect::NOTHING;
        let draw=|pkg:&mut Package,events:Vec<egui::Event>,rect:&mut egui::Rect|{
            let input=egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,480.))),events,..Default::default()};
            let _=ctx.run_ui(input,|ui|{*rect=agent_tool_checkbox(ui,&mut pkg.manifest,"project.revisionDelta").rect;});
        };
        draw(&mut package,vec![],&mut rect);let p=rect.center();
        for pressed in [true,false] {draw(&mut package,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}],&mut rect);}
        assert!(package.manifest.tools.iter().any(|t|t=="project.revisionDelta"));
        assert!(!before.manifest.tools.iter().any(|t|t=="project.revisionDelta"));
        assert_eq!(package.manifest.permissions,before.manifest.permissions);
        let reloaded=Package::parse(&serde_json::to_vec(&package).unwrap()).unwrap();
        assert_eq!(reloaded,package);
        let grant=package.grant(&s.session,&cid,&[],None).unwrap();
        let no=before.grant(&s.session,&cid,&[],None).unwrap();
        let invoke=|cap:&str,args:serde_json::Value|Invocation{version:1,session_id:s.session.session_id(),expected_revision:s.session.revision(),capability:cap.into(),arguments:args};
        let delta=invoke("project.revisionDelta",serde_json::json!({}));
        assert!(dispatch::invoke(&s.session,&no,&delta,&AtomicBool::new(false)).is_err());
        let Outcome::Inspected(v)=dispatch::invoke(&s.session,&grant,&delta,&AtomicBool::new(false)).unwrap() else {panic!("not read only")};
        assert_eq!(v["status"],"baselineCaptured");
        assert!(dispatch::invoke(&s.session,&grant,&invoke("composition.inspect",serde_json::json!({"compositionId":"out-of-scope","spatialBlueprint":{"frame":0}})),&AtomicBool::new(false)).is_err());
        assert!(dispatch::invoke(&s.session,&grant,&invoke("creative.edit",serde_json::json!({})),&AtomicBool::new(false)).is_err());
    }
    #[test]
    fn manager_and_node_repaints_do_not_start_models_or_edit_the_project() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        let w = wf::new_workflow("agent-ui", "Agents");
        let mut node = wf::new_node(&w, "agent");
        node.agent.as_mut().unwrap().prompt = "Rename a layer".into();
        s.agent_manager.open = true;
        for _ in 0..5 {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                assert!(!s.agent_node_controls(ui, &w.id, &mut node));
                s.agent_manager_ui(ui.ctx());
            });
            output.textures_delta.clear();
            s.poll_capabilities(&ctx);
        }
        assert!(s.capability_tools.agent.is_none());
        assert!(s.agent_manager.active.is_none());
        assert!(s.agent_manager.outputs.is_empty());
        assert_eq!(s.session.snapshot().document, before);
        assert!(s.session.history().actions.is_empty());
    }
    #[test]
    fn live_revision_invalidates_a_queued_node_without_launching_inference() {
        let mut s = studio();
        let c = s.session.document().composition().id.clone();
        let l = s.session.document().composition().layers[0].id.clone();
        let grant = Grant::read_only(&s.session, std::slice::from_ref(&c)).unwrap();
        let client = s.capability_tools.host.connect(&s.session, grant).unwrap();
        let model = LocalQwen::new(
            PathBuf::from("unused"),
            PathBuf::from("unused"),
            std::env::temp_dir(),
        );
        s.capability_tools.agent = Some(
            agents::Run::start(
                model,
                client.clone(),
                &s.session,
                c.clone(),
                "Inspect".into(),
                Default::default(),
            )
            .unwrap(),
        );
        s.capability_tools.client = Some(client);
        s.agent_manager.session_id = Some(s.session.session_id());
        s.agent_manager.active = Some(Active {
            key: ("workflow".into(), "node".into()),
            context: Context {
                composition: c,
                layers: vec![l.clone()],
                references: vec![],
                data: serde_json::Value::Null,
            },
            types: vec![],
        });
        s.session
            .apply(
                s.session.revision(),
                &[Command::Name {
                    layer: l,
                    value: "Human change".into(),
                }],
            )
            .unwrap();
        s.poll_capabilities(&egui::Context::default());
        assert_eq!(
            *s.capability_tools.agent.as_ref().unwrap().status(),
            agents::Status::Failed
        );
        assert!(s.agent_manager.active.is_none());
        assert!(s.agent_manager.outputs.is_empty());
        assert!(s.capability_tools.ticket.is_none());
        assert_eq!(s.session.history().actions.len(), 1);
    }
}
