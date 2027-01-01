//! Editable text source metadata, with portable outlined rendering material.
use std::collections::{BTreeMap, BTreeSet};
use unicode_segmentation::UnicodeSegmentation;

pub const GAP_FEATURE: &str = "text-gap-adjustments.v1";
pub const BASELINE_FEATURE:&str="text-character-baseline.v1";
pub const SYNTHESIS_FEATURE:&str="text-style-synthesis.v1";
const FAUX_SHEAR:f32=0.21255656; // 12 degrees


/// Character indices understood by the egui text editor, restricted to extended
/// grapheme boundaries rather than splitting combining marks or emoji sequences.
pub fn grapheme_boundaries(content: &str) -> Vec<usize> {
    let mut indices = vec![0];
    let mut offset = 0;
    for cluster in content.graphemes(true) {
        offset += cluster.chars().count();
        indices.push(offset);
    }
    indices
}

/// SVG normalizes whitespace in the legacy outline path. Only admit logical
/// gaps on lines whose indexing survives that normalization unchanged.
fn valid_gap_indices(content: &str) -> BTreeSet<usize> {
    let mut indices = BTreeSet::new();
    let mut offset = 0;
    for raw in content.split_inclusive('\n') {
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !line.is_empty()
            && line.trim() == line
            && !line.contains("  ")
            && !line.chars().any(|c| c.is_whitespace() && c != ' ')
        {
            let stops = grapheme_boundaries(line);
            indices.extend(stops.iter().skip(1).take(stops.len().saturating_sub(2)).map(|i| offset + i));
        }
        offset += raw.chars().count();
    }
    indices
}
fn normal() -> String {
    "normal".into()
}
fn regular() -> u16 {
    400
}
pub const EXT: &str = "org.aetherflow.text";
fn default_stroke() -> [u8; 4] {
    [0, 0, 0, 255]
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
#[serde(default)]
pub struct TextSynthesis {
    pub all_caps:bool,
    pub faux_bold:bool,
    pub faux_italic:bool,
}
impl TextSynthesis {pub fn is_default(&self)->bool{*self==Self::default()}}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextSource {
    pub source: Option<String>,
    pub content: String,
    #[serde(default,skip_serializing_if="TextSynthesis::is_default")]
    pub synthesis:TextSynthesis,
    pub font: String,
    pub size: f64,
    pub spacing: f64,
    /// Additional relative shift before a logical grapheme, measured in ems.
    /// Sparse pair/selection tracking overrides; no field on legacy sources.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gap_adjustments: BTreeMap<usize, f64>,
    /// Sparse positive-up, source-pixel vertical offsets at a logical single
    /// grapheme start. The font and unshifted source frame remain unchanged.
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub baseline_offsets:BTreeMap<usize,f64>,
    /// Explicit baseline-to-baseline distance in source pixels; None keeps legacy automatic leading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leading: Option<f64>,
    pub color: [u8; 4],
    pub alignment: String,
    #[serde(default)]
    pub family: String,
    #[serde(default = "regular")]
    pub weight: u16,
    #[serde(default = "normal")]
    pub font_style: String,
    #[serde(default)]
    pub stroke_width: f64,
    #[serde(default = "default_stroke")]
    pub stroke: [u8; 4],
}
impl Default for TextSource {
    fn default() -> Self {
        Self {
            source: None,
            content: "Your text".into(),
            synthesis:Default::default(),
            #[cfg(windows)]
            font: std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
                .join("Fonts\\arial.ttf")
                .to_string_lossy()
                .into_owned(),
            #[cfg(not(windows))]
            font: "/System/Library/Fonts/Supplemental/Arial.ttf".into(),
            size: 72.,
            spacing: 0.,
            gap_adjustments: BTreeMap::new(),
            baseline_offsets:BTreeMap::new(),
            leading: None,
            color: [255; 4],
            alignment: "start".into(),
            family: String::new(),
            weight: 400,
            font_style: "normal".into(),
            stroke_width: 0.,
            stroke: [0, 0, 0, 255],
        }
    }
}

impl TextSource {
    pub fn baseline_indices(&self)->BTreeSet<usize>{
        let mut out=BTreeSet::new();let mut offset=0;
        for raw in self.content.split_inclusive('\n'){
            let line=raw.trim_end_matches(['\r','\n']);
            if !line.is_empty()&&line.trim()==line&&!line.contains("  ")&&!line.chars().any(|c|c.is_whitespace()&&c!=' '){
                let mut i=offset;for g in line.graphemes(true){let count=g.chars().count();
                    if count==1&&g.chars().next().is_some_and(|c|!c.is_whitespace()&&(!self.synthesis.all_caps||c.to_uppercase().count()==1)){out.insert(i);}
                    i+=count;
                }
            }offset+=raw.chars().count();
        }out
    }
    pub fn valid_baselines(&self)->bool{
        if self.baseline_offsets.is_empty(){return true;}
        let allowed=self.baseline_indices();self.baseline_offsets.len()<=256&&self.baseline_offsets.iter().all(|(i,v)|allowed.contains(i)&&v.is_finite()&&v.abs()<=512.)
    }
    /// Keep a surviving identical grapheme at the same authored slot when a
    /// keyed countdown changes its digits, plus common prefix/suffix remapping
    /// for ordinary insert/delete edits. Never attach style to changed glyphs.
    pub fn remap_baselines(&mut self,before:&str){
        if self.baseline_offsets.is_empty()||self.content==before{return;}
        let old:Vec<_>=before.chars().collect();let new:Vec<_>=self.content.chars().collect();
        let prefix=old.iter().zip(&new).take_while(|(a,b)|a==b).count();
        let suffix=old[prefix..].iter().rev().zip(new[prefix..].iter().rev()).take_while(|(a,b)|a==b).count();
        let allowed=self.baseline_indices();
        self.baseline_offsets=std::mem::take(&mut self.baseline_offsets).into_iter().filter_map(|(i,v)|{
            let j=if i<prefix{i}else if i>=old.len().saturating_sub(suffix){new.len().checked_sub(old.len().checked_sub(i)?)?}else{i};
            (old.get(i)==new.get(j)&&allowed.contains(&j)).then_some((j,v))
        }).collect();
    }
    pub fn valid_gaps(&self) -> bool {
        if self.gap_adjustments.is_empty() { return true; }
        let indices = valid_gap_indices(&self.content);
        self.gap_adjustments.iter().all(|(i, v)| indices.contains(i) && v.is_finite() && (-1.0..=1.0).contains(v))
    }

    /// Retain offsets only when both neighboring graphemes survived a text
    /// edit. Changed middle span is intentionally not assigned old pair data.
    pub fn remap_gaps(&mut self, before: &str) {
        self.remap_baselines(before);
        if self.gap_adjustments.is_empty() || self.content == before { return; }
        let old: Vec<_> = before.graphemes(true).collect();
        let new: Vec<_> = self.content.graphemes(true).collect();
        let prefix = old.iter().zip(&new).take_while(|(a,b)| a == b).count();
        let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev())
            .take_while(|(a,b)| a == b).count();
        let prefix_chars = old[..prefix].iter().map(|g| g.chars().count()).sum::<usize>();
        let suffix_chars = old[old.len()-suffix..].iter().map(|g| g.chars().count()).sum::<usize>();
        let old_count = before.chars().count();
        let new_count = self.content.chars().count();
        let allowed = valid_gap_indices(&self.content);
        self.gap_adjustments = std::mem::take(&mut self.gap_adjustments).into_iter().filter_map(|(i,v)| {
            let mapped = if i < prefix_chars { i } else if i > old_count-suffix_chars {
                new_count.checked_sub(old_count.checked_sub(i)?)?
            } else { return None; };
            allowed.contains(&mapped).then_some((mapped,v))
        }).collect();
    }

    pub fn set_content(&mut self, content: String) {
        let before = std::mem::replace(&mut self.content, content);
        self.remap_gaps(&before);
    }

    pub fn line_step(&self) -> f64 { self.leading.unwrap_or(self.size * 1.2) }
    pub fn valid_leading(&self) -> bool { self.leading.is_none_or(|v| v.is_finite() && (1.0..=1080.).contains(&v)) }
    fn baseline(&self, line: usize) -> f64 { self.leading.map_or(self.size * (1. + line as f64 * 1.2), |v| self.size + line as f64 * v) }
}

