//! Native application tools. Authority is host-created and cannot be deserialized.
mod execution_state;
use super::{PreparedEdit, Session};
use crate::{
    document::{Document, Shape, Time},
    error,
    session::Command,
    Result,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc,
    },
};
mod creative_schemas;
mod creative_python;
mod creative_scope;
pub mod preservation;
mod project_inspection;
mod folder_organization;
mod host_import;
pub(super) mod generated_import;
pub use generated_import::publish as publish_generated_image;
mod construction_snapshot;
mod schemas;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Host-only pre-design reference request, scoped to the current composition's
/// already-approved resource policy. Metadata ordering is deterministic.
pub(super) fn reference_analysis_request(session: &Session, grant: &Grant, composition: &str, brief: &str) -> Result<Option<crate::vision_review::Request>> {
    grant.check(session)?;
    grant.inspect(composition)?;
    let Some(resources)=grant.authoring.get(composition).or(grant.new_authoring.as_ref()) else {return Ok(None)};
    let refs=resources.references.iter().filter(|r|r.has_image()).cloned().collect::<Vec<_>>();
    let query:String=brief.chars().take(250).collect();
    let ranked=crate::creative_knowledge::search(&query,3,&refs,"references")?;
    let ids=ranked["results"].as_array().into_iter().flatten().filter_map(|v|v["id"].as_str()).collect::<Vec<_>>();
    let ordered=if ids.is_empty() {refs} else {ids.iter().filter_map(|id|refs.iter().find(|r|r.metadata.id==*id).cloned()).collect()};
    let Some(reference)=crate::reference_analysis::Request::new(ordered,brief).map_err(|e|error("INVALID_REFERENCE","analysis",&e))? else {return Ok(None)};
    Ok(Some(crate::vision_review::Request {preview:0,grant:grant.id,origin:(session.session_id(),session.revision()),cases:vec![],general:None,reference:Some(reference)}))
}

