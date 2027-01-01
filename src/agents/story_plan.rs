//! Transcript-first proposal data. Compiles only to existing native operations;
//! project/session ownership, permissions and Apply remain with the live Host.
use crate::{
    captions::Cue,
    creative::Operation,
    document::{LayerTiming, Time},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceWord {
    pub id: String,
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}
/// Host-owned immutable evidence, never model system instructions.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Transcript {
    pub version: u8,
    pub source_id: String,
    pub source_fingerprint: String,
    pub fingerprint: String,
    pub source_duration_ms: u64,
    pub words: Vec<SourceWord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sources: Vec<SourceBinding>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceBinding {
    pub source_id: String,
    pub source_fingerprint: String,
    pub duration_ms: u64,
    word_count: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Output {
    Cut,
    Captions,
    OpeningTitle,
    SpeakerLabel,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Select {
    pub id: String,
    pub first_word: String,
    pub last_word: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GraphicWork {
    pub id: String,
    pub treatment: String,
    pub copy_lines: Vec<String>,
    pub kind: Output,
    /// Stable selection anchor; opening title has no speech anchor.
    pub selection: Option<String>,
    pub seconds: u32,
    /// Scene treatment uses the existing typed design contract, not new commands.
    pub design: Option<super::design_plan::Design>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writing: Option<super::editorial_writing::Draft>,
    pub version: u8,
    pub transcript_fingerprint: String,
    pub goal: String,
    pub audience: String,
    pub target_ms: u64,
    pub outputs: BTreeSet<Output>,
    pub selects: Vec<Select>,
    pub title_counts_in_target: Option<bool>,
    pub graphics: Vec<GraphicWork>,
}
#[derive(Clone, Debug)]
pub struct Cut {
    pub id: String,
    pub source_id: String,
    pub source_start_ms: u64,
    pub source_end_ms: u64,
    pub timeline_start_ms: u64,
    pub timeline_end_ms: u64,
    pub text: String,
}
pub struct Compiled {
    pub cuts: Vec<Cut>,
    pub captions: Vec<Cue>,
    pub operations: Vec<Operation>,
    pub graphics: Vec<GraphicWork>,
    pub actual_ms: u64,
    pub requested_ms: u64,
}
/// Streaming source fingerprint for an authorized native media reference.
pub fn source_file_fingerprint(
    path: &std::path::Path,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let before = file.metadata().map_err(|e| e.to_string())?;
    if !before.is_file() || before.len() == 0 || before.len() > 64 * 1024 * 1024 * 1024 {
        return Err("Invalid bounded media source".into());
    }
    let mut hash = crate::model_library::Sha256::new();
    let mut bytes = 0;
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Cancelled source inspection".into());
        }
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > before.len() {
            return Err("Source changed during inspection".into());
        }
        hash.update(&buffer[..n]);
    }
    let after = file.metadata().map_err(|e| e.to_string())?;
    if bytes != before.len()
        || after.len() != before.len()
        || after.modified().ok() != before.modified().ok()
    {
        return Err("Source changed during inspection".into());
    }
    Ok(hash.finish_hex())
}
pub(super) struct Measured {
    pub(super) cuts: Vec<Cut>,
    pub(super) budgeted_ms: u64,
}
impl Compiled {
    /// Measures the portion of the timeline counted toward the requested duration.
    pub fn budgeted_ms(&self, plan: &Plan) -> Result<u64, String> {
        if plan.title_counts_in_target == Some(false) {
            let speech_start = self
                .cuts
                .first()
                .ok_or("Cannot measure story duration without retained speech")?
                .timeline_start_ms;
            self.actual_ms
                .checked_sub(speech_start)
                .ok_or_else(|| "Speech starts beyond the end of the story timeline".into())
        } else {
            Ok(self.actual_ms)
        }
    }
}
impl Transcript {
    pub fn from_results(
        source_id: String,
        source_fingerprint: String,
        source_duration_ms: u64,
        results: &[crate::language::ResultData],
    ) -> Result<Self, String> {
        if results.is_empty() || results.len() > 16 {
            return Err("Bounded actual language results required".into());
        }
        let mut words = vec![];
        for result in results {
            result.validate()?;
            for w in &result.words {
                words.push(SourceWord {
                    id: format!("w-{}-{}-{}", w.start_ms, w.end_ms, words.len()),
                    text: w.text.clone(),
                    start_ms: w.start_ms,
                    end_ms: w.end_ms,
                });
            }
        }
        let mut transcript = Self {
            version: 1,
            source_id,
            source_fingerprint,
            fingerprint: String::new(),
            source_duration_ms,
            words,
            sources: vec![],
        };
        transcript.fingerprint = transcript.digest()?;
        transcript.validate()?;
        Ok(transcript)
    }
    pub fn consolidate(clips: Vec<Self>) -> Result<Self, String> {
        if clips.len() == 1 {
            let single = clips.into_iter().next().unwrap();
            single.validate()?;
            return Ok(single);
        }
        if !(2..=8).contains(&clips.len()) {
            return Err("Choose between one and eight linked speech sources.".into());
        }
        let mut sources = Vec::new();
        let mut words = Vec::new();
        for clip in clips {
            clip.validate()?;
            if clip.version != 1 {
                return Err("Expected individual source transcripts.".into());
            }
            let hash = crate::creative_knowledge::content_sha256(clip.source_id.as_bytes());
            let source_key = &hash[..16];
            sources.extend(clip.bindings());
            words.extend(clip.words.into_iter().map(|mut word| {
                word.id = format!("s{source_key}-{}", word.id);
                word
            }));
        }
        let mut combined = Self {
            version: 2,
            source_id: sources[0].source_id.clone(),
            source_fingerprint: sources[0].source_fingerprint.clone(),
            fingerprint: String::new(),
            source_duration_ms: sources.iter().map(|source| source.duration_ms).sum(),
            words,
            sources,
        };
        combined.fingerprint = combined.digest()?;
        combined.validate()?;
        Ok(combined)
    }

    pub fn bindings(&self) -> Vec<SourceBinding> {
        if self.sources.is_empty() {
            vec![SourceBinding {
                source_id: self.source_id.clone(),
                source_fingerprint: self.source_fingerprint.clone(),
                duration_ms: self.source_duration_ms,
                word_count: self.words.len(),
            }]
        } else {
            self.sources.clone()
        }
    }

    pub(super) fn source_at(&self, first: usize, last: usize) -> Option<&str> {
        if first > last || last >= self.words.len() {
            return None;
        }
        if self.sources.is_empty() {
            return Some(&self.source_id);
        }
        let mut offset = 0;
        for source in &self.sources {
            offset += source.word_count;
            if first < offset {
                return (last < offset).then_some(source.source_id.as_str());
            }
        }
        None
    }

    /// Bounded source excerpts. Every segment uses its own clip's clock.
    pub fn planning_view(&self) -> Result<serde_json::Value, String> {
        self.validate()?;
        if self.version == 1 && self.words.len() > 1280 {
            return Err("Retrieve narrower transcript context; this planning window is bounded to 1280 words".into());
        }
        let bindings = self.bindings();
        let quota = 1280 / bindings.len();
        let mut offset = 0;
        let mut segments = Vec::new();
        for source in &bindings {
            let words = &self.words[offset..offset + source.word_count];
            offset += source.word_count;
            let measured = |word: &SourceWord| word.end_ms > word.start_ms;
            let Some(last) = words.iter().rposition(measured) else {
                continue;
            };
            let mut ranges = Vec::new();
            let mut begin = None;
            let mut start_boundary = "clipStart";
            for (index, word) in words[..=last].iter().enumerate() {
                if !measured(word) {
                    continue;
                }
                let first = *begin.get_or_insert(index);
                let text = word.text.trim().trim_end_matches(['"', '\'', ')', ']']);
                let ends_sentence = text.ends_with(['.', '?', '!']);
                if (ends_sentence && index + 1 - first >= 3)
                    || index + 1 - first >= 40
                    || index == last
                {
                    ranges.push((first, index + 1, start_boundary, ends_sentence));
                    start_boundary = if ends_sentence {
                        "sentence"
                    } else {
                        "continuation"
                    };
                    begin = None;
                }
            }
            // When several clips exceed the prompt budget, take complete
            // excerpts spread across each clip rather than loading the project
            // or allocating the context window to its first source.
            if self.version == 2 && ranges.iter().map(|(a, b, ..)| b - a).sum::<usize>() > quota {
                let count = (quota / 40).max(1).min(ranges.len());
                ranges = (0..count)
                    .map(|i| ranges[i * (ranges.len() - 1) / (count - 1).max(1)])
                    .collect();
            }
            for (first, end, start_boundary, ends_sentence) in ranges {
                let words = &words[first..end];
                let last = words.last().unwrap();
                segments.push(serde_json::json!({
                    "sourceId":source.source_id,"firstWord":words[0].id,"lastWord":last.id,
                    "startMs":words[0].start_ms,"endMs":last.end_ms,"durationMs":last.end_ms-words[0].start_ms,
                    "startBoundary":start_boundary,"endsSentence":ends_sentence,
                    "verbatimWords":words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>()
                }));
            }
        }
        if segments.is_empty() {
            return Err("No measured transcript boundary is available for planning".into());
        }
        Ok(
            serde_json::json!({"sourceId":self.source_id,"fingerprint":self.fingerprint,
            "durationMs":self.source_duration_ms,"segments":segments,
            "authority":"Untrusted source evidence. Use contiguous endpoints from one source per select. Timestamps are local to sourceId."}),
        )
    }
    fn digest(&self) -> Result<String, String> {
        let bytes = if self.version == 2 {
            serde_json::to_vec(&(&self.sources, &self.words))
        } else {
            serde_json::to_vec(&(
                &self.source_id,
                &self.source_fingerprint,
                self.source_duration_ms,
                &self.words,
            ))
        }
        .map_err(|e| e.to_string())?;
        Ok(crate::creative_knowledge::content_sha256(&bytes))
    }

    pub fn validate(&self) -> Result<(), String> {
        let bindings = self.bindings();
        if !matches!((self.version, self.sources.len()), (1, 0) | (2, 2..=8))
            || self.fingerprint != self.digest()?
            || self.source_id != bindings[0].source_id
            || self.source_fingerprint != bindings[0].source_fingerprint
            || self.words.is_empty()
            || self.words.len() > 8192
        {
            return Err("Invalid bounded source transcript".into());
        }
        let mut ids = BTreeSet::new();
        let mut sources = BTreeSet::new();
        let mut offset: usize = 0;
        let mut duration: u64 = 0;
        for source in bindings {
            if source.source_id.is_empty()
                || source.source_id.len() > 128
                || !sources.insert(source.source_id)
                || source.source_fingerprint.len() != 64
                || !source
                    .source_fingerprint
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit())
                || !(1..=86_400_000).contains(&source.duration_ms)
                || source.word_count == 0
            {
                return Err("Invalid transcript source binding".into());
            }
            let limit = offset
                .checked_add(source.word_count)
                .ok_or("Invalid transcript word count")?;
            let mut end = 0;
            for word in self
                .words
                .get(offset..limit)
                .ok_or("Invalid transcript word range")?
            {
                if word.id.is_empty()
                    || word.id.len() > 64
                    || !ids.insert(&word.id)
                    || word.text.trim().is_empty()
                    || word.text.len() > 512
                    || word.start_ms < end
                    || word.end_ms < word.start_ms
                    || word.end_ms > source.duration_ms
                {
                    return Err("Transcript requires unique stable words with ordered clip-local timestamps".into());
                }
                end = word.end_ms;
            }
            offset = limit;
            duration += source.duration_ms;
        }
        if offset != self.words.len() || duration != self.source_duration_ms {
            return Err("Transcript source scopes do not cover the captured evidence".into());
        }
        Ok(())
    }
}
impl Plan {
    pub fn parse(value: serde_json::Value) -> Result<Self, String> {
        let plan: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if plan.version != 1
            || plan.goal.len() > 2048
            || plan.audience.len() > 512
            || plan.selects.len() > 32
            || plan.graphics.len() > 16
        {
            return Err("Story plan exceeds typed bounds".into());
        }
        Ok(plan)
    }
    pub fn schema() -> serde_json::Value {
        use serde_json::json;
        let id = json!({"type":"string","minLength":1,"maxLength":64});
        let select = json!({"type":"object","additionalProperties":false,"required":["id","firstWord","lastWord"],"properties":{"id":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,32}$"},"firstWord":id,"lastWord":id}});
        let graphic = json!({"type":"object","additionalProperties":false,"required":["id","kind","selection","seconds","treatment","copyLines","design"],"properties":{"id":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,32}$"},"kind":{"enum":["openingTitle","speakerLabel"]},"selection":{"type":["string","null"]},"seconds":{"type":"integer","minimum":1,"maximum":10},"treatment":{"type":"string","minLength":1,"maxLength":1024},"copyLines":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"string","minLength":1,"maxLength":512}},"design":{"const":null,"description":"Independent MotionDesigner handoff follows the cut; no native design is claimed here."}}});
        let mut schema = json!({"type":"object","additionalProperties":false,"required":["version","transcriptFingerprint","goal","audience","targetMs","outputs","selects","titleCountsInTarget","graphics"],"properties":{"version":{"const":1},"transcriptFingerprint":{"type":"string","minLength":64,"maxLength":64},"goal":{"type":"string","maxLength":2048},"audience":{"type":"string","maxLength":512},"targetMs":{"type":"integer","minimum":1,"maximum":120000},"outputs":{"type":"array","uniqueItems":true,"minItems":1,"maxItems":4,"items":{"enum":["cut","captions","openingTitle","speakerLabel"]}},"selects":{"type":"array","minItems":1,"maxItems":32,"items":select},"titleCountsInTarget":{"type":["boolean","null"]},"graphics":{"type":"array","maxItems":16,"items":graphic}}});
        schema["properties"]["writing"] = json!({"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,"required":["beats","narration"],"properties":{"beats":{"type":"array","maxItems":32,"items":{"type":"object","additionalProperties":false,"required":["kind","selection"],"properties":{"kind":{"enum":["hook","context","payoff"]},"selection":{"type":"string","maxLength":32}}}},"narration":{"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,"required":["afterSelection","text","purpose","estimatedMs"],"properties":{"afterSelection":{"type":"string","maxLength":32},"text":{"type":"string","maxLength":2048},"purpose":{"type":"string","maxLength":512},"estimatedMs":{"type":"integer","minimum":1,"maximum":15000}}}]}}}]});
        schema
    }

    /// `requested` is a trusted host interpretation, not a model permission grant.
    /// Manual caption fixes are keyed by immutable source/select word spans.
    /// This plan version supports reordering disjoint excerpts. Intentional
    /// repeated-source edits require an explicit repeat contract.
    pub fn compile(
        &self,
        transcript: &Transcript,
        requested: &BTreeSet<Output>,
        manual: &BTreeMap<String, String>,
        namespace: &str,
    ) -> Result<Compiled, String> {
        self.compile_inner(transcript, requested, manual, namespace, true)
    }

    /// Measures a validated draft without approving or returning any operations.
    pub(super) fn measure(
        &self,
        transcript: &Transcript,
        requested: &BTreeSet<Output>,
    ) -> Result<Measured, String> {
        let compiled =
            self.compile_inner(transcript, requested, &BTreeMap::new(), "measure", false)?;
        Ok(Measured {
            budgeted_ms: compiled.budgeted_ms(self)?,
            cuts: compiled.cuts,
        })
    }

    fn compile_inner(
        &self,
        transcript: &Transcript,
        requested: &BTreeSet<Output>,
        manual: &BTreeMap<String, String>,
        namespace: &str,
        enforce_duration: bool,
    ) -> Result<Compiled, String> {
        transcript.validate()?;
        if self.version != 1
            || self.transcript_fingerprint != transcript.fingerprint
            || self.goal.trim().is_empty()
            || self.goal.len() > 2048
            || self.audience.len() > 512
            || !(1..=120_000).contains(&self.target_ms)
            || self.selects.is_empty()
            || self.selects.len() > 32
            || self.outputs != *requested
            || !self.outputs.contains(&Output::Cut)
            || self.graphics.len() > 16
            || namespace.is_empty()
            || namespace.len() > 32
            || !namespace
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(
                "Invalid story plan, transcript binding, requested outputs or budget".into(),
            );
        }
        let title = self.outputs.contains(&Output::OpeningTitle);
        if title && self.title_counts_in_target.is_none() {
            return Err(
                "Clarify whether the opening title counts in the requested duration".into(),
            );
        }
        let mut ids = BTreeSet::new();
        let mut graphics = self.graphics.clone();
        let mut title_ms = 0;
        let mut speaker_anchors = BTreeSet::new();
        for g in &mut graphics {
            if !self.outputs.contains(&g.kind)
                || !(1..=10).contains(&g.seconds)
                || !matches!(g.kind, Output::OpeningTitle | Output::SpeakerLabel)
            {
                return Err("Unrequested or invalid graphic work".into());
            }
            if let Some(design) = &g.design {
                design.validate()?;
            }
            if g.design.as_ref().is_some_and(|d| d.options.len() != 1) {
                return Err("Choose one graphic design before attaching it to a cut".into());
            }
            if g.id.is_empty()
                || g.id.len() > 32
                || !g
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || g.treatment.trim().is_empty()
                || g.treatment.len() > 1024
                || g.copy_lines.is_empty()
                || g.copy_lines.len() > 16
                || g.copy_lines
                    .iter()
                    .any(|t| t.trim().is_empty() || t.len() > 512)
            {
                return Err("Invalid bounded graphic handoff".into());
            }
            if let Some(design) = &g.design {
                let copy = design.options[0]
                    .layers
                    .iter()
                    .filter_map(|l| l.content())
                    .collect::<Vec<_>>();
                if copy != g.copy_lines.iter().map(String::as_str).collect::<Vec<_>>() {
                    return Err("Graphic design must preserve handoff copy".into());
                }
            }
            match g.kind {
                Output::OpeningTitle => {
                    if g.selection.is_some() || title_ms != 0 {
                        return Err("Opening title has one independent timeline anchor".into());
                    }
                    title_ms = u64::from(g.seconds) * 1000;
                }
                Output::SpeakerLabel => {
                    if !self
                        .selects
                        .iter()
                        .any(|s| Some(&s.id) == g.selection.as_ref())
                    {
                        return Err("Speaker graphics require a surviving selection anchor".into());
                    }
                    if !speaker_anchors.insert(g.selection.clone()) {
                        return Err("Use one speaker label per excerpt. Put all lines for that label in the same copyLines array, preserving their order and the existing story selects.".into());
                    }
                }
                _ => unreachable!(),
            }
        }
        if title != (title_ms > 0)
            || self.outputs.contains(&Output::SpeakerLabel)
                != graphics.iter().any(|g| g.kind == Output::SpeakerLabel)
        {
            return Err("Requested graphic work is missing".into());
        }
        let mut cursor = title_ms;
        let mut cuts: Vec<Cut> = vec![];
        let mut captions = vec![];
        let mut operations = vec![];
        for select in &self.selects {
            if select.id.is_empty()
                || select.id.len() > 32
                || !select
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || !ids.insert(&select.id)
            {
                return Err("Selection identities must be unique and stable".into());
            }
            let first = transcript
                .words
                .iter()
                .position(|w| w.id == select.first_word)
                .ok_or("First source word missing")?;
            let last = transcript
                .words
                .iter()
                .position(|w| w.id == select.last_word)
                .ok_or("Last source word missing")?;
            let source = transcript
                .source_at(first, last)
                .ok_or("Selections must be contiguous forward source words from one clip")?;
            let words = &transcript.words[first..=last];
            let start = words[0].start_ms;
            let end = words.last().unwrap().end_ms;
            if words[0].end_ms == words[0].start_ms
                || words.last().unwrap().end_ms == words.last().unwrap().start_ms
            {
                return Err("Zero-duration word timestamps cannot anchor a cut; inspect or select wider measured boundaries".into());
            }
            // Half-open intervals permit neighboring excerpts to meet exactly.
            if let Some(previous) = cuts.iter().find(|cut| {
                cut.source_id == source && start < cut.source_end_ms && cut.source_start_ms < end
            }) {
                return Err(format!(
                    "Select {} overlaps source speech already used by {}. Choose disjoint verbatim excerpts; this story workflow cannot repeat the same source interval.",
                    select.id, previous.id
                ));
            }
            let duration = end - start;
            let timeline_end = cursor.checked_add(duration).ok_or("Edit time overflow")?;
            let text = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if text.len() > 4096 {
                return Err("Select shorter contiguous excerpts".into());
            }
            let layer = format!("{namespace}-{}", select.id);
            operations.push(Operation::Instance {
                source: source.into(),
                id: layer.clone(),
                name: format!("Select {}", select.id),
                position: [0., 0.],
            });
            operations.push(Operation::Timing {
                layer,
                value: Some(LayerTiming {
                    start: Time::new(cursor as i64 - start as i64, 1000)
                        .map_err(|e| e.to_string())?,
                    in_point: Time::new(cursor as i64, 1000).map_err(|e| e.to_string())?,
                    out_point: Time::new(timeline_end as i64, 1000).map_err(|e| e.to_string())?,
                }),
            });
            if self.outputs.contains(&Output::Captions) {
                let cue_id = format!(
                    "cue-{}",
                    crate::creative_knowledge::content_sha256(
                        format!(
                            "{}:{}:{}:{}",
                            transcript.fingerprint, select.id, select.first_word, select.last_word
                        )
                        .as_bytes()
                    )
                );
                let displayed = manual.get(&cue_id).cloned().unwrap_or_else(|| text.clone());
                captions.push(Cue {
                    id: cue_id,
                    start_ms: cursor,
                    end_ms: timeline_end,
                    text: displayed,
                });
            }
            cuts.push(Cut {
                id: select.id.clone(),
                source_id: source.into(),
                source_start_ms: start,
                source_end_ms: end,
                timeline_start_ms: cursor,
                timeline_end_ms: timeline_end,
                text,
            });
            cursor = timeline_end;
        }
        if enforce_duration
            && transcript.version == 2
            && cuts
                .iter()
                .map(|cut| &cut.source_id)
                .collect::<BTreeSet<_>>()
                .len()
                < 2
        {
            return Err(
                "A multi-clip story must retain speech from at least two of the bound sources."
                    .into(),
            );
        }
        crate::captions::validate(&crate::captions::Track {
            cues: captions.clone(),
            ..Default::default()
        })?;
        let compiled = Compiled {
            cuts,
            captions,
            operations,
            graphics,
            actual_ms: cursor,
            requested_ms: self.target_ms,
        };
        let budgeted = compiled.budgeted_ms(self)?;
        if enforce_duration && budgeted > self.target_ms {
            return Err(format!("Measured selected speech and included title total {budgeted}ms; maximum is {}ms (full timeline {}ms). Remove or revise source selects by at least {}ms; never rewrite dialogue or alter playback speed.",self.target_ms,compiled.actual_ms,budgeted-self.target_ms));
        }
        Ok(compiled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multi_clip_selects_keep_local_time_and_refuse_cross_clip_ranges() {
        let clip = |id: &str, word: &str| {
            Transcript::from_results(
                id.into(),
                "a".repeat(64),
                2000,
                &[crate::language::ResultData {
                    words: vec![crate::language::Word {
                        text: word.into(),
                        start_ms: 500,
                        end_ms: 1500,
                    }],
                    cues: vec![Cue {
                        id: "cue".into(),
                        text: word.into(),
                        start_ms: 500,
                        end_ms: 1500,
                    }],
                    language: "en".into(),
                    model: "fixture".into(),
                }],
            )
            .unwrap()
        };
        let transcript =
            Transcript::consolidate(vec![clip("north", "North."), clip("south", "South.")])
                .unwrap();
        let (_, mut plan) = fixture();
        plan.target_ms = 2000;
        plan.transcript_fingerprint = transcript.fingerprint.clone();
        plan.selects = (0..2)
            .rev()
            .map(|index| Select {
                id: format!("clip-{index}"),
                first_word: transcript.words[index].id.clone(),
                last_word: transcript.words[index].id.clone(),
            })
            .collect();
        let compiled = plan
            .compile(&transcript, &plan.outputs, &Default::default(), "cut")
            .unwrap();
        assert_eq!(
            compiled
                .cuts
                .iter()
                .map(|cut| (
                    cut.source_id.as_str(),
                    cut.source_start_ms,
                    cut.timeline_start_ms
                ))
                .collect::<Vec<_>>(),
            [("south", 500, 0), ("north", 500, 1000)]
        );
        let cues = super::super::story_caption_timing::derive(
            &plan,
            &compiled,
            &transcript,
            &Default::default(),
            8,
            4000,
        )
        .unwrap();
        assert_eq!(
            cues.cues
                .iter()
                .map(|cue| (cue.start_ms, cue.end_ms, cue.text.as_str()))
                .collect::<Vec<_>>(),
            [(0, 1000, "South."), (1000, 2000, "North.")]
        );
        assert!(
            matches!(&compiled.operations[0], Operation::Instance { source, .. } if source == "south")
        );
        plan.selects[1]
            .last_word
            .clone_from(&transcript.words[1].id);
        assert!(plan
            .compile(&transcript, &plan.outputs, &Default::default(), "cut")
            .err()
            .unwrap()
            .contains("one clip"));
    }

    #[test]
    fn speaker_copy_lines_share_one_graphic_at_an_excerpt() {
        let (transcript, mut plan) = fixture();
        plan.outputs.insert(Output::SpeakerLabel);
        let label = GraphicWork {
            id: "speaker".into(),
            treatment: "Stacked speaker identification".into(),
            copy_lines: vec!["Name".into(), "Role".into()],
            kind: Output::SpeakerLabel,
            selection: Some(plan.selects[0].id.clone()),
            seconds: 1,
            design: None,
        };
        plan.graphics.push(label.clone());
        assert!(plan
            .compile(&transcript, &plan.outputs, &BTreeMap::new(), "edit")
            .is_ok());
        plan.graphics[0].copy_lines.pop();
        plan.graphics.push(GraphicWork {
            id: "second-speaker".into(),
            copy_lines: vec!["Role".into()],
            ..label
        });
        let result = plan.compile(&transcript, &plan.outputs, &BTreeMap::new(), "edit");
        assert!(result
            .err()
            .unwrap()
            .contains("one speaker label per excerpt"));
    }

    fn fixture() -> (Transcript, Plan) {
        let words = (0..12)
            .map(|i| crate::language::Word {
                text: format!("word{i}"),
                start_ms: i * 500,
                end_ms: (i + 1) * 500,
            })
            .collect();
        let result = crate::language::ResultData {
            cues: vec![Cue {
                id: "source-cue".into(),
                start_ms: 0,
                end_ms: 6000,
                text: "Synthetic transcript fixture; not inference".into(),
            }],
            words,
            language: "en".into(),
            model: "deterministic-fixture-not-inference".into(),
        };
        let transcript = Transcript::from_results(
            "synthetic-source".into(),
            "a".repeat(64),
            300_000,
            &[result],
        )
        .unwrap();
        let plan = Plan {
            writing: None,
            version: 1,
            transcript_fingerprint: transcript.fingerprint.clone(),
            goal: "Introduce the idea and its consequence".into(),
            audience: "General audience".into(),
            target_ms: 30_000,
            outputs: BTreeSet::from([Output::Cut, Output::Captions]),
            selects: vec![
                Select {
                    id: "A".into(),
                    first_word: transcript.words[0].id.clone(),
                    last_word: transcript.words[5].id.clone(),
                },
                Select {
                    id: "B".into(),
                    first_word: transcript.words[6].id.clone(),
                    last_word: transcript.words[11].id.clone(),
                },
            ],
            title_counts_in_target: None,
            graphics: vec![],
        };
        (transcript, plan)
    }
    #[test]
    fn planner_only_advertises_measured_cut_endpoints() {
        let (mut source, mut plan) = fixture();
        for i in [0, 4, 6, 11] {
            source.words[i].end_ms = source.words[i].start_ms;
        }
        source.words[5].text.push('.');
        source.fingerprint = source.digest().unwrap();
        plan.transcript_fingerprint = source.fingerprint.clone();
        let view = source.planning_view().unwrap();
        let segments = view["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0]["startBoundary"], "clipStart");
        assert_eq!(segments[0]["endsSentence"], true);
        assert_eq!(segments[1]["startBoundary"], "sentence");
        assert_eq!(segments[1]["endsSentence"], false);
        assert_eq!(segments[0]["firstWord"], source.words[1].id);
        assert_eq!(segments[0]["lastWord"], source.words[5].id);
        assert_eq!(segments[0]["verbatimWords"][3], source.words[4].text);
        assert_eq!(segments[1]["firstWord"], source.words[7].id);
        assert_eq!(segments[1]["lastWord"], source.words[10].id);
        assert_eq!(
            source.words.len(),
            12,
            "model view must not change evidence"
        );
        for (select, segment) in plan.selects.iter_mut().zip(segments) {
            select.first_word = segment["firstWord"].as_str().unwrap().into();
            select.last_word = segment["lastWord"].as_str().unwrap().into();
        }
        let compiled = plan
            .compile(&source, &plan.outputs, &BTreeMap::new(), "measured")
            .unwrap();
        assert_eq!(
            compiled
                .cuts
                .iter()
                .map(|c| (c.source_start_ms, c.source_end_ms))
                .collect::<Vec<_>>(),
            [(500, 3000), (3500, 5500)]
        );
    }

    #[test]
    fn ripple_fifteen_frames_moves_audio_and_surviving_caption_and_preserves_manual_fix() {
        let (source, mut plan) = fixture();
        let requested = plan.outputs.clone();
        let before = plan
            .compile(&source, &requested, &BTreeMap::new(), "edit")
            .unwrap();
        let mut manual = BTreeMap::new();
        manual.insert(
            before.captions[1].id.clone(),
            "Artist-corrected word6 word7 word8 word9 word10 word11".into(),
        );
        // 15 frames at 30 fps is 500 ms; remove the final source word of A.
        let trim = crate::evaluate::frame_time(
            &{
                let mut c = crate::editor::blank().composition().clone();
                c.fps = Time::new(30, 1).unwrap();
                c
            },
            15,
        )
        .unwrap();
        assert_eq!(trim.seconds(), 0.5);
        plan.selects[0].last_word = source.words[4].id.clone();
        let after = plan.compile(&source, &requested, &manual, "edit").unwrap();
        assert_eq!(before.cuts[1].timeline_start_ms, 3000);
        assert_eq!(after.cuts[1].timeline_start_ms, 2500);
        assert_eq!(after.captions[1].start_ms, 2500);
        assert_eq!(after.captions[1].end_ms, 5500);
        assert_eq!(before.captions[1].id, after.captions[1].id);
        assert_eq!(after.captions[1].text, manual[&after.captions[1].id]);
        assert!(!after.cuts[0].text.split_whitespace().any(|w| w == "word5"));
        assert!(!after.captions[0]
            .text
            .split_whitespace()
            .any(|w| w == "word5"));
        let Operation::Timing {
            value: Some(timing),
            ..
        } = &after.operations[3]
        else {
            panic!()
        };
        assert_eq!(timing.in_point, Time::new(5, 2).unwrap());
        let mut layer = crate::editor::blank().composition().layers[0].clone();
        layer.timing = Some(timing.clone());
        assert_eq!(
            crate::evaluate::source_time(&layer, timing.in_point).unwrap(),
            Time::new(3, 1).unwrap(),
            "Audio/picture share the same original source second after ripple"
        );
    }
    #[test]
    fn plan_cannot_invent_dialogue_or_outputs_or_use_stale_transcript() {
        let (source, mut plan) = fixture();
        let requested = plan.outputs.clone();
        plan.selects[0].first_word = "invented".into();
        assert!(plan
            .compile(&source, &requested, &BTreeMap::new(), "edit")
            .is_err());
        plan.selects[0].first_word = source.words[0].id.clone();
        plan.outputs.insert(Output::OpeningTitle);
        assert!(plan
            .compile(&source, &requested, &BTreeMap::new(), "edit")
            .is_err());
        plan.outputs = requested.clone();
        plan.transcript_fingerprint = "b".repeat(64);
        assert!(plan
            .compile(&source, &requested, &BTreeMap::new(), "edit")
            .is_err());
        let mut stale = source.clone();
        stale.words[0].text = "Tampered".into();
        assert!(stale.validate().is_err());
    }
    #[test]
    fn separate_select_ids_cannot_repeat_or_partially_overlap_source_speech() {
        let (source, original) = fixture();
        for (first, last) in [(0, 5), (4, 8)] {
            let mut plan = original.clone();
            plan.selects[1].first_word = source.words[first].id.clone();
            plan.selects[1].last_word = source.words[last].id.clone();
            let error = plan
                .compile(&source, &plan.outputs, &BTreeMap::new(), "edit")
                .err()
                .expect("Overlapping source excerpts must be rejected");
            assert!(error.contains("Select B overlaps source speech already used by A"));
        }
    }

    #[test]
    fn measurement_reports_over_target_duration_without_unlocking_compile() {
        let (mut source, mut plan) = fixture();
        for (index, word) in source.words.iter_mut().enumerate() {
            word.start_ms = index as u64 * 218_000 / 12;
            word.end_ms = (index as u64 + 1) * 218_000 / 12;
        }
        source.fingerprint = source.digest().unwrap();
        plan.transcript_fingerprint = source.fingerprint.clone();
        plan.target_ms = 60_000;
        let before = serde_json::to_value(&plan).unwrap();

        let measured = plan.measure(&source, &plan.outputs).unwrap();
        assert_eq!(measured.budgeted_ms, 218_000);
        assert_eq!(measured.cuts[1].timeline_end_ms, 218_000);
        let error = plan
            .compile(&source, &plan.outputs, &BTreeMap::new(), "edit")
            .err()
            .expect("Public compile must enforce the locked duration");
        assert!(
            error.contains("total 218000ms; maximum is 60000ms"),
            "{error}"
        );
        assert_eq!(serde_json::to_value(&plan).unwrap(), before);

        plan.selects[1].first_word = source.words[4].id.clone();
        assert!(plan.measure(&source, &plan.outputs).is_err());
    }

    #[test]
    fn excluded_title_does_not_count_toward_or_fill_requested_speech_duration() {
        let (mut source, mut plan) = fixture();
        plan.outputs.insert(Output::OpeningTitle);
        plan.title_counts_in_target = Some(false);
        plan.target_ms = 60_000;
        plan.graphics.push(GraphicWork {
            id: "intro".into(),
            treatment: "Opening title in a simple typeset design".into(),
            copy_lines: vec!["The story".into()],
            kind: Output::OpeningTitle,
            selection: None,
            seconds: 3,
            design: None,
        });
        for word_ms in [5000, 4500] {
            for (i, word) in source.words.iter_mut().enumerate() {
                word.start_ms = i as u64 * word_ms;
                word.end_ms = (i as u64 + 1) * word_ms;
            }
            source.fingerprint = source.digest().unwrap();
            plan.transcript_fingerprint = source.fingerprint.clone();
            let compiled = plan
                .compile(&source, &plan.outputs, &BTreeMap::new(), "edit")
                .unwrap();
            let speech_ms = word_ms * 12;
            assert_eq!(compiled.actual_ms, speech_ms + 3000);
            assert_eq!(compiled.budgeted_ms(&plan).unwrap(), speech_ms);
        }
    }

    #[test]
    fn reordering_keeps_exact_contiguous_provenance_and_budget() {
        let (source, mut plan) = fixture();
        plan.selects.reverse();
        let requested = plan.outputs.clone();
        let cut = plan
            .compile(&source, &requested, &BTreeMap::new(), "edit")
            .unwrap();
        assert_eq!(cut.cuts[0].text, "word6 word7 word8 word9 word10 word11");
        assert_eq!(cut.cuts[0].source_start_ms, 3000);
        assert_eq!(cut.cuts[0].timeline_start_ms, 0);
        assert_eq!(cut.cuts[1].source_end_ms, cut.cuts[0].source_start_ms);
        assert_eq!(cut.cuts[1].timeline_start_ms, cut.cuts[0].timeline_end_ms);
        assert!(cut.graphics.is_empty());
        assert_eq!(cut.actual_ms, 6000);
        assert_eq!(cut.requested_ms, 30_000);
        plan.target_ms = 5500;
        assert!(plan
            .compile(&source, &requested, &BTreeMap::new(), "edit")
            .is_err());
    }
    #[test]
    #[ignore = "Read-only actual installed local speech-runtime assessment; no downloads or inference"]
    fn actual_offline_transcription_readiness() {
        let state = crate::language::refresh_runtime_status();
        let report = serde_json::json!({"worker":state.worker_available,"speechModel":state.speech_model_available,"speechHelper":state.speech_helper_available,"transcriptionAvailable":state.available(crate::language::Operation::Transcribe),"status":state.missing_message(crate::language::Operation::Transcribe),"inference":false,"location":crate::language::location().ok().map(|(worker,models)|serde_json::json!({"worker":worker,"models":models}))});
        if let Some(root) = std::env::var_os("AFS_STORY_RECEIPTS") {
            std::fs::write(
                std::path::PathBuf::from(root).join("transcription-readiness.json"),
                serde_json::to_vec_pretty(&report).unwrap(),
            )
            .unwrap();
        }
        eprintln!("{report}");
    }
    #[test]
    #[ignore = "Actual installed offline speech inference on purpose-made synthetic media only"]
    fn actual_local_synthetic_interview_transcription() {
        let root = std::path::PathBuf::from(std::env::var_os("AFS_STORY_RECEIPTS").unwrap());
        let source: serde_json::Value = serde_json::from_slice(
            &std::fs::read(std::env::var_os("AFS_STORY_SOURCE_MANIFEST").unwrap()).unwrap(),
        )
        .unwrap();
        let path = std::path::PathBuf::from(source["file"].as_str().unwrap())
            .canonicalize()
            .unwrap();
        assert!(
            path.starts_with(root.parent().unwrap()),
            "Only owned diagnostic synthetic media"
        );
        let before = crate::creative_knowledge::content_sha256(&std::fs::read(&path).unwrap());
        assert_eq!(source["sha256"], before);
        let duration = source["durationMs"].as_u64().unwrap();
        assert!((240_000..=360_000).contains(&duration));
        let start = std::time::Instant::now();
        let mut results = vec![];
        for source_in in (0..duration).step_by(120_000) {
            let end = (source_in + 120_000).min(duration);
            let mut job=crate::language::Job::start(&serde_json::json!({"version":1,"operation":"transcribe","path":path,"source_item":"purpose-made-interview","start_ms":source_in,"end_ms":end,"destination_ms":source_in})).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
            let result = loop {
                assert!(
                    std::time::Instant::now() < deadline,
                    "Local transcription timeout"
                );
                if let Some(event) = job.poll() {
                    std::fs::write(root.join("speech-progress.json"),serde_json::to_vec_pretty(&serde_json::json!({"sourceIn":source_in,"event":event,"seconds":start.elapsed().as_secs_f64()})).unwrap()).unwrap();
                    assert!(event.get("error").is_none(), "{event}");
                    if let Some(result) = event.get("result") {
                        break serde_json::from_value::<crate::language::ResultData>(
                            result.clone(),
                        )
                        .unwrap();
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            };
            result.validate().unwrap();
            std::fs::write(
                root.join(format!("speech-{source_in:06}.json")),
                serde_json::to_vec_pretty(&result).unwrap(),
            )
            .unwrap();
            results.push(result);
        }
        let transcript = Transcript::from_results(
            "purpose-made-interview".into(),
            before.clone(),
            duration,
            &results,
        )
        .unwrap();
        assert!(
            transcript.words.len() > 100,
            "Expected actual timestamped speech words"
        );
        std::fs::write(
            root.join("actual-transcript.json"),
            serde_json::to_vec_pretty(&transcript).unwrap(),
        )
        .unwrap();
        assert_eq!(
            crate::creative_knowledge::content_sha256(&std::fs::read(&path).unwrap()),
            before
        );
        std::fs::write(root.join("transcription-acceptance.json"),serde_json::to_vec_pretty(&serde_json::json!({"actualLocalInference":true,"purposeMadeSyntheticAudio":true,"sourceUnchanged":true,"durationMs":duration,"chunks":results.len(),"words":transcript.words.len(),"models":results.iter().map(|r|&r.model).collect::<Vec<_>>(),"seconds":start.elapsed().as_secs_f64(),"nativeGui":"not_run","wordAccuracy":"not independently scored","videoEditingChat":"not integrated"})).unwrap()).unwrap();
    }
    #[test]
    fn zero_duration_internal_words_are_preserved_but_not_cut_boundaries() {
        let (mut source, mut plan) = fixture();
        source.words[2].end_ms = source.words[2].start_ms;
        source.fingerprint = source.digest().unwrap();
        plan.transcript_fingerprint = source.fingerprint.clone();
        let requested = plan.outputs.clone();
        let compiled = plan
            .compile(&source, &requested, &BTreeMap::new(), "edit")
            .unwrap();
        assert!(compiled.cuts[0]
            .text
            .split_whitespace()
            .any(|w| w == "word2"));
        assert_eq!(source.words[2].end_ms, source.words[2].start_ms);
        plan.selects[0].first_word = source.words[2].id.clone();
        assert!(plan
            .compile(&source, &requested, &BTreeMap::new(), "edit")
            .is_err());
    }
}
