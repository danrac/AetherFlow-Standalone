//! Compiles retained source cues into editable timed text in the story proposal.
//! The Captions panel's Track metadata is managed separately by Studio publish.
use super::story_plan::SourceWord;
use crate::{
    captions::{self, Cue, Layout, Track},
    creative::{Operation, TextStyle},
    document::{Composition, Document, LayerTiming, Time},
};
use std::collections::BTreeMap;

fn layer_id(namespace: &str, cue_id: &str) -> String {
    let digest = crate::creative_knowledge::content_sha256(cue_id.as_bytes());
    format!("{namespace}-caption-{digest}")
}

fn caption_namespace(composition: &Composition) -> Option<&str> {
    composition.id.strip_suffix("-story")
}

pub fn has_native_layers(composition: &Composition) -> bool {
    caption_namespace(composition).is_some_and(|namespace| {
        let prefix = format!("{namespace}-caption-");
        composition
            .layers
            .iter()
            .any(|layer| layer.id.starts_with(&prefix))
    })
}

/// Export the approved cue list only when it still describes the active native cut.
pub fn approved_srt(doc: &Document, cues: &[Cue]) -> Result<String, String> {
    if cues.is_empty() {
        return Err("This approved cut has no captions to export.".into());
    }
    captions::validate(&Track {
        cues: cues.to_vec(),
        ..Default::default()
    })?;
    let composition = doc.composition();
    let namespace =
        caption_namespace(composition).ok_or("The active composition is not a story cut.")?;
    let prefix = format!("{namespace}-caption-");
    if composition
        .layers
        .iter()
        .filter(|layer| layer.id.starts_with(&prefix))
        .count()
        != cues.len()
    {
        return Err("The native caption count differs from the approved cut.".into());
    }
    for cue in cues {
        let id = layer_id(namespace, &cue.id);
        let layer = composition
            .layers
            .iter()
            .find(|layer| layer.id == id && layer.visible)
            .ok_or_else(|| format!("Approved caption {} is missing or hidden.", cue.id))?;
        let expected = LayerTiming {
            start: Time::new(0, 1).map_err(|error| error.to_string())?,
            in_point: Time::new(cue.start_ms as i64, 1000).map_err(|error| error.to_string())?,
            out_point: Time::new(cue.end_ms as i64, 1000).map_err(|error| error.to_string())?,
        };
        if layer.timing.as_ref() != Some(&expected)
            || expected.out_point.compare(composition.duration).is_gt()
        {
            return Err(format!(
                "Timeline timing differs for approved caption {}.",
                cue.id
            ));
        }
        let text = layer
            .source
            .as_deref()
            .and_then(|id| crate::text::source(doc, id))
            .ok_or_else(|| format!("Editable text is missing for approved caption {}.", cue.id))?;
        // Native fitting wraps caption lines. Preserve the approved SRT wording.
        if text
            .content
            .split_whitespace()
            .ne(cue.text.split_whitespace())
        {
            return Err(format!(
                "Timeline wording differs for approved caption {}.",
                cue.id
            ));
        }
    }

    let srt = captions::srt(cues);
    let decoded = captions::parse_srt(&srt)?;
    if decoded.len() != cues.len()
        || decoded.iter().zip(cues).any(|(actual, expected)| {
            actual.start_ms != expected.start_ms
                || actual.end_ms != expected.end_ms
                || actual.text != expected.text
        })
    {
        return Err(
            "The approved cues cannot be represented as plain-text SRT without changes.".into(),
        );
    }
    Ok(srt)
}

pub struct CaptionLayers {
    /// Flat operations for the caller to add to its existing scratch journal.
    pub operations: Vec<Operation>,
    /// Text-layout diagnostics. Measured glyph fit still requires native preview.
    pub warnings: Vec<String>,
    /// Required safe rectangle [left, top, right, bottom] for native bounds
    /// measurement and final placement. None when there are no caption layers.
    pub safe_rect: Option<[f64; 4]>,
}

