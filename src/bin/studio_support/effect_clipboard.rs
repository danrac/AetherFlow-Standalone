// Document-local snapshots. Layer references are scoped to their source composition.
impl Studio {
    pub(super) fn copy_selected_effects(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let Some(layer) = self.layer() else { return };
        let effects: Vec<_> = layer
            .effects
            .into_iter()
            .enumerate()
            .filter(|(i, _)| self.authoring.effect_selection.contains(i))
            .map(|(_, effect)| effect)
            .collect();
        if effects.is_empty() || effects.len() != self.authoring.effect_selection.len() {
            self.status = "Select the effects again before copying".into();
            return;
        }
        self.authoring.effect_origin = Some((
            self.session.session_id(),
            self.session.document().composition().id.clone(),
            layer.source,
        ));
        self.authoring.key_clipboard = None;
        self.ux.clipboard = None;
        self.status = format!("Copied {} effect(s)", effects.len());
        self.authoring.effect_clipboard = Some(effects);
    }

    pub(super) fn paste_effect_button(&mut self, ui: &mut egui::Ui) -> bool {
        let n = self.authoring.effect_clipboard.as_ref().map_or(0, Vec::len);
        ui.add_enabled(
            n > 0,
            egui::Button::new(if n > 1 {
                "Paste Effects"
            } else {
                "Paste Effect"
            }),
        )
        .clicked()
    }

    pub(super) fn paste_effect_stack(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let Some(stack) = self.authoring.effect_clipboard.as_ref() else {
            return;
        };
        let Some((session, comp, source)) = &self.authoring.effect_origin else {
            return;
        };
        if *session != self.session.session_id() {
            self.status = "Copy effects from the current project first".into();
            return;
        }
        let ids = self.selected_ids();
        let mut doc = self.session.snapshot().document;
        let targets: Vec<_> = doc
            .composition()
            .layers
            .iter()
            .filter(|l| ids.contains(&l.id))
            .collect();
        if targets.is_empty()
            || targets.iter().any(|l| {
                workspace::is_audio(&doc, l)
                    || matches!(l.kind.as_str(), "camera" | "light" | "null" | "audio")
            })
        {
            self.status = "Paste cancelled. Select visual layers only".into();
            return;
        }
        for effect in stack {
            if effect.simulation_bake.is_some()
                || matches!(effect.kind.as_str(), "roto_brush" | "camera_tracker")
            {
                self.status = format!(
                    "Paste cancelled. {} needs editable, source-independent data",
                    effect.kind
                );
                return;
            }
            if effect.kind == "density_instance"
                && (source.is_none() || targets.iter().any(|l| &l.source != source))
            {
                self.status =
                    "Paste linked density onto another instance of its source precomp".into();
                return;
            }
            for input in effect
                .rain_inputs
                .values()
                .chain(effect.emitter_source.iter().map(|s| &s.source_layer_id))
                .chain(effect.curve_emitter.iter().map(|s| &s.source_layer_id))
            {
                if comp != &doc.composition().id
                    || ids.contains(input)
                    || !doc.composition().layers.iter().any(|l| &l.id == input)
                {
                    self.status=format!("Paste cancelled. Input layer {input} must exist in the same composition and cannot be a destination");
                    return;
                }
            }
        }
        let count = stack.len();
        for layer in doc
            .composition_mut()
            .layers
            .iter_mut()
            .filter(|l| ids.contains(&l.id))
        {
            layer
                .effects
                .extend(stack.iter().cloned().map(|mut effect| {
                    effect.id = Some(format!("effect-{}", uuid::Uuid::new_v4().simple()));
                    effect
                }));
        }
        editor::feature(&mut doc, "effect-identities.v1");
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        if let Err(e) = doc.validate() {
            self.status = format!("Paste cancelled. {e}");
            return;
        }
        let revision = self.session.revision();
        self.apply(vec![Command::ReplaceDocument { document: doc }]);
        if self.session.revision() != revision {
            self.ux.focused_effect = None;
            self.authoring.effect_selection.clear();
            self.authoring.effect_selection_ids.clear();
            self.authoring.selected_keys.clear();
            self.authoring.inline_effect_focus = false;
            self.status = format!("Pasted {count} effect(s) on {} layer(s)", ids.len());
        }
    }
}
