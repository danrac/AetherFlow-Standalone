//! Advanced application-tool console and live owner-thread integration.
use super::*;
use aetherflow_headless::agents::{self, qwen::LocalQwen};
use aetherflow_headless::capabilities::{
    dispatch::{Grant, Invocation},
    live::{Client, Host, Reply, Response},
};
use std::sync::atomic::{AtomicBool, Ordering};
#[path="local_model_connection.rs"] mod local_model_connection;
pub(super) fn creative_local_library() -> Result<PathBuf,String> {
    let configured=aetherflow_headless::runtime_locations::library_root()?;
    if configured.is_none() && LocalQwen::bundled_default_available() {
        return aetherflow_headless::runtime_locations::default_models_root();
    }
    Ok(runtime_catalog::pilot_root(configured))
}
pub(super) fn local_provider(model_id: &str) -> Result<LocalQwen, String> {
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let store = creative_local_library()?;
    let scratch = std::env::temp_dir()
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !LocalQwen::worker_files_present(&project) {
        return Err("Enrolled Creative Assistant worker files are unavailable. This bundle or development checkout needs the matching worker sources.".into());
    }
    let mut provider = LocalQwen::new(project, store, scratch).with_model(model_id)?;
    if cfg!(debug_assertions) {
        if let Some(python) = std::env::var_os("AETHERFLOW_LOCAL_AGENT_PYTHON") {
            provider = provider.with_python(PathBuf::from(python))?;
        }
    }
    if !provider.installed() {
        return Err("Local model/runtime unavailable. Configure Runtime Manager; no demo or cloud fallback was used.".into());
    }
    Ok(provider)
}
pub(super) struct LocalRunOptions {
    pub require_edit: bool,
    pub progressive_tools: bool,
    pub native_review: bool,
    pub report_contract: Option<agents::reports::Contract>,
}
struct PreviewJob {
    origin: (u64, u64, u64),
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>>,
}
impl Drop for PreviewJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub(super) fn show_folder_organization_plan(ui:&mut egui::Ui,plan:&serde_json::Value){
    ui.label("Project folders only · no files moved");
    egui::ScrollArea::vertical().id_salt("folder-organization-preview").max_height(220.).show(ui,|ui|{
        for folder in plan["createdFolders"].as_array().into_iter().flatten(){
            ui.label(format!("Create {} inside {}",folder["name"].as_str().unwrap_or("Folder"),folder["parentName"].as_str().unwrap_or("Project root")));
        }
        for movement in plan["moves"].as_array().into_iter().flatten(){
            ui.label(format!("Move {}: {} → {}",movement["name"].as_str().unwrap_or("Item"),movement["fromFolderName"].as_str().unwrap_or("Project root"),movement["toFolderName"].as_str().unwrap_or("Project root")));
        }
    });
}
#[derive(Clone)]
struct ConnectionDraft {
    edits:bool, commit:bool, text:bool, generated:bool, create:bool, folders:bool,
    remember:bool, reopen:bool, imports:Vec<PathBuf>, local_host:bool, local_read:bool, model:Option<String>, standard_consent:Option<u64>, legacy_scope_session:Option<u64>,
}
#[derive(Clone)]
struct ProjectConnectionConsent{session:u64,document:String,model:Option<String>,authoring:bool}
pub struct State {
    pub open: bool,
    pub texture: Option<NativePreviewTexture>,
    pub host: Host,
    pub(super) external: Option<aetherflow_headless::capabilities::ipc::Server>,
    external_task_commit: bool,
    external_composition: Option<String>,
    external_import_paths: Vec<PathBuf>, // owner-selected paths until explicit connection
    external_import_count: usize,
    external_generated_inbox: bool,
    external_generated_inbox_path: Option<PathBuf>,
    external_folder_organization: bool,
    remembered_pairing: Option<aetherflow_headless::capabilities::paired_operator::Policy>,
    pairing_lease: Option<aetherflow_headless::capabilities::paired_operator::Lease>,
    remember_pairing: bool,
    reopen_paired_project: bool,
    connection_error: bool,
    preference_connection_baseline: Option<ConnectionDraft>,

