//! GPU upload and interpretation of decoded raster samples.
//!
//! Codec parsing remains at the media boundary. This module accepts the
//! decoder's packed channel bytes without building per-pixel CPU color buffers;
//! transfer conversion, alpha handling, premultiplication, and resizing run in
//! one compute pass into a resident RGBA32F frame.

use crate::{
    document::Time,
    error,
    gpu_context::{self, GpuContext},
    gpu_frame::{create_frame_texture, GpuFrame},
    render::ImageRole,
    Result,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};
use std::time::Duration;
use wgpu::util::DeviceExt;

const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_FRAME_BYTES: u64 = 512 * 1024 * 1024;
const VIDEO_TRANSFER_FLAG_SHIFT: u32 = 15;
const VIDEO_PRIMARIES_FLAG_SHIFT: u32 = 18;
// Explicit host-interpreted SDR Rec.709 transfer. Preserve original
// 0–7 tags and all packed ABI fields; one unused high flag is independent.
const EXPLICIT_REC709_TRANSFER_FLAG:u32=1<<31;
pub(crate) const EXPLICIT_REC709_TRANSFER:u8=8;

fn video_color_metadata_flag_bits(transfer: u8, primaries: u8) -> u32 {
    (u32::from(transfer & 7) << VIDEO_TRANSFER_FLAG_SHIFT)
        | (u32::from(primaries) << VIDEO_PRIMARIES_FLAG_SHIFT)
        | if transfer==EXPLICIT_REC709_TRANSFER{EXPLICIT_REC709_TRANSFER_FLAG}else{0}
}

/// Decoder output in its packed channel representation. `bytes` retains the
/// decoder's channel order and sample encoding; no transfer conversion,
/// channel swizzle, or premultiplication repair has been applied.
#[derive(Debug, Clone)]
pub struct DecodedRaster {
    pub source_color: Option<crate::source_color::Transform>,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub sample_bits: u32,
    pub transfer_srgb: bool,
    /// FFprobe interpretation tags retained for packed video color admission.
    pub source_transfer: u8,
    pub source_primaries: u8,
    pub channel_order: ChannelOrder,
    pub alpha_mode: AlphaMode,
    pub bytes: Arc<[u8]>,
}

/// Raw FFmpeg planar/semi-planar YUV output. Bytes are tightly packed with no
/// decoder line padding: Y, followed by planar U and V, or interleaved UV.
/// Conversion and display transforms are performed by the video upload path.
#[derive(Debug, Clone)]
pub struct DecodedVideoPlanes {
    pub width: u32,
    pub height: u32,
    pub y_stride: u32,
    pub chroma_stride: u32,
    pub alpha_stride: u32,
    pub chroma_width: u32,
    pub chroma_height: u32,
    pub sample_bits: u8,
    /// `true` for formats such as P010 whose significant bits occupy the high
    /// bits of each 16-bit little-endian storage word.
    pub msb_aligned: bool,
    pub big_endian: bool,
    pub subsample_x: u8,
    pub subsample_y: u8,
    pub interleaved_chroma: bool,
    pub planar_rgb: bool,
    /// Selects the legacy FFmpeg scale-to-RGB chroma interpretation. The
    /// original physical `chroma_location` remains available independently.
    pub legacy_fallback_chroma_upsampling: bool,
    /// Selects the legacy FFmpeg encoded-channel kernel independently of its
    /// chroma reconstruction, so source profiles can be validated separately.
    pub legacy_fallback_color_conversion: bool,
    /// Matches AVAssetImageGenerator's vertical reconstruction for left-sited
    /// 4:2:0 while preserving the source's physical chroma-location metadata.
    pub avfoundation_left_vertical_chroma_compat: bool,
    pub uv_reversed: bool,
    pub full_range: bool,
    pub has_alpha: bool,
    /// Matrix coefficients: 601, 709, or 2020 non-constant-luminance.
    pub matrix: u8,
    /// 0 unknown/center, 1 left, 2 top-left, 3 top, 4 bottom-left, 5 bottom.
    pub chroma_location: u8,
    /// Transfer code: 0 unknown; 1–3 preserve the existing interpretation;
    /// 4–5 PQ/HLG and BT.2020 linear are admitted only for explicit 32-bit HDR
    /// color output; 6 BT.709 linear remains the legacy identity path; 7 is refused.
    pub source_transfer: u8,
    /// RGB primaries: 0 unknown, 1 BT.709, 2 BT.2020, 3 Display P3 D65, 7 other tagged.
    pub source_primaries: u8,
    pub bytes: Arc<[u8]>,
}

/// Encoded RGB8 frame produced by the raw YUV420P converter before the
/// second, ImageCrate-compatible thumbnail pass.
pub(crate) struct EncodedRgb8VideoFrame(GpuFrame);

impl EncodedRgb8VideoFrame {
    #[cfg(test)]
    pub(crate) fn from_test_encoded_frame(frame: GpuFrame) -> Result<Self> {
        Self::from_raw_yuv420p_conversion(frame)
    }

    pub(crate) fn from_raw_yuv420p_conversion(frame: GpuFrame) -> Result<Self> {
        if frame.role() != ImageRole::Color || frame.depth() != 8 || frame.hdr() {
            return Err(error(
                "UNSUPPORTED_MEDIA_FORMAT",
                "gpu-media.thumbnail",
                "expected encoded SDR RGB8 output from YUV420P conversion",
            ));
        }
        Ok(Self(frame))
    }

    pub(crate) fn into_frame(self) -> GpuFrame {
        self.0
    }
}

impl DecodedVideoPlanes {
    pub fn validate(&self) -> Result<()> {
        let bytes_per_sample = u64::from(self.sample_bits.div_ceil(8));
        let y_bytes = u64::from(self.y_stride).checked_mul(u64::from(self.height));
        let chroma_sample_bytes = bytes_per_sample * if self.interleaved_chroma { 2 } else { 1 };
        let chroma_bytes = u64::from(self.chroma_stride).checked_mul(u64::from(self.chroma_height));
        let expected = y_bytes
            .and_then(|y| {
                chroma_bytes.and_then(|c| {
                    let uv = if self.interleaved_chroma {
                        c
                    } else {
                        c.checked_mul(2)?
                    };
                    y.checked_add(uv)?.checked_add(if self.has_alpha {
                        u64::from(self.alpha_stride) * u64::from(self.height)
                    } else {
                        0
                    })
                })
            })
            .ok_or_else(|| {
                error(
                    "LIMIT_EXCEEDED",
                    "gpu-media.video",
                    "plane byte count overflow",
                )
            })?;
        if self.width == 0
            || self.height == 0
            || self.width > 8192
            || self.height > 8192
            || !matches!(self.sample_bits, 8 | 9 | 10 | 12 | 14 | 16)
            || !matches!(
                (self.subsample_x, self.subsample_y),
                (1, 1) | (2, 1) | (2, 2) | (4, 1) | (4, 4)
            )
            || self.chroma_width != self.width.div_ceil(u32::from(self.subsample_x))
            || self.chroma_height != self.height.div_ceil(u32::from(self.subsample_y))
            || u64::from(self.y_stride) < u64::from(self.width) * bytes_per_sample
            || u64::from(self.chroma_stride) < u64::from(self.chroma_width) * chroma_sample_bytes
            || (self.has_alpha
                && u64::from(self.alpha_stride) < u64::from(self.width) * bytes_per_sample)
            || !matches!(self.matrix, 0..=2)
            || self.chroma_location > 5
            || self.source_transfer > EXPLICIT_REC709_TRANSFER
            || !matches!(self.source_primaries, 0..=3 | 7)
            || (self.planar_rgb
                && (self.subsample_x != 1 || self.subsample_y != 1 || self.interleaved_chroma))
            || expected != self.bytes.len() as u64
            || expected > MAX_SOURCE_BYTES
        {
            return Err(error(
                "UNSUPPORTED_MEDIA_FORMAT",
                "gpu-media.video",
                "raw video plane layout is invalid or exceeds its byte budget",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ChannelOrder {
    Native,
    Bgra,
    Bgr,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum AlphaMode {
    Straight,
    Premultiplied,
    Opaque,
}

impl DecodedRaster {
    /// Preserve a decoder image's channel count and raw sample storage.
    pub fn from_dynamic_image(image: &image::DynamicImage, transfer_srgb: bool) -> Result<Self> {
        let width = image.width();
        let height = image.height();
        let color = image.color();
        let channels = u32::from(color.channel_count());
        let bits_per_channel = u32::from(color.bits_per_pixel()) / channels.max(1);
        let expected = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(u64::from(channels)))
            .and_then(|samples| samples.checked_mul(u64::from(bits_per_channel / 8)));
        let Some(expected) = expected else {
            return Err(error("LIMIT_EXCEEDED", "gpu-media", "source size overflow"));
        };
        let bytes = image.as_bytes();
        if width == 0
            || height == 0
            || !matches!(channels, 1..=4)
            || !matches!(bits_per_channel, 8 | 16 | 32)
            || expected != bytes.len() as u64
            || expected > MAX_SOURCE_BYTES
        {
            return Err(error(
                "UNSUPPORTED_MEDIA_FORMAT",
                "gpu-media",
                "decoded channel layout is not supported by the GPU upload path",
            ));
        }
        Ok(Self {
            width,
            height,
            channels,
            sample_bits: bits_per_channel,
            transfer_srgb,
            source_color: None,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: ChannelOrder::Native,
            alpha_mode: if matches!(channels, 2 | 4) {
                AlphaMode::Straight
            } else {
                AlphaMode::Opaque
            },
            bytes: Arc::from(bytes),
        })
    }

    /// Wrap decoder-owned packed bytes with their actual storage and alpha semantics.
    #[expect(
        clippy::too_many_arguments,
        reason = "Each argument records a distinct packed decoder layout property."
    )]
    pub fn from_packed(
        width: u32,
        height: u32,
        channels: u32,
        sample_bits: u32,
        transfer_srgb: bool,
        channel_order: ChannelOrder,
        alpha_mode: AlphaMode,
        bytes: Vec<u8>,
    ) -> Result<Self> {
        let expected = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(u64::from(channels)))
            .and_then(|samples| samples.checked_mul(u64::from(sample_bits / 8)));
        let Some(expected) = expected else {
            return Err(error("LIMIT_EXCEEDED", "gpu-media", "source size overflow"));
        };
        if width == 0
            || height == 0
            || !matches!(channels, 1..=4)
            || !matches!(sample_bits, 8 | 16 | 32)
            || expected != bytes.len() as u64
            || expected > MAX_SOURCE_BYTES
            || (channel_order == ChannelOrder::Bgra && channels != 4)
            || (channel_order == ChannelOrder::Bgr && channels != 3)
            || (alpha_mode == AlphaMode::Premultiplied && !matches!(channels, 2 | 4))
        {
            return Err(error(
                "UNSUPPORTED_MEDIA_FORMAT",
                "gpu-media",
                "packed channel, alpha, or byte layout is invalid",
            ));
        }
        Ok(Self {
            width,
            height,
            channels,
            sample_bits,
            transfer_srgb,
            source_color: None,
            source_transfer: 0,
            source_primaries: 0,
            channel_order,
            alpha_mode,
            bytes: Arc::from(bytes),
        })
    }
}

const CONVERT_WGSL: &str = concat!(include_str!("source_color.wgsl"), r#"
struct Params {
    source: vec4<u32>, // width, height, channels, bits per channel
    output: vec4<u32>, // width, height, transfer_srgb, reserved
    profile: ProfileParams,
}
@group(0) @binding(0) var<storage, read> source_bytes: array<u32>;
@group(0) @binding(1) var target_image: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read_write> validation: atomic<u32>;

fn raw_component(sample_index: u32) -> f32 {
    let bit_index = sample_index * params.source.w;
    let word = source_bytes[bit_index / 32u];
    if (params.source.w == 8u) {
        let shift = (bit_index % 32u) * 1u;
        return f32((word >> shift) & 255u) / 255.0;
    }
    if (params.source.w == 16u) {
        let shift = (bit_index % 32u);
        return f32((word >> shift) & 65535u) / 65535.0;
    }
    let value = bitcast<f32>(word);
    let exponent = bitcast<u32>(value) & 0x7f800000u;
    if (exponent == 0x7f800000u) {
        atomicOr(&validation, 1u);
        return 0.0;
    }
    return value;
}

fn raw_integer_component(sample_index: u32) -> u32 {
    let bit_index = sample_index * params.source.w;
    let word = source_bytes[bit_index / 32u];
    if (params.source.w == 8u) {
        return (word >> (bit_index % 32u)) & 255u;
    }
    return (word >> (bit_index % 32u)) & 65535u;
}

fn srgb_to_linear(value: f32) -> f32 {
    if (value <= 0.04045) { return value / 12.92; }
    return pow((value + 0.055) / 1.055, 2.4);
}
fn pq_eotf_working(encoded: f32) -> f32 {
    let m1 = 2610.0 / 16384.0;
    let m2 = 2523.0 / 32.0;
    let c1 = 3424.0 / 4096.0;
    let c2 = 2413.0 / 128.0;
    let c3 = 2392.0 / 128.0;
    let p = pow(clamp(encoded, 0.0, 1.0), 1.0 / m2);
    let numerator = max(p - c1, 0.0);
    let denominator = max(c2 - c3 * p, 1.0e-7);
    return pow(numerator / denominator, 1.0 / m1) * (10000.0 / 203.0);
}
fn hlg_scene_linear(encoded: f32) -> f32 {
    let signal = clamp(encoded, 0.0, 1.0);
    let a = 0.17883277;
    let b = 1.0 - 4.0 * a;
    let c = 0.5 - a * log(4.0 * a);
    if (signal <= 0.5) { return signal * signal / 3.0; }
    return (exp((signal - c) / a) + b) / 12.0;
}
fn bt2020_to_linear709(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        1.660491002108 * rgb.x - 0.587641138789 * rgb.y - 0.072849863320 * rgb.z,
       -0.124550474522 * rgb.x + 1.132899897126 * rgb.y - 0.008349422604 * rgb.z,
       -0.018150763355 * rgb.x - 0.100578898008 * rgb.y + 1.118729661363 * rgb.z
    );
}
fn hlg_eotf_working(encoded: vec3<f32>) -> vec3<f32> {
    let scene = vec3<f32>(hlg_scene_linear(encoded.x), hlg_scene_linear(encoded.y), hlg_scene_linear(encoded.z));
    let luminance = max(dot(scene, vec3<f32>(0.2627, 0.6780, 0.0593)), 0.0);
    let display_scale = (1000.0 / 203.0) * pow(luminance, 0.2);
    return bt2020_to_linear709(scene * display_scale);
}
fn rec709_to_linear_explicit(value:f32)->f32{let x=clamp(value,0.0,1.0);if x<0.081{return x/4.5;}return pow((x+0.099)/1.099,1.0/0.45);}
fn video_color_to_working(encoded: vec3<f32>, transfer: u32, primaries: u32) -> vec3<f32> {
    if transfer==8u{return vec3<f32>(rec709_to_linear_explicit(encoded.x),rec709_to_linear_explicit(encoded.y),rec709_to_linear_explicit(encoded.z));}
    if transfer == 3u && primaries == 3u {
        // Tagged Display P3 SDR. Decode the shared sRGB transfer in the
        // source primaries, then transform into signed scene-linear 709.
        let signal=clamp(encoded,vec3<f32>(0.0),vec3<f32>(1.0));
        let rgb=vec3<f32>(srgb_to_linear(signal.x),srgb_to_linear(signal.y),srgb_to_linear(signal.z));
        return vec3<f32>(
             1.224940176*rgb.x - 0.224940176*rgb.y,
            -0.042056955*rgb.x + 1.042056955*rgb.y,
            -0.019637554*rgb.x - 0.078636046*rgb.y + 1.098273600*rgb.z);
    }

    if (transfer == 4u) {
        let linear2020 = vec3<f32>(pq_eotf_working(encoded.x), pq_eotf_working(encoded.y), pq_eotf_working(encoded.z));
        return bt2020_to_linear709(linear2020);
    }
    if (transfer == 5u) { return hlg_eotf_working(encoded); }
    if (transfer == 6u) {
        if (primaries == 2u) { return bt2020_to_linear709(encoded); }
        return encoded;
    }
    return vec3<f32>(srgb_to_linear(encoded.x), srgb_to_linear(encoded.y), srgb_to_linear(encoded.z));
}

fn raw_source_pixel(x: i32, y: i32) -> vec4<f32> {
    let sx = u32(clamp(x, 0, i32(params.source.x) - 1));
    let sy = u32(clamp(y, 0, i32(params.source.y) - 1));
    let base = (sy * params.source.x + sx) * params.source.z;
    var red = raw_component(base);
    var green = red;
    var blue = red;
    var alpha = 1.0;
    if (params.source.z >= 3u) {
        if ((params.output.w & 1u) != 0u) {
            blue = raw_component(base);
            green = raw_component(base + 1u);
            red = raw_component(base + 2u);
        } else {
            green = raw_component(base + 1u);
            blue = raw_component(base + 2u);
        }
    }
    if (params.source.z == 2u) { alpha = raw_component(base + 1u); }
    if (params.source.z == 4u) { alpha = raw_component(base + 3u); }
    if ((params.output.w & 4u) != 0u) { alpha = 1.0; }
    return vec4<f32>(red, green, blue, alpha);
}

fn raw_integer_source_pixel(x: i32, y: i32) -> vec4<u32> {
    let sx = u32(clamp(x, 0, i32(params.source.x) - 1));
    let sy = u32(clamp(y, 0, i32(params.source.y) - 1));
    let base = (sy * params.source.x + sx) * params.source.z;
    let maximum = select(255u, 65535u, params.source.w == 16u);
    var red = raw_integer_component(base);
    var green = red;
    var blue = red;
    var alpha = maximum;
    if (params.source.z >= 3u) {
        if ((params.output.w & 1u) != 0u) {
            blue = raw_integer_component(base);
            green = raw_integer_component(base + 1u);
            red = raw_integer_component(base + 2u);
        } else {
            green = raw_integer_component(base + 1u);
            blue = raw_integer_component(base + 2u);
        }
    }
    if (params.source.z == 2u) { alpha = raw_integer_component(base + 1u); }
    if (params.source.z == 4u) { alpha = raw_integer_component(base + 3u); }
    if ((params.output.w & 4u) != 0u) { alpha = maximum; }
    return vec4<u32>(red, green, blue, alpha);
}

fn convert_pixel(raw: vec4<f32>) -> vec4<f32> {
    var red = raw.x;
    var green = raw.y;
    var blue = raw.z;
    var alpha = raw.w;
    if ((params.output.w & 4u) != 0u) { alpha = 1.0; }
    alpha = clamp(alpha, 0.0, 1.0);
    if ((params.output.w & 2u) != 0u) {
        if (alpha > 0.0) {
            red /= alpha;
            green /= alpha;
            blue /= alpha;
        } else {
            red = 0.0;
            green = 0.0;
            blue = 0.0;
        }
    }
    if ((params.output.w & 64u) != 0u) {
        let encoded = floor(clamp(vec3<f32>(red, green, blue), vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0 + vec3<f32>(0.5)) / 255.0;
        return vec4<f32>(encoded, 1.0);
    }
    // Analysis frames preserve straight encoded RGB and source alpha. They
    // must not inherit color rendering's transfer conversion or premultiply.
    if ((params.output.w & 128u) != 0u) {
        return vec4<f32>(red, green, blue, alpha);
    }
    if ((params.output.w & 16384u) != 0u) {
        let working = profile_to_working(vec3<f32>(red, green, blue), params.profile);
        if !profile_finite(working) { atomicOr(&validation, 1u); return vec4<f32>(0.0); }
        return vec4<f32>(working * alpha, alpha);
    }
    let transfer = select((params.output.w >> 8u) & 7u,8u,(params.output.w & 2147483648u)!=0u);
    let primaries = (params.output.w >> 11u) & 7u;
    if (transfer == 8u || transfer == 4u || transfer == 5u || (transfer == 6u && primaries == 2u) || (transfer == 3u && primaries == 3u)) {
        let working = video_color_to_working(vec3<f32>(red, green, blue), transfer, primaries);
        return vec4<f32>(working * alpha, alpha);
    }
    if (params.output.z != 0u) {
        red = srgb_to_linear(red);
        green = srgb_to_linear(green);
        blue = srgb_to_linear(blue);
    }
    return vec4<f32>(red * alpha, green * alpha, blue * alpha, alpha);
}

fn source_pixel(x: i32, y: i32) -> vec4<f32> {
    let rotation = (params.output.w >> 4u) & 3u;
    var sx = x;
    var sy = y;
    if rotation == 1u {
        sx = y;
        sy = i32(params.source.y) - 1 - x;
    } else if rotation == 2u {
        sx = i32(params.source.x) - 1 - x;
        sy = i32(params.source.y) - 1 - y;
    } else if rotation == 3u {
        sx = i32(params.source.x) - 1 - y;
        sy = x;
    }
    return convert_pixel(raw_source_pixel(sx, sy));
}

fn finish_thumbnail_sample(value: vec4<f32>, nearest: bool) -> vec4<f32> {
    if params.source.w == 32u { return value; }
    let maximum = select(255.0, 65535.0, params.source.w == 16u);
    if nearest {
        return floor(value + vec4<f32>(0.5)) / maximum;
    }
    return floor(value) / maximum;
}

fn thumbnail_raw_pixel(x: u32, y: u32) -> vec4<f32> {
    let sw = params.source.x;
    let sh = params.source.y;
    let dw = params.output.x;
    let dh = params.output.y;
    let maximum = select(select(255.0, 65535.0, params.source.w == 16u), 1.0, params.source.w == 32u);
    let xr = f32(sw) / f32(dw);
    let yr = f32(sh) / f32(dh);
    let leftf = f32(x) * xr;
    let rightf = leftf + xr;
    let bottomf = f32(y) * yr;
    let topf = bottomf + yr;
    let left = min(u32(ceil(leftf)), sw - 1u);
    let right = min(max(u32(ceil(rightf)), left), sw);
    let bottom = min(u32(ceil(bottomf)), sh - 1u);
    let top = min(max(u32(ceil(topf)), bottom), sh);
    if params.source.w != 32u {
        let maximum_u = select(255u, 65535u, params.source.w == 16u);
        if bottom != top && left != right {
            var integer_sum = vec4<u32>(0u);
            for (var sy = bottom; sy < top; sy = sy + 1u) {
                for (var sx = left; sx < right; sx = sx + 1u) {
                    integer_sum += raw_integer_source_pixel(i32(sx), i32(sy));
                }
            }
            let n = (right - left) * (top - bottom);
            let average = (integer_sum + vec4<u32>(n / 2u)) / vec4<u32>(n);
            return vec4<f32>(average) / f32(maximum_u);
        }
        if bottom != top {
            let fraction = (fract(leftf) + fract(rightf)) * 0.5;
            var a = vec4<u32>(0u);
            var b = vec4<u32>(0u);
            for (var sy = bottom; sy < top; sy = sy + 1u) {
                a += raw_integer_source_pixel(i32(right - 1u), i32(sy));
                b += raw_integer_source_pixel(i32(right), i32(sy));
            }
            let rows = f32(top - bottom);
            let value = vec4<f32>(a) * ((1.0 - fraction) / rows) +
                vec4<f32>(b) * (fraction / rows);
            return floor(value) / f32(maximum_u);
        }
        if left != right {
            let fraction = (fract(topf) + fract(bottomf)) * 0.5;
            var a = vec4<u32>(0u);
            var b = vec4<u32>(0u);
            for (var sx = left; sx < right; sx = sx + 1u) {
                a += raw_integer_source_pixel(i32(sx), i32(top - 1u));
                b += raw_integer_source_pixel(i32(sx), i32(top));
            }
            let columns = f32(right - left);
            let value = vec4<f32>(a) * ((1.0 - fraction) / columns) +
                vec4<f32>(b) * (fraction / columns);
            return floor(value) / f32(maximum_u);
        }
        let hfrac = (fract(leftf) + fract(rightf)) * 0.5;
        let vfrac = (fract(topf) + fract(bottomf)) * 0.5;
        let x0 = i32(right) - 1;
        let y0 = i32(top) - 1;
        let bl = vec4<f32>(raw_integer_source_pixel(x0, y0));
        let tl = vec4<f32>(raw_integer_source_pixel(x0, y0 + 1));
        let br = vec4<f32>(raw_integer_source_pixel(x0 + 1, y0));
        let tr = vec4<f32>(raw_integer_source_pixel(x0 + 1, y0 + 1));
        let fact_tr = vfrac * hfrac;
        let fact_tl = vfrac * (1.0 - hfrac);
        let fact_br = (1.0 - vfrac) * hfrac;
        let fact_bl = (1.0 - vfrac) * (1.0 - hfrac);
        let value = fact_br * br + fact_tr * tr + fact_bl * bl + fact_tl * tl;
        return floor(value) / f32(maximum_u);
    }
    var sum = vec4<f32>(0.0);
    if bottom != top && left != right {
        for (var sy = bottom; sy < top; sy = sy + 1u) {
            for (var sx = left; sx < right; sx = sx + 1u) {
                sum += raw_source_pixel(i32(sx), i32(sy)) * maximum;
            }
        }
        let count = f32((right - left) * (top - bottom));
        // image 0.25 applies the integer-style n/2 bias to every sample type
        // in `thumbnail_sample_block`, including f32. Preserve that legacy
        // behavior before alpha clamping and transfer conversion.
        return (sum + vec4<f32>(count * 0.5)) / count;
    }
    if bottom != top {
        let fraction = (fract(leftf) + fract(rightf)) * 0.5;
        var a = vec4<f32>(0.0);
        var b = vec4<f32>(0.0);
        for (var sy = bottom; sy < top; sy = sy + 1u) {
            a += raw_source_pixel(i32(right - 1u), i32(sy)) * maximum;
            b += raw_source_pixel(i32(right), i32(sy)) * maximum;
        }
        let rows = f32(top - bottom);
        let value = a * ((1.0 - fraction) / rows) + b * (fraction / rows);
        return finish_thumbnail_sample(value, false);
    }
    if left != right {
        let fraction = (fract(topf) + fract(bottomf)) * 0.5;
        var a = vec4<f32>(0.0);
        var b = vec4<f32>(0.0);
        for (var sx = left; sx < right; sx = sx + 1u) {
            a += raw_source_pixel(i32(sx), i32(top - 1u)) * maximum;
            b += raw_source_pixel(i32(sx), i32(top)) * maximum;
        }
        let columns = f32(right - left);
        let value = a * ((1.0 - fraction) / columns) + b * (fraction / columns);
        return finish_thumbnail_sample(value, false);
    }
    let hfrac = (fract(leftf) + fract(rightf)) * 0.5;
    let vfrac = (fract(topf) + fract(bottomf)) * 0.5;
    let bl = raw_source_pixel(i32(right - 1u), i32(top - 1u)) * maximum;
    let tl = raw_source_pixel(i32(right - 1u), i32(top)) * maximum;
    let br = raw_source_pixel(i32(right), i32(top - 1u)) * maximum;
    let tr = raw_source_pixel(i32(right), i32(top)) * maximum;
    let value = mix(mix(bl, br, hfrac), mix(tl, tr, hfrac), vfrac);
    return finish_thumbnail_sample(value, false);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.output.x || gid.y >= params.output.y) { return; }
    if (params.output.w & 8u) != 0u &&
        (params.source.x != params.output.x || params.source.y != params.output.y) {
        textureStore(
            target_image,
            vec2<i32>(gid.xy),
            convert_pixel(thumbnail_raw_pixel(gid.x, gid.y)),
        );
        return;
    }
    var oriented_size = vec2<f32>(params.source.xy);
    let rotation = (params.output.w >> 4u) & 3u;
    if rotation == 1u || rotation == 3u {
        oriented_size = oriented_size.yx;
    }
    let source_xy = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) *
        oriented_size / vec2<f32>(params.output.xy) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(source_xy));
    let fraction = fract(source_xy);
    let a = source_pixel(origin.x, origin.y);
    let b = source_pixel(origin.x + 1, origin.y);
    let c = source_pixel(origin.x, origin.y + 1);
    let d = source_pixel(origin.x + 1, origin.y + 1);
    let top = mix(a, b, fraction.x);
    let bottom = mix(c, d, fraction.x);
    textureStore(target_image, vec2<i32>(gid.xy), mix(top, bottom, fraction.y));
}
"#);

