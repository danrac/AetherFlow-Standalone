//! Editable picture-only dips over verified adjacent timeline intervals.
use super::*;
use aetherflow_headless::document::{Key, Layer, Time, Track};

#[derive(Default)]
pub(super) struct State {
    pending: Option<Proposal>,
    status: String,
}

impl State { pub(super) fn pending(&self)->bool { self.pending.is_some() } }

struct Proposal {
    revision: u64,
    session: u64,
    composition: String,
    anchor: Time,
    span: Time,
    commands: Vec<Command>,
}

fn stage(session: &Session, frame: i64, frames_per_side: i64) -> Result<Proposal, String> {
    let doc = session.document();
    let comp = doc.composition();
    if comp
        .layers
        .iter()
        .any(|layer| layer.solo || layer.scene_3d || layer.matte.is_some())
    {
        return Err(
            "Picture dips require an ordinary 2D timeline without soloed layers or track mattes."
                .into(),
        );
    }
    let pictures: Vec<_> = comp
        .layers
        .iter()
        .filter(|layer| {
            layer.visible
                && layer.source.as_ref().is_some_and(|source| {
                    doc.assets
                        .iter()
                        .any(|asset| &asset.id == source && asset.kind == "video")
                })
        })
        .collect();
    let cursor = evaluate::frame_time(comp, frame).map_err(|error| error.to_string())?;
    let one_frame = evaluate::frame_time(comp, 1).map_err(|error| error.to_string())?;
    let span = evaluate::frame_time(comp, frames_per_side).map_err(|error| error.to_string())?;
    let near = |time: Time| (time.seconds() - cursor.seconds()).abs() <= one_frame.seconds() / 2.;
    let left: Vec<_> = pictures
        .iter()
        .filter_map(|layer| {
            layer
                .timing
                .as_ref()
                .filter(|timing| near(timing.out_point))
        })
        .collect();
    let right: Vec<_> = pictures
        .iter()
        .filter_map(|layer| layer.timing.as_ref().filter(|timing| near(timing.in_point)))
        .collect();
    let ([left], [right]) = (left.as_slice(), right.as_slice()) else {
        return Err(
            "Place the playhead at a cut with one outgoing and one incoming picture clip.".into(),
        );
    };
    let anchor = right.in_point;
    if left.out_point != anchor {
        return Err("The selected picture clips do not meet exactly.".into());
    }
    let start = evaluate::subtract_time(anchor, span).map_err(|error| error.to_string())?;
    let end = evaluate::add_time(anchor, span).map_err(|error| error.to_string())?;
    if start.compare(left.in_point).is_lt() || end.compare(right.out_point).is_gt() {
        return Err("The dip would extend beyond retained picture. Choose a shorter dip.".into());
    }
    let overlap_count = pictures
        .iter()
        .filter(|layer| {
            layer.timing.as_ref().is_none_or(|timing| {
                timing.in_point.compare(end).is_lt() && timing.out_point.compare(start).is_gt()
            })
        })
        .count();
    if overlap_count != 2 {
        return Err("Other video overlaps this cut. Isolate the intended join first.".into());
    }
    let order_index = comp
        .layer_order
        .iter()
        .rposition(|id| pictures.iter().any(|layer| &layer.id == id))
        .ok_or("No picture layer order is available")?;
    let captions_above = comp.layer_order.iter().enumerate().all(|(index, id)| {
        index > order_index
            || comp
                .layers
                .iter()
                .find(|layer| &layer.id == id)
                .and_then(|layer| layer.source.as_deref())
                .is_none_or(|id| aetherflow_headless::text::source(doc, id).is_none())
    });
    if !captions_above {
        return Err(
            "Move the editable text and captions above the video before adding the dip.".into(),
        );
    }
    let id = editor::unique_layer_id(doc);
    let mut layer: Layer = serde_json::from_value(serde_json::json!({
        "id": id, "type": "solid", "name": "Picture transition · Dip to black",
        "size": [comp.width, comp.height], "colorLinear": [0, 0, 0, 1],
        "position": [0, 0], "opacity": 0, "visible": true, "blend": "normal", "tracks": []
    }))
    .map_err(|error| error.to_string())?;
    layer.tracks.push(Track {
        property: "opacity".into(),
        interpolation: "linear".into(),
        keys: [(start, 0.), (anchor, 1.), (end, 0.)]
            .into_iter()
            .map(|(time, value)| Key {
                tangents: None,
                time,
                value: serde_json::json!(value),
            })
            .collect(),
    });
    for (time, expected) in [(start, 0.), (anchor, 1.), (end, 0.)] {
        let (_, opacity) =
            evaluate::layer_values(&layer, time).map_err(|error| error.to_string())?;
        if opacity != expected {
            return Err("The picture dip did not evaluate at its expected anchors.".into());
        }
    }
    let mut order = comp.layer_order.clone();
    order.insert(order_index + 1, id.clone());
    let commands = vec![
        Command::AddSolid {
            value: Box::new(layer),
        },
        Command::LayerOrder { value: order },
    ];
    let mut scratch = Session::new(doc.clone()).map_err(|error| error.to_string())?;
    scratch
        .apply(scratch.revision(), &commands)
        .map_err(|error| error.to_string())?;
    let mut inspected = scratch.document().clone();
    inspected
        .composition_mut()
        .layers
        .retain(|layer| layer.id != id);
    inspected
        .composition_mut()
        .layer_order
        .retain(|layer| layer != &id);
    if &inspected != doc {
        return Err("The proposal changed data beyond the picture transition.".into());
    }
    Ok(Proposal {
        revision: session.revision(),
        session: session.session_id(),
        composition: comp.id.clone(),
        anchor,
        span,
        commands,
    })
}

