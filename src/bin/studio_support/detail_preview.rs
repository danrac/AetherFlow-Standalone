use super::*;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub origin: [f64; 2],
    pub scale: f64,
    pub size: [u32; 2],
}
type Key = (u64, u64, i64);
type DetailResult = (
    Key,
    View,
    Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
);
#[derive(Default)]
pub struct State {
    pending: Option<mpsc::Receiver<DetailResult>>,
    pending_ticket: Option<(Key, View)>,
    pending_cancel: Option<Arc<AtomicBool>>,
    shown: Option<(Key, View, egui::TextureId)>,
    failed: Option<(Key, View)>,
    spatial_effect_scope: Option<((u64, u64, String), bool)>,
}
impl State {
    pub(super) fn cancel_pending(&mut self) {
        if let Some(cancel) = self.pending_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        self.pending = None;
        self.pending_ticket = None;
        // Existing cancel callers rely on clearing a stale failure so the same
        // frame/view can be requested again.
        self.failed = None;
    }

    fn suppress(&mut self) {
        self.cancel_pending();
        self.failed = None;
        self.shown = None;
    }

    fn has_spatial_effects(&mut self, doc: &Document, scope: (u64, u64)) -> bool {
        let identity=(scope.0,scope.1,doc.composition().id.clone());
        if let Some((cached_scope, has_spatial)) = &self.spatial_effect_scope {
            if cached_scope == &identity {
                return *has_spatial;
            }
        }
        let has_spatial = document_has_spatial_effects(doc);
        self.spatial_effect_scope = Some((identity, has_spatial));
        has_spatial
    }
}

fn effect_needs_authored_sampling(effect: &aetherflow_headless::document::Effect) -> bool {
    effect.enabled && aetherflow_headless::effects::spatial(effect)
}

/// Viewport rerendering changes the effect pixel grid. Conservatively suppress
/// detail when any composition layer or graph/workflow effect needs authored
/// pixel coordinates; this also covers nested compositions and workflow nodes.
fn document_has_spatial_effects(doc: &Document) -> bool {
    if aetherflow_headless::render::composition_requires_authored_mask_sampling(doc) {return true;}
    let composition_or_graph = doc.compositions.iter().any(|composition| {
        composition
            .layers
            .iter()
            .any(|layer| {
                // Shape feather is authored in composition pixels. Geometry
                // projection at display density does not change its radius.
                layer.edge_feather > 0.0 || layer.effects.iter().any(effect_needs_authored_sampling)
            })
            || aetherflow_headless::node_graph::get_for_composition(doc, &composition.id)
                .is_some_and(|graph| {
                    graph.enabled
                        && graph.nodes.iter().any(|node| {
                            node.effect
                                .as_ref()
                                .is_some_and(effect_needs_authored_sampling)
                        })
                })
    });
    composition_or_graph
        || aetherflow_headless::workflows::read(doc)
            .map(|book| {
                book.workflows.iter().any(|workflow| {
                    workflow.nodes.iter().any(|node| {
                        node.effect
                            .as_ref()
                            .is_some_and(effect_needs_authored_sampling)
                    })
                })
            })
            .unwrap_or(true)
}

fn detail_render_allowed(playing: bool, timeline_scrub: bool, has_spatial_effects: bool) -> bool {
    !playing && !timeline_scrub && !has_spatial_effects
}

fn detail_overlay_matches(
    shown: Option<&(Key, View, egui::TextureId)>,
    key: Key,
    view: View,
) -> bool {
    shown.is_some_and(|(shown_key, shown_view, _)| *shown_key == key && *shown_view == view)
}

impl Studio {
    pub(super) fn detail_preview_is_suppressed(&mut self, doc: &Document) -> bool {
        self.viewport_layout_for_document(doc) || self.viewport_hardware_for_document(doc) || !detail_render_allowed(
            self.playing,
            self.timeline_scrub,
            self.detail
                .has_spatial_effects(doc, (self.session.session_id(), self.session.revision())),
        )
    }

    pub(super) fn suppress_detail_preview(&mut self) {
        self.detail.suppress();
        let old = self.native_detail_preview.take();
        self.release_native_preview(old);
    }

