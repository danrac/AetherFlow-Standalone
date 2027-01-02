//! Editable native Shape item geometry. Operators never overwrite authored
//! anchors; a render evaluates the ordered shared source stack into a transient
//! contour. Paint/layer transforms remain independent instance properties.

use crate::{
    document::{Document, Layer, PathGeometryV1, PathStyleV1, ProjectItem, Time, Track, Key},
    error,
    path_geometry::{ArcLengthTable, Cubic, Path, Point, Trim},
    Result,
};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeSet};

pub const FEATURE: &str = "shape-contents.v1";
pub const ANIMATION_FEATURE: &str = "shape-contents-animation.v1";
pub const INSTANCE_FEATURE: &str = "shape-instance-modifiers.v1";
pub const MAX_MODIFIERS: usize = 16;
const MAX_CUBICS: usize = 256;
const MAX_POINT: f64 = 1.0e6;

/// One named, stable operation in a shared geometry stack. The nested operator
/// discriminant leaves room for future contour/group and node operators without
/// changing layer-transform or paint semantics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Modifier {
    pub id: String,
    pub enabled: bool,
    pub operator: Operator,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Operator {
    Transform {
        /// Source-local pivot, in pixels.
        anchor: Point,
        offset: Point,
        /// Multipliers, independent X and Y.
        scale: Point,
        /// Clockwise rotation in the canvas coordinate system.
        rotation: f64,
    },
    Trim {
        start: f64,
        end: f64,
        offset: f64,
    },
}

impl Operator {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Transform { .. } => "Geometry Transform",
            Self::Trim { .. } => "Trim Path",
        }
    }

    pub fn transform(anchor: Point) -> Self {
        Self::Transform {
            anchor,
            offset: [0.; 2],
            scale: [1.; 2],
            rotation: 0.,
        }
    }

    pub fn trim() -> Self {
        Self::Trim {
            start: 0.,
            end: 100.,
            offset: 0.,
        }
    }

    fn identity(&self) -> bool {
        match self {
            Self::Transform {
                offset,
                scale,
                rotation,
                ..
            } => *offset == [0.; 2] && *scale == [1.; 2] && *rotation == 0.,
            Self::Trim { start, end, offset } => *start == 0. && *end == 100. && *offset == 0.,
        }
    }

    fn valid(&self) -> bool {
        let pair_in =
            |pair: &Point, low: f64, high: f64| pair.iter().all(|v| (low..=high).contains(v));
        match self {
            Self::Transform {
                anchor,
                offset,
                scale,
                rotation,
            } => {
                pair_in(anchor, -MAX_POINT, MAX_POINT)
                    && pair_in(offset, -100_000., 100_000.)
                    && pair_in(scale, 0.01, 10.)
                    && (-36_000. ..=36_000.).contains(rotation)
            }
            Self::Trim { start, end, offset } => {
                (0. ..=100.).contains(start)
                    && (0. ..=100.).contains(end)
                    && (-36_000. ..=36_000.).contains(offset)
            }
        }
    }
}

/// Scalar addresses are stable inside each operator's UUID; reorder and bypass
/// never move keys to another operator.
impl Operator {
    pub fn parameters(&self)->&'static [(&'static str,&'static str,f64,f64,&'static str)]{
        match self {
            Self::Transform{..}=>&[
                ("Anchor X","anchor.x",-1.0e6,1.0e6," px"),("Anchor Y","anchor.y",-1.0e6,1.0e6," px"),
                ("Offset X","offset.x",-100_000.,100_000.," px"),("Offset Y","offset.y",-100_000.,100_000.," px"),
                ("Scale X","scale.x",0.01,10.," ×"),("Scale Y","scale.y",0.01,10.," ×"),("Rotation","rotation",-36_000.,36_000.,"°")],
            Self::Trim{..}=>&[("Start","start",0.,100.,"%"),("End","end",0.,100.,"%"),("Offset","offset",-36_000.,36_000.,"°")],
        }
    }
    pub fn scalar_mut(&mut self, property:&str)->Option<&mut f64>{
        match self {
            Self::Transform{anchor,offset,scale,rotation}=>match property{
                "anchor.x"=>Some(&mut anchor[0]),"anchor.y"=>Some(&mut anchor[1]),
                "offset.x"=>Some(&mut offset[0]),"offset.y"=>Some(&mut offset[1]),
                "scale.x"=>Some(&mut scale[0]),"scale.y"=>Some(&mut scale[1]),"rotation"=>Some(rotation),_=>None
            },
            Self::Trim{start,end,offset}=>match property{"start"=>Some(start),"end"=>Some(end),"offset"=>Some(offset),_=>None},
        }
    }
    pub fn scalar(&self,property:&str)->Option<f64>{let mut op=*self;op.scalar_mut(property).copied()}
}
impl Modifier {
    pub fn evaluated(&self,time:Time)->Result<Operator>{
        let mut operator=self.operator;
        for track in &self.tracks {
            let value=crate::evaluate::sample(track,time)?.as_f64().ok_or_else(||invalid("Geometry key must be scalar"))?;
            *operator.scalar_mut(&track.property).ok_or_else(||invalid("Unknown geometry property"))?=value;
        }
        if !operator.valid(){return Err(invalid("Evaluated geometry property exceeds supported bounds"));}
        Ok(operator)
    }
    pub fn track(&self,p:&str)->Option<&Track>{self.tracks.iter().find(|t|t.property==p)}
    pub fn scalar_at(&self,p:&str,time:Time)->Result<f64>{self.evaluated(time)?.scalar(p).ok_or_else(||invalid("Unknown geometry property"))}
    pub fn edit_scalar(&mut self,p:&str,time:Time,value:f64,force_key:bool)->Result<()>{
        let mut probe=self.operator;
        *probe.scalar_mut(p).ok_or_else(||invalid("Unknown geometry property"))?=value;
        if !probe.valid(){return Err(invalid("Invalid geometry property"));}
        if !force_key && self.track(p).is_none(){self.operator=probe;return Ok(());}
        let key=Key{time,value:serde_json::json!(value),tangents:None};
        if let Some(track)=self.tracks.iter_mut().find(|t|t.property==p){
            match track.keys.binary_search_by(|k|k.time.compare(time)){
                Ok(i)=>{track.keys[i].value=key.value;},
                Err(i)=>track.keys.insert(i,key),
            }
        }else{self.tracks.push(Track{property:p.into(),interpolation:"linear".into(),keys:vec![key]});}
        Ok(())
    }
    pub fn move_key(&mut self,p:&str,from:Time,to:Time)->Result<()>{
        if from.compare(to).is_eq(){return Ok(());}
        let track=self.tracks.iter_mut().find(|t|t.property==p).ok_or_else(||invalid("Geometry track missing"))?;
        if track.keys.iter().any(|k|k.time.compare(to).is_eq()){return Err(invalid("A geometry key already exists at the destination frame"));}
        let at=track.keys.iter().position(|k|k.time.compare(from).is_eq()).ok_or_else(||invalid("Geometry key missing"))?;
        let mut key=track.keys.remove(at);key.time=to;
        let at=track.keys.binary_search_by(|k|k.time.compare(to)).unwrap_err();track.keys.insert(at,key);Ok(())
    }
    pub fn toggle_key(&mut self,p:&str,time:Time)->Result<()>{
        let value=self.scalar_at(p,time)?;
        if let Some(i)=self.tracks.iter().position(|t|t.property==p){
            if let Some(key)=self.tracks[i].keys.iter().position(|k|k.time.compare(time).is_eq()){
                self.tracks[i].keys.remove(key);
                if self.tracks[i].keys.is_empty(){self.tracks.remove(i);*self.operator.scalar_mut(p).unwrap()=value;}
                return Ok(());
            }
        }
        self.edit_scalar(p,time,value,true)
    }
}

