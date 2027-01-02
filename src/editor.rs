//! Shared authoring helpers used by the desktop and script protocol.
use crate::{
    document::{Document, Effect, Key, Layer, Time, Track},
    session::Command,
};
pub fn demo() -> Document {
    Document::parse(include_bytes!("../examples/editor-demo.json")).unwrap()
}
/// Upgrade legacy inline solids to reusable project sources without changing instances.
pub fn materialize_sources(doc: &mut Document) -> crate::Result<()> {
    let mut next = doc.clone();
    for ci in 0..next.compositions.len() {
        for li in 0..next.compositions[ci].layers.len() {
            let l = next.compositions[ci].layers[li].clone();
            if crate::mograph::source(&l).is_some() || l.source.is_some()
                || l.camera.is_some()
                || l.light.is_some()
                || l.kind == "adjustment"
            {
                continue;
            }
            if crate::workflows::is_generated_pattern_carrier(&next, &l.id)
                || crate::render_3d_image::for_layer(&next, &next.compositions[ci].id, &l.id).is_some() {
                continue;
            }
            let id = unique_layer_id(&next);
            next.assets.push(crate::document::ProjectItem {
                primitive: None,
                path_geometry: None,
                id: id.clone(),
                name: l.name,
                kind: if l.kind == "null" { "null" } else { "solid" }.into(),
                size: l.size,
                color_linear: l.color_linear,
                shape: l.shape.clone(),
                path: None,
                duration: None,
            });
            next.compositions[ci].layers[li].source = Some(id);
            feature(&mut next, "project-items.v1");
            if l.shape.is_some() {
                feature(&mut next, "project-shapes.v1");
            }
        }
    }
    crate::text_animation::enroll_masks(&mut next);
    next.validate()?;
    *doc = next;
    Ok(())
}
pub fn property(
    layer: &Layer,
    property: &str,
    value: serde_json::Value,
    time: Time,
    force_key: bool,
) -> Command {
    let view = crate::modifiers::edit_layer(layer);
    let layer = &view;
    if crate::channels::axis(property).is_some()
        || crate::channels::names(property).is_some_and(|names| {
            layer
                .tracks
                .iter()
                .any(|t| names.contains(&t.property.as_str()))
        })
    {
        return Command::Channels {
            layer: layer.id.clone(),
            property: property.into(),
            value,
            time,
            force_key,
        };
    }
    if force_key || property==crate::footage_time::PROPERTY || layer.tracks.iter().any(|t| t.property == property) {
        let mut track = layer
            .tracks
            .iter()
            .find(|t| t.property == property)
            .cloned()
            .unwrap_or(Track {
                property: property.into(),
                interpolation: if property==crate::text_animation::PROPERTY {"hold"} else {"linear"}.into(),
                keys: vec![],
            });
        let tangents = track
            .keys
            .iter()
            .find(|k| k.time.compare(time).is_eq())
            .and_then(|k| k.tangents);
        track
            .keys
            .retain(|k| k.time.compare(time) != std::cmp::Ordering::Equal);
        track.keys.push(Key {
            time,
            value,
            tangents,
        });
        track.keys.sort_by(|a, b| a.time.compare(b.time));
        Command::Track {
            layer: layer.id.clone(),
            value: track,
        }
    } else if property == "position" {
        Command::Position {
            layer: layer.id.clone(),
            value: serde_json::from_value(value).unwrap(),
        }
    } else {
        Command::Property {
            layer: layer.id.clone(),
            property: property.into(),
            value,
        }
    }
}

/// The desktop accepts a deliberately bounded timeline; the core retains broader rationals.
pub fn timeline_frames(doc: &Document) -> crate::Result<i64> {
    let frames = crate::evaluate::frame_count(doc.composition())?;
    if frames > 216_000
        || doc.composition().fps.seconds() > 240.
        || doc.composition().fps.seconds() < 1.
        || doc.composition().duration.seconds() > 3600.
    {
        return Err(crate::error(
            "LIMIT_EXCEEDED",
            "timeline",
            "desktop supports 1..240 fps, at most one hour and 216,000 frames",
        ));
    }
    crate::evaluate::frame_time(doc.composition(), frames - 1)?;
    Ok(frames)
}
pub const DEFAULT_CANVAS_EXTENT: [u32; 2] = [1920, 1080];

