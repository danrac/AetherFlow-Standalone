use super::*;
use aetherflow_headless::document::{ProjectItem, PROPERTIES};
const PROJECT_BROWSER_EXTENSION: &str = "org.aetherflow.project-browser";
const ROOT_FOLDER: &str = "__root__";
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectFolders {
    #[serde(default = "project_folder_version")]
    version: u32,
    #[serde(default)]
    folders: Vec<ProjectFolder>,
    #[serde(default)]
    memberships: std::collections::BTreeMap<String, String>,
}
fn project_folder_version() -> u32 {
    1
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct ProjectFolder {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
}
fn project_folders(doc: &Document) -> Result<ProjectFolders, String> {
    let folders: ProjectFolders = match doc.extensions.get(PROJECT_BROWSER_EXTENSION) {
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|e| format!("Project folders need repair: {e}")),
        None => Ok(ProjectFolders {
            version: 1,
            ..Default::default()
        }),
    }?;
    let mut ids = std::collections::BTreeSet::new();
    for folder in &folders.folders {
        if !ids.insert(&folder.id) {
            return Err("Duplicate Project folder ID".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        seen.insert(&folder.id);
        let mut parent = folder.parent.as_ref();
        while let Some(id) = parent {
            if !seen.insert(id) {
                return Err("Project folders contain a cycle".into());
            }
            let source = folders
                .folders
                .iter()
                .find(|f| &f.id == id)
                .ok_or("Project folder parent is missing")?;
            parent = source.parent.as_ref();
        }
    }
    Ok(folders)
}
fn store_project_folders(doc: &mut Document, folders: &ProjectFolders) -> Result<(), String> {
    if folders.folders.iter().any(|f| f.parent.is_some()) {
        editor::feature(doc, "project-folders.v2");
    }
    doc.extensions.insert(
        PROJECT_BROWSER_EXTENSION.into(),
        serde_json::to_value(folders).map_err(|e| e.to_string())?,
    );
    Ok(())
}
#[derive(Clone)]
struct ProjectRow {
    depth: usize,
    id: String,
    name: String,
    kind: String,
    size: [f64; 2],
    duration: Option<f64>,
    uses: usize,
    path: Option<String>,
    composition: bool,
}
impl ProjectRow {
    fn type_badge(&self) -> &'static str {
        if self.composition {
            "COMP"
        } else {
            match self.kind.as_str() {
                "video" => "VID",
                "audio" => "AUD",
                "image" => "IMG",
                "vector" => "SVG",
                "text" => "TEXT",
                "mesh" => "3D",
                "solid" => "SOL",
                "shape" => "SHP",
                "folder" => "DIR",
                _ => "ITEM",
            }
        }
    }
    fn type_name(&self) -> &str {
        if self.composition {
            "Composition"
        } else {
            &self.kind
        }
    }
}
pub struct ItemDraft {
    pub id: String,
    pub name: String,
    pub size: [f64; 2],
    pub color: [f32; 4],
    pub error: String,
}
fn project_tree(
    folders: &ProjectFolders,
    items: &[ProjectRow],
    closed: &std::collections::BTreeSet<String>,
    searching: bool,
) -> Vec<ProjectRow> {
    fn visit(
        parent: Option<&str>,
        depth: usize,
        folders: &ProjectFolders,
        items: &[ProjectRow],
        closed: &std::collections::BTreeSet<String>,
        searching: bool,
        out: &mut Vec<ProjectRow>,
    ) {
        if depth > 128 {
            return;
        }
        let mut children: Vec<_> = folders
            .folders
            .iter()
            .filter(|f| f.parent.as_deref() == parent)
            .collect();
        children.sort_by_key(|f| f.name.to_lowercase());
        for folder in children {
            out.push(ProjectRow {
                depth,
                id: folder.id.clone(),
                name: folder.name.clone(),
                kind: "folder".into(),
                size: [0., 0.],
                duration: None,
                uses: 0,
                path: None,
                composition: false,
            });
            if searching || !closed.contains(&folder.id) {
                visit(
                    Some(&folder.id),
                    depth + 1,
                    folders,
                    items,
                    closed,
                    searching,
                    out,
                );
            }
        }
        for item in items {
            let member = folders
                .memberships
                .get(&item.id)
                .filter(|id| folders.folders.iter().any(|f| &f.id == *id));
            if member.map(String::as_str) == parent {
                let mut row = item.clone();
                row.depth = depth;
                out.push(row);
            }
        }
    }
    let mut out = vec![ProjectRow {
        depth: 0,
        id: ROOT_FOLDER.into(),
        name: "Project root".into(),
        kind: "folder".into(),
        size: [0., 0.],
        duration: None,
        uses: 0,
        path: None,
        composition: false,
    }];
    if searching || !closed.contains(ROOT_FOLDER) {
        visit(None, 1, folders, items, closed, searching, &mut out);
    }
    out
}
pub struct LayerDrag {
    id: String,
    origin: egui::Pos2,
    position: egui::Pos2,
    revision: u64,
    session: u64,
    composition: String,
}
pub struct ClipDrag {
    id: String,
    origin: f32,
    current: f32,
    first: i64,
    last: i64,
    mode: i32,
    session: u64,
    revision: u64,
    composition: String,
}
pub struct ProjectDrag {
    id: String,
    origin: egui::Pos2,
    position: egui::Pos2,
}
fn clip_candidate(d: &ClipDrag, x: f32, width: f32, frames: i64) -> (i64, i64, i64) {
    let delta = ((x - d.origin) / width * frames as f32).round() as i64;
    match d.mode {
        -1 => ((d.first + delta).clamp(0, d.last - 1), d.last, 0),
        1 => (d.first, (d.last + delta).clamp(d.first + 1, frames), 0),
        _ => {
            let delta = delta.clamp(-d.first, frames - d.last);
            (d.first + delta, d.last + delta, delta)
        }
    }
}
const LABELS: [(&str, [u8; 3]); 8] = [
    ("Violet", [174, 146, 229]),
    ("Blue", [110, 163, 233]),
    ("Teal", [88, 190, 175]),
    ("Green", [136, 190, 116]),
    ("Yellow", [225, 194, 109]),
    ("Orange", [232, 158, 100]),
    ("Rose", [222, 126, 158]),
    ("Gray", [149, 158, 174]),
];
pub(super) fn is_audio(doc: &Document, layer: &Layer) -> bool {
    layer
        .source
        .as_ref()
        .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "audio"))
}
fn layer_color(doc: &Document, id: &str) -> Color32 {
    let c = LABELS[editor::label_index(doc, id)].1;
    Color32::from_rgb(c[0], c[1], c[2])
}
pub struct AudioPlayback {
    pub child: std::process::Child,
    pub file: PathBuf,
}
impl Drop for AudioPlayback {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.file);
    }
}
impl Studio {
    fn rename_project_item(&mut self, id: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.status = "An item name cannot be empty".into();
            return;
        }
        let mut doc = self.session.snapshot().document;
        if let Some(c) = doc.compositions.iter_mut().find(|c| c.id == id) {
            c.name = name.into();
        } else if let Some(a) = doc.assets.iter_mut().find(|a| a.id == id) {
            a.name = name.into();
        } else if let Ok(mut folders) = project_folders(&doc) {
            if let Some(f) = folders.folders.iter_mut().find(|f| f.id == id) {
                f.name = name.into();
                doc.extensions.insert(
                    PROJECT_BROWSER_EXTENSION.into(),
                    serde_json::to_value(folders).unwrap(),
                );
            }
        }
        self.replace_project(doc);
    }
    pub(super) fn remove_project_selection(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let ids: Vec<_> = if self.ux.project_selected.is_empty() {
            self.project_drag_ids(&self.project_selection)
        } else {
            self.ux.project_selected.iter().cloned().collect()
        };
        let Ok(mut folders) = project_folders(&doc) else {
            return;
        };
        if ids.is_empty() {
            return;
        }
        let remaining_comps: Vec<_> = doc
            .compositions
            .iter()
            .filter(|c| !ids.contains(&c.id))
            .collect();
        if remaining_comps.is_empty() {
            self.status = "Keep at least one composition in the project".into();
            return;
        }
        if remaining_comps
            .iter()
            .flat_map(|c| &c.layers)
            .any(|l| l.source.as_ref().is_some_and(|id| ids.contains(id)))
        {
            self.status =
                "An item is still used by a composition; remove its instances first".into();
            return;
        }
        for id in &ids {
            if folders.folders.iter().any(|f| &f.id == id)
                && (folders
                    .folders
                    .iter()
                    .any(|f| f.parent.as_ref() == Some(id) && !ids.contains(&f.id))
                    || folders
                        .memberships
                        .iter()
                        .any(|(item, parent)| parent == id && !ids.contains(item)))
            {
                self.status =
                    "Move or select the folder contents before deleting the folder".into();
                return;
            }
        }
        let active = doc.composition().id.clone();
        let replacement = remaining_comps[0].id.clone();
        doc.assets.retain(|a| !ids.contains(&a.id));
        doc.compositions.retain(|c| !ids.contains(&c.id));
        if ids.contains(&active) {
            doc.active_composition = Some(replacement);
            self.frame = 0;
            self.fields_for = None;
        }
        folders.folders.retain(|f| !ids.contains(&f.id));
        for id in &ids {
            folders.memberships.remove(id);
            if let Some(text) = doc
                .extensions
                .get_mut("org.aetherflow.text")
                .and_then(|v| v.as_object_mut())
            {
                text.remove(id);
            }
        }
        if store_project_folders(&mut doc, &folders).is_ok() {
            self.replace_project(doc);
            self.ux.project_selected.clear();
            self.project_selection.clear();
        }
    }
    pub(super) fn replace_project(&mut self, mut doc: Document) {
        let remaining: std::collections::BTreeSet<_> = doc
            .compositions
            .iter()
            .flat_map(|c| c.layers.iter().map(|l| l.id.clone()))
            .collect();
        if let Some(map) = doc
            .extensions
            .get_mut(parenting::EXT)
            .and_then(|v| v.as_object_mut())
        {
            map.retain(|id, _| remaining.contains(id));
        }
        self.apply(vec![Command::ReplaceDocument { document: doc }]);
    }
    pub(super) fn collect_project(&mut self) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        let Some(folder) = rfd::FileDialog::new()
            .set_title("Collect project and media")
            .pick_folder()
        else {
            return;
        };
        let output = folder.join(format!(
            "AetherFlow Project {}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let result = (|| -> aetherflow_headless::Result<()> {
            std::fs::create_dir(&output)
                .map_err(|e| aetherflow_headless::error("IO_ERROR", "collect", &e.to_string()))?;
            let doc = storage::stage_media(
                &self.session.snapshot().document,
                &output,
                &AtomicBool::new(false),
            )?;
            let path = output.join("Project.aetherflow.json");
            storage::atomic_write(
                &path,
                &storage::portable(&doc, &path).serialize()?,
                storage::Fault::None,
            )
        })();
        self.status = match result {
            Ok(()) => format!("Project and media collected: {}", output.display()),
            Err(e) => e.to_string(),
        };
        self.last_export = Some(output);
    }
    pub(super) fn new_item(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let id = editor::unique_layer_id(&doc);
        doc.assets.push(ProjectItem {
            shape: None,
            id: id.clone(),
            name: "Solid".into(),
            kind: "solid".into(),
            size: [320., 180.],
            color_linear: [0.45, 0.2, 0.8, 1.],
            path: None,
            duration: None,
        });
        editor::feature(&mut doc, "project-items.v1");
        self.replace_project(doc);
        self.project_selection = id;
        self.edit_item();
    }
    pub(super) fn new_composition(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let mut c = editor::blank().compositions.remove(0);
        c.id = editor::unique_layer_id(&doc);
        c.name = format!("Composition {}", doc.compositions.len() + 1);
        doc.compositions.push(c);
        let id = doc.compositions.last().unwrap().id.clone();
        let layer_id = editor::unique_layer_id(&doc);
        let c = doc.compositions.last_mut().unwrap();
        c.layers[0].id = layer_id.clone();
        c.layers[0].visible = false;
        c.layers[0].name = "Background".into();
        c.layer_order = vec![layer_id];
        editor::feature(&mut doc, "composition-instances.v1");
        self.replace_project(doc);
        self.activate_comp(&id);
    }
    pub(super) fn sync_comp_tabs(&mut self) {
        let snap = self.session.snapshot();
        if self.ux.comp_session != Some(snap.session_id) {
            self.ux.open_comps.clear();
            self.ux.comp_frames.clear();
            self.ux.comp_session = Some(snap.session_id);
        }
        self.ux
            .open_comps
            .retain(|id| snap.document.compositions.iter().any(|c| &c.id == id));
        let active = &snap.document.composition().id;
        if !self.ux.open_comps.contains(active) {
            self.ux.open_comps.push(active.clone());
        }
    }
    fn close_comp_tab(&mut self, id: &str) {
        self.sync_comp_tabs();
        if self.ux.open_comps.len() <= 1 {
            return;
        }
        if self.session.snapshot().document.composition().id == id {
            let index = self
                .ux
                .open_comps
                .iter()
                .position(|open| open == id)
                .unwrap_or(0);
            let next = self.ux.open_comps[if index > 0 { index - 1 } else { 1 }].clone();
            self.activate_comp(&next);
            if self.session.snapshot().document.composition().id != next {
                return;
            }
        }
        self.ux.open_comps.retain(|open| open != id);
    }
    fn composition_tabs(&mut self, ui: &mut egui::Ui) {
        self.sync_comp_tabs();
        let doc = self.session.snapshot().document;
        let active = doc.composition().id.clone();
        let mut switch = None;
        let mut close = None;
        egui::ScrollArea::horizontal()
            .id_salt("composition-tabs")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    for id in &self.ux.open_comps {
                        let Some(comp) = doc.compositions.iter().find(|c| &c.id == id) else {
                            continue;
                        };
                        let selected = id == &active;
                        let row = egui::Frame::new()
                            .fill(if selected {
                                Color32::from_rgb(44, 43, 57)
                            } else {
                                Color32::from_rgb(29, 31, 38)
                            })
                            .inner_margin(egui::Margin::symmetric(5, 2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(egui::Button::new(&comp.name).frame(false))
                                        .on_hover_text("Switch composition")
                                        .clicked()
                                    {
                                        switch = Some(id.clone());
                                    }
                                    if self.ux.open_comps.len() > 1
                                        && ui
                                            .small_button("×")
                                            .on_hover_text(
                                                "Close tab · composition stays in Project",
                                            )
                                            .clicked()
                                    {
                                        close = Some(id.clone());
                                    }
                                });
                            });
                        if selected {
                            ui.painter().hline(
                                row.response.rect.x_range(),
                                row.response.rect.bottom(),
                                egui::Stroke::new(2., Color32::from_rgb(163, 143, 224)),
                            );
                        }
                    }
                });
            });
        if let Some(id) = switch {
            self.activate_comp(&id);
            self.alpha.item_view = false;
        }
        if let Some(id) = close {
            self.close_comp_tab(&id);
        }
    }
    pub(super) fn activate_comp(&mut self, id: &str) {
        if !self.flush_fields() {
            return;
        }
        let mut candidate = self.session.snapshot().document;
        candidate.active_composition = Some(id.into());
        if let Err(e) = editor::timeline_frames(&candidate) {
            self.status = e.to_string();
            return;
        }
        self.sync_comp_tabs();
        let previous = self.session.snapshot().document.composition().id.clone();
        self.ux.comp_frames.insert(previous, self.frame);
        match self.session.activate(id) {
            Ok(()) => {
                if !self.ux.open_comps.iter().any(|open| open == id) {
                    self.ux.open_comps.push(id.into());
                }
                self.playing = false;
                self.frame = self
                    .ux
                    .comp_frames
                    .get(id)
                    .copied()
                    .unwrap_or(0)
                    .clamp(0, editor::timeline_frames(&candidate).unwrap_or(1) - 1);
                self.fields_for = None;
                self.ensure_selection();
                self.project_selection = id.into();
                self.requested = None;
                self.shown = None;
                self.status = "Composition opened".into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    pub(super) fn add_instance(&mut self) {
        self.insert_project_items(&self.project_selection.clone(), self.frame, None);
    }
    pub(super) fn drop_instance_on_canvas(&mut self, source: &str, point: [f64; 2]) {
        self.insert_project_items(source, self.frame, Some(point));
    }
    pub(super) fn import_items(&mut self) {
        if !self.flush_fields() {
            return;
        }
        self.playing = false;
        let Some(paths) = rfd::FileDialog::new()
            .set_title("Import project items")
            .add_filter(
                "Supported media",
                &[
                    "png", "jpg", "jpeg", "gif", "tif", "tiff", "bmp", "webp", "svg", "obj", "mp4",
                    "mov", "m4v", "wav", "aif", "aiff", "mp3", "m4a", "aac",
                ],
            )
            .pick_files()
        else {
            return;
        };
        self.import_paths(paths);
    }
    pub(super) fn import_paths(&mut self, paths: Vec<PathBuf>) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let mut errors = vec![];
        let mut count = 0;
        let mut imported = std::collections::BTreeSet::new();
        for path in paths {
            let id = editor::unique_layer_id(&doc);
            match aetherflow_headless::media::import(
                &path,
                &aetherflow_headless::media::media_directory(&self.path),
                id,
            ) {
                Ok(item) => {
                    self.project_selection = item.id.clone();
                    imported.insert(item.id.clone());
                    doc.assets.push(item);
                    count += 1;
                }
                Err(e) => errors.push(format!(
                    "{}: {e}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        if count > 0 {
            editor::feature(&mut doc, "project-items.v1");
            editor::feature(&mut doc, "media-sources.v1");
            if let Ok(mut folders) = project_folders(&doc) {
                if folders
                    .folders
                    .iter()
                    .any(|f| f.id == self.alpha.project_folder_filter)
                {
                    for id in &imported {
                        folders
                            .memberships
                            .insert(id.clone(), self.alpha.project_folder_filter.clone());
                    }
                    let _ = store_project_folders(&mut doc, &folders);
                }
            }
            self.replace_project(doc);
            self.ux.project_selected = imported;
        }
        self.status = if errors.is_empty() {
            format!("Imported {count} project items. Select an item and Add to composition.")
        } else {
            format!("Imported {count}; {}", errors.join(" · "))
        };
    }
    pub(super) fn edit_item(&mut self) {
        let doc = self.session.snapshot().document;
        if let Some(item) = doc.assets.iter().find(|a| a.id == self.project_selection) {
            self.item_editor = Some(ItemDraft {
                id: item.id.clone(),
                name: item.name.clone(),
                size: item.size,
                color: item.color_linear.map(|v| v as f32),
                error: String::new(),
            });
        }
    }
    pub(super) fn make_source(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let mut doc = self.session.snapshot().document;
        let Some(layer) = self.layer() else {
            return;
        };
        if layer.source.is_some() {
            return;
        }
        let id = editor::unique_layer_id(&doc);
        if layer.shape.is_some() {
            editor::feature(&mut doc, "project-shapes.v1");
        }
        doc.assets.push(ProjectItem {
            shape: layer.shape.clone(),
            id: id.clone(),
            name: layer.name.clone(),
            kind: "solid".into(),
            size: layer.size,
            color_linear: layer.color_linear,
            path: None,
            duration: None,
        });
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == layer.id)
            .unwrap()
            .source = Some(id.clone());
        editor::feature(&mut doc, "project-items.v1");
        self.replace_project(doc);
        self.project_selection = id;
    }
    pub(super) fn item_editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.item_editor.take() else {
            return;
        };
        let mut keep = true;
        egui::Modal::new(egui::Id::new("project_item_editor")).show(ctx,|ui|{
            ui.heading("Project item");ui.text_edit_singleline(&mut draft.name);
            let doc=self.session.snapshot().document;let Some(item)=doc.assets.iter().find(|a|a.id==draft.id)else{keep=false;return;};
            ui.label(format!("{} · {} × {}",item.kind,item.size[0],item.size[1]));
            if item.kind=="solid" {ui.horizontal(|ui|{ui.add(icons::Number::new(&mut draft.size[0]).prefix("Width ").range(1.0..=8192.));ui.add(icons::Number::new(&mut draft.size[1]).prefix("Height ").range(1.0..=8192.));});ui.label("Source color (linear RGB)");ui.color_edit_button_rgba_unmultiplied(&mut draft.color);}
            if let Some(path)=&item.path {ui.label(path);}
            ui.small("Source changes affect every instance. Layer transforms and animation remain independent.");
            ui.colored_label(Color32::LIGHT_RED,&draft.error);
            ui.horizontal(|ui|{if ui.button("Apply source").clicked(){let mut doc=self.session.snapshot().document;let item=doc.assets.iter_mut().find(|a|a.id==draft.id).unwrap();item.name=draft.name.clone();if item.kind=="solid"{item.size=draft.size;item.color_linear=draft.color.map(|v|v as f64);}match doc.validate(){Ok(())=>{self.replace_project(doc);keep=false;},Err(e)=>draft.error=e.to_string()}}
                if ui.button("Cancel").clicked(){keep=false;}
            });
        });
        if keep {
            self.item_editor = Some(draft);
        }
    }
    fn project_item_response(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        id: &str,
        path: Option<&str>,
    ) {
        for event in ui.ctx().input(|i| i.events.clone()) {
            match event {
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                }
                | egui::Event::WindowFocused(false) => {
                    self.project_drag = None;
                    self.alpha.project_canvas_drop = None;
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if response.rect.contains(pos)
                    && ui.clip_rect().contains(pos)
                    && ui.ctx().layer_id_at(pos) == Some(ui.layer_id()) =>
                {
                    self.project_drag = Some(ProjectDrag {
                        id: id.into(),
                        origin: pos,
                        position: pos,
                    });
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(d) = &mut self.project_drag {
                        d.position = pos;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some(d) = self.project_drag.take() {
                        let folder = self
                            .alpha
                            .project_folder_targets
                            .iter()
                            .find(|(_, rect, layer)| {
                                rect.contains(pos) && ui.ctx().layer_id_at(pos) == Some(*layer)
                            })
                            .map(|(id, _, _)| id.clone());
                        if pos.distance(d.origin) > 4. && !self.dialog_open() {
                            if let Some(folder) = folder {
                                if self.flush_fields() {
                                    let fresh = self.session.snapshot().document;
                                    self.assign_project_folder(
                                        &fresh,
                                        &d.id,
                                        if folder == ROOT_FOLDER {
                                            None
                                        } else {
                                            Some(&folder)
                                        },
                                    );
                                }
                                continue;
                            }
                        }
                        if pos.distance(d.origin) > 4.
                            && !self.timeline_drop.contains(pos)
                            && !self.dialog_open()
                        {
                            self.alpha.project_canvas_drop = Some((d.id, pos));
                            continue;
                        }
                        if pos.distance(d.origin) > 4.
                            && self.timeline_drop.contains(pos)
                            && self
                                .ux
                                .timeline_layer
                                .is_none_or(|layer| ui.ctx().layer_id_at(pos) == Some(layer))
                            && !self.dialog_open()
                            && self.flush_fields()
                        {
                            let fresh = self.session.snapshot().document;
                            let frame = self.project_drop_frame(pos, &fresh);
                            self.insert_project_items(&d.id, frame, None);
                        }
                    }
                }
                _ => (),
            }
        }
        response.context_menu(|ui| {
            let doc = self.session.snapshot().document;
            if id == ROOT_FOLDER
                || project_folders(&doc).is_ok_and(|f| f.folders.iter().any(|f| f.id == id))
            {
                if ui.button("New folder inside…").clicked() {
                    self.alpha.project_folder_filter = id.into();
                    self.alpha.project_new_folder = true;
                    ui.close();
                }
                if ui.button("Expand selected folders").clicked() {
                    self.expand_project_selection(id, true);
                    ui.close();
                }
                if ui.button("Collapse selected folders").clicked() {
                    self.expand_project_selection(id, false);
                    ui.close();
                }
                return;
            }
            if ui.button("Open in Item viewer").clicked() {
                self.project_selection = id.into();
                self.open_source_view();
                ui.close();
            }
            let doc = self.session.snapshot().document;
            let composition = doc.compositions.iter().any(|comp| comp.id == id);
            if !composition && ui.button("Edit source properties…").clicked() {
                self.project_selection = id.into();
                self.edit_item();
                ui.close();
            }
            if composition && ui.button("Open composition").clicked() {
                self.activate_comp(id);
                self.alpha.item_view = false;
                ui.close();
            }
            let unused = doc.assets.iter().any(|item| item.id == id)
                && !doc
                    .compositions
                    .iter()
                    .flat_map(|c| &c.layers)
                    .any(|l| l.source.as_deref() == Some(id));
            if ui
                .add_enabled(unused, egui::Button::new("Remove unused source"))
                .clicked()
                && self.flush_fields()
            {
                let mut next = self.session.snapshot().document;
                if let Ok(mut folders) = project_folders(&next) {
                    next.assets.retain(|a| a.id != id);
                    folders.memberships.remove(id);
                    if store_project_folders(&mut next, &folders).is_ok() {
                        self.replace_project(next);
                    }
                }
                ui.close();
            }
            if let Some(path) = path {
                if ui.button("Reveal in Finder").clicked() {
                    self.status = match std::process::Command::new("/usr/bin/open")
                        .arg("-R")
                        .arg(path)
                        .spawn()
                    {
                        Ok(_) => "Source revealed in Finder".into(),
                        Err(e) => e.to_string(),
                    };
                    ui.close();
                }
                ui.add(egui::Label::new(path).wrap());
            }
        });
    }
    pub(super) fn project_drag_feedback(
        &self,
        ui: &egui::Ui,
        doc: &Document,
        canvas: Rect,
        scale: f32,
    ) {
        let Some(drag) = self
            .project_drag
            .as_ref()
            .filter(|d| d.position.distance(d.origin) > 4.)
        else {
            return;
        };
        if self.dialog_open() {
            return;
        }
        let point = drag.position;
        let asset = doc.assets.iter().find(|a| a.id == drag.id);
        let comp = doc.compositions.iter().find(|c| c.id == drag.id);
        let name = asset
            .map(|a| a.name.as_str())
            .or_else(|| comp.map(|c| c.name.as_str()))
            .unwrap_or("Project item");
        let accent = Color32::from_rgb(183, 160, 255);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("project-drag-feedback"),
        ));
        let target = if self
            .alpha
            .project_folder_targets
            .iter()
            .any(|(_, rect, layer)| {
                rect.contains(point) && ui.ctx().layer_id_at(point) == Some(*layer)
            }) {
            "Move to folder".to_owned()
        } else if self.timeline_drop.contains(point) {
            let frame = self.project_drop_frame(point, doc);
            painter.line_segment(
                [
                    egui::pos2(point.x, self.timeline_drop.top()),
                    egui::pos2(point.x, self.timeline_drop.bottom()),
                ],
                egui::Stroke::new(2., accent),
            );
            format!("Add at frame {frame}")
        } else if canvas.contains(point) && ui.ctx().layer_id_at(point) == Some(ui.layer_id()) {
            let size = asset
                .map(|a| a.size)
                .or_else(|| comp.map(|c| [c.width as f64, c.height as f64]));
            if let Some(size) = size {
                let bounds = Rect::from_center_size(
                    point,
                    egui::vec2(size[0] as f32, size[1] as f32) * scale,
                );
                let clipped = painter.with_clip_rect(canvas);
                clipped.rect_filled(bounds, 0., accent.gamma_multiply(0.12));
                clipped.rect_stroke(
                    bounds,
                    0.,
                    egui::Stroke::new(1., accent),
                    egui::StrokeKind::Inside,
                );
                clipped.line_segment(
                    [point - egui::vec2(6., 0.), point + egui::vec2(6., 0.)],
                    egui::Stroke::new(1., accent),
                );
                clipped.line_segment(
                    [point - egui::vec2(0., 6.), point + egui::vec2(0., 6.)],
                    egui::Stroke::new(1., accent),
                );
            }
            format!("Place at frame {}", self.frame)
        } else {
            "Drag to composition, timeline or folder".into()
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let text = format!("{name}\n{target} · Esc to cancel");
        let galley = painter.layout(text, egui::FontId::proportional(11.), Color32::WHITE, 240.);
        let size = galley.size() + egui::vec2(16., 10.);
        let screen = ui.ctx().content_rect();
        let position = egui::pos2(
            (point.x + 16.)
                .min(screen.right() - size.x)
                .max(screen.left()),
            (point.y + 18.)
                .min(screen.bottom() - size.y)
                .max(screen.top()),
        );
        painter.rect_filled(
            Rect::from_min_size(position, size),
            4.,
            Color32::from_rgb(38, 36, 46),
        );
        painter.galley(position + egui::vec2(8., 5.), galley, Color32::WHITE);
    }
    fn create_project_folder(&mut self, doc: &Document, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.status = "Folder needs a name".into();
            return;
        }
        if name.len() > 80 {
            self.status = "Folder names are limited to 80 characters".into();
            return;
        }
        let mut next = doc.clone();
        let mut folders = match project_folders(&next) {
            Ok(folders) => folders,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        if folders
            .folders
            .iter()
            .any(|folder| folder.name.eq_ignore_ascii_case(name))
        {
            self.status = "A folder with that name already exists".into();
            return;
        }
        if folders.folders.len() >= 128 {
            self.status = "This project already has 128 folders".into();
            return;
        }
        let id = (1..)
            .map(|n| format!("folder-{n}"))
            .find(|id| !folders.folders.iter().any(|folder| folder.id == *id))
            .unwrap();
        folders.folders.push(ProjectFolder {
            id: id.clone(),
            name: name.into(),
            parent: folders
                .folders
                .iter()
                .any(|f| f.id == self.alpha.project_folder_filter)
                .then(|| self.alpha.project_folder_filter.clone()),
        });
        if let Err(error) = store_project_folders(&mut next, &folders) {
            self.status = error;
            return;
        }
        self.ux
            .closed_folders
            .remove(&self.alpha.project_folder_filter);
        self.alpha.project_folder_filter = id;
        self.replace_project(next);
        self.status = "Project folder created".into();
    }
    fn expand_project_selection(&mut self, id: &str, expand: bool) {
        let doc = self.session.snapshot().document;
        let Ok(folders) = project_folders(&doc) else {
            return;
        };
        for target in self.project_drag_ids(id) {
            if target == ROOT_FOLDER || folders.folders.iter().any(|f| f.id == target) {
                if expand {
                    self.ux.closed_folders.remove(&target);
                } else {
                    self.ux.closed_folders.insert(target);
                }
            }
        }
    }
    fn assign_project_folder(&mut self, doc: &Document, item: &str, folder: Option<&str>) {
        let mut next = doc.clone();
        let mut folders = match project_folders(&next) {
            Ok(folders) => folders,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        if folder.is_some_and(|target| !folders.folders.iter().any(|f| f.id == target)) {
            self.status = "That Project folder no longer exists".into();
            return;
        }
        let ids = self.project_drag_ids(item);
        for id in &ids {
            if id == ROOT_FOLDER {
                self.status = "The Project root cannot be moved".into();
                return;
            }
            if let Some(entry) = folders.folders.iter_mut().find(|f| &f.id == id) {
                entry.parent = folder.map(str::to_owned);
            } else if let Some(target) = folder {
                folders.memberships.insert(id.clone(), target.into());
            } else {
                folders.memberships.remove(id);
            }
        }
        // Validate the entire proposed tree before publishing any part of a group move.
        let mut candidate = next.clone();
        if let Err(error) = store_project_folders(&mut candidate, &folders)
            .and_then(|_| project_folders(&candidate).map(|_| ()))
        {
            self.status = error;
            return;
        }
        if let Some(target) = folder {
            self.ux.closed_folders.remove(target);
        }
        if let Err(error) = store_project_folders(&mut next, &folders) {
            self.status = error;
            return;
        }
        self.replace_project(next);
        self.status = "Project item organized".into();
    }
    pub(super) fn project_folder_dialog(&mut self, ctx: &egui::Context, doc: &Document) {
        if !self.alpha.project_new_folder {
            return;
        }
        let mut open = true;
        let mut finish = false;
        egui::Window::new("New Project folder")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Name");
                let response = ui.add_sized(
                    [260., 20.],
                    egui::TextEdit::singleline(&mut self.alpha.project_new_folder_name)
                        .hint_text("For example: Footage"),
                );
                response.request_focus();
                ui.horizontal(|ui| {
                    if ui.button("Create folder").clicked()
                        || (response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        let name = std::mem::take(&mut self.alpha.project_new_folder_name);
                        self.create_project_folder(doc, &name);
                        if self.status == "Project folder created" {
                            finish = true;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        finish = true;
                    }
                });
            });
        if finish {
            open = false;
        }
        self.alpha.project_new_folder = open;
        if !open {
            self.alpha.project_new_folder_name.clear();
        }
    }
    pub(super) fn project_contents(&mut self, ui: &mut egui::Ui, doc: &Document) {
        self.ux.project_rect = Some(ui.max_rect());
        self.ux.project_layer = Some(ui.layer_id());
        self.alpha.project_folder_targets.clear();
        let folders = match project_folders(doc) {
            Ok(folders) => folders,
            Err(error) => {
                ui.colored_label(Color32::LIGHT_RED, error);
                ProjectFolders::default()
            }
        };
        if !self.alpha.project_folder_filter.is_empty()
            && self.alpha.project_folder_filter != ROOT_FOLDER
            && !folders
                .folders
                .iter()
                .any(|f| f.id == self.alpha.project_folder_filter)
        {
            self.alpha.project_folder_filter.clear();
        }
        ui.horizontal(|ui| {
            ui.add_sized(
                [ui.available_width().clamp(180., 340.) - 2., 20.],
                egui::TextEdit::singleline(&mut self.alpha.project_search)
                    .hint_text("Search project"),
            );
        });
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("project_filter")
                .selected_text(if self.alpha.project_filter.is_empty() {
                    "All items"
                } else {
                    &self.alpha.project_filter
                })
                .width(92.)
                .show_ui(ui, |ui| {
                    for filter in [
                        "All items",
                        "Compositions",
                        "Footage",
                        "Images",
                        "Video",
                        "Audio",
                        "Vectors",
                        "3D",
                        "Solids",
                    ] {
                        let value = if filter == "All items" { "" } else { filter };
                        ui.selectable_value(&mut self.alpha.project_filter, value.into(), filter);
                    }
                });
            ui.small(format!(
                "{} items",
                doc.compositions.len() + doc.assets.len()
            ));
        });
        ui.separator();

        let mut rows = Vec::with_capacity(doc.compositions.len() + doc.assets.len());
        for c in &doc.compositions {
            rows.push(ProjectRow {
                depth: 0,
                id: c.id.clone(),
                name: c.name.clone(),
                kind: "composition".into(),
                size: [c.width as f64, c.height as f64],
                duration: Some(c.duration.seconds()),
                uses: doc
                    .compositions
                    .iter()
                    .flat_map(|other| &other.layers)
                    .filter(|layer| layer.source.as_deref() == Some(&c.id))
                    .count(),
                path: None,
                composition: true,
            });
        }
        for item in doc
            .assets
            .iter()
            .filter(|a| a.kind != "text" && aetherflow_headless::text::source(doc, &a.id).is_none())
        {
            rows.push(ProjectRow {
                depth: 0,
                id: item.id.clone(),
                name: item.name.clone(),
                kind: if item.shape.is_some() {
                    "shape".into()
                } else {
                    item.kind.clone()
                },
                size: item.size,
                duration: item.duration,
                uses: doc
                    .compositions
                    .iter()
                    .flat_map(|c| &c.layers)
                    .filter(|layer| layer.source.as_deref() == Some(&item.id))
                    .count(),
                path: item.path.clone(),
                composition: false,
            });
        }
        let search = self.alpha.project_search.trim().to_lowercase();
        rows.retain(|row| {
            let matches_search = search.is_empty()
                || row.name.to_lowercase().contains(&search)
                || row.kind.to_lowercase().contains(&search)
                || row.id.to_lowercase().contains(&search);
            let matches_filter = match self.alpha.project_filter.as_str() {
                "Compositions" => row.composition,
                "Footage" => !row.composition && row.kind != "solid",
                "Images" => row.kind == "image",
                "Video" => row.kind == "video",
                "Audio" => row.kind == "audio",
                "Vectors" => row.kind == "vector",
                "3D" => row.kind == "mesh",
                "Solids" => row.kind == "solid",
                _ => true,
            };
            matches_search && matches_filter
        });
        rows.sort_by(|a, b| match self.alpha.project_sort {
            alpha::ProjectSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            alpha::ProjectSort::Kind => a.type_name().cmp(b.type_name()).then(a.name.cmp(&b.name)),
            alpha::ProjectSort::Size => (a.size[0] * a.size[1])
                .total_cmp(&(b.size[0] * b.size[1]))
                .then(a.name.cmp(&b.name)),
            alpha::ProjectSort::Duration => a
                .duration
                .unwrap_or(0.)
                .total_cmp(&b.duration.unwrap_or(0.))
                .then(a.name.cmp(&b.name)),
        });
        if self.alpha.project_sort_reverse {
            rows.reverse();
        }

        let rows = project_tree(&folders, &rows, &self.ux.closed_folders, !search.is_empty());
        self.ux.project_visible = rows
            .iter()
            .filter(|row| row.id != ROOT_FOLDER)
            .map(|row| row.id.clone())
            .collect();
        // One shared column geometry keeps headings and rows aligned at every panel width.
        let width = ui.available_width();
        let details = width >= 280.;
        let type_x = width - if details { 145. } else { 45. };
        let columns = if details {
            vec![
                (alpha::ProjectSort::Name, "Name", 20.),
                (alpha::ProjectSort::Kind, "Type", type_x),
                (alpha::ProjectSort::Size, "Size", type_x + 42.),
                (alpha::ProjectSort::Duration, "Duration", type_x + 100.),
            ]
        } else {
            vec![
                (alpha::ProjectSort::Name, "Name", 20.),
                (alpha::ProjectSort::Kind, "Type", type_x),
            ]
        };
        let (header, _) = ui.allocate_exact_size(Vec2::new(width, 20.), egui::Sense::hover());
        for (i, (sort, label, x)) in columns.iter().enumerate() {
            let right = columns.get(i + 1).map_or(width, |c| c.2);
            let rect = Rect::from_min_max(
                header.min + egui::vec2(*x, 0.),
                header.min + egui::vec2(right, 20.),
            );
            let response = ui.interact(
                rect,
                ui.id().with(("project-sort", i)),
                egui::Sense::click(),
            );
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                format!(
                    "{}{}",
                    label,
                    if *sort == self.alpha.project_sort {
                        if self.alpha.project_sort_reverse {
                            " ↓"
                        } else {
                            " ↑"
                        }
                    } else {
                        ""
                    }
                ),
                egui::FontId::proportional(10.),
                Color32::from_gray(155),
            );
            if response.clicked() {
                if *sort == self.alpha.project_sort {
                    self.alpha.project_sort_reverse = !self.alpha.project_sort_reverse;
                } else {
                    self.alpha.project_sort = *sort;
                    self.alpha.project_sort_reverse = false;
                }
            }
        }
        egui::ScrollArea::vertical()
            .max_height((ui.available_height() - 64.).max(60.))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let mut item_responses = Vec::new();
                for (index, row) in rows.iter().enumerate() {
                    let folder = row.kind == "folder";
                    let (rect, response) = ui
                        .allocate_exact_size(Vec2::new(width, 24.), egui::Sense::click_and_drag());
                    let selected = self.ux.project_selected.contains(&row.id)
                        || self.project_selection == row.id;
                    let fill = if selected {
                        Color32::from_rgb(58, 50, 82)
                    } else if response.hovered() {
                        Color32::from_rgb(39, 41, 49)
                    } else if index % 2 == 0 {
                        Color32::from_rgb(28, 30, 37)
                    } else {
                        Color32::from_rgb(24, 26, 32)
                    };
                    ui.painter()
                        .rect_filled(rect.shrink2(egui::vec2(0., 0.5)), 2., fill);
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom(),
                        egui::Stroke::new(0.5, Color32::from_gray(47)),
                    );
                    let indent = (row.depth as f32 * 12.).min((type_x - 65.).max(0.));
                    let expanded = !self.ux.closed_folders.contains(&row.id);
                    if folder {
                        let disclosure = Rect::from_min_size(
                            rect.min + egui::vec2(indent, 2.),
                            egui::vec2(18., 20.),
                        );
                        let toggle = ui.interact(
                            disclosure,
                            ui.id().with(("folder-disclosure", &row.id)),
                            egui::Sense::click(),
                        );
                        icons::paint(
                            ui,
                            disclosure.shrink(3.),
                            if expanded {
                                icons::Icon::Expand
                            } else {
                                icons::Icon::Collapse
                            },
                            Color32::from_gray(180),
                        );
                        if toggle.clicked() {
                            self.expand_project_selection(&row.id, !expanded);
                        }
                        self.alpha.project_folder_targets.push((
                            row.id.clone(),
                            rect.intersect(ui.clip_rect()),
                            ui.layer_id(),
                        ));
                        if self
                            .project_drag
                            .as_ref()
                            .is_some_and(|d| rect.contains(d.position))
                        {
                            ui.painter().rect_stroke(
                                rect,
                                2.,
                                egui::Stroke::new(1., Color32::LIGHT_BLUE),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if response.clicked() && !toggle.clicked() {
                            self.alpha.project_folder_filter = row.id.clone();
                            if row.id != ROOT_FOLDER {
                                self.select_project_items(&row.id, ui.ctx().input(|i| i.modifiers));
                            }
                        }
                        if response.double_clicked() {
                            self.expand_project_selection(&row.id, !expanded);
                        }
                    }
                    let icon = if folder {
                        icons::Icon::Folder
                    } else if aetherflow_headless::text::source(doc, &row.id).is_some() {
                        icons::Icon::Text
                    } else if row.composition {
                        icons::Icon::Composition
                    } else {
                        match row.kind.as_str() {
                            "text" => icons::Icon::Text,
                            "audio" => icons::Icon::Audio,
                            "video" => icons::Icon::Video,
                            "image" => icons::Icon::Image,
                            "vector" => icons::Icon::Vector,
                            "mesh" => icons::Icon::Orbit,
                            "shape" => icons::Icon::Ellipse,
                            _ => icons::Icon::Solid,
                        }
                    };
                    icons::paint(
                        ui,
                        Rect::from_center_size(
                            rect.min + egui::vec2(28. + indent, 12.),
                            Vec2::splat(18.),
                        ),
                        icon,
                        Color32::from_rgb(174, 146, 229),
                    );
                    let text_rect = Rect::from_min_max(
                        rect.min + egui::vec2(40. + indent, 0.),
                        rect.min + egui::vec2(type_x - 5., 22.),
                    );
                    let editing = self
                        .ux
                        .project_rename
                        .as_ref()
                        .is_some_and(|(id, _, _)| id == &row.id);
                    if editing {
                        let (id, mut name, focus) = self.ux.project_rename.take().unwrap();
                        let edit = ui.put(
                            text_rect.shrink2(egui::vec2(0., 2.)),
                            egui::TextEdit::singleline(&mut name).font(egui::TextStyle::Small),
                        );
                        if focus {
                            edit.request_focus();
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            // Cancel without changing the document.
                        } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            self.rename_project_item(&id, &name);
                        } else {
                            self.ux.project_rename = Some((id, name, false));
                        }
                    } else {
                        ui.painter()
                            .with_clip_rect(text_rect.intersect(ui.clip_rect()))
                            .text(
                                text_rect.left_center(),
                                egui::Align2::LEFT_CENTER,
                                &row.name,
                                egui::FontId::proportional(11.),
                                Color32::from_gray(218),
                            );
                    }
                    ui.painter().text(
                        rect.min + egui::vec2(type_x, 11.),
                        egui::Align2::LEFT_CENTER,
                        row.type_badge(),
                        egui::FontId::proportional(9.),
                        Color32::from_gray(155),
                    );
                    if details && !folder {
                        ui.painter().text(
                            rect.min + egui::vec2(type_x + 42., 11.),
                            egui::Align2::LEFT_CENTER,
                            format!("{}×{}", row.size[0], row.size[1]),
                            egui::FontId::proportional(9.),
                            Color32::from_gray(155),
                        );
                        ui.painter().text(
                            rect.min + egui::vec2(type_x + 100., 11.),
                            egui::Align2::LEFT_CENTER,
                            row.duration
                                .map_or_else(|| "—".into(), |s| format!("{s:.1}s")),
                            egui::FontId::proportional(9.),
                            Color32::from_gray(155),
                        );
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            format!("Project item: {}", row.name),
                        )
                    });
                    item_responses.push((response.clone(), row.id.clone(), row.path.clone()));
                    if response.clicked() && !folder {
                        self.select_project_items(&row.id, ui.ctx().input(|i| i.modifiers));
                    }
                    let plain_click = response.clicked()
                        && !ui.input(|i| i.modifiers.command || i.modifiers.shift);
                    if plain_click
                        && !editing
                        && row.id != ROOT_FOLDER
                        && response
                            .interact_pointer_pos()
                            .is_some_and(|p| text_rect.contains(p))
                    {
                        self.ux.project_rename = Some((row.id.clone(), row.name.clone(), true));
                    }
                    let icon_clicked = plain_click
                        && response.interact_pointer_pos().is_some_and(|p| {
                            p.x >= rect.left() + 19. + indent && p.x <= rect.left() + 37. + indent
                        });
                    if (icon_clicked || response.double_clicked()) && !folder {
                        self.ux.project_rename = None;
                        self.project_selection = row.id.clone();
                        if row.composition {
                            self.activate_comp(&row.id);
                            self.alpha.item_view = false;
                        } else {
                            self.open_source_view();
                        }
                    }
                    response.on_hover_text(format!(
                        "{}\n{} · {} × {} · {} instances",
                        row.name,
                        row.type_name(),
                        row.size[0],
                        row.size[1],
                        row.uses
                    ));
                }
                for (response, id, path) in item_responses {
                    self.project_item_response(ui, &response, &id, path.as_deref());
                }
                if rows.len() == 1 {
                    ui.small("No items in this view");
                }
            });
        ui.separator();
        self.project_footer(ui);
        let selected = doc.assets.iter().find(|a| a.id == self.project_selection);
        let comp = doc
            .compositions
            .iter()
            .find(|c| c.id == self.project_selection);
        if let Some(item) = selected {
            ui.small(format!(
                "{} × {} · {}",
                item.size[0], item.size[1], item.kind
            ));
        } else if let Some(comp) = comp {
            ui.small(format!(
                "{} × {} · {:.2} fps",
                comp.width,
                comp.height,
                comp.fps.seconds()
            ));
        }
    }

    pub(super) fn object_controls(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.snapshot().document;
        let Some(layer) = self.layer() else {
            return;
        };
        if is_audio(&doc, &layer) {
            return;
        }
        if let Some(camera) = &layer.camera {
            ui.strong("Camera · perspective");
            let mut zoom = camera.zoom;
            icons::property_row(ui, "Zoom", |ui| {
                if ui
                    .add(icons::Number::new(&mut zoom).range(1.0..=100000.).speed(1.))
                    .changed()
                {
                    let mut next = self.session.snapshot().document;
                    next.composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == layer.id)
                        .unwrap()
                        .camera
                        .as_mut()
                        .unwrap()
                        .zoom = zoom;
                    self.replace_project(next);
                }
            });
        } else {
            let mut scene = layer.scene_3d;
            if ui.checkbox(&mut scene, "3D Layer").changed() {
                self.set_layers_3d(scene);
            }
        }
        if !layer.scene_3d && layer.object_transform.is_none() {
            return;
        }
        if !layer.scene_3d
            && !layer
                .source
                .as_ref()
                .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh"))
        {
            return;
        }
        if layer.camera.is_none() {
            ui.small("3D position offsets · X / Y / Z rotation and scale");
        }
        for (i, property) in aetherflow_headless::document::OBJECT_PROPERTIES
            .into_iter()
            .enumerate()
        {
            if i % 3 == 0 {
                ui.strong(["Position", "Rotation", "Scale"][i / 3]);
            }
            icons::property_row(ui, ["X", "Y", "Z"][i % 3], |ui| {
                let mut v = evaluate::value(&layer, property, self.time())
                    .unwrap()
                    .as_f64()
                    .unwrap();
                let range = if i >= 6 { 0.000001..=1000. } else { -1e6..=1e6 };
                if ui
                    .add_sized(
                        [52., 18.],
                        icons::Number::new(&mut v)
                            .range(range)
                            .speed(if (3..6).contains(&i) { 0.5 } else { 0.02 }),
                    )
                    .changed()
                    && self.flush_fields()
                {
                    let command = editor::property(
                        &layer,
                        property,
                        serde_json::json!(v),
                        self.time(),
                        false,
                    );
                    self.apply(vec![command]);
                }
                self.key_controls(ui, &layer, property);
            });
        }
        ui.small("XYZ geometry · animated at the composition playhead");
    }

    pub(super) fn transform_controls(&mut self, ui: &mut egui::Ui) {
        icons::property_row(ui, "Rotation", |ui| {
            if ui
                .add_sized(
                    [52., 18.],
                    icons::Number::new(&mut self.rotation)
                        .suffix("°")
                        .speed(0.5),
                )
                .changed()
            {
                self.playing = false;
            }
        });
        icons::property_row(ui, "Scale", |ui| {
            for (axis, v) in ["X ", "Y "].into_iter().zip(&mut self.scale) {
                if ui
                    .add_sized(
                        [52., 18.],
                        icons::Number::new(v)
                            .prefix(axis)
                            .speed(0.01)
                            .range(0.000001..=1000.),
                    )
                    .changed()
                {
                    self.playing = false;
                }
            }
        });
        icons::property_row(ui, "Anchor", |ui| {
            for (axis, v) in ["X ", "Y "].into_iter().zip(&mut self.anchor) {
                if ui
                    .add_sized([52., 18.], icons::Number::new(v).prefix(axis).speed(1.))
                    .changed()
                {
                    self.playing = false;
                }
            }
        });
        if ui.button("Center anchor without moving").clicked() && self.flush_fields() {
            let doc = self.session.snapshot().document;
            let l = self.layer().unwrap();
            let (size, _) = evaluate::material(&doc, &l);
            let tr = evaluate::transform(&l, self.time()).unwrap();
            let (p, _) = evaluate::layer_values(&l, self.time()).unwrap();
            let anchor = [size[0] / 2., size[1] / 2.];
            let position = evaluate::world(anchor, p, &tr);
            self.apply(vec![
                editor::property(&l, "anchor", serde_json::json!(anchor), self.time(), false),
                editor::property(
                    &l,
                    "position",
                    serde_json::json!(position),
                    self.time(),
                    false,
                ),
            ]);
        }
        if let Some(source) = self.layer().and_then(|l| l.source) {
            ui.small(format!(
                "Source: {source} · edit dimensions/color in Project; scale this instance here."
            ));
        }
    }
    pub(super) fn effects_controls(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.layer() else {
            ui.label("Select a layer to edit effects.");
            return;
        };
        let mut effects = layer.effects.clone();
        let mut changed = false;
        let mut remove = None;
        let mut reorder = None;
        let count = effects.len();
        for (index, effect) in effects.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                let label = aetherflow_headless::effects::CATALOG
                    .iter()
                    .find(|e| e.0 == effect.kind)
                    .map_or(effect.kind.as_str(), |e| e.1);
                egui::CollapsingHeader::new(label)
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            changed |= ui.checkbox(&mut effect.enabled, "Enabled").changed();
                            if index > 0
                                && ui
                                    .small_button("↑")
                                    .on_hover_text("Move effect up")
                                    .clicked()
                            {
                                reorder = Some((index, index - 1));
                            }
                            if index + 1 < count
                                && ui
                                    .small_button("↓")
                                    .on_hover_text("Move effect down")
                                    .clicked()
                            {
                                reorder = Some((index, index + 1));
                            }
                            if ui
                                .small_button("×")
                                .on_hover_text("Remove effect")
                                .clicked()
                            {
                                remove = Some(index);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(match effect.kind.as_str() {
                                "blur" => "Radius",
                                "particles" => "Count",
                                "hue" => "Degrees",
                                _ => "Amount",
                            });
                            changed |= ui
                                .add(
                                    icons::Number::new(&mut effect.amount)
                                        .range(aetherflow_headless::effects::range(&effect.kind))
                                        .speed(0.1),
                                )
                                .changed();
                        });
                        for (id, label, default, min, max) in
                            aetherflow_headless::effects::parameters(&effect.kind)
                        {
                            let mut value = effect.params.get(id).copied().unwrap_or(default);
                            ui.horizontal(|ui| {
                                ui.label(label);
                                if ui
                                    .add(icons::Number::new(&mut value).range(min..=max).speed(0.1))
                                    .changed()
                                {
                                    effect.params.insert(id.into(), value);
                                    changed = true;
                                }
                            });
                        }
                    });
            });
        }
        if let Some(index) = remove {
            effects.remove(index);
            changed = true;
        }
        if let Some((a, b)) = reorder {
            effects.swap(a, b);
            changed = true;
        }
        if changed {
            let mut doc = self.session.snapshot().document;
            doc.composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == layer.id)
                .unwrap()
                .effects = effects;
            editor::feature(&mut doc, "color-effects.v1");
            editor::feature(&mut doc, "image-effects.v1");
            self.replace_project(doc);
        }
        ui.menu_button("Add effect", |ui| self.effects_system_menu(ui));
    }
    pub(super) fn hit_layer(&self, doc: &Document, l: &Layer, point: [f64; 2]) -> bool {
        if l.camera.is_some() {
            return false;
        }
        if l.source
            .as_ref()
            .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "audio"))
        {
            return false;
        }
        let q = parenting::point(
            parenting::inverse(parenting::world(doc, l, self.time()).unwrap()).unwrap(),
            point,
        );
        let (size, _) = evaluate::material(doc, l);
        q[0] >= 0. && q[1] >= 0. && q[0] < size[0] && q[1] < size[1] && render::coverage(l, q)
    }
    fn open_key(
        &mut self,
        l: &Layer,
        track: &aetherflow_headless::document::Track,
        key: &aetherflow_headless::document::Key,
    ) {
        if !self.flush_fields() {
            return;
        }
        let value = evaluate::value(l, &track.property, key.time).unwrap();
        let frame =
            key.time.seconds() * self.session.snapshot().document.composition().fps.seconds();
        let snap = self.session.snapshot();
        self.key_editor = Some(KeyDraft {
            layer: l.id.clone(),
            property: track.property.clone(),
            original_time: key.time,
            original_frame: frame,
            frame,
            position: serde_json::from_value(value.clone()).unwrap_or([0., 0.]),
            opacity: value.as_f64().unwrap_or(0.),
            session_id: snap.session_id,
            revision: snap.revision,
            error: String::new(),
        });
    }
    pub(super) fn key_controls(&mut self, ui: &mut egui::Ui, l: &Layer, property: &str) {
        let doc = self.session.snapshot().document;
        let fps = doc.composition().fps.seconds();
        let frames = editor::timeline_frames(&doc).unwrap();
        let track = l.tracks.iter().find(|t| t.property == property);
        let prev = track.and_then(|t| {
            t.keys
                .iter()
                .rev()
                .find(|k| k.time.compare(self.time()).is_lt())
        });
        let next = track.and_then(|t| t.keys.iter().find(|k| k.time.compare(self.time()).is_gt()));
        let here =
            track.is_some_and(|t| t.keys.iter().any(|k| k.time.compare(self.time()).is_eq()));
        ui.spacing_mut().item_spacing.x = 2.;
        for (i, key) in [prev, None, next].into_iter().enumerate() {
            let enabled = i == 1 || key.is_some();
            let label = match i {
                0 => format!("Previous {property} keyframe"),
                1 => format!(
                    "{} {property} keyframe",
                    if here { "Remove" } else { "Add" }
                ),
                _ => format!("Next {property} keyframe"),
            };
            let response = ui
                .add_enabled_ui(enabled, |ui| {
                    ui.add_sized([22., 22.], egui::Button::new("").frame(false))
                })
                .inner;
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &label)
            });
            let center = response.rect.center();
            let color = if enabled {
                layer_color(&doc, &l.id)
            } else {
                Color32::from_gray(75)
            };
            if i == 1 {
                if here {
                    ui.painter().circle_filled(center, 4., color);
                } else {
                    ui.painter()
                        .circle_stroke(center, 4., egui::Stroke::new(1.5, color));
                }
            } else {
                let direction = if i == 0 { -1. } else { 1. };
                ui.painter().add(egui::Shape::line(
                    vec![
                        center + egui::vec2(-direction * 2., -4.),
                        center + egui::vec2(direction * 2., 0.),
                        center + egui::vec2(-direction * 2., 4.),
                    ],
                    egui::Stroke::new(1.5, color),
                ));
            }
            if response.on_hover_text(label).clicked() && self.flush_fields() {
                if let Some(key) = key {
                    self.playing = false;
                    let target = key.time.seconds() * fps;
                    if target < 0.
                        || (target - target.round()).abs() > 1e-7
                        || target.round() >= frames as f64
                    {
                        if let Some(track) = track {
                            self.open_key(l, track, key);
                        }
                    } else {
                        self.frame = target.round() as i64;
                    }
                } else if i == 1 {
                    let fresh = self.session.snapshot().document;
                    if let Some(layer) = fresh.composition().layers.iter().find(|x| x.id == l.id) {
                        match editor::toggle_key(layer, property, self.time()) {
                            Ok(commands) => self.apply(commands),
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                }
            }
        }
    }
    pub(super) fn timeline_panel(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
    ) {
        self.timeline_navigation(ui, doc);
        let (view_start, view_span) = self.timeline_view(doc);
        let c = doc.composition();
        let frames = editor::timeline_frames(doc).unwrap();
        let events =
            if !self.dialog_open() && self.key_pointer_frame != Some(ctx.cumulative_frame_nr()) {
                self.key_pointer_frame = Some(ctx.cumulative_frame_nr());
                ctx.input(|i| i.events.clone())
            } else {
                vec![]
            };
        let timeline_top = ui.cursor().top();
        let mut zones: Vec<(String, Rect, Rect)> = vec![];
        let mut drag_clip = Rect::NOTHING;
        let mut ruler = Rect::NOTHING;
        let mut bars: Vec<(String, Rect, Rect, i64, i64)> = vec![];
        if self.dialog_open() {
            self.layer_drag = None;
            self.clip_drag = None;
            self.timeline_scrub = false;
        }
        egui::Frame::new().show(ui,|ui|{
            self.composition_tabs(ui);
            ui.horizontal(|ui|{
                if icons::button(ui, if self.playing {icons::Icon::Pause} else {icons::Icon::Play}, false, if self.playing {"Pause · Space"} else {"Play · Space"}).clicked(){self.playing= !self.playing;self.play_start=Instant::now();self.play_frame=self.frame;}
                self.time_field(ui,doc,frames);
                ui.checkbox(&mut self.ux.show_modes,"Modes / Parenting");
                ui.checkbox(&mut self.authoring.graph,"Graph Editor");
                ui.small(format!("{} cached",self.preview_cache.frames.len())).on_hover_text("Preview frames cache automatically · Edit → Purge All Caches");
            });
            self.timeline_divider(ui);
            self.timeline_range_strip(ui,doc,self.ux.prefs.timeline_width+6.);
            ui.add_space(4.);
            let label_width=self.ux.prefs.timeline_width;
            ui.horizontal(|ui|{fixed_timeline_column(ui,label_width+6.,22.,|ui|self.timeline_column_headers(ui));let(r,_)=ui.allocate_exact_size(egui::vec2((ui.available_width()-6.).max(40.),22.),egui::Sense::click_and_drag());ruler=r;ui.painter().rect_filled(r,2.,Color32::from_rgb(32,35,44));let ticks=if project_properties::timecode(doc){(r.width()/110.).floor().clamp(1.,8.)as i64}else{8};for tick in 0..=ticks{ui.painter().text(egui::pos2(r.left()+r.width()*tick as f32/ticks as f32,r.center().y),if tick==ticks{egui::Align2::RIGHT_CENTER}else{egui::Align2::LEFT_CENTER},project_properties::frame_label(doc,(view_start+view_span*tick as f64/ticks as f64).round() as i64),egui::FontId::monospace(11.),Color32::GRAY);}});
            egui::ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
                drag_clip=ui.clip_rect();
                if self.authoring.graph { ui.set_clip_rect(Rect::from_min_max(drag_clip.min,egui::pos2(ruler.left(),drag_clip.bottom()))); }
                if let Some(drag)=&self.layer_drag {
                    if drag.position.distance(drag.origin)>4. && ui.clip_rect().contains(drag.position) {
                        if drag.position.y < ui.clip_rect().top()+24. { ui.scroll_with_delta(egui::vec2(0.,5.)); ctx.request_repaint(); }
                        if drag.position.y > ui.clip_rect().bottom()-24. { ui.scroll_with_delta(egui::vec2(0.,-5.)); ctx.request_repaint(); }
                    }
                }
                for (index,id) in c.layer_order.iter().rev().enumerate(){let l=c.layers.iter().find(|l|&l.id==id).unwrap();ui.push_id(id,|ui|{
                    let color=layer_color(doc,id);
                    let selected=self.selected_ids().contains(id);
                    let card=egui::Frame::new().fill(if selected {Color32::from_rgb(37,39,50)} else {Color32::from_rgb(28,30,38)})
                        .stroke(egui::Stroke::new(1.,if selected {color.gamma_multiply(0.65)} else {Color32::from_rgb(45,48,59)}))
                        .corner_radius(3).inner_margin(egui::Margin::symmetric(6,2)).show(ui,|ui|{
                    let mut drag_rect=Rect::NOTHING;
                    let header=ui.horizontal(|ui|{
                        fixed_timeline_column(ui,label_width,22.,|ui|{
                        ui.set_min_width(label_width);ui.spacing_mut().item_spacing.x=0.;
                        let columns=self.ux.prefs.timeline_columns;
                        timeline_columns::cell(ui,columns[0],|ui|{
                        let expanded=self.expanded_layers.contains(id);
                        let response=ui.add_sized([18.,24.],egui::Button::new("").frame(false));
                        response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,if expanded {"Collapse layer"} else {"Expand layer"}));
                        let p=response.rect.center();
                        let triangle=if expanded {vec![p+egui::vec2(-4.,-2.),p+egui::vec2(4.,-2.),p+egui::vec2(0.,3.)]} else {vec![p+egui::vec2(-2.,-4.),p+egui::vec2(-2.,4.),p+egui::vec2(3.,0.)]};
                        ui.painter().add(egui::Shape::convex_polygon(triangle,Color32::from_gray(165),egui::Stroke::NONE));
                        if response.clicked(){self.expand_layer_selection(id,!expanded);}
                        let handle=ui.add_sized([14.,24.],egui::Button::new("").frame(false).sense(egui::Sense::click_and_drag()));
                        for x in [-2.,2.] {for y in [-4.,0.,4.] {ui.painter().circle_filled(handle.rect.center()+egui::vec2(x,y),1.,Color32::from_gray(110));}}
                        drag_rect=handle.rect;
                        handle.on_hover_text("Drag to reorder layer").on_hover_cursor(egui::CursorIcon::Grab);
                        let swatch=ui.menu_button(" ",|ui|{
                            ui.strong("Layer color");
                            for (n,(name,rgb)) in LABELS.iter().enumerate(){if ui.add(egui::Button::new(egui::RichText::new(*name).color(Color32::from_rgb(rgb[0],rgb[1],rgb[2]))).selected(editor::label_index(doc,id)==n)).clicked(){if let Ok(command)=editor::set_label(doc,id,n){self.apply(vec![command]);}ui.close();}}
                        }).response;
                        swatch.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,"Layer color label"));
                        ui.painter().rect_filled(swatch.rect.shrink(4.),2.,color);
                        let mut ordinal=index+1;
                        if ui.add(icons::Number::new(&mut ordinal).range(1..=c.layers.len()).prefix("#")).on_hover_text("Stack index · 1 is frontmost").changed(){if let Ok(cmd)=editor::move_to_index(doc,id,ordinal){self.apply(vec![cmd]);}}
                        if l.camera.is_none() && !is_audio(doc,l) && icons::button(ui,icons::Icon::Orbit,l.scene_3d,"Toggle 3D layer").clicked(){if !self.selected_ids().contains(id){self.select_layer(id);}self.set_layers_3d(!l.scene_3d);}
                        if icons::visibility(ui,l.visible).clicked(){self.apply(vec![Command::Visible{layer:id.clone(),value:!l.visible}]);}
                        if l.source.as_ref().and_then(|id|aetherflow_headless::text::source(doc,id)).is_some(){let(r,_)=ui.allocate_exact_size(egui::vec2(14.,18.),egui::Sense::hover());icons::paint(ui,r,icons::Icon::Text,Color32::from_gray(190));}
                        });
                        timeline_columns::cell(ui,columns[1],|ui|{
                        let name=ui.add_sized([ui.available_width().max(20.),22.],egui::Button::new("").left_text(&l.name).truncate().frame(false).sense(egui::Sense::click_and_drag()));
                        // The name and dedicated grip both start a layer drag; controls do not.
                        zones.push((id.clone(),name.rect,name.rect));
                        if name.clicked(){self.authoring.selected_keys.clear();self.select_with_modifiers(id,ctx.input(|i|i.modifiers));}
                        name.on_hover_text("Select or drag to reorder").on_hover_cursor(egui::CursorIcon::Grab);
                        });
                        if self.ux.show_modes{self.timeline_mode_cells(ui,l);}
                        });
                        let track=Rect::from_min_max(egui::pos2(ruler.left(),ui.cursor().top()),egui::pos2(ruler.right(),ui.cursor().top()+22.));let response=ui.allocate_rect(track,egui::Sense::click_and_drag());
                        ui.painter().rect_filled(track,3.,Color32::from_rgb(20,23,30));
                        let(a,b)=editor::clip_frames(doc,l);let first=a.round() as i64;let last=(b.round() as i64).max(first+1).min(frames);
                        let (shown_first,shown_last,_)=self.clip_drag.as_ref().filter(|d|d.id==*id).map_or((first,last,0),|d|clip_candidate(d,d.current,track.width()*frames as f32/view_span as f32,frames));
                        let clip=Rect::from_min_max(egui::pos2(track.left()+track.width()*(shown_first as f64-view_start) as f32/view_span as f32,track.top()+3.),egui::pos2(track.left()+track.width()*(shown_last as f64-view_start) as f32/view_span as f32,track.bottom()-3.));
                        let lane_painter=ui.painter().with_clip_rect(track.intersect(ui.clip_rect()));
                        lane_painter.rect_filled(clip,3.,color.gamma_multiply(if l.visible{0.65}else{0.25}));
                        for x in [clip.left()+3.,clip.right()-3.] {lane_painter.line_segment([egui::pos2(x,clip.top()+3.),egui::pos2(x,clip.bottom()-3.)],egui::Stroke::new(2.,color));}
                        if clip.width()>if project_properties::timecode(doc){205.}else{95.} {lane_painter.text(clip.center(),egui::Align2::CENTER_CENTER,format!("{}  –  {}",project_properties::frame_label(doc,shown_first),project_properties::frame_label(doc,shown_last)),egui::FontId::monospace(11.),Color32::WHITE);}
                        response.on_hover_text("Drag the bar to move this layer in time. Drag either edge to trim. Click to seek.");
                        bars.push((id.clone(),track,clip,first,last));
                    });
                    // Keep one zone per header, plus a separate name/grip hit rectangle.
                    let name_zone=zones.pop().unwrap();
                    zones.push((id.clone(),header.response.rect,drag_rect));
                    zones.push((id.clone(),header.response.rect,name_zone.2));
                    if self.expanded_layers.contains(id){
                        egui::CollapsingHeader::new(if is_audio(doc,l) {"Audio"} else {"Transform"})
                            .id_salt((self.session.snapshot().session_id,id,"transform-group"))
                            .open(if self.ux.property_filter.is_empty(){None}else{Some(true)})
                            .show_unindented(ui,|ui| {
                        for property in PROPERTIES.into_iter().chain(aetherflow_headless::document::OBJECT_PROPERTIES.into_iter().filter(|_|l.object_transform.is_some())) {if !self.ux.property_filter.is_empty() && (if self.ux.property_filter=="animated" {!l.tracks.iter().any(|t|t.property==property)} else {self.ux.property_filter!=property}) {continue;}
                        if is_audio(doc,l) && property!="opacity" {continue;} let value=evaluate::value(l,property,self.time()).unwrap();ui.push_id(property,|ui|{ui.horizontal(|ui|{
                            fixed_timeline_column(ui,label_width,24.,|ui|{ui.set_min_width(label_width);ui.add_space(28.);let title=match property {"position"=>"Position","anchor"=>"Anchor","scale"=>"Scale","rotation"=>"Rotation","opacity"=>if is_audio(doc,l){"Volume"}else{"Opacity"},"objectPositionX"=>"3D Pos X","objectPositionY"=>"3D Pos Y","objectPositionZ"=>"3D Pos Z","objectRotationX"=>"3D Rot X","objectRotationY"=>"3D Rot Y","objectRotationZ"=>"3D Rot Z","objectScaleX"=>"3D Scale X","objectScaleY"=>"3D Scale Y","objectScaleZ"=>"3D Scale Z",other=>other};if ui.add_sized([65.,20.],egui::Button::new(title).frame(false)).on_hover_text("Select all keyframes for this property").clicked(){self.select_property_keys(id,property,ctx.input(|i|i.modifiers.shift||i.modifiers.command));}
                                let mut value=value.clone();let mut changed=false;
                                if let Some(x)=value.as_f64(){let mut x=x;let range=if property=="opacity"{0.0..=1.0}else if property.starts_with("objectScale"){0.000001..=1000.}else{-1e6..=1e6};changed=ui.add(icons::Number::new(&mut x).range(range).suffix(if property=="rotation"{"°"}else{""}).speed(if property=="opacity"{0.01}else{1.})).changed();value=serde_json::json!(x);}
                                else{let mut p:[f64;2]=serde_json::from_value(value.clone()).unwrap();for (axis,x) in ["X ","Y "].into_iter().zip(&mut p){changed|=ui.add(icons::Number::new(x).prefix(axis).range(if property=="scale"{0.000001..=1000.}else{-1e9..=1e9}).speed(if property=="scale"{0.01}else{1.})).changed();}value=serde_json::json!(p);}
                                if changed{self.apply(vec![editor::property(l,property,value.clone(),self.time(),false)]);}
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.allocate_ui_with_layout(egui::vec2(70.,22.),egui::Layout::left_to_right(egui::Align::Center),|ui|self.key_controls(ui,l,property));});
                            });
                            let r=Rect::from_min_max(egui::pos2(ruler.left(),ui.cursor().top()),egui::pos2(ruler.right(),ui.cursor().top()+22.));let response=ui.allocate_rect(r,egui::Sense::click());ui.painter().rect_filled(r,1.,Color32::from_rgb(23,25,32));
                            for tick in 0..=8{let x=r.left()+r.width()*tick as f32/8.;ui.painter().line_segment([egui::pos2(x,r.top()),egui::pos2(x,r.bottom())],egui::Stroke::new(1.,Color32::from_gray(40)));}
                            let x=r.left()+r.width()*(self.frame as f64-view_start) as f32/view_span as f32;ui.painter().with_clip_rect(r.intersect(ui.clip_rect())).line_segment([egui::pos2(x,r.top()),egui::pos2(x,r.bottom())],egui::Stroke::new(1.5,Color32::from_rgb(237,162,105)));
                            if response.clicked(){if let Some(p)=response.interact_pointer_pos(){self.frame=(view_start as f32+((p.x-r.left())/r.width())*view_span as f32).round().clamp(0.,(frames-1)as f32)as i64;self.playing=false;}}
                            if let Some(track)=l.tracks.iter().find(|t|t.property==property){for key in &track.keys{let original=key.time.seconds()*c.fps.seconds();if original<0. || original>frames as f64 {continue;}let shown=self.key_drag.as_ref().filter(|_|self.selected_key(id,property,key.time)).map_or(original,|d|original+d.frame as f64-d.original);if (shown<view_start || shown>view_start+view_span) && self.key_drag.is_none() {continue;}let center=egui::pos2((r.left()+r.width()*(shown-view_start) as f32/view_span as f32).clamp(r.left()+7.,r.right()-7.),r.center().y);let kr=Rect::from_center_size(center,Vec2::splat(14.));let response=ui.put(kr,egui::Button::new("").sense(egui::Sense::click_and_drag()));response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,format!("{property} key {original}")));ui.painter().add(egui::Shape::convex_polygon(vec![center+egui::vec2(0.,-5.),center+egui::vec2(5.,0.),center+egui::vec2(0.,5.),center+egui::vec2(-5.,0.)],if self.selected_key(id,property,key.time){Color32::WHITE}else{color},egui::Stroke::NONE));
                                if response.double_clicked(){self.open_key(l,track,key);}
                                if response.clicked(){self.frame=(original.round()as i64).clamp(0,frames-1);self.playing=false;}
                                for event in &events {match event {
                                    egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:true,..} if kr.contains(*pos)&&ui.clip_rect().contains(*pos)&&ctx.layer_id_at(*pos)==Some(ui.layer_id())=>{self.select_key(id,property,key.time,ctx.input(|i|i.modifiers));self.playing=false;self.key_drag=Some(KeyDrag{layer:id.clone(),track:track.clone(),key_time:key.time,original,origin_x:pos.x,frame:original.round()as i64});},
                                    egui::Event::PointerMoved(pos)=>{if let Some(d)=self.key_drag.as_mut().filter(|d|d.layer==*id&&d.track.property==property&&d.key_time==key.time){d.frame=(d.original+(pos.x-d.origin_x)as f64/r.width()as f64*view_span).round().clamp(0.,(frames-1)as f64)as i64;}},
                                    egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:false,..} if self.key_drag.as_ref().is_some_and(|d|d.layer==*id&&d.track.property==property&&d.key_time==key.time)=>{
                                        let drag=self.key_drag.take().unwrap();let next=(drag.original+(pos.x-drag.origin_x)as f64/r.width()as f64*view_span).round().clamp(0.,(frames-1)as f64)as i64;
                                        if next!=drag.original.round()as i64 {self.shift_selected_keys(next-drag.original.round()as i64,None);}

                                    },_=>()
                                }}
                            }}
                        });});}
                        });
                        if !is_audio(doc,l) {egui::CollapsingHeader::new(format!("Effects ({})",l.effects.len())).id_salt((id,"effects")).show_unindented(ui,|ui|{for effect in &l.effects{ui.label(format!("{} · {}",effect.kind,if effect.enabled{"On"}else{"Off"}));}
if ui.button("Edit effects").clicked(){self.select_layer(id);self.ux.effects_open=true;}});}
                    }
                    });
                    let r=card.response.rect;
                    ui.painter().rect_filled(Rect::from_min_max(r.min+egui::vec2(1.,5.),egui::pos2(r.left()+3.,r.bottom()-5.)),1.,color);
                    ui.add_space(0.);
                });}
                if let Some(drag)=&self.layer_drag {
                    if drag.position.distance(drag.origin)>4. {
                        let headers:Vec<_>=zones.chunks_exact(2).map(|z|z[0].1).collect();
                        if let Some(last)=headers.last(){let y=headers.iter().find(|r|drag.position.y<r.center().y).map_or(last.bottom()+4.,|r|r.top()-4.);ui.painter().line_segment([egui::pos2(ui.clip_rect().left(),y),egui::pos2(ui.clip_rect().right(),y)],egui::Stroke::new(2.,Color32::from_rgb(170,150,235)));}
                    }
                }
            });
        });
        if self.authoring.graph {
            let rect = Rect::from_min_max(
                egui::pos2(ruler.left(), ruler.bottom() + 4.),
                egui::pos2(ruler.right(), drag_clip.bottom()),
            );
            let mut graph = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("graph_canvas")
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            graph.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.graph_editor(&mut graph, doc);
        }
        let snap = self.session.snapshot();
        let timeline = Rect::from_min_max(ruler.min, egui::pos2(ruler.right(), drag_clip.bottom()));
        self.timeline_drop =
            Rect::from_min_max(egui::pos2(drag_clip.left(), timeline_top), timeline.max);
        self.ux.timeline_ruler = Some(ruler);
        self.ux.timeline_layer = Some(ui.layer_id());
        let seek = |x: f32| {
            (view_start as f32 + ((x - ruler.left()) / ruler.width()) * view_span as f32)
                .round()
                .clamp(0., (frames - 1) as f32) as i64
        };
        for event in &events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if timeline.contains(*pos)
                    && (!self.authoring.graph || ruler.contains(*pos))
                    && ctx.layer_id_at(*pos) == Some(ui.layer_id())
                    && self.key_drag.is_none()
                    && self.flush_fields() =>
                {
                    self.playing = false;
                    if let Some((id, track, clip, first, last)) =
                        bars.iter().find(|(_, _, clip, _, _)| {
                            !self.authoring.graph && clip.expand(2.).contains(*pos)
                        })
                    {
                        let mode = if (pos.x - clip.left()).abs() < 6. {
                            -1
                        } else if (pos.x - clip.right()).abs() < 6. {
                            1
                        } else {
                            0
                        };
                        self.clip_drag = Some(ClipDrag {
                            id: id.clone(),
                            origin: pos.x,
                            current: pos.x,
                            first: *first,
                            last: *last,
                            mode,
                            session: self.session.snapshot().session_id,
                            revision: self.session.revision(),
                            composition: c.id.clone(),
                        });
                        let _ = track;
                    } else {
                        self.timeline_scrub = true;
                        self.frame = seek(pos.x);
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if self.timeline_scrub {
                        self.frame = seek(pos.x);
                    }
                    if let Some(d) = &mut self.clip_drag {
                        d.current = pos.x;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if self.timeline_scrub {
                        self.frame = seek(pos.x);
                        self.timeline_scrub = false;
                    }
                    if let Some(d) = self.clip_drag.take() {
                        if d.session == self.session.snapshot().session_id
                            && d.revision == self.session.revision()
                            && d.composition == c.id
                        {
                            if (pos.x - d.origin).abs() > 3. {
                                let (a, b, delta) = clip_candidate(
                                    &d,
                                    pos.x,
                                    ruler.width() * frames as f32 / view_span as f32,
                                    frames,
                                );
                                match editor::set_clip(
                                    &self.session.snapshot().document,
                                    &d.id,
                                    a,
                                    b,
                                    delta,
                                ) {
                                    Ok(command) => self.apply(vec![command]),
                                    Err(e) => self.status = e.to_string(),
                                }
                            } else {
                                self.frame = seek(pos.x);
                            }
                        }
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    self.timeline_scrub = false;
                    self.clip_drag = None;
                    self.project_drag = None;
                }
                _ => (),
            }
        }
        let playhead = ruler.left()
            + ruler.width() * (self.frame as f64 - view_start) as f32 / view_span as f32;
        let painter = ui.painter().with_clip_rect(timeline);
        painter.line_segment(
            [
                egui::pos2(playhead, ruler.top()),
                egui::pos2(playhead, drag_clip.bottom()),
            ],
            egui::Stroke::new(1.5, Color32::from_rgb(245, 180, 113)),
        );
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(playhead - 5., ruler.top()),
                egui::pos2(playhead + 5., ruler.top()),
                egui::pos2(playhead, ruler.bottom()),
            ],
            Color32::from_rgb(245, 180, 113),
            egui::Stroke::NONE,
        ));
        if self.timeline_scrub || self.clip_drag.is_some() {
            ctx.request_repaint();
        }
        for event in events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if drag_clip.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) => {
                    if let Some((id, _, _)) = zones.iter().find(|(_, _, hit)| hit.contains(pos)) {
                        self.layer_drag = Some(LayerDrag {
                            id: id.clone(),
                            origin: pos,
                            position: pos,
                            revision: snap.revision,
                            session: snap.session_id,
                            composition: c.id.clone(),
                        });
                        self.playing = false;
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(d) = &mut self.layer_drag {
                        d.position = pos;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some(d) = self.layer_drag.take() {
                        if pos.distance(d.origin) > 4.
                            && drag_clip.contains(pos)
                            && d.session == snap.session_id
                            && d.revision == snap.revision
                            && d.composition == c.id
                        {
                            let headers: Vec<_> = zones.chunks_exact(2).map(|z| z[0].1).collect();
                            let gap = headers
                                .iter()
                                .position(|r| pos.y < r.center().y)
                                .unwrap_or(headers.len());
                            self.drop_selected_layers(doc, &d.id, gap);
                        }
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => self.layer_drag = None,
                _ => (),
            }
        }
    }
    pub(super) fn sync_audio(&mut self) {
        let snap = self.session.snapshot();
        let frames = editor::timeline_frames(&snap.document).unwrap();
        let cycle = (self.play_frame
            + (self.play_start.elapsed().as_secs_f64() * snap.document.composition().fps.seconds())
                as i64)
            / frames;
        let key = (snap.session_id, snap.revision, self.play_start, cycle);
        if !self.playing {
            self.audio = None;
            self.audio_key = None;
            return;
        }
        if self.audio_key == Some(key) {
            return;
        }
        self.audio = None;
        self.audio_key = Some(key);
        if !snap
            .document
            .assets
            .iter()
            .any(|a| a.kind == "audio" || a.kind == "video")
        {
            return;
        }
        let Some(helper) = movie::helper() else {
            return;
        };
        let path = std::env::temp_dir().join(format!(
            "aetherflow-audio-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        if let Ok(bytes) = snap.document.serialize() {
            if std::fs::write(&path, bytes).is_ok() {
                match std::process::Command::new(helper)
                    .arg("play")
                    .arg(&path)
                    .arg(self.time().seconds().to_string())
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    Ok(child) => self.audio = Some(AudioPlayback { child, file: path }),
                    Err(e) => {
                        let _ = std::fs::remove_file(path);
                        self.status = e.to_string();
                    }
                }
            }
        }
    }
}