fn invalid(message: impl Into<String>) -> crate::Error {
    error("INVALID_SHAPE_CONTENTS", "shapeModifiers", &message.into())
}

fn validate_stack(stack: &[Modifier]) -> Result<()> {
    if stack.len() > MAX_MODIFIERS {
        return Err(invalid("Use at most 16 geometry modifiers per Shape item"));
    }
    let mut ids = BTreeSet::new();
    for modifier in stack {
        if modifier.id.is_empty()
            || modifier.id.len() > 128
            || !modifier
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || !ids.insert(&modifier.id)
            || !modifier.operator.valid() || modifier.tracks.len()>7
        {
            return Err(invalid("Invalid or duplicate geometry modifier"));
        }
        let mut properties=BTreeSet::new();
        for track in &modifier.tracks {
            if !properties.insert(&track.property)||modifier.operator.scalar(&track.property).is_none()||track.keys.is_empty()||track.keys.len()>256
                || !matches!(track.interpolation.as_str(),"linear"|"hold"|"smooth"){
                return Err(invalid("Invalid geometry animation track"));
            }
            let mut previous:Option<Time>=None;
            for key in &track.keys {
                if Time::new(key.time.num,key.time.den)?!=key.time||key.time.num<0||key.time.seconds()>86400.
                    || previous.is_some_and(|t|!t.compare(key.time).is_lt())||key.tangents.is_some(){
                    return Err(invalid("Invalid geometry key time or interpolation"));
                }
                let mut probe=modifier.operator;
                *probe.scalar_mut(&track.property).unwrap()=key.value.as_f64().ok_or_else(||invalid("Geometry key must be scalar"))?;
                if !probe.valid(){return Err(invalid("Geometry key exceeds property bounds"));}
                previous=Some(key.time);
            }
        }
    }
    Ok(())
}

/// The source contour is preserved exactly; only enabled operators evaluate.
/// Empty trim is represented explicitly, not by a fallback solid or zero-size
/// fabricated contour. Geometry operator order is top-to-bottom.
pub fn evaluated_path(geometry: &PathGeometryV1) -> Result<Option<Path>> {
    evaluated_path_at(geometry,Time{num:0,den:1})
}
pub fn evaluated_path_at(geometry: &PathGeometryV1,time:Time) -> Result<Option<Path>> {
    evaluated_path_with_stack(geometry,&geometry.geometry_modifiers,time)
}
pub fn evaluated_path_with_stack(geometry:&PathGeometryV1,stack:&[Modifier],time:Time)->Result<Option<Path>>{
    validate_stack(stack)?;
    let mut path = geometry
        .as_path()
        .map_err(|failure| invalid(failure.to_string()))?;
    for modifier in stack.iter().filter(|m| m.enabled)
    {
        let operator=modifier.evaluated(time)?;
        if operator.identity(){continue;}
        match operator {
            Operator::Transform {
                anchor,
                offset,
                scale,
                rotation,
            } => {
                let (s, c) = rotation.to_radians().sin_cos();
                let transform = |p: Point| {
                    let x = (p[0] - anchor[0]) * scale[0];
                    let y = (p[1] - anchor[1]) * scale[1];
                    [
                        anchor[0] + offset[0] + c * x - s * y,
                        anchor[1] + offset[1] + s * x + c * y,
                    ]
                };
                for cubic in &mut path.cubics {
                    *cubic = Cubic {
                        p0: transform(cubic.p0),
                        p1: transform(cubic.p1),
                        p2: transform(cubic.p2),
                        p3: transform(cubic.p3),
                    };
                }
            }
            Operator::Trim { start, end, offset } => {
                // Identity is bit-for-bit stable, including on open paths.
                if start == 0. && end == 100. && offset == 0. {
                    continue;
                }
                if start == end {
                    return Ok(None);
                }
                let measured = ArcLengthTable::measure(&path, 0.1)
                    .map_err(|failure| invalid(failure.to_string()))?;
                let Some(trimmed) = measured
                    .trim(
                        &path,
                        Trim {
                            start_percent: start,
                            end_percent: end,
                            offset_degrees: offset,
                        },
                    )
                    .map_err(|failure| invalid(failure.to_string()))?
                else {
                    return Ok(None);
                };
                path = Path {
                    cubics: trimmed.cubics,
                    closed: trimmed.closed,
                };
            }
        }
        if path.cubics.len() > MAX_CUBICS
            || path.cubics.iter().any(|c| {
                [c.p0, c.p1, c.p2, c.p3]
                    .iter()
                    .flatten()
                    .any(|v| !(-MAX_POINT..=MAX_POINT).contains(v))
            })
        {
            return Err(invalid("Evaluated shape exceeds geometry bounds"));
        }
    }
    Ok(Some(path))
}

fn geometry_from_path(path: Path) -> PathGeometryV1 {
    let last = path.cubics.last().expect("evaluated path has a segment");
    let mut points = Vec::with_capacity((path.cubics.len() + usize::from(!path.closed)) * 3);
    for (index, c) in path.cubics.iter().enumerate() {
        let incoming = if index > 0 {
            path.cubics[index - 1].p2
        } else if path.closed {
            last.p2
        } else {
            c.p0
        };
        points.extend([c.p0, incoming, c.p1]);
    }
    if !path.closed {
        points.extend([last.p3, last.p2, last.p3]);
    }
    PathGeometryV1 {
        version: 1,
        closed: path.closed,
        points,
        geometry_modifiers: vec![],
    }
}