pub fn new_project() -> Document {
    let mut document = blank();
    document.document_id = format!("project-{}",uuid::Uuid::new_v4());
    let composition = document.composition_mut();
    [composition.width, composition.height] = DEFAULT_CANVAS_EXTENT;
    document
}

pub fn blank() -> Document {
    let mut d = demo();
    let c = d.composition_mut();
    c.name = "Untitled composition".into();
    c.layers.retain(|l| l.id != "solid-red");
    c.layer_order.retain(|id| id != "solid-red");
    d
}
pub fn unique_layer_id(doc: &Document) -> String {
    // Preserve the smallest available ID without rescanning every layer and
    // re-parsing roto authoring state for every occupied numeric candidate.
    let roto=crate::roto::read(doc);
    let used:std::collections::HashSet<&str>=std::iter::once(doc.document_id.as_str())
        .chain(doc.assets.iter().map(|a|a.id.as_str()))
        .chain(roto.iter().map(|o|o.layer.as_str()))
        .chain(doc.compositions.iter().map(|c|c.id.as_str()))
        .chain(doc.compositions.iter().flat_map(|c|c.layers.iter().map(|l|l.id.as_str()))).collect();
    for n in 1_u64.. {
        let id=format!("solid-{n}");
        if !used.contains(id.as_str()){return id;}
    }
    unreachable!()
}
pub fn duplicate(doc: &Document, layer: &str) -> crate::Result<(String, Vec<Command>)> {
    let c = doc.composition();
    let mut l = c
        .layers
        .iter()
        .find(|l| l.id == layer)
        .cloned()
        .ok_or_else(|| crate::error("MISSING_OBJECT", layer, "layer not found"))?;
    l.id = unique_layer_id(doc);
    l.name = format!("{} copy", l.name);
    let id = l.id.clone();
    let mut order = c.layer_order.clone();
    let index = order.iter().position(|s| s == layer).unwrap();
    order.insert(index + 1, id.clone());
    let parent = crate::parenting::link(doc, layer);
    let shadow_catcher = crate::camera_solve::is_shadow_catcher(doc, layer);
    let mix=c.layers.iter().find(|l|l.id==layer).is_some_and(|l|crate::footage_time::frame_mix(doc,l));
    let dedicated_shape=l.source.as_ref().is_some_and(|source|doc.assets.iter().any(|a|&a.id==source&&a.kind=="shape"));
    if dedicated_shape || parent.is_some() || shadow_catcher || crate::lighting::surface(doc, layer).is_some() || mix {
        let mut document = doc.clone();
        document.composition_mut().layers.push(l);
        document.composition_mut().layer_order = order;
        if dedicated_shape {crate::shape_contents::isolate_layer_source(&mut document,&id,true)?;}
        if let Some(link) = parent {
            document.extensions.get_mut(crate::parenting::EXT).unwrap()[&id] =
                serde_json::to_value(link).unwrap();
        }
        if shadow_catcher {
            document
                .extensions
                .get_mut(crate::camera_solve::SHADOW_CATCHERS)
                .unwrap()[&id] = true.into();
        }
        crate::lighting::copy_surface(&mut document, layer, &id)?;
        crate::footage_time::copy_frame_mix(doc,&mut document,layer,&id);
        document.validate()?;
        return Ok((id, vec![Command::ReplaceDocument { document }]));
    }
    Ok((
        id,
        vec![
            Command::AddSolid { value: Box::new(l) },
            Command::LayerOrder { value: order },
        ],
    ))
}
pub fn reorder(doc: &Document, layer: &str, forward: bool) -> crate::Result<Command> {
    let mut order = doc.composition().layer_order.clone();
    let index = order
        .iter()
        .position(|s| s == layer)
        .ok_or_else(|| crate::error("MISSING_OBJECT", layer, "layer not found"))?;
    let next = if forward {
        (index + 1).min(order.len() - 1)
    } else {
        index.saturating_sub(1)
    };
    order.swap(index, next);
    Ok(Command::LayerOrder { value: order })
}
pub fn interpolation(
    doc: &Document,
    layer: &str,
    property: &str,
    mode: &str,
) -> crate::Result<Command> {
    let mut next = crate::modifiers::edit_document(doc);
    let l = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == layer)
        .ok_or_else(|| crate::error("MISSING_OBJECT", layer, "layer not found"))?;
    let track = l
        .tracks
        .iter_mut()
        .find(|t| t.property == property)
        .ok_or_else(|| crate::error("MISSING_TRACK", property, "create a key first"))?;
    track.interpolation = mode.into();
    if mode == "weighted" {
        feature(&mut next, "weighted-tangents.v1");
    }
    if mode != "linear"
        && !next
            .required_features
            .iter()
            .any(|f| f == "eased-tracks.v1")
    {
        next.required_features.push("eased-tracks.v1".into());
    }
    crate::modifiers::finish_edit(&mut next)?;
    next.validate()?;
    Ok(Command::ReplaceDocument { document: next })
}

