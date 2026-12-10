//! Host-side image-emitter resolution. Project paths stay in the host; the
//! renderer and external worker receive only bounded resolved positions.

use crate::{
    document::{Document, Effect, Layer, ParticleEmitterSource, Time},
    particle_core::{ParticleError, ParticleState},
};

const ALPHA_CHANNEL: u64 = 0x494d_4147_455f_414c;
const MAX_SOURCE_PIXELS: usize = 4 * 1024 * 1024;
const MAX_SOURCE_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PRECOMP_SOURCE_FRAMES: usize = 64;
const MAX_PRECOMP_SOURCE_PIXELS: usize = 32 * 1024 * 1024;
const MAX_PRECOMP_DEPENDENCY_BYTES: u64 = 512 * 1024 * 1024;
const MAX_LITERAL_PIXEL_BIRTHS: usize = crate::particle_core::MAX_BIRTHS_PER_QUERY;
type SourceHashCache = Vec<(String, u64, FileIdentity, String)>;
static SOURCE_HASHES: std::sync::OnceLock<std::sync::Mutex<SourceHashCache>> =
    std::sync::OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    modified: std::time::SystemTime,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    changed_seconds: i64,
    #[cfg(unix)]
    changed_nanoseconds: i64,
}

fn file_identity(metadata: &std::fs::Metadata) -> Result<FileIdentity, String> {
    let modified = metadata
        .modified()
        .map_err(|_| "Image emitter source fingerprint is unavailable".to_owned())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileIdentity {
            modified,
            device: metadata.dev(),
            inode: metadata.ino(),
            changed_seconds: metadata.ctime(),
            changed_nanoseconds: metadata.ctime_nsec(),
        })
    }
    #[cfg(not(unix))]
    {
        Ok(FileIdentity { modified })
    }
}

fn verify_source_unchanged(
    path: &str,
    expected_length: u64,
    expected_identity: FileIdentity,
) -> Result<(), String> {
    let after = std::fs::metadata(path)
        .map_err(|_| "Image emitter source changed while decoding".to_owned())?;
    if after.len() != expected_length || expected_identity != file_identity(&after)? {
        return Err("Image emitter source changed while decoding".into());
    }
    Ok(())
}

#[derive(serde::Serialize)]
struct LayerBinding<'a> {
    id: &'a str,
    position: [f64; 2],
    size: [f64; 2],
    transform: &'a crate::document::Transform,
    tracks: &'a [crate::document::Track],
    parent: Option<crate::parenting::Link>,
}

#[derive(serde::Serialize)]
struct BindingFingerprint<'a> {
    version: u32,
    composition: (&'a str, u32, u32, Time),
    emitter: &'a ParticleEmitterSource,
    content_identity: &'a str,
    ancestry: Vec<LayerBinding<'a>>,
}

#[derive(serde::Serialize)]
struct PrecompBindingFingerprint<'a> {
    version: u32,
    composition: (&'a str, u32, u32, Time),
    emitter: &'a ParticleEmitterSource,
    ancestry: Vec<LayerBinding<'a>>,
    dependency_compositions: Vec<serde_json::Value>,
    dependency_assets: Vec<serde_json::Value>,
    dependency_graphs: Vec<(String, serde_json::Value)>,
}

fn binding_source<'a>(
    doc: &'a Document,
    target_layer_id: &str,
    effect: &Effect,
) -> Result<(&'a Layer, &'a crate::document::ProjectItem), String> {
    let binding = effect
        .emitter_source
        .as_ref()
        .ok_or_else(|| "Image emitter binding is missing".to_owned())?;
    let composition = doc.composition();
    if !composition
        .layers
        .iter()
        .any(|layer| layer.id == target_layer_id)
    {
        return Err("Image emitter target layer is missing".into());
    }
    let source = composition
        .layers
        .iter()
        .find(|layer| layer.id == binding.source_layer_id && layer.id != target_layer_id)
        .ok_or_else(|| "Image emitter source layer is missing".to_owned())?;
    let asset_id = source
        .source
        .as_deref()
        .ok_or_else(|| "Image emitter source layer has no image".to_owned())?;
    let asset = doc
        .assets
        .iter()
        .find(|asset| asset.id == asset_id && asset.kind == "image" && asset.path.is_some())
        .ok_or_else(|| "Image emitter source is not a file-backed image".to_owned())?;
    Ok((source, asset))
}

fn precomp_binding_source<'a>(
    doc: &'a Document,
    target_layer_id: &str,
    effect: &Effect,
) -> Result<(&'a Layer, &'a crate::document::Composition), String> {
    let binding = effect
        .emitter_source
        .as_ref()
        .ok_or_else(|| "Precomposition emitter binding is missing".to_owned())?;
    let source_layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == binding.source_layer_id && layer.id != target_layer_id)
        .ok_or_else(|| "Precomposition emitter source layer is missing".to_owned())?;
    let source_id = source_layer
        .source
        .as_deref()
        .ok_or_else(|| "Precomposition emitter source has no composition".to_owned())?;
    let source = doc
        .compositions
        .iter()
        .find(|composition| composition.id == source_id)
        .ok_or_else(|| "Precomposition emitter source is not a composition".to_owned())?;
    if binding.precomp_frame.is_none() {
        return Err("Precomposition emitter frame policy is missing".into());
    }
    Ok((source_layer, source))
}

/// Fingerprint image content identity, source geometry, and the full parent
/// transform ancestry for simulation-bake invalidation.
pub fn binding_fingerprint_sha256(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
) -> Result<String, String> {
    let binding = effect
        .emitter_source
        .as_ref()
        .ok_or_else(|| "Image emitter binding is missing".to_owned())?;
    if binding.precomp_frame.is_some() {
        return precomp_binding_fingerprint_sha256(doc, target_layer_id, effect);
    }
    let (source, asset) = binding_source(doc, target_layer_id, effect)?;
    let content_identity = source_sha256(asset)?;
    let composition = doc.composition();
    let mut ancestry = Vec::new();
    let mut current = source;
    let mut seen = std::collections::BTreeSet::new();
    loop {
        if !seen.insert(current.id.as_str()) || ancestry.len() >= 32 {
            return Err("Image emitter transform ancestry is invalid".into());
        }
        let parent = crate::parenting::link(doc, &current.id);
        let parent_id = parent.as_ref().and_then(|link| link.parent.clone());
        ancestry.push(LayerBinding {
            id: &current.id,
            position: current.position,
            size: current.size,
            transform: &current.transform,
            tracks: &current.tracks,
            parent,
        });
        let Some(parent_id) = parent_id else { break };
        current = composition
            .layers
            .iter()
            .find(|layer| layer.id == parent_id)
            .ok_or_else(|| "Image emitter parent layer is missing".to_owned())?;
    }
    let bytes = serde_json::to_vec(&BindingFingerprint {
        version: 1,
        composition: (
            &composition.id,
            composition.width,
            composition.height,
            composition.fps,
        ),
        emitter: binding,
        content_identity: &content_identity,
        ancestry,
    })
    .map_err(|_| "Image emitter binding cannot be fingerprinted".to_owned())?;
    Ok(crate::particle_bake::hex(&crate::particle_bake::sha256(
        &bytes,
    )))
}

fn precomp_binding_fingerprint_sha256(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
) -> Result<String, String> {
    let binding = effect
        .emitter_source
        .as_ref()
        .ok_or_else(|| "Precomposition emitter binding is missing".to_owned())?;
    let source_layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == binding.source_layer_id && layer.id != target_layer_id)
        .ok_or_else(|| "Precomposition emitter source layer is missing".to_owned())?;
    let source_id = source_layer
        .source
        .as_deref()
        .ok_or_else(|| "Precomposition emitter source layer has no composition".to_owned())?;
    let source = doc
        .compositions
        .iter()
        .find(|composition| composition.id == source_id)
        .ok_or_else(|| "Precomposition emitter source is not a composition".to_owned())?;

    let mut ancestry = Vec::new();
    let mut current = source_layer;
    let mut seen_layers = std::collections::BTreeSet::new();
    loop {
        if !seen_layers.insert(current.id.as_str()) || ancestry.len() >= 32 {
            return Err("Precomposition emitter transform ancestry is invalid".into());
        }
        let parent = crate::parenting::link(doc, &current.id);
        let parent_id = parent.as_ref().and_then(|link| link.parent.clone());
        ancestry.push(LayerBinding {
            id: &current.id,
            position: current.position,
            size: current.size,
            transform: &current.transform,
            tracks: &current.tracks,
            parent,
        });
        let Some(parent_id) = parent_id else { break };
        current = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == parent_id)
            .ok_or_else(|| "Precomposition emitter parent layer is missing".to_owned())?;
    }

    #[allow(clippy::too_many_arguments)] // Recursive traversal keeps its bounded walk state explicit.
    fn visit_composition(
        doc: &Document,
        id: &str,
        stack: &mut Vec<String>,
        visited: &mut std::collections::BTreeSet<String>,
        compositions: &mut Vec<serde_json::Value>,
        assets: &mut std::collections::BTreeMap<String, serde_json::Value>,
        graphs: &mut Vec<(String, serde_json::Value)>,
        dependency_bytes: &mut u64,
    ) -> Result<(), String> {
        if stack.iter().any(|entry| entry == id) {
            return Err("Precomposition emitter dependency contains a cycle".into());
        }
        if !visited.insert(id.to_owned()) {
            return Ok(());
        }
        let composition = doc
            .compositions
            .iter()
            .find(|composition| composition.id == id)
            .ok_or_else(|| "Precomposition emitter dependency is missing".to_owned())?;
        stack.push(id.to_owned());
        compositions.push(
            serde_json::to_value(composition).map_err(|_| {
                "Precomposition emitter dependency cannot be fingerprinted".to_owned()
            })?,
        );
        if let Some(graph) = doc
            .extensions
            .get(crate::node_graph::EXT)
            .and_then(|graphs| graphs.get(id))
        {
            graphs.push((id.to_owned(), graph.clone()));
            fn collect_ids(
                value: &serde_json::Value,
                ids: &mut std::collections::BTreeSet<String>,
            ) {
                match value {
                    serde_json::Value::String(value) => {
                        ids.insert(value.clone());
                    }
                    serde_json::Value::Array(values) => {
                        for value in values {
                            collect_ids(value, ids);
                        }
                    }
                    serde_json::Value::Object(values) => {
                        for value in values.values() {
                            collect_ids(value, ids);
                        }
                    }
                    _ => {}
                }
            }
            let mut graph_ids = std::collections::BTreeSet::new();
            collect_ids(graph, &mut graph_ids);
            for dependency in graph_ids {
                if doc
                    .compositions
                    .iter()
                    .any(|candidate| candidate.id == dependency)
                {
                    visit_composition(
                        doc,
                        &dependency,
                        stack,
                        visited,
                        compositions,
                        assets,
                        graphs,
                        dependency_bytes,
                    )?;
                } else if let Some(asset) = doc.assets.iter().find(|asset| asset.id == dependency) {
                    if let std::collections::btree_map::Entry::Vacant(entry) =
                        assets.entry(dependency.clone())
                    {
                        reserve_precomp_asset_bytes(asset, dependency_bytes)?;
                        let mut value = serde_json::to_value(asset).map_err(|_| {
                            "Precomposition emitter graph asset cannot be fingerprinted".to_owned()
                        })?;
                        if let Some(object) = value.as_object_mut() {
                            object.remove("path");
                            if asset.path.is_some() {
                                let digest = source_sha256(asset).map_err(|error| {
                                    format!("Precomposition dependency '{}' could not be fingerprinted: {error}", asset.name)
                                })?;
                                object.insert(
                                    "contentSha256".into(),
                                    serde_json::Value::String(digest),
                                );
                            }
                        }
                        entry.insert(value);
                    }
                }
            }
        }
        for layer in &composition.layers {
            let mut dependencies = Vec::new();
            if let Some(source_id) = layer.source.as_deref() {
                dependencies.push(source_id);
            }
            for effect in &layer.effects {
                if let Some(crate::document::ParticleSpriteSource::Image { asset_id }) =
                    effect.sprite_source.as_ref()
                {
                    dependencies.push(asset_id);
                }
                if let Some(crate::document::ParticleSpriteSource::Precomp {
                    composition_id, ..
                }) = effect.sprite_source.as_ref()
                {
                    dependencies.push(composition_id);
                }
            }
            for dependency in dependencies {
                if doc
                    .compositions
                    .iter()
                    .any(|candidate| candidate.id == dependency)
                {
                    visit_composition(
                        doc,
                        dependency,
                        stack,
                        visited,
                        compositions,
                        assets,
                        graphs,
                        dependency_bytes,
                    )?;
                } else if let Some(asset) = doc.assets.iter().find(|asset| asset.id == dependency) {
                    if let std::collections::btree_map::Entry::Vacant(entry) =
                        assets.entry(dependency.to_owned())
                    {
                        reserve_precomp_asset_bytes(asset, dependency_bytes)?;
                        let mut value = serde_json::to_value(asset).map_err(|_| {
                            "Precomposition emitter asset cannot be fingerprinted".to_owned()
                        })?;
                        let object = value.as_object_mut().ok_or_else(|| {
                            "Precomposition emitter asset cannot be fingerprinted".to_owned()
                        })?;
                        object.remove("path");
                        if asset.path.is_some() {
                            let digest = source_sha256(asset).map_err(|error| {
                                format!("Precomposition dependency '{}' could not be fingerprinted: {error}", asset.name)
                            })?;
                            object
                                .insert("contentSha256".into(), serde_json::Value::String(digest));
                        }
                        entry.insert(value);
                    }
                }
            }
        }
        stack.pop();
        Ok(())
    }

    let mut dependency_compositions = Vec::new();
    let mut dependency_assets = std::collections::BTreeMap::new();
    let mut dependency_graphs = Vec::new();
    let mut dependency_bytes = 0;
    visit_composition(
        doc,
        &source.id,
        &mut Vec::new(),
        &mut std::collections::BTreeSet::new(),
        &mut dependency_compositions,
        &mut dependency_assets,
        &mut dependency_graphs,
        &mut dependency_bytes,
    )?;
    let dependencies = PrecompBindingFingerprint {
        version: 1,
        composition: (
            &doc.composition().id,
            doc.composition().width,
            doc.composition().height,
            doc.composition().fps,
        ),
        emitter: binding,
        ancestry,
        dependency_compositions,
        dependency_assets: dependency_assets.into_values().collect(),
        dependency_graphs,
    };
    let bytes = serde_json::to_vec(&dependencies)
        .map_err(|_| "Precomposition emitter binding cannot be fingerprinted".to_owned())?;
    Ok(crate::particle_bake::hex(&crate::particle_bake::sha256(
        &bytes,
    )))
}

