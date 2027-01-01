use super::*;
use aetherflow_headless::{
    caption_graph,
    captions::{self, GraphState},
};
use std::path::Path;
pub(super) fn publish(
    doc: &Document,
    workflow: &wf::Workflow,
    id: &str,
    directory: &Path,
    replace_manual: bool,
) -> Result<Document, String> {
    let node = workflow
        .nodes
        .iter()
        .find(|n| n.id == id && n.kind == "caption_publish")
        .ok_or("Choose a Publish Captions node")?;
    let value = caption_graph::evaluate(doc, workflow, id)?;
    let target = node.item.as_ref().ok_or("Choose a target composition")?;
    if target == &value.source_composition {
        return Err("Choose a separate target composition; graph processing does not replace source captions".into());
    }
    let mut cursor = Some(value.source_composition.clone());
    let mut seen = std::collections::BTreeSet::new();
    while let Some(source) = cursor {
        if &source == target || !seen.insert(source.clone()) {
            return Err("Caption publication would create a composition dependency cycle".into());
        }
        cursor = captions::read_for(doc, &source)?.graph_source;
    }
    let mut track = captions::read_for(doc, target)?;
    let owner = format!("{}/{}", workflow.id, node.caption_key);
    if track.graph_owner.as_ref() != Some(&owner)
        && (!track.cues.is_empty() || !track.published.is_empty() || track.graph_owner.is_some())
    {
        return Err("Target captions belong to another authoring workflow. Choose an empty target composition.".into());
    }
    let current = GraphState {
        layout: track.layout.clone(),
        cues: track.cues.clone(),
        style: track.style.clone(),
        language: track.language.clone(),
    };
    if !replace_manual
        && track
            .graph_published
            .as_ref()
            .is_some_and(|saved| saved != &current)
    {
        return Err("Target caption data was manually edited. Enable Replace manual caption changes to update it.".into());
    }
    track.cues = value.cues;
    track.style = value.style;
    track.layout = value.layout;
    track.language = value.language;
    track.graph_owner = Some(owner);
    track.graph_source = Some(value.source_composition);
    track.graph_published = Some(GraphState {
        layout: track.layout.clone(),
        cues: track.cues.clone(),
        style: track.style.clone(),
        language: track.language.clone(),
    });
    let mut target_doc = doc.clone();
    target_doc.active_composition = Some(target.clone());
    let mut result = captions_ui::publish(&target_doc, &track, directory, replace_manual)?;
    result.active_composition = doc.active_composition.clone();
    aetherflow_headless::project_folders::organize_workflow_items(doc,&mut result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "writes the reproducible localized-caption example after language fixture generation"]
    fn generate_caption_workflow_demo() {
        use aetherflow_headless::storage;
        let directory = std::env::current_dir()
            .unwrap()
            .join("out/prototype/caption-workflow");
        std::fs::create_dir_all(&directory).unwrap();
        let mut doc =
            storage::open(Path::new("out/prototype/language-fixture/languages.afp")).unwrap();
        let source = doc.composition().id.clone();
        let source_before = captions::read(&doc).unwrap();
        let mut workflow = wf::new_workflow("localized-captions", "Localized captions");
        workflow.frames = 192;
        let mut publications = vec![];
        for (index, language) in ["en", "es"].iter().enumerate() {
            let target_id = format!("caption-delivery-{language}");
            let mut target = doc.composition().clone();
            target.id = target_id.clone();
            target.name = format!("Caption delivery {language}");
            target.layers.retain(|layer| {
                !source_before
                    .published
                    .values()
                    .any(|p| p.layer.id == layer.id)
            });
            for (i, layer) in target.layers.iter_mut().enumerate() {
                layer.id = format!("{target_id}-layer-{i}");
            }
            target.layer_order = target.layers.iter().map(|l| l.id.clone()).collect();
            doc.compositions.push(target);
            let y = index as f32 * 240.;
            let mut input = wf::new_node(&workflow, "captions");
            input.item = Some(source.clone());
            input.mode = language.to_string();
            input.position = [20., y];
            let input_id = input.id.clone();
            workflow.nodes.push(input);
            let mut style = wf::new_node(&workflow, "caption_style");
            style.caption_style.as_mut().unwrap().size = 18.;
            style.position = [250., y];
            let style_id = style.id.clone();
            workflow.nodes.push(style);
            wf::connect(
                &mut workflow,
                &style_id,
                0,
                Some(wf::Link {
                    node: input_id,
                    port: "Captions".into(),
                }),
            )
            .unwrap();
            let mut publisher = wf::new_node(&workflow, "caption_publish");
            publisher.item = Some(target_id.clone());
            publisher.position = [480., y];
            let publish_id = publisher.id.clone();
            workflow.nodes.push(publisher);
            wf::connect(
                &mut workflow,
                &publish_id,
                0,
                Some(wf::Link {
                    node: style_id,
                    port: "Captions".into(),
                }),
            )
            .unwrap();
            publications.push(publish_id);
            let mut object = wf::new_node(&workflow, "object");
            wf::bind(&doc, &mut object, &target_id).unwrap();
            object.position = [730., y];
            let object_id = object.id.clone();
            workflow.nodes.push(object);
            let mut output = wf::new_node(&workflow, "render_output");
            output.name = format!("Delivery {language}");
            output.position = [960., y];
            let output_id = output.id.clone();
            workflow.nodes.push(output);
            wf::connect(
                &mut workflow,
                &output_id,
                0,
                Some(wf::Link {
                    node: object_id.clone(),
                    port: "Image".into(),
                }),
            )
            .unwrap();
            if index == 0 {
                let mut viewer = wf::new_node(&workflow, "image_output");
                viewer.position = [960., 480.];
                let viewer_id = viewer.id.clone();
                workflow.nodes.push(viewer);
                wf::connect(
                    &mut workflow,
                    &viewer_id,
                    0,
                    Some(wf::Link {
                        node: object_id,
                        port: "Image".into(),
                    }),
                )
                .unwrap();
            }
        }
        editor::feature(&mut doc, "composition-instances.v1");
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        // Exercise the real inspector button, then verify one undo restores the document.
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, directory.clone());
        studio.replace_project(doc.clone());
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let run = |studio: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| studio.node_editor(ui),
            );
            output.textures_delta.clear();
            output
        };
        run(&mut studio, vec![]);
        studio.authoring.nodes.workflows.selected = Some(publications[0].clone());
        let output = run(&mut studio, vec![]);
        let button = output
            .shapes
            .iter()
            .find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    (text.galley.text() == "Publish / Update captions")
                        .then_some(text.pos + text.galley.size() * 0.5)
                } else {
                    None
                }
            })
            .expect("Publication must be reachable in the inspector");
        let revision = studio.session.revision();
        for pressed in [true, false] {
            run(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(button),
                    egui::Event::PointerButton {
                        pos: button,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(studio.session.revision(), revision + 1, "{}", studio.status);
        assert!(
            !captions::read_for(&studio.session.snapshot().document, "caption-delivery-en")
                .unwrap()
                .published
                .is_empty()
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, doc);
        for id in &publications {
            doc = publish(&doc, &workflow, id, &directory, false).unwrap();
        }
        let first = doc.clone();
        for id in &publications {
            doc = publish(&doc, &workflow, id, &directory, false).unwrap();
        }
        assert_eq!(first.compositions, doc.compositions);
        assert_eq!(
            serde_json::to_value(captions::read(&doc).unwrap()).unwrap(),
            serde_json::to_value(source_before).unwrap()
        );
        let outputs = wf::render_batch(&doc, &workflow).unwrap();
        assert_eq!(outputs.len(), 2);
        let mut pixels = vec![];
        for (name, output) in outputs {
            let image = render::at_frame(&output, 24).unwrap();
            image::save_buffer(
                directory.join(format!("{name}.png")),
                &render::rgba8(&image),
                image.width,
                image.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
            pixels.push(image.pixels);
        }
        assert_ne!(pixels[0], pixels[1]);
        let path = directory.join("localized-captions.afp");
        std::fs::write(&path, storage::project_bytes(&doc, &path).unwrap()).unwrap();
        let reopened = storage::open(&path).unwrap();
        let restored =
            wf::render_batch(&reopened, &wf::read(&reopened).unwrap().workflows[0]).unwrap();
        for (i, (_, output)) in restored.iter().enumerate() {
            assert_eq!(render::at_frame(output, 24).unwrap().pixels, pixels[i]);
        }
    }
    #[test]
    fn caption_node_publication_protects_sources_and_manual_changes() {
        let directory = std::env::temp_dir().join(format!("caption-nodes-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let source = doc.composition().id.clone();
        doc.composition_mut().width = 640;
        doc.composition_mut().height = 360;
        let track = captions::Track {
            cues: vec![captions::Cue {
                id: "cue-1".into(),
                start_ms: 500,
                end_ms: 1500,
                text: "Live source caption".into(),
            }],
            ..Default::default()
        };
        captions::store(&mut doc, &track).unwrap();
        let mut target = doc.composition().clone();
        target.id = "caption-target".into();
        target.layers.truncate(1);
        target.layers[0].id = "target-background".into();
        target.layers[0].visible = false;
        target.layer_order = vec!["target-background".into()];
        doc.compositions.push(target);
        editor::feature(&mut doc, "composition-instances.v1");
        let mut w = wf::new_workflow("caption-workflow", "Caption publishing");
        let mut input = wf::new_node(&w, "captions");
        wf::bind(&doc, &mut input, &source).unwrap();
        let input_id = input.id.clone();
        w.nodes.push(input);
        let mut style = wf::new_node(&w, "caption_style");
        style.caption_style.as_mut().unwrap().size = 24.;
        let style_id = style.id.clone();
        w.nodes.push(style);
        wf::connect(
            &mut w,
            &style_id,
            0,
            Some(wf::Link {
                node: input_id,
                port: "Captions".into(),
            }),
        )
        .unwrap();
        let mut output = wf::new_node(&w, "caption_publish");
        output.item = Some("caption-target".into());
        let output_id = output.id.clone();
        w.nodes.push(output);
        wf::connect(
            &mut w,
            &output_id,
            0,
            Some(wf::Link {
                node: style_id,
                port: "Captions".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![w.clone()],
            },
        )
        .unwrap();
        doc.validate().unwrap();
        let first = publish(&doc, &w, &output_id, &directory, false).unwrap();
        let saved = captions::read_for(&first, "caption-target").unwrap();
        let layer_id = saved.published["cue-1"].layer.id.clone();
        assert_eq!(first.compositions[0], doc.compositions[0]);
        assert_eq!(
            serde_json::to_value(captions::read_for(&first, &source).unwrap()).unwrap(),
            serde_json::to_value(&track).unwrap()
        );
        let mut corrected = first.clone();
        let mut source_track = track.clone();
        source_track.cues[0].text = "A corrected live caption".into();
        captions::store(&mut corrected, &source_track).unwrap();
        let updated = publish(&corrected, &w, &output_id, &directory, false).unwrap();
        let republished = captions::read_for(&updated, "caption-target").unwrap();
        assert_eq!(republished.published["cue-1"].layer.id, layer_id);
        assert_eq!(
            updated.compositions[1].layers.len(),
            first.compositions[1].layers.len()
        );
        let mut manual = updated.clone();
        manual.active_composition = Some("caption-target".into());
        let mut target_track = captions::read(&manual).unwrap();
        target_track.cues[0].text = "Manual target correction".into();
        captions::store(&mut manual, &target_track).unwrap();
        assert!(publish(&manual, &w, &output_id, &directory, false).is_err());
        assert!(publish(&manual, &w, &output_id, &directory, true).is_ok());
        let mut cycle = w.clone();
        cycle.nodes[0].item = Some("caption-target".into());
        cycle.nodes.last_mut().unwrap().item = Some(source.clone());
        assert!(publish(&updated, &cycle, &output_id, &directory, true)
            .unwrap_err()
            .contains("cycle"));
        let mut other = w.clone();
        other.id = "another-workflow".into();
        assert!(publish(&updated, &other, &output_id, &directory, true).is_err());
        w.nodes.last_mut().unwrap().item = Some(source.clone());
        assert!(publish(&updated, &w, &output_id, &directory, true).is_err());
        let mut rendered = updated.clone();
        rendered.active_composition = Some("caption-target".into());
        let image = render::at_frame(&rendered, 24).unwrap();
        let mut empty = doc.clone();
        empty.active_composition = Some("caption-target".into());
        assert_ne!(image.pixels, render::at_frame(&empty, 24).unwrap().pixels);
        assert_eq!(
            render::at_frame(&rendered, 0).unwrap().pixels,
            render::at_frame(&empty, 0).unwrap().pixels
        );
        let reopened: Document =
            serde_json::from_slice(&serde_json::to_vec(&rendered).unwrap()).unwrap();
        assert_eq!(
            image.pixels,
            render::at_frame(&reopened, 24).unwrap().pixels
        );
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, directory.clone());
        studio.replace_project(corrected.clone());
        studio.replace_project(updated);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, corrected);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