pub fn rhythms() -> Document {
    Document::parse(include_bytes!("../examples/color-rhythms.json")).unwrap()
}

pub fn feature(doc: &mut Document, feature: &str) {
    if !doc.required_features.iter().any(|f| f == feature) {
        doc.required_features.push(feature.into());
    }
}

/// Add the format markers required by typed particle appearance authored by
/// the current UI edit. Parsing and validation remain strict for imported data.
pub fn admit_particle_appearance_features(doc: &mut Document, effect: &Effect) {
    if crate::volume::uses_new_controls(effect){feature(doc,crate::volume_graph::FEATURE);}
    if crate::effects::grid_uses_new_controls(effect){feature(doc,crate::effects::GRID_MATERIAL_FEATURE);}
    if effect.particle_appearance.is_some() {
        feature(doc, "particle-appearance.v1");
    }
    if effect.particle_over_life.is_some() {
        feature(doc, "particle-over-life.v1");
    }
}

/// Assign stable, layer-scoped IDs to effects that do not have one yet.
/// Existing IDs are preserved; copied effects should clear their IDs before
/// being appended to an existing layer.
pub fn ensure_effect_ids(layer: &mut Layer) -> bool {
    let mut used: std::collections::BTreeSet<String> = layer
        .effects
        .iter()
        .filter_map(|effect| effect.id.clone())
        .collect();
    let mut changed = false;
    for effect in &mut layer.effects {
        if effect.id.is_some() {
            continue;
        }
        let id = loop {
            let candidate = format!("effect-{}", uuid::Uuid::new_v4().simple());
            if !used.contains(&candidate) {
                break candidate;
            }
        };
        used.insert(id.clone());
        effect.id = Some(id);
        changed = true;
    }
    changed
}

pub fn move_to_index(doc: &Document, id: &str, index: usize) -> crate::Result<Command> {
    let mut order = doc.composition().layer_order.clone();
    let old = order
        .iter()
        .position(|x| x == id)
        .ok_or_else(|| crate::error("MISSING_OBJECT", id, "layer missing"))?;
    let count = order.len();
    order.remove(old);
    order.insert(count - index.clamp(1, count), id.into());
    Ok(Command::LayerOrder { value: order })
}
/// Give a newly created 2D layer a centered pivot while preserving its placement.
pub fn center_new_layer_anchor(layer: &mut Layer) {
    layer.transform.anchor = layer.size.map(|dimension| dimension * 0.5);
    for (position, anchor) in layer.position.iter_mut().zip(layer.transform.anchor) {
        *position += anchor;
    }
}

pub fn instance(doc: &Document, source: &str) -> crate::Result<(String, Command)> {
    instance_with_anchor(doc, source, false)
}

