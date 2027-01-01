//! Measured alternatives for an otherwise valid, duration-rejected source cut.
//! The reasoner may decline all choices. A selected plan still goes through
//! normal story validation, scratch preview and explicit artist approval.
use super::{
    story_plan::{Compiled, Cut, Output, Plan, Select, Transcript},
    work_order::DurationPolicy,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alternative {
    pub id: String,
    pub description: String,
    pub actual_ms: u64,
    pub budgeted_ms: u64,
    pub verbatim: String,
    #[serde(skip)]
    pub plan: Plan,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Choice {
    pub candidate_id: String,
    pub reason: String,
}
impl Choice {
    pub fn parse(value: serde_json::Value) -> Result<Self, String> {
        let choice: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if choice.reason.trim().is_empty()
            || choice.reason.len() > 1024
            || choice.candidate_id.len() > 32
        {
            return Err(
                "Choose one native alternative or none, with a bounded semantic reason".into(),
            );
        }
        Ok(choice)
    }
}
pub fn choice_schema(alternatives: &[Alternative]) -> serde_json::Value {
    let ids = alternatives
        .iter()
        .map(|a| a.id.as_str())
        .chain(std::iter::once("none"))
        .collect::<Vec<_>>();
    serde_json::json!({"type":"object","additionalProperties":false,"required":["candidateId","reason"],"properties":{"candidateId":{"enum":ids},"reason":{"type":"string","minLength":1,"maxLength":1024}}})
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Segment {
    source_id: String,
    first_word: String,
    last_word: String,
    start_ms: u64,
    end_ms: u64,
    verbatim_words: Vec<String>,
}

fn citation(cut: &Cut) -> String {
    let excerpt = cut.text.chars().take(120).collect::<String>();
    let more = if excerpt.len() < cut.text.len() {
        "…"
    } else {
        ""
    };
    format!(
        "{} ({} {}–{}ms) “{}{}”",
        cut.id, cut.source_id, cut.source_start_ms, cut.source_end_ms, excerpt, more
    )
}

fn sentence_end(word: &str) -> bool {
    word.trim()
        .trim_end_matches(['"', '\'', ')', ']'])
        .ends_with(['.', '?', '!'])
}

// Planning segments may also end at the word cap or end of input. Never
// insert a fragment from either side of a forced split.
fn unused_sentences(transcript: &Transcript, original: &[Cut]) -> Option<Vec<Segment>> {
    let mut view = transcript.planning_view().ok()?;
    let segments: Vec<Segment> = serde_json::from_value(view["segments"].take()).ok()?;
    let mut complete_start = true;
    let mut seen = BTreeSet::new();
    let spoken = original
        .iter()
        .map(|c| c.text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    Some(
        segments
            .into_iter()
            .filter(|segment| {
                let start = complete_start;
                complete_start = segment
                    .verbatim_words
                    .last()
                    .is_some_and(|w| sentence_end(w));
                if !start
                    || !complete_start
                    || original.iter().any(|c| {
                        segment.source_id == c.source_id
                            && segment.start_ms < c.source_end_ms
                            && c.source_start_ms < segment.end_ms
                    })
                {
                    return false;
                }
                let text = segment.verbatim_words.join(" ").to_lowercase();
                text.len() <= 4096
                    && !spoken.contains(&text)
                    && seen.insert(text)
                    && transcript
                        .words
                        .iter()
                        .find(|w| w.id == segment.first_word)
                        .is_some_and(|w| w.end_ms > w.start_ms)
            })
            .collect(),
    )
}

// Exact whole-select subset fit. At most 31 rows × 120001 millisecond
// columns × two bytes. A cell holds the smallest script cost for that time,
// counting one separator per cut (the final one is refunded). Each row may
// use a cut only once. Keep endpoint choices separate for narrative variety.
fn subset_masks(
    cuts: &[Cut],
    target: u64,
    policy: DurationPolicy,
    title_charge: u64,
    anchors: u32,
) -> Vec<u32> {
    if cuts.len() < 2 || title_charge >= target {
        return vec![];
    }
    let last = cuts.len() - 1;
    let limit = (target - title_charge) as usize;
    let duration = |i: usize| (cuts[i].source_end_ms - cuts[i].source_start_ms) as usize;
    let bytes = |i: usize| (cuts[i].text.len() + 1) as u16;
    let mut best = vec![vec![u16::MAX; limit + 1]; last];
    best[0][0] = 0;
    for i in 1..last {
        let (earlier, current) = best.split_at_mut(i);
        let prev = &earlier[i - 1];
        let row = &mut current[0];
        // An anchor has no omit branch. Its time and bytes are mandatory
        // even when many unanchored subsets would otherwise fit better.
        if anchors & (1 << i) == 0 {
            row.copy_from_slice(prev);
        }
        let time = duration(i);
        let cost = bytes(i);
        for ms in time..=limit {
            row[ms] = row[ms].min(prev[ms - time].saturating_add(cost));
        }
    }

    let mut pool = Vec::new();
    let last_bit = 1_u32 << last;
    for endpoints in [1 | last_bit, 1, last_bit, 0] {
        if anchors & (1 | last_bit) & !endpoints != 0 {
            continue;
        }
        let mut fixed = 0;
        let mut fixed_bytes = 0;
        for i in [0, last] {
            if endpoints & (1 << i) != 0 {
                fixed += duration(i);
                fixed_bytes += bytes(i);
            }
        }
        if fixed > limit || fixed_bytes > 4097 {
            continue;
        }
        let available = 4097 - fixed_bytes;
        // Sums are visited closest to the target first. Each pushed branch
        // has a verified completion, so only a bounded number of paths unfold.
        let mut left = 12;
        for total in (fixed.max(1)..=limit).rev() {
            let remaining = total - fixed;
            if best[last - 1][remaining] > available {
                continue;
            }
            if policy.check(target, title_charge + total as u64).is_err() {
                break;
            }
            let mut stack = vec![(last - 1, remaining, available, endpoints)];
            while let Some((i, ms, room, mask)) = stack.pop() {
                if i == 0 {
                    pool.push((mask, total));
                    left -= 1;
                    if left == 0 {
                        break;
                    }
                    continue;
                }
                if anchors & (1 << i) == 0 && best[i - 1][ms] <= room {
                    stack.push((i - 1, ms, room, mask));
                }
                let time = duration(i);
                let cost = bytes(i);
                if ms >= time && room >= cost && best[i - 1][ms - time] <= room - cost {
                    stack.push((i - 1, ms - time, room - cost, mask | (1 << i)));
                }
            }
            if left == 0 {
                break;
            }
        }
    }
    // Offer different retained speech sets even when many have equal length.
    // Proximity breaks ties. The reasoner can decline every proposed fit.
    let mut result: Vec<u32> = Vec::new();
    while !pool.is_empty() && result.len() < 12 {
        let mut index = 0;
        let mut score = (0, 0);
        for (i, &(mask, total)) in pool.iter().enumerate() {
            let distance = result
                .iter()
                .map(|&m| (mask ^ m).count_ones())
                .min()
                .unwrap_or(0);
            if (distance, total) > score {
                index = i;
                score = (distance, total);
            }
        }
        result.push(pool.remove(index).0);
    }
    result
}

/// Turn an editorial draft into a pool of premeasured whole excerpts.
/// Split broad unanchored selections on sentence boundaries so the fit search
/// can keep their useful parts. Speaker anchors retain their entire span.
pub fn fit_editorial_draft(
    plan: &Plan,
    transcript: &Transcript,
    requested: &BTreeSet<Output>,
    target_ms: u64,
    policy: DurationPolicy,
) -> Vec<Alternative> {
    let whole = alternatives(plan, transcript, requested, target_ms, policy);
    if !whole.is_empty() {
        return whole;
    }
    let Ok(measured) = plan.measure(transcript, requested) else {
        return vec![];
    };
    if plan.writing.is_some() {
        return vec![];
    }
    if measured.budgeted_ms < target_ms {
        return fill_from_neighboring_sentences(
            plan,
            transcript,
            requested,
            target_ms,
            policy,
            &measured.cuts,
        );
    }
    let Ok(mut view) = transcript.planning_view() else {
        return vec![];
    };
    let Ok(segments) = serde_json::from_value::<Vec<Segment>>(view["segments"].take()) else {
        return vec![];
    };
    let anchors = plan
        .graphics
        .iter()
        .filter_map(|g| g.selection.as_deref())
        .collect::<BTreeSet<_>>();
    let mut reserved = plan
        .selects
        .iter()
        .map(|s| s.id.clone())
        .collect::<BTreeSet<_>>();
    let mut sequence = 0;
    let mut pool = plan.clone();
    pool.selects.clear();
    for (i, (select, cut)) in plan.selects.iter().zip(&measured.cuts).enumerate() {
        let slots = 32 - pool.selects.len() - (plan.selects.len() - i - 1);
        let mut first_word = select.first_word.clone();
        if !anchors.contains(select.id.as_str()) {
            for segment in segments
                .windows(2)
                .filter(|pair| {
                    pair[0].source_id == cut.source_id
                        && pair[1].source_id == cut.source_id
                        && pair[0].end_ms > cut.source_start_ms
                        && pair[1].start_ms < cut.source_end_ms
                        && pair[0]
                            .verbatim_words
                            .last()
                            .is_some_and(|w| sentence_end(w))
                })
                .take(slots - 1)
            {
                let id = loop {
                    sequence += 1;
                    let id = format!("fit-{sequence}");
                    if reserved.insert(id.clone()) {
                        break id;
                    }
                };
                pool.selects.push(Select {
                    id,
                    first_word,
                    last_word: segment[0].last_word.clone(),
                });
                first_word = segment[1].first_word.clone();
            }
        }
        pool.selects.push(Select {
            id: select.id.clone(),
            first_word,
            last_word: select.last_word.clone(),
        });
    }
    if let Ok(compiled) = pool.compile(transcript, requested, &Default::default(), "story") {
        if let Ok(budgeted_ms) = compiled.budgeted_ms(&pool) {
            let verbatim = compiled
                .cuts
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if verbatim.len() <= 4096
                && policy.check(target_ms, budgeted_ms).is_ok()
                && super::editorial_handoff::prepare(&pool, &compiled).is_ok()
            {
                return vec![Alternative {
                    id: "alt-1".into(),
                    description: "Keep the proposed speech with sentence-boundary cut points"
                        .into(),
                    actual_ms: compiled.actual_ms,
                    budgeted_ms,
                    verbatim,
                    plan: pool,
                }];
            }
        }
    }
    let split = alternatives(&pool, transcript, requested, target_ms, policy);
    if !split.is_empty() {
        return split;
    }
    let swapped =
        swap_unanchored_excerpt(plan, transcript, requested, target_ms, policy, &measured);
    if !swapped.is_empty() || plan.graphics.is_empty() {
        return swapped;
    }
    fill_under_budget_subsets(plan, transcript, requested, target_ms, policy, &measured)
}

/// Replace one removable beat with shorter nearby source context when no
/// whole-excerpt subset or sentence split can reach the duration band.
fn swap_unanchored_excerpt(
    plan: &Plan,
    transcript: &Transcript,
    requested: &BTreeSet<Output>,
    target_ms: u64,
    policy: DurationPolicy,
    measured: &super::story_plan::Measured,
) -> Vec<Alternative> {
    let mut removable = measured
        .cuts
        .iter()
        .enumerate()
        .filter_map(|(index, cut)| {
            let anchored = plan
                .graphics
                .iter()
                .any(|g| g.selection.as_deref() == Some(&cut.id));
            let remaining = measured.budgeted_ms - (cut.source_end_ms - cut.source_start_ms);
            (!anchored && remaining < target_ms)
                .then_some((target_ms.saturating_sub(remaining), index))
        })
        .collect::<Vec<_>>();
    removable.sort_unstable();
    let mut results = Vec::new();
    let mut scripts = BTreeSet::new();
    for (_, index) in removable.into_iter().take(6) {
        let mut retained = plan.clone();
        let removed = retained.selects.remove(index);
        if retained.selects.is_empty() {
            continue;
        }
        for mut option in alternatives(&retained, transcript, requested, target_ms, policy) {
            if scripts.insert(option.verbatim.clone()) {
                option.id = format!("alt-{}", results.len() + 1);
                option.description = format!(
                    "Replace excerpt {} with shorter source context. {}",
                    removed.id, option.description
                );
                results.push(option);
                if results.len() == 6 {
                    return results;
                }
            }
        }
    }
    results
}

/// A large overrun may need more than one removal. Start from the closest
/// anchored subsets, and offer only candidates that refill the duration band.
fn fill_under_budget_subsets(
    plan: &Plan,
    transcript: &Transcript,
    requested: &BTreeSet<Output>,
    target_ms: u64,
    policy: DurationPolicy,
    measured: &super::story_plan::Measured,
) -> Vec<Alternative> {
    if policy != DurationPolicy::Target {
        return vec![];
    }
    let title_charge = if plan.title_counts_in_target == Some(true) {
        measured.cuts[0].timeline_start_ms
    } else {
        0
    };
    let anchors = measured.cuts.iter().enumerate().fold(0, |mask, (i, cut)| {
        if plan
            .graphics
            .iter()
            .any(|g| g.selection.as_deref() == Some(&cut.id))
        {
            mask | (1 << i)
        } else {
            mask
        }
    });
    let mut masks = subset_masks(
        &measured.cuts,
        target_ms,
        DurationPolicy::Maximum,
        title_charge,
        anchors,
    );
    let total = |mask: u32| {
        title_charge
            + measured
                .cuts
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, cut)| cut.source_end_ms - cut.source_start_ms)
                .sum::<u64>()
    };
    masks.sort_by_key(|mask| std::cmp::Reverse(total(*mask)));
    let mut results = Vec::new();
    let mut scripts = BTreeSet::new();
    for mask in masks.into_iter().take(6) {
        if policy.check(target_ms, total(mask)).is_ok() {
            continue;
        }
        let mut retained = plan.clone();
        let cuts = measured
            .cuts
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, cut)| cut.clone())
            .collect::<Vec<_>>();
        retained.selects = plan
            .selects
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, select)| select.clone())
            .collect();
        let mut offers = alternatives(&retained, transcript, requested, target_ms, policy);
        if offers.is_empty() {
            offers = fill_from_neighboring_sentences(
                &retained, transcript, requested, target_ms, policy, &cuts,
            );
        }
        for mut offer in offers.into_iter().take(2) {
            if scripts.insert(offer.verbatim.clone()) {
                offer.id = format!("alt-{}", results.len() + 1);
                offer.description = format!(
                    "Keep the anchored story beats and fit nearby source context. {}",
                    offer.description
                );
                results.push(offer);
                if results.len() == 6 {
                    return results;
                }
            }
        }
    }
    results
}

