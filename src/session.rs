use crate::{
    document::{Document, Time, Track},
    error, Result,
};
use std::sync::atomic::{AtomicU64, Ordering};
static SESSION_ID: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub session_id: u64,
    pub revision: u64,
    pub document: Document,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    Property {
        layer: String,
        property: String,
        value: serde_json::Value,
    },
    CompositionSettings {
        name: String,
        width: u32,
        height: u32,
        fps: Time,
        duration: Time,
    },
    LayerOrder {
        value: Vec<String>,
    },
    RemoveTrack {
        layer: String,
        property: String,
    },
    ReplaceDocument {
        document: Document,
    },
    AddSolid {
        value: Box<crate::document::Layer>,
    },
    RemoveLayer {
        layer: String,
    },
    Name {
        layer: String,
        value: String,
    },
    Color {
        layer: String,
        value: [f64; 4],
    },
    Size {
        layer: String,
        value: [f64; 2],
    },
    Visible {
        layer: String,
        value: bool,
    },
    Position {
        layer: String,
        value: [f64; 2],
    },
    Opacity {
        layer: String,
        value: f64,
    },
    Track {
        layer: String,
        value: Track,
    },
}
#[derive(Clone)]
struct Change {
    before: Document,
    after: Document,
}
/// The owner exposes cloned snapshots, never mutable references into its state.
pub struct Session {
    id: u64,
    revision: u64,
    document: Document,
    undo: Vec<Change>,
    redo: Vec<Change>,
    saved: Option<Document>,
}
impl Session {
    pub fn new(document: Document) -> Result<Self> {
        document.validate()?;
        Ok(Self {
            id: SESSION_ID.fetch_add(1, Ordering::Relaxed),
            revision: 0,
            document,
            undo: vec![],
            redo: vec![],
            saved: None,
        })
    }
    pub fn activate(&mut self, id: &str) -> Result<()> {
        if !self.document.compositions.iter().any(|c| c.id == id) {
            return Err(error("MISSING_OBJECT", id, "composition not found"));
        }
        if self.document.composition().id != id {
            self.document.active_composition = Some(id.into());
            self.revision = self.next_revision()?;
        }
        Ok(())
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            session_id: self.id,
            revision: self.revision,
            document: self.document.clone(),
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn dirty(&self) -> bool {
        self.saved.as_ref().is_none_or(|saved| {
            let mut saved = saved.clone();
            saved.active_composition = self.document.active_composition.clone();
            saved != self.document
        })
    }
    pub fn current(&self, s: &Snapshot) -> bool {
        self.id == s.session_id && self.revision == s.revision
    }
    pub fn saved(&mut self, s: &Snapshot) -> bool {
        if self.current(s) {
            self.saved = Some(s.document.clone());
            true
        } else {
            false
        }
    }
    fn expect(&self, revision: u64) -> Result<()> {
        if revision == self.revision {
            Ok(())
        } else {
            Err(error(
                "REVISION_CONFLICT",
                "expectedRevision",
                "query a fresh snapshot before editing",
            ))
        }
    }
    fn next_revision(&self) -> Result<u64> {
        self.revision.checked_add(1).ok_or_else(|| {
            error(
                "REVISION_OVERFLOW",
                "revision",
                "reopen document in a new session",
            )
        })
    }
    pub fn apply(&mut self, expected: u64, commands: &[Command]) -> Result<u64> {
        self.expect(expected)?;
        if commands.len() > 4096 {
            return Err(error(
                "LIMIT_EXCEEDED",
                "commands",
                "batch exceeds 4096 commands",
            ));
        }
        let mut next = self.document.clone();
        for command in commands {
            let property = match command {
                Command::Property { property, .. } => Some(property.as_str()),
                Command::Track { value, .. } => Some(value.property.as_str()),
                _ => None,
            };
            if property.is_some_and(|p| ["rotation", "anchor", "scale"].contains(&p))
                && !next
                    .required_features
                    .iter()
                    .any(|f| f == "transform-2d.v1")
            {
                next.required_features.push("transform-2d.v1".into());
            }
            if property.is_some_and(|p| crate::document::object_property(p).is_some()) {
                crate::editor::feature(&mut next, "object-transform-3d.v1");
                crate::editor::feature(&mut next, "animated-3d.v1");
            }
            match command {
                Command::CompositionSettings {
                    name,
                    width,
                    height,
                    fps,
                    duration,
                } => {
                    let c = next.composition_mut();
                    c.name = name.clone();
                    c.width = *width;
                    c.height = *height;
                    c.fps = fps.validated()?;
                    c.duration = duration.validated()?;
                    continue;
                }
                Command::LayerOrder { value } => {
                    next.composition_mut().layer_order = value.clone();
                    continue;
                }
                Command::ReplaceDocument { document } => {
                    document.validate()?;
                    next = document.clone();
                    continue;
                }
                Command::AddSolid { value } => {
                    next.composition_mut().layer_order.push(value.id.clone());
                    next.composition_mut().layers.push(value.as_ref().clone());
                    continue;
                }
                Command::RemoveLayer { layer } => {
                    if !next.composition().layers.iter().any(|l| &l.id == layer) {
                        return Err(error("MISSING_OBJECT", layer, "layer not found"));
                    }
                    next.composition_mut().layers.retain(|l| &l.id != layer);
                    next.composition_mut().layer_order.retain(|id| id != layer);
                    continue;
                }
                _ => {}
            }
            let target = match command {
                Command::Property { layer, .. }
                | Command::RemoveTrack { layer, .. }
                | Command::Name { layer, .. }
                | Command::Color { layer, .. }
                | Command::Size { layer, .. }
                | Command::Visible { layer, .. }
                | Command::Position { layer, .. }
                | Command::Opacity { layer, .. }
                | Command::Track { layer, .. } => layer,
                _ => unreachable!(),
            };
            let layer = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| &l.id == target)
                .ok_or_else(|| error("MISSING_OBJECT", target, "layer not found"))?;
            match command {
                Command::Property {
                    property, value, ..
                } => {
                    crate::document::property_value(property, value)?;
                    match property.as_str() {
                        "position" => layer.position = crate::document::position(value)?,
                        "opacity" => layer.opacity = crate::document::opacity(value)?,
                        "anchor" => layer.transform.anchor = crate::document::position(value)?,
                        "scale" => layer.transform.scale = crate::document::position(value)?,
                        "rotation" => layer.transform.rotation = value.as_f64().unwrap(),
                        _ => {
                            if let Some((group, axis)) = crate::document::object_property(property)
                            {
                                let tr =
                                    layer.object_transform.get_or_insert_with(Default::default);
                                let v = value.as_f64().unwrap();
                                match group {
                                    0 => tr.position[axis] = v,
                                    1 => tr.rotation[axis] = v,
                                    _ => tr.scale[axis] = v,
                                }
                            } else {
                                unreachable!()
                            }
                        }
                    }
                }
                Command::RemoveTrack { property, .. } => {
                    if !crate::document::PROPERTIES.contains(&property.as_str())
                        && crate::document::object_property(property).is_none()
                    {
                        return Err(error("UNSUPPORTED_PROPERTY", property, "unsupported track"));
                    }
                    layer.tracks.retain(|t| &t.property != property);
                }
                Command::Name { value, .. } => layer.name = value.clone(),
                Command::Color { value, .. } => layer.color_linear = *value,
                Command::Size { value, .. } => layer.size = *value,
                Command::Visible { value, .. } => layer.visible = *value,
                Command::Position { value, .. } => layer.position = *value,
                Command::Opacity { value, .. } => layer.opacity = *value,
                Command::Track { value, .. } => {
                    layer.tracks.retain(|t| t.property != value.property);
                    layer.tracks.push(value.clone());
                }
                _ => unreachable!(),
            }
        }
        next.validate()?;
        if next == self.document {
            return Ok(self.revision);
        }
        let revision = self.next_revision()?;
        let change = Change {
            before: self.document.clone(),
            after: next.clone(),
        };
        self.undo.push(change);
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.document = next;
        self.revision = revision;
        Ok(self.revision)
    }
    pub fn undo(&mut self, expected: u64) -> Result<u64> {
        self.expect(expected)?;
        if self.undo.is_empty() {
            return Err(error("NO_UNDO", "history", "nothing to undo"));
        }
        let revision = self.next_revision()?;
        let change = self.undo.pop().unwrap();
        let active = self.document.composition().id.clone();
        self.document = change.before.clone();
        if self.document.composition().id != active
            && self.document.compositions.iter().any(|c| c.id == active)
        {
            self.document.active_composition = Some(active);
        }
        self.redo.push(change);
        self.revision = revision;
        Ok(revision)
    }
    pub fn redo(&mut self, expected: u64) -> Result<u64> {
        self.expect(expected)?;
        if self.redo.is_empty() {
            return Err(error("NO_REDO", "history", "nothing to redo"));
        }
        let revision = self.next_revision()?;
        let change = self.redo.pop().unwrap();
        let active = self.document.composition().id.clone();
        self.document = change.after.clone();
        if self.document.composition().id != active
            && self.document.compositions.iter().any(|c| c.id == active)
        {
            self.document.active_composition = Some(active);
        }
        self.undo.push(change);
        self.revision = revision;
        Ok(revision)
    }
}