pub fn centered_instance(doc: &Document, source: &str) -> crate::Result<(String, Command)> {
    instance_with_anchor(doc, source, true)
}

fn instance_with_anchor(
    doc: &Document,
    source: &str,
    center_anchor: bool,
) -> crate::Result<(String, Command)> {
    if crate::glb_import::has_assembly(doc,source){
        return instance_assembly(doc,source,None);
    }
    instance_single(doc,source,center_anchor)
}

fn instance_single(
    doc:&Document,source:&str,center_anchor:bool,
)->crate::Result<(String,Command)> {
    instance_single_with_id(doc,source,center_anchor,None)
}
/// Caller has created a fresh native mesh source and supplies an authored ID.
pub(crate) fn instance_native_named(doc:&Document,source:&str,id:&str)->crate::Result<(String,Command)> {
    instance_single_with_id(doc,source,false,Some(id))
}
fn instance_single_with_id(
    doc:&Document,source:&str,center_anchor:bool,requested_id:Option<&str>,
)->crate::Result<(String,Command)> {
    let mut next = doc.clone();
    let (name, size, color) = if let Some(item) = doc.assets.iter().find(|a| a.id == source) {
        (item.name.clone(), item.size, item.color_linear)
    } else if let Some(c) = doc.compositions.iter().find(|c| c.id == source) {
        (c.name.clone(), [c.width as f64, c.height as f64], [1.; 4])
    } else {
        return Err(crate::error("MISSING_OBJECT", source, "source not found"));
    };
    let id = requested_id.map(str::to_owned).unwrap_or_else(||unique_layer_id(&next));
    let c = next.composition_mut();
    let mut layer = Layer {
        guide_layer: false,
        solo: false,
        scale_unlinked: false,
        modifiers: vec![],
        light: None,
        extrusion: None,
        material: None,
        expressions: Default::default(),
        animation_nodes: vec![],
        render_time: None,
        edge_feather: 0.0,
        spatial_coordinates: false,
        spatial_anchor: [0.; 2],
        motion_blur: false,
        camera: None,
        matte: None,
        timing: None,
        object_transform: None,
        shape: doc
            .assets
            .iter()
            .find(|a| a.id == source)
            .and_then(|a| a.shape.clone()),
        path_style: doc
            .assets
            .iter()
            .find(|a| a.id == source)
            .and_then(|a| a.path_geometry.as_ref())
            .map(|path| crate::document::PathStyleV1::new_path_default(path.closed)),
        masks: vec![],
        scene_3d: false,
        id: id.clone(),
        kind: if doc
            .assets
            .iter()
            .any(|a| a.id == source && a.kind == "null")
        {
            "null"
        } else {
            "solid"
        }
        .into(),
        name,
        size,
        color_linear: color,
        source: Some(source.into()),
        transform: Default::default(),
        effects: vec![],
        position: [
            (c.width as f64 - size[0]) / 2.,
            (c.height as f64 - size[1]) / 2.,
        ],
        opacity: 1.,
        visible: true,
        blend: "normal".into(),
        tracks: vec![],
    };
    let center_anchor = center_anchor
        && !doc
            .assets
            .iter()
            .any(|a| a.id == source && matches!(a.kind.as_str(), "audio" | "mesh"));
    if center_anchor {
        center_new_layer_anchor(&mut layer);
        if let Ok(Some((min,max)))=crate::shape_contents::layer_bounds(doc,&layer,crate::document::Time{num:0,den:1}) {
            layer.transform.anchor=[(min[0]+max[0])*0.5,(min[1]+max[1])*0.5];
        }
    }
    c.layers.push(layer);
    c.layer_order.push(id.clone());
    if center_anchor {
        feature(&mut next, "transform-2d.v1");
    }
    feature(&mut next, "project-items.v1");
    if doc
        .assets
        .iter()
        .any(|a| a.id == source && a.path_geometry.is_some())
    {
        feature(&mut next, "path-strokes.v1");
    }
    if doc
        .assets
        .iter()
        .any(|a| a.id == source && a.shape.is_some())
    {
        feature(&mut next, "shape-masks.v1");
    }
    if doc.compositions.iter().any(|c| c.id == source) {
        feature(&mut next, "composition-instances.v1");
    }
    if crate::glb_import::has_source(&next,source) {
        next=crate::scene3d::toggle(&next,std::slice::from_ref(&id),true)?;
        let c=next.composition_mut();
        let center=[c.width as f64*0.5,c.height as f64*0.5,0.];
        let layer=c.layers.iter_mut().find(|l|l.id==id).unwrap();
        layer.object_transform.as_mut().unwrap().position=center;
        next=crate::glb_import::apply_source_material(&next,source,&id)?;
    }
    next.validate()?;
    Ok((id, Command::ReplaceDocument { document: next }))
}

