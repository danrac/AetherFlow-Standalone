//! Streaming PNG sequence export from an immutable document snapshot.
use crate::{document::Document, error, evaluate, render, storage, Result};
use crate::color_finishing::{self, OutputProfile,ToneMapping};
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
    Tiff8,
    Tiff16,
}
impl ImageFormat {
    pub const ALL: [Self; 5] = [Self::Png8, Self::Png16, Self::Tiff8, Self::Tiff16, Self::Exr32];
    pub fn id(self) -> &'static str {
        match self {
            Self::Png8 => "png8",
            Self::Png16 => "png16",
            Self::Exr32 => "exr32",
            Self::Tiff8 => "tiff8",
            Self::Tiff16 => "tiff16",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Png8 => "PNG · 8 bpc RGBA",
            Self::Png16 => "PNG · 16 bpc RGBA",
            Self::Exr32 => "OpenEXR · 32-bit float RGBA",
            Self::Tiff8 => "TIFF · 8 bpc RGBA",
            Self::Tiff16 => "TIFF · 16 bpc RGBA",
        }
    }
    pub fn extension(self) -> &'static str {
        if self == Self::Exr32 {
            "exr"
        } else if matches!(self,Self::Tiff8|Self::Tiff16) {
            "tiff"
        } else {
            "png"
        }
    }
}
pub fn image_format(doc: &Document) -> ImageFormat {
    match doc.extensions.get(IMAGE_OUTPUT).and_then(|v| v.as_str()) {
        Some("png16") => ImageFormat::Png16,
        Some("exr32") => ImageFormat::Exr32,
        Some("tiff8") => ImageFormat::Tiff8,
        Some("tiff16") => ImageFormat::Tiff16,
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
    if matches!(format,ImageFormat::Tiff8|ImageFormat::Tiff16) {return image_bytes_profile(image,format,if image.role.is_color(){OutputProfile::Srgb}else{OutputProfile::Legacy},origin);}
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
            attributes.other.insert(
                Text::from(crate::provenance::PNG_KEY),
                exr::meta::attribute::AttributeValue::Text(Text::from(origin.legacy_json()?.as_str())),
            );
            if let Some(xml)=origin.xml()? {
                attributes.other.insert(Text::from(crate::provenance::EXR_XMP_KEY),
                    exr::meta::attribute::AttributeValue::Text(Text::from(xml.as_str())));
            }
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
        add_origin(&mut encoder, origin)?;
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

/// CPU reference encoder for explicitly profile-managed outputs. Production
/// Studio uses gpu_image_bytes_profile, not this per-pixel oracle.
pub fn image_bytes_profile(image:&render::Image,format:ImageFormat,profile:OutputProfile,
    origin:Option<&crate::provenance::Origin>)->Result<Vec<u8>> {
    image_bytes_profile_tone(image,format,profile,ToneMapping::default(),origin)
}
pub fn image_bytes_profile_tone(image:&render::Image,format:ImageFormat,profile:OutputProfile,tone:ToneMapping,
    origin:Option<&crate::provenance::Origin>)->Result<Vec<u8>> {
    if !tone.valid(){return Err(error("INVALID_TONE_MAPPING","export","Invalid exposure"));}
    let tone=if format==ImageFormat::Exr32||!image.role.is_color(){ToneMapping::default()}else{tone};
    if tone.is_default() && profile==OutputProfile::Legacy && !matches!(format,ImageFormat::Tiff8|ImageFormat::Tiff16){return image_bytes(image,format,origin);}

    profile.validate_image(format)?;
    if profile!=OutputProfile::Legacy && !image.role.is_color(){return Err(error("UNSUPPORTED_OUTPUT_PROFILE","export","Color output profiles cannot be applied to numeric data"));}
    use crate::gpu_output::{ByteOrder,OutputFormat,PackedPixels};
    let (kind,order,bpp)=match format{
        ImageFormat::Png8|ImageFormat::Tiff8=>(OutputFormat::Rgba8,ByteOrder::LittleEndian,4),
        ImageFormat::Png16|ImageFormat::Tiff16=>(OutputFormat::Rgba16,ByteOrder::BigEndian,8),
        ImageFormat::Exr32=>(OutputFormat::Float32,ByteOrder::LittleEndian,16),
    };
    let mut bytes=Vec::with_capacity(image.pixels.len()*bpp as usize);
    for p in &image.pixels{
        if p.iter().any(|v|!v.is_finite())||!(0.0..=1.0).contains(&p[3]){
            return Err(error("INVALID_IMAGE","export","Invalid premultiplied color sample"));
        }
        let rgb=if p[3]>0. { [p[0]/p[3],p[1]/p[3],p[2]/p[3]] } else {[0.;3]};
        let rgb=tone.reference(rgb);
        let rgb=if profile==OutputProfile::Legacy && !image.role.is_color(){rgb}else{color_finishing::reference_encode_gamut(if profile==OutputProfile::Legacy{OutputProfile::Srgb}else{profile},rgb,tone.gamut_compression)};
        if rgb.iter().any(|v|!v.is_finite()){return Err(error("INVALID_IMAGE","export","Nonfinite output color"));}
        for v in [rgb[0],rgb[1],rgb[2],p[3]]{
            match format{
                ImageFormat::Png8|ImageFormat::Tiff8=>bytes.push((v.clamp(0.,1.)*255.).round() as u8),
                ImageFormat::Png16|ImageFormat::Tiff16=>bytes.extend(((v.clamp(0.,1.)*65535.).round() as u16).to_be_bytes()),
                ImageFormat::Exr32=>bytes.extend(v.to_le_bytes()),
            }
        }
    }
    image_bytes_packed_profile(&PackedPixels{
        width:image.width,height:image.height,row_stride:image.width*bpp,format:kind,byte_order:order,role:image.role,hdr:format==ImageFormat::Exr32,bytes,
    },format,profile,origin)
}

/// Pack a resident frame on the GPU, then pass only the final encoder-ready
/// byte stream to the CPU codec. Float EXR samples remain little-endian;
/// PNG16 samples are packed big-endian on the device.
pub fn gpu_image_bytes(
    frame: &crate::gpu_frame::GpuFrame, format:ImageFormat,
    origin:Option<&crate::provenance::Origin>, cancelled:&AtomicBool,
)->Result<Vec<u8>> {
    gpu_image_bytes_profile(frame,format,OutputProfile::Legacy,origin,cancelled)
}
pub fn gpu_image_bytes_profile(
    frame: &crate::gpu_frame::GpuFrame, format:ImageFormat, profile:OutputProfile,
    origin:Option<&crate::provenance::Origin>, cancelled:&AtomicBool,
)->Result<Vec<u8>> {
    gpu_image_bytes_profile_tone(frame,format,profile,ToneMapping::default(),origin,cancelled)
}
pub fn gpu_image_bytes_profile_tone(
    frame:&crate::gpu_frame::GpuFrame,format:ImageFormat,profile:OutputProfile,tone:ToneMapping,
    origin:Option<&crate::provenance::Origin>,cancelled:&AtomicBool
)->Result<Vec<u8>>{
    let packed=gpu_pack_image_profile_tone(frame,format,profile,tone,cancelled)?;
    image_bytes_packed_profile(&packed,format,profile,origin)
}

/// Pack the native GPU frame exactly once. The inline review codec may try
/// another lossless PNG filter on these same bytes but never render, transfer,
/// resample, or recolor the image again.
fn gpu_pack_image_profile_tone(
    frame:&crate::gpu_frame::GpuFrame,format:ImageFormat,profile:OutputProfile,
    tone:ToneMapping,cancelled:&AtomicBool,
)->Result<crate::gpu_output::PackedPixels>{
    profile.validate_image(format)?;
    if profile!=OutputProfile::Legacy && !frame.role().is_color() {
        return Err(error("UNSUPPORTED_OUTPUT_PROFILE","export","Color output profiles cannot be applied to numeric data"));
    }
    use crate::gpu_output::{
        AlphaMode, AlphaZeroRgb, ByteOrder, OutputFormat, OutputOptions, TransferEncoding,
    };
    let (format_kind, byte_order, transfer) = match format {
        ImageFormat::Png8|ImageFormat::Tiff8 => (
            OutputFormat::Rgba8,
            ByteOrder::LittleEndian,
            if frame.role().is_color() {
                TransferEncoding::Srgb
            } else {
                TransferEncoding::Linear
            },
        ),
        ImageFormat::Png16|ImageFormat::Tiff16 => (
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
    let transfer=if profile==OutputProfile::Legacy {transfer} else {profile.transfer(format)};
    crate::gpu_output::pack_rgba_with_tone(
        frame,
        OutputOptions {
            format: format_kind,
            byte_order,
            transfer,
            alpha: AlphaMode::Straight,
            alpha_zero_rgb: AlphaZeroRgb::Zero,
        },
        tone,cancelled,
    )
}

/// Preserve the existing 2 MiB native inline image envelope. On overflow,
/// attempt just one Fast/Adaptive scanline-filter encode of the already
/// GPU-packed, encoder-ready RGBA8 bytes (up to the existing 8 MP artifact
/// extent budget). Never change raster/sample quality or exact commit
/// evidence. Artifact and durable sequence encoders remain byte-identical.
pub(crate) const INLINE_PREVIEW_PNG_MAX_BYTES:usize=2*1024*1024;
pub(crate) fn bounded_inline_preview_png8(
    frame:&crate::gpu_frame::GpuFrame,tone:ToneMapping,cancelled:&AtomicBool,
)->Result<(Vec<u8>,bool)>{
    let packed=gpu_pack_image_profile_tone(frame,ImageFormat::Png8,OutputProfile::Legacy,tone,cancelled)?;
    bounded_inline_preview_png8_packed(&packed,INLINE_PREVIEW_PNG_MAX_BYTES,cancelled)
}
fn bounded_inline_preview_png8_packed(
    packed:&crate::gpu_output::PackedPixels,limit:usize,cancelled:&AtomicBool,
)->Result<(Vec<u8>,bool)>{
    let check=||if cancelled.load(Ordering::Acquire){Err(error("CANCELLED","png","Preview encoding cancelled"))}else{Ok(())};
    check()?;
    let mut bytes=image_bytes_packed_profile(packed,ImageFormat::Png8,OutputProfile::Legacy,None)?;
    check()?;
    // 8,388,608 RGBA8 pixels maximum; do not retry huge images.
    let mut adaptive=false;
    if bytes.len()>limit && packed.bytes.len()<=32*1024*1024 {
        let retry=image_bytes_packed_profile_codec(packed,ImageFormat::Png8,OutputProfile::Legacy,None,true)?;
        check()?;
        if retry.len()<bytes.len(){bytes=retry;adaptive=true;}
    }
    Ok((bytes,adaptive))
}

/// Pinned TIFF codec; straight RGBA with explicit unassociated alpha, standard
/// ICC (34675), XMP (700), and a recognizable bounded legacy locator.
fn tiff_bytes(packed:&crate::gpu_output::PackedPixels,format:ImageFormat,profile:OutputProfile,
    origin:Option<&crate::provenance::Origin>)->Result<Vec<u8>> {
    use tiff::{encoder::{TiffEncoder,colortype,TiffValue},tags::{Tag,Type,ExtraSamples}};
    use crate::gpu_output::{ByteOrder,OutputFormat};
    use std::borrow::Cow;
    struct Icc<'a>(&'a [u8]);
    impl TiffValue for Icc<'_>{
        const BYTE_LEN:u8=1;const FIELD_TYPE:Type=Type::UNDEFINED;
        fn count(&self)->usize{self.0.len()}
        fn data(&self)->Cow<'_,[u8]>{Cow::Borrowed(self.0)}
    }
    let fail=|e:tiff::TiffError|error("IMAGE_ENCODE","TIFF",&e.to_string());
    let eight=format==ImageFormat::Tiff8;
    let bpp=if eight{4}else{8};
    let size=packed.width.checked_mul(bpp).and_then(|n|n.checked_mul(packed.height))
        .ok_or_else(||error("LIMIT_EXCEEDED","TIFF","TIFF byte size overflow"))?;
    if packed.bytes.len()!=size as usize || packed.row_stride!=packed.width*bpp
        || packed.format!=if eight{OutputFormat::Rgba8}else{OutputFormat::Rgba16}
        || (!eight && packed.byte_order!=ByteOrder::BigEndian) {
        return Err(error("INVALID_IMAGE","TIFF","Packed TIFF layout mismatch"));
    }
    let icc=if packed.role.is_color(){color_finishing::output_icc(if profile==OutputProfile::Legacy{OutputProfile::Srgb}else{profile})}else{None};
    let legacy=origin.map(|o|o.legacy_json().map(|j|format!("AetherFlow.Project:{j}"))).transpose()?;
    let xml=origin.map(|o|o.xml()).transpose()?.flatten();
    let mut bytes=std::io::Cursor::new(Vec::new());
    {
        let mut enc=TiffEncoder::new(&mut bytes).map_err(fail)?;
        macro_rules! write_image {($kind:ty,$data:expr)=>{{
            let mut image=enc.new_image::<$kind>(packed.width,packed.height).map_err(fail)?;
            // RGBA already has four channels; declare the fourth unassociated.
            image.encoder().write_tag(Tag::ExtraSamples,ExtraSamples::UnassociatedAlpha.to_u16()).map_err(fail)?;
            if let Some(icc)=icc.as_deref(){image.encoder().write_tag(Tag::IccProfile,Icc(icc)).map_err(fail)?;}
            if let Some(s)=legacy.as_deref(){image.encoder().write_tag(Tag::ImageDescription,s).map_err(fail)?;}
            if let Some(s)=xml.as_deref(){image.encoder().write_tag(Tag::Unknown(700),s.as_bytes()).map_err(fail)?;}
            image.write_data($data).map_err(fail)?;
        }}}
        if eight{write_image!(colortype::RGBA8,&packed.bytes)}
        else{let words:Vec<u16>=packed.bytes.chunks_exact(2).map(|v|u16::from_be_bytes([v[0],v[1]])).collect();write_image!(colortype::RGBA16,&words)}
    }
    Ok(bytes.into_inner())
}

pub fn image_bytes_packed(
    packed:&crate::gpu_output::PackedPixels,format:ImageFormat,
    origin:Option<&crate::provenance::Origin>,
)->Result<Vec<u8>> {
    image_bytes_packed_profile(packed,format,OutputProfile::Legacy,origin)
}
fn image_bytes_packed_profile(
    packed:&crate::gpu_output::PackedPixels,format:ImageFormat,profile:OutputProfile,
    origin:Option<&crate::provenance::Origin>,
)->Result<Vec<u8>> {
    image_bytes_packed_profile_codec(packed,format,profile,origin,false)
}

fn image_bytes_packed_profile_codec(
    packed:&crate::gpu_output::PackedPixels,format:ImageFormat,profile:OutputProfile,
    origin:Option<&crate::provenance::Origin>,adaptive_png8:bool,
)->Result<Vec<u8>> {
    profile.validate_image(format)?;
    use crate::gpu_output::{ByteOrder, OutputFormat};
    let fail = |e: &dyn std::fmt::Display| error("IMAGE_ENCODE", "export", &e.to_string());
    let pixels = (packed.width as usize)
        .checked_mul(packed.height as usize)
        .ok_or_else(|| error("LIMIT_EXCEEDED", "export", "pixel count overflow"))?;
    match format {
        ImageFormat::Tiff8|ImageFormat::Tiff16 => tiff_bytes(packed,format,profile,origin),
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
                let mut encoder = if let Some(icc)=color_finishing::output_icc(profile).filter(|_|profile!=OutputProfile::Srgb) {
                    let mut info=png::Info::with_size(packed.width,packed.height);
                    info.color_type=png::ColorType::Rgba;info.bit_depth=png::BitDepth::Eight;
                    info.icc_profile=Some(std::borrow::Cow::Owned(icc));
                    png::Encoder::with_info(&mut bytes,info).map_err(|e|fail(&e))?
                } else {png::Encoder::new(&mut bytes,packed.width,packed.height)};
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                if adaptive_png8 {
                    encoder.set_compression(png::Compression::Fast);
                    encoder.set_adaptive_filter(png::AdaptiveFilterType::Adaptive);
                }
                if packed.role.is_color() && matches!(profile,OutputProfile::Legacy|OutputProfile::Srgb) {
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
                let mut encoder = if let Some(icc)=color_finishing::output_icc(profile).filter(|_|profile!=OutputProfile::Srgb) {
                    let mut info=png::Info::with_size(packed.width,packed.height);
                    info.color_type=png::ColorType::Rgba;info.bit_depth=png::BitDepth::Sixteen;
                    info.icc_profile=Some(std::borrow::Cow::Owned(icc));
                    png::Encoder::with_info(&mut bytes,info).map_err(|e|fail(&e))?
                } else {png::Encoder::new(&mut bytes,packed.width,packed.height)};
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Sixteen);
                if packed.role.is_color() && matches!(profile,OutputProfile::Legacy|OutputProfile::Srgb) {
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
                attributes.other.insert(
                    Text::from(crate::provenance::PNG_KEY),
                    exr::meta::attribute::AttributeValue::Text(Text::from(origin.legacy_json()?.as_str())),
                );
                if let Some(xml)=origin.xml()? {
                    attributes.other.insert(Text::from(crate::provenance::EXR_XMP_KEY),
                        exr::meta::attribute::AttributeValue::Text(Text::from(xml.as_str())));
                }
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
            let mut image=exr::prelude::Image::from_layer(layer);
            if packed.role.is_color() {image.attributes.chromaticities=color_finishing::exr_chromaticities(profile);}
            image.write().to_buffered(&mut buffer)
                .map_err(|e| fail(&e))?;
            Ok(buffer.into_inner())
        }
    }
}

pub(crate) fn add_origin<W: std::io::Write>(
    encoder: &mut png::Encoder<'_, W>,
    origin: Option<&crate::provenance::Origin>,
) -> Result<()> {
    if let Some(origin) = origin {
        origin.validate()?;
        encoder
            .add_itxt_chunk(
                crate::provenance::PNG_KEY.into(),
                origin.legacy_json()?,
            )
            .map_err(|e| error("PNG_METADATA", "origin", &e.to_string()))?;
        if let Some(xml)=origin.xml()?{
            encoder.add_itxt_chunk(crate::provenance::PNG_XMP_KEY.into(),xml)
                .map_err(|e| error("PNG_METADATA", "origin XML", &e.to_string()))?;
        }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_color_profile: Option<&'static str>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub sdr_tone_mapping:Option<ToneMapping>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub movie_intermediate_depth:Option<u8>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub hdr_delivery:Option<color_finishing::HdrDelivery>,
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
        overlap_png_writes: false,
        profile: color_finishing::output(doc),
        render_and_encode: |doc: &Document, frame: i64, _cancelled: &AtomicBool| {
            let image = render::at_frame(doc, frame)?;
            image_bytes_profile_tone(
                &image,
                image_format(doc), color_finishing::output(doc),doc.composition().render_engine.tone_mapping,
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
    sequence_gpu_profile(doc,revision,destination,first,last,cancelled,progress,color_finishing::output(doc))
}
/// Movie encoder always receives straight sRGB PNG8 intermediates; selected
/// video transfer remains in the snapshot for provenance, not baked twice.
pub fn sequence_gpu_movie_intermediates(
    doc:&Document,revision:u64,destination:&Path,first:i64,last:i64,cancelled:&AtomicBool,progress:impl FnMut(i64),
)->Result<Report>{
    sequence_gpu_movie_intermediates_for_codec(doc,revision,destination,first,last,cancelled,progress,crate::movie::Codec::H264)
}
/// Explicit high precision ProRes variant uses a native GPU-packed straight
/// sRGB PNG16 sequence. Codec conversion subsequently applies selected SDR
/// transfer and alpha policy once, without any intermediate 8-bit packing.
#[allow(clippy::too_many_arguments)]
pub fn sequence_gpu_movie_intermediates_for_codec(
    doc:&Document,revision:u64,destination:&Path,first:i64,last:i64,cancelled:&AtomicBool,progress:impl FnMut(i64),codec:crate::movie::Codec,
)->Result<Report>{
    let selected=color_finishing::output(doc);selected.validate_movie_codec(codec)?;
    if codec.hdr_profile().is_some()&&!crate::precision::hdr(doc){
        return Err(error("HDR_WORKING_PRECISION_REQUIRED","movie","HDR delivery requires explicit 32-bit HDR working precision"));
    }
    let format=if codec.hdr_profile().is_some(){ImageFormat::Exr32}else if codec.high_bit(){ImageFormat::Png16}else{ImageFormat::Png8};
    let mut snapshot=doc.clone();if image_format(&snapshot)!=format{set_image_format(&mut snapshot,format);}
    let intermediate=if selected.hdr(){OutputProfile::Linear2020}else if selected==OutputProfile::DisplayP3{OutputProfile::DisplayP3}else if selected==OutputProfile::Legacy&&!codec.high_bit(){OutputProfile::Legacy}else{OutputProfile::Srgb};
    let mut report=sequence_gpu_profile(&snapshot,revision,destination,first,last,cancelled,progress,intermediate)?;
    if codec.high_bit(){report.movie_intermediate_depth=Some(16);manifest(destination,&report)?;}
    if let Some(hdr)=selected.hdr_delivery(){report.movie_intermediate_depth=Some(32);report.hdr_delivery=Some(hdr);manifest(destination,&report)?;}
    Ok(report)
}
#[allow(clippy::too_many_arguments)]
fn sequence_gpu_profile(
    doc:&Document,revision:u64,destination:&Path,first:i64,last:i64,cancelled:&AtomicBool,progress:impl FnMut(i64),profile:OutputProfile,
)->Result<Report>{
    // Exact per-export native volume field/march retention. The guard
    // releases all optional entries on success, error and cancellation.
    let _volume_sequence=crate::volume::begin_sequence_cache(doc);
    sequence_with_renderer(SequenceExportRequest {
        doc,
        revision,
        destination,
        first,
        last,
        cancelled,
        progress,
        overlap_png_writes: true,
        profile,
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
            gpu_image_bytes_profile_tone(
                &gpu,
                image_format(doc),profile,doc.composition().render_engine.tone_mapping,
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
    profile: OutputProfile,
    overlap_png_writes: bool,
    render_and_encode: R,
}

/// One writer owns only the previously encoded frame; the renderer stays
/// on the calling thread (GPU context, volume sequence cache, callbacks).
/// The rendezvous channel has no queued jobs. A new frame is not published
/// until the preceding atomic write acknowledges durability, so cancellation
/// and failures always retain a contiguous acknowledged prefix.
fn overlap_sequence_frames<R,W,P>(
    first:i64,last:i64,cancelled:&AtomicBool,mut render:R,mut write:W,mut committed:P,
)->Result<()>
where R:FnMut(i64)->Result<Vec<u8>>,W:FnMut(i64,Vec<u8>)->Result<()>+Send,P:FnMut(){
    std::thread::scope(|scope|{
        let (jobs,work)=std::sync::mpsc::sync_channel::<(i64,Vec<u8>)>(0);
        let (done,acks)=std::sync::mpsc::channel::<Result<()>>();
        let worker=scope.spawn(move||{
            while let Ok((frame,bytes))=work.recv(){
                let result=write(frame,bytes);
                let failed=result.is_err();
                if done.send(result).is_err()||failed{break;}
            }
        });
        let disconnected=||error("IO_ERROR","export writer","durable sequence writer disconnected");
        let mut pending=false;
        let mut acknowledge=||->Result<()>{
            acks.recv().map_err(|_|disconnected())??;
            committed();
            Ok(())
        };
        let result:Result<()>=(||{
            for frame in first..=last{
                if cancelled.load(Ordering::Acquire){break;}
                // Even when render fails/cancels, drain the preceding write
                // and account for its actual durable result FIRST.
                let rendered=render(frame);
                if pending{
                    pending=false;
                    acknowledge()?;
                }
                let bytes=rendered?;
                // Progress callbacks run above on the original caller and
                // may cancel. Discard speculative encoded pixels in that case.
                if cancelled.load(Ordering::Acquire){break;}
                jobs.send((frame,bytes)).map_err(|_|disconnected())?;
                pending=true;
            }
            Ok(())
        })();
        // A cancellation detected before the next render still acknowledges
        // the already submitted write. No worker can outlive final manifest.
        let tail=if pending{acknowledge()}else{Ok(())};
        drop(jobs);
        let joined=worker.join().map_err(|_|disconnected());
        result.and(tail).and(joined)
    })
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
        profile,
        overlap_png_writes,
        mut render_and_encode,
    } = request;
    validate_range(doc, first, last)?;
    profile.validate_image(image_format(doc))?;
    std::fs::create_dir(destination)
        .map_err(|e| error("IO_ERROR", "export directory", &e.to_string()))?;
    let c = doc.composition();
    let mut report = Report {
        format: if image_format(doc) == ImageFormat::Exr32 {
            "aetherflow.exr-sequence.v1"
        } else if matches!(image_format(doc),ImageFormat::Tiff8|ImageFormat::Tiff16) {
            "aetherflow.tiff-sequence.v1"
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
        output_color_profile: (profile!=OutputProfile::Legacy).then(||profile.id()),
        sdr_tone_mapping:(image_format(doc)!=ImageFormat::Exr32&&!c.render_engine.tone_mapping.is_default()).then_some(c.render_engine.tone_mapping),
        movie_intermediate_depth:None,
        hdr_delivery:None,
        error: None,
    };
    let result: Result<()> = (|| {
        manifest(destination, &report)?;
        let mut staged = storage::stage_media(doc, destination, cancelled)?;
        crate::provenance::update_range(&mut staged,first,last);
        let doc = &staged;
        if let Some(xml)=crate::provenance::get(doc).map(|origin|origin.xml()).transpose()?.flatten(){
            storage::atomic_write(&destination.join(crate::provenance::SEQUENCE_XMP),xml.as_bytes(),storage::Fault::None)?;
        }
        storage::atomic_write(
            &destination.join("Source.aetherflow.json"),
            &storage::portable(doc, &destination.join("Source.aetherflow.json")).serialize()?,
            storage::Fault::None,
        )?;
        let format=image_format(doc);
        // The additional encoded CPU frame is bounded to an ordinary PNG
        // extent; large/HDR/other exports retain the serial lifecycle.
        let overlap=overlap_png_writes&&last>first&&matches!(format,ImageFormat::Png8|ImageFormat::Png16)
            &&u64::from(c.width)*u64::from(c.height)*8<=32*1024*1024;
        if overlap{
            overlap_sequence_frames(first,last,cancelled,
                |frame|render_and_encode(doc,frame,cancelled),
                |frame,bytes|storage::atomic_write(
                    &destination.join(format!("frame-{frame:06}.{}",format.extension())),
                    &bytes,storage::Fault::None),
                ||{report.completed_frames+=1;progress(report.completed_frames);}
            )?;
        }else{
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
        output_color_profile: None,
        sdr_tone_mapping:None,
        movie_intermediate_depth:None,
        hdr_delivery:None,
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


#[cfg(test)]
mod inline_preview_codec_tests {
    use super::*;
    use crate::gpu_output::{ByteOrder,OutputFormat,PackedPixels};
    fn repeated_scanline()->PackedPixels{
        // Deterministic high-detail row repeated vertically; adaptive Up
        // filtering encodes it much more compactly than first-pass Sub.
        let (width,height)=(1024u32,128u32);
        let mut seed=7u32;
        let mut row=Vec::with_capacity((width*4)as usize);
        for _ in 0..width*4 {
            seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);
            row.push((seed>>24)as u8);
        }
        // Distinct alpha, including actual transparent samples.
        row[3]=0;row[7]=255;
        PackedPixels{width,height,row_stride:width*4,format:OutputFormat::Rgba8,
            byte_order:ByteOrder::LittleEndian,role:crate::render::ImageRole::Color,
            hdr:false,bytes:row.repeat(height as usize)}
    }
    #[test]
    fn inline_png_retry_preserves_rgba_srgb_and_default_artifact(){
        let packed=repeated_scanline();let cancel=AtomicBool::new(false);
        let fast=image_bytes_packed_profile(&packed,ImageFormat::Png8,OutputProfile::Legacy,None).unwrap();
        let adaptive=image_bytes_packed_profile_codec(&packed,ImageFormat::Png8,OutputProfile::Legacy,None,true).unwrap();
        assert!(adaptive.len()<fast.len());
        let (unchanged,used)=bounded_inline_preview_png8_packed(&packed,fast.len(),&cancel).unwrap();
        assert_eq!(unchanged,fast);assert!(!used);
        let (recovered,used)=bounded_inline_preview_png8_packed(&packed,adaptive.len(),&cancel).unwrap();
        assert_eq!(recovered,adaptive);assert!(used);
        for png in [&fast,&recovered] {
            let mut decoder=png::Decoder::new(png.as_slice()).read_info().unwrap();
            assert_eq!(decoder.info().srgb,Some(png::SrgbRenderingIntent::RelativeColorimetric));
            let mut raw=vec![0;decoder.output_buffer_size()];let info=decoder.next_frame(&mut raw).unwrap();
            assert_eq!((info.width,info.height),(packed.width,packed.height));
            assert_eq!(info.color_type,png::ColorType::Rgba);assert_eq!(info.bit_depth,png::BitDepth::Eight);
            assert_eq!(&raw[..info.buffer_size()],packed.bytes.as_slice());
        }
        // A truly oversized result remains oversized. The ordinary native
        // control path still refuses it; no altered image or cap widening.
        let (still_oversized,_)=bounded_inline_preview_png8_packed(&packed,1,&cancel).unwrap();
        assert!(still_oversized.len()>1);
        cancel.store(true,Ordering::Release);
        assert_eq!(bounded_inline_preview_png8_packed(&packed,1,&cancel).unwrap_err().code,"CANCELLED");
    }
}

#[cfg(test)]
mod durable_sequence_writer_tests {
    use super::*;
    use std::sync::{mpsc,Mutex};

    #[test]
    fn native_writer_overlaps_render_and_acknowledges_actual_atomic_files(){
        let root=std::env::temp_dir().join(format!("af-sequence-writer-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let cancelled=AtomicBool::new(false);
        let (writing,started)=mpsc::channel();
        let (finish,wait)=mpsc::channel();
        let mut progress=Vec::new();
        let writer_root=root.clone();
        overlap_sequence_frames(0,3,&cancelled,
            |frame|{
                if frame==1{
                    started.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
                    assert!(!root.join("0").exists(),"actual next render while previous writer held");
                    finish.send(()).unwrap();
                }
                Ok(vec![frame as u8;32])
            },
            move |frame,bytes|{
                if frame==0{writing.send(()).unwrap();wait.recv_timeout(std::time::Duration::from_secs(2)).unwrap();}
                storage::atomic_write(&writer_root.join(frame.to_string()),&bytes,storage::Fault::None)
            },
            ||{let frame=progress.len();assert_eq!(std::fs::read(root.join(frame.to_string())).unwrap(),vec![frame as u8;32]);progress.push(frame);}
        ).unwrap();
        assert_eq!(progress,vec![0,1,2,3]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn writer_failure_and_render_failure_drain_only_the_durable_prefix(){
        for fail_write in [false,true]{
            let cancelled=AtomicBool::new(false);
            let writes=Mutex::new(Vec::new());
            let mut renders=Vec::new();let mut completed=0;
            let result=overlap_sequence_frames(0,4,&cancelled,
                |frame|{renders.push(frame);if !fail_write&&frame==1{return Err(error("RENDER_FAILED","test","injected"));}Ok(vec![frame as u8])},
                |frame,_|{if fail_write{return Err(error("IO_ERROR","test","injected"));}writes.lock().unwrap().push(frame);Ok(())},
                ||completed+=1);
            assert!(result.is_err());
            assert_eq!(renders,vec![0,1],"one speculative frame maximum");
            assert_eq!(completed,usize::from(!fail_write));
            assert_eq!(writes.into_inner().unwrap(),if fail_write{vec![]}else{vec![0]});
        }
    }

    #[test]
    fn writer_progress_cancel_discards_speculative_frame_and_drains_inflight(){
        let cancelled=AtomicBool::new(false);
        let writes=Mutex::new(Vec::new());let mut renders=Vec::new();let mut completed=0;
        overlap_sequence_frames(0,4,&cancelled,
            |frame|{renders.push(frame);Ok(vec![frame as u8])},
            |frame,_|{writes.lock().unwrap().push(frame);Ok(())},
            ||{completed+=1;cancelled.store(true,Ordering::Release);}
        ).unwrap();
        assert_eq!(renders,vec![0,1]);assert_eq!(completed,1);assert_eq!(writes.into_inner().unwrap(),vec![0]);
        let mut never=0;
        overlap_sequence_frames(0,4,&cancelled,|_|{never+=1;Ok(vec![])},|_,_|panic!("cancelled must not write"),||panic!("cancelled progress")).unwrap();
        assert_eq!(never,0);
    }
}
