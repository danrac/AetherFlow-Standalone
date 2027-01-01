//! Explicit, single-use local testing through Studio's regular Send surface.
//! Not a scripting or editing API. Default off without a package-time opener pin.
use serde::{Deserialize,Serialize};
use std::{fs,io::{Read,Write},path::{Path,PathBuf},time::{Duration,Instant}};

const MAX_BRIEF:usize=4096;
const FIXTURE_SHA:&str="2c33a7c5845337143ee2138ec9d7fa10cd550742c2aa8809688997c2cd585a9e";
const PROJECT:&str="Animation and Design Review.afp";
const LOWER_THIRD_PROJECT: &str = "Lower Third.afp";
const LOWER_THIRD_FIXTURE_SHA: &str = "af5aa84cf58193cb345e47d90a2bd438d773b613061d410dbe58889da6243b74";
const LOWER_THIRD_BRIEF_SHA: &str = "fd3f2bba6dc1853c87bbd8cea8edc6bcda568588b01ca29175975a96d55e53d1";

pub(super) fn gemma_lower_third_build() -> bool {
    cfg!(all(debug_assertions, target_os="macos"))
        && option_env!("AFS_PRIVATE_GEMMA_LOWER_THIRD") == Some("1")
        && option_env!("AFS_PRIVATE_COLD_COMPARISON") == Some("1")
        && option_env!("AFS_PRIVATE_COLD_COMPARISON_ARM") == Some("gemma26qat-cold")
}

pub(super) fn gemma_general_workbench_build() -> bool {
    gemma_lower_third_build() && option_env!("AFS_PRIVATE_GEMMA_GENERAL_WORKBENCH") == Some("1")
}

pub(super) fn qwen_warm_baseline_build()->bool {
    gemma_general_workbench_build() && option_env!("AFS_PRIVATE_QWEN_WARM_BASELINE")==Some("1")
}

fn gemma_admitted_test_brief(brief:&str)->bool {
    let hash=aetherflow_headless::creative_knowledge::content_sha256(brief.as_bytes());
    if gemma_general_workbench_build() {
        matches!(hash.as_str(), "7b14938a5e7ed876cb3349158d0b9aa1d66f141602e77999b4f1a6cdcacfe0ed" | "0e6cda71f5a6656d55a685cd109499b3322e4f95b1813cb201ecb9db88d1a745")
    } else { hash==LOWER_THIRD_BRIEF_SHA }
}

pub(super) fn gemma_direct_preview_build() -> bool {
    gemma_lower_third_build() && option_env!("AFS_PRIVATE_GEMMA_DIRECT_PREVIEW") == Some("1")
}

pub(super) fn project_name() -> &'static str {
    if gemma_general_workbench_build() { "Creative Blank.afp" } else if gemma_lower_third_build() { LOWER_THIRD_PROJECT } else { PROJECT }
}

fn lower_third_request(ticket: &Ticket, shape_mode: bool, placement_mode: bool) -> bool {
    !shape_mode && !placement_mode && ticket.comparison_arm.is_none()
        && gemma_admitted_test_brief(&ticket.brief)
}