const VIDEO_PLANES_WGSL: &str = r#"
struct Params {
    source: vec4<u32>,  // width, height, Y stride bytes, chroma stride bytes
    chroma: vec4<u32>,  // chroma width, chroma height, alpha stride bytes, bit depth
    plane_layout: vec4<u32>,  // subsample x/y, flags, rotation degrees
    plane_output: vec4<u32>,  // output width/height, chroma location, matrix id
    geometry: vec4<u32>, // filter word offset in x; otherwise pixel-aspect bits
    color_lut: vec4<u32>, // scalar C LUT byte base; y selects C (1), NEON (2), or general (0)
}
@group(0) @binding(0) var<storage, read> source_bytes: array<u32>;
@group(0) @binding(1) var target_image: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn byte_at(offset: u32) -> u32 {
    let word = source_bytes[offset / 4u];
    return (word >> ((offset % 4u) * 8u)) & 255u;
}
fn sample_at(offset: u32) -> f32 {
    var value = byte_at(offset);
    let bytes_per_sample = select(1u, 2u, params.chroma.w > 8u);
    if bytes_per_sample == 2u {
        value |= byte_at(offset + 1u) << 8u;
    }
    if (params.plane_layout.z & 4u) != 0u && bytes_per_sample == 2u {
        value >>= 16u - params.chroma.w;
    }
    let maximum = f32((1u << params.chroma.w) - 1u);
    return f32(value) / maximum;
}
fn raw_sample_at(offset: u32) -> f32 {
    var value = byte_at(offset);
    if params.chroma.w > 8u {
        if (params.plane_layout.z & 128u) != 0u {
            value = (value << 8u) | byte_at(offset + 1u);
        } else {
            value |= byte_at(offset + 1u) << 8u;
        }
    }
    if (params.plane_layout.z & 4u) != 0u && params.chroma.w > 8u { value >>= 16u - params.chroma.w; }
    return f32(value);
}
fn clamped(v: f32, n: u32) -> u32 { return u32(clamp(round(v), 0.0, f32(n - 1u))); }
fn sample_y(x: f32, y: f32) -> f32 {
    let sx = clamped(x, params.source.x);
    let sy = clamped(y, params.source.y);
    return raw_sample_at(sy * params.source.z + sx * select(1u, 2u, params.chroma.w > 8u));
}
fn sample_planar_rgb(x: f32, y: f32, component: u32) -> f32 {
    let sx = clamped(x, params.source.x);
    let sy = clamped(y, params.source.y);
    // FFmpeg gbrp/gbrap stores G, B, R (then optional A) with no leading Y
    // plane. The RGB components may use a padded first-plane stride distinct
    // from the shared stride of the second and third planes.
    let bytes_per_sample = select(1u, 2u, params.chroma.w > 8u);
    let g_plane_bytes = params.source.z * params.source.y;
    let following_plane_bytes = params.source.w * params.chroma.y;
    var plane_base = 0u;
    var stride = params.source.z;
    if component == 0u {
        plane_base = g_plane_bytes + following_plane_bytes;
        stride = params.source.w;
    }
    if component == 2u {
        plane_base = g_plane_bytes;
        stride = params.source.w;
    }
    let offset = plane_base + sy * stride + sx * bytes_per_sample;
    return raw_sample_at(offset) / f32((1u << params.chroma.w) - 1u);
}
fn sample_chroma_component(x: i32, y: i32, component: u32) -> f32 {
    let cx = u32(clamp(x, 0, i32(params.chroma.x) - 1));
    let cy = u32(clamp(y, 0, i32(params.chroma.y) - 1));
    let bps = select(1u, 2u, params.chroma.w > 8u);
    let y_bytes = params.source.z * params.source.y;
    let interleaved = (params.plane_layout.z & 1u) != 0u;
    let uv_bytes = params.source.w * params.chroma.y;
    var offset = y_bytes + cy * params.source.w + cx * bps * select(1u, 2u, interleaved);
    if interleaved {
        let uv_component = select(component, 1u - component, (params.plane_layout.z & 2u) != 0u);
        offset += uv_component * bps;
    } else if component == 1u {
        offset += uv_bytes;
    }
    return raw_sample_at(offset);
}
fn bilinear_chroma_at_location(x: f32, y: f32, component: u32) -> f32 {
    let sx = f32(params.plane_layout.x);
    let sy = f32(params.plane_layout.y);
    let loc = params.plane_output.z;
    var ox = (sx - 1.0) * 0.5;
    var oy = (sy - 1.0) * 0.5;
    if loc == 1u || loc == 2u || loc == 4u { ox = 0.0; }
    if loc == 2u || loc == 3u { oy = 0.0; }
    if loc == 1u && (params.plane_layout.z & 16384u) != 0u {
        oy = 0.0;
    }
    if loc == 4u || loc == 5u { oy = sy - 1.0; }
    let cx = (x - ox) / sx;
    let cy = (y - oy) / sy;
    let base_x = i32(floor(cx));
    let base_y = i32(floor(cy));
    let fraction = fract(vec2<f32>(cx, cy));
    let a = sample_chroma_component(base_x, base_y, component);
    let b = sample_chroma_component(base_x + 1, base_y, component);
    let c = sample_chroma_component(base_x, base_y + 1, component);
    let d = sample_chroma_component(base_x + 1, base_y + 1, component);
    return mix(mix(a, b, fraction.x), mix(c, d, fraction.x), fraction.y);
}
fn swscale_filter_word(offset: u32) -> i32 {
    return bitcast<i32>(source_bytes[offset]);
}
fn swscale_vertical_chroma_q12(x: u32, y: u32, component: u32) -> i32 {
    let base = params.geometry.x + y * 9u;
    let source_y = swscale_filter_word(base);
    let source_x = i32(x / 2u);
    var total = 0;
    for (var tap = 0; tap < 8; tap++) {
        let code = i32(sample_chroma_component(source_x, source_y + i32(tap), component));
        total += code * swscale_filter_word(base + 1u + u32(tap));
    }
    return total;
}
fn swscale_vertical_chroma(x: u32, y: u32, component: u32) -> f32 {
    return f32(swscale_vertical_chroma_q12(x, y, component)) / 4096.0;
}
fn swscale_rgb48_q14_component(u: i32, v: i32, coeff_u: i32, coeff_v: i32, y: i32) -> i32 {
    let u_hi = u >> 10;
    let v_hi = v >> 10;
    let u_lo = u - (u_hi << 10);
    let v_lo = v - (v_hi << 10);
    let high_product = u_hi * coeff_u + v_hi * coeff_v;
    let low_product = u_lo * coeff_u + v_lo * coeff_v;
    let high_quotient = high_product >> 4;
    let high_remainder = high_product - (high_quotient << 4);
    return high_quotient + ((high_remainder * 1024 + low_product + y) >> 14);
}
fn swscale_rgb48_limited_bt709(y_code: i32, u_q12: i32, v_q12: i32, bit_depth: u32) -> vec3<f32> {
    // Keep the legacy RGB48 fixed-point stage in a common 10-bit code domain.
    // The source-depth scaling preserves 9/12/14/16-bit planes without the
    // quantization caused by first shifting their samples down to 10 bits.
    let depth_shift = bit_depth - 5u;
    let chroma_center = i32(1u << (bit_depth - 1u)) * 4096;
    let u = (u_q12 - chroma_center) >> depth_shift;
    let v = (v_q12 - chroma_center) >> depth_shift;
    let y_scale = i32(1u << (17u - bit_depth));
    let y = (y_code * y_scale - 8192) * 9539 + 8192 - (1 << 29);
    let red = clamp(swscale_rgb48_q14_component(0, v, 0, 14686, y) + 32768, 0, 65535);
    let green = clamp(swscale_rgb48_q14_component(u, v, -1747, -4366, y) + 32768, 0, 65535);
    let blue = clamp(swscale_rgb48_q14_component(u, 0, 17305, 0, y) + 32768, 0, 65535);
    return vec3<f32>(f32(red), f32(green), f32(blue)) / 65535.0;
}
fn sample_chroma(x: f32, y: f32, component: u32) -> f32 {
    if (params.plane_layout.z & 512u) == 0u {
        return bilinear_chroma_at_location(x, y, component);
    }
    if (params.plane_layout.z & 1024u) != 0u {
        return swscale_vertical_chroma(u32(round(x)), u32(round(y)), component);
    }
    let sx = f32(params.plane_layout.x);
    let sy = f32(params.plane_layout.y);
    // The old FFmpeg scale-to-RGB path selects the center-position chroma
    // sample for each luma sample at equal image size. Its `lanczos` flag does
    // not imply Lanczos chroma upsampling. Keep physical siting above intact.
    let cx = (x - (sx - 1.0) * 0.5) / sx;
    let cy = (y - (sy - 1.0) * 0.5) / sy;
    return sample_chroma_component(i32(floor(cx + 0.5)), i32(floor(cy + 0.5)), component);
}
fn source_to_linear(v: f32) -> f32 {
    if ((params.plane_layout.z >> 15u) & 7u) == 6u { return v; }
    return srgb_to_linear(v);
}
fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 { return v / 12.92; }
    return pow((v + 0.055) / 1.055, 2.4);
}
fn pq_eotf_working(encoded: f32) -> f32 {
    let m1 = 2610.0 / 16384.0;
    let m2 = 2523.0 / 32.0;
    let c1 = 3424.0 / 4096.0;
    let c2 = 2413.0 / 128.0;
    let c3 = 2392.0 / 128.0;
    let p = pow(clamp(encoded, 0.0, 1.0), 1.0 / m2);
    let numerator = max(p - c1, 0.0);
    let denominator = max(c2 - c3 * p, 1.0e-7);
    return pow(numerator / denominator, 1.0 / m1) * (10000.0 / 203.0);
}
fn hlg_scene_linear(encoded: f32) -> f32 {
    let signal = clamp(encoded, 0.0, 1.0);
    let a = 0.17883277;
    let b = 1.0 - 4.0 * a;
    let c = 0.5 - a * log(4.0 * a);
    if signal <= 0.5 { return signal * signal / 3.0; }
    return (exp((signal - c) / a) + b) / 12.0;
}
fn bt2020_to_linear709(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        1.660491002108 * rgb.x - 0.587641138789 * rgb.y - 0.072849863320 * rgb.z,
       -0.124550474522 * rgb.x + 1.132899897126 * rgb.y - 0.008349422604 * rgb.z,
       -0.018150763355 * rgb.x - 0.100578898008 * rgb.y + 1.118729661363 * rgb.z
    );
}
fn hlg_eotf_working(encoded: vec3<f32>) -> vec3<f32> {
    let scene = vec3<f32>(hlg_scene_linear(encoded.x), hlg_scene_linear(encoded.y), hlg_scene_linear(encoded.z));
    let luminance = max(dot(scene, vec3<f32>(0.2627, 0.6780, 0.0593)), 0.0);
    let display_scale = (1000.0 / 203.0) * pow(luminance, 0.2);
    return bt2020_to_linear709(scene * display_scale);
}
fn rec709_to_linear_explicit(value:f32)->f32{let x=clamp(value,0.0,1.0);if x<0.081{return x/4.5;}return pow((x+0.099)/1.099,1.0/0.45);}
fn video_color_to_working(encoded: vec3<f32>, transfer: u32, primaries: u32) -> vec3<f32> {
    if transfer==8u{return vec3<f32>(rec709_to_linear_explicit(encoded.x),rec709_to_linear_explicit(encoded.y),rec709_to_linear_explicit(encoded.z));}
    if transfer == 3u && primaries == 3u {
        // Tagged Display P3 SDR. Decode the shared sRGB transfer in the
        // source primaries, then transform into signed scene-linear 709.
        let signal=clamp(encoded,vec3<f32>(0.0),vec3<f32>(1.0));
        let rgb=vec3<f32>(srgb_to_linear(signal.x),srgb_to_linear(signal.y),srgb_to_linear(signal.z));
        return vec3<f32>(
             1.224940176*rgb.x - 0.224940176*rgb.y,
            -0.042056955*rgb.x + 1.042056955*rgb.y,
            -0.019637554*rgb.x - 0.078636046*rgb.y + 1.098273600*rgb.z);
    }

    if transfer == 4u {
        let linear2020 = vec3<f32>(pq_eotf_working(encoded.x), pq_eotf_working(encoded.y), pq_eotf_working(encoded.z));
        return bt2020_to_linear709(linear2020);
    }
    if transfer == 5u { return hlg_eotf_working(encoded); }
    if transfer == 6u {
        if primaries == 2u { return bt2020_to_linear709(encoded); }
        return encoded;
    }
    return vec3<f32>(srgb_to_linear(encoded.x), srgb_to_linear(encoded.y), srgb_to_linear(encoded.z));
}
fn video_transfer() -> u32 { return select((params.plane_layout.z >> 15u) & 7u,8u,(params.plane_layout.z & 2147483648u)!=0u); }
fn video_primaries() -> u32 { return (params.plane_layout.z >> 18u) & 7u; }
fn uses_extended_video_color() -> bool {
    let transfer = video_transfer();
    return transfer == 8u || transfer == 4u || transfer == 5u || (transfer == 6u && video_primaries() == 2u) || (transfer == 3u && video_primaries() == 3u);
}
fn ffmpeg_8_1_aarch64_709_limited_rgb(y_code: i32, u_code: i32, v_code: i32) -> vec3<f32> {
    // FFmpeg 8.1's AArch64 swscale NEON path uses signed saturating
    // doubling-multiply-high for each Q13 term, then SQRSHRUN #1. Keep its
    // term ordering and intermediate rounding for the admitted 8-bit 4:2:0
    // legacy fallback profile. Coefficients come from yuv2rgb.c's BT.709
    // table after roundToInt16; y offset is yuv2rgb_y_offset >> 6.
    let y_term = ((y_code * 8 - 128) * 9539) >> 15;
    let u_term = (u_code - 128) * 8;
    let v_term = (v_code - 128) * 8;
    let red_term = (v_term * 14686) >> 15;
    let green_u_term = (u_term * -1747) >> 15;
    let green_v_term = (v_term * -4366) >> 15;
    let blue_term = (u_term * 17305) >> 15;
    let red = clamp((y_term + red_term + 1) >> 1, 0, 255);
    let green = clamp((y_term + green_u_term + green_v_term + 1) >> 1, 0, 255);
    let blue = clamp((y_term + blue_term + 1) >> 1, 0, 255);
    return vec3<f32>(f32(red), f32(green), f32(blue)) / 255.0;
}
fn c_table_byte(index: i32) -> u32 {
    let byte_index = u32(i32(params.color_lut.x) + index);
    let packed = source_bytes[byte_index / 4u];
    return (packed >> ((byte_index & 3u) * 8u)) & 255u;
}
fn ffmpeg_c_709_limited_rgb(y_code: i32, u_code: i32, v_code: i32) -> vec3<f32> {
    let coeff_base = params.color_lut.x / 4u + 512u;
    let crv = bitcast<i32>(source_bytes[coeff_base]);
    let cbu = bitcast<i32>(source_bytes[coeff_base + 1u]);
    let cgu = bitcast<i32>(source_bytes[coeff_base + 2u]);
    let cgv = bitcast<i32>(source_bytes[coeff_base + 3u]);
    // The table and coefficients already include limited-range luma/chroma
    // offsets, so inputs are the raw 8-bit Y, U, and V codes.
    let luma = y_code;
    let u = u_code;
    let v = v_code;
    let ri = 838i - (crv >> 9) + ((v * crv) >> 16) + luma;
    let bi = 838i - (cbu >> 9) + ((u * cbu) >> 16) + luma;
    let gi = 838i - (cgu >> 9) + ((u * cgu) >> 16)
        - (cgv >> 9) + ((v * cgv) >> 16) + luma;
    return vec3<f32>(f32(c_table_byte(ri)), f32(c_table_byte(gi)), f32(c_table_byte(bi))) / 255.0;
}
fn read_alpha(x: f32, y: f32) -> f32 {
    if (params.plane_layout.z & 16u) == 0u { return 1.0; }
    let sx = clamped(x, params.source.x);
    let sy = clamped(y, params.source.y);
    let y_bytes = params.source.z * params.source.y;
    let uv_bytes = params.source.w * params.chroma.y * select(2u, 1u, (params.plane_layout.z & 1u) != 0u);
    let offset = y_bytes + uv_bytes + sy * params.chroma.z + sx * select(1u, 2u, params.chroma.w > 8u);
    return raw_sample_at(offset) / f32((1u << params.chroma.w) - 1u);
}
fn convert_yuv(x: f32, y: f32) -> vec4<f32> {
    let max_code = f32((1u << params.chroma.w) - 1u);
    if (params.plane_layout.z & 256u) != 0u {
        let rgb_samples = vec3<f32>(sample_planar_rgb(x, y, 0u), sample_planar_rgb(x, y, 1u), sample_planar_rgb(x, y, 2u));
        let quantized = floor(clamp(rgb_samples, vec3<f32>(0.0), vec3<f32>(1.0)) * max_code + vec3<f32>(0.5)) / max_code;
        let alpha_quantized = floor(clamp(read_alpha(x, y), 0.0, 1.0) * max_code + 0.5) / max_code;
        if (params.plane_layout.z & 64u) != 0u { return vec4<f32>(quantized, alpha_quantized); }
        if (params.plane_layout.z & 32u) != 0u {
            let numeric = floor(clamp(rgb_samples, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0 + vec3<f32>(0.5)) / 255.0;
            return vec4<f32>(numeric, 1.0);
        }
        if uses_extended_video_color() {
            let transfer = video_transfer();
            let linear = video_color_to_working(rgb_samples, transfer, video_primaries());
            let alpha = clamp(read_alpha(x, y), 0.0, 1.0);
            return vec4<f32>(linear * alpha, alpha);
        }
        let rgb = vec3<f32>(source_to_linear(quantized.x), source_to_linear(quantized.y), source_to_linear(quantized.z));
        return vec4<f32>(rgb * alpha_quantized, alpha_quantized);
    }
    let trace_mode = (params.plane_layout.z >> 11u) & 3u;
    if trace_mode == 1u || trace_mode == 3u {
        let trace_y = sample_y(x, y);
        let trace_u = sample_chroma(x, y, 0u);
        let trace_v = sample_chroma(x, y, 1u);
        if trace_mode == 1u { return vec4<f32>(trace_u / max_code, trace_v / max_code, trace_y / max_code, 1.0); }
        // Test trace runs before the selected color-conversion branch.
        return vec4<f32>(x, y, trace_y, trace_u);
    }
    let is_legacy_c_709_420 = (((params.plane_layout.z >> 15u) & 7u) <= 3u
        || (params.plane_layout.z & (32u | 64u)) != 0u)
        && params.color_lut.y == 1u
        && (params.plane_layout.z & 8192u) != 0u
        && (params.plane_layout.z & 8u) == 0u
        && params.chroma.w == 8u
        && params.plane_layout.x == 2u
        && params.plane_layout.y == 2u
        && params.plane_layout.w == 0u
        && params.plane_output.x == params.source.x
        && params.plane_output.y == params.source.y
        && params.plane_output.w == 1u;
    if is_legacy_c_709_420 {
        let sx = u32(round(x));
        let sy = u32(round(y));
        let chroma_x = i32(sx / 2u);
        let chroma_y = i32(sy / 2u);
        let rgb_encoded = ffmpeg_c_709_limited_rgb(
            i32(round(sample_y(x, y))),
            i32(round(sample_chroma_component(chroma_x, chroma_y, 0u))),
            i32(round(sample_chroma_component(chroma_x, chroma_y, 1u))),
        );
        if (params.plane_layout.z & 64u) != 0u { return vec4<f32>(rgb_encoded, 1.0); }
        if (params.plane_layout.z & 32u) != 0u { return vec4<f32>(rgb_encoded, 1.0); }
        if trace_mode == 2u { return vec4<f32>(rgb_encoded, 1.0); }
        let rgb = vec3<f32>(source_to_linear(rgb_encoded.x), source_to_linear(rgb_encoded.y), source_to_linear(rgb_encoded.z));
        return vec4<f32>(rgb, 1.0);
    }
    let is_legacy_neon_709_420 = (((params.plane_layout.z >> 15u) & 7u) <= 3u
        || (params.plane_layout.z & (32u | 64u)) != 0u)
        && params.color_lut.y == 2u
        && (params.plane_layout.z & 8192u) != 0u
        && (params.plane_layout.z & 8u) == 0u
        && params.chroma.w == 8u
        && params.plane_layout.x == 2u
        && params.plane_layout.y == 2u
        && params.plane_layout.w == 0u
        && params.plane_output.x == params.source.x
        && params.plane_output.y == params.source.y
        && params.plane_output.w == 1u;
    if is_legacy_neon_709_420 {
        let rgb_encoded = ffmpeg_8_1_aarch64_709_limited_rgb(
            i32(sample_y(x, y)),
            i32(sample_chroma(x, y, 0u)),
            i32(sample_chroma(x, y, 1u)),
        );
        let alpha = floor(clamp(read_alpha(x, y), 0.0, 1.0) * 255.0 + 0.5) / 255.0;
        if (params.plane_layout.z & 64u) != 0u {
            return vec4<f32>(rgb_encoded, alpha);
        }
        if (params.plane_layout.z & 32u) != 0u {
            let numeric = floor(rgb_encoded * 255.0 + vec3<f32>(0.5)) / 255.0;
            return vec4<f32>(numeric, 1.0);
        }
        if trace_mode == 2u { return vec4<f32>(rgb_encoded, 1.0); }
        let rgb = vec3<f32>(source_to_linear(rgb_encoded.x), source_to_linear(rgb_encoded.y), source_to_linear(rgb_encoded.z));
        return vec4<f32>(rgb * alpha, alpha);
    }
    let depth_scale = f32(1u << (params.chroma.w - 8u));
    let yy = sample_y(x, y);
    let uu = sample_chroma(x, y, 0u);
    let vv = sample_chroma(x, y, 1u);
    let is_legacy_rgb48_high_depth = (((params.plane_layout.z >> 15u) & 7u) <= 3u
        || (params.plane_layout.z & (32u | 64u)) != 0u)
        && (params.plane_layout.z & 1024u) != 0u
        && (params.plane_layout.z & 8u) == 0u
        && params.chroma.w > 8u
        && params.chroma.w <= 16u
        && params.plane_output.w == 1u;
    if is_legacy_rgb48_high_depth {
        let rgb_encoded = swscale_rgb48_limited_bt709(
            i32(yy),
            swscale_vertical_chroma_q12(u32(round(x)), u32(round(y)), 0u),
            swscale_vertical_chroma_q12(u32(round(x)), u32(round(y)), 1u),
            params.chroma.w,
        );
        if ((params.plane_layout.z >> 11u) & 3u) == 2u {
            return vec4<f32>(rgb_encoded, 1.0);
        }
        let alpha = floor(clamp(read_alpha(x, y), 0.0, 1.0) * 65535.0 + 0.5) / 65535.0;
        if (params.plane_layout.z & 64u) != 0u {
            return vec4<f32>(rgb_encoded, alpha);
        }
        if (params.plane_layout.z & 32u) != 0u {
            return vec4<f32>(rgb_encoded, 1.0);
        }
        let rgb = vec3<f32>(source_to_linear(rgb_encoded.x), source_to_linear(rgb_encoded.y), source_to_linear(rgb_encoded.z));
        return vec4<f32>(rgb * alpha, alpha);
    }
    var luma: f32;
    var cb: f32;
    var cr: f32;
    if (params.plane_layout.z & 8u) != 0u {
        luma = yy / max_code;
        cb = (uu - f32(1u << (params.chroma.w - 1u))) / max_code;
        cr = (vv - f32(1u << (params.chroma.w - 1u))) / max_code;
    } else {
        luma = (yy - 16.0 * depth_scale) / (219.0 * depth_scale);
        cb = (uu - 128.0 * depth_scale) / (224.0 * depth_scale);
        cr = (vv - 128.0 * depth_scale) / (224.0 * depth_scale);
    }
    var kr = 0.299;
    var kb = 0.114;
    if params.plane_output.w == 1u { kr = 0.2126; kb = 0.0722; }
    if params.plane_output.w == 2u { kr = 0.2627; kb = 0.0593; }
    let kg = 1.0 - kr - kb;
    let red = luma + 2.0 * (1.0 - kr) * cr;
    let blue = luma + 2.0 * (1.0 - kb) * cb;
    let green = luma - 2.0 * kb * (1.0 - kb) / kg * cb - 2.0 * kr * (1.0 - kr) / kg * cr;
    let out_max = select(255.0, 65535.0, params.chroma.w > 8u);
    let encoded_float = vec3<f32>(red, green, blue);
    let encoded = floor(clamp(encoded_float, vec3<f32>(0.0), vec3<f32>(1.0)) * out_max + vec3<f32>(0.5)) / out_max;
    if ((params.plane_layout.z >> 11u) & 3u) == 2u {
        return vec4<f32>(encoded, 1.0);
    }
    if (params.plane_layout.z & 64u) != 0u {
        let alpha = floor(clamp(read_alpha(x, y), 0.0, 1.0) * out_max + 0.5) / out_max;
        return vec4<f32>(encoded, alpha);
    }
    if (params.plane_layout.z & 32u) != 0u {
        let numeric = floor(clamp(encoded_float, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0 + vec3<f32>(0.5)) / 255.0;
        return vec4<f32>(numeric, 1.0);
    }
    if uses_extended_video_color() {
        let linear = video_color_to_working(encoded_float, video_transfer(), video_primaries());
        let alpha = clamp(read_alpha(x, y), 0.0, 1.0);
        return vec4<f32>(linear * alpha, alpha);
    }
    let alpha = floor(clamp(read_alpha(x, y), 0.0, 1.0) * out_max + 0.5) / out_max;
    let rgb = vec3<f32>(source_to_linear(encoded.x), source_to_linear(encoded.y), source_to_linear(encoded.z));
    return vec4<f32>(rgb * alpha, alpha);
}
fn raw_coord(out_x: f32, out_y: f32) -> vec2<f32> {
    let rotation = params.plane_layout.w;
    var oriented_w = f32(params.source.x);
    var oriented_h = f32(params.source.y);
    if rotation == 90u || rotation == 270u { oriented_w = f32(params.source.y); oriented_h = f32(params.source.x); }
    let ox = (out_x + 0.5) * oriented_w / f32(params.plane_output.x) - 0.5;
    let oy = (out_y + 0.5) * oriented_h / f32(params.plane_output.y) - 0.5;
    if rotation == 90u { return vec2<f32>(oy, f32(params.source.y - 1u) - ox); }
    if rotation == 180u { return vec2<f32>(f32(params.source.x - 1u) - ox, f32(params.source.y - 1u) - oy); }
    if rotation == 270u { return vec2<f32>(f32(params.source.x - 1u) - oy, ox); }
    return vec2<f32>(ox, oy);
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.plane_output.x || gid.y >= params.plane_output.y { return; }
    let coord = raw_coord(f32(gid.x), f32(gid.y));
    textureStore(target_image, vec2<i32>(gid.xy), convert_yuv(coord.x, coord.y));
}
"#;

struct Runtime {
    context: Arc<GpuContext>,
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
}

struct VideoPlanesRuntime {
    device_id: usize,
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

static RUNTIME: OnceLock<Mutex<Option<Runtime>>> = OnceLock::new();
static VIDEO_PLANES_RUNTIME: OnceLock<Mutex<Option<VideoPlanesRuntime>>> = OnceLock::new();
type FrameCacheEntry = (String, Arc<GpuFrame>, u64);
static FRAME_CACHE: OnceLock<Mutex<Vec<FrameCacheEntry>>> = OnceLock::new();
static FRAME_CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
#[derive(Clone)]
struct FrameCachePublishBarrier {
    entered: std::sync::mpsc::SyncSender<()>,
    resume: Arc<std::sync::Barrier>,
}

#[cfg(test)]
static FRAME_CACHE_PUBLISH_BARRIER_TEST: OnceLock<Mutex<Option<FrameCachePublishBarrier>>> =
    OnceLock::new();

#[cfg(test)]
fn pause_before_frame_cache_publish_for_test() {
    let barrier = FRAME_CACHE_PUBLISH_BARRIER_TEST
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .clone();
    if let Some(barrier) = barrier {
        let _ = barrier.entered.send(());
        barrier.resume.wait();
    }
}

fn frame_cache_generation_is_current(captured: u64) -> bool {
    FRAME_CACHE_GENERATION.load(Ordering::SeqCst) == captured
}

/// Drop cached device-resident media frames when the media cache is purged.
pub fn purge() {
    FRAME_CACHE_GENERATION.fetch_add(1, Ordering::SeqCst);
    if let Some(cache) = FRAME_CACHE.get() {
        if let Ok(mut cache) = cache.lock() {
            cache.clear();
        }
    }
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_MEDIA_ERROR", "gpu-media", &message.to_string())
}

fn runtime(context: Arc<GpuContext>) -> Result<std::sync::MutexGuard<'static, Option<Runtime>>> {
    let mut guard = RUNTIME.get_or_init(Default::default).lock().map_err(fail)?;
    if guard
        .as_ref()
        .is_some_and(|runtime| !Arc::ptr_eq(&runtime.context, &context))
    {
        return Err(fail(
            "shared GPU context changed after media pipeline creation",
        ));
    }
    if guard.is_none() {
        let _pipeline_guard = context.pipeline_lock.lock().map_err(fail)?;
        let device = &context.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Decoded media upload ABI"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(176),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Decoded media upload pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Decoded media interpretation and resize"),
            source: wgpu::ShaderSource::Wgsl(CONVERT_WGSL.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Decoded media interpretation and resize"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(validation_error) = pollster::block_on(scope.pop()) {
            return Err(fail(validation_error));
        }
        drop(_pipeline_guard);
        *guard = Some(Runtime {
            context,
            pipeline,
            bind_group_layout,
        });
    }
    Ok(guard)
}

fn video_planes_runtime(
    context: Arc<GpuContext>,
) -> Result<std::sync::MutexGuard<'static, Option<VideoPlanesRuntime>>> {
    let cache = VIDEO_PLANES_RUNTIME.get_or_init(Default::default);
    let mut guard = cache.lock().map_err(fail)?;
    let device_id = Arc::as_ptr(&context.device) as usize;
    if guard
        .as_ref()
        .is_some_and(|entry| entry.device_id == device_id)
    {
        return Ok(guard);
    }
    let _pipeline_guard = context.pipeline_lock.lock().map_err(|_| {
        error(
            "GPU_UNAVAILABLE",
            "gpu-media.video",
            "pipeline lock poisoned",
        )
    })?;
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-media.video", &message))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let bind_group_layout =
        context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Raw video plane conversion ABI"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba32Float,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(96),
                        },
                        count: None,
                    },
                ],
            });
    let layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Raw video plane conversion layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Raw video plane GPU conversion"),
            source: wgpu::ShaderSource::Wgsl(VIDEO_PLANES_WGSL.into()),
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Raw video plane GPU conversion"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation_error) = pollster::block_on(scope.pop()) {
        return Err(fail(validation_error));
    }
    drop(_pipeline_guard);
    *guard = Some(VideoPlanesRuntime {
        device_id,
        bind_group_layout,
        pipeline,
    });
    Ok(guard)
}

/// Convert decoded straight samples into a premultiplied linear GPU frame.
/// Resizing uses bounded bilinear sampling on the GPU.
pub fn upload_decoded(
    decoded: &DecodedRaster,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
) -> Result<GpuFrame> {
    upload_decoded_with_thumbnail_policy(
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        false,
    )
}

fn lanczos3_coefficient(distance: f64) -> f64 {
    let distance = distance.abs();
    if distance >= 3.0 {
        return 0.0;
    }
    if distance < 1.0e-12 {
        return 1.0;
    }
    let pi_distance = std::f64::consts::PI * distance;
    (pi_distance.sin() / pi_distance) * ((pi_distance / 3.0).sin() / (pi_distance / 3.0))
}

fn swscale_lanczos3_vertical_coefficients(output_height: u32) -> Vec<i32> {
    let mut table = Vec::with_capacity(output_height as usize * 9);
    let precision = 1_i64 << 12;
    let fone = 1_i64 << 54;
    for output_y in 0..output_height {
        // FFmpeg's left-sited 4:2:0 -> full-height RGB filter maps luma rows
        // to chroma rows at (y - 0.5) / 2 when source and output heights match.
        let center = (f64::from(output_y) - 0.5) / 2.0;
        // initFilter starts a seven-tap Lanczos kernel at
        // trunc(center - (7 - 2) / 2); C integer division truncates toward 0.
        let first = (center - 2.5).trunc() as i32;
        let raw = (0..8)
            .map(|tap| {
                let distance = (first + tap) as f64 - center;
                (lanczos3_coefficient(distance) * fone as f64).trunc() as i64
            })
            .collect::<Vec<_>>();
        let sum_raw = raw.iter().sum::<i64>();
        let sum = (sum_raw + precision / 2) / precision;
        let sum = sum.max(1);
        let mut error = 0_i64;
        table.push(first);
        for coefficient in raw {
            let value = coefficient + error;
            let rounded = if value >= 0 {
                (value + sum / 2) / sum
            } else {
                (value - sum / 2) / sum
            };
            error = value - rounded * sum;
            table.push(rounded as i32);
        }
    }
    table
}

fn video_plane_geometry_words(pixel_aspect: f64, filter_word_offset: Option<u32>) -> [u32; 4] {
    if let Some(offset) = filter_word_offset {
        [offset, 0, 0, 0]
    } else {
        [(pixel_aspect as f32).to_bits(), 0, 0, 0]
    }
}

fn validate_packed_color_tags(raster: &DecodedRaster) -> Result<()> {
    if raster.source_transfer > EXPLICIT_REC709_TRANSFER || !matches!(raster.source_primaries, 0 | 1 | 2 | 3 | 7) {
        return Err(error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "gpu-media.video",
            "packed video color metadata tag is outside the supported code set",
        ));
    }
    Ok(())
}

fn reject_unsupported_packed_color_transfer(
    raster: &DecodedRaster,
    numeric_data: bool,
    analysis_data: bool,
) -> Result<()> {
    validate_packed_color_tags(raster)?;
    if numeric_data || analysis_data {
        return Ok(());
    }
    if raster.source_primaries==3{
        return if raster.source_transfer==3&&raster.transfer_srgb{Ok(())}
        else{Err(error("GPU_UNSUPPORTED","gpu-media.video","tagged Display P3 packed RGB requires explicit sRGB transfer"))};
    }
    match raster.source_transfer {
        0..=3 => Ok(()),
        EXPLICIT_REC709_TRANSFER if raster.source_primaries==1&&raster.transfer_srgb=>Ok(()),
        4 | 5 if raster.source_primaries == 2 => Ok(()),
        4 | 5 => Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "PQ/HLG packed color requires explicit BT.2020 primaries",
        )),
        6 if raster.source_primaries == 1 && !raster.transfer_srgb => Ok(()),
        6 if raster.source_primaries == 2 && !raster.transfer_srgb => Ok(()),
        6 if raster.transfer_srgb => Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "linear packed color metadata conflicts with the sRGB transfer flag",
        )),
        6 => Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "linear packed color uploads require explicit BT.709 primaries",
        )),
        7 => Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "unrecognized tagged color transfer is unsupported for color rendering",
        )),
        _ => Err(error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "gpu-media.video",
            "packed video color metadata is invalid",
        )),
    }
}

fn reject_hdr_legacy_thumbnail(
    transfer: u8,
    primaries: u8,
    legacy_thumbnail: bool,
    numeric_data: bool,
    analysis_data: bool,
) -> Result<()> {
    if !legacy_thumbnail || numeric_data || analysis_data {
        return Ok(());
    }
    if matches!(transfer, 4 | 5) || (transfer == 6 && primaries == 2) || primaries == 3 {
        return Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "legacy thumbnail sampling is unsupported for extended BT.2020 or Display P3 color",
        ));
    }
    Ok(())
}

fn require_hdr_working_mode(
    transfer: u8,
    primaries: u8,
    depth: u8,
    hdr: bool,
    numeric_data: bool,
    analysis_data: bool,
) -> Result<()> {
    if numeric_data || analysis_data {
        return Ok(());
    }
    let needs_extended_mode = matches!(transfer, 4 | 5) || (transfer == 6 && primaries == 2) || primaries == 3;
    if needs_extended_mode && (depth != 32 || !hdr) {
        return Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "BT.2020 HDR/linear or Display P3 color requires explicit 32-bit HDR working precision",
        ));
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "The GPU conversion needs each independently validated frame, output, and profile field."
)]
fn upload_video_planes(
    decoded: &DecodedVideoPlanes,
    target_width: u32,
    target_height: u32,
    pixel_aspect: f64,
    rotation_degrees: u16,
    time: Time,
    depth: u8,
    hdr: bool,
    numeric_data: bool,
    analysis_data: bool,
    probe_mode: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    upload_video_planes_with_wait(
        VideoUploadRequest {
            decoded,
            target_width,
            target_height,
            pixel_aspect,
            rotation_degrees,
            time,
            depth,
            hdr,
            numeric_data,
            analysis_data,
            probe_mode,
        },
        cancelled,
        VideoSubmitWait::Existing,
    )
}

struct VideoUploadRequest<'a> {
    decoded: &'a DecodedVideoPlanes,
    target_width: u32,
    target_height: u32,
    pixel_aspect: f64,
    rotation_degrees: u16,
    time: Time,
    depth: u8,
    hdr: bool,
    numeric_data: bool,
    analysis_data: bool,
    probe_mode: u32,
}

#[derive(Clone, Copy)]
enum VideoSubmitWait {
    Existing,
    Responsive,
}