pub fn source(doc: &crate::document::Document, id: &str) -> Option<TextSource> {
    doc.extensions
        .get(EXT)?
        .get(id)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
type FontDatabaseCache=(
    std::path::PathBuf, u64, std::time::SystemTime, bool,
    std::sync::Arc<resvg::usvg::fontdb::Database>, String,
);
thread_local! {
    // One face file per shaping thread: repeated pair nudges reuse parsed font
    // bytes. A changed/deleted file is checked before each reuse.
    static TEXT_FONT_CACHE:std::cell::RefCell<Option<FontDatabaseCache>>=const {std::cell::RefCell::new(None)};
}
fn inline_font_database(path:&str,detected_as_serif:bool)->Result<(std::sync::Arc<resvg::usvg::fontdb::Database>,String),String>{
    let path=std::fs::canonicalize(path).map_err(|e|format!("Choose a readable font: {e}"))?;
    let metadata=std::fs::metadata(&path).map_err(|e|format!("Choose a readable font: {e}"))?;
    let modified=metadata.modified().map_err(|e|e.to_string())?;
    TEXT_FONT_CACHE.with(|slot|{
        if let Some((cached_path,len,mtime,serif,db,family))=slot.borrow().as_ref(){
            if cached_path==&path && *len==metadata.len() && *mtime==modified && *serif==detected_as_serif {
                return Ok((db.clone(),family.clone()));
            }
        }
        let mut db=resvg::usvg::fontdb::Database::new();
        db.load_font_data(std::fs::read(&path).map_err(|e|format!("Choose a readable font: {e}"))?);
        let family=db.faces().next().and_then(|f|f.families.first()).map(|(name,_)|name.clone()).ok_or("No usable font in this file")?;
        if detected_as_serif {db.set_serif_family(family.clone());}
        let db=std::sync::Arc::new(db);
        *slot.borrow_mut()=Some((path,metadata.len(),modified,detected_as_serif,db.clone(),family.clone()));
        Ok((db,family))
    })
}

fn display_text(draft:&TextSource)->(TextSource,Vec<usize>){
    let mut display=draft.clone();
    let mut logical_to_display=Vec::with_capacity(draft.content.chars().count()+1);
    let mut count=0;
    display.content.clear();
    for c in draft.content.chars(){
        logical_to_display.push(count);
        if draft.synthesis.all_caps {
            for ch in c.to_uppercase(){display.content.push(ch);count+=1;}
        } else {display.content.push(c);count+=1;}
    }
    logical_to_display.push(count);
    display.gap_adjustments=draft.gap_adjustments.iter().filter_map(|(from,offset)|
        logical_to_display.get(*from).map(|to|(*to,*offset))).collect();
    display.baseline_offsets=draft.baseline_offsets.iter().filter_map(|(from,offset)|logical_to_display.get(*from).map(|to|(*to,*offset))).collect();
    (display,logical_to_display)
}
// Both the compositor and the inline caret use the same shaping and tracking.
fn shaped_text(
    draft: &TextSource,
    width: u32,
    height: u32,
) -> std::result::Result<resvg::usvg::Tree, String> {
    if !draft.valid_leading() { return Err("Leading must be Auto or 1–1080 px".into()); }
    if !draft.valid_gaps() { return Err("Invalid text gap adjustment (must be a same-line grapheme boundary within ±1 em)".into()); }
    if !draft.valid_baselines(){return Err("Invalid per-character baseline offset or grapheme".into());}
    if draft.content.len() > 16384 {
        return Err("Enter 1–16,384 bytes of text".into());
    }
    let (display,_)=display_text(draft);
    let draft=&display;
    let (fontdb, detected_family)=inline_font_database(&draft.font,draft.family.is_empty())?;
    let mut options=resvg::usvg::Options::default();
    options.fontdb=fontdb;
    let family=if draft.family.is_empty(){detected_family}else{draft.family.clone()};
    let x = match draft.alignment.as_str() {
        "middle" => width as f64 / 2.,
        "end" => width as f64,
        _ => 0.,
    };
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\"><g font-family=\"{}\" font-size=\"{}\" letter-spacing=\"{}\" fill=\"#{:02x}{:02x}{:02x}\" fill-opacity=\"{}\" text-anchor=\"{}\">",
        xml(&family),
        draft.size,
        draft.spacing,
        draft.color[0],
        draft.color[1],
        draft.color[2],
        draft.color[3] as f64 / 255.,
        draft.alignment
    );
    let starts = std::iter::once(0).chain(draft.content.chars().enumerate()
        .filter_map(|(i,c)| (c == '\n').then_some(i+1)));
    for ((i, line), offset) in draft.content.lines().enumerate().zip(starts) {
        let count = line.chars().count();
        if draft.gap_adjustments.range(offset..offset+count).next().is_some() {
            let shifts: Vec<_> = (0..count).map(|j|
                draft.gap_adjustments.get(&(offset+j)).copied().unwrap_or(0.) * draft.size
            ).collect();
            let dx = shifts.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ");
            // The legacy SVG anchor estimates the unshifted shaped advance;
            // include the relative shifts in the line's anchor positioning.
            let total = shifts.iter().sum::<f64>();
            let anchor_x = match draft.alignment.as_str() {
                "middle" => x - total / 2., "end" => x - total, _ => x,
            };
            append_styled_text_line(&mut svg,draft,i,anchor_x,Some(&dx),line);
        } else {
            // Preserve byte-identical legacy SVG generation without adjustments.
            append_styled_text_line(&mut svg,draft,i,x,None,line);
        }
    }
    svg.push_str("</g></svg>");
    svg = svg.replacen(
        "<g ",
        &format!(
            "<g font-weight=\"{}\" font-style=\"{}\" ",
            draft.weight,
            xml(&draft.font_style)
        ),
        1,
    );
    svg=svg.replacen("<g ",&format!("<g stroke=\"#{:02x}{:02x}{:02x}\" stroke-opacity=\"{}\" stroke-width=\"{}\" paint-order=\"stroke fill\" ",draft.stroke[0],draft.stroke[1],draft.stroke[2],draft.stroke[3] as f64/255.,draft.stroke_width),1);
    resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &options).map_err(|e| e.to_string())
}

