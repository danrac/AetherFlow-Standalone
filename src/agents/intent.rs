//! Versioned semantic drafts. No type in this module is an execution grant.
//! Availability, target bindings and validation success are never model authority.
pub mod evidence;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

macro_rules! vocabulary {
    ($name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $wire)] $variant),+ }
        impl $name {
            fn schema() -> Value { json!({"type":"string","enum":[$($wire),+]}) }
        }
    };
}
vocabulary!(Artifact {
    LowerThird=>"lower_third", TitleCard=>"title_card", EndCard=>"end_card",
    ChannelBug=>"channel_bug", Disclaimer=>"disclaimer", AccessibilityGraphic=>"accessibility_graphic",
    Subtitle=>"subtitle", Caption=>"caption", SuperimposedGraphic=>"superimposed_graphic",
    BroadcastInformationalGraphic=>"broadcast_informational_graphic", SplitScreen=>"split_screen",
    TextGraphic=>"text_graphic", ShapeGraphic=>"shape_graphic", Footage=>"footage", Audio=>"audio",
    Image=>"image", Composition=>"composition", Layer=>"layer", Camera=>"camera", Light=>"light",
    Effect=>"effect", Mask=>"mask", ProjectAsset=>"project_asset", Template=>"template",
    Project=>"project", Unknown=>"unknown"
});
vocabulary!(Task {
    GraphicDesign=>"graphic_design", LayoutDesign=>"layout_design", KineticTypography=>"kinetic_typography",
    ObjectAnimation=>"object_animation", Compositing=>"compositing", ColourModification=>"colour_modification",
    ColourCorrection=>"colour_correction", FormatAdaptation=>"format_adaptation", Localization=>"localization",
    TemplateReuse=>"template_reuse", MediaManagement=>"media_management", ProjectOrganization=>"project_organization",
    AudioSynchronization=>"audio_synchronization", CreativeReview=>"creative_review",
    TechnicalExplanation=>"technical_explanation", TechnicalTroubleshooting=>"technical_troubleshooting",
    WorkflowAutomation=>"workflow_automation", Unknown=>"unknown"
});
vocabulary!(Action {
    Create=>"create", Modify=>"modify", Replace=>"replace", Recolour=>"recolour", Animate=>"animate",
    Reposition=>"reposition", Resize=>"resize", Reformat=>"reformat", Synchronize=>"synchronize",
    Reassign=>"reassign", Duplicate=>"duplicate", Organize=>"organize", Identify=>"identify", Inspect=>"inspect",
    Explain=>"explain", Review=>"review", Recommend=>"recommend", Plan=>"plan", Troubleshoot=>"troubleshoot"
});
vocabulary!(Scope {
    Project=>"project", Composition=>"composition", Group=>"group", Object=>"object", Layer=>"layer",
    Effect=>"effect", Property=>"property", MediaSource=>"media_source", TextContent=>"text_content",
    TextRange=>"text_range", Word=>"word", Character=>"character", Glyph=>"glyph", Pixel=>"pixel",
    TimelineRegion=>"timeline_region", Undetermined=>"undetermined"
});
vocabulary!(TargetKind {
    ActiveProject=>"active_project", ActiveComposition=>"active_composition", Selection=>"selection",
    NamedLayer=>"named_layer", Group=>"group", Asset=>"asset", Effect=>"effect", Property=>"property",
    TextRange=>"text_range", TimelineRegion=>"timeline_region", Audio=>"audio", Template=>"template",
    Reference=>"reference", Unresolved=>"unresolved"
});
vocabulary!(Property {
    SourceText=>"source_text", Typography=>"typography", FontFamily=>"font_family", FontSize=>"font_size",
    Colour=>"colour", Branding=>"branding", Layout=>"layout", RelativePositioning=>"relative_positioning",
    Animation=>"animation", Timing=>"timing", UnrelatedProperties=>"unrelated_properties",
    WindowGeometry=>"window_geometry", MediaAssociations=>"media_associations", ApprovedArtwork=>"approved_artwork"
});
vocabulary!(Origin { Explicit=>"explicit", StronglyImplied=>"strongly_implied", InferredDefault=>"inferred_default" });
vocabulary!(InputState { NotAssessed=>"not_assessed", ExplicitlyPending=>"explicitly_pending", SuppliedInBrief=>"supplied_in_brief" });
vocabulary!(UncertaintyKind {
    Artifact=>"artifact", Target=>"target", Objective=>"objective", MissingInput=>"missing_input",
    PendingInput=>"pending_input", UserDecision=>"user_decision", Conflict=>"conflict",
    DelegatedChoice=>"delegated_choice", TaxonomyGap=>"taxonomy_gap"
});
vocabulary!(Confidence { High=>"high", Medium=>"medium", Low=>"low", Unresolved=>"unresolved" });

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Classification<C> {
    pub primary: C,
    pub secondary: Vec<C>,
    /// Bounded display-only extension, never a capability, action or permission.
    #[serde(deserialize_with = "required_nullable")]
    pub provisional_label: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub kind: TargetKind,
    pub description: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Operation {
    pub action: Action,
    pub scope: Scope,
    /// Indices into this draft's target and operation lists; never native object IDs.
    pub targets: Vec<usize>,
    pub depends_on: Vec<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preservation {
    pub property: Property,
    pub origin: Origin,
    /// A verbatim user-text span for explicit requirements; reason for inferred ones.
    pub evidence: String,
    pub operations: Vec<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequiredInput {
    pub description: String,
    pub state: InputState,
    pub operations: Vec<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Uncertainty {
    pub kind: UncertaintyKind,
    pub description: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfidenceByDimension {
    pub artifact: Confidence,
    pub task: Confidence,
    pub action: Confidence,
    pub target: Confidence,
    pub scope: Confidence,
    pub preservation: Confidence,
    pub input_readiness: Confidence,
}
/// Model output for the initial semantic pass. No resolved IDs, availability
/// assertions, authorization, executable commands or validation success fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub schema_version: u8,
    pub artifact: Classification<Artifact>,
    pub task: Classification<Task>,
    pub operations: Vec<Operation>,
    pub targets: Vec<Target>,
    pub preservation: Vec<Preservation>,
    pub required_inputs: Vec<RequiredInput>,
    pub uncertainties: Vec<Uncertainty>,
    pub confidence: ConfidenceByDimension,
}
fn required_nullable<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Deserialize::deserialize(d)
}
fn internal_motion(scope: Scope) -> bool {
    matches!(
        scope,
        Scope::Word | Scope::Character | Scope::Glyph | Scope::TextRange
    )
}
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max
}
fn unique<T: Ord>(v: &[T]) -> bool {
    v.iter().collect::<BTreeSet<_>>().len() == v.len()
}
fn classification<C: Ord>(v: &Classification<C>) -> bool {
    v.secondary.len() <= 4
        && unique(&v.secondary)
        && !v.secondary.contains(&v.primary)
        && v.provisional_label.as_ref().is_none_or(|s| text(s, 128))
}
fn indices(v: &[usize], bound: usize, nonempty: bool) -> bool {
    (!nonempty || !v.is_empty()) && v.len() <= 8 && unique(v) && v.iter().all(|i| *i < bound)
}
impl Draft {
    pub fn parse(value: Value, original: &str) -> Result<Self, String> {
        // Check bytes before deserialization, including nested/unused/oversized input.
        if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 12288 {
            return Err("Intent draft exceeds 12288 UTF-8 bytes".into());
        }
        let draft: Self =
            serde_json::from_value(value).map_err(|e| format!("Invalid intent draft: {e}"))?;
        draft.validate(original)?;
        Ok(draft)
    }
    pub fn validate(&self, original: &str) -> Result<(), String> {
        if self.schema_version != 2
            || !text(original, 2048)
            || !classification(&self.artifact)
            || !classification(&self.task)
            || self.operations.is_empty()
            || self.operations.len() > 8
            || self.targets.len() > 8
            || self.preservation.len() > 16
            || self.required_inputs.len() > 8
            || self.uncertainties.len() > 8
        {
            return Err(
                "Invalid intent version, request, classification or collection bounds".into(),
            );
        }
        // A topological order avoids both cycles and unbounded dependency traversal.
        for (i, op) in self.operations.iter().enumerate() {
            if !indices(&op.targets, self.targets.len(), false)
                || !indices(&op.depends_on, i, false)
            {
                return Err("Intent target/dependency indices must be unique and dependencies precede their operation".into());
            }
        }
        let kinetic = self.task.primary == Task::KineticTypography
            || self.task.secondary.contains(&Task::KineticTypography);
        let object_motion = self.task.primary == Task::ObjectAnimation
            || self.task.secondary.contains(&Task::ObjectAnimation);
        let motion: Vec<_> = self
            .operations
            .iter()
            .filter(|o| o.action == Action::Animate)
            .collect();
        if !motion.is_empty()
            && kinetic
            && !object_motion
            && motion
                .iter()
                .all(|o| matches!(o.scope, Scope::Object | Scope::Group))
        {
            return Err("task/operations: kinetic_typography contradicts exclusively object/group animation. Whole-panel motion uses object_animation; internal typography motion needs word, character, glyph or text_range scope. Recheck the original brief; do not silently reclassify it from this diagnostic.".into());
        }
        if !motion.is_empty()
            && object_motion
            && !kinetic
            && motion.iter().all(|o| internal_motion(o.scope))
        {
            return Err("task/operations: object_animation alone contradicts exclusively internal word/character/glyph/text_range animation. Recheck task and scope against the original brief.".into());
        }
        for t in &self.targets {
            if !text(&t.description, 256) {
                return Err("Invalid target description".into());
            }
        }
        for (i, p) in self.preservation.iter().enumerate() {
            if !text(&p.evidence, 256) {
                return Err(format!(
                    "preservation[{i}].evidence: requires 1..256 UTF-8 bytes"
                ));
            }
            if !indices(&p.operations, self.operations.len(), true) {
                return Err(format!("preservation[{i}].operations: requires nonempty unique indices into operations"));
            }
            if p.origin == Origin::Explicit && !original.contains(&p.evidence) {
                return Err(format!("preservation[{i}].evidence: explicit evidence must quote an exact substring of the original brief. Do not paraphrase or quote validation diagnostics. Use an inferred origin only for an actual inference from the brief."));
            }
        }
        for (i, input) in self.required_inputs.iter().enumerate() {
            if !text(&input.description, 256) {
                return Err(format!(
                    "requiredInputs[{i}].description: requires 1..256 UTF-8 bytes"
                ));
            }
            if !indices(&input.operations, self.operations.len(), true) {
                return Err(format!("requiredInputs[{i}].operations: requires nonempty unique indices into operations"));
            }
        }
        for u in &self.uncertainties {
            if !text(&u.description, 256) {
                return Err("Invalid uncertainty".into());
            }
        }
        if serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > 12288 {
            return Err("Intent draft exceeds byte budget".into());
        }
        Ok(())
    }
    pub fn schema() -> Value {
        let string = |max| json!({"type":"string","minLength":1,"maxLength":max});
        let index = json!({"type":"integer","minimum":0,"maximum":7});
        let refs = || array(index.clone(), 8);
        let classify = |s| {
            object(
                json!({"primary":s,"secondary":array(s,4),"provisionalLabel":{"anyOf":[string(128),{"type":"null"}]}}),
            )
        };
        let mut schema = object(json!({
            "schemaVersion":{"const":2},
            "artifact":classify(Artifact::schema()),"task":classify(Task::schema()),
            "operations":{"type":"array","minItems":1,"maxItems":8,"items":object(json!({"action":Action::schema(),"scope":Scope::schema(),"targets":refs(),"dependsOn":refs()}))},
            "targets":array(object(json!({"kind":TargetKind::schema(),"description":string(256)})),8),
            "preservation":array(object(json!({"property":Property::schema(),"origin":Origin::schema(),"evidence":string(256),"operations":refs()})),16),
            "requiredInputs":array(object(json!({"description":string(256),"state":InputState::schema(),"operations":refs()})),8),
            "uncertainties":array(object(json!({"kind":UncertaintyKind::schema(),"description":string(256)})),8),
            "confidence":object(json!({"artifact":Confidence::schema(),"task":Confidence::schema(),"action":Confidence::schema(),"target":Confidence::schema(),"scope":Confidence::schema(),"preservation":Confidence::schema(),"inputReadiness":Confidence::schema()}))
        }));
        for (key,description) in [
            ("artifact","Identity of the graphic/resource, separate from the requested task. A title card remains title_card when its words animate."),
            ("task","Requested discipline. kinetic_typography involves internal relative word/letter/glyph motion; moving a rigid whole panel is object_animation. Technical explanations remain advisory actions."),
            ("operations","Include every requested action separately, including synchronize alongside animate when timing to sound is requested. Preserve dependency order. Explain/review/recommend/plan do not mean modify or identify."),
            ("preservation","Record all explicit and strongly implied protected properties. Explicit evidence must be copied exactly from the original brief; inferred reasons must derive from that brief, never validation diagnostics. A rigid panel preserves relative_positioning."),
            ("requiredInputs","Production inputs needed by the requested operations, with nonempty operation indices. A question asking what a known production term means is not a missing production asset. Do not invent explicitly_pending status."),
            ("confidence","Independent descriptive uncertainty, not proof, availability or authorization. No project targets or resource readiness have been established by this initial pass."),
        ] {schema["properties"][key]["description"]=json!(description);}
        // Definitions and illustrations use the same typed vocabulary as parsing.
        // They are reference data, not keyword rewrite rules or evaluation answers.
        let artifact_definitions = [
            (Artifact::LowerThird,"informational identification graphic, commonly speaker/name/role; placement alone is insufficient"),
            (Artifact::ChannelBug,"persistent or semi-persistent corner channel/network identity mark, logo or monogram"),
            (Artifact::Disclaimer,"required legal, medical, accessibility or regulatory notice/disclosure, distinct from a closing card"),
            (Artifact::Subtitle,"spoken dialogue or its translation, synchronized with speech"),
            (Artifact::Caption,"context-dependent dialogue, accessibility, description or identification text; resolve function rather than assume lower-third"),
            (Artifact::SuperimposedGraphic,"any overlay text or graphic; not necessarily a speaker identification strap"),
            (Artifact::TitleCard,"standalone opening/episode/headline slate; retains artifact identity when its internal words animate"),
            (Artifact::EndCard,"closing brand/contact/call-to-action information card"),
            (Artifact::SplitScreen,"simultaneous picture windows; participant labels are subordinate elements"),
            (Artifact::TextGraphic,"text-centric artwork or label without evidence of a more specific artifact function"),
            (Artifact::Unknown,"functional identity unclear; absence of files alone does not make a known artifact unknown"),
        ];
        let task_definitions = [
            (Task::GraphicDesign,"general visual design; prefer a specific task for a request limited to motion, explanation, colour, delivery or organization"),
            (Task::ObjectAnimation,"transforms/opacity of a complete graphic or rigid group, including panels, logos, shapes and disclosure strips; internal relationships stay fixed"),
            (Task::KineticTypography,"relative motion or reveal of individual words, characters or glyphs, not whole-panel movement/fading"),
            (Task::TechnicalExplanation,"purpose/definition/distinction/how-to explanation; use explain, not identify/inspect/edit; no production inputs or preservation clauses invented for a knowledge question"),
            (Task::AudioSynchronization,"align visual motion with sound; retain a separate synchronize operation and its required audio/timing reference"),
            (Task::ColourModification,"colour-property changes, preserving unrelated properties when only colour was requested"),
            (Task::FormatAdaptation,"delivery dimensions/aspect-ratio/layout adaptation; do not assume all phone feeds mean 9:16"),
            (Task::ProjectOrganization,"project structure/media organization; flag duplicates without unauthorized deletion"),
            (Task::TemplateReuse,"reuse an existing design for new content; absent/pending copy does not erase understood meaning"),
        ];
        let definitions = |rows: Vec<(Value, &str)>| {
            rows.into_iter()
                .map(|(code, meaning)| format!("{}: {}", code.as_str().unwrap(), meaning))
                .collect::<Vec<_>>()
                .join("; ")
        };
        let artifact_text = definitions(
            artifact_definitions
                .into_iter()
                .map(|(c, d)| (json!(c), d))
                .collect(),
        );
        let task_text = definitions(
            task_definitions
                .into_iter()
                .map(|(c, d)| (json!(c), d))
                .collect(),
        );
        schema["properties"]["artifact"]["description"] = json!(format!(
            "Artifact function, independent of task. {artifact_text}"
        ));
        schema["properties"]["task"]["description"] = json!(format!(
            "Choose the most specific requested discipline, independent of artifact. {task_text}"
        ));
        schema["properties"]["preservation"]["description"] = json!("Protected properties only, never the requested change itself. An instruction to animate does not mean preserve animation. Keep explicit verbatim evidence separate from implied defaults. A new treatment may change styling unless protected. Do not invent protected properties for explanation-only requests.");
        let classify_example = |primary: Value, secondary: Vec<Value>| json!({"primary":primary,"secondary":secondary,"provisionalLabel":null});
        let illustrations = json!([
            {"request":"Animate the rectangle across the canvas. Keep its fill blue.","partial":{"artifact":classify_example(json!(Artifact::ShapeGraphic),vec![]),"task":classify_example(json!(Task::ObjectAnimation),vec![]),"targets":[{"kind":TargetKind::NamedLayer,"description":"rectangle"}],"operations":[{"action":Action::Animate,"scope":Scope::Object,"targets":[0],"dependsOn":[]}],"preservation":[{"property":Property::Colour,"origin":Origin::Explicit,"evidence":"Keep its fill blue.","operations":[0]}],"requiredInputs":[]}},
            {"request":"Make this label's letters bounce independently; retain its exact copy.","partial":{"artifact":classify_example(json!(Artifact::TextGraphic),vec![]),"task":classify_example(json!(Task::KineticTypography),vec![]),"targets":[{"kind":TargetKind::NamedLayer,"description":"label"}],"operations":[{"action":Action::Animate,"scope":Scope::Character,"targets":[0],"dependsOn":[]}],"preservation":[{"property":Property::SourceText,"origin":Origin::Explicit,"evidence":"retain its exact copy.","operations":[0]}],"requiredInputs":[]}},
            {"request":"Pulse the rectangle in time with the music track.","partial":{"artifact":classify_example(json!(Artifact::ShapeGraphic),vec![]),"task":classify_example(json!(Task::ObjectAnimation),vec![json!(Task::AudioSynchronization)]),"targets":[{"kind":TargetKind::NamedLayer,"description":"rectangle"},{"kind":TargetKind::Audio,"description":"music track"}],"operations":[{"action":Action::Animate,"scope":Scope::Object,"targets":[0],"dependsOn":[]},{"action":Action::Synchronize,"scope":Scope::Object,"targets":[0,1],"dependsOn":[0]}],"requiredInputs":[{"description":"music track","state":InputState::NotAssessed,"operations":[1]}],"preservation":[]}},
            {"request":"What is a copyright notice used for?","partial":{"artifact":classify_example(json!(Artifact::Disclaimer),vec![]),"task":classify_example(json!(Task::TechnicalExplanation),vec![]),"targets":[{"kind":TargetKind::Reference,"description":"copyright notice concept"}],"operations":[{"action":Action::Explain,"scope":Scope::Object,"targets":[0],"dependsOn":[]}],"preservation":[],"requiredInputs":[]}}
        ]);
        schema["$comment"]=json!(format!("Advisory semantic draft. The following independently authored illustrations contain PARTIAL semantics, not valid full reports and not the current user request. Complete the host schema for the actual final request; never copy illustration evidence into it. {illustrations}"));
        schema["properties"]["operations"]["items"]["properties"]["scope"]["description"]=json!("Granularity of this action: word for word-by-word motion, character/glyph for individual letters, object/group for a complete rigid panel. Do not select object just because the target is a text object. Use undetermined for genuinely delegated or unresolved granularity.");
        schema["properties"]["preservation"]["items"]["properties"]["evidence"]["description"]=json!("Exact original-request substring for explicit requirements; bounded original-request inference reason for other origins. Diagnostic text is never user evidence.");
        schema
    }
}
fn object(properties: Value) -> Value {
    let required: Vec<_> = properties.as_object().unwrap().keys().cloned().collect();
    json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})
}
fn array(items: Value, max: usize) -> Value {
    json!({"type":"array","maxItems":max,"items":items})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NextStep {
    NoClarificationNeeded,
    InspectContextFirst,
    UserDecisionRequired,
    DeferredPendingInput,
}
/// Conservative initial-pass policy, not a claim that context was inspected.
/// Missing values remain context requirements before they become user questions.
pub fn next_step(draft: &Draft) -> NextStep {
    let kinds: Vec<_> = draft.uncertainties.iter().map(|u| u.kind).collect();
    if kinds.contains(&UncertaintyKind::Conflict) || kinds.contains(&UncertaintyKind::UserDecision)
    {
        NextStep::UserDecisionRequired
    } else if kinds.iter().any(|k| {
        matches!(
            k,
            UncertaintyKind::Artifact
                | UncertaintyKind::Target
                | UncertaintyKind::Objective
                | UncertaintyKind::MissingInput
        )
    }) || draft
        .required_inputs
        .iter()
        .any(|i| i.state == InputState::NotAssessed)
    {
        NextStep::InspectContextFirst
    } else if kinds.contains(&UncertaintyKind::PendingInput)
        || draft
            .required_inputs
            .iter()
            .any(|i| i.state == InputState::ExplicitlyPending)
    {
        NextStep::DeferredPendingInput
    } else {
        NextStep::NoClarificationNeeded
    }
}
/// Host-generated obligations only. They describe checks still required, not passes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Obligation {
    Preserve {
        property: Property,
        operations: Vec<usize>,
    },
    AnimationScope {
        operation: usize,
        scope: Scope,
    },
    Synchronization {
        operation: usize,
    },
    OutputDimensions {
        operation: usize,
    },
    MediaAssignments {
        operation: usize,
    },
    MediaReferenceIntegrity {
        operation: usize,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotAssessed {
    NotAssessed,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotEvaluated {
    NotEvaluated,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotStarted {
    NotStarted,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadOnly {
    ReadOnly,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Execution {
    pub mode: ReadOnly,
    pub authorization: NotEvaluated,
    pub capability_support: NotAssessed,
    pub input_readiness: NotAssessed,
    pub execution: NotStarted,
    pub validation: NotAssessed,
}
/// Native result. The model supplies only Draft; original request, execution
/// disposition, next step and obligations are populated by Rust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Report {
    pub original_request: String,
    pub draft: Draft,
    pub next_step: NextStep,
    pub execution: Execution,
    pub validation_requirements: Vec<Obligation>,
}
impl Report {
    /// Concise native summary; model prose cannot claim production completion.
    pub fn summary(&self) -> String {
        fn label(v: impl Serialize) -> String {
            serde_json::to_value(v)
                .unwrap()
                .as_str()
                .unwrap()
                .replace('_', " ")
        }
        let requested = self
            .draft
            .operations
            .iter()
            .map(|o| format!("{} ({})", label(o.action), label(o.scope)))
            .collect::<Vec<_>>()
            .join(", ");
        let preserve = self
            .draft
            .preservation
            .iter()
            .map(|p| label(p.property))
            .collect::<Vec<_>>()
            .join(", ");
        format!("Artifact: {}. Task: {}.\nRequested: {}.\nPreserve: {}.\nNext step: {}.\nInput readiness and capability support: not assessed. Production execution: not started. Validation obligations: {} pending.",
            label(self.draft.artifact.primary),label(self.draft.task.primary),requested,
            if preserve.is_empty(){"no preservation requirements recorded"}else{&preserve},label(self.next_step),self.validation_requirements.len())
    }
    pub fn new(original_request: String, draft: Draft) -> Result<Self, String> {
        draft.validate(&original_request)?;
        let mut checks = Vec::new();
        for p in &draft.preservation {
            checks.push(Obligation::Preserve {
                property: p.property,
                operations: p.operations.clone(),
            });
        }
        for (i, op) in draft.operations.iter().enumerate() {
            match op.action {
                Action::Animate => {
                    checks.push(Obligation::AnimationScope {
                        operation: i,
                        scope: op.scope,
                    });
                    // Animating internal text does not itself replace its content.
                    // This is a native operation invariant, not a claimed user quote.
                    if internal_motion(op.scope)
                        && !draft.preservation.iter().any(|p| {
                            p.property == Property::SourceText && p.operations.contains(&i)
                        })
                    {
                        checks.push(Obligation::Preserve {
                            property: Property::SourceText,
                            operations: vec![i],
                        });
                    }
                }
                Action::Synchronize => checks.push(Obligation::Synchronization { operation: i }),
                Action::Reformat => checks.push(Obligation::OutputDimensions { operation: i }),
                Action::Reassign => checks.push(Obligation::MediaAssignments { operation: i }),
                Action::Organize => {
                    checks.push(Obligation::MediaReferenceIntegrity { operation: i })
                }
                _ => {}
            }
        }
        Ok(Self {
            next_step: next_step(&draft),
            original_request,
            draft,
            execution: Execution {
                mode: ReadOnly::ReadOnly,
                authorization: NotEvaluated::NotEvaluated,
                capability_support: NotAssessed::NotAssessed,
                input_readiness: NotAssessed::NotAssessed,
                execution: NotStarted::NotStarted,
                validation: NotAssessed::NotAssessed,
            },
            validation_requirements: checks,
        })
    }
    /// Revalidate native event transport, including recomputation of derived fields.
    pub fn from_event(value: Value) -> Result<Self, String> {
        if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 20480 {
            return Err("Intent event exceeds byte budget".into());
        }
        let report: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
        let expected = Self::new(report.original_request.clone(), report.draft.clone())?;
        if report != expected {
            return Err("Intent event has inconsistent host-derived fields".into());
        }
        Ok(report)
    }
}
