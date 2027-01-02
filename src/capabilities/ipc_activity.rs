//! Session-local artist-facing external request lifecycle. No model text,
//! invocation arguments, IDs, tokens, project paths, or raw errors are stored.
use super::Request;
use std::{collections::VecDeque,sync::{Arc,Mutex},time::{Duration,Instant}};
const MAX_EVENTS:usize=32;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ActivityStatus{Queued,Working,Completed,Failed,Cancelled}
impl ActivityStatus{
    pub fn active(self)->bool{matches!(self,Self::Queued|Self::Working)}
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct ActivityEvent{
    pub id:u64,
    pub label:&'static str,
    pub status:ActivityStatus,
    /// Actual elapsed time since authenticated arrival; terminal rows freeze.
    pub elapsed:Duration,
    /// Age since authenticated arrival; grows for retained terminal rows too.
    pub age:Duration,
    pub outcome:Option<&'static str>,
}
struct Entry{
    id:u64,label:&'static str,status:ActivityStatus,arrival:Instant,finished:Option<Instant>,outcome:Option<&'static str>,
}
#[derive(Default)]
struct State{next:u64,closed:bool,entries:VecDeque<Entry>}
#[derive(Default)]
pub(super) struct ActivityLog{state:Mutex<State>,journal:Option<super::diagnostics::Journal>}
#[derive(Clone)]
pub(crate) struct ActivityToken{log:Arc<ActivityLog>,id:u64}
pub(super) struct ActivityGuard{token:ActivityToken,finished:bool}
impl ActivityLog{
    pub(super) fn with_journal(journal:Option<super::diagnostics::Journal>)->Self{Self{state:Mutex::new(State::default()),journal}}
    pub(super) fn record_failure(&self,request:&Request,error:&crate::Error){
        if let Some(journal)=&self.journal{journal.record(request,label(request),error);}
    }
    pub(super) fn begin(self:&Arc<Self>,request:&Request)->Option<ActivityGuard>{
        // Adapter registration/poll/unregister are connection housekeeping, not an artist task.
        if matches!(request,Request::ExternalPrompt{operation:crate::capabilities::external_prompts::ClientAction::Register|crate::capabilities::external_prompts::ClientAction::RegisterWithHistory|crate::capabilities::external_prompts::ClientAction::RegisterWithVision|crate::capabilities::external_prompts::ClientAction::RegisterWithHistoryAndVision|crate::capabilities::external_prompts::ClientAction::Poll|crate::capabilities::external_prompts::ClientAction::Unregister,..}){return None;}
        let mut s=self.state.lock().ok()?;
        if s.closed{return None}
        if s.entries.len()>=MAX_EVENTS{
            // Never evict an active request; the server admits only four
            // workers, so ordinarily the retained oldest terminal row exists.
            let i=s.entries.iter().position(|e|!e.status.active())?;
            s.entries.remove(i);
        }
        s.next=s.next.checked_add(1)?;
        let id=s.next;
        s.entries.push_back(Entry{id,label:label(request),status:ActivityStatus::Queued,arrival:Instant::now(),finished:None,outcome:None});
        Some(ActivityGuard{token:ActivityToken{log:Arc::clone(self),id},finished:false})
    }
    pub(super) fn snapshot(&self)->Vec<ActivityEvent>{
        let Ok(s)=self.state.lock()else{return vec![]};
        if s.closed{return vec![]}
        let now=Instant::now();
        s.entries.iter().rev().map(|e|ActivityEvent{id:e.id,label:e.label,status:e.status,
            elapsed:e.finished.unwrap_or(now).saturating_duration_since(e.arrival),
            age:now.saturating_duration_since(e.arrival),outcome:e.outcome}).collect()
    }
    pub(super) fn close(&self){
        if let Ok(mut s)=self.state.lock(){s.closed=true;s.entries.clear();}
    }
}
impl ActivityToken{
    /// Owner thread actually dequeued the authenticated request. Validation
    /// sub-requests and render work share this same event, not duplicates.
    pub(crate) fn working(&self){
        if let Ok(mut s)=self.log.state.lock(){
            if s.closed{return}
            if let Some(e)=s.entries.iter_mut().find(|v|v.id==self.id){if e.status==ActivityStatus::Queued{e.status=ActivityStatus::Working;}}
        }
    }
    fn finish(&self,status:ActivityStatus,outcome:&'static str){
        debug_assert!(!status.active());
        if let Ok(mut s)=self.log.state.lock(){
            if s.closed{return}
            if let Some(e)=s.entries.iter_mut().find(|v|v.id==self.id){
                if e.status.active(){e.status=status;e.finished=Some(Instant::now());e.outcome=Some(outcome);}
            }
        }
    }
}
impl ActivityGuard{
    pub(super) fn token(&self)->ActivityToken{self.token.clone()}
    pub(super) fn finish(&mut self,status:ActivityStatus,outcome:&'static str){
        self.token.finish(status,outcome);self.finished=true;
    }
}
impl Drop for ActivityGuard{
    fn drop(&mut self){
        // Every authenticated request ends even on early transport/setup
        // errors or panic unwinding; never leave a fictitious busy indicator.
        if !self.finished{self.token.finish(ActivityStatus::Failed,"Connection interrupted");}
    }
}
fn label(request:&Request)->&'static str{
    match request{
        Request::ExternalPrompt{..}=>"Replying to message",
        Request::Discover=>"Checking available tools",
        Request::Context=>"Reading project context",
        Request::Render{..}|Request::RenderArtifact{..}|Request::RenderInteractiveArtifact{..}|Request::RenderInteractive{..}|Request::RenderViewerAuthored{..}|Request::RenderViewerAuthoredArtifact{..}|Request::RenderInspection{..}|Request::RenderFastReview{..}=>"Rendering preview",
        Request::ContactSheet{..}=>"Rendering preview frames",
        Request::Export{..}=>"Rendering export",
        Request::SetFrame{..}=>"Moving playhead",
        Request::Validate{..}=>"Checking proposed changes",
        Request::Commit{..}|Request::CommitQuick{..}|Request::CommitScoped{..}=>"Applying changes",
        Request::ImportAuthorized{..}|Request::ImportGenerated{..}=>"Importing images",
        Request::RegisterGenerated{..}=>"Preparing generated image",
        Request::StartHdri{..}=>"Generating local HDRI",
        Request::HdriJob{..}=>"Checking HDRI generation",
        Request::Save{..}=>"Saving project",
        Request::Undo{redo:true,..}=>"Redoing change",
        Request::Undo{redo:false,..}=>"Undoing change",
        Request::Activate{..}=>"Switching composition",
        Request::Discard=>"Discarding proposed changes",
        Request::Invoke{invocation,..}=>match invocation.capability.as_str(){
            "creative.edit"=>match invocation.arguments.get("operation").and_then(|v|v.get("kind")).and_then(|v|v.as_str()){
                Some("cubeUvPlacement")=>"Editing face texture placement",
                Some("workflowEdit")=>"Updating node graph",
                Some("graphMaterial"|"mappedTextMaterial"|"material"|"surfaceSettings"|"assignExistingMaterial"|"materialInstanceVariation"|"proceduralHeight")=>"Updating materials and textures",
                Some("object3d"|"primitive"|"modelCube"|"profileSolid"|"extrudeShape"|"editStoneModifiers"|"attachStoneGraph"|"editRoundedEdgeRelief"|"editDeformation")=>"Updating 3D geometry",
                Some("layerEffect"|"effects")=>"Updating effects",
                Some("text"|"textStyle"|"textContent"|"textExtrusion"|"textBaselines")=>"Updating text",
                Some("light"|"lightSettings"|"lightLinkGroup")=>"Updating lighting",
                Some("camera"|"cameraDofMethod")=>"Updating camera",
                Some("renderSettings")=>"Updating render settings",
                Some("path"|"editPath"|"shape"|"pathStyle"|"curve3d"|"editCurve3d")=>"Updating shapes and curves",
                Some("track"|"removeTrack"|"stagger"|"timing"|"audioMicrofade")=>"Updating animation and timing",
                Some("remove")=>"Removing layer",
                Some("duplicate"|"instance")=>"Duplicating layer",
                Some("adjustmentLayer")=>"Adding adjustment layer",
                Some("modifiers")=>"Updating modifiers",
                Some("masks"|"trackMatte")=>"Updating masks and mattes",
                Some("batch")=>"Preparing multiple changes",
                Some("nullLayer")=>"Creating Null",
                Some("rigging")=>"Editing 3D rig constraints",
                Some("twoBoneIk"|"removeTwoBoneIk")=>"Editing two-bone rig",
                Some("anchor3d")=>"Moving 3D anchor point",
                Some("transform3d"|"property"|"align"|"distribute"|"parent"|"order"|"blend"|"visibility"|"solo"|"scaleLink"|"reassign")=>"Updating layers",
                _=>"Working on request",
            },
            "composition.create"=>"Creating composition",
            "composition.duplicate"=>"Duplicating composition",
            "composition.update"=>"Updating composition",
            "composition.inspect"|"project.inspect"|"project.constructionSnapshot"=>"Reading composition",
            "layer.inspect"|"asset.inspect"|"geometry.layerShape"|"geometry.maskShape"|"text.bounds"|"text.content"=>"Inspecting artwork",
            "layer.rename"=>"Renaming layer",
            "design.diagnostics"=>"Checking design",
            "design.review"|"design.reviewRepresentative"|"production.review"=>"Reviewing rendered artwork",
            "design.referenceImage"=>"Reading design reference",
            "design.library"|"fonts.inspect"|"effects.inspect"|"creative.operations"=>"Checking available resources",
            "project.folderTree"=>"Reading project folders",
            "project.organizeFolders"=>"Organizing project folders",
            "production.correctMasks"=>"Updating masks",
            "production.lowerThird"=>"Preparing title design",
            "creative.python"=>"Preparing changes",
            _=>"Working on request",
        },
    }
}
pub(super) fn failed(code:&str)->(ActivityStatus,&'static str){
    match code{
        "CANCELLED"=>(ActivityStatus::Cancelled,"Cancelled"),
        "SESSION_CLOSED"=>(ActivityStatus::Cancelled,"Connection ended"),
        "TIMEOUT"=>(ActivityStatus::Failed,"Timed out"),
        "PERMISSION_DENIED"=>(ActivityStatus::Failed,"Permission denied"),
        "QUEUE_FULL"|"BUSY"=>(ActivityStatus::Failed,"Busy — try again"),
        "REVISION_CONFLICT"|"SESSION_CONFLICT"=>(ActivityStatus::Failed,"Project changed"),
        "GPU_EFFECT_UNAVAILABLE"|"MISSING_EFFECT"|"MISSING_EFFECT_PACKAGES"|"EFFECT_UNAVAILABLE"=>(ActivityStatus::Failed,"Couldn't load effect"),
        "RENDER_FAILED"|"GPU_SCENE_ERROR"|"GPU_RESOURCE_BUDGET"=>(ActivityStatus::Failed,"Couldn't render preview"),
        "LIMIT_EXCEEDED"=>(ActivityStatus::Failed,"Request exceeds limit"),
        "INVALID_ARGUMENTS"|"INVALID_REQUEST"|"INVALID_WORKFLOW"|"INVALID_GEOMETRY"|"INVALID_VALUE"=>(ActivityStatus::Failed,"Couldn't apply request"),
        _=>(ActivityStatus::Failed,"Request failed"),
    }
}
pub(super) fn completed(request:&Request,prepared:bool)->&'static str{
    if prepared{return "Preview prepared"}
    match request{
        // Successful commit/discard may be an intentional no-op; don't
        // claim document changes just because a command completed.
        Request::Save{..}=>"Project saved",
        _=>"Done",
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn bounded_lifecycle_no_late_update_after_close(){
        let log=Arc::new(ActivityLog::default());
        let mut first=log.begin(&Request::Context).unwrap();let token=first.token();
        assert_eq!(log.snapshot()[0].status,ActivityStatus::Queued);
        token.working();assert_eq!(log.snapshot()[0].status,ActivityStatus::Working);
        first.finish(ActivityStatus::Completed,"Done");let e=log.snapshot()[0].clone();token.working();assert_eq!(log.snapshot()[0].status,e.status);assert_eq!(log.snapshot()[0].elapsed,e.elapsed);
        let mut pinned=log.begin(&Request::Discover).unwrap();let pinned_id=pinned.token().id;
        for _ in 0..40{let mut event=log.begin(&Request::Context).unwrap();event.finish(ActivityStatus::Completed,"Done");}
        let rows=log.snapshot();assert_eq!(rows.len(),MAX_EVENTS);assert!(rows.iter().any(|r|r.id==pinned_id&&r.status.active()));
        log.close();pinned.finish(ActivityStatus::Cancelled,"Cancelled");assert!(log.snapshot().is_empty());assert!(log.begin(&Request::Context).is_none());
    }
}