const REQUEST:&str="Assistant-debug-ticket.json";
const RECEIPT:&str="Assistant-debug-receipt.json";
const CANCEL:&str="Assistant-debug-cancel";
const WAIT:Duration=Duration::from_secs(100);
const RUN:Duration=Duration::from_secs(300);
// Allow the isolated warm Qwen baseline to reach the native ten-minute guard.
const QWEN_BASELINE_RUN:Duration=Duration::from_secs(660);
fn test_run_timeout()->Duration {
    if qwen_warm_baseline_build() { QWEN_BASELINE_RUN } else { RUN }
}

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Ticket { version:u8, run:String, trial:String, opener_pid:i32, brief:String, #[serde(default)] shape_batch:bool, #[serde(default)] delegate_placement:bool, #[serde(default)] comparison_arm:Option<ComparisonArm> }
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(super) enum ComparisonArm { #[serde(rename="qwen35-cold")] Qwen35, #[serde(rename="gemma12-cold")] Gemma12 }
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Origin {pub session:u64,pub revision:u64,pub thread:usize,pub comp:String}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
#[serde(rename_all="snake_case")]
pub(super) enum Stage { WaitingForLocalReadiness, Submitted, PreviewReady, EndedWithoutPreview, ReadinessTimeout, RunTimeout, Cancelled, Stale, SendRefused, SessionLocked }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Action { Wait, Send, Stop(Stage) }
#[derive(Clone,Copy,Serialize)]
#[serde(rename_all="snake_case")]
enum DesignHandoff { InvalidCommission, Source, Scope, Hub, Role, Incompatible, State, PlacementGrant, Other, Started }

pub(super) struct Signal {
    pub origin:Origin,pub locked:bool,pub cancelled:bool,pub ready:bool,
    pub idle:bool,pub preview:bool,pub busy:bool,
}
#[derive(Default)]
pub(super) struct State {pub attempted:bool,pub run:Option<Active>}
pub(super) struct Active {
    id:String,origin:Origin,root:PathBuf,brief:Option<String>,began:Instant,
    sent:Option<Instant>,stage:Stage,delegate_placement:bool,comparison_arm:Option<ComparisonArm>,
}
fn uuid(s:&str)->bool {
    uuid::Uuid::parse_str(s).ok().is_some_and(|u|u.hyphenated().to_string().eq_ignore_ascii_case(s))
}
fn valid_brief(s:&str)->bool {
    !s.trim().is_empty() && s.len()<=MAX_BRIEF &&
        s.chars().all(|c| !c.is_control() || matches!(c,'\n'|'\r'|'\t'))
}
fn exact_regular(path:&Path,max:u64)->Option<Vec<u8>> {
    #[cfg(unix)] {
        use std::os::unix::fs::{OpenOptionsExt, MetadataExt};
        if path.canonicalize().ok()?.as_path()!=path {return None;}
        let f=fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(path).ok()?;
        let m=f.metadata().ok()?;
        if !m.is_file() || m.len()>max || m.uid()!=unsafe{libc::geteuid()} {return None;}
        let mut bytes=Vec::new();
        f.take(max+1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64<=max).then_some(bytes)
    }
    #[cfg(not(unix))] { let _=(path,max);None }
}

fn exact_profile(review:&Path,configured:&Path)->bool {
    let profile=review.join("Profile");
    configured==profile && profile.canonicalize().ok().as_ref()==Some(&profile)
        && exact_regular(&profile.join(".aetherflow-local-test-profile"),64)
            .is_some_and(|b| b==b"AetherFlow local test profile v1\n")
}

impl Active {
    #[cfg(test)]
    pub(super) fn synthetic_admitted(root:PathBuf,origin:Origin,brief:&str,now:Instant)->Self {
        Self::from_ticket(Ticket{version:1,run:"0479a926-18a1-4e85-ac1e-357624616290".into(),
            trial:"0004a926-18a1-4e85-ac1e-357624616290".into(),opener_pid:2,brief:brief.into(),shape_batch:false,delegate_placement:false,comparison_arm:None},root,origin,now)
    }
    #[cfg(test)]
    pub(super) fn synthetic_comparison(root:PathBuf,origin:Origin,brief:&str,now:Instant,arm:ComparisonArm)->Self {
        let mut run=Self::synthetic_admitted(root,origin,brief,now);
        run.comparison_arm=Some(arm);
        run.delegate_placement=true;
        run
    }
    fn from_ticket(ticket:Ticket,root:PathBuf,origin:Origin,now:Instant)->Self{
        Self{id:ticket.run,root,origin,brief:Some(ticket.brief),began:now,sent:None,stage:Stage::WaitingForLocalReadiness,delegate_placement:ticket.delegate_placement,comparison_arm:ticket.comparison_arm}
    }
    pub(super) fn next(&self,signal:&Signal,now:Instant)->Action {
        if self.origin!=signal.origin {return Action::Stop(Stage::Stale);}
        if signal.locked {return Action::Stop(Stage::SessionLocked);}
        if signal.cancelled {return Action::Stop(Stage::Cancelled);}
        if let Some(sent)=self.sent {
            if now.saturating_duration_since(sent)>=test_run_timeout() {return Action::Stop(Stage::RunTimeout);}
            if signal.preview {return Action::Stop(Stage::PreviewReady);}
            if !signal.busy && now.saturating_duration_since(sent)>=Duration::from_secs(1) {
                return Action::Stop(Stage::EndedWithoutPreview);
            }
        } else {
            if now.saturating_duration_since(self.began)>=WAIT {return Action::Stop(Stage::ReadinessTimeout);}
            if signal.ready && signal.idle && self.brief.is_some(){return Action::Send;}
        }
        Action::Wait
    }
    pub(super) fn take_brief(&mut self,now:Instant)->Option<String>{
        let brief=self.brief.take()?;
        self.sent=Some(now);
        self.stage=Stage::Submitted;
        Some(brief)
    }
    pub(super) fn submitted(&self)->bool {self.sent.is_some()}
    pub(super) fn admits_gemma_direct_preview(&self, origin:&Origin, brief:&str) -> bool {
        gemma_direct_preview_build() && self.submitted() && self.origin==*origin
            && !self.is_comparison() && !self.cancelled()
            && gemma_admitted_test_brief(brief)
    }
    pub(super) fn is_comparison(&self)->bool{self.comparison_arm.is_some()}
    pub(super) fn comparison_arm(&self,origin:&Origin)->Option<ComparisonArm>{
        (self.origin==*origin).then_some(self.comparison_arm).flatten()
    }
    pub(super) fn write_stale_dimensions(&self, current: &Origin) {
        let path=self.root.join("Assistant-debug-stale.json");
        let record=serde_json::json!({
            "sessionChanged":self.origin.session!=current.session,
            "revisionChanged":self.origin.revision!=current.revision,
            "threadChanged":self.origin.thread!=current.thread,
            "compositionChanged":self.origin.comp!=current.comp,
        });
        #[cfg(unix)] {
            use std::os::unix::fs::OpenOptionsExt;
            if let Ok(mut f)=fs::OpenOptions::new().mode(0o600).write(true).create_new(true).open(path) {
                let _=f.write_all(record.to_string().as_bytes());
            }
        }
    }

    pub(super) fn cancelled(&self)->bool {
        exact_regular(&self.root.join(CANCEL),36).is_some_and(|b|b==self.id.as_bytes())
    }
    pub(super) fn note_design_handoff(&mut self,result:Result<(),&str>){
        if !self.submitted() || !self.delegate_placement{return;}
        let handoff=match result{
            Ok(())=>DesignHandoff::Started,
            Err("operator_motion_commission")=>DesignHandoff::InvalidCommission,
            Err("operator_motion_source")=>DesignHandoff::Source,
            Err("operator_motion_unsupported")=>DesignHandoff::Scope,
            Err("operator_motion_group")=>DesignHandoff::Hub,
            Err("operator_motion_role")=>DesignHandoff::Role,
            Err("operator_motion_incompatible")=>DesignHandoff::Incompatible,
            Err("operator_motion_commission_state")=>DesignHandoff::State,
            Err("The synthetic placement grant did not match the current scoped request.")=>DesignHandoff::PlacementGrant,
            Err(_)=>DesignHandoff::Other,
        };
        #[cfg(unix)] {
            use std::os::unix::fs::OpenOptionsExt;
            let path=self.root.join("Assistant-debug-design-handoff.json");
            let bytes=serde_json::json!({"version":1,"run":self.id,"handoff":handoff});
            // Unique private trial and one Design handoff: never overwrite.
            if let Ok(mut f)=fs::OpenOptions::new().mode(0o600).write(true).create_new(true).open(path) {
                let _=f.write_all(bytes.to_string().as_bytes());
            }
        }
    }
    pub(super) fn write_status(&self,stage:Stage) {
        let receipt=self.root.join(RECEIPT);
        let tmp=self.root.join(format!(".Assistant-debug-{}.tmp",uuid::Uuid::new_v4()));
        let blob=serde_json::json!({"version":1,"run":self.id,"status":stage,
            "elapsedMs":self.began.elapsed().as_millis().min(if qwen_warm_baseline_build() { 800000 } else { 400000 }) as u64});
        #[cfg(unix)] {
            use std::os::unix::fs::OpenOptionsExt;
            if let Ok(mut f)=fs::OpenOptions::new().mode(0o600).write(true).create_new(true).open(&tmp) {
                if f.write_all(blob.to_string().as_bytes()).is_ok(){let _=fs::rename(&tmp,&receipt);}
                let _=fs::remove_file(&tmp);
            }
        }
        #[cfg(not(unix))] {let _=(receipt,tmp,blob);}
    }
}