// Same 64-sample burst as the historic lifetime grant. Only an explicitly
// enrolled external desktop connection can replenish, with a monotonic clock.
// Fixed task/agent grants remain exactly bounded as before.
const PREVIEW_BURST:usize=64;
const PREVIEW_REFILL_SECONDS:u64=1;
enum PreviewAllowance {
    Fixed(AtomicUsize),
    Persistent(std::sync::Mutex<PreviewRefill>),
}
struct PreviewRefill { available:usize, last:std::time::Instant }
impl PreviewRefill {
    fn replenish(&mut self,now:std::time::Instant){
        let elapsed=now.saturating_duration_since(self.last).as_secs()/PREVIEW_REFILL_SECONDS;
        if elapsed==0{return}
        self.available=self.available.saturating_add(elapsed.min(PREVIEW_BURST as u64) as usize).min(PREVIEW_BURST);
        if self.available==PREVIEW_BURST {self.last=now;}
        else{self.last+=std::time::Duration::from_secs(elapsed*PREVIEW_REFILL_SECONDS);}
    }
}
impl PreviewAllowance {
    fn fixed()->Self{Self::Fixed(AtomicUsize::new(PREVIEW_BURST))}
    fn persistent()->Self{Self::Persistent(std::sync::Mutex::new(PreviewRefill{available:PREVIEW_BURST,last:std::time::Instant::now()}))}
    fn is_persistent(&self)->bool{matches!(self,Self::Persistent(_))}
    fn remaining(&self)->usize{match self{
        Self::Fixed(n)=>n.load(Ordering::Acquire),
        Self::Persistent(state)=>state.lock().map(|mut state|{state.replenish(std::time::Instant::now());state.available}).unwrap_or(0),
    }}
    fn reserve(&self,count:usize,additional:bool)->Result<()>{
        let accepted=match self{
            Self::Fixed(n)=>n.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|n.checked_sub(count)).is_ok(),
            Self::Persistent(state)=>state.lock().map(|mut s|{
                s.replenish(std::time::Instant::now());
                if let Some(left)=s.available.checked_sub(count){s.available=left;true}else{false}
            }).unwrap_or(false),
        };
        if accepted{return Ok(())}
        let detail=if self.is_persistent(){"Scoped preview rate limit reached; one sample replenishes each second (maximum burst 64). Retry after enough time, without reconnecting."}
        else if additional{"Native sample budget exhausted"}else{"Host preview budget exhausted (64 requests per grant)"};
        Err(error("LIMIT_EXCEEDED","render",detail))
    }
}
pub struct Grant {
    id: u64,
    session: u64,
    compositions: BTreeSet<String>,
    asset_sources: BTreeSet<String>,
    rename_layers: BTreeSet<(String, String)>,
    composition_edits: BTreeSet<String>,
    geometry: BTreeSet<(String, String)>,
    text: BTreeMap<(String, String), PathBuf>,
    create: bool,
    command_limit: usize,
    authoring: BTreeMap<String, crate::creative::Resources>,
    new_authoring: Option<crate::creative::Resources>,
    creative_python: bool,
    pub(super) task_commit: bool,
    pub(super) save_path: Option<PathBuf>,
    preview_budget: Arc<PreviewAllowance>,
    export_budget: Arc<AtomicUsize>,
    preservation: Vec<preservation::Captured>,
    production: BTreeMap<String, PathBuf>,
    require_vision: bool,
    tools: Option<BTreeSet<String>>,
    text_attempts: AtomicUsize,
    revoked: Arc<AtomicBool>,
    construction_snapshot: std::sync::Mutex<Option<construction_snapshot::Captured>>,
    project_folder_organization: bool,
    host_image_import: Option<host_import::Enrollment>,
    generated_image_import: Option<generated_import::Scope>,
}
impl Drop for Grant {
    fn drop(&mut self) {
        self.revoke();
    }
}
impl Grant {
    pub fn read_only(session: &Session, compositions: &[String]) -> Result<Self> {
        for id in compositions {
            composition(session.document(), id)?;
        }
        Ok(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            session: session.session_id(),
            compositions: compositions.iter().cloned().collect(),
            asset_sources: BTreeSet::new(),
            rename_layers: BTreeSet::new(),
            composition_edits: BTreeSet::new(),
            geometry: BTreeSet::new(),
            text: BTreeMap::new(),
            create: false,
            command_limit: 64,
            authoring: BTreeMap::new(),
            new_authoring: None,
            creative_python: false,
            task_commit: false,
            save_path: None,
            preview_budget: Arc::new(PreviewAllowance::fixed()),
            export_budget: Arc::new(AtomicUsize::new(600)),
            preservation: vec![],
            production: BTreeMap::new(),
            require_vision: false,
            tools: None,
            text_attempts: AtomicUsize::new(8),
            revoked: Arc::new(AtomicBool::new(false)),
            construction_snapshot: std::sync::Mutex::new(None),
            project_folder_organization: false,
            host_image_import: None,
            generated_image_import: None,
        })
    }
    /// Owner-authorized persistent desktop MCP connection only. Does not
    /// change scopes, deadlines, transport concurrency or export allowance.
    /// Enroll before granting the connection; no request can refresh a grant.
    pub fn allow_persistent_previews(&mut self,session:&Session)->Result<()> {
        self.check(session)?;
        if self.preview_budget.is_persistent() || self.preview_budget.remaining()!=PREVIEW_BURST || Arc::strong_count(&self.preview_budget)!=1 {
            return Err(denied("Persistent preview policy must be enrolled before first use"));
        }
        self.preview_budget=Arc::new(PreviewAllowance::persistent());
        Ok(())
    }
    /// Host-selected resource policy. Never deserializable from tool arguments.
    pub fn allow_creative(
        &mut self,
        session: &Session,
        compositions: &[String],
        resources: crate::creative::Resources,
        create: bool,
    ) -> Result<()> {
        self.check(session)?;
        for id in compositions {
            self.inspect(id)?;
            composition(session.document(), id)?;
            self.authoring.insert(id.clone(), resources.clone());
        }
        if create {
            self.create = true;
            self.new_authoring = Some(resources);
        }
        self.text_attempts.fetch_max(64, Ordering::AcqRel);
        Ok(())
    }
    /// Owner-enrolled bounded scripting, never permission expansion.
    pub fn allow_creative_python(&mut self, session:&Session) -> Result<()> {
        self.check(session)?;
        if self.authoring.is_empty() && self.new_authoring.is_none() { return Err(denied("Scoped creative permission required")); }
        self.creative_python=creative_python::available();
        Ok(())
    }
    fn journal_limit(&self) -> usize {
        if self.create
            && self.new_authoring.is_some()
            && self.authoring.is_empty()
            && self.production.is_empty()
            && self.rename_layers.is_empty()
            && self.composition_edits.is_empty()
            && self.geometry.is_empty()
            && self.text.is_empty()
        {
            self.command_limit
        } else {
            self.command_limit.min(64)
        }
    }
    /// Resource admission for a trusted new-composition compiler only. This
    /// does not add commands, sources, tools or authority; model JSON cannot set it.
    pub fn allow_scoped_command_budget(
        &mut self,
        session: &Session,
        commands: usize,
    ) -> Result<()> {
        self.check(session)?;
        if !(1..=128).contains(&commands)
            || !self.create
            || self.new_authoring.is_none()
            || !self.authoring.is_empty()
            || !self.production.is_empty()
            || !self.rename_layers.is_empty()
            || !self.composition_edits.is_empty()
            || !self.geometry.is_empty()
            || !self.text.is_empty()
        {
            return Err(denied(
                "A 1..128 command budget requires an explicit new-composition-only authoring scope",
            ));
        }
        self.command_limit = commands;
        Ok(())
    }
    /// Host-only explicit enrollment of selected still image snapshots.
    /// The remote request never accepts a path or extends this authority.
    pub fn allow_host_image_imports(&mut self,session:&Session,paths:&[PathBuf],snapshot_root:&Path,directory:&Path)->Result<()> {
        self.check(session)?;
        if !self.task_commit||self.authoring.is_empty()||self.project_folder_organization||self.host_image_import.is_some()||!self.tool_allowed("aetherflow.importAuthorizedImages"){
            return Err(denied("Authorize a separate bounded active-composition image import scope"));
        }
        self.host_image_import=Some(host_import::Enrollment::new(paths,snapshot_root,directory,crate::assumed_input::active(session.document()))?);
        Ok(())
    }
    pub(super) fn import_host_images(&mut self,session:&mut Session,revision:u64,ids:&[String],request_cancel:&AtomicBool,connection_cancel:&AtomicBool)->Result<Value>{
        self.check(session)?;
        if !self.tool_allowed("aetherflow.importAuthorizedImages"){return Err(denied("Image imports excluded by scoped tool policy"));}
        let protection=&self.preservation;
        let enrollment=self.host_image_import.as_mut().ok_or_else(||denied("No host-selected image imports authorized"))?;
        let (revision,assets,records)=enrollment.import(session,revision,ids,request_cancel,connection_cancel,&|doc|{for property in protection{property.check(doc)?;}Ok(())})?;
        self.allow_asset_sources(session,&assets)?;
        Ok(json!({"revision":revision,"imported":records}))
    }
    /// Host-only authorization for a NEW private per-connection generation
    /// inbox; never accepts a user filesystem folder or remote-selected path.
    pub fn allow_generated_image_inbox(&mut self,session:&Session,root:&Path,destination:&Path)->Result<()>{
        self.check(session)?;
        if !self.task_commit||self.authoring.is_empty()||self.project_folder_organization||self.generated_image_import.is_some()||!self.tool_allowed("aetherflow.importGeneratedImages"){
            return Err(denied("Authorize bounded active-composition generated-image imports explicitly"));
        }
        self.generated_image_import=Some(generated_import::Scope::new(root,destination)?);
        Ok(())
    }
    pub(super) fn register_generated_publication(&mut self,session:&Session,id:&str,sha256:&str)->Result<Value>{
        self.check(session)?;
        if !self.tool_allowed("aetherflow.importGeneratedImages"){return Err(denied("Generated image imports excluded by scoped tool policy"));}
        self.generated_image_import.as_mut().ok_or_else(||denied("No generated-image inbox authorized"))?.register(id,sha256)
    }
    pub(super) fn generated_image_job(&self,session:&Session,ids:&[String])->Result<generated_import::Job>{
        self.check(session)?;
        if !self.tool_allowed("aetherflow.importGeneratedImages"){return Err(denied("Generated image imports excluded by scoped tool policy"));}
        self.generated_image_import.as_ref().ok_or_else(||denied("No generated-image inbox authorized"))?.job(ids,crate::assumed_input::active(session.document()))
    }
    pub(super) fn finish_generated_images(&mut self,session:&mut Session,revision:u64,mut batch:generated_import::Batch,request_cancel:&AtomicBool,connection_cancel:&AtomicBool)->Result<Value>{
        self.check(session)?;
        if !self.tool_allowed("aetherflow.importGeneratedImages"){return Err(denied("Generated image imports excluded by scoped tool policy"));}
        let protection=&self.preservation;
        let scope=self.generated_image_import.as_mut().ok_or_else(||denied("Generated-image inbox revoked"))?;
        scope.accept(&batch)?;
        let (revision,assets,records)=batch.enrollment.import(session,revision,&batch.ids,request_cancel,connection_cancel,&|doc|{for property in protection{property.check(doc)?;}Ok(())})?;
        scope.committed(&batch);
        self.allow_asset_sources(session,&assets)?;
        Ok(json!({"revision":revision,"imported":records}))
    }
    /// Host-selected project assets that may be instanced but never overwritten.
    pub fn allow_asset_sources(&mut self, session: &Session, ids: &[String]) -> Result<()> {
        self.check(session)?;
        if ids.len() > 256 {
            return Err(error(
                "LIMIT_EXCEEDED",
                "assets",
                "At most 256 explicit sources",
            ));
        }
        for id in ids {
            if !session.document().assets.iter().any(|a| a.id == *id) {
                return Err(error("MISSING_OBJECT", "assetId", "Host asset missing"));
            }
            self.asset_sources.insert(id.clone());
        }
        Ok(())
    }
    pub fn protect(&mut self, session: &Session, target: preservation::Target) -> Result<()> {
        self.check(session)?;
        self.inspect(&target.composition_id)?;
        if self.preservation.len() >= 256 {
            return Err(error(
                "LIMIT_EXCEEDED",
                "preservation",
                "At most 256 protected properties",
            ));
        }
        self.preservation
            .push(preservation::Captured::new(session.document(), target)?);
        Ok(())
    }
    /// Trusted operator manifest only; never accepts a model-supplied file path.
    /// Capture every constraint before mutating the grant.
    pub fn protect_manifest(&mut self, session: &Session, path: &std::path::Path) -> Result<()> {
        use std::io::Read;
        self.check(session)?;
        let invalid = |message: &str| error("INVALID_ARGUMENTS", "protectionManifest", message);
        let metadata = std::fs::symlink_metadata(path).map_err(|e| invalid(&e.to_string()))?;
        if !metadata.is_file() || metadata.len() > 65536 {
            return Err(invalid(
                "Protection manifest must be a regular file at most 64 KiB",
            ));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(65537).read_to_end(&mut bytes))
            .map_err(|e| invalid(&e.to_string()))?;
        if bytes.len() > 65536 {
            return Err(invalid("Protection manifest exceeds 64 KiB"));
        }
        let targets: Vec<preservation::Target> =
            serde_json::from_slice(&bytes).map_err(|e| invalid(&e.to_string()))?;
        if self.preservation.len() + targets.len() > 256 {
            return Err(invalid("At most 256 protected properties"));
        }
        let mut captured = Vec::with_capacity(targets.len());
        for target in targets {
            self.inspect(&target.composition_id)?;
            captured.push(preservation::Captured::new(session.document(), target)?);
        }
        self.preservation.extend(captured);
        Ok(())
    }
    /// Optional host environment shared by external and integrated clients.
    pub fn protect_operator_manifest(&mut self, session: &Session) -> Result<()> {
        if let Some(path) = std::env::var_os("AETHERFLOW_MCP_PROTECTED") {
            self.protect_manifest(session, std::path::Path::new(&path))?;
        }
        Ok(())
    }
    fn check_preservation(&self, doc: &Document) -> Result<()> {
        for property in &self.preservation {
            property.check(doc)?;
        }
        Ok(())
    }
    pub fn allow_task_commit(&mut self, session: &Session) -> Result<()> {
        self.check(session)?;
        if self.project_folder_organization{return Err(denied("Project folder organization always requires explicit owner approval"));}
        if self.new_authoring.is_none() && self.authoring.is_empty() {
            return Err(denied("Creative task scope required for bounded commits"));
        }
        self.task_commit = true;
        Ok(())
    }
    fn project_readable(
        &self,
        doc: &Document,
        extra_compositions: &[String],
        extra_assets: &[String],
    ) -> bool {
        let readable =
            |id: &str| self.compositions.contains(id) || extra_compositions.iter().any(|v| v == id);
        let sources: BTreeSet<_> = doc
            .compositions
            .iter()
            .filter(|c| readable(&c.id))
            .flat_map(|c| c.layers.iter().filter_map(|l| l.source.as_deref()))
            .collect();
        doc.compositions.iter().all(|c| readable(&c.id))
            && doc.assets.iter().all(|a| {
                self.asset_sources.contains(&a.id)
                    || sources.contains(a.id.as_str())
                    || extra_assets.contains(&a.id)
            })
    }
    pub(super) fn require_project_read(&self, session: &Session) -> Result<()> {
        self.check(session)?;
        if !self.project_readable(session.document(), &[], &[]) {
            return Err(denied("Native project save/sequence staging includes the whole project; full composition and asset read scope is required"));
        }
        Ok(())
    }
    /// Host-only explicit whole-project virtual folder permission.
    /// Does not authorize media, composition edits, deletion or auto-commit.
    pub fn allow_project_folder_organization(&mut self,session:&Session)->Result<()> {
        self.require_project_read(session)?;
        if self.task_commit{return Err(denied("Project folder organization cannot share an autonomous commit scope"));}
        self.project_folder_organization=true;
        Ok(())
    }
    pub fn allow_save_new(&mut self, session: &Session, path: PathBuf) -> Result<()> {
        self.require_project_read(session)?;
        let parent = path
            .parent()
            .ok_or_else(|| denied("Save parent required"))?;
        if path.exists()
            || parent.canonicalize().ok().as_deref() != Some(parent)
            || path.file_name().is_none()
        {
            return Err(denied(
                "Choose a new output file in a canonical host-selected directory",
            ));
        }
        self.save_path = Some(path);
        Ok(())
    }
    fn readable_assets<'a>(
        &'a self,
        doc: &'a Document,
        compositions: &BTreeSet<String>,
    ) -> impl Iterator<Item = &'a crate::document::ProjectItem> + 'a {
        let sources: BTreeSet<_> = doc
            .compositions
            .iter()
            .filter(|c| compositions.contains(&c.id))
            .flat_map(|c| c.layers.iter().filter_map(|layer| layer.source.as_deref()))
            .collect();
        doc.assets.iter().filter(move |asset| {
            sources.contains(asset.id.as_str()) || self.asset_sources.contains(&asset.id)
        })
    }
    fn context_header(
        &self,
        session: &Session,
        doc: &Document,
        compositions: &BTreeSet<String>,
        extra_assets: &[String],
    ) -> Result<Value> {
        self.check(session)?;
        let ids = compositions
            .iter()
            .filter(|id| doc.compositions.iter().any(|c| c.id == **id))
            .cloned()
            .collect::<Vec<_>>();
        let mut header=json!({"sessionId":session.session_id(),"revision":session.revision(),"dirty":session.dirty(),"documentId":doc.document_id,"activeCompositionId":doc.composition().id,"compositionIds":ids,"protectedProperties":self.preservation.iter().map(|p|p.target()).collect::<Vec<_>>(),"renderRequestsRemaining":self.preview_budget.remaining(),"sequenceFramesRemaining":self.export_budget.load(Ordering::Acquire),"boundedCommitAuthorized":self.task_commit,"saveAuthorized":self.save_path.is_some()&&self.project_readable(doc,&ids,extra_assets)});
        header["quickCommitAuthorized"]=json!(self.task_commit&&!self.require_vision);
        if self.preview_budget.is_persistent(){header["renderRequestsRefillSeconds"]=json!(PREVIEW_REFILL_SECONDS);header["renderRequestsBurstLimit"]=json!(PREVIEW_BURST);}
        Ok(header)
    }
    pub fn context(&self, session: &Session) -> Result<Value> {
        let mut context =
            self.context_header(session, session.document(), &self.compositions, &[])?;
        if self.tool_allowed("aetherflow.importAuthorizedImages"){if let Some(enrollment)=&self.host_image_import{context["authorizedImports"]=enrollment.descriptors();}}
        if self.tool_allowed("aetherflow.importGeneratedImages"){if let Some(scope)=&self.generated_image_import{context["generatedAssetInbox"]=scope.descriptor();}}
        context["assets"] = json!(self
            .readable_assets(session.document(), &self.compositions)
            .collect::<Vec<_>>());
        Ok(context)
    }
    fn preview_policy(
        &self,
        project_readable: bool,
    ) -> Result<Option<(PathBuf, Arc<AtomicUsize>)>> {
        self.preview_budget.reserve(1,false)?;
        Ok(self
            .save_path
            .as_ref()
            .filter(|_| project_readable)
            .and_then(|p| p.parent())
            .map(|p| (p.to_path_buf(), self.export_budget.clone())))
    }
    pub fn fonts(&self) -> Value {
        let mut fonts = BTreeMap::new();
        for resources in self.authoring.values().chain(self.new_authoring.iter()) {
            for (id, path) in &resources.fonts {
                fonts.insert(id.clone(),json!({"id":id,"fileName":path.file_name().and_then(|n|n.to_str()).unwrap_or("font"),"available":path.is_file()}));
            }
        }
        json!({"fonts":fonts.into_values().collect::<Vec<_>>()})
    }
    pub(super) fn admit_created(&mut self, session: &Session, ids: &[String]) -> Result<()> {
        self.check(session)?;
        if let Some(resources) = &self.new_authoring {
            for id in ids {
                composition(session.document(), id)?;
                self.compositions.insert(id.clone());
                self.authoring.insert(id.clone(), resources.clone());
            }
        }
        Ok(())
    }
    pub fn require_visual_review(&mut self) {
        self.require_vision = true;
    }
    pub fn allow_lower_third(
        &mut self,
        session: &Session,
        composition: &str,
        root: &Path,
    ) -> Result<()> {
        self.check(session)?;
        self.inspect(composition)?;
        if root
            .canonicalize()
            .map_err(|e| error("TEXT_ASSET_IO", "directory", &e.to_string()))?
            != root
            || !root.is_dir()
        {
            return Err(denied(
                "Use an existing canonical production asset directory",
            ));
        }
        self.production.insert(composition.into(), root.into());
        self.text_attempts.fetch_max(18, Ordering::AcqRel);
        Ok(())
    }
    pub fn allow_layer_rename(&mut self, session: &Session, comp: &str, layer: &str) -> Result<()> {
        self.check_layer(session, comp, layer)?;
        self.rename_layers.insert((comp.into(), layer.into()));
        Ok(())
    }
    pub fn allow_composition_update(&mut self, session: &Session, comp: &str) -> Result<()> {
        self.check(session)?;
        self.inspect(comp)?;
        composition(session.document(), comp)?;
        self.composition_edits.insert(comp.into());
        Ok(())
    }
    pub fn allow_composition_create(&mut self, session: &Session) -> Result<()> {
        self.check(session)?;
        self.create = true;
        Ok(())
    }
    pub fn allow_geometry(&mut self, session: &Session, comp: &str, layer: &str) -> Result<()> {
        self.check_layer(session, comp, layer)?;
        self.geometry.insert((comp.into(), layer.into()));
        Ok(())
    }
    /// Also authorizes bounded portable outline creation in this host-owned root.
    /// Tool arguments cannot supply a font, path, interpreter, or directory.
    pub fn allow_text_content(
        &mut self,
        session: &Session,
        comp: &str,
        layer: &str,
        directory: &Path,
    ) -> Result<()> {
        self.check_layer(session, comp, layer)?;
        if directory
            .canonicalize()
            .map_err(|e| error("TEXT_ASSET_IO", "directory", &e.to_string()))?
            != directory
            || !directory.is_dir()
        {
            return Err(error(
                "TEXT_ASSET_IO",
                "directory",
                "Choose an existing canonical asset directory",
            ));
        }
        self.text
            .insert((comp.into(), layer.into()), directory.into());
        Ok(())
    }
    /// Host-created package policy narrows both discovery and actual invocation.
    pub fn restrict_tools(&mut self, tools: &[String]) -> Result<()> {
        let known = contract();
        if tools.iter().any(|id| {
            !known["capabilities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["id"] == *id)
        }) {
            return Err(denied("Unknown package capability"));
        }
        let mut next: BTreeSet<String> = tools.iter().cloned().collect();
        if let Some(previous) = &self.tools {
            next.retain(|id| previous.contains(id));
        }
        self.tools = Some(next);
        Ok(())
    }
    fn tool_allowed(&self, id: &str) -> bool {
        self.tools.as_ref().is_none_or(|tools| tools.contains(id))
    }
    pub fn revoke(&mut self) {
        self.revoked.store(true, Ordering::Release);
        if let Ok(mut snapshot)=self.construction_snapshot.lock() {*snapshot=None;}
    }
    pub(super) fn check(&self, session: &Session) -> Result<()> {
        if self.revoked.load(Ordering::Acquire) {
            return Err(denied("Grant was revoked"));
        }
        if self.session != session.session_id() {
            return Err(error("SESSION_CONFLICT", "sessionId", "Session changed"));
        }
        self.check_preservation(session.document())?;
        Ok(())
    }
    fn check_layer(&self, session: &Session, comp: &str, id: &str) -> Result<()> {
        self.check(session)?;
        self.inspect(comp)?;
        layer(session.document(), comp, id)?;
        Ok(())
    }
    fn inspect(&self, id: &str) -> Result<()> {
        if !self.compositions.contains(id) {
            return Err(denied("Composition is outside the granted scope"));
        }
        Ok(())
    }
    fn permission(&self, p: &Permission) -> Result<()> {
        if matches!(p,Permission::Organization{..}) {
            return if self.project_folder_organization {Ok(())} else {Err(denied("Explicit host Project folder permission required"))};
        }
        let (comp, id) = p.target();
        if let Permission::Production { template, .. }
        | Permission::ProductionCorrection { template, .. } = p
        {
            self.inspect(template)?;
            return if self.create && self.production.contains_key(template) {
                Ok(())
            } else {
                Err(denied(
                    "Scoped production creation and text-asset permission required",
                ))
            };
        }
        if matches!(p, Permission::Create(_)) {
            return if self.create {
                Ok(())
            } else {
                Err(denied("Composition creation was not granted"))
            };
        }
        self.inspect(comp)?;
        let key = (comp.into(), id.into());
        let allowed = match p {
            Permission::Rename(..) => self.rename_layers.contains(&key),
            Permission::Composition(..) => {
                self.composition_edits.contains(comp) || self.authoring.contains_key(comp)
            }
            Permission::Geometry(..) => self.geometry.contains(&key),
            Permission::Text(..) => self.text.contains_key(&key),
            Permission::Author(c) => self.authoring.contains_key(c),
            Permission::Create(..)
            | Permission::Organization { .. }
            | Permission::Production { .. }
            | Permission::ProductionCorrection { .. } => false,
        };
        if !allowed {
            return Err(denied("Operation was not granted for this resource"));
        }
        Ok(())
    }
}
fn denied(message: &str) -> crate::Error {
    error("PERMISSION_DENIED", "grant", message)
}
#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Invocation {
    pub version: u32,
    pub session_id: u64,
    pub expected_revision: u64,
    pub capability: String,
    pub arguments: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CompositionInput {
    composition_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InspectCompositionInput {
    composition_id: String,
    #[serde(default)]
    vision_candidates: Option<VisionCandidatesInput>,
    #[serde(default)]
    include_layer_context: bool,
    #[serde(default)]
    layer_context_offset: Option<usize>,
    #[serde(default)]
    layer_context_limit: Option<usize>,
    #[serde(default)]
    workflow_context_offset: Option<usize>,
    #[serde(default)]
    workflow_context_limit: Option<usize>,
    #[serde(default)]
    include_render_settings: bool,
    #[serde(default)]
    include_workflow_context: bool,
    #[serde(default)]
    state_only: bool,
    #[serde(default)]
    target_layer_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VisionCandidatesInput {
    frame: i64,
    rect: [f64; 4],
    layer_ids: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LayerInput {
    composition_id: String,
    layer_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenameInput {
    composition_id: String,
    layer_id: String,
    name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateInput {
    composition_id: String,
    patch: crate::session::scoped::CompositionPatch,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateInput {
    id: String,
    name: String,
    width: u32,
    height: u32,
    fps: Time,
    duration: Time,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ShapeInput {
    composition_id: String,
    layer_id: String,
    shape: Option<Shape>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MaskInput {
    composition_id: String,
    layer_id: String,
    mask_id: String,
    shape: Shape,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TextInput {
    composition_id: String,
    layer_id: String,
    content: String,
}

#[derive(Clone)]
enum Permission {
    Organization {composition:String,summary:Value},
    Production {
        template: String,
        compositions: Vec<String>,
        variations: Vec<crate::production::Variation>,
        binding: crate::production::Binding,
    },
    ProductionCorrection {
        template: String,
        composition: String,
    },
    Rename(String, String),
    Composition(String),
    Create(String),
    Geometry(String, String),
    Text(String, String),
    Author(String),
}
impl Permission {
    fn target(&self) -> (&str, &str) {
        match self {
            Self::Organization { composition, .. } => (composition, ""),
            Self::Production { template, .. } => (template, ""),
            Self::ProductionCorrection { composition, .. } => (composition, ""),
            Self::Rename(c, l) | Self::Geometry(c, l) | Self::Text(c, l) => (c, l),
            Self::Composition(c) | Self::Create(c) | Self::Author(c) => (c, ""),
        }
    }
}
pub enum Outcome {
    Inspected(Value),
    Prepared(PreparedInvocation),
    Review(crate::vision_review::Request),
}
/// Private host-supplied parked Shaded timeline demand. A synthetic/headless
/// set_view cannot enroll this route. No user-provided policy is deserialized.
#[derive(Clone,Debug)]
pub(super) struct ViewerPolicy{pub session:u64,pub revision:u64,pub composition:String,pub frame:i64,pub divisor:u32}
impl ViewerPolicy{
    fn matches(&self,session:u64,revision:u64,composition:&str,frame:i64,divisor:u32)->bool{
        self.session==session&&self.revision==revision&&self.composition==composition&&self.frame==frame&&self.divisor==divisor
    }
}
/// One successful exact ordinary or explicit authored Viewer preview, admitted only by a live
/// Studio owner. The native frame is kept in process; never through PNG or a
/// user-authored path. Pending expiry bounds unused raw memory.
pub struct AcceptedPreview {
    witness:super::accepted_preview_witness::Witness,
    gpu:Arc<crate::gpu_frame::GpuFrame>,
    delivered:std::time::Instant,
    revoked:Arc<AtomicBool>,
    invalid:AtomicBool,
    watching:AtomicBool,
}
impl AcceptedPreview{
    pub(super) fn expired(&self)->bool{self.invalidated()||self.delivered.elapsed()>std::time::Duration::from_secs(30)}
    pub fn invalidated(&self)->bool{self.invalid.load(Ordering::Acquire)||self.revoked.load(Ordering::Acquire)}
    pub(super) fn committed(mut self,session:&Session)->Option<Self>{
        if self.expired(){return None;}
        self.witness=self.witness.committed(session.session_id(),session.revision(),session.document())?;
        Some(self)
    }
    pub fn matches_owner(&self,session:&Session,frame:i64,divisor:u32)->bool{
        let Some(d)=super::accepted_preview_witness::Demand::authored_viewer(session.session_id(),session.revision(),session.document(),frame,divisor)else{return false;};
        !self.invalidated()&&self.witness.owner_matches(&d,session.document())
    }
    pub fn still_current(&self,doc:&Document,session:u64,revision:u64,frame:i64,divisor:u32,cancelled:&dyn Fn()->bool)->bool{
        // Exactly the one transient Auto request is removed for complete
        // authored owner equality; both its actual route and original
        // settings must match. Never remove arbitrary preview flags.
        let mut authored=doc.clone();
        let key="org.aetherflow.adaptive-native-viewport";
        let projected=authored.extensions.remove(key);
        let route=self.witness.demand.route;
        if route!=super::accepted_preview_witness::Route::OrdinaryAuthored{
            if projected.as_ref().and_then(Value::as_str)!=Some(doc.composition().id.as_str()){return false;}
        }else if projected.is_some(){return false;}
        let Some(d)=super::accepted_preview_witness::Demand::authored_viewer(session,revision,&authored,frame,divisor)else{return false;};
        !self.invalidated()&&!cancelled()&&self.witness.still_current(&d,&authored,true,cancelled)
    }
    pub fn frame_if_current(&self,doc:&Document,session:u64,revision:u64,frame:i64,divisor:u32,cancelled:&dyn Fn()->bool)->Option<Arc<crate::gpu_frame::GpuFrame>>{
        self.still_current(doc,session,revision,frame,divisor,cancelled).then(||self.gpu.clone())
    }
    pub fn invalidate(&self){self.invalid.store(true,Ordering::Release);}
    /// Fast metadata/registry check plus rate-limited bounded *actual bytes*
    /// validation off owner thread. Metadata alone can collide on real disks.
    /// Weak ownership exits after the one visible source drops.
    pub fn monitor(self:&Arc<Self>,wake:impl Fn()+Send+'static){
        if self.watching.swap(true,Ordering::AcqRel){return;}
        let weak=Arc::downgrade(self);
        std::thread::spawn(move||{
            let mut next_content=std::time::Instant::now();
            loop{
                std::thread::sleep(std::time::Duration::from_millis(500));
                let Some(frame)=weak.upgrade()else{break;};
                if frame.invalidated()||!frame.witness.identity_current(){
                    frame.invalidate();wake();break;
                }
                if std::time::Instant::now()>=next_content{
                    if !frame.witness.content_current()||frame.invalidated(){
                        frame.invalidate();wake();break;
                    }
                    // No overlap, no catch-up spin, max 24 MiB total per check.
                    next_content=std::time::Instant::now()+frame.witness.content_interval();
                }
            }
        });
    }
}
pub struct PreparedInvocation {
    delivered:Arc<std::sync::Mutex<Option<AcceptedPreview>>>,
    id: u64,
    grant: u64,
    permissions: Vec<Permission>,
    edit: Option<PreparedEdit>,
    operation_changed: bool,
    identity_delta: Value,
    script_receipt: Option<Value>,
    script_used: bool,
    alive: Arc<AtomicBool>,
    review: Option<crate::vision_review::Evidence>,
    vision_required: bool,
    reviewed_once: bool,
    rendered: Arc<AtomicUsize>,
    diagnosed: Arc<AtomicBool>,
}
/// Created/changed identities are measured from the immediately preceding
/// native document, never inferred from names or a truncated inventory.
fn operation_identity_delta(before:&Document,after:&Document,target:&str)->Value{
    let describe=|c:&crate::document::Composition,l:&crate::document::Layer|json!({
        "compositionId":c.id,"layerId":l.id,"sourceId":l.source,"name":l.name,
        "kind":if l.camera.is_some(){"camera"}else if l.light.is_some(){"light"}else{l.kind.as_str()}
    });
    let mut created=vec![];let mut changed=vec![];let mut removed=vec![];
    for c in &after.compositions{
        let prior=before.compositions.iter().find(|p|p.id==c.id);
        if c.id!=target&&prior.is_some(){continue;}
        for id in &c.layer_order{
            let Some(l)=c.layers.iter().find(|l|&l.id==id)else{continue;};
            match prior.and_then(|p|p.layers.iter().find(|a|a.id==l.id)){
                None=>created.push(describe(c,l)),
                Some(old) if old!=l=>changed.push(describe(c,l)),
                _=>{}
            }
        }
        if let Some(prior)=prior{for l in &prior.layers{if !c.layers.iter().any(|a|a.id==l.id){removed.push(describe(prior,l));}}}
    }
    let asset_ids=after.assets.iter().filter(|a|!before.assets.iter().any(|p|p.id==a.id)).map(|a|a.id.as_str()).collect::<Vec<_>>();
    // Up to one composition's complete native layer cap per identity category;
    // explicit counts distinguish any omitted multi-composition result.
    json!({"createdLayers":created.iter().take(256).collect::<Vec<_>>(),"createdLayerCount":created.len(),"changedLayers":changed.iter().take(256).collect::<Vec<_>>(),"changedLayerCount":changed.len(),"removedLayers":removed.iter().take(256).collect::<Vec<_>>(),"removedLayerCount":removed.len(),"createdAssetIds":asset_ids.iter().take(256).collect::<Vec<_>>(),"createdAssetCount":asset_ids.len()})
}
fn empty_identity_delta()->Value{json!({"createdLayers":[],"createdLayerCount":0,"changedLayers":[],"changedLayerCount":0,"removedLayers":[],"removedLayerCount":0,"createdAssetIds":[],"createdAssetCount":0})}
fn extend_identity_summary(summary:&mut Value,delta:&Value){
    if let Some(fields)=delta.as_object(){for(k,v) in fields{summary[k]=v.clone();}}
}
impl Drop for PreparedInvocation {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
    }
}
impl PreparedInvocation {
    pub(super) fn take_delivered(&self)->Option<AcceptedPreview>{self.delivered.lock().ok()?.take().filter(|p|!p.expired())}
    pub(super) fn expire_delivered(&self){if let Ok(mut slot)=self.delivered.lock(){if slot.as_ref().is_some_and(AcceptedPreview::expired){*slot=None;}}}

    fn edit(&self) -> &PreparedEdit {
        self.edit.as_ref().unwrap()
    }
    pub fn created_assets(&self, session: &Session) -> Vec<String> {
        let before: BTreeSet<_> = session
            .document()
            .assets
            .iter()
            .map(|a| a.id.as_str())
            .collect();
        self.edit()
            .scratch_document()
            .assets
            .iter()
            .filter(|a| !before.contains(a.id.as_str()))
            .map(|a| a.id.clone())
            .collect()
    }
    pub fn created_compositions(&self) -> Vec<String> {
        self.permissions
            .iter()
            .flat_map(|p| match p {
                Permission::Create(id) => vec![id.clone()],
                Permission::Production { compositions, .. } => compositions.clone(),
                _ => vec![],
            })
            .collect()
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn is_current(&self, session: &Session) -> bool {
        self.edit().is_current(session)
    }
    /// Owner-only auto-apply admission. Check the entire native command
    /// journal, not a model label, its final summary, or just its last step.
    pub(crate) fn allows_simple_comp_auto_apply(&self, session: &Session, comp: &str) -> bool {
        if !self.is_current(session) || session.document().composition().id != comp
            || self.vision_required || self.script_used || self.edit().commands.is_empty()
            || self.edit().commands.len() > 16
            || !self.permissions.iter().all(|p| matches!(p, Permission::Author(id) if id == comp))
        { return false; }
        let before = session.document();
        let after = self.edit().scratch_document();
        if before.assets != after.assets || before.extensions != after.extensions
            || before.compositions.len() != after.compositions.len()
            || before.compositions.iter().zip(&after.compositions).any(|(a,b)| a.id != b.id || (a.id != comp && a != b))
            || before == after
        { return false; }
        let mut created = BTreeSet::new();
        for command in &self.edit().commands {
            let Command::InComposition { composition, command } = command else { return false; };
            if composition != comp { return false; }
            match command.as_ref() {
                Command::AddSolid { value } if value.kind == "solid" && value.source.is_none()
                    && !value.scene_3d && value.camera.is_none() && value.light.is_none()
                    && value.effects.is_empty() && value.masks.is_empty() && value.modifiers.is_empty()
                    && value.expressions.is_empty() && value.matte.is_none() && value.tracks.is_empty()
                    && value.object_transform.is_none() && value.timing.is_none()
                    && !value.solo && value.blend == "normal" => {
                        created.insert(value.id.as_str());
                    }
                Command::Name { .. } | Command::Color { .. } | Command::Size { .. }
                | Command::Position { .. } | Command::Opacity { .. } => {}
                Command::Property { property, .. }
                    if matches!(property.as_str(), "position" | "rotation" | "scale" | "opacity") => {}
                // A keyframe addition on a layer created in this batch
                // cannot replace any preexisting artist animation.
                Command::Track { layer, value } if created.contains(layer.as_str())
                    && matches!(value.property.as_str(), "rotation" | "position" | "scale" | "opacity")
                    && (2..=8).contains(&value.keys.len()) => {}
                _ => return false,
            }
        }
        true
    }
    pub fn summary(&self) -> Value {
        let (comp, layer) = self.permissions.last().unwrap().target();
        let created: Vec<_> = self
            .permissions
            .iter()
            .filter_map(|p| {
                if let Permission::Production { compositions, .. } = p {
                    Some(compositions)
                } else {
                    None
                }
            })
            .flatten()
            .cloned()
            .collect();
        let resolved_layer=if !layer.is_empty(){layer}else if self.identity_delta["createdLayerCount"]==1{self.identity_delta["createdLayers"][0]["layerId"].as_str().unwrap_or("")}else if self.identity_delta["createdLayerCount"]==0&&self.identity_delta["changedLayerCount"]==1{self.identity_delta["changedLayers"][0]["layerId"].as_str().unwrap_or("")}else{""};
        let mut result = json!({"prepared":true,"previewId":self.id,"revision":self.edit().revision,"compositionId":created.first().map_or(comp,String::as_str),"layerId":resolved_layer,"noChange":self.edit().summary()["noChange"],"operationChanged":self.operation_changed,"commandCount":self.edit().commands.len(),"renderedFrames":self.rendered.load(Ordering::Acquire),"diagnosticsReady":self.diagnosed.load(Ordering::Acquire)});
        extend_identity_summary(&mut result,&self.identity_delta);
        if matches!(
            self.permissions.last(),
            Some(Permission::Create(_) | Permission::Author(_) | Permission::Composition(_))
        ) {
            if let Some(c) = self
                .edit()
                .scratch_document()
                .compositions
                .iter()
                .find(|c| c.id == comp)
            {
                result["compositionState"] = json!({"id":c.id,"name":c.name,"width":c.width,"height":c.height,"fps":c.fps,"duration":c.duration,"layers":c.layers.iter().take(32).map(|l|json!({"id":l.id,"name":l.name,"editableText":l.source.as_ref().and_then(|id|crate::text::source(self.edit().scratch_document(),id)).is_some(),"tracks":l.tracks.iter().take(4).map(|t|json!({"property":t.property,"keyCount":t.keys.len(),"changingValues":t.keys.windows(2).any(|k|k[0].value!=k[1].value)})).collect::<Vec<_>>(),"omittedTrackCount":l.tracks.len().saturating_sub(4)})).collect::<Vec<_>>(),"layerCount":c.layers.len(),"omittedLayerCount":c.layers.len().saturating_sub(32),"layerOrder":c.layer_order.iter().take(32).collect::<Vec<_>>(),"layerOrderConvention":"bottom-to-top","omittedOrderCount":c.layer_order.len().saturating_sub(32)});
            }
        }
        if let Some(id) = result["compositionState"]["id"].as_str() {
            if let Some(composition) = self
                .edit()
                .scratch_document()
                .compositions
                .iter()
                .find(|c| c.id == id)
            {
                if let Ok(frames) = crate::evaluate::frame_count(composition) {
                    result["compositionState"]["frameCount"] = json!(frames);
                    result["compositionState"]["lastFrameIndex"] = json!(frames - 1);
                }
            }
        }
        if !created.is_empty() {
            result["compositionIds"] = json!(created);
            let labels:Vec<_>=self.permissions.iter().filter_map(|p|if let Permission::Production{compositions,variations,..}=p{Some(compositions.iter().zip(variations).map(|(id,v)|json!({"compositionId":id,"name":v.name,"title":v.title})).collect::<Vec<_>>())}else{None}).flatten().collect();
            result["variations"] = json!(labels);
            result["visualReviewRequired"] = json!(self.vision_required);
            result["nativeMaskIssues"] = match self.native_mask_issues() {
                Ok(issues) => json!(issues),
                Err(e) => {
                    json!([{"issue":"layoutConflict","message":e.message,"repairable":false}])
                }
            };
            result["validation"] =
                json!("native geometric checks only; GPU/vision/human review still required");
        }
        if let Some(receipt)=&self.script_receipt {result["scriptReceipt"]=receipt.clone();}
        if let Some(Permission::Organization{summary,..})=self.permissions.last(){
            result["folderOrganization"]=summary.clone();
        }
        result
    }
    fn check(&self, session: &Session, grant: &Grant, cancel: &AtomicBool) -> Result<()> {
        check_cancel(cancel)?;
        grant.check(session)?;
        if self.grant != grant.id {
            return Err(denied("Approval belongs to another grant"));
        }
        grant.check_preservation(self.edit().scratch_document())?;
        for permission in &self.permissions {
            self.check_permission(grant, permission)?;
        }
        if !self.edit().is_current(session) {
            return Err(error(
                if self.edit().session != session.session_id() {
                    "SESSION_CONFLICT"
                } else {
                    "REVISION_CONFLICT"
                },
                "preview",
                "Prepared state is stale",
            ));
        }
        Ok(())
    }
    fn created(&self, comp: &str) -> bool {
        self.permissions
            .iter()
            .any(|p| matches!(p, Permission::Create(id) if id==comp) || matches!(p,Permission::Production {compositions,..} if compositions.iter().any(|id|id==comp)))
    }
    fn check_permission(&self, grant: &Grant, permission: &Permission) -> Result<()> {
        // A creation grant permits subsequent settings edits only to the exact
        // new composition created in this private validated journal.
        if let Permission::Composition(comp) = permission {
            if self.created(comp) {
                return grant.permission(&Permission::Create(comp.clone()));
            }
        }
        if let Permission::Author(comp) = permission {
            if self.created(comp) && grant.new_authoring.is_some() {
                return grant.permission(&Permission::Create(comp.clone()));
            }
        }
        grant.permission(permission)
    }
    fn inspect_scope(&self, grant: &Grant, comp: &str) -> Result<()> {
        if let Some(permission)=self.permissions.iter().find(|p|matches!(p,Permission::Production{compositions,..} if compositions.iter().any(|id|id==comp))){return grant.permission(permission);}
        if self.created(comp) {
            return grant.permission(&Permission::Create(comp.into()));
        }
        grant.inspect(comp)
    }
    fn native_mask_issues(&self) -> Result<Vec<Value>> {
        let (binding, ids) = self.production()?;
        let mut issues = vec![];
        for id in ids {
            issues.extend(crate::production::mask_clipping(
                self.edit().scratch_document(),
                binding,
                id,
            )?);
        }
        Ok(issues)
    }
    fn production(&self) -> Result<(&crate::production::Binding, &Vec<String>)> {
        self.permissions
            .iter()
            .find_map(|p| {
                if let Permission::Production {
                    binding,
                    compositions,
                    ..
                } = p
                {
                    Some((binding, compositions))
                } else {
                    None
                }
            })
            .ok_or_else(|| denied("A prepared production batch is required"))
    }
    /// An explicit quick commit is a structural edit certificate, not a visual
    /// review. Only current native existing-layer commands, never model labels,
    /// qualify. All commands in an extended/atomic journal must be eligible.
    pub(crate) fn quick_commit_eligible(&self,session:&Session,grant:&Grant)->bool{
        if !grant.task_commit||grant.require_vision||self.vision_required||self.script_used||!self.is_current(session)
            ||self.edit().commands.is_empty()||self.edit().commands.len()>16{return false}
        let doc=session.document();let comp=doc.composition();let cid=&comp.id;
        if !self.permissions.iter().all(|p|matches!(p,Permission::Author(id) if id==cid)){return false}
        if self.edit().commands.iter().any(|c|matches!(c,Command::InComposition{command,..} if matches!(command.as_ref(),Command::AddSceneLight{..}))){
            return quick_single_new_point_light(doc,self.edit().scratch_document(),&self.edit().commands);
        }
        let find=|id:&str|comp.layers.iter().find(|l|l.id==id);
        let plain_2d=|id:&str|find(id).is_some_and(|l|!l.scene_3d&&l.light.is_none()&&l.camera.is_none()&&l.kind!="null"&&l.modifiers.is_empty());
        let existing_light=|id:&str|find(id).and_then(|l|l.light.as_ref());
        for command in &self.edit().commands{
            match command{
                Command::InComposition{composition,command} if composition==cid=>match command.as_ref(){
                    Command::Name{layer,..} if find(layer).is_some()=>{},
                    Command::Position{layer,..}|Command::Opacity{layer,..} if plain_2d(layer)=>{},
                    Command::Property{layer,property,..} if plain_2d(layer)&&matches!(property.as_str(),"position"|"positionX"|"positionY"|"scale"|"scaleX"|"scaleY"|"rotation"|"opacity")=>{},
                    Command::Property{layer,property,..} if existing_light(layer).is_some()&&matches!(property.as_str(),"lightIntensity"|"lightDistance")=>{},
                    Command::LightSettings{layer,value}=>{
                        let Some(old)=existing_light(layer)else{return false};let mut expected=old.clone();
                        expected.intensity=value.intensity;expected.color=value.color;expected.distance=value.distance;
                        // Shadows, sample count, shape, cone and other optics
                        // remain outside this first quick-commit certificate.
                        if &expected!=value{return false}
                    },
                    _=>return false,
                },
                Command::CreateEditableText{composition,layer,asset,replace:true} if composition==cid=>{
                    let Some(old)=find(&layer.id)else{return false};
                    if old!=layer.as_ref()||old.scene_3d||old.extrusion.is_some()||asset.item.kind!="text"{return false}
                    let Some(mut style)=old.source.as_deref().and_then(|id|crate::text::source(doc,id))else{return false};
                    if style.baseline_offsets==asset.style.baseline_offsets{return false}
                    // Compare every authored style field except baseline offsets
                    // and the newly generated native immutable source identity.
                    style.baseline_offsets=asset.style.baseline_offsets.clone();style.source=asset.style.source.clone();
                    if style!=asset.style||asset.style.source.as_deref()!=Some(asset.item.id.as_str()) {return false}
                },
                _=>return false,
            }
        }
        true
    }
    pub(crate) fn check_quick_approval(&self,session:&Session,grant:&Grant,cancel:&AtomicBool)->Result<()> {
        self.check(session,grant,cancel)?;
        if !self.quick_commit_eligible(session,grant){return Err(error("QUICK_COMMIT_UNAVAILABLE","preview","This journal needs ordinary exact visual validation; quick commit supports only existing simple 2D values, light color/intensity/falloff, one new simple point light, or native text baseline edits"))}
        Ok(())
    }
    pub(crate) fn check_visual_approval(&self, grant: &Grant) -> Result<()> {
        if (grant.task_commit || self.script_used)
            && self
                .permissions
                .iter()
                .any(|p| matches!(p, Permission::Author(_)))
            && (self.rendered.load(Ordering::Acquire) == 0
                || !self.diagnosed.load(Ordering::Acquire))
        {
            return Err(error("CREATIVE_VALIDATION_REQUIRED","preview","Render the exact latest scratch state and run native diagnostics before autonomous commit"));
        }

        if grant.require_vision
            && self
                .permissions
                .iter()
                .any(|p| matches!(p, Permission::Production { .. } | Permission::Author(_)))
            && !self.visual_review_ready()
        {
            return Err(error("VISUAL_REVIEW_REQUIRED","review","Review exact latest scratch frames and resolve native mask defects before approval"));
        }
        Ok(())
    }
    pub fn visual_review_ready(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|r| r.clear && r.preview == self.id)
    }
    pub(crate) fn accept_review(
        &mut self,
        session: &Session,
        grant: &Grant,
        evidence: crate::vision_review::Evidence,
        cancel: &AtomicBool,
    ) -> Result<Value> {
        self.check(session, grant, cancel)?;
        if evidence.preview != self.id
            || evidence.grant != self.grant
            || evidence.origin != (session.session_id(), session.revision())
        {
            return Err(denied(
                "Vision evidence belongs to another scratch revision",
            ));
        }
        let report = evidence.report.clone();
        self.reviewed_once = true;
        self.review = Some(evidence);
        Ok(report)
    }
    fn review_request(
        &self,
        session: &Session,
        grant: &Grant,
        cancel: &AtomicBool,
    ) -> Result<crate::vision_review::Request> {
        self.check(session, grant, cancel)?;
        let (binding, ids) = self.production()?;
        let doc = self.edit().scratch_document();
        let source = composition(doc, &binding.composition_id)?;
        let mut view = doc.clone();
        view.active_composition = Some(source.id.clone());
        let last = crate::editor::timeline_frames(&view)? - 1;
        let frames: BTreeSet<_> = [0, binding.frame / 2, binding.frame, last]
            .into_iter()
            .collect();
        let reference = self.preview(
            session,
            grant,
            &binding.composition_id,
            binding.frame,
            1,
            cancel,
        )?;
        let mut cases = vec![];
        for id in ids {
            let mut requests = vec![];
            for frame in &frames {
                requests.push((*frame, self.preview(session, grant, id, *frame, 1, cancel)?));
            }
            cases.push(crate::vision_review::Case {
                composition: id.clone(),
                reference: reference.clone(),
                frames: requests,
                native_issues: crate::production::mask_clipping(doc, binding, id)?,
                reference_roi: crate::production::design_roi(
                    doc,
                    binding,
                    &binding.composition_id,
                )?,
                detail_roi: crate::production::design_roi(doc, binding, id)?,
                hold_frame: binding.frame,
                expected_text: [&binding.name_layer_id, &binding.title_layer_id]
                    .iter()
                    .map(|original| {
                        let mapped = crate::production::mapped_layer(
                            doc,
                            &binding.composition_id,
                            id,
                            original,
                        )?;
                        let l = layer(doc, id, &mapped)?;
                        Ok(l.source
                            .as_ref()
                            .and_then(|source| crate::text::source(doc, source))
                            .map(|text| text.content)
                            .unwrap_or_default())
                    })
                    .collect::<Result<Vec<_>>>()?,
            });
        }
        Ok(crate::vision_review::Request {
            preview: self.id,
            grant: self.grant,
            origin: (session.session_id(), session.revision()),
            cases,
            general: None,
            reference: None,
        })
    }
    pub fn inspect(
        &self,
        session: &Session,
        grant: &Grant,
        comp: &str,
        cancel: &AtomicBool,
    ) -> Result<Value> {
        self.check(session, grant, cancel)?;
        self.inspect_scope(grant, comp)?;
        let mut value = inspect_composition(self.edit().scratch_document(), session, comp)?;
        value["previewId"] = json!(self.id);
        Ok(value)
    }
    pub fn inspect_layer(
        &self,
        session: &Session,
        grant: &Grant,
        comp: &str,
        id: &str,
        cancel: &AtomicBool,
    ) -> Result<Value> {
        self.check(session, grant, cancel)?;
        self.inspect_scope(grant, comp)?;
        let mut value = inspect_layer(self.edit().scratch_document(), session, comp, id)?;
        value["previewId"] = json!(self.id);
        Ok(value)
    }
    pub fn preview(
        &self,
        session: &Session,
        grant: &Grant,
        comp: &str,
        frame: i64,
        divisor: u32,
        cancel: &AtomicBool,
    ) -> Result<PreviewRequest> {
        self.check(session, grant, cancel)?;
        self.inspect_scope(grant, comp)?;
        if ![1, 2, 4, 8, 16].contains(&divisor) {
            return Err(error(
                "INVALID_ARGUMENTS",
                "divisor",
                "Use 1, 2, 4, 8 or 16",
            ));
        }
        crate::evaluate::frame_time(composition(self.edit().scratch_document(), comp)?, frame)?;
        Ok(PreviewRequest {
            viewer_policy:None,
            delivered:grant.preview_budget.is_persistent().then(||self.delivered.clone()).filter(|_|grant.project_readable(self.edit().scratch_document(),&self.created_compositions(),&self.created_assets(session))),
            document: self.edit().shared_scratch_document(),
            session_id: session.session_id(),
            base_revision: session.revision(),
            preview_id: self.id,
            composition_id: comp.into(),
            frame,
            divisor,
            rendered: self.rendered.clone(),
            alive: self.alive.clone(),
            revoked: grant.revoked.clone(),
            export_policy: grant.preview_policy(grant.project_readable(
                self.edit().scratch_document(),
                &self.created_compositions(),
                &self.created_assets(session),
            ))?,
            sample_budget: grant.preview_budget.clone(),
        })
    }
}
/// Opaque, immutable render request. It exposes no out-of-scope project data.
/// Render off the editor owner thread; check provenance again before display.
#[derive(Clone)]
pub struct PreviewRequest {
    viewer_policy:Option<ViewerPolicy>,
    delivered:Option<Arc<std::sync::Mutex<Option<AcceptedPreview>>>>,
    document: Arc<Document>,
    session_id: u64,
    base_revision: u64,
    preview_id: u64,
    composition_id: String,
    frame: i64,
    divisor: u32,
    alive: Arc<AtomicBool>,
    revoked: Arc<AtomicBool>,
    export_policy: Option<(PathBuf, Arc<AtomicUsize>)>,
    rendered: Arc<AtomicUsize>,
    sample_budget: Arc<PreviewAllowance>,
}
/// Content-free stage for the experimental reduced scratch review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FeedbackSampleFailure {
    NotScratch, Invalidated, Deadline, SampleBudget, MotionLayer,
    FrameTime, SampleExtent, NativeRender, GpuResample, GpuReadback,
}

fn feedback_native_divisor(width:u32,height:u32)->u32 {
    let wanted=width.max(height).div_ceil(320);
    let supported=crate::render::RenderTarget::PREVIEW_DIVISORS;
    supported.into_iter().find(|d|*d>=wanted).unwrap_or(supported[2])
}

fn feedback_render_target(comp:&crate::document::Composition)
    -> std::result::Result<crate::render::RenderTarget, FeedbackSampleFailure>
{
    let target=crate::render::RenderTarget::for_composition(
        comp,feedback_native_divisor(comp.width,comp.height))
        .map_err(|_|FeedbackSampleFailure::SampleExtent)?;
    let [w,h]=target.extent;
    if w.max(h)>2048 || u64::from(w)*u64::from(h)>1_048_576 {
        return Err(FeedbackSampleFailure::SampleExtent);
    }
    Ok(target)
}

fn feedback_readback_extent(width:u32,height:u32)->[u32;2] {
    // Keep the CPU image inside the audit's 262,144-pixel bound.
    let extra=width.max(height).div_ceil(512).max(1);
    [width.div_ceil(extra),height.div_ceil(extra)]
}

#[cfg(test)]
#[test]
fn feedback_native_target_and_readback_extents_are_independently_bounded() {
    let mut doc=crate::editor::blank();
    for ((width,height),divisor,expected) in [
        ((320,200),1,[320,200]), ((640,480),2,[320,240]),
        ((1920,1080),4,[480,270]), ((3840,2160),4,[480,270]),
        ((2160,3840),4,[270,480]), ((4097,4097),4,[342,342]),
    ] {
        let c=doc.composition_mut();
        c.width=width; c.height=height;
        assert_eq!(feedback_native_divisor(width,height),divisor);
        let r=crate::render::RenderTarget::for_composition(c,divisor).unwrap();
        let result=feedback_readback_extent(r.extent[0],r.extent[1]);
        assert_eq!(result,expected);
        assert!(result[0]*result[1]<=262_144);
    }
    for (w,h,expected) in [
        (3840,2160,Some([960,540])),
        (4096,4096,Some([1024,1024])),
        (8192,240,Some([2048,60])),
        (8193,240,None), (240,8193,None),
        (4097,4097,None), (u32::MAX,u32::MAX,None), (0,1080,None),
    ] {
        let c=doc.composition_mut(); c.width=w; c.height=h;
        assert_eq!(feedback_render_target(c).ok().map(|r|r.extent),expected);
    }
    let c=doc.composition_mut(); c.width=1920; c.height=1080;
    let prior=c.width.max(c.height).div_ceil(320).next_power_of_two().min(16);
    assert_eq!(prior,8);
    assert_eq!(crate::render::RenderTarget::for_composition(c,prior).unwrap_err().code,"INVALID_VALUE");
}

impl PreviewRequest {
    pub(super) fn owner_capture(mut self,policy:Option<ViewerPolicy>)->Self{
        if policy.is_none(){self.delivered=None;}self.viewer_policy=policy;self
    }
    fn requested_viewer_demand(&self)->Option<super::accepted_preview_witness::Demand>{
        let policy=self.viewer_policy.as_ref()?;
        if self.preview_id==0||self.document.composition().id!=self.composition_id
            ||!policy.matches(self.session_id,self.base_revision,&self.composition_id,self.frame,self.divisor){return None;}
        super::accepted_preview_witness::Demand::authored_viewer(self.session_id,self.base_revision,&self.document,self.frame,self.divisor)
    }
    pub(super) fn begin_exact_delivery(&self,viewer_authored:bool,cancel:&AtomicBool)->Option<super::accepted_preview_witness::Witness>{
        if self.delivered.is_none()||self.is_cancelled(cancel){return None;}
        let demand=self.requested_viewer_demand()?;
        if !viewer_authored&&demand.route!=super::accepted_preview_witness::Route::OrdinaryAuthored{return None;}
        if u64::from(demand.extent[0])*u64::from(demand.extent[1])*16>32*1024*1024{return None;}
        super::accepted_preview_witness::Witness::capture(demand,self.document.clone(),true,&||self.is_cancelled(cancel))
    }
    pub(super) fn record_exact_delivery(&self,witness:Option<super::accepted_preview_witness::Witness>,gpu:&crate::gpu_frame::GpuFrame,cancel:&AtomicBool)->bool{
        let Some(witness)=witness else{return false;};let Some(slot)=self.delivered.as_ref()else{return false;};
        if self.is_cancelled(cancel)||gpu.time()!=witness.demand.time||[gpu.width(),gpu.height()]!=witness.demand.extent
            ||!gpu.context().logical_texture_usage().is_ok_and(|u|u.current_bytes<=256*1024*1024)
            ||!witness.still_current(&witness.demand,&self.document,true,&||self.is_cancelled(cancel)){return false;}
        if let Ok(mut guard)=slot.lock(){if !self.is_cancelled(cancel){*guard=Some(AcceptedPreview{witness,gpu:Arc::new(gpu.clone()),delivered:std::time::Instant::now(),revoked:self.revoked.clone(),invalid:AtomicBool::new(false),watching:AtomicBool::new(false)});return true;}}
        false
    }

    /// A lower-resolution sample of the exact same immutable native draft.
    /// Preserve the preview origin, cancellation and shared render counters;
    /// no downsampled output is ever substituted for the actual final render.
    /// Select a higher-fidelity immutable sample for the independent visual
    /// analysis pass. Full resolution up to a 1600-pixel long edge; the
    /// review transport may reduce further if codec bytes exceed its budget.
    pub(crate) fn detailed_for_vision_review(&self)->Result<Self> {
        let c=self.scratch_composition_for_review()?;
        let mut request=self.clone();
        request.divisor=1;
        while c.width.max(c.height).div_ceil(request.divisor)>1600 && request.divisor<16 {
            request.divisor*=2;
        }
        Ok(request)
    }
    pub(crate) fn vision_layer_facts(&self)->Result<Value> {
        let c=self.scratch_composition_for_review()?;
        Ok(json!(c.layer_order.iter().take(24).filter_map(|id|c.layers.iter().find(|l|&l.id==id)).map(|l|{
            let text=l.source.as_deref().and_then(|id|crate::text::source(&self.document,id));
            json!({"id":l.id,"name":l.name.chars().take(80).collect::<String>(),
                "type":if text.is_some(){"text"}else if l.shape.is_some(){"shape"}else{"other"},
                "positionPx":l.position,"sizePx":l.size,"visible":l.visible,"opacity":l.opacity,
                "text":text.map(|t|t.content.chars().take(100).collect::<String>()),
                "effects":l.effects.iter().take(8).map(|e|json!({"kind":e.kind,"enabled":e.enabled})).collect::<Vec<_>>()})
        }).collect::<Vec<_>>()))
    }
    pub(crate) fn reduced_for_vision_review(&self)->Option<Self> {
        if self.divisor>=16{return None;}
        let mut request=self.clone();
        request.divisor=(self.divisor*2).min(16);
        Some(request)
    }
    pub(crate) fn scratch_composition_for_review(&self) -> Result<&crate::document::Composition> {
        composition(&self.document, &self.composition_id)
    }
    pub(crate) fn intercept_layout_elements(&self) -> std::result::Result<(f64,f64,Vec<Value>),String> {
        let comp=self.scratch_composition_for_review().map_err(|e|e.to_string())?;
        let t=crate::evaluate::frame_time(comp,self.frame).map_err(|e|e.to_string())?;
        let width=f64::from(comp.width); let height=f64::from(comp.height);
        let mut elements=Vec::new();
        for l in comp.layers.iter().filter(|l|l.visible && !l.scene_3d) {
            let title=l.source.as_ref().and_then(|id|crate::text::source(&self.document,id))
                .is_some_and(|s|!s.content.trim().is_empty());
            let size=crate::evaluate::source_material(&self.document,l).0;
            let foreground_shape=!title && l.source.is_none() && !(size[0]>=width*0.92 && size[1]>=height*0.92);
            if !title && !foreground_shape { continue; }
            let motif=foreground_shape && l.shape.as_ref().is_some_and(|s|
                matches!(s.kind.as_str(),"polygon"|"bezier") && s.points.len()>=5);
            let m=crate::parenting::world(&self.document,l,t).map_err(|e|e.to_string())?;
            let corners=[[0.,0.],[size[0],0.],[0.,size[1]],size].map(|p|crate::parenting::point(m,p));
            let min=|i|corners.iter().map(|p:&[f64;2]|p[i]).fold(f64::INFINITY,f64::min);
            let max=|i|corners.iter().map(|p:&[f64;2]|p[i]).fold(f64::NEG_INFINITY,f64::max);
            let safely_translatable=title && l.tracks.is_empty() && l.expressions.is_empty()
                && l.transform.is_default() && l.object_transform.is_none() && !l.spatial_coordinates
                && self.document.extensions.get(crate::parenting::EXT).and_then(|v|v.get(&l.id)).is_none()
                && l.effects.is_empty() && l.masks.is_empty() && l.matte.is_none();
            elements.push(json!({"id":l.id,"bounds":[min(0),min(1),max(0),max(1)],"title":title,
                "motif":motif,"foregroundShape":foreground_shape,"staticPosition":safely_translatable.then_some(l.position)}));
        }
        Ok((width,height,elements))
    }
    /// All native editable copy in a pre-animation Visual Development draft.
    /// Hidden title is still a declared title, not a reason to skip measuring it.
    pub(crate) fn provisional_title_targets(&self)->Result<Vec<(String,f64)>> {
        let c=self.scratch_composition_for_review()?;
        let t=crate::evaluate::frame_time(c,self.frame)?;
        Ok(c.layers.iter().filter_map(|l| {
            let text=l.source.as_ref().and_then(|id|crate::text::source(&self.document,id))?;
            if text.content.trim().is_empty(){return None;}
            let large=crate::parenting::world(&self.document,l,t).ok().is_some_and(|m| {
                let scale=(m[0].hypot(m[1])).min(m[2].hypot(m[3]));
                text.size*scale>=24.
            });
            Some((l.id.clone(),if large{3.}else{4.5}))
        }).collect())
    }
    pub(crate) fn provisional_title_geometry(&self)->Result<Value> {
        let c=self.scratch_composition_for_review()?;
        Ok(json!(c.layers.iter().filter_map(|l| {
            let text=l.source.as_ref().and_then(|id|crate::text::source(&self.document,id))?;
            if text.content.trim().is_empty(){return None;}
            let bounds=crate::production::text_bounds(&self.document,&c.id,&l.id,self.frame).ok().and_then(|v|serde_json::from_value::<[f64;4]>(v["compositionInkBounds"].clone()).ok());
            Some(crate::provisional_text_review::geometry_fact(&l.id,self.frame,[c.width,c.height],bounds,text.weight))
        }).take(crate::provisional_text_review::MAX_TITLES).collect::<Vec<_>>()))
    }
    /// Isolate a native 2D title either by omitting it (actual composite A/B)
    /// or retaining only its ideal unmasked glyph geometry for alpha coverage.
    /// Both are cloned preview requests, never edits or model-visible assets.
    pub(crate) fn provisional_title_sample(&self,id:&str,mask:bool)->Option<Self> {
        let c=self.scratch_composition_for_review().ok()?;
        let title=c.layers.iter().find(|l|l.id==id)?;
        if title.scene_3d || title.source.as_ref().and_then(|id|crate::text::source(&self.document,id)).is_none() {return None;}
        // A parent composition graph can completely redefine the title's
        // semantics. Don't pretend this simple glyph-isolation path measures it.
        if crate::node_graph::get_for_composition(&self.document,&self.composition_id).is_some_and(|g|g.enabled) {return None;}
        let mut derived=self.clone();
        let doc=Arc::make_mut(&mut derived.document);
        let c=doc.compositions.iter_mut().find(|c|c.id==self.composition_id)?;
        for layer in &mut c.layers {
            if mask {
                layer.solo=false;layer.visible=layer.id==id;
                if layer.id==id{
                    layer.opacity=1.;layer.effects.clear();layer.masks.clear();layer.matte=None;
                    layer.tracks.retain(|t|t.property!="opacity");
                    layer.expressions.remove("opacity");
                    layer.blend="normal".into();
                }
            }else if layer.id==id {layer.visible=false;layer.solo=false;}
        }
        Some(derived)
    }
    /// Isolated native A/B review. This derived request cannot be returned to
    /// the model or committed; it shares the original preview's invalidation.
    pub(crate) fn without_visible_text_for_review(&self) -> Option<Self> {
        if !cfg!(all(debug_assertions, target_os = "macos"))
            || option_env!("AFS_PRIVATE_QWEN_WARM_BASELINE") != Some("1")
        {
            return None;
        }
        let comp = self.scratch_composition_for_review().ok()?;
        let ids: Vec<_> = comp.layers.iter().filter(|layer| layer.visible
            && layer.source.as_ref().and_then(|asset| crate::text::source(&self.document, asset))
                .is_some_and(|source| !source.content.trim().is_empty()))
            .map(|layer| layer.id.clone()).collect();
        if ids.is_empty() { return None; }
        let mut derived = self.clone();
        let doc = Arc::make_mut(&mut derived.document);
        for layer in &mut doc.compositions.iter_mut()
            .find(|comp| comp.id == self.composition_id)?.layers
        {
            if ids.contains(&layer.id) { layer.visible = false; }
        }
        Some(derived)
    }
    #[cfg(test)]
    pub(crate) fn scratch_composition_for_test(&self) -> &crate::document::Composition {
        composition(&self.document, &self.composition_id).expect("preview target must exist")
    }
    #[cfg(test)]
    pub(crate) fn scratch_document_for_test(&self)->crate::document::Document {
        self.document.as_ref().clone()
    }
    #[cfg(test)]
    pub(crate) fn cpu_preview_sample_for_test(&self,frame:i64,omit:Option<&str>) -> Result<crate::render::Image> {
        let cancel=AtomicBool::new(false);
        let stopped=||self.is_cancelled(&cancel);
        if stopped() || self.preview_id==0 {return Err(error("CANCELLED","test","stale scratch preview"));}
        self.reserve_additional_samples(1)?;
        let mut doc=self.document.as_ref().clone();
        doc.active_composition=Some(self.composition_id.clone());
        let c=doc.composition_mut();
        if let Some(id)=omit {
            let layer=c.layers.iter_mut().find(|l|l.id==id && l.tracks.iter().any(|t|t.property=="rotation"))
                .ok_or_else(||error("INVALID_ARGUMENTS","test","missing scratch mover"))?;
            layer.visible=false;
        }
        let time=crate::evaluate::frame_time(c,frame)?;
        crate::render::at_time_cancelable(&doc,time,&stopped)
    }
    pub(crate) fn tone_mapping(&self)->crate::color_finishing::ToneMapping{
        self.document.compositions.iter().find(|c|c.id==self.composition_id).map(|c|c.render_engine.tone_mapping).unwrap_or_default()
    }
    pub(crate) fn composition_frame_count(&self) -> Result<i64> {
        crate::evaluate::frame_count(composition(&self.document, &self.composition_id)?)
    }
    pub fn contact_sheet(
        &self,
        frames: &[i64],
        columns: u32,
        cancel: &AtomicBool,
    ) -> Result<(crate::gpu_frame::GpuFrame, Value)> {
        crate::creative_preview::contact_sheet(self, frames, columns, cancel)
    }
    pub(crate) fn is_cancelled(&self, cancel: &AtomicBool) -> bool {
        cancel.load(Ordering::Acquire)
            || !self.alive.load(Ordering::Acquire)
            || self.revoked.load(Ordering::Acquire)
    }
    pub(crate) fn reserve_additional_samples(&self, count: usize) -> Result<()> {
        if self.sample_budget.is_persistent()&&(!self.alive.load(Ordering::Acquire)||self.revoked.load(Ordering::Acquire)){
            return Err(error("CANCELLED","preview","Preview cancelled or invalidated"));
        }
        self.sample_budget.reserve(count,true)
    }
    /// Private audit sample. Never increments the native preview/apply receipt.
    /// Omission is in the cloned scratch document only, not an owner operation.
    pub(crate) fn render_feedback_sample(&self, frame:i64, omit:Option<&str>, cancel:&AtomicBool,
        expired:&dyn Fn()->bool,
    ) -> std::result::Result<crate::render::Image, FeedbackSampleFailure> {
        use FeedbackSampleFailure as Failure;
        let stop=|| {
            if self.is_cancelled(cancel) { Some(Failure::Invalidated) }
            else if expired() { Some(Failure::Deadline) }
            else { None }
        };
        let cancelled=|| stop().is_some();
        if let Some(reason)=stop(){return Err(reason);}
        if self.preview_id==0 { return Err(Failure::NotScratch); }
        self.reserve_additional_samples(1).map_err(|_|Failure::SampleBudget)?;
        let mut doc=self.document.as_ref().clone();
        doc.active_composition=Some(self.composition_id.clone());
        let c=doc.composition_mut();
        if let Some(id)=omit {
            let l=c.layers.iter_mut().find(|l|l.id==id && l.tracks.iter().any(|t|t.property=="rotation"))
                .ok_or(Failure::MotionLayer)?;
            l.visible=false;
        }
        let time=crate::evaluate::frame_time(c,frame).map_err(|_|Failure::FrameTime)?;
        let target=feedback_render_target(c)?;
        let gpu=crate::render::at_time_gpu_preview_cancelable(&doc,time,target.divisor,&cancelled)
            .map_err(|_|stop().unwrap_or(Failure::NativeRender))?;
        let [width,height]=feedback_readback_extent(gpu.width(),gpu.height());
        let sample=if (width,height)==(gpu.width(),gpu.height()) {gpu} else {
            crate::gpu_resample::resize_box(&gpu,width,height,&cancelled)
                .map_err(|_|stop().unwrap_or(Failure::GpuResample))?
        };
        if let Some(reason)=stop(){return Err(reason);}
        let image=sample.readback_image().map_err(|_|stop().unwrap_or(Failure::GpuReadback))?;
        if let Some(reason)=stop(){return Err(reason);}
        Ok(image)
    }
    pub(crate) fn render_frame(
        &self,
        frame: i64,
        cancel: &AtomicBool,
    ) -> Result<crate::gpu_frame::GpuFrame> {
        let mut request = self.clone();
        request.frame = frame;
        request.render(cancel)
    }
    pub fn export_sequence(&self, first: i64, last: i64, cancel: &AtomicBool) -> Result<Value> {
        let (root, budget) = self.export_policy.as_ref().ok_or_else(|| {
            denied("A host-selected output directory is required for sequence export")
        })?;
        let mut doc = self.document.as_ref().clone();
        doc.active_composition = Some(self.composition_id.clone());
        crate::export::validate_range(&doc, first, last)?;
        let count = usize::try_from(last - first + 1)
            .map_err(|_| error("INVALID_RANGE", "export", "Invalid frame count"))?;
        budget
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
                v.checked_sub(count)
            })
            .map_err(|_| {
                error(
                    "LIMIT_EXCEEDED",
                    "export",
                    "Host sequence budget exhausted (600 frames per grant)",
                )
            })?;
        if root.canonicalize().ok().as_deref() != Some(root.as_path()) {
            return Err(denied("Output root changed"));
        }
        let previews = root.join("Previews");
        if !previews.exists() {
            std::fs::create_dir(&previews)
                .map_err(|e| error("IO_ERROR", "previews", &e.to_string()))?;
        }
        if previews.canonicalize().ok().as_deref() != Some(previews.as_path()) {
            return Err(denied("Preview directory must not be redirected"));
        }
        let destination = previews.join(format!("sequence-{}", uuid::Uuid::new_v4()));
        crate::export::set_image_format(&mut doc, crate::export::ImageFormat::Png8);
        let done = AtomicBool::new(false);
        let started = std::time::Instant::now();
        let report = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Acquire) {
                    if !self.alive.load(Ordering::Acquire) || self.revoked.load(Ordering::Acquire) {
                        cancel.store(true, Ordering::Release);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
            });
            let result = crate::export::sequence_gpu(
                &doc,
                self.base_revision,
                &destination,
                first,
                last,
                cancel,
                |_| {},
            );
            done.store(true, Ordering::Release);
            result
        })?;
        if report.status == "complete" && !cancel.load(Ordering::Acquire) {
            self.rendered.fetch_add(count, Ordering::AcqRel);
        }
        Ok(
            json!({"status":report.status,"sessionId":self.session_id,"revision":self.base_revision,"previewId":self.preview_id,"compositionId":self.composition_id,"destination":destination,"report":report,"wallMs":started.elapsed().as_secs_f64()*1000.,"meaning":"Exact native GPU image sequence. PNG codec/file writes and final readback use CPU; no CPU rendering fallback."}),
        )
    }

    pub(crate) fn story_picture_state(&self) -> std::result::Result<Value, String> {
        crate::agents::story_proposals::protected_picture_state(
            &self.document,
            &self.composition_id,
        )
    }

    /// Local owner review of a generated, flat story composition. Only its
    /// actual asset references flow into the temporary movie staging area.
    pub(crate) fn story_movie(&self, output: &std::path::Path, cancel: &AtomicBool) -> Result<()> {
        let mut doc = self.document.as_ref().clone();
        doc.active_composition = Some(self.composition_id.clone());
        let scene = doc.composition();
        let assets = scene
            .layers
            .iter()
            .filter_map(|layer| layer.source.clone())
            .collect::<BTreeSet<_>>();
        if doc
            .compositions
            .iter()
            .any(|comp| assets.contains(&comp.id))
        {
            return Err(error(
                "UNSUPPORTED",
                "storyPreview",
                "Review movie requires flat native story layers",
            ));
        }
        doc.compositions
            .retain(|comp| comp.id == self.composition_id);
        doc.assets.retain(|asset| assets.contains(&asset.id));
        // Review at a bounded cadence while keeping the journal's exact media
        // intervals and mixing parameters. The authored composition is untouched.
        if doc.composition().fps.seconds() > 12. {
            doc.composition_mut().fps = crate::document::Time::new(12, 1)?;
        }
        crate::export::set_image_format(&mut doc, crate::export::ImageFormat::Png8);
        let frames = crate::evaluate::frame_count(doc.composition())?;
        if !(1..=1600).contains(&frames) || self.is_cancelled(cancel) {
            return Err(error(
                "LIMIT_EXCEEDED",
                "storyPreview",
                "Review movie is invalidated or exceeds the frame budget",
            ));
        }
        let done = AtomicBool::new(false);
        let report = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Acquire) {
                    if self.is_cancelled(cancel) {
                        cancel.store(true, Ordering::Release);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
            });
            let result = crate::movie::video_only(
                &doc,
                self.base_revision,
                output,
                (0, frames - 1),
                crate::movie::Codec::H264,
                cancel,
                |_| {},
            );
            done.store(true, Ordering::Release);
            result
        })?;
        if !report.status.starts_with("complete") || self.is_cancelled(cancel) {
            return Err(error(
                "CANCELLED",
                "storyPreview",
                "Review movie was canceled or invalidated",
            ));
        }
        Ok(())
    }

    pub fn composition_id(&self) -> &str {
        &self.composition_id
    }
    pub fn provenance(&self) -> (u64, u64, u64) {
        (self.session_id, self.base_revision, self.preview_id)
    }

    pub(crate) fn check_artifact_extent(&self)->Result<()> {
        let comp=composition(&self.document,&self.composition_id)?;
        let target=crate::render::RenderTarget::for_composition(comp,self.divisor)?;
        let [w,h]=target.extent;
        if w>4096||h>4096||u64::from(w)*u64::from(h)>8_388_608{
            return Err(error("LIMIT_EXCEEDED","renderArtifact","Exact local PNG artifact supports at most 4096 per axis and 8,388,608 pixels; select a smaller authored preview divisor explicitly"));
        }
        Ok(())
    }
    /// Explicit assistant inspection never advances scratch rendered/diagnosed
    /// counters or captures an owner frame. Authored data remains immutable.
    pub(crate) fn render_inspection(&self,spec:&super::control::InspectionSpec,cancel:&AtomicBool)->Result<crate::gpu_frame::GpuFrame>{
        let cancelled=||self.is_cancelled(cancel);if cancelled(){return Err(error("CANCELLED","inspection","Inspection cancelled or invalidated"));}
        let mut doc=self.document.as_ref().clone();doc.active_composition=Some(self.composition_id.clone());
        let region=inspection_projection(&mut doc,spec,self.divisor)?;
        let time=crate::evaluate::frame_time(doc.composition(),self.frame)?;
        let frame=if let Some(region)=region{crate::render::at_time_gpu_preview_region_cancelable(&doc,time,region,&cancelled)?}else{crate::render::at_time_gpu_preview_cancelable(&doc,time,self.divisor,&cancelled)?};
        if cancelled(){return Err(error("CANCELLED","inspection","Inspection cancelled or invalidated"));}Ok(frame)
    }
    /// Look-development output never advances the exact render evidence used
    /// by autonomous commit. Same live grant/revision/preview cancellation.
    pub fn render_interactive(&self,cancel:&AtomicBool)->Result<crate::gpu_frame::GpuFrame>{
        let cancelled=||cancel.load(Ordering::Acquire)||!self.alive.load(Ordering::Acquire)||self.revoked.load(Ordering::Acquire);
        if cancelled(){return Err(error("CANCELLED","preview","Preview cancelled or invalidated"));}
        let mut doc=self.document.as_ref().clone();doc.active_composition=Some(self.composition_id.clone());
        let time=crate::evaluate::frame_time(doc.composition(),self.frame)?;
        let frame=crate::render::at_time_gpu_interactive_preview_cancelable(&doc,time,self.divisor,&cancelled)?;
        if cancelled(){return Err(error("CANCELLED","preview","Preview cancelled or invalidated"));} Ok(frame)
    }
    /// Explicit actual current parked Viewer authored quality. Unlike the
    /// look-development interactive intent, this uses the selected owner
    /// cap and original Preview pass samples, never adaptive Proxy/Refine.
    pub(super) fn render_viewer_authored(&self,cancel:&AtomicBool)->Result<(crate::gpu_frame::GpuFrame,&'static str)>{
        let demand=self.requested_viewer_demand().ok_or_else(||error("VIEWER_DEMAND_MISMATCH","preview","Exact viewer-authored intent requires the current parked Shaded owner composition/frame/divisor; request ordinary exact explicitly otherwise"))?;
        let cancelled=||self.is_cancelled(cancel);
        if cancelled(){return Err(error("CANCELLED","preview","Preview cancelled or invalidated"));}
        let mut doc=self.document.as_ref().clone();
        use super::accepted_preview_witness::Route;
        let route=match demand.route{
            Route::OrdinaryAuthored=>"ordinary-authored",
            Route::NativeProjected=>{crate::render::request_adaptive_native_viewport(&mut doc);"auto-authored-native"},
            Route::AutoCompatibilityOrdinary=>{crate::render::request_adaptive_native_viewport(&mut doc);"auto-authored-ordinary-fallback"},
        };
        let frame=crate::render::at_time_gpu_preview_cancelable(&doc,demand.time,demand.divisor,&cancelled)?;
        if cancelled(){return Err(error("CANCELLED","preview","Preview cancelled or invalidated"));}
        if [frame.width(),frame.height()]!=demand.extent||frame.time()!=demand.time{return Err(error("RENDER_FAILED","preview","Authored Viewer raster mismatch"));}
        self.rendered.fetch_add(1,Ordering::AcqRel);Ok((frame,route))
    }
    pub fn render(&self, cancel: &AtomicBool) -> Result<crate::gpu_frame::GpuFrame> {
        let cancelled = || {
            cancel.load(Ordering::Acquire)
                || !self.alive.load(Ordering::Acquire)
                || self.revoked.load(Ordering::Acquire)
        };
        if cancelled() {
            return Err(error(
                "CANCELLED",
                "preview",
                "Preview cancelled or invalidated",
            ));
        }
        let mut doc = self.document.as_ref().clone();
        doc.active_composition = Some(self.composition_id.clone());
        let time = crate::evaluate::frame_time(doc.composition(), self.frame)?;
        let frame =
            crate::render::at_time_gpu_preview_cancelable(&doc, time, self.divisor, &cancelled)?;
        if cancelled() {
            return Err(error(
                "CANCELLED",
                "preview",
                "Preview cancelled or invalidated",
            ));
        }
        self.rendered.fetch_add(1, Ordering::AcqRel);
        Ok(frame)
    }
}
/// The disposable projection is narrow and explicit. Never remove dependent
/// layers from native ownership, alter active project settings, or synthesize
/// an AOV the renderer does not currently expose.
fn inspection_projection(doc:&mut Document,spec:&super::control::InspectionSpec,divisor:u32)->Result<Option<crate::region_render::RegionRect>>{
    use super::control::InspectionMode;
    let invalid=|message|error("INVALID_ARGUMENTS","inspection",message);
    if !crate::render::RenderTarget::PREVIEW_DIVISORS.contains(&divisor){return Err(invalid("Inspection uses native Full/Half/Quarter divisors 1, 2 or 4"));}
    if spec.mode!=InspectionMode::Layers&&!spec.layer_ids.is_empty(){return Err(invalid("layerIds are accepted only for Layers inspection"));}
    if let Some(rect)=spec.region{
        if spec.mode!=InspectionMode::Full||divisor!=1{return Err(invalid("Native region inspection requires Full mode and divisor 1; no silent crop or alternate quality"));}
        let c=doc.composition();let region=crate::region_render::RegionRect::new(c.width,c.height,rect)?;let [w,h]=region.extent();if u64::from(w)*u64::from(h)>2_097_152{return Err(invalid("Choose a smaller native inspection region (at most 2,097,152 pixels)"));}return Ok(Some(region))
    }
    let target=crate::render::RenderTarget::for_composition(doc.composition(),divisor)?;let [w,h]=target.extent;
    if u64::from(w)*u64::from(h)>2_097_152{return Err(invalid("Choose Half or Quarter inspection (at most 2,097,152 pixels)"));}
    match spec.mode{
        InspectionMode::Full=>{},
        InspectionMode::Layout=>{crate::scene_render_settings::request_layout_viewport(doc);doc.composition_mut().motion_blur.enabled=false;},
        InspectionMode::Layers=>{
            let ids=spec.layer_ids.iter().collect::<BTreeSet<_>>();if ids.is_empty()||ids.len()!=spec.layer_ids.len()||ids.len()>8{return Err(invalid("Choose one to eight distinct existing layer IDs"));}
            for id in &ids{
                let layer=doc.composition().layers.iter().find(|l|&l.id==*id).ok_or_else(||invalid("Selected layer is not in the inspected composition"))?;
                let source_ok=layer.source.as_ref().is_none_or(|id|doc.assets.iter().any(|a|&a.id==id&&matches!(a.kind.as_str(),"solid"|"image"|"text")));
                if layer.scene_3d||layer.camera.is_some()||layer.light.is_some()||layer.guide_layer||layer.kind=="adjustment"||layer.kind=="null"||layer.blend!="normal"||layer.matte.is_some()||!layer.modifiers.is_empty()||layer.effects.iter().any(|e|e.enabled)||!source_ok||crate::roto::attached(doc,layer){return Err(invalid("Layer isolation currently supports independent native 2D text, image or solid artwork; dependent/matte/effect/3D layers require Full inspection"));}
            }
            let c=doc.composition_mut();c.motion_blur.enabled=false;for layer in &mut c.layers{layer.solo=ids.iter().any(|id|id.as_str()==layer.id.as_str());}
            crate::editor::feature(doc,"layer-solo.v1");
        },
        InspectionMode::DirectLighting|InspectionMode::MaterialLook=>{
            crate::editor::feature(doc,"render-engine-properties.v1");let c=doc.composition_mut();let p=&mut c.render_engine.preview;
            p.diffuse_bounce=false;p.diffuse_gi_denoise=false;p.directional_diffuse_transport=false;p.mapped_secondary=false;p.wavefront_diffuse_gi=false;p.wavefront_banded_residency=false;
            p.geometry_ao=false;p.scene_reflections=false;p.reflection_denoise=false;p.scene_refraction=false;p.background_transmission=false;p.lens.radius=0;
            if spec.mode==InspectionMode::DirectLighting{p.environment_diffuse=false;p.environment_reflections=false;}else{p.direct_shadows=false;}
            c.motion_blur.enabled=false;
            for layer in &mut c.layers{if let Some(lens)=layer.camera.as_mut().and_then(|camera|camera.depth_of_field.as_mut()){lens.enabled=false;}}
        },
    }
    Ok(None)
}
pub fn preview_current(
    session: &Session,
    grant: &Grant,
    comp: &str,
    frame: i64,
    divisor: u32,
    cancel: &AtomicBool,
) -> Result<PreviewRequest> {
    check_cancel(cancel)?;
    grant.check(session)?;
    grant.inspect(comp)?;
    if ![1, 2, 4, 8, 16].contains(&divisor) {
        return Err(error("INVALID_ARGUMENTS", "divisor", "Use 1,2,4,8,16"));
    }
    crate::evaluate::frame_time(composition(session.document(), comp)?, frame)?;
    Ok(PreviewRequest {
        viewer_policy:None,
        delivered:None,
        document: session.shared_document(),
        session_id: session.session_id(),
        base_revision: session.revision(),
        preview_id: 0,
        composition_id: comp.into(),
        frame,
        divisor,
        rendered: Arc::new(AtomicUsize::new(0)),
        alive: Arc::new(AtomicBool::new(true)),
        revoked: grant.revoked.clone(),
        export_policy: grant.preview_policy(grant.project_readable(
            session.document(),
            &[],
            &[],
        ))?,
        sample_budget: grant.preview_budget.clone(),
    })
}
fn composition<'a>(doc: &'a Document, id: &str) -> Result<&'a crate::document::Composition> {
    doc.compositions
        .iter()
        .find(|v| v.id == id)
        .ok_or_else(|| error("MISSING_OBJECT", "compositionId", "Composition not found"))
}
fn layer<'a>(doc: &'a Document, comp: &str, id: &str) -> Result<&'a crate::document::Layer> {
    composition(doc, comp)?
        .layers
        .iter()
        .find(|l| l.id == id)
        .ok_or_else(|| error("MISSING_OBJECT", "layerId", "Layer not found"))
}
fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err(error("CANCELLED", "invocation", "Invocation cancelled"));
    }
    Ok(())
}
fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone())
        .map_err(|e| error("INVALID_ARGUMENTS", "arguments", &e.to_string()))
}
fn name(value: &str) -> Result<()> {
    if value.is_empty() || value.chars().count() > 256 || value.chars().any(char::is_control) {
        return Err(error(
            "INVALID_ARGUMENTS",
            "name",
            "Use 1–256 characters without control characters",
        ));
    }
    Ok(())
}
fn inspect_composition(doc: &Document, session: &Session, id: &str) -> Result<Value> {
    let c = composition(doc, id)?;
    let frame_count = crate::evaluate::frame_count(c)?;
    Ok(
        json!({"frameCount":frame_count,"lastFrameIndex":frame_count-1,"sessionId":session.session_id(),"revision":session.revision(),"compositionId":c.id,"name":c.name,"width":c.width,"height":c.height,"fps":c.fps,"duration":c.duration,"layers":c.layers.iter().map(|l|json!({"id":l.id,"name":l.name})).collect::<Vec<_>>(),"layerOrder":c.layer_order,"layerOrderConvention":"bottom-to-top","lightPasses":{"previewDirectLights":c.render_engine.preview.direct_lights,"previewDirectShadows":c.render_engine.preview.direct_shadows,"finalDirectLights":c.render_engine.final_render.direct_lights,"finalDirectShadows":c.render_engine.final_render.direct_shadows,"scope":"Read only inspection; per-light settings do not change composition Render Engine Properties"}}),
    )
}
/// Bounded scalar/geometry context, no file I/O, pixel work or permission changes.
fn creative_layer_context(doc: &Document, c: &crate::document::Composition, offset:usize, limit:usize) -> Value {
    let mut rows = Vec::new();
    // Reserve the fixed wrapper, scope explanation, separators and omitted count.
    let mut used = 512;
    for (stack, id) in c.layer_order.iter().enumerate().skip(offset).take(limit) {
        let l = c
            .layers
            .iter()
            .find(|layer| &layer.id == id)
            .expect("validated composition order");
        let source = crate::evaluate::source_material(doc, l);
        let tracks:Vec<_>=l.tracks.iter().take(8).map(|track|json!({"property":track.property,"interpolation":track.interpolation,"keyCount":track.keys.len(),"firstKey":track.keys.first(),"lastKey":track.keys.last()})).collect();
        let text=l.source.as_ref().and_then(|id|crate::text::source(doc,id)).map(|text|json!({"content":text.content.chars().take(256).collect::<String>(),"fontReference":text.font,"size":text.size,"colorRgba8":text.color,"alignment":text.alignment}));
        let mut row = json!({"id":l.id,"name":l.name,"stackIndex":stack,"position":l.position,"size":l.size,"sourceSize":source.0,"colorLinear":source.1,"transform":l.transform,"visible":l.visible,"opacity":l.opacity,"type":l.kind,"scene3d":l.scene_3d,"sourceId":l.source,"shapeKind":l.shape.as_ref().map(|shape|&shape.kind),"text":text,"tracks":tracks,"omittedTrackCount":l.tracks.len().saturating_sub(8)});
        let mut bytes = serde_json::to_vec(&row)
            .expect("validated finite native values")
            .len();
        if used + bytes > 6144 && rows.is_empty(){
            row["tracks"]=json!([]);row["omittedTrackCount"]=json!(l.tracks.len());row["text"]=Value::Null;
            row["detailsOmitted"]=json!(true);
            bytes=serde_json::to_vec(&row).expect("validated finite native values").len();
        }
        if used + bytes > 6144 {break;}
        used += bytes;
        rows.push(row);
    }
    let next=offset+rows.len();
    json!({"omittedLayerCount":c.layers.len()-rows.len(),"layers":rows,"offset":offset,"returnedCount":rows.len(),"totalLayerCount":c.layers.len(),"nextOffset":(next<c.layers.len()).then_some(next),"scope":"Bounded authored native context, bottom-to-top; not sampled world bounds. Continue with nextOffset or exact layer.inspect. Track endpoints are not complete curves. Existing font references do not authorize new font IDs."})
}
fn inspect_layer(doc: &Document, session: &Session, comp: &str, id: &str) -> Result<Value> {
    let l = layer(doc, comp, id)?;
    let stack_index = doc
        .compositions
        .iter()
        .find(|c| c.id == comp)
        .and_then(|c| c.layer_order.iter().position(|layer| layer == id))
        .ok_or_else(|| {
            error(
                "INVALID_REFERENCE",
                "layerOrder",
                "The layer is missing from its validated composition order",
            )
        })?;
    let mut value=json!({"sessionId":session.session_id(),"revision":session.revision(),"compositionId":comp,"layerId":l.id,"stackIndex":stack_index,"name":l.name,"shape":l.shape,"masks":l.masks,"sourceId":l.source,"nativePrimitive":l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).and_then(|a|a.primitive.as_ref()),"nativeObjectDimensions":crate::primitives::dimensions_inspection(doc,l,crate::document::Time{num:0,den:1}).ok().flatten(),
        "type":l.kind,"scene3d":l.scene_3d,"objectTransform":l.object_transform,"camera":l.camera,"light":l.light,"lightSettings":l.light.as_ref().map(crate::scene_lights::settings_inspection),"lightPasses":l.light.as_ref().map(|_|{let pass=&doc.compositions.iter().find(|c|c.id==comp).unwrap().render_engine;json!({"previewDirectLights":pass.preview.direct_lights,"previewDirectShadows":pass.preview.direct_shadows,"finalDirectLights":pass.final_render.direct_lights,"finalDirectShadows":pass.final_render.direct_shadows,"scope":"Read only inspection; scope-authorized creative.edit renderSettings or artist Render Engine Properties changes pass controls"})}),"extrusion":l.extrusion,"material":crate::lighting::surface(doc,&l.id),"timing":l.timing,"blend":l.blend,"pathStyle":l.path_style,"pathGeometry":l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id)).and_then(|a|a.path_geometry.as_ref()),"modifiers":l.modifiers,"propertyNames":{"transforms2d":["position","opacity","anchor","scale","rotation"],"transforms3d":crate::document::OBJECT_PROPERTIES,"lights":crate::scene_lights::PROPERTIES},"visible":l.visible,"opacity":l.opacity,"edgeFeather":l.edge_feather,"canFeatherShapeEdge":crate::document::can_feather_shape_edge(doc,l),"colorLinear":crate::evaluate::source_material(doc,l).1,"size":l.size,"position":l.position,"transform":l.transform,"tracks":l.tracks,"expressions":l.expressions,"matte":l.matte,"parenting":crate::parenting::link(doc,&l.id),"effects":l.effects,"sourceSize":crate::evaluate::source_material(doc,l).0,"text":l.source.as_ref().and_then(|id|crate::text::source(doc,id))});
    if let Some(group)=crate::light_linking::membership(doc,&l.id){value["lightLinkGroup"]=group;}
    if let Some(materials)=crate::creative::scene_controls::text_region_inspection(doc,l){value["textRegionMaterials"]=materials;}
    if let Some(surface)=crate::creative::scene_controls::mesh_surface_inspection(doc,comp,&l.id){value["meshSurfaceSettings"]=surface;}
    if let Some(height)=crate::creative::procedural_height::inspect(doc,&l.id){value["proceduralHeight"]=height;}
    if l.extrusion.as_ref().and_then(|e|e.bevel.as_ref()).is_some_and(|b|b.adaptive){value["bevelWidthReport"]=serde_json::to_value(crate::text3d::geometry(doc,l)?.bevel_report.as_ref()).unwrap_or(Value::Null);}
    if let Some(graph)=crate::creative::graph_material::inspect(doc,l){value["graphMaterial"]=graph;}
    if let Some(curve)=crate::curve3d::get(doc,l){value["curve3d"]=json!({"assetId":l.source,"closed":curve.closed,"up":curve.up,"knots":curve.knots,"space":"source-local scene pixels; handles are relative to anchor; tracks are native keyed XYZ channels"});}
    Ok(value)
}