    local_model_setup: local_model_connection::Setup,
    use_local_host:bool,
    selected_connection_model:Option<String>,
    standard_consent:Option<u64>,
    legacy_scope_session:Option<u64>,
    project_consent:Option<ProjectConnectionConsent>,
    local_read_allowed:bool,
    local_host:Option<local_model_connection::OwnedHost>,
    pub(super) local_host_failed:bool,
    local_host_exit_reason:Option<local_model_connection::HostExitReason>,
    pub(super) client: Option<Client>,
    pub(super) reply: Option<Reply>,
    pub(super) ticket: Option<(u64, String)>,
    job: Option<PreviewJob>,
    edits: bool,
    create: bool,
    text_assets: bool,
    capability: String,
    arguments: String,
    pub(super) message: String,
    agent_prompt: String,
    agent_require_edit: bool,
    pub(super) agent: Option<agents::Run<LocalQwen>>,
    pub(super) agent_log: String,
}
impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            texture: None,
            host: Host::default(),
            external: None,
            external_task_commit: false,
            external_composition: None,
            external_import_paths: Vec::new(),
            external_import_count: 0,
            external_generated_inbox: false,
            external_generated_inbox_path: None,
            external_folder_organization: false,
            remembered_pairing: None,pairing_lease:None,remember_pairing:false,reopen_paired_project:false,connection_error:false,preference_connection_baseline:None,
            local_model_setup:Default::default(),
            use_local_host:false,selected_connection_model:None,standard_consent:None,legacy_scope_session:None,project_consent:None,local_read_allowed:false,local_host:None,local_host_failed:false,local_host_exit_reason:None,
            client: None,
            reply: None,
            ticket: None,
            job: None,
            edits: false,
            create: false,
            text_assets: false,
            capability: "composition.inspect".into(),
            arguments: "{}".into(),
            message: String::new(),
            agent_prompt: String::new(),
            agent_require_edit: false,
            agent: None,
            agent_log: String::new(),
        }
    }
}
impl Studio {
    pub(super) fn capability_agent_busy(&self) -> bool {
        self.creative_assistant.batch_preview || self.creative_assistant.design.pending()
            || self.creative_assistant.motion_revision.active()
            || self.creative_assistant.template_variants.active()
            || self.creative_assistant.controller.busy()
            || self.capability_tools.agent.as_ref().is_some_and(|run| {
                run.status().running() || *run.status() == agents::Status::AwaitingApproval
            })
            || self.capability_tools.ticket.is_some()
    }
    pub(super) fn start_scoped_node_agent(
        &mut self,
        grant: Grant,
        model_id: &str,
        composition: &str,
        prompt: String,
        limits: agents::Limits,
        require_edit: bool,
    ) -> Result<(), String> {
        self.start_scoped_local_agent(
            grant,
            model_id,
            composition,
            prompt,
            limits,
            LocalRunOptions {
                require_edit,
                progressive_tools: false,
                native_review: false,
                report_contract: None,
            },
        )
    }
    pub(super) fn start_scoped_local_agent(
        &mut self,
        grant: Grant,
        model_id: &str,
        composition: &str,
        prompt: String,
        limits: agents::Limits,
        options: LocalRunOptions,
    ) -> Result<(), String> {
        if self.capability_agent_busy() {
            return Err("Finish or cancel the active application-tool proposal before running another agent".into());
        }
        let provider = self.studio_comparison_provider(model_id)?.with_progressive_tools(options.progressive_tools);
        let creative = aetherflow_headless::capabilities::dispatch::discover(&self.session, &grant)
            .map_err(|e| e.to_string())?["capabilities"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|t| t["id"] == "creative.edit"));
        let mut initial_limits = limits.clone();
        if creative {
            initial_limits.steps = initial_limits.steps.min(32);
        }
        self.stop_capability_tools();
        let client = self
            .capability_tools
            .host
            .connect(&self.session, grant)
            .map_err(|e| e.to_string())?;
        let mut run = match agents::Run::start(
            provider,
            client.clone(),
            &self.session,
            composition.into(),
            prompt,
            initial_limits,
        ) {
            Ok(run) => run,
            Err(e) => {
                self.capability_tools.host.disconnect(client.id());
                return Err(e);
            }
        };
        if let Some(contract) = options.report_contract {
            run.use_report_contract(contract)?;
        }
        if creative && options.report_contract.is_none() {
            run.enable_creative_planning()?;
            run.configure_creative_limits(limits)?;
            if options.native_review {
                run.enable_native_review()?;
            }
        }
        if options.require_edit {
            run.require_prepared_edit();
        }
        self.capability_tools.client = Some(client);
        self.capability_tools.agent = Some(run);
        self.capability_tools.agent_log.clear();
        self.capability_tools.message =
            "Agent node started explicitly; awaiting native results".into();
        Ok(())
    }
    fn clear_capability_preview(&mut self) {
        self.capability_tools.job = None;
        let texture = self.capability_tools.texture.take();
        self.release_native_preview(texture);
    }
    pub(super) fn stop_capability_tools(&mut self) {
        if let Some(host)=self.capability_tools.local_host.as_mut(){host.request_stop();}
        self.capability_tools.local_host_failed=false;self.capability_tools.local_host_exit_reason=None;
        self.cancel_external_assistant_prompt("Assistant connection closed.");
        self.clear_native_design();
        self.creative_assistant.artist_active = false;
        self.creative_assistant
            .controller
            .cancel(&mut self.capability_tools.host);
        if let Some(external) = self.capability_tools.external.take() {
            self.capability_tools.host.disconnect(external.client_id());
        }
        // The saved opt-in policy survives normal project replacement/quit;
        // only the live token and private locator are retired here.
        self.capability_tools.pairing_lease=None;
        self.capability_tools.external_composition = None;
        self.capability_tools.external_import_paths.clear();
        self.capability_tools.external_import_count = 0;
        self.capability_tools.external_generated_inbox=false;
        self.capability_tools.external_generated_inbox_path=None;

        if let Some(run) = &mut self.capability_tools.agent {
            run.cancel();
        }
        self.cancel_agent_node();
        if let Some(run) = self.capability_tools.agent.take() {
            self.capability_tools.agent_log =
                serde_json::to_string_pretty(run.events()).unwrap_or_default();
        }
        self.clear_capability_preview();
        if let Some(c) = self.capability_tools.client.take() {
            self.capability_tools.host.disconnect(c.id());
        }
        self.capability_tools.reply = None;
        self.capability_tools.ticket = None;
    }
    fn connect_capability_tools(&mut self) -> Result<(), String> {
        self.stop_capability_tools();
        if !self.flush_fields() {
            return Err("Finish the current edit first".into());
        }
        let c = self.session.document().composition();
        let id = c.id.clone();
        let mut grant = Grant::read_only(&self.session, std::slice::from_ref(&id))
            .map_err(|e| e.to_string())?;
        if self.capability_tools.create {
            grant
                .allow_composition_create(&self.session)
                .map_err(|e| e.to_string())?;
        }
        if self.capability_tools.edits {
            grant
                .allow_composition_update(&self.session, &id)
                .map_err(|e| e.to_string())?;
            let root = if self.capability_tools.text_assets {
                let path = aetherflow_headless::media::media_directory(&self.path);
                std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
                Some(path.canonicalize().map_err(|e| e.to_string())?)
            } else {
                None
            };
            for layer in &self.session.document().composition().layers {
                grant
                    .allow_layer_rename(&self.session, &id, &layer.id)
                    .map_err(|e| e.to_string())?;
                grant
                    .allow_geometry(&self.session, &id, &layer.id)
                    .map_err(|e| e.to_string())?;
                if let Some(root) = &root {
                    if layer
                        .source
                        .as_ref()
                        .and_then(|source| {
                            aetherflow_headless::text::source(self.session.document(), source)
                        })
                        .is_some()
                    {
                        grant
                            .allow_text_content(&self.session, &id, &layer.id, root)
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        if self.capability_tools.edits || self.capability_tools.create {
            let (root, fonts) = if self.capability_tools.text_assets {
                let root = aetherflow_headless::media::media_directory(&self.path);
                std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                (
                    root.canonicalize().map_err(|e| e.to_string())?,
                    aetherflow_headless::creative::system_fonts(),
                )
            } else {
                (
                    std::env::temp_dir()
                        .canonicalize()
                        .map_err(|e| e.to_string())?,
                    std::collections::BTreeMap::new(),
                )
            };
            let editable = if self.capability_tools.edits {
                vec![id.clone()]
            } else {
                vec![]
            };
            grant
                .allow_creative(
                    &self.session,
                    &editable,
                    aetherflow_headless::creative::Resources::new(&root, fonts)
                        .map_err(|e| e.to_string())?,
                    self.capability_tools.create,
                )
                .map_err(|e| e.to_string())?;
        }
        let client = self
            .capability_tools
            .host
            .connect(&self.session, grant)
            .map_err(|e| e.to_string())?;
        self.capability_tools.reply = Some(client.discover().map_err(|e| e.to_string())?);
        self.capability_tools.client = Some(client);
        self.capability_tools.arguments = serde_json::json!({"compositionId":id}).to_string();
        Ok(())
    }
    pub(super) fn load_remembered_pairing(&mut self,policy:Option<aetherflow_headless::capabilities::paired_operator::Policy>){
        self.capability_tools.remember_pairing=policy.is_some();
        self.capability_tools.reopen_paired_project=policy.as_ref().is_some_and(|p|p.reopen_on_launch);
        if let Some(p)=policy.as_ref().filter(|p|p.project_wide){
            self.capability_tools.selected_connection_model=p.assistant_model.clone();
            self.capability_tools.use_local_host=p.assistant_model.is_some();
        }
        self.capability_tools.remembered_pairing=policy;
    }
    fn connect_remembered_pairing(&mut self,store:&aetherflow_headless::capabilities::paired_operator::Store,p:&aetherflow_headless::capabilities::paired_operator::Policy,enrolling:bool)->Result<(),String>{
        if self.capability_tools.external.is_some(){return Err("Disconnect the existing local assistant first".into());}
        p.verify_open(std::path::Path::new(&self.path),&self.session.document().document_id,&self.session.document().composition().id,self.target.is_some()&&(p.project_wide||!self.session.dirty()))?;
        self.target.as_ref().ok_or("Save the exact project first")?.1.verify_saved().map_err(|e|e.to_string())?;
        let mut lease=store.begin(p,enrolling)?;
        self.capability_tools.external_import_paths.clear();self.capability_tools.external_folder_organization=false;
        let authoring=p.scope.edit&&p.assistant_model.is_none();
        self.capability_tools.external_generated_inbox=p.scope.generated&&authoring;
        if let Err(e)=self.start_external_mcp_scoped_mode(&lease.root,authoring,p.project_wide&&authoring,p.scope.commit&&authoring,p.scope.text&&authoring,false,&[],p.project_wide){self.capability_tools.external_generated_inbox=false;return Err(e);}
        if let Some(model)=p.assistant_model.as_deref(){
            let endpoint=self.capability_tools.external.as_ref().ok_or("Local project connection unavailable")?.path().to_path_buf();
            match local_model_connection::OwnedHost::start(&endpoint,model){
                Ok(host)=>self.capability_tools.local_host=Some(host),
                Err(e)=>{self.stop_capability_tools();return Err(e)}
            }
        }
        if let Err(e)=lease.publish(p,enrolling){self.stop_capability_tools();return Err(e);}
        self.capability_tools.pairing_lease=Some(lease);
        self.load_remembered_pairing(Some(p.clone()));
        if p.project_wide{
            self.capability_tools.selected_connection_model=p.assistant_model.clone();
            self.capability_tools.use_local_host=p.assistant_model.is_some();
            self.capability_tools.project_consent=Some(ProjectConnectionConsent{session:self.session.session_id(),document:self.session.document().document_id.clone(),model:p.assistant_model.clone(),authoring:p.scope.edit});
        }
        self.capability_tools.message="Project connection ready".into();
        Ok(())
    }
    pub(super) fn reconnect_remembered_pairing(&mut self)->Result<(),String>{
        let Some(p)=self.capability_tools.remembered_pairing.clone() else{return Ok(())};
        let store=aetherflow_headless::capabilities::paired_operator::Store::profile()?;
        self.connect_remembered_pairing(&store,&p,false)
    }
    fn authorize_remembered_pairing(&mut self)->Result<(),String>{
        use aetherflow_headless::capabilities::paired_operator::{Store,Scope};
        if self.capability_tools.create||self.capability_tools.external_folder_organization||!self.capability_tools.external_import_paths.is_empty(){
            return Err("Auto-connect supports this saved composition, text and generated inbox only. New compositions, folder organization and exact file imports require a separate session.".into());
        }
        if self.target.is_none()||self.session.dirty(){return Err("Save this project before remembering authorization".into());}
        self.target.as_ref().unwrap().1.verify_saved().map_err(|e|e.to_string())?;
        let store=Store::profile()?;
        let p=store.enroll_policy(PathBuf::from(&self.path).canonicalize().map_err(|_|"Save this project first")?,self.session.document().document_id.clone(),self.session.document().composition().id.clone(),
            self.capability_tools.reopen_paired_project,Scope{edit:self.capability_tools.edits,commit:self.capability_tools.external_task_commit,text:self.capability_tools.text_assets,generated:self.capability_tools.external_generated_inbox})?;
        self.connect_remembered_pairing(&store,&p,true)
    }
    fn forget_remembered_pairing(&mut self)->Result<(),String>{
        self.stop_capability_tools();
        aetherflow_headless::capabilities::paired_operator::Store::profile()?.forget()?;
        self.load_remembered_pairing(None);
        self.capability_tools.project_consent=None;self.capability_tools.standard_consent=None;self.capability_tools.legacy_scope_session=None;
        self.capability_tools.edits=false;self.capability_tools.create=false;self.capability_tools.text_assets=false;self.capability_tools.external_task_commit=false;self.capability_tools.external_folder_organization=false;
        self.capability_tools.message="Local assistant authorization revoked".into();Ok(())
    }
    /// Explicit operator launch shares the native owner grant path and never
    /// opens the review console or expands an existing connection.
    pub(super) fn start_operator_mcp(&mut self,plan:&aetherflow_headless::capabilities::operator_launch::Plan,before_session:u64)->Result<(),String>{
        plan.verify_open(std::path::Path::new(&self.path),&self.session.document().composition().id,
            self.session.session_id()!=before_session,self.target.is_some()&&!self.session.dirty())?;
        if self.capability_tools.external.is_some(){return Err("Revoke the existing connection before starting another".into());}
        self.target.as_ref().ok_or("Open a saved project first")?.1.verify_saved().map_err(|e|e.to_string())?;
        self.capability_tools.external_generated_inbox=plan.generated;
        let result=self.start_external_mcp_scoped(&plan.root,plan.edit,plan.create,plan.commit,plan.text,false,&plan.existing_workflows);
        if result.is_err(){self.capability_tools.external_generated_inbox=false;}
        result
    }
    pub(super) fn start_external_mcp(
        &mut self,
        root: &std::path::Path,
        edit_existing: bool,
        create: bool,
        task_commit: bool,
        text_assets: bool,
    ) -> Result<(), String> {
        self.start_external_mcp_scoped(root,edit_existing,create,task_commit,text_assets,true,&[])
    }
    fn start_external_mcp_scoped(
        &mut self,root:&std::path::Path,edit_existing:bool,create:bool,task_commit:bool,text_assets:bool,include_operator_references:bool,existing_workflows:&[String],
    )->Result<(),String>{
        self.start_external_mcp_scoped_mode(root,edit_existing,create,task_commit,text_assets,include_operator_references,existing_workflows,false)
    }
    fn start_external_mcp_scoped_mode(
        &mut self,root:&std::path::Path,edit_existing:bool,create:bool,task_commit:bool,text_assets:bool,include_operator_references:bool,existing_workflows:&[String],project_wide:bool,
    )->Result<(),String>{
        if self.capability_tools.external.is_some() {
            return Err("Revoke the existing external connection before changing its scope".into());
        }
        if !self.can_switch_connection_chat(){return Err("Finish the current assistant message before connecting.".into());}

        let import_paths=self.capability_tools.external_import_paths.clone();
        let generated_inbox=self.capability_tools.external_generated_inbox;
        if (!import_paths.is_empty()||generated_inbox)&&(!edit_existing||!task_commit){return Err("Image import enrollment requires separate active composition edit and bounded commit authorization".into());}
        let folder_organization=self.capability_tools.external_folder_organization;
        if folder_organization && (task_commit||edit_existing||create||text_assets){
            return Err("Project folder organization requires a separate connection with no other edit or commit permissions".into());
        }
        if task_commit && !edit_existing && !create {
            return Err(
                "Select an editing or creation scope before authorizing task commits".into(),
            );
        }
        if self.capability_agent_busy() {
            return Err(
                "Finish or discard the active proposal before starting a new external connection"
                    .into(),
            );
        }
        if !self.flush_fields() {
            return Err("Finish the current edit first".into());
        }
        if root.exists()
            || root.parent().and_then(|p| p.canonicalize().ok()).as_deref() != root.parent()
        {
            return Err("Choose a new scratch directory in a canonical parent".into());
        }
        std::fs::create_dir(root).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
        let media = root.join("Media");
        std::fs::create_dir(&media).map_err(|e| e.to_string())?;
        let ids = self
            .session
            .document()
            .compositions
            .iter()
            .map(|c| c.id.clone())
            .collect::<Vec<_>>();
        let mut grant = Grant::read_only(&self.session, &ids).map_err(|e| e.to_string())?;
        // The owner chose a persistent external MCP session. Keep its
        // existing authority and replenish only bounded preview admission.
        grant.allow_persistent_previews(&self.session).map_err(|e|e.to_string())?;
        // Explicit project connection also exposes at most 256 unassigned project assets.
        let sources=self.session.document().assets.iter()
            .take(if project_wide{self.session.document().assets.len()}else{256})
            .map(|a|a.id.clone()).collect::<Vec<_>>();
        for chunk in sources.chunks(256){grant.allow_asset_sources(&self.session,chunk).map_err(|e|e.to_string())?;}
        if project_wide&&!folder_organization{grant.allow_owner_project_imports(&self.session).map_err(|e|e.to_string())?;}
        if folder_organization{
            grant.allow_project_folder_organization(&self.session).map_err(|e|e.to_string())?;
            grant.restrict_tools(&["project.folderTree".into(),"project.organizeFolders".into()]).map_err(|e|e.to_string())?;
        }
        if edit_existing || create {
            let resources = aetherflow_headless::creative::Resources::new(
                &media,
                if text_assets {
                    aetherflow_headless::creative::system_fonts()
                } else {
                    Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
            // Remembered/explicit CLI scopes do not inherit independent
            // environment-based reference-library permissions on relaunch.
            let resources = if include_operator_references{resources.with_operator_references().map_err(|e|e.to_string())?}else{resources};
            let resources=if project_wide{
                let doc=self.session.document();
                let readable=|id:&str|sources.iter().any(|s|s==id)||doc.compositions.iter().any(|c|c.id==id);
                resources.with_project_workflows(doc,&readable).map_err(|e|e.to_string())?
            }else if existing_workflows.is_empty(){resources}else{
                let doc=self.session.document();let comp=doc.composition().id.clone();
                // Existing ordinary native read scope is unchanged. Exact graph
                // grant must not enroll an asset not already approved/readable.
                let readable=|id:&str|sources.iter().any(|s|s==id)||doc.compositions.iter().any(|c|c.id==id||c.layers.iter().any(|l|l.source.as_deref()==Some(id)));
                resources.with_existing_workflows(doc,&comp,existing_workflows,&readable).map_err(|e|e.to_string())?
            };
            let editable = if edit_existing&&project_wide {ids.clone()}else if edit_existing {
                vec![self.session.document().composition().id.clone()]
            } else {
                vec![]
            };
            grant
                .allow_creative(&self.session, &editable, resources, create)
                .map_err(|e| e.to_string())?;
            if task_commit {
                grant
                    .allow_task_commit(&self.session)
                    .map_err(|e| e.to_string())?;
            }
            grant
                .allow_save_new(&self.session, root.join("project.afp"))
                .map_err(|e| e.to_string())?;
        }
        if !import_paths.is_empty()||generated_inbox{
            let project=PathBuf::from(&self.path).canonicalize().map_err(|_|"Save this project before authorizing native image imports".to_string())?;
            if !project.is_file(){return Err("Save this project before authorizing native image imports".into());}
            let destination=aetherflow_headless::media::media_directory(&project.to_string_lossy());
            // Use the actual native project Media directory, never a model-selected destination.
            if destination.exists(){
                if !destination.is_dir()||destination.canonicalize().ok().as_deref()!=Some(destination.as_path()){return Err("Native Media directory must not be a symlink".into());}
            }else{
                std::fs::create_dir(&destination).map_err(|e|e.to_string())?;
            }
            if !import_paths.is_empty(){grant.allow_host_image_imports(&self.session,&import_paths,&root.join("AuthorizedImageSnapshots"),&destination).map_err(|e|e.to_string())?;}
            if generated_inbox{grant.allow_generated_image_inbox(&self.session,root,&destination).map_err(|e|e.to_string())?;}
            if generated_inbox&&project_wide&&edit_existing&&task_commit{grant.allow_hdri_generation(&self.session).map_err(|e|e.to_string())?;}
        }
        // Optional operator-authored constraints are captured before exposing a client.
        // Model tool arguments cannot add/remove these criteria or grant permissions.
        grant
            .protect_operator_manifest(&self.session)
            .map_err(|e| e.to_string())?;
        self.stop_capability_tools();
        let client = self
            .capability_tools
            .host
            .connect(&self.session, grant)
            .map_err(|e| e.to_string())?;
        let external = match aetherflow_headless::capabilities::ipc::Server::start_with_project_diagnostics(
            client.clone(),
            &root.join("connection.json"),
            self.session.session_id(),
            &self.session.document().document_id,
        ) {
            Ok(server) => server,
            Err(e) => {
                self.capability_tools.host.disconnect(client.id());
                return Err(e.to_string());
            }
        };
        let mailbox=if project_wide{self.capability_tools.host.attach_external_project_prompt(client.id(),&self.session)}else{self.capability_tools.host.attach_external_prompt(client.id(),&self.session)};
        if let Err(e)=mailbox{self.capability_tools.host.disconnect(client.id());return Err(e.to_string());}
        self.capability_tools.message="Project connection ready".into();
        self.capability_tools.client = Some(client);
        self.capability_tools.edits = edit_existing;
        self.capability_tools.create = create;
        self.capability_tools.text_assets = text_assets;
        self.capability_tools.external_task_commit = task_commit;
        self.capability_tools.external_composition = Some(self.session.document().composition().id.clone());
        self.capability_tools.external_import_count=import_paths.len();
        self.capability_tools.external_generated_inbox=generated_inbox;
        self.capability_tools.external_generated_inbox_path=generated_inbox.then(||root.join("GeneratedAssets"));
        self.capability_tools.external = Some(external);
        self.select_connected_assistant_in_preferences();
        Ok(())
    }
    fn start_capability_agent(&mut self) -> Result<(), String> {
        if self.capability_tools.agent_require_edit
            && !self.capability_tools.edits
            && !self.capability_tools.create
        {
            return Err("This task requires a prepared edit; grant scoped editing or composition creation first".into());
        }
        let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let store =
            runtime_catalog::pilot_root(aetherflow_headless::runtime_locations::library_root()?);
        if !LocalQwen::available(&project, &store) {
            return Err("Local Qwen development provider unavailable; connect the existing model library and generation Python runtime in Runtime Manager".into());
        }
        let scratch = std::env::temp_dir()
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let model = LocalQwen::new(project, store, scratch);
        self.connect_capability_tools()?;
        self.capability_tools.reply = None;
        let client = self
            .capability_tools
            .client
            .as_ref()
            .ok_or("Connect first")?
            .clone();
        let mut run = agents::Run::start(
            model,
            client,
            &self.session,
            self.session.document().composition().id.clone(),
            self.capability_tools.agent_prompt.clone(),
            agents::Limits::default(),
        )?;
        if self.capability_tools.agent_require_edit {
            run.require_prepared_edit();
        }
        if self.capability_tools.edits || self.capability_tools.create {
            run.enable_creative_planning()?;
            run.configure_creative_limits(agents::Limits::creative())?;
        }
        self.capability_tools.agent = Some(run);
        self.capability_tools.agent_log.clear();
        self.capability_tools.message = "Qwen agent started; edits require approval".into();
        Ok(())
    }
    fn run_capability_tool(&mut self) -> Result<(), String> {
        self.submit_capability_tool(false)
    }
    fn extend_capability_tool(&mut self) -> Result<(), String> {
        self.submit_capability_tool(true)
    }
    fn submit_capability_tool(&mut self, extend: bool) -> Result<(), String> {
        if !extend
            && !matches!(
                self.capability_tools.capability.as_str(),
                "composition.inspect" | "layer.inspect"
            )
        {
            self.clear_capability_preview();
            self.capability_tools.ticket = None;
        }
        let client = self
            .capability_tools
            .client
            .as_ref()
            .ok_or("Connect to the active composition first")?;
        let arguments =
            serde_json::from_str(&self.capability_tools.arguments).map_err(|e| e.to_string())?;
        let invocation = Invocation {
            version: 1,
            session_id: self.session.session_id(),
            expected_revision: self.session.revision(),
            capability: self.capability_tools.capability.clone(),
            arguments,
        };
        let reply = if extend {
            let id = self
                .capability_tools
                .ticket
                .as_ref()
                .ok_or("Prepare an edit first")?
                .0;
            client.extend(id, invocation)
        } else {
            client.invoke(invocation)
        }
        .map_err(|e| e.to_string())?;
        self.capability_tools.reply = Some(reply);
        Ok(())
    }
    pub(super) fn preview_capability_scratch(&mut self) -> Result<(), String> {
        if self.capability_tools.reply.is_some() || self.capability_tools.job.is_some() {
            return Err("Wait for the current preview request".into());
        }
        let (ticket, comp) = self
            .capability_tools
            .ticket
            .clone()
            .ok_or("No current prepared edit")?;
        let client = self
            .capability_tools
            .client
            .as_ref()
            .ok_or("Agent disconnected")?;
        if !self
            .capability_tools
            .host
            .pending_is_current(&self.session, client.id(), ticket)
        {
            return Err("Prepared edit expired".into());
        }
        self.capability_tools.reply = Some(
            client
                .preview(ticket, comp, self.frame, 1)
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }
    pub(super) fn approve_capability_tool(&mut self) -> Result<(), String> {
        if super::assistant_debug_command::gemma_direct_preview_build() {
            return Err("Apply is disabled in the isolated Gemma preview test".into());
        }
        if !self.flush_fields() {
            return Err("Finish the current edit first".into());
        }
        let id = self
            .capability_tools
            .client
            .as_ref()
            .ok_or("Connect first")?
            .id();
        let preview = self
            .capability_tools
            .ticket
            .as_ref()
            .ok_or("Prepare an edit first")?
            .0;
        let before_revision = self.session.revision();
        let label = if self.capability_tools.agent.is_some() {
            "Qwen agent task"
        } else {
            "Application tools edit"
        };
        let committed_revision = self
            .capability_tools
            .host
            .approve(&mut self.session, id, preview, label)
            .map_err(|e| e.to_string())?;
        self.finish_agent_node();
        if let Some(run) = self.capability_tools.agent.take() {
            self.capability_tools.agent_log =
                serde_json::to_string_pretty(run.events()).unwrap_or_default();
        }
        self.capability_tools.ticket = None;
        self.clear_capability_preview();
        self.ensure_selection();
        self.sync_pen();
        self.fields_for = None;
        self.playing = false;
        self.frame = self
            .frame
            .min(editor::timeline_frames(self.session.document()).map_err(|e| e.to_string())? - 1);
        self.edit_started = Some(Instant::now());
        self.status = if committed_revision == before_revision {
            "Application tools proposal made no changes".into()
        } else {
            "Application tools edit applied · one undo action".into()
        };
        self.capability_tools.message = self.status.clone();
        Ok(())
    }
    pub(super) fn poll_capabilities(&mut self, ctx: &egui::Context) {
        if let Some(host)=self.capability_tools.local_host.as_mut(){
            let stopping=host.stopping();
            if host.finished(){
                let reason=host.exit_reason();
                self.capability_tools.local_host.take();
                if !stopping{
                    // Keep any pending native review available until the
                    // owner explicitly disconnects; never silently fall back.
                    self.cancel_external_assistant_prompt(reason.message());
                    self.capability_tools.local_host_failed=true;
                    self.capability_tools.local_host_exit_reason=Some(reason);
                    self.capability_tools.connection_error=true;
                    self.capability_tools.message=reason.message().into();
                }
            }else{ctx.request_repaint_after(Duration::from_millis(100));}
        }
        if self
            .capability_tools
            .external
            .as_ref()
            .is_some_and(|e| e.session_id != self.session.session_id())
        {
            self.stop_capability_tools();
            self.capability_tools.message =
                "External connection revoked after project replacement".into();
        }
        let selected = self.selected_ids().into_iter().collect();
        self.capability_tools.host.set_view(
            &self.session,
            self.frame,
            selected,
            Some(self.project_selection.clone()),
        );
        let parked=self.authored_viewer_policy_parked();
        self.capability_tools.host.set_authored_viewer(&self.session,self.frame,preview::divisor(self.ux.prefs.preview_divisor),parked);
        let previous_revision = self.session.revision();
        self.capability_tools.host.set_native_generation_busy(self.authoring.nodes.workflows.generation.is_running());
        self.capability_tools.host.poll_mut(&mut self.session);
        if self.capability_tools.host.hdri_generation_busy(){ctx.request_repaint_after(Duration::from_millis(100));}

        self.poll_external_assistant_prompt();
        if let Some(frame) = self.capability_tools.host.take_requested_frame() {
            self.frame = frame;
            self.playing = false;
            self.fields_for = None;
        }
        if let Some((sid, path, target)) = self.capability_tools.host.take_saved_target() {
            if sid == self.session.session_id() {
                let next_path=path.display().to_string();
                let previous_path=self.path.clone();
                if !self.session.dirty() && target.verify_saved().is_ok() {
                    self.rebind_creative_checkpoint_path(sid,&previous_path,&next_path);
                }
                self.path=next_path;
                self.target = Some((self.path.clone(), target));
            }
        }
        if self.session.revision() != previous_revision {
            self.ensure_selection();
            self.sync_pen();
            self.fields_for = None;
            self.playing = false;
            if let Ok(frames) = editor::timeline_frames(self.session.document()) {
                self.frame = self.frame.min(frames - 1);
            }
            self.edit_started = Some(Instant::now());
            self.status = "Authorized agent operation applied · native undo available".into();
        }
        if let Some(external) = &self.capability_tools.external {
            let ticket = self
                .capability_tools
                .host
                .pending_summary(&self.session, external.client_id())
                .and_then(|summary| {
                    Some((
                        summary["previewId"].as_u64()?,
                        summary["compositionId"].as_str()?.to_owned(),
                    ))
                });
            if self.capability_tools.ticket != ticket {
                self.capability_tools.ticket = ticket;
                self.clear_capability_preview();
            }
        }
        if self.capability_tools.external.is_some() {
            ctx.request_repaint_after(Duration::from_millis(25));
        }

        if let Some(run) = &mut self.capability_tools.agent {
            run.poll(&self.session);
            if let Some(ticket) = run.proposal() {
                if self
                    .capability_tools
                    .ticket
                    .as_ref()
                    .is_none_or(|(id, _)| *id != ticket.0)
                {
                    self.capability_tools.ticket = Some(ticket);
                }
            }
            self.capability_tools.message = match run.status() {
                agents::Status::Complete if matches!(run.validated_report(),Some(agents::reports::Validated::Design(_))) =>
                    "Design report complete; Creative Assistant compiles and validates scratch options separately. No live edits.".into(),
                agents::Status::Complete => format!(
                    "Qwen finished with no prepared edits. Model report: {}",
                    run.message()
                ),
                agents::Status::AwaitingApproval => format!(
                    "Prepared proposal requires your approval. Model report: {}",
                    run.message()
                ),
                _ => format!("Qwen: {:?} · {}", run.status(), run.message()),
            };
            if run.status().running() {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        self.poll_agent_node();
        if self
            .capability_tools
            .ticket
            .as_ref()
            .is_some_and(|(ticket, _)| {
                self.capability_tools.client.as_ref().is_none_or(|c| {
                    !self
                        .capability_tools
                        .host
                        .pending_is_current(&self.session, c.id(), *ticket)
                })
            })
        {
            self.capability_tools.ticket = None;
            self.clear_capability_preview();
            self.capability_tools.message =
                "Prepared state expired after a project edit or cancellation".into();
        }
        let response = self
            .capability_tools
            .reply
            .as_ref()
            .and_then(|rx| match rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(aetherflow_headless::error(
                    "SESSION_CLOSED",
                    "queue",
                    "Tool response disconnected",
                ))),
            });
        if let Some(response) = response {
            self.capability_tools.reply = None;
            match response {
                Ok(Response::Inspected(value)) => {
                    self.capability_tools.message = serde_json::to_string_pretty(&value).unwrap()
                }
                Ok(Response::Prepared(value)) => {
                    self.capability_tools.ticket = Some((
                        value["previewId"].as_u64().unwrap(),
                        value["compositionId"].as_str().unwrap().into(),
                    ));
                    self.capability_tools.message = serde_json::to_string_pretty(&value).unwrap();
                }
                Ok(Response::Review(_)) => {
                    self.capability_tools.message =
                        "Use an Agent run for supervised local vision review".into();
                }
                Ok(Response::Preview(request)) => {
                    self.clear_capability_preview();
                    let origin = request.provenance();
                    let cancel = Arc::new(AtomicBool::new(false));
                    let worker_cancel = cancel.clone();
                    let (tx, rx) = mpsc::channel();
                    let context = ctx.clone();
                    std::thread::spawn(move || {
                        let result = request
                            .render(&worker_cancel)
                            .map_err(|e| e.to_string())
                            .and_then(|frame| {
                                let divisor =
                                    frame.width().max(frame.height()).div_ceil(512).max(1);
                                aetherflow_headless::gpu_display::prepare_canvas_sized(
                                    &frame,
                                    frame.width().div_ceil(divisor),
                                    frame.height().div_ceil(divisor),
                                    &|| worker_cancel.load(Ordering::Acquire),
                                )
                                .map(Arc::new)
                                .map_err(|e| e.to_string())
                            });
                        let _ = tx.send(result);
                        context.request_repaint();
                    });
                    self.capability_tools.job = Some(PreviewJob { origin, cancel, rx });
                }
                Err(e) => {
                    if self.creative_assistant.batch_preview
                        && self.capability_tools.agent.is_none()
                        && self.capability_tools.external.is_none()
                    {
                        use aetherflow_headless::agents::direct_batch_prototype as direct;
                        let failure = direct::PreparationFailure::native(&e);
                        direct::record_preparation_failure(failure);
                        self.creative_assistant.batch_preparation_failure = Some(failure);
                        self.capability_tools.message = failure.message().into();
                    } else {
                        self.capability_tools.message = e.to_string();
                    }
                }
            }
        }
        let completed =
            self.capability_tools
                .job
                .as_ref()
                .and_then(|job| match job.rx.try_recv() {
                    Ok(v) => Some(v),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Some(Err("Preview worker disconnected".into()))
                    }
                });
        if let Some(result) = completed {
            let job = self.capability_tools.job.take().unwrap();
            let valid = job.origin.0 == self.session.session_id()
                && job.origin.1 == self.session.revision()
                && self.capability_tools.client.as_ref().is_some_and(|c| {
                    self.capability_tools.host.pending_is_current(
                        &self.session,
                        c.id(),
                        job.origin.2,
                    )
                });
            if valid {
                let result = result.and_then(|output| {
                    let state = self
                        .gpu_render_state
                        .as_ref()
                        .ok_or("No native GPU display device")?;
                    let id = state.renderer.write().register_native_texture(
                        &state.device,
                        output.view(),
                        eframe::wgpu::FilterMode::Linear,
                    );
                    self.capability_tools.texture = Some(NativePreviewTexture { id, output });
                    Ok(())
                });
                if let Err(e) = result {
                    self.capability_tools.message = e;
                }
            }
        }
        if self.capability_tools.reply.is_some() || self.capability_tools.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
    /// Presentation is not authorization. A local MCP client remains connected
    /// until explicit revoke, project replacement, or Studio shutdown.
    fn close_capability_console(&mut self) {
        self.capability_tools.open = false;
        if self.capability_tools.external.is_none() {
            self.stop_capability_tools();
        }
    }

    pub(super) fn begin_external_permission_draft(&mut self){
        let c=&mut self.capability_tools;
        c.preference_connection_baseline=Some(ConnectionDraft{edits:c.edits,commit:c.external_task_commit,text:c.text_assets,generated:c.external_generated_inbox,create:c.create,folders:c.external_folder_organization,remember:c.remember_pairing,reopen:c.reopen_paired_project,imports:c.external_import_paths.clone(),local_host:c.use_local_host,local_read:c.local_read_allowed,model:c.selected_connection_model.clone(),standard_consent:c.standard_consent,legacy_scope_session:c.legacy_scope_session});
    }
    pub(super) fn finish_external_permission_draft(&mut self){self.capability_tools.preference_connection_baseline=None;}
    pub(super) fn cancel_external_permission_draft(&mut self){
        let c=&mut self.capability_tools;
        if let Some(d)=c.preference_connection_baseline.take(){
            if c.external.is_none()&&c.remembered_pairing.is_none(){
                c.edits=d.edits;c.external_task_commit=d.commit;c.text_assets=d.text;c.external_generated_inbox=d.generated;c.create=d.create;c.external_folder_organization=d.folders;c.remember_pairing=d.remember;c.reopen_paired_project=d.reopen;c.external_import_paths=d.imports;c.use_local_host=d.local_host;c.local_read_allowed=d.local_read;c.selected_connection_model=d.model;c.standard_consent=d.standard_consent;c.legacy_scope_session=d.legacy_scope_session;
            }
        }
    }
    fn matching_project_consent(&self)->Option<ProjectConnectionConsent>{
        let model=self.capability_tools.selected_connection_model.clone();
        let p=self.capability_tools.project_consent.as_ref().filter(|p|p.session==self.session.session_id()&&p.document==self.session.document().document_id&&(p.authoring||model.is_some()))?;
        Some(ProjectConnectionConsent{session:p.session,document:p.document.clone(),authoring:model.is_none()&&p.authoring,model})
    }
    fn remembered_scope_allows_current(&self)->bool{
        self.capability_tools.remembered_pairing.as_ref().is_some_and(|p|p.project_wide&&(p.scope.edit||self.capability_tools.selected_connection_model.is_some())&&p.verify_open(std::path::Path::new(&self.path),&self.session.document().document_id,&self.session.document().composition().id,self.target.is_some()).is_ok())
    }
    fn remembered_project_matches(&self)->bool{
        self.remembered_scope_allows_current()&&self.capability_tools.remembered_pairing.as_ref().is_some_and(|p|p.assistant_model==self.capability_tools.selected_connection_model)
    }
    fn connect_project_consent(&mut self,model:Option<String>,authoring:bool,remember:bool)->Result<(),String>{
        if self.capability_tools.external.is_some()||self.capability_tools.local_host.is_some(){return Err("Disconnect the current assistant first.".into());}
        // Automatic local inspection is qualified independently; native edit
        // authority is not silently enrolled for an unqualified local model.
        if model.is_some()&&authoring{return Err("This local model is not qualified for authoring yet.".into());}
        if model.is_some()&&!local_model_connection::OwnedHost::available(){return Err("Packaged local assistant unavailable.".into());}
        let generated=authoring&&self.target.is_some();
        self.capability_tools.external_generated_inbox=generated;
        self.capability_tools.external_folder_organization=false;
        if !authoring{self.capability_tools.external_import_paths.clear();}
        // Remembered project records deliberately cannot inherit external file
        // selections across sessions. Such exact imports stay in this session.
        let same_project=self.capability_tools.remembered_pairing.as_ref().filter(|p|p.verify_open(std::path::Path::new(&self.path),&self.session.document().document_id,&p.composition,self.target.is_some()).is_ok()).cloned();
        if remember&&self.capability_tools.external_import_paths.is_empty()&&self.target.is_some()&&(self.capability_tools.remembered_pairing.is_none()||same_project.is_some()){
            use aetherflow_headless::capabilities::paired_operator::{Scope,Store};
            let store=Store::profile()?;
            if let Some(previous)=same_project{
                let full=authoring||(previous.project_wide&&previous.scope.edit);
                let p=store.replace_project_configuration(&previous,Scope{edit:full,commit:full,text:full,generated:full},model.clone())?;
                self.load_remembered_pairing(Some(p.clone()));
                self.connect_remembered_pairing(&store,&p,false)?;
            }else{
                let p=store.enroll_project_policy(PathBuf::from(&self.path).canonicalize().map_err(|_|"Save this project first")?,self.session.document().document_id.clone(),self.session.document().composition().id.clone(),self.capability_tools.reopen_paired_project,Scope{edit:authoring,commit:authoring,text:authoring,generated},model.clone())?;
                self.connect_remembered_pairing(&store,&p,true)?;
            }
        }else{
            let root=std::env::temp_dir().canonicalize().map_err(|e|e.to_string())?.join(format!("aetherflow-project-{}",uuid::Uuid::new_v4()));
            self.start_external_mcp_scoped_mode(&root,authoring,authoring,authoring,authoring,false,&[],true)?;
            if let Some(tag)=model.as_deref(){
                let endpoint=self.capability_tools.external.as_ref().ok_or("Local project connection unavailable")?.path().to_path_buf();
                match local_model_connection::OwnedHost::start(&endpoint,tag){Ok(host)=>self.capability_tools.local_host=Some(host),Err(e)=>{self.stop_capability_tools();return Err(e);}}
            }
        }
        let approved_authoring=authoring||self.capability_tools.project_consent.as_ref().is_some_and(|p|p.session==self.session.session_id()&&p.document==self.session.document().document_id&&p.authoring)||self.capability_tools.remembered_pairing.as_ref().is_some_and(|p|p.project_wide&&p.scope.edit&&p.verify_open(std::path::Path::new(&self.path),&self.session.document().document_id,&self.session.document().composition().id,self.target.is_some()).is_ok());
        self.capability_tools.project_consent=Some(ProjectConnectionConsent{session:self.session.session_id(),document:self.session.document().document_id.clone(),model,authoring:approved_authoring});
        Ok(())
    }
    /// Composer reconnect is a connection action, never a Send. A fresh
    /// project must explicitly approve its scope in the same Preferences page.
    pub(super) fn local_host_failure_message(&self)->Option<&'static str>{
        self.capability_tools.local_host_exit_reason.map(|reason|reason.message())
    }
    pub(super) fn assistant_connection_starting(&self)->bool{
        self.capability_tools.local_host.as_ref().is_some_and(|host|!host.stopping())&&!self.capability_tools.local_host_failed
    }
    pub(super) fn assistant_connection_stopping(&self)->bool{
        self.capability_tools.local_host.as_ref().is_some_and(|host|host.stopping())
    }
    pub(super) fn cancel_assistant_connection_start(&mut self){self.stop_capability_tools();}
    pub(super) fn reconnect_assistant_from_composer(&mut self){
        if self.capability_tools.local_host.as_ref().is_some_and(|host|host.stopping()){return}
        if !self.can_switch_connection_chat(){return}
        if self.capability_tools.external.is_some()&&!self.capability_tools.local_host_failed{
            // Service exists; do not revoke an assistant that is about to
            // attach. The mailbox poll is the real readiness signal.
            self.capability_tools.message="Connection ready. Waiting for your assistant.".into();return;
        }
        let approved=self.matching_project_consent();
        let remembered=self.remembered_project_matches();
        let covered=self.remembered_scope_allows_current();
        if !remembered&&!covered&&approved.is_none(){self.open_external_assistant_settings();return;}
        if self.capability_tools.external.is_some(){self.stop_capability_tools();}
        if self.capability_tools.local_host.is_some(){return;}
        let result=if remembered{self.reconnect_remembered_pairing()}else if let Some(p)=approved{self.connect_project_consent(p.model,p.authoring,false)}else if covered{let model=self.capability_tools.selected_connection_model.clone();self.connect_project_consent(model.clone(),model.is_none(),false)}else{Ok(())};
        match result{Ok(())=>{self.capability_tools.connection_error=false;self.capability_tools.local_host_failed=false;},Err(e)=>{self.capability_tools.connection_error=true;self.capability_tools.message=e;self.open_external_assistant_settings();}}
    }
    pub(super) fn external_mcp_settings(&mut self, ui: &mut egui::Ui) {
        let connected=self.capability_tools.external.is_some();
        let remembered=self.capability_tools.remembered_pairing.is_some();
        use aetherflow_headless::capabilities::external_prompts::Status;
        let status=self.capability_tools.host.external_prompt_status(&self.session);
        let label=if !connected{"Not connected"}else{match status{Status::Ready=>"Messages ready",Status::Pending=>"Message waiting",Status::Accepted=>"Message delivered",Status::Replied=>"Reply received",_=>"Connection ready"}};
        self.capability_tools.local_model_setup.scope(self.session.session_id());
        self.capability_tools.local_model_setup.poll();
        if !connected{
            let before=self.capability_tools.selected_connection_model.clone();
            let stopped=self.capability_tools.local_host.is_none();
            let selected=&mut self.capability_tools.selected_connection_model;
            let setup=&mut self.capability_tools.local_model_setup;
            ui.horizontal(|ui|{
                ui.label("Model");
                ui.add_enabled_ui(stopped,|ui|{
                    egui::ComboBox::from_id_salt("assistant-model-selection").selected_text(selected.as_deref().unwrap_or("Connected assistant")).show_ui(ui,|ui|{
                        ui.selectable_value(selected,None,"Connected assistant");
                        if local_model_connection::OwnedHost::supported(){
                            if let Some(models)=setup.inventory.as_ref().and_then(|v|v.models.as_ref().ok()){
                                for model in models{ui.selectable_value(selected,Some(model.name.clone()),&model.name);}
                            }
                            if ui.add_enabled(!setup.pending(),egui::Button::new("Check installed models")).clicked(){setup.refresh();}
                            if setup.pending(){ui.small("Checking installed models…");ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));}
                        }
                    });
                });
            });
            if before!=self.capability_tools.selected_connection_model{
                self.capability_tools.use_local_host=self.capability_tools.selected_connection_model.is_some();
                self.capability_tools.standard_consent=None;self.capability_tools.local_read_allowed=false;
            }
            if let Some(model)=self.capability_tools.selected_connection_model.as_deref(){
                ui.small(if setup.model_available(model){"Installed local model · inspection only"}else{"Check that this model is installed."});
                if !local_model_connection::OwnedHost::available(){ui.small("Packaged local assistant unavailable.");}
            }
        }
        ui.horizontal(|ui|{ui.strong("Connection status");ui.label(if self.capability_tools.local_host_failed{"Local assistant stopped"}else if self.capability_tools.local_host.as_ref().is_some_and(|host|host.stopping()){"Stopping local assistant"}else if label=="Connection ready"{self.capability_tools.local_host.as_ref().map_or(label,|host|host.wait_label())}else{label});});
        if connected&&self.capability_tools.selected_connection_model.is_none()&&!self.capability_tools.local_host_failed {ui.small("Open your assistant separately if needed to read or reply.");}
        if let Some(vision)=self.capability_tools.local_host.as_ref().and_then(|host|host.vision_available()){
            ui.small(if vision{"Image attachments verified for this local model."}else{"Text only: image recognition not verified for this local model."});
        }
        if connected&&!self.connection_chat_selected(){
            ui.small("Chat is using a different mode.");
            if ui.add_enabled(self.can_switch_connection_chat(),egui::Button::new("Use connected assistant")).clicked(){self.select_connected_assistant_in_preferences();}
        }
        ui.add_space(8.);
        let(scope_edit,scope_commit,scope_text,scope_generated,scope_create,scope_folder)=if let Some(p)=&self.capability_tools.remembered_pairing{
            (p.scope.edit,p.scope.commit,p.scope.text,p.scope.generated,false,false)
        }else{(self.capability_tools.edits,self.capability_tools.external_task_commit,self.capability_tools.text_assets,self.capability_tools.external_generated_inbox,self.capability_tools.create,self.capability_tools.external_folder_organization)};
        let local=self.capability_tools.selected_connection_model.is_some();
        let session_id=self.session.session_id();
        let already_approved=self.matching_project_consent().is_some()||self.remembered_scope_allows_current();
        egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(12)).show(ui,|ui|{
            ui.strong("Project permissions");
            if local{
                ui.label("Inspect this project with the selected local model. Native editing is not yet qualified.");
            }else{
                ui.label("Read and edit this project: compositions, layers, nodes, effects, text and fonts.");
                ui.label("Create working copies and apply bounded edits; generated images in saved projects.");
            }
            ui.small("No other projects, arbitrary files, or network access. Imports require selected files.");
            if self.target.is_some(){ui.small("Consent may be remembered for this saved project only.");}
            let mut allow=already_approved||self.capability_tools.standard_consent==Some(session_id);
            if ui.add_enabled(!connected&&!already_approved,egui::Checkbox::new(&mut allow,if local{"Allow this project inspection"}else{"Allow these project permissions"})).changed(){
                self.capability_tools.standard_consent=allow.then_some(session_id);
                self.capability_tools.local_read_allowed=local&&allow;
            }
        });
        ui.add_space(8.);
        ui.horizontal(|ui|{
            if connected {
                if ui.button("Disconnect").clicked(){self.stop_capability_tools();self.capability_tools.message="Disconnected".into();self.capability_tools.connection_error=false;self.begin_external_permission_draft();}
            }else {
                let model=self.capability_tools.selected_connection_model.clone();
                let standard=self.capability_tools.standard_consent==Some(session_id)||already_approved;
                let legacy_matching=self.capability_tools.remembered_pairing.as_ref().is_some_and(|p|!p.project_wide&&p.verify_open(std::path::Path::new(&self.path),&self.session.document().document_id,&self.session.document().composition().id,self.target.is_some()&&!self.session.dirty()).is_ok());
                let legacy=legacy_matching||(self.capability_tools.legacy_scope_session==Some(session_id)&&(self.capability_tools.edits||self.capability_tools.create||self.capability_tools.external_folder_organization));
                let ready=self.capability_tools.local_host.is_none()&&(standard||(!local&&legacy))
                    &&(!local||(model.as_ref().is_some_and(|tag|self.capability_tools.local_model_setup.model_available(tag)||already_approved)&&local_model_connection::OwnedHost::available()));
                if ui.add_enabled(ready,egui::Button::new("Connect model")).on_hover_text("Explicitly authorize this project connection").clicked(){
                    let result=if self.remembered_project_matches(){self.reconnect_remembered_pairing()}
                        else if standard{
                            self.connect_project_consent(model.clone(),!local,true)
                        }else if remembered{self.reconnect_remembered_pairing()}
                        else if self.capability_tools.remember_pairing{self.authorize_remembered_pairing()}
                        else{
                            std::env::temp_dir().canonicalize().map_err(|e|e.to_string()).and_then(|parent|{let root=parent.join(format!("aetherflow-mcp-{}",uuid::Uuid::new_v4()));self.start_external_mcp_scoped(&root,self.capability_tools.edits,self.capability_tools.create,self.capability_tools.external_task_commit,self.capability_tools.text_assets,false,&[])})
                        };
                    if let Err(e)=result{self.capability_tools.message=e;self.capability_tools.connection_error=true;}else{self.capability_tools.message="Model connection ready".into();self.capability_tools.connection_error=false;self.capability_tools.local_host_failed=false;self.begin_external_permission_draft();}
                }
            }
        });
        if let Some(reason)=self.local_host_failure_message(){ui.small(reason);}else if self.capability_tools.connection_error{ui.small("Could not connect. See Advanced for details.");}
        ui.add_space(8.);
        ui.collapsing("Advanced",|ui|{
        ui.strong("Other chat modes");
        self.creative_provider_preferences(ui);
        if remembered {
            let p=self.capability_tools.remembered_pairing.as_ref().unwrap();
            ui.label(format!("Remembered project: {}",p.project.file_name().unwrap_or_default().to_string_lossy()));
        }
        ui.horizontal(|ui|{
            let mut remember=self.capability_tools.remember_pairing;
            if ui.add_enabled(!connected&&!remembered&&(!self.capability_tools.use_local_host||remember),egui::Checkbox::new(&mut remember,"Auto-connect this project on launch")).changed(){self.capability_tools.remember_pairing=remember;}
        });
        if !connected&&!remembered&&self.capability_tools.remember_pairing{
            ui.checkbox(&mut self.capability_tools.reopen_paired_project,"Reopen this saved project on launch");
            ui.small("Remember only this saved project and current composition. New credentials are issued each launch.");
        }
        ui.separator();ui.strong("Permission details");
        {
            if self.capability_tools.use_local_host&&!connected{
                ui.small("The automatic local assistant currently supports read-only inspection.");
            }else if connected||remembered{
                ui.small("Disconnect and reset remembered authorization before changing permissions.");
            }else{
                let advanced_before=(self.capability_tools.edits,self.capability_tools.external_task_commit,self.capability_tools.text_assets,self.capability_tools.create,self.capability_tools.external_folder_organization,self.capability_tools.external_generated_inbox,self.capability_tools.external_import_paths.clone());
                ui.label("Project rights");
                ui.small("Read current project compositions and up to 256 project assets. No other projects or folders.");
                ui.checkbox(&mut self.capability_tools.edits,"Allow edits to this composition and its layers");
                ui.checkbox(&mut self.capability_tools.external_task_commit,"Authorize bounded task commits within selected scope");
                ui.checkbox(&mut self.capability_tools.text_assets,"Allow generated text assets and system fonts");
                ui.add_enabled(!self.capability_tools.remember_pairing,egui::Checkbox::new(&mut self.capability_tools.create,"Allow creating empty compositions"));
                ui.add_enabled(!self.capability_tools.remember_pairing,egui::Checkbox::new(&mut self.capability_tools.external_folder_organization,"Authorize project folder organization only (owner Apply required)"));
                ui.separator();ui.label("Generated images");
                ui.checkbox(&mut self.capability_tools.external_generated_inbox,"Authorize a private generated-image inbox");
                ui.small("Session-private PNG/JPEG/EXR · 16 images / 64 MiB · requires edit and commit.");
                ui.separator();ui.label("Existing file rights (this session only)");
                ui.small(format!("{} exact still images selected. No folder access.",self.capability_tools.external_import_paths.len()));
                if ui.add_enabled(!self.capability_tools.remember_pairing,egui::Button::new("Choose exact image files…")).clicked(){
                    if let Some(paths)=rfd::FileDialog::new().set_title("Authorize exact image imports").add_filter("PNG or JPEG",&["png","jpg","jpeg"]).pick_files(){self.capability_tools.external_import_paths=paths;}
                }
                for path in &self.capability_tools.external_import_paths{ui.small(path.file_name().unwrap_or_default().to_string_lossy());}
                if !self.capability_tools.external_import_paths.is_empty()&&ui.button("Clear selected imports").clicked(){self.capability_tools.external_import_paths.clear();}
                let advanced_after=(self.capability_tools.edits,self.capability_tools.external_task_commit,self.capability_tools.text_assets,self.capability_tools.create,self.capability_tools.external_folder_organization,self.capability_tools.external_generated_inbox,self.capability_tools.external_import_paths.clone());
                if advanced_before!=advanced_after{self.capability_tools.legacy_scope_session=Some(session_id);}
            }
        }
        ui.separator();
        // An optional local inventory is a separate explicit action; merely
        // opening Preferences or connecting never probes or launches a model.
        ui.strong("Models on this computer");
        {
            let setup=&mut self.capability_tools.local_model_setup;
            if ui.add_enabled(!setup.pending(),egui::Button::new("Check local models")).clicked(){setup.refresh();}
            if setup.pending(){ui.horizontal(|ui|{ui.spinner();ui.label("Checking your local runtime…");});ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));}
            if let Some(inventory)=setup.inventory.as_ref(){
                match &inventory.models{
                    Ok(models) if models.is_empty()=>{ui.label("No installed models found in Ollama.");},
                    Ok(models)=>{ui.label("Installed Ollama models");egui::ComboBox::from_id_salt("local-model-connection-choice").selected_text(setup.selected.as_deref().unwrap_or("Choose model")).show_ui(ui,|ui|{for model in models{let caption=if let Some(bytes)=model.bytes{format!("{} · {:.1} GB",model.name,bytes as f64/1e9)}else{model.name.clone()};ui.selectable_value(&mut setup.selected,Some(model.name.clone()),caption);}});ui.small("Choose this model in your compatible local assistant. Listing it does not start it.");if let Some(name)=setup.selected.as_ref(){if ui.button("Copy local model details").clicked(){ui.ctx().copy_text(format!("Model: {}\nLocal OpenAI-compatible address: {}",name,local_model_connection::OPENAI_COMPATIBLE_URL));}}},
                    Err(message)=>{ui.label(message);}
                }
                ui.small(if inventory.qwen_code{"Qwen Code command found. Use its project settings to attach the assistant."}else{"Qwen Code command not found. A compatible assistant must already be installed; nothing is installed automatically."});
            }
        }
        if let Some(external)=self.capability_tools.external.as_ref(){
            ui.strong("Assistant connection settings");
            if let Some(bridge)=local_model_connection::bundled_bridge(){
                    if ui.button("Copy standard connection settings").on_hover_text("For the current project's compatible assistant settings; no global settings are changed.").clicked(){match local_model_connection::mcp_configuration(&bridge,external.path()){Ok(text)=>{ui.ctx().copy_text(text);self.capability_tools.message="Current project connection settings copied".into();},Err(message)=>self.capability_tools.message=message}}
                    if ui.button("Copy compact connection settings").on_hover_text("For smaller local models: same project permissions and native tools, shorter discovery. No model launch or additional access.").clicked(){match local_model_connection::mcp_configuration_mode(&bridge,external.path(),true){Ok(text)=>{ui.ctx().copy_text(text);self.capability_tools.message="Compact project connection settings copied".into();},Err(message)=>self.capability_tools.message=message}}
                    ui.small("Compact settings help smaller models read native tool instructions. All project permissions remain the same.");
                    ui.small("Use the copied settings in your assistant's project configuration. Reconnect after disconnecting or changing projects. The connection is ready only when the assistant attaches.");
                }else{ui.small("The bundled assistant bridge is unavailable in this build.");}
        }else{ui.small("Connect this project to copy its assistant settings.");}
        {
            if let Some(external)=&self.capability_tools.external{
                if ui.button("Copy connection file path").clicked(){ui.ctx().copy_text(external.path().display().to_string());}
                if let Some(inbox)=&self.capability_tools.external_generated_inbox_path{
                    if ui.button("Copy generated inbox path").clicked(){ui.ctx().copy_text(inbox.display().to_string());}
                }
                ui.small(format!("Authorized existing images: {}",self.capability_tools.external_import_count));
            }
            if self.capability_tools.ticket.is_some(){ui.small("A native edit awaits review.");if ui.button("Review pending edit").clicked(){self.capability_tools.open=true;}}
            if ui.button("Reset remembered authorization").clicked(){if let Err(e)=self.forget_remembered_pairing(){self.capability_tools.message=e;}self.begin_external_permission_draft();}
        }
        if remembered||connected{
            if ui.button("Revoke authorization").clicked(){
                if remembered{if let Err(e)=self.forget_remembered_pairing(){self.capability_tools.message=e;}}
                else{self.stop_capability_tools();self.capability_tools.edits=false;self.capability_tools.create=false;self.capability_tools.text_assets=false;self.capability_tools.external_task_commit=false;self.capability_tools.external_folder_organization=false;self.capability_tools.message="Local assistant authorization revoked".into();}
                self.capability_tools.project_consent=None;self.capability_tools.standard_consent=None;self.capability_tools.legacy_scope_session=None;
                self.begin_external_permission_draft();
            }
        }
        let message=self.capability_tools.message.trim();
        if !message.is_empty()&&!message.starts_with('{')&&!message.starts_with('['){ui.small(message.lines().next().unwrap_or("").chars().take(180).collect::<String>());}
        if self.builtin_local_preferences_selected(){ui.separator();self.creative_assistant_setup(ui);}
        });
    }

    /// Artist review surface only. Internal capability commands, technical
    /// responses and execution logs remain native/CLI state, not a UI console.
    pub(super) fn capability_tools_ui(&mut self, ctx: &egui::Context) {
        if !self.capability_tools.open {return;}
        let mut open=true;
        egui::Window::new("Assistant Review").open(&mut open).default_width(500.).show(ctx,|ui|{
            let pending=self.capability_tools.ticket.is_some();
            ui.strong(if pending{"Prepared edit"}else if self.capability_agent_busy(){"Assistant working"}else{"No edit awaiting review"});
            if self.capability_tools.external.is_some(){ui.small("External assistant remains connected in the background.");}
            let choices=self.capability_tools.agent.as_ref().map(|run|run.prepared_compositions().to_vec()).unwrap_or_default();
            let mut changed=false;
            if choices.len()>1{if let Some((_,selected))=&mut self.capability_tools.ticket{
                egui::ComboBox::from_id_salt("assistant-review-variation").selected_text(format!("Variation {}",choices.iter().position(|id|id==selected).unwrap_or(0)+1)).show_ui(ui,|ui|{for(index,id)in choices.iter().enumerate(){changed|=ui.selectable_value(selected,id.clone(),format!("Variation {}",index+1)).changed();}});
            }}
            if changed{self.clear_capability_preview();}
            if let Some(plan)=self.capability_tools.client.as_ref().and_then(|c|self.capability_tools.host.pending_summary(&self.session,c.id())).and_then(|summary|summary.get("folderOrganization").cloned()){
                show_folder_organization_plan(ui,&plan);ui.label("Project unchanged until Apply");
            }
            if let Some(texture)=&self.capability_tools.texture{ui.image((texture.id,egui::vec2(texture.output.width() as f32,texture.output.height() as f32)));}
            if ui.add_enabled(pending&&self.capability_tools.reply.is_none()&&self.capability_tools.job.is_none(),egui::Button::new("Preview draft")).clicked(){
                let(ticket,comp)=self.capability_tools.ticket.clone().unwrap();self.capability_tools.reply=self.capability_tools.client.as_ref().and_then(|c|c.preview(ticket,comp,self.frame,1).ok());
            }
            ui.horizontal(|ui|{
                if ui.add_enabled(pending,egui::Button::new("Approve & Apply")).clicked(){if let Err(e)=self.approve_capability_tool(){self.capability_tools.message=e;}}
                if ui.add_enabled(pending||self.capability_agent_busy(),egui::Button::new("Discard / Stop")).clicked(){self.stop_capability_tools();self.capability_tools.message="Discarded".into();}
                if ui.button("External Assistants…").clicked(){self.open_external_assistant_settings();}
            });
            let message=self.capability_tools.message.trim();
            if !message.is_empty()&&!message.starts_with('{')&&!message.starts_with('['){
                ui.small(message.lines().next().unwrap_or("").chars().take(180).collect::<String>());
            }
        });
        self.capability_tools.open=open;if !open{self.close_capability_console();}
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normal_project_consent_pointer_authorizes_second_composition_and_reconnect(){
        if cfg!(windows){return;}
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let mut doc=aetherflow_headless::editor::blank();let mut second=doc.composition().clone();
        second.id="comp-other".into();second.name="Other".into();second.layers.clear();second.layer_order.clear();
        doc.compositions.push(second);aetherflow_headless::editor::feature(&mut doc,"composition-instances.v1");doc.validate().unwrap();
        s.replace_project(doc);let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,1000.))),events,..Default::default()},|ui|s.external_mcp_settings(ui));
        let click=|s:&mut Studio,caption:&str|{
            let _=draw(s,vec![]);let at=draw(s,vec![]).shapes.iter().find_map(|q|match &q.shape{egui::Shape::Text(t) if t.galley.text()==caption=>Some(t.pos+t.galley.size()*0.5),_=>None}).expect("actual project consent control");
            for pressed in [true,false]{let _=draw(s,vec![egui::Event::PointerMoved(at),egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
        };
        click(&mut s,"Allow these project permissions");assert!(s.capability_tools.external.is_none());
        click(&mut s,"Connect model");
        let endpoint=s.capability_tools.external.as_ref().unwrap().path().to_path_buf();
        let client=s.capability_tools.client.as_ref().unwrap().clone();
        let sid=s.session.session_id();let rev=s.session.revision();let before=s.session.snapshot();let prior=s.session.history();
        let prepared=client.invoke(Invocation{version:1,session_id:sid,expected_revision:rev,capability:"composition.update".into(),arguments:serde_json::json!({"compositionId":"comp-other","patch":{"name":"Native authorized cross-comp edit"}})}).unwrap();
        s.poll_capabilities(&ctx);let Response::Prepared(value)=prepared.try_recv().unwrap().unwrap()else{panic!("native preparation expected")};
        let committed=client.commit_task(sid,rev,value["previewId"].as_u64().unwrap(),"Project-level authoring".into()).unwrap();
        s.poll_capabilities(&ctx);let _=committed.try_recv().unwrap().unwrap();
        assert_eq!(s.session.document().compositions.iter().find(|c|c.id=="comp-other").unwrap().name,"Native authorized cross-comp edit");
        assert_eq!(s.session.history().current,prior.current+1);assert_eq!(s.session.history().actions.len(),prior.actions.len()+1);s.history(false);assert_eq!(s.session.history().current,prior.current);assert_eq!(s.session.document(),&before.document);
        s.stop_capability_tools();assert!(!endpoint.exists());assert!(s.matching_project_consent().is_some());
        s.reconnect_assistant_from_composer();let next=s.capability_tools.external.as_ref().unwrap().path().to_path_buf();assert_ne!(endpoint,next);
        assert!(!s.ux.preferences_open);s.stop_capability_tools();let _=std::fs::remove_dir_all(endpoint.parent().unwrap());let _=std::fs::remove_dir_all(next.parent().unwrap());
        s.perform(Action::New,&ctx);assert_ne!(s.session.session_id(),sid);assert!(s.matching_project_consent().is_none());s.reconnect_assistant_from_composer();assert!(s.ux.preferences_open&&s.capability_tools.external.is_none());
    }
    #[test]
    fn local_automatic_connection_choice_requires_explicit_read_permission(){
        if !local_model_connection::OwnedHost::supported(){return;}
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_startup_parts(tx,rx,std::env::temp_dir());
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,900.))),events,..Default::default()},|ui|s.external_mcp_settings(ui));
        let label=|o:&egui::FullOutput,caption:&str|o.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()==caption=>Some(t.pos+t.galley.size()*0.5),_=>None});
        let click=|s:&mut Studio,caption:&str|{
            let at=label(&draw(s,vec![]),caption).expect("real local choice checkbox");
            for pressed in [true,false]{let _=draw(s,vec![egui::Event::PointerMoved(at),egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
        };
        // A test-local listener ensures selecting this route never contacts
        // a user model runtime. Use an already-recorded exact inventory result.
        let listener=std::net::TcpListener::bind(("127.0.0.1",0)).unwrap();
        let _=draw(&mut s,vec![]);
        s.capability_tools.local_model_setup.test_address=Some(listener.local_addr().unwrap());
        s.begin_external_permission_draft();
        s.capability_tools.local_model_setup.inventory=Some(local_model_connection::Inventory{models:Ok(vec![local_model_connection::Model{name:"gemma-fixture:local".into(),bytes:Some(1024)}]),qwen_code:false});
        click(&mut s,"Connected assistant");
        click(&mut s,"gemma-fixture:local");
        assert_eq!(s.capability_tools.selected_connection_model.as_deref(),Some("gemma-fixture:local"));
        assert!(s.capability_tools.use_local_host);
        assert!(label(&draw(&mut s,vec![]),"Allow these project permissions").is_none());
        assert!(!s.capability_tools.local_read_allowed&&s.capability_tools.external.is_none());
        click(&mut s,"Allow this project inspection");assert!(s.capability_tools.local_read_allowed);
        assert!(s.capability_tools.external.is_none());s.cancel_external_permission_draft();
        assert!(!s.capability_tools.use_local_host&&!s.capability_tools.local_read_allowed&&s.capability_tools.selected_connection_model.is_none());
        drop(listener);
    }
    #[test]
    fn local_model_connection_actual_pointer_opt_in_and_no_project_mutation(){
        use std::{net::{TcpListener,Ipv4Addr},io::{Read,Write}};
        let (tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_startup_parts(tx,rx,std::env::temp_dir());
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);let before=s.session.snapshot();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,1800.))),events,..Default::default()},|ui|s.external_mcp_settings(ui));
        let label=|o:&egui::FullOutput,caption:&str|o.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()==caption=>Some(t.pos+t.galley.size()*0.5),_=>None});
        let click=|s:&mut Studio,caption:&str|{let at=label(&draw(s,vec![]),caption).unwrap_or_else(||panic!("missing {caption}"));let event=|pressed|egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};let _=draw(s,vec![egui::Event::PointerMoved(at),event(true)]);let _=draw(s,vec![event(false)]);};
        let _=draw(&mut s,vec![]);assert!(s.capability_tools.local_model_setup.inventory.is_none());
        let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();listener.set_nonblocking(true).unwrap();let address=listener.local_addr().unwrap();s.capability_tools.local_model_setup.test_address=Some(address);
        assert!(listener.accept().is_err());click(&mut s,"Advanced");let _=draw(&mut s,vec![]);assert!(listener.accept().is_err());assert!(!s.capability_tools.local_model_setup.pending());
        click(&mut s,"Check local models");let until=std::time::Instant::now()+std::time::Duration::from_secs(4);let(mut stream,_)=loop{match listener.accept(){Ok(v)=>break v,Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>{assert!(std::time::Instant::now()<until);std::thread::sleep(std::time::Duration::from_millis(10));},Err(e)=>panic!("{e}")}};
        stream.set_nonblocking(false).unwrap();stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();let mut request=Vec::new();while !request.ends_with(b"\r\n\r\n"){let mut one=[0];stream.read_exact(&mut one).unwrap();request.push(one[0]);assert!(request.len()<1024);}assert!(request.starts_with(b"GET /api/tags HTTP/1.0"));let body=r#"{"models":[{"name":"qwen3.5:9b","size":6600000000}]}"#;write!(stream,"HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{}",body.len(),body).unwrap();drop(stream);
        loop{let _=draw(&mut s,vec![]);if s.capability_tools.local_model_setup.inventory.is_some(){break}assert!(std::time::Instant::now()<until);std::thread::sleep(std::time::Duration::from_millis(10));}
        assert_eq!(s.capability_tools.local_model_setup.selected.as_deref(),Some("qwen3.5:9b"));assert!(label(&draw(&mut s,vec![]),"Copy local model details").is_some());
        assert!(s.capability_tools.external.is_none());assert_eq!(s.session.document(),&before.document);assert_eq!(s.session.revision(),before.revision);
        s.capability_tools.local_model_setup.scope(s.session.session_id().wrapping_add(1));assert!(s.capability_tools.local_model_setup.inventory.is_none());
    }
    #[test]
    fn remembered_pairing_compact_settings_pointer_relaunch_disconnect_revoke(){
        if cfg!(windows){return;}
        let temp=std::env::temp_dir().canonicalize().unwrap();
        let base=temp.join(format!("afs-pairing-pointer-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&base).unwrap();
        let profile=base.join("profile");std::fs::create_dir(&profile).unwrap();
        std::fs::write(profile.join(".aetherflow-local-test-profile"),b"AetherFlow local test profile v1\n").unwrap();
        let before_env=std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE");
        struct Restore(Option<std::ffi::OsString>);impl Drop for Restore{fn drop(&mut self){if let Some(v)=self.0.take(){std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE",v)}else{std::env::remove_var("AETHERFLOW_LOCAL_TEST_PROFILE")}}}
        let _restore=Restore(before_env);std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE",&profile);
        struct RestoreReferences(Option<std::ffi::OsString>);impl Drop for RestoreReferences{fn drop(&mut self){if let Some(v)=self.0.take(){std::env::set_var("AETHERFLOW_MCP_REFERENCES",v)}else{std::env::remove_var("AETHERFLOW_MCP_REFERENCES")}}}
        let _restore_references=RestoreReferences(std::env::var_os("AETHERFLOW_MCP_REFERENCES"));
        // A changed independent reference-library environment must not be
        // inherited as part of this remembered scope on initial authorization/relaunch.
        std::env::set_var("AETHERFLOW_MCP_REFERENCES",base.join("not-authorized-reference-library"));
        let project=base.join("saved.afp");let doc=aetherflow_headless::editor::blank();
        aetherflow_headless::storage::SaveTarget::new(project.clone()).unwrap().save(&doc,aetherflow_headless::storage::Fault::None).unwrap();
        let original=std::fs::read(&project).unwrap();
        let make=||{let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);Studio::from_startup_parts(tx,rx,temp.clone())};
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);let mut s=make();s.session.saved(&s.session.snapshot());s.perform(Action::Open(project.clone()),&ctx);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,1800.))),events,..Default::default()},|ui|s.external_mcp_settings(ui));
        let label=|o:&egui::FullOutput,caption:&str|o.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()==caption=>Some(t.pos+t.galley.size()*0.5),_=>None});
        let click=|s:&mut Studio,caption:&str|{
            let at=label(&draw(s,vec![]),caption).unwrap_or_else(||panic!("missing {caption}"));
            let event=|pressed|egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
            let _=draw(s,vec![egui::Event::PointerMoved(at),event(true)]);let _=draw(s,vec![event(false)]);
        };
        let first=draw(&mut s,vec![]);assert!(label(&first,"Connection status").is_some());assert!(label(&first,"Connect model").is_some());assert!(label(&first,"Allow edits to this composition and its layers").is_none());
        click(&mut s,"Advanced");click(&mut s,"Auto-connect this project on launch");click(&mut s,"Reopen this saved project on launch");
        click(&mut s,"Allow edits to this composition and its layers");click(&mut s,"Authorize bounded task commits within selected scope");click(&mut s,"Authorize a private generated-image inbox");
        click(&mut s,"Connect model");
        let store=aetherflow_headless::capabilities::paired_operator::Store::profile().unwrap();
        let policy=store.load().unwrap().unwrap();assert!(policy.scope.edit&&policy.scope.commit&&policy.scope.generated&&!policy.scope.text&&policy.reopen_on_launch);
        let initial=store.paired_endpoint().unwrap();assert!(!s.capability_tools.open);click(&mut s,"Advanced");assert!(label(&draw(&mut s,vec![]),"Copy connection file path").is_none());
        click(&mut s,"Advanced");let advanced=draw(&mut s,vec![]);assert!(label(&advanced,"Copy connection file path").is_some());assert!(label(&advanced,"Reset remembered authorization").is_some());
        // Review is an artist draft/approval surface, not a diagnostic console.
        s.capability_tools.open=true;
        let review=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,1800.))),..Default::default()},|_|s.capability_tools_ui(&ctx));
        assert!(label(&review,"Agent execution log").is_none());
        assert!(label(&review,"Arguments (JSON; schemas appear in connection discovery)").is_none());
        s.close_capability_console();assert!(initial.exists());
        drop(s);assert!(!initial.exists());assert!(store.paired_endpoint().is_err());
        let mut s=make();s.session.saved(&s.session.snapshot());s.load_remembered_pairing(Some(policy.clone()));
        s.startup_loading=Some(StartupLoading{status:String::new(),failure:None,receiver:None,project:Some(project.clone()),operator_mcp:None});
        s.finish_startup_loading(&ctx);assert!(s.connection_chat_selected());let next=store.paired_endpoint().unwrap();assert_ne!(initial,next);assert!(!s.capability_tools.open&&!s.ux.preferences_open);
        click(&mut s,"Disconnect");assert!(!next.exists());assert!(store.load().unwrap().is_some());click(&mut s,"Connect model");
        let third=store.paired_endpoint().unwrap();assert_ne!(third,next);if label(&draw(&mut s,vec![]),"Revoke authorization").is_none(){click(&mut s,"Advanced");}click(&mut s,"Revoke authorization");assert!(!third.exists());assert!(store.load().unwrap().is_none());assert_eq!(std::fs::read(&project).unwrap(),original);
        drop(s);std::fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn external_mcp_generated_inbox_settings_pointer_and_native_async_import(){
        if cfg!(windows){return;}
        let (tx, _) = mpsc::sync_channel(1);let (_, rx) = mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let base=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-studio-generated-import-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();
        let project=base.join("project.afp");
        aetherflow_headless::storage::SaveTarget::new(project.clone()).unwrap().save(s.session.document(),aetherflow_headless::storage::Fault::None).unwrap();
        s.path=project.display().to_string();
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,1800.))),events,..Default::default()},|ui|s.external_mcp_settings(ui));
        let label=|o:&egui::FullOutput,caption:&str|o.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()==caption=>Some(t.pos+t.galley.size()*0.5),_=>None});
        let _=draw(&mut s,vec![]);
        let click=|s:&mut Studio,caption:&str|{
            let at=label(&draw(s,vec![]),caption).unwrap_or_else(||panic!("missing {caption}"));
            let event=|pressed|egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
            let _=draw(s,vec![egui::Event::PointerMoved(at),event(true)]);let _=draw(s,vec![event(false)]);
        };
        click(&mut s,"Advanced");
        click(&mut s,"Authorize a private generated-image inbox");
        click(&mut s,"Allow edits to this composition and its layers");
        click(&mut s,"Authorize bounded task commits within selected scope");
        click(&mut s,"Connect model");
        let connection=s.capability_tools.external.as_ref().unwrap().path().parent().unwrap().to_path_buf();
        let inbox=s.capability_tools.external_generated_inbox_path.clone().unwrap();
        assert!(!s.capability_tools.open);
        let client=s.capability_tools.client.as_ref().unwrap().clone();let sid=s.session.session_id();let before=s.session.snapshot();
        let id=uuid::Uuid::new_v4().to_string();let source=inbox.join(format!("{id}.png"));image::RgbaImage::from_pixel(8,8,image::Rgba([30,60,90,255])).save(&source).unwrap();
        let published=aetherflow_headless::capabilities::dispatch::publish_generated_image(&inbox,&id,"new-flux-texture.png","png").unwrap();
        let registered=client.register_generated(sid,before.revision,id.clone(),published["sha256"].as_str().unwrap().into()).unwrap();
        s.poll_capabilities(&ctx);assert!(registered.try_recv().unwrap().is_ok());
        let reply=client.import_generated(sid,before.revision,vec![id]).unwrap();
        s.poll_capabilities(&ctx);assert_eq!(s.session.revision(),before.revision);
        let start=Instant::now();let result=loop{s.poll_capabilities(&ctx);match reply.try_recv(){Ok(r)=>break r.unwrap(),Err(mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(15));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}};
        let Response::Inspected(value)=result else{panic!("expected native generated import")};
        let asset=value["imported"][0]["assetId"].as_str().unwrap();
        let item=s.session.document().assets.iter().find(|a|a.id==asset).unwrap();
        assert_eq!(std::fs::read(item.path.as_ref().unwrap()).unwrap(),std::fs::read(&source).unwrap());
        assert_eq!(s.session.history().actions.len(),1);assert!(!s.capability_tools.open);
        click(&mut s,"Revoke authorization");
        assert!(!connection.join("connection.json").exists());assert!(!inbox.join(".aetherflow-generated-inbox-v1").exists());
        assert!(s.session.document().assets.iter().any(|a|a.id==asset));
        std::fs::remove_dir_all(connection).unwrap();std::fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn external_mcp_enrolled_image_import_updates_hidden_native_project_and_scope() {
        if cfg!(windows){return;}
        let (tx, _) = mpsc::sync_channel(1);let (_, rx) = mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let base=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-studio-image-import-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();
        let project=base.join("project.afp");
        aetherflow_headless::storage::SaveTarget::new(project.clone()).unwrap().save(s.session.document(),aetherflow_headless::storage::Fault::None).unwrap();
        s.path=project.display().to_string();
        let image=base.join("artist-approved.png");image::RgbaImage::from_pixel(8,8,image::Rgba([60,90,120,255])).save(&image).unwrap();
        // Simulate the one explicit host file-picker selection; the import uses
        // actual Studio Session and existing owner queue, with no second dialog.
        s.capability_tools.external_import_paths=vec![image.clone()];
        let root=base.join("connection");
        s.start_external_mcp(&root,true,false,true,false).unwrap();
        let client=s.capability_tools.client.as_ref().unwrap().clone();
        let initial=client.id();let sid=s.session.session_id();
        let ctx=egui::Context::default();let before=s.session.snapshot();
        s.close_capability_console();
        let pending=client.context().unwrap();s.poll_capabilities(&ctx);
        let Response::Inspected(context)=pending.try_recv().unwrap().unwrap() else{panic!("expected native context")};
        let id=context["authorizedImports"][0]["id"].as_str().unwrap().to_owned();
        let import=client.import_authorized(sid,before.revision,vec![id]).unwrap();s.poll_capabilities(&ctx);
        let Response::Inspected(result)=import.try_recv().unwrap().unwrap() else{panic!("expected actual import")};
        let asset=result["imported"][0]["assetId"].as_str().unwrap().to_owned();
        assert!(!s.capability_tools.open);assert!(root.join("connection.json").exists());
        assert_eq!(s.capability_tools.external.as_ref().unwrap().client_id(),initial);
        let item=s.session.document().assets.iter().find(|a|a.id==asset).unwrap();
        assert_eq!(std::fs::read(item.path.as_ref().unwrap()).unwrap(),std::fs::read(&image).unwrap());
        assert_eq!(s.session.history().actions.len(),1);
        let pending=client.context().unwrap();s.poll_capabilities(&ctx);
        let Response::Inspected(context)=pending.try_recv().unwrap().unwrap() else{panic!("expected native context")};
        assert!(context["assets"].as_array().unwrap().iter().any(|a|a["id"]==asset));
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&before.document);
        s.session.redo(s.session.revision()).unwrap();assert!(s.session.document().assets.iter().any(|a|a.id==asset));
        s.stop_capability_tools();assert!(!root.join("connection.json").exists());
        std::fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn actual_owner_exr_import_refreshes_same_project_scope_and_save_only() {
        if cfg!(windows){return;}
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let base=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-owner-exr-scope-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&base).unwrap();
        let project=base.join("project.afp");aetherflow_headless::storage::SaveTarget::new(project.clone()).unwrap().save(s.session.document(),aetherflow_headless::storage::Fault::None).unwrap();s.path=project.display().to_string();s.show_splash=false;
        let root=base.join("connection");s.start_external_mcp_scoped_mode(&root,true,false,true,false,false,&[],true).unwrap();
        let client=s.capability_tools.client.as_ref().unwrap().clone();let sid=s.session.session_id();let ctx=egui::Context::default();let before=s.session.snapshot();
        let path=base.join("owner-picked.exr");image::DynamicImage::ImageRgb32F(image::Rgb32FImage::from_pixel(16,8,image::Rgb([4.,1.,0.25]))).save_with_format(&path,image::ImageFormat::OpenExr).unwrap();
        // Exact trusted workspace import entry and async managed file install,
        // not direct mutation of native graph or a model-supplied path.
        s.import_paths(vec![path.clone()]);let deadline=std::time::Instant::now()+std::time::Duration::from_secs(10);
        while s.ux.media_import.is_some()&&std::time::Instant::now()<deadline{s.poll_media_import(&ctx);std::thread::sleep(std::time::Duration::from_millis(5));}
        assert!(s.ux.media_import.is_none());assert_eq!(s.session.revision(),before.revision+1);let asset=s.project_selection.clone();
        let item=s.session.document().assets.iter().find(|a|a.id==asset).unwrap();assert_eq!(std::fs::read(item.path.as_ref().unwrap()).unwrap(),std::fs::read(&path).unwrap());
        let committed=s.session.snapshot();let pending=client.context().unwrap();s.poll_capabilities(&ctx);let Response::Inspected(v)=pending.try_recv().unwrap().unwrap()else{panic!("native context")};assert!(v["assets"].as_array().unwrap().iter().any(|a|a["id"]==asset));assert_eq!(v["saveAuthorized"],true);
        let pending=client.save(sid,s.session.revision()).unwrap();s.poll_capabilities(&ctx);assert!(pending.try_recv().unwrap().is_ok());assert_eq!(aetherflow_headless::storage::open(&root.join("project.afp")).unwrap().assets.iter().find(|a|a.id==asset).unwrap().kind,"image");
        assert_eq!(s.session.session_id(),sid);assert_eq!(s.capability_tools.external.as_ref().unwrap().client_id(),client.id());
        s.session.undo(s.session.revision()).unwrap();let pending=client.context().unwrap();s.poll_capabilities(&ctx);let Response::Inspected(v)=pending.try_recv().unwrap().unwrap()else{panic!("native context")};assert!(!v["assets"].as_array().unwrap().iter().any(|a|a["id"]==asset));
        s.session.redo(s.session.revision()).unwrap();let pending=client.context().unwrap();s.poll_capabilities(&ctx);let Response::Inspected(v)=pending.try_recv().unwrap().unwrap()else{panic!("native context")};assert!(v["assets"].as_array().unwrap().iter().any(|a|a["id"]==asset));
        // An arbitrary replacement of the same asset ID is not the owner-import receipt.
        let mut changed=committed.document.clone();changed.assets.iter_mut().find(|a|a.id==asset).unwrap().path=Some(path.to_string_lossy().into_owned());s.replace_project(changed);
        let pending=client.context().unwrap();s.poll_capabilities(&ctx);let Response::Inspected(v)=pending.try_recv().unwrap().unwrap()else{panic!("native context")};assert!(!v["assets"].as_array().unwrap().iter().any(|a|a["id"]==asset));assert_eq!(v["saveAuthorized"],false);
        let deny=client.save(sid,s.session.revision()).unwrap();s.poll_capabilities(&ctx);assert_eq!(deny.try_recv().unwrap().err().unwrap().code,"PERMISSION_DENIED");
        s.stop_capability_tools();assert!(client.context().is_err());assert!(!root.join("connection.json").exists());let _=std::fs::remove_dir_all(base);
    }
    #[test]
    fn external_mcp_transport_survives_hidden_console_and_revoke() {
        use aetherflow_headless::capabilities::{control::{Endpoint,Request},ipc::Remote};
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let root = std::env::temp_dir().canonicalize().unwrap()
            .join(format!("afs-external-background-{}",uuid::Uuid::new_v4()));
        let result = s.start_external_mcp(&root,true,false,true,false);
        if cfg!(windows){assert!(result.is_err());let _=std::fs::remove_dir_all(root);return;}
        result.unwrap();
        let endpoint=root.join("connection.json");
        let before=s.session.snapshot();
        let sid=s.session.session_id();
        let comp=before.document.composition().id.clone();
        let initial_client=s.capability_tools.external.as_ref().unwrap().client_id();
        let ctx=egui::Context::default();
        let remote=Remote::load(&endpoint).unwrap();
        s.capability_tools.open=true;
        s.close_capability_console();
        assert!(!s.capability_tools.open);
        assert!(endpoint.exists());
        assert_eq!(s.capability_tools.external.as_ref().unwrap().client_id(),initial_client);
        let (tx, rx)=mpsc::channel();
        let worker=std::thread::spawn(move||{
            let mut remote=remote;
            let cancel=AtomicBool::new(false);
            let context=remote.execute(&Request::Context,&cancel).unwrap();
            assert_eq!(context.value["sessionId"],sid);
            assert_eq!(context.value["boundedCommitAuthorized"],true);
            assert_eq!(context.value["renderRequestsRemaining"],64);
            assert_eq!(context.value["renderRequestsBurstLimit"],64);
            assert_eq!(context.value["renderRequestsRefillSeconds"],1);
            assert_eq!(context.value["sequenceFramesRemaining"],600);
            let request=|cap:&str,args:serde_json::Value,rev| Request::Invoke{
                invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:cap.into(),arguments:args}, preview:None
            };
            let denied=remote.execute(&request("creative.edit",serde_json::json!({"compositionId":comp,"operation":{"kind":"text","id":"unexpected-font","name":"Denied","position":[0,0],"style":{"content":"Denied","fontId":"arial","size":24}}}),before.revision),&cancel);
            assert!(denied.is_err(),"hiding the panel must not extend font access");
            let prepared=remote.execute(&request("composition.update",serde_json::json!({"compositionId":comp,"patch":{"name":"Background native edit"}}),before.revision),&cancel).unwrap();
            let preview=prepared.value["previewId"].as_u64().unwrap();
            let committed=remote.execute(&Request::Commit{session:sid,revision:before.revision,preview,label:"Background MCP edit".into()},&cancel).unwrap();
            assert_eq!(committed.value["committed"],true);
            tx.send(remote).unwrap();
        });
        let start=Instant::now();
        let mut remote=loop{
            s.poll_capabilities(&ctx);
            assert!(!s.capability_tools.open);
            match rx.try_recv(){Ok(r)=>break r,Err(mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(12));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}
        };
        worker.join().unwrap();
        assert_eq!(s.session.document().composition().name,"Background native edit");
        assert_eq!(s.session.revision(),1);
        assert_eq!(s.session.history().actions.len(),1);
        assert_eq!(std::fs::read_dir(root.join("Media")).unwrap().count(),0);
        assert_eq!(s.capability_tools.external.as_ref().unwrap().client_id(),initial_client);
        assert!(s.start_external_mcp(&root,true,true,true,true).is_err(),"scope cannot silently broaden through a second request");
        s.stop_capability_tools();
        assert!(!endpoint.exists());
        assert!(remote.execute(&Request::Context,&AtomicBool::new(false)).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn operator_launch_actual_saved_project_hidden_owner_queue_and_failed_open_refusal(){
        if cfg!(windows){return;}
        use aetherflow_headless::capabilities::{operator_launch::Plan,control::{Endpoint,Request,read_live_command},ipc::Remote};
        let (tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let temp=std::env::temp_dir().canonicalize().unwrap();
        let base=temp.join(format!("afs-operator-launch-saved-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();let path=base.join("saved.afp");
        let doc=aetherflow_headless::editor::blank();let comp=doc.composition().id.clone();
        aetherflow_headless::storage::SaveTarget::new(path.clone()).unwrap().save(&doc,aetherflow_headless::storage::Fault::None).unwrap();
        let original=std::fs::read(&path).unwrap();
        let make_root=||temp.join(format!("aetherflow-mcp-{}",uuid::Uuid::new_v4()));
        let root=make_root();
        let plan=Plan{project:path.clone(),composition:comp.clone(),root:root.clone(),edit:true,create:false,commit:true,text:false,generated:true,existing_workflows:vec![]};
        let mut s=Studio::from_startup_parts(tx,rx,temp.clone());s.session.saved(&s.session.snapshot());
        let ctx=egui::Context::default();
        let wrong=Plan{composition:"not-active".into(),root:make_root(),..plan.clone()};
        s.startup_loading=Some(StartupLoading{status:String::new(),failure:None,receiver:None,project:Some(path.clone()),operator_mcp:Some(wrong.clone())});
        s.finish_startup_loading(&ctx);assert!(s.capability_tools.external.is_none());assert!(!wrong.root.exists());
        let bad=Plan{root:make_root(),project:base.join("missing.afp"),..plan.clone()};
        s.startup_loading=Some(StartupLoading{status:String::new(),failure:None,receiver:None,project:Some(bad.project.clone()),operator_mcp:Some(bad.clone())});
        s.finish_startup_loading(&ctx);assert!(s.capability_tools.external.is_none());assert!(!bad.root.exists());
        s.startup_loading=Some(StartupLoading{status:String::new(),failure:None,receiver:None,project:Some(path.clone()),operator_mcp:Some(plan)});
        s.finish_startup_loading(&ctx);
        assert!(!s.capability_tools.open&&!s.ux.preferences_open);
        assert!(s.capability_tools.external.is_some());let endpoint=root.join("connection.json");assert!(endpoint.exists());assert!(root.join("GeneratedAssets").is_dir());
        let sid=s.session.session_id();let rev=s.session.revision();let before=s.session.document().clone();let (tx,rx)=mpsc::channel();
        let remote=Remote::load(&endpoint).unwrap();
        let worker=std::thread::spawn(move||{
            let mut remote=remote;let cancel=AtomicBool::new(false);
            let request=read_live_command(&b"{\"action\":\"context\"}"[..]).unwrap();
            let status=remote.execute(&request,&cancel).unwrap();assert_eq!(status.value["sessionId"],sid);assert_eq!(status.value["boundedCommitAuthorized"],true);assert!(status.value["generatedAssetInbox"]["directory"].is_string());
            let inv=|cap:&str,args:serde_json::Value|Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:rev,capability:cap.into(),arguments:args},preview:None};
            let denied=remote.execute(&inv("creative.edit",serde_json::json!({"compositionId":comp,"operation":{"kind":"text","id":"denied-font","name":"Denied","position":[0,0],"style":{"content":"Denied","fontId":"arial","size":24}}})),&cancel);assert!(denied.is_err());
            let prepared=remote.execute(&inv("composition.update",serde_json::json!({"compositionId":comp,"patch":{"name":"Operator scoped edit"}})),&cancel).unwrap();
            let committed=remote.execute(&Request::Commit{session:sid,revision:rev,preview:prepared.value["previewId"].as_u64().unwrap(),label:"Operator scoped edit".into()},&cancel).unwrap();assert_eq!(committed.value["committed"],true);
            tx.send(remote).unwrap();
        });
        let start=Instant::now();let mut remote=loop{
            s.poll_capabilities(&ctx);assert!(!s.capability_tools.open&&!s.ux.preferences_open);
            match rx.try_recv(){Ok(r)=>break r,Err(mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(12));std::thread::sleep(Duration::from_millis(5));},Err(e)=>panic!("{e}")}
        };worker.join().unwrap();
        assert_eq!(s.session.document().composition().name,"Operator scoped edit");
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&before);assert_eq!(std::fs::read(&path).unwrap(),original);
        s.session=Session::new(before).unwrap();s.poll_capabilities(&ctx);assert!(!endpoint.exists());assert!(remote.execute(&Request::Context,&AtomicBool::new(false)).is_err());
        std::fs::remove_dir_all(root).unwrap();std::fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn external_mcp_replaced_project_and_studio_drop_retire_endpoint() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let create_root=||std::env::temp_dir().canonicalize().unwrap().join(format!("afs-external-retire-{}",uuid::Uuid::new_v4()));
        let first=create_root();let result=s.start_external_mcp(&first,true,false,false,false);
        if cfg!(windows){assert!(result.is_err());let _=std::fs::remove_dir_all(first);return;}
        result.unwrap();
        s.close_capability_console();
        let old=s.session.session_id();
        s.session=Session::new(s.session.document().clone()).unwrap();
        assert_ne!(s.session.session_id(),old);
        s.poll_capabilities(&egui::Context::default());
        assert!(s.capability_tools.external.is_none());
        assert!(s.capability_tools.client.is_none());
        assert!(!first.join("connection.json").exists());
        let second=create_root();s.start_external_mcp(&second,false,false,false,false).unwrap();
        assert!(second.join("connection.json").exists());
        drop(s);
        assert!(!second.join("connection.json").exists());
        std::fs::remove_dir_all(first).unwrap();std::fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn external_scope_reflects_ui_text_permission_and_same_journal_has_manual_approval() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("afs-external-ui-{}", uuid::Uuid::new_v4()));
        let result = s.start_external_mcp(&root, true, false, false, false);
        if cfg!(windows) {
            assert!(result.is_err());
            let _ = std::fs::remove_dir_all(root);
            return;
        }
        result.unwrap();
        assert!(s.capability_tools.edits);
        assert!(!s.capability_tools.create);
        assert!(!s.capability_tools.text_assets);
        assert!(!s.capability_tools.external_task_commit);
        let client = s.capability_tools.client.as_ref().unwrap().clone();
        assert_eq!(
            client.id(),
            s.capability_tools.external.as_ref().unwrap().client_id()
        );
        let comp = s.session.document().composition().id.clone();
        let ctx = egui::Context::default();
        let request = |operation| Invocation {
            version: 1,
            session_id: s.session.session_id(),
            expected_revision: 0,
            capability: "creative.edit".into(),
            arguments: serde_json::json!({"compositionId":comp,"operation":operation}),
        };
        let denied=client.invoke(request(serde_json::json!({"kind":"text","id":"no-font-grant","name":"Denied text","position":[0,0],"style":{"content":"Denied","fontId":"arial","size":24}}))).unwrap();
        s.poll_capabilities(&ctx);
        assert!(denied.try_recv().unwrap().is_err());
        assert_eq!(std::fs::read_dir(root.join("Media")).unwrap().count(), 0);
        let prepared=client.invoke(Invocation{version:1,session_id:s.session.session_id(),expected_revision:0,capability:"creative.edit".into(),arguments:serde_json::json!({"compositionId":comp,"operation":{"kind":"shape","id":"external-user-approved-shape","name":"Native external draft","position":[20,20],"size":[40,40],"color":[1,0,0,1]}})}).unwrap();
        s.poll_capabilities(&ctx);
        assert!(matches!(
            prepared.try_recv().unwrap().unwrap(),
            Response::Prepared(_)
        ));
        assert!(s.capability_tools.ticket.is_some());
        assert_eq!(s.session.revision(), 0);
        s.approve_capability_tool().unwrap();
        assert_eq!(s.session.revision(), 1);
        assert!(s
            .session
            .document()
            .composition()
            .layers
            .iter()
            .any(|l| l.id == "external-user-approved-shape"));
        assert!(
            !s.capability_tools.external_task_commit,
            "Human approval must not enable autonomous future commits"
        );
        s.stop_capability_tools();
        assert!(!root.join("connection.json").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn native_queue_uses_live_studio_owner_and_stale_preview_cannot_commit() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        let comp = before.composition().id.clone();
        let layer = before.composition().layers[0].id.clone();
        s.capability_tools.edits = true;
        s.connect_capability_tools().unwrap();
        s.poll_capabilities(&ctx);
        s.capability_tools.capability = "layer.rename".into();
        s.capability_tools.arguments =
            serde_json::json!({"compositionId":comp,"layerId":layer,"name":"Live native edit"})
                .to_string();
        s.run_capability_tool().unwrap();
        assert_eq!(s.session.snapshot().document, before);
        s.poll_capabilities(&ctx);
        assert!(s.capability_tools.ticket.is_some());
        assert_eq!(s.session.snapshot().document, before);
        s.approve_capability_tool().unwrap();
        assert_eq!(
            s.session.document().composition().layers[0].name,
            "Live native edit"
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
        s.session.redo(s.session.revision()).unwrap();
        let revision = s.session.revision();
        s.run_capability_tool().unwrap();
        s.poll_capabilities(&ctx);
        s.approve_capability_tool().unwrap();
        assert_eq!(s.session.revision(), revision);
        assert_eq!(s.session.history().actions.len(), 1);
        assert!(s.status.contains("no changes"));
        s.run_capability_tool().unwrap();
        s.poll_capabilities(&ctx);
        s.session
            .apply(
                s.session.revision(),
                &[Command::Name {
                    layer,
                    value: "User edit".into(),
                }],
            )
            .unwrap();
        s.poll_capabilities(&ctx);
        assert!(s.capability_tools.ticket.is_none());
        assert!(s.approve_capability_tool().is_err());
        assert_eq!(
            s.session.document().composition().layers[0].name,
            "User edit"
        );
        s.stop_capability_tools();
        assert!(s.capability_tools.client.is_none());
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    #[test]
    fn closing_tools_cancels_a_queued_invocation_before_owner_execution() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        let comp = before.composition().id.clone();
        let layer = before.composition().layers[0].id.clone();
        s.capability_tools.edits = true;
        s.connect_capability_tools().unwrap();
        s.poll_capabilities(&ctx);
        s.capability_tools.capability = "layer.rename".into();
        s.capability_tools.arguments =
            serde_json::json!({"compositionId":comp,"layerId":layer,"name":"Must not apply"})
                .to_string();
        s.run_capability_tool().unwrap();
        s.stop_capability_tools();
        s.poll_capabilities(&ctx);
        assert_eq!(s.session.snapshot().document, before);
        assert!(s.capability_tools.ticket.is_none());
    }
}

