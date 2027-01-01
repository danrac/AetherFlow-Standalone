//! Project browser organization for editor-generated assets and layer shortcuts.
use crate::{document::Document, editor};
use std::collections::BTreeSet;

pub const PROJECT_BROWSER_EXTENSION: &str = "org.aetherflow.project-browser";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFolders {
    #[serde(default = "project_folder_version")]
    pub version: u32,
    #[serde(default)]
    pub folders: Vec<ProjectFolder>,
    #[serde(default)]
    pub memberships: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub layer_items: BTreeSet<String>,
}
fn project_folder_version() -> u32 {
    1
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ProjectFolder {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}
pub fn project_folders(doc: &Document) -> Result<ProjectFolders, String> {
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
pub fn store_project_folders(doc: &mut Document, folders: &ProjectFolders) -> Result<(), String> {
    if folders.folders.iter().any(|f| f.parent.is_some()) {
        editor::feature(doc, "project-folders.v2");
    }
    doc.extensions.insert(
        PROJECT_BROWSER_EXTENSION.into(),
        serde_json::to_value(folders).map_err(|e| e.to_string())?,
    );
    Ok(())
}
/// File new generated items without moving anything that already exists.
/// Source-less layers appear as shortcuts to their timeline instances, not
/// synthetic media. The caller saves this alongside the authoring change.
pub(crate) fn organize_generated_items(
    before: &Document,
    next: &mut Document,
) -> crate::Result<()> {
    let layer_ids = next
        .compositions
        .iter()
        .flat_map(|c| &c.layers)
        .map(|l| l.id.as_str())
        .collect::<BTreeSet<_>>();
    let old_layers = before
        .compositions
        .iter()
        .flat_map(|c| &c.layers)
        .map(|l| l.id.as_str())
        .collect::<BTreeSet<_>>();
    let old_sources = before
        .assets
        .iter()
        .map(|a| a.id.as_str())
        .collect::<BTreeSet<_>>();
    // Materializing a source for an existing inline layer is an implementation
    // detail of editing older projects, not a new artist-created item.
    let rebound = next
        .compositions
        .iter()
        .flat_map(|c| &c.layers)
        .filter_map(|layer| {
            layer
                .source
                .as_ref()
                .filter(|id| {
                    old_layers.contains(layer.id.as_str())
                        && !old_sources.contains(id.as_str())
                        && next.assets.iter().any(|asset| {
                            &asset.id == *id
                                && asset.path.is_none()
                                && (matches!(asset.kind.as_str(), "solid" | "null" | "shape")
                                    || asset.primitive.is_some())
                        })
                })
                .map(|source| (layer.id.as_str(), source.as_str()))
        })
        .collect::<Vec<_>>();
    let new_sources = next
        .assets
        .iter()
        .filter(|a| {
            a.path.is_none()
                && (matches!(a.kind.as_str(), "solid" | "null" | "shape") || a.primitive.is_some())
                && !old_sources.contains(a.id.as_str())
                && !rebound.iter().any(|(_, source)| *source == a.id)
        })
        .map(|a| a.id.clone())
        .collect::<Vec<_>>();
    let new_layers = next
        .compositions
        .iter()
        .flat_map(|c| &c.layers)
        .filter(|l| {
            !old_layers.contains(l.id.as_str())
                && (l.source.is_none()
                    && matches!(
                        l.kind.as_str(),
                        "solid" | "null" | "adjustment" | "light" | "camera"
                    )
                    || l.source
                        .as_ref()
                        .is_some_and(|id| crate::text::source(next, id).is_some()))
        })
        .map(|l| l.id.clone())
        .collect::<Vec<_>>();
    let has_folders = next.extensions.contains_key(PROJECT_BROWSER_EXTENSION);
    if new_sources.is_empty()
        && new_layers.is_empty()
        && (!has_folders || (old_layers.is_subset(&layer_ids) && rebound.is_empty()))
    {
        return Ok(());
    }
    let mut folders = project_folders(next)
        .map_err(|e| crate::error("INVALID_PROJECT_FOLDERS", PROJECT_BROWSER_EXTENSION, &e))?;
    let removed = folders
        .layer_items
        .iter()
        .filter(|id| !layer_ids.contains(id.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    for id in &removed {
        folders.layer_items.remove(id);
        folders.memberships.remove(id);
    }
    let mut changed = !removed.is_empty() || !new_sources.is_empty() || !new_layers.is_empty();
    for (layer, source) in rebound {
        if folders.layer_items.remove(layer) {
            changed = true;
            if let Some(old) = folders.memberships.remove(layer) {
                folders.memberships.entry(source.into()).or_insert(old);
            }
        }
    }
    if !changed {
        return Ok(());
    }
    let new_unfiled = new_sources
        .iter()
        .chain(&new_layers)
        .any(|id| !folders.memberships.contains_key(id));
    let folder = if let Some(existing) = folders
        .folders
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case("Assets"))
    {
        Some(existing.id.clone())
    } else if new_unfiled && folders.folders.len() < 128 {
        let id = (1..)
            .map(|n| format!("folder-{n}"))
            .find(|id| {
                !folders.folders.iter().any(|f| f.id == *id)
                    && !layer_ids.contains(id.as_str())
                    && next.assets.iter().all(|a| a.id != *id)
                    && next.compositions.iter().all(|c| c.id != *id)
            })
            .unwrap();
        folders.folders.push(ProjectFolder {
            id: id.clone(),
            name: "Assets".into(),
            parent: None,
        });
        Some(id)
    } else {
        None
    };
    folders.layer_items.extend(new_layers.iter().cloned());
    if let Some(folder) = folder {
        for id in new_sources.into_iter().chain(new_layers) {
            folders
                .memberships
                .entry(id)
                .or_insert_with(|| folder.clone());
        }
    }
    store_project_folders(next, &folders)
        .map_err(|e| crate::error("INVALID_PROJECT_FOLDERS", PROJECT_BROWSER_EXTENSION, &e))
}

/// File actual project items created by a Workflow transaction. A Workflow
/// definition itself is metadata, not a second synthetic ProjectItem. Existing
/// assets/compositions retain artist-defined membership, even when attached or
/// selected by a new graph. Only the newly materialized identities move.
pub fn organize_workflow_items(before:&Document,next:&mut Document)->Result<(),String>{
    let old:BTreeSet<&str>=before.assets.iter().map(|a|a.id.as_str()).chain(before.compositions.iter().map(|c|c.id.as_str())).collect();
    let now:BTreeSet<&str>=next.assets.iter().map(|a|a.id.as_str()).chain(next.compositions.iter().map(|c|c.id.as_str())).collect();
    let added:Vec<String>=now.difference(&old).map(|id|(*id).to_owned()).collect();
    let removed:Vec<String>=old.difference(&now).map(|id|(*id).to_owned()).collect();
    if added.is_empty()&&removed.is_empty(){return Ok(());}
    let mut folders=project_folders(next)?;
    let mut changed=false;
    for id in removed{changed|=folders.memberships.remove(&id).is_some();}
    if !added.is_empty(){
        // Reuse exactly a top-level Assets and its direct Workflows child.
        // A user-named Workflows under footage or a nested Assets is unrelated.
        let ensure=|folders:&mut ProjectFolders,name:&str,parent:Option<String>|->Result<String,String>{
            if let Some(f)=folders.folders.iter().find(|f|f.parent==parent&&f.name.eq_ignore_ascii_case(name)){return Ok(f.id.clone());}
            if folders.folders.len()>=128{return Err("Project folder limit: free a folder to create Assets/Workflows".into());}
            let id=(1..).map(|n|format!("folder-{n}")).find(|id|!folders.folders.iter().any(|f|f.id==*id)&&!now.contains(id.as_str())&&next.compositions.iter().all(|c|c.layers.iter().all(|l|l.id!=*id))).unwrap();
            folders.folders.push(ProjectFolder{id:id.clone(),name:name.into(),parent});Ok(id)
        };
        let assets=ensure(&mut folders,"Assets",None)?;
        let workflows=ensure(&mut folders,"Workflows",Some(assets))?;
        for id in added{folders.memberships.insert(id,workflows.clone());}
        changed=true;
    }
    if changed{store_project_folders(next,&folders)?;}
    Ok(())
}