pub fn invoke(
    session: &Session,
    grant: &Grant,
    request: &Invocation,
    cancel: &AtomicBool,
) -> Result<Outcome> {
    invoke_view(session, grant, request, cancel, None)
}
/// Append one registered tool operation to an exact validated scratch journal.
/// Failure leaves the previous proposal usable. State-changing success creates
/// a new preview identity; idempotent text updates retain the current preview. Only the host may replace/retire the old proposal or commit it.
pub fn extend(
    session: &Session,
    grant: &Grant,
    previous: &PreparedInvocation,
    request: &Invocation,
    cancel: &AtomicBool,
) -> Result<Outcome> {
    invoke_view(session, grant, request, cancel, Some(previous))
}
fn invoke_view(
    session: &Session,
    grant: &Grant,
    request: &Invocation,
    cancel: &AtomicBool,
    previous: Option<&PreparedInvocation>,
) -> Result<Outcome> {
    check_cancel(cancel)?;
    grant.check(session)?;
    if !grant.tool_allowed(&request.capability) {
        return Err(denied("Capability excluded by agent package"));
    }
    if request.version != 1 {
        return Err(error("PROTOCOL_VERSION", "version", "Expected version 1"));
    }
    if request.session_id != session.session_id() {
        return Err(error("SESSION_CONFLICT", "sessionId", "Session changed"));
    }
    if request.expected_revision != session.revision() {
        return Err(error(
            "REVISION_CONFLICT",
            "expectedRevision",
            "Inspect a fresh revision",
        ));
    }
    if serde_json::to_vec(&request.arguments)
        .map_err(|e| error("INVALID_ARGUMENTS", "arguments", &e.to_string()))?
        .len()
        > 65536
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "arguments",
            "Arguments exceed 64 KiB",
        ));
    }
    if let Some(previous) = previous {
        previous.check(session, grant, cancel)?;
        if previous.permissions.iter().any(|p|matches!(p,Permission::Organization{..}))
            && !matches!(request.capability.as_str(),"project.folderTree"|"project.inspect"|"asset.inspect"){
            return Err(denied("Folder organization is an isolated plan. Inspect it, then Apply or discard before another edit."));
        }
        if previous.edit().commands.len() >= grant.journal_limit()
            && !matches!(
                request.capability.as_str(),
                "composition.inspect"
                    | "project.inspect"
                    | "project.folderTree"
                    | "asset.inspect"
                    | "layer.inspect"
                    | "text.bounds"
                    | "production.review"
                    | "design.diagnostics"
                    | "design.review"
                    | "design.reviewRepresentative"
                    | "fonts.inspect"
                    | "creative.operations"
                    | "design.library"
                    | "effects.inspect"
                    | "design.referenceImage"
            )
        {
            return Err(error(
                "LIMIT_EXCEEDED",
                "journal",
                &format!("At most {} host-admitted commands per scratch journal", grant.journal_limit()),
            ));
        }
    }
    let document = previous
        .map(|p| p.edit().scratch_document())
        .unwrap_or_else(|| session.document());
    let permission_check = |p: &Permission| match previous {
        Some(previous) => previous.check_permission(grant, p),
        None => grant.permission(p),
    };
    let inspect_scope = |comp: &str| match previous {
        Some(previous) => previous.inspect_scope(grant, comp),
        None => grant.inspect(comp),
    };
    let mut batch = vec![];
    let (permission, command) = match request.capability.as_str() {
        "creative.python" => return creative_python::run(session,grant,previous,request,cancel),
        "project.constructionSnapshot" => {
            if previous.is_some() {return Err(denied("Construction snapshot currently inspects only the complete live project"));}
            grant.require_project_read(session)?;
            let input: construction_snapshot::PageInput=decode(&request.arguments)?;
            let mut slot=grant.construction_snapshot.lock().map_err(|_|error("SNAPSHOT_CONFLICT","constructionSnapshot","Snapshot storage unavailable"))?;
            if input.snapshot_id.is_none() {
                if input.offset!=0 {return Err(error("INVALID_ARGUMENTS","offset","First snapshot page starts at zero"));}
                if slot.as_ref().is_none_or(|s|s.revision!=session.revision()) {
                    *slot=Some(construction_snapshot::Captured::capture(session)?);
                }
            }
            let snapshot=slot.as_ref().ok_or_else(||error("SNAPSHOT_CONFLICT","constructionSnapshot","Capture a fresh snapshot first"))?;
            return Ok(Outcome::Inspected(snapshot.page(session,input)?));
        }
        "project.folderTree" => {
            grant.require_project_read(session)?;
            if !grant.project_readable(document,&[],&[]) {
                return Err(denied("Folder inspection requires full readable scratch project scope"));
            }
            let input:folder_organization::Page=decode(&request.arguments)?;
            return Ok(Outcome::Inspected(folder_organization::inspect(session,document,previous.map(|p|p.id),input)?));
        }
        "project.organizeFolders" => {
            grant.require_project_read(session)?;
            if previous.is_some(){return Err(denied("Begin a separate folder organization proposal"));}
            if !grant.project_folder_organization{return Err(denied("Explicit host Project folder permission required"));}
            let (next,summary)=folder_organization::prepare(document,decode(&request.arguments)?)?;
            let permission=Permission::Organization{composition:document.composition().id.clone(),summary};
            permission_check(&permission)?;
            (permission,Command::ReplaceDocument{document:next})
        }
        "project.inspect" | "asset.inspect" => {
            if grant.compositions.is_empty() && grant.asset_sources.is_empty() && !grant.create {
                return Err(denied(
                    "Project inspection requires host-granted read scope",
                ));
            }
            let mut compositions = grant.compositions.clone();
            let mut extra_assets = vec![];
            if let Some(previous) = previous {
                compositions.extend(previous.created_compositions());
                extra_assets = previous.created_assets(session);
            }
            let mut header =
                grant.context_header(session, document, &compositions, &extra_assets)?;
            header["previewId"] = json!(previous.map(|p| p.id));
            header["view"] = json!(if previous.is_some() {
                "scratch"
            } else {
                "live"
            });
            let assets = grant
                .readable_assets(document, &compositions)
                .collect::<Vec<_>>();
            let value = if request.capability == "project.inspect" {
                project_inspection::page(header, &assets, decode(&request.arguments)?)?
            } else {
                let input: project_inspection::AssetInput = decode(&request.arguments)?;
                project_inspection::asset(&header, &assets, &input.asset_id)?
            };
            return Ok(Outcome::Inspected(value));
        }
        "effects.inspect" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                #[serde(default)]
                kind: Option<String>,
                #[serde(default)]
                query: Option<String>,
            }
            let i: Input = decode(&request.arguments)?;
            if i.query.as_ref().is_some_and(|q|q.len()>128) {
                return Err(error("INVALID_ARGUMENTS","query","Effect search must be at most 128 UTF-8 bytes"));
            }
            let query=i.query.map(|q|q.trim().to_lowercase()).filter(|q|!q.is_empty());
            if i.kind.is_some() && query.is_some() {
                return Err(error("INVALID_ARGUMENTS","query","Use kind for exact effect details or query for catalog search, not both"));
            }
            let runtime = |id: &str| {
                if id=="density_instance" {return json!({"packageId":id,"registered":true,"enabled":true,"implementation":"native-gpu-volume-instance","representation":"shared-density-field","authoring":["instance","effects"],"source":"matching-size precomp with one full-frame solid and one density3d","camera":"parent","lights":"parent","depth":"opaque untextured scene triangles, maximum 96","placement":"above parent 3D scene on a 2D precomp carrier","overrides":"placement, scale, extinction, RGB gain, depth clip, cache use"});}
                if id=="density3d" {return json!({"packageId":id,"registered":true,"enabled":true,"implementation":"native-gpu-density-preview","representation":"3d-density","maxSecondsIncludingPreRoll":20,"grid":[32,64,96],"shadowModes":["self","opaque-blockers"]});}
                if id=="rain_glass"{return json!({"packageId":id,"registered":true,"enabled":true,"implementation":"native-gpu-compute","representation":"surface-refraction","rainInputs":{"background":"optional 2D layer ID","reflection":"optional 2D layer ID","mask":"optional alpha layer ID"},"sourcePolicy":"same composition, no self, no mattes or nested rain effects"})}
                if id=="particles3d" {return json!({"packageId":id,"registered":true,"enabled":true,"implementation":"native-gpu-instanced","representation":"discrete-particles","materials":["unlit","scene-lit","emissive"],"sprites":["disc","glow","star","layer-input","distant-cloud"]});}
                let package =
                    crate::plugin_api::external_replacement_for_legacy_effect(id).unwrap_or(id);
                let registered = crate::plugin_api::external_effect_plugin(package);
                json!({"packageId":package,"registered":registered.is_some(),"enabled":registered.as_ref().is_some_and(|(_,enabled)|*enabled),"implementation":registered.as_ref().map(|(p,_)|p.manifest.implementation.kind.as_str())})
            };
            let effects = if let Some(kind) = i.kind {
                let (_, name, group) = crate::effects::CATALOG
                    .iter()
                    .find(|(id, _, _)| *id == kind)
                    .ok_or_else(|| {
                        error(
                            "MISSING_OBJECT",
                            "kind",
                            "Effect is not in the native catalog",
                        )
                    })?;
                let range = crate::effects::range(&kind);
                vec![
                    json!({"id":kind,"name":name,"group":group,"runtime":runtime(&kind),"headlessLayerEffectSupported":crate::creative::headless_stock_image_effect(&kind),"defaults":crate::effects::new_effect(&kind),"amountRange":[range.start(),range.end()],"parameters":crate::effects::parameters(&kind).into_iter().map(|(id,name,default,min,max)|json!({"id":id,"name":name,"default":default,"minimum":min,"maximum":max,"integer":crate::effects::parameter_is_integer(&kind,id),"requiresHold":crate::effects::parameter_requires_hold(&kind,id)})).collect::<Vec<_>>()}),
                ]
            } else {
                crate::effects::menu_catalog()
                    .filter(|(id,name,group)|query.as_ref().is_none_or(|q|[*id,*name,*group].iter().any(|text|text.to_lowercase().contains(q.as_str()))))
                    .map(|(id, name, group)| json!({"id":id,"name":name,"group":group,"headlessLayerEffectSupported":crate::creative::headless_stock_image_effect(id),"runtime":runtime(id)}))
                    .collect()
            };
            return Ok(Outcome::Inspected(
                json!({"effects":effects,"availability":"Native authoring catalog and defaults; actual GPU package/platform availability must be verified by rendering. File-backed bake/workflow bindings require separate host authorization."}),
            ));
        }
        "design.library" => {
            if grant.compositions.is_empty() && !grant.create {
                return Err(denied("Inspection or creation scope required"));
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                query: String,
                kind: String,
                #[serde(default = "default_limit")]
                limit: usize,
            }
            fn default_limit() -> usize {
                4
            }
            let i: Input = decode(&request.arguments)?;
            let references = grant
                .authoring
                .values()
                .chain(grant.new_authoring.iter())
                .flat_map(|r| r.references.iter().cloned())
                .collect::<Vec<_>>();
            return Ok(Outcome::Inspected(crate::creative_knowledge::search(
                &i.query,
                i.limit,
                &references,
                &i.kind,
            )?));
        }
        "design.referenceImage" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Input {
                reference_id: String,
            }
            let i: Input = decode(&request.arguments)?;
            let references = grant
                .authoring
                .values()
                .chain(grant.new_authoring.iter())
                .flat_map(|r| r.references.iter().cloned())
                .collect::<Vec<_>>();
            return Ok(Outcome::Inspected(
                crate::creative_knowledge::reference_image(&references, &i.reference_id)?,
            ));
        }
        "fonts.inspect" => {
            let _: std::collections::BTreeMap<String, Value> = decode(&request.arguments)?;
            if request.arguments != json!({}) {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "arguments",
                    "Expected empty object",
                ));
            }
            return Ok(Outcome::Inspected(grant.fonts()));
        }
        "creative.operations" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                #[serde(default)]
                kinds: Vec<String>,
            }
            let i: Input = decode(&request.arguments)?;
            if grant.authoring.is_empty() && grant.new_authoring.is_none() {
                return Err(denied("Creative discovery requires host-scoped resources"));
            }
            return Ok(Outcome::Inspected(creative_operations(&i.kinds)?));
        }
        "creative.edit" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Input {
                composition_id: String,
                operation: crate::creative::Operation,
            }
            let normalized=creative_schemas::preflight_edit_arguments(&request.arguments)?;
            if let Some(op)=normalized.get("operation"){crate::creative::validate_batch_wire(op)?;}
            let i: Input = decode(&normalized)?;
            let p = Permission::Author(i.composition_id.clone());
            permission_check(&p)?;
            let resources = grant
                .authoring
                .get(&i.composition_id)
                .or_else(|| {
                    previous
                        .filter(|p| p.created(&i.composition_id))
                        .and(grant.new_authoring.as_ref())
                })
                .ok_or_else(|| denied("Creative resources were not granted"))?;
            let readable=|source:&str| {
                if document.compositions.iter().any(|c|c.id==source){return inspect_scope(source).is_ok();}
                grant.asset_sources.contains(source)
                    || document.compositions.iter().any(|c| {
                        inspect_scope(&c.id).is_ok()
                            && c.layers.iter().any(|l| l.source.as_deref() == Some(source))
                    })
            };
            creative_scope::check(document,&i.composition_id,&i.operation,&readable,&|wid|resources.existing_workflow(&i.composition_id,wid))?;
            let text_attempts = i.operation.text_preparations();
            if text_attempts > 0 {
                grant
                    .text_attempts
                    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
                        v.checked_sub(text_attempts)
                    })
                    .map_err(|_| {
                        error(
                            "LIMIT_EXCEEDED",
                            "text",
                            "Text preparation budget exhausted",
                        )
                    })?;
            }
            let mut commands =
                crate::creative::commands(document, &i.composition_id, i.operation, resources)?;
            let Some(command) = commands.pop() else {
                let mut summary = previous.map_or_else(
                    || json!({"revision":session.revision(),"compositionId":i.composition_id}),
                    PreparedInvocation::summary,
                );
                summary["operationChanged"] = json!(false);
                summary["layerId"]=json!("");
                extend_identity_summary(&mut summary,&empty_identity_delta());
                summary["operationNoOp"] = json!(true);
                summary["message"] = json!("The requested native state already exists. No asset, command or replacement preview was created; existing review evidence remains current.");
                check_cancel(cancel)?;
                return Ok(Outcome::Inspected(summary));
            };
            batch = commands;
            (p, command)
        }
        "design.review" | "design.reviewRepresentative" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Input {
                composition_id: String,
                frames: Vec<i64>,
                focus: String,
                #[serde(default)]
                ensure_coverage: bool,
                #[serde(default)]
                divisor: Option<u32>,
            }
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct RepresentativeInput {
                composition_id: String,
                focus: String,
                #[serde(default)]
                divisor: Option<u32>,
                #[serde(default = "default_samples")]
                sample_count: usize,
            }
            fn default_samples() -> usize {
                3
            }
            let i: Input = if request.capability == "design.reviewRepresentative" {
                let representative: RepresentativeInput = decode(&request.arguments)?;
                inspect_scope(&representative.composition_id)?;
                let count = crate::evaluate::frame_count(composition(
                    document,
                    &representative.composition_id,
                )?)?;
                Input {
                    composition_id: representative.composition_id,
                    focus: representative.focus,
                    frames: crate::vision_review::representative_frames(
                        count,
                        representative.sample_count,
                    )?,
                    ensure_coverage: true,
                    divisor: representative.divisor,
                }
            } else {
                decode(&request.arguments)?
            };

            inspect_scope(&i.composition_id)?;
            if request.arguments.get("divisor").is_some_and(Value::is_null) {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "divisor",
                    "Use an integer preview divisor",
                ));
            }
            let canvas = composition(document, &i.composition_id)?;
            let divisor = i.divisor.unwrap_or_else(|| {
                [1u32, 2, 4, 8, 16]
                    .into_iter()
                    .find(|d| canvas.width.div_ceil(*d) <= 640 && canvas.height.div_ceil(*d) <= 640)
                    .unwrap_or(16)
            });
            if !(2..=6).contains(&i.frames.len())
                || i.focus.trim().is_empty()
                || i.focus.len() > 2048
            {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "review",
                    "Use 2..6 frames and a nonempty focus <=2048 bytes",
                ));
            }
            let prepared = previous.ok_or_else(|| {
                error(
                    "NO_TRANSACTION",
                    "review",
                    "Prepare a creative scratch composition first",
                )
            })?;
            let requested_frames = if i.ensure_coverage {
                crate::vision_review::ensure_coverage(
                    &i.frames,
                    crate::evaluate::frame_count(canvas)?,
                )?
            } else {
                i.frames
            };
            let diagnostics =
                crate::creative::diagnostics(document, &i.composition_id, &requested_frames, 0.)?;
            let mut native_issues=diagnostics["issues"].as_array().unwrap().clone();
            if cfg!(debug_assertions) && option_env!("AFS_PRIVATE_GEMMA_VERIFIED_HATS")==Some("1") {
                if let Some(issue)=crate::creative::background_review::expected_repair(document,canvas) {
                    native_issues.push(issue);
                }
            }
            if !diagnostics["issues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["severity"] == "error")
            {
                prepared.diagnosed.store(true, Ordering::Release);
            }
            let frames = requested_frames
                .iter()
                .map(|frame| {
                    Ok((
                        *frame,
                        prepared.preview(
                            session,
                            grant,
                            &i.composition_id,
                            *frame,
                            divisor,
                            cancel,
                        )?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            return Ok(Outcome::Review(crate::vision_review::Request {
                preview: prepared.id,
                grant: prepared.grant,
                origin: (session.session_id(), session.revision()),
                cases: vec![],
                reference: None,
                general: Some(crate::vision_review::GeneralCase {
                    composition: i.composition_id,
                    frames,
                    focus: i.focus,
                    native_issues,
                    visual_development:None,
                }),
            }));
        }
        "design.diagnostics" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Input {
                composition_id: String,
                frames: Vec<i64>,
                #[serde(default)]
                safe_margin: f64,
                #[serde(default)]
                checks: Vec<crate::creative::LayoutCheck>,
            }
            let i: Input = decode(&request.arguments)?;
            inspect_scope(&i.composition_id)?;
            let mut value = crate::creative::diagnostics(
                document,
                &i.composition_id,
                &i.frames,
                i.safe_margin,
            )?;
            crate::creative::layout_diagnostics(&mut value, &i.checks)?;
            value["sessionId"] = json!(session.session_id());
            value["revision"] = json!(session.revision());
            value["previewId"] = json!(previous.map(|p| p.id));
            if let Some(p) = previous {
                if !value["issues"]
                    .as_array()
                    .is_some_and(|issues| issues.iter().any(|i| i["severity"] == "error"))
                {
                    p.diagnosed.store(true, Ordering::Release);
                }
            }

            return Ok(Outcome::Inspected(value));
        }
        "text.bounds" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Input {
                composition_id: String,
                layer_id: String,
                frame: i64,
            }
            let i: Input = decode(&request.arguments)?;
            inspect_scope(&i.composition_id)?;
            let mut result =
                crate::production::text_bounds(document, &i.composition_id, &i.layer_id, i.frame)?;
            result["sessionId"] = json!(session.session_id());
            result["revision"] = json!(session.revision());
            if let Some(p) = previous {
                result["previewId"] = json!(p.id);
            }
            return Ok(Outcome::Inspected(result));
        }
        "production.review" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Empty {}
            let _: Empty = decode(&request.arguments)?;
            let p = previous.ok_or_else(|| denied("Prepare a production batch first"))?;
            if p.reviewed_once {
                let issues = p.native_mask_issues()?;
                if !issues.is_empty() {
                    return Err(error("NATIVE_CORRECTION_REQUIRED","review",&format!("Resolve the remaining native mask findings before another vision pass: {}",serde_json::to_string(&issues).unwrap())));
                }
            }
            return Ok(Outcome::Review(p.review_request(session, grant, cancel)?));
        }
        "production.correctMasks" => {
            let i: CompositionInput = decode(&request.arguments)?;
            let p =
                previous.ok_or_else(|| denied("Correction needs an exact production journal"))?;
            if grant.require_vision && !p.reviewed_once {
                return Err(error(
                    "VISUAL_REVIEW_REQUIRED",
                    "correction",
                    "Review actual scratch frames before proposing corrections",
                ));
            }
            let (binding, ids) = p.production()?;
            if !ids.contains(&i.composition_id) {
                return Err(denied("Correction is scoped to created variations"));
            }
            if p.permissions
                .iter()
                .filter(|v| matches!(v, Permission::ProductionCorrection { .. }))
                .count()
                >= 6
            {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "correction",
                    "At most six correction commands",
                ));
            }
            (
                Permission::ProductionCorrection {
                    template: binding.composition_id.clone(),
                    composition: i.composition_id.clone(),
                },
                Command::RepairLowerThirdMasks {
                    binding: binding.clone(),
                    composition: i.composition_id,
                },
            )
        }
        "production.lowerThird" => {
            let input: crate::production::Request = decode(&request.arguments)?;
            let count = crate::production::variation_count(&input)?;
            let template = input.binding.composition_id.clone();
            let permission = Permission::Production {
                template: template.clone(),
                compositions: vec![],
                variations: vec![],
                binding: input.binding.clone(),
            };
            permission_check(&permission)?;
            if previous.is_some_and(|p| {
                p.permissions
                    .iter()
                    .any(|v| matches!(v, Permission::Production { .. }))
            }) {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "production",
                    "One bounded production batch per journal",
                ));
            }
            if previous.is_some_and(|p| p.edit().commands.len() + 4 * count > grant.journal_limit())
            {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "journal",
                    "Production requires four available command slots per variation",
                ));
            }
            grant
                .text_attempts
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
                    v.checked_sub(2 * count)
                })
                .map_err(|_| {
                    error(
                        "LIMIT_EXCEEDED",
                        "text",
                        "Two text preparations required per variation",
                    )
                })?;
            let root = grant
                .production
                .get(&template)
                .ok_or_else(|| denied("Production root missing"))?;
            let (mut commands, compositions) = crate::production::prepare(document, &input, root)?;
            let last = commands
                .pop()
                .ok_or_else(|| error("INVALID_VALUE", "production", "Empty production plan"))?;
            batch = commands;
            (
                Permission::Production {
                    template,
                    compositions,
                    variations: input.variations.clone(),
                    binding: input.binding.clone(),
                },
                last,
            )
        }
        "composition.duplicate" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Input {
                composition_id: String,
                id: String,
                name: String,
            }
            let i: Input = decode(&request.arguments)?;
            inspect_scope(&i.composition_id)?;
            let p = Permission::Create(i.id.clone());
            permission_check(&p)?;
            name(&i.name)?;
            (
                p,
                Command::DuplicateComposition {
                    source: i.composition_id,
                    id: i.id,
                    name: i.name,
                },
            )
        }
        "composition.inspect" => {
            let i: InspectCompositionInput = decode(&request.arguments)?;
            inspect_scope(&i.composition_id)?;
            let c = composition(document, &i.composition_id)?;
            if request
                .arguments
                .get("targetLayerId")
                .is_some_and(Value::is_null)
            {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "targetLayerId",
                    "Use a native layer ID string, or omit the field",
                ));
            }
            if i.target_layer_id
                .as_ref()
                .is_some_and(|id| id.is_empty() || id.len() > 128)
            {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "targetLayerId",
                    "Use a native layer ID of1..128 bytes",
                ));
            }
            let lo=i.layer_context_offset.unwrap_or(0);let ll=i.layer_context_limit.unwrap_or(16);
            let wo=i.workflow_context_offset.unwrap_or(0);let wl=i.workflow_context_limit.unwrap_or(32);
            if (i.layer_context_offset.is_some()||i.layer_context_limit.is_some())&&!i.include_layer_context
                ||lo>c.layers.len()||!(1..=16).contains(&ll){
                return Err(error("INVALID_ARGUMENTS","layerContextOffset","Request includeLayerContext:true, offset within native inventory, and limit 1..16"));
            }
            if (i.workflow_context_offset.is_some()||i.workflow_context_limit.is_some())&&!i.include_workflow_context
                ||!(1..=32).contains(&wl){
                return Err(error("INVALID_ARGUMENTS","workflowContextOffset","Request includeWorkflowContext:true and limit 1..32"));
            }
            let mut value = inspect_composition(document, session, &i.composition_id)?;
            if let Some(vision)=i.vision_candidates.as_ref(){
                if vision.layer_ids.iter().any(|id|id.is_empty()||id.len()>128) {
                    return Err(error("INVALID_ARGUMENTS","visionCandidates.layerIds","Use exact native layer IDs, up to 128 bytes each"));
                }
                // Bounded actual inspected geometry and resolved native lights,
                // not a pixel-ID pass, rendering, or light attribution.
                if c.layers.iter().filter(|l|l.light.is_some()).count()>16 {
                    return Err(error("LIMIT_EXCEEDED","visionCandidates","More than sixteen native lights; use individual scoped layer.inspect instead"));
                }
                let report=crate::capabilities::vision_review::scene_candidates(document,&i.composition_id,vision.frame,vision.rect,&vision.layer_ids,&||cancel.load(Ordering::Acquire))?;
                value["visionCandidates"]=serde_json::to_value(report).map_err(|_|error("INVALID_ARGUMENTS","visionCandidates","Unable to encode bounded native candidates"))?;
                if serde_json::to_vec(&value["visionCandidates"]).map_err(|_|error("INVALID_ARGUMENTS","visionCandidates","Unable to measure native candidates"))?.len()>24*1024 {
                    return Err(error("LIMIT_EXCEEDED","visionCandidates","Native candidate response exceeds its limit; select fewer layers"));
                }
            }
            if i.state_only || i.target_layer_id.is_some() {
                let mut state = execution_state::inspect(document, c, i.target_layer_id.as_deref());
                // Only resources already granted to this composition can supply a
                // copy-exact native style for provisional fill correction.
                if let Some(resources)=grant.authoring.get(&c.id).or(grant.new_authoring.as_ref()) {
                    if let Some(rows)=state["editableLayers"].as_array_mut() {for row in rows {
                        let Some(layer)=c.layers.iter().find(|l|row["id"]==l.id) else {continue;};
                        let Some(text)=layer.source.as_ref().and_then(|id|crate::text::source(document,id)) else {continue;};
                        if text.content.len()>2048 {continue;}
                        let Some((font_id,_))=resources.fonts.iter().find(|(_,path)|path.as_path()==Path::new(&text.font)) else{continue;};
                        row["textSource"]["provisionalFillStyle"]=json!(crate::creative::TextStyle{content:text.content,font_id:font_id.clone(),size:text.size,tracking:text.spacing,leading:text.leading,color:text.color,alignment:text.alignment,weight:text.weight,font_style:text.font_style,stroke_width:text.stroke_width,stroke:text.stroke});
                    }}
                }
                state["sessionId"] = json!(session.session_id());
                state["revision"] = json!(session.revision());
                state["previewId"] = json!(previous.map(|p| p.id));
                value["nativeExecutionState"] = state;
            }
            if i.state_only {
                value["layers"] = json!([]);
                value["layerOrder"] = json!(c.layer_order.iter().take(32).collect::<Vec<_>>());
                value["omittedLayerCount"] = json!(c.layers.len());
                value["omittedOrderCount"] = json!(c.layer_order.len().saturating_sub(32));
            }
            if i.include_workflow_context {
                let readable=|source:&str|if document.compositions.iter().any(|c|c.id==source){inspect_scope(source).is_ok()}else{grant.asset_sources.contains(source)||document.compositions.iter().any(|c|inspect_scope(&c.id).is_ok()&&c.layers.iter().any(|l|l.source.as_deref()==Some(source)))};
                let scoped=grant.authoring.get(&i.composition_id).map(|r|r.scope_document(document,&i.composition_id,&readable)).transpose()?.flatten();
                let (workflows,page)=crate::creative::workflow::inspect_page(scoped.as_ref().unwrap_or(document),&i.composition_id,&readable,wo,wl)?;
                value["nativeWorkflows"]=workflows;value["workflowContextPage"]=page;
            }
            if i.include_render_settings {value["renderSettings"]=crate::creative::scene_controls::render_inspection(&c.render_engine);value["renderSettings"]["editOperation"]=json!("renderSettings");value["renderSettings"]["schemaDiscovery"]=json!("creative.operations kinds:[renderSettings]");}
            if i.include_layer_context {
                value["layerContext"] =
                    creative_layer_context(document, composition(document, &i.composition_id)?,lo,ll);
            }
            if let Some(previous) = previous {
                value["previewId"] = json!(previous.id);
            }
            return Ok(Outcome::Inspected(value));
        }
        "layer.inspect" => {
            let i: LayerInput = decode(&request.arguments)?;
            inspect_scope(&i.composition_id)?;
            let mut value = inspect_layer(document, session, &i.composition_id, &i.layer_id)?;
            if let Some(previous) = previous {
                value["previewId"] = json!(previous.id);
            }
            return Ok(Outcome::Inspected(value));
        }
        "layer.rename" => {
            let i: RenameInput = decode(&request.arguments)?;
            name(&i.name)?;
            let p = Permission::Rename(i.composition_id.clone(), i.layer_id.clone());
            permission_check(&p)?;
            (
                p,
                Command::RenameLayer {
                    composition: i.composition_id,
                    layer: i.layer_id,
                    name: i.name,
                },
            )
        }
        "composition.update" => {
            let i: UpdateInput = decode(&request.arguments)?;
            let p = Permission::Composition(i.composition_id.clone());
            permission_check(&p)?;
            if request.arguments["patch"]
                .as_object()
                .is_some_and(|v| v.values().any(Value::is_null))
            {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "patch",
                    "Omit unchanged fields instead of null",
                ));
            }
            if let Some(v) = &i.patch.name {
                name(v)?;
            }
            (
                p,
                Command::UpdateComposition {
                    composition: i.composition_id,
                    patch: i.patch,
                },
            )
        }
        "composition.create" => {
            let i: CreateInput = decode(&request.arguments)?;
            let p = Permission::Create(i.id.clone());
            permission_check(&p)?;
            name(&i.name)?;
            (
                p,
                Command::CreateComposition {
                    id: i.id,
                    name: i.name,
                    width: i.width,
                    height: i.height,
                    fps: i.fps,
                    duration: i.duration,
                },
            )
        }
        "geometry.layerShape" => {
            let i: ShapeInput = decode(&request.arguments)?;
            if request.arguments.get("shape").is_none() {
                return Err(error(
                    "INVALID_ARGUMENTS",
                    "shape",
                    "Shape is required; null removes it",
                ));
            }
            let p = Permission::Geometry(i.composition_id.clone(), i.layer_id.clone());
            permission_check(&p)?;
            (
                p,
                Command::SetLayerShape {
                    composition: i.composition_id,
                    layer: i.layer_id,
                    shape: i.shape,
                },
            )
        }
        "geometry.maskShape" => {
            let i: MaskInput = decode(&request.arguments)?;
            let p = Permission::Geometry(i.composition_id.clone(), i.layer_id.clone());
            permission_check(&p)?;
            (
                p,
                Command::SetMaskShape {
                    composition: i.composition_id,
                    layer: i.layer_id,
                    mask: i.mask_id,
                    shape: i.shape,
                },
            )
        }
        "text.content" => {
            let i: TextInput = decode(&request.arguments)?;
            let p = Permission::Text(i.composition_id.clone(), i.layer_id.clone());
            permission_check(&p)?;
            grant
                .text_attempts
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |remaining| {
                    remaining.checked_sub(1)
                })
                .map_err(|_| {
                    error(
                        "LIMIT_EXCEEDED",
                        "text",
                        "At most eight text preparations per host grant",
                    )
                })?;
            let root = &grant.text[&(i.composition_id.clone(), i.layer_id.clone())];
            (
                p,
                Command::SetTextContent {
                    value: crate::text::prepare_content(
                        document,
                        &i.composition_id,
                        &i.layer_id,
                        &i.content,
                        root,
                    )?,
                },
            )
        }
        _ => {
            return Err(error(
                "UNKNOWN_CAPABILITY",
                "capability",
                "Capability is not enabled for native dispatch",
            ))
        }
    };
    let mut commands = previous
        .map(|p| p.edit().commands.clone())
        .unwrap_or_default();
    commands.extend(batch);
    commands.push(command);
    if commands.len() > grant.journal_limit() {
        return Err(error(
            "LIMIT_EXCEEDED",
            "journal",
            &format!("At most {} host-admitted commands", grant.journal_limit()),
        ));
    }
    let mut permissions = previous.map(|p| p.permissions.clone()).unwrap_or_default();
    permissions.push(permission);
    let edit = super::prepare(session, request.expected_revision, &commands)?;
    let operation_changed = edit.scratch_document() != document;
    let identity_delta=operation_identity_delta(document,edit.scratch_document(),permissions.last().unwrap().target().0);
    grant.check_preservation(edit.scratch_document())?;
    check_cancel(cancel)?;
    Ok(Outcome::Prepared(PreparedInvocation {
        delivered:Default::default(),
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        grant: grant.id,
        permissions,
        edit: Some(edit),
        operation_changed,
        identity_delta,
        script_receipt: None,
        script_used: previous.is_some_and(|p|p.script_used),
        alive: Arc::new(AtomicBool::new(true)),
        review: None,
        vision_required: grant.require_vision,
        reviewed_once: previous.is_some_and(|p| p.reviewed_once),
        rendered: Arc::new(AtomicUsize::new(0)),
        diagnosed: Arc::new(AtomicBool::new(false)),
    }))
}
/// The only structural addition admitted to quick commit: create exactly one
/// native Point Light, then change only that new light's validated pose/color/
/// intensity/falloff/shadow switch. Compare the entire final native document
/// after removing this one layer, so no existing artwork, animation, stack,
/// graph, material, source, composition or render settings can change.
fn quick_single_new_point_light(before:&Document,after:&Document,commands:&[Command])->bool{
    let comp=before.composition();let cid=&comp.id;
    if !(1..=4).contains(&commands.len())||!matches!(commands.first(),Some(Command::InComposition{composition,command}) if composition==cid&&matches!(command.as_ref(),Command::AddSceneLight{kind:crate::scene_lights::Kind::Point})){return false}
    let Some(target_comp)=after.compositions.iter().find(|c|&c.id==cid)else{return false};
    if target_comp.layers.len()!=comp.layers.len()+1{return false}
    let mut created=target_comp.layers.iter().filter(|l|!comp.layers.iter().any(|old|old.id==l.id));
    let Some(light)=created.next()else{return false};if created.next().is_some(){return false}
    let id=&light.id;let Some(source)=light.light.as_ref()else{return false};
    if light.kind!="light"||!light.scene_3d||light.object_transform.is_none()||light.camera.is_some()||light.source.is_some()||light.material.is_some()||light.matte.is_some()||light.extrusion.is_some()||light.guide_layer||light.solo||!light.tracks.is_empty()||!light.animation_nodes.is_empty()||!light.expressions.is_empty()||!light.modifiers.is_empty()||!light.effects.is_empty()||!light.masks.is_empty()||source.kind!=crate::scene_lights::Kind::Point{return false}
    let simple_settings=|value:&crate::scene_lights::Source|{
        let mut expected=crate::scene_lights::Source{kind:crate::scene_lights::Kind::Point,..Default::default()};
        expected.intensity=value.intensity;expected.color=value.color;expected.distance=value.distance;expected.shadows=value.shadows;
        &expected==value
    };
    if !simple_settings(source){return false}
    for command in commands.iter().skip(1){
        let Command::InComposition{composition,command}=command else{return false};if composition!=cid{return false}
        match command.as_ref(){
            Command::Transform3d{layer,..} if layer==id=>{},
            Command::LightSettings{layer,value} if layer==id&&simple_settings(value)=>{},
            _=>return false,
        }
    }
    // Native light creation may enroll the recognized feature markers needed
    // for its native Null→3D→Point route. No removal or unrelated new marker.
    let allowed=["null-items.v1","project-items.v1","transform-2d.v1","spatial-coordinates.v1","separate-dimensions.v1","animated-3d.v1","scene-3d.v1","object-transform-3d.v1","scene-lights.v1"];
    if before.required_features.iter().any(|f|!after.required_features.contains(f))||after.required_features.iter().any(|f|!before.required_features.contains(f)&&!allowed.contains(&f.as_str())){return false}
    let mut stripped=after.clone();let target=stripped.compositions.iter_mut().find(|c|&c.id==cid).unwrap();
    if target.layer_order.iter().filter(|v|*v==id).count()!=1{return false}
    target.layers.retain(|l|&l.id!=id);target.layer_order.retain(|v|v!=id);stripped.required_features=before.required_features.clone();
    &stripped==before
}
/// Host-only exact proposal approval; never exposed as an invocable model tool.
pub fn commit(
    session: &mut Session,
    grant: &Grant,
    mut prepared: PreparedInvocation,
    label: &str,
    cancel: &AtomicBool,
) -> Result<u64> {
    prepared.check(session, grant, cancel)?;
    prepared.check_visual_approval(grant)?;
    // Taking the private edit consumes this approval exactly once. Drop revokes
    // all render handles even when validation or revision checking fails.
    let edit = prepared.edit.take().unwrap();
    super::commit_named(session, edit, label)
}
/// Explicit scoped native quick commit. No visual evidence is manufactured;
/// the same private immutable journal, validation, permission and Undo path is
/// used. A second check catches stale/cancelled/changed authority before apply.
pub(crate) fn commit_quick(session:&mut Session,grant:&Grant,mut prepared:PreparedInvocation,label:&str,cancel:&AtomicBool)->Result<u64>{
    prepared.check_quick_approval(session,grant,cancel)?;
    let edit=prepared.edit.take().unwrap();super::commit_named(session,edit,label)
}
/// Host-only reconstruction of an eligible resource-free project into a new
/// disposable editable Session. The original session is never edited or saved.
pub fn reconstruct_construction_draft(session:&Session,grant:&Grant,snapshot_id:&str)->Result<Session>{
    grant.require_project_read(session)?;
    if !grant.tool_allowed("project.constructionSnapshot") {return Err(denied("Construction snapshot excluded by agent package"));}
    let slot=grant.construction_snapshot.lock().map_err(|_|error("SNAPSHOT_CONFLICT","constructionSnapshot","Snapshot storage unavailable"))?;
    slot.as_ref().ok_or_else(||error("SNAPSHOT_CONFLICT","constructionSnapshot","Capture a fresh snapshot first"))?.reconstruct(session,snapshot_id)
}
pub fn discover(session: &Session, grant: &Grant) -> Result<Value> {
    grant.check(session)?;
    let mut value = contract();
    value["limits"]["journalCommands"] = json!(grant.journal_limit());
    for capability in value["capabilities"].as_array_mut().unwrap() {
        if capability["limits"].is_object() {
            capability["limits"]["journalCommands"] = json!(grant.journal_limit());
        }
    }

    value["capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|e| match e["id"].as_str() {
            Some(
                "composition.inspect" | "layer.inspect" | "text.bounds" | "design.diagnostics",
            ) => !grant.compositions.is_empty(),
            Some("project.constructionSnapshot"|"project.folderTree") => grant.project_readable(session.document(), &[], &[]),
            Some("project.organizeFolders") => grant.project_folder_organization && grant.project_readable(session.document(), &[], &[]),
            Some("project.inspect" | "asset.inspect") => {
                !grant.compositions.is_empty() || !grant.asset_sources.is_empty() || grant.create
            }
            Some("design.library" | "effects.inspect") => {
                !grant.compositions.is_empty() || grant.create
            }
            Some("design.referenceImage") => grant
                .authoring
                .values()
                .chain(grant.new_authoring.iter())
                .any(|r| !r.references.is_empty()),
            Some("fonts.inspect" | "creative.operations") => {
                !grant.authoring.is_empty() || grant.new_authoring.is_some()
            }
            Some("design.review" | "design.reviewRepresentative") => {
                !grant.authoring.is_empty() || grant.new_authoring.is_some()
            }
            Some("creative.edit") => !grant.authoring.is_empty() || grant.new_authoring.is_some(),
            Some("creative.python") => grant.creative_python && creative_python::available() && grant.tool_allowed("creative.edit"),
            Some("layer.rename") => !grant.rename_layers.is_empty(),
            Some("composition.update") => {
                !grant.composition_edits.is_empty()
                    || !grant.authoring.is_empty()
                    || grant.new_authoring.is_some()
            }
            Some("composition.create") => grant.create,
            Some("geometry.layerShape" | "geometry.maskShape") => !grant.geometry.is_empty(),
            Some("production.lowerThird" | "production.review" | "production.correctMasks") => {
                grant.create
                    && !grant.production.is_empty()
                    && grant.text_attempts.load(Ordering::Acquire) >= 2
            }
            Some("composition.duplicate") => grant.create && !grant.compositions.is_empty(),
            Some("text.content") => {
                !grant.text.is_empty() && grant.text_attempts.load(Ordering::Acquire) > 0
            }
            _ => false,
        });
    value["capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|tool| grant.tool_allowed(tool["id"].as_str().unwrap_or("")));
    // Discovery is bound to this live revision. Narrow resource references to
    // actual granted template objects; invocation still validates independently.
    if let Some(tool) = value["capabilities"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|tool| tool["id"] == "production.lowerThird")
    {
        let base = tool["parameters"]["properties"]["binding"].clone();
        let mut choices = vec![];
        for id in grant.production.keys() {
            let c = composition(session.document(), id)?;
            let texts: Vec<_> = c
                .layers
                .iter()
                .filter(|l| {
                    l.source
                        .as_ref()
                        .is_some_and(|id| crate::text::source(session.document(), id).is_some())
                })
                .map(|l| l.id.clone())
                .collect();
            let backgrounds: Vec<_> = c
                .layers
                .iter()
                .filter(|l| l.kind == "solid" && !texts.contains(&l.id))
                .map(|l| l.id.clone())
                .collect();
            if texts.len() < 2 || backgrounds.is_empty() {
                continue;
            }
            let masks: Vec<_> = c.layers.iter().flat_map(|owner| owner.masks.iter()
                .filter(|mask| mask.enabled).filter_map(move |mask| mask.id.as_ref().map(|id|
                    json!({"type":"object","additionalProperties":false,"required":["layerId","maskId"],
                        "properties":{"layerId":{"const":owner.id},"maskId":{"const":id}}}))))
                .collect();
            if masks.len() > 8 {
                continue;
            }
            let mut binding = base.clone();
            let properties = &mut binding["properties"];
            properties["compositionId"] = json!({"const":id});
            properties["nameLayerId"] = json!({"type":"string","enum":texts});
            properties["titleLayerId"] = properties["nameLayerId"].clone();
            properties["backgroundLayerId"] = json!({"type":"string","enum":backgrounds});
            properties["masks"]["minItems"] = json!(masks.len());
            properties["masks"]["maxItems"] = json!(masks.len());
            properties["masks"]["uniqueItems"] = json!(true);
            // All enabled mask dependencies are mandatory, not model choices.
            // A canonical closed reference set also prevents decoders that do
            // not implement uniqueItems from emitting the same owner twice.
            properties["masks"]["const"]=json!(masks.iter().map(|schema|json!({"layerId":schema["properties"]["layerId"]["const"],"maskId":schema["properties"]["maskId"]["const"]})).collect::<Vec<_>>());
            if !masks.is_empty() {
                properties["masks"]["items"] = json!({"oneOf":masks});
            }
            choices.push(binding);
        }
        if !choices.is_empty() {
            tool["parameters"]["properties"]["binding"] = json!({"oneOf":choices});
        }
        tool["resourceScope"] = json!({"sessionId":session.session_id(),"revision":session.revision(),
            "meaning":"Actual objects in granted templates; roles remain model-selected; native validation is authoritative"});
    }
    Ok(value)
}
pub fn contract() -> Value {
    schemas::contract()
}

