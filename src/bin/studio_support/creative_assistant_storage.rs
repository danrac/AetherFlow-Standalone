use aetherflow_headless::{
    agents::{
        story_plan::{Plan, Transcript},
        work_order::DurationPolicy,
    },
    assistant_chat::Thread,
    captions::Cue,
    creative::TextStyle,
    creative_knowledge::content_sha256,
    document::{Composition, Document},
    storage,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};

const MAX_CONVERSATIONS: usize = 16;
pub(crate) const SAVED_TRANSCRIPT_BYTES: usize = 512 * 1024;

pub(super) fn project_store(project: &Path, document_id: &str) -> Result<PathBuf, String> {
    let canonical = project.canonicalize().map_err(|e| e.to_string())?;
    let metadata = fs::metadata(&canonical).map_err(|e| e.to_string())?;
    let mut identity = document_id.as_bytes().to_vec();
    identity.push(0);
    // File identity distinguishes copies of legacy projects that share a
    // document ID. Studio moves this binding after its own atomic replacements.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        identity.extend(metadata.dev().to_le_bytes());
        identity.extend(metadata.ino().to_le_bytes());
    }
    #[cfg(not(unix))]
    identity.extend(canonical.as_os_str().as_encoded_bytes());
    if let Ok(created) = metadata.created().and_then(|time| {
        time.duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)
    }) {
        identity.extend(created.as_nanos().to_le_bytes());
    }
    Ok(
        aetherflow_headless::runtime_locations::application_directory()?
            .join("Creative Assistant Chats")
            .join(format!("{}.json", content_sha256(&identity))),
    )
}

fn sidebar_default() -> bool { true }
fn sidebar_width_default()->f32{144.}
fn default_sidebar_width(v:&f32)->bool{*v==sidebar_width_default()}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedConversations {
    version: u8,
    pub active: usize,
    #[serde(default = "sidebar_default")]
    pub sidebar_open: bool,
    #[serde(default="sidebar_width_default",skip_serializing_if="default_sidebar_width")]
    pub sidebar_width:f32,
    pub threads: Vec<SavedConversation>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedConversation {
    pub thread: Thread,
    pub approved: Option<ApprovedArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<ApprovedArtifact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub template_slots: Vec<super::template_variants::Slot>,
}

impl SavedConversations {
    pub fn new(active: usize, threads: Vec<SavedConversation>) -> Self {
        Self {
            version: 1,
            active,
            sidebar_open: sidebar_default(),
            sidebar_width:sidebar_width_default(),
            threads,
        }
    }
    pub fn with_sidebar(mut self, open:bool)->Self {self.sidebar_open=open; self}
    pub fn with_sidebar_width(mut self,width:f32)->Self{self.sidebar_width=if width.is_finite(){width.clamp(100.,400.)}else{sidebar_width_default()};self}
    pub fn read(path: &Path) -> Result<Option<(Self, String)>, String> {
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        let bytes = storage::read_bounded(path).map_err(|e| e.to_string())?;
        let saved: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if saved.version != 1
            || !(100. ..=400.).contains(&saved.sidebar_width)
            || saved.threads.is_empty()
            || saved.threads.len() > MAX_CONVERSATIONS
            || saved.active >= saved.threads.len()
            || saved.threads.iter().any(|entry| {
                entry.template_slots.len() > 12
                    || entry.thread.name.chars().count() > 80
                    || entry.thread.draft.len() > 8192
                    || entry.thread.messages.len() > 64
                    || entry.thread.message_roles.keys().any(|index|*index>=entry.thread.messages.len())
                    || entry
                        .thread
                        .messages
                        .iter()
                        .any(|message| message.len() > 8192)
            })
        {
            return Err("Saved Creative Assistant conversations exceed supported bounds".into());
        }
        Ok(Some((saved, content_sha256(&bytes))))
    }
    pub fn write(&self, path: &Path, expected: Option<&str>) -> Result<String, String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if bytes.len() > aetherflow_headless::document::MAX_JSON_BYTES {
            return Err("Creative Assistant conversation storage exceeds 16 MiB".into());
        }
        let folder = path
            .parent()
            .ok_or("Missing local conversation directory")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .mode(0o700)
                .recursive(true)
                .create(folder)
                .map_err(|e| e.to_string())?;
        }
        #[cfg(not(unix))]
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let _lock = lock_conversation_folder(folder)?;
        if current_digest(path)?.as_deref() != expected {
            return Err("Another window changed this project's conversations. Your current draft is still in this window.".into());
        }
        storage::atomic_write(path, &bytes, storage::Fault::None).map_err(|e| e.to_string())?;
        Ok(content_sha256(&bytes))
    }
}

fn lock_conversation_folder(folder: &Path) -> Result<File, String> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(folder.join(".conversations.lock"))
        .map_err(|e| e.to_string())?;
    file.try_lock().map_err(|error| error.to_string())?;
    Ok(file)
}

fn current_digest(path: &Path) -> Result<Option<String>, String> {
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    storage::read_bounded(path)
        .map(|bytes| Some(content_sha256(&bytes)))
        .map_err(|e| e.to_string())
}