/// Keep the drafted story beats in their chosen order. Offer nearby unused
/// complete sentences as optional context rather than inventing filler.
fn fill_from_neighboring_sentences(
    plan: &Plan,
    transcript: &Transcript,
    requested: &BTreeSet<Output>,
    target_ms: u64,
    policy: DurationPolicy,
    cuts: &[Cut],
) -> Vec<Alternative> {
    let Some(additions) = unused_sentences(transcript, cuts) else {
        return vec![];
    };
    let mut near = additions
        .into_iter()
        .filter_map(|segment| {
            let (index, cut) = cuts
                .iter()
                .enumerate()
                .filter(|(_, cut)| cut.source_id == segment.source_id)
                .min_by_key(|(_, cut)| {
                    (segment.start_ms.saturating_sub(cut.source_end_ms))
                        .max(cut.source_start_ms.saturating_sub(segment.end_ms))
                })?;
            let before = segment.end_ms <= cut.source_start_ms;
            let distance = if before {
                cut.source_start_ms - segment.end_ms
            } else {
                segment.start_ms - cut.source_end_ms
            };
            Some((distance, index + usize::from(!before), segment))
        })
        .collect::<Vec<_>>();
    near.sort_by_key(|(distance, _, segment)| (*distance, segment.start_ms));
    near.truncate(32 - plan.selects.len());
    near.sort_by_key(|(_, insert_at, segment)| (*insert_at, segment.start_ms));

    let mut pool = plan.clone();
    let required = plan
        .selects
        .iter()
        .map(|s| s.id.as_str())
        .collect::<BTreeSet<_>>();
    let mut id = 0;
    for (offset, (_, index, segment)) in near.into_iter().enumerate() {
        let select_id = loop {
            id += 1;
            let select_id = format!("context-{id}");
            if !required.contains(select_id.as_str()) {
                break select_id;
            }
        };
        pool.selects.insert(
            index + offset,
            Select {
                id: select_id,
                first_word: segment.first_word,
                last_word: segment.last_word,
            },
        );
    }
    alternatives_with_required(&pool, transcript, requested, target_ms, policy, &required)
}

