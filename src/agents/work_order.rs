//! Read-only scope selection. The model interprets meaning. Rust resolves
//! evidence against the original brief and constrains downstream planning.
use super::{
    editorial_roles::WritingRequest, intent::evidence::source_clauses, story_plan::Output,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkKind {
    Design,
    ProjectEdit,
    Story,
    Explain,
    Clarify,
}

/// A requested runtime differs from a duration ceiling. Neither permits filler
/// or altered source speech. Target tolerance is visible and host checked.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DurationPolicy {
    #[default]
    Target,
    Maximum,
}
impl DurationPolicy {
    pub fn check(self, target: u64, actual: u64) -> Result<(), String> {
        if actual > target {
            return Err(format!("Measured edit {actual}ms exceeds {target}ms."));
        }
        if self == Self::Target && actual < target.saturating_sub(target / 20) {
            return Err(format!("Measured source edit is {actual}ms; requested target requires {}–{target}ms (5% tolerance). Revise verbatim selects to approach the target without filler, duplicated dialogue or changed meaning.",target.saturating_sub(target/20)));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    Requested,
    Excluded,
    Optional,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Deliverable {
    Story(Output),
    Writing(Writing),
    Post(PostPass),
    Group(OutputGroup),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PostPass {
    CaptionLook,
    AudioFinish,
    TransitionReview,
    PictureCutaway,
    ShortenStory,
    ReorderStory,
    GraphicLook,
    AnimateTitle,
    AnimateSpeakerLabel,
    ReuseReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OutputGroup {
    Graphics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Writing {
    StoryBeats,
    OriginalCopy,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Directive {
    pub output: Deliverable,
    pub scope: Scope,
    pub clause_id: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    kind: WorkKind,
    source_id: Option<String>,
    #[serde(default)]
    source_ids: Vec<String>,
    target_ms: Option<u64>,
    duration_clause_id: Option<usize>,
    #[serde(default)]
    duration_policy: DurationPolicy,
    goal: String,
    #[serde(default)]
    user_reply: Option<String>,
    #[serde(default)]
    direct_batch: Option<Value>,
    #[serde(default)]
    audience: String,
    question: Option<String>,
    #[serde(default)]
    directives: Vec<Directive>,
    #[serde(default)]
    narration_draft: Option<super::editorial_writing::Proposal>,
}

/// Host-constructed scope. Clause IDs index the exact host table for this turn.
/// No model-supplied readiness, authorization or execution fields are accepted.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkOrder {
    pub kind: WorkKind,
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_ids: Vec<String>,
    pub target_ms: Option<u64>,
    pub duration_clause_id: Option<usize>,
    pub duration_policy: DurationPolicy,
    pub goal: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_reply: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direct_batch: Option<Value>,
    pub audience: String,
    pub question: Option<String>,
    pub directives: Vec<Directive>,
    pub clauses: Vec<String>,
    pub prerequisites: Vec<String>,
    pub writing: WritingRequest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub narration_draft: Option<super::editorial_writing::Proposal>,
    requested: BTreeSet<Output>,
    pub post: BTreeSet<PostPass>,
    /// Written only by the native fact router, never by selection deserialization.
    #[serde(skip_serializing)]
    pub grounded_design_intent: bool,
    #[serde(skip_serializing)]
    pub scoped_design_rotations: Vec<usize>,
    #[serde(skip_serializing)]
    pub(super) scoped_motion: BTreeSet<MotionAffordance>,
    #[serde(skip_serializing)]
    pub(super) scoped_solid_counts: Option<(usize,usize)>,
}

impl WorkOrder {
    pub fn story_outputs(&self) -> BTreeSet<Output> {
        self.requested.clone()
    }

    pub fn changes_story_timing(&self) -> bool {
        self.post.contains(&PostPass::ShortenStory) || self.post.contains(&PostPass::ReorderStory)
    }
}

pub(super) const PROJECT_EDIT_BOUNDARY: &str =
    "projectEdit: execute specified native operations in the active composition, including creating a new layer with specified properties or changing native keyframes. Creating a layer does not by itself request a designed composition. Modeling editable native 3D geometry, applying surface materials, building and lighting a native scene, or positioning its camera in the active composition are projectEdit even when the artist delegates spatial layout and styling. Use native authoring operations rather than a 2D design proposal for those explicit requests. Exact changes to position, dimensions, color, opacity or animation may be supplied for an existing layer or one just requested.";
pub(super) const DESIGN_BOUNDARY: &str =
    "design: author a standalone visual deliverable or alternatives when the artist delegates layout, typography, styling or visual hierarchy. The deliverable is an editable designed composition, not a list of prescribed changes to layers in the active composition. Having some specified colors, copy or motion is compatible with a design brief. Explicitly requested editable native 3D scene modeling in the active composition is projectEdit, not a standalone graphic-design plan.";

pub fn schema(allowed_sources: &[String]) -> Value {
    let source = if allowed_sources.is_empty() {
        json!({"type":"null"})
    } else {
        json!({"oneOf":[{"type":"null"},{"type":"string","enum":allowed_sources}]})
    };
    let multi_source = if allowed_sources.len() >= 2 {
        json!({"type":"array","uniqueItems":true,"minItems":2,"maxItems":8,
            "items":{"enum":allowed_sources},
            "description":"Use for a story using several linked clips, instead of sourceId."})
    } else {
        json!({"type":"array","maxItems":0})
    };
    let id = json!({"type":"integer","minimum":0,"maximum":63});
    let mut schema = json!({
        "type":"object","additionalProperties":false,
        "required":["kind","sourceId","targetMs","durationClauseId","durationPolicy","goal","audience","question","directives"],
        "properties":{
            "kind":{"enum":["design","projectEdit","story","explain","clarify"],
                "description":format!("{PROJECT_EDIT_BOUNDARY} {DESIGN_BOUNDARY} Story requests an actual source edit, even when media is missing. Explain is for ordinary conversation, questions, and advice without requested work. Answer naturally in userReply. If the actual deliverable or action is materially unclear, clarify with one essential question. Never infer permission or requested work from the selected composition.")},
            "sourceId":source,
            "sourceIds":multi_source,
            "targetMs":{"oneOf":[{"type":"integer","minimum":1,"maximum":120000},{"type":"null"}],
                "description":"Explicit target duration in milliseconds. Never use raw input duration or a default platform length. Use null if absent."},
            "durationClauseId":{"oneOf":[id.clone(),{"type":"null"}]},
            "durationPolicy":{"enum":["target","maximum"],"description":"Target for requested runtime (within 5% below, never above). Maximum for an explicit ceiling/up-to duration. Do not substitute maximum merely to accept a short edit."},
            "goal":{"type":"string","minLength":1,"maxLength":1024,"description":"Internal planning/classification summary; never the user-facing answer."},
            "userReply":{"type":["string","null"],"maxLength":1024,"description":"Required for explain: speak directly to the user and answer their message in plain language. Do not report intent classification or claim work. Omit or null for every other kind."},
            "audience":{"type":"string","maxLength":256,"description":"Empty if unspecified."},
            "narrationDraft":{"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,
                "required":["afterSelection","text","purpose","estimatedMs"],"properties":{
                    "afterSelection":{"type":"string","minLength":1,"maxLength":32},
                    "text":{"type":"string","minLength":1,"maxLength":512},
                    "purpose":{"type":"string","minLength":1,"maxLength":512},
                    "estimatedMs":{"type":"integer","minimum":1,"maximum":15000}
                }}],"description":"Proposed copy only, for explicitly requested new narration on the approved cut. Omit in all other cases."},
            "question":{"oneOf":[{"type":"string","minLength":1,"maxLength":256},{"type":"null"}],
                "description":"Only for clarify. Null for missing source or duration."},
            "directives":{"type":"array","maxItems":12,
                "description":"For story edits cite requested, excluded and optional outputs with their clauses. Additional evidence for the same output and scope is allowed; contradictory scopes are not. A source edit requests cut. Never exclude cut in a story. Use graphics for the whole graphics group, separate from cut and captions. Excluding graphics excludes openingTitle and speakerLabel. Cite specific graphic requests individually. Suggestions are optional. Story beats, new copy, captionLook (caption design or typography), audioFinish (checking or smoothing audio joins), transitionReview (advice on picture/audio joins), pictureCutaway (cover an existing picture join with already-linked footage), shortenStory (shorten the approved edit to a specified duration using its retained material), and reorderStory (change the order of whole approved excerpts without changing duration) require explicit requests. Include a separate requested directive for each pass. Use graphicLook when asked to restyle the existing graphics. Use animateTitle or animateSpeakerLabel only for a requested motion treatment on that named new graphic. Use reuseReference for an explicit request to keep the approved reference edit. A reuse request may leave cut, captions and graphics unstated because those outputs already belong to the reference. Maximum twelve actual story directives. Omit all unrelated outputs; never enumerate the entire catalog. Standalone design, projectEdit, explain and clarify use an empty array.",
                "items":{"type":"object","additionalProperties":false,"required":["output","scope","clauseId"],
                    "properties":{
                        "output":{"enum":["cut","captions","graphics","openingTitle","speakerLabel","storyBeats","originalCopy","captionLook","audioFinish","transitionReview","pictureCutaway","shortenStory","reorderStory","graphicLook","animateTitle","animateSpeakerLabel","reuseReference"]},
                        "scope":{"enum":["requested","excluded","optional"]},
                        "clauseId":id
                    }
                }
            }
        }
    });
    if super::direct_batch_prototype::enabled() {
        schema["properties"]["directBatch"] = json!({"oneOf":[{"type":"null"},super::direct_batch_prototype::schema()], "description":"Optional. Only projectEdit supports a non-null batch. Use null or omit when this is a conversation, another kind, or the full edit does not fit."});
    }
    schema
}

/// Pilot model grammar. The legacy internal projection remains available
/// for non-pilot callers, but no story-only field exists in a direct branch.
pub(super) fn disjoint_model_schema(schema: &Value) -> Value {
    let kinds=schema["properties"]["kind"]["enum"].as_array().into_iter().flatten();
    let mut branches=Vec::new();
    for kind in kinds.filter_map(Value::as_str) {
        let mut branch=json!({"type":"object","additionalProperties":false,
            "properties":{"kind":{"const":kind},"goal":schema["properties"]["goal"]},
            "required":["kind","goal"]});
        branch["description"] = Value::String(match kind {
            "projectEdit" => PROJECT_EDIT_BOUNDARY,
            "design" => DESIGN_BOUNDARY,
            "story" => "An actual source edit or scoped follow-up on an approved cut, not a native motion keyframe interval.",
            "explain" => "An advisory or conversational answer; no edit or requested creative deliverable.",
            "clarify" => "Ask one essential question when the requested action or deliverable is materially ambiguous; no edits.",
            _ => "",
        }.into());
        let keys: &[&str]=match kind {
            "story" => &["sourceId","sourceIds","targetMs","durationClauseId","durationPolicy","audience","directives","narrationDraft"],
            "projectEdit" => &["directBatch"],
            "explain" => &["userReply"],
            "clarify" => &["question"],
            _ => &[],
        };
        for &key in keys {
            if let Some(value)=schema["properties"].get(key) { branch["properties"][key]=value.clone(); }
        }
        branch["required"] = match kind {
            "story" => json!(["kind","goal","sourceId","targetMs","durationClauseId","durationPolicy","audience","directives"]),
            "explain" => json!(["kind","goal","userReply"]),
            "clarify" => json!(["kind","goal","question"]),
            _ => json!(["kind","goal"]),
        };
        branches.push(branch);
    }
    json!({"oneOf":branches})
}
#[doc(hidden)]
pub fn check_disjoint_model_report(value: &Value) -> Result<(),String> {
    let Some(fields)=value.as_object() else { return Err("Expected one report object".into()); };
    let allowed: &[&str]=match value["kind"].as_str() {
        Some("story")=>&["kind","goal","sourceId","sourceIds","targetMs","durationClauseId","durationPolicy","audience","directives","narrationDraft"],
        Some("projectEdit")=>&["kind","goal","directBatch"],
        Some("explain")=>&["kind","goal","userReply"],
        Some("clarify")=>&["kind","goal","question"],
        Some("design")=>&["kind","goal"],
        _=>return Err("Select a recognized report kind".into()),
    };
    if fields.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("A field does not belong to the selected report kind. Use only the fields in that branch, omitting other fields rather than filling them with null.".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum MotionAffordance { Opacity, Rotation }
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum CompositionRoute { Native(BTreeSet<MotionAffordance>, usize, usize), Design(Vec<usize>), Clarify(FactClarifyReason) }
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum FactClarifyReason { TargetMixed, TargetUnclear, ExistingLayerUnavailable, ConflictingFacts, UnsupportedFact, ExceedsFlatSolids }
impl FactClarifyReason {
    pub(super) fn question(self) -> &'static str {
        match self {
            Self::TargetMixed=>"Which should I do first: edit the active composition, or make a separate editable design?",
            Self::TargetUnclear=>"Which composition should I edit, or should I make a separate editable design?",
            Self::ExistingLayerUnavailable=>"The active composition has no layers. Which existing layer did you mean?",
            Self::ConflictingFacts=>"Should I keep this to the specified layer edit, or should I also design a separate layout?",
            Self::UnsupportedFact=>"I can create a plain solid and keyframe it here. Is that all you want for this edit?",
            Self::ExceedsFlatSolids=>"This edit exceeds four plain solids or one track per solid. Should I make a separate editable design?",
        }
    }
    #[cfg(debug_assertions)]
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::TargetMixed=>"composition_fact_target_mixed",
            Self::TargetUnclear=>"composition_fact_target_unclear",
            Self::ExistingLayerUnavailable=>"composition_fact_existing_layer_unavailable",
            Self::ConflictingFacts=>"composition_fact_conflict",
            Self::UnsupportedFact=>"composition_fact_unsupported",
            Self::ExceedsFlatSolids=>"composition_fact_exceeds_flat_solids",
        }
    }
}
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct CompositionFacts {
    kind: String,
    goal: String,
    action: ScopeAction,
    action_clause: usize,
    target_clause: usize,
    creation: Option<CreationFacts>,
    unsupported_clause: Option<usize>,
}
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase")]
enum ScopeAction { CreateNew, EditExistingLayerInActiveComp, Mixed, Unclear }
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct CreationFacts {
    construction: Construction,
    parts: Vec<CreationPart>,
    clause_id: usize,
}
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase")]
enum Construction { PlainNativeSolid, InventedArtwork, Unclear }
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct CreationPart { kind: PartKind, clause_id:usize, tracks:Vec<PartTrack> }
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase")]
enum PartKind { RectangularSolid, DesignedPart }
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct PartTrack { property: TrackProperty, clause_id:usize }
#[derive(serde::Deserialize,Clone,Copy,Eq,Ord,PartialEq,PartialOrd)]
#[serde(rename_all="camelCase")]
enum TrackProperty { Opacity, Rotation, OtherMotion }
pub(super) fn composition_fact_schema(clause_count:usize) -> Value {
    let citation=json!({"enum":(0..clause_count).collect::<Vec<_>>()});
    let track=json!({"type":"object","additionalProperties":false,"required":["property","clauseId"],
        "properties":{"property":{"enum":["opacity","rotation","otherMotion"]},"clauseId":citation}});
    let part=json!({"type":"object","additionalProperties":false,"required":["kind","clauseId","tracks"],
        "properties":{"kind":{"enum":["rectangularSolid","designedPart"]},"clauseId":citation,
        "tracks":{"type":"array","maxItems":2,"items":track}}});
    json!({"type":"object","additionalProperties":false,
       "required":["kind","goal","action","actionClause","targetClause","creation","unsupportedClause"],
       "properties":{"kind":{"const":"compositionRequest"},
          "goal":{"type":"string","minLength":1,"maxLength":256},
          "action":{"enum":["createNew","editExistingLayerInActiveComp","mixed","unclear"]},
          "actionClause":citation,"targetClause":citation,
          "creation":{"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,
              "required":["construction","parts","clauseId"],"properties":{
              "construction":{"enum":["plainNativeSolid","inventedArtwork","unclear"]},
              "parts":{"type":"array","minItems":1,"maxItems":8,"items":part},
              "clauseId":citation}}]},
          "unsupportedClause":{"oneOf":[{"type":"null"},citation]}
       }})
}
/// The model extracts action and bounded scene facts, not the executor. The host
/// verifies original-clause references and admits only work the selected path can handle.
pub(super) fn route_composition_facts(raw: Value, brief: &str) -> Result<(String,CompositionRoute),(&'static str,&'static str)> {
    let f:CompositionFacts=serde_json::from_value(raw).map_err(|_|
        ("Return one typed composition action with exact target and action evidence.","composition_fact_wire_fields"))?;
    let clauses=source_clauses(brief).map_err(|_|("No original clause table is available.","composition_fact_citation"))?;
    let cites=|i:usize| clauses.get(i).is_some();
    if f.goal.trim().is_empty() || f.goal.len()>256 {
        return Err(("Use a nonempty, bounded summary for the composition request.","composition_fact_goal"));
    }
    if f.kind!="compositionRequest" {
        return Err(("Use one bounded typed composition request.","composition_fact_fields"));
    }
    if !cites(f.action_clause) || !cites(f.target_clause) || f.unsupported_clause.is_some_and(|id|!cites(id))
        || f.creation.as_ref().is_some_and(|c| !cites(c.clause_id) || c.parts.iter().any(|part|
            !cites(part.clause_id) || part.tracks.iter().any(|track| !cites(track.clause_id)))) {
        return Err(("Use only the supplied original brief clause IDs for the action, target, parts and motion.","composition_fact_citation"));
    }
    use FactClarifyReason as Why;
    let route=match f.action {
        ScopeAction::Mixed=>CompositionRoute::Clarify(Why::TargetMixed),
        ScopeAction::Unclear=>CompositionRoute::Clarify(Why::TargetUnclear),
        ScopeAction::EditExistingLayerInActiveComp=>CompositionRoute::Clarify(Why::ExistingLayerUnavailable),
        ScopeAction::CreateNew if f.unsupported_clause.is_some()=>CompositionRoute::Clarify(Why::UnsupportedFact),
        ScopeAction::CreateNew=> {
            let c=f.creation.ok_or(("For an admissible createNew, supply a non-null creation object with construction, cited clause ID and 1–8 editable parts. Use a cited unsupportedClause only for a separate unsupported instruction; otherwise keep it null.","composition_fact_creation_required"))?;
            let part_count=c.parts.len();
            let track_count=c.parts.iter().map(|p| p.tracks.len()).sum::<usize>();
            if !(1..=8).contains(&part_count) {
                return Err(("Give one to eight distinct editable part rows, one row per intended part. Leave stationary parts' tracks empty. Do not count frame or angle numerals as parts.","composition_fact_part_count"));
            }
            if c.parts.iter().any(|p|p.tracks.len()>2) {
                return Err(("Use at most two distinct motion properties per part. Keyframe times, turns and different phases of one property are not additional tracks.","composition_fact_part_track_count"));
            }
            if c.parts.iter().any(|p|p.tracks.iter().map(|t|t.property).collect::<BTreeSet<_>>().len()!=p.tracks.len()) {
                return Err(("List each motion property only once on its own part. Cite the exact original clause for that property. Keep independent moving parts in distinct part rows.","composition_fact_duplicate_track_property"));
            }
            if track_count>8 {
                return Err(("Use at most eight motion tracks across the scene; do not repeat frame times, phases, turns or duplicate tracks. If the full request truly exceeds that limit, ask to narrow the scope rather than dropping required motion.","composition_fact_scene_track_count"));
            }
            let tracks=c.parts.iter().flat_map(|p|p.tracks.iter()).map(|t|t.property);
            match c.construction {
                Construction::PlainNativeSolid if c.parts.iter().any(|p| matches!(p.kind,PartKind::DesignedPart)) =>
                    CompositionRoute::Clarify(Why::ConflictingFacts),
                Construction::PlainNativeSolid if part_count>4 || c.parts.iter().any(|p|p.tracks.len()>1) =>
                    CompositionRoute::Clarify(Why::ExceedsFlatSolids),
                Construction::PlainNativeSolid if tracks.clone().any(|track|track==TrackProperty::OtherMotion) =>
                    CompositionRoute::Clarify(Why::UnsupportedFact),
                Construction::PlainNativeSolid=>CompositionRoute::Native(tracks.filter_map(|track|match track {
                    TrackProperty::Opacity=>Some(MotionAffordance::Opacity), TrackProperty::Rotation=>Some(MotionAffordance::Rotation),
                    TrackProperty::OtherMotion=>None,
                }).collect(),part_count,track_count),
                Construction::InventedArtwork=>CompositionRoute::Design(c.parts.iter().flat_map(|p|p.tracks.iter())
                    .filter(|t|t.property==TrackProperty::Rotation).map(|t|t.clause_id).collect()),
                Construction::Unclear=>CompositionRoute::Clarify(Why::TargetUnclear),
            }
        },
    };
    Ok((f.goal,route))
}

/// Scope's duration fields cite only numbers in the current raw brief.
pub(super) fn bind_duration_evidence(schema: &mut Value, clauses: &[String]) {
    let mut values = BTreeSet::new();
    let mut ids = Vec::new();
    for (id, clause) in clauses.iter().enumerate() {
        let durations = duration_evidence(clause)
            .into_iter()
            .filter(|ms| (1..=120_000).contains(ms))
            .collect::<Vec<_>>();
        if !durations.is_empty() {
            ids.push(id);
            values.extend(durations);
        }
    }
    if ids.is_empty() {
        schema["properties"]["targetMs"] = json!({"const":null});
        schema["properties"]["durationClauseId"] = json!({"const":null});
        schema["properties"]["durationPolicy"] = json!({"const":"target"});
    } else {
        schema["properties"]["targetMs"] = json!({"oneOf":[{"type":"null"},{"enum":values}]});
        schema["properties"]["durationClauseId"] = json!({"oneOf":[{"type":"null"},{"enum":ids}]});
    }
}

// Numeric duration evidence only. Never use this check to classify a brief or
// infer an output. Unsupported formats require an explicit numeric restatement.
fn duration_evidence(clause: &str) -> Vec<u64> {
    duration_mentions(clause)
        .into_iter()
        .map(|(ms, _)| ms)
        .collect()
}

// Only adjacent, explicit numeric ceilings can relax the minimum duration.
// Ambiguous repetitions, indirect instructions, ranges and unsupported wording
// require a target or clarification. This is evidence validation, not routing.
fn explicit_ceiling(before: &str, after: &str) -> bool {
    let words = |c: char| c.is_whitespace() || matches!(c, '-' | '‑' | '–');
    let prefix = before.trim_end_matches(words);
    let suffix = after.trim_start_matches(words);
    let boundary = |c: char| !c.is_alphanumeric() && c != '_';
    let leading = [
        "up to",
        "at most",
        "maximum",
        "maximum of",
        "max",
        "no more than",
        "no longer than",
    ]
    .iter()
    .any(|phrase| {
        prefix.strip_suffix(phrase).is_some_and(|rest| {
            (rest.is_empty() || rest.ends_with(boundary)) && !rest.trim_end().ends_with("not")
        })
    });
    leading
        || ["maximum", "max", "at most"].iter().any(|phrase| {
            suffix
                .strip_prefix(phrase)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(boundary))
        })
}

