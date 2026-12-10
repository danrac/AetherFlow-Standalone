//! Source-item UV base color; bounded existing decode, premultiplied linear filtering.
use crate::{
    document::{Document, Layer, Time},
    error, lighting, media, Result,
};
use std::{cell::RefCell, collections::BTreeSet};

thread_local! {
    static GPU_MAP_EVALUATIONS: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    #[cfg(test)]
    static CPU_TEXTURE_PIXEL_WORK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_cpu_texture_pixel_work() {
    CPU_TEXTURE_PIXEL_WORK.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn cpu_texture_pixel_work() -> u64 {
    CPU_TEXTURE_PIXEL_WORK.with(std::cell::Cell::get)
}

const MAX_NESTED_GPU_MAP_EVALUATIONS: usize = 16;

struct GpuMapEvaluationGuard(String);

impl GpuMapEvaluationGuard {
    fn enter(doc: &Document, reference: &str) -> Result<Self> {
        let composition_id = &doc.composition().id;
        let key = format!("{composition_id}:{reference}");
        GPU_MAP_EVALUATIONS.with(|evaluations| {
            let mut evaluations = evaluations.borrow_mut();
            if evaluations.len() >= MAX_NESTED_GPU_MAP_EVALUATIONS {
                return Err(error(
                    "WORKFLOW_DEPTH_EXCEEDED",
                    "gpu-material-maps",
                    "nested material-map evaluation exceeds the supported depth",
                ));
            }
            if !evaluations.insert(key.clone()) {
                return Err(error(
                    "WORKFLOW_CYCLE",
                    "gpu-material-maps",
                    "material map recursively references its own workflow",
                ));
            }
            Ok(Self(key))
        })
    }
}

impl Drop for GpuMapEvaluationGuard {
    fn drop(&mut self) {
        GPU_MAP_EVALUATIONS.with(|evaluations| {
            evaluations.borrow_mut().remove(&self.0);
        });
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Address {
    #[default]
    Clamp,
    Repeat,
    Mirror,
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub address: Address,
    pub scale: [f64; 2],
    pub offset: [f64; 2],
}
impl Default for Mapping {
    fn default() -> Self {
        Self {
            address: Address::Clamp,
            scale: [1.; 2],
            offset: [0.; 2],
        }
    }
}
impl Mapping {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self) -> Result<()> {
        if self.scale.iter().any(|v| !v.is_finite() || v.abs() > 64.)
            || self
                .offset
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 1024.)
        {
            return Err(error(
                "INVALID_VALUE",
                "texture mapping",
                "UV scale must be within ±64 and offset within ±1024",
            ));
        }
        Ok(())
    }
    pub fn code(&self) -> f32 {
        match self.address {
            Address::Clamp => 1.,
            Address::Repeat => 2.,
            Address::Mirror => 3.,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Filter {
    #[default]
    Bilinear,
    Trilinear,
}
impl Filter {
    pub fn is_default(&self) -> bool {
        *self == Self::Bilinear
    }
}
pub struct Texture {
    /// Offset, width, height for levels after the base, stored in pixels.
    pub levels: Vec<[usize; 3]>,
    pub mapping: Mapping,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f32; 4]>,
    pub uvs: std::sync::Arc<media::CornerUvs>,
}

pub struct GpuTextureSource {
    pub texture: std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,
    /// Decoder backend is retained for render telemetry, especially video fallback.
    pub decoder: String,
    pub pts: Option<Time>,
    pub source_size: [u32; 2],
    pub pixel_aspect: f64,
}

/// Resident scalar-map atlas input plus its material UV transform.
pub struct GpuMaterialMaps {
    pub texture: std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,
    pub mapping: Mapping,
}

/// Validate the sources a material edit would use through the same resident
/// loaders as rendering. Decoders may produce bounded source bytes, but this
/// path never builds CPU pixel textures or mip levels. Results are dropped
/// before the caller commits the document.
pub(crate) fn validate_gpu_surface_sources(
    doc: &Document,
    layer: &Layer,
    time: Time,
) -> Result<()> {
    if !lighting::surface(doc, &layer.id).is_some_and(|surface| surface.enabled) {
        return Ok(());
    }
    // Keep OBJ/primitive UV validation independent of GPU availability and
    // before any texture upload is submitted.
    let _uvs = coordinates(doc, layer)?;
    let cancelled = || false;
    drop(load_gpu_base_source(doc, layer, time, &cancelled)?);
    drop(load_gpu_maps(doc, layer, time, &cancelled)?);
    drop(load_gpu_normal_source(doc, layer, time, &cancelled)?);
    Ok(())
}

/// Build the material data texture on the GPU. Codec decoding may produce raw
/// bytes on the host; channel interpretation, recipe derivation, bilinear
/// merge, and mip generation remain resident GPU operations.
pub fn load_gpu_maps(
    doc: &Document,
    layer: &Layer,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<GpuMaterialMaps>> {
    let Some(surface) =
        lighting::surface(doc, &layer.id).filter(|s| s.enabled && !s.maps.is_empty())
    else {
        return Ok(None);
    };
    surface.mapping.validate()?;
    let mut inputs = Vec::with_capacity(4);
    for (port, id) in [
        ("Roughness", &surface.maps.roughness),
        ("Metallic", &surface.maps.metallic),
        ("Occlusion", &surface.maps.occlusion),
        ("Height", &surface.maps.height),
    ] {
        if cancelled() {
            return Err(error(
                "CANCELLED",
                "gpu-material-maps",
                "map loading cancelled",
            ));
        }
        let texture = if let Some(id) = id {
            let item = doc
                .assets
                .iter()
                .find(|asset| &asset.id == id)
                .ok_or_else(|| error("MISSING_TEXTURE", id, "Data map missing"))?;
            if let Some(settings) = surface.maps.recipes.get(port) {
                let _evaluation =
                    GpuMapEvaluationGuard::enter(doc, &format!("recipe:{}:{port}", item.id))?;
                let (instance_id, crate::session::Command::ReplaceDocument { document }) =
                    crate::editor::instance(doc, &item.id)?
                else {
                    unreachable!()
                };
                let mut isolated = document;
                let composition_id = isolated.composition().id.clone();
                if let Some(graph) = isolated
                    .extensions
                    .get_mut(crate::node_graph::EXT)
                    .and_then(serde_json::Value::as_object_mut)
                {
                    graph.remove(&composition_id);
                }
                let source = crate::render::at_time_gpu_layer_subset_cancelable(
                    &isolated,
                    std::slice::from_ref(&instance_id),
                    time,
                    1,
                    cancelled,
                )?;
                let derived = crate::gpu_texture_map::derive(&source, settings, port, cancelled)?;
                Some(crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
                    &derived,
                    crate::gpu_mesh_textures::Interpretation::NumericData,
                    false,
                )?)
            } else {
                Some(
                    load_gpu_source_cancelable(
                        item,
                        time,
                        crate::gpu_mesh_textures::Interpretation::NumericData,
                        false,
                        cancelled,
                    )?
                    .texture,
                )
            }
        } else if let Some(reference) = surface.maps.workflow.get(port) {
            Some(gpu_workflow_map(doc, reference, time, false, cancelled)?)
        } else {
            None
        };
        inputs.push(texture);
    }
    let inputs: [Option<std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>>; 4] =
        inputs.try_into().map_err(|_| {
            error(
                "GPU_MATERIAL_MAP_ERROR",
                "gpu-material-maps",
                "map input count changed",
            )
        })?;
    if inputs.iter().all(Option::is_none) {
        return Ok(None);
    }
    let fallback = [surface.roughness as f32, surface.metallic as f32, 1.0, 1.0];
    let texture = crate::gpu_material_maps::merge(
        inputs,
        fallback,
        surface.filter == Filter::Trilinear,
        cancelled,
    )?;
    Ok(Some(GpuMaterialMaps {
        texture,
        mapping: surface.mapping.clone(),
    }))
}

fn gpu_workflow_map(
    doc: &Document,
    reference: &str,
    time: Time,
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>> {
    let mut parts = reference.splitn(3, ':');
    if parts.next() != Some("workflow") {
        return Err(error(
            "INVALID_REFERENCE",
            reference,
            "Invalid workflow image reference",
        ));
    }
    let node_id = parts
        .next()
        .ok_or_else(|| error("INVALID_REFERENCE", reference, "Missing workflow node"))?;
    let port = parts.next().unwrap_or("Image");
    if port != "Image" && !crate::texture_maps::PORTS.contains(&port) {
        return Err(error(
            "INVALID_REFERENCE",
            reference,
            "Invalid workflow image port",
        ));
    }
    let _evaluation = GpuMapEvaluationGuard::enter(doc, reference)?;
    let book = crate::workflows::read(doc)
        .map_err(|message| error("INVALID_WORKFLOW", reference, &message))?;
    let workflow = book
        .workflows
        .iter()
        .find(|workflow| workflow.nodes.iter().any(|node| node.id == node_id))
        .ok_or_else(|| error("INVALID_REFERENCE", reference, "Workflow node missing"))?;
    let frame = crate::workflows::evaluate_image_branch_gpu_cancelable(
        doc, workflow, node_id, port, time, cancelled,
    )
    .map_err(|message| error("WORKFLOW_EVALUATION", node_id, &message))?;
    if frame.width() == 0 || frame.height() == 0 {
        return Err(error("INVALID_IMAGE", reference, "Workflow map is empty"));
    }
    crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
        &frame,
        crate::gpu_mesh_textures::Interpretation::NumericData,
        with_mips,
    )
}

pub(crate) fn gpu_texture_metadata(
    doc: &Document,
    layer: &Layer,
    width: usize,
    height: usize,
    mapping: Mapping,
    with_mips: bool,
) -> Result<Texture> {
    let mut levels = Vec::new();
    let (mut offset, mut mip_width, mut mip_height) = (width.saturating_mul(height), width, height);
    while with_mips && (mip_width > 1 || mip_height > 1) {
        mip_width = (mip_width / 2).max(1);
        mip_height = (mip_height / 2).max(1);
        levels.push([offset, mip_width, mip_height]);
        offset = offset.saturating_add(mip_width.saturating_mul(mip_height));
    }
    Ok(Texture {
        levels,
        mapping,
        width,
        height,
        pixels: Vec::new(),
        uvs: coordinates(doc, layer)?,
    })
}

fn gpu_resident_source(
    texture: std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,
    decoder: &str,
) -> GpuTextureSource {
    GpuTextureSource {
        source_size: [texture.width(), texture.height()],
        texture,
        decoder: decoder.to_owned(),
        pts: None,
        pixel_aspect: 1.,
    }
}

fn gpu_recipe_frame(
    doc: &Document,
    item: &crate::document::ProjectItem,
    time: Time,
    port: &str,
    settings: &crate::texture_maps::Settings,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-material-maps",
            "map loading cancelled",
        ));
    }
    let _evaluation = GpuMapEvaluationGuard::enter(doc, &format!("recipe:{}:{port}", item.id))?;
    let mut restored = doc.clone();
    restored.composition_mut().layer_order = doc
        .composition()
        .layers
        .iter()
        .map(|layer| layer.id.clone())
        .collect();
    let (instance_id, crate::session::Command::ReplaceDocument { document }) =
        crate::editor::instance(&restored, &item.id)?
    else {
        unreachable!()
    };
    let mut isolated = document;
    let composition_id = isolated.composition().id.clone();
    if let Some(graph) = isolated
        .extensions
        .get_mut(crate::node_graph::EXT)
        .and_then(serde_json::Value::as_object_mut)
    {
        graph.remove(&composition_id);
    }
    let source = crate::render::at_time_gpu_layer_subset_cancelable(
        &isolated,
        std::slice::from_ref(&instance_id),
        time,
        1,
        cancelled,
    )?;
    crate::gpu_texture_map::derive(&source, settings, port, cancelled)
}

/// Decode a file-backed mesh map and upload untouched samples for GPU
/// interpretation. Codec decode and raw byte IO stay at the media boundary;
/// pixel conversion and mip generation run on the GPU.
pub fn load_gpu_source(
    item: &crate::document::ProjectItem,
    time: Time,
    interpretation: crate::gpu_mesh_textures::Interpretation,
    with_mips: bool,
) -> Result<GpuTextureSource> {
    load_gpu_source_cancelable(item, time, interpretation, with_mips, &|| false)
}

pub fn load_gpu_source_cancelable(
    item: &crate::document::ProjectItem,
    time: Time,
    interpretation: crate::gpu_mesh_textures::Interpretation,
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuTextureSource> {
    load_gpu_source_with_video_decoder(
        item,
        time,
        interpretation,
        with_mips,
        cancelled,
        |path, time, cancelled| {
            media::decode_gpu_video_source_with_key_cancelable(path, time, cancelled)
        },
    )
}

fn load_gpu_source_with_video_decoder(
    item: &crate::document::ProjectItem,
    time: Time,
    interpretation: crate::gpu_mesh_textures::Interpretation,
    with_mips: bool,
    cancelled: &dyn Fn() -> bool,
    decode_video: impl Fn(
        &std::path::Path,
        Time,
        &dyn Fn() -> bool,
    ) -> Result<(media::DecodedVideoFrame, String)>,
) -> Result<GpuTextureSource> {
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-mesh-texture",
            "texture loading cancelled",
        ));
    }
    let path = item.path.as_deref().ok_or_else(|| {
        error(
            "GPU_SOURCE_UNAVAILABLE",
            &item.id,
            "Texture has no file path",
        )
    })?;
    let path = std::path::Path::new(path);
    let (texture, decoder, pts, source_size, pixel_aspect) = match item.kind.as_str() {
        "image" => {
            let (decoded, key) = media::decode_gpu_source_with_key(path)?;
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "gpu-mesh-texture",
                    "texture loading cancelled after image decode",
                ));
            }
            let dimensions = [decoded.width, decoded.height];
            let texture = crate::gpu_mesh_textures::upload_decoded_cached(
                &key,
                &decoded,
                interpretation,
                with_mips,
            )?;
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "gpu-mesh-texture",
                    "texture loading cancelled after image upload",
                ));
            }
            (texture, "image-rs".to_owned(), None, dimensions, 1.0)
        }
        "video" => {
            let (frame, key) = decode_video(path, time, cancelled)?;
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "gpu-mesh-texture",
                    "texture loading cancelled after video decode",
                ));
            }
            let target = frame.display_size;
            let gpu_frame = if interpretation == crate::gpu_mesh_textures::Interpretation::Color {
                crate::gpu_media::upload_video_frame_cached(
                    &key, &frame, target[0], target[1], frame.pts, 32, true, cancelled,
                )?
            } else {
                crate::gpu_media::upload_video_frame_numeric_cached(
                    &key, &frame, target[0], target[1], frame.pts, 32, true, cancelled,
                )?
            };
            let texture = crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
                &gpu_frame,
                interpretation,
                with_mips,
            )?;
            (
                texture,
                frame.decoder,
                Some(frame.pts),
                frame.full_size,
                frame.pixel_aspect,
            )
        }
        _ => {
            return Err(error(
                "GPU_SOURCE_UNAVAILABLE",
                &item.id,
                "GPU mesh texture upload requires a file-backed raster or video source",
            ));
        }
    };
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-mesh-texture",
            "texture loading cancelled before publishing source",
        ));
    }
    Ok(GpuTextureSource {
        texture,
        decoder,
        pts,
        source_size,
        pixel_aspect,
    })
}