/// Reuse the authored geometry when no operators are active. Otherwise produce
/// a transient open/closed contour that the same native vector coverage path
/// uses for normal paths, masks, strokes and compositing.
pub fn evaluated_geometry(geometry: &PathGeometryV1) -> Result<Option<Cow<'_, PathGeometryV1>>> {
    evaluated_geometry_at(geometry,Time{num:0,den:1})
}
pub fn evaluated_geometry_at(geometry: &PathGeometryV1,time:Time) -> Result<Option<Cow<'_, PathGeometryV1>>> {
    evaluated_geometry_with_stack(geometry,&geometry.geometry_modifiers,time)
}
fn evaluated_geometry_with_stack<'a>(geometry:&'a PathGeometryV1,stack:&[Modifier],time:Time)->Result<Option<Cow<'a,PathGeometryV1>>>{
    if stack.iter().all(|m| !m.enabled || (m.tracks.is_empty() && m.operator.identity())) {
        return Ok(Some(Cow::Borrowed(geometry)));
    }
    Ok(evaluated_path_with_stack(geometry,stack,time)?.map(|path| Cow::Owned(geometry_from_path(path))))
}
pub fn effective_modifiers<'a>(geometry:&'a PathGeometryV1,layer:&'a Layer)->&'a [Modifier]{
    layer.path_style.as_ref().and_then(|s|s.instance_geometry_modifiers.as_deref()).unwrap_or(&geometry.geometry_modifiers)
}
/// Map the full authored control contour into the same final geometry
/// coordinate space as the evaluated Shape. Trim removes portions of a
/// centerline; it is not a coordinate transform. Keep all source controls
/// editable, including hidden portions, and compose only enabled affine
/// operators in their actual order at the requested render time.
pub fn source_edit_affine(geometry:&PathGeometryV1,layer:&Layer,time:Time)->Result<crate::parenting::Matrix>{
    use crate::parenting::{IDENTITY,multiply,inverse};
    let stack=effective_modifiers(geometry,layer);
    validate_stack(stack)?;
    let mut matrix=IDENTITY;
    for modifier in stack.iter().filter(|m|m.enabled){
        if let Operator::Transform{anchor,offset,scale,rotation}=modifier.evaluated(time)? {
            if offset==[0.;2] && scale==[1.;2] && rotation==0.{continue;}
            let (s,c)=rotation.to_radians().sin_cos();
            let (a,b,d,e)=(c*scale[0],s*scale[0],-s*scale[1],c*scale[1]);
            let op=[a,b,d,e,anchor[0]+offset[0]-a*anchor[0]-d*anchor[1],
                anchor[1]+offset[1]-b*anchor[0]-e*anchor[1]];
            matrix=multiply(op,matrix);
        }
    }
    if !matrix.iter().all(|v|v.is_finite()) || inverse(matrix).is_err(){
        return Err(invalid("Shape edit transform is not invertible"));
    }
    Ok(matrix)
}
pub fn instance_path_at(geometry:&PathGeometryV1,layer:&Layer,time:Time)->Result<Option<Path>>{
    evaluated_path_with_stack(geometry,effective_modifiers(geometry,layer),time)
}
pub fn instance_geometry_at<'a>(geometry:&'a PathGeometryV1,layer:&Layer,time:Time)->Result<Option<Cow<'a,PathGeometryV1>>>{
    evaluated_geometry_with_stack(geometry,effective_modifiers(geometry,layer),time)
}
pub fn validate_instance_stack(geometry:&PathGeometryV1,stack:&[Modifier])->Result<()>{
    evaluated_path_with_stack(geometry,stack,Time{num:0,den:1})?;Ok(())
}
/// A dedicated Shape is an independent editable layer. Preserve legacy
/// source references until an actual layer edit, then fork if another layer
/// or an explicit workflow Object still depends on that source. New ordinary
/// timeline instances/duplicates request an unconditional copy.
pub fn isolate_layer_source(doc:&mut Document, layer_id:&str, force:bool)->Result<Option<String>> {
    let layer=doc.composition().layers.iter().find(|l|l.id==layer_id)
        .ok_or_else(||invalid("Shape layer missing"))?;
    let Some(source)=layer.source.as_deref() else{return Ok(None)};
    let Some(asset)=doc.assets.iter().find(|a|a.id==source&&a.kind=="shape"&&a.path_geometry.is_some()) else{return Ok(None)};
    let refs=doc.compositions.iter().flat_map(|c| &c.layers).filter(|l|l.source.as_deref()==Some(source)).count();
    let graph=crate::workflows::read(doc).map_err(|message|invalid(message))?.workflows.iter().flat_map(|w|&w.nodes)
        .any(|n|n.item.as_deref()==Some(source));
    if !force&&refs<=1&&!graph {return Ok(Some(source.to_owned()));}
    if doc.assets.len()>=crate::document::MAX_PROJECT_ITEMS || doc.assets.iter().filter(|a|a.kind!="mesh").count()>=crate::document::MAX_NON_MESH_ITEMS {
        return Err(invalid("Independent Shape requires one project item; the 256-item project limit is reached"));
    }
    let mut fork=asset.clone();
    fork.id=crate::editor::unique_layer_id(doc);
    fork.name=layer.name.chars().take(256).collect();
    if let Some(stack)=layer.path_style.as_ref().and_then(|style|style.instance_geometry_modifiers.as_ref()) {
        fork.path_geometry.as_mut().unwrap().geometry_modifiers=stack.clone();
    }
    let id=fork.id.clone();
    doc.assets.push(fork);
    doc.composition_mut().layers.iter_mut().find(|l|l.id==layer_id).unwrap().source=Some(id.clone());
    Ok(Some(id))
}
pub fn layer_fill(doc:&Document,layer_id:&str,color:[f64;4])->Result<Document>{
    let existing=doc.composition().layers.iter().find(|l|l.id==layer_id)
        .and_then(|l|l.source.as_ref()).and_then(|id|doc.assets.iter().find(|a|&a.id==id&&a.kind=="shape"))
        .ok_or_else(||invalid("Choose a dedicated Shape layer"))?;
    if existing.color_linear==color{return Ok(doc.clone());}
    let mut d=doc.clone();
    let id=isolate_layer_source(&mut d,layer_id,false)?.ok_or_else(||invalid("Choose a dedicated Shape layer"))?;
    let item=d.assets.iter_mut().find(|a|a.id==id).unwrap();
    item.color_linear=color;
    d.composition_mut().layers.iter_mut().find(|l|l.id==layer_id).unwrap().color_linear=color;
    d.validate()?;Ok(d)
}
/// Ordinary layer-level Contents edits never rejoin a source. The older
/// explicit shared-source API is retained for reopening legacy documents.
pub fn set_layer_stack(doc:&mut Document,layer_id:&str,stack:Vec<Modifier>)->Result<()>{
    isolate_layer_source(doc,layer_id,false)?;
    set_instance_stack(doc,layer_id,Some(stack))
}

/// Author only the layer's override; the source cubic data and shared stack
/// are untouched. None explicitly restores source modifiers.
pub fn set_instance_stack(doc:&mut Document,layer_id:&str,stack:Option<Vec<Modifier>>)->Result<()>{
    let layer=doc.composition_mut().layers.iter_mut().find(|l|l.id==layer_id).ok_or_else(||invalid("Shape layer missing"))?;
    let style=layer.path_style.as_mut().ok_or_else(||invalid("Shape path style missing"))?;
    let animated=stack.as_ref().is_some_and(|s|s.iter().any(|m|!m.tracks.is_empty()));
    let local=stack.is_some();style.instance_geometry_modifiers=stack;
    if local{crate::editor::feature(doc,INSTANCE_FEATURE);}
    if animated{crate::editor::feature(doc,ANIMATION_FEATURE);}
    Ok(())
}

/// Tight cubic bounds (not the control hull) using the same native
/// TinySkia path construction as the renderer.
pub fn evaluated_bounds(geometry:&PathGeometryV1,margin:f64)->Result<Option<(Point,Point)>>{
    evaluated_bounds_at(geometry,margin,Time{num:0,den:1})
}
pub fn evaluated_bounds_at(geometry:&PathGeometryV1,margin:f64,time:Time)->Result<Option<(Point,Point)>>{
    let Some(path)=evaluated_path_at(geometry,time)? else {return Ok(None)};
    Ok(crate::vector_coverage::stroke_path_from_cubics(&path.cubics,path.closed)
        .and_then(|path|path.compute_tight_bounds()).map(|r|([r.left() as f64-margin,r.top() as f64-margin],[r.right() as f64+margin,r.bottom() as f64+margin])))
}