/// Namespace and typography are selected by the host. Cue identity is independent
/// of timeline placement and cue text, so ripple and manual copy edits keep IDs.
pub fn compile(
    cues: &[Cue],
    canvas: [u32; 2],
    duration: Time,
    typography: &TextStyle,
    layout: &Layout,
    namespace: &str,
) -> Result<CaptionLayers, String> {
    captions::validate(&Track {
        layout: layout.clone(),
        cues: cues.to_vec(),
        ..Default::default()
    })?;
    let mut result = CaptionLayers {
        operations: Vec::with_capacity(cues.len() * 2),
        warnings: Vec::new(),
        safe_rect: None,
    };
    if cues.is_empty() {
        return Ok(result);
    }

    if namespace.is_empty()
        || namespace.len() > 32
        || !namespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || canvas.contains(&0)
        || typography.font_id.is_empty()
        || !typography.size.is_finite()
        || !(1. ..=512.).contains(&typography.size)
    {
        return Err("Invalid caption canvas, typography or layer namespace".into());
    }
    let [width, height] = canvas.map(f64::from);
    // Use a common lower-left origin in an estimated text band. Native Text
    // measures assets during preparation, so this is provisional placement.
    let band = typography.size * 1.25 * f64::from(layout.max_lines);
    let position = [
        width * layout.horizontal_margin,
        height * (1. - layout.vertical_margin) - band,
    ];
    if position[1] < height * layout.vertical_margin {
        return Err("The caption text band exceeds the configured canvas margins".into());
    }

    result.safe_rect = Some([
        position[0],
        height * layout.vertical_margin,
        width * (1. - layout.horizontal_margin),
        height * (1. - layout.vertical_margin),
    ]);

    for cue in cues {
        let in_point = Time::new(cue.start_ms as i64, 1000).map_err(|e| e.to_string())?;
        let out_point = Time::new(cue.end_ms as i64, 1000).map_err(|e| e.to_string())?;
        if out_point.compare(duration).is_gt() {
            return Err(format!(
                "Caption {} exceeds the composition duration",
                cue.id
            ));
        }
        let id = layer_id(namespace, &cue.id);
        let snippet = cue.text.lines().next().unwrap_or("").chars().take(50);
        let mut style = typography.clone();
        style.content = layout.text(&cue.text);
        result.warnings.extend(layout.warnings(cue));
        result.operations.push(Operation::Text {
            id: id.clone(),
            name: format!("Caption · {}", snippet.collect::<String>()),
            position,
            style,
        });
        result.operations.push(Operation::Timing {
            layer: id,
            value: Some(LayerTiming {
                start: Time::new(0, 1).map_err(|e| e.to_string())?,
                in_point,
                out_point,
            }),
        });
    }
    Ok(result)
}

pub(super) struct Fit<'a> {
    pub canvas: [u32; 2],
    pub duration: Time,
    pub fps: Time,
    pub typography: &'a TextStyle,
    pub layout: &'a Layout,
    pub namespace: &'a str,
    pub resources: &'a crate::creative::Resources,
    pub capacity: usize,
    pub allow_split: bool,
}

