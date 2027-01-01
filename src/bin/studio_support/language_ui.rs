use super::*;
use aetherflow_headless::language::{self, ResultData, Version};
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};
#[derive(Default)]
pub struct State {
    source: String,
    start_ms: u64,
    end_ms: u64,
    destination_ms: u64,
    job: Option<language::Job>,
    context: Option<(u64, u64, String)>,
    stamp: Option<(PathBuf, u64, SystemTime)>,
    started: Option<Instant>,
    pending: Option<ResultData>,
    request: serde_json::Value,
    message: String,
    runtime: Option<language::RuntimeStatus>,
    runtime_check: Option<mpsc::Receiver<language::RuntimeStatus>>,
}
fn valid_source(stamp: &Option<(PathBuf, u64, SystemTime)>) -> bool {
    stamp.as_ref().is_none_or(|(path, size, time)| {
        std::fs::metadata(path).is_ok_and(|m| m.len() == *size && m.modified().ok() == Some(*time))
    })
}
pub(super) fn archive(track: &mut Track) {
    let key = if track.language.is_empty() {
        "source".to_string()
    } else {
        track.language.clone()
    };
    let current = track.versions.entry(key).or_insert_with(|| Version {
        cues: vec![],
        source_cues: vec![],
        words: vec![],
        model: "Manual SRT".into(),
        source_item: None,
        source_start_ms: 0,
        source_end_ms: 0,
        destination_ms: 0,
    });
    current.cues = track.cues.clone();
}
fn accept(
    track: &Track,
    result: &ResultData,
    request: &serde_json::Value,
) -> Result<Track, String> {
    result.validate()?;
    let mut next = track.clone();
    archive(&mut next);
    next.versions.insert(
        result.language.clone(),
        Version {
            cues: result.cues.clone(),
            source_cues: if request["operation"] == "translate" {
                track.cues.clone()
            } else {
                vec![]
            },
            words: result.words.clone(),
            model: result.model.clone(),
            source_item: request["source_item"].as_str().map(str::to_string),
            source_start_ms: request["start_ms"].as_u64().unwrap_or(0),
            source_end_ms: request["end_ms"].as_u64().unwrap_or(0),
            destination_ms: request["destination_ms"].as_u64().unwrap_or(0),
        },
    );
    next.language = result.language.clone();
    next.cues = result.cues.clone();
    captions::validate(&next)?;
    Ok(next)
}
impl Studio {
    pub(crate) fn invalidate_caption_runtime_readiness(&mut self) {
        self.captions.inference.runtime = None;
        self.captions.inference.runtime_check = None;
    }

    pub(crate) fn caption_runtime_readiness(
        &mut self,
        ctx: &egui::Context,
    ) -> Option<language::RuntimeStatus> {
        self.ensure_caption_runtime_readiness(ctx);
        self.captions.inference.runtime
    }