/// Load a base-color map as GPU data plus CPU-only sampling metadata. File
/// sources decode raw samples; workflow image branches stay resident through
/// evaluation and mip generation. The returned `Texture` has no pixel payload
/// and must only enter a renderer path that uploads the resident source.
pub(crate) fn load_gpu_base_source(
    doc: &Document,
    layer: &Layer,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(Texture, GpuTextureSource)>> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|surface| surface.enabled) else {
        return Ok(None);
    };
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-mesh-texture",
            "texture loading cancelled",
        ));
    }
    surface.mapping.validate()?;
    let with_mips = surface.filter == Filter::Trilinear;
    if let Some(id) = surface.texture.as_ref() {
        let Some(item) = doc.assets.iter().find(|asset| &asset.id == id) else {
            return Err(error("MISSING_TEXTURE", id, "Image item missing"));
        };
        if !matches!(item.kind.as_str(), "image" | "video") {
            return Err(error(
                "GPU_UNSUPPORTED",
                id,
                "resident mesh base maps require a file-backed image or video source",
            ));
        }
        let source = load_gpu_source_cancelable(
            item,
            time,
            crate::gpu_mesh_textures::Interpretation::Color,
            with_mips,
            cancelled,
        )?;
        let metadata = gpu_texture_metadata(
            doc,
            layer,
            source.texture.width() as usize,
            source.texture.height() as usize,
            surface.mapping.clone(),
            with_mips,
        )?;
        return Ok(Some((metadata, source)));
    }
    if let Some(reference) = surface.maps.workflow.get("Image") {
        let texture = gpu_workflow_map(doc, reference, time, with_mips, cancelled)?;
        let metadata = gpu_texture_metadata(
            doc,
            layer,
            texture.width() as usize,
            texture.height() as usize,
            surface.mapping.clone(),
            with_mips,
        )?;
        return Ok(Some((
            metadata,
            gpu_resident_source(texture, "workflow-gpu"),
        )));
    }
    Ok(None)
}

