//! Separate cloud consultation with a frozen, exact payload and per-request consent.
use aetherflow_headless::{
    agents::design_plan::{Design, OptionPlan},
    cloud_provider::{self, DesignContext, Job, Response, Review},
};
use eframe::egui;
use std::{sync::mpsc, time::Duration};

#[derive(Default)]
pub(super) struct State {
    open: bool,
    opted_in: bool,
    include_context: bool,
    editable: bool,
    story: bool,
    review_requested: bool,
    request_origin: Option<(Origin, String)>,
    proposal: Option<ProposedDesign>,
    key_entry: String,
    key_operation: Option<mpsc::Receiver<Result<String, String>>>,
    review: Option<Review>,
    review_origin: Option<Origin>,
    request: Option<Job>,
    response: Option<String>,
    status: String,
}

pub(super) struct Preview<'a> {
    pub(super) draft: &'a str,
    pub(super) active_composition: Option<&'a str>,
    pub(super) selected_layer: Option<&'a str>,
    pub(super) editable: Result<(Origin, Editable<'a>), String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Origin {
    pub(super) session: u64,
    pub(super) revision: u64,
    pub(super) conversation: usize,
    pub(super) composition: String,
    pub(super) layer: String,
    pub(super) selection: Option<Selection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Selection {
    pub(super) index: usize,
    pub(super) option_id: String,
    pub(super) client_id: u64,
    pub(super) preview_id: u64,
}

pub(super) enum Editable<'a> {
    New(DesignContext<'a>),
    Revision(&'a OptionPlan),
    Story(&'a cloud_provider::EditorialRequest),
}

pub(super) enum Proposal {
    New(Design),
    Revision(cloud_provider::Revision),
    Story(cloud_provider::StoryResponse),
}

pub(super) struct ProposedDesign {
    pub(super) origin: Origin,
    pub(super) brief: String,
    pub(super) proposal: Proposal,
}

impl State {
    pub(super) fn wants_design_context(&self) -> bool {
        self.open && self.editable
    }

    pub(super) fn open(&mut self) {
        self.close();
        self.open = true;
    }

    pub(super) fn open_design_review(&mut self) {
        self.open();
        self.editable = true;
        self.review_requested = true;
    }

    pub(super) fn open_story_review(&mut self) {
        self.open_design_review();
        self.story = true;
    }

    pub(super) fn story_review_open(&self) -> bool {
        self.open && self.story
    }

    pub(super) fn busy(&self) -> bool {
        self.request.is_some() || self.key_operation.is_some()
    }

    pub(super) fn show_proposal_error(&mut self, error: &str) {
        self.status = error.into();
    }

    pub(super) fn close(&mut self) {
        if let Some(job) = self.request.take() {
            job.cancel();
        }
        let mut bytes = std::mem::take(&mut self.key_entry).into_bytes();
        bytes.fill(0);
        // A requested Keychain operation is already in progress and replies to
        // a detached one-shot receiver. It never captures chat or project data.
        *self = Self::default();
    }

    fn keychain(&mut self, save: bool, ctx: &egui::Context) {
        let mut key = std::mem::take(&mut self.key_entry).into_bytes();
        let (send, recv) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("assistant-keychain".into())
            .spawn(move || {
                let result = if save {
                    std::str::from_utf8(&key)
                        .map_err(|error| error.to_string())
                        .and_then(cloud_provider::save_credential)
                        .map(|()| "Credential saved in macOS Keychain.".into())
                } else {
                    cloud_provider::remove_credential()
                        .map(|()| "Credential removed from macOS Keychain.".into())
                };
                key.fill(0);
                let _ = send.send(result);
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => {
                self.key_operation = Some(recv);
                self.status = "Waiting for macOS Keychain.".into();
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        preview: Preview<'_>,
    ) -> Option<ProposedDesign> {
        if !self.open {
            return None;
        }
        if let Some(result) = self.key_operation.as_ref().map(mpsc::Receiver::try_recv) {
            match result {
                Ok(result) => {
                    self.key_operation = None;
                    self.status = result.unwrap_or_else(|error| error);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.key_operation = None;
                    self.status = "Keychain operation ended before returning a result.".into();
                }
            }
        }
        if let Some(job) = self.request.as_mut() {
            if let Some(result) = job.poll_response() {
                self.request = None;
                match result {
                    Ok(Response::Advice(response)) => {
                        self.response = Some(response);
                        self.status = "Cloud advisory response received.".into();
                    }
                    Ok(response) => {
                        if let Some((origin, brief)) = self.request_origin.take() {
                            let proposal = match response {
                                Response::Design(design) => Proposal::New(design),
                                Response::Revision(patch) => Proposal::Revision(patch),
                                Response::Story(story) => Proposal::Story(story),
                                Response::Advice(_) => unreachable!(),
                            };
                            self.proposal = Some(ProposedDesign {
                                origin,
                                brief,
                                proposal,
                            });
                            self.status = "A typed proposal is ready for local preview.".into();
                        } else {
                            self.status =
                                "The proposal no longer has an approved request context.".into();
                        }
                    }
                    Err(error) => {
                        self.request_origin = None;
                        self.status = error;
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        let mut open = self.open;
        let title = if self.editable {
            "Review cloud request"
        } else {
            "Connect a cloud model"
        };
        egui::Window::new(title)
            .id(egui::Id::new("creative-assistant-cloud-setup"))
            .open(&mut open)
            .default_width(480.)
            .show(ctx, |ui| self.contents(ui, ctx, &preview));
        if !open {
            self.close();
        }
        self.proposal.take()
    }

    fn contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, preview: &Preview<'_>) {
        if self.editable {
            ui.label("OpenAI · Review the exact request before anything is sent.");
        } else {
            ui.label("OpenAI setup and optional cloud advice");
        }
        if !cloud_provider::available_on_platform() {
            ui.small("Secure cloud setup is currently available on macOS.");
            return;
        }
        ui.collapsing("OpenAI credential · macOS Keychain", |ui| {
            ui.small(
                "Save a key here if you have not set up OpenAI. Saving does not send a request.",
            );
            ui.add_enabled(
                self.key_operation.is_none() && self.request.is_none(),
                egui::TextEdit::singleline(&mut self.key_entry)
                    .password(true)
                    .char_limit(512)
                    .hint_text("API key"),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.key_operation.is_none()
                            && self.request.is_none()
                            && !self.key_entry.is_empty(),
                        egui::Button::new("Save to Keychain"),
                    )
                    .clicked()
                {
                    self.keychain(true, ctx);
                }
                if ui
                    .add_enabled(
                        self.key_operation.is_none() && self.request.is_none(),
                        egui::Button::new("Remove saved key"),
                    )
                    .clicked()
                {
                    self.keychain(false, ctx);
                }
            });
        });
        let enabled = !self.busy();
        if !self.editable {
            if ui
                .checkbox(&mut self.opted_in, "Enable stand-alone cloud advice")
                .changed()
                && !self.opted_in
            {
                self.cancel();
            }
            if !self.opted_in {
                if !self.status.is_empty() {
                    ui.small(&self.status);
                }
                return;
            }
        }
        if self.editable {
            match &preview.editable {
                Ok((_, Editable::Revision(option))) => {
                    ui.label(format!("Revise selected pending option · {}", option.label));
                    ui.small("Sends the current brief and selected option’s supported style fields. Studio preserves existing text, fonts and animation.");
                }
                Ok((_, Editable::New(_))) => {
                    ui.small(
                        "Sends the brief, canvas dimensions, allowed font IDs and design schema.",
                    );
                }
                Ok((_, Editable::Story(story))) if story.is_revision() => {
                    ui.small("OpenAI receives the reviewed approved speech excerpts, timing and revision goal. Existing captions and graphics are retimed locally.");
                }
                Ok((_, Editable::Story(_))) => {
                    ui.small("OpenAI receives the reviewed excerpts, timing, editorial goal and locked outputs. Studio prepares captions, any requested graphics, and the editable preview locally.");
                }
                Err(error) => {
                    ui.small(error);
                }
            };
            ui.small("Studio builds the preview locally. Applying the result requires separate approval.");
        }
        ui.add_enabled(
            enabled && !self.editable,
            egui::Checkbox::new(
                &mut self.include_context,
                "Include active composition and selected layer names",
            ),
        );
        if !self.editable {
            ui.small("The request contains the current draft and any enabled labels. It excludes attachments, images, transcripts and conversation history.");
        }
        let editable = self.editable;
        let include_context = self.include_context;
        let candidate = || {
            if editable {
                let (_, context) = preview.editable.as_ref().map_err(Clone::clone)?;
                return match context {
                    Editable::New(context) => Review::new_design(
                        preview.draft,
                        &Design::schema(),
                        DesignContext {
                            canvas: context.canvas,
                            font_ids: context.font_ids,
                        },
                    ),
                    Editable::Revision(option) => Review::new_revision(preview.draft, option),
                    Editable::Story(story) => Ok(story.review()),
                };
            }
            Review::new(
                preview.draft,
                preview.active_composition.filter(|_| include_context),
                preview.selected_layer.filter(|_| include_context),
            )
        };
        if self.review.as_ref().is_some_and(|review| {
            candidate().map_or(true, |current| current.body() != review.body())
                || (self.editable
                    && self.review_origin.as_ref()
                        != preview.editable.as_ref().ok().map(|(origin, _)| origin))
        }) {
            self.review = None;
            self.review_origin = None;
            self.status =
                "Request inputs changed. Review the updated payload before sending.".into();
        }
        let refresh_review = self.review.is_none()
            && ui
                .add_enabled(
                    enabled && !preview.draft.trim().is_empty(),
                    egui::Button::new("Review current request"),
                )
                .clicked();
        if std::mem::take(&mut self.review_requested) || refresh_review {
            match candidate() {
                Ok(review) => {
                    self.review_origin = if self.editable {
                        preview
                            .editable
                            .as_ref()
                            .ok()
                            .map(|(origin, _)| origin.clone())
                    } else {
                        None
                    };
                    self.review = Some(review);
                }
                Err(error) => self.status = error,
            }
        }
        if let Some(review) = &self.review {
            ui.small(format!("{} · {}", review.endpoint(), review.model()));
            ui.small("The provider also receives the saved API key in its Authorization header.");
            egui::ScrollArea::vertical()
                .id_salt("review-cloud-body")
                .max_height(190.)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(review.body()).monospace()).wrap());
                });
            if ui
                .add_enabled(enabled, egui::Button::new("Approve & send this request"))
                .clicked()
            {
                let review = self.review.take().expect("displayed review");
                self.response = None;
                self.request_origin = if self.editable {
                    self.review_origin
                        .take()
                        .map(|origin| (origin, preview.draft.to_owned()))
                } else {
                    None
                };
                match review.approve().start() {
                    Ok(job) => {
                        self.request = Some(job);
                        self.status = if self.story {
                            "Waiting for a cloud story proposal."
                        } else if self.editable {
                            "Waiting for a cloud design proposal."
                        } else {
                            "Waiting for cloud advice."
                        }
                        .into();
                    }
                    Err(error) => {
                        self.request_origin = None;
                        self.status = error;
                    }
                }
            }
        }
        if self.request.is_some() {
            if ui.button("Cancel cloud request").clicked() {
                if self.story {
                    self.close();
                    return;
                }
                self.cancel();
            }
        } else if self.editable && ui.button("Close cloud review").clicked() {
            self.close();
            return;
        }
        if !self.status.is_empty() {
            ui.small(&self.status);
        }
        if let Some(response) = &self.response {
            ui.separator();
            ui.strong("Cloud advice");
            egui::ScrollArea::vertical()
                .id_salt("cloud-response")
                .max_height(240.)
                .show(ui, |ui| {
                    ui.label(response);
                });
            if ui.button("Copy advice").clicked() {
                ctx.copy_text(response.clone());
            }
        }
    }

    fn cancel(&mut self) {
        self.review = None;
        self.review_origin = None;
        self.response = None;
        self.request_origin = None;
        self.proposal = None;
        if let Some(job) = self.request.take() {
            job.cancel();
            self.status = "Local wait cancelled. This cannot retract data already sent.".into();
        }
    }
}
