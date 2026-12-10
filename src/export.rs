//! Streaming PNG sequence export from an immutable document snapshot.
use crate::{document::Document, error, evaluate, render, storage, Result};
use serde::Serialize;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
pub const IMAGE_OUTPUT: &str = "org.aetherflow.image-output";
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ImageFormat {
    #[default]
    Png8,
    Png16,
    Exr32,
}
impl ImageFormat {
    pub const ALL: [Self; 3] = [Self::Png8, Self::Png16, Self::Exr32];
    pub fn id(self) -> &'static str {
        match self {
            Self::Png8 => "png8",
            Self::Png16 => "png16",
            Self::Exr32 => "exr32",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Png8 => "PNG · 8 bpc RGBA",
            Self::Png16 => "PNG · 16 bpc RGBA",
            Self::Exr32 => "OpenEXR · 32-bit float RGBA",
        }
    }
    pub fn extension(self) -> &'static str {
        if self == Self::Exr32 {
            "exr"
        } else {
            "png"
        }
    }
}
pub fn image_format(doc: &Document) -> ImageFormat {
    match doc.extensions.get(IMAGE_OUTPUT).and_then(|v| v.as_str()) {
        Some("png16") => ImageFormat::Png16,
        Some("exr32") => ImageFormat::Exr32,
        _ => ImageFormat::Png8,
    }
}
pub fn set_image_format(doc: &mut Document, format: ImageFormat) {
    doc.extensions
        .insert(IMAGE_OUTPUT.into(), format.id().into());
}
pub fn image_bytes(
    image: &render::Image,
    format: ImageFormat,
    origin: Option<&crate::provenance::Origin>,
) -> Result<Vec<u8>> {
    render::record_cpu_image_export();
    if format == ImageFormat::Png8 {
        return render::png_bytes_with_origin(image, origin);
    }
    let straight = |i: usize| {
        let p = image.pixels[i];
        if p[3] > 0. {
            [p[0] / p[3], p[1] / p[3], p[2] / p[3], p[3]]
        } else {
            [0.; 4]
        }
    };
    let fail = |e: &dyn std::fmt::Display| error("IMAGE_ENCODE", "export", &e.to_string());
    if format == ImageFormat::Exr32 {
        use exr::prelude::*;
        let mut attributes = LayerAttributes::named("RGBA");
        attributes.software_name = Some(Text::from("AetherFlow"));
        if let Some(origin) = origin {
            origin.validate()?;
            let text = serde_json::to_string(origin).map_err(|e| fail(&e))?;
            attributes.other.insert(
                Text::from("AetherFlow.Project"),
                exr::meta::attribute::AttributeValue::Text(Text::from(text.as_str())),
            );
        }
        let layer = Layer::new(
            (image.width as usize, image.height as usize),
            attributes,
            Encoding::SMALL_FAST_LOSSLESS,
            SpecificChannels::rgba(|p: Vec2<usize>| {
                let p = straight(p.y() * image.width as usize + p.x());
                (p[0], p[1], p[2], p[3])
            }),
        );
        let mut buffer = std::io::Cursor::new(Vec::new());
        exr::prelude::Image::from_layer(layer)
            .write()
            .to_buffered(&mut buffer)
            .map_err(|e| fail(&e))?;
        return Ok(buffer.into_inner());
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Sixteen);
        if image.role.is_color() {
            encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
        }
        if let Some(origin) = origin {
            origin.validate()?;
            encoder
                .add_itxt_chunk(
                    crate::provenance::PNG_KEY.into(),
                    serde_json::to_string(origin).map_err(|e| fail(&e))?,
                )
                .map_err(|e| fail(&e))?;
        }
        let mut samples = Vec::with_capacity(image.pixels.len() * 8);
        for i in 0..image.pixels.len() {
            let mut p = straight(i);
            for v in &mut p[..3] {
                if !image.role.is_color() {
                    continue;
                }
                *v = if *v <= 0.0031308 {
                    *v * 12.92
                } else {
                    1.055 * v.powf(1. / 2.4) - 0.055
                };
            }
            for v in p {
                samples.extend(((v.clamp(0., 1.) * 65535.).round() as u16).to_be_bytes());
            }
        }
        encoder
            .write_header()
            .map_err(|e| fail(&e))?
            .write_image_data(&samples)
            .map_err(|e| fail(&e))?;
    }
    Ok(bytes)
}