    pub(super) fn detail_preview(
        &mut self,
        ui: &mut egui::Ui,
        _doc: &Document,
        origin: egui::Pos2,
        scale: f32,
        canvas: Rect,
    ) {
        if !detail_render_allowed(self.playing, self.timeline_scrub, false) {
            self.suppress_detail_preview();
            return;
        }
        if self.gpu_device_lost.is_some() {
            return;
        }
        let owned=self.session.shared_document();
        let doc=owned.as_ref();
        let (session,revision)=(self.session.session_id(),self.session.revision());
        if self.viewport_layout_for_document(doc)||self.viewport_hardware_for_document(doc){self.suppress_detail_preview();return;}
        let scope = (session, revision);
        if !detail_render_allowed(
            self.playing,
            self.timeline_scrub,
            self.detail.has_spatial_effects(doc, scope),
        ) {
            self.suppress_detail_preview();
            return;
        }
        if preview::divisor(self.ux.prefs.preview_divisor) > 1
            || scale <= 0.
            || !canvas.is_positive()
        {
            return;
        }
        let density = (scale * ui.ctx().pixels_per_point()) as f64;
        if density <= 1. {
            return;
        }
        let key = (session, revision, self.frame);
        let mut view = View {
            origin: [
                ((canvas.left() - origin.x) / scale) as f64,
                ((canvas.top() - origin.y) / scale) as f64,
            ],
            scale: density,
            size: [
                (canvas.width() * ui.ctx().pixels_per_point())
                    .ceil()
                    .clamp(1., 4096.) as u32,
                (canvas.height() * ui.ctx().pixels_per_point())
                    .ceil()
                    .clamp(1., 4096.) as u32,
            ],
        };
        let count = view.size[0] as f64 * view.size[1] as f64;
        if count > aetherflow_headless::document::MAX_PIXELS as f64 {
            let ratio = (aetherflow_headless::document::MAX_PIXELS as f64 / count).sqrt();
            view.scale *= ratio;
            view.size = view
                .size
                .map(|v| ((v as f64 * ratio).floor() as u32).max(1));
        }
        if let Some(rx) = &self.detail.pending {
            match rx.try_recv() {
                Ok((k, v, result)) => {
                    self.detail.pending = None;
                    self.detail.pending_ticket = None;
                    self.detail.pending_cancel = None;
                    if k == key && v == view {
                        match result {
                            Ok(image) => match self.present_detail_preview_gpu(image) {
                                Ok(texture) => self.detail.shown = Some((k, v, texture)),
                                Err(error) => {
                                    self.detail.failed = Some((k, v));
                                    self.status = error;
                                }
                            },
                            Err(e) => {
                                self.detail.failed = Some((k, v));
                                self.status = e;
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.detail.pending = None;
                    self.detail.pending_ticket = None;
                    self.detail.pending_cancel = None;
                }
                Err(_) => (),
            }
        }
        if let Some((_, v, texture)) = &self.detail.shown {
            if detail_overlay_matches(self.detail.shown.as_ref(), key, view) {
                let min = origin + egui::vec2(v.origin[0] as f32, v.origin[1] as f32) * scale;
                let size =
                    egui::vec2(v.size[0] as f32, v.size[1] as f32) * (scale / v.scale as f32);
                let target=Rect::from_min_size(min,size);
                let full=Rect::from_min_size(origin,egui::vec2(doc.composition().width as f32,doc.composition().height as f32)*scale);
                let painter=ui.painter().with_clip_rect(canvas.intersect(target));
                view_navigation::paint_backdrop(&painter,full,view_navigation::backdrop(self.viewer_checker,project_properties::background(doc)));
                painter.image(
                    *texture,
                    target,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
        }
        let ready = detail_overlay_matches(self.detail.shown.as_ref(), key, view);
        let ticket = (key, view);
        if self
            .detail
            .pending_ticket
            .as_ref()
            .is_some_and(|pending| *pending != ticket)
        {
            if let Some(cancel) = self.detail.pending_cancel.take() {
                cancel.store(true, Ordering::Release);
            }
            self.detail.pending = None;
            self.detail.pending_ticket = None;
        }
        if !ready && self.detail.pending.is_none() && self.detail.failed != Some((key, view)) {
            let (tx, rx) = mpsc::sync_channel(1);
            self.detail.pending = Some(rx);
            self.detail.pending_ticket = Some(ticket);
            let cancel = Arc::new(AtomicBool::new(false));
            self.detail.pending_cancel = Some(cancel.clone());
            let d = owned.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let cancelled = || cancel.load(Ordering::Acquire);
                let result = (|| -> Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
                    let t =
                        evaluate::frame_time(d.composition(), key.2).map_err(|e| e.to_string())?;
                    let frame = render::viewport_gpu_cancelable(
                        &d,
                        t,
                        view.origin,
                        view.scale,
                        view.size,
                        &cancelled,
                    )
                    .map_err(|e| e.to_string())?;
                    aetherflow_headless::gpu_display::prepare_viewer_sized_with_tone(
                        &frame, frame.width(),frame.height(),
                        aetherflow_headless::color_finishing::proof(&d,&d.composition().id),aetherflow_headless::color_finishing::display_tone(&d),
                        &cancelled,
                    )
                    .map(Arc::new)
                    .map_err(|e| e.to_string())
                })();
                let _ = tx.send((key, view, result));
                ctx.request_repaint();
            });
        }
        if self.detail.pending.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aetherflow_headless::editor;

    fn test_view(origin: [f64; 2], scale: f64, size: [u32; 2]) -> View {
        View {
            origin,
            scale,
            size,
        }
    }

    fn document_with_effect(effect: aetherflow_headless::document::Effect) -> Document {
        let mut doc = editor::blank();
        doc.composition_mut().layers[0].effects.push(effect);
        doc
    }

    #[test]
    fn filtered_mask_detail_guard_tracks_active_comp_and_animated_base_zero() {
        let mut doc=editor::blank();
        for feature in ["shape-masks.v1","mask-feather-axes.v1","mask-identities.v1","animated-masks.v1"]{
            editor::feature(&mut doc,feature);
        }
        let original=doc.composition().id.clone();
        let mut other=doc.composition().clone();
        other.id="unfiltered".into();other.layers[0].id="unfiltered-solid".into();
        other.layer_order=vec![other.layers[0].id.clone()];
        doc.compositions.push(other);
        let layer=&mut doc.composition_mut().layers[0];
        layer.masks=serde_json::from_value(serde_json::json!([
            {"id":"fade","shape":{"kind":"rectangle","points":[[10.,10.],[100.,100.]]},
                "mode":"add","enabled":true,"inverted":false,"feather":0.,"featherY":0.}
        ])).unwrap();
        layer.tracks=serde_json::from_value(serde_json::json!([
            {"property":"mask/fade/featherY","interpolation":"linear","keys":[
            {"time":Time::new(0,1).unwrap(),"value":0.},{"time":Time::new(1,1).unwrap(),"value":10.}]}
        ])).unwrap();
        assert!(document_has_spatial_effects(&doc));
        let mut state=State::default();
        assert!(state.has_spatial_effects(&doc,(1,2)));
        doc.active_composition=Some("unfiltered".into());
        assert!(!state.has_spatial_effects(&doc,(1,2)),"active comp is part of detail eligibility cache");
        doc.active_composition=Some(original);
        doc.composition_mut().layers[0].masks[0].enabled=false;
        assert!(!state.has_spatial_effects(&doc,(1,3)),"disabled mask must not block detail");
        doc.composition_mut().layers[0].masks[0].enabled=true;
        doc.composition_mut().layers[0].tracks.clear();
        assert!(!state.has_spatial_effects(&doc,(1,4)),"zero-width unfiltered path keeps detail");
        doc.composition_mut().layers[0].masks[0].feather_y=Some(8.);
        assert!(state.has_spatial_effects(&doc,(1,5)));
        assert!(!detail_render_allowed(false,false,state.has_spatial_effects(&doc,(1,5))));
        assert!(!detail_render_allowed(true,false,state.has_spatial_effects(&doc,(1,5))));
    }

    fn call_detail_preview(studio: &mut Studio, doc: &Document) -> bool {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(2.0);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(640.0, 360.0),
                )),
                ..Default::default()
            },
            |ui| {
                studio.detail_preview(
                    ui,
                    doc,
                    egui::Pos2::ZERO,
                    1.0,
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, 360.0)),
                );
            },
        );
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        let draws_fake_detail = primitives.iter().any(|clipped| {
            matches!(
                &clipped.primitive,
                egui::epaint::Primitive::Mesh(mesh)
                    if mesh.texture_id == egui::TextureId::Managed(42)
            )
        });
        output.textures_delta.clear();
        draws_fake_detail
    }

    #[test]
    fn cancel_pending_preserves_failure_reset_semantics() {
        let (sender, receiver) = mpsc::sync_channel::<DetailResult>(1);
        let key = (7, 11, 80);
        let view = test_view([0.0, 0.0], 2.0, [1280, 720]);
        let cancel = Arc::new(AtomicBool::new(false));
        let mut state = State {
            pending: Some(receiver),
            pending_ticket: Some((key, view)),
            pending_cancel: Some(cancel.clone()),
            shown: None,
            failed: Some((key, view)),
            spatial_effect_scope: None,
        };
        state.cancel_pending();
        assert!(cancel.load(Ordering::Acquire));
        assert!(state.pending.is_none());
        assert!(state.pending_ticket.is_none());
        assert!(state.pending_cancel.is_none());
        assert!(state.failed.is_none());
        assert!(sender.send((key, view, Err("late result".into()))).is_err());
    }

    #[test]
    fn suppression_cancels_pending_and_clears_overlay_metadata() {
        let (sender, receiver) = mpsc::sync_channel::<DetailResult>(1);
        let key = (7, 11, 80);
        let view = test_view([0.0, 0.0], 2.0, [1280, 720]);
        let cancel = Arc::new(AtomicBool::new(false));
        let mut state = State {
            pending: Some(receiver),
            pending_ticket: Some((key, view)),
            pending_cancel: Some(cancel.clone()),
            shown: Some((key, view, egui::TextureId::Managed(42))),
            failed: Some((key, view)),
            spatial_effect_scope: None,
        };
        state.suppress();
        assert!(cancel.load(Ordering::Acquire));
        assert!(state.pending.is_none());
        assert!(state.pending_ticket.is_none());
        assert!(state.pending_cancel.is_none());
        assert!(state.shown.is_none());
        assert!(state.failed.is_none());
        assert!(!detail_overlay_matches(state.shown.as_ref(), key, view));
        assert!(sender
            .send((key, view, Err("late detail result".into())))
            .is_err());
    }

    #[test]
    fn playing_studio_detail_preview_cancels_without_overlay_mesh_or_new_request() {
        let (render_tx, _) = mpsc::sync_channel(1);
        let (_, render_rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(render_tx, render_rx, std::env::temp_dir());
        studio.playing = true;
        let (sender, receiver) = mpsc::sync_channel::<DetailResult>(1);
        let key = (7, 11, 80);
        let view = test_view([0.0, 0.0], 2.0, [1280, 720]);
        let cancel = Arc::new(AtomicBool::new(false));
        studio.detail.pending = Some(receiver);
        studio.detail.pending_ticket = Some((key, view));
        studio.detail.pending_cancel = Some(cancel.clone());
        studio.detail.shown = Some((key, view, egui::TextureId::Managed(42)));
        studio.detail.failed = Some((key, view));

        let doc = editor::blank();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(640.0, 360.0),
                )),
                ..Default::default()
            },
            |ui| {
                studio.detail_preview(
                    ui,
                    &doc,
                    egui::Pos2::ZERO,
                    1.0,
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, 360.0)),
                );
            },
        );

        assert!(cancel.load(Ordering::Acquire));
        assert!(studio.detail.pending.is_none());
        assert!(studio.detail.pending_ticket.is_none());
        assert!(studio.detail.pending_cancel.is_none());
        assert!(studio.detail.shown.is_none());
        assert!(studio.detail.failed.is_none());
        assert!(sender
            .send((key, view, Err("late detail result".into())))
            .is_err());
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        assert!(!primitives.iter().any(|clipped| {
            matches!(
                &clipped.primitive,
                egui::epaint::Primitive::Mesh(mesh)
                    if mesh.texture_id == egui::TextureId::Managed(42)
            )
        }));
        output.textures_delta.clear();
    }

    #[test]
    fn timeline_scrub_studio_detail_preview_cancels_without_overlay_or_new_request() {
        let (render_tx, _) = mpsc::sync_channel(1);
        let (_, render_rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(render_tx, render_rx, std::env::temp_dir());
        studio.timeline_scrub = true;
        let (sender, receiver) = mpsc::sync_channel::<DetailResult>(1);
        let key = (7, 11, 80);
        let view = test_view([0.0, 0.0], 2.0, [1280, 720]);
        let cancel = Arc::new(AtomicBool::new(false));
        studio.detail.pending = Some(receiver);
        studio.detail.pending_ticket = Some((key, view));
        studio.detail.pending_cancel = Some(cancel.clone());
        studio.detail.shown = Some((key, view, egui::TextureId::Managed(42)));
        studio.detail.failed = Some((key, view));

        assert!(!call_detail_preview(&mut studio, &editor::blank()));
        assert!(cancel.load(Ordering::Acquire));
        assert!(studio.detail.pending.is_none());
        assert!(studio.detail.pending_ticket.is_none());
        assert!(studio.detail.pending_cancel.is_none());
        assert!(studio.detail.shown.is_none());
        assert!(sender
            .send((key, view, Err("late detail result".into())))
            .is_err());
    }

    #[test]
    fn paused_legacy_canonical_nested_graph_and_workflow_effects_suppress_detail_callback() {
        let legacy = aetherflow_headless::effects::default_effect("turbulence_noise");
        let mut canonical = legacy.clone();
        canonical.kind = "com.aetherflow.builtin.turbulence-noise".into();
        // The canonical ID is intentionally uninstalled in this test closure;
        // verify the fail-closed document scan without enabling its package.
        assert!(document_has_spatial_effects(&document_with_effect(
            canonical
        )));
        let mut nested_doc = editor::blank();
        let mut nested = nested_doc.composition().clone();
        nested.id = "nested-detail-ui-test".into();
        nested.name = "Nested detail UI test".into();
        for (index, layer) in nested.layers.iter_mut().enumerate() {
            layer.id = format!("nested-detail-layer-{index}");
        }
        nested.layer_order = nested.layers.iter().map(|layer| layer.id.clone()).collect();
        nested.layers[0].effects.push(legacy.clone());
        nested_doc.compositions.push(nested);

        let mut graph_doc = editor::blank();
        let mut graph = aetherflow_headless::node_graph::Graph {
            enabled: true,
            nodes: vec![],
        };
        let mut source = aetherflow_headless::node_graph::new_node(&graph, "source");
        source.layer = Some(graph_doc.composition().layers[0].id.clone());
        let source_id = source.id.clone();
        graph.nodes.push(source);
        let mut graph_node = aetherflow_headless::node_graph::new_node(&graph, "effect");
        graph_node.effect = Some(legacy.clone());
        graph_node.source = Some(source_id);
        let effect_id = graph_node.id.clone();
        graph.nodes.push(graph_node);
        let mut output = aetherflow_headless::node_graph::new_node(&graph, "output");
        output.source = Some(effect_id);
        graph.nodes.push(output);
        let composition_id = graph_doc.composition().id.clone();
        aetherflow_headless::node_graph::store_for_composition(
            &mut graph_doc,
            &composition_id,
            &graph,
        );

        let mut workflow_doc = editor::blank();
        let mut workflow = aetherflow_headless::workflows::new_workflow(
            "detail-ui-test-workflow",
            "Detail UI test workflow",
        );
        let mut workflow_node = aetherflow_headless::workflows::new_node(
            &workflow,
            "effect:com.aetherflow.builtin.turbulence-noise",
        );
        workflow_node.effect = Some(legacy.clone());
        workflow.nodes.push(workflow_node);
        workflow_doc.extensions.insert(
            aetherflow_headless::workflows::EXT.into(),
            serde_json::to_value(aetherflow_headless::workflows::Book {
                version: 1,
                workflows: vec![workflow],
            })
            .unwrap(),
        );
        assert!(aetherflow_headless::workflows::read(&workflow_doc).is_ok());

        let docs = [
            document_with_effect(legacy),
            nested_doc,
            graph_doc,
            workflow_doc,
        ];
        for mut doc in docs {
            aetherflow_headless::editor::feature(&mut doc, "color-effects.v1");
            aetherflow_headless::editor::feature(&mut doc, "image-effects.v1");
            aetherflow_headless::editor::feature(&mut doc, "composition-instances.v1");
            aetherflow_headless::editor::feature(&mut doc, "workflows.v1");
            assert!(document_has_spatial_effects(&doc));
            assert!(!detail_render_allowed(
                false,
                false,
                document_has_spatial_effects(&doc),
            ));
            let (render_tx, _) = mpsc::sync_channel(1);
            let (_, render_rx) = mpsc::sync_channel(1);
            let mut studio = Studio::from_parts(render_tx, render_rx, std::env::temp_dir());
            studio.session = Session::new(doc.clone()).expect("spatial test session");
            studio.frame = 80;
            let snapshot = studio.session.snapshot();
            let key = (snapshot.session_id, snapshot.revision, studio.frame);
            let view = test_view([0.0, 0.0], 2.0, [1280, 720]);
            let (sender, receiver) = mpsc::sync_channel::<DetailResult>(1);
            let cancel = Arc::new(AtomicBool::new(false));
            studio.detail.pending = Some(receiver);
            studio.detail.pending_ticket = Some((key, view));
            studio.detail.pending_cancel = Some(cancel.clone());
            studio.detail.shown = Some((key, view, egui::TextureId::Managed(42)));

            assert!(!call_detail_preview(&mut studio, &doc));
            assert!(cancel.load(Ordering::Acquire));
            assert!(studio.detail.pending.is_none());
            assert!(studio.detail.shown.is_none());
            assert!(sender
                .send((key, view, Err("late detail result".into())))
                .is_err());
        }
    }

    #[test]
    fn paused_plain_and_color_only_documents_keep_matching_detail_overlay_eligible() {
        let docs = [
            editor::blank(),
            document_with_effect(aetherflow_headless::effects::default_effect(
                "studio.aetherflow.levels",
            )),
        ];
        for mut doc in docs {
            aetherflow_headless::editor::feature(&mut doc, "color-effects.v1");
            aetherflow_headless::editor::feature(&mut doc, "image-effects.v1");
            assert!(!document_has_spatial_effects(&doc));
            assert!(detail_render_allowed(
                false,
                false,
                document_has_spatial_effects(&doc),
            ));
            let (render_tx, _) = mpsc::sync_channel(1);
            let (_, render_rx) = mpsc::sync_channel(1);
            let mut studio = Studio::from_parts(render_tx, render_rx, std::env::temp_dir());
            studio.session = Session::new(doc.clone()).expect("nonspatial test session");
            studio.frame = 80;
            let snapshot = studio.session.snapshot();
            let key = (snapshot.session_id, snapshot.revision, studio.frame);
            let view = test_view([0.0, 0.0], 2.0, [1280, 720]);
            studio.detail.shown = Some((key, view, egui::TextureId::Managed(42)));
            // Prevent a worker from starting if a future code change stops the
            // ready check; this test only verifies the current overlay route.
            studio.detail.failed = Some((key, view));
            assert!(call_detail_preview(&mut studio, &doc));
            assert!(studio.detail.pending.is_none());
        }
    }

    #[test]
    fn paused_detail_preview_does_not_draw_a_different_view_overlay() {
        let (render_tx, _) = mpsc::sync_channel(1);
        let (_, render_rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(render_tx, render_rx, std::env::temp_dir());
        let doc = editor::blank();
        let snapshot = studio.session.snapshot();
        let key = (snapshot.session_id, snapshot.revision, studio.frame);
        let wanted_view = test_view([0.0, 0.0], 2.0, [1280, 720]);
        studio.detail.shown = Some((
            key,
            test_view([1.0, 0.0], 2.0, [1280, 720]),
            egui::TextureId::Managed(42),
        ));
        // Suppress a new worker request while exercising the real overlay check.
        studio.detail.failed = Some((key, wanted_view));

        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(2.0);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(640.0, 360.0),
                )),
                ..Default::default()
            },
            |ui| {
                studio.detail_preview(
                    ui,
                    &doc,
                    egui::Pos2::ZERO,
                    1.0,
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, 360.0)),
                );
            },
        );
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        assert!(!primitives.iter().any(|clipped| {
            matches!(
                &clipped.primitive,
                egui::epaint::Primitive::Mesh(mesh)
                    if mesh.texture_id == egui::TextureId::Managed(42)
            )
        }));
        assert!(studio.detail.pending.is_none());
        output.textures_delta.clear();
    }

    #[test]
    #[ignore = "requires native Metal to verify release of an owner without shown metadata"]
    fn suppression_releases_native_detail_owner_even_when_shown_metadata_is_absent() {
        let context = aetherflow_headless::gpu_context::shared().expect("native GPU context");
        let baseline = context.logical_texture_usage().unwrap().current_bytes;
        let output = aetherflow_headless::gpu_display::prepare_static_ui_rgba8(
            &[80, 120, 200, 255],
            1,
            1,
            4,
            &|| false,
        )
        .expect("small test display owner");
        assert!(context.logical_texture_usage().unwrap().current_bytes > baseline);
        let (render_tx, _) = mpsc::sync_channel(1);
        let (_, render_rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(render_tx, render_rx, std::env::temp_dir());
        studio.native_detail_preview = Some(NativePreviewTexture {
            id: egui::TextureId::Managed(42),
            output: Arc::new(output),
        });
        assert!(studio.detail.shown.is_none());

        studio.suppress_detail_preview();

        assert!(studio.native_detail_preview.is_none());
        assert_eq!(
            context.logical_texture_usage().unwrap().current_bytes,
            baseline,
            "suppression drops the native detail image owner independently of its UI metadata"
        );
    }

    #[test]
    fn detail_overlay_requires_matching_frame_key_and_view() {
        let key = (7, 11, 80);
        let view = test_view([2.0, 3.0], 2.0, [1280, 720]);
        let shown = Some((key, view, egui::TextureId::Managed(42)));
        assert!(detail_overlay_matches(shown.as_ref(), key, view));
        assert!(!detail_overlay_matches(shown.as_ref(), (7, 11, 81), view));
        assert!(!detail_overlay_matches(
            shown.as_ref(),
            key,
            test_view([2.0, 3.0], 1.5, [960, 540]),
        ));
    }

    #[test]
    fn feathered_shape_uses_authored_preview_in_both_paused_and_playing_views() {
        let mut doc = editor::blank();
        let layer = &mut doc.composition_mut().layers[0];
        layer.shape = Some(aetherflow_headless::document::Shape {
            kind: "ellipse".into(),
            points: vec![[0., 0.], [100., 100.]],
        });
        assert!(!document_has_spatial_effects(&doc));
        doc.composition_mut().layers[0].edge_feather = 25.;
        let requires_authored_sampling = document_has_spatial_effects(&doc);
        assert!(requires_authored_sampling);
        assert!(!detail_render_allowed(false, false, requires_authored_sampling));
        assert!(!detail_render_allowed(true, false, requires_authored_sampling));
    }

    #[test]
    fn playback_and_spatial_effects_keep_authored_base_preview_selected() {
        assert!(!detail_render_allowed(true, false, false));
        assert!(!detail_render_allowed(false, true, false));
        assert!(!detail_render_allowed(false, false, true));
        assert!(detail_render_allowed(false, false, false));

        let canonical =
            aetherflow_headless::effects::default_effect("com.aetherflow.builtin.turbulence-noise");
        let spatial_doc = document_with_effect(canonical);
        let color_doc = document_with_effect(aetherflow_headless::effects::default_effect(
            "studio.aetherflow.levels",
        ));
        assert!(document_has_spatial_effects(&spatial_doc));
        assert!(!detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&spatial_doc),
        ));
        assert!(!document_has_spatial_effects(&color_doc));
        assert!(detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&color_doc),
        ));
        assert!(
            detail_render_allowed(false, false, false),
            "plain geometry remains eligible"
        );
    }

    #[test]
    fn authored_grid_gate_covers_fresh_layer_nested_graph_and_workflow_documents() {
        let canonical =
            aetherflow_headless::effects::default_effect("com.aetherflow.builtin.turbulence-noise");
        let legacy = aetherflow_headless::effects::default_effect("turbulence_noise");
        assert!(effect_needs_authored_sampling(&canonical));
        assert!(effect_needs_authored_sampling(&legacy));
        assert!(!effect_needs_authored_sampling(
            &aetherflow_headless::effects::default_effect("studio.aetherflow.levels")
        ));
        let mut disabled = canonical.clone();
        disabled.enabled = false;
        assert!(!effect_needs_authored_sampling(&disabled));

        let layer_doc = document_with_effect(canonical.clone());
        assert!(document_has_spatial_effects(&layer_doc));
        assert!(!detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&layer_doc)
        ));
        let disabled_layer_doc = document_with_effect(disabled.clone());
        assert!(!document_has_spatial_effects(&disabled_layer_doc));
        assert!(detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&disabled_layer_doc),
        ));
        let legacy_doc = document_with_effect(legacy);
        assert!(document_has_spatial_effects(&legacy_doc));
        assert!(!detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&legacy_doc)
        ));

        let mut nested_doc = editor::blank();
        let mut nested = nested_doc.composition().clone();
        nested.id = "nested-detail-test".into();
        nested.name = "Nested detail test".into();
        nested.layers[0].effects.push(canonical.clone());
        nested_doc.compositions.push(nested);
        assert!(document_has_spatial_effects(&nested_doc));
        assert!(!detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&nested_doc),
        ));

        let mut graph_doc = editor::blank();
        let mut graph = aetherflow_headless::node_graph::Graph {
            enabled: true,
            nodes: vec![],
        };
        let mut graph_effect = aetherflow_headless::node_graph::new_node(&graph, "effect");
        graph_effect.effect = Some(canonical.clone());
        graph.nodes.push(graph_effect);
        let composition_id = graph_doc.composition().id.clone();
        aetherflow_headless::node_graph::store_for_composition(
            &mut graph_doc,
            &composition_id,
            &graph,
        );
        assert!(document_has_spatial_effects(&graph_doc));
        assert!(!detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&graph_doc),
        ));

        let mut disabled_graph_doc = editor::blank();
        let mut disabled_graph = aetherflow_headless::node_graph::Graph {
            enabled: false,
            nodes: vec![],
        };
        let mut disabled_graph_effect =
            aetherflow_headless::node_graph::new_node(&disabled_graph, "effect");
        disabled_graph_effect.effect = Some(canonical.clone());
        disabled_graph.nodes.push(disabled_graph_effect);
        let composition_id = disabled_graph_doc.composition().id.clone();
        aetherflow_headless::node_graph::store_for_composition(
            &mut disabled_graph_doc,
            &composition_id,
            &disabled_graph,
        );
        assert!(!document_has_spatial_effects(&disabled_graph_doc));
        assert!(detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&disabled_graph_doc),
        ));

        let mut workflow_doc = editor::blank();
        let mut workflow = aetherflow_headless::workflows::new_workflow(
            "detail-test-workflow",
            "Detail test workflow",
        );
        let mut workflow_effect = aetherflow_headless::workflows::new_node(
            &workflow,
            "effect:com.aetherflow.builtin.turbulence-noise",
        );
        workflow_effect.effect = Some(canonical.clone());
        workflow.nodes.push(workflow_effect);
        workflow_doc.extensions.insert(
            aetherflow_headless::workflows::EXT.into(),
            serde_json::to_value(aetherflow_headless::workflows::Book {
                version: 1,
                workflows: vec![workflow],
            })
            .unwrap(),
        );
        assert!(aetherflow_headless::workflows::read(&workflow_doc).is_ok());
        assert!(document_has_spatial_effects(&workflow_doc));
        assert!(!detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&workflow_doc),
        ));

        let mut disabled_workflow_doc = editor::blank();
        let mut workflow = aetherflow_headless::workflows::new_workflow(
            "disabled-detail-test-workflow",
            "Disabled detail test workflow",
        );
        let mut workflow_effect = aetherflow_headless::workflows::new_node(
            &workflow,
            "effect:com.aetherflow.builtin.turbulence-noise",
        );
        workflow_effect.effect = Some(disabled);
        workflow.nodes.push(workflow_effect);
        disabled_workflow_doc.extensions.insert(
            aetherflow_headless::workflows::EXT.into(),
            serde_json::to_value(aetherflow_headless::workflows::Book {
                version: 1,
                workflows: vec![workflow],
            })
            .unwrap(),
        );
        assert!(aetherflow_headless::workflows::read(&disabled_workflow_doc).is_ok());
        assert!(!document_has_spatial_effects(&disabled_workflow_doc));
        assert!(detail_render_allowed(
            false,
            false,
            document_has_spatial_effects(&disabled_workflow_doc),
        ));
    }
}