/// Fit outlines off the Studio thread. Reflow preserves cue identity; only
/// unedited overflow cues may split, and both pieces keep measured source time.
pub(super) fn fit(
    cues: &[Cue],
    timed_words: &BTreeMap<String, Vec<SourceWord>>,
    input: Fit<'_>,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(CaptionLayers, Vec<Cue>), String> {
    let initial = compile(
        cues,
        input.canvas,
        input.duration,
        input.typography,
        input.layout,
        input.namespace,
    )?;
    let Some([left, top, right, bottom]) = initial.safe_rect else {
        return Ok((initial, vec![]));
    };
    let mut draft_type = input.typography.clone();
    draft_type.content = cues[0].text.clone();
    let mut draft = crate::creative::text_style_source(&draft_type, input.resources)
        .map_err(|error| error.to_string())?;
    let font = std::fs::metadata(&draft.font).map_err(|e| e.to_string())?;
    if !font.is_file() || font.len() > 64 * 1024 * 1024 {
        return Err("Select a regular caption font up to 64 MiB".into());
    }
    let mut remaining = 384usize;
    let mut wrap = |text: &str| {
        measured_wrap(text, input.layout, |candidate| {
            if cancel.load(std::sync::atomic::Ordering::Acquire) {
                return Err("Caption fitting cancelled".into());
            }
            remaining = remaining
                .checked_sub(1)
                .ok_or("Exceeded 384 caption outline measurements. Use shorter cues.")?;
            draft.set_content(candidate.to_owned());
            let svg = match crate::text::outlined_text(&draft, input.canvas[0], input.canvas[1]) {
                Ok(svg) => svg,
                Err(e) if e.starts_with("Text bounds exceed") => return Ok(false),
                Err(e) => return Err(e),
            };
            if svg.len() > 4 * 1024 * 1024 {
                return Err("Caption outline exceeds 4 MiB".into());
            }
            let tree = resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &Default::default())
                .map_err(|e| e.to_string())?;
            let ink = tree.root().abs_stroke_bounding_box();
            let (w, h) = (f64::from(ink.width()), f64::from(ink.height()));
            Ok(w > 0. && h > 0. && w <= right - left && h <= bottom - top)
        })
    };
    let mut output = Vec::new();
    let mut layouts = Vec::new();
    for (index, cue) in cues.iter().enumerate() {
        if let Some(text) = wrap(&cue.text)? {
            output.push(cue.clone());
            layouts.push(text);
            continue;
        }
        if input.allow_split && output.len() + cues.len() - index < input.capacity {
            if let Some(words) = timed_words.get(&cue.id) {
                if let Some(parts) = split_cue(cue, words, input.fps, &mut wrap)? {
                    for (part, text) in parts {
                        output.push(part);
                        layouts.push(text);
                    }
                    continue;
                }
            }
        }
        return Err(format!("Caption {}–{} ms cannot fit in {} lines at the selected size within the measured cue and journal limits.", cue.start_ms, cue.end_ms, input.layout.max_lines));
    }
    let mut layers = compile(
        &output,
        input.canvas,
        input.duration,
        input.typography,
        input.layout,
        input.namespace,
    )?;
    for (chunk, text) in layers.operations.chunks_exact_mut(2).zip(layouts) {
        let Operation::Text { style, .. } = &mut chunk[0] else {
            return Err("Expected caption text".into());
        };
        style.content = text;
    }
    if output.len() > cues.len() {
        layers
            .warnings
            .push("Split overflowing captions at measured speech boundaries.".into());
    }
    Ok((layers, output))
}