    fn ensure_caption_runtime_readiness(&mut self, ctx: &egui::Context) {
        let state = &mut self.captions.inference;
        if state.runtime.is_none() && state.runtime_check.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            state.runtime_check = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(language::refresh_runtime_status());
                repaint.request_repaint();
            });
        }
        if let Some(rx) = &state.runtime_check {
            match rx.try_recv() {
                Ok(status) => {
                    state.runtime = Some(status);
                    state.runtime_check = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150))
                }
                Err(mpsc::TryRecvError::Disconnected) => state.runtime_check = None,
            }
        }
    }

    pub(super) fn poll_caption_language(&mut self, ctx: &egui::Context) {
        let snap = self.session.snapshot();
        let now = (
            snap.session_id,
            snap.revision,
            snap.document.composition().id.clone(),
        );
        let state = &mut self.captions.inference;
        if (state.job.is_some() || state.pending.is_some())
            && (state.context.as_ref() != Some(&now) || !valid_source(&state.stamp))
        {
            state.job = None;
            state.pending = None;
            state.message =
                "Project or source changed; analyze again. Existing captions are unchanged.".into();
        }
        if state
            .started
            .is_some_and(|t| t.elapsed() > Duration::from_secs(1800))
            && state.job.is_some()
        {
            state.job = None;
            state.message = "Analysis time limit reached; existing captions unchanged".into();
        }
        if let Some(job) = &mut state.job {
            if let Some(event) = job.poll() {
                if let Some(error) = event["error"].as_str() {
                    state.message = error.into();
                    state.job = None;
                } else if let Some(progress) = event["progress"].as_str() {
                    state.message = progress.into();
                } else if let Some(value) = event.get("result") {
                    let result = serde_json::from_value::<ResultData>(value.clone())
                        .map_err(|e| e.to_string())
                        .and_then(|r| r.validate().map(|_| r));
                    state.job = None;
                    match result {
                        Ok(r) => {
                            state.message =
                                "Analysis complete. Review the text before using it.".into();
                            state.pending = Some(r)
                        }
                        Err(e) => state.message = e,
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
    pub(super) fn caption_language_controls(&mut self, ui: &mut egui::Ui, track: &Track) {
        self.ensure_caption_runtime_readiness(ui.ctx());
        let snap = self.session.snapshot();
        ui.collapsing("Transcription & languages",|ui|{
   let runtime=self.captions.inference.runtime.unwrap_or_default();
   let transcribe_available=runtime.available(language::Operation::Transcribe);
   let translate_available=runtime.available(language::Operation::Translate);
   let dirty=self.captions.source!=captions::srt(&track.cues);
   if dirty{ui.small("Save caption edits before analyzing or switching languages.");}
   if !runtime.worker_available {
    ui.small(if self.captions.inference.runtime.is_none() { "Checking caption runtime…" } else { "Caption runtime unavailable. SRT editing remains available." });
   } else {
    if let Some(message)=runtime.missing_message(language::Operation::Transcribe){ui.small(format!("Transcribe unavailable: {message}"));}
    if let Some(message)=runtime.missing_message(language::Operation::Translate){ui.small(format!("Translate unavailable: {message}"));}
   }
   let state=&mut self.captions.inference;
   let sources:Vec<_>=snap.document.assets.iter().filter(|a|a.path.is_some()&&matches!(a.kind.as_str(),"video"|"audio")).collect();
   egui::ComboBox::from_id_salt("caption-audio-source").selected_text(sources.iter().find(|a|a.id==state.source).map(|a|a.name.as_str()).unwrap_or("Choose audio/video item")).show_ui(ui,|ui|{for a in &sources{if ui.selectable_value(&mut state.source,a.id.clone(),&a.name).changed(){state.start_ms=0;state.end_ms=(a.duration.unwrap_or(30.)*1000.).round().clamp(1.,120000.) as u64;}}});
   ui.small("Source range in milliseconds · source item timing, before layer trims/effects · maximum 120 seconds");
   icons::property_row(ui, "In", |ui| {ui.add(icons::Number::new(&mut state.start_ms).range(0..=86400000));});
   icons::property_row(ui, "Out", |ui| {ui.add(icons::Number::new(&mut state.end_ms).range(1..=86400000));});
   icons::property_row(ui, "Comp start", |ui| {ui.add(icons::Number::new(&mut state.destination_ms).range(0..=86400000));});
   let busy=state.job.is_some();let mut request=None;
   if ui.add_enabled(transcribe_available&&!busy&&!dirty&&!state.source.is_empty(),egui::Button::new("Transcribe source range")).clicked(){
    if let Some(a)=sources.iter().find(|a|a.id==state.source){request=Some(serde_json::json!({"version":1,"operation":"transcribe","path":a.path,"source_item":a.id,"start_ms":state.start_ms,"end_ms":state.end_ms,"destination_ms":state.destination_ms}));}
   }
   if ui.add_enabled(translate_available&&!busy&&!dirty&&!track.cues.is_empty()&&matches!(track.language.as_str(),""|"source"|"en"),egui::Button::new("Translate saved English captions → Spanish")).clicked(){request=Some(serde_json::json!({"version":1,"operation":"translate","language":"en","cues":track.cues}));}
   ui.small("Translation uses saved text; save corrections first. Review language and wording before publication.");
   if let Some(request)=request{
    let stamp=request["path"].as_str().map(|p|{let path=PathBuf::from(p);std::fs::metadata(&path).and_then(|m|Ok((path,m.len(),m.modified()?)))}).transpose();
    match stamp.map_err(|e|e.to_string()).and_then(|stamp|language::Job::start(&request).map(|job|(stamp,job))){
     Ok((stamp,job))=>{state.job=Some(job);state.context=Some((snap.session_id,snap.revision,snap.document.composition().id.clone()));state.stamp=stamp;state.request=request;state.pending=None;state.started=Some(Instant::now());state.message="Starting offline CPU analysis…".into();},Err(e)=>state.message=e}
   }
   if busy&&ui.button("Cancel analysis").clicked(){state.job=None;state.pending=None;state.message="Cancelled; captions unchanged".into();}
   ui.label(&state.message);
   let pending=state.pending.clone();
   if let Some(result)=pending{
    egui::ScrollArea::vertical().id_salt("language-review").max_height(120.).show(ui,|ui|{ui.label(captions::srt(&result.cues));});
    if ui.add_enabled(!dirty,egui::Button::new(format!("Use reviewed {} result",result.language))).clicked(){
     let result=accept(track,&result,&state.request).and_then(|t|{let mut doc=snap.document.clone();captions::store(&mut doc,&t).map(|_|doc)});
     state.pending=None;match result{Ok(doc)=>self.replace_project(doc),Err(e)=>self.status=e}
    }
   }
   let mut target=None;
   ui.horizontal_wrapped(|ui|{ui.label("Saved languages:");for key in track.versions.keys(){if ui.add_enabled(!dirty,egui::Button::selectable(&track.language==key,key)).clicked(){target=Some(key.clone());}}});
   if let Some(key)=target{let mut next=track.clone();archive(&mut next);next.cues=next.versions[&key].cues.clone();next.language=key;let mut doc=snap.document.clone();match captions::store(&mut doc,&next){Ok(())=>self.replace_project(doc),Err(e)=>self.status=e}}
  });
    }
}
#[cfg(test)]
mod language_tests {
    use super::*;
    #[test]
    fn pending_language_result_is_discarded_after_project_edit() {
        let root = std::env::temp_dir().join(format!("language-stale-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, root.clone());
        let snap = studio.session.snapshot();
        studio.captions.inference.context = Some((
            snap.session_id,
            snap.revision,
            snap.document.composition().id.clone(),
        ));
        studio.captions.inference.pending = Some(ResultData {
            cues: vec![captions::Cue {
                id: "cue-1".into(),
                start_ms: 0,
                end_ms: 1000,
                text: "Proposal".into(),
            }],
            words: vec![],
            language: "en".into(),
            model: "fixture".into(),
        });
        let mut doc = snap.document.clone();
        doc.composition_mut().name = "Later edit".into();
        studio.replace_project(doc);
        let after = studio.session.snapshot().document.clone();
        studio.poll_caption_language(&egui::Context::default());
        assert!(studio.captions.inference.pending.is_none());
        assert_eq!(studio.session.snapshot().document, after);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "requires explicit real language-runtime fixtures"]
    fn generate_language_demo() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("out/prototype/language-fixture");
        let speech: ResultData =
            serde_json::from_slice(&std::fs::read(dir.join("speech-result.json")).unwrap())
                .unwrap();
        let spanish: ResultData =
            serde_json::from_slice(&std::fs::read(dir.join("spanish-result.json")).unwrap())
                .unwrap();
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        doc.composition_mut().width = 640;
        doc.composition_mut().height = 360;
        doc.composition_mut().duration = Time::new(8, 1).unwrap();
        let mut t=accept(&Track::default(),&speech,&serde_json::json!({"operation":"transcribe","start_ms":0,"end_ms":7000,"destination_ms":500})).unwrap();
        t.style.size = 16.;
        let english = publish(&doc, &t, &dir, false).unwrap();
        t = captions::read(&english).unwrap();
        let translated =
            accept(&t, &spanish, &serde_json::json!({"operation":"translate"})).unwrap();
        doc = publish(&english, &translated, &dir, false).unwrap();
        assert_eq!(
            doc.composition().layers.len(),
            english.composition().layers.len()
        );
        let image = render::at_frame(&doc, 24).unwrap();
        assert_ne!(image.pixels, render::at_frame(&english, 24).unwrap().pixels);
        // Publication uses the same atomic document edit as the real UI.
        let root = dir.join("ui");
        std::fs::create_dir_all(&root).unwrap();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, root);
        studio.replace_project(english.clone());
        studio.replace_project(doc.clone());
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, english);
        // Exercise review acceptance through actual egui pointer input with real inference data.
        studio.replace_project(english.clone());
        studio.captions.open = true;
        let snapshot = studio.session.snapshot();
        studio.captions.inference.context = Some((
            snapshot.session_id,
            snapshot.revision,
            snapshot.document.composition().id.clone(),
        ));
        studio.captions.inference.pending = Some(spanish.clone());
        studio.captions.inference.request = serde_json::json!({"operation":"translate"});
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let draw = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 1100.),
                    )),
                    events,
                    ..Default::default()
                },
                |_| s.captions_ui(&ctx),
            );
            output.textures_delta.clear();
            output
        };
        draw(&mut studio, vec![]);
        let output = draw(&mut studio, vec![]);
        let locate = |output: &egui::FullOutput, label: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + egui::vec2(5., 5.))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| {
                    panic!(
                        "Missing {label}: {:?}",
                        output
                            .shapes
                            .iter()
                            .filter_map(|s| if let egui::Shape::Text(t) = &s.shape {
                                Some(t.galley.text())
                            } else {
                                None
                            })
                            .collect::<Vec<_>>()
                    )
                })
        };
        let point = locate(&output, "Transcription & languages");
        for pressed in [true, false] {
            draw(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        let output = draw(&mut studio, vec![]);
        let point = locate(&output, "Use reviewed es result");
        let revision = studio.session.revision();
        for pressed in [true, false] {
            draw(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(studio.session.revision(), revision + 1);
        assert_eq!(
            captions::read(&studio.session.snapshot().document)
                .unwrap()
                .language,
            "es"
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, english);
        let bytes = serde_json::to_vec_pretty(&doc).unwrap();
        let reopened: Document = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            render::at_frame(&reopened, 24).unwrap().pixels,
            image.pixels
        );
        let mut project = aetherflow_headless::storage::PROJECT_MAGIC.to_vec();
        project.extend(bytes);
        std::fs::write(dir.join("languages.afp"), project).unwrap();
        image::save_buffer(
            dir.join("spanish.png"),
            &render::rgba8(&image),
            image.width,
            image.height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    #[test]
    fn translation_preserves_source_and_publication_ownership() {
        let mut t = Track {
            cues: captions::parse_srt("1\n00:00:00,000 --> 00:00:01,000\nHello world\n").unwrap(),
            ..Default::default()
        };
        let r = ResultData {
            cues: vec![captions::Cue {
                text: "Hola mundo".into(),
                ..t.cues[0].clone()
            }],
            words: vec![],
            language: "es".into(),
            model: "test fixture, no inference claim".into(),
        };
        let next = accept(&t, &r, &serde_json::json!({"operation":"translate"})).unwrap();
        assert_eq!(next.versions["source"].cues, t.cues);
        assert_eq!(next.versions["es"].source_cues, t.cues);
        t = next;
        t.cues[0].text = "Manual correction".into();
        archive(&mut t);
        assert_eq!(t.versions["es"].cues[0].text, "Manual correction");
        let mut doc = editor::blank();
        captions::store(&mut doc, &t).unwrap();
        let reopened: Document =
            serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
        assert_eq!(
            captions::read(&reopened).unwrap().versions["source"].cues[0].text,
            "Hello world"
        );
    }
}