fn append_styled_text_line(svg:&mut String,draft:&TextSource,line:usize,x:f64,dx:Option<&str>,content:&str){
    let baseline=draft.baseline(line);
    let mut attrs=format!("x=\"{x}\" y=\"{baseline}\"");
    if let Some(dx)=dx{attrs.push_str(&format!(" dx=\"{dx}\""));}
    if draft.synthesis.faux_italic{
        attrs.push_str(&format!(" transform=\"matrix(1 0 {} 1 {} 0)\"", -FAUX_SHEAR,baseline*f64::from(FAUX_SHEAR)));
    }
    if !draft.synthesis.faux_bold {
        svg.push_str(&format!("<text {attrs}>{}</text>",xml(content)));
        return;
    }
    let extra=draft.size*0.035;
    // The outer artist stroke remains distinct; expand the fill over it
    // with a same-color round outline. The first node provides layout/crop,
    // and the second is purely visual overlay when a stroke exists.
    if draft.stroke_width>0. {
        svg.push_str(&format!("<text {attrs} fill=\"none\" stroke-width=\"{}\">{}</text>",draft.stroke_width+extra,xml(content)));
    }
    svg.push_str(&format!("<text {attrs} stroke=\"#{:02x}{:02x}{:02x}\" stroke-opacity=\"{}\" stroke-width=\"{extra}\" stroke-linejoin=\"round\">{}</text>",draft.color[0],draft.color[1],draft.color[2],draft.color[3] as f64/255.,xml(content)));
}
#[derive(Clone, Copy, Debug)]
pub struct EditCaret {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    pub line: usize,
    /// Horizontal offset from the baseline caret for a synthetic slant.
    pub top_dx:f32,
    pub bottom_dx:f32,
    /// A genuine logical start of an independently shaped glyph cluster.
    pub cluster_start: bool,
}

/// Caret locations in the same tightly cropped local coordinates as outlined_text.
/// Keep exactly one stop per logical character plus the end of the buffer.
pub fn edit_carets(
    draft: &TextSource,
    width: u32,
    height: u32,
) -> std::result::Result<Vec<EditCaret>, String> {
    if !draft.valid_leading() { return Err("Leading must be Auto or 1–1080 px".into()); }
    if !draft.valid_gaps() { return Err("Invalid text gap adjustment (must be a same-line grapheme boundary within ±1 em)".into()); }
    if draft.content.trim().is_empty() {
        return Ok(draft
            .content
            .split('\n')
            .enumerate()
            .flat_map(|(line, text)| {
                let top = line as f32 * draft.line_step() as f32;
                (0..=text.chars().count()).map(move |column| EditCaret {
                    x: column as f32 * draft.size as f32 * 0.3,
                    top,
                    bottom: top + draft.size as f32,
                    line,
                    top_dx:0.,bottom_dx:0.,
                    cluster_start: false,
                })
            })
            .collect());
    }
    let tree=shaped_text(draft,width,height)?;
    Ok(edit_carets_for_tree(draft,&tree))
}

