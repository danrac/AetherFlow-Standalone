use super::*;
#[cfg(test)]
use aetherflow_headless::media;
use aetherflow_headless::{document::LayerTiming, tracking};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct State {
    pub open: bool,
    job: Option<Job>,
    cuts: Vec<i64>,
    source: Option<(u64, u64, String)>,
    threshold: f64,
    precomp: bool,
    message: String,
}
struct Job {
    cancel: Arc<AtomicBool>,
    progress: Arc<std::sync::atomic::AtomicUsize>,
    rx: mpsc::Receiver<Result<Vec<i64>, String>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
// CPU oracle retained for named tests; production analysis uses ShotAnalysisSession on the GPU.
#[cfg(test)]
fn signature(r: &media::Raster) -> Vec<[f64; 3]> {
    (0..36)
        .flat_map(|y| {
            (0..64).map(move |x| {
                let px = ((2 * x + 1) * r.width as usize / 128).min(r.width as usize - 1);
                let py = ((2 * y + 1) * r.height as usize / 72).min(r.height as usize - 1);
                let i = (py * r.width as usize + px) * 4;
                [
                    r.rgba[i] as f64 / 255.,
                    r.rgba[i + 1] as f64 / 255.,
                    r.rgba[i + 2] as f64 / 255.,
                ]
            })
        })
        .collect()
}
#[cfg(test)]
fn is_cut(a: &[[f64; 3]], b: &[[f64; 3]], threshold: f64) -> bool {
    let differences: Vec<_> = a
        .iter()
        .zip(b)
        .map(|(a, b)| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f64>() / 3.)
        .collect();
    differences.iter().sum::<f64>() / differences.len() as f64 > threshold
        && differences.iter().filter(|v| **v > threshold).count() * 2 > differences.len()
}
fn split_document(
    doc: &Document,
    ids: &BTreeSet<String>,
    cuts: &[i64],
    precomp: bool,
) -> Result<Document, String> {
    let mut next = doc.clone();
    let mut pieces = Vec::new();
    for id in ids {
        let original = doc
            .composition()
            .layers
            .iter()
            .find(|l| &l.id == id)
            .ok_or("Layer no longer exists")?;
        let (a, b) = editor::clip_frames(doc, original);
        let cuts: BTreeSet<_> = cuts
            .iter()
            .copied()
            .filter(|f| (*f as f64) > a && (*f as f64) < b)
            .collect();
        if cuts.is_empty() {
            continue;
        }
        let bridges = aetherflow_headless::workflows::timeline_bridges(doc)?;
        if bridges.bridges.iter().any(|bridge| {
            bridge.target_composition == doc.composition().id && (bridge.layer_id == *id||bridge.native_spatial_members.iter().any(|m|m.layer==*id)||bridge.native_lights.iter().any(|m|m.layer==*id))
        }) {
            return Err(
                "Disconnect the linked workflow output before splitting or pre-composing it".into(),
            );
        }
        if original.effects.iter().any(|e| e.kind == "roto_brush") || original.camera.is_some() {
            return Err("Render Roto footage first; splitting Roto subjects or cameras is not supported yet".into());
        }
        let timing = original.timing.clone().unwrap_or(LayerTiming {
            start: Time::new(0, 1).unwrap(),
            in_point: Time::new(0, 1).unwrap(),
            out_point: doc.composition().duration,
        });
        let mut edges = vec![timing.in_point];
        for frame in cuts {
            edges.push(evaluate::frame_time(doc.composition(), frame).map_err(|e| e.to_string())?);
        }
        edges.push(timing.out_point);
        let index = next
            .composition()
            .layer_order
            .iter()
            .position(|l| l == id)
            .unwrap();
        next.composition_mut().layers.retain(|l| &l.id != id);
        next.composition_mut().layer_order.retain(|l| l != id);
        for (i, pair) in edges.windows(2).enumerate() {
            let mut layer = original.clone();
            layer.id = if i == 0 {
                id.clone()
            } else {
                editor::unique_layer_id(&next)
            };
            layer.name = format!("{} · {}", original.name, i + 1);
            layer.timing = Some(LayerTiming {
                start: timing.start,
                in_point: pair[0],
                out_point: pair[1],
            });
            if let Some(link) = parenting::link(doc, id) {
                next.extensions.get_mut(parenting::EXT).unwrap()[&layer.id] =
                    serde_json::to_value(link).unwrap();
            }
            aetherflow_headless::footage_time::copy_frame_mix(doc,&mut next,id,&layer.id);
            pieces.push(layer.id.clone());
            next.composition_mut()
                .layer_order
                .insert(index + i, layer.id.clone());
            next.composition_mut().layers.push(layer);
        }
    }
    if pieces.is_empty() {
        return Err("Place the playhead inside a selected layer, or detect cuts first".into());
    }
    editor::feature(&mut next, "layer-timing.v1");
    if precomp {
        for id in pieces {
            let name = next
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .name
                .clone();
            let (instance, command) = authoring::precompose(&next, &BTreeSet::from([id]))?;
            let Command::ReplaceDocument { document } = command else {
                unreachable!()
            };
            next = document;
            let source = next
                .composition()
                .layers
                .iter()
                .find(|l| l.id == instance)
                .unwrap()
                .source
                .clone()
                .unwrap();
            next.compositions
                .iter_mut()
                .find(|c| c.id == source)
                .unwrap()
                .name = name;
        }
    }
    next.validate().map_err(|e| e.to_string())?;
    Ok(next)
}
impl Studio {
    pub(super) fn split_selected(&mut self) {
        if !self.flush_fields() {
            return;
        }
        match split_document(
            &self.session.snapshot().document,
            &self.selected_ids(),
            &[self.frame],
            false,
        ) {
            Ok(doc) => {
                self.replace_project(doc);
                self.status =
                    "Split selected layers at playhead · Undo restores the original".into();
            }
            Err(e) => self.status = e,
        }
    }
    fn start_shot_analysis(&mut self, ctx: &egui::Context) {
        let snap = self.session.snapshot();
        let id = self.selected.clone();
        let Some(layer) = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
        else {
            return;
        };
        let Some(item) = layer
            .source
            .as_ref()
            .and_then(|id| {
                snap.document
                    .assets
                    .iter()
                    .find(|a| &a.id == id && a.kind == "video")
            })
            .cloned()
        else {
            self.shots.message = "Select one video layer".into();
            return;
        };
        let (first, last) = editor::clip_frames(&snap.document, layer);
        let (first, last) = (first.ceil() as i64, last.ceil() as i64);
        if last - first > 10000 {
            self.shots.message = "Trim the layer to 10,000 frames or fewer per analysis".into();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel();
        let stop = cancel.clone();
        let done = progress.clone();
        let context = ctx.clone();
        self.shots.source = Some((snap.session_id, snap.revision, id.clone()));
        self.shots.cuts.clear();
        self.shots.message = "Analyzing source frames…".into();
        let threshold = self.shots.threshold;
        std::thread::spawn(move || {
            let result = (|| {
                let mut analysis =
                    aetherflow_headless::gpu_shot_analysis::ShotAnalysisSession::default();
                let mut cuts = Vec::new();
                for frame in first..last {
                    if stop.load(Ordering::Acquire) {
                        return Err("Analysis cancelled".into());
                    }
                    let t = tracking::source_time(&snap.document, &id, frame)
                        .map_err(|e| e.to_string())?;
                    let (stats, identity) = analysis
                        .analyze_frame(&item, t, threshold, &stop)
                        .map_err(|e| e.to_string())?;
                    if identity.requested != t {
                        return Err(
                            "GPU shot analysis returned a different requested source time".into(),
                        );
                    }
                    if stats.is_some_and(|result| result.is_cut) {
                        cuts.push(frame);
                    }
                    done.store((frame - first + 1) as usize, Ordering::Release);
                    context.request_repaint();
                }
                Ok(cuts)
            })();
            let _ = tx.send(result);
            context.request_repaint();
        });
        self.shots.job = Some(Job {
            cancel,
            progress,
            rx,
        });
    }
    pub(super) fn shot_window(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.shots.job {
            let snap = self.session.snapshot();
            if !self
                .shots
                .source
                .as_ref()
                .is_some_and(|(s, r, _)| *s == snap.session_id && *r == snap.revision)
            {
                job.cancel.store(true, Ordering::Release);
                self.shots.job = None;
                self.shots.source = None;
                self.shots.message = "Project changed; analyze again".into();
            } else {
                match job.rx.try_recv() {
                    Ok(result) => {
                        self.shots.job = None;
                        match result {
                            Ok(cuts) => {
                                self.shots.message = format!(
                                    "{} candidate cuts · review before applying",
                                    cuts.len()
                                );
                                self.shots.cuts = cuts;
                            }
                            Err(e) => self.shots.message = e,
                        }
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.shots.job = None;
                        self.shots.message = "Analysis worker stopped".into();
                    }
                    Err(_) => ctx.request_repaint_after(Duration::from_millis(100)),
                }
            }
        }
        if !self.shots.open {
            return;
        }
        if self.shots.threshold == 0. {
            self.shots.threshold = 0.25;
        }
        let mut open = true;
        egui::Window::new("Detect Shot Changes").open(&mut open).resizable(true).show(ctx,|ui| {
            ui.label("Abrupt cuts · analyzes original footage within the selected layer's trim");
            ui.add_enabled_ui(self.shots.job.is_none(), |ui| {
                icons::property_row(ui, "Difference threshold", |ui| {
                    ui.add(icons::Number::new(&mut self.shots.threshold).range(0.05..=0.8).speed(0.01));
                });
            });
            ui.small("Lower values detect more changes. Flashes and fast camera moves may produce extra cuts; dissolves may be missed.");
            if ui.add_enabled(self.shots.job.is_none(),egui::Button::new("Analyze selected video")).clicked(){self.start_shot_analysis(ctx);}
            if let Some(job)=&self.shots.job {ui.label(format!("{} frames analyzed",job.progress.load(Ordering::Acquire)));if ui.button("Stop").clicked(){job.cancel.store(true,Ordering::Release);}}
            ui.label(&self.shots.message);
            let mut remove=None;
            egui::ScrollArea::vertical().max_height(180.).show(ui,|ui|{for (i,cut) in self.shots.cuts.clone().iter().enumerate(){ui.horizontal(|ui|{if ui.button(project_properties::frame_label(&self.session.snapshot().document,*cut)).clicked(){self.frame = *cut;self.request_render(ctx);}
if ui.small_button("×").clicked(){remove=Some(i);}});}});
            if let Some(i)=remove{self.shots.cuts.remove(i);}
            ui.checkbox(&mut self.shots.precomp,"Pre-compose each segment");
            let snap=self.session.snapshot();
            let valid=self.shots.source.as_ref().is_some_and(|(s,r,_)|*s==snap.session_id&&*r==snap.revision);
            if ui.add_enabled(valid&&self.shots.job.is_none()&&!self.shots.cuts.is_empty(),egui::Button::new("Apply cuts")).clicked(){
                let id=self.shots.source.as_ref().unwrap().2.clone();
                match split_document(&snap.document,&BTreeSet::from([id]),&self.shots.cuts,self.shots.precomp){Ok(doc)=>{self.replace_project(doc);self.shots.source=None;self.shots.message="Cuts applied · Undo restores the original layer".into();},Err(e)=>self.shots.message=e}
            }
        });
        self.shots.open = open;
        if !open {
            if let Some(job) = &self.shots.job {
                job.cancel.store(true, Ordering::Release);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    #[ignore = "requires macOS movie encoder and decoder"]
    fn native_video_detects_known_cut() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("out/shot-detection-fixture");
        std::fs::create_dir_all(&root).unwrap();
        for frame in 0..8 {
            let color = if frame < 4 {
                [24u8, 32, 48, 255]
            } else {
                [230u8, 210, 180, 255]
            };
            let pixels: Vec<u8> = (0..64 * 36).flat_map(|_| color).collect();
            image::save_buffer(
                root.join(format!("frame-{frame:06}.png")),
                &pixels,
                64,
                36,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        std::fs::write(root.join("manifest.json"),serde_json::json!({"status":"complete","firstFrame":0,"lastFrame":7,"completedFrames":8,"width":64,"height":36,"fps":{"num":24,"den":1}}).to_string()).unwrap();
        let movie = root.join(format!("cuts-{}.mov", std::process::id()));
        assert!(std::process::Command::new(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/afs-movie")
        )
        .args([
            "encode",
            root.to_str().unwrap(),
            movie.to_str().unwrap(),
            "prores422"
        ])
        .status()
        .unwrap()
        .success());
        let item = aetherflow_headless::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            id: "cut-plate".into(),
            name: "Cut plate".into(),
            kind: "video".into(),
            size: [64., 36.],
            path: Some(movie.display().to_string()),
            duration: Some(8. / 24.),
            shape: None,
            color_linear: [1.; 4],
        };
        let mut previous = None;
        let mut cuts = Vec::new();
        for frame in 0..8 {
            let (r, _) = media::analysis_frame(&item, Time::new(frame, 24).unwrap()).unwrap();
            let current = signature(&r);
            if previous
                .as_ref()
                .is_some_and(|p: &Vec<[f64; 3]>| is_cut(p, &current, 0.25))
            {
                cuts.push(frame);
            }
            previous = Some(current);
        }
        assert_eq!(cuts, vec![4]);
    }
    #[test]
    fn cut_fixture_rejects_small_variation_and_accepts_known_edit() {
        let dark = vec![[0.1, 0.2, 0.3]; 64 * 36];
        let noise = vec![[0.12, 0.18, 0.31]; 64 * 36];
        let cut = vec![[0.9, 0.8, 0.7]; 64 * 36];
        assert!(!is_cut(&dark, &noise, 0.25));
        assert!(is_cut(&dark, &cut, 0.25));
    }
    #[test]
    fn split_preserves_source_time_and_has_no_gap_at_cut() {
        let d = editor::blank();
        let id = d.composition().layer_order[0].clone();
        let next = split_document(&d, &BTreeSet::from([id]), &[12], false).unwrap();
        let pieces: Vec<_> = next
            .composition()
            .layers
            .iter()
            .filter(|l| l.name.contains('·'))
            .collect();
        assert_eq!(pieces.len(), 2);
        assert_eq!(
            pieces[0].timing.as_ref().unwrap().out_point,
            pieces[1].timing.as_ref().unwrap().in_point
        );
        assert_eq!(
            pieces[0].timing.as_ref().unwrap().start,
            pieces[1].timing.as_ref().unwrap().start
        );
        for frame in [0, 11, 12, 13, 23] {
            assert_eq!(
                render::at_frame(&d, frame).unwrap().pixels,
                render::at_frame(&next, frame).unwrap().pixels
            );
        }
        let nested = split_document(
            &d,
            &BTreeSet::from([d.composition().layer_order[0].clone()]),
            &[12],
            true,
        )
        .unwrap();
        assert_eq!(nested.compositions.len(), d.compositions.len() + 2);
        for frame in [0, 11, 12, 13, 23] {
            assert_eq!(
                render::at_frame(&d, frame).unwrap().pixels,
                render::at_frame(&nested, frame).unwrap().pixels
            );
        }
        assert_eq!(
            serde_json::from_str::<Document>(&serde_json::to_string(&next).unwrap()).unwrap(),
            next
        );
    }

    #[test]
    fn split_refuses_owned_timeline_layer_atomically() {
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target = doc.composition().id.clone();
        let mut workflow = aetherflow_headless::workflows::new_workflow("split-flow", "Split Flow");
        let mut composition = aetherflow_headless::workflows::new_node(&workflow, "composition");
        aetherflow_headless::workflows::bind(&doc, &mut composition, &target).unwrap();
        composition.timeline_inputs = vec![None];
        let target_node = composition.id.clone();
        workflow.nodes.push(composition);
        let mut source = aetherflow_headless::workflows::new_node(&workflow, "object");
        aetherflow_headless::workflows::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_node = source.id.clone();
        workflow.nodes.push(source);
        aetherflow_headless::workflows::store(
            &mut doc,
            &aetherflow_headless::workflows::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        let connected = aetherflow_headless::workflows::connect_timeline_input(
            &doc,
            "split-flow",
            &target_node,
            0,
            &source_node,
            "Image",
        )
        .unwrap();
        let owner = aetherflow_headless::workflows::timeline_bridges(&connected)
            .unwrap()
            .bridges[0]
            .layer_id
            .clone();
        let before = connected.clone();
        let error = split_document(&connected, &BTreeSet::from([owner]), &[1], false).unwrap_err();
        assert!(error.contains("Disconnect the linked workflow output"));
        assert_eq!(connected, before);
    }
}