pub(super) fn requested()->bool {
    cfg!(all(debug_assertions,target_os="macos"))
        && option_env!("AFS_PRIVATE_ASSISTANT_DEBUG_COMMAND")==Some("1")
        && option_env!("AFS_PRIVATE_ASSISTANT_DEBUG_OPENER_SHA256").is_some()
        && std::env::var("AETHERFLOW_PRIVATE_ASSISTANT_DEBUG_RUN").ok().is_some_and(|s|uuid(&s))
}
pub(super) fn is_unlocked()->bool {
    #[cfg(target_os="macos")]
    {
        use std::ffi::{c_char,c_void};
        type Obj=*const c_void;
        #[link(name="ApplicationServices",kind="framework")]
        unsafe extern "C" {fn CGSessionCopyCurrentDictionary()->Obj;}
        #[link(name="CoreFoundation",kind="framework")]
        unsafe extern "C" {
            fn CFStringCreateWithCString(alloc:Obj,bytes:*const c_char,encoding:u32)->Obj;
            fn CFDictionaryGetValue(dict:Obj,key:Obj)->Obj;
            fn CFBooleanGetTypeID()->usize;
            fn CFBooleanGetValue(v:Obj)->bool;
            fn CFGetTypeID(v:Obj)->usize;
            fn CFRelease(v:Obj);
        }
        unsafe {
            let d=CGSessionCopyCurrentDictionary();
            if d.is_null(){return false;}
            let flag=|s:&std::ffi::CStr|->Option<bool>{
                let k=CFStringCreateWithCString(std::ptr::null(),s.as_ptr(),0x08000100);
                if k.is_null(){return None;}
                let v=CFDictionaryGetValue(d,k);CFRelease(k);
                (!v.is_null() && CFGetTypeID(v)==CFBooleanGetTypeID()).then(||CFBooleanGetValue(v))
            };
            let result=flag(c"kCGSSessionOnConsoleKey")==Some(true) &&
                flag(c"kCGSessionLoginDoneKey")==Some(true) && flag(c"CGSSessionScreenIsLocked")!=Some(true);
            CFRelease(d);
            result
        }
    }
    #[cfg(not(target_os="macos"))] {false}
}
#[cfg(target_os="macos")]
#[path="assistant_debug_identity.rs"]
mod identity;