fn duration_mentions(clause: &str) -> Vec<(u64, bool)> {
    let lower = clause.to_ascii_lowercase();
    lower
        .match_indices(|c: char| c.is_ascii_digit())
        .filter_map(|(i, _)| {
            if i > 0 && lower.as_bytes()[i - 1].is_ascii_digit() {
                return None;
            }
            let tail = &lower[i..];
            let n = tail.bytes().take_while(u8::is_ascii_digit).count();
            let units = tail[n..].trim_start_matches([' ', '-', '‑', '–']);
            let unit = units
                .split(|c: char| !c.is_ascii_alphabetic())
                .next()
                .unwrap_or_default();
            let scale = match unit {
                "ms" | "millisecond" | "milliseconds" => 1,
                "s" | "sec" | "secs" | "second" | "seconds" => 1000,
                "m" | "min" | "mins" | "minute" | "minutes" => 60_000,
                _ => return None,
            };
            let ms = tail[..n].parse::<u64>().ok()?.checked_mul(scale)?;
            let before = lower[..i].replace(['-', '‑', '–'], " ");
            Some((ms, explicit_ceiling(&before, &units[unit.len()..])))
        })
        .collect()
}

fn supports_duration(clause: &str, target: u64) -> bool {
    duration_evidence(clause).contains(&target)
}

