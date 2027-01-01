//! Bounded, model-proposed user evidence. Verified quotations are not proof of
//! their semantic labels and never confer execution authority.
use super::{
    array, object, Action, Artifact, Draft, Origin, Property, Scope, TargetKind, UncertaintyKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Production,
    Explain,
    Review,
    Recommend,
    Plan,
    Inspect,
    Identify,
    Troubleshoot,
    Mixed,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    None,
    WholeObject,
    Word,
    Character,
    Glyph,
    TextRange,
    Mixed,
    Undetermined,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Timing {
    None,
    Audio,
    Cue,
    Undetermined,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Protection {
    pub property: Property,
    pub quote: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Evidence {
    pub schema_version: u8,
    pub mode: Mode,
    pub motion: Motion,
    pub timing: Timing,
    pub conceptual: bool,
    pub artifact: Artifact,
    pub artifact_quotes: Vec<String>,
    pub requested_quotes: Vec<String>,
    pub requested_actions: Vec<RequestedAction>,
    pub protections: Vec<Protection>,
    pub timing_quotes: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestedAction {
    pub action: Action,
    pub quote: String,
}
impl Evidence {
    pub const SYSTEM:&'static str="Select the user's requested outcomes and supporting original-source clause IDs only. This is the first read-only interpretation stage, not the final intent report. Production means create/change/animate a project; explain/review/recommend/plan remain distinct outcomes. Motion describes requested production motion, not animation merely mentioned in an explanation. Use none for static reposition/resize/recolour or source-text changes. Whole-object motion means time-varying motion, including a complete graphic's fade/opacity change; words/characters/glyphs mean internal relative motion. A spoken read, music or drum hits can supply audio synchronization; a timeline cue alone need not be audio. conceptual=true means a general knowledge question that needs no particular project asset. Identify artifact function from the words, not file availability. requestedActions select desired changes/outcomes with their original-source clauses. protections quote restrictions on other properties, not the changes themselves: requesting animation does not mean preserving animation. Include each explicit restriction, including fixed internal relationships of a rigid unit and unchanged wording. Synchronize actions must reference the original synchronization clause; Rust derives timing quotations. Every source selection must refer to the original request, never a paraphrase, schema illustration or diagnostic. Do not invent project facts, values, missing resources, measurements or authorization. List each requested action with its source clause; preserving a property is not a new recolour/replace operation. Do not add unrelated actions. Return only the host-selected finish envelope containing this small evidence report.";
    pub fn parse(value: Value, original: &str) -> Result<Self, String> {
        if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 8192 {
            return Err("Reconstructed evidence exceeds 8192 bytes".into());
        }
        let e: Self =
            serde_json::from_value(value).map_err(|e| format!("Invalid evidence report: {e}"))?;
        if e.schema_version != 3 || e.protections.len() > 8 {
            return Err("Invalid evidence version or protection count".into());
        }
        for (name, list, limit) in [
            ("artifactQuotes", &e.artifact_quotes, 6),
            ("requestedQuotes", &e.requested_quotes, 8),
            ("timingQuotes", &e.timing_quotes, 8),
        ] {
            if list.len() > limit
                || list
                    .iter()
                    .any(|q| q.trim().is_empty() || q.len() > 256 || !original.contains(q))
            {
                return Err(format!(
                    "{name}: quote up to {limit} exact original-request spans, each 1..256 UTF-8 bytes"
                ));
            }
        }
        if e.requested_quotes.is_empty()
            || (e.artifact != Artifact::Unknown && e.artifact_quotes.is_empty())
            || (e.timing == Timing::Audio && e.timing_quotes.is_empty())
        {
            return Err("Evidence needs requested-outcome quotations, known-artifact quotations and any audio-timing quotation".into());
        }
        if e.requested_actions.is_empty() || e.requested_actions.len() > 8 {
            return Err("Select 1..8 requested actions with original-source evidence".into());
        }
        for action in &e.requested_actions {
            if action.quote.trim().is_empty()
                || action.quote.len() > 256
                || !original.contains(&action.quote)
            {
                return Err(
                    "Every requested action requires exact original-source evidence".into(),
                );
            }
        }
        if matches!(e.mode, Mode::Production | Mode::Mixed) {
            if e.timing == Timing::Audio
                && !e
                    .requested_actions
                    .iter()
                    .any(|a| a.action == Action::Synchronize)
            {
                return Err("requestedActions must include synchronize when timing=audio; do not send contradictory extraction into compilation".into());
            }
            if !matches!(e.motion, Motion::None | Motion::Undetermined)
                && !e
                    .requested_actions
                    .iter()
                    .any(|a| matches!(a.action, Action::Animate | Action::Create))
            {
                return Err(
                    "requestedActions must include animate/create for requested production motion"
                        .into(),
                );
            }
        }
        for p in &e.protections {
            if p.quote.trim().is_empty() || p.quote.len() > 256 || !original.contains(&p.quote) {
                return Err("protections.quote: use an exact original-request restriction, not a paraphrase or diagnostic".into());
            }
            if p.property == Property::Animation && e.requested_quotes.contains(&p.quote) {
                return Err("An animation-change clause cannot also be its preservation requirement; separate the requested change from restrictions".into());
            }
        }
        Ok(e)
    }
    pub fn action_types_disagree(&self, draft: &Draft) -> bool {
        draft
            .operations
            .iter()
            .any(|o| !self.requested_actions.iter().any(|a| a.action == o.action))
            || self
                .requested_actions
                .iter()
                .any(|a| !draft.operations.iter().any(|o| o.action == a.action))
    }
    /// Compile an unresolved audio dependency from source-attributed intent.
    /// This supplies symbolic requirements only: no resource IDs, availability,
    /// permissions or new action types. Work on a clone so refusal is atomic.
    pub fn bind_audio_requirements(&self, draft: &Draft) -> Result<Draft, String> {
        let mut result = draft.clone();
        if self.timing != Timing::Audio
            || !matches!(self.mode, Mode::Production | Mode::Mixed)
            || !self
                .requested_actions
                .iter()
                .any(|a| a.action == Action::Synchronize)
        {
            return Ok(result);
        }
        // Multiple independent timing relationships require explicit bindings;
        // never associate all of them with the first source or audio target.
        if self
            .requested_actions
            .iter()
            .filter(|a| a.action == Action::Synchronize)
            .count()
            != 1
            || draft
                .operations
                .iter()
                .filter(|o| o.action == Action::Synchronize)
                .count()
                != 1
            || self.timing_quotes.len() != 1
        {
            return Ok(result);
        }
        let source = self
            .timing_quotes
            .first()
            .ok_or("Audio timing requires source evidence")?;
        for i in 0..result.operations.len() {
            if result.operations[i].action != Action::Synchronize {
                continue;
            }
            if !result.operations[i].targets.iter().any(|j| {
                result
                    .targets
                    .get(*j)
                    .is_some_and(|t| t.kind == TargetKind::Audio)
            }) {
                if result
                    .targets
                    .iter()
                    .filter(|t| t.kind == TargetKind::Audio)
                    .count()
                    > 1
                {
                    return Err(
                        "Multiple audio references require an explicit synchronization binding"
                            .into(),
                    );
                }
                let target = if let Some(j) = result
                    .targets
                    .iter()
                    .position(|t| t.kind == TargetKind::Audio)
                {
                    j
                } else {
                    if result.targets.len() >= 8 {
                        return Err(
                            "Cannot compile audio requirement: target budget exhausted".into()
                        );
                    }
                    result.targets.push(super::Target {
                        kind: TargetKind::Audio,
                        description: source.clone(),
                    });
                    result.targets.len() - 1
                };
                if result.operations[i].targets.len() >= 8 {
                    return Err(
                        "Cannot compile audio requirement: operation reference budget exhausted"
                            .into(),
                    );
                }
                result.operations[i].targets.push(target);
            }
            if !result
                .required_inputs
                .iter()
                .any(|v| v.operations.contains(&i))
            {
                if result.required_inputs.len() >= 8 {
                    return Err("Cannot compile audio requirement: input budget exhausted".into());
                }
                result.required_inputs.push(super::RequiredInput {
                    description: source.clone(),
                    state: super::InputState::NotAssessed,
                    operations: vec![i],
                });
            }
        }
        Ok(result)
    }
    pub fn check(&self, draft: &Draft) -> Result<(), String> {
        if draft
            .operations
            .iter()
            .any(|o| !self.requested_actions.iter().any(|a| a.action == o.action))
        {
            let action = draft
                .operations
                .iter()
                .find(|o| !self.requested_actions.iter().any(|a| a.action == o.action))
                .unwrap()
                .action;
            return Err(format!("operations/action {} was not extracted from the requested outcomes; do not add unrelated edits",json!(action)));
        }
        if self
            .requested_actions
            .iter()
            .any(|a| !draft.operations.iter().any(|o| o.action == a.action))
        {
            let action = self
                .requested_actions
                .iter()
                .find(|a| !draft.operations.iter().any(|o| o.action == a.action))
                .unwrap()
                .action;
            return Err(format!("requestedActions/{} was dropped from the final draft; re-evaluate both model proposals against the original request",json!(action)));
        }
        // Agreement between two model proposals is insufficient. In this narrow
        // high-confidence conflict, transparency/opacity describes a fade, not
        // a chromatic edit. Refuse completion rather than silently removing an
        // operation. Explicit colour-channel requests remain eligible for mixed
        // workflows. This is a conservative English-language conflict guard,
        // not an exhaustive semantic classifier or permission decision.
        if self.motion == Motion::WholeObject
            && self.requested_actions.iter().any(|a| {
                let words: Vec<_> = a
                    .quote
                    .split(|c: char| !c.is_alphabetic())
                    .map(str::to_lowercase)
                    .collect();
                a.action == Action::Recolour
                    && words
                        .iter()
                        .any(|w| matches!(w.as_str(), "transparent" | "transparency" | "opacity"))
                    && !words.iter().any(|w| {
                        matches!(
                            w.as_str(),
                            "colour"
                                | "color"
                                | "colours"
                                | "colors"
                                | "tint"
                                | "hue"
                                | "fill"
                                | "stroke"
                        )
                    })
            })
        {
            return Err("An opacity/transparency fade does not support an additional recolour operation. Re-evaluate the original requested property; do not infer a chromatic edit from transparency.".into());
        }
        if self.artifact != Artifact::Unknown && draft.artifact.primary == Artifact::Unknown {
            return Err(format!("artifact.primary=unknown drops the source interpretation {}. Re-evaluate that named function against the original request and use its registered artifact code when supported. Missing project files do not make an understood artifact unknown.", json!(self.artifact)));
        }
        let advisory = match self.mode {
            Mode::Explain => Some(Action::Explain),
            Mode::Review => Some(Action::Review),
            Mode::Recommend => Some(Action::Recommend),
            Mode::Plan => Some(Action::Plan),
            Mode::Inspect => Some(Action::Inspect),
            Mode::Identify => Some(Action::Identify),
            Mode::Troubleshoot => Some(Action::Troubleshoot),
            _ => None,
        };
        if let Some(action) = advisory {
            if draft.operations.iter().any(|o| o.action != action) {
                return Err(format!("Requested outcome is {action:?}; do not substitute production edits or another advisory action"));
            }
            if self.conceptual
                && self.mode == Mode::Explain
                && (!draft.required_inputs.is_empty()
                    || !draft.preservation.is_empty()
                    || draft.uncertainties.iter().any(|u| {
                        matches!(
                            u.kind,
                            UncertaintyKind::MissingInput
                                | UncertaintyKind::PendingInput
                                | UncertaintyKind::Target
                        )
                    }))
            {
                return Err("Conceptual explanation requires no production assets, unresolved production targets, missing/pending production inputs or invented preservation requirements; answering the question is the outcome, not an input the user must provide".into());
            }
        }
        if matches!(self.mode, Mode::Production | Mode::Mixed) {
            let scope = match self.motion {
                Motion::Word => Some(Scope::Word),
                Motion::Character => Some(Scope::Character),
                Motion::Glyph => Some(Scope::Glyph),
                Motion::TextRange => Some(Scope::TextRange),
                _ => None,
            };
            if let Some(scope) = scope {
                if !draft.operations.iter().any(|o| {
                    matches!(o.action, Action::Animate | Action::Create)
                        && (o.scope == scope
                            || (scope == Scope::TextRange
                                && matches!(
                                    o.scope,
                                    Scope::Word | Scope::Character | Scope::Glyph
                                )))
                }) {
                    return Err(format!(
                        "Requested motion requires {scope:?} scope; retain its quoted granularity"
                    ));
                }
            }
            if self.motion == Motion::WholeObject
                && !draft.operations.iter().any(|o| {
                    matches!(o.action, Action::Animate | Action::Create)
                        && matches!(o.scope, Scope::Group | Scope::Object)
                })
            {
                return Err("Whole-graphic movement/fading requires an object/group animation operation, not recolouring or source-text replacement".into());
            }
            if self.motion == Motion::WholeObject
                && !draft.operations.iter().any(|o| o.action == Action::Create)
                && draft.task.primary != super::Task::ObjectAnimation
                && !draft.task.secondary.contains(&super::Task::ObjectAnimation)
            {
                return Err("Whole-object motion/fading needs the specific object_animation task, retaining the artifact category; a generic graphic-design or colour task loses the requested discipline".into());
            }
            // Whole-object motion is a relational contract, even when both
            // model stages confuse fixed spatial placement with fixed wording.
            if self.motion == Motion::WholeObject
                && !draft.preservation.iter().any(|p| {
                    p.property == Property::RelativePositioning
                        && p.operations.iter().any(|i| {
                            draft.operations.get(*i).is_some_and(|o| {
                                matches!(o.action, Action::Animate | Action::Create)
                                    && matches!(o.scope, Scope::Object | Scope::Group)
                            })
                        })
                })
            {
                return Err("Whole-object motion requires preservation of relative_positioning bound to its object/group animate or create operation. Preserving source_text protects wording, not placement inside the moving unit. Re-evaluate the original spatial restriction and its evidence/origin; do not substitute wording or invent a quote.".into());
            }
            if self.timing == Timing::Audio {
                let mut issues = Vec::new();
                let mut bound = false;
                for (i, o) in draft
                    .operations
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| o.action == Action::Synchronize)
                {
                    let audio = o.targets.iter().any(|t| {
                        draft
                            .targets
                            .get(*t)
                            .is_some_and(|target| target.kind == TargetKind::Audio)
                    });
                    let input = draft
                        .required_inputs
                        .iter()
                        .any(|v| v.operations.contains(&i));
                    if audio && input {
                        bound = true;
                        break;
                    }
                    if !audio {
                        issues.push(format!("operations[{i}].targets must reference a targets entry with kind=audio"));
                    }
                    if !input {
                        issues.push(format!("requiredInputs must include the audio/timing input with state=not_assessed and operations containing {i}"));
                    }
                }
                if !bound {
                    if issues.is_empty() {
                        issues.push("operations must include synchronize".into());
                    }
                    return Err(format!("Audio synchronization requires both reference bindings on the same operation: {}. Retain both together; do not remove an existing valid binding.",issues.join("; ")));
                }
            }
        }

        for protection in &self.protections {
            if !draft.preservation.iter().any(|p| {
                p.property == protection.property
                    && p.origin == Origin::Explicit
                    && !p.evidence.is_empty()
            }) {
                return Err(format!("Missing explicit {:?} preservation from extracted user restriction; quote the relevant original clause",protection.property));
            }
        }
        // A retained requirement must protect the requested animation itself,
        // rather than an unrelated extra operation in the same draft.
        for protection in &self.protections {
            if self.motion != Motion::None
                && matches!(
                    protection.property,
                    Property::SourceText | Property::RelativePositioning
                )
            {
                let bound = draft
                    .preservation
                    .iter()
                    .filter(|p| p.property == protection.property)
                    .any(|p| {
                        p.operations.iter().any(|index| {
                            draft.operations.get(*index).is_some_and(|o| {
                                matches!(o.action, Action::Animate | Action::Create)
                                    && match self.motion {
                                        Motion::WholeObject => {
                                            matches!(o.scope, Scope::Group | Scope::Object)
                                        }
                                        Motion::Word => o.scope == Scope::Word,
                                        Motion::Character => o.scope == Scope::Character,
                                        Motion::Glyph => o.scope == Scope::Glyph,
                                        Motion::TextRange => matches!(
                                            o.scope,
                                            Scope::TextRange
                                                | Scope::Word
                                                | Scope::Character
                                                | Scope::Glyph
                                        ),
                                        Motion::Mixed | Motion::Undetermined => true,
                                        Motion::None => false,
                                    }
                            })
                        })
                    });
                if !bound {
                    return Err("Preservation must bind to the requested animation, not an unrelated operation".into());
                }
            }
        }
        for (i, p) in draft.preservation.iter().enumerate() {
            if p.property == Property::Animation
                && self.motion != Motion::None
                && !self
                    .protections
                    .iter()
                    .any(|v| v.property == Property::Animation)
            {
                return Err(format!("preservation[{i}].property=animation is an invented restriction: the quoted motion/fade is a requested change, not existing animation to preserve. Remove that unsupported preservation entry; retain genuine user restrictions."));
            }
            if p.origin == Origin::Explicit
                && !self.protections.iter().any(|v| v.property == p.property)
            {
                return Err("Explicit preservation must match an extracted user restriction and property, not a requested-change clause".into());
            }
        }
        Ok(())
    }
    /// Reflect existing native refusal rules in the provider's decoder too.
    /// This does not lock the final category to the first model proposal:
    /// every known category remains available for a better interpretation.
    pub fn compilation_schema(&self) -> Value {
        let mut schema = Draft::schema();
        if self.artifact != Artifact::Unknown {
            schema["properties"]["artifact"]["properties"]["primary"]["enum"]
                .as_array_mut()
                .unwrap()
                .retain(|v| *v != json!(Artifact::Unknown));
        }
        if self.conceptual && self.mode == Mode::Explain {
            for field in ["preservation", "requiredInputs"] {
                schema["properties"][field]["maxItems"] = json!(0);
            }
            schema["properties"]["uncertainties"]["items"]["properties"]["kind"]["enum"]
                .as_array_mut()
                .unwrap()
                .retain(|v| {
                    ![
                        json!(UncertaintyKind::MissingInput),
                        json!(UncertaintyKind::PendingInput),
                        json!(UncertaintyKind::Target),
                    ]
                    .contains(v)
                });
        }
        if self.motion != Motion::None
            && !self
                .protections
                .iter()
                .any(|p| p.property == Property::Animation)
        {
            schema["properties"]["preservation"]["items"]["properties"]["property"]["enum"]
                .as_array_mut()
                .unwrap()
                .retain(|v| *v != json!(Property::Animation));
        }
        schema
    }
    pub fn schema() -> Value {
        let quote = json!({"type":"string","minLength":1,"maxLength":256});
        let mut artifact = Artifact::schema();
        artifact["description"] = Draft::schema()["properties"]["artifact"]["description"].clone();
        let mut schema = object(json!({"schemaVersion":{"const":3},
            "mode":{"type":"string","enum":[Mode::Production,Mode::Explain,Mode::Review,Mode::Recommend,Mode::Plan,Mode::Inspect,Mode::Identify,Mode::Troubleshoot,Mode::Mixed,Mode::Unknown]},
            "motion":{"type":"string","enum":[Motion::None,Motion::WholeObject,Motion::Word,Motion::Character,Motion::Glyph,Motion::TextRange,Motion::Mixed,Motion::Undetermined]},
            "timing":{"type":"string","enum":[Timing::None,Timing::Audio,Timing::Cue,Timing::Undetermined]},
            "conceptual":{"type":"boolean"},"artifact":artifact,
            "artifactQuotes":array(quote.clone(),6),"requestedQuotes":array(quote.clone(),8),
            "requestedActions":array(object(json!({"action":Action::schema(),"quote":quote.clone()})),8),
            "protections":array(object(json!({"property":Property::schema(),"quote":quote})),8),
            "timingQuotes":array(quote,8)}));
        schema["properties"]["conceptual"]["description"]=json!("True for general purpose/definition questions that need no particular project asset; false for diagnosing a specific project result.");
        schema["properties"]["motion"]["description"]=json!("Requested time-varying motion only. whole_object includes fading opacity of a complete strip/panel; word/character/glyph mean internal animation. Static reposition/recolour and explanations use none.");
        schema["properties"]["timing"]["description"]=json!("audio for synchronization to speech, a spoken read, music or beats; cue for a timeline cue alone; none when no production timing alignment is requested.");
        schema["properties"]["protections"]["items"]["properties"]["property"]["description"]=json!("relative_positioning means components stay fixed relative to each other; source_text means wording unchanged; typography means font/styling unchanged. animation means existing animation must stay unchanged, not that new motion was requested.");
        schema["properties"]["requestedQuotes"]["description"]=json!("Exact clauses describing all requested outcomes/changes, retaining subordinate synchronization wording.");
        schema["properties"]["protections"]["description"]=json!("Only exact restrictions protecting properties. Do not turn a requested change into a preservation requirement.");
        schema
    }
}

/// Selection protocol avoids asking a model to reproduce exact source bytes.
/// Clause splitting is lexical segmentation, never intent classification.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    schema_version: u8,
    mode: Mode,
    motion: Motion,
    timing: Timing,
    conceptual: bool,
    artifact: Artifact,
    artifact_clause_ids: Vec<usize>,
    requested_actions: Vec<SelectedAction>,
    protections: Vec<SelectedProtection>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelectedProtection {
    property: Property,
    clause_id: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelectedAction {
    action: Action,
    clause_id: usize,
}
pub fn source_clauses(original: &str) -> Result<Vec<String>, String> {
    let mut clauses = Vec::new();
    let mut current = String::new();
    let push = |current: &mut String, clauses: &mut Vec<String>| {
        let trimmed = current.trim();
        if !trimmed.is_empty() {
            clauses.push(trimmed.into());
        }
        current.clear();
    };
    for ch in original.chars() {
        if current.len() + ch.len_utf8() > 256 {
            push(&mut current, &mut clauses);
        }
        current.push(ch);
        if matches!(ch, '.' | ';' | '!' | '?' | '\n') {
            push(&mut current, &mut clauses);
        }
    }
    push(&mut current, &mut clauses);
    if clauses.is_empty() || clauses.len() > 64 {
        return Err("Source clause table requires 1..64 bounded clauses".into());
    }
    Ok(clauses)
}
impl Evidence {
    pub fn parse_selection(value: Value, original: &str) -> Result<Self, String> {
        if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 4096 {
            return Err("Evidence selection exceeds 4096 bytes".into());
        }
        let mut selection: Selection =
            serde_json::from_value(value).map_err(|e| format!("Invalid source selection: {e}"))?;
        if selection.requested_actions.is_empty() || selection.requested_actions.len() > 8 {
            return Err("Select 1..8 source-attributed requested actions".into());
        }
        if selection.protections.len() > 8 {
            return Err("Too many source protections".into());
        }
        if selection.artifact_clause_ids.is_empty() {
            return Err("Select original-source artifact evidence".into());
        }
        let clauses = source_clauses(original)?;
        let select = |ids: Vec<usize>| -> Result<Vec<String>, String> {
            if ids.len() > 6 {
                return Err("Select at most six source clauses per dimension".into());
            }
            ids.into_iter()
                .map(|id| {
                    clauses
                        .get(id)
                        .cloned()
                        .ok_or_else(|| "Source clause ID is outside the original request".into())
                })
                .collect()
        };
        // A single-clause motion explicitly labelled audio-aligned already
        // identifies the synchronization source. Derive the redundant action
        // annotation, avoiding a second inference solely to repeat that label.
        // Multiple clauses still require an explicit synchronization selection.
        if clauses.len() == 1
            && selection.timing == Timing::Audio
            && matches!(selection.mode, Mode::Production | Mode::Mixed)
            && !matches!(selection.motion, Motion::None | Motion::Undetermined)
            && selection
                .requested_actions
                .iter()
                .any(|a| matches!(a.action, Action::Animate | Action::Create) && a.clause_id == 0)
            && !selection
                .requested_actions
                .iter()
                .any(|a| a.action == Action::Synchronize)
        {
            selection.requested_actions.push(SelectedAction {
                action: Action::Synchronize,
                clause_id: 0,
            });
        }
        if selection.timing == Timing::Audio
            && !selection
                .requested_actions
                .iter()
                .any(|a| a.action == Action::Synchronize)
        {
            return Err("requestedActions: timing=audio requires synchronize with an original-source clauseId".into());
        }
        let requested_actions = selection
            .requested_actions
            .into_iter()
            .map(|a| {
                clauses
                    .get(a.clause_id)
                    .cloned()
                    .map(|quote| RequestedAction {
                        action: a.action,
                        quote,
                    })
                    .ok_or_else(|| "Action clause ID is outside the original request".to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut requested_quotes = Vec::new();
        for action in &requested_actions {
            if !requested_quotes.contains(&action.quote) {
                requested_quotes.push(action.quote.clone());
            }
        }
        let timing_quotes = match selection.timing {
            Timing::Audio => requested_actions
                .iter()
                .filter(|a| a.action == Action::Synchronize)
                .map(|a| a.quote.clone())
                .collect(),
            Timing::Cue => requested_quotes.clone(),
            Timing::None | Timing::Undetermined => vec![],
        };
        let e = Self {
            schema_version: selection.schema_version,
            mode: selection.mode,
            motion: selection.motion,
            timing: selection.timing,
            conceptual: selection.conceptual,
            artifact: selection.artifact,
            artifact_quotes: select(selection.artifact_clause_ids)?,
            requested_quotes,
            requested_actions,
            timing_quotes,
            protections: selection
                .protections
                .into_iter()
                .map(|p| {
                    clauses
                        .get(p.clause_id)
                        .cloned()
                        .map(|quote| Protection {
                            property: p.property,
                            quote,
                        })
                        .ok_or_else(|| {
                            "Protection clause ID is outside the original request".to_string()
                        })
                })
                .collect::<Result<_, _>>()?,
        };
        Self::parse(
            serde_json::to_value(e).map_err(|e| e.to_string())?,
            original,
        )
    }
    pub fn selection_schema(original: &str) -> Result<Value, String> {
        let clauses = source_clauses(original)?;
        let id = json!({"type":"integer","minimum":0,"maximum":clauses.len()-1});
        let mut schema = Self::schema();
        let props = schema["properties"].as_object_mut().unwrap();
        props.remove("requestedQuotes");
        props.remove("timingQuotes");
        props.remove("artifactQuotes");
        props.insert("artifactClauseIds".into(), array(id.clone(), 6));
        props["requestedActions"] = array(
            object(json!({"action":Action::schema(),"clauseId":id.clone()})),
            8,
        );
        props["requestedActions"]["minItems"] = json!(1);
        props["requestedActions"]["description"]=json!("Every action the user requests, each bound to a source clause. Animate and synchronize are separate requested actions for motion aligned to sound. Preserving text is a restriction, not recolour/replace/modify. Explain how to animate requests explain only. Do not invent unrelated production edits.");
        props["artifactClauseIds"]["minItems"] = json!(1);
        props["protections"] = array(
            object(json!({"property":Property::schema(),"clauseId":id})),
            8,
        );
        let required: Vec<_> = props.keys().cloned().collect();
        schema["required"] = json!(required);
        schema["properties"]["motion"]["description"]=json!("whole_object is time-varying movement/fading of the complete unit; word is successive independent words; character/glyph is individual letters; text_range is an internal range moving together. Static placement and conceptual explanations use none.");
        schema["properties"]["protections"]["items"]["properties"]["property"]["description"]=json!("relative_positioning: internal placement stays fixed while the unit moves/fades. source_text: wording/content unchanged, not spatial placement. typography: font/styling unchanged. animation: existing motion unchanged, never the requested new fade/motion. A request to animate is not itself a preservation constraint.");
        schema["description"]=json!("Select IDs from the host source-clause table. They refer only to original user text, not project objects. Quote fields are reconstructed by Rust. Select source clauses for each requested action and each protected property. Rust derives requested/timing quotations from those same action references; do not repeat evidence in separate fields. Do not invent source strings.");
        // Keep one unbiased wire shape. Conditional audio evidence requirements
        // remain authoritative in parse_selection/parse, rather than duplicating
        // the complete object under an audio-first decoder branch.
        Ok(schema)
    }
}