fn edit_carets_for_tree(draft:&TextSource,tree:&resvg::usvg::Tree)->Vec<EditCaret>{
    use resvg::usvg::{Group, Node, Text};
    fn text_nodes<'a>(group: &'a Group, out: &mut Vec<&'a Text>) {
        for child in group.children() {
            match child {
                Node::Text(text) => out.push(text),
                Node::Group(group) => text_nodes(group, out),
                _ => {}
            }
        }
    }
    let (display,logical_to_display)=display_text(draft);
    let draft=&display;
    let crop = tree.root().abs_stroke_bounding_box();
    let mut nodes = Vec::new();
    text_nodes(tree.root(), &mut nodes);
    let mut nodes = nodes.into_iter();
    let mut carets = Vec::with_capacity(draft.content.chars().count() + 1);
    for (line, content) in draft.content.split('\n').enumerate() {
        let len = content.chars().count();
        let content_shaped = content.trim_end_matches('\r');
        let Some(node) = (!content_shaped.trim().is_empty())
            .then(|| nodes.next())
            .flatten()
        else {
            let top = (draft.line_step() as f32 * line as f32 - crop.y()).max(0.);
            for i in 0..=len {
                carets.push(EditCaret {
                    x: draft.size as f32 * 0.3 * i as f32,
                    top,
                    bottom: top + draft.size as f32,
                    line,
                    top_dx:0.,bottom_dx:0.,
                    cluster_start: false,
                });
            }
            continue;
        };
        if draft.synthesis.faux_bold && draft.stroke_width>0. {let _=nodes.next();}
        let ink = node.abs_stroke_bounding_box();
        let bounds = if draft.synthesis.faux_italic {node.bounding_box()} else {node.abs_bounding_box()};
        let start = bounds.x() - crop.x();
        let end = (bounds.x() + bounds.width() - crop.x()).max(start);
        let top = ink.y() - crop.y();
        let bottom = (top + ink.height()).max(top + 1.);
        let mut xs = (0..=len)
            .map(|i| start + (end - start) * i as f32 / len.max(1) as f32)
            .collect::<Vec<_>>();
        // Shaped glyph starts improve placement for tracking and kerning.
        // Match logical text, not merely rendered (possibly bidi) glyph order.
        let chars: Vec<char> = content.chars().collect();
        let mut used = vec![false; len];
        let mut starts = vec![false; len+1];
        let mut next_cluster = std::collections::HashMap::<Vec<char>, usize>::new();
        for glyph in node
            .layouted()
            .iter()
            .flat_map(|span| &span.positioned_glyphs)
        {
            let cluster: Vec<char> = glyph.text.chars().collect();
            if cluster.is_empty() || cluster.len() > len {
                continue;
            }
            let next = next_cluster.entry(cluster.clone()).or_default();
            let Some(idx) = (*next..=len - cluster.len()).find(|&i| {
                chars[i..i + cluster.len()] == cluster[..]
                    && !used[i..i + cluster.len()].iter().any(|x| *x)
            }) else {
                continue;
            };
            xs[idx] = if draft.synthesis.faux_italic {
                node.abs_transform().pre_concat(glyph.transform()).tx-crop.x()
            } else {glyph.transform().tx-crop.x()};
            starts[idx] = true;
            used[idx..idx + cluster.len()].fill(true);
            *next = idx + cluster.len();
        }
        for (j, x) in xs.into_iter().enumerate() {
            carets.push(EditCaret {
                x,
                top,
                bottom,
                line,
                top_dx:if draft.synthesis.faux_italic {FAUX_SHEAR*(draft.baseline(line) as f32-crop.y()-top)}else{0.},
                bottom_dx:if draft.synthesis.faux_italic {FAUX_SHEAR*(draft.baseline(line) as f32-crop.y()-bottom)}else{0.},
                cluster_start: starts[j],
            });
        }
    }
    logical_to_display.into_iter().filter_map(|index|carets.get(index).copied()).collect()
}

/// Uniform nudge of selected internal grapheme gaps, or the exact pair at a
/// collapsed caret. Reject unsupported shaped clusters instead of applying a
/// misleading whole-layer change. Complete-text tracking remains the existing
/// global setting, additive to manual pairs.
pub fn adjust_inline_spacing(
    draft: &mut TextSource, carets: &[EditCaret], start: usize, end: usize, delta_em: f64,
) -> Result<bool, String> {
    let count = draft.content.chars().count();
    if start > end || end > count || !delta_em.is_finite() { return Err("Invalid text selection".into()); }
    if count > 0 && start == 0 && end == count {
        let old = draft.spacing;
        draft.spacing = (old + delta_em * draft.size).clamp(-30., 100.);
        return Ok(draft.spacing != old);
    }
    let boundaries = grapheme_boundaries(&draft.content);
    let allowed = valid_gap_indices(&draft.content);
    let candidates: Vec<_> = if start == end { vec![start] } else {
        boundaries.iter().copied().filter(|i| *i > start && *i < end).collect()
    };
    if candidates.is_empty() { return Err("Place the caret between characters or select at least two".into()); }
    for i in &candidates {
        let previous = boundaries.iter().copied().take_while(|j| j < i).last();
        let pair = previous.and_then(|j| carets.get(j)).zip(carets.get(*i));
        let existing = draft.gap_adjustments.get(i).copied().unwrap_or(0.);
        // An already-authored negative offset may intentionally overlap the
        // glyphs; evaluate its underlying direction so it can be undone.
        if !allowed.contains(i) || !pair.is_some_and(|(a,b)| a.cluster_start && b.cluster_start && a.line == b.line &&
            (b.x-a.x) as f64 - existing*draft.size > 0.) {
            return Err("This gap is not an independently shaped left-to-right character pair".into());
        }
    }
    let mut changed = false;
    for i in candidates {
        let before = draft.gap_adjustments.get(&i).copied().unwrap_or(0.);
        let value = (before + delta_em).clamp(-1., 1.);
        changed |= value != before;
        if value.abs() < 1e-9 { draft.gap_adjustments.remove(&i); }
        else { draft.gap_adjustments.insert(i, value); }
    }
    Ok(changed)
}