#[cfg(test)]
mod journal_permissions {
    use super::*;
    #[test]
    fn commit_rechecks_earlier_permissions_not_only_the_last_step() {
        let mut s = Session::new(crate::editor::blank()).unwrap();
        let c = s.document().composition().id.clone();
        let l = s.document().composition().layers[0].id.clone();
        let before = s.snapshot().document;
        let mut g = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
        g.allow_layer_rename(&s, &c, &l).unwrap();
        g.allow_composition_update(&s, &c).unwrap();
        let first = Invocation {
            version: 1,
            session_id: s.session_id(),
            expected_revision: 0,
            capability: "layer.rename".into(),
            arguments: json!({"compositionId":c,"layerId":l,"name":"Proposed"}),
        };
        let p = match invoke(&s, &g, &first, &AtomicBool::new(false)).unwrap() {
            Outcome::Prepared(p) => p,
            _ => panic!("Expected edit"),
        };
        let second = Invocation {
            version: 1,
            session_id: s.session_id(),
            expected_revision: 0,
            capability: "composition.update".into(),
            arguments: json!({"compositionId":c,"patch":{"name":"Updated"}}),
        };
        let p = match extend(&s, &g, &p, &second, &AtomicBool::new(false)).unwrap() {
            Outcome::Prepared(p) => p,
            _ => panic!("Expected journal"),
        };
        g.rename_layers.clear();
        assert_eq!(
            commit(&mut s, &g, p, "Task", &AtomicBool::new(false))
                .unwrap_err()
                .code,
            "PERMISSION_DENIED"
        );
        assert_eq!(s.snapshot().document, before);
    }
}