/// Actual evaluated fill and stroke outline in source coordinates, including
/// existing per-layer stroke trim and actual cap/join expansion. Taper can
/// reduce the outline; conservative full-width bounds remain for taper.
pub fn visual_bounds(geometry:&PathGeometryV1,style:&PathStyleV1,time:Time)->Result<Option<(Point,Point)>>{
    use resvg::tiny_skia::{Stroke,LineCap,LineJoin};
    let stack=style.instance_geometry_modifiers.as_deref().unwrap_or(&geometry.geometry_modifiers);
    let Some(path)=evaluated_path_with_stack(geometry,stack,time)? else{return Ok(None)};
    let mut bounds:Option<(Point,Point)>=None;
    let mut add=|r:resvg::tiny_skia::Rect|{
        let min=[r.left() as f64,r.top() as f64];let max=[r.right() as f64,r.bottom() as f64];
        bounds=Some(match bounds{Some((a,b))=>([a[0].min(min[0]),a[1].min(min[1])],[b[0].max(max[0]),b[1].max(max[1])]),None=>(min,max)});
    };
    if style.fill_enabled {
        if let Some(r)=crate::vector_coverage::stroke_path_from_cubics(&path.cubics,true).and_then(|p|p.compute_tight_bounds()){add(r);}
    }
    if style.stroke.enabled&&style.stroke.width>0. {
        let table=ArcLengthTable::measure(&path,0.1).map_err(|e|invalid(e.to_string()))?;
        if let Some(trimmed)=table.trim(&path,Trim{start_percent:style.trim_start,end_percent:style.trim_end,offset_degrees:style.trim_offset}).map_err(|e|invalid(e.to_string()))?{
            if let Some(p)=crate::vector_coverage::stroke_path_from_cubics(&trimmed.cubics,trimmed.closed) {
                let st=Stroke{width:style.stroke.width as f32,miter_limit:style.stroke.miter_limit as f32,
                    line_cap:match style.stroke.cap.as_str(){"round"=>LineCap::Round,"square"=>LineCap::Square,_=>LineCap::Butt},
                    line_join:match style.stroke.join.as_str(){"round"=>LineJoin::Round,"bevel"=>LineJoin::Bevel,_=>LineJoin::Miter},..Default::default()};
                if let Some(r)=p.stroke(&st,1.).and_then(|p|p.compute_tight_bounds()){add(r);}
            }
        }
    }
    Ok(bounds)
}
/// Legacy layers retain their original material rectangle. Dedicated Shape
/// items expose the exact evaluated paint extent, or None for empty paint.
pub fn layer_bounds(doc:&Document,layer:&Layer,time:Time)->Result<Option<(Point,Point)>>{
    if crate::text_animation::dynamic(layer) {
        let (origin,size)=crate::text_animation::layout_at(doc,layer,time)?;
        return Ok(Some((origin,[origin[0]+size[0],origin[1]+size[1]])));
    }
    if let Some(g)=layer.source.as_deref().and_then(|id|doc.assets.iter().find(|a|a.id==id&&a.kind=="shape")).and_then(|a|a.path_geometry.as_ref()){
        let style=crate::evaluate::path_style(layer,time)?.ok_or_else(||invalid("Shape style missing"))?;
        visual_bounds(g,&style,layer.render_time.unwrap_or(time))
    }else{Ok(Some(([0.,0.],crate::evaluate::material(doc,layer).0)))}
}
/// A fill implicitly closes an open Shape contour with a straight chord.
/// Stroke evaluation still uses the open contour; no added closing stroke.
pub fn fill_geometry(geometry: &PathGeometryV1) -> Cow<'_, PathGeometryV1> {
    if geometry.closed {
        return Cow::Borrowed(geometry);
    }
    let mut closed = geometry.clone();
    closed.closed = true;
    // The unused first incoming and last outgoing handles of an open
    // authored path must not turn this closing segment into a curved one.
    closed.points[1] = closed.points[0];
    let last = closed.points.len() - 1;
    closed.points[last] = closed.points[last - 2];
    Cow::Owned(closed)
}

/// Validate the complete static evaluation before accepting a creative edit.
pub fn validate_geometry(geometry: &PathGeometryV1) -> Result<()> {
    if !geometry.geometry_modifiers.is_empty() {
        evaluated_path(geometry)?;
    }
    Ok(())
}

/// The point editor normalizes its authored source coordinates after editing.
/// Translate geometry anchors by the same origin shift so the operator remains
/// attached to its intended point in source space. Offsets/scales/trim stay
/// the same; these describe relative operations, not stored anchor positions.
pub fn rebase_operators(modifiers: &mut [Modifier], offset: Point) {
    for modifier in modifiers {
        if let Operator::Transform { anchor, .. } = &mut modifier.operator {
            anchor[0] += offset[0];
            anchor[1] += offset[1];
            for track in &mut modifier.tracks{
                let axis=match track.property.as_str(){"anchor.x"=>0,"anchor.y"=>1,_=>continue};
                for key in &mut track.keys{if let Some(v)=key.value.as_f64(){key.value=serde_json::json!(v+offset[axis]);}}
            }
        }
    }
}

fn unique_modifier_id(geometry: &PathGeometryV1) -> String {
    loop {
        let id = format!("geometry-{}", uuid::Uuid::new_v4().simple());
        if geometry.geometry_modifiers.iter().all(|m| m.id != id) {
            return id;
        }
    }
}

pub fn append_modifier(geometry: &mut PathGeometryV1, operator: Operator) {
    let id = unique_modifier_id(geometry);
    geometry.geometry_modifiers.push(Modifier {
        id,
        enabled: true,
        operator,
        tracks:vec![],
    });
}

/// Native item creation. A dedicated, version-gated Shape item is the
/// authoritative source; ordinary layer placement still uses the same
/// project-item instance mechanism as other editable assets.
pub fn create_item_layer(doc: &Document, ellipse: bool) -> Result<(Document, String, String)> {
    let size = [
        (doc.composition().width as f64 * 0.35).clamp(1., 800.),
        (doc.composition().height as f64 * 0.35).clamp(1., 800.),
    ];
    let origin = [
        (doc.composition().width as f64 - size[0]) * 0.5,
        (doc.composition().height as f64 - size[1]) * 0.5,
    ];
    create_item_layer_at(doc, ellipse, origin, size)
}