#[cfg(test)]
mod journal_tests {
    use super::*;
    #[test]
    fn console_extends_scratch_without_changing_live_state_until_one_approval() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        let comp = before.composition().id.clone();
        let layer = before.composition().layers[0].id.clone();
        s.capability_tools.edits = true;
        s.connect_capability_tools().unwrap();
        s.poll_capabilities(&ctx);
        s.capability_tools.capability = "layer.rename".into();
        s.capability_tools.arguments =
            serde_json::json!({"compositionId":comp,"layerId":layer,"name":"Combined"}).to_string();
        s.run_capability_tool().unwrap();
        s.poll_capabilities(&ctx);
        let old = s.capability_tools.ticket.as_ref().unwrap().0;
        s.capability_tools.capability = "composition.update".into();
        s.capability_tools.arguments =
            serde_json::json!({"compositionId":comp,"patch":{"name":"Combined composition"}})
                .to_string();
        s.extend_capability_tool().unwrap();
        s.poll_capabilities(&ctx);
        assert_ne!(s.capability_tools.ticket.as_ref().unwrap().0, old);
        assert_eq!(s.session.snapshot().document, before);
        s.approve_capability_tool().unwrap();
        assert_eq!(
            s.session.document().composition().name,
            "Combined composition"
        );
        assert_eq!(
            s.session.document().composition().layers[0].name,
            "Combined"
        );
        assert_eq!(s.session.history().actions.len(), 1);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
}