/// Instantiate every primitive into the actual scene under one native 3D
/// controller. Child transforms preserve the world-space assembly size and
/// center compensating OBJ source normalization. No precomp flattening.
fn instance_assembly(doc:&Document,source:&str,frame:Option<i64>)->crate::Result<(String,Command)>{
    let parts=crate::glb_import::assembly_parts(doc,source)?
        .ok_or_else(||crate::error("INVALID_REFERENCE",source,"Assembly missing"))?;
    let (root,Command::ReplaceDocument{document})=instance_single(doc,source,true)? else{unreachable!()};
    let mut next=crate::scene3d::toggle(&document,std::slice::from_ref(&root),true)?;
    let center=[next.composition().width as f64*0.5,next.composition().height as f64*0.5,0.];
    let begin=frame.map(|f|crate::evaluate::frame_time(next.composition(),f)).transpose()?;
    let at=begin.unwrap_or(Time::new(0,1)?);
    let end=next.composition().duration;
    let configure=|doc:&mut Document,id:&str,position:[f64;3],scale:f64|->crate::Result<()>{
        let layer=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        let tr=layer.object_transform.as_mut().ok_or_else(||crate::error("INVALID_TRANSFORM",id,"Missing native assembly transform"))?;
        *tr=crate::document::ObjectTransform{position,scale:[scale;3],..Default::default()};
        if let Some(begin)=begin{
            layer.timing=Some(crate::document::LayerTiming{start:begin,in_point:begin,out_point:end});
            feature(doc,"layer-timing.v1");
        }
        Ok(())
    };
    configure(&mut next,&root,center,1.)?;
    for part in parts{
        let (child,Command::ReplaceDocument{document})=instance_single(&next,&part.source,true)? else{unreachable!()};
        next=document;
        configure(&mut next,&child,std::array::from_fn(|i|center[i]+part.offset[i]),part.scale)?;
        next=crate::parenting3d::assign(&next,&child,Some(&root),at)?;
    }
    next.validate()?;
    Ok((root,Command::ReplaceDocument{document:next}))
}

/// Add/remove a property's key at exactly this time. Removing its last key retains
/// the sampled value as the base, so the layer does not jump to an old default.
pub fn toggle_key(layer: &Layer, property_name: &str, time: Time) -> crate::Result<Vec<Command>> {
    let view = crate::modifiers::edit_layer(layer);
    let layer = &view;
    let value = crate::evaluate::value(layer, property_name, time)?;
    if let Some(track) = layer.tracks.iter().find(|t| t.property == property_name) {
        if track.keys.iter().any(|k| k.time.compare(time).is_eq()) {
            let mut next = track.clone();
            next.keys.retain(|k| !k.time.compare(time).is_eq());
            return Ok(if next.keys.is_empty() && property_name==crate::footage_time::PROPERTY {
                vec![Command::RemoveTrack{layer:layer.id.clone(),property:property_name.into()}]
            } else if next.keys.is_empty() {
                vec![
                    Command::RemoveTrack {
                        layer: layer.id.clone(),
                        property: property_name.into(),
                    },
                    Command::Property {
                        layer: layer.id.clone(),
                        property: property_name.into(),
                        value,
                    },
                ]
            } else {
                vec![Command::Track {
                    layer: layer.id.clone(),
                    value: next,
                }]
            });
        }
    }
    Ok(vec![property(layer, property_name, value, time, true)])
}