fn upload_video_planes_with_wait(
    request: VideoUploadRequest<'_>,
    cancelled: &dyn Fn() -> bool,
    wait_policy: VideoSubmitWait,
) -> Result<GpuFrame> {
    let VideoUploadRequest {
        decoded,
        target_width,
        target_height,
        pixel_aspect,
        rotation_degrees,
        time,
        depth,
        hdr,
        numeric_data,
        analysis_data,
        probe_mode,
    } = request;
    decoded.validate()?;
    reject_unsupported_color_transfer(decoded, numeric_data, analysis_data)?;
    require_hdr_working_mode(
        decoded.source_transfer,
        decoded.source_primaries,
        depth,
        hdr,
        numeric_data,
        analysis_data,
    )?;
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "video conversion cancelled",
        ));
    }
    if !pixel_aspect.is_finite()
        || pixel_aspect <= 0.0
        || !matches!(rotation_degrees, 0 | 90 | 180 | 270)
    {
        return Err(error(
            "INVALID_VALUE",
            "gpu-media.video",
            "video transform metadata is invalid",
        ));
    }
    let context = gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-media.video", &message))?;
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-media.video", &message))?;
    let limits = context.device.limits();
    let output_bytes = u64::from(target_width)
        .checked_mul(u64::from(target_height))
        .and_then(|pixels| pixels.checked_mul(16))
        .filter(|bytes| *bytes <= MAX_FRAME_BYTES)
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-media.video",
                "video output exceeds frame byte limit",
            )
        })?;
    if target_width == 0
        || target_height == 0
        || target_width > limits.max_texture_dimension_2d
        || target_height > limits.max_texture_dimension_2d
        || target_width.div_ceil(8) > limits.max_compute_workgroups_per_dimension
        || target_height.div_ceil(8) > limits.max_compute_workgroups_per_dimension
        || output_bytes > limits.max_buffer_size
        || decoded.bytes.len() as u64 > limits.max_storage_buffer_binding_size
        || decoded.bytes.len() as u64 > limits.max_buffer_size
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-media.video",
            "video frame exceeds GPU resource limits",
        ));
    }
    let runtime = video_planes_runtime(context.clone())?;
    let runtime = runtime
        .as_ref()
        .ok_or_else(|| fail("video plane GPU pipeline unavailable"))?;
    let unscaled_legacy_709_420 = (decoded.source_transfer <= 3 || numeric_data || analysis_data)
        && decoded.legacy_fallback_color_conversion
        && decoded.sample_bits == 8
        && !decoded.interleaved_chroma
        && !decoded.uv_reversed
        && !decoded.full_range
        && !decoded.has_alpha
        && !decoded.planar_rgb
        && decoded.matrix == 1
        && decoded.subsample_x == 2
        && decoded.subsample_y == 2
        && decoded.legacy_fallback_chroma_upsampling
        && rotation_degrees == 0
        && target_width == decoded.width
        && target_height == decoded.height;
    let legacy_color_backend = if unscaled_legacy_709_420 {
        if !cfg!(target_arch = "aarch64") || !decoded.height.is_multiple_of(2) {
            return Err(error(
                "GPU_UNSUPPORTED",
                "gpu-media.video",
                "this FFmpeg 8.1.2 legacy YUV420P color path requires a verified AArch64 backend",
            ));
        }
        if decoded.width.is_multiple_of(16) {
            2u32
        } else {
            1u32
        }
    } else {
        0u32
    };
    let use_legacy_c_709_420 = legacy_color_backend == 1;
    let use_swscale_lanczos_vertical = decoded.legacy_fallback_chroma_upsampling
        && decoded.sample_bits > 8
        && decoded.sample_bits <= 16
        && !decoded.has_alpha
        && !decoded.full_range
        && decoded.matrix == 1
        && decoded.chroma_location == 1
        && decoded.subsample_x == 2
        && decoded.subsample_y == 2
        && rotation_degrees == 0
        && target_width == decoded.width
        && target_height == decoded.height;
    let padded = decoded.bytes.len().checked_add(3).ok_or_else(|| {
        error(
            "LIMIT_EXCEEDED",
            "gpu-media.video",
            "video plane alignment overflow",
        )
    })? & !3;
    let c_lut_extra = if use_legacy_c_709_420 {
        512usize * 4 + 4 * 4
    } else {
        0
    };
    let vertical_filter_extra = if use_swscale_lanczos_vertical {
        usize::try_from(target_height)
            .ok()
            .and_then(|height| height.checked_mul(9 * std::mem::size_of::<i32>()))
            .ok_or_else(|| {
                error(
                    "LIMIT_EXCEEDED",
                    "gpu-media.video",
                    "filter table size overflow",
                )
            })?
    } else {
        0
    };
    let source_data_capacity = padded
        .checked_add(c_lut_extra)
        .and_then(|bytes| bytes.checked_add(vertical_filter_extra))
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-media.video",
                "video upload size overflow",
            )
        })?;
    if source_data_capacity as u64 > limits.max_storage_buffer_binding_size
        || source_data_capacity as u64 > limits.max_buffer_size
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-media.video",
            "video planes and conversion tables exceed GPU buffer limits",
        ));
    }
    // Existing callers retain their historical auxiliary reservation. The
    // responsive shot path additionally accounts for the uploaded source
    // buffer and output texture before either is allocated; its lease remains
    // tied to the queue submission.
    let reservation_bytes = match wait_policy {
        VideoSubmitWait::Existing => {
            if use_legacy_c_709_420 {
                512 * 4 + 4 * 4 + 16
            } else {
                16
            }
        }
        VideoSubmitWait::Responsive => (source_data_capacity as u64)
            .checked_add(output_bytes)
            .and_then(|bytes| bytes.checked_add(144))
            .ok_or_else(|| {
                error(
                    "LIMIT_EXCEEDED",
                    "gpu-media.video",
                    "shot upload reservation size overflow",
                )
            })?,
    };
    let mut _added_abi_reservation = context.reserve_transient(
        reservation_bytes,
        "raw video conversion ABI and optional C LUT",
    )?;
    let mut source_data = Vec::with_capacity(source_data_capacity);
    source_data.extend_from_slice(&decoded.bytes);
    source_data.resize(padded, 0);
    let c_lut_word_offset = (source_data.len() / 4) as u32;
    if use_legacy_c_709_420 {
        let (table_words, coefficients) =
            crate::gpu_video_color_lut::ffmpeg_812_rgb24_709_limited_table();
        for word in table_words {
            source_data.extend_from_slice(&word.to_le_bytes());
        }
        for coefficient in coefficients {
            source_data.extend_from_slice(&(coefficient as u32).to_le_bytes());
        }
    }
    let filter_word_offset = (source_data.len() / 4) as u32;
    if use_swscale_lanczos_vertical {
        for coefficient in swscale_lanczos3_vertical_coefficients(target_height) {
            source_data.extend_from_slice(&coefficient.to_le_bytes());
        }
    }
    debug_assert_eq!(source_data.len(), source_data_capacity);
    let source_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Raw decoder video planes"),
            contents: &source_data,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let target = create_frame_texture(
        &context,
        target_width,
        target_height,
        "GPU converted video frame",
    );
    let flags = (decoded.interleaved_chroma as u32)
        | ((decoded.uv_reversed as u32) << 1)
        | ((decoded.msb_aligned as u32) << 2)
        | ((decoded.full_range as u32) << 3)
        | ((decoded.has_alpha as u32) << 4)
        | ((numeric_data as u32) << 5)
        | ((analysis_data as u32) << 6)
        | ((decoded.big_endian as u32) << 7)
        | ((decoded.planar_rgb as u32) << 8)
        | ((decoded.legacy_fallback_chroma_upsampling as u32) << 9)
        | ((use_swscale_lanczos_vertical as u32) << 10)
        | ((probe_mode & 3) << 11);
    let flags = flags
        | ((decoded.legacy_fallback_color_conversion as u32) << 13)
        | ((decoded.avfoundation_left_vertical_chroma_compat as u32) << 14)
        | video_color_metadata_flag_bits(decoded.source_transfer, decoded.source_primaries);
    let mut words = vec![
        decoded.width,
        decoded.height,
        decoded.y_stride,
        decoded.chroma_stride,
        decoded.chroma_width,
        decoded.chroma_height,
        decoded.alpha_stride,
        u32::from(decoded.sample_bits),
        u32::from(decoded.subsample_x),
        u32::from(decoded.subsample_y),
        flags,
        u32::from(rotation_degrees),
        target_width,
        target_height,
        u32::from(decoded.chroma_location),
        u32::from(decoded.matrix),
    ];
    words.extend(video_plane_geometry_words(
        pixel_aspect,
        use_swscale_lanczos_vertical.then_some(filter_word_offset),
    ));
    words.extend([
        if use_legacy_c_709_420 {
            c_lut_word_offset * 4
        } else {
            0
        },
        legacy_color_backend,
        0,
        0,
    ]);
    let uniform = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Raw video plane metadata"),
            contents: &words
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Raw video plane bindings"),
            layout: &runtime.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: source_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&target_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Convert raw video planes on GPU"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("YUV matrix, orientation, SAR, and video raster conversion"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
    }
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "video conversion cancelled before submission",
        ));
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-media.video", &message))?;
    let submission = context.queue.submit([encoder.finish()]);
    note_video_plane_submission_for_test();
    if matches!(wait_policy, VideoSubmitWait::Responsive) {
        note_shot_upload_submission_for_test();
    }
    _added_abi_reservation.track_submission(&submission);
    match wait_policy {
        VideoSubmitWait::Existing => {
            context
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(Duration::from_secs(60)),
                })
                .map_err(|message| {
                    error(
                        "GPU_READBACK_ERROR",
                        "gpu-media.video",
                        &format!("video conversion submission failed: {message}"),
                    )
                })?;
        }
        VideoSubmitWait::Responsive => wait_video_submission(&context, cancelled)?,
    }
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-media.video", &message))?;
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "video conversion cancelled after submission",
        ));
    }
    GpuFrame::from_texture(
        context,
        Arc::new(target),
        target_width,
        target_height,
        time,
        ImageRole::Color,
        depth,
        hdr,
    )
}

#[cfg(test)]
thread_local! {
    static SHOT_UPLOAD_SUBMISSION_WITNESS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static VIDEO_PLANE_SUBMISSION_WITNESS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static VIDEO_FRAME_CACHE_HIT_WITNESS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[inline]
fn note_video_plane_submission_for_test() {
    #[cfg(test)]
    VIDEO_PLANE_SUBMISSION_WITNESS.with(|count| count.set(count.get().wrapping_add(1)));
}

#[inline]
fn note_video_frame_cache_hit_for_test() {
    #[cfg(test)]
    VIDEO_FRAME_CACHE_HIT_WITNESS.with(|count| count.set(count.get().wrapping_add(1)));
}

#[cfg(test)]
fn video_plane_submissions_for_test() -> u64 {
    VIDEO_PLANE_SUBMISSION_WITNESS.with(std::cell::Cell::get)
}

#[cfg(test)]
fn video_frame_cache_hits_for_test() -> u64 {
    VIDEO_FRAME_CACHE_HIT_WITNESS.with(std::cell::Cell::get)
}

#[inline]
pub(crate) fn note_shot_upload_submission_for_test() {
    #[cfg(test)]
    SHOT_UPLOAD_SUBMISSION_WITNESS.with(|count| count.set(count.get().wrapping_add(1)));
}

#[cfg(test)]
pub(crate) fn shot_upload_submissions_for_test() -> u64 {
    SHOT_UPLOAD_SUBMISSION_WITNESS.with(std::cell::Cell::get)
}

pub(crate) fn upload_legacy_yuv420p_identity_shot_cancelable(
    decoded: &DecodedVideoPlanes,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    if !decoded.legacy_fallback_color_conversion
        || !decoded.legacy_fallback_chroma_upsampling
        || decoded.sample_bits != 8
        || decoded.interleaved_chroma
        || decoded.uv_reversed
        || decoded.full_range
        || decoded.has_alpha
        || decoded.planar_rgb
        || decoded.matrix != 1
        || decoded.subsample_x != 2
        || decoded.subsample_y != 2
        || !decoded.width.is_multiple_of(16)
        || !decoded.height.is_multiple_of(2)
    {
        return Err(error(
            "GPU_UNSUPPORTED",
            "gpu-shot-analysis",
            "identity NEON path requires the verified aligned 8-bit limited Rec.709 YUV420 profile",
        ));
    }
    upload_video_planes_with_wait(
        VideoUploadRequest {
            decoded,
            target_width: decoded.width,
            target_height: decoded.height,
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            time,
            depth: 8,
            hdr: false,
            numeric_data: false,
            analysis_data: true,
            probe_mode: 0,
        },
        cancelled,
        VideoSubmitWait::Responsive,
    )
}

fn wait_video_submission(context: &GpuContext, cancelled: &dyn Fn() -> bool) -> Result<()> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    context.queue.on_submitted_work_done(move || {
        let _ = sender.send(());
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if cancelled() {
            return Err(error(
                "CANCELLED",
                "gpu-media.video",
                "video conversion cancelled while waiting",
            ));
        }
        context
            .ensure_healthy()
            .map_err(|message| error("GPU_UNAVAILABLE", "gpu-media.video", &message))?;
        match receiver.try_recv() {
            Ok(()) => return Ok(()),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(error(
                    "GPU_WAIT_ERROR",
                    "gpu-media.video",
                    "video completion callback disconnected",
                ));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        if std::time::Instant::now() >= deadline {
            return Err(error(
                "GPU_WAIT_ERROR",
                "gpu-media.video",
                "video conversion exceeded five seconds",
            ));
        }
        context
            .device
            .poll(wgpu::PollType::Poll)
            .map_err(|message| error("GPU_WAIT_ERROR", "gpu-media.video", &message.to_string()))?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
pub(crate) fn upload_video_planes_probe(
    decoded: &DecodedVideoPlanes,
    time: Time,
    probe_mode: u32,
) -> Result<GpuFrame> {
    upload_video_planes(
        decoded,
        decoded.width,
        decoded.height,
        1.0,
        0,
        time,
        16,
        false,
        false,
        false,
        probe_mode,
        &|| false,
    )
}

fn upload_decoded_with_thumbnail_policy(
    decoded: &DecodedRaster,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    legacy_thumbnail: bool,
) -> Result<GpuFrame> {
    upload_decoded_with_thumbnail_policy_rotation(
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        legacy_thumbnail,
        0,
        false,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "This internal boundary keeps thumbnail, rotation, precision, and output policy explicit."
)]
fn upload_decoded_with_thumbnail_policy_rotation(
    decoded: &DecodedRaster,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    legacy_thumbnail: bool,
    rotation_degrees: u16,
    numeric_data: bool,
) -> Result<GpuFrame> {
    upload_decoded_with_thumbnail_policy_rotation_cancelable(
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        legacy_thumbnail,
        rotation_degrees,
        numeric_data,
        false,
        &|| false,
        false,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "This internal boundary keeps upload policy and cancellation explicit."
)]
pub(crate) fn upload_decoded_with_thumbnail_policy_rotation_cancelable(
    decoded: &DecodedRaster,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    legacy_thumbnail: bool,
    rotation_degrees: u16,
    numeric_data: bool,
    analysis_data: bool,
    cancelled: &dyn Fn() -> bool,
    reserve_upload: bool,
) -> Result<GpuFrame> {
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "packed video upload cancelled",
        ));
    }
    if !matches!(rotation_degrees, 0 | 90 | 180 | 270)
        || (legacy_thumbnail && rotation_degrees != 0)
    {
        return Err(error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "gpu-media.video",
            "packed video rotation is not a quarter turn",
        ));
    }
    reject_unsupported_packed_color_transfer(decoded, numeric_data, analysis_data)?;
    reject_hdr_legacy_thumbnail(
        decoded.source_transfer,
        decoded.source_primaries,
        legacy_thumbnail,
        numeric_data,
        analysis_data,
    )?;
    require_hdr_working_mode(
        decoded.source_transfer,
        decoded.source_primaries,
        depth,
        hdr,
        numeric_data,
        analysis_data,
    )?;
    if target_width == 0 || target_height == 0 || decoded.width == 0 || decoded.height == 0 {
        return Err(error(
            "INVALID_IMAGE",
            "gpu-media",
            "image dimensions must be nonzero",
        ));
    }
    let context = gpu_context::shared()
        .map_err(|error| crate::error("GPU_UNAVAILABLE", "gpu-media", &error))?;
    let limits = context.device.limits();
    let pixel_count = u64::from(target_width)
        .checked_mul(u64::from(target_height))
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-media", "target size overflow"))?;
    let output_bytes = pixel_count
        .checked_mul(16)
        .filter(|bytes| *bytes <= MAX_FRAME_BYTES)
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-media", "target exceeds frame budget"))?;
    if target_width > limits.max_texture_dimension_2d
        || target_height > limits.max_texture_dimension_2d
        || output_bytes > limits.max_buffer_size
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-media",
            "target exceeds GPU limits",
        ));
    }
    let expected_source_bytes = u64::from(decoded.width)
        .checked_mul(u64::from(decoded.height))
        .and_then(|pixels| pixels.checked_mul(u64::from(decoded.channels)))
        .and_then(|samples| samples.checked_mul(u64::from(decoded.sample_bits / 8)))
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-media", "source size overflow"))?;
    if decoded.width > i32::MAX as u32
        || decoded.height > i32::MAX as u32
        || !matches!(decoded.channels, 1..=4)
        || !matches!(decoded.sample_bits, 8 | 16 | 32)
        || (decoded.channel_order == ChannelOrder::Bgra && decoded.channels != 4)
        || (decoded.channel_order == ChannelOrder::Bgr && decoded.channels != 3)
        || (decoded.alpha_mode == AlphaMode::Premultiplied && !matches!(decoded.channels, 2 | 4))
        || expected_source_bytes != decoded.bytes.len() as u64
        || expected_source_bytes > MAX_SOURCE_BYTES
        || expected_source_bytes > limits.max_storage_buffer_binding_size
        || expected_source_bytes > limits.max_buffer_size
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-media",
            "source exceeds GPU storage limit",
        ));
    }
    if legacy_thumbnail && decoded.sample_bits != 32 {
        crate::gpu_particle_pixels::ensure_thumbnail_accumulator_fits(
            decoded.width,
            decoded.height,
            target_width,
            target_height,
            decoded.sample_bits,
        )
        .map_err(|_| {
            error(
                "LIMIT_EXCEEDED",
                "gpu-media",
                "legacy thumbnail integer accumulator would overflow",
            )
        })?;
    }
    let padded_len = decoded
        .bytes
        .len()
        .checked_add(3)
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-media", "source padding overflow"))?
        & !3;
    if padded_len as u64 > limits.max_storage_buffer_binding_size
        || padded_len as u64 > limits.max_buffer_size
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-media",
            "aligned source exceeds GPU storage limit",
        ));
    }
    // Video callers use this reservation to account for both upload-side GPU
    // storage and the output texture until the submitted conversion completes.
    // Generic image callers retain their historical admission/wait behavior.
    let mut reservation = if reserve_upload {
        let reserved_bytes = (padded_len as u64)
            .checked_add(output_bytes)
            .and_then(|bytes| bytes.checked_add(40)) // 32-byte params + 4-byte status + 4-byte readback
            .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-media", "upload reservation overflow"))?;
        Some(context.reserve_transient(reserved_bytes, "packed video upload and output")?)
    } else {
        None
    };
    let mut upload = Vec::with_capacity(padded_len);
    upload.extend_from_slice(&decoded.bytes);
    upload.resize(padded_len, 0);
    let runtime = runtime(context.clone())?;
    let runtime = runtime
        .as_ref()
        .ok_or_else(|| fail("GPU upload runtime unavailable"))?;
    let source = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Packed decoded source samples"),
            contents: &upload,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let target = create_frame_texture(
        &context,
        target_width,
        target_height,
        "Decoded source frame",
    );
    let rotation_code = u32::from(rotation_degrees / 90);
    let info = [
        decoded.width,
        decoded.height,
        decoded.channels,
        decoded.sample_bits,
        target_width,
        target_height,
        (decoded.transfer_srgb && !analysis_data) as u32,
        (matches!(
            decoded.channel_order,
            ChannelOrder::Bgra | ChannelOrder::Bgr
        )) as u32
            | ((decoded.alpha_mode == AlphaMode::Premultiplied) as u32) << 1
            | ((decoded.alpha_mode == AlphaMode::Opaque) as u32) << 2
            | (legacy_thumbnail as u32) << 3,
    ];
    let mut info = info;
    info[7] |= (rotation_code << 4)
        | ((numeric_data as u32) << 6)
        | ((analysis_data as u32) << 7)
        | (u32::from(decoded.source_transfer & 7) << 8)
        | (u32::from(decoded.source_primaries) << 11)
        | if decoded.source_transfer==EXPLICIT_REC709_TRANSFER{EXPLICIT_REC709_TRANSFER_FLAG}else{0}
        | ((decoded.source_color.is_some() && !numeric_data && !analysis_data) as u32) << 14;
    let mut uniform_bytes = info
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    uniform_bytes.extend(crate::source_color::uniform_bytes(decoded.source_color));
    let uniform = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Decoded media source metadata"),
            contents: &uniform_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let validation = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Decoded source validation status"),
            contents: &[0, 0, 0, 0],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let validation_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Decoded source validation readback"),
        size: 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Decoded media upload bindings"),
            layout: &runtime.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: source.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&target_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: validation.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Decode and upload media source"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Convert source samples to working color"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
    }
    encoder.copy_buffer_to_buffer(&validation, 0, &validation_readback, 0, 4);
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "packed video upload cancelled before submission",
        ));
    }
    let submission = context.queue.submit([encoder.finish()]);
    if let Some(reservation) = reservation.as_mut() {
        reservation.track_submission(&submission);
    }
    #[cfg(test)]
    PACKED_VIDEO_SUBMISSION_WITNESS.with(|witness| witness.set(witness.get() + 1));
    let (sender, receiver) = std::sync::mpsc::channel();
    validation_readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    if !reserve_upload {
        // Keep the pre-existing non-cancelable image upload wait unchanged.
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|error| fail(format!("GPU source validation could not finish: {error}")))?;
    } else {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "gpu-media.video",
                    "packed video upload cancelled while waiting for GPU",
                ));
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err(fail(
                    "GPU source validation exceeded its 30-second deadline",
                ));
            }
            match context.device.poll(wgpu::PollType::Wait {
                submission_index: Some(submission.clone()),
                timeout: Some(remaining.min(std::time::Duration::from_millis(50))),
            }) {
                Ok(_) => break,
                Err(wgpu::PollError::Timeout) => continue,
                Err(error) => {
                    return Err(fail(format!(
                        "GPU source validation could not finish: {error}"
                    )));
                }
            }
        }
    }
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "packed video upload cancelled after GPU completion",
        ));
    }
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|error| fail(format!("GPU source validation readback failed: {error}")))?
        .map_err(fail)?;
    let status = validation_readback
        .slice(..)
        .get_mapped_range()
        .map_err(fail)?;
    let invalid_float = u32::from_le_bytes(status[..4].try_into().unwrap()) != 0;
    drop(status);
    validation_readback.unmap();
    if invalid_float {
        return Err(error(
            "INVALID_MEDIA_SAMPLE",
            "gpu-media",
            "source contains nonfinite floating-point samples",
        ));
    }
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "packed video upload cancelled before frame publication",
        ));
    }
    GpuFrame::from_texture(
        context,
        Arc::new(target),
        target_width,
        target_height,
        time,
        ImageRole::Color,
        depth,
        hdr,
    )
}

/// Trusted encoded shot-analysis result. Constructors below validate the
/// frame contract before exposing it to the signature reducer.
#[derive(Clone)]
pub(crate) struct EncodedRgb8AnalysisFrame {
    frame: Arc<GpuFrame>,
}

impl EncodedRgb8AnalysisFrame {
    #[cfg(test)]
    pub(crate) fn from_test_fixture(frame: GpuFrame) -> Result<Self> {
        Self::from_validated_frame(frame)
    }

    pub(crate) fn from_validated_arc(frame: Arc<GpuFrame>) -> Result<Self> {
        if frame.role() != ImageRole::Color || frame.depth() != 8 || frame.hdr() {
            return Err(error(
                "UNSUPPORTED_MEDIA_FORMAT",
                "gpu-media.analysis",
                "shot analysis requires encoded SDR RGB8",
            ));
        }
        Ok(Self { frame })
    }

    pub(crate) fn from_validated_frame(frame: GpuFrame) -> Result<Self> {
        if frame.role() != ImageRole::Color || frame.depth() != 8 || frame.hdr() {
            return Err(error(
                "UNSUPPORTED_MEDIA_FORMAT",
                "gpu-media.analysis",
                "shot analysis requires encoded SDR RGB8",
            ));
        }
        Ok(Self {
            frame: Arc::new(frame),
        })
    }

    pub(crate) fn as_frame(&self) -> &GpuFrame {
        &self.frame
    }
}

/// Upload AVFoundation's decoded RGB8 PNG as encoded numeric data and apply
/// the same legacy thumbnail on the GPU. No CPU pixel conversion is performed.
pub(crate) fn upload_legacy_thumbnail_analysis_cached_cancelable(
    cache_key: &str,
    decoded: &DecodedRaster,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<EncodedRgb8AnalysisFrame> {
    if cache_key.is_empty() || cache_key.len() > 2048 {
        return Err(error(
            "INVALID_VALUE",
            "gpu-media.cache",
            "invalid cache key",
        ));
    }
    validate_packed_color_tags(decoded)?;
    if decoded.sample_bits != 8
        || !decoded.transfer_srgb
        || !matches!(decoded.channels, 3 | 4)
        || decoded.alpha_mode == AlphaMode::Premultiplied
    {
        return Err(error(
            "UNSUPPORTED_MEDIA_FORMAT",
            "gpu-media.analysis",
            "encoded shot analysis requires straight/opaque 8-bit RGB or RGBA samples",
        ));
    }
    let [target_width, target_height] =
        crate::gpu_particle_pixels::legacy_thumbnail_dimensions(decoded.width, decoded.height)
            .ok_or_else(|| {
                error(
                    "INVALID_IMAGE",
                    "gpu-media",
                    "source dimensions are invalid",
                )
            })?;
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.analysis",
            "analysis upload cancelled",
        ));
    }
    let context = gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-media.analysis", &message))?;
    let device_identity = Arc::as_ptr(&context) as usize;
    let key = format!(
        "{cache_key}:analysis-rgb8:{}x{}:pts={}/{}:src={}x{}:{}:{}:{}:{}:{}:tf{}:pr{}:device={device_identity:x}",
        target_width,
        target_height,
        time.num,
        time.den,
        decoded.width,
        decoded.height,
        decoded.channels,
        decoded.sample_bits,
        decoded.transfer_srgb as u8,
        decoded.channel_order as u8,
        decoded.alpha_mode as u8,
        decoded.source_transfer,
        decoded.source_primaries,
    );
    let cache_generation = FRAME_CACHE_GENERATION.load(Ordering::SeqCst);
    let cache = FRAME_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    {
        let mut cache = cache.lock().map_err(fail)?;
        if let Some(index) = cache
            .iter()
            .position(|(cached_key, _, _)| cached_key == &key)
        {
            let entry = cache.remove(index);
            let frame = entry.1.clone();
            cache.push(entry);
            if frame_cache_generation_is_current(cache_generation) {
                if cancelled() {
                    return Err(error(
                        "CANCELLED",
                        "gpu-media.analysis",
                        "cancelled after cache lookup",
                    ));
                }
                return EncodedRgb8AnalysisFrame::from_validated_arc(frame);
            }
        }
    }
    let frame = Arc::new(upload_decoded_with_thumbnail_policy_rotation_cancelable(
        decoded,
        target_width,
        target_height,
        time,
        8,
        false,
        true,
        0,
        true,
        true,
        cancelled,
        true,
    )?);
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.analysis",
            "cancelled after upload",
        ));
    }
    let bytes = u64::from(target_width)
        .saturating_mul(u64::from(target_height))
        .saturating_mul(16);
    if bytes <= MAX_FRAME_BYTES {
        let mut cache = cache.lock().map_err(fail)?;
        if frame_cache_generation_is_current(cache_generation) {
            let mut cached_bytes = cache.iter().map(|(_, _, size)| *size).sum::<u64>();
            while cached_bytes.saturating_add(bytes) > MAX_FRAME_BYTES && !cache.is_empty() {
                cached_bytes = cached_bytes.saturating_sub(cache.remove(0).2);
            }
            cache.push((key, frame.clone(), bytes));
        }
    }
    EncodedRgb8AnalysisFrame::from_validated_arc(frame)
}

/// Upload and retain decoded pixels under a caller-owned, time-sensitive key.
/// This preserves the existing behavior for dynamic rasters and decoded video.
pub fn upload_decoded_cached(
    cache_key: &str,
    decoded: &DecodedRaster,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
) -> Result<Arc<GpuFrame>> {
    upload_decoded_cached_with_policy(
        cache_key,
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        true,
        false,
    )
}

/// Upload a static source once and share its converted texture across
/// timeline times while returning the requested time in frame metadata.
pub fn upload_static_decoded_cached(
    cache_key: &str,
    decoded: &DecodedRaster,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
) -> Result<Arc<GpuFrame>> {
    upload_decoded_cached_with_policy(
        cache_key,
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        false,
        false,
    )
}

/// Upload a still image through the legacy encoded-domain thumbnail operation
/// before transfer conversion and premultiplication. This preserves the old
/// bounded still-image appearance while keeping all pixel filtering resident.
pub fn upload_static_legacy_thumbnail_cached(
    cache_key: &str,
    decoded: &DecodedRaster,
    time: Time,
    depth: u8,
    hdr: bool,
) -> Result<Arc<GpuFrame>> {
    let [target_width, target_height] =
        crate::gpu_particle_pixels::legacy_thumbnail_dimensions(decoded.width, decoded.height)
            .ok_or_else(|| {
                error(
                    "INVALID_IMAGE",
                    "gpu-media",
                    "source dimensions are invalid",
                )
            })?;
    upload_decoded_cached_with_policy(
        cache_key,
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        false,
        decoded.source_color.is_none(),
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "Cache identity and upload output policy are separate caller-controlled values."
)]
fn upload_decoded_cached_with_policy(
    cache_key: &str,
    decoded: &DecodedRaster,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    time_sensitive: bool,
    legacy_thumbnail: bool,
) -> Result<Arc<GpuFrame>> {
    if cache_key.is_empty() || cache_key.len() > 2048 {
        return Err(error(
            "INVALID_VALUE",
            "gpu-media.cache",
            "invalid cache key",
        ));
    }
    reject_unsupported_packed_color_transfer(decoded, false, false)?;
    reject_hdr_legacy_thumbnail(
        decoded.source_transfer,
        decoded.source_primaries,
        legacy_thumbnail,
        false,
        false,
    )?;
    require_hdr_working_mode(
        decoded.source_transfer,
        decoded.source_primaries,
        depth,
        hdr,
        false,
        false,
    )?;
    let context = gpu_context::shared().map_err(fail)?;
    let device_identity = Arc::as_ptr(&context) as usize;
    let cache_generation = FRAME_CACHE_GENERATION.load(Ordering::SeqCst);
    let time_key = if time_sensitive {
        format!("t={}/{}", time.num, time.den)
    } else {
        "static".to_owned()
    };
    let key = format!(
        "{cache_key}:{target_width}x{target_height}:{time_key}:depth={depth}:hdr={}:legacy_thumbnail={}:src={}x{}:{}:{}:{}:{}:{}:tf{}:pr{}:profile={}:device={device_identity:x}",
        hdr as u8,
        legacy_thumbnail as u8,
        decoded.width,
        decoded.height,
        decoded.channels,
        decoded.sample_bits,
        decoded.transfer_srgb as u8,
        decoded.channel_order as u8,
        decoded.alpha_mode as u8,
        decoded.source_transfer,
        decoded.source_primaries,
        decoded.source_color.map(|p| p.key()).unwrap_or_default()
    );
    let cache = FRAME_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    {
        let mut cache = cache.lock().map_err(fail)?;
        if let Some(index) = cache
            .iter()
            .position(|(cached_key, _, _)| cached_key == &key)
        {
            let entry = cache.remove(index);
            let frame = entry.1.clone();
            cache.push(entry);
            if !time_sensitive && frame.time() != time {
                return Ok(Arc::new(frame.with_time(time)?));
            }
            return Ok(frame);
        }
    }
    let frame = Arc::new(upload_decoded_with_thumbnail_policy(
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        legacy_thumbnail,
    )?);
    #[cfg(test)]
    pause_before_frame_cache_publish_for_test();
    let bytes = u64::from(target_width)
        .saturating_mul(u64::from(target_height))
        .saturating_mul(16);
    if bytes <= MAX_FRAME_BYTES {
        let mut cache = cache.lock().map_err(fail)?;
        // A purge racing an upload invalidates publication from the old
        // generation while leaving the just-created frame usable by its caller.
        if !frame_cache_generation_is_current(cache_generation) {
            return Ok(frame);
        }
        let mut cached_bytes = cache.iter().map(|(_, _, bytes)| *bytes).sum::<u64>();
        while cached_bytes.saturating_add(bytes) > MAX_FRAME_BYTES && !cache.is_empty() {
            cached_bytes = cached_bytes.saturating_sub(cache.remove(0).2);
        }
        cache.push((key, frame.clone(), bytes));
    }
    Ok(frame)
}