fn reserve_precomp_asset_bytes(
    asset: &crate::document::ProjectItem,
    total: &mut u64,
) -> Result<(), String> {
    let Some(path) = asset.path.as_deref() else {
        return Ok(());
    };
    let length = std::fs::metadata(path)
        .map_err(|_| {
            format!(
                "Precomposition dependency '{}' cannot be inspected",
                asset.name
            )
        })?
        .len();
    let next = total
        .checked_add(length)
        .filter(|bytes| *bytes <= MAX_PRECOMP_DEPENDENCY_BYTES)
        .ok_or_else(|| {
            format!(
                "Precomposition dependencies exceed the 512 MiB fingerprint budget at '{}'",
                asset.name
            )
        })?;
    *total = next;
    Ok(())
}

fn alpha_sample_indices(
    asset: &crate::document::ProjectItem,
    _time: Time,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<(u32, u32, Vec<usize>), String> {
    if cancelled() {
        return Err("Image emitter was cancelled".into());
    }
    let path = asset
        .path
        .as_deref()
        .ok_or_else(|| "Image emitter source path is missing".to_owned())?;
    let before = std::fs::metadata(path)
        .map_err(|_| "Image emitter source could not be inspected".to_owned())?;
    if before.len() > MAX_SOURCE_FILE_BYTES {
        return Err("Image emitter source exceeds the file budget".into());
    }
    let before_identity = file_identity(&before)?;
    let (source_width, source_height) = image::ImageReader::open(path)
        .map_err(|_| "Image emitter source could not be inspected".to_owned())?
        .with_guessed_format()
        .map_err(|_| "Image emitter source could not be inspected".to_owned())?
        .into_dimensions()
        .map_err(|_| "Image emitter source could not be inspected".to_owned())?;
    let _source_pixels = usize::try_from(source_width)
        .ok()
        .and_then(|width| {
            usize::try_from(source_height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Image emitter source exceeds the pixel budget".to_owned())?;
    let cache_key = format!(
        "weighted-image-v1|{path}|{}|{source_width}x{source_height}|{:?}",
        before.len(),
        before_identity
    );
    match crate::gpu_particle_pixels::select_cached_weighted_source(
        path,
        &cache_key,
        source_width,
        source_height,
        randoms,
        cancelled,
    )
    .map_err(|error| format!("Image emitter GPU alpha cache failed: {error}"))?
    {
        crate::gpu_particle_pixels::WeightedSourceCacheLookup::Hit(Some(result)) => {
            verify_source_unchanged(path, before.len(), before_identity)?;
            return Ok(result);
        }
        crate::gpu_particle_pixels::WeightedSourceCacheLookup::Hit(None) => {
            verify_source_unchanged(path, before.len(), before_identity)?;
            return Err("Image emitter source has no eligible pixels".into());
        }
        crate::gpu_particle_pixels::WeightedSourceCacheLookup::Miss => {}
    }
    if cancelled() {
        return Err("Image emitter was cancelled".into());
    }
    // Decode the original typed samples. Thumbnailing and alpha interpretation
    // stay on the GPU so 8-bit weights retain byte/255 semantics and high-depth
    // sources retain the legacy f32 alpha domain.
    let decoded = crate::media::decode_gpu_source(std::path::Path::new(path))
        .map_err(|error| format!("Image emitter source could not be decoded: {error}"))?;
    verify_source_unchanged(path, before.len(), before_identity)?;
    let count = usize::try_from(decoded.width)
        .ok()
        .and_then(|width| {
            usize::try_from(decoded.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Image emitter source exceeds the pixel budget".to_owned())?;
    let expected_bytes = count
        .checked_mul(decoded.channels as usize)
        .and_then(|samples| samples.checked_mul((decoded.sample_bits / 8) as usize));
    if decoded.width != source_width
        || decoded.height != source_height
        || expected_bytes != Some(decoded.bytes.len())
    {
        return Err("Image emitter source pixels are invalid".into());
    }
    let selected = crate::gpu_particle_pixels::select_weighted_thumbnail_indices(
        &decoded, path, &cache_key, randoms, cancelled,
    )
    .map_err(|error| format!("Image emitter GPU alpha selection failed: {error}"))?
    .ok_or_else(|| "Image emitter source has no eligible pixels".to_owned())?;
    Ok(selected)
}

/// Explicit CPU oracle retained for no-adapter/headless tests. Production
/// render and bake callers use `alpha_sample_indices` above, which keeps the
/// decoded samples and thumbnail resident on the GPU.
fn alpha_sample_indices_reference(
    asset: &crate::document::ProjectItem,
    time: Time,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<(u32, u32, Vec<usize>), String> {
    let _path = asset
        .path
        .as_deref()
        .ok_or_else(|| "Image emitter source path is missing".to_owned())?;
    let raster = crate::media::raster(asset, time)
        .map_err(|error| format!("Image emitter source could not be decoded: {error}"))?;
    let count = usize::try_from(raster.width)
        .ok()
        .and_then(|width| {
            usize::try_from(raster.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Image emitter source exceeds the pixel budget".to_owned())?;
    let mut weights = Vec::with_capacity(count);
    for index in 0..count {
        if index % 8192 == 0 && cancelled() {
            return Err("Image emitter was cancelled".into());
        }
        let alpha = raster
            .linear
            .as_ref()
            .map_or(raster.rgba[index * 4 + 3] as f64 / 255.0, |pixels| {
                pixels[index][3] as f64
            });
        if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
            return Err("Image emitter source alpha is invalid".into());
        }
        weights.push(alpha);
    }
    let selected = crate::gpu_particle_cdf::select_cpu_reference(&weights, randoms)
        .map_err(str::to_owned)?
        .ok_or_else(|| "Image emitter source has no eligible pixels".to_owned())?;
    Ok((raster.width, raster.height, selected))
}

fn eligible_pixel_indices(
    asset: &crate::document::ProjectItem,
    _time: Time,
    alpha_threshold: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<(u32, u32, Vec<usize>), String> {
    if cancelled() {
        return Err("Image emitter was cancelled".into());
    }
    if !alpha_threshold.is_finite() || !(0.0..=1.0).contains(&alpha_threshold) {
        return Err("Per-pixel alpha threshold is invalid".into());
    }
    let path = asset
        .path
        .as_deref()
        .ok_or_else(|| "Image emitter source path is missing".to_owned())?;
    let before = std::fs::metadata(path)
        .map_err(|_| "Image emitter source could not be inspected".to_owned())?;
    if before.len() > MAX_SOURCE_FILE_BYTES {
        return Err("Image emitter source exceeds the file budget".into());
    }
    let identity = file_identity(&before)?;
    let (header_width, header_height) = image::ImageReader::open(path)
        .map_err(|_| "Image emitter source could not be inspected".to_owned())?
        .with_guessed_format()
        .map_err(|_| "Image emitter source could not be inspected".to_owned())?
        .into_dimensions()
        .map_err(|_| "Image emitter source could not be inspected".to_owned())?;
    let header_count = usize::try_from(header_width)
        .ok()
        .and_then(|width| {
            usize::try_from(header_height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Image emitter source exceeds the pixel budget".to_owned())?;
    if cancelled() {
        return Err("Image emitter was cancelled".into());
    }
    let decoded = crate::media::decode_gpu_source(std::path::Path::new(path))
        .map_err(|error| format!("Image emitter source could not be decoded: {error}"))?;
    verify_source_unchanged(path, before.len(), identity)?;
    let count = usize::try_from(decoded.width)
        .ok()
        .and_then(|width| {
            usize::try_from(decoded.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Image emitter source exceeds the pixel budget".to_owned())?;
    let expected_bytes = count
        .checked_mul(decoded.channels as usize)
        .and_then(|samples| samples.checked_mul((decoded.sample_bits / 8) as usize));
    if count != header_count
        || decoded.width != header_width
        || decoded.height != header_height
        || expected_bytes != Some(decoded.bytes.len())
    {
        return Err("Image emitter source pixels are invalid".into());
    }
    let [thumbnail_width, thumbnail_height] =
        crate::gpu_particle_pixels::legacy_thumbnail_dimensions(decoded.width, decoded.height)
            .ok_or_else(|| "Image emitter source dimensions are invalid".to_owned())?;
    let indices = crate::gpu_particle_pixels::eligible_thumbnail_indices(
        &decoded,
        alpha_threshold,
        cancelled,
    )
    .map_err(|error| format!("Image emitter GPU alpha classification failed: {error}"))?;
    if indices.len() > MAX_LITERAL_PIXEL_BIRTHS {
        return Err(format!(
            "One-per-pixel emitter has {} eligible pixels; the limit is {MAX_LITERAL_PIXEL_BIRTHS}",
            indices.len()
        ));
    }
    Ok((thumbnail_width, thumbnail_height, indices))
}

fn eligible_pixel_indices_reference(
    asset: &crate::document::ProjectItem,
    time: Time,
    alpha_threshold: f64,
    cancelled: &dyn Fn() -> bool,
) -> Result<(u32, u32, Vec<usize>), String> {
    if !alpha_threshold.is_finite() || !(0.0..=1.0).contains(&alpha_threshold) {
        return Err("Per-pixel alpha threshold is invalid".into());
    }
    let raster = crate::media::raster(asset, time)
        .map_err(|error| format!("Image emitter source could not be decoded: {error}"))?;
    let count = usize::try_from(raster.width)
        .ok()
        .and_then(|width| {
            usize::try_from(raster.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Image emitter source exceeds the pixel budget".to_owned())?;
    if raster.rgba.len() != count * 4
        || raster
            .linear
            .as_ref()
            .is_some_and(|pixels| pixels.len() != count)
    {
        return Err("Image emitter source pixels are invalid".into());
    }
    let alpha_at = |index: usize| -> Result<f64, String> {
        let alpha = raster
            .linear
            .as_ref()
            .map_or(raster.rgba[index * 4 + 3] as f64 / 255.0, |pixels| {
                pixels[index][3] as f64
            });
        if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
            return Err("Image emitter source alpha is invalid".into());
        }
        Ok(alpha)
    };
    let mut indices = Vec::new();
    for index in 0..count {
        if index % 8192 == 0 && cancelled() {
            return Err("Image emitter was cancelled".into());
        }
        if alpha_at(index)? > alpha_threshold {
            indices.push(index);
            if indices.len() > MAX_LITERAL_PIXEL_BIRTHS {
                return Err(format!(
                    "One-per-pixel emitter has more than {MAX_LITERAL_PIXEL_BIRTHS} eligible pixels"
                ));
            }
        }
    }
    Ok((raster.width, raster.height, indices))
}

fn bind_states_to_pixel_indices(
    doc: &Document,
    source: &Layer,
    states: &mut [ParticleState],
    render_size: [u32; 2],
    source_width: u32,
    source_height: u32,
    indices: &[usize],
) -> Result<(), String> {
    if source
        .size
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.0)
    {
        return Err("Image emitter source dimensions are invalid".into());
    }
    if indices.len() > MAX_LITERAL_PIXEL_BIRTHS || states.len() > indices.len() {
        return Err("One-per-pixel emitter count is invalid".into());
    }
    let composition = doc.composition();
    let scale = [
        render_size[0] as f64 / composition.width as f64,
        render_size[1] as f64 / composition.height as f64,
    ];
    if scale
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.0)
    {
        return Err("Image emitter render size is invalid".into());
    }
    for state in states {
        let index = indices
            .get(state.id.ordinal as usize)
            .copied()
            .ok_or_else(|| "One-per-pixel particle ordinal is invalid".to_owned())?;
        let local = [
            (index as u32 % source_width) as f64 + 0.5,
            (index as u32 / source_width) as f64 + 0.5,
        ];
        let local = [
            local[0] * source.size[0] / source_width as f64,
            local[1] * source.size[1] / source_height as f64,
        ];
        let world = crate::parenting::world(doc, source, state.birth_time)
            .map_err(|_| "Image emitter source transform is invalid".to_owned())?;
        let comp = crate::parenting::point(world, local);
        state.initial_position = [comp[0] * scale[0], comp[1] * scale[1]];
        if state
            .initial_position
            .iter()
            .any(|value| !value.is_finite())
        {
            return Err("Image emitter position is invalid".into());
        }
    }
    Ok(())
}

fn source_sha256(asset: &crate::document::ProjectItem) -> Result<String, String> {
    use std::io::Read;
    let path = asset
        .path
        .as_deref()
        .ok_or_else(|| "Image emitter source path is missing".to_owned())?;
    let before = std::fs::metadata(path)
        .map_err(|_| "Image emitter source fingerprint is unavailable".to_owned())?;
    if before.len() > MAX_SOURCE_FILE_BYTES {
        return Err("Image emitter source exceeds the fingerprint budget".into());
    }
    let identity = file_identity(&before)?;
    let cache = SOURCE_HASHES.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    if let Some((_, _, _, digest)) =
        cache
            .lock()
            .unwrap()
            .iter()
            .find(|(cached_path, length, cached_identity, _)| {
                cached_path == path && *length == before.len() && *cached_identity == identity
            })
    {
        return Ok(digest.clone());
    }
    let file = std::fs::File::open(path)
        .map_err(|_| "Image emitter source fingerprint is unavailable".to_owned())?;
    let mut bytes = Vec::with_capacity(before.len() as usize);
    file.take(MAX_SOURCE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Image emitter source fingerprint is unavailable".to_owned())?;
    let after = std::fs::metadata(path)
        .map_err(|_| "Image emitter source fingerprint is unavailable".to_owned())?;
    if bytes.len() as u64 != before.len()
        || before.len() > MAX_SOURCE_FILE_BYTES
        || identity != file_identity(&after)?
        || after.len() != before.len()
    {
        return Err("Image emitter source changed during fingerprinting".into());
    }
    let digest = crate::particle_bake::hex(&crate::particle_bake::sha256(&bytes));
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 32 {
        cache.remove(0);
    }
    cache.push((path.to_owned(), before.len(), identity, digest.clone()));
    Ok(digest)
}

/// Apply deterministic alpha-weighted pixel-center births to analytic states.
pub fn bind_states(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    states: &mut [ParticleState],
    time: Time,
    render_size: [u32; 2],
) -> Result<(), String> {
    let (source, asset) = binding_source(doc, target_layer_id, effect)?;
    let randoms = states
        .iter()
        .map(|state| crate::particle_core::property_unit(state.id, ALPHA_CHANNEL))
        .collect::<Vec<_>>();
    let (source_width, source_height, indices) =
        alpha_sample_indices(asset, time, &randoms, &|| false)?;
    bind_states_with_indices(
        doc,
        source,
        states,
        render_size,
        source_width,
        source_height,
        &indices,
    )
}

fn bind_states_with_indices(
    doc: &Document,
    source: &Layer,
    states: &mut [ParticleState],
    render_size: [u32; 2],
    source_width: u32,
    source_height: u32,
    indices: &[usize],
) -> Result<(), String> {
    if indices.len() != states.len() {
        return Err("Image emitter selected-index count is invalid".into());
    }
    if source
        .size
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.0)
    {
        return Err("Image emitter source dimensions are invalid".into());
    }
    let composition = doc.composition();
    let scale_x = render_size[0] as f64 / composition.width as f64;
    let scale_y = render_size[1] as f64 / composition.height as f64;
    if !scale_x.is_finite() || scale_x <= 0.0 || !scale_y.is_finite() || scale_y <= 0.0 {
        return Err("Image emitter render size is invalid".into());
    }
    for (state, index) in states.iter_mut().zip(indices.iter().copied()) {
        if index >= source_width as usize * source_height as usize {
            return Err("Image emitter selected index is invalid".into());
        }
        let local = [
            (index as u32 % source_width) as f64 + 0.5,
            (index as u32 / source_width) as f64 + 0.5,
        ];
        let local = [
            local[0] * source.size[0] / source_width as f64,
            local[1] * source.size[1] / source_height as f64,
        ];
        let world = crate::parenting::world(doc, source, state.birth_time)
            .map_err(|_| "Image emitter source transform is invalid".to_owned())?;
        let comp = crate::parenting::point(world, local);
        let position = [comp[0] * scale_x, comp[1] * scale_y];
        if position.iter().any(|value| !value.is_finite()) {
            return Err("Image emitter position is invalid".into());
        }
        state.initial_position = position;
    }
    Ok(())
}

/// Bind states selected from a resident precomposition frame. The caller
/// groups particles by source frame policy and obtains `indices` through the
/// GPU CDF; this helper performs only scalar source-layer transforms.
struct ResidentPrecompBindRequest<'a> {
    doc: &'a Document,
    target_layer_id: &'a str,
    effect: &'a Effect,
    states: &'a mut [ParticleState],
    render_size: [u32; 2],
    source_size: [u32; 2],
    indices: &'a [usize],
}

fn bind_resident_precomp_indices(request: ResidentPrecompBindRequest<'_>) -> Result<(), String> {
    let ResidentPrecompBindRequest {
        doc,
        target_layer_id,
        effect,
        states,
        render_size,
        source_size: [source_width, source_height],
        indices,
    } = request;
    let (source_layer, _composition) = precomp_binding_source(doc, target_layer_id, effect)?;
    bind_states_with_indices(
        doc,
        source_layer,
        states,
        render_size,
        source_width,
        source_height,
        indices,
    )
}

/// Resolve source-time groups for a precomposition emitter on the resident GPU
/// path. The renderer and bake builder share this binder so frame selection,
/// source clocks, deterministic alpha randoms, and source-layer transforms stay
/// identical across live and baked particles.
pub(crate) fn bind_resident_precomp_states_cancelable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    states: Vec<ParticleState>,
    render_size: [u32; 2],
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<ParticleState>, String> {
    if cancelled() {
        return Err("Precomposition emitter was cancelled".into());
    }
    if states.is_empty() {
        return Ok(states);
    }
    let (source_layer, source) = precomp_binding_source(doc, target_layer_id, effect)?;
    let policy = effect
        .emitter_source
        .as_ref()
        .and_then(|binding| binding.precomp_frame)
        .ok_or_else(|| "Precomposition emitter frame policy is missing".to_owned())?;
    let mut grouped: std::collections::BTreeMap<(i64, i64), Vec<usize>> =
        std::collections::BTreeMap::new();
    for (index, state) in states.iter().enumerate() {
        if cancelled() {
            return Err("Precomposition emitter was cancelled".into());
        }
        if let Some(time) = precomp_sample_time(source_layer, source, policy, state.birth_time)? {
            grouped.entry((time.num, time.den)).or_default().push(index);
        }
    }
    if grouped.len() > MAX_PRECOMP_SOURCE_FRAMES {
        return Err("Precomposition emitter exceeds the 64 unique-frame limit".into());
    }
    let source_pixels = usize::try_from(source.width)
        .ok()
        .and_then(|width| {
            usize::try_from(source.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|pixels| *pixels > 0 && *pixels <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Precomposition emitter source exceeds the pixel budget".to_owned())?;
    let aggregate_pixels = source_pixels
        .checked_mul(grouped.len())
        .filter(|pixels| *pixels <= MAX_PRECOMP_SOURCE_PIXELS)
        .ok_or_else(|| {
            "Precomposition emitter exceeds the 32-million-pixel work budget".to_owned()
        })?;
    let decoded_bytes = source_pixels
        .checked_mul(std::mem::size_of::<[f32; 4]>())
        .ok_or_else(|| "Precomposition emitter source byte count overflow".to_owned())?;
    if decoded_bytes > 128 * 1024 * 1024 || aggregate_pixels > MAX_PRECOMP_SOURCE_PIXELS {
        return Err("Precomposition emitter exceeds the decoded-frame budget".into());
    }

    let mut child = doc.clone();
    child.active_composition = Some(source.id.clone());
    let mut resolved = vec![None; states.len()];
    for ((numerator, denominator), indices) in grouped {
        if cancelled() {
            return Err("Precomposition emitter was cancelled".into());
        }
        let source_time = Time::new(numerator, denominator)
            .map_err(|_| "Precomposition emitter time is invalid".to_owned())?;
        let frame =
            crate::render::at_time_gpu_depth_cancelable(&child, source_time, depth + 1, cancelled)
                .map_err(|error| format!("Precomposition emitter frame failed: {error}"))?;
        if [frame.width(), frame.height()] != [source.width, source.height] {
            return Err("Precomposition emitter frame dimensions changed".into());
        }
        let randoms = indices
            .iter()
            .map(|index| crate::particle_core::property_unit(states[*index].id, ALPHA_CHANNEL))
            .collect::<Vec<_>>();
        let Some(selected) = crate::gpu_particle_cdf::select_frame(&frame, &randoms, cancelled)
            .map_err(|error| {
                format!(
                    "Precomposition emitter alpha selection failed: {}",
                    error.message
                )
            })?
        else {
            // A transparent frame skips births without changing particle IDs.
            continue;
        };
        let mut group_states = indices
            .iter()
            .map(|index| states[*index])
            .collect::<Vec<_>>();
        bind_resident_precomp_indices(ResidentPrecompBindRequest {
            doc,
            target_layer_id,
            effect,
            states: &mut group_states,
            render_size,
            source_size: [source.width, source.height],
            indices: &selected,
        })?;
        for (index, state) in indices.into_iter().zip(group_states) {
            if cancelled() {
                return Err("Precomposition emitter was cancelled".into());
            }
            resolved[index] = Some(state);
        }
    }
    Ok(resolved.into_iter().flatten().collect())
}

pub(crate) fn precomp_sample_time(
    source_layer: &Layer,
    source: &crate::document::Composition,
    policy: crate::document::ParticleEmitterFramePolicy,
    birth_time: Time,
) -> Result<Option<Time>, String> {
    let time = match policy {
        crate::document::ParticleEmitterFramePolicy::Fixed { frame } => Time::wide(
            i128::from(frame) * i128::from(source.fps.den),
            i128::from(source.fps.num),
        )
        .map_err(|_| "Fixed precomposition emitter frame is invalid".to_owned())?,
        crate::document::ParticleEmitterFramePolicy::SourceTimeAtBirth => {
            crate::evaluate::source_time(source_layer, birth_time)
                .map_err(|_| "Precomposition emitter time mapping is invalid".to_owned())?
        }
    };
    if time.num < 0 || !time.compare(source.duration).is_lt() {
        return Ok(None);
    }
    Ok(Some(time))
}

/// Generate deterministic particle states for the resident precomposition
/// alpha sampler without resolving source pixels on the CPU. The ordinary
/// `states_at_cancelable` path remains the CPU reference and continues to
/// apply the legacy source binding itself.
pub(crate) fn unbound_precomp_states_at_cancelable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<ParticleState>, String> {
    if cancelled() {
        return Err("Precomposition emitter was cancelled".into());
    }
    if effect.kind != "particles" || !effect.enabled {
        return Err("Precomposition emitter requires an enabled Particle System".into());
    }
    let binding = effect
        .emitter_source
        .as_ref()
        .filter(|binding| binding.precomp_frame.is_some())
        .ok_or_else(|| "Precomposition emitter frame policy is missing".to_owned())?;
    precomp_binding_source(doc, target_layer_id, effect)?;

    // A frozen bake already contains source-bound initial positions. Loading
    // those scalar states does not inspect or convert source pixels.
    if effect
        .simulation_bake
        .as_ref()
        .is_some_and(|reference| reference.frozen)
    {
        return states_at_cancelable(
            doc,
            target_layer_id,
            effect,
            width,
            height,
            time,
            0,
            cancelled,
        );
    }
    if matches!(
        binding.sampling,
        crate::document::ParticleEmitterSampling::OnePerEligiblePixel { .. }
    ) {
        return Err("One-per-pixel sampling currently requires a direct image source".into());
    }

    let system = crate::effects::particle_system_for_effect(effect, width, height)
        .map_err(|failure| failure.to_string())?;
    let states = if crate::effects::particle_system_version(effect) == 2 {
        system
            .sample_at_with_birth_snapshots(
                time,
                crate::effects::particle_lifetime_envelope(effect)
                    .map_err(|failure| failure.to_string())?,
                None,
                |id, birth| {
                    crate::effects::particle_birth_state_v2(effect, width, height, id, birth)
                },
            )
            .map_err(|failure| failure.to_string())?
            .particles
    } else {
        system
            .sample_at(time, None)
            .map_err(|failure| failure.to_string())?
            .particles
    };
    if cancelled() {
        return Err("Precomposition emitter was cancelled".into());
    }
    Ok(states)
}

fn precomp_alpha_indices(
    image: &crate::render::Image,
    randoms: &[f64],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<usize>>, String> {
    let count = usize::try_from(image.width)
        .ok()
        .and_then(|width| {
            usize::try_from(image.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|count| *count > 0 && *count <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Precomposition emitter source exceeds the pixel budget".to_owned())?;
    if image.pixels.len() != count {
        return Err("Precomposition emitter pixels are invalid".into());
    }
    crate::gpu_particle_cdf::select_rgba32f(
        image.width,
        image.height,
        &image.pixels,
        randoms,
        cancelled,
    )
    .map_err(|error| error.to_string())
}

fn bind_precomp_states(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    mut states: Vec<ParticleState>,
    render_size: [u32; 2],
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<ParticleState>, String> {
    if states.is_empty() {
        return Ok(states);
    }
    let (source_layer, source) = precomp_binding_source(doc, target_layer_id, effect)?;
    let policy = effect
        .emitter_source
        .as_ref()
        .and_then(|binding| binding.precomp_frame)
        .ok_or_else(|| "Precomposition emitter frame policy is missing".to_owned())?;
    let mut grouped: std::collections::BTreeMap<(i64, i64), Vec<usize>> =
        std::collections::BTreeMap::new();
    for (index, state) in states.iter().enumerate() {
        if cancelled() {
            return Err("Precomposition emitter was cancelled".into());
        }
        if let Some(time) = precomp_sample_time(source_layer, source, policy, state.birth_time)? {
            grouped.entry((time.num, time.den)).or_default().push(index);
        }
    }
    if grouped.len() > MAX_PRECOMP_SOURCE_FRAMES {
        return Err("Precomposition emitter exceeds the 64 unique-frame limit".into());
    }
    let source_pixels = usize::try_from(source.width)
        .ok()
        .and_then(|width| {
            usize::try_from(source.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .filter(|pixels| *pixels > 0 && *pixels <= MAX_SOURCE_PIXELS)
        .ok_or_else(|| "Precomposition emitter source exceeds the pixel budget".to_owned())?;
    let aggregate_pixels = source_pixels
        .checked_mul(grouped.len())
        .filter(|pixels| *pixels <= MAX_PRECOMP_SOURCE_PIXELS)
        .ok_or_else(|| {
            "Precomposition emitter exceeds the 32-million-pixel work budget".to_owned()
        })?;
    let decoded_bytes = source_pixels
        .checked_mul(std::mem::size_of::<[f32; 4]>())
        .ok_or_else(|| "Precomposition emitter source byte count overflow".to_owned())?;
    if decoded_bytes > 128 * 1024 * 1024 || aggregate_pixels > MAX_PRECOMP_SOURCE_PIXELS {
        return Err("Precomposition emitter exceeds the decoded-frame budget".into());
    }
    let mut child = doc.clone();
    child.active_composition = Some(source.id.clone());
    let mut keep = vec![false; states.len()];
    for ((numerator, denominator), indices) in grouped {
        if cancelled() {
            return Err("Precomposition emitter was cancelled".into());
        }
        let source_time = Time::new(numerator, denominator)
            .map_err(|_| "Precomposition emitter time is invalid".to_owned())?;
        let rendered =
            crate::render::at_time_inner_cancelable(&child, source_time, depth + 1, cancelled)
                .map_err(|error| format!("Precomposition emitter frame failed: {error}"))?;
        if rendered.width != source.width || rendered.height != source.height {
            return Err("Precomposition emitter frame dimensions changed".into());
        }
        let randoms = indices
            .iter()
            .map(|index| crate::particle_core::property_unit(states[*index].id, ALPHA_CHANNEL))
            .collect::<Vec<_>>();
        let Some(selected) = precomp_alpha_indices(&rendered, &randoms, cancelled)? else {
            // A transparent source frame omits only its births. Particle IDs
            // and ordinals on all other source frames remain unchanged.
            continue;
        };
        let mut group_states = indices
            .iter()
            .map(|index| states[*index])
            .collect::<Vec<_>>();
        bind_states_with_indices(
            doc,
            source_layer,
            &mut group_states,
            render_size,
            source.width,
            source.height,
            &selected,
        )?;
        for (index, updated) in indices.into_iter().zip(group_states) {
            if cancelled() {
                return Err("Precomposition emitter was cancelled".into());
            }
            states[index] = updated;
            keep[index] = true;
        }
    }
    Ok(states
        .into_iter()
        .zip(keep)
        .filter_map(|(state, keep)| keep.then_some(state))
        .collect())
}

/// Resolve deterministic CPU-reference states for headless callers.
pub fn states_at(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
) -> Result<Vec<ParticleState>, String> {
    states_at_reference_cancelable(
        doc,
        target_layer_id,
        effect,
        width,
        height,
        time,
        0,
        &|| false,
    )
}

/// Explicit CPU reference path for image-source sampling. Interactive GPU
/// rendering uses `states_at_cancelable` and its resident typed-alpha path.
#[expect(
    clippy::too_many_arguments,
    reason = "Keep the public CPU-reference signature aligned with the sibling cancelable particle-state API for caller compatibility"
)]
pub fn states_at_reference_cancelable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<ParticleState>, String> {
    states_at_with_image_sampling(
        doc,
        target_layer_id,
        effect,
        width,
        height,
        time,
        depth,
        cancelled,
        false,
    )
}

#[allow(clippy::too_many_arguments)] // Mirrors the context/depth/cancellation parameters used by rendering.
pub fn states_at_cancelable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<ParticleState>, String> {
    states_at_with_image_sampling(
        doc,
        target_layer_id,
        effect,
        width,
        height,
        time,
        depth,
        cancelled,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn states_at_with_image_sampling(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
    gpu_image_sampling: bool,
) -> Result<Vec<ParticleState>, String> {
    if cancelled() {
        return Err("Image emitter was cancelled".into());
    }
    if effect.kind != "particles" || !effect.enabled || effect.emitter_source.is_none() {
        return Err("Image emitter requires an enabled Particle System".into());
    }
    if let Some(reference) = effect
        .simulation_bake
        .as_ref()
        .filter(|reference| reference.frozen)
    {
        let expected_binding = binding_fingerprint_sha256(doc, target_layer_id, effect)?;
        if reference.binding_fingerprint_sha256.as_deref() != Some(&expected_binding) {
            return Err("Frozen Image emitter bake is stale".into());
        }
        crate::particle_bake::validate_reference_for_effect(
            effect,
            reference.width,
            reference.height,
            reference,
        )
        .map_err(|_| "Frozen Image emitter bake is invalid".to_owned())?;
        let start = frame_time(reference.start_frame, reference.fps)?;
        let end = frame_time(reference.end_frame_exclusive, reference.fps)?;
        if time.compare(start).is_lt() || time.compare(end).is_ge() {
            return Err("Frozen Image emitter bake does not cover this frame".into());
        }
        let scale_x = width as f64 / reference.width as f64;
        let scale_y = height as f64 / reference.height as f64;
        if !scale_x.is_finite() || scale_x <= 0.0 || (scale_x - scale_y).abs() > 1e-6 {
            return Err("Frozen Image emitter scale is incompatible".into());
        }
        let bake = crate::particle_bake::load_resolved_reference(reference)
            .map_err(|_| "Frozen Image emitter bake is invalid".to_owned())?;
        return bake
            .states
            .iter()
            .copied()
            .filter_map(|mut state| {
                state.initial_position[0] *= scale_x;
                state.initial_position[1] *= scale_y;
                state.velocity[0] *= scale_x;
                state.velocity[1] *= scale_y;
                match state.sample_at(time) {
                    Ok(Some(_)) => Some(Ok(state)),
                    Ok(None) => None,
                    Err(error) => Some(Err(error)),
                }
            })
            .collect::<Result<Vec<_>, ParticleError>>()
            .map_err(|error| error.to_string());
    }
    let mut system = crate::effects::particle_system_for_effect(effect, width, height)
        .map_err(|error| error.to_string())?;
    let literal_pixels = match effect
        .emitter_source
        .as_ref()
        .map(|binding| binding.sampling)
    {
        Some(crate::document::ParticleEmitterSampling::OnePerEligiblePixel { alpha_threshold }) => {
            if effect
                .emitter_source
                .as_ref()
                .is_some_and(|binding| binding.precomp_frame.is_some())
            {
                return Err(
                    "One-per-pixel sampling currently requires a direct image source".into(),
                );
            }
            if system.continuous.is_some() || system.bursts.len() != 1 {
                return Err("One-per-pixel sampling requires a single burst".into());
            }
            let birth_time = system.bursts[0].time;
            let (source, asset) = binding_source(doc, target_layer_id, effect)?;
            let (source_width, source_height, indices) = if gpu_image_sampling {
                eligible_pixel_indices(asset, birth_time, alpha_threshold, cancelled)?
            } else {
                eligible_pixel_indices_reference(asset, birth_time, alpha_threshold, cancelled)?
            };
            system.bursts[0].count = u32::try_from(indices.len())
                .map_err(|_| "One-per-pixel particle count exceeds the limit".to_owned())?;
            Some((source, source_width, source_height, indices))
        }
        _ => None,
    };
    let frame = if crate::effects::particle_system_version(effect) == 2 {
        system
            .sample_at_with_birth_snapshots(
                time,
                crate::effects::particle_lifetime_envelope(effect)
                    .map_err(|error| error.to_string())?,
                None,
                |id, birth| {
                    crate::effects::particle_birth_state_v2(effect, width, height, id, birth)
                },
            )
            .map_err(|error| error.to_string())?
    } else {
        system
            .sample_at(time, None)
            .map_err(|error| error.to_string())?
    };
    let states = frame.particles;
    if let Some((source, source_width, source_height, indices)) = literal_pixels {
        let mut states = states;
        bind_states_to_pixel_indices(
            doc,
            source,
            &mut states,
            [width, height],
            source_width,
            source_height,
            &indices,
        )?;
        return Ok(states);
    }
    if effect
        .emitter_source
        .as_ref()
        .is_some_and(|binding| binding.precomp_frame.is_some())
    {
        return bind_precomp_states(
            doc,
            target_layer_id,
            effect,
            states,
            [width, height],
            depth,
            cancelled,
        );
    }
    let mut states = states;
    if !states.is_empty() {
        let (source, asset) = binding_source(doc, target_layer_id, effect)?;
        let randoms = states
            .iter()
            .map(|state| crate::particle_core::property_unit(state.id, ALPHA_CHANNEL))
            .collect::<Vec<_>>();
        let (source_width, source_height, indices) = if gpu_image_sampling {
            alpha_sample_indices(asset, time, &randoms, cancelled)?
        } else {
            alpha_sample_indices_reference(asset, time, &randoms, cancelled)?
        };
        bind_states_with_indices(
            doc,
            source,
            &mut states,
            [width, height],
            source_width,
            source_height,
            &indices,
        )?;
    }
    Ok(states)
}

pub fn positions_at(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
) -> Result<Vec<[f64; 2]>, String> {
    positions_at_cancelable(
        doc,
        target_layer_id,
        effect,
        width,
        height,
        time,
        0,
        &|| false,
    )
}

#[allow(clippy::too_many_arguments)] // Mirrors the context/depth/cancellation parameters used by rendering.
pub fn positions_at_cancelable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<[f64; 2]>, String> {
    states_at_cancelable(
        doc,
        target_layer_id,
        effect,
        width,
        height,
        time,
        depth,
        cancelled,
    )?
    .iter()
    .map(|state| {
        state
            .sample_at(time)
            .map_err(|error| error.to_string())?
            .map(|sample| sample.position)
            .ok_or_else(|| "Image emitter returned a dead particle".into())
    })
    .collect()
}

#[allow(clippy::too_many_arguments)] // Mirrors the sibling doc-aware Curve bake API.
pub fn build_bake_cancellable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(crate::particle_bake::ParticleBake, String), String> {
    build_bake_cancellable_impl(
        doc,
        target_layer_id,
        effect,
        width,
        height,
        fps,
        start_frame,
        end_frame_exclusive,
        cancelled,
        false,
        true,
    )
}

/// CPU-only direct-image bake oracle for headless tests and reference tools.
/// Interactive Studio baking uses `build_bake_cancellable`, which samples
/// decoded image pixels through the GPU thumbnail/CDF path.
#[allow(clippy::too_many_arguments)]
pub fn build_bake_reference_cancellable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(crate::particle_bake::ParticleBake, String), String> {
    build_bake_cancellable_impl(
        doc,
        target_layer_id,
        effect,
        width,
        height,
        fps,
        start_frame,
        end_frame_exclusive,
        cancelled,
        false,
        false,
    )
}

/// Production bake entrypoint for precomposition-backed Image emitters. The
/// simulation remains CPU scalar work, while source rendering, alpha CDF, and
/// binding reuse the same resident GPU path as live sprite evaluation.
#[allow(clippy::too_many_arguments)]
pub fn build_bake_gpu_cancellable(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(crate::particle_bake::ParticleBake, String), String> {
    if effect
        .emitter_source
        .as_ref()
        .is_none_or(|binding| binding.precomp_frame.is_none())
    {
        return Err("GPU Image emitter bake requires a precomposition source".into());
    }
    build_bake_cancellable_impl(
        doc,
        target_layer_id,
        effect,
        width,
        height,
        fps,
        start_frame,
        end_frame_exclusive,
        cancelled,
        true,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_bake_cancellable_impl(
    doc: &Document,
    target_layer_id: &str,
    effect: &Effect,
    width: u32,
    height: u32,
    fps: Time,
    start_frame: i64,
    end_frame_exclusive: i64,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
    resident_precomp: bool,
    gpu_image_sampling: bool,
) -> Result<(crate::particle_bake::ParticleBake, String), String> {
    if effect.kind != "particles" || effect.emitter_source.is_none() {
        return Err("Particle emitter bake requires an enabled Particle System".into());
    }
    let binding_hash = binding_fingerprint_sha256(doc, target_layer_id, effect)?;
    let mut system = crate::effects::particle_system_for_effect(effect, width, height)
        .map_err(|error| error.to_string())?;
    let literal_pixels = match effect
        .emitter_source
        .as_ref()
        .map(|binding| binding.sampling)
    {
        Some(crate::document::ParticleEmitterSampling::OnePerEligiblePixel { alpha_threshold }) => {
            if effect
                .emitter_source
                .as_ref()
                .is_some_and(|binding| binding.precomp_frame.is_some())
            {
                return Err(
                    "One-per-pixel sampling currently requires a direct image source".into(),
                );
            }
            if system.continuous.is_some() || system.bursts.len() != 1 {
                return Err("One-per-pixel sampling requires a single burst".into());
            }
            let birth_time = system.bursts[0].time;
            let (source, asset) = binding_source(doc, target_layer_id, effect)?;
            let cancelled_fn =
                || cancelled.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed));
            let (source_width, source_height, indices) = if gpu_image_sampling {
                eligible_pixel_indices(asset, birth_time, alpha_threshold, &cancelled_fn)?
            } else {
                eligible_pixel_indices_reference(asset, birth_time, alpha_threshold, &cancelled_fn)?
            };
            system.bursts[0].count = u32::try_from(indices.len())
                .map_err(|_| "One-per-pixel particle count exceeds the limit".to_owned())?;
            Some((source, source_width, source_height, indices))
        }
        _ => None,
    };
    let start = Time::wide(
        i128::from(start_frame) * i128::from(fps.den),
        i128::from(fps.num),
    )
    .map_err(|_| "Image emitter bake start is invalid".to_owned())?;
    let end = Time::wide(
        i128::from(end_frame_exclusive) * i128::from(fps.den),
        i128::from(fps.num),
    )
    .map_err(|_| "Image emitter bake end is invalid".to_owned())?;
    if start_frame < 0 || end_frame_exclusive <= start_frame {
        return Err("Image emitter bake range is invalid".into());
    }
    let version = crate::effects::particle_system_version(effect);
    let algorithm_version = match version {
        1 => {
            if [
                "emitter_shape",
                "emission_mode",
                "rate",
                "start_time",
                "end_time",
                "burst_count",
                "burst_time",
                "emitter_x",
                "emitter_y",
                "emitter_width",
                "emitter_height",
                "velocity_x",
                "velocity_y",
                "lifetime",
                "seed",
            ]
            .iter()
            .any(|key| effect.animation.contains_key(*key))
            {
                return Err("Image v1 bake requires unanimated simulation settings".into());
            }
            crate::particle_bake::ALGORITHM_VERSION
        }
        2 => crate::particle_bake::ALGORITHM_VERSION_BIRTH_SNAPSHOT,
        _ => return Err("Image emitter requires Particle System version 1 or 2".into()),
    };
    let mut states = if version == 2 {
        system
            .birth_states_in_range_with_snapshots(
                start,
                end,
                crate::effects::particle_lifetime_envelope(effect)
                    .map_err(|error| error.to_string())?,
                cancelled,
                |id, birth| {
                    crate::effects::particle_birth_state_v2(effect, width, height, id, birth)
                },
            )
            .map_err(|error| error.to_string())?
    } else {
        system
            .birth_states_in_range(start, end, cancelled)
            .map_err(|error| error.to_string())?
    };
    let cancelled_fn =
        || cancelled.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed));
    if effect
        .emitter_source
        .as_ref()
        .is_some_and(|binding| binding.precomp_frame.is_some())
    {
        states = if resident_precomp {
            bind_resident_precomp_states_cancelable(
                doc,
                target_layer_id,
                effect,
                states,
                [width, height],
                0,
                &cancelled_fn,
            )?
        } else {
            bind_precomp_states(
                doc,
                target_layer_id,
                effect,
                states,
                [width, height],
                0,
                &cancelled_fn,
            )?
        };
    } else if let Some((source, source_width, source_height, indices)) = literal_pixels {
        for state in &mut states {
            if cancelled.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err("Image emitter bake was cancelled".into());
            }
            bind_states_to_pixel_indices(
                doc,
                source,
                std::slice::from_mut(state),
                [width, height],
                source_width,
                source_height,
                &indices,
            )?;
        }
    } else {
        // Image alpha is static; source ancestry is sampled at each birth.
        let (source, asset) = binding_source(doc, target_layer_id, effect)?;
        let randoms = states
            .iter()
            .map(|state| crate::particle_core::property_unit(state.id, ALPHA_CHANNEL))
            .collect::<Vec<_>>();
        let (source_width, source_height, indices) = if gpu_image_sampling {
            alpha_sample_indices(asset, start, &randoms, &cancelled_fn)?
        } else {
            alpha_sample_indices_reference(asset, start, &randoms, &cancelled_fn)?
        };
        if cancelled_fn() {
            return Err("Image emitter bake was cancelled".into());
        }
        bind_states_with_indices(
            doc,
            source,
            &mut states,
            [width, height],
            source_width,
            source_height,
            &indices,
        )?;
    }
    let fingerprint = match algorithm_version {
        crate::particle_bake::ALGORITHM_VERSION => crate::particle_bake::fingerprint_v1(
            effect,
            width,
            height,
            fps,
            start_frame,
            end_frame_exclusive,
        ),
        _ => crate::particle_bake::fingerprint_v2(
            effect,
            width,
            height,
            fps,
            start_frame,
            end_frame_exclusive,
        ),
    }
    .map_err(|error| error.to_string())?;
    let bake = crate::particle_bake::ParticleBake {
        algorithm_version,
        start_frame,
        end_frame_exclusive,
        fps,
        width,
        height,
        fingerprint,
        states,
    };
    bake.validate().map_err(|error| error.to_string())?;
    Ok((bake, binding_hash))
}

fn frame_time(frame: i64, fps: Time) -> Result<Time, String> {
    Time::wide(i128::from(frame) * i128::from(fps.den), i128::from(fps.num))
        .map_err(|_| "Image emitter frame time is invalid".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{ParticleEmitterSampling, ParticleEmitterSource, ProjectItem};
    use std::sync::atomic::{AtomicU64, Ordering};

    mod raw_gpu_tests;

    static NEXT: AtomicU64 = AtomicU64::new(1);

    fn image_doc(alpha: [u8; 2]) -> (Document, std::path::PathBuf) {
        let mut doc: Document = serde_json::from_str(include_str!(
            "../examples/particle-system-v1-demo.aetherflow.json"
        ))
        .unwrap();
        doc.required_features
            .push("particle-image-emitter.v1".into());
        doc.required_features.push("project-items.v1".into());
        doc.required_features.push("media-sources.v1".into());
        let root = std::env::temp_dir().join(format!(
            "afs-particle-image-emitter-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("alpha.png");
        let mut image = image::RgbaImage::new(2, 1);
        image.put_pixel(0, 0, image::Rgba([255, 32, 0, alpha[0]]));
        image.put_pixel(1, 0, image::Rgba([0, 32, 255, alpha[1]]));
        image.save(&path).unwrap();
        doc.assets.push(ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.to_string_lossy().into_owned()),
            duration: None,
            id: "source-image".into(),
            name: "Source Image".into(),
            kind: "image".into(),
            size: [2.0, 1.0],
            color_linear: [1.0; 4],
        });
        let mut source = doc.composition().layers[0].clone();
        source.id = "image-source-layer".into();
        source.name = "Image Source".into();
        source.kind = "solid".into();
        source.source = Some("source-image".into());
        source.effects.clear();
        source.position = [0.0, 0.0];
        source.size = [100.0, 100.0];
        let composition = doc.composition_mut();
        composition.layer_order.push(source.id.clone());
        composition.layers.push(source);
        let target = composition
            .layers
            .iter_mut()
            .find(|layer| layer.id == "solid-blue")
            .unwrap();
        let effect = &mut target.effects[0];
        effect.params.insert("particle_system_version".into(), 1.0);
        effect.params.insert("emission_mode".into(), 1.0);
        effect.params.insert("burst_count".into(), 12.0);
        effect.params.insert("burst_time".into(), 0.0);
        effect.params.insert("lifetime".into(), 5.0);
        effect.params.insert("velocity_x".into(), 0.0);
        effect.params.insert("velocity_y".into(), 0.0);
        effect.params.insert("emitter_shape".into(), 3.0);
        effect.curve_emitter = None;
        effect.emitter_source = Some(ParticleEmitterSource {
            source_layer_id: "image-source-layer".into(),
            sampling: ParticleEmitterSampling::AlphaWeighted,
            precomp_frame: None,
        });
        (doc, root)
    }

    #[test]
    fn image_emitter_cancellation_precedes_source_access() {
        let asset = ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some("/this/source/does/not/exist.png".into()),
            duration: None,
            id: "cancel-source".into(),
            name: "Canceled source".into(),
            kind: "image".into(),
            size: [1.0, 1.0],
            color_linear: [1.0; 4],
        };
        let error =
            alpha_sample_indices(&asset, Time::new(0, 1).unwrap(), &[0.5], &|| true).unwrap_err();
        assert!(error.contains("cancel"), "unexpected error: {error}");
    }

    #[test]
    #[ignore = "requires host GPU; verifies immutable source identity and explicit cache purge"]
    fn native_weighted_image_cache_invalidates_replaced_source() {
        let (_, root) = image_doc([255, 0]);
        let path = root.join("alpha.png");
        crate::gpu_particle_pixels::clear_weighted_source_cache().unwrap();
        let before = crate::gpu_particle_pixels::weighted_source_cache_stats().unwrap();
        let asset = ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.to_string_lossy().into_owned()),
            duration: None,
            id: "cache-identity-source".into(),
            name: "Cache identity source".into(),
            kind: "image".into(),
            size: [2.0, 1.0],
            color_linear: [1.0; 4],
        };
        let time = Time::new(0, 1).unwrap();
        let first = alpha_sample_indices(&asset, time, &[0.5], &|| false).unwrap();
        assert_eq!(first.2, [0]);
        image::RgbaImage::from_fn(2, 1, |x, _| {
            image::Rgba([x as u8, 0, 0, if x == 0 { 0 } else { 255 }])
        })
        .save(&path)
        .unwrap();
        let replaced = alpha_sample_indices(&asset, time, &[0.5], &|| false).unwrap();
        assert_eq!(
            replaced.2,
            [1],
            "replacement bytes must not reuse stale CDF data"
        );
        let after = crate::gpu_particle_pixels::weighted_source_cache_stats().unwrap();
        assert_eq!(
            after.0 - before.0,
            0,
            "no cache lookup should precede each decode miss"
        );
        assert_eq!(
            after.1 - before.1,
            2,
            "both source identities should build independently"
        );
        crate::gpu_particle_pixels::purge_weighted_source_cache_for_path(path.to_str().unwrap())
            .unwrap();
        assert_eq!(
            crate::gpu_particle_pixels::weighted_source_cache_stats()
                .unwrap()
                .3,
            0,
            "source-specific purge should drop retained entries",
        );
        let rebuilt = alpha_sample_indices(&asset, time, &[0.5], &|| false).unwrap();
        assert_eq!(rebuilt.2, [1]);
        let before_production_purge =
            crate::gpu_particle_pixels::weighted_source_cache_stats().unwrap();
        assert_eq!(before_production_purge.3, 1);
        assert!(before_production_purge.2 > 0);
        crate::media::purge_caches();
        let after_production_purge =
            crate::gpu_particle_pixels::weighted_source_cache_stats().unwrap();
        assert_eq!(after_production_purge.3, 0);
        assert_eq!(after_production_purge.2, 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn precomp_doc() -> Document {
        let mut doc: Document = serde_json::from_str(include_str!(
            "../examples/particle-system-v1-demo.aetherflow.json"
        ))
        .unwrap();
        doc.required_features
            .push("particle-precomp-emitter.v1".into());
        doc.required_features
            .push("particle-image-emitter.v1".into());
        doc.required_features
            .push("composition-instances.v1".into());
        let main = doc.compositions[0].clone();
        let mut source = main.clone();
        source.id = "precomp-source".into();
        source.name = "Emitter Source".into();
        source.layers.clear();
        source.layer_order.clear();
        let mut source_layer = main.layers[0].clone();
        source_layer.id = "precomp-solid".into();
        source_layer.name = "Opaque Source".into();
        source_layer.kind = "solid".into();
        source_layer.effects.clear();
        source_layer.color_linear = [1.0, 1.0, 1.0, 1.0];
        source.layers.push(source_layer.clone());
        source.layer_order.push(source_layer.id.clone());
        doc.compositions.push(source);

        let target = &mut doc.compositions[0];
        let mut precomp_layer = target.layers[0].clone();
        precomp_layer.id = "emitter-precomp-layer".into();
        precomp_layer.name = "Emitter Precomp".into();
        precomp_layer.kind = "solid".into();
        precomp_layer.source = Some("precomp-source".into());
        precomp_layer.visible = false;
        precomp_layer.effects.clear();
        target.layers.push(precomp_layer);
        target.layer_order.push("emitter-precomp-layer".into());

        let effect = &mut target.layers[0].effects[0];
        effect.emitter_source = Some(ParticleEmitterSource {
            source_layer_id: "emitter-precomp-layer".into(),
            sampling: ParticleEmitterSampling::AlphaWeighted,
            precomp_frame: Some(crate::document::ParticleEmitterFramePolicy::Fixed { frame: 0 }),
        });
        effect.params.insert("emission_mode".into(), 1.0);
        effect.params.insert("emitter_shape".into(), 3.0);
        effect.params.insert("burst_count".into(), 4.0);
        effect.params.insert("burst_time".into(), 0.0);
        effect.params.insert("lifetime".into(), 3.0);
        doc
    }

    #[test]
    fn precomp_emitter_fixed_frame_live_bake_and_graph_fingerprint() {
        assert!(
            serde_json::from_str::<crate::document::ParticleEmitterFramePolicy>(
                r#"{"mode":"fixed","frame":0,"fram":12}"#
            )
            .is_err()
        );
        let doc = precomp_doc();
        assert!(doc.validate().is_ok(), "{:?}", doc.validate());
        let serialized = serde_json::to_vec(&doc).unwrap();
        let reopened: Document = serde_json::from_slice(&serialized).unwrap();
        assert_eq!(reopened, doc);
        let effect = &doc.composition().layers[0].effects[0];
        let live = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(live.len(), 4);
        for state in &live {
            assert!(state.initial_position[0].is_finite());
            assert!(state.initial_position[1].is_finite());
            assert!((0.0..960.0).contains(&state.initial_position[0]));
            assert!((0.0..540.0).contains(&state.initial_position[1]));
        }
        let (bake, fingerprint) = build_bake_cancellable(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(24, 1).unwrap(),
            0,
            1,
            None,
        )
        .unwrap();
        assert_eq!(bake.states, live);
        assert_eq!(
            fingerprint,
            binding_fingerprint_sha256(&doc, "solid-blue", effect).unwrap()
        );

        let mut graph_changed = doc.clone();
        crate::node_graph::store_for_composition(
            &mut graph_changed,
            "precomp-source",
            &crate::node_graph::Graph {
                enabled: true,
                nodes: vec![],
            },
        );
        let changed_effect = &graph_changed.composition().layers[0].effects[0];
        assert_ne!(
            fingerprint,
            binding_fingerprint_sha256(&graph_changed, "solid-blue", changed_effect).unwrap()
        );

        let mut invalid = doc.clone();
        invalid.composition_mut().layers[0].effects[0]
            .emitter_source
            .as_mut()
            .unwrap()
            .precomp_frame = Some(crate::document::ParticleEmitterFramePolicy::Fixed { frame: 96 });
        assert_eq!(invalid.validate().unwrap_err().code, "INVALID_VALUE");
        let mut missing_feature = doc;
        missing_feature
            .required_features
            .retain(|feature| feature != "particle-precomp-emitter.v1");
        assert_eq!(
            missing_feature.validate().unwrap_err().code,
            "MISSING_FEATURE"
        );
    }

    #[test]
    #[ignore = "requires host GPU; verifies precomposition bake stays resident through alpha selection"]
    fn native_precomp_bake_uses_resident_gpu_cdf_and_matches_cpu_reference() {
        let doc = precomp_doc();
        let effect = &doc.composition().layers[0].effects[0];
        let fps = Time::new(24, 1).unwrap();
        let (cpu, cpu_binding) =
            build_bake_cancellable(&doc, "solid-blue", effect, 960, 540, fps, 0, 1, None).unwrap();
        crate::render::reset_cpu_pixel_path_counters();
        let (gpu, gpu_binding) =
            build_bake_gpu_cancellable(&doc, "solid-blue", effect, 960, 540, fps, 0, 1, None)
                .unwrap();
        assert_eq!(gpu_binding, cpu_binding);
        assert_eq!(gpu.algorithm_version, cpu.algorithm_version);
        assert_eq!(gpu.start_frame, cpu.start_frame);
        assert_eq!(gpu.end_frame_exclusive, cpu.end_frame_exclusive);
        assert_eq!(gpu.fps, cpu.fps);
        assert_eq!(gpu.states, cpu.states);
        assert_eq!(gpu.fingerprint, cpu.fingerprint);
        assert_eq!(
            crate::render::cpu_pixel_path_counters().reference_render_calls,
            0,
            "resident precomposition bake must not invoke the CPU reference renderer"
        );
    }

    #[test]
    #[ignore = "requires host GPU; checks source-time groups, parent transforms, transparent IDs and bake roundtrip"]
    fn native_precomp_bake_source_time_groups_match_cpu_and_roundtrip_cache() {
        let mut doc = precomp_doc();
        doc.composition_mut().width = 16;
        doc.composition_mut().height = 12;
        let source_index = doc
            .compositions
            .iter()
            .position(|composition| composition.id == "precomp-source")
            .unwrap();
        doc.compositions[source_index].width = 16;
        doc.compositions[source_index].height = 12;
        doc.compositions[source_index].duration = Time::new(2, 1).unwrap();
        doc.compositions[source_index].fps = Time::new(24, 1).unwrap();
        let mut parent = doc.compositions[source_index].layers[0].clone();
        parent.id = "precomp-parent-null".into();
        parent.name = "Source parent transform".into();
        parent.kind = "null".into();
        parent.source = None;
        parent.visible = false;
        parent.position = [3.0, 2.0];
        parent.transform = crate::document::Transform {
            rotation: 12.0,
            scale: [1.1, 0.9],
            anchor: [0.0, 0.0],
        };
        doc.compositions[source_index].layers.push(parent);
        doc.compositions[source_index]
            .layer_order
            .push("precomp-parent-null".into());
        crate::editor::feature(&mut doc, "null-items.v1");
        crate::editor::feature(&mut doc, "transform-2d.v1");
        doc.compositions[source_index].layers[0].position = [2.0, 1.0];
        doc.compositions[source_index].layers[0].tracks.push(
            serde_json::from_value(serde_json::json!({
                "property": "opacity",
                "interpolation": "linear",
                "keys": [
                    { "time": { "num": 0, "den": 1 }, "value": 0.0 },
                    { "time": { "num": 2, "den": 1 }, "value": 1.0 }
                ]
            }))
            .unwrap(),
        );
        doc.active_composition = Some("precomp-source".into());
        doc = crate::parenting::assign(
            &doc,
            "precomp-solid",
            Some("precomp-parent-null"),
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        doc.active_composition = None;
        let effect = &mut doc.composition_mut().layers[0].effects[0];
        effect.emitter_source.as_mut().unwrap().precomp_frame =
            Some(crate::document::ParticleEmitterFramePolicy::SourceTimeAtBirth);
        effect.params.insert("emission_mode".into(), 0.0);
        effect.params.insert("rate".into(), 2.0);
        effect.params.insert("start_time".into(), 0.0);
        effect.params.insert("end_time".into(), 2.0);
        effect.params.insert("lifetime".into(), 3.0);
        let effect = effect.clone();
        let fps = Time::new(24, 1).unwrap();
        let (cpu, cpu_binding) =
            build_bake_cancellable(&doc, "solid-blue", &effect, 16, 12, fps, 0, 48, None).unwrap();
        assert_eq!(
            cpu.states.len(),
            3,
            "the transparent first source-time birth is skipped"
        );
        assert_eq!(
            cpu.states
                .iter()
                .map(|state| state.id.ordinal)
                .collect::<Vec<_>>(),
            [1, 2, 3],
            "skipped transparent birth must not renumber later particle IDs"
        );
        crate::render::reset_cpu_pixel_path_counters();
        let (gpu, gpu_binding) =
            build_bake_gpu_cancellable(&doc, "solid-blue", &effect, 16, 12, fps, 0, 48, None)
                .unwrap();
        assert_eq!(gpu_binding, cpu_binding);
        assert_eq!(gpu.states, cpu.states);
        assert_eq!(gpu.fingerprint, cpu.fingerprint);
        assert_eq!(gpu.algorithm_version, cpu.algorithm_version);
        let reopened = crate::particle_bake::ParticleBake::decode(&gpu.encode().unwrap()).unwrap();
        assert_eq!(
            reopened, gpu,
            "saved frozen bake must reopen without rebinding"
        );
        assert_eq!(
            crate::render::cpu_pixel_path_counters().reference_render_calls,
            0,
            "resident source-time bake must not call the CPU reference renderer"
        );
        let cancelled = std::sync::atomic::AtomicBool::new(true);
        assert!(build_bake_gpu_cancellable(
            &doc,
            "solid-blue",
            &effect,
            16,
            12,
            fps,
            0,
            48,
            Some(&cancelled),
        )
        .is_err());
    }

    #[test]
    fn precomp_emitter_source_time_outside_duration_skips_births_without_renumbering() {
        let mut doc = precomp_doc();
        doc.composition_mut().layers[0].effects[0]
            .emitter_source
            .as_mut()
            .unwrap()
            .precomp_frame = Some(crate::document::ParticleEmitterFramePolicy::SourceTimeAtBirth);
        // At 0.5 seconds the fixed burst is not emitted. Query after the source
        // layer's delayed source-time mapping has left the child duration.
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "emitter-precomp-layer")
            .unwrap();
        layer.timing = Some(crate::document::LayerTiming {
            start: Time::new(10, 1).unwrap(),
            in_point: Time::new(0, 1).unwrap(),
            out_point: Time::new(4, 1).unwrap(),
        });
        let result = states_at(
            &doc,
            "solid-blue",
            &doc.composition().layers[0].effects[0],
            960,
            540,
            Time::new(1, 1).unwrap(),
        );
        assert!(
            result.is_ok(),
            "source-time misses are empty samples, not failures"
        );
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn precomp_transparent_birth_is_skipped_without_renumbering_later_ids() {
        let mut doc = precomp_doc();
        let source = doc
            .compositions
            .iter_mut()
            .find(|composition| composition.id == "precomp-source")
            .unwrap();
        source.duration = Time::new(1, 2).unwrap();
        source.layers[0].tracks.push(
            serde_json::from_value(serde_json::json!({
                "property": "opacity",
                "interpolation": "linear",
                "keys": [
                    { "time": { "num": 0, "den": 1 }, "value": 0.0 },
                    { "time": { "num": 1, "den": 1 }, "value": 1.0 }
                ]
            }))
            .unwrap(),
        );
        let target = &mut doc.compositions[0].layers[0].effects[0];
        target.emitter_source.as_mut().unwrap().precomp_frame =
            Some(crate::document::ParticleEmitterFramePolicy::SourceTimeAtBirth);
        target.params.insert("emission_mode".into(), 0.0);
        target.params.insert("rate".into(), 4.0);
        target.params.insert("start_time".into(), 0.0);
        target.params.insert("end_time".into(), 3.0);
        target.params.insert("lifetime".into(), 3.0);
        target.particle_appearance = Some(crate::document::ParticleAppearanceV1 {
            size_multiplier: [0.5, 1.5],
            rotation_degrees: [-90.0, 90.0],
            color_multiplier_min: [0.5, 0.5, 0.5],
            color_multiplier_max: [1.5, 1.5, 1.5],
        });
        let emitter_layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "emitter-precomp-layer")
            .unwrap();
        emitter_layer.timing = Some(crate::document::LayerTiming {
            start: Time::new(2, 1).unwrap(),
            in_point: Time::new(0, 1).unwrap(),
            out_point: Time::new(4, 1).unwrap(),
        });
        let query_time = Time::new(3, 1).unwrap();
        let states = states_at(
            &doc,
            "solid-blue",
            &doc.composition().layers[0].effects[0],
            960,
            540,
            query_time,
        )
        .unwrap();
        assert_eq!(
            states.len(),
            1,
            "out-of-range and transparent births are skipped"
        );
        assert_eq!(states[0].birth_time, Time::new(9, 4).unwrap());
        assert!(
            states[0].id.ordinal > 0,
            "skipped births must not renumber survivors"
        );

        let appearance = doc.composition().layers[0].effects[0]
            .particle_appearance
            .unwrap();
        let appearance_by_id = |states: &[crate::particle_core::ParticleState]| {
            states
                .iter()
                .filter_map(|state| {
                    state.sample_at(query_time).unwrap().map(|sample| {
                        (
                            sample.id,
                            appearance.sample(sample.id).quantized_for_worker(),
                        )
                    })
                })
                .collect::<Vec<_>>()
        };
        let first_appearance = appearance_by_id(&states);
        let earlier_query = states_at(
            &doc,
            "solid-blue",
            &doc.composition().layers[0].effects[0],
            960,
            540,
            Time::new(1, 1).unwrap(),
        )
        .unwrap();
        assert!(earlier_query.is_empty());
        let later_again = states_at(
            &doc,
            "solid-blue",
            &doc.composition().layers[0].effects[0],
            960,
            540,
            query_time,
        )
        .unwrap();
        assert_eq!(appearance_by_id(&later_again), first_appearance);

        let effect = &doc.composition().layers[0].effects[0];
        let (bake, binding_hash) = build_bake_cancellable(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(24, 1).unwrap(),
            0,
            96,
            None,
        )
        .unwrap();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-precomp-appearance-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let uri = crate::particle_bake::write_project_bake(&root, &bake).unwrap();
        let mut reference =
            crate::particle_bake::ParticleBakeRef::from_bake(uri, &bake, true).unwrap();
        reference.binding_fingerprint_sha256 = Some(binding_hash);
        reference.resolved_project_root = Some(root.clone());
        let mut frozen_effect = effect.clone();
        frozen_effect.simulation_bake = Some(reference);
        let mut frozen_doc = doc.clone();
        frozen_doc.composition_mut().layers[0].effects[0] = frozen_effect;
        let frozen = states_at(
            &frozen_doc,
            "solid-blue",
            &frozen_doc.composition().layers[0].effects[0],
            960,
            540,
            query_time,
        )
        .unwrap();
        assert_eq!(appearance_by_id(&frozen), first_appearance);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn precomp_source_time_samples_nonzero_birth_mapped_frame_once() {
        let mut doc = precomp_doc();
        doc.composition_mut().layers[0].effects[0]
            .emitter_source
            .as_mut()
            .unwrap()
            .precomp_frame = Some(crate::document::ParticleEmitterFramePolicy::SourceTimeAtBirth);
        let emitter_layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "emitter-precomp-layer")
            .unwrap();
        emitter_layer.timing = Some(crate::document::LayerTiming {
            start: Time::new(-1, 1).unwrap(),
            in_point: Time::new(0, 1).unwrap(),
            out_point: Time::new(4, 1).unwrap(),
        });
        let source = doc
            .compositions
            .iter_mut()
            .find(|composition| composition.id == "precomp-source")
            .unwrap();
        source.layers[0].timing = Some(crate::document::LayerTiming {
            start: Time::new(0, 1).unwrap(),
            in_point: Time::new(1, 1).unwrap(),
            out_point: Time::new(4, 1).unwrap(),
        });
        let states = states_at(
            &doc,
            "solid-blue",
            &doc.composition().layers[0].effects[0],
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(states.len(), 4, "birth time 0 maps to visible child time 1");
        assert!(states
            .iter()
            .all(|state| state.birth_time == Time::new(0, 1).unwrap()));
    }

    #[test]
    fn precomp_emitter_enforces_frame_budget_and_canceled_render_preflight_supersedes() {
        let mut doc = precomp_doc();
        let effect = &mut doc.composition_mut().layers[0].effects[0];
        effect.emitter_source.as_mut().unwrap().precomp_frame =
            Some(crate::document::ParticleEmitterFramePolicy::SourceTimeAtBirth);
        effect.params.insert("emission_mode".into(), 0.0);
        effect.params.insert("rate".into(), 100.0);
        effect.params.insert("start_time".into(), 0.0);
        effect.params.insert("end_time".into(), 2.0);
        effect.params.insert("lifetime".into(), 3.0);
        let effect = &doc.composition().layers[0].effects[0];
        let error = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(2, 1).unwrap(),
        )
        .unwrap_err();
        assert!(error.contains("64 unique-frame limit"), "{error}");

        let cancelled = || true;
        let error = crate::render::at_time_inner_cancelable(
            &precomp_doc(),
            Time::new(0, 1).unwrap(),
            0,
            &cancelled,
        )
        .unwrap_err();
        assert_eq!(error.code, "RENDER_SUPERSEDED");

        if crate::render::gpu_particle_shader("particle_emitter").is_err() {
            let not_cancelled = || false;
            let error = crate::render::at_time_inner_cancelable(
                &precomp_doc(),
                Time::new(0, 1).unwrap(),
                0,
                &not_cancelled,
            )
            .unwrap_err();
            assert_eq!(error.code, "GPU_PARTICLE_UNAVAILABLE");
        }
    }

    #[test]
    fn alpha_weighted_births_skip_transparent_pixels_and_are_query_order_stable() {
        let (doc, root) = image_doc([255, 0]);
        let effect = &doc.composition().layers[0].effects[0];
        let at_start = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        let later = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(1, 1).unwrap(),
        )
        .unwrap();
        let repeat = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(at_start.len(), 12);
        assert_eq!(repeat, at_start);
        assert_eq!(later, at_start);
        assert!(at_start.iter().all(|state| {
            (state.initial_position[0] - 25.0).abs() < 0.01
                && (state.initial_position[1] - 50.0).abs() < 0.01
        }));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn alpha_weighted_sampling_respects_partial_alpha_without_biasing_query_order() {
        let (mut doc, root) = image_doc([64, 255]);
        let target = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "solid-blue")
            .unwrap();
        target.effects[0].params.insert("burst_count".into(), 512.0);
        let effect = &doc.composition().layers[0].effects[0];
        let states = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        let second_pixel = states
            .iter()
            .filter(|state| state.initial_position[0] > 50.0)
            .count();
        assert!(
            (350..470).contains(&second_pixel),
            "observed {second_pixel}/512"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn alpha_weighted_births_follow_birth_time_source_transform_and_preview_scale() {
        let (mut doc, root) = image_doc([255, 0]);
        let source = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "image-source-layer")
            .unwrap();
        source.tracks.push(crate::document::Track {
            property: "position".into(),
            interpolation: "linear".into(),
            keys: vec![
                crate::document::Key {
                    tangents: None,
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!([10.0, 20.0]),
                },
                crate::document::Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!([20.0, 30.0]),
                },
            ],
        });
        let target = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "solid-blue")
            .unwrap();
        target.effects[0].params.insert("emission_mode".into(), 0.0);
        target.effects[0].params.insert("rate".into(), 1.0);
        target.effects[0].params.insert("start_time".into(), 0.0);
        target.effects[0].params.insert("end_time".into(), 2.0);
        target.effects[0].params.insert("lifetime".into(), 5.0);
        let at_one = states_at(
            &doc,
            "solid-blue",
            &doc.composition().layers[0].effects[0],
            480,
            270,
            Time::new(1, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(at_one.len(), 2);
        let first = at_one
            .iter()
            .find(|state| state.birth_time == Time::new(0, 1).unwrap())
            .unwrap();
        let second = at_one
            .iter()
            .find(|state| state.birth_time == Time::new(1, 1).unwrap())
            .unwrap();
        assert!(
            (first.initial_position[0] - 17.5).abs() < 0.01
                || (first.initial_position[0] - 42.5).abs() < 0.01
        );
        assert!((first.initial_position[1] - 35.0).abs() < 0.01);
        assert!((second.initial_position[0] - first.initial_position[0] - 5.0).abs() < 0.01);
        assert!((second.initial_position[1] - first.initial_position[1] - 5.0).abs() < 0.01);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn image_emitter_fingerprint_tracks_content_and_bake_matches_live_births() {
        let (doc, root) = image_doc([255, 0]);
        let effect = &doc.composition().layers[0].effects[0];
        let original_hash = binding_fingerprint_sha256(&doc, "solid-blue", effect).unwrap();
        let (bake, bake_binding) = build_bake_reference_cancellable(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(24, 1).unwrap(),
            0,
            1,
            None,
        )
        .unwrap();
        assert_eq!(bake_binding, original_hash);
        let live = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(bake.states, live);

        let replacement = root.join("replacement.png");
        let mut image = image::RgbaImage::new(2, 1);
        image.put_pixel(0, 0, image::Rgba([255, 32, 0, 0]));
        image.put_pixel(1, 0, image::Rgba([0, 32, 255, 255]));
        image.save(&replacement).unwrap();
        let mut changed = doc.clone();
        changed.assets[0].path = Some(replacement.to_string_lossy().into_owned());
        let changed_effect = &changed.composition().layers[0].effects[0];
        assert_ne!(
            original_hash,
            binding_fingerprint_sha256(&changed, "solid-blue", changed_effect).unwrap()
        );

        let original_path = doc.assets[0].path.as_ref().unwrap();
        let modified = std::fs::metadata(original_path)
            .unwrap()
            .modified()
            .unwrap();
        let replacement_bytes = std::fs::read(&replacement).unwrap();
        let old_bytes = std::fs::read(original_path).unwrap();
        assert_eq!(replacement_bytes.len(), old_bytes.len());
        std::fs::write(original_path, replacement_bytes).unwrap();
        std::fs::File::open(original_path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let replaced_in_place =
            binding_fingerprint_sha256(&doc, "solid-blue", &doc.composition().layers[0].effects[0])
                .unwrap();
        assert_ne!(original_hash, replaced_in_place);
        let replacement_raster =
            crate::media::raster(&doc.assets[0], Time::new(0, 1).unwrap()).unwrap();
        assert_eq!(replacement_raster.rgba[3], 0);
        assert_eq!(replacement_raster.rgba[7], 255);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn image_emitter_rejects_missing_source_and_fully_transparent_image() {
        let (mut doc, root) = image_doc([0, 0]);
        let effect = &doc.composition().layers[0].effects[0];
        assert!(states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap()
        )
        .unwrap_err()
        .contains("no eligible pixels"));
        doc.composition_mut().layers[0].effects[0]
            .emitter_source
            .as_mut()
            .unwrap()
            .source_layer_id = "missing".into();
        assert!(binding_fingerprint_sha256(
            &doc,
            "solid-blue",
            &doc.composition().layers[0].effects[0]
        )
        .unwrap_err()
        .contains("source layer is missing"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn image_emitter_requires_feature_and_same_composition_image_binding() {
        let (mut doc, root) = image_doc([255, 0]);
        assert!(doc.validate().is_ok(), "{:?}", doc.validate());
        doc.required_features
            .retain(|feature| feature != "particle-image-emitter.v1");
        assert_eq!(doc.validate().unwrap_err().code, "MISSING_FEATURE");
        doc.required_features
            .push("particle-image-emitter.v1".into());
        doc.composition_mut().layers[0].effects[0]
            .emitter_source
            .as_mut()
            .unwrap()
            .source_layer_id = "missing-layer".into();
        assert_eq!(doc.validate().unwrap_err().code, "INVALID_REFERENCE");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn one_per_eligible_pixel_is_exact_burst_and_bake_preserves_pixels() {
        let (mut doc, root) = image_doc([255, 128]);
        doc.required_features
            .push("particle-pixel-emitter.v1".into());
        let sampling_json = {
            let effect = &mut doc.composition_mut().layers[0].effects[0];
            effect.emitter_source.as_mut().unwrap().sampling =
                ParticleEmitterSampling::OnePerEligiblePixel {
                    alpha_threshold: 0.49,
                };
            effect.params.insert("emitter_shape".into(), 3.0);
            effect.params.insert("burst_count".into(), 9.0);
            serde_json::to_value(effect.emitter_source.as_ref().unwrap()).unwrap()
        };
        assert!(doc.validate().is_ok(), "{:?}", doc.validate());
        assert_eq!(
            sampling_json["sampling"]["onePerEligiblePixel"]["alphaThreshold"],
            0.49
        );
        assert!(
            serde_json::from_value::<ParticleEmitterSource>(serde_json::json!({
                "sourceLayerId": "image-source-layer",
                "sampling": {"onePerEligiblePixel": {"alphaThreshold": 0.5, "alphaThreshol": 0.2}},
                "precompFrame": null
            }))
            .is_err()
        );

        let effect = &doc.composition().layers[0].effects[0];
        let states = states_at(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(
            states.len(),
            2,
            "authored burst count is replaced by exact pixel count"
        );
        assert_eq!(states[0].id.ordinal, 0);
        assert_eq!(states[1].id.ordinal, 1);
        assert!(states[0].initial_position[0] < states[1].initial_position[0]);

        let (bake, _) = build_bake_reference_cancellable(
            &doc,
            "solid-blue",
            effect,
            960,
            540,
            Time::new(24, 1).unwrap(),
            0,
            120,
            None,
        )
        .unwrap();
        assert_eq!(bake.states.len(), 2);
        assert_eq!(bake.states, states);

        let mut none_eligible = doc.clone();
        none_eligible.composition_mut().layers[0].effects[0]
            .emitter_source
            .as_mut()
            .unwrap()
            .sampling = ParticleEmitterSampling::OnePerEligiblePixel {
            alpha_threshold: 1.0,
        };
        let empty_effect = &none_eligible.composition().layers[0].effects[0];
        let empty = states_at(
            &none_eligible,
            "solid-blue",
            empty_effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        assert!(empty.is_empty(), "a threshold of one yields an empty burst");

        let mut continuous = doc.clone();
        continuous.composition_mut().layers[0].effects[0]
            .params
            .insert("emission_mode".into(), 0.0);
        assert_eq!(continuous.validate().unwrap_err().code, "INVALID_VALUE");
        let mut unsupported = doc.clone();
        unsupported
            .required_features
            .retain(|feature| feature != "particle-pixel-emitter.v1");
        assert_eq!(unsupported.validate().unwrap_err().code, "MISSING_FEATURE");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn one_per_pixel_preflights_exact_count_and_rejects_over_budget() {
        let (doc, root) = image_doc([255, 255]);
        let path = std::path::Path::new(doc.assets.last().unwrap().path.as_deref().unwrap());
        let large = image::RgbaImage::from_pixel(317, 316, image::Rgba([255, 255, 255, 255]));
        large.save(path).unwrap();
        let error = eligible_pixel_indices(
            doc.assets.last().unwrap(),
            Time::new(0, 1).unwrap(),
            0.0,
            &|| false,
        )
        .unwrap_err();
        assert!(error.contains("100172 eligible pixels"), "{error}");
        assert!(error.contains("limit is 100000"), "{error}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires host GPU; validates raw-file particle selection and direct-image bake"]
    fn native_raw_image_emitters_match_reference_without_cpu_pixel_processing() {
        let (mut doc, root) = image_doc([64, 255]);
        let target = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "solid-blue")
            .unwrap();
        target.effects[0].params.insert("burst_count".into(), 32.0);
        let effect = doc.composition().layers[0].effects[0].clone();

        let reference = states_at_reference_cancelable(
            &doc,
            "solid-blue",
            &effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
            0,
            &|| false,
        )
        .unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let gpu = states_at_cancelable(
            &doc,
            "solid-blue",
            &effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
            0,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            gpu, reference,
            "weighted selection must preserve seeded births"
        );
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default(),
            "raw GPU source selection must not invoke CPU thumbnail or channel conversion"
        );

        let fps = Time::new(24, 1).unwrap();
        let (expected_bake, expected_binding) = build_bake_reference_cancellable(
            &doc,
            "solid-blue",
            &effect,
            960,
            540,
            fps,
            0,
            1,
            None,
        )
        .unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let (bake, binding) =
            build_bake_cancellable(&doc, "solid-blue", &effect, 960, 540, fps, 0, 1, None).unwrap();
        assert_eq!(binding, expected_binding);
        assert_eq!(bake.states, expected_bake.states);
        let reopened = crate::particle_bake::ParticleBake::decode(&bake.encode().unwrap()).unwrap();
        assert_eq!(reopened, bake);
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default(),
            "direct-image bake must not invoke CPU source rasterization"
        );

        let mut per_pixel = doc.clone();
        per_pixel.composition_mut().layers[0].effects[0]
            .emitter_source
            .as_mut()
            .unwrap()
            .sampling = ParticleEmitterSampling::OnePerEligiblePixel {
            alpha_threshold: 0.49,
        };
        let effect = per_pixel.composition().layers[0].effects[0].clone();
        let reference = states_at_reference_cancelable(
            &per_pixel,
            "solid-blue",
            &effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
            0,
            &|| false,
        )
        .unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let gpu = states_at_cancelable(
            &per_pixel,
            "solid-blue",
            &effect,
            960,
            540,
            Time::new(0, 1).unwrap(),
            0,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            gpu, reference,
            "one-per-pixel indices must preserve source order"
        );
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires host GPU; measures the real 1920x1080 weighted image-source caller"]
    fn native_hd_weighted_image_source_cold_warm_baseline() {
        let (doc, root) = image_doc([64, 255]);
        let source = doc
            .assets
            .iter()
            .find(|asset| asset.id == "source-image")
            .unwrap();
        let path = std::path::Path::new(source.path.as_deref().unwrap());
        let hd = image::RgbaImage::from_fn(1920, 1080, |x, y| {
            let alpha = ((x.wrapping_mul(31) + y.wrapping_mul(17)) & 255) as u8;
            image::Rgba([(x & 255) as u8, (y & 255) as u8, 173, alpha])
        });
        hd.save(path).unwrap();
        let randoms = [
            0.0, 0.03125, 0.0625, 0.125, 0.1875, 0.25, 0.3125, 0.375, 0.4375, 0.5, 0.5625, 0.625,
            0.6875, 0.75, 0.875, 0.96875,
        ];
        let time = Time::new(0, 1).unwrap();
        crate::gpu_particle_pixels::clear_weighted_source_cache().unwrap();
        let cache_before = crate::gpu_particle_pixels::weighted_source_cache_stats().unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let started = std::time::Instant::now();
        let cold = alpha_sample_indices(source, time, &randoms, &|| false).unwrap();
        let cold_elapsed = started.elapsed();
        assert_eq!((cold.0, cold.1), (1920, 1080));
        assert_eq!(cold.2.len(), randoms.len());
        assert!(cold.2.iter().all(|index| *index < 1920 * 1080));

        let mut warm_samples = Vec::with_capacity(5);
        for _ in 0..5 {
            let started = std::time::Instant::now();
            let warm = alpha_sample_indices(source, time, &randoms, &|| false).unwrap();
            warm_samples.push(started.elapsed());
            assert_eq!(warm, cold, "warm cache must preserve seeded selections");
        }
        let counters = crate::media::cpu_image_raster_pixel_counters();
        let cache = crate::gpu_particle_pixels::weighted_source_cache_stats().unwrap();
        assert_eq!(
            cache.0 - cache_before.0,
            5,
            "all repeat queries should hit the resident cache: {cache:?}"
        );
        assert_eq!(
            cache.1 - cache_before.1,
            1,
            "the cold query should construct one cache entry: {cache:?}"
        );
        assert_eq!(
            cache.2,
            1920 * 1080 * 12,
            "cache bytes must account for u32 typed alpha plus one u64 prefix per pixel: {cache:?}"
        );
        assert_eq!(
            cache.3, 1,
            "one HD source should occupy one cache entry: {cache:?}"
        );
        assert_eq!(
            counters,
            crate::media::CpuImageRasterPixelCounters::default()
        );
        eprintln!(
            "particle_weighted_hd_baseline width=1920 height=1080 cold_ms={} warm_ms={:?} selected={} cache_hits={} cache_misses={} retained_bytes={} entries={} cpu_pixel_counters={counters:?}",
            cold_elapsed.as_secs_f64() * 1000.0,
            warm_samples
                .iter()
                .map(|elapsed| elapsed.as_secs_f64() * 1000.0)
                .collect::<Vec<_>>(),
            randoms.len(),
            cache.0,
            cache.1,
            cache.2,
            cache.3,
        );
        crate::gpu_particle_pixels::clear_weighted_source_cache().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
