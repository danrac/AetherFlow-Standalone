//! Measured audio finishing and advisory review over a locked story cut.
use super::story_plan::Cut;
use crate::creative::Operation;
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const EDGE_MS: u64 = 12;
const QUIET_PEAK: f32 = 0.055;
const QUIET_RMS: f32 = 0.018;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum EdgeEvidence {
    Measured { peak: f32, rms: f32 },
    ClipTooShort,
    Unavailable,
}
impl EdgeEvidence {
    fn quiet(self) -> bool {
        matches!(self, Self::Measured { peak, rms } if peak <= QUIET_PEAK && rms <= QUIET_RMS)
    }

    fn summary(self) -> String {
        match self {
            Self::Measured { peak, rms } => format!("peak {peak:.3}, RMS {rms:.3}"),
            Self::ClipTooShort => "clip too short for an edge check".into(),
            Self::Unavailable => "measurement unavailable".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionAlternative {
    KeepHardCut,
    QuietEdgeRampCandidate,
    RelatedCutawayRequiresBroll,
    AudioOverlapRequiresVerifiedHandles,
}
impl TransitionAlternative {
    pub fn guidance(self) -> &'static str {
        match self {
            Self::KeepHardCut => "Listen across the join. Keep the hard cut if the speech is clear.",
            Self::QuietEdgeRampCandidate => {
                "Both retained edges are quiet. A short audio-only ramp is a finishing option."
            }
            Self::RelatedCutawayRequiresBroll => {
                "If the picture jump distracts and relevant B-roll is available, consider a cutaway over the existing audio."
            }
            Self::AudioOverlapRequiresVerifiedHandles => {
                "Consider overlapping audio only after verifying source handles and checking that speech stays intact. The retained-edge scan does not verify handles."
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionFinding {
    pub timeline_ms: u64,
    pub outgoing_source_id: String,
    pub incoming_source_id: String,
    pub outgoing_source_end_ms: u64,
    pub incoming_source_start_ms: u64,
    pub window_ms: u64,
    pub outgoing: EdgeEvidence,
    pub incoming: EdgeEvidence,
    pub alternatives: Vec<TransitionAlternative>,
}
impl TransitionFinding {
    fn new(left: &Cut, right: &Cut, outgoing: EdgeEvidence, incoming: EdgeEvidence) -> Self {
        let mut alternatives = vec![TransitionAlternative::KeepHardCut];
        if outgoing.quiet() && incoming.quiet() {
            alternatives.push(TransitionAlternative::QuietEdgeRampCandidate);
        }
        alternatives.extend([
            TransitionAlternative::RelatedCutawayRequiresBroll,
            TransitionAlternative::AudioOverlapRequiresVerifiedHandles,
        ]);
        Self {
            timeline_ms: right.timeline_start_ms,
            outgoing_source_id: left.source_id.clone(),
            incoming_source_id: right.source_id.clone(),
            outgoing_source_end_ms: left.source_end_ms,
            incoming_source_start_ms: right.source_start_ms,
            window_ms: EDGE_MS,
            outgoing,
            incoming,
            alternatives,
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "{} ms timeline cut · {} at {} ms → {} at {} ms · {} ms audio edges · outgoing {} · incoming {}.",
            self.timeline_ms, self.outgoing_source_id,
            self.outgoing_source_end_ms, self.incoming_source_id,
            self.incoming_source_start_ms,
            self.window_ms,
            self.outgoing.summary(),
            self.incoming.summary(),
        )
    }
}

#[derive(Debug)]
pub(super) struct Finished {
    pub operations: Vec<Operation>,
    pub notes: Vec<String>,
    pub findings: Vec<TransitionFinding>,
}

fn measured_edge(data: &[u8]) -> EdgeEvidence {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Measurement {
        peak: f32,
        rms: f32,
        frames: u32,
        channels: u32,
        sample_rate: u32,
    }
    let Ok(report) = serde_json::from_slice::<Measurement>(data) else {
        return EdgeEvidence::Unavailable;
    };
    let expected_frames = f64::from(report.sample_rate) * EDGE_MS as f64 / 1000.;
    if !report.peak.is_finite()
        || !report.rms.is_finite()
        || report.rms < 0.
        || report.rms > report.peak
        || !(8_000..=192_000).contains(&report.sample_rate)
        || !(1..=16).contains(&report.channels)
        || f64::from(report.frames) < expected_frames.floor()
        || f64::from(report.frames) > expected_frames.ceil() + 1.
    {
        return EdgeEvidence::Unavailable;
    }
    EdgeEvidence::Measured {
        peak: report.peak,
        rms: report.rms,
    }
}

fn measure(path: &Path, clip: &Cut, outgoing: bool) -> EdgeEvidence {
    if clip.source_end_ms.saturating_sub(clip.source_start_ms) <= EDGE_MS * 2 {
        return EdgeEvidence::ClipTooShort;
    }
    let Some(path) = path.to_str() else {
        return EdgeEvidence::Unavailable;
    };
    let (begin, end) = if outgoing {
        (clip.source_end_ms - EDGE_MS, clip.source_end_ms)
    } else {
        (clip.source_start_ms, clip.source_start_ms + EDGE_MS)
    };
    crate::media::run_helper(&[
        "story-audio-edge".into(),
        path.into(),
        begin.to_string(),
        end.to_string(),
    ])
    .map_or(EdgeEvidence::Unavailable, |pcm| measured_edge(&pcm))
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Audio review cancelled".into());
    }
    Ok(())
}

fn inspect_join(
    paths: &std::collections::BTreeMap<String, std::path::PathBuf>,
    left: &Cut,
    right: &Cut,
    cancel: &AtomicBool,
) -> Result<Option<TransitionFinding>, String> {
    check_cancel(cancel)?;
    if left.source_id == right.source_id && left.source_end_ms == right.source_start_ms {
        return Ok(None);
    }
    let outgoing = measure(
        paths
            .get(&left.source_id)
            .ok_or("Outgoing source missing")?,
        left,
        true,
    );
    check_cancel(cancel)?;
    let incoming = measure(
        paths
            .get(&right.source_id)
            .ok_or("Incoming source missing")?,
        right,
        false,
    );
    check_cancel(cancel)?;
    Ok(Some(TransitionFinding::new(
        left, right, outgoing, incoming,
    )))
}

/// Review discontinuous source joins in timeline order. This path creates no
/// commands, verifies no external handles and does not inspect B-roll.
pub fn review(
    paths: &std::collections::BTreeMap<String, std::path::PathBuf>,
    cuts: &[Cut],
    cancel: &AtomicBool,
) -> Result<Vec<TransitionFinding>, String> {
    check_cancel(cancel)?;
    let mut findings = Vec::new();
    for pair in cuts.windows(2) {
        if let Some(finding) = inspect_join(paths, &pair[0], &pair[1], cancel)? {
            findings.push(finding);
        }
    }
    Ok(findings)
}

pub(super) fn finish(
    paths: &std::collections::BTreeMap<String, std::path::PathBuf>,
    cuts: &[Cut],
    namespace: &str,
    cancel: &AtomicBool,
) -> Result<Finished, String> {
    check_cancel(cancel)?;
    let mut result = Finished {
        operations: vec![],
        notes: vec![],
        findings: vec![],
    };
    let mut fades = vec![(0, 0); cuts.len()];
    for (i, pair) in cuts.windows(2).enumerate() {
        let join_ms = pair[1].timeline_start_ms;
        let Some(finding) = inspect_join(paths, &pair[0], &pair[1], cancel)? else {
            result.notes.push(format!(
                "{join_ms} ms: continuous source audio. Kept the join."
            ));
            continue;
        };
        // Applying only one side could introduce a new jump into speech.
        if finding.outgoing.quiet() && finding.incoming.quiet() {
            fades[i].1 = EDGE_MS as u8;
            fades[i + 1].0 = EDGE_MS as u8;
            result.notes.push(format!(
                "{join_ms} ms: 12 ms audio-only ramps over measured quiet edges."
            ));
        } else {
            result.notes.push(format!("{join_ms} ms: hard cut retained. Review by ear; the native check could not establish quiet edges on both sides."));
            result.findings.push(finding);
        }
    }
    for (cut, (fade_in_ms, fade_out_ms)) in cuts.iter().zip(fades) {
        if fade_in_ms != 0 || fade_out_ms != 0 {
            result.operations.push(Operation::AudioMicrofade {
                layer: format!("{namespace}-{}", cut.id),
                fade_in_ms,
                fade_out_ms,
            });
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(peak: f32, rms: f32, frames: u32) -> EdgeEvidence {
        measured_edge(
            &serde_json::to_vec(&serde_json::json!({
                "peak": peak, "rms": rms, "frames": frames, "channels": 2, "sampleRate": 48000
            }))
            .unwrap(),
        )
    }

    #[test]
    fn retained_edge_requires_complete_finite_original_channel_measurement() {
        assert!(edge(0.02, 0.01, 576).quiet());
        assert!(!edge(0.1, 0.01, 576).quiet());
        assert_eq!(edge(0.02, 0.01, 575), EdgeEvidence::Unavailable);
        assert_eq!(edge(0.01, 0.02, 576), EdgeEvidence::Unavailable);
        assert_eq!(measured_edge(b"{}"), EdgeEvidence::Unavailable);
    }

    fn cut(source_start_ms: u64, timeline_start_ms: u64) -> Cut {
        Cut {
            source_id: "interview".into(),
            id: timeline_start_ms.to_string(),
            source_start_ms,
            source_end_ms: source_start_ms + 200,
            timeline_start_ms,
            timeline_end_ms: timeline_start_ms + 200,
            text: String::new(),
        }
    }

    #[test]
    fn retained_hard_cut_separates_broll_and_unverified_audio_handles() {
        let left = cut(150, 0);
        let right = cut(800, 200);
        let quiet = edge(0.01, 0.01, 576);
        let loud = edge(0.3, 0.3, 576);
        let finding = TransitionFinding::new(&left, &right, quiet, loud);
        assert_eq!(finding.timeline_ms, 200);
        assert_eq!(
            (
                finding.outgoing_source_end_ms,
                finding.incoming_source_start_ms
            ),
            (350, 800)
        );
        assert_eq!(
            finding.alternatives,
            [
                TransitionAlternative::KeepHardCut,
                TransitionAlternative::RelatedCutawayRequiresBroll,
                TransitionAlternative::AudioOverlapRequiresVerifiedHandles,
            ]
        );
        assert!(TransitionFinding::new(&left, &right, quiet, quiet)
            .alternatives
            .contains(&TransitionAlternative::QuietEdgeRampCandidate));
    }

    #[test]
    fn review_skips_continuous_source_and_honors_cancellation() {
        let cuts = [cut(150, 0), cut(350, 200)];
        let cancel = AtomicBool::new(false);
        assert!(review(&Default::default(), &cuts, &cancel)
            .unwrap()
            .is_empty());
        let mut separate = cuts.clone();
        separate[1].source_id = "other-clip".into();
        assert!(review(&Default::default(), &separate, &cancel)
            .err()
            .unwrap()
            .contains("Outgoing source"));
        cancel.store(true, Ordering::Release);
        assert!(review(&Default::default(), &cuts, &cancel).is_err());
    }
}