/// Upload a decoded video frame directly to a resident GPU texture. FFmpeg
/// fallback planes remain raw until the GPU performs matrix/range conversion,
/// orientation, SAR correction, and target sampling. The caller supplies the
/// desired displayed extent; the cache key is bound to source identity, PTS,
/// geometry, depth/HDR, and device.
#[expect(
    clippy::too_many_arguments,
    reason = "The public upload API mirrors a frame request and output precision explicitly."
)]
pub fn upload_video_frame_cached(
    cache_key: &str,
    decoded: &crate::media::DecodedVideoFrame,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<GpuFrame>> {
    upload_video_frame_cached_mode(
        cache_key,
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        false,
        false,
        cancelled,
    )
}

/// Upload video samples as normalized encoded data for numeric material maps.
/// RGB is kept in the legacy 8-bit encoded domain, alpha is made opaque, and
/// all channel conversion/orientation/resizing remains on the GPU.
#[expect(
    clippy::too_many_arguments,
    reason = "The numeric upload API mirrors a frame request and output precision explicitly."
)]
pub fn upload_video_frame_numeric_cached(
    cache_key: &str,
    decoded: &crate::media::DecodedVideoFrame,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<GpuFrame>> {
    upload_video_frame_cached_mode(
        cache_key,
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        true,
        false,
        cancelled,
    )
}

/// Convert planar video to straight encoded RGB while preserving its alpha
/// and source sample precision for the legacy analysis admission path.
#[expect(
    clippy::too_many_arguments,
    reason = "The analysis upload API mirrors a frame request and output precision explicitly."
)]
pub fn upload_video_frame_analysis_cached(
    cache_key: &str,
    decoded: &crate::media::DecodedVideoFrame,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<GpuFrame>> {
    upload_video_frame_cached_mode(
        cache_key,
        decoded,
        target_width,
        target_height,
        time,
        depth,
        hdr,
        false,
        true,
        cancelled,
    )
}

fn reject_unsupported_color_transfer(
    planes: &DecodedVideoPlanes,
    numeric_data: bool,
    analysis_data: bool,
) -> Result<()> {
    // Numeric material maps and analysis uploads preserve encoded samples and
    // keep their established channel semantics. Color uploads retain legacy
    // transfer 0–3 behavior; PQ/HLG and BT.2020 linear require explicit HDR
    // working mode. Linear BT.709 retains its identity path.
    if numeric_data || analysis_data {
        return Ok(());
    }
    if planes.source_primaries==3{
        return if planes.source_transfer==3&&(planes.planar_rgb||planes.matrix==1){Ok(())}
        else{Err(error("GPU_UNSUPPORTED","gpu-media.video","tagged Display P3 video requires explicit sRGB transfer and BT.709 matrix for YUV"))};
    }
    match planes.source_transfer {
        EXPLICIT_REC709_TRANSFER if planes.source_primaries==1=>Ok(()),
        EXPLICIT_REC709_TRANSFER=>Err(error("GPU_UNSUPPORTED","gpu-media.video","Explicit Rec.709 transfer requires D65 Rec.709 source primaries")),
        4 | 5 if planes.source_primaries == 2 && (planes.planar_rgb || planes.matrix == 2) => Ok(()),
        4 | 5 => Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "PQ/HLG color requires BT.2020 primaries and BT.2020 nonconstant YCbCr matrix",
        )),
        6 if planes.source_primaries == 1 && (planes.planar_rgb || planes.matrix == 1) => Ok(()),
        6 if planes.source_primaries == 2 && (planes.planar_rgb || planes.matrix == 2) => Ok(()),
        6 => Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "linear color uploads require explicit BT.709 primaries and, for YCbCr, BT.709 matrix metadata",
        )),
        7 => Err(error(
            "GPU_UNSUPPORTED",
            "gpu-media.video",
            "unrecognized tagged color transfer is unsupported for color rendering",
        )),
        _ => Ok(()),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "This shared entrypoint combines the explicit frame request with one of three fixed upload modes."
)]
fn upload_video_frame_cached_mode(
    cache_key: &str,
    decoded: &crate::media::DecodedVideoFrame,
    target_width: u32,
    target_height: u32,
    time: Time,
    depth: u8,
    hdr: bool,
    numeric_data: bool,
    analysis_data: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<GpuFrame>> {
    if cache_key.is_empty() || cache_key.len() > 2048 {
        return Err(error(
            "INVALID_VALUE",
            "gpu-media.cache",
            "invalid video cache key",
        ));
    }
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "video upload cancelled",
        ));
    }
    time.validated()?;
    decoded.pts.validated()?;
    match &decoded.pixels {
        crate::media::DecodedVideoPixels::Packed(raster) => {
            let expected = u64::from(raster.width)
                .checked_mul(u64::from(raster.height))
                .and_then(|pixels| pixels.checked_mul(u64::from(raster.channels)))
                .and_then(|samples| samples.checked_mul(u64::from(raster.sample_bits / 8)))
                .ok_or_else(|| {
                    error(
                        "LIMIT_EXCEEDED",
                        "gpu-media.video",
                        "packed frame size overflow",
                    )
                })?;
            if raster.width == 0
                || raster.height == 0
                || raster.width > 8192
                || raster.height > 8192
                || !matches!(raster.channels, 1..=4)
                || !matches!(raster.sample_bits, 8 | 16 | 32)
                || expected != raster.bytes.len() as u64
                || expected > MAX_SOURCE_BYTES
                || (raster.channel_order == ChannelOrder::Bgra && raster.channels != 4)
                || (raster.channel_order == ChannelOrder::Bgr && raster.channels != 3)
                || (raster.alpha_mode == AlphaMode::Premultiplied
                    && !matches!(raster.channels, 2 | 4))
            {
                return Err(error(
                    "UNSUPPORTED_MEDIA_FORMAT",
                    "gpu-media.video",
                    "packed frame metadata or bytes are invalid",
                ));
            }
            reject_unsupported_packed_color_transfer(raster, numeric_data, analysis_data)?;
            require_hdr_working_mode(
                raster.source_transfer,
                raster.source_primaries,
                depth,
                hdr,
                numeric_data,
                analysis_data,
            )?;
        }
        crate::media::DecodedVideoPixels::Planar(planes) => {
            planes.validate()?;
            reject_unsupported_color_transfer(planes, numeric_data, analysis_data)?;
            require_hdr_working_mode(
                planes.source_transfer,
                planes.source_primaries,
                depth,
                hdr,
                numeric_data,
                analysis_data,
            )?;
        }
    }
    if target_width == 0
        || target_height == 0
        || target_width > 8192
        || target_height > 8192
        || !decoded.pixel_aspect.is_finite()
        || decoded.pixel_aspect <= 0.0
        || !matches!(decoded.rotation_degrees, 0 | 90 | 180 | 270)
    {
        return Err(error(
            "INVALID_VALUE",
            "gpu-media.video",
            "target extent or video geometry is invalid",
        ));
    }
    let context = gpu_context::shared().map_err(fail)?;
    context
        .ensure_healthy()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-media.video", &message))?;
    let device_limits = context.device.limits();
    if target_width > device_limits.max_texture_dimension_2d
        || target_height > device_limits.max_texture_dimension_2d
        || target_width.div_ceil(8) > device_limits.max_compute_workgroups_per_dimension
        || target_height.div_ceil(8) > device_limits.max_compute_workgroups_per_dimension
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "gpu-media.video",
            "video target exceeds GPU limits",
        ));
    }
    let device_identity = Arc::as_ptr(&context) as usize;
    let cache_generation = FRAME_CACHE_GENERATION.load(Ordering::SeqCst);
    let payload_identity = match &decoded.pixels {
        crate::media::DecodedVideoPixels::Packed(raster) => format!(
            "packed:{}x{}:{}:{}:{}:{}:{}:tf{}:pr{}:rot{}:sar{}:decoder={}",
            raster.width,
            raster.height,
            raster.channels,
            raster.sample_bits,
            raster.transfer_srgb as u8,
            raster.channel_order as u8,
            raster.alpha_mode as u8,
            raster.source_transfer,
            raster.source_primaries,
            decoded.rotation_degrees,
            decoded.pixel_aspect.to_bits(),
            decoded.decoder
        ),
        crate::media::DecodedVideoPixels::Planar(planes) => format!(
            "yuv:{}x{}:ys{}:cs{}:as{}:cw{}x{}:bits{}:sub{}x{}:uv{}:swap{}:msb{}:be{}:rgb{}:legacy{}:color{}:avleft{}:range{}:alpha{}:m{}:loc{}:tf{}:pr{}:rot{}:sar{}:decoder{}",
            planes.width,
            planes.height,
            planes.y_stride,
            planes.chroma_stride,
            planes.alpha_stride,
            planes.chroma_width,
            planes.chroma_height,
            planes.sample_bits,
            planes.subsample_x,
            planes.subsample_y,
            planes.interleaved_chroma as u8,
            planes.uv_reversed as u8,
            planes.msb_aligned as u8,
            planes.big_endian as u8,
            planes.planar_rgb as u8,
            planes.legacy_fallback_chroma_upsampling as u8,
            planes.legacy_fallback_color_conversion as u8,
            planes.avfoundation_left_vertical_chroma_compat as u8,
            planes.full_range as u8,
            planes.has_alpha as u8,
            planes.matrix,
            planes.chroma_location,
            planes.source_transfer,
            planes.source_primaries,
            decoded.rotation_degrees,
            decoded.pixel_aspect.to_bits(),
            decoded.decoder
        ),
    };
    let key = format!(
        "{cache_key}:pts={}/{}:{}:{}x{}:depth={depth}:hdr={}:numeric={}:analysis={}:device={device_identity:x}",
        decoded.pts.num,
        decoded.pts.den,
        payload_identity,
        target_width,
        target_height,
        hdr as u8,
        numeric_data as u8,
        analysis_data as u8,
    );
    let cache = FRAME_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    {
        let mut cache = cache.lock().map_err(fail)?;
        if let Some(index) = cache.iter().position(|(cached, _, _)| cached == &key) {
            note_video_frame_cache_hit_for_test();
            let entry = cache.remove(index);
            let frame = entry.1.clone();
            cache.push(entry);
            if frame_cache_generation_is_current(cache_generation) {
                if cancelled() {
                    return Err(error(
                        "CANCELLED",
                        "gpu-media.video",
                        "video upload cancelled after cache lookup",
                    ));
                }
                return Ok(Arc::new(frame.with_time(time)?));
            }
        }
    }
    let frame = match &decoded.pixels {
        crate::media::DecodedVideoPixels::Packed(raster) => {
            upload_decoded_with_thumbnail_policy_rotation_cancelable(
                raster,
                target_width,
                target_height,
                time,
                depth,
                hdr,
                false,
                if decoded.decoder.starts_with("ffmpeg-fallback") {
                    decoded.rotation_degrees
                } else {
                    0
                },
                numeric_data,
                analysis_data,
                cancelled,
                true,
            )?
        }
        crate::media::DecodedVideoPixels::Planar(planes) => upload_video_planes(
            planes,
            target_width,
            target_height,
            decoded.pixel_aspect,
            decoded.rotation_degrees,
            time,
            depth,
            hdr,
            numeric_data,
            analysis_data,
            0,
            cancelled,
        )?,
    };
    if cancelled() {
        return Err(error(
            "CANCELLED",
            "gpu-media.video",
            "video upload cancelled after conversion",
        ));
    }
    let frame = Arc::new(frame);
    let bytes = u64::from(target_width)
        .saturating_mul(u64::from(target_height))
        .saturating_mul(16);
    if bytes <= MAX_FRAME_BYTES {
        let mut cache = cache.lock().map_err(fail)?;
        if frame_cache_generation_is_current(cache_generation) {
            if cancelled() {
                return Err(error(
                    "CANCELLED",
                    "gpu-media.video",
                    "video upload cancelled before cache publication",
                ));
            }
            let mut cached_bytes = cache.iter().map(|(_, _, bytes)| *bytes).sum::<u64>();
            while cached_bytes.saturating_add(bytes) > MAX_FRAME_BYTES && !cache.is_empty() {
                cached_bytes = cached_bytes.saturating_sub(cache.remove(0).2);
            }
            cache.push((key, frame.clone(), bytes));
        }
    }
    Ok(frame)
}