/// Draw an actual Shape source at authored composition coordinates.
pub fn create_item_layer_at(
    doc: &Document,
    ellipse: bool,
    origin: Point,
    size: Point,
) -> Result<(Document, String, String)> {
    if origin.iter().any(|v| !(-MAX_POINT..=MAX_POINT).contains(v))
        || size.iter().any(|v| !(1. ..=MAX_POINT).contains(v))
    {
        return Err(invalid("Invalid Shape creation bounds"));
    }
    let mut next = doc.clone();
    let source_id = crate::editor::unique_layer_id(&next);
    let label = if ellipse {
        "Ellipse Shape"
    } else {
        "Rectangle Shape"
    };
    let name = format!(
        "{label} {}",
        (1usize..)
            .find(|i| !next.assets.iter().any(|a| a.name == format!("{label} {i}")))
            .expect("bounded asset collection")
    );
    next.assets.push(ProjectItem {
        path_geometry: Some(crate::creative::geometric_primitive_path(ellipse, size)),
        primitive: None,
        shape: None,
        path: None,
        duration: None,
        id: source_id.clone(),
        name,
        kind: "shape".into(),
        size,
        color_linear: [0.5, 0.2, 0.9, 1.],
    });
    for feature in [
        FEATURE,
        "project-items.v1",
        "path-strokes.v1",
        "transform-2d.v1",
    ] {
        crate::editor::feature(&mut next, feature);
    }
    let (layer_id, crate::session::Command::ReplaceDocument { mut document }) =
        crate::editor::centered_instance(&next, &source_id)?
    else {
        unreachable!("project item instantiation returns a document edit");
    };
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .expect("created shape layer");
    layer.position = [
        origin[0] + layer.transform.anchor[0],
        origin[1] + layer.transform.anchor[1],
    ];
    document.validate()?;
    Ok((document, source_id, layer_id))
}

