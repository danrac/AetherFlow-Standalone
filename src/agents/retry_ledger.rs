//! Local evidence for one reviewed, static rule. No prompts, drafts, IDs or text.
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path, sync::Mutex};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

pub(super) const GUIDANCE: &str = " Work-order contract: if you choose projectEdit for an existing composition, return directives as {}. Do not assign speakerLabel, openingTitle, or any other story deliverable. Existing title copy, reveal and timing are edit constraints. Keep sourceId, targetMs and durationClauseId null; omit sourceIds, narrationDraft and userReply; durationPolicy is target. This applies only to projectEdit, not story.";
const KEY: &str = "gemma26qat/creative-work-order-v1/projectEdit/no-story-fields";
const FILE: &str = "Assistant Retry Ledger v1.json";

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Mode { #[default] Observe, Trial, Promoted }
#[derive(Clone, Copy)]
pub(super) enum Event { FirstPass, FirstRejection, Repaired, OtherFailure }
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Counts { first_pass: u32, first_rejection: u32, repaired: u32, other_failure: u32 }
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ledger { version: u8, rule: String, mode: Mode, control: Counts, guided: Counts }
impl Default for Ledger {
    fn default() -> Self { Self{version:1,rule:KEY.into(),mode:Mode::Observe,control:Counts::default(),guided:Counts::default()} }
}
impl Ledger {
    fn may_promote(&self) -> bool {
        self.control.first_rejection >= 2 && self.control.repaired >= 2
            && self.guided.first_pass >= 3
            && self.guided.first_rejection == 0 && self.guided.other_failure == 0
    }
    fn use_guidance(&self) -> bool { self.mode == Mode::Trial || (self.mode == Mode::Promoted && self.may_promote()) }
    fn record(&mut self, guided: bool, event: Event) {
        let c = if guided { &mut self.guided } else { &mut self.control };
        let n = match event {
            Event::FirstPass => &mut c.first_pass, Event::FirstRejection => &mut c.first_rejection,
            Event::Repaired => &mut c.repaired, Event::OtherFailure => &mut c.other_failure,
        };
        *n = n.saturating_add(1);
    }
}
fn load(path: &Path) -> Option<Ledger> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= 4096 => {
            let x: Ledger = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
            (x.version == 1 && x.rule == KEY).then_some(x)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Ledger::default()),
        _ => None,
    }
}
fn path() -> Option<std::path::PathBuf> {
    if !cfg!(all(debug_assertions, target_os="macos"))
        || option_env!("AFS_PRIVATE_GEMMA_RETRY_LEDGER") != Some("1")
        || option_env!("AFS_PRIVATE_GEMMA_LOWER_THIRD") != Some("1")
        || option_env!("AFS_PRIVATE_COLD_COMPARISON_ARM") != Some("gemma26qat-cold")
        || std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_none() { return None; }
    Some(crate::runtime_locations::application_directory().ok()?.join(FILE))
}
pub(super) fn guidance_enabled() -> bool {
    path().and_then(|p|load(&p)).is_some_and(|v|v.use_guidance())
}
static LOCK: Mutex<()> = Mutex::new(());
pub(super) fn record(guided: bool, event: Event) {
    let Some(p)=path() else {return;};
    let Ok(_guard)=LOCK.lock() else {return;};
    let Some(mut ledger)=load(&p) else {return;};
    ledger.record(guided,event);
    let tmp=p.with_extension(format!("{}.tmp",std::process::id()));
    let mut options=fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let Ok(mut f)=options.open(&tmp) else {return;};
    let result=serde_json::to_vec_pretty(&ledger).ok().filter(|bytes| f.write_all(bytes).is_ok() && f.sync_all().is_ok());
    drop(f);
    if result.is_none() || fs::rename(&tmp,&p).is_err() { let _=fs::remove_file(tmp); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trial_is_explicit_and_promotion_requires_observed_improvement() {
        let mut l=Ledger::default(); assert!(!l.use_guidance());
        l.mode=Mode::Promoted; assert!(!l.use_guidance());
        l.mode=Mode::Trial; assert!(l.use_guidance());
        for _ in 0..2 { l.record(false,Event::FirstRejection); l.record(false,Event::Repaired); }
        for _ in 0..3 { l.record(true,Event::FirstPass); }
        l.mode=Mode::Promoted; assert!(l.use_guidance());
        l.record(true,Event::OtherFailure); assert!(!l.use_guidance());
        l.mode=Mode::Observe; assert!(!l.use_guidance());
    }
    #[test]
    fn storage_has_only_static_rule_identity_and_aggregate_counts() {
        let v=serde_json::to_value(Ledger::default()).unwrap();
        assert_eq!(v.as_object().unwrap().len(),5);
        assert_eq!(v["rule"],KEY);
        assert!(!v.to_string().contains("brief"));
        assert!(!v.to_string().contains("response"));
    }
}