#[cfg(test)]
mod vision_approval_tests {
    use super::*;
    #[test]
    fn latest_review_is_required_and_cannot_be_replayed_after_a_scratch_edit() {
        let s = Session::new(crate::editor::blank()).unwrap();
        let c = s.document().composition();
        let source = c.id.clone();
        let layer = c.layers[0].id.clone();
        let mut g = Grant::read_only(&s, std::slice::from_ref(&source)).unwrap();
        g.allow_composition_create(&s).unwrap();
        g.allow_lower_third(&s, &source, &std::env::temp_dir().canonicalize().unwrap())
            .unwrap();
        g.require_visual_review();
        let command = Command::DuplicateComposition {
            source: source.clone(),
            id: "review-copy".into(),
            name: "Copy".into(),
        };
        let binding = crate::production::Binding {
            composition_id: source.clone(),
            name_layer_id: layer.clone(),
            title_layer_id: layer.clone(),
            background_layer_id: layer,
            masks: vec![],
            frame: 0,
        };
        let mut pending = PreparedInvocation {
            delivered:Default::default(),
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            grant: g.id,
            permissions: vec![Permission::Production {
                template: source,
                compositions: vec!["review-copy".into()],
                variations: vec![],
                binding,
            }],
            edit: Some(crate::capabilities::prepare(&s, s.revision(), &[command]).unwrap()),
            operation_changed: true,
            identity_delta:empty_identity_delta(),
            script_receipt: None,
            script_used: false,
            alive: Arc::new(AtomicBool::new(true)),
            review: None,
            vision_required: true,
            reviewed_once: false,
            rendered: Arc::new(AtomicUsize::new(0)),
            diagnosed: Arc::new(AtomicBool::new(false)),
        };
        assert_eq!(
            pending.check_visual_approval(&g).unwrap_err().code,
            "VISUAL_REVIEW_REQUIRED"
        );
        let request = pending
            .review_request(&s, &g, &AtomicBool::new(false))
            .unwrap();
        assert!(request
            .complete(
                &json!({"visualReview":[],"frameEvidence":[],"receipt":{"profile":"llava:latest"}})
            )
            .is_err());
        let value = json!({"visualReview":[{"compositionId":"review-copy","finding":"uncertain","evidence":"Advisory test critique"}],"frameEvidence":[{"compositionId":"review-copy","pngSha256":vec!["a".repeat(64);4]}],"receipt":{"profile":"llava:latest"}});
        let evidence = request.complete(&value).unwrap();
        pending
            .accept_review(&s, &g, evidence, &AtomicBool::new(false))
            .unwrap();
        assert!(pending.visual_review_ready());
        assert!(pending.check_visual_approval(&g).is_ok());
        let invocation = Invocation {
            version: 1,
            session_id: s.session_id(),
            expected_revision: s.revision(),
            capability: "composition.update".into(),
            arguments: json!({"compositionId":"review-copy","patch":{"name":"Changed scratch"}}),
        };
        let Outcome::Prepared(mut newer) =
            extend(&s, &g, &pending, &invocation, &AtomicBool::new(false)).unwrap()
        else {
            panic!()
        };
        assert!(!newer.visual_review_ready());
        assert_eq!(
            newer.check_visual_approval(&g).unwrap_err().code,
            "VISUAL_REVIEW_REQUIRED"
        );
        assert!(newer
            .accept_review(
                &s,
                &g,
                request.complete(&value).unwrap(),
                &AtomicBool::new(false)
            )
            .is_err());
        assert!(s.history().actions.is_empty());
    }
}

