//! Versioned local agent packages. Markdown conveys behavior, never authority.
use super::Limits;
use crate::{capabilities::dispatch::Grant, session::Session};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
type AResult<T> = Result<T, String>;
pub const MODEL: &str = "qwen2.5-coder:7b";
pub const TOOLS: [&str; 30] = [
    "project.inspect",
    "project.revisionDelta",
    "project.constructionSnapshot",
    "project.folderTree",
    "project.organizeFolders",
    "asset.inspect",
    "composition.inspect",
    "layer.inspect",
    "composition.create",
    "composition.update",
    "timeline.groups",
    "timeline.groupEdit",
    "layer.rename",
    "geometry.layerShape",
    "geometry.maskShape",
    "text.content",
    "composition.duplicate",
    "text.bounds",
    "production.lowerThird",
    "production.review",
    "production.correctMasks",
    "creative.edit",
    "creative.operations",
    "fonts.inspect",
    "design.diagnostics",
    "design.review",
    "design.reviewRepresentative",
    "design.library",
    "effects.inspect",
    "design.referenceImage",
];
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResourceType {
    CompositionRef,
    LayerRef,
    AssetRef,
    Data,
    Text,
    Image,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Permissions {
    #[serde(default, skip_serializing_if = "is_false")]
    pub creative: bool,
    pub rename: bool,
    pub geometry: bool,
    pub composition_settings: bool,
    pub create_compositions: bool,
    pub text_assets: bool,
    #[serde(default)]
    pub lower_thirds: bool,
}
fn is_false(value: &bool) -> bool {
    !*value
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    pub schema_version: u32,
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub role: String,
    pub model: String,
    pub tools: Vec<String>,
    pub permissions: Permissions,
    pub input_types: Vec<ResourceType>,
    pub output_types: Vec<ResourceType>,
    pub max_steps: u32,
    pub max_recoveries: u32,
    pub timeout_seconds: u64,
    pub approval: String,
    pub validation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_contract: Option<super::reports::Contract>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Package {
    pub manifest: Manifest,
    pub instructions: String,
}
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
impl Package {
    pub fn key(&self) -> String {
        format!("{}@{}", self.manifest.id, self.manifest.version)
    }
    pub fn validate(&self) -> AResult<()> {
        let m = &self.manifest;
        let version: Vec<_> = m.version.split('.').collect();
        if m.format != "aetherflow.agent"
            || m.schema_version != 1
            || !valid_id(&m.id)
            || version.len() != 3
            || version
                .iter()
                .any(|s| s.is_empty() || s.len() > 5 || !s.bytes().all(|c| c.is_ascii_digit()))
            || m.name.trim().is_empty()
            || m.name.len() > 128
            || m.description.len() > 512
            || m.role.len() > 256
            || !super::qwen::CREATIVE_MODELS.contains(&m.model.as_str())
            || (m.model != MODEL && !m.permissions.creative)
            || self.instructions.trim().is_empty()
            || self.instructions.len() > 6000
            || m.approval != "always"
            || !["latestScratch", "latestScratchVision"].contains(&m.validation.as_str())
            || !(1..=if m.permissions.creative { 128 } else { 32 }).contains(&m.max_steps)
            || m.max_recoveries > 4
            || !(1..=1200).contains(&m.timeout_seconds)
            || m.tools.len() > TOOLS.len()
            || !m.tools.iter().any(|t| t == "composition.inspect")
            || m.tools.iter().any(|t| !TOOLS.contains(&t.as_str()))
            || m.tools.iter().collect::<BTreeSet<_>>().len() != m.tools.len()
            || !m.input_types.contains(&ResourceType::CompositionRef)
            || m.input_types.iter().collect::<BTreeSet<_>>().len() != m.input_types.len()
            || m.output_types.iter().collect::<BTreeSet<_>>().len() != m.output_types.len()
            || m.input_types.len() > 6
            || m.output_types.len() > 6
        {
            return Err("Invalid agent manifest, limits, model, tools or instructions".into());
        }
        if m.report_contract.is_some()
            && (m.permissions != Permissions::default()
                || m.tools.iter().any(|t| {
                    !matches!(
                        t.as_str(),
                        "composition.inspect" | "timeline.groups" | "layer.inspect" | "text.bounds"
                    )
                }))
        {
            return Err(
                "Design brief reports require read-only permissions and inspection tools".into(),
            );
        }
        if m.validation == "latestScratchVision"
            && !((m.permissions.lower_thirds && m.tools.iter().any(|t| t == "production.review"))
                || (m.permissions.creative
                    && m.tools.iter().any(|t| {
                        matches!(t.as_str(), "design.review" | "design.reviewRepresentative")
                    })))
        {
            return Err("Vision validation requires scoped production review capability".into());
        }
        for (tool, allowed) in [
            ("creative.edit", m.permissions.creative),
            ("creative.operations", m.permissions.creative),
            ("design.review", m.permissions.creative),
            ("design.reviewRepresentative", m.permissions.creative),
            ("fonts.inspect", m.permissions.creative),
            ("design.referenceImage", m.permissions.creative),
            ("layer.rename", m.permissions.rename),
            ("composition.create", m.permissions.create_compositions),
            ("composition.update", m.permissions.composition_settings),
            ("timeline.groupEdit", m.permissions.composition_settings),
            ("geometry.layerShape", m.permissions.geometry),
            ("geometry.maskShape", m.permissions.geometry),
            ("text.content", m.permissions.text_assets),
            ("production.review", m.permissions.lower_thirds),
            ("production.correctMasks", m.permissions.lower_thirds),
            ("composition.duplicate", m.permissions.create_compositions),
            (
                "production.lowerThird",
                m.permissions.lower_thirds
                    && m.permissions.text_assets
                    && m.permissions.create_compositions,
            ),
        ] {
            if m.tools.iter().any(|t| t == tool) && !allowed {
                return Err(format!("{tool} requires its manifest permission"));
            }
        }
        Ok(())
    }
    pub fn limits(&self) -> Limits {
        Limits {
            steps: self.manifest.max_steps,
            recoveries: self.manifest.max_recoveries,
            duration: Duration::from_secs(self.manifest.timeout_seconds),
            ..Limits::default()
        }
    }
    /// No paths or object IDs come from Markdown; the host supplies exact connected scope.
    pub fn grant(
        &self,
        session: &Session,
        composition: &str,
        layers: &[String],
        text_root: Option<&Path>,
    ) -> AResult<Grant> {
        self.validate()?;
        let mut g = Grant::read_only(session, &[composition.into()]).map_err(|e| e.to_string())?;
        let p = &self.manifest.permissions;
        if p.create_compositions {
            g.allow_composition_create(session)
                .map_err(|e| e.to_string())?;
        }
        if p.composition_settings {
            g.allow_composition_update(session, composition)
                .map_err(|e| e.to_string())?;
        }
        for layer in layers {
            if p.rename {
                g.allow_layer_rename(session, composition, layer)
                    .map_err(|e| e.to_string())?;
            }
            if p.geometry {
                g.allow_geometry(session, composition, layer)
                    .map_err(|e| e.to_string())?;
            }
            if p.text_assets
                && session
                    .document()
                    .compositions
                    .iter()
                    .find(|c| c.id == composition)
                    .and_then(|c| c.layers.iter().find(|l| &l.id == layer))
                    .and_then(|l| l.source.as_deref())
                    .is_some_and(|id| crate::text::source(session.document(), id).is_some())
            {
                g.allow_text_content(
                    session,
                    composition,
                    layer,
                    text_root.ok_or("Explicit text-asset write approval required for this run")?,
                )
                .map_err(|e| e.to_string())?;
            }
        }
        if p.creative {
            let temporary = std::env::temp_dir()
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let root = if p.text_assets {
                text_root.ok_or("Explicit creative text-asset approval required")?
            } else {
                temporary.as_path()
            };
            let fonts = if p.text_assets {
                crate::creative::system_fonts()
            } else {
                Default::default()
            };
            let resources = crate::creative::Resources::new(root, fonts)
                .and_then(|r| r.with_operator_references())
                .map_err(|e| e.to_string())?;
            g.allow_creative(
                session,
                &[composition.into()],
                resources,
                p.create_compositions,
            )
            .map_err(|e| e.to_string())?;
        }
        if p.lower_thirds {
            g.allow_lower_third(
                session,
                composition,
                text_root.ok_or("Explicit production text-asset approval required")?,
            )
            .map_err(|e| e.to_string())?;
        }
        if self.manifest.validation == "latestScratchVision" {
            g.require_visual_review();
        }
        g.protect_operator_manifest(session)
            .map_err(|e| e.to_string())?;
        g.restrict_tools(&self.manifest.tools)
            .map_err(|e| e.to_string())?;
        Ok(g)
    }
    pub fn parse(bytes: &[u8]) -> AResult<Self> {
        if bytes.len() > 32768 {
            return Err("Agent package exceeds 32 KiB".into());
        }
        let p: Self = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        p.validate()?;
        Ok(p)
    }
    /// Immutable version directory; updates must change version. Only two fixed files.
    pub fn save(&self, root: &Path) -> AResult<()> {
        self.validate()?;
        check_root(root)?;
        let destination = root.join(self.key());
        if destination.exists() {
            if load(&destination)? == *self {
                return Ok(());
            }
            return Err("This package version exists; increment its version before saving".into());
        }
        let temp = root.join(format!(
            ".agent-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir(&temp).map_err(|e| e.to_string())?;
        let result = (|| {
            for (name, bytes) in [
                (
                    "manifest.json",
                    serde_json::to_vec_pretty(&self.manifest).map_err(|e| e.to_string())?,
                ),
                ("INSTRUCTIONS.md", self.instructions.as_bytes().to_vec()),
            ] {
                let mut f = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(temp.join(name))
                    .map_err(|e| e.to_string())?;
                f.write_all(&bytes).map_err(|e| e.to_string())?;
                f.sync_all().map_err(|e| e.to_string())?;
            }
            fs::rename(&temp, &destination).map_err(|e| e.to_string())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp.join("manifest.json"));
            let _ = fs::remove_file(temp.join("INSTRUCTIONS.md"));
            let _ = fs::remove_dir(temp);
        }
        result
    }
}
fn check_root(root: &Path) -> AResult<()> {
    if root.canonicalize().map_err(|e| e.to_string())? != root || !root.is_dir() {
        return Err("Choose an existing canonical agent library folder".into());
    }
    Ok(())
}
fn read_regular(path: &Path, max: u64) -> AResult<Vec<u8>> {
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !m.is_file() || m.len() > max {
        return Err("Agent package file must be a bounded regular file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err("Agent package file grew beyond its limit".into());
    }
    Ok(bytes)
}
pub fn load(dir: &Path) -> AResult<Package> {
    if fs::symlink_metadata(dir)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("Agent package directory cannot be a symlink".into());
    }
    let manifest = serde_json::from_slice(&read_regular(&dir.join("manifest.json"), 16384)?)
        .map_err(|e| e.to_string())?;
    let p = Package {
        manifest,
        instructions: String::from_utf8(read_regular(&dir.join("INSTRUCTIONS.md"), 6000)?)
            .map_err(|e| e.to_string())?,
    };
    p.validate()?;
    if dir.file_name().and_then(|s| s.to_str()) != Some(p.key().as_str()) {
        return Err("Agent package directory and identity differ".into());
    }
    Ok(p)
}
pub fn load_library(root: &Path) -> AResult<Vec<Package>> {
    check_root(root)?;
    let mut packages = vec![];
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let p = entry.map_err(|e| e.to_string())?.path();
        if p.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with('.'))
        {
            continue;
        }
        if packages.len() >= 64 {
            return Err("Agent library limit is 64 packages".into());
        }
        packages.push(load(&p)?);
    }
    packages.sort_by_key(Package::key);
    Ok(packages)
}
pub fn delete(root: &Path, package: &Package) -> AResult<()> {
    check_root(root)?;
    package.validate()?;
    let dir = root.join(package.key());
    if load(&dir)? != *package {
        return Err("Saved package changed; reload before deleting".into());
    }
    let entries: Vec<_> = fs::read_dir(&dir).map_err(|e| e.to_string())?.collect();
    if entries.len() != 2 {
        return Err("Package contains extra files; delete refused".into());
    }
    fs::remove_file(dir.join("manifest.json")).map_err(|e| e.to_string())?;
    fs::remove_file(dir.join("INSTRUCTIONS.md")).map_err(|e| e.to_string())?;
    fs::remove_dir(dir).map_err(|e| e.to_string())
}
pub fn examples() -> Vec<Package> {
    ["Project Manager","Template Production Artist","Animation Assistant","Composition Organizer","Visual Quality Control","Localization Assistant","Render Preparation","Asset Manager"].into_iter().map(|name|Package{manifest:Manifest{format:"aetherflow.agent".into(),schema_version:1,id:name.to_lowercase().replace(' ',"-"),version:"1.0.0".into(),name:name.into(),description:format!("Scoped {name} assistant; available operations depend on native tools."),role:name.into(),model:MODEL.into(),tools:vec!["composition.inspect".into(),"layer.inspect".into()],permissions:Permissions::default(),input_types:vec![ResourceType::CompositionRef,ResourceType::LayerRef,ResourceType::AssetRef,ResourceType::Data],output_types:vec![ResourceType::CompositionRef,ResourceType::Text,ResourceType::Data],max_steps:12,max_recoveries:2,timeout_seconds:300,approval:"always".into(),validation:"latestScratch".into(),report_contract:None},instructions:format!("Act as a {name}. Inspect connected resources before recommending actions. Use only discovered native capabilities. Report unsupported operations or design conflicts. Never claim an edit occurred without actual tool evidence. Preserve typography and design constraints; do not shrink fonts to hide overflow. Image reasoning is unavailable in the current text-only provider.")}).collect()
}

/// A reusable behavior package; bindings and names are reasoned from live context.
pub fn lower_third_package() -> Package {
    let mut p = examples().remove(1);
    p.manifest.id = "adaptive-lower-thirds".into();
    p.manifest.name = "Adaptive Lower-third Production (Experimental)".into();
    p.manifest.description = "Experimental local Qwen/LLaVA production with measured native corrections and mandatory human preview approval.".into();
    p.manifest.version = "1.1.0".into();
    p.manifest.tools = [
        "composition.inspect",
        "layer.inspect",
        "text.bounds",
        "production.lowerThird",
        "production.review",
        "production.correctMasks",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    p.manifest.permissions.lower_thirds = true;
    p.manifest.permissions.text_assets = true;
    p.manifest.permissions.create_compositions = true;
    p.manifest.max_steps = 32;
    p.manifest.validation = "latestScratchVision".into();
    p.manifest.max_recoveries = 4;
    p.manifest.timeout_seconds = 1200;
    p.instructions="Inspect the connected composition and candidate layers. Identify the person's name text, title text, background and masks from actual metadata; do not guess ambiguous bindings. Use text.bounds at a fully revealed hold frame. A mask binding layerId is the actual owner whose layer.inspect masks array contains that maskId. Never bind an empty-mask text layer to a mask owned by the background; visual reveal does not transfer ownership. For three user-supplied name/title variations call production.lowerThird with exact source layer/mask IDs. The tool owns fresh copies, actual outline measurement, typography preservation, geometry and animation checks. Never edit the template, reduce font size, omit a requested variation or silently relax constraints. Report unsupported construction or geometric conflicts. Inspect each returned compositionId after preparation. Call production.review to obtain actual local vision critiques and native mask measurements for all variations and representative frames. If nativeIssues contains textMaskClipping, call production.correctMasks for each affected compositionId. Never change the source template or font size. Corrections invalidate prior inspection/review: inspect all three again and call production.review again. A vision opinion alone does not authorize arbitrary geometry changes. When reviewed and nativeClear are true, disclose critique/uncertainty notes and finish awaiting human approval; do not repeat completed work. A local vision critique is advisory, not proof of perfect design.".into();
    p
}

/// Keep saved 1.0.0 graph references usable without silently escalating policy.
pub fn legacy_lower_third_package() -> Package {
    let mut p = lower_third_package();
    p.manifest.version = "1.0.0".into();
    p.manifest.name = "Adaptive Lower-third Production (Geometry only)".into();
    p.manifest.description="Legacy geometric preparation; no local vision review. Select version 1.1.0 for vision review/correction.".into();
    p.manifest.validation = "latestScratch".into();
    p.manifest.timeout_seconds = 600;
    p.manifest
        .tools
        .retain(|t| t != "production.review" && t != "production.correctMasks");
    p.instructions="Inspect actual template roles and masks, prepare exactly three supplied name/title variations with production.lowerThird, inspect each latest created composition, then finish awaiting human GPU preview/approval. Preserve typography and design constraints. This legacy package performs no vision review.".into();
    p
}