pub fn outlined_text(draft:&TextSource,width:u32,height:u32)->Result<String,String>{
    outlined_text_with_size(draft,width,height).map(|(svg,_)|svg)
}

/// The generated SVG's exact intrinsic dimensions are known at source,
/// allowing trusted authored text to skip general imported-SVG probing.
pub fn outlined_text_with_size(
    draft: &TextSource,
    width: u32,
    height: u32,
) -> std::result::Result<(String,[f64;2]), String> {
    if !draft.valid_leading() { return Err("Leading must be Auto or 1–1080 px".into()); }
    if !draft.valid_gaps() { return Err("Invalid text gap adjustment (must be a same-line grapheme boundary within ±1 em)".into()); }
    if draft.content.trim().is_empty() {
        let h=draft.size.ceil().max(1.);
        return Ok((format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"{h}\"/>"),[1.,h.min(1080.)]));
    }
    let tree = shaped_text(draft, width, height)?;
    if !draft.gap_adjustments.is_empty() {
        // Font changes can introduce a ligature or change shaping. Refuse a
        // gap that no longer has a real visual glyph start, rather than
        // persisting an offset that the outline silently ignores.
        let carets = edit_carets_for_tree(draft,&tree);
        let stops = grapheme_boundaries(&draft.content);
        for (i, offset) in &draft.gap_adjustments {
            let previous = stops.iter().copied().take_while(|j| j < i).last();
            if !previous.and_then(|j|carets.get(j)).zip(carets.get(*i)).is_some_and(|(a,b)|
                a.cluster_start && b.cluster_start && a.line == b.line
                    && (b.x-a.x) as f64 - offset*draft.size > 0.) {
                return Err("A manual text gap no longer maps to an independently shaped left-to-right pair in this font".into());
            }
        }
    }
    // Preserve the exact unshifted text frame. A baseline change may move
    // an independent glyph inside existing source ink bounds, but cannot
    // recrop the source and shift neighboring glyphs. Reject wider scope
    // explicitly until position-preserving source-frame expansion is qualified.
    let bounds = tree.root().abs_stroke_bounding_box();
    let w = bounds.width().ceil().max(1.);
    let h = bounds.height().ceil().max(1.);
    if w > 1920. || h > 1080. {
        return Err(
            "Text bounds exceed the current 1920 × 1080 source limit; reduce size or wrap the text"
                .into(),
        );
    }
    let outlined = tree.to_string(&resvg::usvg::WriteOptions::default());
    let outlined=baseline_outline(draft,&tree,outlined)?;
    let start = outlined.find('>').ok_or("Invalid SVG")? + 1;
    let end = outlined.rfind("</svg>").ok_or("Invalid SVG")?;
    Ok((format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {} {w} {h}\">{}</svg>",
        bounds.x(),
        bounds.y(),
        &outlined[start..end]
    ),[w as f64,h as f64]))
}


/// Shape the untouched line once; only translate existing closed contours in
/// independently proven non-overlapping glyph slots. SVG per-character y
/// lists break shaping/advances and can shift the neighboring digits.
fn baseline_outline(draft:&TextSource,tree:&resvg::usvg::Tree,svg:String)->Result<String,String>{
    if draft.baseline_offsets.is_empty(){return Ok(svg);}
    let bad=||"Baseline offsets require independent non-overlapping glyph contours on a plain outlined line".to_string();
    if draft.content.contains('\n')||draft.content.chars().any(|c|!c.is_ascii_graphic())||
        !draft.synthesis.is_default()||draft.stroke_width!=0.||!draft.gap_adjustments.is_empty(){return Err(bad());}
    let parsed=roxmltree::Document::parse(&svg).map_err(|_|bad())?;
    let paths:Vec<_>=parsed.descendants().filter(|n|n.has_tag_name("path")).collect();
    if paths.len()!=1||paths[0].ancestors().any(|n|n.attribute("transform").is_some()){return Err(bad());}
    let d=paths[0].attribute("d").ok_or_else(bad)?;
    let needle=format!("d=\"{d}\"");
    if svg.matches(&needle).count()!=1{return Err(bad());}
    let bounds=tree.root().abs_stroke_bounding_box();
    let carets=edit_carets_for_tree(draft,tree);
    let len=draft.content.chars().count();
    if carets.len()!=len+1||!carets[..len].iter().all(|c|c.cluster_start)||
        carets[..len].windows(2).any(|w|w[1].x<=w[0].x){return Err(bad());}
    let slots:Vec<_>=(0..len).map(|i|(
        if i==0 {f64::NEG_INFINITY} else {f64::from(carets[i].x+bounds.x())},
        if i+1==len {f64::INFINITY} else {f64::from(carets[i+1].x+bounds.x())}
    )).collect();
    let tokens:Vec<_>=d.split_whitespace().collect();
    let mut result=Vec::<String>::new();let mut i=0;let mut found=BTreeSet::new();
    while i<tokens.len(){
        let start=i;if tokens[i]!="M"{return Err(bad());}
        let mut min=f64::INFINITY;let mut max=f64::NEG_INFINITY;
        let mut ys=Vec::new();
        loop{
            let cmd=*tokens.get(i).ok_or_else(bad)?;i+=1;
            let count=match cmd {"M"|"L"=>2,"Q"=>4,"C"=>6,"Z"=>0,_=>return Err(bad())};
            if cmd=="Z"{break;}
            if cmd=="M"&&i!=start+1{return Err(bad());}
            for n in 0..count {
                let v=tokens.get(i).ok_or_else(bad)?.parse::<f64>().map_err(|_|bad())?;
                if !v.is_finite(){return Err(bad());}
                if n%2==0{min=min.min(v);max=max.max(v);}else{ys.push((i,v));}
                i+=1;
            }
        }
        let glyph=slots.iter().position(|(l,r)|min>=*l && max<=*r).ok_or_else(bad)?;
        let offset=draft.baseline_offsets.get(&glyph).copied().unwrap_or(0.);
        if offset!=0.{found.insert(glyph);}
        let mut changed:Vec<_>=tokens[start..i].iter().map(|t|t.to_string()).collect();
        if offset!=0.{
            for (at,y) in ys {
                let y=y-offset;
                if y<f64::from(bounds.y())-0.01||y>f64::from(bounds.bottom())+0.01{
                    return Err("Baseline shift exceeds the existing text source frame; reduce the offset".into());
                }
                changed[at-start]=y.to_string();
            }
        }
        result.extend(changed);
    }
    if draft.baseline_offsets.iter().any(|(i,v)|*v!=0.&&!found.contains(i)){return Err(bad());}
    Ok(svg.replacen(&needle,&format!("d=\"{}\"",result.join(" ")),1))
}