/// Load a normal image as numeric GPU data. File-backed sources, workflows,
/// and recipes stay resident through channel interpretation and mip generation.
pub(crate) fn load_gpu_normal_source(
    doc: &Document,
    layer: &Layer,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(Texture, GpuTextureSource)>> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|surface| surface.enabled) else {
        return Ok(None);
    };
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-mesh-texture",
            "normal map loading cancelled",
        ));
    }
    surface.mapping.validate()?;
    let with_mips = surface.filter == Filter::Trilinear;
    if let Some(id) = &surface.maps.normal {
        let item = doc
            .assets
            .iter()
            .find(|asset| &asset.id == id)
            .ok_or_else(|| error("MISSING_TEXTURE", id, "Normal map missing"))?;
        let source = if let Some(settings) = surface.maps.recipes.get("Normal") {
            let frame = gpu_recipe_frame(doc, item, time, "Normal", settings, cancelled)?;
            let texture = crate::gpu_mesh_textures::copy_frame_to_mesh_texture(
                &frame,
                crate::gpu_mesh_textures::Interpretation::NumericData,
                with_mips,
            )?;
            gpu_resident_source(texture, "recipe-gpu")
        } else if matches!(item.kind.as_str(), "image" | "video") {
            load_gpu_source_cancelable(
                item,
                time,
                crate::gpu_mesh_textures::Interpretation::NumericData,
                with_mips,
                cancelled,
            )?
        } else {
            return Err(error(
                "GPU_UNSUPPORTED",
                &item.id,
                "resident mesh normal maps require a file-backed image or video source, a recipe, or a workflow",
            ));
        };
        let metadata = gpu_texture_metadata(
            doc,
            layer,
            source.texture.width() as usize,
            source.texture.height() as usize,
            surface.mapping.clone(),
            with_mips,
        )?;
        return Ok(Some((metadata, source)));
    }
    if let Some(reference) = surface.maps.workflow.get("Normal") {
        let texture = gpu_workflow_map(doc, reference, time, with_mips, cancelled)?;
        let metadata = gpu_texture_metadata(
            doc,
            layer,
            texture.width() as usize,
            texture.height() as usize,
            surface.mapping.clone(),
            with_mips,
        )?;
        return Ok(Some((
            metadata,
            gpu_resident_source(texture, "workflow-gpu"),
        )));
    }
    Ok(None)
}
fn workflow_image(doc: &Document, reference: &str, time: Time) -> Result<crate::render::Image> {
    let mut parts = reference.splitn(3, ':');
    if parts.next() != Some("workflow") {
        return Err(error(
            "INVALID_REFERENCE",
            reference,
            "Invalid workflow image reference",
        ));
    }
    let node_id = parts
        .next()
        .ok_or_else(|| error("INVALID_REFERENCE", reference, "Missing workflow node"))?;
    let port = parts.next().unwrap_or("Image");
    if port != "Image" && !crate::texture_maps::PORTS.contains(&port) {
        return Err(error(
            "INVALID_REFERENCE",
            reference,
            "Invalid workflow image port",
        ));
    }
    let book = crate::workflows::read(doc).map_err(|e| error("INVALID_WORKFLOW", reference, &e))?;
    let workflow = book
        .workflows
        .iter()
        .find(|w| w.nodes.iter().any(|n| n.id == node_id))
        .ok_or_else(|| error("INVALID_REFERENCE", reference, "Workflow node missing"))?;
    crate::workflows::evaluate_image_branch(doc, workflow, node_id, port, time)
        .map_err(|e| error("WORKFLOW_EVALUATION", node_id, &e))
}
pub fn load(doc: &Document, layer: &Layer, time: Time) -> Result<Option<Texture>> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|s| s.enabled) else {
        return Ok(None);
    };
    let workflow = surface.maps.workflow.get("Image").cloned();
    let Some(id) = surface.texture else {
        let Some(reference) = workflow else {
            return Ok(None);
        };
        let image = workflow_image(doc, &reference, time)?;
        let mut texture = Texture {
            levels: vec![],
            mapping: surface.mapping.clone(),
            width: image.width as usize,
            height: image.height as usize,
            pixels: image.pixels,
            uvs: coordinates(doc, layer)?,
        };
        if surface.filter == Filter::Trilinear {
            texture.build_mips();
        }
        return Ok(Some(texture));
    };
    let image = doc
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| error("MISSING_TEXTURE", &id, "Image item missing"))?;
    let uvs = coordinates(doc, layer)?;
    let raster = media::raster(image, time)?;
    let mut texture = Texture {
        levels: vec![],
        mapping: surface.mapping.clone(),
        width: raster.width as usize,
        height: raster.height as usize,
        pixels: linear_pixels(&raster),
        uvs,
    };
    if surface.filter == Filter::Trilinear {
        texture.build_mips();
    }
    Ok(Some(texture))
}
fn coordinates(doc: &Document, layer: &Layer) -> Result<std::sync::Arc<media::CornerUvs>> {
    let source = layer
        .source
        .as_ref()
        .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
        .ok_or_else(|| error("MISSING_MEDIA", &layer.id, "Mesh source missing"))?;
    let uvs = if let Some(primitive) = &source.primitive {
        crate::primitives::texture_coordinates(primitive)?
    } else {
        let path = source
            .path
            .as_deref()
            .ok_or_else(|| error("MISSING_MEDIA", &layer.id, "OBJ source missing"))?;
        media::mesh_uvs(std::path::Path::new(path))?
    };
    if uvs.iter().any(Option::is_none) {
        return Err(error(
            "MISSING_UV",
            &layer.id,
            "Every textured triangle needs complete OBJ UV coordinates",
        ));
    }
    Ok(uvs)
}
/// Scalar maps use numeric red-channel data, never display-linearized color.
/// Undo the existing high-bit PNG transfer without quantizing back to eight bits.
pub fn data_pixels(raster: &media::Raster, exr: bool) -> Vec<[f32; 4]> {
    #[cfg(test)]
    CPU_TEXTURE_PIXEL_WORK.with(|count| {
        count.set(
            count
                .get()
                .saturating_add(raster.width as u64 * raster.height as u64),
        );
    });
    (0..raster.width as usize * raster.height as usize)
        .map(|i| {
            let mut p = if let Some(values) = &raster.linear {
                values[i]
            } else {
                std::array::from_fn(|j| raster.rgba[i * 4 + j] as f32 / 255.)
            };
            if raster.linear.is_some() && !exr {
                for v in &mut p[..3] {
                    *v = if *v <= 0.0031308 {
                        12.92 * *v
                    } else {
                        1.055 * v.powf(1. / 2.4) - 0.055
                    };
                }
            }
            p[3] = 1.;
            p
        })
        .collect()
}
fn map_image(
    doc: &Document,
    item: &crate::document::ProjectItem,
    time: Time,
    surface: &lighting::Surface,
    port: &str,
) -> Result<crate::render::Image> {
    if let Some(settings) = surface.maps.recipes.get(port) {
        let mut restored = doc.clone();
        restored.composition_mut().layer_order = doc
            .composition()
            .layers
            .iter()
            .map(|l| l.id.clone())
            .collect();
        let (
            id,
            crate::session::Command::ReplaceDocument {
                document: mut isolated,
            },
        ) = crate::editor::instance(&restored, &item.id)?
        else {
            unreachable!()
        };
        let cid = isolated.composition().id.clone();
        if let Some(graph) = isolated
            .extensions
            .get_mut(crate::node_graph::EXT)
            .and_then(serde_json::Value::as_object_mut)
        {
            graph.remove(&cid);
        }
        isolated.composition_mut().layer_order = vec![id];
        let image = crate::render::at_time_inner(&isolated, time, 1)?;
        crate::texture_maps::derive(&image, settings, port)
    } else {
        let raster = media::raster(item, time)?;
        let exr = item.path.as_ref().is_some_and(|p| {
            std::path::Path::new(p)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exr"))
        });
        Ok(crate::render::Image {
            time,
            width: raster.width,
            height: raster.height,
            pixels: data_pixels(&raster, exr),
            role: crate::render::ImageRole::Color,
        })
    }
}
/// Normal RGB is numeric data; alpha never attenuates the normal.
pub fn load_normal(doc: &Document, layer: &Layer, time: Time) -> Result<Option<Texture>> {
    let Some(surface) = lighting::surface(doc, &layer.id).filter(|s| s.enabled) else {
        return Ok(None);
    };
    let Some(id) = &surface.maps.normal else {
        return Ok(None);
    };
    let item = doc
        .assets
        .iter()
        .find(|a| &a.id == id)
        .ok_or_else(|| error("MISSING_TEXTURE", id, "Normal map missing"))?;
    let raster = map_image(doc, item, time, &surface, "Normal")?;
    let mut texture = Texture {
        levels: vec![],
        mapping: surface.mapping.clone(),
        width: raster.width as usize,
        height: raster.height as usize,
        pixels: raster.pixels,
        uvs: coordinates(doc, layer)?,
    };
    if surface.filter == Filter::Trilinear {
        texture.build_mips();
    }
    Ok(Some(texture))
}
pub fn load_maps(doc: &Document, layer: &Layer, time: Time) -> Result<Option<Texture>> {
    let Some(surface) =
        lighting::surface(doc, &layer.id).filter(|s| s.enabled && !s.maps.is_empty())
    else {
        return Ok(None);
    };
    let uvs = coordinates(doc, layer)?;
    let mut inputs = Vec::new();
    for (port, id) in [
        ("Roughness", &surface.maps.roughness),
        ("Metallic", &surface.maps.metallic),
        ("Occlusion", &surface.maps.occlusion),
        ("Height", &surface.maps.height),
    ] {
        inputs.push(if let Some(id) = id {
            let item = doc
                .assets
                .iter()
                .find(|a| &a.id == id)
                .ok_or_else(|| error("MISSING_TEXTURE", id, "Data map missing"))?;
            let raster = map_image(doc, item, time, &surface, port)?;
            Some(Texture {
                levels: vec![],
                mapping: Default::default(),
                width: raster.width as usize,
                height: raster.height as usize,
                pixels: raster.pixels,
                uvs: uvs.clone(),
            })
        } else if let Some(reference) = surface.maps.workflow.get(port) {
            let image = workflow_image(doc, reference, time)?;
            Some(Texture {
                levels: vec![],
                mapping: Default::default(),
                width: image.width as usize,
                height: image.height as usize,
                pixels: image.pixels,
                uvs: uvs.clone(),
            })
        } else {
            None
        });
    }
    let width = inputs.iter().flatten().map(|t| t.width).max().unwrap_or(1);
    let height = inputs.iter().flatten().map(|t| t.height).max().unwrap_or(1);
    // Preserve the legacy opaque alpha for material data textures when no
    // height map is connected. Height occupies channel four only when it is
    // authored, so existing roughness/metallic/occlusion consumers retain
    // their previous [.., 1] contract.
    let fallback = [surface.roughness as f32, surface.metallic as f32, 1., 1.];
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let uv = [
                (x as f64 + 0.5) / width as f64,
                1. - (y as f64 + 0.5) / height as f64,
            ];
            let mut p = [1.; 4];
            for i in 0..4 {
                p[i] = inputs[i]
                    .as_ref()
                    .map_or(fallback[i], |t| t.sample(uv)[0].clamp(0., 1.));
            }
            pixels.push(p);
        }
    }
    let mut texture = Texture {
        levels: vec![],
        mapping: surface.mapping.clone(),
        width,
        height,
        pixels,
        uvs,
    };
    if surface.filter == Filter::Trilinear {
        texture.build_mips();
    }
    Ok(Some(texture))
}
pub fn linear_pixels(raster: &media::Raster) -> Vec<[f32; 4]> {
    #[cfg(test)]
    CPU_TEXTURE_PIXEL_WORK.with(|count| {
        count.set(
            count
                .get()
                .saturating_add(raster.width as u64 * raster.height as u64),
        );
    });
    (0..raster.width as usize * raster.height as usize)
        .map(|i| {
            let mut p = if let Some(linear) = &raster.linear {
                linear[i]
            } else {
                let p = &raster.rgba[i * 4..i * 4 + 4];
                let convert = |b: u8| {
                    let v = b as f32 / 255.;
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                };
                [
                    convert(p[0]),
                    convert(p[1]),
                    convert(p[2]),
                    p[3] as f32 / 255.,
                ]
            };
            p[3] = p[3].clamp(0., 1.);
            for j in 0..3 {
                p[j] *= p[3];
            }
            p
        })
        .collect()
}
impl Texture {
    /// OBJ origin bottom-left; image origin top-left. Clamp-to-edge, bilinear.
    pub fn sample(&self, uv: [f64; 2]) -> [f32; 4] {
        self.sample_lod(uv, 0.)
    }
    pub fn level(&self, index: usize) -> [usize; 3] {
        if index == 0 {
            [0, self.width, self.height]
        } else {
            self.levels[index - 1]
        }
    }
    pub fn build_mips(&mut self) {
        self.pixels.truncate(self.width * self.height);
        self.levels.clear();
        let (mut offset, mut w, mut h) = (0, self.width, self.height);
        while w > 1 || h > 1 {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            let next = self.pixels.len();
            #[cfg(test)]
            CPU_TEXTURE_PIXEL_WORK.with(|count| {
                count.set(count.get().saturating_add(nw as u64 * nh as u64));
            });
            for y in 0..nh {
                for x in 0..nw {
                    let (x0, x1) = (
                        x as f64 * w as f64 / nw as f64,
                        (x + 1) as f64 * w as f64 / nw as f64,
                    );
                    let (y0, y1) = (
                        y as f64 * h as f64 / nh as f64,
                        (y + 1) as f64 * h as f64 / nh as f64,
                    );
                    let mut sum = [0f64; 4];
                    for sy in y0.floor() as usize..y1.ceil() as usize {
                        for sx in x0.floor() as usize..x1.ceil() as usize {
                            let weight = (x1.min((sx + 1) as f64) - x0.max(sx as f64))
                                * (y1.min((sy + 1) as f64) - y0.max(sy as f64));
                            let pixel = self.pixels[offset + sy.min(h - 1) * w + sx.min(w - 1)];
                            for i in 0..4 {
                                sum[i] += pixel[i] as f64 * weight;
                            }
                        }
                    }
                    self.pixels
                        .push(sum.map(|v| (v / ((x1 - x0) * (y1 - y0))) as f32));
                }
            }
            self.levels.push([next, nw, nh]);
            offset = next;
            w = nw;
            h = nh;
        }
    }
    /// Perspective-correct screen derivatives; isotropic footprint in image pixels.
    pub fn lod(&self, screen: [[f64; 3]; 3], coords: [[f64; 2]; 3], weights: [f64; 3]) -> f64 {
        if self.levels.is_empty() {
            return 0.;
        }
        let area = (screen[1][0] - screen[0][0]) * (screen[2][1] - screen[0][1])
            - (screen[1][1] - screen[0][1]) * (screen[2][0] - screen[0][0]);
        let z: f64 = (0..3).map(|i| weights[i] * screen[i][2]).sum();
        let uv: [f64; 2] = std::array::from_fn(|j| {
            (0..3)
                .map(|i| weights[i] * screen[i][2] * coords[i][j])
                .sum::<f64>()
                / z
        });
        let mut rho = 1f64;
        for axis in 0..2 {
            let dw = if axis == 0 {
                [
                    (screen[1][1] - screen[2][1]) / area,
                    (screen[2][1] - screen[0][1]) / area,
                    (screen[0][1] - screen[1][1]) / area,
                ]
            } else {
                [
                    (screen[2][0] - screen[1][0]) / area,
                    (screen[0][0] - screen[2][0]) / area,
                    (screen[1][0] - screen[0][0]) / area,
                ]
            };
            let dz: f64 = (0..3).map(|i| dw[i] * screen[i][2]).sum();
            let derivative: [f64; 2] = std::array::from_fn(|j| {
                let dq: f64 = (0..3).map(|i| dw[i] * screen[i][2] * coords[i][j]).sum();
                (dq - uv[j] * dz) / z * self.mapping.scale[j] * [self.width, self.height][j] as f64
            });
            rho = rho.max(derivative[0].hypot(derivative[1]));
        }
        rho.log2().clamp(0., self.levels.len() as f64)
    }
    pub fn sample_lod(&self, uv: [f64; 2], lod: f64) -> [f32; 4] {
        let lod = lod.clamp(0., self.levels.len() as f64);
        let lo = lod.floor() as usize;
        let a = self.sample_level(uv, lo);
        let b = self.sample_level(uv, (lo + 1).min(self.levels.len()));
        let fraction = (lod - lo as f64) as f32;
        let mut p: [f32; 4] = std::array::from_fn(|i| a[i] * (1. - fraction) + b[i] * fraction);
        if p[3] > 1e-8 {
            for i in 0..3 {
                p[i] /= p[3];
            }
        } else {
            p = [0.; 4];
        }
        p
    }
    fn sample_level(&self, uv: [f64; 2], level: usize) -> [f32; 4] {
        let [offset, width, height] = self.level(level);
        let phase = |v: f64| match self.mapping.address {
            Address::Clamp => v.clamp(0., 1.),
            Address::Repeat => v.rem_euclid(1.),
            Address::Mirror => v.rem_euclid(2.),
        };
        let uv: [f64; 2] =
            std::array::from_fn(|i| phase(uv[i] * self.mapping.scale[i] + self.mapping.offset[i]));
        let x = uv[0] * width as f64 - 0.5;
        let y = (1. - uv[1]) * height as f64 - 0.5;
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let fx = (x - ix as f64) as f32;
        let fy = (y - iy as f64) as f32;
        let index = |i: i64, n: usize| match self.mapping.address {
            Address::Clamp => i.clamp(0, n as i64 - 1) as usize,
            Address::Repeat => i.rem_euclid(n as i64) as usize,
            Address::Mirror => {
                let p = i.rem_euclid(n as i64 * 2) as usize;
                if p < n {
                    p
                } else {
                    2 * n - 1 - p
                }
            }
        };
        let mut p = [0.; 4];
        for (j, wy) in [(iy, 1. - fy), (iy + 1, fy)] {
            for (i, wx) in [(ix, 1. - fx), (ix + 1, fx)] {
                let pixel = self.pixels[offset + index(j, height) * width + index(i, width)];
                for (channel, v) in p.iter_mut().enumerate() {
                    *v += pixel[channel] * wx * wy;
                }
            }
        }
        p
    }
}