impl Studio {
    pub(super) fn picture_transition_contents(&mut self, ui: &mut egui::Ui) {
        let mut apply = false;
        ui.collapsing("Picture transition at playhead", |ui| {
            let state = &mut self.creative_assistant.picture_transition;
            if state.pending.as_ref().is_some_and(|pending| {
                pending.session != self.session.session_id()
                    || pending.revision != self.session.revision()
                    || pending.composition != self.session.document().composition().id
            }) {
                state.pending = None;
                state.status = "The cut changed. Prepare the dip again.".into();
            }
            ui.small("Dip to black under the text and captions. The source edit and audio stay in place.");
            if state.pending.is_none() && ui.button("Prepare six-frame picture dip").clicked() {
                match stage(&self.session, self.frame, 3) {
                    Ok(pending) => {
                        state.pending = Some(pending);
                        state.status.clear();
                    }
                    Err(error) => state.status = error,
                }
            }
            if let Some(pending) = &state.pending {
                ui.label(format!("Dip at {:.3}s · {:.3}s each side", pending.anchor.seconds(), pending.span.seconds()));
                ui.small("The proposed native layer and its three opacity keys were checked in scratch.");
                ui.horizontal(|ui| {
                    apply = ui.button("Apply editable dip").clicked();
                    if ui.button("Discard").clicked() {
                        state.pending = None;
                    }
                });
            }
            if !state.status.is_empty() {
                ui.small(&state.status);
            }
        });
        if !apply || !self.flush_fields() {
            return;
        }
        let state = &mut self.creative_assistant.picture_transition;
        let Some(pending) = state.pending.take() else {
            return;
        };
        if pending.session != self.session.session_id()
            || pending.revision != self.session.revision()
            || pending.composition != self.session.document().composition().id
        {
            state.status = "The cut changed. Prepare the dip again.".into();
            return;
        }
        match self.session.apply_named(
            pending.revision,
            &pending.commands,
            "Add picture dip at edit",
        ) {
            Ok(_) => {
                state.status = "Editable picture dip added · Undo available.".into();
                self.edit_started = Some(Instant::now());
            }
            Err(error) => state.status = error.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aetherflow_headless::document::LayerTiming;

    #[test]
    fn dip_requires_adjacent_picture_and_undo_restores_entire_document() {
        let mut doc: Document =
            serde_json::from_str(include_str!("../../../examples/two-solids.json")).unwrap();
        let source = "transition-fixture-video";
        editor::feature(&mut doc, "project-items.v1");
        editor::feature(&mut doc, "media-sources.v1");
        editor::feature(&mut doc, "layer-timing.v1");
        doc.assets.push(
            serde_json::from_value(serde_json::json!({
                "id": source, "name": "Picture", "type": "video", "size": [640, 360],
                "colorLinear": [1, 1, 1, 1], "path": "/fixtures/picture.mp4", "duration": 10.0
            }))
            .unwrap(),
        );
        let comp = doc.composition_mut();
        comp.duration = Time::new(4, 1).unwrap();
        comp.fps = Time::new(24, 1).unwrap();
        let left = Time::new(0, 1).unwrap();
        let cut = Time::new(2, 1).unwrap();
        let right = comp.duration;
        for (layer, (start, end)) in comp.layers.iter_mut().zip([(left, cut), (cut, right)]) {
            layer.source = Some(source.into());
            layer.timing = Some(LayerTiming {
                start,
                in_point: start,
                out_point: end,
            });
        }
        let mut session = Session::new(doc.clone()).unwrap();
        assert!(stage(&session, 24, 3).is_err());
        let proposal = stage(&session, 48, 3).unwrap();
        assert_eq!(session.document(), &doc);
        session
            .apply_named(proposal.revision, &proposal.commands, "Add picture dip")
            .unwrap();
        assert_eq!(
            session.document().composition().layers.len(),
            doc.composition().layers.len() + 1
        );
        session.undo(session.revision()).unwrap();
        assert_eq!(session.document(), &doc);
    }
}