/// Authoritative native operation metadata for scoped clients and internal context narrowing.
pub fn creative_operations(kinds: &[String]) -> Result<Value> {
    creative_schemas::operations(kinds)
}
/// Read-only context retention for direct creative runs. Always retain the
/// newly requested valid kinds; earlier kinds may remain if the combined
/// exact registry schema fits a compact bounded size. No grants change.
pub fn retain_creative_operation_kinds(previous:&[String],selected:&[String])->Result<Vec<String>> {
    const MAX_RETAINED_KINDS:usize=12;
    const MAX_RETAINED_SCHEMA_BYTES:usize=14*1024;
    let current=creative_operations(selected)?;
    let mut kept:Vec<String>=current["selectedKinds"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    if kept.is_empty(){return Ok(kept);}
    if kept.len()>MAX_RETAINED_KINDS || serde_json::to_vec(&current["operationSchema"]).map_err(|_|error("INVALID_SCHEMA","creative.operations","Could not measure native schema"))?.len()>MAX_RETAINED_SCHEMA_BYTES {
        return Ok(kept);
    }
    for prior in previous.iter() {
        if kept.contains(prior)||kept.len()>=MAX_RETAINED_KINDS{continue;}
        let mut trial=kept.clone();trial.push(prior.clone());
        let projected=creative_operations(&trial)?;
        if serde_json::to_vec(&projected["operationSchema"]).map_err(|_|error("INVALID_SCHEMA","creative.operations","Could not measure native schema"))?.len()<=MAX_RETAINED_SCHEMA_BYTES {kept=trial;}
    }
    Ok(kept)
}


#[cfg(test)]
mod scoped_command_budget_tests {
    use super::*;
    #[test]
    fn only_trusted_new_composition_scopes_can_admit_bounded_larger_journals() {
        let session = Session::new(crate::editor::blank()).unwrap();
        let comp = session.document().composition().id.clone();
        let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
        assert_eq!(grant.command_limit, 64);
        assert!(grant.allow_scoped_command_budget(&session, 80).is_err());
        let resources = crate::creative::Resources::new(
            &std::env::temp_dir().canonicalize().unwrap(),
            Default::default(),
        )
        .unwrap();
        grant
            .allow_creative(&session, &[], resources.clone(), true)
            .unwrap();
        grant.allow_scoped_command_budget(&session, 80).unwrap();
        assert_eq!(
            discover(&session, &grant).unwrap()["limits"]["journalCommands"],
            80
        );
        assert!(grant.allow_scoped_command_budget(&session, 129).is_err());
        assert!(grant.allow_scoped_command_budget(&session, 0).is_err());
        grant
            .allow_creative(&session, std::slice::from_ref(&comp), resources, false)
            .unwrap();
        assert!(grant.allow_scoped_command_budget(&session, 100).is_err());
        assert_eq!(grant.journal_limit(), 64);
    }
}