/// Pack a resident frame on the GPU, then pass only the final encoder-ready
/// byte stream to the CPU codec. Float EXR samples remain little-endian;
/// PNG16 samples are packed big-endian on the device.
pub fn gpu_image_bytes(
    frame: &crate::gpu_frame::GpuFrame,
    format: ImageFormat,
    origin: Option<&crate::provenance::Origin>,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>> {
    use crate::gpu_output::{
        AlphaMode, AlphaZeroRgb, ByteOrder, OutputFormat, OutputOptions, TransferEncoding,
    };
    let (format_kind, byte_order, transfer) = match format {
        ImageFormat::Png8 => (
            OutputFormat::Rgba8,
            ByteOrder::LittleEndian,
            if frame.role().is_color() {
                TransferEncoding::Srgb
            } else {
                TransferEncoding::Linear
            },
        ),
        ImageFormat::Png16 => (
            OutputFormat::Rgba16,
            ByteOrder::BigEndian,
            if frame.role().is_color() {
                TransferEncoding::Srgb
            } else {
                TransferEncoding::Linear
            },
        ),
        ImageFormat::Exr32 => (
            OutputFormat::Float32,
            ByteOrder::LittleEndian,
            TransferEncoding::Linear,
        ),
    };
    let packed = crate::gpu_output::pack_rgba(
        frame,
        OutputOptions {
            format: format_kind,
            byte_order,
            transfer,
            alpha: AlphaMode::Straight,
            alpha_zero_rgb: AlphaZeroRgb::Zero,
        },
        cancelled,
    )?;
    image_bytes_packed(&packed, format, origin)
}

pub fn image_bytes_packed(
    packed: &crate::gpu_output::PackedPixels,
    format: ImageFormat,
    origin: Option<&crate::provenance::Origin>,
) -> Result<Vec<u8>> {
    use crate::gpu_output::{ByteOrder, OutputFormat};
    let fail = |e: &dyn std::fmt::Display| error("IMAGE_ENCODE", "export", &e.to_string());
    let pixels = (packed.width as usize)
        .checked_mul(packed.height as usize)
        .ok_or_else(|| error("LIMIT_EXCEEDED", "export", "pixel count overflow"))?;
    match format {
        ImageFormat::Png8 => {
            if packed.format != OutputFormat::Rgba8
                || packed.row_stride != packed.width.checked_mul(4).unwrap_or(0)
                || packed.bytes.len() != pixels.saturating_mul(4)
            {
                return Err(error(
                    "INVALID_IMAGE",
                    "export",
                    "packed PNG8 layout mismatch",
                ));
            }
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, packed.width, packed.height);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                if packed.role.is_color() {
                    encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
                }
                add_origin(&mut encoder, origin)?;
                encoder
                    .write_header()
                    .map_err(|e| fail(&e))?
                    .write_image_data(&packed.bytes)
                    .map_err(|e| fail(&e))?;
            }
            Ok(bytes)
        }
        ImageFormat::Png16 => {
            if packed.format != OutputFormat::Rgba16
                || packed.byte_order != ByteOrder::BigEndian
                || packed.row_stride != packed.width.checked_mul(8).unwrap_or(0)
                || packed.bytes.len() != pixels.saturating_mul(8)
            {
                return Err(error(
                    "INVALID_IMAGE",
                    "export",
                    "packed PNG16 layout mismatch",
                ));
            }
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, packed.width, packed.height);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Sixteen);
                if packed.role.is_color() {
                    encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
                }
                add_origin(&mut encoder, origin)?;
                encoder
                    .write_header()
                    .map_err(|e| fail(&e))?
                    .write_image_data(&packed.bytes)
                    .map_err(|e| fail(&e))?;
            }
            Ok(bytes)
        }
        ImageFormat::Exr32 => {
            if packed.format != OutputFormat::Float32
                || packed.byte_order != ByteOrder::LittleEndian
                || packed.row_stride != packed.width.checked_mul(16).unwrap_or(0)
                || packed.bytes.len() != pixels.saturating_mul(16)
            {
                return Err(error(
                    "INVALID_IMAGE",
                    "export",
                    "packed EXR32 layout mismatch",
                ));
            }
            use exr::prelude::*;
            let mut attributes = LayerAttributes::named("RGBA");
            attributes.software_name = Some(Text::from("AetherFlow"));
            if let Some(origin) = origin {
                origin.validate()?;
                let text = serde_json::to_string(origin).map_err(|e| fail(&e))?;
                attributes.other.insert(
                    Text::from("AetherFlow.Project"),
                    exr::meta::attribute::AttributeValue::Text(Text::from(text.as_str())),
                );
            }
            let layer = Layer::new(
                (packed.width as usize, packed.height as usize),
                attributes,
                Encoding::SMALL_FAST_LOSSLESS,
                SpecificChannels::rgba(|p: Vec2<usize>| {
                    let base = (p.y() * packed.width as usize + p.x()) * 16;
                    let channel = |index: usize| {
                        let offset = base + index * 4;
                        f32::from_le_bytes(packed.bytes[offset..offset + 4].try_into().unwrap())
                    };
                    (channel(0), channel(1), channel(2), channel(3))
                }),
            );
            let mut buffer = std::io::Cursor::new(Vec::new());
            exr::prelude::Image::from_layer(layer)
                .write()
                .to_buffered(&mut buffer)
                .map_err(|e| fail(&e))?;
            Ok(buffer.into_inner())
        }
    }
}