/// A narrow completeness check for unambiguous caption deliverable clauses.
/// This never infers work or authorizes edits. The semantic scope pass still
/// decides references, exclusions, qualifiers and whether the brief is a story.
fn explicit_editable_caption_request(clause: &str) -> bool {
    let clause = clause
        .trim()
        .trim_end_matches(['.', '!'])
        .to_ascii_lowercase();
    if [
        "add editable captions",
        "include editable captions",
        "provide editable captions",
    ]
    .contains(&clause.as_str())
    {
        return true;
    }
    let imperative = ["make ", "create ", "cut ", "edit ", "produce ", "prepare "]
        .iter()
        .any(|verb| clause.starts_with(verb));
    let excludes_or_qualifies = clause.split(|c: char| !c.is_alphanumeric()).any(|word| {
        matches!(
            word,
            "no" | "not" | "without" | "if" | "optional" | "maybe" | "unless" | "except"
        )
    });
    imperative
        && !excludes_or_qualifies
        && (clause.ends_with(" with editable captions")
            || clause.ends_with(" and editable captions"))
}

/// Observe the first rejected boundary using the matching wire contract.
/// Each reported category is fixed; no brief/report text is printed.
#[cfg(any(test,debug_assertions))]
pub(super) fn private_disjoint_reject_reason(value: &Value) -> &'static str {
    let Some(fields) = value.as_object() else { return "scope_not_object"; };
    if !matches!(value["kind"].as_str(), Some("design" | "projectEdit" | "story" | "explain" | "clarify")) {
        return "scope_kind";
    }
    if check_disjoint_model_report(value).is_err() { return "scope_wrong_kind_fields"; }
    if !value["goal"].is_string() { return "scope_missing_or_typed_goal"; }
    match value["kind"].as_str() {
        Some("story") if !value["audience"].is_string() || !value["directives"].is_array() =>
            return "scope_story_field_type",
        Some("explain") if !value["userReply"].is_string() =>
            return "scope_user_reply",
        Some("clarify") if !value["question"].is_string() =>
            return "scope_question",
        _ => (),
    }
    if let Some(batch) = fields.get("directBatch").filter(|value| !value.is_null()) {
        if let Err(message) = super::direct_batch_prototype::validate_report(batch.clone()) {
            return match message.as_str() {
                "Return 1–8 native operations" => "batch_container_or_count",
                "Use only the typed operation schema" => "batch_operation_shape",
                "Duplicate new identifier" => "batch_duplicate_new_layer",
                "Fast rotation keys are only for newly created layers; use ordinary preview for other motion" => "batch_rotation_target",
                _ => "batch_operation_bounds",
            };
        }
    }
    if serde_json::from_value::<Selection>(value.clone()).is_err() { return "scope_field_type"; }
    "scope_semantic_validation"
}

#[cfg(test)]
#[test]
fn disjoint_rejection_does_not_require_legacy_story_fields_on_other_branches() {
    assert_eq!(private_disjoint_reject_reason(&json!({"kind":"projectEdit","goal":"Native motion","directBatch":{"operations":[{"kind":"shape","id":"new-layer"}]}})), "batch_operation_shape");
    assert_eq!(private_disjoint_reject_reason(&json!({"kind":"design","goal":"Card","audience":null})), "scope_wrong_kind_fields");
    assert_eq!(private_disjoint_reject_reason(&json!({"kind":"projectEdit","goal":"Native motion"})), "scope_semantic_validation");
    assert_eq!(private_disjoint_reject_reason(&json!({"kind":"story","goal":"Edit","audience":5})), "scope_story_field_type");
}