/// Layer colors are persistent editor metadata, not rendered source colors.
pub fn label_index(doc: &Document, layer: &str) -> usize {
    doc.extensions
        .get("org.aetherflow.layer-labels")
        .and_then(|v| v.get(layer))
        .and_then(|v| v.as_u64())
        .filter(|n| *n < 8)
        .unwrap_or(0) as usize
}
pub fn set_label(doc: &Document, layer: &str, color: usize) -> crate::Result<Command> {
    if color >= 8
        || !doc
            .compositions
            .iter()
            .flat_map(|c| &c.layers)
            .any(|l| l.id == layer)
    {
        return Err(crate::error(
            "INVALID_VALUE",
            "label",
            "expected an existing layer and a palette color",
        ));
    }
    let mut next = doc.clone();
    let labels = next
        .extensions
        .entry("org.aetherflow.layer-labels".into())
        .or_insert_with(|| serde_json::json!({}));
    let labels = labels.as_object_mut().ok_or_else(|| {
        crate::error(
            "INVALID_VALUE",
            "extensions",
            "layer labels must be an object",
        )
    })?;
    labels.insert(layer.into(), serde_json::json!(color));
    next.validate()?;
    Ok(Command::ReplaceDocument { document: next })
}

/// Insert into a front-to-back gap: 0 is above the first layer, len below last.
pub fn drop_layer(doc: &Document, layer: &str, gap: usize) -> crate::Result<Command> {
    let c = doc.composition();
    let source = c
        .layer_order
        .iter()
        .rev()
        .position(|id| id == layer)
        .ok_or_else(|| crate::error("MISSING_OBJECT", layer, "layer not found"))?;
    let gap = gap.min(c.layers.len());
    move_to_index(
        doc,
        layer,
        gap.saturating_sub(usize::from(source < gap)) + 1,
    )
}

pub fn clip_frames(doc: &Document, layer: &Layer) -> (f64, f64) {
    let fps = doc.composition().fps.seconds();
    layer.timing.as_ref().map_or(
        (
            0.,
            crate::evaluate::frame_count(doc.composition()).unwrap_or(1) as f64,
        ),
        |t| (t.in_point.seconds() * fps, t.out_point.seconds() * fps),
    )
}
pub fn set_clip(
    doc: &Document,
    id: &str,
    first: i64,
    last: i64,
    move_frames: i64,
) -> crate::Result<Command> {
    let c = doc.composition();
    let fps = c.fps;
    let begin = crate::evaluate::frame_time(c, first)?;
    let end = crate::evaluate::frame_time(c, last)?;
    let end = if end.compare(c.duration).is_gt() {
        c.duration
    } else {
        end
    };
    let delta = Time::wide(move_frames as i128 * fps.den as i128, fps.num as i128)?;
    let mut next = doc.clone();
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .ok_or_else(|| crate::error("MISSING_OBJECT", id, "layer not found"))?;
    let start = layer
        .timing
        .as_ref()
        .map_or(Time::new(0, 1).unwrap(), |t| t.start);
    layer.timing = Some(crate::document::LayerTiming {
        start: crate::evaluate::add_time(start, delta)?,
        in_point: begin,
        out_point: end,
    });
    if move_frames != 0 {
        for track in &mut layer.tracks {
            for key in &mut track.keys {
                key.time = crate::evaluate::add_time(key.time, delta)?;
            }
        }
    }
    feature(&mut next, "layer-timing.v1");
    next.validate()?;
    Ok(Command::ReplaceDocument { document: next })
}
pub fn instance_at(doc: &Document, source: &str, frame: i64) -> crate::Result<(String, Command)> {
    instance_at_source_range(doc, source, frame, None)
}

