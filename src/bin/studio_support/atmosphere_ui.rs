use super::*;
use aetherflow_headless::atmos_cache;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
#[derive(Clone)]
struct Job {
    first: i64,
    last: i64,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<(bool, String)>>,
}
impl Studio {
    pub(super) fn atmosphere_cache_controls(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        let key = egui::Id::new((
            "atmosphere-cache",
            self.session.session_id(),
            self.session.document().composition().id.clone(),
        ));
        if !workspace::group_header(ui, None, "Cache", false, false) { return; }
        workspace::effect_section_body(ui, |ui| {
            let Some(root) = atmos_cache::root() else {
                ui.label(
                    "Set AETHERFLOW_ATMOS_CACHE to an absolute directory before launching Studio.",
                );
                return;
            };
            let end =
                aetherflow_headless::evaluate::frame_count(self.session.document().composition())
                    .unwrap_or(1)
                    - 1;
            let mut job = ui
                .ctx()
                .data_mut(|d| d.get_temp::<Job>(key))
                .unwrap_or_else(|| Job {
                    first: 0,
                    last: end.min(95),
                    stop: Default::default(),
                    status: Default::default(),
                });
            let (busy, message) = job.status.lock().unwrap().clone();
            ui.small(root.display().to_string());
            ui.horizontal(|ui| {
                ui.label("Frames");
                ui.add_enabled(!busy, egui::DragValue::new(&mut job.first).range(0..=end));
                ui.add_enabled(
                    !busy,
                    egui::DragValue::new(&mut job.last).range(job.first..=end),
                );
            });
            if busy {
                if ui.button("Cancel bake").clicked() {
                    job.stop.store(true, Ordering::Release);
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(150));
            } else {
                for (name, kind, flag) in [
                    ("Simulation", "state", "freeze_state"),
                    ("Composition", "frame", "freeze_frame"),
                ] {
                    if kind=="state" && !layer.effects.iter().any(|e|matches!(e.kind.as_str(),"particles3d"|"density3d"|"density_instance")){continue;}
                    ui.label(name);
                    ui.horizontal_wrapped(|ui| {
                        let mut frozen =
                            layer.effects.iter().any(|e| atmos_cache::enabled(e, flag));
                        if ui.checkbox(&mut frozen, "Use bake").changed() {
                            let mut doc = self.session.snapshot().document;
                            if let Some(l) = doc
                                .composition_mut()
                                .layers
                                .iter_mut()
                                .find(|l| l.id == layer.id)
                            {
                                for e in l.effects.iter_mut().filter(|e| {
                                    matches!(e.kind.as_str(), "particles3d" | "density3d" | "density_instance") || (kind=="frame" && e.kind=="rain_glass")
                                }) {
                                    e.params.insert(flag.into(), if frozen { 1. } else { 0. });
                                }
                                self.replace_project(doc);
                            }
                        }
                        for (label, op) in [("Bake", "bake"), ("Rebuild", "rebuild")] {
                            if ui.button(label).clicked() {
                                let doc = self.session.shared_document();
                                let operation = format!("{op}-{kind}");
                                job.stop.store(false, Ordering::Release);
                                *job.status.lock().unwrap() = (true, format!("Starting {name}"));
                                let handle = job.clone();
                                let ctx = ui.ctx().clone();
                                std::thread::spawn(move || {
                                    let cancelled = || handle.stop.load(Ordering::Acquire);
                                    let result = atmos_cache::bake_range(
                                        &doc,
                                        &operation,
                                        handle.first,
                                        handle.last,
                                        &cancelled,
                                        |f| {
                                            *handle.status.lock().unwrap() = (
                                                true,
                                                format!("{name} · frame {f} of {}", handle.last),
                                            );
                                        },
                                    );
                                    let message = if cancelled() {
                                        "Cancelled".into()
                                    } else {
                                        match result {
                                            Ok(()) => format!("{name} ready · enable Use bake"),
                                            Err(e) => e.to_string(),
                                        }
                                    };
                                    *handle.status.lock().unwrap() = (false, message);
                                    ctx.request_repaint();
                                });
                            }
                        }
                    });
                }
            }
            ui.label(message);
            ui.ctx().data_mut(|d| d.insert_temp(key, job));
        });
    }
}
