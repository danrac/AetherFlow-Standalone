//! Bounded layered artwork import into the established document and media model.
use crate::{
    document::{Document, ProjectItem},
    editor, error, Result,
};
#[cfg(test)]
use std::time::Instant;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
    time::Duration,
};
use wgpu::util::DeviceExt;
fn fail(s: impl std::fmt::Display) -> crate::Error {
    error("ARTWORK_IMPORT", "PSD", &s.to_string())
}

const PSD_CROP_WGSL: &str = r#"
struct Crop { source: vec4<u32>, extent: vec4<u32> };
@group(0) @binding(0) var<storage, read> source: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<u32>;
@group(0) @binding(2) var<uniform> crop: Crop;
@compute @workgroup_size(8, 8, 1)
fn crop_rgba8(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= crop.source.w || id.y >= crop.extent.x) { return; }
    let source_index = (crop.source.z + id.y) * crop.source.x + crop.source.y + id.x;
    let output_index = id.y * crop.source.w + id.x;
    output[output_index] = source[source_index];
}
"#;

static PSD_CROP_PIPELINE: OnceLock<Arc<wgpu::ComputePipeline>> = OnceLock::new();

fn psd_crop_pipeline(context: &crate::gpu_context::GpuContext) -> Arc<wgpu::ComputePipeline> {
    PSD_CROP_PIPELINE
        .get_or_init(|| {
            let shader = context
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("layered PSD exact crop WGSL"),
                    source: wgpu::ShaderSource::Wgsl(PSD_CROP_WGSL.into()),
                });
            Arc::new(
                context
                    .device
                    .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                        label: Some("layered PSD exact crop pipeline"),
                        layout: None,
                        module: &shader,
                        entry_point: Some("crop_rgba8"),
                        compilation_options: Default::default(),
                        cache: None,
                    }),
            )
        })
        .clone()
}

/// Crop decoder-owned RGBA8 bytes on the GPU without interpreting color or alpha.
/// The single readback is the exact byte crop required by the PNG encoder.
fn crop_rgba8_gpu(source: &[u8], geometry: CropGeometry, cancel: &AtomicBool) -> Result<Vec<u8>> {
    Ok(crop_rgba8_gpu_profiled(source, geometry, cancel)?.bytes)
}

#[derive(Clone, Copy)]
struct CropGeometry {
    source_width: u32,
    source_height: u32,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
}

#[cfg(test)]
#[derive(Debug)]
struct CropStageTimings {
    source_upload_enqueue: Duration,
    dispatch_and_completion: Duration,
    readback_map_and_copy: Duration,
}

struct ProfiledCrop {
    bytes: Vec<u8>,
    #[cfg(test)]
    timings: CropStageTimings,
}