#[cfg(test)]
thread_local! {
    static PACKED_VIDEO_SUBMISSION_WITNESS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::DecodedVideoPixels;

    fn rgb_to_xyz_from_xy(primaries: [[f64; 2]; 3], white: [f64; 2]) -> [[f64; 3]; 3] {
        let columns = primaries.map(|[x, y]| [x / y, 1.0, (1.0 - x - y) / y]);
        let white_xyz = [
            white[0] / white[1],
            1.0,
            (1.0 - white[0] - white[1]) / white[1],
        ];
        let primary_matrix = [
            [columns[0][0], columns[1][0], columns[2][0]],
            [columns[0][1], columns[1][1], columns[2][1]],
            [columns[0][2], columns[1][2], columns[2][2]],
        ];
        let determinant = primary_matrix[0][0]
            * (primary_matrix[1][1] * primary_matrix[2][2]
                - primary_matrix[1][2] * primary_matrix[2][1])
            - primary_matrix[0][1]
                * (primary_matrix[1][0] * primary_matrix[2][2]
                    - primary_matrix[1][2] * primary_matrix[2][0])
            + primary_matrix[0][2]
                * (primary_matrix[1][0] * primary_matrix[2][1]
                    - primary_matrix[1][1] * primary_matrix[2][0]);
        let inverse = [
            [
                primary_matrix[1][1] * primary_matrix[2][2]
                    - primary_matrix[1][2] * primary_matrix[2][1],
                primary_matrix[0][2] * primary_matrix[2][1]
                    - primary_matrix[0][1] * primary_matrix[2][2],
                primary_matrix[0][1] * primary_matrix[1][2]
                    - primary_matrix[0][2] * primary_matrix[1][1],
            ],
            [
                primary_matrix[1][2] * primary_matrix[2][0]
                    - primary_matrix[1][0] * primary_matrix[2][2],
                primary_matrix[0][0] * primary_matrix[2][2]
                    - primary_matrix[0][2] * primary_matrix[2][0],
                primary_matrix[0][2] * primary_matrix[1][0]
                    - primary_matrix[0][0] * primary_matrix[1][2],
            ],
            [
                primary_matrix[1][0] * primary_matrix[2][1]
                    - primary_matrix[1][1] * primary_matrix[2][0],
                primary_matrix[0][1] * primary_matrix[2][0]
                    - primary_matrix[0][0] * primary_matrix[2][1],
                primary_matrix[0][0] * primary_matrix[1][1]
                    - primary_matrix[0][1] * primary_matrix[1][0],
            ],
        ];
        let scale = inverse.map(|row| {
            row.iter()
                .zip(white_xyz)
                .map(|(coefficient, value)| coefficient * value)
                .sum::<f64>()
                / determinant
        });
        [
            [
                columns[0][0] * scale[0],
                columns[1][0] * scale[1],
                columns[2][0] * scale[2],
            ],
            [
                columns[0][1] * scale[0],
                columns[1][1] * scale[1],
                columns[2][1] * scale[2],
            ],
            [
                columns[0][2] * scale[0],
                columns[1][2] * scale[1],
                columns[2][2] * scale[2],
            ],
        ]
    }

    fn multiply_3x3(left: [[f64; 3]; 3], right: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
        std::array::from_fn(|row| {
            std::array::from_fn(|column| {
                (0..3)
                    .map(|inner| left[row][inner] * right[inner][column])
                    .sum::<f64>()
            })
        })
    }

    fn inverse_3x3(matrix: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
        let determinant = matrix[0][0]
            * (matrix[1][1] * matrix[2][2] - matrix[1][2] * matrix[2][1])
            - matrix[0][1] * (matrix[1][0] * matrix[2][2] - matrix[1][2] * matrix[2][0])
            + matrix[0][2] * (matrix[1][0] * matrix[2][1] - matrix[1][1] * matrix[2][0]);
        let cofactors = [
            [
                matrix[1][1] * matrix[2][2] - matrix[1][2] * matrix[2][1],
                matrix[1][2] * matrix[2][0] - matrix[1][0] * matrix[2][2],
                matrix[1][0] * matrix[2][1] - matrix[1][1] * matrix[2][0],
            ],
            [
                matrix[0][2] * matrix[2][1] - matrix[0][1] * matrix[2][2],
                matrix[0][0] * matrix[2][2] - matrix[0][2] * matrix[2][0],
                matrix[0][1] * matrix[2][0] - matrix[0][0] * matrix[2][1],
            ],
            [
                matrix[0][1] * matrix[1][2] - matrix[0][2] * matrix[1][1],
                matrix[0][2] * matrix[1][0] - matrix[0][0] * matrix[1][2],
                matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0],
            ],
        ];
        std::array::from_fn(|row| {
            std::array::from_fn(|column| cofactors[column][row] / determinant)
        })
    }

    fn bt2020_to_bt709_reference_matrix() -> [[f64; 3]; 3] {
        let white_d65 = [0.3127, 0.3290];
        let bt2020_xyz =
            rgb_to_xyz_from_xy([[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]], white_d65);
        let bt709_xyz =
            rgb_to_xyz_from_xy([[0.640, 0.330], [0.300, 0.600], [0.150, 0.060]], white_d65);
        multiply_3x3(inverse_3x3(bt709_xyz), bt2020_xyz)
    }

    fn limited_10bit_luma_reference(code: u16) -> f64 {
        (f64::from(code) - 16.0 * 4.0) / (219.0 * 4.0)
    }

    fn hdr_reference_linear709(encoded: [f64; 3], transfer: u8) -> [f64; 3] {
        const PQ_M1: f64 = 2610.0 / 16384.0;
        const PQ_M2: f64 = 2523.0 / 32.0;
        const PQ_C1: f64 = 3424.0 / 4096.0;
        const PQ_C2: f64 = 2413.0 / 128.0;
        const PQ_C3: f64 = 2392.0 / 128.0;
        let decode = |signal: f64| -> f64 {
            if transfer == 6 {
                signal
            } else {
                let signal = signal.clamp(0.0, 1.0);
                if transfer == 4 {
                    let p = signal.powf(1.0 / PQ_M2);
                    ((p - PQ_C1).max(0.0) / (PQ_C2 - PQ_C3 * p).max(1.0e-15)).powf(1.0 / PQ_M1)
                        * (10_000.0 / 203.0)
                } else {
                    const A: f64 = 0.17883277;
                    let b = 1.0 - 4.0 * A;
                    let c = 0.5 - A * (4.0 * A).ln();
                    if signal <= 0.5 {
                        signal * signal / 3.0
                    } else {
                        (((signal - c) / A).exp() + b) / 12.0
                    }
                }
            }
        };
        let linear = encoded.map(decode);
        let linear = if transfer == 4 || transfer == 6 {
            linear
        } else {
            let luminance = (0.2627 * linear[0] + 0.6780 * linear[1] + 0.0593 * linear[2]).max(0.0);
            let factor = (1000.0 / 203.0) * luminance.powf(0.2);
            linear.map(|channel| channel * factor)
        };
        let matrix = bt2020_to_bt709_reference_matrix();
        std::array::from_fn(|row| {
            (0..3)
                .map(|column| matrix[row][column] * linear[column])
                .sum::<f64>()
        })
    }

    #[test]
    fn hdr_reference_anchors_and_bt2020_conversion_are_bounded() {
        assert_eq!(limited_10bit_luma_reference(64), 0.0);
        assert_eq!(limited_10bit_luma_reference(940), 1.0);
        assert_eq!((512.0f64 - 128.0 * 4.0) / (224.0 * 4.0), 0.0);

        let pq_encode = |relative_nits: f64| {
            let m1 = 2610.0 / 16384.0;
            let m2 = 2523.0 / 32.0;
            let c1 = 3424.0 / 4096.0;
            let c2 = 2413.0 / 128.0;
            let c3 = 2392.0 / 128.0;
            let p = relative_nits.powf(m1);
            ((c1 + c2 * p) / (1.0 + c3 * p)).powf(m2)
        };
        let white_203 = pq_encode(203.0 / 10_000.0);
        let pq_white = hdr_reference_linear709([white_203; 3], 4);
        for channel in pq_white {
            assert!(
                (channel - 1.0).abs() < 2e-5,
                "PQ reference white: {channel}"
            );
        }
        let pq_peak = hdr_reference_linear709([1.0; 3], 4);
        for channel in pq_peak {
            assert!((channel - (10_000.0 / 203.0)).abs() < 2e-5);
        }
        let hlg_white = hdr_reference_linear709([0.75; 3], 5);
        for channel in hlg_white {
            assert!(
                (channel - 1.0).abs() < 1.0e-3,
                "HLG nominal white: {channel}"
            );
        }
        let hlg_peak = hdr_reference_linear709([1.0; 3], 5);
        for channel in hlg_peak {
            assert!((channel - (1000.0 / 203.0)).abs() < 2e-5);
        }
        let transformed = hdr_reference_linear709([0.75, 0.25, 0.125], 6);
        assert!(transformed[0] > 0.0 && transformed[2] > 0.0);
        assert!(transformed.iter().all(|value| value.is_finite()));
        let extended = hdr_reference_linear709([1.5, -0.5, 1.25], 6);
        assert!(extended.iter().any(|value| *value < 0.0));
        assert!(extended.iter().any(|value| *value > 1.0));
        let independently_derived = bt2020_to_bt709_reference_matrix();
        for row in independently_derived {
            assert!((row.iter().sum::<f64>() - 1.0).abs() < 2e-14);
        }
        assert!(VIDEO_PLANES_WGSL.contains("fn hlg_eotf_working"));
        assert!(VIDEO_PLANES_WGSL.contains("fn pq_eotf_working"));
        assert!(CONVERT_WGSL.contains("fn video_color_to_working"));
    }

    #[test]
    fn extended_color_refuses_legacy_thumbnail_sampling_only_for_color_uploads() {
        for transfer in [4, 5, 6] {
            assert!(reject_hdr_legacy_thumbnail(transfer, 2, true, false, false).is_err());
            assert!(reject_hdr_legacy_thumbnail(transfer, 2, false, false, false).is_ok());
            assert!(reject_hdr_legacy_thumbnail(transfer, 2, true, true, false).is_ok());
            assert!(reject_hdr_legacy_thumbnail(transfer, 2, true, false, true).is_ok());
        }
        assert!(reject_hdr_legacy_thumbnail(6, 1, true, false, false).is_ok());
        for transfer in 0..=3 {
            assert!(reject_hdr_legacy_thumbnail(transfer, 2, true, false, false).is_ok());
        }
    }

    #[test]
    fn bt2020_hdr_transfer_policy_requires_explicit_hdr_working_mode() {
        let mut yuv = planes(2, 2, 2, 2, 1, 1, 8, true);
        yuv.matrix = 2;
        yuv.source_primaries = 2;
        for transfer in [4, 5, 6] {
            yuv.source_transfer = transfer;
            reject_unsupported_color_transfer(&yuv, false, false).unwrap();
            require_hdr_working_mode(transfer, 2, 32, true, false, false).unwrap();
            for (depth, hdr) in [(8, true), (16, true), (32, false)] {
                assert!(require_hdr_working_mode(transfer, 2, depth, hdr, false, false).is_err());
            }
        }
        yuv.planar_rgb = true;
        yuv.matrix = 0;
        for transfer in [4, 5, 6] {
            yuv.source_transfer = transfer;
            reject_unsupported_color_transfer(&yuv, false, false)
                .expect("planar RGB has no YCbCr matrix tuple");
        }
        for (transfer, primaries, matrix) in [(4, 1, 2), (5, 1, 2), (6, 1, 0), (6, 2, 1)] {
            let mut bad = planes(2, 2, 2, 2, 1, 1, 8, true);
            bad.source_transfer = transfer;
            bad.source_primaries = primaries;
            bad.matrix = matrix;
            assert!(reject_unsupported_color_transfer(&bad, false, false).is_err());
        }
        for transfer in [0, 1, 2, 3] {
            let mut legacy = planes(2, 2, 2, 2, 1, 1, 8, true);
            legacy.source_transfer = transfer;
            assert!(reject_unsupported_color_transfer(&legacy, false, false).is_ok());
        }
        assert!(require_hdr_working_mode(4, 2, 32, true, true, false).is_ok());
        assert!(require_hdr_working_mode(5, 2, 32, true, false, true).is_ok());
    }

    #[test]
    fn unsupported_transfer_is_refused_only_for_color_rendering() {
        let mut source = planes(2, 2, 2, 2, 1, 1, 8, true);
        for transfer in 0..=7 {
            source.source_transfer = transfer;
            let color = reject_unsupported_color_transfer(&source, false, false);
            if matches!(transfer, 4..=7) {
                let error = color.expect_err("unsupported color transfer must fail closed");
                assert_eq!(error.code, "GPU_UNSUPPORTED");
                match transfer {
                    4 | 5 => assert!(error.message.contains("PQ/HLG")),
                    6 => assert!(error.message.contains("BT.709")),
                    7 => assert!(error.message.contains("unrecognized tagged")),
                    _ => unreachable!(),
                }
            } else {
                color.expect("existing transfer 0–3 behavior remains unchanged");
            }
            reject_unsupported_color_transfer(&source, true, false)
                .expect("numeric data remains an encoded channel path");
            reject_unsupported_color_transfer(&source, false, true)
                .expect("analysis data remains an encoded channel path");
        }
        // YCbCr needs both explicit BT.709 primaries and matrix metadata.
        // GBR is already RGB, so matrix metadata is inapplicable; primaries
        // still must be explicitly BT.709 and are never inferred from matrix.
        source.source_transfer = 6;
        source.source_primaries = 1;
        source.matrix = 1;
        reject_unsupported_color_transfer(&source, false, false).unwrap();
        for (matrix, primaries) in [(0, 1), (2, 1), (1, 0), (1, 2), (1, 7)] {
            source.matrix = matrix;
            source.source_primaries = primaries;
            let error = reject_unsupported_color_transfer(&source, false, false)
                .expect_err("unsupported linear YCbCr tuple must fail closed");
            assert_eq!(error.code, "GPU_UNSUPPORTED");
            assert!(error.message.contains("BT.709"));
        }
        source.planar_rgb = true;
        for matrix in 0..=2 {
            source.matrix = matrix;
            source.source_transfer = 6;
            source.source_primaries = 1;
            reject_unsupported_color_transfer(&source, false, false)
                .expect("linear GBR with explicit BT.709 primaries is independent of matrix");
            source.source_primaries = 2;
            reject_unsupported_color_transfer(&source, false, false)
                .expect("explicit BT.2020 GBR primaries are valid for the HDR route");
            require_hdr_working_mode(6, 2, 32, true, false, false)
                .expect("BT.2020 linear GBR is admitted only in the explicit HDR32 route");
            for (depth, hdr) in [(8, true), (16, true), (32, false)] {
                assert!(require_hdr_working_mode(6, 2, depth, hdr, false, false).is_err());
            }
        }
        for transfer in [4, 5] {
            source.source_transfer = transfer;
            source.source_primaries = 2;
            for matrix in 0..=2 {
                source.matrix = matrix;
                reject_unsupported_color_transfer(&source, false, false)
                    .expect("PQ/HLG GBR has no YCbCr matrix requirement");
            }
            require_hdr_working_mode(transfer, 2, 32, true, false, false)
                .expect("BT.2020 PQ/HLG GBR is admitted in explicit HDR32 mode");
            for (depth, hdr) in [(8, true), (16, true), (32, false)] {
                assert!(require_hdr_working_mode(transfer, 2, depth, hdr, false, false).is_err());
            }
        }
        for primaries in [0, 7] {
            source.source_transfer = 6;
            source.source_primaries = primaries;
            let error = reject_unsupported_color_transfer(&source, false, false)
                .expect_err("linear GBR with unknown primaries must fail closed");
            assert_eq!(error.code, "GPU_UNSUPPORTED");
        }
        source.planar_rgb = false;
    }

    #[test]
    fn linear709_tuple_and_shader_encoding_are_explicit() {
        let mut source = planes(2, 2, 2, 2, 1, 1, 8, true);
        source.source_transfer = 6;
        source.source_primaries = 1;
        source.matrix = 1;
        reject_unsupported_color_transfer(&source, false, false).unwrap();
        let metadata_flags =
            video_color_metadata_flag_bits(source.source_transfer, source.source_primaries);
        assert_eq!((metadata_flags >> VIDEO_TRANSFER_FLAG_SHIFT) & 7, 6);
        assert_eq!((metadata_flags >> VIDEO_PRIMARIES_FLAG_SHIFT) & 7, 1);
        assert_eq!(metadata_flags & ((1 << VIDEO_TRANSFER_FLAG_SHIFT) - 1), 0);
        assert_eq!(
            metadata_flags & (7 << VIDEO_PRIMARIES_FLAG_SHIFT),
            1 << VIDEO_PRIMARIES_FLAG_SHIFT
        );
        let hdr_flags = video_color_metadata_flag_bits(5, 2);
        assert_eq!((hdr_flags >> VIDEO_TRANSFER_FLAG_SHIFT) & 7, 5);
        assert_eq!((hdr_flags >> VIDEO_PRIMARIES_FLAG_SHIFT) & 7, 2);
        let encoded = 0.5f64;
        let independent_srgb_eotf = if encoded <= 0.04045 {
            encoded / 12.92
        } else {
            ((encoded + 0.055) / 1.055).powf(2.4)
        };
        assert!((independent_srgb_eotf - encoded).abs() > 0.1);
        assert!(VIDEO_PLANES_WGSL.contains("fn source_to_linear"));
        assert!(VIDEO_PLANES_WGSL.contains("((params.plane_layout.z >> 15u) & 7u) == 6u"));
        assert!(VIDEO_PLANES_WGSL.contains("(params.plane_layout.z & (32u | 64u)) != 0u"));
        source.source_primaries = 2;
        assert_eq!(
            (video_color_metadata_flag_bits(6, source.source_primaries)
                >> VIDEO_PRIMARIES_FLAG_SHIFT)
                & 7,
            2,
            "BT.2020 must remain distinct for future policy"
        );
        source.source_transfer = 3;
        source.matrix = 2;
        source.source_primaries = 7;
        reject_unsupported_color_transfer(&source, false, false)
            .expect("existing transfer 0–3 admission is independent of primaries");
    }

    #[test]
    #[ignore = "requires native GPU; checks explicit linear BT.709 color math, layouts, transforms, and encoded analysis routes"]
    fn native_linear_bt709_matches_independent_yuv_oracle_and_metadata_policy() {
        fn expected_709(y: f64, u: f64, v: f64, bits: u8, full_range: bool) -> [f32; 3] {
            let max_code = ((1u64 << bits) - 1) as f64;
            let depth_scale = (1u64 << (bits - 8)) as f64;
            let (luma, cb, cr) = if full_range {
                (
                    y / max_code,
                    (u - (1u64 << (bits - 1)) as f64) / max_code,
                    (v - (1u64 << (bits - 1)) as f64) / max_code,
                )
            } else {
                (
                    (y - 16.0 * depth_scale) / (219.0 * depth_scale),
                    (u - 128.0 * depth_scale) / (224.0 * depth_scale),
                    (v - 128.0 * depth_scale) / (224.0 * depth_scale),
                )
            };
            // Published BT.709 Y'CbCr-to-R'G'B' coefficients, expressed
            // directly in f64 rather than copied from the shader's Kr/Kb form.
            let rgb = [
                luma + 1.5748 * cr,
                luma - 0.187324 * cb - 0.468124 * cr,
                luma + 1.8556 * cb,
            ];
            // This generic YUV branch quantizes to its output storage domain:
            // 8-bit inputs use RGB8, while >8-bit inputs use 16-bit output.
            // The separate planar-GBR path intentionally uses source depth.
            let output_max = if bits > 8 { 65535.0 } else { 255.0 };
            rgb.map(|value| {
                ((value.clamp(0.0, 1.0) * output_max + 0.5).floor() / output_max) as f32
            })
        }

        fn sample_bytes(code: u32, bits: u8, big_endian: bool, msb_aligned: bool) -> Vec<u8> {
            if bits == 8 {
                return vec![code as u8];
            }
            let stored = if msb_aligned {
                (code as u16) << (16 - bits)
            } else {
                code as u16
            };
            if big_endian {
                stored.to_be_bytes().to_vec()
            } else {
                stored.to_le_bytes().to_vec()
            }
        }

        fn one_pixel(
            y: u32,
            u: u32,
            v: u32,
            bits: u8,
            full_range: bool,
            big_endian: bool,
            msb_aligned: bool,
        ) -> DecodedVideoPlanes {
            let bytes_per_sample = u32::from(bits.div_ceil(8));
            let mut source = planes(1, 1, bytes_per_sample, bytes_per_sample, 1, 1, bits, false);
            source.subsample_x = 1;
            source.subsample_y = 1;
            source.matrix = 1;
            source.source_transfer = 6;
            source.source_primaries = 1;
            source.full_range = full_range;
            source.big_endian = big_endian;
            source.msb_aligned = msb_aligned;
            let mut bytes = Vec::new();
            for code in [y, u, v] {
                bytes.extend(sample_bytes(code, bits, big_endian, msb_aligned));
            }
            source.bytes = bytes.into();
            source
        }

        fn assert_linear_pixel(actual: [f32; 4], rgb: [f32; 3], alpha: f32) {
            for channel in 0..3 {
                assert!((actual[channel] - rgb[channel] * alpha).abs() < 1e-5);
            }
            assert!((actual[3] - alpha).abs() < 1e-5);
        }

        let time = Time::new(0, 1).unwrap();
        let fixtures = [
            (8, true, false, false, 123, 90, 177),
            (8, false, false, false, 110, 140, 100),
            (10, true, false, false, 700, 300, 650),
            (10, false, false, true, 502, 600, 400),
            (16, true, true, false, 39000, 28000, 42000),
            (16, false, true, false, 25600, 35840, 28160),
        ];
        for (bits, full, big_endian, msb_aligned, y, u, v) in fixtures {
            let source = one_pixel(y, u, v, bits, full, big_endian, msb_aligned);
            source.validate().unwrap();
            let actual = upload_video_planes_probe(&source, time, 0)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
            assert_linear_pixel(
                actual,
                expected_709(y as f64, u as f64, v as f64, bits, full),
                1.0,
            );
        }

        // A non-neutral source grid exercises alpha, image orientation, and
        // bilinear resize mapping independently of the single-pixel matrix
        // controls above. For this 2x2 -> 4x4 quarter-turn, no mapped source
        // coordinate lies on a half-integer rounding tie.
        let mut grid = planes(2, 2, 2, 2, 2, 2, 8, false);
        grid.subsample_x = 1;
        grid.subsample_y = 1;
        grid.full_range = true;
        grid.matrix = 1;
        grid.source_transfer = 6;
        grid.source_primaries = 1;
        grid.has_alpha = true;
        grid.alpha_stride = 2;
        grid.bytes = vec![
            64, 128, 192, 224, 96, 144, 208, 112, 180, 80, 100, 220, 64, 128, 192, 255,
        ]
        .into();
        let grid_output = upload_video_planes(
            &grid,
            4,
            4,
            1.0,
            90,
            time,
            16,
            false,
            false,
            false,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!((grid_output.width, grid_output.height), (4, 4));
        let sample_grid = |values: [f64; 4], x: f64, y: f64| {
            let base_x = x.floor() as i32;
            let base_y = y.floor() as i32;
            let fx = x - f64::from(base_x);
            let fy = y - f64::from(base_y);
            let at = |ix: i32, iy: i32| {
                let ix = ix.clamp(0, 1) as usize;
                let iy = iy.clamp(0, 1) as usize;
                values[iy * 2 + ix]
            };
            let top = at(base_x, base_y) * (1.0 - fx) + at(base_x + 1, base_y) * fx;
            let bottom = at(base_x, base_y + 1) * (1.0 - fx) + at(base_x + 1, base_y + 1) * fx;
            top * (1.0 - fy) + bottom * fy
        };
        for out_y in 0..4u32 {
            for out_x in 0..4u32 {
                let ox = (f64::from(out_x) + 0.5) * 2.0 / 4.0 - 0.5;
                let oy = (f64::from(out_y) + 0.5) * 2.0 / 4.0 - 0.5;
                let source_x = oy.round().clamp(0.0, 1.0) as usize;
                let source_y = (1.0 - ox).round().clamp(0.0, 1.0) as usize;
                let index = source_y * 2 + source_x;
                let expected_rgb = expected_709(
                    f64::from([64u32, 128, 192, 224][index]),
                    sample_grid([96.0, 144.0, 208.0, 112.0], oy, 1.0 - ox),
                    sample_grid([180.0, 80.0, 100.0, 220.0], oy, 1.0 - ox),
                    8,
                    true,
                );
                let alpha = [64u32, 128, 192, 255][index] as f32 / 255.0;
                let actual = grid_output.pixels[(out_y * 4 + out_x) as usize];
                assert_linear_pixel(actual, expected_rgb, alpha);
            }
        }

        // Numeric and analysis paths retain their preexisting encoded sample
        // domains for the same explicitly tagged BT.2020 source.
        fn expected_2020_encoded(
            y: u32,
            u: u32,
            v: u32,
            bits: u8,
            full: bool,
            output_max: f64,
        ) -> [f32; 3] {
            let max = ((1u64 << bits) - 1) as f64;
            let chroma_center = (1u64 << (bits - 1)) as f64;
            let scale = (1u64 << (bits - 8)) as f64;
            let (luma, cb, cr) = if full {
                (
                    y as f64 / max,
                    (u as f64 - chroma_center) / max,
                    (v as f64 - chroma_center) / max,
                )
            } else {
                (
                    (y as f64 - 16.0 * scale) / (219.0 * scale),
                    (u as f64 - 128.0 * scale) / (224.0 * scale),
                    (v as f64 - 128.0 * scale) / (224.0 * scale),
                )
            };
            let rgb = [
                luma + 1.4746 * cr,
                luma - 0.164553 * cb - 0.571353 * cr,
                luma + 1.8814 * cb,
            ];
            rgb.map(|value| {
                ((value.clamp(0.0, 1.0) * output_max + 0.5).floor() / output_max) as f32
            })
        }
        let mut non_709 = one_pixel(120, 90, 170, 8, true, false, false);
        non_709.matrix = 2;
        non_709.source_primaries = 2;
        let encoded_expected = expected_2020_encoded(120, 90, 170, 8, true, 255.0);
        let numeric = upload_video_planes(
            &non_709,
            1,
            1,
            1.0,
            0,
            time,
            16,
            false,
            true,
            false,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let analysis = upload_video_planes(
            &non_709,
            1,
            1,
            1.0,
            0,
            time,
            16,
            false,
            false,
            true,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        for channel in 0..3 {
            assert!((numeric[channel] - encoded_expected[channel]).abs() < 1e-5);
            assert!((analysis[channel] - encoded_expected[channel]).abs() < 1e-5);
        }
        assert_eq!(numeric[3], 1.0);
        assert_eq!(analysis[3], 1.0);

        // For >8-bit generic YUV, the numeric branch still emits RGB8 while
        // analysis emits 16-bit normalized RGB. Use a non-neutral 10-bit
        // vector so the two independently quantized outputs are distinguishable.
        let mut non_709_10 = one_pixel(480, 300, 700, 10, true, false, false);
        non_709_10.matrix = 2;
        non_709_10.source_primaries = 2;
        let numeric_10 = upload_video_planes(
            &non_709_10,
            1,
            1,
            1.0,
            0,
            time,
            16,
            false,
            true,
            false,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let analysis_10 = upload_video_planes(
            &non_709_10,
            1,
            1,
            1.0,
            0,
            time,
            16,
            false,
            false,
            true,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let numeric_10_expected = expected_2020_encoded(480, 300, 700, 10, true, 255.0);
        let analysis_10_expected = expected_2020_encoded(480, 300, 700, 10, true, 65535.0);
        for channel in 0..3 {
            assert!((numeric_10[channel] - numeric_10_expected[channel]).abs() < 1e-5);
            assert!((analysis_10[channel] - analysis_10_expected[channel]).abs() < 1e-5);
        }
        assert_eq!(numeric_10[3], 1.0);
        assert_eq!(analysis_10[3], 1.0);
        assert_ne!(numeric_10[..3], analysis_10[..3]);

        // Linear BT.2020 color is admitted only with explicit 32-bit HDR
        // working precision. Numeric/analysis above remain encoded regardless.
        assert!(require_hdr_working_mode(6, 2, 32, true, false, false).is_ok());
        for (depth, hdr) in [(8, true), (16, true), (32, false)] {
            let result = require_hdr_working_mode(6, 2, depth, hdr, false, false);
            let error = match result {
                Ok(_) => panic!("unsupported linear HDR mode must refuse"),
                Err(error) => error,
            };
            assert_eq!(error.code, "GPU_UNSUPPORTED");
        }
        let mut linear_2020 = non_709.clone();
        linear_2020.source_transfer = 6;
        let y_luma = 120.0f64 / 255.0;
        let cb = (90.0f64 - 128.0) / 255.0;
        let cr = (170.0f64 - 128.0) / 255.0;
        let kr = 0.2627f64;
        let kb = 0.0593f64;
        let kg = 1.0 - kr - kb;
        let encoded_2020 = [
            y_luma + 2.0 * (1.0 - kr) * cr,
            y_luma - 2.0 * kb * (1.0 - kb) / kg * cb - 2.0 * kr * (1.0 - kr) / kg * cr,
            y_luma + 2.0 * (1.0 - kb) * cb,
        ];
        let expected_2020_linear = hdr_reference_linear709(encoded_2020, 6);
        let actual_2020_linear = upload_video_planes(
            &linear_2020,
            1,
            1,
            1.0,
            0,
            time,
            32,
            true,
            false,
            false,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        for channel in 0..3 {
            assert!(
                (f64::from(actual_2020_linear[channel]) - expected_2020_linear[channel]).abs()
                    < 1.0e-5,
                "linear BT.2020 YUV channel {channel}: actual={} expected={}",
                actual_2020_linear[channel],
                expected_2020_linear[channel]
            );
        }
        assert_eq!(actual_2020_linear[3], 1.0);

        // First cache an admitted linear frame; malformed/mismatched primaries
        // must fail before a cache hit or another GPU submission.
        let valid = one_pixel(123, 90, 177, 8, true, false, false);
        let decoded = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Planar(Arc::new(valid.clone())),
            pts: time,
            full_size: [1, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "linear-bt709-cache-control".into(),
        };
        let cache_key = format!("linear-bt709-admitted-{}", std::process::id());
        let submissions_before = video_plane_submissions_for_test();
        upload_video_frame_cached(&cache_key, &decoded, 1, 1, time, 16, false, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let submissions_after = video_plane_submissions_for_test();
        let hits_after = video_frame_cache_hits_for_test();
        assert!(submissions_after > submissions_before);
        for (matrix, primary) in [(1, 0), (1, 2), (1, 7), (0, 1), (2, 1)] {
            let mut refused = valid.clone();
            refused.matrix = matrix;
            refused.source_primaries = primary;
            let decoded_refused = crate::media::DecodedVideoFrame {
                pixels: DecodedVideoPixels::Planar(Arc::new(refused)),
                ..decoded.clone()
            };
            let result = upload_video_frame_cached(
                &cache_key,
                &decoded_refused,
                1,
                1,
                time,
                16,
                false,
                &|| false,
            );
            let error = match result {
                Err(error) => error,
                Ok(_) => panic!("linear source with unsupported primaries must be refused"),
            };
            assert_eq!(error.code, "GPU_UNSUPPORTED");
            assert_eq!(video_plane_submissions_for_test(), submissions_after);
            assert_eq!(video_frame_cache_hits_for_test(), hits_after);
        }
    }

    fn pinned_cfr_interval_inputs() -> (std::path::PathBuf, Vec<u8>) {
        use std::path::{Path, PathBuf};

        fn bounded_file(path: &Path, max_bytes: u64) -> Vec<u8> {
            let metadata = std::fs::metadata(path).unwrap_or_else(|error| {
                panic!("cannot inspect pinned input {}: {error}", path.display())
            });
            assert!(metadata.is_file(), "pinned input must be a regular file");
            assert!(
                metadata.len() <= max_bytes,
                "pinned input exceeds its size bound"
            );
            std::fs::read(path).unwrap_or_else(|error| {
                panic!("cannot read pinned input {}: {error}", path.display())
            })
        }
        fn sha256_hex(bytes: &[u8]) -> String {
            crate::particle_bake::sha256(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        }

        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        let fixture = std::env::var_os("AFS_NV12_INTERVAL_CFR_FIXTURE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                project.join(
                    "out/gpu-development/20261027/video-actual-sample-identity-collector-v1-source/fixtures/sample-identity-30fps-untagged.mp4",
                )
            });
        let lower_control = std::env::var_os("AFS_NV12_INTERVAL_CFR_LOWER_RAW")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                project.join(
                    "out/gpu-development/20261027/video-actual-sample-identity-collector-v1-source/results/20261028T000135Z-27696/sample-identity-30fps-untagged-frame-yuv-fresh-near-half-pre-lower-14-of-30.raw",
                )
            });
        let fixture_bytes = bounded_file(&fixture, 2 * 1024 * 1024);
        assert_eq!(
            sha256_hex(&fixture_bytes),
            "4f0dca2e208ceeee304fb13310c282b06d0ddc33e42b001be81ab677f5e1e0e8",
            "test requires the pinned 30 fps yuv420p fixture"
        );
        let lower_bytes = bounded_file(&lower_control, 128 * 1024);
        assert_eq!(lower_bytes.len(), 86_400);
        assert_eq!(
            sha256_hex(&lower_bytes),
            "199ed0eb09fc7d0a38a9d784271649c1b7c229319459c8c2fdee35d412d15489",
            "test requires the retained AVFoundation lower-sample raw control"
        );
        (fixture, lower_bytes)
    }

    struct IntervalBenchmarkInput {
        profile: &'static str,
        fixture: std::path::PathBuf,
        fixture_sha256: &'static str,
        control_sha256: &'static str,
        control_manifest_sha256: Option<&'static str>,
        lower_bytes: Vec<u8>,
        width: u32,
        height: u32,
        y_stride: u32,
        chroma_stride: u32,
        chroma_height: u32,
        lower: crate::document::Time,
        upper: crate::document::Time,
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        crate::particle_bake::sha256(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn interval_benchmark_input(profile: &str) -> IntervalBenchmarkInput {
        use crate::document::Time;
        use std::path::{Path, PathBuf};

        fn read_bounded(path: &Path, max_bytes: u64) -> Vec<u8> {
            let metadata = std::fs::metadata(path)
                .unwrap_or_else(|error| panic!("cannot inspect pinned input: {error}"));
            assert!(metadata.is_file(), "pinned input must be a regular file");
            assert!(
                metadata.len() <= max_bytes,
                "pinned input exceeds its size bound"
            );
            std::fs::read(path).unwrap_or_else(|error| panic!("cannot read pinned input: {error}"))
        }

        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        let fixture_root = project.join(
            "out/gpu-development/20261028/video-nv12-interval-hd-uhd-fixtures-v1-source/fixtures",
        );
        let control_root = project.join(
            "out/gpu-development/20261028/video-nv12-interval-hd-uhd-native-controls-v1/controls-corrected",
        );
        let (
            fixture_name,
            fixture_sha256,
            manifest_name,
            manifest_sha256,
            raw_name,
            raw_sha256,
            width,
            height,
            chroma_height,
        ) = match profile {
            "hd" => (
                "nv12-cache-hd-30fps-3frames.mp4",
                "00382a233127abf85881d90097aebeb8c566640c07ec2c77ac94ab03d72432e2",
                "hd-control-manifest.json",
                "c6f273095389169da81dcf6b906b36a6122cf913e89ec5a7704db7c5e8b55fb1",
                "hd-lower-0.nv12",
                "08d6675f9ed2c67352feb27847646d95f3ba447cc2a6eae201e133641d0b10cd",
                1920,
                1080,
                540,
            ),
            "uhd" => (
                "nv12-cache-uhd-30fps-3frames.mp4",
                "2f05a4597e1c612ec11f4de374ac15e3bdd4e9cf4d06bbaf35b2bbe93c5471cf",
                "uhd-control-manifest.json",
                "4a004d0bd91bdf5ada1c4fb15f6a031244848c0dacd3501b1d77bd1c35be8608",
                "uhd-lower-0.nv12",
                "62629f3e34cfe6cdd76bf926227c3aaf1573cda5417e53c4da9ef70a85d8dc41",
                3840,
                2160,
                1080,
            ),
            _ => panic!("profile must be cfr320, hd, or uhd"),
        };
        let manifest_path = control_root.join(manifest_name);
        let supplied_manifest_path =
            std::env::var_os("AFS_NV12_INTERVAL_BENCHMARK_CONTROL_MANIFEST")
                .map(PathBuf::from)
                .expect("HD/UHD profile requires an explicit pinned control manifest path");
        assert_eq!(
            supplied_manifest_path
                .canonicalize()
                .expect("cannot resolve manifest path"),
            manifest_path
                .canonicalize()
                .expect("pinned manifest is missing"),
            "manifest path must be the reviewed per-profile control manifest"
        );
        let supplied_manifest_sha =
            std::env::var("AFS_NV12_INTERVAL_BENCHMARK_CONTROL_MANIFEST_SHA256")
                .expect("HD/UHD profile requires the explicit expected manifest SHA-256");
        assert_eq!(supplied_manifest_sha, manifest_sha256);
        let manifest_bytes = read_bounded(&manifest_path, 16 * 1024);
        assert_eq!(sha256_hex(&manifest_bytes), manifest_sha256);
        let manifest: serde_json::Value =
            serde_json::from_slice(&manifest_bytes).expect("pinned control manifest must be JSON");
        let manifest_keys: std::collections::BTreeSet<_> = manifest
            .as_object()
            .expect("control manifest must be a JSON object")
            .keys()
            .map(String::as_str)
            .collect();
        let expected_manifest_keys: std::collections::BTreeSet<&str> = [
            "chroma_height",
            "chroma_stride",
            "fixture_path",
            "fixture_sha256",
            "height",
            "pixel_format_fourcc",
            "plane_count",
            "profile",
            "pts",
            "raw_bytes",
            "raw_path",
            "raw_sha256",
            "schema",
            "upper_pts",
            "width",
            "y_stride",
        ]
        .into_iter()
        .collect();
        assert_eq!(
            manifest_keys, expected_manifest_keys,
            "manifest schema key set changed"
        );

        let fixture = fixture_root.join(fixture_name);
        let expected_fixture_path = fixture.canonicalize().expect("pinned fixture is missing");
        let fixture_path = manifest["fixture_path"]
            .as_str()
            .expect("manifest fixture_path must be a string");
        assert_eq!(
            Path::new(fixture_path)
                .canonicalize()
                .expect("cannot resolve manifest fixture"),
            expected_fixture_path,
            "manifest must identify the pinned codec fixture"
        );
        let fixture_bytes = read_bounded(&fixture, 1024 * 1024);
        assert_eq!(sha256_hex(&fixture_bytes), fixture_sha256);

        assert_eq!(
            manifest["schema"],
            "aetherflow.nv12-interval-lower-control.v1"
        );
        assert_eq!(manifest["profile"], profile);
        assert_eq!(manifest["fixture_sha256"], fixture_sha256);
        assert_eq!(manifest["width"].as_u64(), Some(u64::from(width)));
        assert_eq!(manifest["height"].as_u64(), Some(u64::from(height)));
        assert_eq!(manifest["pts"]["num"].as_i64(), Some(0));
        assert_eq!(manifest["pts"]["den"].as_i64(), Some(1));
        assert_eq!(manifest["upper_pts"]["num"].as_i64(), Some(1));
        assert_eq!(manifest["upper_pts"]["den"].as_i64(), Some(30));
        assert_eq!(manifest["plane_count"].as_u64(), Some(2));
        assert_eq!(manifest["pixel_format_fourcc"].as_u64(), Some(875_704_438));
        assert_eq!(manifest["y_stride"].as_u64(), Some(u64::from(width)));
        assert_eq!(manifest["chroma_stride"].as_u64(), Some(u64::from(width)));
        assert_eq!(
            manifest["chroma_height"].as_u64(),
            Some(u64::from(chroma_height))
        );

        let raw_path = control_root
            .parent()
            .expect("control packet must have parent")
            .join("raw")
            .join(raw_name);
        let expected_raw_path = raw_path
            .canonicalize()
            .expect("pinned raw control is missing");
        let manifest_raw_path = manifest["raw_path"]
            .as_str()
            .expect("manifest raw_path must be a string");
        assert_eq!(
            Path::new(manifest_raw_path)
                .canonicalize()
                .expect("cannot resolve raw control"),
            expected_raw_path,
            "manifest must identify the reviewed native NV12 control"
        );
        let expected_bytes = usize::try_from(width)
            .unwrap()
            .checked_mul(usize::try_from(height).unwrap())
            .and_then(|y| {
                usize::try_from(width)
                    .unwrap()
                    .checked_mul(usize::try_from(chroma_height).unwrap())
                    .and_then(|uv| y.checked_add(uv))
            })
            .expect("raw size arithmetic overflow");
        assert_eq!(manifest["raw_bytes"].as_u64(), Some(expected_bytes as u64));
        assert_eq!(manifest["raw_sha256"], raw_sha256);
        let lower_bytes = read_bounded(&raw_path, 16 * 1024 * 1024);
        assert_eq!(lower_bytes.len(), expected_bytes);
        assert_eq!(sha256_hex(&lower_bytes), raw_sha256);

        IntervalBenchmarkInput {
            profile: if profile == "hd" { "hd" } else { "uhd" },
            fixture,
            fixture_sha256,
            control_sha256: raw_sha256,
            control_manifest_sha256: Some(manifest_sha256),
            lower_bytes,
            width,
            height,
            y_stride: width,
            chroma_stride: width,
            chroma_height,
            lower: Time::new(0, 1).unwrap(),
            upper: Time::new(1, 30).unwrap(),
        }
    }

    #[test]
    #[ignore = "requires native GPU; validates linear BT.709 GBR/GBRAP samples, packed cache route, and encoded-mode compatibility"]
    fn native_linear_bt709_gbr_and_gbra_preserve_linear_samples() {
        fn expected_linear_component(code: u32, source_max: u32, alpha: u32) -> [f32; 2] {
            let sample = (f64::from(code) / f64::from(source_max)) as f32;
            let coverage = (f64::from(alpha) / f64::from(source_max)) as f32;
            [sample * coverage, coverage]
        }
        fn assert_identity_pixel(pixel: [f32; 4], rgb: [u32; 3], alpha: u32, max: u32) {
            for channel in 0..3 {
                let expected = expected_linear_component(rgb[channel], max, alpha);
                assert!((pixel[channel] - expected[0]).abs() < 1e-5);
                assert!((pixel[3] - expected[1]).abs() < 1e-5);
            }
        }

        let time = Time::new(0, 24).unwrap();
        // Padded GBRAP: G has its own first-plane stride, B/R use the shared
        // chroma stride, and alpha follows the three RGB planes. Matrix is
        // deliberately non-709 because it has no meaning for already-RGB GBR.
        let mut padded = planes(2, 2, 3, 4, 2, 2, 8, false);
        padded.subsample_x = 1;
        padded.subsample_y = 1;
        padded.planar_rgb = true;
        padded.full_range = true;
        padded.has_alpha = true;
        padded.alpha_stride = 3;
        padded.matrix = 2;
        padded.source_transfer = 6;
        padded.source_primaries = 1;
        padded.bytes = vec![
            20, 40, 0, 60, 80, 0, // G, stride 3
            100, 120, 0, 0, 140, 160, 0, 0, // B, stride 4
            180, 200, 0, 0, 220, 240, 0, 0, // R, stride 4
            128, 192, 0, 64, 255, 0, // A, stride 3
        ]
        .into();
        padded.validate().unwrap();
        let direct = upload_video_planes_probe(&padded, time, 0)
            .unwrap()
            .readback_image()
            .unwrap();
        let expected_rgb_alpha = [
            ([180, 20, 100], 128),
            ([200, 40, 120], 192),
            ([220, 60, 140], 64),
            ([240, 80, 160], 255),
        ];
        for (pixel, (rgb, alpha)) in direct.pixels.iter().copied().zip(expected_rgb_alpha) {
            assert_identity_pixel(pixel, rgb, alpha, 255);
        }

        // Exercise the ordinary cached color entrypoint, which must admit the
        // same validated source tuple as the direct diagnostic entrypoint.
        let decoded = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Planar(Arc::new(padded.clone())),
            pts: time,
            full_size: [2, 2],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [2, 2],
            decoder: "linear-bt709-gbrap-cache-control".into(),
        };
        let cache_key = format!("linear-bt709-gbrap-{}", std::process::id());
        let cached =
            upload_video_frame_cached(&cache_key, &decoded, 2, 2, time, 16, false, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
        for (pixel, (rgb, alpha)) in cached.pixels.iter().copied().zip(expected_rgb_alpha) {
            assert_identity_pixel(pixel, rgb, alpha, 255);
        }

        // Numeric material-map and analysis modes keep their existing encoded
        // output contract even when the source transfer is linear.
        let numeric = upload_video_planes(
            &padded,
            2,
            2,
            1.0,
            0,
            time,
            8,
            false,
            true,
            false,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        let analysis = upload_video_planes(
            &padded,
            2,
            2,
            1.0,
            0,
            time,
            8,
            false,
            false,
            true,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        for (index, (rgb, alpha)) in expected_rgb_alpha.into_iter().enumerate() {
            let n = numeric.pixels[index];
            let a = analysis.pixels[index];
            for channel in 0..3 {
                assert!((n[channel] - rgb[channel] as f32 / 255.0).abs() < 1e-5);
                assert!((a[channel] - rgb[channel] as f32 / 255.0).abs() < 1e-5);
            }
            assert_eq!(n[3], 1.0);
            assert!((a[3] - alpha as f32 / 255.0).abs() < 1e-5);
        }

        // 10-bit big-endian and MSB-aligned little-endian GBRAP are both
        // resized/rotated by the GPU and retain source-depth quantization.
        for (big_endian, msb_aligned, matrix, bytes) in [
            (
                true,
                false,
                0,
                vec![0x00, 0x80, 0x02, 0x00, 0x03, 0x84, 0x03, 0x00],
            ),
            (
                false,
                true,
                2,
                vec![0x00, 0x20, 0x00, 0x80, 0x00, 0xe1, 0x00, 0xc0],
            ),
        ] {
            let mut high = planes(1, 1, 2, 2, 1, 1, 10, false);
            high.subsample_x = 1;
            high.subsample_y = 1;
            high.planar_rgb = true;
            high.full_range = true;
            high.has_alpha = true;
            high.alpha_stride = 2;
            high.big_endian = big_endian;
            high.msb_aligned = msb_aligned;
            high.matrix = matrix;
            high.source_transfer = 6;
            high.source_primaries = 1;
            high.bytes = bytes.into();
            high.validate().unwrap();
            let resized = upload_video_planes(
                &high,
                3,
                2,
                1.0,
                90,
                time,
                16,
                false,
                false,
                false,
                0,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap();
            assert_eq!((resized.width, resized.height), (3, 2));
            for pixel in resized.pixels {
                assert_identity_pixel(pixel, [900, 128, 512], 768, 1023);
            }
        }

        // 16-bit big-endian GBRAP with independent padded strides covers the
        // full source-depth range and alpha channel in the linear route.
        let mut sixteen = planes(2, 1, 6, 6, 2, 1, 16, false);
        sixteen.subsample_x = 1;
        sixteen.subsample_y = 1;
        sixteen.planar_rgb = true;
        sixteen.full_range = true;
        sixteen.has_alpha = true;
        sixteen.alpha_stride = 6;
        sixteen.big_endian = true;
        sixteen.matrix = 0;
        sixteen.source_transfer = 6;
        sixteen.source_primaries = 1;
        sixteen.bytes = vec![
            0x40, 0x00, 0xc0, 0x00, 0xee, 0xee, // G
            0x20, 0x00, 0x60, 0x00, 0xee, 0xee, // B
            0x80, 0x00, 0xe0, 0x00, 0xee, 0xee, // R
            0x80, 0x00, 0xff, 0xff, 0xee, 0xee, // A
        ]
        .into();
        sixteen.validate().unwrap();
        let output = upload_video_planes_probe(&sixteen, time, 0)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_identity_pixel(output.pixels[0], [32768, 16384, 8192], 32768, 65535);
        assert_identity_pixel(output.pixels[1], [57344, 49152, 24576], 65535, 65535);

        // Primaries remain a hard requirement on the cached production route;
        // matrix values do not substitute for those explicit primaries.
        let submissions_after_valid = video_plane_submissions_for_test();
        let hits_after_valid = video_frame_cache_hits_for_test();
        for (matrix, primaries) in [(0, 0), (1, 2), (2, 7)] {
            let mut invalid = padded.clone();
            invalid.matrix = matrix;
            invalid.source_primaries = primaries;
            let invalid_decoded = crate::media::DecodedVideoFrame {
                pixels: DecodedVideoPixels::Planar(Arc::new(invalid.clone())),
                ..decoded.clone()
            };
            let error = match upload_video_frame_cached(
                &cache_key,
                &invalid_decoded,
                2,
                2,
                time,
                16,
                false,
                &|| false,
            ) {
                Err(error) => error,
                Ok(_) => panic!("linear GBR without BT.709 primaries must be refused"),
            };
            assert_eq!(error.code, "GPU_UNSUPPORTED");
            assert_eq!(video_plane_submissions_for_test(), submissions_after_valid);
            assert_eq!(video_frame_cache_hits_for_test(), hits_after_valid);
            let direct_error = match upload_video_planes_probe(&invalid, time, 0) {
                Err(error) => error,
                Ok(_) => panic!("direct linear GBR without BT.709 primaries must be refused"),
            };
            assert_eq!(direct_error.code, "GPU_UNSUPPORTED");
            assert_eq!(video_plane_submissions_for_test(), submissions_after_valid);
            assert_eq!(video_frame_cache_hits_for_test(), hits_after_valid);
        }
    }

    #[test]
    fn packed_color_transfer_policy_preserves_numeric_and_legacy_routes() {
        let raster = |transfer: u8, primaries: u8| DecodedRaster {
            source_color: None,
            width: 1,
            height: 1,
            channels: 3,
            sample_bits: 8,
            transfer_srgb: transfer != 6,
            source_transfer: transfer,
            source_primaries: primaries,
            channel_order: ChannelOrder::Native,
            alpha_mode: AlphaMode::Opaque,
            bytes: Arc::from([64u8, 128, 192]),
        };
        for transfer in 0..=3 {
            reject_unsupported_packed_color_transfer(&raster(transfer, 0), false, false).unwrap();
        }
        assert!(reject_unsupported_packed_color_transfer(&raster(6, 1), false, false).is_ok());
        let mut inconsistent = raster(6, 1);
        inconsistent.transfer_srgb = true;
        assert_eq!(
            reject_unsupported_packed_color_transfer(&inconsistent, false, false)
                .unwrap_err()
                .code,
            "GPU_UNSUPPORTED"
        );
        for (transfer, primaries) in [(4, 1), (5, 1), (6, 0), (6, 7), (7, 1)] {
            let result = reject_unsupported_packed_color_transfer(
                &raster(transfer, primaries),
                false,
                false,
            );
            let error = match result {
                Err(error) => error,
                Ok(_) => panic!("HDR legacy thumbnail must be refused before cache lookup"),
            };
            assert_eq!(error.code, "GPU_UNSUPPORTED");
            reject_unsupported_packed_color_transfer(&raster(transfer, primaries), true, false)
                .unwrap();
            reject_unsupported_packed_color_transfer(&raster(transfer, primaries), false, true)
                .unwrap();
        }
        assert!(!raster(6, 1).transfer_srgb);
        for transfer in [4, 5, 6] {
            assert!(
                reject_unsupported_packed_color_transfer(&raster(transfer, 2), false, false)
                    .is_ok()
            );
            assert!(require_hdr_working_mode(transfer, 2, 32, true, false, false).is_ok());
            assert!(require_hdr_working_mode(transfer, 2, 16, true, false, false).is_err());
            assert!(require_hdr_working_mode(transfer, 2, 32, false, false, false).is_err());
        }
        for invalid in [
            DecodedRaster {
                source_transfer: 8,
                ..raster(0, 0)
            },
            DecodedRaster {
                source_primaries: 4,
                ..raster(0, 0)
            },
        ] {
            assert_eq!(
                validate_packed_color_tags(&invalid).unwrap_err().code,
                "UNSUPPORTED_MEDIA_FORMAT"
            );
            assert_eq!(
                reject_unsupported_packed_color_transfer(&invalid, true, false)
                    .unwrap_err()
                    .code,
                "UNSUPPORTED_MEDIA_FORMAT"
            );
            assert_eq!(
                reject_unsupported_packed_color_transfer(&invalid, false, true)
                    .unwrap_err()
                    .code,
                "UNSUPPORTED_MEDIA_FORMAT"
            );
        }
        let unsupported = raster(7, 1);
        let direct = upload_decoded_with_thumbnail_policy_rotation_cancelable(
            &unsupported,
            1,
            1,
            Time::new(0, 1).unwrap(),
            8,
            false,
            false,
            0,
            false,
            false,
            &|| false,
            false,
        );
        match direct {
            Err(error) => assert_eq!(error.code, "GPU_UNSUPPORTED"),
            Ok(_) => panic!("direct packed color upload must enforce tagged transfer policy"),
        }
        let mut inconsistent = raster(6, 1);
        inconsistent.transfer_srgb = true;
        let direct = upload_decoded_with_thumbnail_policy_rotation_cancelable(
            &inconsistent,
            1,
            1,
            Time::new(0, 1).unwrap(),
            8,
            false,
            false,
            0,
            false,
            false,
            &|| false,
            false,
        );
        match direct {
            Err(error) => assert_eq!(error.code, "GPU_UNSUPPORTED"),
            Ok(_) => panic!("linear transfer/sRGB flag contradiction must fail before GPU use"),
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks linear BT.709 packed RGB conversion, metadata cache identity, and numeric bypass"]
    fn native_linear_bt709_packed_rgb_uses_identity_transfer() {
        fn decoded(raster: DecodedRaster) -> crate::media::DecodedVideoFrame {
            let extent = [raster.width, raster.height];
            crate::media::DecodedVideoFrame {
                pixels: DecodedVideoPixels::Packed(Arc::new(raster)),
                pts: Time::new(0, 1).unwrap(),
                full_size: extent,
                pixel_aspect: 1.0,
                rotation_degrees: 0,
                display_size: extent,
                decoder: "ffmpeg-fallback-synthetic-linear-bt709".into(),
            }
        }
        fn assert_pixel(pixel: [f32; 4], rgb: [u32; 3], max: u32, alpha: u32) {
            let coverage = f64::from(alpha) / f64::from(max);
            for channel in 0..3 {
                let expected = (f64::from(rgb[channel]) / f64::from(max) * coverage) as f32;
                assert!((pixel[channel] - expected).abs() < 1e-5);
            }
            assert!((pixel[3] - coverage as f32).abs() < 1e-5);
        }
        fn raster(
            bytes: Vec<u8>,
            sample_bits: u32,
            channel_order: ChannelOrder,
            alpha_mode: AlphaMode,
        ) -> DecodedRaster {
            let mut raster = DecodedRaster::from_packed(
                1,
                1,
                if matches!(channel_order, ChannelOrder::Bgra)
                    || matches!(alpha_mode, AlphaMode::Straight | AlphaMode::Premultiplied)
                {
                    4
                } else {
                    3
                },
                sample_bits,
                false,
                channel_order,
                alpha_mode,
                bytes,
            )
            .unwrap();
            raster.source_transfer = 6;
            raster.source_primaries = 1;
            raster
        }
        let cases = [
            (
                raster(
                    vec![64, 128, 192, 128],
                    8,
                    ChannelOrder::Native,
                    AlphaMode::Straight,
                ),
                [64, 128, 192],
                255,
                128,
            ),
            (
                raster(
                    vec![192, 128, 64, 255],
                    8,
                    ChannelOrder::Bgra,
                    AlphaMode::Straight,
                ),
                [64, 128, 192],
                255,
                255,
            ),
            (
                raster(
                    vec![0x00, 0x40, 0x00, 0x80, 0x00, 0xc0, 0x00, 0x80],
                    16,
                    ChannelOrder::Native,
                    AlphaMode::Straight,
                ),
                [0x4000, 0x8000, 0xc000],
                65535,
                0x8000,
            ),
        ];
        for (index, (raster, rgb, max, alpha)) in cases.into_iter().enumerate() {
            let time = Time::new(0, 1).unwrap();
            let frame = decoded(raster);
            let actual = upload_video_frame_cached(
                &format!("linear-packed-native-{index}-{}", std::process::id()),
                &frame,
                1,
                1,
                time,
                16,
                false,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels[0];
            assert_pixel(actual, rgb, max, alpha);
        }

        let time = Time::new(0, 1).unwrap();
        // The admitted path must preserve channel order and premultiplied-alpha
        // semantics, including transparent black, for packed byte inputs.
        for (case_index, (bytes, order, alpha_mode, expected)) in [
            (
                vec![12, 80, 170],
                ChannelOrder::Bgr,
                AlphaMode::Opaque,
                [170.0 / 255.0, 80.0 / 255.0, 12.0 / 255.0, 1.0],
            ),
            (
                vec![32, 64, 96, 128],
                ChannelOrder::Native,
                AlphaMode::Premultiplied,
                [32.0 / 255.0, 64.0 / 255.0, 96.0 / 255.0, 128.0 / 255.0],
            ),
            (
                vec![240, 127, 9, 0],
                ChannelOrder::Native,
                AlphaMode::Premultiplied,
                [0.0, 0.0, 0.0, 0.0],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let frame = decoded(raster(bytes, 8, order, alpha_mode));
            let actual = upload_video_frame_cached(
                &format!("linear-packed-layout-{case_index}-{}", std::process::id()),
                &frame,
                1,
                1,
                time,
                16,
                false,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels[0];
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 1e-5,
                    "packed layout case {case_index}, channel {channel}: actual={} expected={}",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        // Non-neutral 2x2 source, clockwise rotation, and 3x3 resize exercise
        // source mapping and interpolation independently of the transfer oracle.
        let mut rotated_raster = DecodedRaster::from_packed(
            2,
            2,
            4,
            8,
            false,
            ChannelOrder::Native,
            AlphaMode::Straight,
            vec![
                16, 48, 96, 255, 80, 112, 144, 255, 160, 176, 208, 255, 224, 240, 32, 255,
            ],
        )
        .unwrap();
        rotated_raster.source_transfer = 6;
        rotated_raster.source_primaries = 1;
        let mut rotated_frame = decoded(rotated_raster);
        rotated_frame.rotation_degrees = 90;
        let rotated = upload_video_frame_cached(
            &format!("linear-packed-rotate-resize-{}", std::process::id()),
            &rotated_frame,
            3,
            3,
            time,
            16,
            false,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!((rotated.width, rotated.height), (3, 3));
        let source = [
            [16.0, 48.0, 96.0],
            [80.0, 112.0, 144.0],
            [160.0, 176.0, 208.0],
            [224.0, 240.0, 32.0],
        ];
        let at = |x: i32, y: i32| -> [f64; 4] {
            let sx = y.clamp(0, 1) as usize;
            let sy = (1 - x.clamp(0, 1)) as usize;
            let rgb = source[sy * 2 + sx];
            [rgb[0] / 255.0, rgb[1] / 255.0, rgb[2] / 255.0, 1.0]
        };
        for y in 0..3 {
            for x in 0..3 {
                let source_x = (f64::from(x) + 0.5) * (2.0 / 3.0) - 0.5;
                let source_y = (f64::from(y) + 0.5) * (2.0 / 3.0) - 0.5;
                let x0 = source_x.floor() as i32;
                let y0 = source_y.floor() as i32;
                let fx = source_x - f64::from(x0);
                let fy = source_y - f64::from(y0);
                let a = at(x0, y0);
                let b = at(x0 + 1, y0);
                let c = at(x0, y0 + 1);
                let d = at(x0 + 1, y0 + 1);
                let actual = rotated.pixels[(y * 3 + x) as usize];
                for channel in 0..4 {
                    let top = a[channel] * (1.0 - fx) + b[channel] * fx;
                    let bottom = c[channel] * (1.0 - fx) + d[channel] * fx;
                    let expected = (top * (1.0 - fy) + bottom * fy) as f32;
                    assert!((actual[channel] - expected).abs() < 1e-5);
                }
            }
        }

        // Packed f32 stays linear and retains finite negative/headroom RGB.
        let float_bytes = [-0.25f32, 0.4, 1.5, 0.5]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let mut float_raster = DecodedRaster::from_packed(
            1,
            1,
            4,
            32,
            false,
            ChannelOrder::Native,
            AlphaMode::Straight,
            float_bytes,
        )
        .unwrap();
        float_raster.source_transfer = 6;
        float_raster.source_primaries = 1;
        let float_frame = decoded(float_raster);
        let float_output = upload_video_frame_cached(
            &format!("linear-packed-f32-{}", std::process::id()),
            &float_frame,
            1,
            1,
            time,
            32,
            true,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        assert_eq!(float_output, [-0.125, 0.2, 0.75, 0.5]);

        let fixture =
            crate::media::gpu_video_source_tests::generated_linear_rgb24_fixture().unwrap();
        let (ffmpeg_frame, _) =
            crate::media::decode_gpu_video_source_forced_ffmpeg_test(&fixture.video, time, &|| {
                false
            })
            .unwrap();
        let DecodedVideoPixels::Packed(ffmpeg_raster) = &ffmpeg_frame.pixels else {
            panic!("linear RGB24 FFprobe fixture must use the packed fallback route");
        };
        assert_eq!((ffmpeg_raster.width, ffmpeg_raster.height), (2, 2));
        assert_eq!(ffmpeg_raster.source_transfer, 6);
        assert_eq!(ffmpeg_raster.source_primaries, 1);
        assert!(!ffmpeg_raster.transfer_srgb);
        let ffmpeg_output = upload_video_frame_cached(
            &format!("linear-packed-ffprobe-{}", std::process::id()),
            &ffmpeg_frame,
            2,
            2,
            time,
            16,
            false,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        let fixture_codes = [
            [16u32, 64, 128],
            [96, 32, 224],
            [180, 144, 48],
            [240, 200, 80],
        ];
        for (pixel, codes) in ffmpeg_output.pixels.iter().zip(fixture_codes) {
            for channel in 0..3 {
                let expected = (f64::from(codes[channel]) / 255.0) as f32;
                assert!((pixel[channel] - expected).abs() < 1e-5);
            }
            assert_eq!(pixel[3], 1.0);
        }

        let time = Time::new(0, 1).unwrap();
        let cache_key = format!("linear-packed-metadata-cache-{}", std::process::id());
        let mut linear = raster(
            vec![64, 128, 192, 255],
            8,
            ChannelOrder::Native,
            AlphaMode::Straight,
        );
        let linear_frame = decoded(linear.clone());
        let first =
            upload_video_frame_cached(&cache_key, &linear_frame, 1, 1, time, 16, false, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
        let cache_hits = video_frame_cache_hits_for_test();
        let repeated =
            upload_video_frame_cached(&cache_key, &linear_frame, 1, 1, time, 16, false, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
        assert_eq!(video_frame_cache_hits_for_test(), cache_hits + 1);
        assert_eq!(first, repeated);
        let hits_after_repeat = video_frame_cache_hits_for_test();
        linear.source_transfer = 1;
        linear.transfer_srgb = true;
        let legacy_frame = decoded(linear);
        let second =
            upload_video_frame_cached(&cache_key, &legacy_frame, 1, 1, time, 16, false, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
        assert_eq!(video_frame_cache_hits_for_test(), hits_after_repeat);
        for (channel, code) in [64.0f64, 128.0, 192.0].into_iter().enumerate() {
            let encoded = code / 255.0;
            let expected = if encoded <= 0.04045 {
                encoded / 12.92
            } else {
                ((encoded + 0.055) / 1.055).powf(2.4)
            } as f32;
            assert!((second[channel] - expected).abs() < 1e-5);
        }
        assert_ne!(first[..3], second[..3]);

        let generic_key = format!("packed-generic-color-guard-{}", std::process::id());
        let generic_linear = upload_decoded_cached(
            &generic_key,
            linear_frame.packed_raster().unwrap().as_ref(),
            1,
            1,
            time,
            16,
            false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let generic_sdr = raster(
            vec![64, 128, 192, 255],
            8,
            ChannelOrder::Native,
            AlphaMode::Straight,
        );
        let mut generic_sdr = generic_sdr;
        generic_sdr.source_transfer = 1;
        generic_sdr.source_primaries = 0;
        generic_sdr.transfer_srgb = true;
        let generic_sdr_pixel =
            upload_decoded_cached(&generic_key, &generic_sdr, 1, 1, time, 16, false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
        assert_ne!(generic_linear[..3], generic_sdr_pixel[..3]);
        let mut generic_other_primaries = generic_sdr.clone();
        generic_other_primaries.source_primaries = 1;
        upload_decoded_cached(
            &generic_key,
            &generic_other_primaries,
            1,
            1,
            time,
            16,
            false,
        )
        .unwrap();
        let generic_entries = FRAME_CACHE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .iter()
            .filter(|(key, _, _)| key.starts_with(&generic_key))
            .count();
        assert_eq!(
            generic_entries, 3,
            "both transfer and primaries split cache identity"
        );
        let generic_invalid = {
            let mut invalid = raster(
                vec![64, 128, 192, 255],
                8,
                ChannelOrder::Native,
                AlphaMode::Straight,
            );
            invalid.source_transfer = 4;
            invalid
        };
        let generic_invalid_error =
            match upload_decoded_cached(&generic_key, &generic_invalid, 1, 1, time, 16, false) {
                Err(error) => error,
                Ok(_) => panic!("unsupported transfer must be refused before generic cache lookup"),
            };
        assert_eq!(generic_invalid_error.code, "GPU_UNSUPPORTED");
        let generic_contradiction = {
            let mut invalid = raster(
                vec![64, 128, 192, 255],
                8,
                ChannelOrder::Native,
                AlphaMode::Straight,
            );
            invalid.transfer_srgb = true;
            invalid
        };
        let generic_contradiction_error = match upload_decoded_cached(
            &generic_key,
            &generic_contradiction,
            1,
            1,
            time,
            16,
            false,
        ) {
            Err(error) => error,
            Ok(_) => {
                panic!("contradictory transfer flag must be refused before generic cache lookup")
            }
        };
        assert_eq!(generic_contradiction_error.code, "GPU_UNSUPPORTED");

        let invalid_frame = {
            let mut invalid = raster(
                vec![64, 128, 192, 255],
                8,
                ChannelOrder::Native,
                AlphaMode::Straight,
            );
            invalid.source_transfer = 4;
            decoded(invalid)
        };
        let invalid_error = match upload_video_frame_cached(
            &cache_key,
            &invalid_frame,
            1,
            1,
            time,
            16,
            false,
            &|| false,
        ) {
            Err(error) => error,
            Ok(_) => panic!("unsupported packed color transfer must not reuse a valid cache entry"),
        };
        assert_eq!(invalid_error.code, "GPU_UNSUPPORTED");
        assert_eq!(video_frame_cache_hits_for_test(), hits_after_repeat);

        let mut numeric = raster(
            vec![64, 128, 192],
            8,
            ChannelOrder::Native,
            AlphaMode::Opaque,
        );
        numeric.source_transfer = 4;
        numeric.transfer_srgb = true;
        let numeric_frame = decoded(numeric);
        let encoded = upload_video_frame_numeric_cached(
            &format!("packed-numeric-transfer-bypass-{}", std::process::id()),
            &numeric_frame,
            1,
            1,
            time,
            8,
            false,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        for (channel, code) in [64u32, 128, 192].into_iter().enumerate() {
            assert!((encoded[channel] - code as f32 / 255.0).abs() < 1e-5);
        }
        assert_eq!(encoded[3], 1.0);

        let analysis_cache_key = format!("packed-analysis-transfer-{}", std::process::id());
        for (transfer, transfer_srgb) in [(6u8, false), (4u8, true)] {
            let mut source = raster(
                vec![64, 128, 192, 128],
                8,
                ChannelOrder::Native,
                AlphaMode::Straight,
            );
            source.source_transfer = transfer;
            source.transfer_srgb = transfer_srgb;
            let analysis_source = decoded(source);
            let analysis = upload_video_frame_analysis_cached(
                &analysis_cache_key,
                &analysis_source,
                1,
                1,
                time,
                16,
                false,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels[0];
            let alpha = 128.0f64 / 255.0;
            for (channel, code) in [64.0f64, 128.0, 192.0].into_iter().enumerate() {
                let expected = (code / 255.0) as f32;
                assert!((analysis[channel] - expected).abs() < 1e-5);
            }
            assert!((analysis[3] - alpha as f32).abs() < 1e-5);
        }
        let analysis_entries = FRAME_CACHE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .iter()
            .filter(|(key, _, _)| key.starts_with(&analysis_cache_key))
            .count();
        assert_eq!(
            analysis_entries, 2,
            "analysis cache identity includes transfer"
        );
    }

    #[test]
    #[ignore = "requires native GPU; checks tagged PQ/HLG/BT.2020 conversion into linear 32-bit working RGB"]
    fn native_bt2020_hdr_uploads_use_extended_linear_working_values() {
        fn decoded(raster: DecodedRaster) -> crate::media::DecodedVideoFrame {
            let extent = [raster.width, raster.height];
            crate::media::DecodedVideoFrame {
                pixels: DecodedVideoPixels::Packed(Arc::new(raster)),
                pts: Time::new(0, 1).unwrap(),
                full_size: extent,
                pixel_aspect: 1.0,
                rotation_degrees: 0,
                display_size: extent,
                decoder: "synthetic-tagged-bt2020-hdr".into(),
            }
        }
        let check = |actual: [f32; 4], expected: [f64; 4], context: &str| {
            assert!(
                actual.into_iter().all(f32::is_finite),
                "{context}: nonfinite output {actual:?}"
            );
            for (channel, (actual, expected)) in
                actual[..3].iter().zip(expected[..3].iter()).enumerate()
            {
                let expected = *expected as f32;
                let tolerance = 1.0e-5 + expected.abs() * 1.0e-4;
                assert!(
                    (*actual - expected).abs() <= tolerance,
                    "{context}, RGB channel {channel}: actual={actual} expected={expected} tolerance={tolerance}",
                );
            }
            assert!(
                (actual[3] - expected[3] as f32).abs() <= 1.0e-7,
                "{context}, alpha: actual={} expected={}",
                actual[3],
                expected[3]
            );
        };
        let time = Time::new(0, 1).unwrap();
        for (index, (transfer, rgb, alpha)) in [
            (4u8, [168u8, 168, 168], 255u8),
            (5u8, [191u8, 128, 240], 128u8),
        ]
        .into_iter()
        .enumerate()
        {
            let mut raster = DecodedRaster::from_packed(
                1,
                1,
                4,
                8,
                transfer != 6,
                ChannelOrder::Native,
                AlphaMode::Straight,
                vec![rgb[0], rgb[1], rgb[2], alpha],
            )
            .unwrap();
            raster.source_transfer = transfer;
            raster.source_primaries = 2;
            let frame = decoded(raster);
            let actual = upload_video_frame_cached(
                &format!("native-bt2020-hdr-packed-{index}-{}", std::process::id()),
                &frame,
                1,
                1,
                time,
                32,
                true,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels[0];
            let alpha_f64 = f64::from(alpha) / 255.0;
            let linear = hdr_reference_linear709(rgb.map(|code| f64::from(code) / 255.0), transfer);
            check(
                actual,
                [
                    linear[0] * alpha_f64,
                    linear[1] * alpha_f64,
                    linear[2] * alpha_f64,
                    alpha_f64,
                ],
                "packed HDR",
            );
        }

        // Explicit BT.2020 linear packed RGB applies primaries conversion but
        // does not apply an EOTF or clamp negative/headroom working values.
        let mut linear_raster = DecodedRaster::from_packed(
            1,
            1,
            4,
            32,
            false,
            ChannelOrder::Native,
            AlphaMode::Straight,
            [-0.25f32, 0.4, 1.5, 0.5]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect(),
        )
        .unwrap();
        linear_raster.source_transfer = 6;
        linear_raster.source_primaries = 2;
        let actual = upload_video_frame_cached(
            &format!("native-bt2020-linear-hdr-packed-{}", std::process::id()),
            &decoded(linear_raster),
            1,
            1,
            time,
            32,
            true,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let linear = hdr_reference_linear709([-0.25, 0.4, 1.5], 6);
        check(
            actual,
            [linear[0] * 0.5, linear[1] * 0.5, linear[2] * 0.5, 0.5],
            "BT.2020 linear headroom",
        );

        // The same linear transform also preserves channel asymmetry through
        // the production rotation/resample route and straight-alpha packing.
        let rotated_source = [
            [0.25f32, 0.50, 0.75, 0.25],
            [1.50f32, -0.50, 1.25, 0.75],
            [0.75f32, 1.25, -0.25, 0.50],
            [-0.50f32, 0.25, 1.50, 1.0],
        ];
        let rotated_bytes = rotated_source
            .into_iter()
            .flatten()
            .flat_map(f32::to_le_bytes)
            .collect();
        let mut rotated = DecodedRaster::from_packed(
            2,
            2,
            4,
            32,
            false,
            ChannelOrder::Native,
            AlphaMode::Straight,
            rotated_bytes,
        )
        .unwrap();
        rotated.source_transfer = 6;
        rotated.source_primaries = 2;
        let rotated_frame = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Packed(Arc::new(rotated)),
            pts: time,
            full_size: [2, 2],
            pixel_aspect: 1.0,
            rotation_degrees: 90,
            display_size: [2, 2],
            decoder: "ffmpeg-fallback-synthetic-bt2020-linear-rotated".into(),
        };
        let rotated_output = upload_video_frame_cached(
            &format!("native-bt2020-linear-rotated-{}", std::process::id()),
            &rotated_frame,
            2,
            2,
            time,
            32,
            true,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!((rotated_output.width, rotated_output.height), (2, 2));
        for (pixel, source_index) in rotated_output.pixels.iter().zip([2usize, 0, 3, 1]) {
            let encoded = rotated_source[source_index].map(f64::from);
            let converted = hdr_reference_linear709([encoded[0], encoded[1], encoded[2]], 6);
            let alpha = encoded[3];
            check(
                *pixel,
                [
                    converted[0] * alpha,
                    converted[1] * alpha,
                    converted[2] * alpha,
                    alpha,
                ],
                "rotated BT.2020 linear packed",
            );
        }

        // Planar GBR has no YCbCr matrix; its samples are already encoded RGB.
        let mut gbr = planes(1, 1, 1, 1, 1, 1, 8, false);
        gbr.subsample_x = 1;
        gbr.subsample_y = 1;
        gbr.planar_rgb = true;
        gbr.full_range = true;
        gbr.matrix = 0;
        gbr.source_transfer = 5;
        gbr.source_primaries = 2;
        gbr.bytes = vec![128, 64, 200].into(); // G, B, R plane order
        let decoded_gbr = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Planar(Arc::new(gbr)),
            pts: time,
            full_size: [1, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "synthetic-bt2020-hlg-gbr".into(),
        };
        let actual = upload_video_frame_cached(
            &format!("native-bt2020-hlg-gbr-{}", std::process::id()),
            &decoded_gbr,
            1,
            1,
            time,
            32,
            true,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let expected = hdr_reference_linear709([200.0 / 255.0, 128.0 / 255.0, 64.0 / 255.0], 5);
        check(
            actual,
            [expected[0], expected[1], expected[2], 1.0],
            "BT.2020 HLG GBR",
        );

        // High-depth GBRAP uses source-depth codes, while its HDR conversion
        // still carries fractional alpha and the BT.2020 primaries transform.
        let mut gbr10 = planes(1, 1, 2, 2, 1, 1, 10, false);
        gbr10.subsample_x = 1;
        gbr10.subsample_y = 1;
        gbr10.planar_rgb = true;
        gbr10.full_range = true;
        gbr10.has_alpha = true;
        gbr10.alpha_stride = 2;
        gbr10.matrix = 0;
        gbr10.source_transfer = 5;
        gbr10.source_primaries = 2;
        gbr10.bytes = [512u16, 256, 768, 513]
            .into_iter()
            .flat_map(|code| (code << 6).to_le_bytes())
            .collect::<Vec<_>>()
            .into();
        let gbr10_frame = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Planar(Arc::new(gbr10)),
            pts: time,
            full_size: [1, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "synthetic-bt2020-hlg-gbrap10".into(),
        };
        let gbr10_output = upload_video_frame_cached(
            &format!("native-bt2020-hlg-gbrap10-{}", std::process::id()),
            &gbr10_frame,
            1,
            1,
            time,
            32,
            true,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let gbr10_expected =
            hdr_reference_linear709([768.0 / 1023.0, 512.0 / 1023.0, 256.0 / 1023.0], 5);
        let alpha10 = 513.0 / 1023.0;
        check(
            gbr10_output,
            [
                gbr10_expected[0] * alpha10,
                gbr10_expected[1] * alpha10,
                gbr10_expected[2] * alpha10,
                alpha10,
            ],
            "10-bit BT.2020 HLG GBRAP",
        );

        // A 4:4:4 YCbCr PQ sample exercises matrix reconstruction before the
        // transfer and gamut conversion, with its independent f64 code oracle.
        let y = 140u8;
        let u = 90u8;
        let v = 180u8;
        let y_luma = f64::from(y) / 255.0;
        let cb = (f64::from(u) - 128.0) / 255.0;
        let cr = (f64::from(v) - 128.0) / 255.0;
        let kr = 0.2627;
        let kb = 0.0593;
        let kg = 1.0 - kr - kb;
        let encoded = [
            y_luma + 2.0 * (1.0 - kr) * cr,
            y_luma - 2.0 * kb * (1.0 - kb) / kg * cb - 2.0 * kr * (1.0 - kr) / kg * cr,
            y_luma + 2.0 * (1.0 - kb) * cb,
        ];
        let mut yuv = planes(1, 1, 1, 1, 1, 1, 8, false);
        yuv.subsample_x = 1;
        yuv.subsample_y = 1;
        yuv.full_range = true;
        yuv.matrix = 2;
        yuv.source_transfer = 4;
        yuv.source_primaries = 2;
        yuv.bytes = vec![y, u, v].into();
        let decoded_yuv = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Planar(Arc::new(yuv)),
            pts: time,
            full_size: [1, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "synthetic-bt2020-pq-yuv444".into(),
        };
        let actual = upload_video_frame_cached(
            &format!("native-bt2020-pq-yuv444-{}", std::process::id()),
            &decoded_yuv,
            1,
            1,
            time,
            32,
            true,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let expected = hdr_reference_linear709(encoded, 4);
        check(
            actual,
            [expected[0], expected[1], expected[2], 1.0],
            "BT.2020 PQ YUV",
        );

        // Cover both limited and full range above 8-bit. The 10-bit samples
        // are MSB-aligned in 16-bit storage; alpha is independently encoded.
        // Numeric and analysis uploads deliberately retain their encoded
        // sample interpretation even when the source carries HDR tags.
        let mut tagged_data = DecodedRaster::from_packed(
            1,
            1,
            4,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Straight,
            vec![64, 128, 192, 128],
        )
        .unwrap();
        tagged_data.source_transfer = 4;
        tagged_data.source_primaries = 2;
        let numeric = upload_decoded_with_thumbnail_policy_rotation_cancelable(
            &tagged_data,
            1,
            1,
            time,
            8,
            false,
            false,
            0,
            true,
            false,
            &|| false,
            false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        for (actual_channel, code) in numeric[..3].iter().zip([64.0f32, 128.0, 192.0]) {
            assert!((*actual_channel - code / 255.0).abs() < 1e-5);
        }
        assert_eq!(numeric[3], 1.0);
        let analysis = upload_decoded_with_thumbnail_policy_rotation_cancelable(
            &tagged_data,
            1,
            1,
            time,
            8,
            false,
            false,
            0,
            false,
            true,
            &|| false,
            false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        for (actual_channel, code) in analysis[..3].iter().zip([64.0f32, 128.0, 192.0]) {
            assert!((*actual_channel - code / 255.0).abs() < 1e-5);
        }
        assert!((analysis[3] - 128.0 / 255.0).abs() < 1e-5);

        // Color cache identity includes the transfer tag for the same caller
        // key and timestamp; the three outputs must be independently converted.
        let hdr_cache_key = format!("native-hdr-transfer-cache-{}", std::process::id());
        let hdr_cache_hits_before = video_frame_cache_hits_for_test();
        let cache_source = [191.0 / 255.0, 128.0 / 255.0, 240.0 / 255.0];
        for transfer in [4u8, 5, 6] {
            let mut cache_raster = DecodedRaster::from_packed(
                1,
                1,
                4,
                8,
                transfer != 6,
                ChannelOrder::Native,
                AlphaMode::Straight,
                vec![191, 128, 240, 192],
            )
            .unwrap();
            cache_raster.source_transfer = transfer;
            cache_raster.source_primaries = 2;
            let cached_frame = decoded(cache_raster);
            let output = upload_video_frame_cached(
                &hdr_cache_key,
                &cached_frame,
                1,
                1,
                time,
                32,
                true,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels[0];
            let alpha = 192.0 / 255.0;
            let linear = hdr_reference_linear709(cache_source, transfer);
            check(
                output,
                [
                    linear[0] * alpha,
                    linear[1] * alpha,
                    linear[2] * alpha,
                    alpha,
                ],
                "transfer-separated HDR cache output",
            );
        }
        let cache_hits_after_misses = video_frame_cache_hits_for_test();
        assert_eq!(cache_hits_after_misses, hdr_cache_hits_before);
        let mut repeated_raster = DecodedRaster::from_packed(
            1,
            1,
            4,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Straight,
            vec![191, 128, 240, 192],
        )
        .unwrap();
        repeated_raster.source_transfer = 4;
        repeated_raster.source_primaries = 2;
        let repeated = upload_video_frame_cached(
            &hdr_cache_key,
            &decoded(repeated_raster),
            1,
            1,
            time,
            32,
            true,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let repeated_linear = hdr_reference_linear709(cache_source, 4);
        let repeated_alpha = 192.0 / 255.0;
        check(
            repeated,
            [
                repeated_linear[0] * repeated_alpha,
                repeated_linear[1] * repeated_alpha,
                repeated_linear[2] * repeated_alpha,
                repeated_alpha,
            ],
            "repeated PQ cache output",
        );
        assert_eq!(
            video_frame_cache_hits_for_test(),
            cache_hits_after_misses + 1
        );
        let hdr_cache_entries = FRAME_CACHE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .iter()
            .filter(|(key, _, _)| key.starts_with(&hdr_cache_key))
            .count();
        assert_eq!(
            hdr_cache_entries, 3,
            "transfer metadata separates cache entries"
        );

        for (full_range, y_code, u_code, v_code, alpha_code) in [
            (false, 512u16, 560u16, 470u16, 640u16),
            (true, 512u16, 560u16, 470u16, 640u16),
        ] {
            let mut high_yuv = planes(1, 1, 2, 2, 1, 1, 10, false);
            high_yuv.subsample_x = 1;
            high_yuv.subsample_y = 1;
            high_yuv.full_range = full_range;
            high_yuv.has_alpha = true;
            high_yuv.alpha_stride = 2;
            high_yuv.matrix = 2;
            high_yuv.source_transfer = 4;
            high_yuv.source_primaries = 2;
            high_yuv.bytes = [y_code, u_code, v_code, alpha_code]
                .into_iter()
                .flat_map(|code| (code << 6).to_le_bytes())
                .collect::<Vec<_>>()
                .into();
            let high_frame = crate::media::DecodedVideoFrame {
                pixels: DecodedVideoPixels::Planar(Arc::new(high_yuv)),
                pts: time,
                full_size: [1, 1],
                pixel_aspect: 1.0,
                rotation_degrees: 0,
                display_size: [1, 1],
                decoder: if full_range {
                    "synthetic-bt2020-pq-yuv10-full"
                } else {
                    "synthetic-bt2020-pq-yuv10-limited"
                }
                .into(),
            };
            let maximum = 1023.0f64;
            let (luma, cb, cr) = if full_range {
                (
                    f64::from(y_code) / maximum,
                    (f64::from(u_code) - 512.0) / maximum,
                    (f64::from(v_code) - 512.0) / maximum,
                )
            } else {
                (
                    limited_10bit_luma_reference(y_code),
                    (f64::from(u_code) - 128.0 * 4.0) / (224.0 * 4.0),
                    (f64::from(v_code) - 128.0 * 4.0) / (224.0 * 4.0),
                )
            };
            let kr = 0.2627f64;
            let kb = 0.0593f64;
            let kg = 1.0 - kr - kb;
            let encoded10 = [
                luma + 2.0 * (1.0 - kr) * cr,
                luma - 2.0 * kb * (1.0 - kb) / kg * cb - 2.0 * kr * (1.0 - kr) / kg * cr,
                luma + 2.0 * (1.0 - kb) * cb,
            ];
            let working10 = hdr_reference_linear709(encoded10, 4);
            let alpha10 = f64::from(alpha_code) / maximum;
            let actual10 = upload_video_frame_cached(
                &format!("native-bt2020-pq-yuv10-{full_range}-{}", std::process::id()),
                &high_frame,
                1,
                1,
                time,
                32,
                true,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels[0];
            check(
                actual10,
                [
                    working10[0] * alpha10,
                    working10[1] * alpha10,
                    working10[2] * alpha10,
                    alpha10,
                ],
                "10-bit BT.2020 PQ YUV range/alpha",
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; exercises synthetic 16-bit YUV/GBR and SAR cache metadata controls"]
    fn native_hdr_bt2020_16bit_storage_and_sar_metadata_controls() {
        fn packed_sample(value: u16, big_endian: bool) -> [u8; 2] {
            if big_endian {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            }
        }
        fn expected_yuv2020(y: u16, u: u16, v: u16, full_range: bool, transfer: u8) -> [f64; 3] {
            let maximum = f64::from(u16::MAX);
            let (luma, cb, cr) = if full_range {
                (
                    f64::from(y) / maximum,
                    (f64::from(u) - 32768.0) / maximum,
                    (f64::from(v) - 32768.0) / maximum,
                )
            } else {
                (
                    (f64::from(y) - 4096.0) / 56064.0,
                    (f64::from(u) - 32768.0) / 57344.0,
                    (f64::from(v) - 32768.0) / 57344.0,
                )
            };
            let kr = 0.2627f64;
            let kb = 0.0593f64;
            let kg = 1.0 - kr - kb;
            let encoded = [
                luma + 2.0 * (1.0 - kr) * cr,
                luma - 2.0 * kb * (1.0 - kb) / kg * cb - 2.0 * kr * (1.0 - kr) / kg * cr,
                luma + 2.0 * (1.0 - kb) * cb,
            ];
            hdr_reference_linear709(encoded, transfer)
        }
        let assert_pixel = |actual: [f32; 4], expected: [f64; 4], label: &str| {
            assert!(
                actual.into_iter().all(f32::is_finite),
                "{label}: {actual:?}"
            );
            for channel in 0..3 {
                let expected = expected[channel] as f32;
                let tolerance = 1.0e-5 + expected.abs() * 1.0e-4;
                assert!(
                    (actual[channel] - expected).abs() <= tolerance,
                    "{label}, RGB{channel}: actual={} expected={} tolerance={tolerance}",
                    actual[channel],
                    expected
                );
            }
            assert!(
                (actual[3] - expected[3] as f32).abs() <= 1.0e-7,
                "{label}, alpha: actual={} expected={}",
                actual[3],
                expected[3]
            );
        };
        let time = Time::new(0, 1).unwrap();
        let y_code = 30_000u16;
        let u_code = 28_000u16;
        let v_code = 36_000u16;
        let alpha_code = 49_152u16;
        for (full_range, big_endian) in [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut source = planes(1, 1, 2, 2, 1, 1, 16, false);
            source.subsample_x = 1;
            source.subsample_y = 1;
            source.full_range = full_range;
            source.big_endian = big_endian;
            source.has_alpha = true;
            source.alpha_stride = 2;
            source.matrix = 2;
            source.source_transfer = 4;
            source.source_primaries = 2;
            source.bytes = [y_code, u_code, v_code, alpha_code]
                .into_iter()
                .flat_map(|sample| packed_sample(sample, big_endian))
                .collect::<Vec<_>>()
                .into();
            source.validate().unwrap();
            let actual = upload_video_planes(
                &source,
                1,
                1,
                1.0,
                0,
                time,
                32,
                true,
                false,
                false,
                0,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels[0];
            let linear = expected_yuv2020(y_code, u_code, v_code, full_range, 4);
            let alpha = f64::from(alpha_code) / f64::from(u16::MAX);
            assert_pixel(
                actual,
                [
                    linear[0] * alpha,
                    linear[1] * alpha,
                    linear[2] * alpha,
                    alpha,
                ],
                &format!("16-bit PQ YUV full={full_range} big_endian={big_endian}"),
            );
        }

        let mut gbrap = planes(1, 1, 2, 2, 1, 1, 16, false);
        gbrap.subsample_x = 1;
        gbrap.subsample_y = 1;
        gbrap.big_endian = true;
        gbrap.planar_rgb = true;
        gbrap.full_range = true;
        gbrap.has_alpha = true;
        gbrap.alpha_stride = 2;
        gbrap.matrix = 0;
        gbrap.source_transfer = 5;
        gbrap.source_primaries = 2;
        let [g, b, r, a] = [22_000u16, 45_000, 59_000, 32_768];
        gbrap.bytes = [g, b, r, a]
            .into_iter()
            .flat_map(|sample| packed_sample(sample, true))
            .collect::<Vec<_>>()
            .into();
        gbrap.validate().unwrap();
        let actual_gbrap = upload_video_planes(
            &gbrap,
            1,
            1,
            1.0,
            0,
            time,
            32,
            true,
            false,
            false,
            0,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap()
        .pixels[0];
        let alpha = f64::from(a) / f64::from(u16::MAX);
        let linear = hdr_reference_linear709(
            [
                f64::from(r) / 65535.0,
                f64::from(g) / 65535.0,
                f64::from(b) / 65535.0,
            ],
            5,
        );
        assert_pixel(
            actual_gbrap,
            [
                linear[0] * alpha,
                linear[1] * alpha,
                linear[2] * alpha,
                alpha,
            ],
            "16-bit BE HLG GBRAP",
        );

        // Sample aspect ratio is part of cached decoded-frame identity, while
        // this conversion stage preserves source pixels for its later geometry consumer.
        let mut sar_source = planes(1, 1, 2, 2, 1, 1, 16, false);
        sar_source.subsample_x = 1;
        sar_source.subsample_y = 1;
        sar_source.full_range = true;
        sar_source.matrix = 2;
        sar_source.source_transfer = 5;
        sar_source.source_primaries = 2;
        sar_source.bytes = [31_000u16, 32_768, 32_768]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
            .into();
        let sar_frame = |pixel_aspect| crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Planar(Arc::new(sar_source.clone())),
            pts: time,
            full_size: [1, 1],
            pixel_aspect,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "synthetic-bt2020-hlg-sar".into(),
        };
        let sar_key = format!("hdr-sar-cache-{}", std::process::id());
        let hits_before = video_frame_cache_hits_for_test();
        let square =
            upload_video_frame_cached(&sar_key, &sar_frame(1.0), 1, 1, time, 32, true, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
        let non_square =
            upload_video_frame_cached(&sar_key, &sar_frame(2.0), 1, 1, time, 32, true, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels[0];
        assert_eq!(square, non_square);
        assert_eq!(video_frame_cache_hits_for_test(), hits_before);
        let sar_entries = FRAME_CACHE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .iter()
            .filter(|(key, _, _)| key.starts_with(&sar_key))
            .count();
        assert_eq!(sar_entries, 2, "sample aspect separates cached requests");
    }

    #[test]
    #[ignore = "requires native GPU, FFmpeg tools, and pinned IMG_7394 HLG media; finite-output decode smoke only"]
    fn native_hdr_img7394_production_decode_has_finite_linear_output() -> Result<()> {
        fn pinned_file_sha256(path: &std::path::Path) -> Result<String> {
            let output = std::process::Command::new("/usr/bin/shasum")
                .args(["-a", "256"])
                .arg(path)
                .output()
                .map_err(fail)?;
            if !output.status.success() || output.stdout.len() > 256 || output.stderr.len() > 1024 {
                return Err(fail(
                    "Pinned media SHA-256 command failed or exceeded its output bound",
                ));
            }
            let digest = std::str::from_utf8(&output.stdout)
                .map_err(fail)?
                .split_whitespace()
                .next()
                .ok_or_else(|| fail("Pinned media SHA-256 output is empty"))?;
            if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(fail("Pinned media SHA-256 output is malformed"));
            }
            Ok(digest.to_ascii_lowercase())
        }

        const EXPECTED_SHA256: &str =
            "6acef594f4be515e96350e3d0e76a956e71a8dbdc981a90bd4513807e3f04cb0";
        const EXPECTED_BYTES: u64 = 17_795_714;
        let local_media=std::env::var_os("AFS_REVIEW_HDR_VIDEO").expect("Explicit authorized HDR media fixture");
        let path=std::path::Path::new(&local_media);
        let metadata = std::fs::metadata(path).map_err(fail)?;
        assert_eq!(
            metadata.len(),
            EXPECTED_BYTES,
            "pinned source file size changed"
        );
        let before_sha256 = pinned_file_sha256(path)?;
        assert_eq!(
            before_sha256, EXPECTED_SHA256,
            "pinned source file hash changed before decode"
        );

        let requested = Time::new(0, 1)?;
        let (decoded, _identity) =
            crate::media::decode_gpu_video_source_with_key_cancelable(path, requested, &|| false)?;
        let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
            panic!("pinned HLG source must decode to raw GPU planes");
        };
        planes.validate()?;
        assert_eq!(
            (planes.width, planes.height, planes.sample_bits),
            (1920, 1080, 10)
        );
        assert!(!planes.full_range);
        assert_eq!(
            (
                planes.matrix,
                planes.source_transfer,
                planes.source_primaries
            ),
            (2, 5, 2)
        );
        assert_eq!(
            decoded.rotation_degrees, 270,
            "rotation must be normalized from source metadata"
        );
        decoded.pts.validated()?;
        assert!(
            decoded.pts.den > 0 && decoded.pts.num >= 0,
            "decoder returned invalid actual PTS"
        );
        assert_eq!(
            decoded.decoder, "ffmpeg-fallback-raw",
            "10-bit HLG should use the production raw-plane fallback"
        );
        eprintln!(
            "IMG7394 finite-output smoke requested_pts={}/{} actual_pts={}/{} decoder={} coded={}x{} display={:?} rotation={} transfer={} primaries={} matrix={} depth={} range={}",
            requested.num, requested.den, decoded.pts.num, decoded.pts.den, decoded.decoder,
            planes.width, planes.height, decoded.display_size, decoded.rotation_degrees,
            planes.source_transfer, planes.source_primaries, planes.matrix, planes.sample_bits,
            if planes.full_range { "full" } else { "limited" }
        );

        let rendered = upload_video_frame_cached(
            "native-hdr-img7394-production-decode-finite-smoke",
            &decoded,
            64,
            114,
            decoded.pts,
            32,
            true,
            &|| false,
        )?
        .readback_image()?;
        assert_eq!((rendered.width, rendered.height), (64, 114));
        assert!(rendered
            .pixels
            .iter()
            .flatten()
            .all(|component| component.is_finite()));
        assert!(rendered.pixels.iter().all(|pixel| pixel[3] == 1.0));
        assert!(rendered
            .pixels
            .iter()
            .any(|pixel| pixel[0] != 0.0 || pixel[1] != 0.0 || pixel[2] != 0.0));
        let after_sha256 = pinned_file_sha256(path)?;
        assert_eq!(
            after_sha256, EXPECTED_SHA256,
            "pinned source file changed during decode/upload"
        );
        Ok(())
    }

    #[test]
    fn hdr_legacy_thumbnail_refuses_before_context_or_cache() {
        let key = format!("hdr-legacy-thumbnail-refusal-{}", std::process::id());
        let mut raster = DecodedRaster::from_packed(
            1,
            1,
            4,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Straight,
            vec![64, 128, 192, 255],
        )
        .unwrap();
        raster.source_transfer = 4;
        raster.source_primaries = 2;
        let hits_before = video_frame_cache_hits_for_test();
        let submissions_before = video_plane_submissions_for_test();
        let result = upload_decoded_cached_with_policy(
            &key,
            &raster,
            1,
            1,
            Time::new(0, 1).unwrap(),
            32,
            true,
            true,
            true,
        );
        match result {
            Err(error) => assert_eq!(error.code, "GPU_UNSUPPORTED"),
            Ok(_) => panic!("extended HDR legacy thumbnail must be refused"),
        }
        assert_eq!(video_frame_cache_hits_for_test(), hits_before);
        assert_eq!(video_plane_submissions_for_test(), submissions_before);
        let cache_entries = FRAME_CACHE
            .get()
            .map(|cache| {
                cache
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(cached_key, _, _)| cached_key.starts_with(&key))
                    .count()
            })
            .unwrap_or_default();
        assert_eq!(cache_entries, 0);
    }

    #[test]
    fn unsupported_packed_color_transfer_refuses_before_cache_lookup() {
        let hits = video_frame_cache_hits_for_test();
        for (transfer, primaries) in [(4, 1), (5, 1), (6, 0), (6, 2), (6, 7), (7, 1)] {
            let raster = DecodedRaster {
                source_color: None,
                width: 1,
                height: 1,
                channels: 3,
                sample_bits: 8,
                transfer_srgb: transfer != 6,
                source_transfer: transfer,
                source_primaries: primaries,
                channel_order: ChannelOrder::Native,
                alpha_mode: AlphaMode::Opaque,
                bytes: Arc::from([64u8, 128, 192]),
            };
            let decoded = crate::media::DecodedVideoFrame {
                pixels: DecodedVideoPixels::Packed(Arc::new(raster)),
                pts: Time::new(0, 1).unwrap(),
                full_size: [1, 1],
                pixel_aspect: 1.0,
                rotation_degrees: 0,
                display_size: [1, 1],
                decoder: "synthetic-packed-transfer-refusal".into(),
            };
            let error = match upload_video_frame_cached(
                &format!(
                    "packed-transfer-refusal-{transfer}-{primaries}-{}",
                    std::process::id()
                ),
                &decoded,
                1,
                1,
                decoded.pts,
                8,
                false,
                &|| false,
            ) {
                Err(error) => error,
                Ok(_) => panic!("unsupported packed transfer must be refused"),
            };
            assert_eq!(error.code, "GPU_UNSUPPORTED");
            assert_eq!(video_frame_cache_hits_for_test(), hits);
        }
        // A well-tagged BT.2020 HDR packed tuple is still rejected before cache
        // access when the caller requests an integer or non-HDR working mode.
        let mut valid_hdr = DecodedRaster {
            source_color: None,
            width: 1,
            height: 1,
            channels: 3,
            sample_bits: 8,
            transfer_srgb: true,
            source_transfer: 4,
            source_primaries: 2,
            channel_order: ChannelOrder::Native,
            alpha_mode: AlphaMode::Opaque,
            bytes: Arc::from([64u8, 128, 192]),
        };
        let decoded = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Packed(Arc::new(valid_hdr.clone())),
            pts: Time::new(0, 1).unwrap(),
            full_size: [1, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "synthetic-hdr-working-mode-refusal".into(),
        };
        for (depth, hdr) in [(8, false), (16, true), (32, false)] {
            assert!(matches!(
                upload_video_frame_cached(
                    &format!("hdr-mode-refusal-{depth}-{hdr}-{}", std::process::id()),
                    &decoded,
                    1,
                    1,
                    decoded.pts,
                    depth,
                    hdr,
                    &|| false,
                ),
                Err(ref error) if error.code == "GPU_UNSUPPORTED"
            ));
            assert_eq!(video_frame_cache_hits_for_test(), hits);
        }
        valid_hdr.source_transfer = 5;
        assert!(reject_unsupported_packed_color_transfer(&valid_hdr, false, false).is_ok());
    }

    #[test]
    #[ignore = "requires native GPU; proves unsupported tagged color transfers submit no planar conversion work"]
    fn unsupported_color_transfer_refuses_before_gpu_submission() {
        let context = gpu_context::shared().unwrap();
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(5)),
            })
            .unwrap();
        let baseline = video_plane_submissions_for_test();
        let cache_hits = video_frame_cache_hits_for_test();
        for transfer in [4, 5, 6, 7] {
            let mut source = planes(2, 2, 2, 2, 1, 1, 8, true);
            source.source_transfer = transfer;
            let decoded = crate::media::DecodedVideoFrame {
                pixels: DecodedVideoPixels::Planar(Arc::new(source.clone())),
                pts: Time::new(0, 1).unwrap(),
                full_size: [2, 2],
                pixel_aspect: 1.0,
                rotation_degrees: 0,
                display_size: [2, 2],
                decoder: "synthetic-hdr-refusal".into(),
            };
            let result = upload_video_frame_cached(
                &format!("hdr-refusal-{transfer}-{}", std::process::id()),
                &decoded,
                2,
                2,
                decoded.pts,
                8,
                false,
                &|| false,
            );
            let error = match result {
                Err(error) => error,
                Ok(_) => panic!("unsupported color transfer must be refused"),
            };
            assert_eq!(error.code, "GPU_UNSUPPORTED");
            assert_eq!(video_plane_submissions_for_test(), baseline);
            assert_eq!(video_frame_cache_hits_for_test(), cache_hits);

            // Exercise the direct uncached plane upload entrypoint as well;
            // diagnostics must not bypass the color-transfer refusal.
            let direct_error = match upload_video_planes_probe(&source, Time::new(0, 1).unwrap(), 0)
            {
                Err(error) => error,
                Ok(_) => panic!("direct unsupported color upload must be refused"),
            };
            assert_eq!(direct_error.code, "GPU_UNSUPPORTED");
            assert_eq!(video_plane_submissions_for_test(), baseline);
            assert_eq!(video_frame_cache_hits_for_test(), cache_hits);
        }

        // Planar RGB color conversion still requires explicit BT.709 primaries.
        let mut planar_rgb = planes(2, 2, 2, 2, 2, 2, 8, false);
        planar_rgb.subsample_x = 1;
        planar_rgb.subsample_y = 1;
        planar_rgb.planar_rgb = true;
        planar_rgb.matrix = 1;
        planar_rgb.full_range = true;
        planar_rgb.source_transfer = 6;
        planar_rgb.source_primaries = 0;
        planar_rgb.bytes = vec![128; 12].into();
        let decoded = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Planar(Arc::new(planar_rgb.clone())),
            pts: Time::new(0, 1).unwrap(),
            full_size: [2, 2],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [2, 2],
            decoder: "synthetic-linear-planar-rgb-unknown-primaries".into(),
        };
        let error = match upload_video_frame_cached(
            &format!("linear-planar-rgb-refusal-{}", std::process::id()),
            &decoded,
            2,
            2,
            decoded.pts,
            8,
            false,
            &|| false,
        ) {
            Err(error) => error,
            Ok(_) => {
                panic!("linear planar RGB with unknown primaries must be refused before submission")
            }
        };
        assert_eq!(error.code, "GPU_UNSUPPORTED");
        assert_eq!(video_plane_submissions_for_test(), baseline);
        assert_eq!(video_frame_cache_hits_for_test(), cache_hits);
        let direct_error = match upload_video_planes_probe(&planar_rgb, Time::new(0, 1).unwrap(), 0)
        {
            Err(error) => error,
            Ok(_) => panic!(
                "direct linear planar RGB with unknown primaries must be refused before submission"
            ),
        };
        assert_eq!(direct_error.code, "GPU_UNSUPPORTED");
        assert_eq!(video_plane_submissions_for_test(), baseline);
        assert_eq!(video_frame_cache_hits_for_test(), cache_hits);
    }

    #[test]
    #[ignore = "requires native GPU; verifies submitted packed upload cancellation, lease release, and cache non-publication"]
    fn cancelled_packed_video_upload_drops_inflight_result_before_cache_publication() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let raster = DecodedRaster {
            source_color: None,
            width: 1,
            height: 1,
            channels: 4,
            sample_bits: 8,
            transfer_srgb: true,
            source_transfer: 0,
            source_primaries: 0,
            channel_order: ChannelOrder::Native,
            alpha_mode: AlphaMode::Straight,
            bytes: Arc::from([32u8, 64, 128, 255]),
        };
        let decoded = crate::media::DecodedVideoFrame {
            pixels: DecodedVideoPixels::Packed(Arc::new(raster)),
            pts: Time::new(0, 1).unwrap(),
            full_size: [1, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [1, 1],
            decoder: "test-packed".into(),
        };
        let context = gpu_context::shared().unwrap();
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .unwrap();
        let baseline = context.transient_usage().unwrap().0;
        let key = format!("mesh-texture-cancel-midflight-{}", std::process::id());
        let before_submissions = PACKED_VIDEO_SUBMISSION_WITNESS.with(std::cell::Cell::get);
        let submitted = AtomicBool::new(false);
        let cancelled = || submitted.load(Ordering::SeqCst);
        // Test hook is set immediately after queue.submit; cancellation cannot
        // be inferred from callback invocation counts.
        let result =
            upload_video_frame_cached(&key, &decoded, 1, 1, decoded.pts, 8, false, &|| {
                let count = PACKED_VIDEO_SUBMISSION_WITNESS.with(std::cell::Cell::get);
                if count > before_submissions {
                    submitted.store(true, Ordering::SeqCst);
                }
                cancelled()
            });
        assert!(
            submitted.load(Ordering::SeqCst),
            "test must cancel after an actual queue submission"
        );
        let error = match result {
            Err(error) => error,
            Ok(_) => panic!("post-submit cancellation must not publish a frame"),
        };
        assert_eq!(error.code, "CANCELLED");
        let after_cancel_submissions = PACKED_VIDEO_SUBMISSION_WITNESS.with(std::cell::Cell::get);
        assert_eq!(after_cancel_submissions, before_submissions + 1);

        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .unwrap();
        assert_eq!(
            context.transient_usage().unwrap().0,
            baseline,
            "tracked upload/output reservation must drain after queue completion"
        );

        let fresh_before = PACKED_VIDEO_SUBMISSION_WITNESS.with(std::cell::Cell::get);
        let fresh =
            upload_video_frame_cached(&key, &decoded, 1, 1, decoded.pts, 8, false, &|| false)
                .unwrap();
        assert_eq!((fresh.width(), fresh.height()), (1, 1));
        let fresh_after = PACKED_VIDEO_SUBMISSION_WITNESS.with(std::cell::Cell::get);
        assert_eq!(
            fresh_after,
            fresh_before + 1,
            "canceled output must not have been published into the frame cache"
        );
    }

    #[test]
    fn scaler_uniform_offsets_preserve_all_integer_bits() {
        for offset in [0, 1, 3, (1 << 24) + 1, (1 << 25) + 7, u32::MAX] {
            let words = video_plane_geometry_words(1.0, Some(offset));
            let bytes = words.map(u32::to_le_bytes).concat();
            let lane = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
            assert_eq!(lane, offset, "filter word offset {offset:#010x}");
        }
        let ordinary = video_plane_geometry_words(1.25, None);
        assert_eq!(f32::from_bits(ordinary[0]), 1.25);
    }

    #[test]
    fn ten_bit_vertical_filter_intermediate_avoids_i32_product_overflow() {
        let coefficients = [5000_i32, -1500, 700, -300, 200, -100, 50, 46];
        let high_samples = [1023_i32, 0, 1023, 0, 1023, 0, 1023, 1023];
        let optimized = high_samples
            .iter()
            .zip(coefficients)
            .map(|(sample, coefficient)| sample * coefficient)
            .sum::<i32>()
            >> 3;
        let expanded_i64 = high_samples
            .iter()
            .zip(coefficients)
            .map(|(sample, coefficient)| i64::from(*sample) * 512 * i64::from(coefficient))
            .sum::<i64>();
        assert!(expanded_i64 > i64::from(i32::MAX));
        let reference = (expanded_i64 >> 12).min(524_287) as i32;
        assert_eq!(optimized.min(524_287), reference);

        let low_samples = [0_i32, 1023, 0, 1023, 0, 1023, 0, 0];
        let optimized_negative = low_samples
            .iter()
            .zip(coefficients)
            .map(|(sample, coefficient)| sample * coefficient)
            .sum::<i32>()
            >> 3;
        let expanded_negative = low_samples
            .iter()
            .zip(coefficients)
            .map(|(sample, coefficient)| i64::from(*sample) * 512 * i64::from(coefficient))
            .sum::<i64>();
        assert_eq!(optimized_negative, (expanded_negative >> 12) as i32);
    }

    #[test]
    fn ten_bit_vertical_filter_coefficients_keep_top_and_bottom_fold_positions() {
        let coefficients = swscale_lanczos3_vertical_coefficients(48);
        assert_eq!(coefficients.len(), 48 * 9);
        assert_eq!(coefficients[0], -2);
        assert_eq!(coefficients[47 * 9], 20);
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "The test fixture helper exposes plane geometry and metadata independently."
    )]
    fn planes(
        width: u32,
        height: u32,
        y_stride: u32,
        chroma_stride: u32,
        chroma_width: u32,
        chroma_height: u32,
        sample_bits: u8,
        interleaved_chroma: bool,
    ) -> DecodedVideoPlanes {
        let y_bytes = y_stride as usize * height as usize;
        let c_bytes = chroma_stride as usize * chroma_height as usize;
        let total = y_bytes
            + if interleaved_chroma {
                c_bytes
            } else {
                c_bytes * 2
            };
        DecodedVideoPlanes {
            width,
            height,
            y_stride,
            chroma_stride,
            alpha_stride: 0,
            chroma_width,
            chroma_height,
            sample_bits,
            msb_aligned: sample_bits > 8,
            big_endian: false,
            subsample_x: 2,
            subsample_y: 2,
            interleaved_chroma,
            planar_rgb: false,
            legacy_fallback_chroma_upsampling: false,
            legacy_fallback_color_conversion: false,
            avfoundation_left_vertical_chroma_compat: false,
            uv_reversed: false,
            full_range: false,
            has_alpha: false,
            matrix: 1,
            chroma_location: 0,
            source_transfer: 1,
            source_primaries: 0,
            bytes: vec![0; total].into(),
        }
    }

    #[test]
    fn hdr_metadata_flag_fields_do_not_overlap_existing_plane_controls() {
        let plane_color_bits = video_color_metadata_flag_bits(5, 2);
        assert_eq!(plane_color_bits & 0x7fff, 0);
        assert_eq!((plane_color_bits >> VIDEO_TRANSFER_FLAG_SHIFT) & 7, 5);
        assert_eq!((plane_color_bits >> VIDEO_PRIMARIES_FLAG_SHIFT) & 7, 2);
        let packed_color_bits = (5u32 << 8) | (2u32 << 11);
        assert_eq!(packed_color_bits & 0xff, 0);
        assert_eq!((packed_color_bits >> 8) & 7, 5);
        assert_eq!((packed_color_bits >> 11) & 7, 2);
    }

    #[test]
    fn source_primaries_metadata_accepts_only_defined_codes() {
        let mut source = planes(2, 2, 2, 2, 1, 1, 8, true);
        for code in [0, 1, 2, 3, 7] {
            source.source_primaries = code;
            source.validate().unwrap();
        }
        for code in [4, 5, 6, 8, u8::MAX] {
            source.source_primaries = code;
            assert!(
                source.validate().is_err(),
                "primaries code {code} is invalid"
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; verifies FFmpeg G/B/R plane order, padding, alpha offset, and high-depth decoding"]
    fn native_gbr_planes_decode_as_rgb_without_a_leading_y_plane() {
        fn srgb_eotf_independent(encoded: f64) -> f64 {
            if encoded <= 0.04045 {
                encoded / 12.92
            } else {
                ((encoded + 0.055) / 1.055).powf(2.4)
            }
        }
        fn expected_linear(
            encoded_code: u32,
            source_max: u32,
            alpha_code: u32,
            alpha_max: u32,
        ) -> (f32, f32) {
            let encoded = f64::from(encoded_code) / f64::from(source_max);
            let alpha = f64::from(alpha_code) / f64::from(alpha_max);
            let encoded_quantized =
                (encoded * f64::from(source_max) + 0.5).floor() / f64::from(source_max);
            let alpha_quantized =
                (alpha * f64::from(alpha_max) + 0.5).floor() / f64::from(alpha_max);
            (
                (srgb_eotf_independent(encoded_quantized) * alpha_quantized) as f32,
                alpha_quantized as f32,
            )
        }

        let time = Time::new(0, 24).unwrap();
        let mut padded = planes(2, 2, 3, 4, 2, 2, 8, false);
        padded.subsample_x = 1;
        padded.subsample_y = 1;
        padded.planar_rgb = true;
        padded.full_range = true;
        padded.has_alpha = true;
        padded.alpha_stride = 3;
        padded.source_transfer = 3;
        padded.bytes = vec![
            // G plane, stride 3.
            20, 40, 0, 60, 80, 0, // B plane, stride 4.
            100, 120, 0, 0, 140, 160, 0, 0, // R plane, stride 4.
            180, 200, 0, 0, 220, 240, 0, 0, // A plane, stride 3.
            128, 192, 0, 64, 255, 0,
        ]
        .into();
        padded.validate().unwrap();
        let padded_output = upload_video_planes_probe(&padded, time, 0)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!((padded_output.width, padded_output.height), (2, 2));
        let padded_codes = [
            ([180u32, 20, 100], 128u32),
            ([200, 40, 120], 192),
            ([220, 60, 140], 64),
            ([240, 80, 160], 255),
        ];
        for (actual, (rgb, alpha)) in padded_output.pixels.iter().zip(padded_codes) {
            let expected_alpha = (f64::from(alpha) / 255.0) as f32;
            for channel in 0..3 {
                let (expected, _) = expected_linear(rgb[channel], 255, alpha, 255);
                assert!((actual[channel] - expected).abs() < 1e-5);
            }
            assert!((actual[3] - expected_alpha).abs() < 1e-5);
        }

        // The same known values are represented once as big-endian 10-bit
        // samples and once MSB-aligned in little-endian storage.
        for (big_endian, msb_aligned, bytes) in [
            (
                true,
                false,
                vec![0x00, 0x80, 0x02, 0x00, 0x03, 0x84, 0x03, 0x00],
            ),
            (
                false,
                true,
                vec![0x00, 0x20, 0x00, 0x80, 0x00, 0xe1, 0x00, 0xc0],
            ),
        ] {
            let mut high = planes(1, 1, 2, 2, 1, 1, 10, false);
            high.subsample_x = 1;
            high.subsample_y = 1;
            high.planar_rgb = true;
            high.full_range = true;
            high.has_alpha = true;
            high.alpha_stride = 2;
            high.big_endian = big_endian;
            high.msb_aligned = msb_aligned;
            high.source_transfer = 3;
            high.bytes = bytes.into();
            high.validate().unwrap();
            let resized = upload_video_planes(
                &high,
                3,
                2,
                1.0,
                90,
                time,
                16,
                false,
                false,
                false,
                0,
                &|| false,
            )
            .unwrap()
            .readback_image()
            .unwrap();
            assert_eq!((resized.width, resized.height), (3, 2));
            let alpha_code = 768u32;
            let codes = [900u32, 128, 512];
            let expected: [f32; 4] = [
                expected_linear(codes[0], 1023, alpha_code, 1023).0,
                expected_linear(codes[1], 1023, alpha_code, 1023).0,
                expected_linear(codes[2], 1023, alpha_code, 1023).0,
                expected_linear(0, 1023, alpha_code, 1023).1,
            ];
            for pixel in resized.pixels {
                for channel in 0..4 {
                    assert!((pixel[channel] - expected[channel]).abs() < 1e-5);
                }
            }
        }
    }

    #[test]
    fn raw_video_planes_validate_padded_ten_bit_and_interleaved_strides_in_bytes() {
        let nv12_odd = planes(3, 3, 4, 4, 2, 2, 8, true);
        assert_eq!(nv12_odd.bytes.len(), 20);
        nv12_odd.validate().unwrap();

        let p010_padded = planes(4, 3, 12, 10, 2, 2, 10, true);
        assert_eq!(p010_padded.bytes.len(), 56);
        p010_padded.validate().unwrap();

        let mut short_chroma = p010_padded.clone();
        short_chroma.chroma_stride = 7;
        assert!(short_chroma.validate().is_err());
    }

    #[test]
    fn raw_video_planar_uv_and_alpha_bounds_are_checked_separately() {
        let planar = planes(4, 4, 4, 2, 2, 2, 8, false);
        assert_eq!(planar.bytes.len(), 24);
        planar.validate().unwrap();

        let mut gbr = planes(2, 2, 2, 2, 2, 2, 8, false);
        gbr.subsample_x = 1;
        gbr.subsample_y = 1;
        gbr.planar_rgb = true;
        gbr.bytes = vec![0; 12].into();
        gbr.validate().unwrap();
        let mut subsampled_gbr = gbr.clone();
        subsampled_gbr.subsample_x = 2;
        assert!(subsampled_gbr.validate().is_err());
        let mut interleaved_gbr = gbr;
        interleaved_gbr.interleaved_chroma = true;
        assert!(interleaved_gbr.validate().is_err());

        let mut yuva = planes(4, 4, 4, 2, 2, 2, 8, false);
        yuva.has_alpha = true;
        yuva.alpha_stride = 4;
        yuva.bytes = vec![0; 40].into();
        yuva.validate().unwrap();
        yuva.alpha_stride = 3;
        assert!(yuva.validate().is_err());
    }

    #[test]
    #[ignore = "requires a native GPU device"]
    fn avfoundation_left_siting_compat_is_scoped_to_its_decoder_profile() {
        let mut left = planes(4, 4, 4, 4, 2, 2, 8, true);
        left.chroma_location = 1;
        let mut bytes = vec![128; 16];
        bytes.extend_from_slice(&[100, 128, 100, 128, 200, 128, 200, 128]);
        left.bytes = bytes.into();
        let mut av_left = left.clone();
        av_left.avfoundation_left_vertical_chroma_compat = true;
        let mut top_left = left.clone();
        top_left.chroma_location = 2;

        let sample_u = |source: &DecodedVideoPlanes| {
            let image = upload_video_planes_probe(source, Time::new(0, 1).unwrap(), 1)
                .unwrap()
                .readback_image()
                .unwrap();
            image.pixels[4][0] * 255.0
        };
        let ordinary_left_u = sample_u(&left);
        let av_left_u = sample_u(&av_left);
        let top_left_u = sample_u(&top_left);
        assert!((ordinary_left_u - 125.0).abs() < 0.01);
        assert!((av_left_u - 150.0).abs() < 0.01);
        assert!((av_left_u - top_left_u).abs() < 0.01);
    }

    #[test]
    fn purge_generation_rejects_in_flight_frame_cache_publication() {
        let captured = FRAME_CACHE_GENERATION.load(Ordering::SeqCst);
        FRAME_CACHE_GENERATION.fetch_add(1, Ordering::SeqCst);
        assert!(!frame_cache_generation_is_current(captured));
        let current = FRAME_CACHE_GENERATION.load(Ordering::SeqCst);
        assert!(frame_cache_generation_is_current(current));
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_purge_during_upload_does_not_repopulate_frame_cache() {
        let decoded = DecodedRaster::from_dynamic_image(
            &image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                1,
                1,
                image::Rgba([32, 64, 128, 255]),
            )),
            true,
        )
        .unwrap();
        let key = format!("purge-race-frame-{}", std::process::id());
        let time = Time::new(0, 1).unwrap();
        let (entered, reached) = std::sync::mpsc::sync_channel(1);
        let barrier = FrameCachePublishBarrier {
            entered,
            resume: Arc::new(std::sync::Barrier::new(2)),
        };
        *FRAME_CACHE_PUBLISH_BARRIER_TEST
            .get_or_init(Default::default)
            .lock()
            .unwrap() = Some(barrier.clone());
        let worker_key = key.clone();
        let worker_source = decoded.clone();
        let worker = std::thread::spawn(move || {
            upload_decoded_cached(&worker_key, &worker_source, 1, 1, time, 8, false)
        });
        reached
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("upload did not reach the frame cache publication barrier");
        purge();
        barrier.resume.wait();
        let first = worker.join().unwrap().unwrap();
        *FRAME_CACHE_PUBLISH_BARRIER_TEST
            .get_or_init(Default::default)
            .lock()
            .unwrap() = None;
        let cache_contains = || {
            FRAME_CACHE.get().is_some_and(|cache| {
                cache
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(cached, _, _)| cached.starts_with(&key))
            })
        };
        assert!(
            !cache_contains(),
            "old in-flight upload repopulated a purged cache"
        );
        let second = upload_decoded_cached(&key, &decoded, 1, 1, time, 8, false).unwrap();
        assert!(
            !Arc::ptr_eq(&first, &second),
            "post-purge request must upload again"
        );
        assert!(
            cache_contains(),
            "fresh upload should populate the current generation"
        );
    }

    #[test]
    #[ignore = "requires a native GPU device"]
    fn native_static_source_reuses_pixels_across_times_but_video_frames_do_not_alias() {
        let decoded = DecodedRaster::from_dynamic_image(
            &image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                1,
                1,
                image::Rgba([32, 64, 128, 255]),
            )),
            true,
        )
        .unwrap();
        let base = format!("static-time-reuse-{}", std::process::id());
        let first_time = Time::new(0, 24).unwrap();
        let next_time = Time::new(1, 24).unwrap();

        let first =
            upload_static_decoded_cached(&base, &decoded, 1, 1, first_time, 8, false).unwrap();
        let next =
            upload_static_decoded_cached(&base, &decoded, 1, 1, next_time, 8, false).unwrap();
        assert_eq!(first.time(), first_time);
        assert_eq!(next.time(), next_time);
        assert!(
            Arc::ptr_eq(&first.texture_arc(), &next.texture_arc()),
            "static image frame changes must share one uploaded pixel texture"
        );

        let video_key = format!("{base}:dynamic-video-source");
        let video_zero =
            upload_decoded_cached(&video_key, &decoded, 1, 1, first_time, 8, false).unwrap();
        let video_one =
            upload_decoded_cached(&video_key, &decoded, 1, 1, next_time, 8, false).unwrap();
        assert_eq!(video_zero.time(), first_time);
        assert_eq!(video_one.time(), next_time);
        assert!(
            !Arc::ptr_eq(&video_zero.texture_arc(), &video_one.texture_arc()),
            "different decoded video frame identities must not alias"
        );
    }

    #[test]
    fn built_in_media_shaders_pass_naga_parse_and_validation() {
        for (label, source) in [
            ("packed raster conversion", CONVERT_WGSL),
            ("planar video conversion and rotation", VIDEO_PLANES_WGSL),
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source).unwrap_or_else(|error| {
                panic!("{label} WGSL parse error: {}", error.emit_to_string(source))
            });
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("{label} WGSL validation error: {error:?}"));
        }
    }

    #[test]
    fn decoder_layout_is_preserved_without_rgba_expansion() {
        let rgb8 = image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(1, 1, vec![7, 19, 241]).unwrap(),
        );
        let decoded = DecodedRaster::from_dynamic_image(&rgb8, true).unwrap();
        assert_eq!((decoded.channels, decoded.sample_bits), (3, 8));
        assert_eq!(&*decoded.bytes, &[7, 19, 241]);

        let rgb16 = image::DynamicImage::ImageRgb16(
            image::ImageBuffer::from_raw(1, 1, vec![7u16, 19, 241]).unwrap(),
        );
        let decoded = DecodedRaster::from_dynamic_image(&rgb16, true).unwrap();
        assert_eq!((decoded.channels, decoded.sample_bits), (3, 16));
        assert_eq!(decoded.bytes.len(), 6);

        let rgb32f = image::DynamicImage::ImageRgb32F(
            image::ImageBuffer::from_raw(1, 1, vec![0.25f32, -0.5, 3.0]).unwrap(),
        );
        let decoded = DecodedRaster::from_dynamic_image(&rgb32f, false).unwrap();
        assert_eq!((decoded.channels, decoded.sample_bits), (3, 32));
        assert_eq!(decoded.bytes.len(), 12);
        assert_eq!(decoded.bytes[0..4], 0.25f32.to_ne_bytes());
    }

    #[test]
    fn packed_video_metadata_requires_valid_channel_and_alpha_layout() {
        let video = DecodedRaster::from_packed(
            1,
            1,
            4,
            8,
            true,
            ChannelOrder::Bgra,
            AlphaMode::Premultiplied,
            vec![1, 2, 3, 4],
        )
        .unwrap();
        assert_eq!(video.channel_order, ChannelOrder::Bgra);
        assert_eq!(video.alpha_mode, AlphaMode::Premultiplied);
        assert!(DecodedRaster::from_packed(
            1,
            1,
            3,
            8,
            true,
            ChannelOrder::Bgra,
            AlphaMode::Straight,
            vec![1, 2, 3],
        )
        .is_err());
        assert!(DecodedRaster::from_packed(
            1,
            1,
            3,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Premultiplied,
            vec![1, 2, 3],
        )
        .is_err());
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_gpu_converts_transfer_alpha_and_resizes_into_a_resident_frame() {
        let input = image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(2, 1, vec![128, 64, 32, 128, 255, 0, 0, 0]).unwrap(),
        );
        let decoded = DecodedRaster::from_dynamic_image(&input, true).unwrap();
        let frame = upload_decoded(&decoded, 2, 1, Time::new(1, 24).unwrap(), 32, true).unwrap();
        let output = frame.readback_image().unwrap();
        let alpha = 128.0 / 255.0;
        let linear_red = ((128.0 / 255.0 + 0.055) / 1.055_f64).powf(2.4);
        assert!((output.pixels[0][0] - (linear_red * alpha) as f32).abs() < 0.002);
        assert!((output.pixels[0][3] - alpha as f32).abs() < 0.002);
        assert_eq!(output.pixels[1], [0.0; 4]);
        assert_eq!(output.time, Time::new(1, 24).unwrap());

        let bgra = DecodedRaster::from_packed(
            1,
            1,
            4,
            8,
            true,
            ChannelOrder::Bgra,
            AlphaMode::Premultiplied,
            vec![16, 32, 64, 128],
        )
        .unwrap();
        let output = upload_decoded(&bgra, 1, 1, Time::new(0, 1).unwrap(), 32, true)
            .unwrap()
            .readback_image()
            .unwrap();
        let encoded_red: f64 = 128.0 / 255.0;
        let expected_red = ((encoded_red + 0.055) / 1.055).powf(2.4) * alpha;
        assert!((output.pixels[0][0] - expected_red as f32).abs() < 0.003);
        assert!((output.pixels[0][3] - alpha as f32).abs() < 0.002);

        let resized = upload_decoded(&decoded, 1, 1, Time::new(0, 1).unwrap(), 32, true).unwrap();
        let output = resized.readback_image().unwrap();
        assert!((output.pixels[0][0] - linear_red as f32 * alpha as f32 / 2.0).abs() < 0.002);
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_legacy_thumbnail_averages_raw_integer_samples_before_normalizing() {
        let mut rgba8 = image::RgbaImage::new(512, 1);
        for x in 0..512 {
            let sample = (x % 256) as u8;
            rgba8.put_pixel(x, 0, image::Rgba([sample, 255 - sample, sample, 255]));
        }
        let source8 = image::DynamicImage::ImageRgba8(rgba8);
        let decoded8 = DecodedRaster::from_dynamic_image(&source8, false).unwrap();
        let expected8 = source8
            .thumbnail(511, 1)
            .to_rgba8()
            .pixels()
            .map(|pixel| pixel.0.map(|channel| f32::from(channel) / 255.0))
            .collect::<Vec<_>>();
        let actual8 = upload_decoded_with_thumbnail_policy(
            &decoded8,
            511,
            1,
            Time::new(0, 1).unwrap(),
            32,
            false,
            true,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!(actual8.pixels.len(), expected8.len());
        for (index, (actual, expected)) in actual8.pixels.iter().zip(&expected8).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 1.0 / 255.0 + 1.0e-6,
                    "u8 thumbnail pixel {index} channel {channel}: GPU={} CPU={}",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        let mut rgba16 = image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::new(1921, 1);
        for x in 0..1921 {
            let value = match x % 8 {
                0 => 0,
                1 => 1,
                2 => 2,
                3 => 32_767,
                4 => 32_768,
                5 => 65_534,
                6 => 65_535,
                _ => 12_345,
            };
            rgba16.put_pixel(x, 0, image::Rgba([value, 65_535 - value, value, 65_535]));
        }
        let source16 = image::DynamicImage::ImageRgba16(rgba16);
        let decoded16 = DecodedRaster::from_dynamic_image(&source16, false).unwrap();
        let expected16 = source16
            .thumbnail(1920, 1080)
            .to_rgba16()
            .pixels()
            .map(|pixel| pixel.0.map(|channel| f32::from(channel) / 65_535.0))
            .collect::<Vec<_>>();
        let actual16 = upload_decoded_with_thumbnail_policy(
            &decoded16,
            1920,
            1,
            Time::new(0, 1).unwrap(),
            32,
            false,
            true,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!(actual16.pixels.len(), expected16.len());
        for (index, (actual, expected)) in actual16.pixels.iter().zip(&expected16).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 1.0 / 65_535.0 + 1.0e-6,
                    "u16 thumbnail pixel {index} channel {channel}: GPU={} CPU={}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_gpu_rejects_nonfinite_float_source_with_status_readback() {
        let input = image::DynamicImage::ImageRgba32F(
            image::ImageBuffer::from_raw(1, 1, vec![f32::NAN, 0.0, 0.0, 1.0]).unwrap(),
        );
        let decoded = DecodedRaster::from_dynamic_image(&input, false).unwrap();
        let result = upload_decoded_cached(
            "test-invalid-float-source",
            &decoded,
            1,
            1,
            Time::new(0, 1).unwrap(),
            32,
            true,
        );
        let error = match result {
            Ok(_) => panic!("nonfinite input should be refused"),
            Err(error) => error,
        };
        assert_eq!(error.code, "INVALID_MEDIA_SAMPLE");
        let cache = FRAME_CACHE.get().unwrap().lock().unwrap();
        assert!(cache
            .iter()
            .all(|(key, _, _)| !key.starts_with("test-invalid-float-source:")));
    }

    #[test]
    #[ignore = "requires the native Movie helper or configured FFmpeg tools and a native GPU"]
    fn native_video_frame_metadata_flows_directly_into_gpu_upload() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let requested = Time::new(0, 1).unwrap();
        let (source, cache_identity) =
            crate::media::decode_gpu_video_source_with_key(&path, requested).unwrap();
        assert_eq!(
            i128::from(source.pts.num) * i128::from(requested.den),
            i128::from(requested.num) * i128::from(source.pts.den)
        );
        assert_eq!(source.decoder, "avfoundation-yuv");
        assert_eq!(source.rotation_degrees, 0);
        assert!(source.pixel_aspect.is_finite() && source.pixel_aspect > 0.0);
        let DecodedVideoPixels::Planar(planes) = &source.pixels else {
            panic!("native AVFoundation route must preserve decoder-owned YUV planes");
        };
        planes.validate().unwrap();
        assert_eq!(planes.sample_bits, 8);
        assert_eq!((planes.subsample_x, planes.subsample_y), (2, 2));
        assert!(
            planes.interleaved_chroma,
            "AVFoundation source must use NV12 chroma"
        );
        assert!(!planes.planar_rgb && !planes.msb_aligned && !planes.big_endian);
        assert!(!planes.full_range && !planes.has_alpha);
        assert_eq!(planes.matrix, 1, "fixture is tagged BT.709");
        assert_eq!(planes.source_transfer, 3);
        assert_eq!(planes.chroma_location, 1, "fixture uses left-sited chroma");
        assert_eq!(planes.chroma_width, planes.width.div_ceil(2));
        assert_eq!(planes.chroma_height, planes.height.div_ceil(2));
        assert_eq!(source.full_size, [planes.width, planes.height]);
        assert!(planes.bytes.iter().any(|byte| *byte != 0));
        let source_identity = path.canonicalize().unwrap();
        assert!(source_identity.ends_with("examples/media/Motion.mp4"));
        let source_key = crate::media::gpu_source_cache_key(&path).unwrap();
        assert!(cache_identity.starts_with(&source_key));
        assert!(cache_identity
            .contains("video-profile=verified-yuv420p8-avfoundation-ffmpeg-planes-v2"));
        assert!(cache_identity.ends_with(&format!("frame={}/{}", requested.num, requested.den)));
        let output = upload_video_frame_cached(
            &cache_identity,
            &source,
            source.display_size[0],
            source.display_size[1],
            source.pts,
            32,
            false,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!(
            (output.width, output.height),
            (source.display_size[0], source.display_size[1])
        );
        assert!(output
            .pixels
            .iter()
            .flatten()
            .all(|value| value.is_finite()));
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU"]
    fn native_video_numeric_upload_preserves_encoded_samples_and_ignores_alpha() {
        let time = Time::new(1, 24).unwrap();
        let raster = DecodedRaster::from_packed(
            2,
            1,
            4,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Straight,
            vec![15, 30, 45, 128, 75, 125, 225, 0],
        )
        .unwrap();
        let decoded = crate::media::DecodedVideoFrame {
            pixels: crate::media::DecodedVideoPixels::Packed(Arc::new(raster)),
            pts: time,
            full_size: [2, 1],
            pixel_aspect: 1.0,
            rotation_degrees: 0,
            display_size: [2, 1],
            decoder: "ffmpeg-fallback-raw".into(),
        };
        let frame = upload_video_frame_numeric_cached(
            "numeric-video-unit-fixture",
            &decoded,
            2,
            1,
            time,
            32,
            false,
            &|| false,
        )
        .unwrap();
        let output = frame.readback_image().unwrap();
        let recovered_bytes = output
            .pixels
            .iter()
            .flat_map(|pixel| pixel.iter().map(|value| (value * 255.0).round() as u8))
            .collect::<Vec<_>>();
        assert_eq!(recovered_bytes, [15, 30, 45, 255, 75, 125, 225, 255]);
    }

    #[test]
    #[ignore = "requires FFmpeg 8.1.2 and host Metal; verifies unaligned legacy YUV420P C-LUT Color and numeric branches"]
    fn native_unaligned_legacy_yuv420p_color_and_numeric_match_ffmpeg_png() {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let ffmpeg = std::env::var_os("AFS_FFMPEG").unwrap_or_else(|| "ffmpeg".into());
        let version = Command::new(&ffmpeg)
            .args(["-hide_banner", "-version"])
            .output()
            .unwrap();
        assert!(version.status.success());
        assert!(String::from_utf8_lossy(&version.stdout)
            .lines()
            .next()
            .unwrap_or_default()
            .contains("ffmpeg version 8.1.2"));
        for (width, height) in [(24u32, 16u32), (32, 16), (40, 24), (48, 24)] {
            let chroma_width = width / 2;
            let chroma_height = height / 2;
            let mut bytes = Vec::with_capacity((width * height * 3 / 2) as usize);
            for y in 0..height {
                for x in 0..width {
                    bytes.push((21 + (x * 29 + y * 17 + x * y * 3) % 213) as u8);
                }
            }
            for plane in 0..2u32 {
                for y in 0..chroma_height {
                    for x in 0..chroma_width {
                        bytes.push(if plane == 0 {
                            (44 + (x * 23 + y * 31 + x * y) % 168) as u8
                        } else {
                            (202 - (x * 19 + y * 27 + x * y * 2) % 154) as u8
                        });
                    }
                }
            }
            let decoded = DecodedVideoPlanes {
                width,
                height,
                y_stride: width,
                chroma_stride: chroma_width,
                alpha_stride: 0,
                chroma_width,
                chroma_height,
                sample_bits: 8,
                msb_aligned: false,
                big_endian: false,
                subsample_x: 2,
                subsample_y: 2,
                interleaved_chroma: false,
                planar_rgb: false,
                legacy_fallback_chroma_upsampling: true,
                legacy_fallback_color_conversion: true,
                avfoundation_left_vertical_chroma_compat: false,
                uv_reversed: false,
                full_range: false,
                has_alpha: false,
                matrix: 1,
                chroma_location: 1,
                source_transfer: 1,
                source_primaries: 0,
                bytes: bytes.into(),
            };
            decoded.validate().unwrap();

            let mut child = Command::new(&ffmpeg)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "rawvideo",
                    "-pixel_format",
                    "yuv420p",
                    "-video_size",
                ])
                .arg(format!("{width}x{height}"))
                .args([
                    "-framerate",
                    "1",
                    "-color_range",
                    "tv",
                    "-colorspace",
                    "bt709",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "bt709",
                    "-i",
                    "pipe:0",
                    "-frames:v",
                    "1",
                    "-vf",
                ])
                .arg(format!("scale={width}:{height}:flags=lanczos,setsar=1"))
                .args([
                    "-pix_fmt",
                    "rgb24",
                    "-c:v",
                    "png",
                    "-f",
                    "image2pipe",
                    "pipe:1",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn FFmpeg 8.1.2 scalar-C oracle");
            child
                .stdin
                .take()
                .unwrap()
                .write_all(&decoded.bytes)
                .unwrap();
            let png = child
                .wait_with_output()
                .expect("wait for FFmpeg PNG oracle");
            assert!(
                png.status.success(),
                "FFmpeg PNG oracle failed: {}",
                String::from_utf8_lossy(&png.stderr)
            );
            let expected = image::load_from_memory(&png.stdout)
                .expect("decode FFmpeg PNG oracle")
                .to_rgb8();
            assert_eq!((expected.width(), expected.height()), (width, height));

            let time = Time::new(1, 30).unwrap();
            for (numeric_data, analysis_data) in [(true, false), (false, false), (false, true)] {
                let frame = upload_video_planes(
                    &decoded,
                    width,
                    height,
                    1.0,
                    0,
                    time,
                    8,
                    false,
                    numeric_data,
                    analysis_data,
                    0,
                    &|| false,
                )
                .expect("unaligned raw-plane conversion");
                let actual = frame
                    .readback_image()
                    .expect("read unaligned raw-plane output");
                assert_eq!(
                    (actual.width, actual.height, actual.time),
                    (width, height, time)
                );
                let mut first = None;
                let mut max_code_delta = 0u8;
                for y in 0..height {
                    for x in 0..width {
                        let got = actual.pixels[(y * width + x) as usize];
                        let want = expected.get_pixel(x, y).0;
                        for channel in 0..3 {
                            if numeric_data || analysis_data {
                                let code = (got[channel] * 255.0).round() as u8;
                                let delta = code.abs_diff(want[channel]);
                                max_code_delta = max_code_delta.max(delta);
                                if delta != 0 {
                                    first.get_or_insert((x, y, channel, code, want[channel]));
                                }
                            } else {
                                let encoded = f64::from(want[channel]) / 255.0;
                                let linear = if encoded <= 0.04045 {
                                    encoded / 12.92
                                } else {
                                    ((encoded + 0.055) / 1.055).powf(2.4)
                                };
                                assert!(
                                    (f64::from(got[channel]) - linear).abs() <= 2.0e-6,
                                    "linear Color mismatch numeric={numeric_data} at ({x},{y}) channel {channel}: {} != {linear}",
                                    got[channel]
                                );
                            }
                        }
                        assert_eq!(got[3], 1.0);
                    }
                }
                if numeric_data || analysis_data {
                    eprintln!(
                        "UNALIGNED_C_CODES numeric={numeric_data} analysis={analysis_data} max_delta={max_code_delta} first={first:?}"
                    );
                    assert_eq!(
                        max_code_delta, 0,
                        "legacy numeric/analysis RGB must match FFmpeg PNG exactly"
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "requires the pinned CFR fixture, retained lower-sample raw control, native Movie helper, and host Metal GPU; checks interval-cache and upload-cache integration only"]
    fn native_video_interval_cache_reuses_verified_lower_sample_and_upload() {
        use crate::{document::Time, media::DecodedVideoPixels};

        let _cache_guard = crate::media::media_cache_test_guard();
        let (fixture, lower_bytes) = pinned_cfr_interval_inputs();

        let source_lower = Time::new(14, 30).unwrap();
        let source_upper = Time::new(15, 30).unwrap();
        let request_times = [
            Time::new(47, 100).unwrap(),
            Time::new(12, 25).unwrap(),
            Time::new(489_583, 1_000_000).unwrap(),
            Time::new(499, 1000).unwrap(),
        ];
        assert!(request_times.iter().all(|time| {
            source_lower.compare(*time) == std::cmp::Ordering::Less
                && time.compare(source_upper) == std::cmp::Ordering::Less
        }));

        crate::media::purge_caches();
        crate::media::reset_gpu_media_source_counters();
        let started = std::time::Instant::now();
        let upload_hits_before = video_frame_cache_hits_for_test();
        let mut decoded_key: Option<String> = None;
        let mut lower_planes: Option<Arc<DecodedVideoPlanes>> = None;
        let mut lower_bytes_arc: Option<Arc<[u8]>> = None;
        let mut first_texture: Option<Arc<wgpu::Texture>> = None;
        let mut last_upload = None;

        for (index, time) in request_times.into_iter().enumerate() {
            let (decoded, key) =
                crate::media::decode_gpu_video_source_with_key_cancelable(&fixture, time, &|| {
                    false
                })
                .unwrap_or_else(|error| panic!("decode request {time:?} failed: {error}"));
            assert_eq!(decoded.decoder, "avfoundation-yuv");
            assert_eq!(decoded.pts, source_lower);
            let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
                panic!("interval result must retain native planar NV12 bytes");
            };
            planes.validate().unwrap();
            assert_eq!(
                (planes.width, planes.height, planes.sample_bits),
                (320, 180, 8)
            );
            assert_eq!(planes.bytes.as_ref(), lower_bytes.as_slice());
            if let Some(previous_key) = &decoded_key {
                assert_eq!(
                    &key, previous_key,
                    "same sample interval must share the decode key"
                );
            } else {
                decoded_key = Some(key.clone());
            }
            if let Some(previous_planes) = &lower_planes {
                assert!(Arc::ptr_eq(previous_planes, planes));
            } else {
                lower_planes = Some(planes.clone());
            }
            if let Some(previous_bytes) = &lower_bytes_arc {
                assert!(Arc::ptr_eq(previous_bytes, &planes.bytes));
            } else {
                lower_bytes_arc = Some(planes.bytes.clone());
            }

            let uploaded = upload_video_frame_cached(
                &key,
                &decoded,
                decoded.display_size[0],
                decoded.display_size[1],
                time,
                16,
                false,
                &|| false,
            )
            .unwrap_or_else(|error| panic!("GPU upload request {time:?} failed: {error}"));
            assert_eq!(
                uploaded.time(),
                time,
                "requested time must survive upload-cache reuse"
            );
            if let Some(texture) = &first_texture {
                assert!(Arc::ptr_eq(texture, &uploaded.texture_arc()));
            } else {
                first_texture = Some(uploaded.texture_arc());
            }
            last_upload = Some(uploaded);
            assert_eq!(
                video_frame_cache_hits_for_test(),
                upload_hits_before + index as u64,
                "only the first upload may miss; later times in this interval must hit"
            );
        }

        let counters = crate::media::gpu_media_source_counters();
        assert_eq!(counters.video_decode_cache_misses, 1);
        assert_eq!(counters.video_decode_cache_hits, 3);
        assert_eq!(counters.decoded_video_bytes, 86_400);
        last_upload.unwrap().wait_for_gpu_completion().unwrap();
        assert!(
            started.elapsed() <= std::time::Duration::from_secs(150),
            "bounded four-request native/GPU smoke exceeded 150 seconds"
        );
        crate::media::purge_caches();
    }

    #[test]
    #[ignore = "bounded native/Metal diagnostic; requires a pinned cfr320/hd/uhd profile, explicit control-manifest pins for HD/UHD, and a new AFS_NV12_INTERVAL_BENCHMARK_JSON path"]
    fn native_video_interval_cache_4_and_8_request_benchmark() {
        use crate::{document::Time, media::DecodedVideoPixels};
        use std::io::Write;

        let _cache_guard = crate::media::media_cache_test_guard();
        let profile = std::env::var("AFS_NV12_INTERVAL_BENCHMARK_PROFILE")
            .unwrap_or_else(|_| "cfr320".to_owned());
        let input = match profile.as_str() {
            "cfr320" => {
                let (fixture, lower_bytes) = pinned_cfr_interval_inputs();
                IntervalBenchmarkInput {
                    profile: "cfr320",
                    fixture,
                    fixture_sha256:
                        "4f0dca2e208ceeee304fb13310c282b06d0ddc33e42b001be81ab677f5e1e0e8",
                    control_sha256:
                        "199ed0eb09fc7d0a38a9d784271649c1b7c229319459c8c2fdee35d412d15489",
                    control_manifest_sha256: None,
                    lower_bytes,
                    width: 320,
                    height: 180,
                    y_stride: 320,
                    chroma_stride: 320,
                    chroma_height: 90,
                    lower: Time::new(14, 30).unwrap(),
                    upper: Time::new(15, 30).unwrap(),
                }
            }
            "hd" | "uhd" => interval_benchmark_input(&profile),
            _ => panic!("AFS_NV12_INTERVAL_BENCHMARK_PROFILE must be cfr320, hd, or uhd"),
        };
        let (four_times, eight_times) = if input.profile == "cfr320" {
            (
                vec![
                    Time::new(47, 100).unwrap(),
                    Time::new(12, 25).unwrap(),
                    Time::new(489_583, 1_000_000).unwrap(),
                    Time::new(499, 1000).unwrap(),
                ],
                vec![
                    Time::new(467, 1000).unwrap(),
                    Time::new(47, 100).unwrap(),
                    Time::new(475, 1000).unwrap(),
                    Time::new(12, 25).unwrap(),
                    Time::new(483, 1000).unwrap(),
                    Time::new(489_583, 1_000_000).unwrap(),
                    Time::new(492, 1000).unwrap(),
                    Time::new(499, 1000).unwrap(),
                ],
            )
        } else {
            (
                vec![
                    Time::new(1, 1000).unwrap(),
                    Time::new(1, 200).unwrap(),
                    Time::new(1, 100).unwrap(),
                    Time::new(1, 40).unwrap(),
                ],
                vec![
                    Time::new(1, 1000).unwrap(),
                    Time::new(1, 250).unwrap(),
                    Time::new(7, 1000).unwrap(),
                    Time::new(1, 100).unwrap(),
                    Time::new(7, 500).unwrap(),
                    Time::new(9, 500).unwrap(),
                    Time::new(23, 1000).unwrap(),
                    Time::new(3, 100).unwrap(),
                ],
            )
        };
        let source_lower = input.lower;
        let source_upper = input.upper;
        let cohorts = [("four", four_times), ("eight", eight_times)];
        assert!(cohorts
            .iter()
            .all(|(_, times)| { times.len() == 4 || times.len() == 8 }));
        for (_, times) in &cohorts {
            assert!(times.iter().all(|time| {
                source_lower.compare(*time) == std::cmp::Ordering::Less
                    && time.compare(source_upper) == std::cmp::Ordering::Less
            }));
            let distinct: std::collections::HashSet<_> =
                times.iter().map(|time| (time.num, time.den)).collect();
            assert_eq!(
                distinct.len(),
                times.len(),
                "cohort request times must be distinct"
            );
        }

        let mut cohort_reports = Vec::with_capacity(2);
        for (cohort_index, (label, request_times)) in cohorts.into_iter().enumerate() {
            crate::media::purge_caches();
            crate::media::reset_gpu_media_source_counters();
            let upload_hits_before = video_frame_cache_hits_for_test();
            let mut decode_key: Option<String> = None;
            let mut lower_planes: Option<Arc<DecodedVideoPlanes>> = None;
            let mut lower_bytes_arc: Option<Arc<[u8]>> = None;
            let mut first_texture: Option<Arc<wgpu::Texture>> = None;
            let mut rows = Vec::with_capacity(request_times.len());
            let mut cohort_status = "completed";
            let mut refusal_code: Option<String> = None;

            for (index, requested) in request_times.iter().copied().enumerate() {
                let decode_started = std::time::Instant::now();
                let (decoded, key) = crate::media::decode_gpu_video_source_with_key_cancelable(
                    &input.fixture,
                    requested,
                    &|| false,
                )
                .unwrap_or_else(|error| {
                    panic!("{label} cohort decode at {requested:?} failed: {error}")
                });
                let decode_elapsed_us = decode_started.elapsed().as_micros() as u64;
                assert_eq!(decoded.decoder, "avfoundation-yuv");
                assert_eq!(decoded.pts, source_lower);
                assert_eq!(decoded.full_size, [input.width, input.height]);
                assert_eq!(decoded.display_size, [input.width, input.height]);
                let DecodedVideoPixels::Planar(planes) = &decoded.pixels else {
                    panic!("{label} cohort must retain native planar NV12 bytes");
                };
                planes.validate().unwrap();
                assert_eq!(
                    (planes.width, planes.height, planes.sample_bits),
                    (input.width, input.height, 8)
                );
                assert_eq!(planes.y_stride, input.y_stride);
                assert_eq!(planes.chroma_stride, input.chroma_stride);
                assert_eq!(planes.chroma_height, input.chroma_height);
                assert!(planes.interleaved_chroma);
                assert!(!planes.planar_rgb && !planes.has_alpha);
                assert_eq!(planes.bytes.len(), input.lower_bytes.len());
                if index == 0 {
                    assert_eq!(planes.bytes.as_ref(), input.lower_bytes.as_slice());
                }
                if let Some(previous_key) = &decode_key {
                    assert_eq!(
                        &key, previous_key,
                        "requests must share the verified interval key"
                    );
                } else {
                    decode_key = Some(key.clone());
                }
                let planes_arc_reused = lower_planes
                    .as_ref()
                    .is_some_and(|previous| Arc::ptr_eq(previous, planes));
                let bytes_arc_reused = lower_bytes_arc
                    .as_ref()
                    .is_some_and(|previous| Arc::ptr_eq(previous, &planes.bytes));
                if index > 0 {
                    assert!(planes_arc_reused && bytes_arc_reused);
                }
                if lower_planes.is_none() {
                    lower_planes = Some(planes.clone());
                    lower_bytes_arc = Some(planes.bytes.clone());
                }
                let decode_counters = crate::media::gpu_media_source_counters();
                assert_eq!(decode_counters.video_decode_cache_misses, 1);
                assert_eq!(decode_counters.video_decode_cache_hits, index as u64);

                let upload_started = std::time::Instant::now();
                let uploaded = match upload_video_frame_cached(
                    &key,
                    &decoded,
                    decoded.display_size[0],
                    decoded.display_size[1],
                    requested,
                    16,
                    false,
                    &|| false,
                ) {
                    Ok(uploaded) => uploaded,
                    Err(failure) => {
                        let elapsed_us = upload_started.elapsed().as_micros() as u64;
                        cohort_status = "typed_upload_refusal";
                        refusal_code = Some(failure.code.clone());
                        rows.push(serde_json::json!({
                            "request_time": {"num": requested.num, "den": requested.den},
                            "actual_source_pts": {"num": decoded.pts.num, "den": decoded.pts.den},
                            "decode_elapsed_us": decode_elapsed_us,
                            "upload_through_completion_elapsed_us": elapsed_us,
                            "upload_status": "refused",
                            "upload_error_code": failure.code,
                            "source_decode_cache_misses": decode_counters.video_decode_cache_misses,
                            "source_decode_cache_hits": decode_counters.video_decode_cache_hits,
                            "plane_bytes": planes.bytes.len(),
                            "control_sha256": input.control_sha256
                        }));
                        break;
                    }
                };
                if let Err(failure) = uploaded.wait_for_gpu_completion() {
                    let elapsed_us = upload_started.elapsed().as_micros() as u64;
                    cohort_status = "typed_completion_refusal";
                    refusal_code = Some(failure.code.clone());
                    rows.push(serde_json::json!({
                        "request_time": {"num": requested.num, "den": requested.den},
                        "actual_source_pts": {"num": decoded.pts.num, "den": decoded.pts.den},
                        "decode_elapsed_us": decode_elapsed_us,
                        "upload_through_completion_elapsed_us": elapsed_us,
                        "upload_status": "completion_refused",
                        "upload_error_code": failure.code,
                        "requested_frame_time": {"num": uploaded.time().num, "den": uploaded.time().den},
                        "source_decode_cache_misses": decode_counters.video_decode_cache_misses,
                        "source_decode_cache_hits": decode_counters.video_decode_cache_hits,
                        "plane_bytes": planes.bytes.len(),
                        "control_sha256": input.control_sha256
                    }));
                    break;
                }
                let upload_through_completion_us = upload_started.elapsed().as_micros() as u64;
                assert_eq!(uploaded.time(), requested);
                assert_eq!(uploaded.width(), input.width);
                assert_eq!(uploaded.height(), input.height);
                let gpu_texture_reused = first_texture
                    .as_ref()
                    .is_some_and(|texture| Arc::ptr_eq(texture, &uploaded.texture_arc()));
                if index == 0 {
                    first_texture = Some(uploaded.texture_arc());
                } else {
                    assert!(gpu_texture_reused);
                }
                let upload_hits = video_frame_cache_hits_for_test() - upload_hits_before;
                assert_eq!(upload_hits, index as u64);

                rows.push(serde_json::json!({
                    "request_time": {"num": requested.num, "den": requested.den},
                    "actual_source_pts": {"num": decoded.pts.num, "den": decoded.pts.den},
                    "decode_elapsed_us": decode_elapsed_us,
                    "upload_through_completion_elapsed_us": upload_through_completion_us,
                    "source_decode_cache_misses": decode_counters.video_decode_cache_misses,
                    "source_decode_cache_hits": decode_counters.video_decode_cache_hits,
                    "gpu_upload_cache_hit": index > 0,
                    "plane_arc_reused": planes_arc_reused,
                    "plane_bytes_arc_reused": bytes_arc_reused,
                    "gpu_texture_arc_reused": gpu_texture_reused,
                    "decoded_video_bytes": decode_counters.decoded_video_bytes,
                    "plane_bytes": planes.bytes.len(),
                    "control_sha256": input.control_sha256
                }));
            }
            let counters = crate::media::gpu_media_source_counters();
            let gpu_upload_cache_hits = video_frame_cache_hits_for_test() - upload_hits_before;
            assert_eq!(counters.video_decode_cache_misses, 1);
            assert_eq!(counters.video_decode_cache_hits, rows.len() as u64 - 1);
            assert_eq!(counters.decoded_video_bytes, input.lower_bytes.len() as u64);
            cohort_reports.push(serde_json::json!({
                "label": label,
                "request_count": request_times.len(),
                "requests_completed_or_refused": rows.len(),
                "cohort_status": cohort_status,
                "refusal_code": refusal_code,
                "cache_state": if cohort_index == 0 {
                    "fresh caches; first request may include helper/format setup"
                } else {
                    "caches purged; persistent helper is not restarted"
                },
                "decode_cache_misses": counters.video_decode_cache_misses,
                "decode_cache_hits": counters.video_decode_cache_hits,
                "gpu_upload_cache_hits": gpu_upload_cache_hits,
                "decoded_video_bytes": counters.decoded_video_bytes,
                "requests": rows
            }));
        }
        crate::media::purge_caches();

        let output_path = std::env::var_os("AFS_NV12_INTERVAL_BENCHMARK_JSON")
            .map(std::path::PathBuf::from)
            .expect("set AFS_NV12_INTERVAL_BENCHMARK_JSON to a new private output file path");
        let report = serde_json::json!({
            "schema": "aetherflow.nv12-interval-cache-benchmark.v1",
            "status": if cohort_reports.iter().any(|cohort| cohort["cohort_status"] != "completed") {
                "completed_with_typed_gpu_refusal"
            } else {
                "completed_diagnostic_only"
            },
            "interpretation": "pinned fixture/cache-path timing only; no OS-cold, color-parity, speedup, VFR-generalization, or full-preview claim",
            "measurement_scope": {
                "decode_elapsed": "public production decoder call; includes native helper and file I/O",
                "upload_elapsed": "public production upload call through GPU completion wait",
                "readback_bytes": 0,
                "first_request": "may include helper and format setup; helper is not restarted between cache purges"
            },
            "profile": input.profile,
            "fixture_sha256": input.fixture_sha256,
            "lower_control_sha256": input.control_sha256,
            "control_manifest_sha256": input.control_manifest_sha256,
            "dimensions": {"width": input.width, "height": input.height},
            "layout": {"y_stride": input.y_stride, "chroma_stride": input.chroma_stride, "chroma_height": input.chroma_height},
            "sample_interval": {
                "lower": {"num": source_lower.num, "den": source_lower.den},
                "upper_exclusive": {"num": source_upper.num, "den": source_upper.den}
            },
            "cohorts": cohort_reports
        });
        let bytes = serde_json::to_vec_pretty(&report).unwrap();
        assert!(
            bytes.len() <= 32 * 1024,
            "benchmark JSON exceeds 32 KiB cap"
        );
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output_path)
            .unwrap_or_else(|error| {
                panic!(
                    "benchmark output must be a new writable file {}: {error}",
                    output_path.display()
                )
            });
        output.write_all(&bytes).unwrap();
        output.flush().unwrap();
    }

    #[test]
    #[ignore = "requires FFmpeg 8.1.2 and host Metal; exercises direct raw-plane numeric RGB conversion at identity dimensions"]
    fn native_direct_identity_yuv420p_encoded_rgb_matches_ffmpeg_png_all_bytes() {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let ffmpeg = std::env::var_os("AFS_FFMPEG")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "ffmpeg".into());
        let version = Command::new(&ffmpeg)
            .args(["-hide_banner", "-version"])
            .output()
            .expect("FFmpeg 8.1.2 must be installed for this oracle");
        assert!(version.status.success());
        let version = String::from_utf8_lossy(&version.stdout);
        assert!(
            version
                .lines()
                .next()
                .unwrap_or_default()
                .contains("ffmpeg version 8.1.2"),
            "the PNG oracle is pinned to FFmpeg 8.1.2: {version}"
        );

        let (width, height) = (16u32, 12u32);
        let (chroma_width, chroma_height) = (width / 2, height / 2);
        let mut bytes = Vec::with_capacity((width * height * 3 / 2) as usize);
        for y in 0..height {
            for x in 0..width {
                bytes.push((24 + (x * 21 + y * 13) % 200) as u8);
            }
        }
        for plane in 0..2u32 {
            for y in 0..chroma_height {
                for x in 0..chroma_width {
                    bytes.push(if plane == 0 {
                        (72 + (x * 19 + y * 11) % 112) as u8
                    } else {
                        (184 - (x * 13 + y * 17) % 112) as u8
                    });
                }
            }
        }
        let decoded = DecodedVideoPlanes {
            width,
            height,
            y_stride: width,
            chroma_stride: chroma_width,
            alpha_stride: 0,
            chroma_width,
            chroma_height,
            sample_bits: 8,
            msb_aligned: false,
            big_endian: false,
            subsample_x: 2,
            subsample_y: 2,
            interleaved_chroma: false,
            planar_rgb: false,
            legacy_fallback_chroma_upsampling: true,
            legacy_fallback_color_conversion: true,
            avfoundation_left_vertical_chroma_compat: false,
            uv_reversed: false,
            full_range: false,
            has_alpha: false,
            matrix: 1,
            chroma_location: 0,
            source_transfer: 1,
            source_primaries: 0,
            bytes: bytes.into(),
        };
        decoded.validate().unwrap();

        let mut child = Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "yuv420p",
                "-video_size",
            ])
            .arg(format!("{width}x{height}"))
            .args([
                "-framerate",
                "1",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-i",
                "pipe:0",
                "-frames:v",
                "1",
                "-vf",
            ])
            .arg(format!("scale={width}:{height}:flags=lanczos,setsar=1"))
            .args([
                "-pix_fmt",
                "rgb24",
                "-c:v",
                "png",
                "-f",
                "image2pipe",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn FFmpeg 8.1.2 PNG oracle");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&decoded.bytes)
            .unwrap();
        let png = child
            .wait_with_output()
            .expect("wait for FFmpeg PNG oracle");
        assert!(
            png.status.success(),
            "FFmpeg PNG oracle failed: {}",
            String::from_utf8_lossy(&png.stderr)
        );
        let expected = image::load_from_memory(&png.stdout)
            .expect("decode FFmpeg PNG oracle")
            .to_rgb8();
        assert_eq!((expected.width(), expected.height()), (width, height));

        let time = Time::new(1, 30).unwrap();
        let actual = upload_video_planes(
            &decoded,
            width,
            height,
            1.0,
            0,
            time,
            8,
            false,
            true,
            false,
            0,
            &|| false,
        )
        .expect("direct raw-plane GPU conversion")
        .readback_image()
        .expect("read direct raw-plane output");
        assert_eq!((actual.width, actual.height), (width, height));
        assert_eq!(actual.time, time);
        let mut first = None;
        let mut max_delta = 0u8;
        let mut differing_pixels = 0usize;
        let mut differing_channels = 0usize;
        for y in 0..height {
            for x in 0..width {
                let pixel = actual.pixels[(y * width + x) as usize];
                let want = expected.get_pixel(x, y).0;
                let mut changed = false;
                for channel in 0..3 {
                    let got = (pixel[channel] * 255.0).round() as u8;
                    let delta = got.abs_diff(want[channel]);
                    if delta != 0 {
                        changed = true;
                        differing_channels += 1;
                        max_delta = max_delta.max(delta);
                        first.get_or_insert((x, y, channel, got, want[channel]));
                    }
                }
                assert_eq!(pixel[3], 1.0);
                differing_pixels += usize::from(changed);
            }
        }
        eprintln!(
            "FFMPEG_PNG_DIRECT_RGB8 max_delta={max_delta} differing_pixels={differing_pixels} differing_channels={differing_channels} first={first:?}"
        );
        assert_eq!(max_delta, 0, "direct GPU RGB must match FFmpeg PNG exactly");
    }
}