pub(super) fn retire_store(path: &Path, expected: &str) -> Result<(), String> {
    let _lock = lock_conversation_folder(path.parent().ok_or("Missing conversation directory")?)?;
    if current_digest(path)?.as_deref() == Some(expected) {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApprovedArtifact {
    pub composition_id: String,
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_digest: Option<String>,
    pub story: Option<ApprovedStoryRecipe>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApprovedStoryRecipe {
    pub plan: Plan,
    pub cues: Vec<Cue>,
    pub caption: Option<(TextStyle, String)>,
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_ids: Vec<String>,
    pub duration_policy: DurationPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<Transcript>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub face_lanes: BTreeMap<String, [u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphic_caption_bottom: Option<u32>,
}

impl ApprovedArtifact {
    pub(crate) fn new(
        doc: &Document,
        composition_id: &str,
        story: Option<ApprovedStoryRecipe>,
    ) -> Option<Self> {
        Some(Self {
            composition_id: composition_id.into(),
            digest: artifact_digest(doc, composition_id)?,
            previous_digest: None,
            story,
        })
    }
    pub(crate) fn composition(&self, doc: &Document) -> Option<Composition> {
        let current = artifact_digest(doc, &self.composition_id)?;
        (current == self.digest || self.previous_digest.as_ref() == Some(&current)).then_some(())?;
        doc.compositions
            .iter()
            .find(|comp| comp.id == self.composition_id)
            .cloned()
    }
    pub(crate) fn after_picture_cutaway(
        &self,
        before: &Document,
        after: &Document,
    ) -> Option<Self> {
        self.composition(before)?;
        let mut changed = Self::new(after, &self.composition_id, self.story.clone())?;
        changed.previous_digest = artifact_digest(before, &self.composition_id);
        Some(changed)
    }
}

fn artifact_digest(doc: &Document, id: &str) -> Option<String> {
    let composition = doc.compositions.iter().find(|comp| comp.id == id)?;
    if composition.layers.iter().any(|layer| {
        layer.source.is_none()
            && layer.kind == "solid"
            && layer.camera.is_none()
            && layer.light.is_none()
    }) {
        // Hash the state Studio will load, even when the proposed composition
        // still uses inline solids at Apply.
        let mut materialized = doc.clone();
        aetherflow_headless::editor::materialize_sources(&mut materialized).ok()?;
        return digest_composition(&materialized, id);
    }
    digest_composition(doc, id)
}

fn digest_composition(doc: &Document, id: &str) -> Option<String> {
    let composition = doc.compositions.iter().find(|comp| comp.id == id)?;
    let mut digest_input = serde_json::to_string(composition).ok()?;
    for layer in &composition.layers {
        let source = layer.source.as_ref();
        let asset = doc.assets.iter().find(|item| Some(&item.id) == source);
        let text = source.and_then(|id| doc.extensions.get("org.aetherflow.text")?.get(id));
        let fades = doc
            .extensions
            .get(aetherflow_headless::creative::AUDIO_MICROFADES_EXTENSION)
            .and_then(|fades| fades.get(&layer.id));
        // A linked silent cutaway is part of the approved picture, including
        // its editable child and source binding.
        let cutaway = doc
            .extensions
            .get("org.aetherflow.picture-only.v1")
            .and_then(|items| {
                source.filter(|source| {
                    items.get(*source).and_then(|value| value.as_bool()) == Some(true)
                })
            });
        if let Some(child) = cutaway {
            let child = doc.compositions.iter().find(|comp| &comp.id == child)?;
            let sources = child
                .layers
                .iter()
                .map(|layer| {
                    layer
                        .source
                        .as_ref()
                        .and_then(|id| doc.assets.iter().find(|item| &item.id == id))
                })
                .collect::<Vec<_>>();
            write!(
                digest_input,
                "\n{}",
                serde_json::to_string(&(child, sources)).ok()?
            )
            .ok()?;
        }
        write!(
            digest_input,
            "\n{}",
            serde_json::to_string(&(asset, text, fades)).ok()?
        )
        .ok()?;
    }
    Some(content_sha256(digest_input.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_file_instances_and_saved_active_draft_are_independent() {
        let root = std::env::temp_dir().join(format!("afs-collab-chat-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("other")).unwrap();
        let first = root.join("Interview.afp");
        let copy = root.join("other").join("Interview.afp");
        fs::write(&first, "identity fixture").unwrap();
        fs::copy(&first, &copy).unwrap();
        let first_identity = project_store(&first, "shared-document-id").unwrap();
        assert_ne!(
            first_identity,
            project_store(&copy, "shared-document-id").unwrap()
        );
        let renamed = root.join("Renamed.afp");
        fs::rename(&first, &renamed).unwrap();
        #[cfg(unix)]
        assert_eq!(
            first_identity,
            project_store(&renamed, "shared-document-id").unwrap()
        );

        let path = root.join("local").join("chats.json");
        let entries = vec![
            SavedConversation {
                thread: Thread {
                    name: "Title cards".into(),
                    messages: vec!["First brief".into()],
                    ..Default::default()
                },
                approved: None,
                reference: None,
                template_slots: Vec::new(),
            },
            SavedConversation {
                thread: Thread {
                    name: "Lower thirds".into(),
                    draft: "Unsent next brief".into(),
                    ..Default::default()
                },
                approved: None,
                reference: None,
                template_slots: Vec::new(),
            },
        ];
        let saved = SavedConversations::new(1, entries);
        let digest = saved.write(&path, None).unwrap();
        assert!(saved.write(&path, None).is_err());
        let (restored, observed) = SavedConversations::read(&path).unwrap().unwrap();
        assert_eq!(observed, digest);
        assert_eq!(restored.active, 1);
        assert_eq!(restored.threads[0].thread.messages, ["First brief"]);
        assert!(restored.threads[1].thread.messages.is_empty());
        assert_eq!(restored.threads[1].thread.draft, "Unsent next brief");
        fs::remove_dir_all(root).unwrap();
    }
}