fn crop_rgba8_gpu_profiled(
    source: &[u8],
    geometry: CropGeometry,
    cancel: &AtomicBool,
) -> Result<ProfiledCrop> {
    let CropGeometry {
        source_width,
        source_height,
        left,
        top,
        width,
        height,
    } = geometry;
    let source_len = u64::from(source_width)
        .checked_mul(u64::from(source_height))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| fail("PSD source byte count overflow"))?;
    let crop_len = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| fail("PSD crop byte count overflow"))?;
    if source_width == 0
        || source_height == 0
        || width == 0
        || height == 0
        || source_len > 4_194_304 * 4
        || crop_len > 4_194_304 * 4
        || source_len != source.len() as u64
        || left
            .checked_add(width)
            .is_none_or(|right| right > source_width)
        || top
            .checked_add(height)
            .is_none_or(|bottom| bottom > source_height)
    {
        return Err(fail("Invalid or oversized PSD crop"));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(fail("Import cancelled"));
    }
    let context = crate::gpu_context::shared().map_err(fail)?;
    let storage_limit = context.adapter_limits.max_storage_buffer_binding_size;
    let workgroup_limit = context.adapter_limits.max_compute_workgroups_per_dimension;
    if source_len > storage_limit
        || crop_len > storage_limit
        || width.div_ceil(8) > workgroup_limit
        || height.div_ceil(8) > workgroup_limit
    {
        return Err(fail("PSD crop exceeds device storage or dispatch limits"));
    }
    let reserve_bytes = source_len
        .checked_add(
            crop_len
                .checked_mul(2)
                .ok_or_else(|| fail("PSD staging size overflow"))?,
        )
        .ok_or_else(|| fail("PSD GPU allocation size overflow"))?;
    let mut reservation = context.reserve_transient(reserve_bytes, "layered PSD exact crop")?;
    #[cfg(test)]
    let source_upload_started = Instant::now();
    let source_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("layered PSD source RGBA8 bytes"),
            contents: source,
            usage: wgpu::BufferUsages::STORAGE,
        });
    #[cfg(test)]
    let source_upload_enqueue = source_upload_started.elapsed();
    let output_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("layered PSD cropped RGBA8 bytes"),
        size: crop_len,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("layered PSD crop encoder readback"),
        size: crop_len,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    #[cfg(test)]
    let dispatch_started = Instant::now();
    let pipeline = psd_crop_pipeline(&context);
    let params = [source_width, left, top, width, height, 0, 0, 0];
    let params_bytes = params
        .iter()
        .flat_map(|value| value.to_ne_bytes())
        .collect::<Vec<_>>();
    let params_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("layered PSD crop parameters"),
            contents: &params_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("layered PSD crop bindings"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: source_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("layered PSD exact crop encoder"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("layered PSD exact crop pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    encoder.copy_buffer_to_buffer(&output_buffer, 0, &readback, 0, crop_len);
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    if cancel.load(Ordering::Acquire) {
        return Err(fail("Import cancelled"));
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(fail)?;
    #[cfg(test)]
    let dispatch_and_completion = dispatch_started.elapsed();
    #[cfg(test)]
    let readback_started = Instant::now();
    receiver
        .recv_timeout(Duration::from_secs(2))
        .map_err(fail)?
        .map_err(fail)?;
    if cancel.load(Ordering::Acquire) {
        readback.unmap();
        return Err(fail("Import cancelled"));
    }
    let mapped = readback.slice(..).get_mapped_range().map_err(fail)?;
    let result = mapped.to_vec();
    drop(mapped);
    readback.unmap();
    #[cfg(test)]
    let readback_map_and_copy = readback_started.elapsed();
    Ok(ProfiledCrop {
        bytes: result,
        #[cfg(test)]
        timings: CropStageTimings {
            source_upload_enqueue,
            dispatch_and_completion,
            readback_map_and_copy,
        },
    })
}
fn take<'a>(bytes: &'a [u8], pos: &mut usize, n: usize) -> Result<&'a [u8]> {
    let end = pos
        .checked_add(n)
        .ok_or_else(|| fail("Invalid PSD length"))?;
    let data = bytes.get(*pos..end).ok_or_else(|| fail("Truncated PSD"))?;
    *pos = end;
    Ok(data)
}
fn u32_at(bytes: &[u8], pos: &mut usize) -> Result<usize> {
    Ok(u32::from_be_bytes(take(bytes, pos, 4)?.try_into().unwrap()) as usize)
}
fn preflight(bytes: &[u8]) -> Result<()> {
    if bytes.len() < 26 || &bytes[..6] != b"8BPS\0\x01" {
        return Err(fail("Choose a PSD version 1 file"));
    }
    let h = u32::from_be_bytes(bytes[14..18].try_into().unwrap());
    let w = u32::from_be_bytes(bytes[18..22].try_into().unwrap());
    if w == 0 || h == 0 || w > 4096 || h > 4096 || w as u64 * h as u64 > 4_194_304 {
        return Err(fail("Layered PSD import supports up to 4 million pixels"));
    }
    if bytes[22..26] != [0, 8, 0, 3] {
        return Err(fail(
            "Layered import currently requires 8-bit RGB PSD; use flattened import for other depths/modes",
        ));
    }
    let mut pos = 26;
    for _ in 0..2 {
        let len = u32_at(bytes, &mut pos)?;
        take(bytes, &mut pos, len)?;
    }
    let len = u32_at(bytes, &mut pos)?;
    let section = take(bytes, &mut pos, len)?;
    let mut p = 0;
    let len = u32_at(section, &mut p)?;
    let info = take(section, &mut p, len)?;
    let mut p = 0;
    let count =
        i16::from_be_bytes(take(info, &mut p, 2)?.try_into().unwrap()).unsigned_abs() as usize;
    if !(1..=128).contains(&count) {
        return Err(fail("Choose a PSD with 1–128 pixel layers"));
    }
    for _ in 0..count {
        let rect = take(info, &mut p, 16)?;
        let bounds: Vec<i32> = rect
            .chunks_exact(4)
            .map(|v| i32::from_be_bytes(v.try_into().unwrap()))
            .collect();
        if bounds[0] < 0
            || bounds[1] < 0
            || bounds[2] <= bounds[0]
            || bounds[3] <= bounds[1]
            || bounds[2] as u32 > h
            || bounds[3] as u32 > w
        {
            return Err(fail(
                "Empty or off-canvas PSD layers require flattened import in this version",
            ));
        }
        let channels = u16::from_be_bytes(take(info, &mut p, 2)?.try_into().unwrap()) as usize;
        if channels > 8 {
            return Err(fail("Unsupported layer channels"));
        }
        take(info, &mut p, channels * 6)?;
        let blend = take(info, &mut p, 12)?;
        // PSD stores 0 for a base layer and 1 for a clipped layer. psd 0.3.5's
        // is_clipping_mask accessor exposes the inverse (clipping_base).
        if blend[9] != 0 {
            return Err(fail(
                "Clipping groups need flattened import in this version",
            ));
        }
        let n = u32_at(info, &mut p)?;
        let extra = take(info, &mut p, n)?;
        let mut e = 0;
        if u32_at(extra, &mut e)? != 0 {
            return Err(fail("Layer masks need flattened import in this version"));
        }
        if extra
            .windows(4)
            .any(|v| [b"lrFX".as_slice(), b"lfx2".as_slice(), b"lfxs".as_slice()].contains(&v))
        {
            return Err(fail("Layer styles need flattened import in this version"));
        }
    }
    Ok(())
}
pub fn layered_psd(
    doc: &Document,
    path: &Path,
    directory: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> Result<(Document, String)> {
    if std::fs::metadata(path).map_err(fail)?.len() > 128 * 1024 * 1024 {
        return Err(fail("PSD exceeds 128 MiB import limit"));
    }
    let bytes = std::fs::read(path).map_err(fail)?;
    preflight(&bytes)?;
    let parsed = std::panic::catch_unwind(|| psd::Psd::from_bytes(&bytes))
        .map_err(|_| fail("PSD decoder rejected malformed data"))?
        .map_err(fail)?;
    if !parsed.groups().is_empty() {
        return Err(fail(
            "Ungroup pixel layers before layered import; grouped artwork can be imported flattened",
        ));
    }
    let mut next = doc.clone();
    let mut comp = editor::blank().compositions.remove(0);
    comp.id = editor::unique_layer_id(&next);
    comp.name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into();
    comp.width = parsed.width();
    comp.height = parsed.height();
    comp.fps = doc.composition().fps;
    comp.duration = doc.composition().duration;
    comp.layers.clear();
    comp.layer_order.clear();
    let compid = comp.id.clone();
    next.compositions.push(comp);
    next.active_composition = Some(compid.clone());
    let folder = directory.join(format!(
        "layers-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&folder).map_err(fail)?;
    let result = (|| {
        std::fs::write(folder.join("Original.psd"), &bytes).map_err(fail)?;
        next.assets.push(ProjectItem {
            primitive: None,
            path_geometry: None,
            id: editor::unique_layer_id(&next),
            name: format!(
                "{} · Original PSD",
                path.file_stem().unwrap_or_default().to_string_lossy()
            ),
            kind: "image".into(),
            size: [parsed.width() as f64, parsed.height() as f64],
            color_linear: [1.; 4],
            path: Some(folder.join("Original.psd").display().to_string()),
            duration: None,
            shape: None,
        });
        for (index, source) in parsed.layers().iter().enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err(fail("Import cancelled"));
            }
            let blend = match format!("{:?}", source.blend_mode()).as_str() {
                "Normal" => "normal",
                "Multiply" => "multiply",
                "Screen" => "screen",
                "Overlay" => "overlay",
                "Darken" => "darken",
                "Lighten" => "lighten",
                "Difference" => "difference",
                "Exclusion" => "exclusion",
                "SoftLight" => "soft-light",
                "HardLight" => "hard-light",
                "ColorDodge" => "color-dodge",
                "ColorBurn" => "color-burn",
                _ => return Err(fail("Unsupported PSD blend mode; use flattened import")),
            };
            let rgba = std::panic::catch_unwind(|| source.rgba())
                .map_err(|_| fail("Invalid PSD channel data"))?;
            let (left, top) = (
                source.layer_left().max(0) as u32,
                source.layer_top().max(0) as u32,
            );
            // The decoder exposes inclusive right/bottom, while our bounds are exclusive.
            let right = (source.layer_right().saturating_add(1).max(0) as u32).min(parsed.width());
            let bottom =
                (source.layer_bottom().saturating_add(1).max(0) as u32).min(parsed.height());
            if right <= left || bottom <= top {
                continue;
            }
            let (width, height) = (right - left, bottom - top);
            let cropped = crop_rgba8_gpu(
                &rgba,
                CropGeometry {
                    source_width: parsed.width(),
                    source_height: parsed.height(),
                    left,
                    top,
                    width,
                    height,
                },
                cancel,
            )?;
            if cancel.load(Ordering::Acquire) {
                return Err(fail("Import cancelled"));
            }
            let png = folder.join(format!("layer-{index:03}.png"));
            image::save_buffer(&png, &cropped, width, height, image::ColorType::Rgba8)
                .map_err(fail)?;
            let itemid = editor::unique_layer_id(&next);
            next.assets.push(ProjectItem {
                primitive: None,
                path_geometry: None,
                id: itemid.clone(),
                name: source.name().into(),
                kind: "image".into(),
                size: [width as f64, height as f64],
                color_linear: [1.; 4],
                path: Some(png.display().to_string()),
                duration: None,
                shape: None,
            });
            let mut layer = editor::blank().compositions.remove(0).layers.remove(0);
            layer.id = editor::unique_layer_id(&next);
            layer.name = source.name().into();
            layer.source = Some(itemid);
            layer.position = [left as f64, top as f64];
            layer.size = [width as f64, height as f64];
            layer.opacity = source.opacity() as f64 / 255.;
            // psd 0.3.5 returns the PSD hidden flag from its visible accessor.
            layer.visible = !source.visible();
            layer.blend = blend.into();
            if crate::document::expanded_blend_mode(blend) { editor::feature(&mut next,crate::document::EXPANDED_BLEND_FEATURE); }
            layer.tracks.clear();
            next.composition_mut().layer_order.push(layer.id.clone());
            next.composition_mut().layers.push(layer);
            progress(index + 1);
        }
        for f in [
            "project-items.v1",
            "media-sources.v1",
            "composition-instances.v1",
            "blend-mattes.v1",
        ] {
            editor::feature(&mut next, f);
        }
        next.validate()?;
        Ok((next, compid))
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(folder);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{crop_rgba8_gpu, crop_rgba8_gpu_profiled, CropGeometry};
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    #[test]
    #[ignore = "requires host Metal GPU; checks byte-exact RGBA8 crop and cancellation"]
    fn layered_psd_gpu_crop_preserves_rgba8_bytes_and_checks_cancel() {
        let mut source = (0..5 * 3 * 4)
            .map(|index| (index * 37 + 11) as u8)
            .collect::<Vec<_>>();
        let transparent_pixel = (5 + 2) * 4;
        source[transparent_pixel..transparent_pixel + 4].copy_from_slice(&[251, 17, 199, 0]);
        let expected = (1..3)
            .flat_map(|y| {
                let start = (y * 5 + 1) * 4;
                source[start..start + 3 * 4].iter().copied()
            })
            .collect::<Vec<_>>();
        let geometry = CropGeometry {
            source_width: 5,
            source_height: 3,
            left: 1,
            top: 1,
            width: 3,
            height: 2,
        };
        let cropped = crop_rgba8_gpu(&source, geometry, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            cropped, expected,
            "GPU crop must preserve hidden RGB and alpha bytes exactly"
        );
        assert_eq!(&cropped[4..8], &[251, 17, 199, 0]);
        assert!(crop_rgba8_gpu(
            &source[..source.len() - 1],
            geometry,
            &AtomicBool::new(false)
        )
        .is_err());
        assert!(crop_rgba8_gpu(
            &source,
            CropGeometry {
                left: 3,
                ..geometry
            },
            &AtomicBool::new(false)
        )
        .is_err());
        assert!(crop_rgba8_gpu(&source, geometry, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn layered_psd_gpu_crop_rejects_sources_above_existing_pixel_bound() {
        assert!(crop_rgba8_gpu(
            &[],
            CropGeometry {
                source_width: 3840,
                source_height: 2160,
                left: 0,
                top: 0,
                width: 1,
                height: 1,
            },
            &AtomicBool::new(false)
        )
        .is_err());
    }

    #[test]
    #[ignore = "requires host Metal GPU; records cold/warm HD and maximum-admitted PSD crop stages"]
    fn layered_psd_gpu_crop_hd_and_maximum_admission_profile() {
        for (label, width, height, repetitions) in [
            ("hd", 1920_u32, 1080_u32, 2_usize),
            ("maximum", 2048_u32, 2048_u32, 1_usize),
        ] {
            let source_started = Instant::now();
            let source = (0..width as usize * height as usize * 4)
                .map(|index| (index.wrapping_mul(31) & 255) as u8)
                .collect::<Vec<_>>();
            let source_generation = source_started.elapsed();
            for iteration in 0..repetitions {
                let started = Instant::now();
                let crop = crop_rgba8_gpu_profiled(
                    &source,
                    CropGeometry {
                        source_width: width,
                        source_height: height,
                        left: 0,
                        top: 0,
                        width,
                        height,
                    },
                    &AtomicBool::new(false),
                )
                .unwrap();
                let total_crop = started.elapsed();
                assert_eq!(crop.bytes.len(), source.len());
                let encoder_started = Instant::now();
                let output = std::env::temp_dir().join(format!(
                    "afs-psd-crop-profile-{}-{label}-{iteration}.png",
                    std::process::id()
                ));
                image::save_buffer(&output, &crop.bytes, width, height, image::ColorType::Rgba8)
                    .unwrap();
                let png_encode_and_write = encoder_started.elapsed();
                let _ = std::fs::remove_file(output);
                eprintln!(
                    "PSD crop profile label={label} iteration={iteration} size={width}x{height} source_generation={source_generation:?} source_upload_enqueue={:?} dispatch_and_completion={:?} readback_map_and_copy={:?} total_crop={total_crop:?} png_encode_and_write={png_encode_and_write:?}",
                    crop.timings.source_upload_enqueue,
                    crop.timings.dispatch_and_completion,
                    crop.timings.readback_map_and_copy,
                );
            }
        }
        assert!(crop_rgba8_gpu(
            &[],
            CropGeometry {
                source_width: 3840,
                source_height: 2160,
                left: 0,
                top: 0,
                width: 3840,
                height: 2160,
            },
            &AtomicBool::new(false)
        )
        .is_err());
    }

    fn simple_vector_pdf(stream: &str) -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 64 36] /Resources << >> /Contents 4 0 R >>".into(),
            format!("<< /Length {} >>\nstream\n{}endstream", stream.len(), stream),
        ];
        let mut pdf = "%PDF-1.4\n".to_string();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf += &format!("{} 0 obj\n{}\nendobj\n", index + 1, object);
        }
        let xref = pdf.len();
        pdf += "xref\n0 5\n0000000000 65535 f \n";
        for offset in offsets {
            pdf += &format!("{offset:010} 00000 n \n");
        }
        pdf += &format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
        pdf.into_bytes()
    }

    #[test]
    #[ignore = "requires the native helper; protects the existing editable-vector JSON route"]
    fn editable_vector_keeps_legacy_simple_shape_helper_contract() {
        let root = std::env::temp_dir().join(format!(
            "afs-editable-vector-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("simple.pdf");
        std::fs::write(&path, simple_vector_pdf("1 0 0 rg 4 5 20 12 re f\n")).unwrap();
        let (document, _) =
            super::editable_vector(&crate::editor::blank(), &path, &AtomicBool::new(false))
                .unwrap();
        let composition = document.composition();
        assert_eq!(composition.layers.len(), 1);
        let shape = composition.layers[0].shape.as_ref().unwrap();
        assert_eq!(shape.kind, "bezier");
        assert_eq!(shape.points.len(), 12);
        assert_eq!(composition.layers[0].color_linear[0], 1.0);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct VectorDocument {
    width: u32,
    height: u32,
    paths: Vec<VectorPath>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct VectorPath {
    points: Vec<[f64; 2]>,
    color: [f64; 4],
}
/// Converts bounded Quartz scanner results into ordinary editable native shape items.
pub fn vector_document(doc: &Document, bytes: &[u8], name: &str) -> Result<(Document, String)> {
    if bytes.len() > 1_048_576 {
        return Err(fail("Vector result exceeds limit"));
    }
    let input: VectorDocument = serde_json::from_slice(bytes).map_err(fail)?;
    if input.width == 0
        || input.height == 0
        || input.width > 8192
        || input.height > 8192
        || input.paths.is_empty()
        || input.paths.len() > 128
    {
        return Err(fail("Unsupported vector dimensions or path count"));
    }
    let mut next = doc.clone();
    let mut comp = editor::blank().compositions.remove(0);
    comp.id = editor::unique_layer_id(&next);
    comp.name = name.into();
    comp.width = input.width;
    comp.height = input.height;
    comp.fps = doc.composition().fps;
    comp.duration = doc.composition().duration;
    comp.layers.clear();
    comp.layer_order.clear();
    let id = comp.id.clone();
    next.compositions.push(comp);
    next.active_composition = Some(id.clone());
    for (index, path) in input.paths.into_iter().enumerate() {
        if path
            .color
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err(fail("Unsupported vector color"));
        }
        let mut color = path.color;
        for v in &mut color[..3] {
            *v = if *v <= 0.04045 {
                *v / 12.92
            } else {
                ((*v + 0.055) / 1.055).powf(2.4)
            };
        }
        let shape = crate::document::Shape {
            kind: "bezier".into(),
            points: path.points,
        };
        let item = ProjectItem {
            primitive: None,
            path_geometry: None,
            id: editor::unique_layer_id(&next),
            name: format!("{name} · Path {}", index + 1),
            kind: "solid".into(),
            size: [input.width as f64, input.height as f64],
            color_linear: color,
            path: None,
            duration: None,
            shape: Some(shape.clone()),
        };
        let source = item.id.clone();
        let layername = item.name.clone();
        next.assets.push(item);
        let mut layer = editor::blank().compositions.remove(0).layers.remove(0);
        layer.id = editor::unique_layer_id(&next);
        layer.name = layername;
        layer.position = [0., 0.];
        layer.size = [input.width as f64, input.height as f64];
        layer.color_linear = color;
        layer.opacity = 1.;
        layer.visible = true;
        layer.tracks.clear();
        layer.effects.clear();
        layer.source = Some(source);
        layer.shape = Some(shape);
        next.composition_mut().layer_order.push(layer.id.clone());
        next.composition_mut().layers.push(layer);
    }
    for feature in [
        "project-items.v1",
        "project-shapes.v1",
        "shape-masks.v1",
        "bezier-paths.v1",
        "composition-instances.v1",
    ] {
        editor::feature(&mut next, feature);
    }
    next.validate()?;
    Ok((next, id))
}

pub fn editable_vector(
    doc: &Document,
    path: &Path,
    cancel: &AtomicBool,
) -> Result<(Document, String)> {
    if cancel.load(Ordering::Acquire) {
        return Err(fail("Import cancelled"));
    }
    let bytes = crate::media::run_helper(&["vector-artwork".into(), path.display().to_string()])?;
    if cancel.load(Ordering::Acquire) {
        return Err(fail("Import cancelled"));
    }
    vector_document(
        doc,
        &bytes,
        &path.file_stem().unwrap_or_default().to_string_lossy(),
    )
}