fn add_origin<W: std::io::Write>(
    encoder: &mut png::Encoder<'_, W>,
    origin: Option<&crate::provenance::Origin>,
) -> Result<()> {
    if let Some(origin) = origin {
        origin.validate()?;
        encoder
            .add_itxt_chunk(
                crate::provenance::PNG_KEY.into(),
                serde_json::to_string(origin)
                    .map_err(|e| error("PNG_METADATA", "origin", &e.to_string()))?,
            )
            .map_err(|e| error("PNG_METADATA", "origin", &e.to_string()))?;
    }
    Ok(())
}
pub const MAX_EXPORT_FRAMES: i64 = 3600;
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub format: &'static str,
    pub status: String,
    pub first_frame: i64,
    pub last_frame: i64,
    pub completed_frames: i64,
    pub fps: crate::document::Time,
    pub width: u32,
    pub height: u32,
    pub source_revision: u64,
    pub error: Option<String>,
}
pub fn validate_range(doc: &Document, first: i64, last: i64) -> Result<()> {
    doc.validate()?;
    let count = evaluate::frame_count(doc.composition())?;
    if first < 0 || last < first || last >= count || last - first >= MAX_EXPORT_FRAMES {
        return Err(error(
            "INVALID_RANGE",
            "export",
            "choose 1..3600 frames within the composition (inclusive range)",
        ));
    }
    evaluate::frame_time(doc.composition(), last)?;
    crate::roto::preflight(doc, first, last)?;
    Ok(())
}
fn manifest(path: &Path, report: &Report) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(report)
        .map_err(|e| error("REPORT_ERROR", "export", &e.to_string()))?;
    storage::atomic_write(&path.join("manifest.json"), &bytes, storage::Fault::None)
}
/// Destination must not exist. One image is held at a time. Cancellation is checked
/// before rendering and before writing, and partial output is explicitly marked.
/// Default production sequence export uses the strict resident GPU renderer.
pub fn sequence(
    doc: &Document,
    revision: u64,
    destination: &Path,
    first: i64,
    last: i64,
    cancelled: &AtomicBool,
    progress: impl FnMut(i64),
) -> Result<Report> {
    sequence_gpu(doc, revision, destination, first, last, cancelled, progress)
}