const DELEGATED_SYNTHETIC_BRIEF_SHA:&str="0e7312f042f30b2dcdeb59082e42b36accec6c554e9ea1e970121850d69681bb";
fn exact_delegated_brief(brief:&str)->bool {
    aetherflow_headless::creative_knowledge::content_sha256(brief.as_bytes())==DELEGATED_SYNTHETIC_BRIEF_SHA
}
impl Active {
    // Only the authenticated, submitted, exact synthetic commissioning lane
    // supplies these two ordinal bindings. These are not model classification.
    pub(super) fn commissioned_comparison_design(&self, origin:&Origin, brief:&str)->Result<[usize;2], &'static str>{
        if self.comparison_arm(origin).is_none() || !self.placement_scope(origin,brief,true,&[0,1])? {
            return Err("Uncommissioned Design comparison");
        }
        let clauses=aetherflow_headless::agents::intent::evidence::source_clauses(brief)
            .map_err(|_|"Missing commissioned motion sources")?;
        let cite=|literal:&str| {
            let mut matches=clauses.iter().enumerate().filter(|(_,clause)|clause.contains(literal));
            let index=matches.next().ok_or("Missing commissioned motion source")?.0;
            if matches.next().is_some(){return Err("Ambiguous commissioned motion source");}
            Ok(index)
        };
        Ok([cite("hour hand clockwise half a turn")?,cite("minute hand clockwise six full turns")?])
    }
    pub(super) fn placement_scope(&self,origin:&Origin,brief:&str,grounded:bool,slots:&[usize])->Result<bool,&'static str>{
        if !self.delegate_placement {return Ok(false);}
        if !self.submitted() || self.origin!=*origin || !exact_delegated_brief(brief) || !grounded || slots.len()!=2 {
            return Err("The synthetic placement grant did not match the current scoped request.");
        }
        Ok(true)
    }
}

