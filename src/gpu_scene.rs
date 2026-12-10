//! GPU rasterization of unmasked mesh groups; shared CPU scene preparation.
//! One reusable wgpu context, tile lists bounded to 2M references, no frame cache.
use crate::{
    document::{Document, Layer},
    error,
    gpu::Gpu,
    Result,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};
use wgpu::util::DeviceExt;
static CACHE_EPOCH: AtomicU64 = AtomicU64::new(0);
/// Scene packet offsets are stored as f32 integers in the established shader
/// ABI. Keep atlas addresses within the exactly representable integer range.
pub const MAX_EXACT_ATLAS_TEXELS: usize = 1 << 24;
thread_local! { static TEXTURE_UPLOAD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
thread_local! { static SCENE_ATLAS_TRANSFERS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) }; }
thread_local! { static SCENE_TRIANGLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
thread_local! { static SCENE_TRACE_PIXEL: std::cell::Cell<Option<(u32, u32)>> = const { std::cell::Cell::new(None) }; }
#[cfg(test)]
thread_local! { static SCENE_TRACE_RESULT: std::cell::RefCell<Option<Vec<u32>>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
pub(crate) const SCENE_TRACE_WORDS_PER_SAMPLE: usize = 152;
#[cfg(test)]
const SCENE_TRACE_MAX_SAMPLES: usize = 64;

#[cfg(test)]
pub(crate) fn set_scene_trace_pixel(x: u32, y: u32) {
    SCENE_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    SCENE_TRACE_PIXEL.with(|pixel| pixel.set(Some((x, y))));
}

#[cfg(test)]
pub(crate) fn take_scene_trace() -> Option<Vec<u32>> {
    SCENE_TRACE_PIXEL.with(|pixel| pixel.set(None));
    SCENE_TRACE_RESULT.with(|result| result.borrow_mut().take())
}
/// Texture bytes uploaded by the last mesh dispatch on this thread.
pub fn last_texture_upload_bytes() -> usize {
    TEXTURE_UPLOAD.with(|v| v.get())
}
/// CPU atlas bytes and direct GPU-copy bytes from the last resident scene dispatch.
pub fn last_scene_atlas_transfer_bytes() -> (usize, usize) {
    SCENE_ATLAS_TRANSFERS.with(|v| v.get())
}
/// Triangle records in the last resident scene dispatch.
pub fn last_scene_triangle_count() -> usize {
    SCENE_TRIANGLES.with(|v| v.get())
}

#[derive(Default)]
struct AtlasUpload {
    offset: usize,
    bytes: Vec<u8>,
}
impl AtlasUpload {
    fn matches(&self, offset: usize, bytes: &[u8]) -> bool {
        self.offset == offset && self.bytes == bytes
    }
    fn remember(&mut self, offset: usize, bytes: &[u8]) {
        self.offset = offset;
        self.bytes.clear();
        self.bytes.extend_from_slice(bytes);
    }
}
static GPU: OnceLock<Mutex<std::result::Result<Resources, String>>> = OnceLock::new();
thread_local! { static USED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Consume the calling render thread's acceleration marker (including nested comps).
pub fn take_used() -> bool {
    USED.with(|v| v.replace(false))
}
thread_local! { static LAST_ERROR: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }
pub fn last_error() -> Option<String> {
    LAST_ERROR.with(|v| v.borrow().clone())
}
pub(crate) fn record_error(error: &crate::Error) {
    LAST_ERROR.with(|v| *v.borrow_mut() = Some(error.to_string()));
}
fn fail(e: impl std::fmt::Display) -> crate::Error {
    error("GPU_SCENE_ERROR", "scene3d", &e.to_string())
}

pub(crate) fn max_scene_atlas_texels() -> Result<usize> {
    let context = crate::gpu_context::shared().map_err(fail)?;
    let limits = context.device.limits();
    Ok(max_scene_atlas_texels_for_limits(
        limits.max_storage_buffer_binding_size,
        limits.max_buffer_size,
        crate::gpu_context::MAX_GPU_TRANSIENT_BYTES,
    ))
}

fn max_scene_atlas_texels_for_limits(
    storage_binding_bytes: u64,
    max_buffer_bytes: u64,
    budget_bytes: u64,
) -> usize {
    storage_binding_bytes
        .min(max_buffer_bytes)
        .min(budget_bytes)
        .checked_div(16)
        .unwrap_or(0)
        .min(MAX_EXACT_ATLAS_TEXELS as u64) as usize
}

fn scene_working_set_fits(
    input_bytes: u64,
    source_texture_bytes: u64,
    output_bytes: u64,
    readback_bytes: u64,
    budget_bytes: u64,
) -> bool {
    input_bytes
        .checked_add(source_texture_bytes)
        .and_then(|bytes| bytes.checked_add(output_bytes))
        .and_then(|bytes| bytes.checked_add(readback_bytes))
        .is_some_and(|bytes| bytes <= budget_bytes)
}
/// Prepared flat source planes may enter the existing Surface shader only
/// when the material has no authored base Image input to replace. Other
/// material maps remain available to the normal resident material path.
pub(crate) fn prepared_flat_surface_can_be_lit(surface: Option<&crate::lighting::Surface>) -> bool {
    surface.is_some_and(|surface| {
        surface.enabled
            && surface.transmission == 0.
            && surface.texture.is_none()
            && !surface.maps.workflow.contains_key("Image")
            && !surface.maps.recipes.contains_key("Image")
    })
}

pub fn eligible(doc: &Document, layers: &[&Layer]) -> bool {
    eligible_with_background_input(doc, layers, false)
}

pub(crate) fn eligible_with_background(doc: &Document, layers: &[&Layer]) -> bool {
    eligible_with_background_input(doc, layers, true)
}

fn eligible_with_background_input(
    doc: &Document,
    layers: &[&Layer],
    has_gpu_background: bool,
) -> bool {
    !layers.is_empty()
        && layers.iter().all(|l| {
            let nested_source_plane = l.source.as_ref().is_some_and(|source| {
                doc.compositions
                    .iter()
                    .any(|composition| &composition.id == source)
            });
            let direct_image_video = l.source.as_ref().is_some_and(|source| {
                doc.assets.iter().any(|asset| {
                    &asset.id == source && matches!(asset.kind.as_str(), "image" | "video")
                })
            });
            let direct_vector_text = l.source.as_ref().is_some_and(|source| {
                doc.assets.iter().any(|asset| {
                    &asset.id == source
                        && matches!(asset.kind.as_str(), "vector" | "text")
                        && l.extrusion.is_none()
                })
            });
            let generated_shape_solid = (l.shape.is_some() || l.kind == "shape")
                && l.source.as_ref().is_none_or(|source| {
                    doc.assets
                        .iter()
                        .any(|asset| &asset.id == source && asset.kind == "solid")
                });
            let source_plane = nested_source_plane || direct_image_video;
            let prepared_direct_source = direct_image_video
                && (l.shape.is_some()
                    || !l.masks.is_empty()
                    || l.effects.iter().any(|effect| effect.enabled));
            let prepared_artwork_source = direct_vector_text;
            let prepared_shape_solid = generated_shape_solid
                || (l.kind == "solid"
                    && (l.shape.is_some()
                        || l.source.as_ref().is_some_and(|source| {
                            doc.assets.iter().any(|asset| {
                                &asset.id == source
                                    && asset.kind == "solid"
                                    && asset.path_geometry.is_some()
                            })
                        })
                        || !l.masks.is_empty()
                        || l.effects.iter().any(|effect| effect.enabled))
                    && l.source.as_ref().is_none_or(|source| {
                        doc.assets
                            .iter()
                            .any(|asset| &asset.id == source && asset.kind == "solid")
                    }));
            let surface = crate::lighting::surface(doc, &l.id);
            let unlit_prepared_surface = surface
                .as_ref()
                .is_none_or(|surface| !surface.enabled && surface.transmission == 0.);
            let lit_prepared_surface = prepared_flat_surface_can_be_lit(surface.as_ref());
            let source_only_prepared_surface = prepared_artwork_source
                || (prepared_shape_solid
                    && l.kind == "solid"
                    && (!l.masks.is_empty() || l.effects.iter().any(|effect| effect.enabled)));
            // The CPU compositor treats non-extruded artwork and masked/effected
            // solid source planes as source-only. Their attached Surface record,
            // including transmission, is unused by that established branch.
            let transmission_free = has_gpu_background
                || source_plane
                || source_only_prepared_surface
                || crate::lighting::surface(doc, &l.id)
                    .is_none_or(|surface| surface.transmission == 0.);
            l.camera.is_some()
                || l.kind == "null"
                || l.light.is_some()
                || (transmission_free
                    && l.matte.is_none()
                    && !crate::roto::attached(doc, l)
                    && (nested_source_plane
                        // Nested compositions and direct rasters with local
                        // shape/mask/effect work are prepared as a complete
                        // GPU frame before the result becomes a 3D plane.
                        || prepared_direct_source
                        || source_only_prepared_surface
                        || (prepared_shape_solid
                            && (unlit_prepared_surface
                                || (l.shape.is_some()
                                    && l.masks.is_empty()
                                    && l.effects.iter().all(|effect| !effect.enabled)
                                    && lit_prepared_surface)))
                        || (l.shape.is_none()
                            && l.masks.is_empty()
                            && l.effects.iter().all(|e| !e.enabled)
                            && ((l.kind == "solid"
                                && l.source.as_ref().is_none_or(|id| {
                                    doc.assets.iter().any(|a| {
                                        &a.id == id
                                            && a.kind == "solid"
                                            && a.path_geometry.is_none()
                                    })
                                }))
                                || l.source.as_ref().is_some_and(|id| {
                                    doc.assets.iter().any(|a| {
                                        &a.id == id
                                            && (a.kind == "mesh"
                                                || (a.kind == "text" && l.extrusion.is_some())
                                                || matches!(a.kind.as_str(), "image" | "video"))
                                    })
                                })))))
        })
}
pub(crate) struct Triangle {
    /// 64 records are the established material/light payload. Records 64–68
    /// carry either optional GPU-displacement camera/height settings or
    /// high/low perspective planes (selected by record 71); records 69–71
    /// retain their emission/unlit/feature metadata roles.
    pub packet: [[f32; 4]; 72],
    pub bounds: [usize; 4],
}

pub(crate) struct TextureAtlasCopy {
    /// Destination texel offset in the packed scene atlas.
    pub offset: usize,
    pub texture: std::sync::Arc<crate::gpu_mesh_textures::GpuMeshTexture>,
}
pub(crate) struct CpuTextureAtlasCopy {
    /// Destination texel offset in the packed scene atlas.
    pub offset: usize,
    pub pixels: Vec<[f32; 4]>,
}
#[cfg(test)]
fn pack(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    texels: &[[f32; 4]],
) -> Result<Vec<u8>> {
    if texels.iter().flatten().any(|value| !value.is_finite()) {
        return Err(fail("nonfinite reference atlas pixel"));
    }
    pack_scene(w, h, samples, triangles, texels, &[], &[], &[])
}
#[allow(clippy::too_many_arguments)]
fn pack_scene(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    texels: &[[f32; 4]],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    background: &[[f32; 4]],
) -> Result<Vec<u8>> {
    let (prefix, suffix, atlas_offset_words, atlas_texel_count) = pack_scene_sections(
        w,
        h,
        samples,
        triangles,
        texels.len(),
        occluders,
        transparent_occluders,
        background,
    )?;
    let atlas_bytes = texels
        .iter()
        .flat_map(|value| value.iter().flat_map(|component| component.to_le_bytes()))
        .collect::<Vec<_>>();
    let expected_atlas_bytes = atlas_texel_count
        .checked_mul(16)
        .ok_or_else(|| fail("scene atlas size overflow"))?;
    if atlas_bytes.len() != expected_atlas_bytes {
        return Err(fail("scene atlas packing mismatch"));
    }
    let mut input = Vec::with_capacity(prefix.len() + atlas_bytes.len() + suffix.len());
    input.extend_from_slice(&prefix);
    input.extend_from_slice(&atlas_bytes);
    input.extend_from_slice(&suffix);
    let expected_offset = u32::from_le_bytes(input[20..24].try_into().unwrap()) as usize * 4;
    if expected_offset != atlas_offset_words * 4 {
        return Err(fail("scene atlas offset mismatch"));
    }
    Ok(input)
}

/// Build the CPU-planned scene header/geometry and post-atlas records without
/// materializing atlas pixels. The resident route uploads only metadata and
/// CPU-only map ranges; file-backed textures are copied directly by GPU.
#[allow(clippy::too_many_arguments)]
fn pack_scene_sections(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    atlas_texel_count: usize,
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    background: &[[f32; 4]],
) -> Result<(Vec<u8>, Vec<u8>, usize, usize)> {
    if w == 0
        || h == 0
        || w > crate::document::MAX_GPU_CANVAS_DIMENSION
        || h > crate::document::MAX_GPU_CANVAS_DIMENSION
        || w as u64 * h as u64 > crate::document::MAX_GPU_CANVAS_PIXELS
        || ![1, 4, 16, 64].contains(&samples)
        || triangles.len() > 65536
        || occluders.len() > 4096
        || occluders.iter().flatten().flatten().any(|v| !v.is_finite())
        || transparent_occluders.len() > 4096
        || transparent_occluders.iter().any(|occluder| {
            occluder.triangle.iter().flatten().any(|v| !v.is_finite())
                || !occluder.transmission.is_finite()
                || !occluder.color.iter().all(|v| v.is_finite())
        })
        || (!background.is_empty() && background.len() != w as usize * h as usize)
        || background.iter().flatten().any(|v| !v.is_finite())
        || atlas_texel_count > MAX_EXACT_ATLAS_TEXELS
    {
        return Err(fail(
            "scene dimensions/triangle count exceed GPU planning bounds",
        ));
    }
    let cols = w.div_ceil(16) as usize;
    let rows = h.div_ceil(16) as usize;
    let mut bins = vec![Vec::new(); cols * rows];
    let mut references = 0usize;
    for (index, t) in triangles.iter().enumerate() {
        if t.packet.iter().flatten().any(|v| !v.is_finite()) {
            return Err(fail("nonfinite geometry"));
        }
        if t.packet[57][0] != 0. && atlas_texel_count < 43691 {
            return Err(fail("missing environment reflection atlas"));
        }
        for (slot, mip) in [(18, 20), (58, 59), (60, 61)] {
            let info = t.packet[slot];
            if info[3] != 0. {
                let valid = info[..3]
                    .iter()
                    .all(|v| *v >= 0. && v.fract() == 0. && *v <= MAX_EXACT_ATLAS_TEXELS as f32);
                if !valid
                    || info[1] < 1.
                    || info[2] < 1.
                    || info[0] as u64 + (info[1] as u64) * (info[2] as u64)
                        > atlas_texel_count as u64
                {
                    return Err(fail("invalid texture atlas reference"));
                }
            }
            let levels = t.packet[mip][0];
            if !(0. ..=13.).contains(&levels) || levels.fract() != 0. {
                return Err(fail("invalid mip count"));
            }
            if info[3] != 0. {
                let (mut end, mut width, mut height) =
                    (info[0] as usize, info[1] as usize, info[2] as usize);
                for _ in 0..=levels as usize {
                    end += width * height;
                    width = (width / 2).max(1);
                    height = (height / 2).max(1);
                }
                if end > atlas_texel_count {
                    return Err(fail("invalid mip atlas reference"));
                }
            }
        }
        let [x, y, right, bottom] = t.bounds;
        if x > right || y > bottom || right > w as usize || bottom > h as usize {
            return Err(fail("invalid triangle bounds"));
        }
        if x == right || y == bottom {
            continue;
        }
        for by in y / 16..bottom.div_ceil(16) {
            for bx in x / 16..right.div_ceil(16) {
                references += 1;
                if references > 2_097_152 {
                    return Err(fail("scene tile references exceed bounded planner"));
                }
                bins[by * cols + bx].push(index as u32);
            }
        }
    }
    let header = 8 + bins.len() * 2;
    let triangle_start = header + references;
    let mut words = vec![0u32; header];
    words[..4].copy_from_slice(&[w, h, cols as u32, triangle_start as u32]);
    words[4] = samples;
    for (i, bin) in bins.iter().enumerate() {
        words[8 + i * 2] = words.len() as u32;
        words.extend(bin);
        words[9 + i * 2] = words.len() as u32;
    }
    words.extend(
        triangles
            .iter()
            .flat_map(|t| t.packet.iter().flatten())
            .map(|v| v.to_bits()),
    );
    words[5] = words.len() as u32;
    let atlas_offset_words = words.len();
    let post_atlas_words = atlas_texel_count
        .checked_mul(4)
        .and_then(|value| atlas_offset_words.checked_add(value))
        .ok_or_else(|| fail("scene atlas offset overflow"))?;
    words[6] = u32::try_from(post_atlas_words).map_err(|_| fail("scene input too large"))?;
    // Keep the established header size. The low 16 bits are opaque records;
    // the high 16 bits are transparent records with a transport payload.
    words[7] = occluders.len() as u32 | ((transparent_occluders.len() as u32) << 16);
    let mut suffix_words = Vec::new();
    for triangle in occluders {
        for point in triangle {
            suffix_words.extend(point.map(|v| (v as f32).to_bits()));
            suffix_words.push(0);
        }
    }
    for occluder in transparent_occluders {
        for point in &occluder.triangle {
            suffix_words.extend(point.map(|v| (v as f32).to_bits()));
            suffix_words.push(0);
        }
        suffix_words.extend(
            [
                occluder.transmission.clamp(0., 1.),
                occluder.color[0].clamp(0., 1.),
                occluder.color[1].clamp(0., 1.),
                occluder.color[2].clamp(0., 1.),
            ]
            .map(|v| (v as f32).to_bits()),
        );
    }
    suffix_words.extend(background.iter().flatten().map(|v| v.to_bits()));
    let prefix = words
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let suffix = suffix_words
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    Ok((prefix, suffix, atlas_offset_words, atlas_texel_count))
}

#[cfg(test)]
fn scene_trace_shader_source() -> String {
    let replace_once = |source: String, marker: &str, replacement: &str| {
        let count = source.matches(marker).count();
        assert_eq!(
            count, 1,
            "scene trace marker must occur exactly once: {marker}"
        );
        source.replacen(marker, replacement, 1)
    };
    let source = replace_once(
        include_str!("../shaders/scene.wgsl").to_owned(),
        "@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;",
        "@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;\n@group(0) @binding(3) var<storage, read_write> trace: array<u32>;",
    );
    let source = replace_once(
        source,
        "rgba = vec4<f32>(rgb*rgba.a,rgba.a);",
        r#"rgba = vec4<f32>(rgb*rgba.a,rgba.a);
            if id.x == trace[0] && id.y == trace[1] && sample == 0u {
                trace[2] = data[index]; trace[3] = sample;
                trace[4] = bitcast<u32>(a); trace[5] = bitcast<u32>(b); trace[6] = bitcast<u32>(c); trace[7] = bitcast<u32>(z);
                trace[8] = bitcast<u32>(point.x); trace[9] = bitcast<u32>(point.y); trace[10] = bitcast<u32>(point.z);
                trace[11] = bitcast<u32>(view.x); trace[12] = bitcast<u32>(view.y); trace[13] = bitcast<u32>(view.z);
                trace[14] = bitcast<u32>(n.x); trace[15] = bitcast<u32>(n.y); trace[16] = bitcast<u32>(n.z);
                trace[17] = bitcast<u32>(l.x); trace[18] = bitcast<u32>(l.y); trace[19] = bitcast<u32>(l.z);
                trace[20] = bitcast<u32>(diffuse); trace[21] = bitcast<u32>(roughness); trace[22] = bitcast<u32>(exponent); trace[23] = bitcast<u32>(spec);
                trace[24] = bitcast<u32>(color.x); trace[25] = bitcast<u32>(color.y); trace[26] = bitcast<u32>(color.z);
                trace[27] = bitcast<u32>(rgb.x); trace[28] = bitcast<u32>(rgb.y); trace[29] = bitcast<u32>(rgb.z);
                trace[30] = bitcast<u32>(rgba.x); trace[31] = bitcast<u32>(rgba.y); trace[32] = bitcast<u32>(rgba.z); trace[33] = bitcast<u32>(rgba.a);
                trace[34] = bitcast<u32>(model.y); trace[35] = bitcast<u32>(model.z); trace[36] = bitcast<u32>(model.w); trace[37] = bitcast<u32>(occlusion); trace[51]=bitcast<u32>(direction.w);
            }"#,
    );
    let source = replace_once(
        source,
        "let sampled_background=background_refraction(p,refraction_normal,model.w);",
        "let sampled_background=background_refraction(p,refraction_normal,model.w);\n                    if id.x == trace[0] && id.y == trace[1] && sample < 64u { trace[143]=bitcast<u32>(sampled_background.r); trace[144]=bitcast<u32>(sampled_background.g); trace[145]=bitcast<u32>(sampled_background.b); trace[146]=bitcast<u32>(sampled_background.a); trace[147]=bitcast<u32>(refraction_normal.x); trace[148]=bitcast<u32>(refraction_normal.y); trace[149]=bitcast<u32>(refraction_normal.z); trace[150]=bitcast<u32>(data[4]); trace[151]=bitcast<u32>(sample); }",
    );
    let source = replace_once(
        source,
        "let value=sample_image(maps,uv,mapping,lod);params.x=value.r;model.z=value.g;occlusion=value.b;",
        "let value=sample_image(maps,uv,mapping,lod);params.x=value.r;model.z=value.g;occlusion=value.b;\n                if id.x == trace[0] && id.y == trace[1] && sample == 0u { trace[52]=bitcast<u32>(maps.x); trace[53]=bitcast<u32>(maps.y); trace[54]=bitcast<u32>(maps.z); trace[55]=bitcast<u32>(maps.w); trace[56]=bitcast<u32>(uv.x); trace[57]=bitcast<u32>(uv.y); trace[58]=bitcast<u32>(value.r); trace[59]=bitcast<u32>(value.g); trace[60]=bitcast<u32>(value.b); trace[61]=bitcast<u32>(value.a); trace[62]=bitcast<u32>(lod); }",
    );
    let source = replace_once(
        source,
        "rgb+=radiance.xyz*radiance.w*attenuation*transport*response;",
        r#"rgb+=radiance.xyz*radiance.w*attenuation*transport*response;
                if id.x == trace[0] && id.y == trace[1] && sample == 0u {
                    trace[38] = index;
                    trace[39] = bitcast<u32>(direction.x); trace[40] = bitcast<u32>(direction.y); trace[41] = bitcast<u32>(direction.z);
                    trace[42] = bitcast<u32>(diffuse); trace[43] = bitcast<u32>(transport.x); trace[44] = bitcast<u32>(transport.y); trace[45] = bitcast<u32>(transport.z);
                    trace[46] = bitcast<u32>(response.x); trace[47] = bitcast<u32>(response.y); trace[48] = bitcast<u32>(response.z);
                    trace[49] = bitcast<u32>(attenuation); trace[50] = bitcast<u32>(radiance.w);
                }"#,
    );
    let source = replace_once(
        source,
        "let env=vector(base,57u);",
        r#"if id.x == trace[0] && id.y == trace[1] && sample == 0u {
                trace[63]=bitcast<u32>(irradiance.x); trace[64]=bitcast<u32>(irradiance.y); trace[65]=bitcast<u32>(irradiance.z);
                trace[66]=bitcast<u32>(rgb.x); trace[67]=bitcast<u32>(rgb.y); trace[68]=bitcast<u32>(rgb.z);
                for(var sh=0u;sh<9u;sh+=1u) { let coefficient=vector(base,48u+sh); trace[69u+sh*3u]=bitcast<u32>(coefficient.x); trace[70u+sh*3u]=bitcast<u32>(coefficient.y); trace[71u+sh*3u]=bitcast<u32>(coefficient.z); }
            }
            let env=vector(base,57u);"#,
    );
    let source = replace_once(
        source,
        "result = rgba;",
        r#"result = rgba;
        if id.x == trace[0] && id.y == trace[1] && sample == 0u {
            trace[2]=data[index]; trace[7]=bitcast<u32>(z); trace[97]+=1u;
            trace[98]=bitcast<u32>(s0.x); trace[99]=bitcast<u32>(s0.y); trace[100]=bitcast<u32>(s0.z);
            trace[101]=bitcast<u32>(s1.x); trace[102]=bitcast<u32>(s1.y); trace[103]=bitcast<u32>(s1.z);
            trace[104]=bitcast<u32>(s2.x); trace[105]=bitcast<u32>(s2.y); trace[106]=bitcast<u32>(s2.z);
            trace[107]=bitcast<u32>(area); trace[108]=bitcast<u32>(p.x); trace[109]=bitcast<u32>(p.y);
            trace[110]=bitcast<u32>(edge(s1.xy,s2.xy,p)); trace[111]=bitcast<u32>(edge(s2.xy,s0.xy,p));
            trace[112]=bitcast<u32>(a); trace[113]=bitcast<u32>(b); trace[114]=bitcast<u32>(c);
            trace[115]=bitcast<u32>(a*s0.z); trace[116]=bitcast<u32>(b*s1.z); trace[117]=bitcast<u32>(c*s2.z);
            let uv0=vector(base,15u).xy; let uv1=vector(base,16u).xy; let uv2=vector(base,17u).xy;
            trace[118]=bitcast<u32>(uv0.x); trace[119]=bitcast<u32>(uv0.y); trace[120]=bitcast<u32>(uv1.x); trace[121]=bitcast<u32>(uv1.y); trace[122]=bitcast<u32>(uv2.x); trace[123]=bitcast<u32>(uv2.y);
            trace[124]=bitcast<u32>(a*s0.z*uv0.x); trace[125]=bitcast<u32>(b*s1.z*uv1.x); trace[126]=bitcast<u32>(c*s2.z*uv2.x);
        trace[127]=bitcast<u32>(a*s0.z*uv0.y); trace[128]=bitcast<u32>(b*s1.z*uv1.y); trace[129]=bitcast<u32>(c*s2.z*uv2.y);
        let depth_pair=scene_plane_pair(base,0u,p); let u_pair=scene_plane_pair(base,1u,p); let v_pair=scene_plane_pair(base,2u,p);
        trace[130]=bitcast<u32>(vector(base,71u).x); trace[131]=bitcast<u32>(depth_pair.x); trace[132]=bitcast<u32>(depth_pair.y);
        trace[133]=bitcast<u32>(u_pair.x); trace[134]=bitcast<u32>(u_pair.y); trace[135]=bitcast<u32>(v_pair.x); trace[136]=bitcast<u32>(v_pair.y);
        trace[137]=bitcast<u32>(scene_plane_ratio(base,1u,p)); trace[138]=bitcast<u32>(scene_plane_ratio(base,2u,p));
        trace[139]=bitcast<u32>(legacy_z); trace[140]=bitcast<u32>(scene_plane_value(base,0u,p));
        trace[141]=bitcast<u32>((a*s0.z*uv0.x+b*s1.z*uv1.x+c*s2.z*uv2.x)/legacy_z);
        trace[142]=bitcast<u32>((a*s0.z*uv0.y+b*s1.z*uv1.y+c*s2.z*uv2.y)/legacy_z);
        }"#,
    );
    let source = replace_once(
        source,
        "accumulated += result / f32(data[4]);",
        "if id.x == trace[0] && id.y == trace[1] && sample == 0u { trace[96]=bitcast<u32>(depth); }\n    accumulated += result / f32(data[4]);",
    );
    let mut source = source.replace("sample == 0u", "sample < 64u");
    for index in 2..SCENE_TRACE_WORDS_PER_SAMPLE {
        for separator in [" =", "=", "+="] {
            let source_index = format!("trace[{index}]{separator}");
            let sample_index = format!(
                "trace[{}u * sample + {index}u]{separator}",
                SCENE_TRACE_WORDS_PER_SAMPLE
            );
            source = source.replace(&source_index, &sample_index);
        }
    }
    assert!(source.contains("var<storage, read_write> trace: array<u32>;"));
    assert!(source.contains("trace[152u * sample + 37u] = bitcast<u32>(occlusion);"));
    assert_eq!(source.matches("trace[152u * sample + 97u]+=1u;").count(), 1);
    source
}

struct SceneRenderRequest<'a> {
    size: [u32; 2],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    gpu_background: Option<&'a crate::gpu_frame::GpuFrame>,
    prefix: &'a [u8],
    suffix: &'a [u8],
    atlas_texel_count: usize,
    cpu_atlas_copies: &'a [CpuTextureAtlasCopy],
    atlas_copies: &'a [TextureAtlasCopy],
}

struct Resources {
    gpu: Gpu,
    pipeline: wgpu::ComputePipeline,
    #[cfg(test)]
    trace_pipeline: wgpu::ComputePipeline,
    empty_background: wgpu::Texture,
    frame_copy_pipeline: wgpu::ComputePipeline,
    buffers: Option<Buffers>,
    epoch: u64,
}
struct Buffers {
    input: wgpu::Buffer,
    output: wgpu::Buffer,
    readback: wgpu::Buffer,
    input_size: u64,
    output_size: u64,
    atlas: AtlasUpload,
}
impl Resources {
    fn new() -> Result<Self> {
        let gpu = Gpu::new()?;
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Shared mesh scene"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/scene.wgsl").into()),
            });
        let pipeline = gpu
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Mesh coverage depth lighting"),
                layout: None,
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        #[cfg(test)]
        let trace_pipeline = {
            let source = scene_trace_shader_source();
            let shader = gpu
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("Test-only scene sample trace"),
                    source: wgpu::ShaderSource::Wgsl(source.into()),
                });
            gpu.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("Test-only scene trace pipeline"),
                    layout: None,
                    module: &shader,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    cache: None,
                })
        };
        let frame_copy_shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Scene buffer to resident frame"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../shaders/scene_output.wgsl").into(),
                ),
            });
        let frame_copy_pipeline =
            gpu.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("Scene resident output copy"),
                    layout: None,
                    module: &frame_copy_shader,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    cache: None,
                });
        let empty_background = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Empty scene background binding"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(fail(e));
        }
        Ok(Self {
            gpu,
            pipeline,
            #[cfg(test)]
            trace_pipeline,
            empty_background,
            frame_copy_pipeline,
            buffers: None,
            epoch: CACHE_EPOCH.load(Ordering::SeqCst),
        })
    }
    fn run(&mut self, w: u32, h: u32, input: &[u8]) -> Result<Vec<[f32; 4]>> {
        let epoch = CACHE_EPOCH.load(Ordering::SeqCst);
        if self.epoch != epoch {
            self.buffers = None;
            self.epoch = epoch;
        }
        let g = &self.gpu;
        if !g.failure_messages().is_empty() {
            return Err(fail("device unavailable"));
        }
        let input_size = input.len() as u64;
        let output_size = w as u64 * h as u64 * 16;
        let limits = g.device.limits();
        let storage_binding_limit = limits.max_storage_buffer_binding_size;
        if input_size > storage_binding_limit
            || output_size > storage_binding_limit
            || input_size > limits.max_buffer_size
            || output_size > limits.max_buffer_size
        {
            return Err(fail("scene storage binding or buffer limit"));
        }
        if self
            .buffers
            .as_ref()
            .is_none_or(|b| b.input_size < input_size || b.output_size != output_size)
        {
            let buffer = |label, size, usage| {
                g.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            self.buffers = Some(Buffers {
                input: buffer(
                    "Scene triangles and bins",
                    input_size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                ),
                output: buffer(
                    "Scene premultiplied pixels",
                    output_size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                ),
                readback: buffer(
                    "Scene final readback",
                    output_size,
                    wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                ),
                input_size,
                output_size,
                atlas: AtlasUpload::default(),
            });
        }
        let b = self.buffers.as_mut().unwrap();
        let scope = g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        // The atlas moves when tile/geometry counts change. Match its exact bytes AND
        // its destination offset; buffer replacement also discards this record.
        let atlas_offset = u32::from_le_bytes(input[20..24].try_into().unwrap()) as usize * 4;
        let atlas = &input[atlas_offset..];
        g.queue.write_buffer(&b.input, 0, &input[..atlas_offset]);
        let uploaded = if !b.atlas.matches(atlas_offset, atlas) {
            if !atlas.is_empty() {
                g.queue.write_buffer(&b.input, atlas_offset as u64, atlas);
            }
            b.atlas.remember(atlas_offset, atlas);
            atlas.len()
        } else {
            0
        };
        TEXTURE_UPLOAD.with(|v| v.set(uploaded));
        let group = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: b.input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: b.output.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &self.empty_background.create_view(&Default::default()),
                    ),
                },
            ],
        });
        let mut encoder = g.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&b.output, 0, &b.readback, 0, output_size);
        let submission = g.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        b.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
        let completion = (|| {
            g.device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(std::time::Duration::from_secs(30)),
                })
                .map_err(fail)?;
            rx.recv_timeout(std::time::Duration::from_secs(2))
                .map_err(fail)?
                .map_err(fail)?;
            Ok(())
        })();
        let validation = pollster::block_on(scope.pop());
        if let Err(e) = completion {
            b.readback.unmap();
            return Err(e);
        }
        if let Some(e) = validation {
            b.readback.unmap();
            return Err(fail(e));
        }
        let result = (|| {
            let mapped = b.readback.slice(..).get_mapped_range().map_err(fail)?;
            let pixels: Vec<[f32; 4]> = mapped
                .chunks_exact(16)
                .map(|p| {
                    std::array::from_fn(|i| {
                        f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap())
                    })
                })
                .collect();
            if pixels.iter().flatten().any(|v| !v.is_finite()) {
                return Err(fail("nonfinite GPU output"));
            }
            Ok(pixels)
        })();
        b.readback.unmap();
        if !g.failure_messages().is_empty() {
            return Err(fail("device failure"));
        }
        result
    }

    fn run_frame(&mut self, request: SceneRenderRequest<'_>) -> Result<crate::gpu_frame::GpuFrame> {
        let SceneRenderRequest {
            size,
            time,
            depth,
            hdr,
            gpu_background,
            prefix,
            suffix,
            atlas_texel_count,
            cpu_atlas_copies,
            atlas_copies,
        } = request;
        let [w, h] = size;
        let epoch = CACHE_EPOCH.load(Ordering::SeqCst);
        if self.epoch != epoch {
            self.buffers = None;
            self.epoch = epoch;
        }
        let g = &self.gpu;
        if !g.failure_messages().is_empty() {
            return Err(fail("device unavailable"));
        }
        if gpu_background.is_some_and(|frame| !std::sync::Arc::ptr_eq(&g.context, &frame.context()))
        {
            return Err(fail("scene background belongs to a different GPU context"));
        }
        let atlas_bytes = atlas_texel_count
            .checked_mul(16)
            .ok_or_else(|| fail("scene atlas size overflow"))?;
        let input_size = prefix
            .len()
            .checked_add(atlas_bytes)
            .and_then(|size| size.checked_add(suffix.len()))
            .ok_or_else(|| fail("scene input size overflow"))? as u64;
        let output_size = w as u64 * h as u64 * 16;
        let limits = g.device.limits();
        let storage_binding_limit = limits.max_storage_buffer_binding_size;
        let source_texture_bytes = atlas_copies
            .iter()
            .try_fold(0u64, |total, copy| {
                u64::try_from(copy.texture.atlas_texel_count())
                    .ok()?
                    .checked_mul(16)?
                    .checked_add(total)
            })
            .ok_or_else(|| fail("scene source texture size overflow"))?;
        let background_texture_bytes = if let Some(background) = gpu_background {
            if background.width() != w
                || background.height() != h
                || !Arc::ptr_eq(&background.context(), &g.context)
                || background.role() != crate::render::ImageRole::Color
            {
                return Err(fail("scene background frame metadata or device mismatch"));
            }
            u64::from(w)
                .checked_mul(u64::from(h))
                .and_then(|pixels| pixels.checked_mul(16))
                .ok_or_else(|| fail("scene background texture size overflow"))?
        } else {
            0
        };
        let source_texture_bytes = source_texture_bytes
            .checked_add(background_texture_bytes)
            .ok_or_else(|| fail("scene source texture size overflow"))?;
        if input_size > storage_binding_limit
            || output_size > storage_binding_limit
            || input_size > limits.max_buffer_size
            || output_size > limits.max_buffer_size
        {
            return Err(fail("scene storage binding or buffer limit"));
        }
        if !scene_working_set_fits(
            input_size,
            source_texture_bytes,
            output_size,
            output_size,
            crate::gpu_context::MAX_GPU_TRANSIENT_BYTES,
        ) {
            return Err(fail("scene working set exceeds the GPU resource budget"));
        }
        if self
            .buffers
            .as_ref()
            .is_none_or(|b| b.input_size < input_size || b.output_size != output_size)
        {
            let buffer = |label, size, usage| {
                g.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            self.buffers = Some(Buffers {
                input: buffer(
                    "Scene triangles and bins",
                    input_size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                ),
                output: buffer(
                    "Scene premultiplied pixels",
                    output_size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                ),
                readback: buffer(
                    "Scene final readback",
                    output_size,
                    wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                ),
                input_size,
                output_size,
                atlas: AtlasUpload::default(),
            });
        }
        let b = self.buffers.as_mut().unwrap();
        let scope = g.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let atlas_offset = prefix.len();
        let suffix_offset = atlas_offset
            .checked_add(atlas_bytes)
            .ok_or_else(|| fail("scene suffix offset overflow"))?;
        if prefix.len() < 32 || !prefix.len().is_multiple_of(4) || !suffix.len().is_multiple_of(4) {
            return Err(fail("invalid sparse scene buffer sections"));
        }
        let declared_atlas_offset =
            u32::from_le_bytes(prefix[20..24].try_into().unwrap()) as usize * 4;
        let declared_suffix_offset =
            u32::from_le_bytes(prefix[24..28].try_into().unwrap()) as usize * 4;
        if declared_atlas_offset != atlas_offset || declared_suffix_offset != suffix_offset {
            return Err(fail("sparse scene offsets do not match the packed header"));
        }
        let triangle_start = u32::from_le_bytes(prefix[12..16].try_into().unwrap()) as usize;
        let triangle_end = declared_atlas_offset / 4;
        let triangle_words = triangle_end.saturating_sub(triangle_start);
        SCENE_TRIANGLES.with(|count| count.set(triangle_words / (72 * 4)));
        g.queue.write_buffer(&b.input, 0, prefix);
        if !suffix.is_empty() {
            g.queue.write_buffer(&b.input, suffix_offset as u64, suffix);
        }
        let mut uploaded = prefix.len().saturating_add(suffix.len());
        let mut cpu_atlas_bytes = 0usize;
        for copy in cpu_atlas_copies {
            if copy.pixels.iter().flatten().any(|value| !value.is_finite()) {
                return Err(fail("nonfinite CPU atlas segment"));
            }
            let bytes = copy
                .pixels
                .len()
                .checked_mul(16)
                .ok_or_else(|| fail("CPU atlas segment size overflow"))?;
            let relative_offset = copy
                .offset
                .checked_mul(16)
                .ok_or_else(|| fail("CPU atlas segment offset overflow"))?;
            let end = relative_offset
                .checked_add(bytes)
                .ok_or_else(|| fail("CPU atlas segment range overflow"))?;
            if end > atlas_bytes {
                return Err(fail("CPU atlas segment exceeds atlas bounds"));
            }
            let packed = copy
                .pixels
                .iter()
                .flat_map(|pixel| pixel.iter().flat_map(|value| value.to_le_bytes()))
                .collect::<Vec<_>>();
            if !packed.is_empty() {
                g.queue
                    .write_buffer(&b.input, (atlas_offset + relative_offset) as u64, &packed);
            }
            uploaded = uploaded.saturating_add(packed.len());
            cpu_atlas_bytes = cpu_atlas_bytes.saturating_add(packed.len());
        }
        let gpu_atlas_bytes = atlas_copies.iter().fold(0usize, |total, copy| {
            total.saturating_add(copy.texture.atlas_texel_count().saturating_mul(16))
        });
        SCENE_ATLAS_TRANSFERS.with(|v| v.set((cpu_atlas_bytes, gpu_atlas_bytes)));
        TEXTURE_UPLOAD.with(|v| v.set(uploaded));
        #[cfg(test)]
        let trace_target = SCENE_TRACE_PIXEL.with(std::cell::Cell::get);
        #[cfg(test)]
        let trace_storage = trace_target.map(|(x, y)| {
            let mut words = vec![0u32; SCENE_TRACE_WORDS_PER_SAMPLE * SCENE_TRACE_MAX_SAMPLES];
            words[0] = x;
            words[1] = y;
            g.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Test-only scene trace records"),
                    contents: &words
                        .iter()
                        .flat_map(|v| v.to_le_bytes())
                        .collect::<Vec<_>>(),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                })
        });
        #[cfg(test)]
        let trace_readback = trace_target.map(|_| {
            g.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Test-only scene trace readback"),
                size: (SCENE_TRACE_WORDS_PER_SAMPLE * SCENE_TRACE_MAX_SAMPLES * 4) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });
        #[cfg(test)]
        let scene_pipeline = if trace_target.is_some() {
            &self.trace_pipeline
        } else {
            &self.pipeline
        };
        #[cfg(not(test))]
        let scene_pipeline = &self.pipeline;
        let empty_background_view = self.empty_background.create_view(&Default::default());
        let gpu_background_view = gpu_background
            .map(|frame| frame.texture().create_view(&Default::default()))
            .unwrap_or(empty_background_view);
        let scene_entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: b.input.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: b.output.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&gpu_background_view),
            },
        ];
        #[cfg(test)]
        let scene_entries = {
            let mut scene_entries = scene_entries;
            if let Some(trace_storage) = &trace_storage {
                scene_entries.push(wgpu::BindGroupEntry {
                    binding: 3,
                    resource: trace_storage.as_entire_binding(),
                });
            }
            scene_entries
        };
        let scene_group = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Scene resident render bindings"),
            layout: &scene_pipeline.get_bind_group_layout(0),
            entries: &scene_entries,
        });
        let output_texture =
            crate::gpu_frame::create_frame_texture(&g.context, w, h, "Resident 3D scene output");
        let output_view = output_texture.create_view(&Default::default());
        let params = [w, h, 0, 0];
        let params_buffer = g
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Scene frame-copy dimensions"),
                contents: &params
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let copy_group = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Scene frame-copy bindings"),
            layout: &self.frame_copy_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: b.output.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });
        let mut encoder = g.device.create_command_encoder(&Default::default());
        for copy in atlas_copies {
            if copy.texture.device_identity() != Arc::as_ptr(&g.context) as usize {
                return Err(fail("mesh texture belongs to a different GPU device"));
            }
            let prefix_words = prefix
                .len()
                .checked_div(4)
                .filter(|_| prefix.len().is_multiple_of(4))
                .ok_or_else(|| fail("scene prefix is not word-aligned"))?;
            let atlas_words = copy
                .offset
                .checked_mul(4)
                .ok_or_else(|| fail("scene atlas word offset overflow"))?;
            let destination_word_offset = prefix_words
                .checked_add(atlas_words)
                .ok_or_else(|| fail("scene atlas destination offset overflow"))?;
            copy.texture.encode_atlas_copy_at_word_offset(
                &mut encoder,
                &b.input,
                destination_word_offset,
            )?;
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Rasterize scene into resident output buffer"),
                timestamp_writes: None,
            });
            pass.set_pipeline(scene_pipeline);
            pass.set_bind_group(0, &scene_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        #[cfg(test)]
        if let (Some(trace_storage), Some(trace_readback)) = (&trace_storage, &trace_readback) {
            encoder.copy_buffer_to_buffer(
                trace_storage,
                0,
                trace_readback,
                0,
                (SCENE_TRACE_WORDS_PER_SAMPLE * SCENE_TRACE_MAX_SAMPLES * 4) as u64,
            );
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Copy 3D scene into resident frame texture"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.frame_copy_pipeline);
            pass.set_bind_group(0, &copy_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        let submission = g.queue.submit([encoder.finish()]);
        #[cfg(test)]
        let trace_receiver = trace_readback.as_ref().map(|buffer| {
            let (tx, rx) = std::sync::mpsc::channel();
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = tx.send(result);
                });
            rx
        });
        // Generated environment/material textures keep a transient-pool lease
        // until the scene atlas has finished consuming them. The local atlas
        // copy list drops when this render returns, so tie each lease to the
        // actual submission before that can happen.
        for copy in atlas_copies {
            copy.texture.track_transient_submission(&submission);
        }
        let completion = g.device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        });
        if let Err(error) = completion {
            return Err(fail(error));
        }
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(fail(error));
        }
        if !g.failure_messages().is_empty() {
            return Err(fail("device failure"));
        }
        #[cfg(test)]
        if let (Some(buffer), Some(receiver)) = (&trace_readback, trace_receiver) {
            receiver
                .recv_timeout(std::time::Duration::from_secs(2))
                .map_err(fail)?
                .map_err(fail)?;
            let mapped = buffer.slice(..).get_mapped_range().map_err(fail)?;
            let words = mapped
                .chunks_exact(4)
                .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
                .collect::<Vec<_>>();
            drop(mapped);
            buffer.unmap();
            SCENE_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(words));
        }
        crate::gpu_frame::GpuFrame::from_texture(
            g.context.clone(),
            std::sync::Arc::new(output_texture),
            w,
            h,
            time,
            crate::render::ImageRole::Color,
            depth,
            hdr,
        )
    }
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn raster(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    texels: &[[f32; 4]],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    background: &[[f32; 4]],
) -> Result<Vec<[f32; 4]>> {
    let input = pack_scene(
        w,
        h,
        samples,
        triangles,
        texels,
        occluders,
        transparent_occluders,
        background,
    )?;
    let mut guard = GPU
        .get_or_init(|| Mutex::new(Resources::new().map_err(|e| e.to_string())))
        .lock()
        .map_err(fail)?;
    let result = guard.as_mut().map_err(|e| fail(&*e))?.run(w, h, &input)?;
    USED.with(|v| v.set(true));
    LAST_ERROR.with(|v| *v.borrow_mut() = None);
    Ok(result)
}