fn split_cue(
    cue: &Cue,
    words: &[SourceWord],
    fps: Time,
    mut wrap: impl FnMut(&str) -> Result<Option<String>, String>,
) -> Result<Option<[(Cue, String); 2]>, String> {
    let join = |words: &[SourceWord]| {
        words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    if words.len() < 2
        || words.len() > 8
        || words[0].start_ms != cue.start_ms
        || words[words.len() - 1].end_ms != cue.end_ms
        || cue
            .text
            .split_whitespace()
            .ne(join(words).split_whitespace())
    {
        return Ok(None);
    }
    let part = |slice: &[SourceWord]| -> Option<Cue> {
        let first = slice.first()?;
        let last = slice.last()?;
        if first.start_ms >= first.end_ms || last.start_ms >= last.end_ms {
            return None;
        }
        super::story_proposals::sample(first.start_ms, last.end_ms, fps).ok()?;
        Some(Cue {
            id: format!(
                "cue-{}",
                crate::creative_knowledge::content_sha256(
                    format!("{}:{}:{}", cue.id, first.id, last.id).as_bytes()
                )
            ),
            start_ms: first.start_ms,
            end_ms: last.end_ms,
            text: join(slice),
        })
    };
    let mut cuts = (1..words.len()).collect::<Vec<_>>();
    cuts.sort_by_key(|&index| index.abs_diff(words.len() / 2));
    for index in cuts {
        let (Some(a), Some(b)) = (part(&words[..index]), part(&words[index..])) else {
            continue;
        };
        if a.end_ms > b.start_ms {
            continue;
        }
        if let Some(left) = wrap(&a.text)? {
            if let Some(right) = wrap(&b.text)? {
                return Ok(Some([(a, left), (b, right)]));
            }
        }
    }
    Ok(None)
}

/// First keep the requested layout if it fits. For a two-line caption try
/// every inter-word break (balanced first) in the bounded source group.
/// Explicit paragraph breaks are preserved. Longer layouts can use tighter
/// column wrapping, always verified against real outlines.
fn measured_wrap(
    text: &str,
    layout: &Layout,
    mut fits: impl FnMut(&str) -> Result<bool, String>,
) -> Result<Option<String>, String> {
    let max = layout.max_lines as usize;
    let mut tried = std::collections::BTreeSet::new();
    let mut accept = |candidate: String| -> Result<Option<String>, String> {
        if candidate.lines().count() > max || tried.len() >= 32 || !tried.insert(candidate.clone())
        {
            return Ok(None);
        }
        if text.split_whitespace().ne(candidate.split_whitespace()) {
            return Err("Caption reflow changed the word sequence".into());
        }
        Ok(fits(&candidate)?.then_some(candidate))
    };
    if let Some(s) = accept(layout.text(text))? {
        return Ok(Some(s));
    }
    if max < 2 || layout.wrap_columns == 0 {
        return Ok(None);
    }
    if !text.contains('\n') {
        let words = text.split_whitespace().collect::<Vec<_>>();
        if words.len() <= 32 {
            let mut breaks = (1..words.len())
                .map(|i| {
                    let a = words[..i].join(" ");
                    let b = words[i..].join(" ");
                    let widths = [a.chars().count(), b.chars().count()];
                    (widths[0].max(widths[1]), format!("{a}\n{b}"))
                })
                .collect::<Vec<_>>();
            breaks.sort_by_key(|v| v.0);
            for (width, candidate) in breaks {
                if width <= layout.wrap_columns as usize {
                    if let Some(s) = accept(candidate)? {
                        return Ok(Some(s));
                    }
                }
            }
        }
    }
    let mut tighter = layout.clone();
    for columns in (1..layout.wrap_columns).rev() {
        tighter.wrap_columns = columns;
        let candidate = tighter.text(text);
        if candidate.lines().count() > max {
            break;
        }
        if let Some(s) = accept(candidate)? {
            return Ok(Some(s));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(text: &str) -> Cue {
        Cue {
            id: "retained-source-span".into(),
            start_ms: 2500,
            end_ms: 4300,
            text: text.into(),
        }
    }

    fn build(cue: Cue, layout: Layout) -> Result<CaptionLayers, String> {
        let typography = serde_json::from_value(serde_json::json!({
            "content": "This style copy must never become dialogue.",
            "fontId": "host-font",
            "size": 42,
        }))
        .unwrap();
        compile(
            &[cue],
            [1920, 1080],
            Time::new(5, 1).unwrap(),
            &typography,
            &layout,
            "edit",
        )
    }

    #[test]
    fn oversized_cue_splits_only_at_measured_source_word_edges() {
        let atoms = ["one", "two", "three", "four"];
        let words = atoms
            .iter()
            .enumerate()
            .map(|(i, text)| SourceWord {
                id: format!("w{i}"),
                text: (*text).into(),
                start_ms: 2500 + i as u64 * 450,
                end_ms: 2810 + i as u64 * 450 + if i == 3 { 140 } else { 0 },
            })
            .collect::<Vec<_>>();
        let source = cue("one two three four");
        let wrap = |text: &str| Ok((text.split_whitespace().count() <= 2).then(|| text.to_owned()));
        let [(a, _), (b, _)] = split_cue(&source, &words, Time::new(30, 1).unwrap(), wrap)
            .unwrap()
            .unwrap();
        assert_eq!(
            (a.start_ms, a.end_ms, b.start_ms, b.end_ms),
            (2500, 3260, 3400, 4300)
        );
        assert_eq!(format!("{} {}", a.text, b.text), source.text);
        assert_ne!(a.id, b.id);
        assert!(
            split_cue(&cue("edited copy"), &words, Time::new(30, 1).unwrap(), wrap)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn manual_correction_and_ripple_keep_one_native_layer_identity() {
        let before = build(cue("Bridge reopened at dusk."), Layout::default()).unwrap();
        let mut updated = cue("Bridge reopened\nat night.");
        updated.start_ms -= 500;
        updated.end_ms -= 500;
        let after = build(updated.clone(), Layout::default()).unwrap();
        let [Operation::Text { id: former, .. }, Operation::Timing { .. }] =
            before.operations.as_slice()
        else {
            panic!("Expected one native text layer and its timing");
        };
        let [Operation::Text { id, style, .. }, Operation::Timing {
            layer,
            value: Some(timing),
        }] = after.operations.as_slice()
        else {
            panic!("Expected one native text layer and its timing");
        };
        assert_eq!(id, former);
        assert_eq!(id, layer);
        assert_eq!(style.content, updated.text);
        assert_eq!(style.font_id, "host-font");
        assert_eq!(timing.in_point, Time::new(2, 1).unwrap());
        assert_eq!(timing.out_point, Time::new(19, 5).unwrap());
    }

    #[test]
    fn layout_wrap_and_warnings_preserve_words_and_limit_is_enforced() {
        let layout = Layout {
            wrap_columns: 12,
            max_lines: 1,
            ..Default::default()
        };
        let compiled = build(cue("Bridge reopened at dusk."), layout).unwrap();
        let Operation::Text { style, .. } = &compiled.operations[0] else {
            panic!("Expected native text");
        };
        assert_eq!(style.content, "Bridge\nreopened at\ndusk.");
        assert!(compiled
            .warnings
            .iter()
            .any(|warning| warning.contains("3 lines")));
        let mut too_late = cue("Bridge reopened at dusk.");
        too_late.end_ms = 5001;
        assert!(build(too_late, Layout::default()).is_err());
        assert!(build(cue(&"a".repeat(4097)), Layout::default()).is_err());
    }

    #[test]
    fn wrapping_uses_measured_width_and_keeps_order_and_punctuation() {
        let layout = Layout {
            wrap_columns: 32,
            ..Default::default()
        };
        let text = "Wave III: WWW WWW.";
        let measure = |s: &str| {
            s.chars()
                .map(|c| if c == 'W' { 4 } else { 1 })
                .sum::<usize>()
        };
        let output = measured_wrap(text, &layout, |s| {
            Ok(s.lines().all(|line| measure(line) <= 25))
        })
        .unwrap()
        .unwrap();
        assert_eq!(output, "Wave III: WWW\nWWW.");
        assert!(measured_wrap("WWWWWW", &layout, |s| Ok(measure(s) <= 20))
            .unwrap()
            .is_none());
        assert!(measured_wrap("A\nB\nC", &layout, |_| Ok(true))
            .unwrap()
            .is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn native_outline_wrap_retains_timing_and_typography() {
        use crate::creative::Resources;
        let font = crate::creative::system_fonts()["arial"]
            .canonicalize()
            .unwrap();
        let resources = Resources::new(
            &std::env::temp_dir().canonicalize().unwrap(),
            std::collections::BTreeMap::from([("host-font".into(), font)]),
        )
        .unwrap();
        let typography: TextStyle = serde_json::from_value(
            serde_json::json!({"content":"","fontId":"host-font","size":48}),
        )
        .unwrap();
        let layout = Layout {
            wrap_columns: 32,
            ..Default::default()
        };
        let cues = [cue("The bridge opened just before the evening rush.")];
        let layers = compile(
            &cues,
            [640, 360],
            Time::new(5, 1).unwrap(),
            &typography,
            &layout,
            "test",
        )
        .unwrap();
        let timing = serde_json::to_value(&layers.operations[1]).unwrap();
        let (layers, fitted) = fit(
            &cues,
            &BTreeMap::new(),
            Fit {
                canvas: [640, 360],
                duration: Time::new(5, 1).unwrap(),
                fps: Time::new(30, 1).unwrap(),
                typography: &typography,
                layout: &layout,
                namespace: "test",
                resources: &resources,
                capacity: 1,
                allow_split: false,
            },
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(fitted[0].id, cues[0].id);
        assert_eq!(timing, serde_json::to_value(&layers.operations[1]).unwrap());
        let Operation::Text { style, .. } = &layers.operations[0] else {
            panic!()
        };
        assert_eq!(style.size, 48.);
        assert_eq!(style.font_id, "host-font");
        assert_eq!(style.content.lines().count(), 2);
        assert!(style
            .content
            .split_whitespace()
            .eq(cues[0].text.split_whitespace()));
    }
}