fn sealed_comparison_matches(command:Option<ComparisonArm>, compiled:Option<&str>, scoped:bool)->bool{
    match (command,compiled) {
        (None,None)=>true,
        (Some(ComparisonArm::Qwen35),Some("qwen35-cold"))|(Some(ComparisonArm::Gemma12),Some("gemma12-cold"))=>scoped,
        _=>false,
    }
}
#[cfg(unix)]
fn consume_private_ticket(
    trial:&Path,trial_id:&str,nonce:&str,shape_mode:bool,placement_mode:bool,authenticated_opener:impl FnOnce(i32)->bool,
)->Option<Ticket> {
    use std::os::unix::fs::MetadataExt;
    let private=fs::symlink_metadata(trial).ok()?;
    if !private.is_dir() || private.mode()&0o077!=0 || private.uid()!=unsafe{libc::geteuid()} {return None;}
    let path=trial.join(REQUEST);
    let mode=fs::symlink_metadata(&path).ok()?;
    if !mode.is_file() || mode.mode()&0o777!=0o600 {return None;}
    let ticket:Ticket=serde_json::from_slice(&exact_regular(&path,24576)?).ok()?;
    if ticket.version!=1 || ticket.run!=nonce || ticket.trial!=trial_id || ticket.shape_batch!=shape_mode || !valid_brief(&ticket.brief)
        || ticket.delegate_placement!=placement_mode
        || placement_mode && (!shape_mode || !exact_delegated_brief(&ticket.brief))
        || !(if gemma_lower_third_build() {
            lower_third_request(&ticket, shape_mode, placement_mode)
        } else {
            sealed_comparison_matches(ticket.comparison_arm,option_env!("AFS_PRIVATE_COLD_COMPARISON_ARM"),
                shape_mode && placement_mode && option_env!("AFS_PRIVATE_COLD_COMPARISON")==Some("1"))
        })
        || !authenticated_opener(ticket.opener_pid) {return None;}
    fs::remove_file(path).ok()?;
    Some(ticket)
}