/// Artist Timeline insertion makes an independent Shape while graph and
/// low-level live Item Input instantiation keep their referenced source.
pub fn independent_instance_at_source_range(
    doc:&Document, source:&str, frame:i64, range:Option<(Time,Time)>
)->crate::Result<(String,Command)>{
    let (id,Command::ReplaceDocument{mut document})=instance_at_source_range(doc,source,frame,range)? else{unreachable!()};
    if doc.assets.iter().any(|a|a.id==source&&a.kind=="shape"){
        crate::shape_contents::isolate_layer_source(&mut document,&id,true)?;
        document.validate()?;
    }
    Ok((id,Command::ReplaceDocument{document}))
}

pub fn instance_at_source_range(
    doc: &Document,
    source: &str,
    frame: i64,
    source_range: Option<(Time, Time)>,
) -> crate::Result<(String, Command)> {
    if crate::glb_import::has_assembly(doc,source){
        if source_range.is_some(){
            return Err(crate::error("INVALID_TIME",source,"Static mesh assemblies do not accept source trim ranges"));
        }
        return instance_assembly(doc,source,Some(frame));
    }
    let (id, Command::ReplaceDocument { mut document }) = centered_instance(doc, source)? else {
        unreachable!()
    };
    let c = document.composition();
    let begin = crate::evaluate::frame_time(c, frame)?;
    let length = doc
        .compositions
        .iter()
        .find(|c| c.id == source)
        .map(|c| c.duration)
        .or_else(|| {
            doc.assets
                .iter()
                .find(|a| a.id == source)
                .and_then(|a| a.duration)
                .and_then(|d| Time::new((d * 1_000_000.).round() as i64, 1_000_000).ok())
        });
    let (source_in, length) = if let Some((source_in, source_out)) = source_range {
        let source_in = source_in.validated()?;
        let source_out = source_out.validated()?;
        if source_in.num < 0
            || !source_in.compare(source_out).is_lt()
            || length.is_none_or(|duration| source_in.compare(duration).is_ge())
        {
            return Err(crate::error(
                "INVALID_TIME",
                source,
                "invalid source trim range",
            ));
        }
        let duration = length.unwrap();
        let source_out = if source_out.compare(duration).is_gt() {
            duration
        } else {
            source_out
        };
        (
            source_in,
            Some(crate::evaluate::subtract_time(source_out, source_in)?),
        )
    } else {
        (Time::new(0, 1)?, length)
    };
    let start = crate::evaluate::subtract_time(begin, source_in)?;
    let end = length
        .map(|d| crate::evaluate::add_time(begin, d))
        .transpose()?
        .filter(|t| t.compare(c.duration).is_lt())
        .unwrap_or(c.duration);
    document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .timing = Some(crate::document::LayerTiming {
        start,
        in_point: begin,
        out_point: end,
    });
    if doc
        .assets
        .iter()
        .any(|a| a.id == source && a.kind == "mesh")
        && !crate::glb_import::has_source(doc,source)
    {
        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .object_transform = Some(crate::document::ObjectTransform::default());
        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .scene_3d = true;
        feature(&mut document, "scene-3d.v1");
        feature(&mut document, "object-transform-3d.v1");
    }
    feature(&mut document, "layer-timing.v1");
    document.validate()?;
    Ok((id, Command::ReplaceDocument { document }))
}

/// A first-class non-rendering item, instanced through the standard project pipeline.
pub fn new_null(doc: &Document) -> crate::Result<(String, Command)> {
    let mut next = doc.clone();
    feature(&mut next, "null-items.v1");
    feature(&mut next, "project-items.v1");
    let source = unique_layer_id(&next);
    next.assets.push(crate::document::ProjectItem {
        primitive: None,
        path_geometry: None,
        id: source.clone(),
        name: "Null".into(),
        kind: "null".into(),
        size: [100., 100.],
        color_linear: [1.; 4],
        shape: None,
        path: None,
        duration: None,
    });
    centered_instance(&next, &source)
}