/// Rasterize one eligible scene into a detached, immutable resident frame.
/// Geometry planning and material inputs are packed on CPU; scene coverage,
/// depth, lighting, supersample resolve, and this frame copy remain on GPU.
#[allow(clippy::too_many_arguments)]
pub(crate) fn raster_frame(
    w: u32,
    h: u32,
    samples: u32,
    triangles: &[Triangle],
    atlas_texel_count: usize,
    cpu_atlas_copies: &[CpuTextureAtlasCopy],
    occluders: &[crate::scene_lights::Occluder],
    transparent_occluders: &[crate::scene_lights::TransparentOccluder],
    background: &[[f32; 4]],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    atlas_copies: &[TextureAtlasCopy],
    gpu_background: Option<&crate::gpu_frame::GpuFrame>,
    screen_refraction: bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let (mut prefix, suffix, packed_atlas_offset, packed_atlas_count) = pack_scene_sections(
        w,
        h,
        samples,
        triangles,
        atlas_texel_count,
        occluders,
        transparent_occluders,
        background,
    )?;
    if let Some(frame) = gpu_background {
        if frame.width() != w || frame.height() != h || frame.depth() != depth || frame.hdr() != hdr
        {
            return Err(fail("scene background frame extent or precision mismatch"));
        }
        let flags = u32::from_le_bytes(prefix[28..32].try_into().unwrap()) | 0x8000_0000;
        prefix[28..32].copy_from_slice(&flags.to_le_bytes());
    }
    if gpu_background.is_some() && screen_refraction {
        let flags = u32::from_le_bytes(prefix[28..32].try_into().unwrap()) | 0x4000_0000;
        prefix[28..32].copy_from_slice(&flags.to_le_bytes());
    }
    let mut guard = GPU
        .get_or_init(|| Mutex::new(Resources::new().map_err(|e| e.to_string())))
        .lock()
        .map_err(fail)?;
    let expected_offset = u32::from_le_bytes(prefix[20..24].try_into().unwrap()) as usize;
    if expected_offset != packed_atlas_offset || packed_atlas_count != atlas_texel_count {
        return Err(fail("scene sparse pack metadata mismatch"));
    }
    let result = guard
        .as_mut()
        .map_err(|e| fail(&*e))?
        .run_frame(SceneRenderRequest {
            size: [w, h],
            time,
            depth,
            hdr,
            gpu_background,
            prefix: &prefix,
            suffix: &suffix,
            atlas_texel_count,
            cpu_atlas_copies,
            atlas_copies,
        })?;
    USED.with(|v| v.set(true));
    LAST_ERROR.with(|v| *v.borrow_mut() = None);
    Ok(result)
}
pub fn purge() {
    // A purge racing a dispatch invalidates the next dispatch even if try_lock fails.
    CACHE_EPOCH.fetch_add(1, Ordering::SeqCst);
    if let Some(gpu) = GPU.get() {
        if let Ok(mut guard) = gpu.try_lock() {
            if let Ok(gpu) = guard.as_mut() {
                gpu.buffers = None;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_scene_trace_shader_is_valid_wgsl_and_tracks_final_winner() {
        let source = scene_trace_shader_source();
        let module = wgpu::naga::front::wgsl::parse_str(&source)
            .expect("generated test-only scene trace WGSL parses");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("generated test-only scene trace WGSL validates");
        assert!(source.contains("trace[152u * sample + 96u]=bitcast<u32>(depth);"));
        assert!(source.contains("trace[152u * sample + 97u]+=1u;"));
    }

    #[test]
    #[ignore = "requires native GPU; probes high/low perspective planes at large and near-degenerate screen coordinates"]
    fn native_perspective_plane_probe_matches_f64_at_large_and_steep_gradients() {
        fn probe(
            screen: [[f64; 3]; 3],
            uvs: [[f64; 2]; 3],
            width: u32,
            height: u32,
            pixel: (u32, u32),
        ) {
            let screen = screen.map(|point| point.map(|value| f64::from(value as f32)));
            let plane = crate::scene3d::perspective_plane_packet(screen, uvs)
                .expect("accepted triangle packs bounded finite planes");
            let mut packet = [[0.0f32; 4]; 72];
            for (index, point) in screen.iter().enumerate() {
                packet[index][..3].copy_from_slice(&point.map(|value| value as f32));
                packet[15 + index][..2].copy_from_slice(&uvs[index].map(|value| value as f32));
            }
            packet[12] = [0.75, 0.5, 0.25, 1.0];
            for (index, value) in plane.into_iter().enumerate() {
                packet[64 + index / 4][index % 4] = value;
            }
            packet[71][0] = 1.0;
            let min_x = screen
                .iter()
                .map(|point| point[0])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize;
            let min_y = screen
                .iter()
                .map(|point| point[1])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize;
            let max_x = screen
                .iter()
                .map(|point| point[0])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .min(width as f64) as usize;
            let max_y = screen
                .iter()
                .map(|point| point[1])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .min(height as f64) as usize;
            let triangle = Triangle {
                packet,
                bounds: [min_x, min_y, max_x, max_y],
            };
            set_scene_trace_pixel(pixel.0, pixel.1);
            let frame = raster_frame(
                width,
                height,
                1,
                &[triangle],
                0,
                &[],
                &[],
                &[],
                &[],
                crate::document::Time::new(0, 1).unwrap(),
                32,
                false,
                &[],
                None,
                false,
            )
            .expect("native plane probe dispatches")
            .readback_image()
            .unwrap();
            assert!(frame.pixels[pixel.1 as usize * width as usize + pixel.0 as usize][3] > 0.0);
            let trace = take_scene_trace().expect("test-only actual shader plane trace");
            assert!(trace[97] > 0, "shader trace must have a committed hit");
            assert_eq!(
                f32::from_bits(trace[130]),
                1.0,
                "coefficient mode must be active"
            );
            let p = [pixel.0 as f64 + 0.5, pixel.1 as f64 + 0.5];
            let edge = |a: [f64; 3], b: [f64; 3], point: [f64; 2]| {
                (b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], p) / area;
            let b = edge(screen[2], screen[0], p) / area;
            let c = 1.0 - a - b;
            let expected_z = a * screen[0][2] + b * screen[1][2] + c * screen[2][2];
            let expected_uv = std::array::from_fn::<_, 2, _>(|axis| {
                (a * uvs[0][axis] * screen[0][2]
                    + b * uvs[1][axis] * screen[1][2]
                    + c * uvs[2][axis] * screen[2][2])
                    / expected_z
            });
            let f = |index: usize| f32::from_bits(trace[index]) as f64;
            let gpu_z = f(140);
            let gpu_uv = [f(137), f(138)];
            eprintln!(
                "PERSPECTIVE_PLANE_NATIVE pixel={pixel:?} area={area} cpu_z={expected_z} gpu_z={gpu_z} cpu_uv={expected_uv:?} gpu_uv={gpu_uv:?}"
            );
            assert!(
                (gpu_z - expected_z).abs() <= 2e-7,
                "plane depth error: CPU={expected_z} GPU={gpu_z}"
            );
            assert!(
                (gpu_uv[0] - expected_uv[0]).abs() <= 2e-6,
                "plane u error: CPU={} GPU={}",
                expected_uv[0],
                gpu_uv[0]
            );
            assert!(
                (gpu_uv[1] - expected_uv[1]).abs() <= 2e-6,
                "plane v error: CPU={} GPU={}",
                expected_uv[1],
                gpu_uv[1]
            );
        }

        probe(
            [
                [8190.0, 0.0, 0.001],
                [8193.0, 0.25, 0.003],
                [8190.5, 2.0, 0.006],
            ],
            [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            8192,
            2,
            (8190, 0),
        );
        probe(
            [
                [20.0, 0.49999976, 0.01],
                [22.0, 0.49999976, 0.2],
                [20.0, 0.50000024, 0.3],
            ],
            [[0.0, 0.0], [1.0, 0.25], [0.125, 1.0]],
            64,
            2,
            (20, 0),
        );
    }

    #[test]
    fn prepared_flat_surface_lighting_refuses_only_authored_base_image_inputs() {
        let mut surface = crate::lighting::Surface {
            enabled: true,
            ..Default::default()
        };
        assert!(prepared_flat_surface_can_be_lit(Some(&surface)));
        assert!(!prepared_flat_surface_can_be_lit(None));
        surface.enabled = false;
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.enabled = true;
        surface.transmission = 0.25;
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.transmission = 0.;
        surface.texture = Some("authored-image".into());
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.texture = None;
        surface.maps.workflow.insert("Image".into(), "base".into());
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.maps.workflow.clear();
        surface
            .maps
            .recipes
            .insert("Image".into(), crate::texture_maps::Settings::default());
        assert!(!prepared_flat_surface_can_be_lit(Some(&surface)));
        surface.maps.recipes.clear();
        surface.maps.roughness = Some("roughness-map".into());
        assert!(prepared_flat_surface_can_be_lit(Some(&surface)));
    }

    #[test]
    fn atlas_upload_requires_exact_contents_and_destination() {
        let mut cache = AtlasUpload::default();
        cache.remember(400, &[1, 2, 3, 4]);
        assert!(cache.matches(400, &[1, 2, 3, 4]));
        assert!(!cache.matches(404, &[1, 2, 3, 4]));
        assert!(!cache.matches(400, &[1, 2, 3, 5]));
        assert!(!cache.matches(400, &[1, 2, 3]));
        assert!(!AtlasUpload::default().matches(400, &[1, 2, 3, 4]));
    }

    #[test]
    fn atlas_texel_cap_uses_exact_f32_index_range() {
        assert_eq!(MAX_EXACT_ATLAS_TEXELS, 16_777_216);
        assert_eq!(MAX_EXACT_ATLAS_TEXELS as f32, 16_777_216.0);
        assert!(((MAX_EXACT_ATLAS_TEXELS - 1) as f32) < MAX_EXACT_ATLAS_TEXELS as f32);
        assert_eq!(
            max_scene_atlas_texels_for_limits(512 * 1024 * 1024, 512 * 1024 * 1024, u64::MAX),
            MAX_EXACT_ATLAS_TEXELS
        );
        assert_eq!(
            max_scene_atlas_texels_for_limits(128 * 1024 * 1024, 512 * 1024 * 1024, u64::MAX),
            8_388_608
        );
        assert_eq!(
            max_scene_atlas_texels_for_limits(512 * 1024 * 1024, 512 * 1024 * 1024, 64),
            4
        );
    }

    #[test]
    fn scene_working_set_admission_accounts_for_texture_copies_and_readback() {
        assert!(scene_working_set_fits(100, 100, 100, 100, 400));
        assert!(!scene_working_set_fits(100, 100, 100, 101, 400));
        assert!(!scene_working_set_fits(u64::MAX, 1, 1, 1, u64::MAX));
    }
    #[test]
    fn enabled_artwork_surface_keeps_source_plane_cpu_semantics() {
        let (mut doc, id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        let source_id = layer.source.clone().unwrap();
        let asset = doc
            .assets
            .iter_mut()
            .find(|asset| asset.id == source_id)
            .unwrap();
        asset.kind = "vector".into();
        asset.primitive = None;
        asset.path = Some("fixture.svg".into());
        let mut surface = crate::lighting::Surface {
            enabled: true,
            color: [0.7, 0.4, 0.2],
            ..Default::default()
        };
        crate::lighting::set(&mut doc, &id, surface.clone(), Default::default()).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        assert!(eligible(&doc, &[layer]));
        doc.assets
            .iter_mut()
            .find(|asset| asset.id == source_id)
            .unwrap()
            .kind = "text".into();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        assert!(eligible(&doc, &[layer]));
        surface.transmission = 0.35;
        crate::lighting::set(&mut doc, &id, surface, Default::default()).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        assert!(eligible(&doc, &[layer]));
        doc.assets
            .iter_mut()
            .find(|asset| asset.id == source_id)
            .unwrap()
            .kind = "vector".into();
    }

    #[test]
    fn simple_planes_use_resident_scene_path() {
        let (mut doc, id) = crate::primitives::add(&crate::editor::blank(), "cube").unwrap();
        let index = doc
            .composition()
            .layers
            .iter()
            .position(|l| l.id == id)
            .unwrap();
        assert!(eligible(&doc, &[&doc.composition().layers[index]]));
        // A plain solid with an enabled material now shares mesh lighting.
        doc.composition_mut().layers[index].source = None;
        assert!(eligible(&doc, &[&doc.composition().layers[index]]));
        let mut surface = crate::lighting::surface(&doc, &id).unwrap();
        surface.enabled = false;
        let light = crate::lighting::light(&doc);
        crate::lighting::set(&mut doc, &id, surface, light).unwrap();
        assert!(eligible(&doc, &[&doc.composition().layers[index]]));
    }
    #[test]
    fn bins_and_bounds() {
        let t = Triangle {
            packet: [[0.; 4]; 72],
            bounds: [0, 0, 17, 1],
        };
        let bytes = pack(17, 1, 1, &[t], &[]).unwrap();
        let words: Vec<u32> = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(
            &words[..14],
            &[17, 1, 2, 14, 1, 302, 302, 0, 12, 13, 13, 14, 0, 0]
        );
        assert_eq!(words.len(), 302);
        assert!(pack(0, 1, 1, &[], &[]).is_err());
        assert!(pack(
            1,
            1,
            1,
            &[Triangle {
                packet: [[0.; 4]; 72],
                bounds: [0, 0, 2, 1]
            }],
            &[]
        )
        .is_err());
    }
    #[test]
    fn texture_atlas_rejects_invalid_references_and_values() {
        let mut t = Triangle {
            packet: [[0.; 4]; 72],
            bounds: [0, 0, 1, 1],
        };
        t.packet[18] = [0., 2., 2., 1.];
        let pixels = [[1., 0., 0., 1.]; 4];
        assert!(pack(1, 1, 1, std::slice::from_ref(&t), &pixels).is_ok());
        t.packet[18][0] = 1.;
        assert!(pack(1, 1, 1, std::slice::from_ref(&t), &pixels).is_err());
        t.packet[18] = [0., 2., 0., 1.];
        assert!(pack(1, 1, 1, std::slice::from_ref(&t), &pixels).is_err());
        t.packet[18] = [0., 2., 2., 1.];
        let mut bad = pixels;
        bad[0][0] = f32::NAN;
        assert!(pack(1, 1, 1, &[t], &bad).is_err());
    }

    #[test]
    fn transparent_transport_is_packed_after_opaque_records() {
        let triangle = [[1., 2., 3.], [4., 5., 6.], [7., 8., 9.]];
        let transparent = crate::scene_lights::TransparentOccluder {
            triangle,
            transmission: 0.75,
            color: [0.2, 0.6, 1.0],
        };
        let bytes = pack_scene(1, 1, 1, &[], &[], &[], &[transparent], &[]).unwrap();
        let words: Vec<u32> = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(words[7], 1 << 16);
        let payload = words.len() - 16;
        assert_eq!(payload, 10);
        let values: Vec<f32> = words[payload..]
            .iter()
            .map(|word| f32::from_bits(*word))
            .collect();
        assert_eq!(&values[..3], &[1., 2., 3.]);
        assert_eq!(&values[4..7], &[4., 5., 6.]);
        assert_eq!(&values[12..], &[0.75, 0.2, 0.6, 1.0]);
    }

    #[test]
    fn shader_transport_contract_matches_packet_layout() {
        let shader = include_str!("../shaders/scene.wgsl");
        assert!(shader.contains("let opaque_count=data[7]&65535u"));
        assert!(shader.contains("let transparent_count=(data[7]>>16u)&8191u"));
        assert!(shader.contains("let start=data[6]+opaque_count*12u"));
        assert!(shader.contains("if (data[7]&0x80000000u)!=0u"));
        assert!(shader.contains("if (data[7]&0x40000000u)!=0u"));
        assert!(shader.contains("fn shadow_transport"));
        assert!(shader.contains("transport*response"));
        assert!(shader.contains("fn background_start"));
        assert!(shader.contains("fn background_refraction"));
        assert!(shader.contains("let sampled_background=background_refraction"));

        let transparent = crate::scene_lights::TransparentOccluder {
            triangle: [[1., 2., 3.], [4., 5., 6.], [7., 8., 9.]],
            transmission: 0.75,
            color: [0.2, 0.6, 1.0],
        };
        let mut bytes = pack_scene(1, 1, 1, &[], &[], &[], &[transparent], &[]).unwrap();
        let mut header = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        assert_eq!(header & 0xffff, 0);
        assert_eq!((header >> 16) & 0x1fff, 1);
        header |= 0x8000_0000;
        header |= 0x4000_0000;
        bytes[28..32].copy_from_slice(&header.to_le_bytes());
        let packed_header = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        assert_eq!(packed_header & 0xffff, 0);
        assert_eq!((packed_header >> 16) & 0x1fff, 1);
        assert_ne!(packed_header & 0x8000_0000, 0);
        assert_ne!(packed_header & 0x4000_0000, 0);
    }

    #[test]
    #[ignore = "requires native GPU; exercises compensated plane ordering and exact ties"]
    fn native_depth_pairs_preserve_f64_near_ties_and_first_hit_ties() {
        fn triangle(screen: [[f64; 3]; 3], color: [f32; 4], plane: bool) -> Triangle {
            let screen = screen.map(|point| point.map(|value| f64::from(value as f32)));
            let packed = crate::scene3d::perspective_plane_packet(screen, [[0.0; 2]; 3])
                .expect("finite non-degenerate screen triangle packs depth plane");
            let mut packet = [[0.0f32; 4]; 72];
            for (index, point) in screen.iter().enumerate() {
                packet[index][..3].copy_from_slice(&point.map(|value| value as f32));
            }
            packet[12] = color;
            for (index, value) in packed.into_iter().enumerate() {
                packet[64 + index / 4][index % 4] = value;
            }
            packet[71][0] = if plane { 1.0 } else { 0.0 };
            let min_x = screen
                .iter()
                .map(|point| point[0])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize;
            let min_y = screen
                .iter()
                .map(|point| point[1])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize;
            let max_x = screen
                .iter()
                .map(|point| point[0])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .min(640.0) as usize;
            let max_y = screen
                .iter()
                .map(|point| point[1])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil()
                .min(360.0) as usize;
            Triangle {
                packet,
                bounds: [min_x, min_y, max_x, max_y],
            }
        }
        fn reference_depth(screen: [[f64; 3]; 3], point: [f64; 2]) -> f64 {
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], point) / area;
            let b = edge(screen[2], screen[0], point) / area;
            let c = 1.0 - a - b;
            a * screen[0][2] + b * screen[1][2] + c * screen[2][2]
        }
        fn render_pixel(triangles: &[Triangle]) -> [f32; 4] {
            let frame = raster_frame(
                640,
                360,
                4,
                triangles,
                0,
                &[],
                &[],
                &[],
                &[],
                crate::document::Time::new(0, 1).unwrap(),
                32,
                false,
                &[],
                None,
                false,
            )
            .expect("depth-pair native probe dispatches")
            .readback_image()
            .unwrap();
            frame.pixels[282 * 640 + 438]
        }

        const RED: [f32; 4] = [0.8, 0.1, 0.05, 1.0];
        const BLUE: [f32; 4] = [0.05, 0.2, 0.9, 1.0];
        let first = [
            [437.4432678222656, 307.1754455566406, 0.0010607322910800576],
            [
                441.42828369140625,
                232.68585205078125,
                0.0010642469860613346,
            ],
            [476.28350830078125, 233.5252685546875, 0.0010541208321228623],
        ];
        let nearer = [
            [437.4432678222656, 307.1754455566406, 0.0010607322910800576],
            [457.8452453613281, 237.43673706054688, 0.0011123798321932554],
            [
                441.42828369140625,
                232.68585205078125,
                0.0010642469860613346,
            ],
        ];
        let first = first.map(|vertex| vertex.map(|value| f64::from(value as f32)));
        let nearer = nearer.map(|vertex| vertex.map(|value| f64::from(value as f32)));
        let point = [438.75, 282.75];
        let first_depth = reference_depth(first, point);
        let nearer_depth = reference_depth(nearer, point);
        assert!(nearer_depth > first_depth);
        assert!((first_depth - 0.0010618847657068902).abs() < 1e-15);
        assert!((nearer_depth - 0.0010618848582235611).abs() < 1e-15);
        assert_eq!(nearer_depth as f32, first_depth as f32);
        let near_pixel = render_pixel(&[triangle(first, RED, true), triangle(nearer, BLUE, true)]);
        for channel in 0..4 {
            assert!((near_pixel[channel] - BLUE[channel] * 0.25).abs() < 1e-6);
        }

        let tied_pixel = render_pixel(&[triangle(first, RED, true), triangle(first, BLUE, true)]);
        for channel in 0..4 {
            assert!((tied_pixel[channel] - RED[channel] * 0.25).abs() < 1e-6);
        }

        let legacy_tie_pixel =
            render_pixel(&[triangle(first, RED, false), triangle(first, BLUE, false)]);
        for channel in 0..4 {
            assert!((legacy_tie_pixel[channel] - RED[channel] * 0.25).abs() < 1e-6);
        }

        let negative_zero = first.map(|point| [point[0], point[1], -0.0]);
        let signed_zero_pixel = render_pixel(&[
            triangle(negative_zero, RED, true),
            triangle(negative_zero, BLUE, true),
        ]);
        for channel in 0..4 {
            assert!((signed_zero_pixel[channel] - RED[channel] * 0.25).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks exact Sterbenz offset and signed fallback depth ordering"]
    fn native_depth_offset_fast_and_fallback_match_f64_order() {
        fn triangle(screen: [[f64; 3]; 3], color: [f32; 4]) -> Triangle {
            let screen = screen.map(|point| point.map(|value| f64::from(value as f32)));
            let packed = crate::scene3d::perspective_plane_packet(screen, [[0.0; 2]; 3])
                .expect("finite non-degenerate screen triangle packs depth plane");
            let mut packet = [[0.0f32; 4]; 72];
            for (index, point) in screen.iter().enumerate() {
                packet[index][..3].copy_from_slice(&point.map(|value| value as f32));
            }
            packet[12] = color;
            for (index, value) in packed.into_iter().enumerate() {
                packet[64 + index / 4][index % 4] = value;
            }
            packet[71][0] = 1.0;
            Triangle {
                packet,
                bounds: [0, 0, 640, 360],
            }
        }
        fn depth(screen: [[f64; 3]; 3], point: [f64; 2]) -> f64 {
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], point) / area;
            let b = edge(screen[2], screen[0], point) / area;
            let c = 1.0 - a - b;
            a * screen[0][2] + b * screen[1][2] + c * screen[2][2]
        }
        fn render_pixel(triangles: &[Triangle]) -> [f32; 4] {
            raster_frame(
                640,
                360,
                4,
                triangles,
                0,
                &[],
                &[],
                &[],
                &[],
                crate::document::Time::new(0, 1).unwrap(),
                32,
                false,
                &[],
                None,
                false,
            )
            .expect("depth offset native probe dispatches")
            .readback_image()
            .unwrap()
            .pixels[282 * 640 + 438]
        }

        let far = [
            [-10_000.0, -10_000.0, 0.001],
            [20_000.0, -10_000.0, 0.0012],
            [-10_000.0, 20_000.0, 0.0014],
        ];
        let near = far.map(|point| [point[0], point[1], point[2] * 2.0]);
        let far = far.map(|point| point.map(|value| f64::from(value as f32)));
        let near = near.map(|point| point.map(|value| f64::from(value as f32)));
        for offset in [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]] {
            let point = [438.0 + offset[0], 282.0 + offset[1]];
            assert!(depth(near, point) > depth(far, point));
        }
        const RED: [f32; 4] = [0.8, 0.1, 0.05, 1.0];
        const BLUE: [f32; 4] = [0.05, 0.2, 0.9, 1.0];
        let pixel = render_pixel(&[triangle(far, RED), triangle(near, BLUE)]);
        for channel in 0..4 {
            assert!((pixel[channel] - BLUE[channel]).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks large-coordinate steep-plane winner ordering"]
    fn native_legacy_depth_selector_orders_large_steep_planes() {
        fn triangle(screen: [[f64; 3]; 3], color: [f32; 4]) -> Triangle {
            let screen = screen.map(|point| point.map(|value| f64::from(value as f32)));
            let packed = crate::scene3d::perspective_plane_packet(screen, [[0.0; 2]; 3])
                .expect("finite non-degenerate screen triangle packs depth plane");
            let mut packet = [[0.0f32; 4]; 72];
            for (index, point) in screen.iter().enumerate() {
                packet[index][..3].copy_from_slice(&point.map(|value| value as f32));
            }
            packet[12] = color;
            for (index, value) in packed.into_iter().enumerate() {
                packet[64 + index / 4][index % 4] = value;
            }
            packet[71][0] = 1.0;
            Triangle {
                packet,
                bounds: [8178, 0, 8192, 16],
            }
        }
        fn reference_depth(screen: [[f64; 3]; 3], point: [f64; 2]) -> f64 {
            let edge = |a: [f64; 3], b: [f64; 3], p: [f64; 2]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let area = edge(screen[0], screen[1], [screen[2][0], screen[2][1]]);
            let a = edge(screen[1], screen[2], point) / area;
            let b = edge(screen[2], screen[0], point) / area;
            let c = 1.0 - a - b;
            a * screen[0][2] + b * screen[1][2] + c * screen[2][2]
        }
        fn render_pixel(triangles: &[Triangle]) -> [f32; 4] {
            raster_frame(
                8192,
                16,
                4,
                triangles,
                0,
                &[],
                &[],
                &[],
                &[],
                crate::document::Time::new(0, 1).unwrap(),
                32,
                false,
                &[],
                None,
                false,
            )
            .expect("large-coordinate depth render dispatches")
            .readback_image()
            .unwrap()
            .pixels[2 * 8192 + 8180]
        }

        const RED: [f32; 4] = [0.8, 0.1, 0.05, 1.0];
        const BLUE: [f32; 4] = [0.05, 0.2, 0.9, 1.0];
        let far = [
            [8178.0, 0.0, 0.001],
            [8192.0, 0.0, 0.006],
            [8178.0, 16.0, 0.0012],
        ];
        let near = far.map(|point| [point[0], point[1], point[2] + 4.0e-9]);
        let far = far.map(|point| point.map(|value| f64::from(value as f32)));
        let near = near.map(|point| point.map(|value| f64::from(value as f32)));
        for offset in [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]] {
            let point = [8180.0 + offset[0], 2.0 + offset[1]];
            assert!(reference_depth(near, point) > reference_depth(far, point));
        }
        let pixel = render_pixel(&[triangle(far, RED), triangle(near, BLUE)]);
        for channel in 0..4 {
            assert!((pixel[channel] - BLUE[channel]).abs() < 1e-6);
        }
    }
}