/// CPU renderer/encoder path retained as an explicit correctness reference.
pub fn sequence_reference(
    doc: &Document,
    revision: u64,
    destination: &Path,
    first: i64,
    last: i64,
    cancelled: &AtomicBool,
    progress: impl FnMut(i64),
) -> Result<Report> {
    sequence_with_renderer(SequenceExportRequest {
        doc,
        revision,
        destination,
        first,
        last,
        cancelled,
        progress,
        render_and_encode: |doc: &Document, frame: i64, _cancelled: &AtomicBool| {
            let image = render::at_frame(doc, frame)?;
            image_bytes(
                &image,
                image_format(doc),
                crate::provenance::get(doc).as_ref(),
            )
        },
    })
}

/// Strict resident-GPU image sequence export for Studio and production clients.
/// Only the final packed encoder bytes cross to the CPU; codecs remain CPU-side.
pub fn sequence_gpu(
    doc: &Document,
    revision: u64,
    destination: &Path,
    first: i64,
    last: i64,
    cancelled: &AtomicBool,
    progress: impl FnMut(i64),
) -> Result<Report> {
    sequence_with_renderer(SequenceExportRequest {
        doc,
        revision,
        destination,
        first,
        last,
        cancelled,
        progress,
        render_and_encode: |doc: &Document, frame: i64, cancelled: &AtomicBool| {
            let time = evaluate::frame_time(doc.composition(), frame)?;
            let gpu =
                render::at_time_gpu_cancelable(doc, time, &|| cancelled.load(Ordering::Acquire))
                    .map_err(|failure| {
                        if cancelled.load(Ordering::Acquire) {
                            error("CANCELLED", "export", "GPU frame render cancelled")
                        } else {
                            failure
                        }
                    })?;
            gpu_image_bytes(
                &gpu,
                image_format(doc),
                crate::provenance::get(doc).as_ref(),
                cancelled,
            )
        },
    })
}

struct SequenceExportRequest<'a, P, R> {
    doc: &'a Document,
    revision: u64,
    destination: &'a Path,
    first: i64,
    last: i64,
    cancelled: &'a AtomicBool,
    progress: P,
    render_and_encode: R,
}