fn fixed_timeline_column<R>(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    body(&mut child)
}

impl Studio {
    pub(super) fn set_layers_3d(&mut self, enabled: bool) {
        let doc = self.session.snapshot().document;
        let ids: Vec<_> = self
            .selected_ids()
            .into_iter()
            .filter(|id| {
                doc.composition()
                    .layers
                    .iter()
                    .any(|l| l.id == *id && !is_audio(&doc, l))
            })
            .collect();
        match aetherflow_headless::scene3d::toggle(&doc, &ids, enabled) {
            Ok(next) => self.replace_project(next),
            Err(e) => self.status = e.to_string(),
        }
    }
    pub(super) fn new_camera(&mut self) {
        match aetherflow_headless::scene3d::add_camera(&self.session.snapshot().document) {
            Ok((next, id)) => {
                self.replace_project(next);
                self.select_layer(&id);
                self.expanded_layers.insert(id);
            }
            Err(e) => self.status = e.to_string(),
        }
    }
}

#[cfg(test)]
mod drag_regressions {
    use super::*;
    fn setup() -> Studio {
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.session = aetherflow_headless::session::Session::new(
            aetherflow_headless::document::Document::parse(include_bytes!(
                "../../../examples/timeline-playground.json"
            ))
            .unwrap(),
        )
        .unwrap();
        s.selected = s.session.snapshot().document.composition().layers[0]
            .id
            .clone();
        s.sync_fields();
        s.timeline_drop = Rect::from_min_max(egui::pos2(200., 300.), egui::pos2(1000., 600.));
        s
    }
    #[test]
    fn renaming_project_items_preserves_ids_and_references_and_undoes() {
        let mut s = setup();
        let before = s.session.snapshot().document;
        let id = before.composition().id.clone();
        s.rename_project_item(&id, "Renamed comp");
        assert_eq!(
            s.session.snapshot().document.composition().name,
            "Renamed comp"
        );
        assert_eq!(s.session.snapshot().document.composition().id, id);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
        s.select_project_items(&id, egui::Modifiers::default());
        assert!(s.ux.inspector_project);
        let layer = before.composition().layers[0].id.clone();
        s.select_layer(&layer);
        assert!(!s.ux.inspector_project);
    }
    #[test]
    fn long_names_cannot_expand_the_timeline_label_column() {
        let ctx = egui::Context::default();
        let mut starts = Vec::new();
        let mut output=ctx.run_ui(Default::default(),|ui|{for name in ["Short","A very long imported video filename that must never shift the timeline ruler or neighbouring rows"]{ui.horizontal(|ui|{fixed_timeline_column(ui,340.,22.,|ui|{ui.add(egui::Button::new(name));});let(rect,_)=ui.allocate_exact_size(egui::vec2(200.,22.),egui::Sense::hover());starts.push(rect.left());});}});
        output.textures_delta.clear();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0], starts[1]);
    }
    #[test]
    fn composition_tabs_preserve_frames_close_without_deleting_and_reopen() {
        let mut s = setup();
        s.sync_comp_tabs();
        let first = s.session.snapshot().document.composition().id.clone();
        s.frame = 7;
        s.new_composition();
        let second = s.session.snapshot().document.composition().id.clone();
        assert_ne!(first, second);
        assert_eq!(s.ux.open_comps, vec![first.clone(), second.clone()]);
        s.frame = 3;
        s.activate_comp(&first);
        assert_eq!(s.frame, 7);
        s.activate_comp(&second);
        assert_eq!(s.frame, 3);
        let compositions = s.session.snapshot().document.compositions.clone();
        s.close_comp_tab(&second);
        assert_eq!(s.ux.open_comps, vec![first.clone()]);
        assert_eq!(s.frame, 7);
        assert_eq!(s.session.snapshot().document.compositions, compositions);
        s.activate_comp(&second);
        assert_eq!(s.frame, 3);
        s.activate_comp(&second);
        assert_eq!(s.ux.open_comps.len(), 2);
    }
    #[test]
    fn composition_tabs_reset_on_new_document_and_keep_last_tab() {
        let mut s = setup();
        s.sync_comp_tabs();
        let first = s.ux.open_comps[0].clone();
        s.close_comp_tab(&first);
        assert_eq!(s.ux.open_comps, vec![first]);
        s.new_composition();
        s.session = aetherflow_headless::session::Session::new(editor::blank()).unwrap();
        s.sync_comp_tabs();
        assert_eq!(
            s.ux.open_comps,
            vec![s.session.snapshot().document.composition().id.clone()]
        );
        assert!(s.ux.comp_frames.is_empty());
    }
    #[test]
    fn folder_disclosure_follows_selection_and_leaves_other_folders_alone() {
        let mut s = setup();
        s.create_project_folder(&s.session.snapshot().document, "One");
        let one = s.alpha.project_folder_filter.clone();
        s.alpha.project_folder_filter = ROOT_FOLDER.into();
        s.create_project_folder(&s.session.snapshot().document, "Two");
        let two = s.alpha.project_folder_filter.clone();
        s.ux.project_visible = vec![one.clone(), two.clone()];
        s.select_project_items(&one, Default::default());
        s.select_project_items(
            &two,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        s.expand_project_selection(&one, false);
        assert!(s.ux.closed_folders.contains(&one));
        assert!(s.ux.closed_folders.contains(&two));
        s.expand_project_selection(ROOT_FOLDER, false);
        s.expand_project_selection(&two, true);
        assert!(!s.ux.closed_folders.contains(&one));
        assert!(!s.ux.closed_folders.contains(&two));
        assert!(s.ux.closed_folders.contains(ROOT_FOLDER));
    }
    #[test]
    fn folder_reparenting_refuses_cycles_and_undoes_atomically() {
        let mut s = setup();
        s.create_project_folder(&s.session.snapshot().document, "Parent");
        let parent = s.alpha.project_folder_filter.clone();
        s.create_project_folder(&s.session.snapshot().document, "Child");
        let child = s.alpha.project_folder_filter.clone();
        let before = s.session.snapshot().document;
        s.assign_project_folder(&before, &parent, Some(&child));
        assert_eq!(
            s.session.snapshot().document.serialize().unwrap(),
            before.serialize().unwrap()
        );
        s.assign_project_folder(&before, &child, None);
        assert!(project_folders(&s.session.snapshot().document)
            .unwrap()
            .folders
            .iter()
            .find(|f| f.id == child)
            .unwrap()
            .parent
            .is_none());
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(
            s.session.snapshot().document.serialize().unwrap(),
            before.serialize().unwrap()
        );
    }
    fn input_frame(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) -> Rect {
        let mut rect = Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                let r = ui.add_sized([120., 30.], egui::Button::new("Orbit vector"));
                rect = r.rect;
                s.project_item_response(ui, &r, "orbit", None);
            },
        );
        output.textures_delta.clear();
        rect
    }
    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }
    #[test]
    fn escape_and_focus_loss_cancel_project_drag_without_editing() {
        for cancel in [
            egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            },
            egui::Event::WindowFocused(false),
        ] {
            let mut s = setup();
            let ctx = egui::Context::default();
            let rect = input_frame(&mut s, &ctx, vec![]);
            let before = s.session.snapshot().document;
            let target = egui::pos2(600., 400.);
            input_frame(
                &mut s,
                &ctx,
                vec![
                    button(rect.center(), true),
                    egui::Event::PointerMoved(target),
                ],
            );
            assert!(s.project_drag.is_some());
            input_frame(&mut s, &ctx, vec![cancel, button(target, false)]);
            assert!(s.project_drag.is_none());
            assert!(s.alpha.project_canvas_drop.is_none());
            assert_eq!(s.session.snapshot().document, before);
        }
    }
    #[test]
    fn complete_project_drag_in_one_input_frame_inserts_once_and_undoes() {
        let mut s = setup();
        let ctx = egui::Context::default();
        let rect = input_frame(&mut s, &ctx, vec![]);
        let origin = rect.center();
        let drop = egui::pos2(600., 400.);
        let before = s.session.snapshot().document;
        input_frame(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(origin),
                button(origin, true),
                egui::Event::PointerMoved(drop),
                button(drop, false),
            ],
        );
        let after = s.session.snapshot().document;
        assert_eq!(
            after.composition().layers.len(),
            before.composition().layers.len() + 1
        );
        let new = after
            .composition()
            .layers
            .iter()
            .find(|l| l.id == s.selected)
            .unwrap();
        assert_eq!(new.source.as_deref(), Some("orbit"));
        assert_eq!(new.timing.as_ref().unwrap().in_point.seconds(), 2.);
        assert!(s.project_drag.is_none());
        input_frame(&mut s, &ctx, vec![button(drop, true), button(drop, false)]);
        assert_eq!(s.session.snapshot().document, after);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn project_click_never_leaves_a_pending_drop() {
        let mut s = setup();
        let ctx = egui::Context::default();
        let rect = input_frame(&mut s, &ctx, vec![]);
        let p = rect.center();
        let before = s.session.snapshot().document;
        input_frame(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(p),
                button(p, true),
                button(p, false),
            ],
        );
        assert!(s.project_drag.is_none());
        let drop = egui::pos2(600., 400.);
        input_frame(&mut s, &ctx, vec![button(drop, true), button(drop, false)]);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn project_table_row_click_selects_without_starting_a_drop() {
        let mut s = setup();
        let ctx = egui::Context::default();
        let mut rect = Rect::NOTHING;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let scope = ui.scope(|ui| {
                ui.add_sized([180., 22.], egui::Label::new("Orbit vector"));
            });
            rect = scope.response.rect;
            let response = ui.interact(
                rect,
                egui::Id::new(("project-row", "orbit")),
                egui::Sense::click_and_drag(),
            );
            s.project_item_response(ui, &response, "orbit", None);
            if response.clicked() {
                s.project_selection = "orbit".into();
            }
        });
        output.textures_delta.clear();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(rect.center()),
                    button(rect.center(), true),
                    button(rect.center(), false),
                ],
                ..Default::default()
            },
            |ui| {
                let scope = ui.scope(|ui| {
                    ui.add_sized([180., 22.], egui::Label::new("Orbit vector"));
                });
                let response = ui.interact(
                    scope.response.rect,
                    egui::Id::new(("project-row", "orbit")),
                    egui::Sense::click_and_drag(),
                );
                s.project_item_response(ui, &response, "orbit", None);
                if response.clicked() {
                    s.project_selection = "orbit".into();
                }
            },
        );
        output.textures_delta.clear();
        assert_eq!(s.project_selection, "orbit");
        assert!(s.project_drag.is_none());
    }
    #[test]
    fn project_folder_membership_round_trips_with_document_extensions() {
        let mut document = editor::demo();
        let mut folders = ProjectFolders {
            version: 1,
            folders: vec![ProjectFolder {
                id: "folder-footage".into(),
                name: "Footage".into(),
                parent: None,
            }],
            memberships: std::collections::BTreeMap::from([(
                "solid-red".into(),
                "folder-footage".into(),
            )]),
        };
        store_project_folders(&mut document, &folders).unwrap();
        let reopened = Document::parse(&document.serialize().unwrap()).unwrap();
        folders = project_folders(&reopened).unwrap();
        assert_eq!(folders.version, 1);
        assert_eq!(folders.folders[0].name, "Footage");
        assert_eq!(folders.memberships["solid-red"], "folder-footage");
    }
    #[test]
    fn project_tree_and_multi_item_folder_moves_are_undoable() {
        let mut s = setup();
        let initial = s.session.snapshot().document;
        let ids: Vec<_> = initial
            .assets
            .iter()
            .take(2)
            .map(|a| a.id.clone())
            .collect();
        assert_eq!(ids.len(), 2);
        s.ux.project_visible = ids.clone();
        s.select_project_items(&ids[0], Default::default());
        s.select_project_items(
            &ids[1],
            egui::Modifiers {
                command: true,
                ..Default::default()
            },
        );
        assert_eq!(s.ux.project_selected.len(), 2);
        s.create_project_folder(&initial, "Footage");
        let parent = s.alpha.project_folder_filter.clone();
        s.create_project_folder(&s.session.snapshot().document, "Plates");
        let child = s.alpha.project_folder_filter.clone();
        let before_move = s.session.snapshot().document;
        s.assign_project_folder(&before_move, &ids[0], Some(&child));
        let moved = s.session.snapshot().document;
        let folders = project_folders(&moved).unwrap();
        for id in &ids {
            assert_eq!(folders.memberships[id], child);
        }
        assert_eq!(
            folders
                .folders
                .iter()
                .find(|f| f.id == child)
                .unwrap()
                .parent,
            Some(parent.clone())
        );
        let items: Vec<_> = initial
            .assets
            .iter()
            .take(2)
            .map(|a| ProjectRow {
                depth: 0,
                id: a.id.clone(),
                name: a.name.clone(),
                kind: a.kind.clone(),
                size: a.size,
                duration: a.duration,
                uses: 0,
                path: a.path.clone(),
                composition: false,
            })
            .collect();
        let open = project_tree(&folders, &items, &Default::default(), false);
        assert!(open
            .iter()
            .filter(|r| r.kind != "folder")
            .all(|r| r.depth == 3));
        let closed = project_tree(
            &folders,
            &items,
            &std::collections::BTreeSet::from([parent]),
            false,
        );
        assert_eq!(closed.len(), 2);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before_move);
        let count = before_move.composition().layers.len();
        s.insert_project_items(&ids[0], 0, Some([100., 100.]));
        assert_eq!(
            s.session.snapshot().document.composition().layers.len(),
            count + 2
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before_move);
    }
    #[test]
    fn canvas_drop_places_source_at_pointer_and_undoes_once() {
        let mut s = setup();
        s.frame = 24;
        let before = s.session.snapshot().document;
        s.drop_instance_on_canvas("orbit", [400., 250.]);
        let after = s.session.snapshot().document;
        let layer = after
            .composition()
            .layers
            .iter()
            .find(|l| l.id == s.selected)
            .unwrap();
        assert_eq!(layer.source.as_deref(), Some("orbit"));
        assert_eq!(layer.position, [272., 122.]);
        assert_eq!(
            layer.timing.as_ref().unwrap().in_point,
            Time::new(1, 1).unwrap()
        );
        assert_eq!(
            after.composition().layers.len(),
            before.composition().layers.len() + 1
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
        let comp = before.composition().id.clone();
        s.drop_instance_on_canvas(&comp, [400., 250.]);
        assert_eq!(
            s.session.snapshot().document,
            before,
            "self-composition drops must be refused"
        );
    }
    #[test]
    fn project_folder_drop_is_atomic_and_does_not_create_a_layer() {
        let mut s = setup();
        let before = s.session.snapshot().document;
        s.create_project_folder(&before, "Footage");
        let first = s.alpha.project_folder_filter.clone();
        s.create_project_folder(&s.session.snapshot().document, "Compositions");
        assert_ne!(
            first, s.alpha.project_folder_filter,
            "folder IDs must be unique even without new assets"
        );
        let baseline = s.session.snapshot().document;
        let ctx = egui::Context::default();
        let rect = input_frame(&mut s, &ctx, vec![]);
        let target = egui::pos2(150., 150.);
        s.alpha.project_folder_targets.push((
            first.clone(),
            Rect::from_center_size(target, Vec2::splat(30.)),
            ctx.layer_id_at(rect.center()).unwrap(),
        ));
        input_frame(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(rect.center()),
                button(rect.center(), true),
                egui::Event::PointerMoved(target),
                button(target, false),
            ],
        );
        let after = s.session.snapshot().document;
        assert_eq!(project_folders(&after).unwrap().memberships["orbit"], first);
        assert_eq!(after.compositions, baseline.compositions);
        assert!(s.project_drag.is_none());
        assert!(s.alpha.project_canvas_drop.is_none());
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, baseline);
    }
}