/// Explicit native 3D Null creation, without legacy key-light side effects.
pub fn new_null_3d(doc:&Document)->crate::Result<(String,Command)>{
    let (id,Command::ReplaceDocument{document:next})=new_null(doc)?else{unreachable!()};
    let next=crate::scene3d::toggle(&next,std::slice::from_ref(&id),true)?;
    Ok((id,Command::ReplaceDocument{document:next}))
}
/// Same native Null pipeline, with distinct prevalidated caller identities.
pub(crate) fn new_null_named(doc:&Document,source:&str,id:&str,name:&str)->crate::Result<(String,Command)> {
    crate::creative::validate_new_path_ids(doc,id,source)?;
    let mut next=doc.clone();
    feature(&mut next,"null-items.v1");
    feature(&mut next,"project-items.v1");
    next.assets.push(crate::document::ProjectItem {
        primitive:None,path_geometry:None,id:source.into(),name:name.into(),
        kind:"null".into(),size:[100.,100.],color_linear:[1.;4],shape:None,path:None,duration:None
    });
    instance_single_with_id(&next,source,true,Some(id))
}

/// Make a composition from one live source reference, preserving source duration.
/// Untimed items inherit the active composition duration and frame rate.
pub fn composition_from_item(doc: &Document, source: &str) -> crate::Result<(Document, String)> {
    let mut c = doc.composition().clone();
    if let Some(original) = doc.compositions.iter().find(|c| c.id == source) {
        c = original.clone();
    } else if let Some(item) = doc.assets.iter().find(|a| a.id == source) {
        c.name = item.name.clone();
        if item.kind != "audio" {
            c.width = item.size[0].round().max(1.) as u32;
            c.height = item.size[1].round().max(1.) as u32;
        }
        if let Some(duration) = item.duration {
            c.duration = Time::new((duration * 1_000_000.).round() as i64, 1_000_000)?;
        }
    } else {
        return Err(crate::error("MISSING_OBJECT", source, "source not found"));
    }
    c.id = unique_layer_id(doc);
    c.name = format!("{} Comp", c.name);
    c.layers.clear();
    c.layer_order.clear();
    let id = c.id.clone();
    let mut next = doc.clone();
    next.compositions.push(c);
    next.active_composition = Some(id.clone());
    feature(&mut next, "composition-instances.v1");
    let (_, Command::ReplaceDocument { document }) = instance_at(&next, source, 0)? else {
        unreachable!()
    };
    document.validate()?;
    Ok((document, id))
}

/// Edit a shared solid/shape source, preserving explicitly customized instance paths.
pub fn visual_item(
    doc: &Document,
    id: &str,
    size: [f64; 2],
    color: [f64; 4],
) -> crate::Result<Document> {
    let mut next = doc.clone();
    let old = doc
        .assets
        .iter()
        .find(|a| a.id == id && matches!(a.kind.as_str(), "solid" | "shape"))
        .ok_or_else(|| crate::error("INVALID_REFERENCE", id, "Choose a solid or shape item"))?;
    if size
        .iter()
        .any(|v| !v.is_finite() || !(1.0..=8192.).contains(v))
        || color.iter().any(|v| !v.is_finite())
    {
        return Err(crate::error(
            "INVALID_VALUE",
            id,
            "Invalid source dimensions or color",
        ));
    }
    let item = next.assets.iter_mut().find(|a| a.id == id).unwrap();
    item.size = size;
    item.color_linear = color;
    if let Some(shape) = &mut item.shape {
        for p in &mut shape.points {
            for axis in 0..2 {
                p[axis] *= size[axis] / old.size[axis];
            }
        }
    }
    if item.kind == "shape" {
        if let Some(geometry) = &mut item.path_geometry {
            for p in &mut geometry.points {
                for axis in 0..2 {
                    p[axis] *= size[axis] / old.size[axis];
                }
            }
        }
    }
    let shape = item.shape.clone();
    for layer in next
        .compositions
        .iter_mut()
        .flat_map(|c| &mut c.layers)
        .filter(|l| l.source.as_deref() == Some(id))
    {
        layer.size = size;
        if layer.shape == old.shape {
            layer.shape = shape.clone();
        }
    }
    next.validate()?;
    Ok(next)
}