fn sequence_with_renderer<P, R>(request: SequenceExportRequest<'_, P, R>) -> Result<Report>
where
    P: FnMut(i64),
    R: FnMut(&Document, i64, &AtomicBool) -> Result<Vec<u8>>,
{
    let SequenceExportRequest {
        doc,
        revision,
        destination,
        first,
        last,
        cancelled,
        mut progress,
        mut render_and_encode,
    } = request;
    validate_range(doc, first, last)?;
    std::fs::create_dir(destination)
        .map_err(|e| error("IO_ERROR", "export directory", &e.to_string()))?;
    let c = doc.composition();
    let mut report = Report {
        format: if image_format(doc) == ImageFormat::Exr32 {
            "aetherflow.exr-sequence.v1"
        } else {
            "aetherflow.png-sequence.v1"
        },
        status: "running".into(),
        first_frame: first,
        last_frame: last,
        completed_frames: 0,
        fps: c.fps,
        width: c.width,
        height: c.height,
        source_revision: revision,
        error: None,
    };
    let result: Result<()> = (|| {
        manifest(destination, &report)?;
        let staged = storage::stage_media(doc, destination, cancelled)?;
        let doc = &staged;
        storage::atomic_write(
            &destination.join("Source.aetherflow.json"),
            &storage::portable(doc, &destination.join("Source.aetherflow.json")).serialize()?,
            storage::Fault::None,
        )?;
        for frame in first..=last {
            if cancelled.load(Ordering::Acquire) {
                break;
            }
            let format = image_format(doc);
            let bytes = render_and_encode(doc, frame, cancelled)?;
            if cancelled.load(Ordering::Acquire) {
                break;
            }
            storage::atomic_write(
                &destination.join(format!("frame-{frame:06}.{}", format.extension())),
                &bytes,
                storage::Fault::None,
            )?;
            report.completed_frames += 1;
            progress(report.completed_frames);
        }
        Ok(())
    })();
    let result = match result {
        Err(e) if e.code == "CANCELLED" => Ok(()),
        other => other,
    };
    report.status = if result.is_err() {
        "failed"
    } else if report.completed_frames == last - first + 1 {
        "complete"
    } else {
        "cancelled"
    }
    .into();
    if let Err(ref e) = result {
        report.error = Some(format!("{e}"));
    }
    let finalized = manifest(destination, &report);
    result?;
    finalized?;
    Ok(report)
}
/// Export a frozen source-space matte through the existing sequence/report lifecycle.
/// Samples are linear 16-bit grayscale at the stored refinement resolution.
pub fn matte_sequence(
    doc: &Document,
    object: &crate::roto::Object,
    destination: &Path,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(i64),
) -> Result<Report> {
    validate_range(doc, object.first, object.last)?;
    let first = object
        .frames
        .iter()
        .find(|f| f.frame == object.first && f.frozen)
        .ok_or_else(|| {
            error(
                "ROTO_ERROR",
                "matte export",
                "Freeze the complete span first",
            )
        })?;
    std::fs::create_dir(destination)
        .map_err(|e| error("IO_ERROR", "matte export", &e.to_string()))?;
    let mut report = Report {
        format: "aetherflow.matte-sequence.v1",
        status: "running".into(),
        first_frame: object.first,
        last_frame: object.last,
        completed_frames: 0,
        fps: object.fps,
        width: first.size[0],
        height: first.size[1],
        source_revision: object.revision,
        error: None,
    };
    let result = (|| -> Result<()> {
        manifest(destination, &report)?;
        for frame in object.first..=object.last {
            if cancelled.load(Ordering::Acquire) {
                report.status = "cancelled".into();
                break;
            }
            let f = object
                .frames
                .iter()
                .find(|f| f.frame == frame && f.frozen)
                .ok_or_else(|| error("ROTO_ERROR", "matte export", "Missing frozen frame"))?;
            let matte = match crate::gpu_roto_matte::load(doc, f, &object.finish, &|| {
                cancelled.load(Ordering::Acquire)
            }) {
                Ok(matte) => matte,
                Err(error) if error.code == "CANCELLED" => {
                    report.status = "cancelled".into();
                    break;
                }
                Err(error) => return Err(error),
            };
            let scalar_bytes =
                match crate::gpu_roto_matte::quantize_alpha16_png_bytes(&matte, &|| {
                    cancelled.load(Ordering::Acquire)
                }) {
                    Ok(bytes) => bytes,
                    Err(error) if error.code == "CANCELLED" => {
                        report.status = "cancelled".into();
                        break;
                    }
                    Err(error) => return Err(error),
                };
            if cancelled.load(Ordering::Acquire) {
                report.status = "cancelled".into();
                break;
            }
            let mut bytes = std::io::Cursor::new(Vec::new());
            let mut encoder = png::Encoder::new(&mut bytes, matte.width(), matte.height());
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Sixteen);
            let mut writer = encoder
                .write_header()
                .map_err(|e| error("PNG_ERROR", "matte export", &e.to_string()))?;
            writer
                .write_image_data(&scalar_bytes)
                .map_err(|e| error("PNG_ERROR", "matte export", &e.to_string()))?;
            drop(writer);
            if cancelled.load(Ordering::Acquire) {
                report.status = "cancelled".into();
                break;
            }
            storage::atomic_write(
                &destination.join(format!("frame-{frame:06}.png")),
                &bytes.into_inner(),
                storage::Fault::None,
            )?;
            report.completed_frames += 1;
            progress(frame);
            manifest(destination, &report)?;
        }
        if report.status == "running" {
            report.status = "complete".into();
        }
        Ok(())
    })();
    if let Err(e) = result {
        report.status = "failed".into();
        report.error = Some(e.to_string());
    }
    manifest(destination, &report)?;
    Ok(report)
}