#[cfg(test)]
mod gpu_material_map_guard_tests {
    use super::*;

    #[test]
    fn lighting_edit_rejects_non_image_texture_without_mutating_document() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let source_id = layer.source.clone().unwrap();
        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.texture = Some(source_id.clone());
        let before = doc.serialize().unwrap();

        reset_cpu_texture_pixel_work();
        let error = crate::lighting::set(
            &mut doc,
            &layer_id,
            surface,
            crate::lighting::Light::default(),
        )
        .expect_err("mesh geometry is not accepted as a material image texture");

        assert_eq!(error.code, "MISSING_TEXTURE");
        assert_eq!(doc.serialize().unwrap(), before, "failed edits are atomic");
        assert_eq!(cpu_texture_pixel_work(), 0);
    }

    #[test]
    fn lighting_edit_rejects_missing_texture_source_without_mutating_document() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let path = std::env::temp_dir().join(format!(
            "afs-lighting-missing-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let texture_id = "missing-lighting-texture".to_owned();
        doc.assets.push(crate::document::ProjectItem {
            id: texture_id.clone(),
            name: "Missing lighting texture".into(),
            kind: "image".into(),
            path: Some(path.display().to_string()),
            size: [2.0, 2.0],
            duration: None,
            color_linear: [0.0; 4],
            path_geometry: None,
            primitive: None,
            shape: None,
        });
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();
        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.texture = Some(texture_id);
        let before = doc.serialize().unwrap();

        reset_cpu_texture_pixel_work();
        assert!(crate::lighting::set(
            &mut doc,
            &layer_id,
            surface,
            crate::lighting::Light::default(),
        )
        .is_err());
        assert_eq!(doc.serialize().unwrap(), before, "failed edits are atomic");
        assert_eq!(cpu_texture_pixel_work(), 0);
    }

    #[test]
    fn disabled_textured_surface_skips_uv_and_pixel_source_validation() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let mesh_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let obj_path = std::env::temp_dir().join(format!(
            "afs-lighting-no-uv-{}-{}.obj",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&obj_path, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        let mesh = doc
            .assets
            .iter_mut()
            .find(|asset| asset.id == mesh_id)
            .unwrap();
        mesh.primitive = None;
        mesh.path = Some(obj_path.display().to_string());
        doc.assets.push(crate::document::ProjectItem {
            id: "disabled-texture-source".into(),
            name: "Unavailable texture source".into(),
            kind: "image".into(),
            path: Some("/missing/disabled-texture-source.png".into()),
            size: [2.0, 2.0],
            duration: None,
            color_linear: [0.0; 4],
            path_geometry: None,
            primitive: None,
            shape: None,
        });
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();
        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.enabled = false;
        surface.texture = Some("disabled-texture-source".into());

        reset_cpu_texture_pixel_work();
        let result = crate::lighting::set(
            &mut doc,
            &layer_id,
            surface,
            crate::lighting::Light::default(),
        );

        let _ = std::fs::remove_file(&obj_path);
        result.unwrap();
        assert!(!lighting::surface(&doc, &layer_id).unwrap().enabled);
        assert_eq!(cpu_texture_pixel_work(), 0);
    }

    #[test]
    #[ignore = "requires host Metal GPU; validates a material edit through resident source loaders"]
    fn valid_textured_lighting_edit_uses_gpu_without_cpu_texture_pixels() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let path = std::env::temp_dir().join(format!(
            "afs-lighting-set-gpu-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        image::save_buffer(
            &path,
            &[
                255, 20, 10, 255, 10, 200, 40, 255, 20, 30, 220, 255, 180, 80, 10, 255,
            ],
            2,
            2,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let texture_id = "lighting-validation-texture".to_owned();
        doc.assets.push(crate::document::ProjectItem {
            id: texture_id.clone(),
            name: "Lighting validation texture".into(),
            kind: "image".into(),
            path: Some(path.display().to_string()),
            size: [2.0, 2.0],
            duration: None,
            color_linear: [0.0; 4],
            path_geometry: None,
            primitive: None,
            shape: None,
        });
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();
        let mut surface = lighting::surface(&doc, &layer_id).unwrap();
        surface.texture = Some(texture_id);

        reset_cpu_texture_pixel_work();
        let result = crate::lighting::set(
            &mut doc,
            &layer_id,
            surface,
            crate::lighting::Light::default(),
        );

        let _ = std::fs::remove_file(&path);
        result.unwrap();
        assert_eq!(cpu_texture_pixel_work(), 0);
        assert!(lighting::surface(&doc, &layer_id)
            .unwrap()
            .texture
            .is_some());
    }

    #[test]
    fn gpu_video_source_cancellation_stops_before_decode_and_after_decode_before_upload() {
        let requested = Time::new(0, 1).unwrap();
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some("cancel-probe.mp4".into()),
            duration: None,
            id: "cancel-probe".into(),
            name: "Cancel probe".into(),
            kind: "video".into(),
            size: [1.0, 1.0],
            color_linear: [0.0; 4],
        };
        let decode_calls = std::cell::Cell::new(0usize);
        let before_decode = load_gpu_source_with_video_decoder(
            &item,
            requested,
            crate::gpu_mesh_textures::Interpretation::Color,
            false,
            &|| true,
            |_, _, _| {
                decode_calls.set(decode_calls.get() + 1);
                panic!("pre-cancelled source must not decode");
            },
        );
        assert!(matches!(before_decode, Err(ref err) if err.code == "CANCELLED"));
        assert_eq!(decode_calls.get(), 0);

        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let decode_calls = std::cell::Cell::new(0usize);
        let after_decode = load_gpu_source_with_video_decoder(
            &item,
            requested,
            crate::gpu_mesh_textures::Interpretation::Color,
            false,
            &|| cancelled.load(std::sync::atomic::Ordering::SeqCst),
            |_, time, cancel| {
                decode_calls.set(decode_calls.get() + 1);
                assert!(!cancel());
                cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
                let raster = crate::gpu_media::DecodedRaster {
                    width: 1,
                    height: 1,
                    channels: 4,
                    sample_bits: 8,
                    transfer_srgb: true,
                    source_transfer: 0,
                    source_primaries: 0,
                    channel_order: crate::gpu_media::ChannelOrder::Native,
                    alpha_mode: crate::gpu_media::AlphaMode::Straight,
                    bytes: std::sync::Arc::from([0u8, 0, 0, 255]),
                };
                Ok((
                    media::DecodedVideoFrame {
                        pixels: media::DecodedVideoPixels::Packed(std::sync::Arc::new(raster)),
                        pts: time,
                        full_size: [1, 1],
                        pixel_aspect: 1.0,
                        rotation_degrees: 0,
                        display_size: [1, 1],
                        decoder: "test".into(),
                    },
                    "same-source-key".into(),
                ))
            },
        );
        assert!(matches!(after_decode, Err(ref err) if err.code == "CANCELLED"));
        assert_eq!(decode_calls.get(), 1);
    }

    #[test]
    fn nested_material_workflow_guard_rejects_cycles_and_bounds_depth() {
        let doc = crate::editor::demo();
        let first = GpuMapEvaluationGuard::enter(&doc, "workflow:node-a:Image").unwrap();
        assert!(GpuMapEvaluationGuard::enter(&doc, "workflow:node-a:Image").is_err());
        drop(first);

        let mut guards = Vec::new();
        for index in 0..MAX_NESTED_GPU_MAP_EVALUATIONS {
            guards.push(
                GpuMapEvaluationGuard::enter(&doc, &format!("workflow:node-{index}:Image"))
                    .unwrap(),
            );
        }
        assert!(GpuMapEvaluationGuard::enter(&doc, "workflow:too-deep:Image").is_err());
        drop(guards);
    }

    #[test]
    fn cpu_texture_work_counter_covers_conversion_and_mip_filtering() {
        reset_cpu_texture_pixel_work();
        let raster = media::Raster {
            width: 2,
            height: 2,
            rgba: vec![
                255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
            ],
            linear: None,
        };
        let mut texture = Texture {
            levels: Vec::new(),
            mapping: Mapping::default(),
            width: 2,
            height: 2,
            pixels: linear_pixels(&raster),
            uvs: Default::default(),
        };
        texture.build_mips();
        assert_eq!(cpu_texture_pixel_work(), 5);
    }

    #[test]
    fn resident_base_and_normal_loaders_refuse_unsupported_sources_without_cpu_pixels() {
        let (mut doc, layer_id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        crate::editor::feature(&mut doc, "mesh-textures.v1");
        crate::editor::feature(&mut doc, "primitive-textures.v1");
        let source_id = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .source
            .clone()
            .unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .clone();
        for kind in ["vector", "text", "mesh"] {
            doc.assets
                .iter_mut()
                .find(|item| item.id == source_id)
                .unwrap()
                .kind = kind.to_owned();
            let mut surface = lighting::surface(&doc, &layer_id).unwrap();
            surface.enabled = true;
            surface.texture = Some(source_id.clone());
            let mut materials = serde_json::Map::new();
            materials.insert(layer_id.clone(), serde_json::to_value(&surface).unwrap());
            doc.extensions.insert(
                lighting::EXT.into(),
                serde_json::json!({
                    "version": 1,
                    "materials": materials,
                    "lights": {}
                }),
            );

            reset_cpu_texture_pixel_work();
            let base = load_gpu_base_source(&doc, &layer, Time::new(0, 1).unwrap(), &|| false);
            let base_error = match base {
                Err(error) => error,
                Ok(_) => panic!("unsupported resident base source must be refused"),
            };
            assert_eq!(base_error.code, "GPU_UNSUPPORTED", "base kind {kind}");
            assert_eq!(cpu_texture_pixel_work(), 0);

            surface.texture = None;
            surface.maps.normal = Some(source_id.clone());
            let mut materials = serde_json::Map::new();
            materials.insert(layer_id.clone(), serde_json::to_value(&surface).unwrap());
            doc.extensions.insert(
                lighting::EXT.into(),
                serde_json::json!({
                    "version": 1,
                    "materials": materials,
                    "lights": {}
                }),
            );
            reset_cpu_texture_pixel_work();
            let normal = load_gpu_normal_source(&doc, &layer, Time::new(0, 1).unwrap(), &|| false);
            let normal_error = match normal {
                Err(error) => error,
                Ok(_) => panic!("unsupported resident normal source must be refused"),
            };
            assert_eq!(normal_error.code, "GPU_UNSUPPORTED", "normal kind {kind}");
            assert_eq!(cpu_texture_pixel_work(), 0);
        }
    }

    #[test]
    #[ignore = "requires host Metal GPU and FFmpeg; forces raw fallback through mesh Color and NumericData callers"]
    fn mesh_video_color_and_numeric_sources_use_forced_fallback_gpu_upload() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let requested = Time::new(19, 12).unwrap();
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.display().to_string()),
            duration: None,
            id: "mesh-forced-video".into(),
            name: "Mesh forced video".into(),
            kind: "video".into(),
            size: [960.0, 540.0],
            color_linear: [0.0; 4],
        };
        for interpretation in [
            crate::gpu_mesh_textures::Interpretation::Color,
            crate::gpu_mesh_textures::Interpretation::NumericData,
        ] {
            reset_cpu_texture_pixel_work();
            let source = load_gpu_source_with_video_decoder(
                &item,
                requested,
                interpretation,
                false,
                &|| false,
                |path, time, cancelled| {
                    media::decode_gpu_video_source_forced_ffmpeg_test(path, time, cancelled)
                },
            )
            .unwrap();
            assert_eq!(source.decoder, "ffmpeg-fallback-raw-test");
            let pts = source.pts.expect("video source must retain decoded PTS");
            assert_eq!(
                i128::from(pts.num) * i128::from(requested.den),
                i128::from(requested.num) * i128::from(pts.den)
            );
            assert_eq!(source.source_size, [960, 540]);
            assert_eq!(
                (source.texture.width(), source.texture.height()),
                (960, 540)
            );
            assert_eq!(source.texture.interpretation(), interpretation);
            assert_eq!(cpu_texture_pixel_work(), 0);
            let pixels = source.texture.readback_level(0).unwrap();
            let distinct = pixels
                .iter()
                .map(|pixel| [pixel[0].to_bits(), pixel[1].to_bits(), pixel[2].to_bits()])
                .collect::<std::collections::HashSet<_>>();
            assert!(
                distinct.len() >= 8,
                "{interpretation:?} upload returned only {} distinct colors",
                distinct.len()
            );
            if interpretation == crate::gpu_mesh_textures::Interpretation::NumericData {
                assert!(pixels
                    .iter()
                    .all(|pixel| (pixel[3] - 1.0).abs() <= f32::EPSILON));
            }
        }

        let high_depth_fixture =
            media::gpu_video_source_tests::generated_yuv420p10_fixture().unwrap();
        let high_depth_item = crate::document::ProjectItem {
            path: Some(high_depth_fixture.video.display().to_string()),
            ..item
        };
        reset_cpu_texture_pixel_work();
        let numeric = load_gpu_source_with_video_decoder(
            &high_depth_item,
            Time::new(0, 1).unwrap(),
            crate::gpu_mesh_textures::Interpretation::NumericData,
            false,
            &|| false,
            |path, time, cancelled| {
                media::decode_gpu_video_source_forced_ffmpeg_test(path, time, cancelled)
            },
        )
        .unwrap();
        assert_eq!(numeric.source_size, [64, 48]);
        assert_eq!(
            numeric.texture.interpretation(),
            crate::gpu_mesh_textures::Interpretation::NumericData
        );
        assert_eq!(cpu_texture_pixel_work(), 0);
        let numeric_pixels = numeric.texture.readback_level(0).unwrap();
        assert!(numeric_pixels.iter().all(|pixel| pixel[3] == 1.0));
        let legacy = media::gpu_video_source_tests::legacy_png_raster(
            &high_depth_fixture.video,
            Time::new(0, 1).unwrap(),
            1920,
        )
        .unwrap();
        assert_eq!([legacy.width, legacy.height], numeric.source_size);
        let expected_numeric = data_pixels(&legacy, false);
        assert_eq!(
            cpu_texture_pixel_work(),
            u64::from(legacy.width) * u64::from(legacy.height)
        );
        reset_cpu_texture_pixel_work();
        let encoded_u16 =
            |value: f32| -> u16 { (value.clamp(0.0, 1.0) * 65535.0 + 0.5).floor() as u16 };
        for (index, pixel) in numeric_pixels.iter().enumerate() {
            for channel in 0..3 {
                let expected = encoded_u16(expected_numeric[index][channel]);
                let actual = encoded_u16(pixel[channel]);
                assert_eq!(
                    actual, expected,
                    "high-depth NumericData RGB48 oracle mismatch at pixel {index}, channel {channel}"
                );
            }
        }
        assert!(
            numeric_pixels
                .iter()
                .map(|pixel| [pixel[0].to_bits(), pixel[1].to_bits(), pixel[2].to_bits()])
                .collect::<std::collections::HashSet<_>>()
                .len()
                >= 8
        );
    }

    #[test]
    fn replaced_source_gets_a_distinct_gpu_cache_identity() {
        let path = std::env::temp_dir().join(format!(
            "aetherflow-gpu-source-identity-{}-{}.bin",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, b"old source bytes").unwrap();
        let first = media::gpu_source_cache_key(&path).unwrap();
        std::fs::write(&path, b"replacement source bytes").unwrap();
        let second = media::gpu_source_cache_key(&path).unwrap();
        assert_ne!(
            first, second,
            "fixture must represent a changed file identity"
        );
        let _ = std::fs::remove_file(path);
    }
}