/// Captured semantic text edit. The path is minted by the host, never taken from
/// native tool arguments; apply verifies its portable bytes against the text.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentEdit {
    composition: String,
    layer: String,
    content: String,
    asset_id: String,
    outline_path: String,
}
const OUTLINE_LIMIT: usize = 4 * 1024 * 1024;

fn content_source(
    doc: &crate::document::Document,
    composition: &str,
    layer: &str,
    content: &str,
) -> crate::Result<(TextSource, crate::document::ProjectItem, u32, u32)> {
    if content.len() > 16384 {
        return Err(crate::error(
            "INVALID_TEXT",
            "content",
            "Text exceeds 16,384 UTF-8 bytes",
        ));
    }
    let c = doc
        .compositions
        .iter()
        .find(|c| c.id == composition)
        .ok_or_else(|| crate::error("MISSING_OBJECT", "compositionId", "Composition missing"))?;
    let l = c
        .layers
        .iter()
        .find(|l| l.id == layer)
        .ok_or_else(|| crate::error("MISSING_OBJECT", "layerId", "Layer missing"))?;
    let item = doc
        .assets
        .iter()
        .find(|a| l.source.as_ref() == Some(&a.id) && a.kind == "text")
        .ok_or_else(|| {
            crate::error(
                "INVALID_TEXT",
                "layerId",
                "Layer has no editable text source",
            )
        })?
        .clone();
    let mut draft = source(doc, &item.id)
        .ok_or_else(|| crate::error("INVALID_TEXT", "layerId", "Text metadata missing"))?;
    let font = std::fs::metadata(&draft.font)
        .map_err(|e| crate::error("INVALID_TEXT", "font", &e.to_string()))?;
    if !font.is_file() || font.len() > 64 * 1024 * 1024 {
        return Err(crate::error(
            "INVALID_TEXT",
            "font",
            "Native text edits require a regular font file at most 64 MiB",
        ));
    }
    draft.set_content(content.into());
    Ok((draft, item, c.width, c.height))
}

// An unchanged content proposal is a true no-op, including when an old font
// is no longer installed. Playback of stored outlines never needs that font.
fn unchanged_content<'a>(
    doc: &'a crate::document::Document,
    comp: &str,
    layer: &str,
    content: &str,
) -> Option<&'a crate::document::ProjectItem> {
    let source_id = doc
        .compositions
        .iter()
        .find(|c| c.id == comp)?
        .layers
        .iter()
        .find(|l| l.id == layer)?
        .source
        .as_ref()?;
    let item = doc
        .assets
        .iter()
        .find(|a| &a.id == source_id && a.kind == "text")?;
    (source(doc, source_id)?.content == content).then_some(item)
}

/// Generate only an owned portable outline in an explicitly authorized existing
/// directory. No shell, external export path or overwrite is accepted.
pub fn prepare_content(
    doc: &crate::document::Document,
    composition: &str,
    layer: &str,
    content: &str,
    directory: &std::path::Path,
) -> crate::Result<ContentEdit> {
    use std::io::Write;
    if let Some(item) = unchanged_content(doc, composition, layer, content) {
        return Ok(ContentEdit {
            composition: composition.into(),
            layer: layer.into(),
            content: content.into(),
            asset_id: item.id.clone(),
            outline_path: item.path.clone().unwrap_or_default(),
        });
    }
    let (draft, _, w, h) = content_source(doc, composition, layer, content)?;
    if directory
        .canonicalize()
        .map_err(|e| crate::error("TEXT_ASSET_IO", "directory", &e.to_string()))?
        != directory
    {
        return Err(crate::error(
            "TEXT_ASSET_IO",
            "directory",
            "Use a canonical host asset directory",
        ));
    }
    let svg =
        outlined_text(&draft, w, h).map_err(|e| crate::error("INVALID_TEXT", "content", &e))?;
    if svg.len() > OUTLINE_LIMIT {
        return Err(crate::error(
            "LIMIT_EXCEEDED",
            "outline",
            "Text outline exceeds 4 MiB",
        ));
    }
    let id = format!("text-{}", uuid::Uuid::new_v4());
    let path = directory.join(format!("{id}.svg"));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(|e| crate::error("TEXT_ASSET_IO", "outline", &e.to_string()))?;
    if let Err(e) = file.write_all(svg.as_bytes()).and_then(|_| file.sync_all()) {
        let _ = std::fs::remove_file(&path);
        return Err(crate::error("TEXT_ASSET_IO", "outline", &e.to_string()));
    }
    Ok(ContentEdit {
        composition: composition.into(),
        layer: layer.into(),
        content: content.into(),
        asset_id: id,
        outline_path: path.display().to_string(),
    })
}