#[cfg(test)]
mod agent_tests {
    use super::*;
    #[test]
    fn closing_console_revokes_queued_agent_before_inference_or_mutation() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let before = s.session.snapshot().document;
        s.connect_capability_tools().unwrap();
        s.capability_tools.reply = None;
        let client = s.capability_tools.client.as_ref().unwrap().clone();
        let model = LocalQwen::new(PathBuf::new(), PathBuf::new(), PathBuf::new());
        s.capability_tools.agent = Some(
            agents::Run::start(
                model,
                client,
                &s.session,
                s.session.document().composition().id.clone(),
                "Inspect".into(),
                agents::Limits::default(),
            )
            .unwrap(),
        );
        s.stop_capability_tools();
        s.poll_capabilities(&egui::Context::default());
        assert!(s.capability_tools.agent.is_none());
        assert!(s.capability_tools.client.is_none());
        assert!(s.capability_tools.agent_log.contains("Cancelled"));
        assert_eq!(s.session.snapshot().document, before);
        assert!(s.session.history().actions.is_empty());
    }
}

#[cfg(test)]
mod large_native_capacity_tests {
    use super::*;
    #[test]
    #[ignore="CPU owner UI harness with exact disposable native dense scene fixture"]
    fn actual_studio_whole_project_connect_save_and_prepare_beyond_256_mesh_items(){
        if cfg!(windows){return;}
        let fixture=PathBuf::from(std::env::var_os("AF_R91_LARGE_STUDIO_FIXTURE").expect("verified disposable large native project"));
        let original_bytes=std::fs::read(&fixture).unwrap();let before=aetherflow_headless::storage::open(&fixture).unwrap();
        assert!(before.assets.len()>256);
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.session=Session::new(before.clone()).unwrap();s.path=fixture.display().to_string();s.show_splash=false;
        let base=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-r91-dense-studio-owner-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();let root=base.join("connection");
        // Same existing owner-approved normal whole-project Connect path;
        // not an injected token or grant bypass.
        s.start_external_mcp_scoped_mode(&root,true,false,true,false,false,&[],true).unwrap();
        let client=s.capability_tools.client.as_ref().unwrap().clone();let sid=s.session.session_id();let ctx=egui::Context::default();
        let pending=client.context().unwrap();s.poll_capabilities(&ctx);
        let Response::Inspected(v)=pending.try_recv().unwrap().unwrap()else{panic!("native context")};
        assert_eq!(v["saveAuthorized"],true);
        let last=before.assets.last().unwrap();assert!(v["assets"].as_array().unwrap().iter().any(|a|a["id"]==last.id));
        let pending=client.save(sid,0).unwrap();s.poll_capabilities(&ctx);assert!(pending.try_recv().unwrap().is_ok());
        assert_eq!(aetherflow_headless::storage::open(&root.join("project.afp")).unwrap(),before);
        let comp=before.composition().id.clone();
        let pending=client.invoke(Invocation{version:1,session_id:sid,expected_revision:0,capability:"creative.edit".into(),arguments:serde_json::json!({"compositionId":comp,"operation":{"kind":"object3d","object":{"id":"studio-r91-actual-mesh","assetId":"studio-r91-actual-mesh-source","name":"Native extra 3D object","geometry":{"kind":"primitive","primitive":"cube"},"position":[400,530,480],"rotation":[0,0,0],"scale":[0.03,0.12,0.03],"surface":{"color":[0.4,0.5,0.6],"roughness":0.5,"metallic":0.0}}}})}).unwrap();
        s.poll_capabilities(&ctx);
        let Response::Prepared(v)=pending.try_recv().unwrap().unwrap()else{panic!("native prepared object")};
        assert_eq!(v["createdLayers"][0]["layerId"],"studio-r91-actual-mesh");
        assert_eq!(s.session.revision(),0);assert_eq!(s.session.document(),&before);
        s.stop_capability_tools();assert!(!root.join("connection.json").exists());assert_eq!(std::fs::read(&fixture).unwrap(),original_bytes);
        std::fs::remove_dir_all(base).unwrap();
    }
}
