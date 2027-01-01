//! Retimes contiguous transcript words into readable source-caption groups.
use super::story_plan::{Compiled, Output, Plan, SourceWord, Transcript};
use crate::captions::{self, Cue, Track};
use std::collections::{BTreeMap, BTreeSet};

pub struct Derived {
    pub cues: Vec<Cue>,
    pub(super) timed_words: BTreeMap<String, Vec<SourceWord>>,
    /// Verbatim source text without artist corrections, keyed by cue ID.
    pub source_text: BTreeMap<String, String>,
    /// Corrections whose exact source spans are absent after this edit.
    pub unapplied_manual_ids: Vec<String>,
}

pub fn derive(
    plan: &Plan,
    compiled: &Compiled,
    transcript: &Transcript,
    manual: &BTreeMap<String, String>,
    max_words: usize,
    max_duration_ms: u64,
) -> Result<Derived, String> {
    transcript.validate()?;
    if plan.transcript_fingerprint != transcript.fingerprint
        || plan.selects.len() != compiled.cuts.len()
        || !(1..=64).contains(&max_words)
        || !(1..=30_000).contains(&max_duration_ms)
    {
        return Err("Caption grouping requires a matching cut and bounded limits".into());
    }
    let mut cues = Vec::new();
    let mut applied = BTreeSet::new();
    let mut source_text = BTreeMap::new();
    let mut timed_words = BTreeMap::new();
    if plan.outputs.contains(&Output::Captions) {
        let indices: BTreeMap<_, _> = transcript
            .words
            .iter()
            .enumerate()
            .map(|(i, word)| (word.id.as_str(), i))
            .collect();
        let mut previous_end = plan
            .graphics
            .iter()
            .find(|graphic| graphic.kind == Output::OpeningTitle)
            .map_or(0, |title| u64::from(title.seconds) * 1000);
        for (select, cut) in plan.selects.iter().zip(&compiled.cuts) {
            let first = *indices
                .get(select.first_word.as_str())
                .ok_or("Unknown first word")?;
            let last = *indices
                .get(select.last_word.as_str())
                .ok_or("Unknown last word")?;
            let selected = transcript
                .words
                .get(first..=last)
                .filter(|words| !words.is_empty())
                .ok_or("Invalid contiguous caption word range")?;
            let source_start = selected[0].start_ms;
            let source_end = selected[selected.len() - 1].end_ms;
            if transcript.source_at(first, last) != Some(cut.source_id.as_str())
                || cut.id != select.id
                || cut.source_start_ms != source_start
                || cut.source_end_ms != source_end
                || cut.timeline_end_ms.checked_sub(cut.timeline_start_ms)
                    != Some(source_end - source_start)
                || previous_end != cut.timeline_start_ms
                || cut.timeline_end_ms > compiled.actual_ms
                || cut.text != join_words(selected)
            {
                return Err(format!(
                    "Caption source or timeline binding changed for {}",
                    select.id
                ));
            }
            previous_end = cut.timeline_end_ms;
            let boundaries = group_ends(selected, max_words, max_duration_ms)?;
            let mut begin = 0;
            while begin < selected.len() {
                if cues.len() == 64 {
                    return Err("The retained speech requires more than 64 caption cues".into());
                }
                let end = boundaries[begin].ok_or("No bounded measured caption span")?;
                let words = &selected[begin..end];
                let last = &selected[end - 1];
                let id = format!(
                    "cue-{}",
                    crate::creative_knowledge::content_sha256(
                        format!(
                            "{}:{}:{}:{}",
                            transcript.fingerprint, select.id, words[0].id, last.id
                        )
                        .as_bytes()
                    )
                );
                let spoken = join_words(words);
                let text = match manual.get(&id) {
                    Some(corrected) => {
                        applied.insert(id.clone());
                        corrected.clone()
                    }
                    None => spoken.clone(),
                };
                source_text.insert(id.clone(), spoken);
                timed_words.insert(
                    id.clone(),
                    words
                        .iter()
                        .map(|word| SourceWord {
                            id: word.id.clone(),
                            text: word.text.clone(),
                            start_ms: cut.timeline_start_ms + word.start_ms - source_start,
                            end_ms: cut.timeline_start_ms + word.end_ms - source_start,
                        })
                        .collect(),
                );
                cues.push(Cue {
                    id,
                    start_ms: cut.timeline_start_ms + (words[0].start_ms - source_start),
                    end_ms: cut.timeline_start_ms + (last.end_ms - source_start),
                    text,
                });
                begin = end;
            }
        }
        if previous_end != compiled.actual_ms {
            return Err("Caption timeline no longer matches the compiled cut".into());
        }
    }
    captions::validate(&Track {
        cues: cues.clone(),
        ..Default::default()
    })?;
    Ok(Derived {
        cues,
        timed_words,
        source_text,
        unapplied_manual_ids: manual
            .keys()
            .filter(|id| !applied.contains(*id))
            .cloned()
            .collect(),
    })
}