pub(crate) fn apply_content(
    doc: &mut crate::document::Document,
    value: &ContentEdit,
) -> crate::Result<()> {
    use std::io::Read;
    if unchanged_content(doc, &value.composition, &value.layer, &value.content)
        .is_some_and(|item| item.id == value.asset_id)
    {
        return Ok(());
    }
    let (mut draft, mut item, w, h) =
        content_source(doc, &value.composition, &value.layer, &value.content)?;
    if doc.assets.iter().any(|a| a.id == value.asset_id)
        || doc
            .compositions
            .iter()
            .any(|c| c.id == value.asset_id || c.layers.iter().any(|l| l.id == value.asset_id))
        || doc.document_id == value.asset_id
    {
        return Err(crate::error(
            "INVALID_TEXT",
            "assetId",
            "Text source ID must be new",
        ));
    }
    let expected =
        outlined_text(&draft, w, h).map_err(|e| crate::error("INVALID_TEXT", "content", &e))?;
    if expected.len() > OUTLINE_LIMIT {
        return Err(crate::error(
            "LIMIT_EXCEEDED",
            "outline",
            "Text outline exceeds 4 MiB",
        ));
    }
    let path = std::path::Path::new(&value.outline_path);
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|e| crate::error("TEXT_ASSET_IO", "outline", &e.to_string()))?;
    if !metadata.is_file()
        || metadata.len() > OUTLINE_LIMIT as u64
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        return Err(crate::error(
            "TEXT_ASSET_IO",
            "outline",
            "Expected a bounded regular SVG outline, not a link or special file",
        ));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&value.outline_path)
        .and_then(|f| f.take((OUTLINE_LIMIT + 1) as u64).read_to_end(&mut bytes))
        .map_err(|e| crate::error("TEXT_ASSET_IO", "outline", &e.to_string()))?;
    if bytes != expected.as_bytes() {
        return Err(crate::error(
            "TEXT_ASSET_CONFLICT",
            "outline",
            "Outline no longer matches captured content/font",
        ));
    }
    let tree = resvg::usvg::Tree::from_data_nested(&bytes, &resvg::usvg::Options::default())
        .map_err(|e| crate::error("INVALID_TEXT", "outline", &e.to_string()))?;
    item.id = value.asset_id.clone();
    item.path = Some(value.outline_path.clone());
    item.size = [tree.size().width() as f64, tree.size().height() as f64];
    item.name = draft
        .content
        .lines()
        .next()
        .unwrap_or("Text")
        .chars()
        .take(60)
        .collect();
    draft.source = Some(item.id.clone());
    crate::session::scoped::layer_mut(doc, &value.composition, &value.layer)?.source =
        Some(item.id.clone());
    doc.extensions
        .get_mut(EXT)
        .and_then(|v| v.as_object_mut())
        .ok_or_else(|| crate::error("INVALID_TEXT", "metadata", "Text metadata missing"))?
        .insert(item.id.clone(), serde_json::to_value(draft).unwrap());
    doc.assets.push(item);
    Ok(())
}