/// Called only for a rejected report. Convert observed shapes into a fixed
/// vocabulary before writing any diagnostics. Never return input bytes.
#[cfg(any(test,debug_assertions))]
pub(super) fn private_reject_reason(value: &Value, parse_message: &str) -> &'static str {
    let Some(fields)=value.as_object() else { return "scope_not_object"; };
    if value.to_string().len()>4096 { return "scope_size"; }
    let scope_keys=["kind","sourceId","sourceIds","targetMs","durationClauseId","durationPolicy",
        "goal","audience","userReply","question","directives","narrationDraft","directBatch"];
    if fields.keys().any(|k| !scope_keys.contains(&k.as_str())) { return "scope_unknown_field"; }
    let kind=value["kind"].as_str().unwrap_or("");
    if !["design","projectEdit","story","explain","clarify"].contains(&kind) { return "scope_kind"; }
    if !value["goal"].is_string() || !value["audience"].is_string() || !value["directives"].is_array() {
        return "scope_required_field";
    }
    if let Some(batch)=fields.get("directBatch").filter(|value| !value.is_null()) {
        if kind!="projectEdit" { return "batch_non_edit"; }
        if let Err(message)=super::direct_batch_prototype::validate_report(batch.clone()) {
            return match message.as_str() {
                "Return 1–8 native operations" => "batch_container_or_count",
                "Use only the typed operation schema" => "batch_operation_shape",
                "Duplicate new identifier" => "batch_duplicate_new_layer",
                "Fast rotation keys are only for newly created layers; use ordinary preview for other motion" => "batch_rotation_target",
                _ => "batch_operation_bounds",
            }
        }
    }
    if parse_message == super::direct_batch_prototype::UNBOUND_LAYER { return "batch_layer_unbound"; }
    if parse_message.starts_with("A new layer ID already exists") { return "batch_layer_id_collision"; }
    if parse_message.starts_with("A field does not belong") { return "scope_wrong_kind_fields"; }
    if kind=="projectEdit" && (!value["targetMs"].is_null() || !value["durationClauseId"].is_null()
        || !value["sourceId"].is_null() || value["sourceIds"].as_array().is_some_and(|v| !v.is_empty())
        || value["directives"].as_array().is_some_and(|v|!v.is_empty())
        || !value["narrationDraft"].is_null()) {
        return "direct_edit_contains_story_fields";
    }
    if parse_message.starts_with("For explain include") || parse_message.starts_with("Only an advisory") {
        return "scope_user_reply";
    }
    if serde_json::from_value::<Selection>(value.clone()).is_err() { return "scope_field_type"; }
    "scope_semantic_validation"
}
/// Give the isolated retry actionable field-level feedback without changing validation.
#[cfg(debug_assertions)]
pub(super) fn isolated_direct_edit_retry(value: &Value, message: &str) -> Option<String> {
    if value["kind"] != "projectEdit" {
        return None;
    }
    let mut fixes = Vec::new();
    for (key, instruction) in [
        ("sourceId", "set sourceId to null"),
        ("targetMs", "set targetMs to null"),
        ("durationClauseId", "set durationClauseId to null"),
        ("narrationDraft", "omit narrationDraft"),
        ("userReply", "omit userReply or set it to null, not an empty string"),
        ("question", "set question to null"),
    ] {
        if !value[key].is_null() {
            fixes.push(instruction);
        }
    }
    if value["sourceIds"].as_array().is_some_and(|v| !v.is_empty()) {
        fixes.push("omit sourceIds");
    }
    if value["directives"].as_array().is_some_and(|v| !v.is_empty()) {
        fixes.push("clear directives: return directives as {} in the response");
    }
    if value["durationPolicy"].as_str().is_some_and(|v| v != "target") {
        fixes.push("set durationPolicy to target");
    }
    if fixes.is_empty() {
        return None;
    }
    Some(format!(
        "{message} In the rejected direct edit, correct these exact fields: {}. Keep kind=projectEdit and preserve the original brief and edit goal. Timing to preserve is an edit constraint, not a request for a timed story deliverable.",
        fixes.join("; ")
    ))
}

#[cfg(test)]
#[test]
fn isolated_direct_retry_names_only_incompatible_fields_without_echoing_values() {
    let old = json!({"kind":"projectEdit","goal":"private copy","sourceId":null,
        "targetMs":null,"durationPolicy":"target","userReply":"","directives":[{"output":"speakerLabel"}]});
    let feedback = isolated_direct_edit_retry(&old, "Rejected").unwrap();
    assert!(feedback.contains("directives as {}"));
    assert!(feedback.contains("omit userReply"));
    assert!(!feedback.contains("targetMs"));
    assert!(!feedback.contains("private copy"));
    assert!(isolated_direct_edit_retry(&json!({"kind":"story","directives":[{}]}), "Rejected").is_none());
    assert!(isolated_direct_edit_retry(&json!({"kind":"projectEdit","directives":[]}), "Rejected").is_none());
}

pub fn parse(
    value: Value,
    raw_brief: &str,
    allowed_sources: &[String],
) -> Result<WorkOrder, String> {
    parse_scoped(value, raw_brief, allowed_sources, false)
}