fn join_words(words: &[SourceWord]) -> String {
    words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Find legal splits from the end first, so an eager split cannot strand a
/// zero-duration token. Among legal choices, favor a nearby sentence break.
fn group_ends(
    words: &[SourceWord],
    max_words: usize,
    max_duration_ms: u64,
) -> Result<Vec<Option<usize>>, String> {
    let mut next = vec![None; words.len()];
    for start in (0..words.len()).rev() {
        if words[start].start_ms == words[start].end_ms {
            continue;
        }
        let upper = (start + max_words).min(words.len());
        let legal = |end: usize| {
            let tail = &words[end - 1];
            tail.start_ms != tail.end_ms
                && tail.end_ms - words[start].start_ms <= max_duration_ms
                && (end == words.len() || next[end].is_some())
        };
        let longest = (start + 1..=upper).rev().find(|&end| legal(end));
        if let Some(longest) = longest {
            let near_end = longest.saturating_sub(2).max(start + 1);
            next[start] = (near_end..=longest)
                .rev()
                .find(|&end| {
                    legal(end)
                        && words[end - 1]
                            .text
                            .ends_with(['.', '!', '?', '。', '！', '？'])
                })
                .or(Some(longest));
        }
    }
    if next.first().is_none_or(Option::is_none) {
        return Err(
            "Retained speech cannot fit the caption limits using measured word boundaries".into(),
        );
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agents::story_plan::Select,
        language::{ResultData, Word},
    };

    fn fixture() -> (Transcript, Plan) {
        let words = [
            ("We", 1000, 1250),
            ("then", 1250, 1250),
            ("started.", 1250, 1500),
            ("Later.", 1500, 2000),
            ("They", 3000, 3250),
            ("arrived.", 3250, 3500),
            ("We", 3500, 3750),
            ("celebrated.", 3750, 4000),
        ]
        .into_iter()
        .map(|(text, start_ms, end_ms)| Word {
            text: text.into(),
            start_ms,
            end_ms,
        })
        .collect();
        let source = Transcript::from_results(
            "story-source".into(),
            "a".repeat(64),
            10_000,
            &[ResultData {
                cues: vec![Cue {
                    id: "source-cue".into(),
                    start_ms: 1000,
                    end_ms: 4000,
                    text: "We then started. Later. They arrived. We celebrated.".into(),
                }],
                words,
                language: "en".into(),
                model: "fixture".into(),
            }],
        )
        .unwrap();
        let select = |id: &str, first: usize, last: usize| Select {
            id: id.into(),
            first_word: source.words[first].id.clone(),
            last_word: source.words[last].id.clone(),
        };
        let plan = Plan {
            writing: None,
            version: 1,
            transcript_fingerprint: source.fingerprint.clone(),
            goal: "Sequence of events".into(),
            audience: "General".into(),
            target_ms: 2000,
            outputs: BTreeSet::from([Output::Cut, Output::Captions]),
            selects: vec![select("A", 0, 3), select("B", 4, 7)],
            title_counts_in_target: None,
            graphics: vec![],
        };
        (source, plan)
    }

    #[test]
    fn split_captions_keep_every_word_and_ripple_manual_correction() {
        let (source, mut plan) = fixture();
        let manual = BTreeMap::new();
        let compiled = plan
            .compile(&source, &plan.outputs, &manual, "draft")
            .unwrap();
        let before = derive(&plan, &compiled, &source, &manual, 3, 1000).unwrap();
        let text: Vec<_> = before.cues.iter().map(|cue| cue.text.as_str()).collect();
        assert_eq!(
            text,
            [
                "We then started.",
                "Later.",
                "They arrived.",
                "We celebrated."
            ]
        );
        let corrected_id = before.cues[2].id.clone();
        let stale_id = before.cues[1].id.clone();
        let manual = BTreeMap::from([
            (corrected_id.clone(), "They arrived!".into()),
            (stale_id.clone(), "Later that day.".into()),
        ]);

        plan.selects[0].last_word = source.words[2].id.clone();
        let compiled = plan
            .compile(&source, &plan.outputs, &manual, "draft")
            .unwrap();
        let after = derive(&plan, &compiled, &source, &manual, 3, 1000).unwrap();
        assert_eq!(after.cues.len(), 3);
        assert_eq!(after.cues[0].text, "We then started.");
        assert_eq!(after.cues[1].id, corrected_id);
        assert_eq!(after.cues[1].text, "They arrived!");
        assert_eq!(after.source_text[&corrected_id], "They arrived.");
        assert_eq!(after.cues[1].start_ms + 500, before.cues[2].start_ms);
        assert_eq!(after.cues[1].end_ms + 500, before.cues[2].end_ms);
        assert_eq!(after.cues[2].text, "We celebrated.");
        assert_eq!(after.unapplied_manual_ids, [stale_id]);
        assert!(!compiled.cuts[0].text.contains("Later"));
    }

    #[test]
    fn rejects_stale_timing_and_groups_that_cannot_keep_zero_duration_words() {
        let (source, plan) = fixture();
        let manual = BTreeMap::new();
        let mut compiled = plan
            .compile(&source, &plan.outputs, &manual, "draft")
            .unwrap();
        assert!(derive(&plan, &compiled, &source, &manual, 2, 1000).is_err());
        compiled.cuts[1].timeline_start_ms += 1;
        assert!(derive(&plan, &compiled, &source, &manual, 3, 1000).is_err());
    }
}