/// Offer only strictly shorter subsets of the approved selects. Graphic
/// treatments, source bounds, and the order of surviving speech are frozen.
pub fn shorten_approved(
    approved: &Plan,
    transcript: &Transcript,
    target_ms: u64,
    policy: DurationPolicy,
) -> Result<Vec<Alternative>, String> {
    let mut plan = approved.clone();
    plan.target_ms = target_ms;
    let original = approved.measure(transcript, &approved.outputs)?;
    if !(1..original.budgeted_ms).contains(&target_ms)
        || plan
            .writing
            .as_ref()
            .is_some_and(|writing| writing.narration.is_some())
    {
        return Err("Choose a duration below the measured approved cut. This revision supports an edit made from retained speech without added narration.".into());
    }
    let title_charge = if plan.title_counts_in_target == Some(true) {
        original.cuts[0].timeline_start_ms
    } else {
        0
    };
    let mut anchors = 0;
    for anchor in plan
        .graphics
        .iter()
        .filter_map(|graphic| graphic.selection.as_ref())
    {
        let index = plan
            .selects
            .iter()
            .position(|select| &select.id == anchor)
            .ok_or("The approved graphic no longer has a source anchor.")?;
        anchors |= 1_u32 << index;
    }
    if let Some(writing) = &plan.writing {
        use super::editorial_writing::BeatKind;
        for kind in [BeatKind::Hook, BeatKind::Context, BeatKind::Payoff] {
            let mut beats = writing.beats.iter().filter(|beat| beat.kind == kind);
            if let Some(beat) = beats.next().filter(|_| beats.next().is_none()) {
                let index = plan
                    .selects
                    .iter()
                    .position(|select| select.id == beat.selection)
                    .ok_or("An approved story beat no longer has a source selection.")?;
                anchors |= 1_u32 << index;
            }
        }
    }
    let original_sources: BTreeSet<_> = original.cuts.iter().map(|cut| &cut.source_id).collect();
    let mut offers = Vec::new();
    for mask in subset_masks(&original.cuts, target_ms, policy, title_charge, anchors) {
        let mut candidate = plan.clone();
        let retained = |index| mask & (1_u32 << index) != 0;
        // A prompt-length split inside one spoken sentence is not an edit handle.
        if original.cuts.windows(2).enumerate().any(|(i, pair)| {
            retained(i) != retained(i + 1)
                && pair[0].source_id == pair[1].source_id
                && pair[0].source_end_ms == pair[1].source_start_ms
                && !sentence_end(&pair[0].text)
        }) {
            continue;
        }
        candidate.selects = plan
            .selects
            .iter()
            .enumerate()
            .filter(|(i, _)| retained(*i))
            .map(|(_, select)| select.clone())
            .collect();
        if let Some(writing) = &mut candidate.writing {
            writing.beats.retain(|beat| {
                candidate
                    .selects
                    .iter()
                    .any(|select| select.id == beat.selection)
            });
        }
        let Ok(compiled) =
            candidate.compile(transcript, &plan.outputs, &Default::default(), "story")
        else {
            continue;
        };
        let budgeted_ms = compiled.budgeted_ms(&candidate)?;
        let sources: BTreeSet<_> = compiled.cuts.iter().map(|cut| &cut.source_id).collect();
        let writing = super::editorial_roles::WritingRequest {
            requested_story_beats: approved
                .writing
                .as_ref()
                .is_some_and(|draft| !draft.beats.is_empty()),
            requested_original_copy: false,
        };
        if sources != original_sources
            || policy.check(target_ms, budgeted_ms).is_err()
            || super::editorial_handoff::prepare(&candidate, &compiled).is_err()
            || super::editorial_writing::prepare(
                &candidate,
                &compiled,
                writing,
                candidate
                    .writing
                    .as_ref()
                    .unwrap_or(&super::editorial_writing::Draft::default()),
                super::editorial_writing::Runtime::Unavailable,
            )
            .is_err()
        {
            continue;
        }
        let verbatim = compiled
            .cuts
            .iter()
            .map(|cut| cut.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        offers.push(Alternative {
            id: format!("alt-{}", offers.len() + 1),
            description: compiled
                .cuts
                .iter()
                .map(citation)
                .collect::<Vec<_>>()
                .join(" · "),
            actual_ms: compiled.actual_ms,
            budgeted_ms,
            verbatim,
            plan: candidate,
        });
        if offers.len() == 6 {
            break;
        }
    }
    if offers.is_empty() {
        return Err(format!("No measured subset of whole approved selects fits the requested {target_ms} ms while retaining the source set, speaker anchors, and approved story beats. The approved edit was preserved."));
    }
    Ok(offers)
}

/// Preserve sentence fragments that already meet at a contiguous source boundary.
pub fn validate_reordered_joins(before: &[Cut], after: &[Cut]) -> Result<(), String> {
    for pair in before.windows(2) {
        if pair[0].source_id == pair[1].source_id
            && pair[0].source_end_ms == pair[1].source_start_ms
            && !sentence_end(&pair[0].text)
            && !after
                .windows(2)
                .any(|other| other[0].id == pair[0].id && other[1].id == pair[1].id)
        {
            return Err("The proposed order would split a contiguous spoken sentence.".into());
        }
    }
    Ok(())
}

/// Move existing cues by the retained source offsets. Retain an audio ramp
/// only where both sides of that exact approved join survive.
pub fn retime_approved(
    before: &[Cut],
    after: &[Cut],
    cues: &[crate::captions::Cue],
    fades: &mut BTreeMap<String, [u8; 2]>,
) -> Result<Vec<crate::captions::Cue>, String> {
    if cues.iter().any(|cue| {
        !before
            .iter()
            .any(|cut| cue.start_ms >= cut.timeline_start_ms && cue.end_ms <= cut.timeline_end_ms)
    }) {
        return Err("An approved caption crosses its source cut. A timing revision cannot preserve it automatically.".into());
    }
    let mut retimed = Vec::new();
    for (i, cut) in after.iter().enumerate() {
        let old_index = before
            .iter()
            .position(|old| {
                old.id == cut.id
                    && old.source_id == cut.source_id
                    && old.source_start_ms == cut.source_start_ms
                    && old.source_end_ms == cut.source_end_ms
            })
            .ok_or("A timing revision changed an approved source range.")?;
        let old = &before[old_index];
        retimed.extend(
            cues.iter()
                .filter(|cue| {
                    cue.start_ms >= old.timeline_start_ms && cue.end_ms <= old.timeline_end_ms
                })
                .cloned()
                .map(|mut cue| {
                    cue.start_ms = cut.timeline_start_ms + (cue.start_ms - old.timeline_start_ms);
                    cue.end_ms = cut.timeline_start_ms + (cue.end_ms - old.timeline_start_ms);
                    cue
                }),
        );
        if let Some(ramp) = fades.get_mut(&cut.id) {
            let same_join = |old: Option<&Cut>, new: Option<&Cut>| {
                old.zip(new).is_some_and(|(old, new)| old.id == new.id)
            };
            if !same_join(
                old_index.checked_sub(1).and_then(|j| before.get(j)),
                i.checked_sub(1).and_then(|j| after.get(j)),
            ) {
                ramp[0] = 0;
            }
            if !same_join(before.get(old_index + 1), after.get(i + 1)) {
                ramp[1] = 0;
            }
        }
    }
    fades.retain(|id, ramp| *ramp != [0, 0] && after.iter().any(|cut| &cut.id == id));
    Ok(retimed)
}

pub fn alternatives(
    plan: &Plan,
    transcript: &Transcript,
    requested: &BTreeSet<Output>,
    target_ms: u64,
    policy: DurationPolicy,
) -> Vec<Alternative> {
    alternatives_with_required(
        plan,
        transcript,
        requested,
        target_ms,
        policy,
        &BTreeSet::new(),
    )
}

fn alternatives_with_required(
    plan: &Plan,
    transcript: &Transcript,
    requested: &BTreeSet<Output>,
    target_ms: u64,
    policy: DurationPolicy,
    required: &BTreeSet<&str>,
) -> Vec<Alternative> {
    if plan.writing.is_some()
        || plan.target_ms != target_ms
        || !(1..=120_000).contains(&target_ms)
        || plan.selects.len() > 32
        || &plan.outputs != requested
    {
        return vec![];
    }

    let compile = |p: &Plan| p.compile(transcript, requested, &Default::default(), "story");
    let Ok(original) = plan.measure(transcript, requested) else {
        return vec![];
    };
    let total = original.budgeted_ms;
    let already_fits = policy.check(target_ms, total).is_ok();
    if already_fits && required.is_empty() {
        return vec![];
    }
    let mut offers = Vec::new();
    let mut attempts = 0;
    let mut distinct = BTreeSet::new();
    let mut offer = |candidate: Plan, describe: &dyn Fn(&Compiled) -> String| {
        attempts += 1;
        if let Ok(verified) = compile(&candidate) {
            let verbatim = verified
                .cuts
                .iter()
                .map(|cut| cut.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let Ok(budgeted) = verified.budgeted_ms(&candidate) else {
                return attempts >= 12;
            };
            if verbatim.len() <= 4096
                && policy.check(target_ms, budgeted).is_ok()
                && (candidate.graphics.is_empty()
                    || super::editorial_handoff::prepare(&candidate, &verified).is_ok())
                && distinct.insert(verbatim.clone())
            {
                let mut description = describe(&verified);
                if budgeted != verified.actual_ms {
                    description.push_str(&format!(
                        ". Speech {budgeted}ms with opening title outside target."
                    ));
                }
                offers.push(Alternative {
                    id: format!("alt-{}", offers.len() + 1),
                    description,
                    actual_ms: verified.actual_ms,
                    budgeted_ms: budgeted,
                    verbatim,
                    plan: candidate,
                });
            }
        }
        offers.len() == 6 || attempts >= 12
    };

    if already_fits {
        offer(plan.clone(), &|_| {
            "Keep proposed excerpts and include nearby source context".into()
        });
    } else if total > target_ms {
        // Compiler already validated each speaker reference and reserved the
        // title gap. Only the included gap counts toward the target band.
        let title_charge = if plan.title_counts_in_target == Some(true) {
            original.cuts[0].timeline_start_ms
        } else {
            0
        };
        let mut anchors = original
            .cuts
            .iter()
            .enumerate()
            .fold(0_u32, |mask, (i, cut)| {
                if required.contains(cut.id.as_str()) {
                    mask | (1 << i)
                } else {
                    mask
                }
            });
        for graphic in &plan.graphics {
            if graphic.kind == Output::SpeakerLabel {
                let Some(i) = original
                    .cuts
                    .iter()
                    .position(|cut| Some(&cut.id) == graphic.selection.as_ref())
                else {
                    return vec![];
                };
                anchors |= 1 << i;
            }
        }
        for mask in subset_masks(&original.cuts, target_ms, policy, title_charge, anchors) {
            let mut candidate = plan.clone();
            candidate.selects = plan
                .selects
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1_u32 << *i) != 0)
                .map(|(_, s)| s.clone())
                .collect();
            if offer(candidate, &|verified| {
                let spans = verified
                    .cuts
                    .iter()
                    .map(|c| {
                        format!(
                            "{}@{}:{}–{}",
                            c.id, c.source_id, c.source_start_ms, c.source_end_ms
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("Keep whole selects in order (source ms) {spans}")
            }) {
                break;
            }
        }
    } else if plan.selects.len() < 32 {
        let Some(mut additions) = unused_sentences(transcript, &original.cuts) else {
            return vec![];
        };
        let duration = |s: &Segment| s.end_ms - s.start_ms;
        additions.retain(|s| policy.check(target_ms, total + duration(s)).is_ok());
        additions.sort_by_key(|s| target_ms - total - duration(s));
        // Rotate boundaries so a single sentence cannot crowd out alternatives
        // from different source locations. Prefer source chronology first.
        let Some(id) = (1..=32)
            .map(|n| format!("insert-{n}"))
            .find(|id| !plan.selects.iter().any(|s| s.id == *id))
        else {
            return vec![];
        };
        'placements: for offset in 0..=plan.selects.len() {
            for s in additions.iter().take(6) {
                let before = original
                    .cuts
                    .iter()
                    .position(|cut| cut.source_id == s.source_id && cut.source_start_ms >= s.end_ms)
                    .unwrap_or(plan.selects.len());
                let index = (before + offset) % (plan.selects.len() + 1);
                let mut candidate = plan.clone();
                candidate.selects.insert(
                    index,
                    Select {
                        id: id.clone(),
                        first_word: s.first_word.clone(),
                        last_word: s.last_word.clone(),
                    },
                );
                if offer(candidate, &|verified| {
                    let where_to = plan
                        .selects
                        .get(index)
                        .map_or_else(|| "at end".into(), |next| format!("before {}", next.id));
                    format!("Insert {} {where_to}", citation(&verified.cuts[index]))
                }) {
                    break 'placements;
                }
            }
        }
    }
    offers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        captions::Cue,
        language::{ResultData, Word},
    };

    // Twelve disjoint 3-second sentences. Last is a duplicate recording.
    fn fixture(count: usize, target_ms: u64) -> (Transcript, Plan) {
        fixture_with_word(count, target_ms, "This")
    }

    fn fixture_with_word(count: usize, target_ms: u64, first: &str) -> (Transcript, Plan) {
        timed_fixture(count, target_ms, first, 1000)
    }

    fn timed_fixture(
        count: usize,
        target_ms: u64,
        first: &str,
        word_ms: u64,
    ) -> (Transcript, Plan) {
        let n = 36_u64.max(3 * count as u64);
        let words = (0..n)
            .map(|i| Word {
                start_ms: i * word_ms,
                end_ms: (i + 1) * word_ms,
                text: match i % 3 {
                    0 => first.into(),
                    1 => "is".into(),
                    _ => format!("take{}.", (i / 3) % (n / 3 - 1)),
                },
            })
            .collect();
        let transcript = Transcript::from_results(
            "source".into(),
            "e".repeat(64),
            n * word_ms,
            &[ResultData {
                words,
                language: "en".into(),
                model: "fixture".into(),
                cues: vec![Cue {
                    id: "cue".into(),
                    start_ms: 0,
                    end_ms: n * word_ms,
                    text: "Synthetic timing".into(),
                }],
            }],
        )
        .unwrap();
        let selects = (0..count)
            .map(|i| Select {
                id: format!("insert-{}", i + 1),
                first_word: transcript.words[i * 3].id.clone(),
                last_word: transcript.words[i * 3 + 2].id.clone(),
            })
            .collect();
        let plan = Plan {
            version: 1,
            transcript_fingerprint: transcript.fingerprint.clone(),
            goal: "Explain the result".into(),
            audience: "Students".into(),
            target_ms,
            outputs: BTreeSet::from([Output::Cut, Output::Captions]),
            selects,
            graphics: vec![],
            writing: None,
            title_counts_in_target: None,
        };
        (transcript, plan)
    }

    fn choices(plan: &Plan, transcript: &Transcript) -> Vec<Alternative> {
        alternatives(
            plan,
            transcript,
            &plan.outputs,
            plan.target_ms,
            DurationPolicy::Target,
        )
    }

    #[test]
    fn shorten_keeps_whole_ranges_and_retimes_only_retained_copy() {
        let (transcript, approved) = fixture(4, 12_000);
        let before = approved
            .compile(&transcript, &approved.outputs, &Default::default(), "story")
            .unwrap();
        let choices =
            shorten_approved(&approved, &transcript, 9_000, DurationPolicy::Target).unwrap();
        let candidate = choices
            .iter()
            .find(|choice| {
                choice
                    .plan
                    .selects
                    .iter()
                    .map(|select| select.id.as_str())
                    .eq(["insert-1", "insert-3", "insert-4"])
            })
            .unwrap();
        let after = candidate
            .plan
            .compile(&transcript, &approved.outputs, &Default::default(), "story")
            .unwrap();
        let mut fades = BTreeMap::from([
            ("insert-1".into(), [0, 12]),
            ("insert-2".into(), [12, 0]),
            ("insert-3".into(), [0, 12]),
            ("insert-4".into(), [12, 0]),
        ]);
        let corrected = vec![
            Cue {
                id: "removed".into(),
                start_ms: 3000,
                end_ms: 4500,
                text: "Omitted copy".into(),
            },
            Cue {
                id: "retained".into(),
                start_ms: 6500,
                end_ms: 7000,
                text: "Reviewed copy".into(),
            },
        ];
        let cues = retime_approved(&before.cuts, &after.cuts, &corrected, &mut fades).unwrap();
        assert_eq!(
            cues,
            vec![Cue {
                id: "retained".into(),
                start_ms: 3500,
                end_ms: 4000,
                text: "Reviewed copy".into()
            }]
        );
        assert_eq!(
            fades,
            BTreeMap::from([("insert-3".into(), [0, 12]), ("insert-4".into(), [12, 0])])
        );
        assert!(shorten_approved(&approved, &transcript, 8_000, DurationPolicy::Target).is_err());
    }

    #[test]
    fn alternative_choice_cannot_supply_permissions_or_blank_reasons() {
        assert!(Choice::parse(serde_json::json!({"candidateId":"alt-1","reason":"preserve the payoff","approved":true})).is_err());
        assert!(Choice::parse(serde_json::json!({"candidateId":"alt-1","reason":""})).is_err());
        assert!(Choice::parse(
            serde_json::json!({"candidateId":"none","reason":"The options lose necessary context"})
        )
        .is_ok());
    }
    #[test]
    fn under_target_inserts_one_disjoint_sentence_and_keeps_every_original_select() {
        let (source, plan) = fixture(2, 9000);
        let before = serde_json::to_vec(&(&source, &plan)).unwrap();
        let offered = choices(&plan, &source);
        assert_eq!(offered.len(), 6);
        let mut spans = BTreeSet::new();
        for item in &offered {
            assert_eq!(item.actual_ms, 9000);
            assert_eq!(item.plan.selects.len(), 3);
            let extra = &item.plan.selects[2];
            assert_eq!(extra.id, "insert-3");
            assert!(spans.insert(&extra.first_word));
            let mut restored = item.plan.clone();
            restored.selects.pop();
            assert_eq!(
                serde_json::to_value(restored).unwrap(),
                serde_json::to_value(&plan).unwrap()
            );
            assert!(serde_json::to_value(item).unwrap().get("plan").is_none());
        }
        assert_eq!(serde_json::to_vec(&(&source, &plan)).unwrap(), before);
        assert!(
            alternatives(&plan, &source, &plan.outputs, 9000, DurationPolicy::Maximum).is_empty()
        );
    }

    #[test]
    fn long_draft_keeps_disjoint_verbatim_subsets_and_locked_scope() {
        let (source, mut plan) = timed_fixture(32, 60_000, "This", 2200);
        plan.selects.swap(2, 17);
        let frozen = serde_json::to_vec(&(&plan, &source)).unwrap();
        assert_eq!(
            plan.measure(&source, &plan.outputs).unwrap().budgeted_ms,
            211_200
        );
        let offered = choices(&plan, &source);
        assert_eq!(offered.len(), 6);
        let mut scripts = BTreeSet::new();
        for item in &offered {
            assert_eq!(item.actual_ms, 59_400);
            assert!(scripts.insert(&item.verbatim));
            let mut expected = plan.clone();
            expected
                .selects
                .retain(|s| item.plan.selects.iter().any(|v| v.id == s.id));
            assert_eq!(
                serde_json::to_vec(&item.plan).unwrap(),
                serde_json::to_vec(&expected).unwrap()
            );
            let measured = item
                .plan
                .compile(&source, &plan.outputs, &Default::default(), "verify")
                .unwrap();
            assert_eq!(measured.cuts.len(), 9);
            assert_eq!(measured.actual_ms, item.actual_ms);
            for (i, cut) in measured.cuts.iter().enumerate() {
                assert!(measured.cuts[..i]
                    .iter()
                    .all(|prev| prev.source_end_ms <= cut.source_start_ms
                        || cut.source_end_ms <= prev.source_start_ms));
                let words = source
                    .words
                    .iter()
                    .filter(|word| {
                        word.start_ms >= cut.source_start_ms && word.end_ms <= cut.source_end_ms
                    })
                    .map(|word| word.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                assert_eq!(cut.text, words);
            }
        }
        assert_eq!(serde_json::to_vec(&(&plan, &source)).unwrap(), frozen);
    }

    fn with_graphics(mut plan: Plan, counts: bool) -> Plan {
        use crate::agents::story_plan::GraphicWork;
        plan.title_counts_in_target = Some(counts);
        plan.outputs
            .extend([Output::OpeningTitle, Output::SpeakerLabel]);
        plan.graphics = vec![
            GraphicWork {
                id: "title".into(),
                kind: Output::OpeningTitle,
                selection: None,
                seconds: 3,
                treatment: "Centered serif".into(),
                copy_lines: vec!["The interview".into()],
                design: None,
            },
            GraphicWork {
                id: "guest".into(),
                kind: Output::SpeakerLabel,
                selection: Some("insert-2".into()),
                seconds: 2,
                treatment: "Small quiet type".into(),
                copy_lines: vec!["Maya Chen".into()],
                design: None,
            },
        ];
        plan
    }

    #[test]
    fn title_charge_and_speaker_anchor_survive_subset_and_insertion() {
        for (count, counts) in [(5, true), (5, false), (2, false)] {
            let (source, base) = fixture(count, 9000);
            let plan = with_graphics(base, counts);
            let offers = choices(&plan, &source);
            assert!(!offers.is_empty());
            for item in offers {
                assert_eq!(item.plan.title_counts_in_target, Some(counts));
                assert_eq!(
                    serde_json::to_value(&item.plan.graphics).unwrap(),
                    serde_json::to_value(&plan.graphics).unwrap()
                );
                assert_eq!(item.actual_ms, if counts { 9000 } else { 12000 });
                let compiled = item
                    .plan
                    .compile(&source, &plan.outputs, &Default::default(), "test")
                    .unwrap();
                assert_eq!(compiled.budgeted_ms(&item.plan).unwrap(), 9000);
                let briefs =
                    crate::agents::editorial_handoff::prepare(&item.plan, &compiled).unwrap();
                let guest = compiled
                    .cuts
                    .iter()
                    .find(|cut| cut.id == "insert-2")
                    .unwrap();
                assert_eq!((guest.source_start_ms, guest.source_end_ms), (3000, 6000));
                assert_eq!(briefs[1].timeline_start_ms, guest.timeline_start_ms);
            }
        }
    }

    #[test]
    fn split_editorial_preferences_to_fit_without_retargeting_the_speaker() {
        let (source, base) = fixture(5, 12_000);
        let mut plan = with_graphics(base, true);
        plan.selects[2].last_word = plan.selects[4].last_word.clone();
        plan.selects.truncate(3);
        assert!(choices(&plan, &source).is_empty());

        let offers = fit_editorial_draft(
            &plan,
            &source,
            &plan.outputs,
            12_000,
            DurationPolicy::Target,
        );
        assert!(!offers.is_empty());
        for offer in offers {
            let compiled = offer
                .plan
                .compile(&source, &plan.outputs, &Default::default(), "test")
                .unwrap();
            assert_eq!(offer.budgeted_ms, 12_000);
            assert_eq!(compiled.actual_ms, 12_000);
            assert_eq!(compiled.cuts[0].timeline_start_ms, 3000);
            let speaker = compiled.cuts.iter().find(|c| c.id == "insert-2").unwrap();
            assert_eq!(
                (speaker.source_start_ms, speaker.source_end_ms),
                (3000, 6000)
            );
            assert_eq!(compiled.captions.len(), compiled.cuts.len());
            for (caption, cut) in compiled.captions.iter().zip(&compiled.cuts) {
                assert_eq!(
                    (caption.start_ms, caption.end_ms),
                    (cut.timeline_start_ms, cut.timeline_end_ms)
                );
                assert_eq!(caption.text, cut.text);
            }
        }
    }

    #[test]
    fn short_story_can_add_several_sentences_and_keep_the_draft_beats() {
        let (source, base) = fixture(2, 18_000);
        let plan = with_graphics(base, true);
        assert!(choices(&plan, &source).is_empty());

        let offers = fit_editorial_draft(
            &plan,
            &source,
            &plan.outputs,
            18_000,
            DurationPolicy::Target,
        );
        assert!(!offers.is_empty());
        for offer in offers {
            assert_eq!(offer.budgeted_ms, 18_000);
            assert_eq!(offer.plan.selects.len(), 5);
            let retained = offer
                .plan
                .selects
                .iter()
                .filter(|s| s.id.starts_with("insert-"))
                .collect::<Vec<_>>();
            assert_eq!(retained.len(), 2);
            for (retained, original) in retained.into_iter().zip(&plan.selects) {
                assert_eq!(
                    (&retained.id, &retained.first_word, &retained.last_word),
                    (&original.id, &original.first_word, &original.last_word)
                );
            }
        }
    }

    #[test]
    fn slight_overrun_can_replace_an_excerpt_with_shorter_context() {
        let (mut source, base) = fixture(5, 15_000);
        let mut plan = with_graphics(base, true);
        plan.selects.truncate(4);
        plan.selects[3].last_word = source.words[12].id.clone();
        let words = source
            .words
            .iter()
            .enumerate()
            .map(|(index, word)| Word {
                text: if index == 11 {
                    "still".into()
                } else {
                    word.text.clone()
                },
                start_ms: word.start_ms,
                end_ms: word.end_ms,
            })
            .collect();
        source = Transcript::from_results(
            "source".into(),
            "e".repeat(64),
            36_000,
            &[ResultData {
                words,
                cues: vec![Cue {
                    id: "source".into(),
                    start_ms: 0,
                    end_ms: 36_000,
                    text: "Synthetic source".into(),
                }],
                language: "en".into(),
                model: "fixture".into(),
            }],
        )
        .unwrap();
        plan.transcript_fingerprint = source.fingerprint.clone();
        assert_eq!(
            plan.measure(&source, &plan.outputs).unwrap().budgeted_ms,
            16_000
        );
        assert!(choices(&plan, &source).is_empty());
        let offers = fit_editorial_draft(
            &plan,
            &source,
            &plan.outputs,
            15_000,
            DurationPolicy::Target,
        );
        assert!(!offers.is_empty());
        assert!(offers.iter().all(|offer| offer.budgeted_ms <= 15_000
            && offer
                .plan
                .selects
                .iter()
                .any(|select| select.id == "insert-2")));
    }

    #[test]
    fn large_overrun_can_retain_an_anchored_subset_and_fill_from_source() {
        let (source, base) = fixture(11, 21_000);
        let mut plan = with_graphics(base, true);
        let estimates = plan.selects.clone();
        plan.selects = [(0, 1), (2, 2), (3, 6), (7, 10)]
            .into_iter()
            .map(|(a, b)| Select {
                id: estimates[a].id.clone(),
                first_word: estimates[a].first_word.clone(),
                last_word: estimates[b].last_word.clone(),
            })
            .collect();
        plan.graphics[1].selection = Some("insert-3".into());
        let measured = plan.measure(&source, &plan.outputs).unwrap();
        assert_eq!(measured.budgeted_ms, 36_000);
        assert!(choices(&plan, &source).is_empty());
        let offers = fill_under_budget_subsets(
            &plan,
            &source,
            &plan.outputs,
            21_000,
            DurationPolicy::Target,
            &measured,
        );
        assert!(!offers.is_empty());
        for offer in offers {
            assert_eq!(offer.budgeted_ms, 21_000);
            let compiled = offer
                .plan
                .compile(&source, &plan.outputs, &Default::default(), "verify")
                .unwrap();
            let anchor = compiled
                .cuts
                .iter()
                .find(|cut| cut.id == "insert-3")
                .unwrap();
            assert_eq!((anchor.source_start_ms, anchor.source_end_ms), (6000, 9000));
        }
    }

    #[test]
    fn incompatible_speaker_anchors_cannot_be_removed_or_retargeted() {
        let (source, base) = fixture(5, 6000);
        let mut plan = with_graphics(base, true);
        let mut other = plan.graphics[1].clone();
        other.id = "host".into();
        other.selection = Some("insert-1".into());
        plan.graphics.push(other);
        // Only one select fits alongside the title, but both are mandatory.
        assert!(choices(&plan, &source).is_empty());
        plan.graphics.pop();
        let offers = choices(&plan, &source);
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].plan.selects[0].id, "insert-2");
        plan.graphics[1].seconds = 4;
        assert!(
            choices(&plan, &source).is_empty(),
            "label cannot spill beyond speech"
        );
        plan.graphics[1].selection = Some("removed".into());
        assert!(choices(&plan, &source).is_empty());
    }

    #[test]
    fn oversized_dialogue_is_never_offered_as_a_truncated_script() {
        let (source, plan) = fixture_with_word(10, 27_000, &"This".repeat(120));
        assert!(choices(&plan, &source).is_empty());
    }

    #[test]
    fn over_target_removes_only_whole_selects_without_reordering() {
        for count in [4, 5] {
            let (source, plan) = fixture(count, 9000);
            let offered = choices(&plan, &source);
            assert_eq!(offered.len(), if count == 4 { 4 } else { 6 });
            let mut unique = BTreeSet::new();
            for item in offered {
                let kept = item
                    .plan
                    .selects
                    .iter()
                    .map(|s| s.id.clone())
                    .collect::<Vec<_>>();
                assert_eq!(kept.len(), 3);
                assert!(kept.windows(2).all(|w| w[0] < w[1]));
                let mut expected = plan.clone();
                expected.selects.retain(|s| kept.contains(&s.id));
                assert!(unique.insert(kept));
                assert_eq!(
                    serde_json::to_value(&item.plan).unwrap(),
                    serde_json::to_value(expected).unwrap()
                );
                let compiled = item
                    .plan
                    .compile(&source, &plan.outputs, &Default::default(), "verify")
                    .unwrap();
                assert_eq!(compiled.actual_ms, 9000);
                assert_eq!(compiled.captions.len(), 3);
                assert_eq!(
                    item.verbatim,
                    compiled
                        .cuts
                        .iter()
                        .map(|cut| cut.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                );
            }
        }
    }

    #[test]
    fn no_repeat_or_recovery_for_stale_malformed_or_complex_plans() {
        let (source, mut plan) = fixture(11, 36_000);
        assert!(
            choices(&plan, &source).is_empty(),
            "Only a duplicate take remains"
        );
        plan.selects.truncate(2);
        plan.target_ms = 9000;
        assert!(
            alternatives(&plan, &source, &plan.outputs, 6000, DurationPolicy::Target).is_empty()
        );
        assert!(alternatives(
            &plan,
            &source,
            &BTreeSet::from([Output::Cut]),
            9000,
            DurationPolicy::Target
        )
        .is_empty());
        plan.writing = Some(Default::default());
        assert!(choices(&plan, &source).is_empty());
        plan.writing = None;
        plan.selects[1].first_word = plan.selects[0].first_word.clone();
        assert!(choices(&plan, &source).is_empty());
    }
}
