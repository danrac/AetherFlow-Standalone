//! Optional writing advice on a freshly compiled source edit. A draft can only
//! cite selects and propose separate connective copy. No audio or edit authority.
use super::{
    editorial_roles::{self, WritingRequest},
    story_plan::{Compiled, Plan},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct Note {
    id: String,
    version: u8,
    authority: String,
    note: String,
}

pub fn notes(request: WritingRequest) -> Result<Vec<String>, String> {
    let notes: Vec<Note> = serde_json::from_str(include_str!(
        "../../examples/agent-knowledge/editorial-v1/writer-notes.json"
    ))
    .map_err(|e| e.to_string())?;
    Ok(notes
        .into_iter()
        .filter(|n| {
            n.version == 1
                && n.authority == "professional_practice_only"
                && match n.id.as_str() {
                    "beats" => request.requested_story_beats,
                    "bridge" => request.requested_original_copy,
                    _ => false,
                }
        })
        .map(|n| n.note)
        .collect())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BeatKind {
    Hook,
    Context,
    Payoff,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Beat {
    pub kind: BeatKind,
    pub selection: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proposal {
    pub after_selection: String,
    pub text: String,
    pub purpose: String,
    pub estimated_ms: u64,
}

#[derive(Clone, Default, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub beats: Vec<Beat>,
    pub narration: Option<Proposal>,
}

/// Host facts only. A model cannot supply readiness, consent or approval.
#[derive(Clone, Copy, Debug, Default)]
pub enum Runtime<'a> {
    #[default]
    Unavailable,
    LocalChatterbox(Voice<'a>),
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Voice<'a> {
    Stock(&'a str),
    Consented(&'a str),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Citation<'a> {
    pub kind: BeatKind,
    pub selection: &'a str,
    pub source_id: &'a str,
    pub source_start_ms: u64,
    pub source_end_ms: u64,
    pub verbatim: &'a str,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    AwaitingApproval,
    RuntimeUnavailable,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Narration<'a> {
    pub label: &'static str,
    pub proposal: &'a Proposal,
    pub insert_at_ms: u64,
    pub status: Status,
    pub voice: Option<Voice<'a>>,
    pub approval_key: Option<String>,
    pub available_ms: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Handoff<'a> {
    pub transcript_fingerprint: &'a str,
    pub citations: Vec<Citation<'a>>,
    pub review: &'static str,
    pub narration: Option<Narration<'a>>,
}

/// An owned, review-only copy for the story preview. It carries no voice,
/// synthesis request, approval key or application command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NarrationReview {
    pub label: &'static str,
    pub text: String,
    pub purpose: String,
    pub insert_at_ms: u64,
    pub estimated_ms: u64,
    pub available_ms: u64,
    pub status: &'static str,
}

pub fn narration_review(
    plan: &Plan,
    compiled: &Compiled,
    request: WritingRequest,
) -> Result<Option<NarrationReview>, String> {
    let Some(draft) = plan
        .writing
        .as_ref()
        .filter(|draft| draft.narration.is_some())
    else {
        return Ok(None);
    };
    let review = prepare(plan, compiled, request, draft, Runtime::Unavailable)?;
    Ok(review.narration.map(|narration| NarrationReview {
        label: narration.label,
        text: narration.proposal.text.clone(),
        purpose: narration.proposal.purpose.clone(),
        insert_at_ms: narration.insert_at_ms,
        estimated_ms: narration.proposal.estimated_ms,
        available_ms: narration.available_ms,
        status: "Draft only. Review an enrolled voice before approving local synthesis.",
    }))
}

pub fn available_narration_ms(plan: &Plan, compiled: &Compiled) -> Result<u64, String> {
    let excluded = if plan.title_counts_in_target == Some(false) {
        compiled.cuts.first().ok_or("No retained dialogue")?.timeline_start_ms
    } else {
        0
    };
    plan.target_ms.checked_sub(
        compiled.actual_ms.checked_sub(excluded).ok_or("Invalid title offset")?,
    ).ok_or_else(|| "Edit exceeds duration target".into())
}

/// The recorded dialogue, location and duration always come from the editor.
/// Provide Plan and its own current compile result in the same host turn.
pub fn prepare<'a>(
    plan: &'a Plan,
    compiled: &'a Compiled,
    request: WritingRequest,
    draft: &'a Draft,
    runtime: Runtime<'a>,
) -> Result<Handoff<'a>, String> {
    editorial_roles::validate(plan, compiled)?;
    if draft.beats.len() > 32 || compiled.requested_ms != plan.target_ms {
        return Err("Recheck selection count and current duration target".into());
    }
    let mut citations = Vec::new();
    if request.requested_story_beats {
        let mut kinds = draft.beats.iter().map(|b| b.kind).collect::<Vec<_>>();
        kinds.dedup();
        if draft.beats.len() != compiled.cuts.len()
            || kinds != [BeatKind::Hook, BeatKind::Context, BeatKind::Payoff]
        {
            return Err("Cite every retained select in hook, context and payoff order".into());
        }
        for (beat, cut) in draft.beats.iter().zip(&compiled.cuts) {
            if beat.selection != cut.id {
                return Err("Story beat references a stale or out-of-order selection".into());
            }
            citations.push(Citation {
                kind: beat.kind,
                selection: &cut.id,
                source_id: &cut.source_id,
                source_start_ms: cut.source_start_ms,
                source_end_ms: cut.source_end_ms,
                verbatim: &cut.text,
            });
        }
    } else if !draft.beats.is_empty() {
        return Err("Story beats were not requested".into());
    }
    let narration = if let Some(p) = &draft.narration {
        if !request.requested_original_copy
            || p.text.trim().is_empty()
            || p.text.len() > 512
            || p.purpose.trim().is_empty()
            || p.purpose.len() > 512
            || !(1..=15_000).contains(&p.estimated_ms)
        {
            return Err("New narration needs explicit scope, brief copy, a reason and a bounded duration estimate".into());
        }
        let pair = compiled
            .cuts
            .windows(2)
            .find(|pair| pair[0].id == p.after_selection)
            .ok_or("A connective line belongs between two retained selects")?;
        let insert_at_ms = pair[0].timeline_end_ms;
        let available_ms = available_narration_ms(plan, compiled)?;
        if p.estimated_ms > available_ms {
            return Err("Leave room for the narration estimate or omit the bridge".into());
        }
        let (status, voice, approval_key) = match runtime {
            Runtime::Unavailable => (Status::RuntimeUnavailable, None, None),
            Runtime::LocalChatterbox(voice) => {
                let (Voice::Stock(id) | Voice::Consented(id)) = voice;
                if id.trim().is_empty() || id.len() > 128 {
                    return Err("Choose a verified stock or consented voice".into());
                }
                let bytes = serde_json::to_vec(&(plan, p, insert_at_ms, voice))
                    .map_err(|e| e.to_string())?;
                (
                    Status::AwaitingApproval,
                    Some(voice),
                    Some(crate::creative_knowledge::content_sha256(&bytes)),
                )
            }
        };
        Some(Narration {
            label: "NEW NARRATION",
            proposal: p,
            insert_at_ms,
            status,
            voice,
            approval_key,
            available_ms,
        })
    } else {
        None
    };
    Ok(Handoff {
        transcript_fingerprint:&plan.transcript_fingerprint,
        citations,
        review:"Review the source around each cut for speaker intent, missing qualifications and narrative coherence. Matching timestamps alone cannot establish meaning.",
        narration,
    })
}

/// From a trusted local decoder after separate approval, never from a writer
/// response. Count sample frames per channel and round up to avoid budget drift.
pub struct RenderReceipt<'a> {
    pub approval_key: &'a str,
    pub sample_frames: u64,
    pub sample_rate_hz: u32,
}

impl Narration<'_> {
    pub fn check_render(
        &self,
        approved: Option<&str>,
        receipt: RenderReceipt<'_>,
    ) -> Result<u64, String> {
        if approved.is_none()
            || approved != self.approval_key.as_deref()
            || approved != Some(receipt.approval_key)
            || receipt.sample_frames == 0
            || !(8000..=192000).contains(&receipt.sample_rate_hz)
        {
            return Err("Missing or stale narration approval, voice or measured audio".into());
        }
        let measured = receipt
            .sample_frames
            .checked_mul(1000)
            .ok_or("Audio duration overflow")?
            .div_ceil(u64::from(receipt.sample_rate_hz));
        if measured > self.available_ms {
            return Err("Measured narration exceeds the remaining edit budget. Revise the cut before placement.".into());
        }
        Ok(measured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agents::story_plan::{Output, Select, Transcript},
        captions::Cue,
        language::{ResultData, Word},
    };

    // Timing fixture only. No recorded podcast, speech recognition or voice run.
    fn fixture() -> (Plan, Compiled, Draft) {
        let lines = [
            "The garden used to flood every spring.",
            "A year later the paths stayed dry.",
            "How did a garden absorb the flood?",
        ];
        let words = lines
            .iter()
            .enumerate()
            .map(|(i, line)| Word {
                text: line.to_string(),
                start_ms: i as u64 * 100_000,
                end_ms: i as u64 * 100_000 + 19_000,
            })
            .collect();
        let transcript = Transcript::from_results(
            "fixture".into(),
            "a".repeat(64),
            300_000,
            &[ResultData {
                cues: vec![Cue {
                    id: "fixture".into(),
                    start_ms: 0,
                    end_ms: 219_000,
                    text: lines.join(" "),
                }],
                words,
                language: "en".into(),
                model: "fixture".into(),
            }],
        )
        .unwrap();
        let selects = [2, 0, 1]
            .into_iter()
            .map(|i| Select {
                id: format!("s{i}"),
                first_word: transcript.words[i].id.clone(),
                last_word: transcript.words[i].id.clone(),
            })
            .collect();
        let plan = Plan {
            writing: None,
            version: 1,
            transcript_fingerprint: transcript.fingerprint.clone(),
            goal: "Explain the flood".into(),
            audience: "Neighbours".into(),
            target_ms: 60_000,
            outputs: [Output::Cut, Output::Captions].into_iter().collect(),
            selects,
            title_counts_in_target: None,
            graphics: vec![],
        };
        let compiled = plan
            .compile(&transcript, &plan.outputs, &Default::default(), "story")
            .unwrap();
        let beats = [BeatKind::Hook, BeatKind::Context, BeatKind::Payoff]
            .into_iter()
            .zip(&plan.selects)
            .map(|(kind, s)| Beat {
                kind,
                selection: s.id.clone(),
            })
            .collect();
        (
            plan,
            compiled,
            Draft {
                beats,
                narration: None,
            },
        )
    }

    #[test]
    fn optional_beats_cite_only_recorded_source_and_warn_about_meaning() {
        let (plan, compiled, mut draft) = fixture();
        let plain = WritingRequest::default();
        assert!(notes(plain).unwrap().is_empty());
        let empty = Draft::default();
        let none = prepare(&plan, &compiled, plain, &empty, Runtime::Unavailable).unwrap();
        assert!(none.citations.is_empty() && none.narration.is_none());
        let request = WritingRequest {
            requested_story_beats: true,
            requested_original_copy: false,
        };
        assert_eq!(notes(request).unwrap().len(), 1);
        let result = prepare(&plan, &compiled, request, &draft, Runtime::Unavailable).unwrap();
        assert_eq!(result.citations[0].source_start_ms, 200_000);
        assert_eq!(
            result.citations[0].verbatim,
            "How did a garden absorb the flood?"
        );
        assert!(result.review.contains("meaning"));
        assert!(result.narration.is_none());
        draft.beats[1].selection = "invented".into();
        assert!(prepare(&plan, &compiled, request, &draft, Runtime::Unavailable).is_err());
        assert!(serde_json::from_str::<Beat>(
            r#"{"kind":"hook","selection":"s2","text":"invented"}"#
        )
        .is_err());
    }

    #[test]
    fn native_preview_returns_separate_copy_and_validated_timeline_evidence() {
        let (mut plan, compiled, mut draft) = fixture();
        let no_request = WritingRequest::default();
        assert!(narration_review(&plan, &compiled, no_request)
            .unwrap()
            .is_none());
        draft.narration = Some(Proposal {
            after_selection: "s0".into(),
            text: "What changed?".into(),
            purpose: "Connect the earlier conditions to the outcome".into(),
            estimated_ms: 1200,
        });
        plan.writing = Some(draft);
        assert!(narration_review(&plan, &compiled, no_request).is_err());
        let request = WritingRequest {
            requested_story_beats: true,
            requested_original_copy: true,
        };
        let preview = narration_review(&plan, &compiled, request)
            .unwrap()
            .unwrap();
        assert_eq!(preview.label, "NEW NARRATION");
        assert_eq!(preview.text, "What changed?");
        assert_eq!(preview.insert_at_ms, 38_000);
        assert_eq!(preview.estimated_ms, 1200);
        assert_eq!(preview.available_ms, 3000);
        assert!(preview.status.contains("Draft only"));
        assert!(compiled.captions.iter().all(|cue| cue.text != preview.text));
    }

    #[test]
    fn proposed_bridge_needs_permission_and_measured_budget_without_changing_recorded_captions() {
        let (plan, compiled, mut draft) = fixture();
        draft.narration = Some(Proposal {
            after_selection: "s0".into(),
            text: "What changed?".into(),
            purpose: "Connect the old conditions to the outcome".into(),
            estimated_ms: 1200,
        });
        let mut request = WritingRequest {
            requested_story_beats: true,
            requested_original_copy: false,
        };
        let local = Runtime::LocalChatterbox(Voice::Stock("fixture-only"));
        assert!(prepare(&plan, &compiled, request, &draft, local).is_err());
        request.requested_original_copy = true;
        let unavailable = prepare(&plan, &compiled, request, &draft, Runtime::Unavailable)
            .unwrap()
            .narration
            .unwrap();
        assert_eq!(unavailable.status, Status::RuntimeUnavailable);
        assert!(unavailable.approval_key.is_none());
        let proposal = prepare(&plan, &compiled, request, &draft, local)
            .unwrap()
            .narration
            .unwrap();
        assert_eq!(proposal.label, "NEW NARRATION");
        assert_eq!(proposal.insert_at_ms, 38_000);
        assert_eq!(proposal.status, Status::AwaitingApproval);
        assert_eq!(compiled.actual_ms, 57_000);
        assert!(compiled
            .captions
            .iter()
            .all(|c| !c.text.contains("What changed?")));
        let key = proposal.approval_key.as_deref().unwrap();
        let receipt = |frames| RenderReceipt {
            approval_key: key,
            sample_frames: frames,
            sample_rate_hz: 48_000,
        };
        assert!(proposal.check_render(None, receipt(96_000)).is_err());
        assert!(unavailable
            .check_render(Some(key), receipt(96_000))
            .is_err());
        assert_eq!(
            proposal.check_render(Some(key), receipt(96_000)).unwrap(),
            2000
        );
        assert!(proposal.check_render(Some(key), receipt(144_001)).is_err());
        let changed = prepare(
            &plan,
            &compiled,
            request,
            &draft,
            Runtime::LocalChatterbox(Voice::Consented("other")),
        )
        .unwrap()
        .narration
        .unwrap();
        assert!(changed.check_render(Some(key), receipt(96_000)).is_err());
    }
}