#[cfg(test)]
mod inline_typography_tests {
    use super::*;
    #[test]
    fn unicode_boundaries_and_gap_remapping_are_non_destructive() {
        assert_eq!(grapheme_boundaries("A\u{301}👩‍🚀B"), vec![0,2,5,6]);
        let mut draft = TextSource { content: "ABCDXYZ".into(), ..Default::default() };
        draft.gap_adjustments = BTreeMap::from([(1,0.02),(3,0.04),(6,-0.02)]);
        assert!(draft.valid_gaps());
        draft.set_content("ABnewXYZ".into());
        assert_eq!(draft.gap_adjustments, BTreeMap::from([(1,0.02),(7,-0.02)]));
        draft.set_content("A\u{301}BnewXYZ".into());
        assert!(!draft.gap_adjustments.contains_key(&1));
        // Legacy serialization remains free of any new field.
        assert!(serde_json::to_value(TextSource::default()).unwrap().get("gap_adjustments").is_none());
        let serialized = serde_json::to_vec(&draft).unwrap();
        assert_eq!(serde_json::from_slice::<TextSource>(&serialized).unwrap(),draft);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn manual_gap_spacing_changes_the_target_native_outline_pair_only() {
        let mut text = TextSource { content: "AVX\nABC".into(), size: 100., ..Default::default() };
        let originals = edit_carets(&text,960,540).unwrap();
        let svg = outlined_text(&text,960,540).unwrap();
        assert!(adjust_inline_spacing(&mut text,&originals,1,1,0.02).unwrap());
        assert_eq!(text.spacing,0.);
        assert_eq!(text.gap_adjustments,BTreeMap::from([(1,0.02)]));
        let adjusted = edit_carets(&text,960,540).unwrap();
        let gap = |carets:&[EditCaret], a:usize,b:usize|carets[b].x-carets[a].x;
        assert!((gap(&adjusted,0,1)-gap(&originals,0,1)-2.).abs()<0.1,
            "original {:?}, adjusted {:?}", originals, adjusted);
        assert!((gap(&adjusted,1,2)-gap(&originals,1,2)).abs()<0.1);
        assert!((gap(&adjusted,4,5)-gap(&originals,4,5)).abs()<0.1);
        assert_ne!(outlined_text(&text,960,540).unwrap(),svg);
        assert!(adjust_inline_spacing(&mut text,&adjusted,1,3,0.02).unwrap());
        assert_eq!(text.gap_adjustments,BTreeMap::from([(1,0.02),(2,0.02)]));
        let before = text.clone();
        assert!(adjust_inline_spacing(&mut text,&adjusted,3,3,0.02).is_err());
        assert_eq!(before,text);
        let count = text.content.chars().count();
        assert!(adjust_inline_spacing(&mut text,&adjusted,0,count,0.02).unwrap());
        assert_eq!(text.spacing,2.);
        assert_eq!(text.gap_adjustments,before.gap_adjustments);
    }
    #[cfg(target_os="macos")]
    #[test]
    fn non_destructive_text_synthesis_has_real_outline_and_logical_unicode_carets(){
        let original=TextSource{content:"Straße\nAvx".into(),size:80.,..Default::default()};
        let before=outlined_text(&original,640,360).unwrap();
        let mut styled=original.clone();
        styled.synthesis.all_caps=true;
        let explicit=TextSource{content:"STRASSE\nAVX".into(),..original.clone()};
        assert_eq!(outlined_text(&styled,640,360).unwrap(),outlined_text(&explicit,640,360).unwrap());
        assert_eq!(styled.content,original.content);
        let caret=edit_carets(&styled,640,360).unwrap();
        let expanded=edit_carets(&explicit,640,360).unwrap();
        assert_eq!(caret.len(),original.content.chars().count()+1);
        assert_eq!(caret[4].x,expanded[4].x); // start of ß / first S
        assert_eq!(caret[5].x,expanded[6].x); // after ß / second S
        assert!(adjust_inline_spacing(&mut styled,&caret,5,5,0.02).unwrap());
        let gap=edit_carets(&styled,640,360).unwrap();
        assert!((gap[5].x-caret[5].x-1.6).abs()<0.2);
        styled.gap_adjustments.clear();
        styled.synthesis.all_caps=false;
        assert_eq!(outlined_text(&styled,640,360).unwrap(),before);
        styled.synthesis.faux_bold=true;
        assert_ne!(outlined_text(&styled,640,360).unwrap(),before);
        styled.stroke_width=3.;
        styled.stroke=[0,255,0,255];
        let bold_stroked=outlined_text(&styled,640,360).unwrap();
        assert_ne!(bold_stroked,before);
        assert_eq!(edit_carets(&styled,640,360).unwrap().len(),original.content.chars().count()+1);
        styled.synthesis.faux_italic=true;
        let italic=edit_carets(&styled,640,360).unwrap();
        assert!(italic.iter().any(|c|c.top_dx>c.bottom_dx));
        assert_ne!(outlined_text(&styled,640,360).unwrap(),bold_stroked);
        assert_eq!(styled.font,original.font);
        assert_eq!(styled.weight,original.weight);
        assert_eq!(styled.font_style,original.font_style);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires native GPU and installed Arial"]
    fn native_pair_gap_and_leading_render_reopen() {
        use crate::{document::{Document,Time}, editor, render, storage};
        let output = std::env::temp_dir().join(format!("af-text-shortcut-proof-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&output).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {fn drop(&mut self) {let _=std::fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(output.clone());
        let make = |draft: &TextSource, name: &str| -> Document {
            let path=output.join(format!("{name}.svg"));
            std::fs::write(&path,outlined_text(draft,480,280).unwrap()).unwrap();
            let mut item=crate::media::import(&path,&output,"text-proof".into()).unwrap();
            item.kind="text".into();
            let mut doc=editor::blank();
            doc.composition_mut().width=480;
            doc.composition_mut().height=280;
            doc.composition_mut().layers[0].source=Some(item.id.clone());
            doc.composition_mut().layers[0].size=item.size;
            doc.composition_mut().layers[0].position=[20.,20.];
            doc.assets.push(item);
            for feature in ["project-items.v1","media-sources.v1","live-text.v1"] {editor::feature(&mut doc,feature);}
            if !draft.gap_adjustments.is_empty() {editor::feature(&mut doc,GAP_FEATURE);}
            doc.extensions.insert(EXT.into(),serde_json::json!({"text-proof":draft}));
            doc.validate().unwrap();
            doc
        };
        let original = TextSource{source:Some("text-proof".into()),content:"AVX\nABCD".into(),size:64.,..Default::default()};
        let before=make(&original,"before");
        let mut changed=original.clone();
        let carets=edit_carets(&changed,480,280).unwrap();
        assert!(adjust_inline_spacing(&mut changed,&carets,1,1,0.1).unwrap());
        changed.leading=Some(changed.line_step()+10.);
        let after=make(&changed,"after");
        let project=output.join("proof.afp");
        storage::atomic_write(&project,&storage::project_bytes(&after,&project).unwrap(),storage::Fault::None).unwrap();
        let reopened=storage::open(&project).unwrap();
        let draw=|doc:&Document| {
            render::reset_cpu_pixel_path_counters();
            let frame=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap();
            let image=frame.readback_image().unwrap();
            assert_eq!(render::cpu_pixel_path_counters(),render::CpuPixelPathCounters::default());
            image
        };
        let a=draw(&before);
        let b=draw(&after);
        let reopened_image=draw(&reopened);
        assert!(a.pixels.iter().any(|p|p[3]>0.));
        assert!(b.pixels.iter().any(|p|p[3]>0.));
        assert_ne!(a.pixels,b.pixels);
        assert_eq!(b.pixels,reopened_image.pixels);
        assert_eq!(source(&reopened,"text-proof").unwrap(),changed);
    }

}