/// Explicit promotion, not a migration of all old projects. Fork a shared
/// legacy item so its unrelated legacy users keep their original identity.
pub fn promote_layer(doc: &Document, layer_id: &str) -> Result<Document> {
    let mut next = doc.clone();
    let layer = next
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .ok_or_else(|| invalid("Choose a native path layer"))?;
    if layer.scene_3d {
        return Err(invalid("Shape Contents currently supports 2D layers"));
    }
    let source_id = layer
        .source
        .clone()
        .ok_or_else(|| invalid("Choose a path source"))?;
    let index = next
        .assets
        .iter()
        .position(|a| a.id == source_id && a.path_geometry.is_some())
        .ok_or_else(|| invalid("Choose a path source"))?;
    if next.assets[index].kind == "shape" {
        return Ok(next);
    }
    // Other references (including workflow source nodes) still point to their
    // original legacy asset. Always fork when promoting to keep those bindings
    // and any other authored uses unchanged.
    let mut asset = next.assets[index].clone();
    asset.id = crate::editor::unique_layer_id(&next);
    asset.kind = "shape".into();
    asset.name = format!("{} Shape", asset.name);
    let new_id = asset.id.clone();
    next.assets.push(asset);
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    layer.source = Some(new_id);
    crate::editor::feature(&mut next, FEATURE);
    next.validate()?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l_path() -> PathGeometryV1 {
        PathGeometryV1 {
            version: 1,
            closed: false,
            points: [[0., 0.], [100., 0.], [100., 100.]]
                .into_iter()
                .flat_map(|p| [p; 3])
                .collect(),
            geometry_modifiers: vec![],
        }
    }

    fn scale_x() -> Operator {
        Operator::Transform {
            scale: [2., 1.],
            anchor: [0., 0.],
            offset: [0., 0.],
            rotation: 0.,
        }
    }

    #[test]
    fn animated_modifier_source_keys_order_retime_bounds_and_legacy() {
        let mut g=l_path();let original=g.points.clone();append_modifier(&mut g,scale_x());append_modifier(&mut g,Operator::trim());
        let t0=Time::new(0,1).unwrap();let t1=Time::new(1,1).unwrap();let mid=Time::new(1,2).unwrap();
        g.geometry_modifiers[1].edit_scalar("end",t0,25.,true).unwrap();
        g.geometry_modifiers[1].edit_scalar("end",t1,75.,true).unwrap();
        assert_eq!(g.geometry_modifiers[1].scalar_at("end",mid).unwrap(),50.);
        let endpoint=evaluated_path_at(&g,mid).unwrap().unwrap().cubics.last().unwrap().p3;
        assert!((endpoint[0]-150.).abs()<0.15&&endpoint[1].abs()<1e-6);
        g.geometry_modifiers.swap(0,1);
        let endpoint=evaluated_path_at(&g,mid).unwrap().unwrap().cubics.last().unwrap().p3;
        assert!((endpoint[0]-200.).abs()<0.15&&endpoint[1].abs()<1e-6);
        g.geometry_modifiers[0].move_key("end",t1,Time::new(2,1).unwrap()).unwrap();
        assert_eq!(g.geometry_modifiers[0].scalar_at("end",t1).unwrap(),50.);
        assert!(g.geometry_modifiers[0].move_key("end",t0,Time::new(2,1).unwrap()).is_err());
        let style=PathStyleV1::new_path_default(false);
        let (min,max)=visual_bounds(&g,&style,mid).unwrap().unwrap();
        assert!(max[0]-min[0]>100.&&max[1]-min[1]<=2.01,"{min:?} {max:?}");
        assert_eq!(g.points,original);
        assert_eq!(serde_json::from_value::<PathGeometryV1>(serde_json::to_value(&g).unwrap()).unwrap(),g);
        let static_json=serde_json::to_string(&l_path()).unwrap();
        assert!(!static_json.contains("tracks"));
    }

    fn instance_fixture()->(Document,String,String,String){
        let mut doc=crate::editor::blank();{let c=doc.composition_mut();c.width=160;c.height=100;c.layers.clear();c.layer_order.clear();}
        let (mut doc,source,a)=create_item_layer_at(&doc,false,[20.,20.],[100.,60.]).unwrap();
        let mut g=PathGeometryV1{version:1,closed:false,points:[[10.,12.],[80.,12.]].into_iter().flat_map(|p|[p;3]).collect(),geometry_modifiers:vec![]};
        append_modifier(&mut g,Operator::trim());
        doc.assets.iter_mut().find(|asset|asset.id==source).unwrap().path_geometry=Some(g);
        doc.composition_mut().layers.iter_mut().find(|l|l.id==a).unwrap().path_style=Some(PathStyleV1::new_path_default(false));
        let first=doc.composition().layers.iter().find(|l|l.id==a).unwrap().clone();
        let (b,crate::session::Command::ReplaceDocument{document:mut doc})=crate::editor::centered_instance(&doc,&source).unwrap() else{panic!()};
        let other=doc.composition_mut().layers.iter_mut().find(|l|l.id==b).unwrap();
        other.path_style=first.path_style.clone();other.transform=first.transform.clone();
        other.position=[first.position[0],first.position[1]+30.];doc.validate().unwrap();
        (doc,source,a,b)
    }
    #[test]
    fn independent_shape_duplicate_and_project_insert_keep_graph_source_stable_and_refuse_cap() {
        let (mut doc,source,a,b)=instance_fixture();
        let mut graph=crate::workflows::new_workflow("shape-reference","Explicit Shape asset");
        let mut object=crate::workflows::new_node(&graph,"object");
        crate::workflows::bind(&doc,&mut object,&source).unwrap();graph.nodes.push(object);
        crate::workflows::store(&mut doc,&crate::workflows::Book{version:1,workflows:vec![graph]}).unwrap();
        let before=doc.clone();
        let filled=layer_fill(&doc,&a,[0.8,0.1,0.2,1.]).unwrap();
        let source_of=|d:&Document,id:&str|d.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
        let independent=source_of(&filled,&a);assert_ne!(independent,source);
        assert_eq!(source_of(&filled,&b),source);
        assert_eq!(filled.assets.iter().find(|a|a.id==source),doc.assets.iter().find(|a|a.id==source));
        assert_eq!(crate::workflows::read(&filled).unwrap(),crate::workflows::read(&doc).unwrap());
        assert_eq!(filled.assets.iter().find(|a|a.id==independent).unwrap().color_linear,[0.8,0.1,0.2,1.]);
        assert_eq!(layer_fill(&filled,&a,[0.8,0.1,0.2,1.]).unwrap(),filled,"no-op fill must not fork");
        let mut filled=filled;
        let mut stack=filled.assets.iter().find(|a|a.id==independent).unwrap().path_geometry.as_ref().unwrap().geometry_modifiers.clone();
        stack[0].edit_scalar("end",Time::new(1,2).unwrap(),30.,true).unwrap();
        set_layer_stack(&mut filled,&a,stack.clone()).unwrap();
        let (copy,commands)=crate::editor::duplicate(&filled,&a).unwrap();
        let mut session=crate::session::Session::new(filled.clone()).unwrap();session.apply(session.revision(),&commands).unwrap();
        let duplicated=session.snapshot().document;
        let copied=source_of(&duplicated,&copy);assert_ne!(copied,independent);
        let copy_geometry=duplicated.assets.iter().find(|a|a.id==copied).unwrap().path_geometry.as_ref().unwrap();
        assert_eq!(copy_geometry.geometry_modifiers,stack);
        assert_eq!(duplicated.assets.iter().find(|a|a.id==copied).unwrap().color_linear,[0.8,0.1,0.2,1.]);
        session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,filled);
        session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,duplicated);
        assert_eq!(Document::parse(&duplicated.serialize().unwrap()).unwrap(),duplicated);
        let (new,crate::session::Command::ReplaceDocument{document:inserted})=crate::editor::independent_instance_at_source_range(&doc,&source,0,None).unwrap()else{panic!()};
        assert_ne!(source_of(&inserted,&new),source);
        // Explicit low-level graph instantiation still references the item ID.
        assert_eq!(source_of(&doc,&b),source);
        let template=doc.assets.iter().find(|a|a.id==source).unwrap().clone();
        while doc.assets.len()<256 {let mut item=template.clone();item.id=crate::editor::unique_layer_id(&doc);doc.assets.push(item);}
        let cap=doc.clone();
        assert!(crate::editor::duplicate(&doc,&a).is_err());
        assert!(crate::editor::independent_instance_at_source_range(&doc,&source,0,None).is_err());
        assert!(layer_fill(&doc,&a,[0.1,0.2,0.8,1.]).is_err());assert_eq!(doc,cap);
        assert_ne!(before,cap);
    }

    #[test]
    #[ignore="native GPU: isolated layer fill/path and old source rendering"]
    fn native_independent_shape_layer_fill_and_path_edits_leave_sibling_pixels_exact() {
        let mut d=crate::editor::blank();
        {let c=d.composition_mut();c.width=160;c.height=120;c.layers.clear();c.layer_order.clear();}
        let (mut d,source,a)=create_item_layer_at(&d,false,[20.,12.],[45.,28.]).unwrap();
        let (b,crate::session::Command::ReplaceDocument{document})=crate::editor::centered_instance(&d,&source).unwrap()else{panic!()};d=document;
        let original=d.composition().layers.iter().find(|l|l.id==a).unwrap().clone();
        let second=d.composition_mut().layers.iter_mut().find(|l|l.id==b).unwrap();
        second.position=[original.position[0],original.position[1]+60.];second.transform=original.transform;
        let t=Time::new(0,1).unwrap();
        let gpu=|d:&Document|crate::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
        let first=gpu(&d);
        let mut edited=layer_fill(&d,&a,[0.9,0.05,0.1,1.]).unwrap();
        let independent=edited.composition().layers.iter().find(|l|l.id==a).unwrap().source.clone().unwrap();
        edited.assets.iter_mut().find(|a|a.id==independent).unwrap().path_geometry.as_mut().unwrap().points[0][0]+=10.;
        edited.validate().unwrap();
        let after=gpu(&edited);let split=60*first.width as usize;
        assert_ne!(first.pixels[..split],after.pixels[..split]);assert_eq!(first.pixels[split..],after.pixels[split..]);
        assert_eq!(gpu(&Document::parse(&edited.serialize().unwrap()).unwrap()).pixels,after.pixels);
        let mut session=crate::session::Session::new(d.clone()).unwrap();session.apply(session.revision(),&[crate::session::Command::ReplaceDocument{document:edited}]).unwrap();
        session.undo(session.revision()).unwrap();assert_eq!(gpu(&session.snapshot().document).pixels,first.pixels);
    }

    #[test]
    fn layer_instance_modifiers_preserve_shared_source_and_legacy_key_clock(){
        let (mut doc,source,a,b)=instance_fixture();let t0=Time::new(0,1).unwrap();let t1=Time::new(1,1).unwrap();let mid=Time::new(1,2).unwrap();
        let g=doc.assets.iter_mut().find(|x|x.id==source).unwrap().path_geometry.as_mut().unwrap();
        g.geometry_modifiers[0].edit_scalar("end",t0,20.,true).unwrap();
        g.geometry_modifiers[0].edit_scalar("end",t1,80.,true).unwrap();
        crate::editor::feature(&mut doc,ANIMATION_FEATURE);doc.validate().unwrap();
        let old=Document::parse(&doc.serialize().unwrap()).unwrap();assert_eq!(old,doc);
        let bounds=|d:&Document,id:&str|layer_bounds(d,d.composition().layers.iter().find(|l|l.id==id).unwrap(),mid).unwrap();
        assert_eq!(bounds(&doc,&a),bounds(&doc,&b),"existing shared source keys retain behavior");
        let mut local=doc.assets.iter().find(|x|x.id==source).unwrap().path_geometry.as_ref().unwrap().geometry_modifiers.clone();
        local[0].edit_scalar("end",t0,0.,true).unwrap();local[0].edit_scalar("end",t1,100.,true).unwrap();
        // Use a genuinely different local midpoint.
        local[0].edit_scalar("end",mid,25.,true).unwrap();set_instance_stack(&mut doc,&a,Some(local)).unwrap();doc.validate().unwrap();
        assert_eq!(doc.assets,old.assets);assert_ne!(bounds(&doc,&a),bounds(&doc,&b));assert_eq!(bounds(&doc,&b),bounds(&old,&b));
        assert_eq!(Document::parse(&doc.serialize().unwrap()).unwrap(),doc);
        let mut session=crate::session::Session::new(old.clone()).unwrap();
        session.apply(session.revision(),&[crate::session::Command::ReplaceDocument{document:doc.clone()}]).unwrap();
        session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,old);
        session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,doc);
        set_instance_stack(&mut doc,&a,None).unwrap();assert_eq!(bounds(&doc,&a),bounds(&doc,&b),"explicit shared mode restored");
    }

    #[test]
    #[ignore="native GPU: independent per-instance modifier animation"]
    fn native_shared_shape_two_instances_independent_trim_and_source_restore(){
        let (mut doc,source,a,b)=instance_fixture();let t0=Time::new(0,1).unwrap();let mid=Time::new(1,2).unwrap();let t1=Time::new(1,1).unwrap();
        let base=doc.assets.iter().find(|x|x.id==source).unwrap().path_geometry.as_ref().unwrap().clone();
        let mut local=base.geometry_modifiers.clone();
        local[0].edit_scalar("end",t0,0.,true).unwrap();local[0].edit_scalar("end",t1,100.,true).unwrap();
        set_instance_stack(&mut doc,&a,Some(local)).unwrap();doc.validate().unwrap();
        assert_eq!(doc.assets.iter().find(|x|x.id==source).unwrap().path_geometry.as_ref().unwrap(),&base);
        let sample=|d:&Document,t:Time|{
            let image=crate::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
            let mut counts=[0usize;2];for (i,p) in image.pixels.iter().enumerate(){if p[3]>0.05{counts[usize::from(i/image.width as usize>=50)]+=1;}}counts
        };
        let first=sample(&doc,t0);let half=sample(&doc,mid);let end=sample(&doc,t1);
        assert_eq!(first[0],0);assert!(first[1]>0);
        assert!(half[0]>0&&half[0]<half[1]);assert_eq!(half[1],first[1]);assert_eq!(end[0],end[1]);
        set_instance_stack(&mut doc,&a,None).unwrap();assert_eq!(sample(&doc,t0),end);
        let g=doc.assets.iter_mut().find(|x|x.id==source).unwrap().path_geometry.as_mut().unwrap();
        g.geometry_modifiers[0].edit_scalar("end",t0,25.,true).unwrap();
        g.geometry_modifiers[0].edit_scalar("end",t1,75.,true).unwrap();crate::editor::feature(&mut doc,ANIMATION_FEATURE);doc.validate().unwrap();
        let shared=sample(&doc,mid);assert_eq!(shared[0],shared[1]);assert!(shared[0]<end[0]);
        assert!(doc.composition().layers.iter().find(|l|l.id==b).unwrap().path_style.as_ref().unwrap().instance_geometry_modifiers.is_none());
    }

    #[test]
    #[ignore="native actual GPU and CPU animated Shape fixture"]
    fn native_animated_shape_trim_render_and_visual_bounds_match() {
        let mut doc=crate::editor::blank();{let c=doc.composition_mut();c.width=160;c.height=100;c.layers.clear();c.layer_order.clear();}
        let (mut doc,source,layer)=create_item_layer_at(&doc,false,[20.,20.],[100.,60.]).unwrap();
        let asset=doc.assets.iter_mut().find(|a|a.id==source).unwrap();
        let mut g=PathGeometryV1{version:1,closed:false,points:[[10.,12.],[80.,12.]].into_iter().flat_map(|p|[p;3]).collect(),geometry_modifiers:vec![]};
        append_modifier(&mut g,Operator::trim());append_modifier(&mut g,Operator::transform([0.,0.]));
        let t0=Time::new(0,1).unwrap();let t1=Time::new(1,1).unwrap();
        g.geometry_modifiers[0].edit_scalar("end",t0,0.,true).unwrap();g.geometry_modifiers[0].edit_scalar("end",t1,100.,true).unwrap();
        g.geometry_modifiers[1].edit_scalar("offset.x",t0,0.,true).unwrap();g.geometry_modifiers[1].edit_scalar("offset.x",t1,10.,true).unwrap();
        asset.path_geometry=Some(g.clone());let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();
        l.path_style=Some(PathStyleV1::new_path_default(false));
        crate::editor::feature(&mut doc,ANIMATION_FEATURE);doc.validate().unwrap();
        let l=doc.composition().layers.iter().find(|l|l.id==layer).unwrap();
        let mut previous=0;
        for (n,time) in [t0,Time::new(1,2).unwrap(),t1].into_iter().enumerate(){
            let image=crate::render::at_time_gpu_cancelable(&doc,time,&||false).unwrap().readback_image().unwrap();
            let visible:Vec<_>=image.pixels.iter().enumerate().filter(|(_,p)|p[3]>0.05).map(|(i,_)|(i as u32%image.width,i as u32/image.width)).collect();
            if n==0{assert!(visible.is_empty());assert!(layer_bounds(&doc,l,time).unwrap().is_none());continue;}
            assert!(visible.len()>previous);previous=visible.len();
            let (min,max)=layer_bounds(&doc,l,time).unwrap().unwrap();
            assert!(max[1]-min[1]<2.1&&max[0]-min[0]>35.);
            let world=crate::parenting::world(&doc,l,time).unwrap();
            let world_min=crate::parenting::point(world,min);let world_max=crate::parenting::point(world,max);
            for (x,y) in visible {assert!((x as f64)>=world_min[0]-1.&&(x as f64)<=world_max[0]+1.&&(y as f64)>=world_min[1]-1.&&(y as f64)<=world_max[1]+1.);}
        }
        assert_eq!(doc.assets.iter().find(|a|a.id==source).unwrap().path_geometry.as_ref().unwrap().points,g.points);
        assert_eq!(Document::parse(&doc.serialize().unwrap()).unwrap(),doc);
        // A distinct layer timing offset affects visibility, not the shared
        // source geometry clock within this owning composition.
        let first=l.clone();
        let (second,crate::session::Command::ReplaceDocument{document:mut two})=crate::editor::centered_instance(&doc,&source).unwrap() else{panic!()};
        crate::editor::feature(&mut two,"layer-timing.v1");
        let other=two.composition_mut().layers.iter_mut().find(|l|l.id==second).unwrap();
        other.path_style=first.path_style.clone();other.transform=first.transform.clone();other.position=[first.position[0],first.position[1]+30.];
        other.timing=Some(crate::document::LayerTiming{start:Time::new(1,4).unwrap(),in_point:Time::new(1,4).unwrap(),out_point:Time::new(2,1).unwrap()});
        two.validate().unwrap();let t=Time::new(1,2).unwrap();
        assert_eq!(layer_bounds(&two,&first,t).unwrap(),layer_bounds(&two,two.composition().layers.iter().find(|l|l.id==second).unwrap(),t).unwrap());
        let image=crate::render::at_time_gpu_cancelable(&two,t,&||false).unwrap().readback_image().unwrap();
        let mut first_row=Vec::new();let mut second_row=Vec::new();
        for (i,p) in image.pixels.iter().enumerate(){if p[3]>0.05{let (x,y)=(i%image.width as usize,i/image.width as usize);if y<50{first_row.push((x,y));}else{second_row.push((x,y-30));}}}
        assert!(!first_row.is_empty());assert_eq!(first_row,second_row);
    }

    #[test]
    fn source_edit_affine_keeps_full_authored_controls_in_evaluated_geometry_space(){
        use crate::parenting::{point,inverse};
        let mut geometry=l_path();
        let authored=geometry.points.clone();
        append_modifier(&mut geometry,scale_x());
        append_modifier(&mut geometry,Operator::Trim{start:0.,end:75.,offset:0.});
        append_modifier(&mut geometry,Operator::Transform{anchor:[15.,12.],offset:[30.,5.],scale:[0.75,1.5],rotation:0.});
        geometry.geometry_modifiers[2].edit_scalar("rotation",Time::new(0,1).unwrap(),0.,true).unwrap();
        geometry.geometry_modifiers[2].edit_scalar("rotation",Time::new(2,1).unwrap(),55.,true).unwrap();
        let mut layer=crate::editor::blank().composition().layers[0].clone();
        layer.path_style=Some(PathStyleV1::new_path_default(false));
        for time in [Time::new(0,1).unwrap(),Time::new(1,1).unwrap(),Time::new(2,1).unwrap()]{
            let affine=source_edit_affine(&geometry,&layer,time).unwrap();
            let path=instance_path_at(&geometry,&layer,time).unwrap().unwrap();
            assert_eq!(path.cubics.len(),2,"75% after horizontal scale crosses the corner");
            assert!(!path.closed);
            let close=|a:[f64;2],b:[f64;2]|a.into_iter().zip(b).all(|(x,y)|(x-y).abs()<0.15);
            assert!(close(point(affine,[0.,0.]),path.cubics[0].p0));
            assert!(close(point(affine,[100.,0.]),path.cubics[0].p3));
            assert!(close(point(affine,[100.,0.]),path.cubics[1].p0));
            // incoming lengths become 200+100; 75% = 225; the end is 25px along leg2.
            assert!(close(point(affine,[100.,25.]),path.cubics[1].p3));
            let end=point(affine,[100.,100.]);assert!(close(point(inverse(affine).unwrap(),end),[100.,100.]));
        }
        assert_eq!(geometry.points,authored,"editor observation cannot author or trim the original");
        // An explicit layer stack must win over the source stack, including bypass.
        layer.path_style.as_mut().unwrap().instance_geometry_modifiers=Some(vec![]);
        assert_eq!(source_edit_affine(&geometry,&layer,Time::new(1,1).unwrap()).unwrap(),crate::parenting::IDENTITY);
    }
    #[test]
    #[ignore="native GPU and independent CPU coverage on transformed open Shape corner"]
    fn native_trimmed_right_angle_has_no_diagonal_chord(){
        let mut doc=crate::editor::blank();
        {let c=doc.composition_mut();c.width=640;c.height=480;c.layers.clear();c.layer_order.clear();}
        let (mut doc,source,layer)=create_item_layer_at(&doc,false,[180.,140.],[100.,100.]).unwrap();
        let mut geometry=l_path();
        let authored=geometry.points.clone();
        append_modifier(&mut geometry,Operator::Trim{start:0.,end:50.,offset:0.});
        append_modifier(&mut geometry,scale_x());
        geometry.geometry_modifiers[0].edit_scalar("end",Time::new(0,1).unwrap(),50.,true).unwrap();
        geometry.geometry_modifiers[0].edit_scalar("end",Time::new(2,1).unwrap(),96.,true).unwrap();
        geometry.geometry_modifiers[1].edit_scalar("rotation",Time::new(0,1).unwrap(),0.,true).unwrap();
        geometry.geometry_modifiers[1].edit_scalar("rotation",Time::new(2,1).unwrap(),55.,true).unwrap();
        doc.assets.iter_mut().find(|a|a.id==source).unwrap().path_geometry=Some(geometry);
        let mut style=PathStyleV1::new_path_default(false);style.stroke.enabled=true;style.stroke.width=6.;
        doc.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap().path_style=Some(style);
        crate::editor::feature(&mut doc,ANIMATION_FEATURE);doc.validate().unwrap();
        let l=doc.composition().layers.iter().find(|l|l.id==layer).unwrap();
        for seconds in [0,1,2]{
            let t=Time::new(seconds,1).unwrap();
            let world=crate::parenting::world(&doc,l,t).unwrap();
            // Analytic fixture oracle, independent of evaluated_path and new editor affine.
            let (s,c)=(27.5*seconds as f64).to_radians().sin_cos();
            let to_world=|p:[f64;2]|crate::parenting::point(world,[2.*c*p[0]-s*p[1],2.*s*p[0]+c*p[1]]);
            let leg=46.*seconds as f64;
            let gpu=crate::render::at_time_gpu_cancelable(&doc,t,&||false).unwrap().readback_image().unwrap();
            let cpu=crate::render::at_time(&doc,t).unwrap();
            for image in [&gpu,&cpu]{
                let alpha=|p:[f64;2]|{
                    let p=to_world(p);let (x,y)=(p[0].floor() as usize,p[1].floor() as usize);
                    assert!(x<image.width as usize&&y<image.height as usize,"fixture point {p:?}");
                    image.pixels[y*image.width as usize+x][3]
                };
                assert!(alpha([50.,0.])>0.8);assert!(alpha([100.,0.])>0.5);
                if seconds==0 {assert!(alpha([100.,25.])<0.01);}
                else{
                    assert!(alpha([100.,leg*0.5])>0.8,"stroke must follow second leg");
                    assert!(alpha([50.,leg*0.5])<0.01,"no shortcut chord between start and trimmed endpoint");
                }
            }
        }
        assert_eq!(doc.assets.iter().find(|a|a.id==source).unwrap().path_geometry.as_ref().unwrap().points,authored);
        assert_eq!(Document::parse(&doc.serialize().unwrap()).unwrap(),doc);
    }

    #[test]
    fn path_geometry_operations_are_order_sensitive_and_leave_source_untouched() {
        let original = l_path();
        let mut geometry = original.clone();
        let trim = Operator::Trim {
            start: 0.,
            end: 50.,
            offset: 0.,
        };
        append_modifier(&mut geometry, scale_x());
        append_modifier(&mut geometry, trim.clone());
        assert_eq!(geometry.points, original.points);
        let a = evaluated_path(&geometry).unwrap().unwrap();
        let endpoint = a.cubics.last().unwrap().p3;
        assert!(
            (endpoint[0] - 150.).abs() < 0.15 && endpoint[1].abs() < 1.0e-6,
            "{endpoint:?}"
        );
        geometry.geometry_modifiers.swap(0, 1);
        let b = evaluated_path(&geometry).unwrap().unwrap();
        let endpoint = b.cubics.last().unwrap().p3;
        assert!(
            (endpoint[0] - 200.).abs() < 0.15 && endpoint[1].abs() < 1.0e-6,
            "{endpoint:?}"
        );
        geometry
            .geometry_modifiers
            .iter_mut()
            .for_each(|m| m.enabled = false);
        assert_eq!(
            evaluated_path(&geometry).unwrap(),
            Some(original.as_path().unwrap())
        );
        assert!(matches!(
            evaluated_geometry(&geometry).unwrap(),
            Some(Cow::Borrowed(_))
        ));
        geometry.geometry_modifiers[0].enabled = true;
        geometry.geometry_modifiers[0].operator = Operator::Trim {
            start: 10.,
            end: 10.,
            offset: 0.,
        };
        assert!(evaluated_geometry(&geometry).unwrap().is_none());
    }

    #[test]
    fn duplicate_ids_and_nonfinite_or_excessive_geometry_reject() {
        let mut geometry = l_path();
        append_modifier(&mut geometry, scale_x());
        geometry
            .geometry_modifiers
            .push(geometry.geometry_modifiers[0].clone());
        assert!(validate_geometry(&geometry).is_err());
        geometry.geometry_modifiers.pop();
        geometry.geometry_modifiers[0].operator = Operator::Transform {
            scale: [f64::NAN, 1.],
            anchor: [0., 0.],
            offset: [0., 0.],
            rotation: 0.,
        };
        assert!(validate_geometry(&geometry).is_err());
    }
}
