//! Versioned, editable subtitle data. Millisecond cue times are composition-relative.
use crate::document::{Document, Layer, ProjectItem};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const EXT: &str = "org.aetherflow.captions.v1";
/// Layout is authored separately from source cue text. Zero wrap preserves manual lines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    pub wrap_columns: u32,
    pub max_lines: u32,
    pub horizontal_margin: f64,
    pub vertical_margin: f64,
    pub max_characters_per_second: f64,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            wrap_columns: 0,
            max_lines: 2,
            horizontal_margin: 0.,
            vertical_margin: 0.1,
            max_characters_per_second: 20.,
        }
    }
}
impl Layout {
    pub fn validate(&self) -> Result<(), String> {
        if self.wrap_columns > 120
            || !(1..=8).contains(&self.max_lines)
            || !self.horizontal_margin.is_finite()
            || !(0.0..=0.4).contains(&self.horizontal_margin)
            || !self.vertical_margin.is_finite()
            || !(0.0..=0.4).contains(&self.vertical_margin)
            || !self.max_characters_per_second.is_finite()
            || !(1.0..=100.0).contains(&self.max_characters_per_second)
        {
            return Err("Invalid caption layout settings".into());
        }
        Ok(())
    }
    pub fn text(&self, source: &str) -> String {
        if self.wrap_columns == 0 {
            return source.into();
        }
        let mut lines = Vec::new();
        for paragraph in source.split('\n') {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                if !line.is_empty()
                    && line.chars().count() + 1 + word.chars().count() > self.wrap_columns as usize
                {
                    lines.push(std::mem::take(&mut line));
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
            lines.push(line);
        }
        lines.join("\n")
    }
    pub fn warnings(&self, cue: &Cue) -> Vec<String> {
        let mut out = Vec::new();
        let count = self.text(&cue.text).lines().count();
        if count > self.max_lines as usize {
            out.push(format!(
                "{}: {count} lines (limit {})",
                cue.id, self.max_lines
            ));
        }
        let cps = cue.text.chars().filter(|c| !c.is_control()).count() as f64 * 1000.
            / cue.end_ms.saturating_sub(cue.start_ms).max(1) as f64;
        if cps > self.max_characters_per_second {
            out.push(format!("{}: {cps:.1} characters/second", cue.id));
        }
        out
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    pub id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Published {
    pub fingerprint: String,
    pub layer: Layer,
    pub asset: ProjectItem,
    pub text: serde_json::Value,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphState {
    #[serde(default)]
    pub layout: Layout,
    pub cues: Vec<Cue>,
    pub style: crate::text::TextSource,
    pub language: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    #[serde(default)]
    pub layout: Layout,
    pub version: u32,
    pub cues: Vec<Cue>,
    pub style: crate::text::TextSource,
    #[serde(default)]
    pub published: BTreeMap<String, Published>,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub graph_owner: Option<String>,
    #[serde(default)]
    pub graph_source: Option<String>,
    #[serde(default)]
    pub graph_published: Option<GraphState>,
    #[serde(default)]
    pub versions: BTreeMap<String, crate::language::Version>,
}
impl Default for Track {
    fn default() -> Self {
        Self {
            layout: Layout::default(),
            version: 1,
            cues: vec![],
            style: crate::text::TextSource {
                size: 48.,
                alignment: "middle".into(),
                ..Default::default()
            },
            published: BTreeMap::new(),
            language: String::new(),
            graph_owner: None,
            graph_source: None,
            graph_published: None,
            versions: BTreeMap::new(),
        }
    }
}
pub fn validate(track: &Track) -> Result<(), String> {
    track.layout.validate()?;
    if track.version != 1 || track.cues.len() > 64 || track.published.len() > 64 {
        return Err("Unsupported caption version or more than 64 cues".into());
    }
    if track.versions.len() > 8 || track.language.len() > 16 {
        return Err("Too many caption languages".into());
    }
    for (language, version) in &track.versions {
        if language.len() > 16
            || version.model.len() > 256
            || version.words.len() > 8192
            || version
                .words
                .iter()
                .any(|w| w.text.len() > 4096 || w.end_ms < w.start_ms || w.end_ms > 86400000)
        {
            return Err("Invalid caption language metadata".into());
        }
        validate(&Track {
            cues: version.cues.clone(),
            ..Default::default()
        })?;
        validate(&Track {
            cues: version.source_cues.clone(),
            ..Default::default()
        })?;
    }
    if track.graph_owner.as_ref().is_some_and(|s| s.len() > 512) {
        return Err("Invalid graph caption owner".into());
    }
    if let Some(state) = &track.graph_published {
        state.layout.validate()?;
        validate(&Track {
            cues: state.cues.clone(),
            ..Default::default()
        })?;
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut end = 0;
    for cue in &track.cues {
        if cue.id.is_empty()
            || cue.id.len() > 128
            || !ids.insert(&cue.id)
            || cue.start_ms < end
            || cue.end_ms <= cue.start_ms
            || cue.end_ms > 86_400_000
            || cue.text.trim().is_empty()
            || cue.text.len() > 4096
        {
            return Err("Captions need unique IDs, nonempty text and ordered, non-overlapping times within one day".into());
        }
        end = cue.end_ms;
    }
    Ok(())
}
pub fn read(doc: &Document) -> Result<Track, String> {
    read_for(doc, &doc.composition().id)
}
pub fn read_for(doc: &Document, composition: &str) -> Result<Track, String> {
    if !doc.compositions.iter().any(|c| c.id == composition) {
        return Err("Caption source composition missing".into());
    }
    let Some(value) = doc.extensions.get(EXT).and_then(|v| v.get(composition)) else {
        return Ok(Track::default());
    };
    let track: Track = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    validate(&track)?;
    Ok(track)
}
pub fn store(doc: &mut Document, track: &Track) -> Result<(), String> {
    validate(track)?;
    let id = doc.composition().id.clone();
    doc.extensions
        .entry(EXT.into())
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or("Invalid caption metadata")?
        .insert(id, serde_json::to_value(track).map_err(|e| e.to_string())?);
    Ok(())
}
fn timestamp(text: &str) -> Result<u64, String> {
    let p: Vec<_> = text.trim().split([':', ',']).collect();
    if p.len() != 4 || p[3].len() != 3 {
        return Err("Use SRT times HH:MM:SS,mmm".into());
    }
    let n = p
        .iter()
        .map(|v| v.parse::<u64>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "Invalid SRT time")?;
    if n[0] > 24 || n[1] > 59 || n[2] > 59 || n[3] > 999 {
        return Err("SRT time is out of range".into());
    }
    Ok(((n[0] * 60 + n[1]) * 60 + n[2]) * 1000 + n[3])
}
pub fn parse_srt(text: &str) -> Result<Vec<Cue>, String> {
    if text.len() > 1_048_576 {
        return Err("Subtitle file exceeds 1 MiB".into());
    }
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut cues = vec![];
    for block in text.split("\n\n").filter(|b| !b.trim().is_empty()) {
        let mut lines = block.trim().lines();
        lines
            .next()
            .ok_or("Missing subtitle index")?
            .parse::<u32>()
            .map_err(|_| "Invalid subtitle index")?;
        let (start, end) = lines
            .next()
            .ok_or("Missing subtitle timing")?
            .split_once("-->")
            .ok_or("Missing subtitle timing arrow")?;
        let content = lines.collect::<Vec<_>>().join("\n");
        if content.contains('<') || content.contains('>') {
            return Err("This baseline imports plain-text SRT; remove markup tags first".into());
        }
        cues.push(Cue {
            id: format!("cue-{}", cues.len() + 1),
            start_ms: timestamp(start)?,
            end_ms: timestamp(end)?,
            text: content,
        });
    }
    if cues.is_empty() {
        return Err("No captions found".into());
    }
    validate(&Track {
        cues: cues.clone(),
        ..Default::default()
    })?;
    Ok(cues)
}
pub fn srt(cues: &[Cue]) -> String {
    fn time(t: u64) -> String {
        format!(
            "{:02}:{:02}:{:02},{:03}",
            t / 3_600_000,
            t / 60_000 % 60,
            t / 1000 % 60,
            t % 1000
        )
    }
    cues.iter()
        .enumerate()
        .map(|(i, c)| {
            format!(
                "{}\n{} --> {}\n{}\n",
                i + 1,
                time(c.start_ms),
                time(c.end_ms),
                c.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
#[cfg(test)]
mod tests {
    #[test]
    fn layout_preserves_source_and_validates_limits() {
        let mut layout = super::Layout {
            wrap_columns: 8,
            ..Default::default()
        };
        let source = "one two three four\nmanual line";
        assert_eq!(layout.text(source), "one two\nthree\nfour\nmanual\nline");
        let cue = super::Cue {
            id: "a".into(),
            start_ms: 0,
            end_ms: 500,
            text: source.into(),
        };
        assert_eq!(layout.warnings(&cue).len(), 2);
        assert_eq!(cue.text, source);
        let track = super::Track {
            layout: layout.clone(),
            ..Default::default()
        };
        let encoded = serde_json::to_value(&track).unwrap();
        let decoded: super::Track = serde_json::from_value(encoded.clone()).unwrap();
        assert_eq!(decoded.layout, layout);
        let mut old = encoded;
        old.as_object_mut().unwrap().remove("layout");
        assert_eq!(
            serde_json::from_value::<super::Track>(old).unwrap().layout,
            super::Layout::default()
        );
        layout.horizontal_margin = f64::NAN;
        assert!(layout.validate().is_err());
    }

    use super::*;
    #[test]
    fn srt_roundtrip_and_invalid_ranges() {
        let text = "1\r\n00:00:00,125 --> 00:00:01,500\r\nHello\r\n世界\r\n\r\n2\r\n00:00:02,000 --> 00:00:03,125\r\nGoodbye\r\n";
        let cues = parse_srt(text).unwrap();
        assert_eq!(cues[0].start_ms, 125);
        assert_eq!(cues[1].end_ms, 3125);
        assert_eq!(parse_srt(&srt(&cues)).unwrap(), cues);
        assert!(parse_srt("1\n00:00:02,000 --> 00:00:01,000\na").is_err());
        assert!(parse_srt("1\n00:61:00,000 --> 00:62:00,000\na").is_err());
        assert!(parse_srt("1\n00:00:00,000 --> 00:00:01,000\n<i>a</i>").is_err());
        let mut overlapping = cues;
        overlapping[1].start_ms = 1000;
        assert!(validate(&Track {
            cues: overlapping,
            ..Default::default()
        })
        .is_err());
    }
}