pub fn parse_scoped(
    value: Value,
    raw_brief: &str,
    allowed_sources: &[String],
    approved_reference: bool,
) -> Result<WorkOrder, String> {
    if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 4096 {
        return Err("Work order exceeds 4096 bytes".into());
    }
    let mut selection: Selection = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let clauses = source_clauses(raw_brief)?;
    if selection.goal.trim().is_empty()
        || selection.goal.len() > 1024
        || selection.audience.len() > 256
        || selection.directives.len() > 12
    {
        return Err("Missing goal or excessive work order details".into());
    }
    if let Some(batch)=selection.direct_batch.as_ref() {
        if selection.kind != WorkKind::ProjectEdit {
            return Err("Only direct project edits may provide a native batch.".into());
        }
        super::direct_batch_prototype::validate_report(batch.clone())?;
    }
    if selection.kind == WorkKind::Explain {
        if !selection.user_reply.as_deref().is_some_and(|reply| {
            let reply = reply.trim();
            !reply.is_empty() && reply.len() <= 1024 && reply != selection.goal.trim()
                && !reply.chars().any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
        }) {
            return Err("For explain include a separate userReply that answers the user in natural language. Do not repeat the internal goal or describe classification. Do not request tools.".into());
        }
    } else if selection.user_reply.is_some() {
        return Err("Only an advisory explain report may contain userReply".into());
    }
    if selection.question.is_some() != (selection.kind == WorkKind::Clarify)
        || selection
            .question
            .as_ref()
            .is_some_and(|q| q.trim().is_empty() || q.len() > 256)
    {
        return Err("Only clarification may include one focused question".into());
    }
    if matches!(selection.kind, WorkKind::ProjectEdit | WorkKind::Explain)
        && (selection.source_id.is_some() || !selection.source_ids.is_empty()
            || selection.target_ms.is_some() || selection.duration_clause_id.is_some()
            || selection.duration_policy!=DurationPolicy::Target
            || !selection.directives.is_empty() || selection.narration_draft.is_some())
    {
        return Err("A direct composition edit or advisory reply must not include source clips, runtime, narration or story directives.".into());
    }
    // Resolve the explicit collective reference against the host's scoped
    // clip list. The model still determines whether this is production work.
    if selection.kind == WorkKind::Story
        && !approved_reference
        && allowed_sources.len() >= 2
        && clauses.iter().any(|clause| {
            let lower = clause.trim_start().to_ascii_lowercase();
            (lower.starts_with("use both ") && allowed_sources.len() == 2
                || lower.starts_with("combine both ") && allowed_sources.len() == 2
                || lower.starts_with("use all "))
                && lower
                    .split_whitespace()
                    .take(6)
                    .any(|word| word.trim_matches(|c: char| !c.is_alphabetic()) == "clips")
        })
    {
        if selection.source_id.is_some()
            || !selection.source_ids.is_empty()
                && selection.source_ids.iter().collect::<BTreeSet<_>>()
                    != allowed_sources.iter().collect::<BTreeSet<_>>()
        {
            return Err("The brief explicitly uses the complete bound clip set. Return that exact sourceIds set and sourceId=null.".into());
        }
        selection.source_ids = allowed_sources.to_vec();
    }
    if selection
        .source_id
        .as_ref()
        .is_some_and(|id| id.trim().is_empty() || !allowed_sources.contains(id))
    {
        return Err("Select a source from this project's bound references".into());
    }
    if !selection.source_ids.is_empty()
        && (selection.kind != WorkKind::Story
            || selection.source_id.is_some()
            || !(2..=8).contains(&selection.source_ids.len())
            || selection
                .source_ids
                .iter()
                .any(|id| !allowed_sources.contains(id))
            || selection.source_ids.iter().collect::<BTreeSet<_>>().len()
                != selection.source_ids.len())
    {
        return Err(
            "A multi-source edit must use unique linked media references from the current scope."
                .into(),
        );
    }
    let picture_cutaway = selection.directives.iter().any(|directive| {
        directive.output == Deliverable::Post(PostPass::PictureCutaway)
            && directive.scope == Scope::Requested
    });
    let shorten_story = selection.directives.iter().any(|directive| {
        directive.output == Deliverable::Post(PostPass::ShortenStory)
            && directive.scope == Scope::Requested
    });
    let reorder_story = selection.directives.iter().any(|directive| {
        directive.output == Deliverable::Post(PostPass::ReorderStory)
            && directive.scope == Scope::Requested
    });
    if reorder_story
        && (!approved_reference
            || selection.target_ms.is_some()
            || selection.source_id.is_some()
            || !selection.source_ids.is_empty())
    {
        return Err(
            "Reordering requires the approved cut, with its original duration and source set."
                .into(),
        );
    }
    let saved_narration = approved_reference
        && selection.kind == WorkKind::Story
        && selection.directives.iter().any(|directive| {
            directive.output == Deliverable::Writing(Writing::OriginalCopy)
                && directive.scope == Scope::Requested
        });
    if selection.narration_draft.is_some() && !saved_narration {
        return Err(
            "Draft narration only when new copy is explicitly requested for the approved cut."
                .into(),
        );
    }
    if saved_narration
        && (selection.target_ms.is_some()
            || selection.source_id.is_some()
            || !selection.source_ids.is_empty())
    {
        return Err("A narration draft keeps the approved source clips and duration target. Use only the narration estimate.".into());
    }
    if picture_cutaway && (!approved_reference || selection.target_ms.is_some()) {
        return Err(
            "A picture cutaway needs one approved story join, not a new edit duration.".into(),
        );
    }
    match (selection.target_ms, selection.duration_clause_id) {
        (None, None) => {
            if selection.kind == WorkKind::Story
                && !picture_cutaway
                && !saved_narration
                && !reorder_story
                && clauses.iter().any(|c| !duration_evidence(c).is_empty())
            {
                return Err("The original brief contains numeric duration evidence. Resolve its requested target and cite durationClauseId; do not report a supplied duration as missing.".into());
            }
        }
        (Some(ms @ 1..=120_000), Some(id))
            if clauses.get(id).is_some_and(|c| supports_duration(c, ms)) => {}
        _ => {
            return Err(
                "What is the target duration in seconds? Cite its numeric duration clause.".into(),
            )
        }
    }
    if selection.duration_policy == DurationPolicy::Maximum {
        let (Some(ms), Some(id)) = (selection.target_ms, selection.duration_clause_id) else {
            return Err("Maximum needs a cited numeric ceiling.".into());
        };
        // The checks above already verified this clause has a matching duration.
        if duration_mentions(&clauses[id])
            .iter()
            .any(|&(value, ceiling)| value == ms && !ceiling)
        {
            return Err("The cited duration has no unambiguous ceiling. Use target for a requested runtime, or cite an explicit limit such as up to 60 seconds.".into());
        }
    }
    if selection.kind == WorkKind::Story {
        for (id, clause) in clauses.iter().enumerate() {
            let lower = clause.to_ascii_lowercase();
            let words = lower
                .split(|c: char| !c.is_alphanumeric())
                .collect::<BTreeSet<_>>();
            if ["no", "not", "without", "optional", "suggest", "maybe"]
                .iter()
                .any(|word| words.contains(word))
            {
                continue;
            }
            let beats = !approved_reference
                && ["hook", "context", "payoff"]
                    .iter()
                    .all(|word| words.contains(word));
            let caption_style = !shorten_story
                && words.contains("captions")
                && ["style", "styled", "restyle", "typography"]
                    .iter()
                    .any(|word| words.contains(word));
            for (explicit, output) in [
                (beats, Deliverable::Writing(Writing::StoryBeats)),
                (caption_style, Deliverable::Post(PostPass::CaptionLook)),
            ] {
                if !explicit {
                    continue;
                }
                match selection
                    .directives
                    .iter()
                    .find(|directive| directive.output == output)
                {
                    Some(directive) if directive.scope != Scope::Requested => {
                        return Err(format!("Clause {id} explicitly requests {}. Resolve it against any exclusion before preparing the edit.", serde_json::to_string(&output).map_err(|error| error.to_string())?));
                    }
                    Some(_) => {}
                    None => selection.directives.push(Directive {
                        output,
                        scope: Scope::Requested,
                        clause_id: id,
                    }),
                }
            }
        }
        if selection.directives.len() > 12 {
            return Err("The story scope has more than twelve bounded directives.".into());
        }
    }
    let mut requested = BTreeSet::new();
    let mut post = BTreeSet::new();
    let mut writing = WritingRequest::default();
    let mut seen = BTreeMap::new();
    for d in &selection.directives {
        if selection.kind != WorkKind::Story || d.clause_id >= clauses.len() {
            return Err(
                "Story directives require valid original brief clause IDs and a story order. For a direct edit to the active composition use projectEdit with no story directives".into(),
            );
        }
        if approved_reference
            && !matches!(
                d.output,
                Deliverable::Writing(Writing::OriginalCopy)
                    | Deliverable::Post(
                        PostPass::CaptionLook
                            | PostPass::GraphicLook
                            | PostPass::AudioFinish
                            | PostPass::TransitionReview
                            | PostPass::PictureCutaway
                            | PostPass::ShortenStory
                            | PostPass::ReorderStory
                            | PostPass::ReuseReference
                    )
            )
        {
            return Err("An approved reference can be styled or finished here. Editorial changes require a separate review.".into());
        }
        if d.output == Deliverable::Story(Output::Cut) && d.scope == Scope::Excluded {
            return Err("Story conflicts with excluded cut. Re-evaluate the source edit and its exclusions.".into());
        }
        if let Some((prior, clause_id)) = seen.insert(d.output.clone(), (d.scope, d.clause_id)) {
            if prior != d.scope {
                return Err(format!(
                    "Scope draft conflicts for {} at clauses {} ({:?}) and {} ({:?}). Apply exclusions only to direct prohibitions. A placement, layout or preservation constraint on an output does not exclude that output.",
                    serde_json::to_string(&d.output).map_err(|e| e.to_string())?,
                    clause_id,
                    prior,
                    d.clause_id,
                    d.scope
                ));
            }
            // Multiple clauses may support one deliverable. Keep the
            // evidence; requested outputs remain a set, never duplicate work.
        }
        if d.scope == Scope::Requested {
            match &d.output {
                Deliverable::Story(output) => {
                    requested.insert(output.clone());
                }
                Deliverable::Group(OutputGroup::Graphics) => {}
                Deliverable::Post(pass) => {
                    post.insert(*pass);
                }
                Deliverable::Writing(Writing::StoryBeats) => writing.requested_story_beats = true,
                Deliverable::Writing(Writing::OriginalCopy) => {
                    writing.requested_original_copy = true
                }
            }
        }
    }
    if saved_narration {
        if post.iter().any(|pass| *pass != PostPass::ReuseReference) {
            return Err(
                "Send the narration draft separately from timing, design and finishing changes."
                    .into(),
            );
        }
        let cited_request = selection.directives.iter().any(|directive| {
            if directive.output != Deliverable::Writing(Writing::OriginalCopy)
                || directive.scope != Scope::Requested
            {
                return false;
            }
            let clause = clauses[directive.clause_id].to_ascii_lowercase();
            let phrase = clause.trim_start();
            !["no ", "do not ", "don't ", "without "]
                .iter()
                .any(|negative| phrase.starts_with(*negative))
                && [
                    "narration",
                    "voiceover",
                    "voice-over",
                    "voice over",
                    "spoken bridge",
                    "vo",
                ]
                .iter()
                .any(|term| {
                    phrase
                        .split(|c: char| !c.is_alphanumeric() && c != '-')
                        .any(|word| word == *term)
                        || (term.contains(' ') && phrase.contains(*term))
                })
        });
        if !cited_request || selection.narration_draft.is_none() {
            return Err("Cite the explicit request for new narration and supply a draft at a supplied join, or ask a focused question.".into());
        }
        post.insert(PostPass::ReuseReference);
    }
    if post.contains(&PostPass::ShortenStory) {
        if !approved_reference || selection.target_ms.is_none() {
            return Err(
                "Shortening requires an approved story and an explicit shorter duration.".into(),
            );
        }
        if post
            .iter()
            .any(|pass| !matches!(pass, PostPass::ShortenStory | PostPass::ReuseReference))
        {
            return Err(
                "Send the shorter-duration revision separately from design or finishing changes."
                    .into(),
            );
        }
    }
    if reorder_story
        && post
            .iter()
            .any(|pass| !matches!(pass, PostPass::ReorderStory | PostPass::ReuseReference))
    {
        return Err(
            "Send the reorder separately from shortening, design and finishing changes.".into(),
        );
    }
    let mut prerequisites = Vec::new();
    // Expand only prohibitions. Keep the group citation for review and prefer
    // explicit member evidence when the model also cited a specific exclusion.
    if let Some(group) = selection
        .directives
        .iter()
        .find(|d| d.output == Deliverable::Group(OutputGroup::Graphics))
        .cloned()
    {
        let members = [Output::OpeningTitle, Output::SpeakerLabel];
        match group.scope {
            Scope::Excluded => {
                for member in members {
                    let output = Deliverable::Story(member);
                    match seen.get(&output).map(|(scope, _)| *scope) {
                        Some(Scope::Requested) => {
                            return Err(format!(
                                "Graphics are excluded. Should {} be included?",
                                serde_json::to_string(&output).map_err(|e| e.to_string())?
                            ))
                        }
                        Some(Scope::Excluded) => {}
                        _ => selection.directives.push(Directive {
                            output,
                            scope: Scope::Excluded,
                            clause_id: group.clause_id,
                        }),
                    }
                }
            }
            Scope::Requested if !members.iter().any(|o| requested.contains(o)) => {
                prerequisites.push("Specify which graphics to include in the edit.".into());
            }
            Scope::Requested
                if !selection.directives.iter().any(|directive| {
                    directive.scope == Scope::Requested
                        && directive.clause_id == group.clause_id
                        && matches!(
                            directive.output,
                            Deliverable::Story(Output::OpeningTitle | Output::SpeakerLabel)
                        )
                }) =>
            {
                return Err(format!(
                    "Clause {} requests graphics but has no specific graphic tied to that clause. Use openingTitle for an explicitly requested opening title card and speakerLabel for an explicitly requested speaker identifier. If the brief truly leaves the type undetermined, ask which graphic is intended.",
                    group.clause_id
                ));
            }
            Scope::Requested | Scope::Optional => {}
        }
    }
    if selection.kind == WorkKind::Story {
        if approved_reference && post.iter().any(|pass| *pass != PostPass::ReuseReference) {
            post.insert(PostPass::ReuseReference);
        }
        if !requested.contains(&Output::Cut) && !post.contains(&PostPass::ReuseReference) {
            return Err("A story work order requires a requested cut directive. Re-evaluate the cited source-edit clause; storyBeats is optional planning work and cannot replace the cut. Advice-only work uses explain.".into());
        }
        if let Some(id) = clauses
            .iter()
            .position(|clause| explicit_editable_caption_request(clause))
        {
            if !selection.directives.iter().any(|d| {
                d.output == Deliverable::Story(Output::Captions)
                    && d.scope == Scope::Requested
                    && d.clause_id == id
            }) {
                return Err(format!("Clause {id} explicitly requires editable captions. Reconcile any conflict in the original brief, and cite that clause for requested captions if the edit proceeds."));
            }
        }
        if post.contains(&PostPass::CaptionLook)
            && !requested.contains(&Output::Captions)
            && !post.contains(&PostPass::ReuseReference)
        {
            return Err(
                "A caption design pass requires requested editable captions on the cut.".into(),
            );
        }
        if !picture_cutaway
            && !post.contains(&PostPass::ReuseReference)
            && selection.source_id.is_none()
            && selection.source_ids.is_empty()
        {
            prerequisites.push("Bind the source clip for this edit.".into());
        }
        if !picture_cutaway
            && !post.contains(&PostPass::ReuseReference)
            && selection.target_ms.is_none()
        {
            prerequisites.push("Specify the target edit duration in seconds.".into());
        }
    }
    Ok(WorkOrder {
        kind: selection.kind,
        source_id: selection.source_id,
        source_ids: selection.source_ids,
        target_ms: selection.target_ms,
        duration_clause_id: selection.duration_clause_id,
        duration_policy: selection.duration_policy,
        goal: selection.goal,
        user_reply: selection.user_reply,
        direct_batch: selection.direct_batch,
        audience: selection.audience,
        question: selection.question,
        directives: selection.directives,
        clauses,
        prerequisites,
        writing,
        narration_draft: selection.narration_draft,
        requested,
        post,
        grounded_design_intent:false,
        scoped_design_rotations:vec![],
        scoped_motion:BTreeSet::new(),
        scoped_solid_counts:None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRIEF: &str = "Edit a 30-second story with captions. No opening title; a speaker label could be useful. Suggest a story arc.";

    fn selection() -> Value {
        json!({
            "kind":"story","sourceId":"clip-A","targetMs":30000,"durationClauseId":0,
            "goal":"Short edit","audience":"","question":null,
            "directives":[
                {"output":"cut","scope":"requested","clauseId":0},
                {"output":"captions","scope":"requested","clauseId":0},
                {"output":"openingTitle","scope":"excluded","clauseId":1},
                {"output":"speakerLabel","scope":"optional","clauseId":2},
                {"output":"storyBeats","scope":"requested","clauseId":3}
            ]
        })
    }

    fn read(value: Value) -> Result<WorkOrder, String> {
        parse(value, BRIEF, &["clip-A".into()])
    }

    #[test]
    fn direct_motion_timing_remains_in_unchanged_brief_not_story_runtime() {
        for brief in [
            "Add three solids. Rotate each 180 degrees, one after another, for half a second each.",
            "Add a centered blue solid. Animate opacity from 0% at frame 0 to 100% at frame 24.",
        ] {
            let mut draft = json!({"kind":"projectEdit","sourceId":null,"targetMs":null,
                "durationClauseId":null,"durationPolicy":"target","goal":brief,
                "audience":"","question":null,"directives":[]});
            let accepted = parse(draft.clone(), brief, &[]).unwrap();
            assert_eq!(accepted.kind, WorkKind::ProjectEdit);
            assert_eq!(accepted.goal, brief);
            assert_eq!(accepted.target_ms, None);
            draft["targetMs"] = json!(500);
            draft["durationClauseId"] = json!(1);
            assert!(parse(draft, brief, &[]).unwrap_err().contains("runtime"));
        }
        assert_eq!(read(selection()).unwrap().target_ms, Some(30000));
    }

    #[test]
    fn approved_reference_scope_has_no_editorial_write_request() {
        let brief = "Restyle the approved title and captions.";
        let mut draft = selection();
        draft["targetMs"] = Value::Null;
        draft["durationClauseId"] = Value::Null;
        draft["directives"] = json!([
            {"output":"graphicLook","scope":"requested","clauseId":0},
            {"output":"captionLook","scope":"requested","clauseId":0},
        ]);
        let scope = parse_scoped(draft.clone(), brief, &["clip-A".into()], true).unwrap();
        assert!(scope.post.contains(&PostPass::ReuseReference));
        assert!(scope.story_outputs().is_empty());
        assert!(parse(draft.clone(), brief, &["clip-A".into()]).is_err());
        draft["directives"][0]["output"] = json!("cut");
        assert!(parse_scoped(draft, brief, &["clip-A".into()], true).is_err());
    }

    #[test]
    fn approved_duration_is_not_citable_in_a_restyle_brief_without_a_number() {
        let mut contract = schema(&[]);
        let clauses =
            source_clauses("Restyle the approved edit and keep its exact runtime.").unwrap();
        bind_duration_evidence(&mut contract, &clauses);
        assert_eq!(contract["properties"]["targetMs"], json!({"const":null}));
        assert_eq!(
            contract["properties"]["durationClauseId"],
            json!({"const":null})
        );
        let clauses = source_clauses("Make a 30-second cut. Keep its dialogue.").unwrap();
        bind_duration_evidence(&mut contract, &clauses);
        assert_eq!(
            contract["properties"]["targetMs"]["oneOf"][1]["enum"],
            json!([30000])
        );
        assert_eq!(
            contract["properties"]["durationClauseId"]["oneOf"][1]["enum"],
            json!([0])
        );
    }

    #[test]
    fn a_named_speaker_label_does_not_satisfy_a_separate_graphics_request() {
        let brief = "Make a 30-second story. Include an opening title. Add a speaker label.";
        let mut draft = selection();
        draft["directives"] = json!([
            {"output":"cut","scope":"requested","clauseId":0},
            {"output":"graphics","scope":"requested","clauseId":1},
            {"output":"speakerLabel","scope":"requested","clauseId":2}
        ]);
        assert!(parse(draft.clone(), brief, &["clip-A".into()])
            .unwrap_err()
            .contains("Clause 1 requests graphics"));
        draft["directives"][1]["output"] = json!("openingTitle");
        let scope = parse(draft, brief, &["clip-A".into()]).unwrap();
        assert!(scope.story_outputs().contains(&Output::OpeningTitle));
        assert!(scope.story_outputs().contains(&Output::SpeakerLabel));
    }

    #[test]
    fn missing_editable_captions_in_a_compound_request_must_be_resolved() {
        let brief = "Make a 30-second story using source speech and editable captions. No opening title; a speaker label could be useful. Suggest a story arc.";
        let mut omitted = selection();
        omitted["directives"].as_array_mut().unwrap().remove(1);
        assert!(parse(omitted.clone(), brief, &["clip-A".into()]).is_err());
        assert!(parse(selection(), brief, &["clip-A".into()]).is_ok());

        let spacing_only = "Make a 30-second story. No opening title; a speaker label could be useful. Suggest a story arc. Keep the label clear of captions.";
        let order = parse(omitted, spacing_only, &["clip-A".into()]).unwrap();
        assert!(!order.story_outputs().contains(&Output::Captions));
        assert!(!explicit_editable_caption_request(
            "Make a 30-second story without editable captions."
        ));
        assert!(!explicit_editable_caption_request(
            "Make a 30-second story with editable captions if available."
        ));
    }

    #[test]
    fn graphics_exclusion_is_scoped_and_keeps_original_evidence() {
        let mut value = selection();
        value["targetMs"] = json!(60000);
        value["directives"].as_array_mut().unwrap().truncate(2);
        value["directives"].as_array_mut().unwrap().push(json!({
            "output":"graphics","scope":"excluded","clauseId":1
        }));
        let brief =
            "Make a 60s spoken short with captions. No graphics, opening titles or speaker labels.";
        let parse_case = |v| parse(v, brief, &["clip-A".into()]);
        let order = parse_case(value.clone()).unwrap();
        assert_eq!(
            order.story_outputs(),
            BTreeSet::from([Output::Cut, Output::Captions])
        );
        assert!(order.prerequisites.is_empty());
        for member in [Output::OpeningTitle, Output::SpeakerLabel] {
            assert!(order
                .directives
                .iter()
                .any(|d| d.output == Deliverable::Story(member.clone())
                    && d.scope == Scope::Excluded
                    && d.clause_id == 1));
        }
        value["directives"].as_array_mut().unwrap().push(json!({
            "output":"speakerLabel","scope":"requested","clauseId":0
        }));
        assert!(parse_case(value).unwrap_err().contains("speakerLabel"));
    }

    #[test]
    fn generic_graphics_never_choose_a_treatment() {
        let mut value = selection();
        value["directives"].as_array_mut().unwrap().truncate(3);
        value["directives"][2]["output"] = json!("graphics");
        value["directives"][2]["scope"] = json!("optional");
        let optional = parse(
            value.clone(),
            "Edit a 30s story with captions. Consider graphics.",
            &["clip-A".into()],
        )
        .unwrap();
        assert!(optional.prerequisites.is_empty());
        assert_eq!(
            optional.story_outputs(),
            BTreeSet::from([Output::Cut, Output::Captions])
        );
        value["directives"][2]["scope"] = json!("requested");
        let brief = "Edit a 30s story with captions. Add graphics.";
        let generic = parse(value, brief, &["clip-A".into()]).unwrap();
        assert_eq!(generic.story_outputs(), optional.story_outputs());
        assert!(generic.prerequisites.iter().any(|p| p.contains("graphics")));
    }

    #[test]
    fn story_cannot_exclude_its_cut() {
        let mut value = selection();
        value["directives"][0]["scope"] = json!("excluded");
        assert!(read(value).unwrap_err().contains("excluded cut"));
    }

    #[test]
    fn repeated_supporting_evidence_does_not_repeat_the_requested_operation() {
        let mut value = selection();
        value["directives"].as_array_mut().unwrap().truncate(2);
        let brief="Edit a 30-second story with captions. Use actual source speech to explain the problem.";
        let parse_case = |value| parse(value, brief, &["clip-A".into()]);
        value["directives"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"output":"cut","scope":"requested","clauseId":1}));
        let order = parse_case(value.clone()).unwrap();
        assert_eq!(
            order.story_outputs(),
            BTreeSet::from([Output::Cut, Output::Captions])
        );
        let evidence = order
            .directives
            .iter()
            .filter(|d| d.output == Deliverable::Story(Output::Cut))
            .map(|d| d.clause_id)
            .collect::<Vec<_>>();
        assert_eq!(evidence, vec![0, 1]);
        value["directives"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["scope"] = serde_json::json!("excluded");
        assert!(parse_case(value).is_err());
    }

    #[test]
    fn story_cannot_replace_its_cut_with_a_writing_stage() {
        let mut value = selection();
        value["directives"].as_array_mut().unwrap().remove(0);
        assert!(read(value).unwrap_err().contains("requested cut directive"));
    }

    #[test]
    fn only_cited_requests_enter_the_plan() {
        let order = read(selection()).unwrap();
        assert_eq!(
            order.story_outputs(),
            BTreeSet::from([Output::Cut, Output::Captions])
        );
        assert_eq!(
            order.clauses[order.directives[2].clause_id],
            "No opening title;"
        );
        assert_eq!(order.directives[3].scope, Scope::Optional);
        assert!(order.writing.requested_story_beats && !order.writing.requested_original_copy);
        assert!(order.prerequisites.is_empty());
        let mut invalid = selection();
        invalid["directives"][4]["clauseId"] = json!(4);
        assert!(read(invalid).is_err());
    }

    #[test]
    fn conflicting_outputs_and_authority_injection_are_rejected() {
        let mut conflict = selection();
        conflict["directives"].as_array_mut().unwrap().push(json!({
            "output":"openingTitle","scope":"requested","clauseId":0
        }));
        assert!(read(conflict).unwrap_err().contains("openingTitle"));
        let mut injected = selection();
        injected["grant"] = json!(true);
        assert!(read(injected).is_err());
        let mut nested = selection();
        nested["directives"][1]["approved"] = json!(true);
        assert!(read(nested).is_err());
    }

    #[test]
    fn missing_source_and_target_leave_story_meaning_intact() {
        assert!(parse(selection(), BRIEF, &["clip-B".into()]).is_err());
        let mut missing = selection();
        missing["sourceId"] = Value::Null;
        missing["targetMs"] = Value::Null;
        missing["durationClauseId"] = Value::Null;
        let order = parse(missing, "Edit a story with captions. No opening title; a speaker label could be useful. Suggest a story arc.", &[]).unwrap();
        assert_eq!(order.kind, WorkKind::Story);
        assert_eq!(order.prerequisites.len(), 2);
        assert!(order.question.is_none());
    }

    #[test]
    fn target_duration_rejects_underfill_but_explicit_ceiling_allows_it() {
        assert!(DurationPolicy::Target.check(60000, 51440).is_err());
        assert!(DurationPolicy::Target.check(60000, 57000).is_ok());
        assert!(DurationPolicy::Maximum.check(60000, 51440).is_ok());
        assert!(DurationPolicy::Maximum.check(60000, 60001).is_err());
    }

    #[test]
    fn plain_target_cannot_be_relaxed_by_model_policy() {
        let mut value = selection();
        value["targetMs"] = json!(60_000);
        value["durationPolicy"] = json!("maximum");
        value["directives"].as_array_mut().unwrap().truncate(2);
        for brief in [
            "Edit a 60s story with captions.",
            "Use up to 5s of titles in a 60s story.",
            "From a maximum of 60s of footage make a 60s cut.",
            "Make a 60s story. At most 60s of footage is available.",
            "Make a 60s story with maximum contrast.",
        ] {
            assert!(
                parse(value.clone(), brief, &["clip-A".into()])
                    .unwrap_err()
                    .contains("ceiling"),
                "{brief}"
            );
        }
        value["targetMs"] = Value::Null;
        value["durationClauseId"] = Value::Null;
        assert!(parse(value, "Edit a story.", &["clip-A".into()]).is_err());
    }

    #[test]
    fn numeric_ceiling_must_modify_the_cited_duration() {
        let mut value = selection();
        value["targetMs"] = json!(60_000);
        value["durationPolicy"] = json!("maximum");
        value["directives"].as_array_mut().unwrap().truncate(2);
        for brief in [
            "Make a cut up to 60 seconds.",
            "At most 1 minute of speech.",
            "Cut to a maximum of 60s.",
            "Edit a 60-second maximum story.",
            "Use an up-to-60-second cut.",
        ] {
            let order = parse(value.clone(), brief, &["clip-A".into()]).unwrap();
            assert_eq!(order.duration_policy, DurationPolicy::Maximum);
            assert!(order.duration_policy.check(60_000, 51_440).is_ok());
        }
    }

    #[test]
    fn supplied_duration_cannot_be_silently_reported_missing() {
        let mut value = selection();
        value["targetMs"] = Value::Null;
        value["durationClauseId"] = Value::Null;
        assert!(read(value)
            .unwrap_err()
            .contains("numeric duration evidence"));
        assert_eq!(
            duration_evidence("60 seconds, 1 minute, and 300 ms"),
            vec![60000, 60000, 300]
        );
        assert!(duration_evidence("a 2026 interview").is_empty());
    }

    #[test]
    fn duration_requires_matching_evidence_and_budget() {
        assert!(supports_duration("60s cut", 60_000));
        assert!(supports_duration("1 minute", 60_000));
        assert!(!supports_duration("130s cut", 30_000));
        let mut value = selection();
        value["targetMs"] = json!(60_000);
        assert!(read(value).is_err());
        let mut value = selection();
        value["durationClauseId"] = json!(1);
        assert!(read(value).is_err());
    }

    #[test]
    fn explanation_and_clarification_cannot_start_story_work() {
        let mut value = selection();
        value["kind"] = json!("explain");
        assert!(read(value.clone()).is_err());
        value["directives"] = json!([]);
        value["sourceId"] = Value::Null;
        value["targetMs"] = Value::Null;
        value["durationClauseId"] = Value::Null;
        assert!(read(value.clone()).is_err());
        value["userReply"] = value["goal"].clone();
        assert!(read(value.clone()).is_err());
        value["userReply"] = json!("I can help you plan the edit.");
        assert!(read(value.clone()).unwrap().story_outputs().is_empty());
        value["kind"] = json!("clarify");
        value["userReply"] = Value::Null;
        assert!(read(value.clone()).is_err());
        value["question"] = json!("Which speaker should the edit follow?");
        assert!(read(value).unwrap().story_outputs().is_empty());
    }
}

#[cfg(test)]
#[test]
fn rejected_scope_has_only_allowlisted_field_codes_and_nullable_no_batch() {
    let base=json!({"kind":"projectEdit","sourceId":null,"targetMs":null,"durationClauseId":null,
        "durationPolicy":"target","goal":"internal fixture value","audience":"","question":null,
        "directives":[],"directBatch":null});
    let brief="Make the layer translucent.";
    assert!(parse(base.clone(),brief,&[]).unwrap().direct_batch.is_none());
    let cases=[
        (json!({"kind":"sensitive fixture"}),"scope_unknown_field"),
        (json!({"directBatch":{"operations":[{"kind":"shape","id":"hidden-id"}]}}),"batch_operation_shape"),
        (json!({"directBatch":{"operations":[{"kind":"property","layer":"hidden-id","property":"opacity","value":50}]}}),"batch_operation_bounds"),
        (json!({"targetMs":60000}),"direct_edit_contains_story_fields"),
        (json!({"directBatch":{"operations":[]}}),"batch_container_or_count"),
    ];
    for (i,(extra, expected)) in cases.into_iter().enumerate() {
        let mut value=base.clone();
        for (key,val) in extra.as_object().unwrap(){ value[key]=val.clone(); }
        if i==0 { value["not-a-wire-field"]=json!("sensitive fixture"); }
        let error=parse(value.clone(),brief,&[]).unwrap_err();
        assert_eq!(private_reject_reason(&value,&error),expected);
    }
}

#[cfg(test)]
#[test]
fn disjoint_pilot_schema_keeps_story_fields_out_of_direct_and_question_replies() {
    let mut base=schema(&[]);
    base["properties"]["directBatch"]=super::direct_batch_prototype::schema();
    let grammar=disjoint_model_schema(&base);
    let branches=grammar["oneOf"].as_array().unwrap();
    let branch=|kind:&str|branches.iter().find(|b|b["properties"]["kind"]["const"]==kind).unwrap();
    let direct=branch("projectEdit");
    assert_eq!(direct["required"],json!(["kind","goal"]));
    assert!(direct["properties"].get("directBatch").is_some());
    for key in ["sourceId","sourceIds","targetMs","durationPolicy","durationClauseId","directives","narrationDraft"] {
        assert!(direct["properties"].get(key).is_none());
        assert!(branch("explain")["properties"].get(key).is_none());
        let mut mixed=json!({"kind":"projectEdit","goal":"Direct edit"});
        mixed[key]=Value::Null;
        assert!(check_disjoint_model_report(&mixed).is_err());
    }
    assert_eq!(branch("story")["properties"]["directives"],base["properties"]["directives"]);
    let greeting=json!({"kind":"explain","goal":"Greeting","userReply":"Hi! What are you working on?"});
    check_disjoint_model_report(&greeting).unwrap();
    assert!(parse(greeting,"Hello",&[]).unwrap().user_reply.is_some());
    assert!(check_disjoint_model_report(&json!({"kind":"story","goal":"Unrelated","directBatch":null})).is_err());
}

#[cfg(test)]
#[test]
fn emit_isolated_scope_contract_for_local_diagnostic() {
    let Some(path) = std::env::var_os("AF_DIAGNOSTIC_SCHEMA") else { return; };
    assert!(super::direct_batch_prototype::enabled());
    let mut s = schema(&[]);
    bind_duration_evidence(&mut s, &["Design two distinct lower thirds".to_string()]);
    let result = serde_json::json!({"oneOf":[{"properties":{"kind":{"const":"finish"},
        "report":disjoint_model_schema(&s)}}]});
    std::fs::write(path, serde_json::to_vec(&result).unwrap()).unwrap();
}

#[cfg(test)]
fn cited_part(kind:&str,clause:usize,tracks: &[(&str,usize)]) -> Value {
    json!({"kind":kind,"clauseId":clause,"tracks":tracks.iter().map(|(property,id)|json!({
        "property":property,"clauseId":id})).collect::<Vec<_>>()})
}
#[cfg(test)]
fn cited_creation(construction:&str,parts:Vec<Value>)->Value {
    json!({"kind":"compositionRequest","goal":"Grounded editable creation","action":"createNew","actionClause":0,
         "targetClause":0,"unsupportedClause":null,"creation":{"construction":construction,"clauseId":0,"parts":parts}})
}

#[cfg(test)]
#[test]
fn cited_parts_derive_native_limits_and_motion_without_parallel_counts() {
    let solid=cited_part("rectangularSolid",0,&[("opacity",0)]);
    let f=cited_creation("plainNativeSolid",vec![solid.clone(),solid.clone(),solid.clone()]);
    let brief="Add three plain orange solids and fade each.";
    assert_eq!(route_composition_facts(f.clone(),brief).unwrap().1,CompositionRoute::Native(BTreeSet::from([MotionAffordance::Opacity]),3,3));
    let mut f=f;
    f["creation"]["parts"][1]["tracks"]=json!([{"property":"rotation","clauseId":0},{"property":"opacity","clauseId":0}]);
    assert_eq!(route_composition_facts(f,brief).unwrap().1,CompositionRoute::Clarify(FactClarifyReason::ExceedsFlatSolids));
    let invalid=cited_creation("plainNativeSolid",vec![solid.clone();5]);
    assert_eq!(route_composition_facts(invalid,brief).unwrap().1,CompositionRoute::Clarify(FactClarifyReason::ExceedsFlatSolids));
    let mixed=cited_creation("plainNativeSolid",vec![cited_part("designedPart",0,&[])]);
    assert_eq!(route_composition_facts(mixed,brief).unwrap().1,CompositionRoute::Clarify(FactClarifyReason::ConflictingFacts));
    let unsupported=cited_creation("plainNativeSolid",vec![cited_part("rectangularSolid",0,&[("otherMotion",0)])]);
    assert_eq!(route_composition_facts(unsupported,brief).unwrap().1,CompositionRoute::Clarify(FactClarifyReason::UnsupportedFact));
}

#[cfg(test)]
#[test]
fn creation_part_limits_name_the_exact_failure_without_dropping_requested_work() {
    let brief="Invent an editable sign with two hands. Turn one from frame 0 to frame 36. Turn the other in the opposite direction.";
    let still=cited_part("designedPart",0,&[]);
    let turn=cited_part("designedPart",0,&[("rotation",1)]);
    let combined=cited_part("designedPart",0,&[("rotation",1),("opacity",2)]);
    for (parts,reason) in [
        (vec![],"composition_fact_part_count"),
        (vec![still.clone();9],"composition_fact_part_count"),
        (vec![cited_part("designedPart",0,&[("rotation",1),("opacity",2),("otherMotion",2)])],"composition_fact_part_track_count"),
        (vec![cited_part("designedPart",0,&[("rotation",1),("rotation",2)])],"composition_fact_duplicate_track_property"),
        (vec![cited_part("designedPart",0,&[("rotation",1),("rotation",1)])],"composition_fact_duplicate_track_property"),
        (vec![combined;5],"composition_fact_scene_track_count")
    ] {
        assert_eq!(route_composition_facts(cited_creation("inventedArtwork",parts),brief).unwrap_err().1,reason);
    }
    assert_eq!(route_composition_facts(cited_creation("inventedArtwork",vec![still,turn,cited_part("designedPart",0,&[("rotation",2)])]),brief).unwrap().1,CompositionRoute::Design(vec![1,2]));
}

#[cfg(test)]
#[test]
fn cited_compound_creation_clock_and_gauge_leave_missing_or_mixed_targets_read_only() {
    for (brief,parts) in [
        ("Create an animated clock on a wall. Animate the clock from 12 o’clock to 6 o’clock over 30 frames.",vec![
            cited_part("designedPart",0,&[]),cited_part("designedPart",0,&[]),
            cited_part("designedPart",0,&[("rotation",1)]),cited_part("designedPart",0,&[("rotation",1)])]),
        ("Invent an editable abstract meter with a fixed frame and a moving needle. Sweep the needle while keeping the frame stationary.",vec![
            cited_part("designedPart",0,&[]),cited_part("designedPart",0,&[("rotation",1)])])
    ] {
        let f=cited_creation("inventedArtwork",parts);
        let rotations=if f["creation"]["parts"].as_array().unwrap().len()==4 {2} else {1};
        assert_eq!(route_composition_facts(f.clone(),brief).unwrap().1,CompositionRoute::Design(vec![1;rotations]));
        for (a,why) in [("mixed",FactClarifyReason::TargetMixed),("unclear",FactClarifyReason::TargetUnclear),
            ("editExistingLayerInActiveComp",FactClarifyReason::ExistingLayerUnavailable)] {
            let mut no_write=f.clone(); no_write["action"]=json!(a);
            assert_eq!(route_composition_facts(no_write,brief).unwrap().1,CompositionRoute::Clarify(why));
        }
        let mut advisory=f.clone();advisory["kind"]=json!("explain");
        assert!(route_composition_facts(advisory,brief).is_err());
        let mut bad=f.clone();bad["creation"]["parts"][1]["clauseId"]=json!(2);
        assert_eq!(route_composition_facts(bad,brief).unwrap_err().1,"composition_fact_citation");
        let mut bad=f.clone();bad["unsupportedClause"]=json!(0);
        assert_eq!(route_composition_facts(bad,brief).unwrap().1,CompositionRoute::Clarify(FactClarifyReason::UnsupportedFact));
        let mut bad=f.clone();bad["creation"]["parts"]=json!([]);
        assert_eq!(route_composition_facts(bad,brief).unwrap_err().1,"composition_fact_part_count");
        let mut bad=f.clone();bad["creation"]["parts"]=json!(vec![cited_part("designedPart",0,&[]);9]);
        assert!(route_composition_facts(bad,brief).is_err());
        let mut bad=f.clone();bad["creation"]["parts"][0]["tracks"]=json!([{"property":"rotation","clauseId":0},{"property":"rotation","clauseId":0}]);
        assert!(route_composition_facts(bad,brief).is_err());
        let mut bad=f;bad["creation"]=Value::Null;
        assert!(route_composition_facts(bad,brief).is_err());
    }
}
