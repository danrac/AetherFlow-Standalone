#[path = "environment_contract.rs"]
mod contract;
#[path = "environment_review.rs"]
mod review;
use super::super::{capability_tools, Studio};
use aetherflow_headless::{
    agents::{qwen::LocalQwen, Reasoner},
    capabilities::dispatch::{preview_current, Grant},
    document::{Document, Layer},
    editor, effects, evaluate, render,
    session::{Command, Session},
};
use eframe::egui;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};
type R<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[derive(Debug, PartialEq)]
enum Route {
    Other,
    Ask,
    Create,
}
fn route(s: &str) -> Route {
    let words = s.to_lowercase();
    let w: Vec<_> = words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|x| !x.is_empty())
        .collect();
    let has = |terms: &str| terms.split_whitespace().any(|t| w.contains(&t));
    if has("pane window glass windshield lens") && has("rain raindrops droplets drops"){return Route::Other}
    if !has("snow snowfall snowflakes rain rainfall sleet drizzle ash ashes dust motes smoke embers sparks haze fog mist particles fireflies blizzard flurries") || has("remove delete without avoid no never don’t dont not disable explain tutorial rename translate lyrics song sound audio sfx image photo footage poster caption text logo font color grade soundtrack") ||words.contains("don't")||words.contains("how do")||words.contains("how can")||s.contains('"'){return Route::Other}
    if has("maybe perhaps optional optionally consider")
        || matches!(w.first(), Some(&"should" | &"might"))
        || has("could") && !words.trim_start().starts_with("could you ")
        || has("or")
    {
        return Route::Ask;
    }
    if !has("add place introduce layer create scatter generate bring put make animate fill") {
        return Route::Other;
    }
    if has("new") && has("composition comp scene project") {
        return Route::Other;
    }
    Route::Create
}
fn draw(d: &Document, f: i64, cancel: &AtomicBool) -> R<render::Image> {
    draw_scaled(d, f, 1, cancel)
}
fn draw_scaled(d: &Document, f: i64, divisor: u32, cancel: &AtomicBool) -> R<render::Image> {
    let s = Session::new(d.clone()).map_err(err)?;
    let id = &d.composition().id;
    let ids = d
        .compositions
        .iter()
        .map(|c| c.id.clone())
        .collect::<Vec<_>>();
    let grant = Grant::read_only(&s, &ids).map_err(err)?;
    preview_current(&s, &grant, id, f, divisor, cancel)
        .map_err(err)?
        .render(cancel)
        .map_err(err)?
        .readback_image()
        .map_err(err)
}
fn changed(a: &render::Image, b: &render::Image, i: usize) -> bool {
    (0..3).any(|j| (a.pixels[i][j] - b.pixels[i][j]).abs() > 0.005)
}
fn rect(a: &render::Image, mask: &[bool]) -> Value {
    let (mut left, mut top, mut right, mut bottom, mut count) = (a.width, a.height, 0, 0, 0);
    for (i, &on) in mask.iter().enumerate() {
        if on {
            let x = i as u32 % a.width;
            let y = i as u32 / a.width;
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
            count += 1
        }
    }
    if count == 0 {
        Value::Null
    } else {
        json!({"xyxy":[left,top,right,bottom],"pixels":count})
    }
}
fn proposal(base: &Document, plan: &Value) -> R<Document> {
    let kind = plan["kind"].as_str().ok_or("Missing type")?;
    let mut effect = effects::new_effect(kind);
    effect.amount = 1.;
    for (key, v) in plan["settings"].as_object().ok_or("Missing controls")? {
        effect
            .params
            .insert(key.clone(), v.as_f64().ok_or("Expected number")?);
    }
    if kind == "particles3d" {
        effect.params.insert("occlude".into(), 1.);
    }
    let name = plan["name"]
        .as_str()
        .filter(|n| !n.trim().is_empty() && n.len() <= 96 && !n.chars().any(char::is_control))
        .ok_or("Expected short source name")?;
    let mut d = base.clone();
    let size = [d.composition().width as f64, d.composition().height as f64];
    let mut layer:Layer=serde_json::from_value(json!({"id":editor::unique_layer_id(&d),"name":name,"type":"solid","size":size,"position":[0,0],"colorLinear":[0,0,0,0],"opacity":1,"visible":true,"blend":"normal","tracks":[]})).map_err(err)?;
    layer.effects.push(effect);
    editor::ensure_effect_ids(&mut layer);
    for feature in [
        "image-effects.v1",
        "color-effects.v1",
        "effect-identities.v1",
    ] {
        editor::feature(&mut d, feature)
    }
    {
        let mut src = d.composition().clone();
        src.layers = vec![layer.clone()];
        src.layer_order = vec![layer.id.clone()];
        src.name = name.into();
        src.id = format!("env-{}", uuid::Uuid::new_v4().simple());
        if kind == "density3d" {
            layer.source = Some(src.id.clone());
        }
        d.compositions.push(src);
        layer.id = editor::unique_layer_id(&d);
        if kind == "density3d" {
            layer.color_linear = [1.; 4];
            layer.effects = vec![effects::new_effect("density_instance")];
            layer.effects[0].amount = 1.;
        } else {
            layer.effects[0].id = None;
        }
        editor::ensure_effect_ids(&mut layer);
        editor::feature(&mut d, "composition-instances.v1");
    }
    let c = d.composition_mut();
    c.layer_order.push(layer.id.clone());
    c.layers.push(layer);
    d.validate().map_err(err)?;
    Ok(d)
}
struct Proposal {
    doc: Document,
    image: render::Image,
    summary: String,
    plan: Value,
    metrics: Value,
    partial: bool,
}
fn query(model: &mut impl Reasoner, packet: Value, cancel: &AtomicBool, _label: &str) -> R<Value> {
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    model.start(packet.clone())?;
    loop {
        if cancel.load(Ordering::Acquire) {
            model.cancel();
            return Err("Cancelled".into());
        }
        if let Some(reply) = model.poll() {
            let answer = reply?["report"].clone();
            #[cfg(test)]
            if let Some(path) = std::env::var_os("AF_ENV_TRIAL") {
                std::fs::write(
                    std::path::PathBuf::from(path).join(format!("{_label}.json")),
                    serde_json::to_vec_pretty(
                        &json!({"packet":packet,"response":answer,"receipt":model.receipt()}),
                    )
                    .map_err(err)?,
                )
                .map_err(err)?;
            }
            return Ok(answer);
        }
        std::thread::sleep(Duration::from_millis(35))
    }
}
fn run(
    d: Document,
    frame: i64,
    selected: Vec<String>,
    brief: String,
    mut model: LocalQwen,
    origin: (u64, u64),
    cancel: &AtomicBool,
) -> R<Proposal> {
    let c = d.composition();
    let end = evaluate::frame_count(c).map_err(err)? - 1;
    let f = frame.clamp(0, end);
    let step = (c.fps.seconds() * 0.5).round().max(1.) as i64;
    let f2 = if f + step <= end {
        f + step
    } else {
        (f - step).max(0)
    };
    let t = evaluate::frame_time(c, f).map_err(err)?;
    let rotation = c
        .layers
        .iter()
        .find(|l| l.camera.is_some() && evaluate::layer_active(l, t))
        .map(|l| evaluate::object_transform(l, t))
        .transpose()
        .map_err(err)?
        .flatten()
        .map_or([0.; 3], |v| v.rotation);
    let base = draw(&d, f, cancel)?;
    let other = draw(&d, f2, cancel)?;
    let opening = if f != 0 && f2 != 0 {
        draw(&d, 0, cancel).ok()
    } else {
        None
    };
    let mut hidden = d.clone();
    let geometry =
        |l: &Layer| l.visible && l.camera.is_none() && l.light.is_none() && l.kind != "null";
    let use_selection = c
        .layers
        .iter()
        .any(|l| geometry(l) && selected.contains(&l.id));
    for l in &mut hidden.composition_mut().layers {
        if geometry(l)
            && if use_selection {
                selected.contains(&l.id)
            } else {
                l.scene_3d || l.size != [c.width as f64, c.height as f64]
            }
        {
            l.visible = false
        }
    }
    let back = draw(&hidden, f, cancel)?;
    let subject: Vec<_> = (0..base.pixels.len())
        .map(|i| changed(&base, &back, i))
        .collect();
    let bounds = rect(&base, &subject);
    let context = json!({"brief":brief,"canvas":[c.width,c.height],"fps":c.fps.seconds(),"frames":[f,f2],"subject":bounds,"selected":selected,
 "cameras":c.layers.iter().filter(|l|l.camera.is_some()&&evaluate::layer_active(l,t)).take(3).map(|l|json!([l.camera,evaluate::object_transform(l,t).ok(),evaluate::object_transform(l,evaluate::frame_time(c,f2).unwrap()).ok()])).collect::<Vec<_>>(),
 "geometry":c.layers.iter().filter(|l|geometry(l)&&evaluate::layer_active(l,t)).take(24).map(|l|json!([l.id,l.name,l.size,evaluate::layer_values(l,t).ok(),evaluate::object_transform(l,t).ok()])).collect::<Vec<_>>(),
 "lights":c.layers.iter().filter_map(|l|l.light.as_ref()).take(4).collect::<Vec<_>>()});
    let selection = query(&mut model, contract::select(&context), cancel, "selection")?;
    let (tasks, mut issues) = contract::intents(&selection)?;
    let mut combined = d.clone();
    let mut plans = vec![];
    let mut results = vec![];
    let mut repair_available = true;
    for (slot, task) in tasks.into_iter().enumerate() {
        let mut feedback = Value::Null;
        let mut best = None;
        let mut history = vec![];
        for attempt in 0..2 {
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled".into());
            }
            let result = (|| -> R<Proposal> {
                let answer = query(
                    &mut model,
                    contract::author(&context, &task, &feedback),
                    cancel,
                    &format!("{}-{}", task.kind.id(), attempt + 1),
                )?;
                let plan = contract::resolve(&task, &answer, rotation)?;
                if attempt > 0
                    && !review::distinct(task.kind, &feedback["previous"], &plan["settings"])
                {
                    return Err("Repair repeated the previous effective settings".into());
                }
                let doc = proposal(&d, &plan)?;
                let a = draw(&doc, f, cancel)?;
                let b = draw(&doc, f2, cancel)?;
                let mut unclipped = doc.clone();
                let fx = &mut unclipped
                    .composition_mut()
                    .layers
                    .last_mut()
                    .unwrap()
                    .effects[0];
                fx.params.insert(
                    if fx.kind == "density_instance" {
                        "depth_clip"
                    } else {
                        "occlude"
                    }
                    .into(),
                    0.,
                );
                let flat = draw(&unclipped, f, cancel)?;
                let visible: Vec<_> = (0..subject.len()).map(|i| changed(&base, &a, i)).collect();
                let mut front = 0;
                let mut blocked = 0;
                let mut moving = 0;
                let mut later = 0;
                for i in 0..subject.len() {
                    front += usize::from(subject[i] && visible[i]);
                    blocked += usize::from(subject[i] && changed(&a, &flat, i));
                    later += usize::from(changed(&other, &b, i));
                    moving += usize::from((0..3).any(|j| {
                        (a.pixels[i][j] - base.pixels[i][j] - b.pixels[i][j] + other.pixels[i][j])
                            .abs()
                            > 0.005
                    }));
                }
                let area = rect(&base, &visible);
                let opening_pixels = if f == 0 {
                    Some(visible.iter().filter(|&&v| v).count())
                } else if f2 == 0 {
                    Some(later)
                } else {
                    opening.as_ref().and_then(|bg| {
                        draw(&doc, 0, cancel).ok().map(|start| {
                            (0..bg.pixels.len())
                                .filter(|&i| changed(bg, &start, i))
                                .count()
                        })
                    })
                };
                let across = plan["placement"] == "acrossSubject";
                let mut isolated = doc.clone();
                isolated.active_composition = Some(doc.compositions.last().unwrap().id.clone());
                let first = f.min((end - 1).max(0));
                let x = draw(&isolated, first, cancel)?;
                let y = draw(&isolated, (first + 1).min(end), cancel)?;
                let physical = review::measure(
                    &x,
                    &y,
                    c.fps.seconds(),
                    task.kind == contract::Kind::Particles,
                );
                let mut faults = review::defects(&task, &physical);
                if area.is_null() || later == 0 {
                    faults.push("Outside visible canvas at a sampled time".into())
                }
                if moving == 0 && task.movement != "stationary" {
                    faults.push("No visible movement".into())
                }
                if across && (front == 0 || blocked == 0)
                    || plan["placement"] == "behindSubject" && blocked == 0
                {
                    faults.push("Missing expected subject depth interaction".into())
                }
                let authored = review::distinct(task.kind, &json!({}), &plan["settings"]);
                let mut metrics = json!({"openingFrameVisiblePixels":opening_pixels,"coverage":area,"laterPixels":later,"subject":bounds,"onSubject":front,"hiddenBySubject":blocked,"changedResidual":moving,"frames":[f,f2],"attempt":attempt+1,"sourceFrames":[first,(first+1).min(end)],"physical":physical,"defaultAppearanceAndMotion":!authored});
                let evidence = json!({"brief":brief,"tintSRGB":task.tint,"authoring":plan["authored"],"component":task.description,"appearance":task.appearance,"movement":task.movement,"shape":task.shape,"placement":task.placement,"measurement":metrics});
                let visual = review::assessment(
                    review::packet(
                        &doc,
                        [f.min(f2), f.max(f2)],
                        origin,
                        (slot * 2 + attempt + 1) as u64,
                        evidence,
                        cancel,
                    )
                    .and_then(|packet| {
                        query(
                            &mut model,
                            packet,
                            cancel,
                            &format!("{}-review-{}", task.kind.id(), attempt + 1),
                        )
                    }),
                );
                if cancel.load(Ordering::Acquire) {
                    return Err("Cancelled".into());
                }
                let status = review::judge(&visual, &faults);
                let partial = status != "match";
                metrics["status"] = json!(status);
                metrics["faults"] = json!(faults);
                metrics["visualReview"] = visual;
                let summary = format!("{} · {}", task.kind.id(), status);
                Ok(Proposal {
                    doc,
                    image: a,
                    summary,
                    plan,
                    metrics,
                    partial,
                })
            })();
            match result {
                Ok(p) => {
                    history.push(json!({"authored":p.plan["authored"],"settings":p.plan["settings"],"review":p.metrics}));
                    let retry = review::take_repair(&mut repair_available, &p.metrics["status"]);
                    feedback = json!({"previousAuthoring":p.plan["authored"],"previous":p.plan["settings"],"measurement":p.metrics,"instruction":"Address the measured or visible defect with a distinct change. Supply complete settings using only this component's allowed controls."});
                    if !p.partial || best.is_none() {
                        best = Some(p)
                    }
                    if !retry {
                        break;
                    }
                }
                Err(e) => {
                    feedback = json!({"validation":e});
                    history.push(feedback.clone());
                    break;
                }
            }
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        let Some(mut p) = best else {
            issues.push(format!("{} unavailable: {}", task.kind.id(), feedback));
            continue;
        };
        let next = match proposal(&combined, &p.plan) {
            Ok(doc) => doc,
            Err(e) => {
                issues.push(format!("{}: {e}", task.kind.id()));
                continue;
            }
        };
        if let Err(e) = draw(&next, f, cancel).and_then(|_| draw(&next, f2, cancel)) {
            issues.push(format!("{}: {e}", task.kind.id()));
            continue;
        }
        if p.partial {
            issues.push(format!(
                "{} review {}. {} {}",
                task.kind.id(),
                p.metrics["status"].as_str().unwrap_or("uncertain"),
                p.metrics["visualReview"]["observed"].as_str().unwrap_or(""),
                p.metrics["faults"]
            ))
        }
        if let Some(problem) = p.plan["unsupported"].as_str().filter(|s| !s.is_empty()) {
            issues.push(problem.into())
        }
        combined = next;
        p.metrics["attemptHistory"] = json!(history);
        results.push(p.metrics);
        plans.push(p.plan);
    }
    if plans.is_empty() {
        return Err(format!("No editable preview. {}", issues.join(" ")));
    }
    let image = draw(&combined, f, cancel)?;
    let partial = !issues.is_empty();
    let summary = format!(
        "{} editable source(s). {} {}",
        plans.len(),
        plans
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect::<Vec<_>>()
            .join(", "),
        issues.join(" ")
    );
    Ok(Proposal {
        doc: combined,
        image,
        summary,
        partial,
        plan: json!({"selection":selection,"sources":plans,"issues":issues}),
        metrics: json!({"components":results}),
    })
}
pub(super) struct Turn {
    origin: (u64, u64, usize),
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<R<Proposal>>,
    proposal: Option<Proposal>,
    texture: Option<egui::TextureHandle>,
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}
impl Studio {
    pub(super) fn try_environment(&mut self) -> R<bool> {
        let i = self.creative_assistant.selected;
        let brief = self.creative_assistant.threads[i].draft.clone();
        match route(&brief){Route::Other=>return Ok(false),Route::Ask=>return Err("Would you like to add an editable atmospheric effect to the active composition? Specify the effect and placement.".into()),Route::Create=>{}}
        if brief.len() > 4096
            || self.capability_agent_busy()
            || self.chat_request_in_flight()
            || !self.flush_fields()
        {
            return Err("Finish pending edits and use a short environmental brief.".into());
        }
        let model = capability_tools::local_provider(&self.creative_assistant.model)?;
        let selected = self.selected_ids().into_iter().collect();
        let d = self.session.document().clone();
        let f = self.frame;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        self.creative_assistant.record_user(i, brief.clone());
        self.creative_assistant.threads[i].draft.clear();
        self.creative_assistant.environment = Some(Turn {
            origin: (self.session.session_id(), self.session.revision(), i),
            cancel,
            rx,
            proposal: None,
            texture: None,
        });
        let origin = (self.session.session_id(), self.session.revision());
        std::thread::spawn(move || {
            let _ = tx.send(run(d, f, selected, brief, model, origin, &stop));
        });
        Ok(true)
    }
    pub(super) fn poll_environment(&mut self, ctx: &egui::Context) {
        let state = &mut self.creative_assistant;
        let Some(turn) = state.environment.as_mut() else {
            return;
        };
        if turn.origin
            != (
                self.session.session_id(),
                self.session.revision(),
                state.selected,
            )
        {
            state.environment = None;
            state.controller.message =
                "Composition or conversation changed. Discarded the old preview.".into();
            return;
        }
        if turn.proposal.is_some() {
            return;
        }
        let result = match turn.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(80));
                return;
            }
            Err(_) => Err("Environmental preview stopped".into()),
        };
        match result {
            Ok(p) => {
                let im = &p.image;
                turn.texture = Some(ctx.load_texture(
                    "environment-preview",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [im.width as usize, im.height as usize],
                        &render::rgba8(im),
                    ),
                    egui::TextureOptions::LINEAR,
                ));
                turn.proposal = Some(p);
            }
            Err(e) => {
                state.environment = None;
                state.controller.message = e;
            }
        }
    }
    pub(super) fn show_environment(&mut self, ui: &mut egui::Ui, i: usize) -> bool {
        let Some(turn) = &self.creative_assistant.environment else {
            return false;
        };
        if i != turn.origin.2 {
            return false;
        }
        if let Some(p) = &turn.proposal {
            ui.label(&p.summary);
            for (plan, measurement) in p.plan["sources"]
                .as_array()
                .unwrap()
                .iter()
                .zip(p.metrics["components"].as_array().unwrap())
            {
                let mode = if plan["kind"] == "particles3d" {
                    "Independent particle copy"
                } else {
                    "Linked volume"
                };
                ui.small(format!(
                    "{mode} · {} visible pixels, {} on subject, {} blocked",
                    measurement["coverage"]["pixels"],
                    measurement["onSubject"],
                    measurement["hiddenBySubject"]
                ));
            }
            ui.push_id(i, |ui| {
                ui.collapsing("Appearance and motion review", |ui| {
                    for component in p.metrics["components"].as_array().unwrap() {
                        for (j, h) in component["attemptHistory"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .enumerate()
                        {
                            let r = &h["review"];
                            ui.label(format!(
                                "Attempt {} · {}",
                                j + 1,
                                r["status"].as_str().unwrap_or("invalid")
                            ));
                            ui.small(
                                h["validation"]
                                    .as_str()
                                    .or_else(|| r["visualReview"]["observed"].as_str())
                                    .unwrap_or("No visual assessment"),
                            );
                            if let Some(faults) = r["faults"].as_array() {
                                for f in faults {
                                    ui.small(f.as_str().unwrap_or(""));
                                }
                            }
                        }
                    }
                })
            });
            if let Some(tex) = &turn.texture {
                ui.add(egui::Image::new(tex).max_width(ui.available_width()));
            }
            ui.collapsing("Editable settings", |ui| {
                ui.monospace(serde_json::to_string_pretty(&p.plan).unwrap());
            });
            if ui
                .button(if p.partial {
                    "Apply partial result"
                } else {
                    "Apply effect"
                })
                .clicked()
            {
                if let Err(e) = self.apply_creative_assistant() {
                    self.creative_assistant.controller.message = e
                }
                return true;
            }
        } else {
            ui.spinner();
            ui.label("Inspecting the active scene and testing a local effect…");
        }
        if ui.button("Discard").clicked() {
            self.cancel_creative_assistant()
        }
        true
    }
    pub(super) fn apply_environment(&mut self) -> R<()> {
        if !self.flush_fields() {
            return Err("Finish pending edits".into());
        }
        let state = &mut self.creative_assistant;
        let turn = state.environment.as_ref().ok_or("Missing proposal")?;
        if turn.origin
            != (
                self.session.session_id(),
                self.session.revision(),
                state.selected,
            )
        {
            return Err("Stale proposal".into());
        }
        let p = turn.proposal.as_ref().ok_or("Wait for preview")?;
        self.session
            .apply_named(
                turn.origin.1,
                &[Command::ReplaceDocument {
                    document: p.doc.clone(),
                }],
                "Add environmental effect",
            )
            .map_err(err)?;
        self.selected = self
            .session
            .document()
            .composition()
            .layers
            .last()
            .unwrap()
            .id
            .clone();
        state.environment = None;
        state.record(
            state.selected,
            "Applied editable atmosphere · Undo available".into(),
        );
        self.fields_for = None;
        self.playing = false;
        self.edit_started = Some(std::time::Instant::now());
        self.sync_fields();
        Ok(())
    }
}
#[cfg(test)]
mod checks {
    use super::*;
    use aetherflow_headless::storage;
    use std::{fs, path::PathBuf};
    #[test]
    fn routing() {
        for s in [
            "Add rain to this shot",
            "Could you put embers around the doorway?",
            "Create dense smoke in my current comp",
            "Scatter dust in the air",
            "Add smoke around the actor. It should move slowly.",
        ] {
            assert_eq!(route(s), Route::Create, "{s}")
        }
        for s in [
            "Make the headline wider",
            "Explain fog",
            "Add a rain sound",
            "Create a new composition with snow",
            "Add a caption about rain",
            "Remove the mist",
            "Rename layer to Smoke",
            "Make it warm without sparks",
        ] {
            assert_eq!(route(s), Route::Other, "{s}")
        }
        for s in ["Maybe some fog?", "Add rain or snow", "Should we add dust?"] {
            assert_eq!(route(s), Route::Ask)
        }
    }
    fn both() -> Value {
        json!({"particles3d":{"tintSRGB":"#ccddee","intent":"Falling rain","placement":"acrossSubject","shape":"streaks","movement":"diagonalDown","appearance":"Fine silver angled streaks"},"density3d":{"tintSRGB":"#eeeedd","intent":"Rolling bank of mist","placement":"free","shape":"continuous","movement":"evolving","appearance":"Billowing and soft"},"unsupported":""})
    }
    fn answer(settings: Value) -> Value {
        json!({"name":"Layer","settings":settings,"unsupported":""})
    }
    #[test]
    fn selection_and_partial_intent() {
        let scene = json!({"brief":"Add spray and smoke"});
        let first = contract::select(&scene);
        assert!(!first.to_string().contains("birth_r"));
        let mut partial = both();
        partial["unsupported"] = json!("No fluid mesh available");
        partial["density3d"]["intent"] = json!("");
        let (tasks, issues) = contract::intents(&partial).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].kind.id(), "particles3d");
        assert_eq!(issues.len(), 1);
        partial["particles3d"]["intent"] = json!("");
        assert!(contract::intents(&partial)
            .unwrap_err()
            .contains("No fluid mesh"));
        assert!(contract::intents(&json!({"kind":"other"})).is_err());
    }
    #[test]
    fn catalog_matches_native_bounds_defaults_and_discrete_flags() {
        let (tasks, _) = contract::intents(&both()).unwrap();
        for intent in tasks {
            let packet = contract::author(
                &json!({"brief":"untrusted full prompt"}),
                &intent,
                &Value::Null,
            );
            let schema = &packet["schema"]["properties"]["settings"];
            assert_eq!(schema["additionalProperties"], false);
            assert!(!packet.to_string().contains("untrusted full prompt"));
            let kind = intent.kind.id();
            let e = effects::new_effect(kind);
            let mut count = 0;
            for (id, _, default, min, max) in effects::parameters(kind) {
                let prop = &schema["properties"][id];
                if contract::translated(intent.kind, id)
                    || matches!(id, "occlude" | "freeze_state" | "freeze_frame")
                {
                    assert!(prop.is_null());
                    continue;
                }
                count += 1;
                assert_eq!(prop["minimum"], min);
                assert_eq!(prop["maximum"], max);
                assert_eq!(prop["default"], default);
                assert_eq!(effects::parameter(&e, id), default);
                assert_eq!(
                    prop["type"] == "integer",
                    effects::parameter_is_integer(kind, id)
                );
            }
            assert_eq!(schema["properties"].as_object().unwrap().len(), count);
            assert_eq!(
                schema["properties"]["grid"].is_null(),
                kind == "particles3d"
            );
            assert_eq!(schema["properties"]["rate"].is_null(), kind == "density3d");
        }
    }
    #[test]
    fn refuse_cross_kind_unknown_and_host_controls() {
        let (tasks, _) = contract::intents(&both()).unwrap();
        for invalid in [
            json!({"grid":1,"rate":3}),
            json!({"particles3d.rate":1}),
            json!({"density3d.wind":0}),
            json!({"grid":0.5}),
            json!({"shadow_steps":1000}),
            json!({"fake":0}),
            json!({"freeze_frame":1}),
            json!({"wind":"north"}),
            json!({}),
        ] {
            assert!(contract::validate(&tasks[0], &answer(invalid)).is_err())
        }
        for invalid in [
            json!({"wind":0.3}),
            json!({"sprite":3}),
            json!({"occlude":0}),
            json!({"birth_r":1.8}),
            json!({"shape":1.5}),
        ] {
            assert!(contract::validate(&tasks[1], &answer(invalid)).is_err())
        }
        let mut override_kind = answer(json!({"seed":7}));
        override_kind["kind"] = json!("density3d");
        assert!(contract::validate(&tasks[1], &override_kind).is_err());
    }
    #[test]
    fn two_sources_one_edit() {
        let d = super::super::tests::studio().session.document().clone();
        let (tasks, issues) = contract::intents(&both()).unwrap();
        assert!(issues.is_empty());
        assert_eq!(tasks.len(), 2);
        let mut next = d.clone();
        for (task, inputs) in tasks.iter().zip([json!({"wind":0.3}), json!({"rate":400})]) {
            let plan = contract::validate(task, &answer(inputs.clone())).unwrap();
            assert_eq!(plan["settings"], inputs);
            assert!(plan["nativeDefaults"]["seed"].is_number());
            next = proposal(&next, &plan).unwrap();
        }
        let parent = &next.composition().layers[d.composition().layers.len()..];
        assert_eq!(parent.len(), 2);
        assert_eq!(next.compositions.len(), d.compositions.len() + 2);
        let child = &next.compositions[d.compositions.len()];
        assert_eq!(parent[0].source.as_ref(), Some(&child.id));
        assert_eq!(child.layers[0].effects[0].params["wind"], 0.3);
        assert_eq!(parent[0].effects[0].kind, "density_instance");
        assert_eq!(parent[1].effects[0].kind, "particles3d");
        assert_eq!(parent[1].effects[0].params["occlude"], 1.);
        assert_eq!(parent[1].effects[0].params["rate"], 400.);
        let mut session = Session::new(d.clone()).unwrap();
        session
            .apply_named(
                session.revision(),
                &[Command::ReplaceDocument {
                    document: next.clone(),
                }],
                "Atmosphere",
            )
            .unwrap();
        session.undo(session.revision()).unwrap();
        assert_eq!(session.document(), &d);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.document(), &next);
    }
    #[test]
    #[ignore = "Explicit local GPU and model trial"]
    fn native_send() {
        let root = PathBuf::from(std::env::var_os("AF_ENV_TRIAL").unwrap());
        let mut s = super::super::tests::studio();
        let d = storage::open(&root.join("gate.afp")).unwrap();
        s.session = Session::new(d.clone()).unwrap();
        s.selected = d
            .composition()
            .layers
            .iter()
            .find(|l| l.scene_3d && l.kind == "solid" && l.light.is_none())
            .unwrap()
            .id
            .clone();
        s.frame = 36;
        s.sync_fields();
        s.creative_assistant.bound = Some((s.session.session_id(), s.path.clone()));
        s.creative_assistant.model = "qwen3.5:9b".into();
        s.creative_assistant.qualified_library = Some(Studio::current_creative_library().unwrap());
        s.creative_assistant.admitted = true;
        capability_tools::local_provider(&s.creative_assistant.model).unwrap();
        let brief="Add a sparse stream of vivid magenta sparks sweeping from right to left across the gateway. Keep them small, bright and clearly separated, with a few passing behind the pillars and others in front. Keep the dark background clear.";
        s.creative_assistant.threads[0].draft = brief.into();
        fs::write(root.join("brief.txt"), brief).unwrap();
        let ctx = egui::Context::default();
        let paint = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640., 480.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    s.creative_assistant_composer(
                        ui,
                        0,
                        egui::Rect::from_min_size(egui::pos2(10., 10.), egui::vec2(600., 80.)),
                    )
                },
            );
            output.textures_delta.clear();
        };
        paint(&mut s, vec![]);
        let pos = ctx.data(|data| {
            data.get_temp::<(egui::Rect, bool, bool)>(egui::Id::new("prompt-qa-action"))
                .unwrap()
                .0
                .center()
        });
        for pressed in [true, false] {
            paint(
                &mut s,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert!(
            s.creative_assistant.environment.is_some(),
            "Send failed {}",
            s.creative_assistant.controller.message
        );
        println!("Studio composer clicked Send at {pos:?}");
        let start = std::time::Instant::now();
        loop {
            s.poll_environment(&ctx);
            let t = s
                .creative_assistant
                .environment
                .as_ref()
                .unwrap_or_else(|| panic!("{}", s.creative_assistant.controller.message));
            if t.proposal.is_some() {
                break;
            }
            assert!(start.elapsed().as_secs() < 960);
            std::thread::sleep(Duration::from_millis(40));
        }
        let p = s
            .creative_assistant
            .environment
            .as_ref()
            .unwrap()
            .proposal
            .as_ref()
            .unwrap();
        println!("Native preview {:?} {}", start.elapsed(), p.metrics);
        fs::write(
            root.join("result.json"),
            serde_json::to_vec_pretty(
                &json!({"plan":p.plan,"metrics":p.metrics,"partial":p.partial}),
            )
            .unwrap(),
        )
        .unwrap();
        let preview = render::png_bytes(&p.image).unwrap();
        fs::write(root.join("preview.png"), &preview).unwrap();
        assert_eq!(s.session.document(), &d);
        s.apply_creative_assistant().unwrap();
        let path = root.join("Gateway.afp");
        storage::SaveTarget::new(path.clone())
            .unwrap()
            .save(s.session.document(), storage::Fault::None)
            .unwrap();
        let reopened = storage::open(&path).unwrap();
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.document(), &d);
        s.session.redo(s.session.revision()).unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(
            render::png_bytes(&draw(&reopened, 36, &cancel).unwrap()).unwrap(),
            preview
        );
        assert_eq!(
            render::png_bytes(&draw(s.session.document(), 36, &cancel).unwrap()).unwrap(),
            preview
        );
        println!("Apply, save, reopen, Undo and Redo matched.");
        for f in 0..72 {
            let im = draw(&reopened, f, &cancel).unwrap();
            fs::write(
                root.join(format!("frames/{f:02}.png")),
                render::png_bytes(&im).unwrap(),
            )
            .unwrap()
        }
    }
    fn directed(direction: &str, tint: &str) -> contract::Intent {
        let mut selected = both();
        selected["particles3d"]["movement"] = json!(direction);
        selected["particles3d"]["tintSRGB"] = json!(tint);
        contract::intents(&selected).unwrap().0.pop().unwrap()
    }
    fn motion(speed: f64) -> Value {
        json!({"name":"Color motion probe","unsupported":"","motion":{"speed":speed,"towardCamera":0.},"settings":{}})
    }
    #[test]
    fn typed_affordances() {
        for (direction, x, y) in [
            ("up", 0., -180.),
            ("down", 0., 180.),
            ("left", -180., 0.),
            ("right", 180., 0.),
        ] {
            let task = directed(direction, "#ff8000");
            let plan = contract::resolve(&task, &motion(180.), [0.; 3]).unwrap();
            let s = &plan["settings"];
            assert_eq!(s["vx"], x);
            assert_eq!(s["vy"], y);
            assert_eq!(s["birth_r"], 1.);
            assert_eq!(s["death_b"], 0.);
            assert!((s["birth_g"].as_f64().unwrap() - 0.21586050011389926).abs() < 1e-10);
            assert_eq!(s["death_g"], s["birth_g"]);
        }
        let up = directed("up", "#00ff99");
        let mut m = motion(80.);
        m["endTintSRGB"] = json!("#f000ff");
        let plan = contract::resolve(&up, &m, [0., 0., 90.]).unwrap();
        assert_eq!(plan["settings"]["vx"], 80.);
        assert_eq!(plan["settings"]["death_b"], 1.);
        let plan = contract::resolve(&up, &m, [90., 0., 0.]).unwrap();
        assert_eq!(plan["settings"]["vz"], -80.);
        let right = directed("right", "#ff00aa");
        let plan = contract::resolve(&right, &m, [0., 90., 0.]).unwrap();
        assert_eq!(plan["settings"]["vz"], -80.);
        let mut high = motion(5000.);
        high["motion"]["towardCamera"] = json!(5000.);
        assert!(contract::resolve(&up, &high, [45., 0., 0.]).is_err());
        for id in ["vy", "birth_b", "death_r", "red"] {
            let mut bad = m.clone();
            bad["settings"][id] = json!(1);
            assert!(contract::resolve(&up, &bad, [0.; 3]).is_err())
        }
        for n in [-1., 0., 5001.] {
            assert!(contract::resolve(&up, &motion(n), [0.; 3]).is_err())
        }
        for bad in ["#ffeedd80", "teal", "#gg0000", " #123456"] {
            assert!(contract::linear(bad).is_err())
        }
        let volume = contract::intents(&both()).unwrap().0.remove(0);
        assert!(contract::resolve(&volume, &m, [0.; 3]).is_err());
        let v = contract::resolve(&volume, &answer(json!({"jet":0.75})), [0.; 3]).unwrap();
        assert_eq!(v["settings"]["jet"], 0.75);
        assert!(v["settings"]["blue"].as_f64() < v["settings"]["red"].as_f64());
    }
    #[test]
    #[ignore = "Explicit isolated GPU probe without local inference"]
    fn directed_native_frames() {
        let root = PathBuf::from(std::env::var_os("AF_DIRECTION_PROBE").unwrap());
        let d = storage::open(&root.join("gate.afp")).unwrap();
        let cancel = AtomicBool::new(false);
        for (direction, tint) in [
            ("up", "#00dda0"),
            ("down", "#ed7400"),
            ("left", "#b026ff"),
            ("right", "#3c69f8"),
        ] {
            let task = directed(direction, tint);
            let mut m = motion(240.);
            // Synthetic instrumentation. Isolate base velocity from all random motion,
            // use the camera's unit magnification plane for direct pixels/s comparison.
            m["settings"] = json!({"spread":0.,"swirl":0.,"gravity":0.,"drag":0.,"extent_z":0.,"origin_y":50.,"extent_y":80.,"extent_x":90.,"life":1.,"pre_roll":1.,"spin":0.});
            let plan = contract::resolve(&task, &m, [0.; 3]).unwrap();
            let doc = proposal(&d, &plan).unwrap();
            let mut src = doc.clone();
            src.active_composition = Some(src.compositions.last().unwrap().id.clone());
            let a = draw(&src, 36, &cancel).unwrap();
            let b = draw(&src, 37, &cancel).unwrap();
            let obs = review::measure(&a, &b, 24., true);
            println!("{direction} {tint} {obs}");
            let velocity = &obs["particles"]["motionPxPerSecond"];
            for (k, id) in [("x", "vx"), ("y", "vy")] {
                assert!(
                    (velocity[k].as_f64().unwrap() - plan["settings"][id].as_f64().unwrap()).abs()
                        < 10.
                )
            }
            for (i, v) in contract::linear(tint).unwrap().iter().enumerate() {
                assert!((obs["meanRGB"][i].as_f64().unwrap() - v).abs() < 0.02)
            }
            for f in [36, 37] {
                let scene = draw(&doc, f, &cancel).unwrap();
                fs::write(
                    root.join(format!("{direction}-{f}.png")),
                    render::png_bytes(&scene).unwrap(),
                )
                .unwrap();
            }
        }
        // Exercise a real dense scene through the packet builder alone.
        let doc = storage::open(&root.join("Gateway.afp")).unwrap();
        let packet = review::packet(&doc, [36, 48], (1, 1), 1, json!({}), &cancel).unwrap();
        let p: Value = serde_json::from_str(packet["prompt"].as_str().unwrap()).unwrap();
        println!("Dense preview {}", p["viewport"]);
        assert_eq!(
            packet["visualObservation"]["images"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        fs::write(
            root.join("dense-packet.json"),
            serde_json::to_vec(&packet).unwrap(),
        )
        .unwrap();
    }
}