pub(super) fn claim(project:&Path,origin:Origin)->Option<Active>{
    #[cfg(target_os="macos")] {
        if !requested() || !is_unlocked() || origin.revision!=0 || project.file_name()?!=project_name() {return None;}
        let nonce=std::env::var("AETHERFLOW_PRIVATE_ASSISTANT_DEBUG_RUN").ok()?;
        let trial=project.parent()?;
        let trial_id=trial.file_name()?.to_str()?.strip_prefix("Trial-")?;
        if !uuid(trial_id) || project.canonicalize().ok()?.as_path()!=project {return None;}
        let review=trial.parent()?;
        let (review_name, app_name, fixture_sha) = if gemma_lower_third_build() {
            ("Gemma QAT Unattended Test", "AetherFlow Gemma QAT Test.app", if gemma_general_workbench_build() { "bff9a679668e931153853925b82d8062195eaf421ec87ff9a29668c1d7f42620" } else { LOWER_THIRD_FIXTURE_SHA })
        } else {
            ("AetherFlow Dedicated Test", "AetherFlow Dedicated Test.app", FIXTURE_SHA)
        };
        if review.file_name()? != review_name
            || review.parent()?.file_name()? != "AetherFlow-Isolated-Review" {return None;}
        let app=review.join(app_name);
        if std::env::current_exe().ok()?.canonicalize().ok()?!=app.join("Contents/MacOS/aetherflow-studio") {return None;}
        if aetherflow_headless::app_profile::validate_startup().is_err()
            || !exact_profile(review,Path::new(&std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE")?)) {return None;}
        let data=exact_regular(project,1024*1024)?;
        if aetherflow_headless::creative_knowledge::content_sha256(&data)!=fixture_sha {return None;}
        let opener=review.join("AetherFlow Assistant Debug.app");
        let exe=opener.join("Contents/MacOS/AssistantDebug");
        let pin=option_env!("AFS_PRIVATE_ASSISTANT_DEBUG_OPENER_SHA256")?;
        let shape_mode=match std::env::var("AETHERFLOW_PRIVATE_NATIVE_SHAPE_BATCH").as_deref(){
            Ok("0")=>false,Ok("1")=>true,_=>return None,
        };
        let placement_mode=match std::env::var("AETHERFLOW_PRIVATE_ASSISTANT_DEBUG_PLACEMENT").as_deref(){
            Ok("0")=>false,
            Ok("1") if option_env!("AFS_PRIVATE_ASSISTANT_DEBUG_PLACEMENT")==Some("1")=>true,
            _=>return None,
        };
        let ticket=consume_private_ticket(trial,trial_id,&nonce,shape_mode,placement_mode,|pid|identity::matches(pid,&opener,&exe,pin,|e,p|exact_regular(e,8*1024*1024).is_some_and(|b|aetherflow_headless::creative_knowledge::content_sha256(&b)==p)))?;
        Some(Active::from_ticket(ticket,trial.to_path_buf(),origin,Instant::now()))
    }
    #[cfg(not(target_os="macos"))] {let _=(project,origin);None}
}

#[cfg(test)]
mod tests {
    use super::*;
    fn active(now:Instant,root:PathBuf)->Active{
        Active::from_ticket(Ticket{version:1,run:"0479a926-18a1-4e85-ac1e-357624616290".into(),
            trial:"0004a926-18a1-4e85-ac1e-357624616290".into(),opener_pid:2,brief:"Synthetic brief".into(),shape_batch:false,delegate_placement:false,comparison_arm:None},
            root,Origin{session:41,revision:0,thread:0,comp:"synthetic".into()},now)
    }
    fn signal(run:&Active)->Signal{Signal{origin:run.origin.clone(),locked:false,cancelled:false,
        ready:false,idle:true,preview:false,busy:false}}

    #[test]
    fn debug_arm_pin_rejects_tampered_or_ordinary_commands_before_dispatch(){
        assert!(sealed_comparison_matches(None,None,false));
        for (arm,pin) in [(ComparisonArm::Qwen35,"qwen35-cold"),(ComparisonArm::Gemma12,"gemma12-cold")]{
            assert!(sealed_comparison_matches(Some(arm),Some(pin),true));
            assert!(!sealed_comparison_matches(None,Some(pin),true));
            assert!(!sealed_comparison_matches(Some(arm),None,true));
            assert!(!sealed_comparison_matches(Some(arm),Some("wrong"),true));
            assert!(!sealed_comparison_matches(Some(arm),Some(pin),false));
        }
        assert!(!sealed_comparison_matches(Some(ComparisonArm::Gemma12),Some("qwen35-cold"),true));
        assert!(!sealed_comparison_matches(Some(ComparisonArm::Qwen35),Some("gemma12-cold"),true));
    }

    #[test]
    fn explicit_debug_command_is_single_use_and_never_fakes_readiness_or_preview() {
        let t=Instant::now();
        let mut run=active(t,PathBuf::new());
        let mut s=signal(&run);
        assert_eq!(run.next(&s,t),Action::Wait);
        assert_eq!(run.next(&s,t+WAIT),Action::Stop(Stage::ReadinessTimeout));
        s.ready=true;s.idle=false;
        assert_eq!(run.next(&s,t),Action::Wait,"independent work must not be replaced");
        s.idle=true;
        assert_eq!(run.next(&s,t),Action::Send);
        assert_eq!(run.take_brief(t).as_deref(),Some("Synthetic brief"));
        assert!(run.take_brief(t).is_none());
        s.busy=true;
        assert_eq!(run.next(&s,t+Duration::from_secs(1)),Action::Wait);
        assert_eq!(run.next(&s,t+Duration::from_secs(90)),Action::Wait,"late scope/design release is still one run");
        assert!(run.take_brief(t+Duration::from_secs(90)).is_none(),"no second dispatch while running");
        assert_eq!(run.next(&s,t+test_run_timeout()),Action::Stop(Stage::RunTimeout));
        s.preview=true;
        assert_eq!(run.next(&s,t+Duration::from_secs(2)),Action::Stop(Stage::PreviewReady));
        s.origin.revision+=1;
        assert_eq!(run.next(&s,t),Action::Stop(Stage::Stale));
        s.origin=run.origin.clone();s.locked=true;
        assert_eq!(run.next(&s,t),Action::Stop(Stage::SessionLocked));
        s.locked=false;s.cancelled=true;
        assert_eq!(run.next(&s,t),Action::Stop(Stage::Cancelled));
        s.cancelled=false;s.preview=false;s.busy=false;
        assert_eq!(run.next(&s,t+Duration::from_secs(2)),Action::Stop(Stage::EndedWithoutPreview));
    }

    #[cfg(unix)]
    #[test]
    fn debug_private_ticket_requires_exact_nonce_and_authenticated_opener_then_consumes_once() {
        use std::os::unix::fs::PermissionsExt;
        let base=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-debug-ticket-test-{}",uuid::Uuid::new_v4()));
        fs::create_dir(&base).unwrap();
        let trial_id="0004a926-18a1-4e85-ac1e-357624616290";
        let nonce="0479a926-18a1-4e85-ac1e-357624616290";
        let trial=base.join(format!("Trial-{trial_id}"));
        fs::create_dir(&trial).unwrap();
        fs::set_permissions(&trial,fs::Permissions::from_mode(0o700)).unwrap();
        let path=trial.join(REQUEST);
        fs::write(&path,serde_json::json!({"version":1,"run":nonce,"trial":trial_id,
            "openerPid":123,"brief":"Synthetic task"}).to_string()).unwrap();
        fs::set_permissions(&path,fs::Permissions::from_mode(0o644)).unwrap();
        assert!(consume_private_ticket(&trial,trial_id,nonce,false,false,|_|panic!("not private")).is_none());
        fs::set_permissions(&path,fs::Permissions::from_mode(0o600)).unwrap();
        assert!(consume_private_ticket(&trial,trial_id,"wrong",false,false,|_|panic!("wrong nonce")).is_none());
        assert!(consume_private_ticket(&trial,trial_id,nonce,false,false,|_|false).is_none());
        assert!(consume_private_ticket(&trial,trial_id,nonce,true,false,|_|panic!("mode mismatch")).is_none());
        assert!(consume_private_ticket(&trial,trial_id,nonce,false,false,|p|p==123).is_some());
        assert!(consume_private_ticket(&trial,trial_id,nonce,false,false,|_|panic!("replay")).is_none());
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn debug_delegated_placement_requires_exact_fixture_brief_mode_origin_and_one_use() {
        use std::os::unix::fs::PermissionsExt;
        const BRIEF:&str="Design a clock on a wall from scratch. Keep the wall and round face still. Start both hands pointing at 12 and animate from frame 0 to frame 30. Rotate the hour hand clockwise half a turn, and the minute hand clockwise six full turns. Give the hands separate editable rotation tracks about the same fixed hub. Add four restrained, contrasting dial marks.";
        let nonce="0479a926-18a1-4e85-ac1e-357624616290";
        let base=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-placement-ticket-{}",uuid::Uuid::new_v4()));
        fs::create_dir(&base).unwrap();
        fs::set_permissions(&base,fs::Permissions::from_mode(0o700)).unwrap();
        let path=base.join(REQUEST);
        let write=|brief:&str| {
            fs::write(&path,serde_json::json!({"version":1,"run":nonce,"trial":nonce,"openerPid":77,
                "shapeBatch":true,"delegatePlacement":true,"brief":brief}).to_string()).unwrap();
            fs::set_permissions(&path,fs::Permissions::from_mode(0o600)).unwrap();
        };
        let old=BRIEF.strip_suffix(" Add four restrained, contrasting dial marks.").unwrap();
        write(old);
        assert!(consume_private_ticket(&base,nonce,nonce,true,true,|_|panic!("old commission")).is_none());
        let pinned=format!("{BRIEF} Put the hub at x=22, y=30.");
        write(&pinned);
        assert!(consume_private_ticket(&base,nonce,nonce,true,true,|_|panic!("pinned brief")).is_none());
        write(BRIEF);
        assert!(consume_private_ticket(&base,nonce,nonce,true,false,|_|panic!("grant mismatch")).is_none());
        assert!(consume_private_ticket(&base,nonce,nonce,true,true,|_|false).is_none());
        let ticket=consume_private_ticket(&base,nonce,nonce,true,true,|p|p==77).unwrap();
        assert!(consume_private_ticket(&base,nonce,nonce,true,true,|_|panic!("replay")).is_none());
        let origin=Origin{session:41,revision:0,thread:0,comp:"synthetic".into()};
        let time=Instant::now();
        let mut run=Active::from_ticket(ticket,base.clone(),origin.clone(),time);
        assert!(run.placement_scope(&origin,BRIEF,true,&[1,2]).is_err());
        run.take_brief(time).unwrap();
        assert_eq!(run.placement_scope(&origin,BRIEF,true,&[1,2]),Ok(true));
        assert!(run.placement_scope(&origin,&pinned,true,&[1,2]).is_err());
        assert!(run.placement_scope(&origin,BRIEF,true,&[1]).is_err());
        assert!(run.placement_scope(&origin,BRIEF,false,&[1,2]).is_err());
        let stale=Origin{revision:1,..origin.clone()};
        assert!(run.placement_scope(&stale,BRIEF,true,&[1,2]).is_err());
        assert_eq!(active(time,base.clone()).placement_scope(&origin,BRIEF,true,&[1,2]),Ok(false));
        assert!(run.commissioned_comparison_design(&origin,BRIEF).is_err());
        for arm in [ComparisonArm::Qwen35,ComparisonArm::Gemma12] {
            let mut matched=Active::synthetic_comparison(base.clone(),origin.clone(),BRIEF,time,arm);
            assert!(matched.commissioned_comparison_design(&origin,BRIEF).is_err());
            assert!(matched.take_brief(time).is_some());
            let ids=matched.commissioned_comparison_design(&origin,BRIEF).unwrap();
            let clauses=aetherflow_headless::agents::intent::evidence::source_clauses(BRIEF).unwrap();
            assert!(clauses[ids[0]].contains("hour hand clockwise half a turn"));
            assert!(clauses[ids[1]].contains("minute hand clockwise six full turns"));
            assert!(matched.take_brief(time).is_none());
            assert!(matched.commissioned_comparison_design(&stale,BRIEF).is_err());
            assert!(matched.commissioned_comparison_design(&origin,&pinned).is_err());
        }
        run.note_design_handoff(Err("operator_motion_role"));
        // No overwrite or arbitrary failure text in the sidecar.
        run.note_design_handoff(Err("confidential provider content"));
        let sidecar=base.join("Assistant-debug-design-handoff.json");
        let v:serde_json::Value=serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap();
        assert_eq!(v,serde_json::json!({"version":1,"run":nonce,"handoff":"role"}));
        fs::remove_file(sidecar).unwrap();
        fs::remove_dir(base).unwrap();
    }

    #[test]
    fn unsealed_debug_command_does_not_admit_and_only_current_nonce_can_cancel() {
        let t=Instant::now();
        let root=std::env::temp_dir().canonicalize().unwrap().join(format!("afs-debug-tests-{}",uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let run=active(t,root.clone());
        let profile=root.join("Profile");
        fs::create_dir(&profile).unwrap();
        assert!(!exact_profile(&root,&profile));
        let marker=profile.join(".aetherflow-local-test-profile");
        fs::write(&marker,b"AetherFlow local test profile v1\n").unwrap();
        assert!(exact_profile(&root,&profile));
        assert!(!exact_profile(&root,&root));
        assert!(claim(&root.join(PROJECT),run.origin.clone()).is_none());
        assert!(!run.cancelled());
        fs::write(root.join(CANCEL),"unrelated").unwrap();
        assert!(!run.cancelled());
        fs::write(root.join(CANCEL),run.id.as_bytes()).unwrap();
        assert!(run.cancelled());
        run.write_status(Stage::Cancelled);
        let raw=fs::read(root.join(RECEIPT)).unwrap();
        let v:serde_json::Value=serde_json::from_slice(&raw).unwrap();
        assert_eq!(v["status"],"cancelled");
        assert_eq!(v["run"],run.id);
        assert_eq!(v.as_object().unwrap().len(),4);
        assert!(!String::from_utf8(raw).unwrap().contains("Synthetic brief"));
        assert!(!valid_brief(""));
        assert!(!valid_brief("x\0"));
        assert!(!valid_brief(&"é".repeat(MAX_BRIEF)));
        assert!(!uuid("../profile"));
        fs::remove_file(root.join(CANCEL)).unwrap();
        fs::remove_file(root.join(RECEIPT)).unwrap();
        fs::remove_file(marker).unwrap();
        fs::remove_dir(profile).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
