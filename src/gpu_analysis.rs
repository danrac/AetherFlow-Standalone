//! Bounded raw-source preparation for image-analysis helpers.
//!
//! This is deliberately separate from `GpuFrame`: analysis RGB preserves
//! hidden RGB in transparent pixels and follows the historical byte-domain
//! thumbnail/Lanczos sequence. Only the final bounded RGB8 payload is read
//! back for the existing helper protocol.

use crate::{
    document::Time,
    error,
    gpu_context::{self, GpuContext},
    gpu_media::{AlphaMode, ChannelOrder, DecodedRaster},
    Result,
};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use wgpu::util::DeviceExt;

const MAX_INPUT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ANALYSIS_DIMENSION: u32 = 512;
const MAX_ANALYSIS_LONG_EDGE: u32 = 1920;
const ADMISSION_WIDTH: u32 = 1920;
const ADMISSION_HEIGHT: u32 = 1080;
const MAX_OUTPUT_BYTES: u64 = 1920u64 * 1920 * 3;

/// Source identity and geometry retained alongside the reduced helper input.
/// `orientation_degrees` and `orientation_applied` record the decode boundary's
/// transform state. This bounded pixel operation preserves that state and does
/// not silently rotate or mirror the source.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisSource {
    pub decode_identity: String,
    pub requested_time: Time,
    pub actual_pts: Time,
    pub full_dimensions: [u32; 2],
    pub pixel_aspect: f64,
    pub orientation_degrees: u16,
    pub orientation_applied: bool,
    pub decoder: String,
}

/// RGB24 bytes for the existing analysis helper, with the original source
/// identity and the exact dimensions at each reduction boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedAnalysisRgb8 {
    pub width: u32,
    pub height: u32,
    pub admission_dimensions: [u32; 2],
    pub source: AnalysisSource,
    pub rgb: Vec<u8>,
    #[cfg(test)]
    pub(crate) admission_rgba8: Vec<[u8; 4]>,
    #[cfg(test)]
    pub(crate) lanczos_rgb_f32: Vec<[f32; 3]>,
    #[cfg(test)]
    pub(crate) source_input_bytes: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Params {
    source: [u32; 4],
    interpretation: [u32; 4],
    admitted: [u32; 4],
    destination: [u32; 4],
}

impl Params {
    fn bytes(self) -> [u8; 64] {
        self.words()
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>()
            .try_into()
            .expect("fixed GPU analysis uniform size")
    }

    fn words(self) -> [u32; 16] {
        [
            self.source[0],
            self.source[1],
            self.source[2],
            self.source[3],
            self.interpretation[0],
            self.interpretation[1],
            self.interpretation[2],
            self.interpretation[3],
            self.admitted[0],
            self.admitted[1],
            self.admitted[2],
            self.admitted[3],
            self.destination[0],
            self.destination[1],
            self.destination[2],
            self.destination[3],
        ]
    }
}

const ANALYSIS_WGSL: &str = r#"
struct Params {
    source: vec4<u32>, // width, height, channels, sample bits
    interpretation: vec4<u32>, // BGRA, alpha mode, sRGB transfer, native endian
    admitted: vec4<u32>, // width, height, debug flag, reserved
    destination: vec4<u32>, // output width/height and Lanczos table offsets
}
@group(0) @binding(0) var<storage, read> input_words: array<u32>;
@group(0) @binding(1) var<storage, read_write> output_words: array<atomic<u32>>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read> weight_words: array<u32>;
@group(0) @binding(4) var<storage, read_write> status: array<atomic<u32>>;

fn source_byte(byte_index: u32) -> u32 {
    let word = input_words[byte_index / 4u];
    return (word >> ((byte_index % 4u) * 8u)) & 255u;
}

fn source_u32(byte_index: u32) -> u32 {
    let first = source_byte(byte_index);
    let second = source_byte(byte_index + 1u);
    let third = source_byte(byte_index + 2u);
    let fourth = source_byte(byte_index + 3u);
    if params.interpretation.w == 1u {
        return (first << 24u) | (second << 16u) | (third << 8u) | fourth;
    }
    return first | (second << 8u) | (third << 16u) | (fourth << 24u);
}

@compute @workgroup_size(8, 8, 1)
fn validate_float_source(@builtin(global_invocation_id) gid: vec3<u32>) {
    if params.source.w != 32u || gid.x >= params.source.x || gid.y >= params.source.y { return; }
    let pixel = gid.y * params.source.x + gid.x;
    for (var channel = 0u; channel < params.source.z; channel = channel + 1u) {
        let bits = source_u32((pixel * params.source.z + channel) * 4u);
        if (bits & 0x7f800000u) == 0x7f800000u { atomicOr(&status[0], 1u); }
    }
}

fn raw_channel(x: u32, y: u32, channel: u32) -> u32 {
    let channels = params.source.z;
    let pixel = (y * params.source.x + x) * channels;
    if channels == 1u { return source_byte(pixel); }
    if channels == 2u {
        if channel == 3u { return source_byte(pixel + 1u); }
        return source_byte(pixel);
    }
    if channels == 3u { return source_byte(pixel + channel); }
    var source_channel = channel;
    if params.interpretation.x == 1u && channel != 3u {
        if channel == 0u { source_channel = 2u; }
        else if channel == 2u { source_channel = 0u; }
    }
    return source_byte(pixel + source_channel);
}

fn straight_channel(x: u32, y: u32, channel: u32) -> u32 {
    let channels = params.source.z;
    if channel == 3u && (channels == 1u || channels == 3u || params.interpretation.y == 2u) {
        return 255u;
    }
    var value = raw_channel(x, y, channel);
    if channel < 3u && channels >= 2u && params.interpretation.y == 1u {
        let alpha = raw_channel(x, y, 3u);
        if alpha > 0u && alpha < 255u {
            value = min((value * 255u + alpha / 2u) / alpha, 255u);
        }
    }
    if channel == 3u && channels == 2u { return raw_channel(x, y, 3u); }
    if channel == 3u && channels == 4u { return raw_channel(x, y, 3u); }
    return value;
}

fn source_word(x: u32, y: u32) -> u32 {
    return straight_channel(x, y, 0u)
        | (straight_channel(x, y, 1u) << 8u)
        | (straight_channel(x, y, 2u) << 16u)
        | (straight_channel(x, y, 3u) << 24u);
}

fn high_sample(pixel: u32, channel: u32) -> f32 {
    let sample = pixel * params.source.z + channel;
    if params.source.w == 16u {
        let byte_index = sample * 2u;
        let first = source_byte(byte_index);
        let second = source_byte(byte_index + 1u);
        var value = first | (second << 8u);
        if params.interpretation.w == 1u { value = second | (first << 8u); }
        return f32(value);
    }
    if params.source.w == 32u {
        let value = bitcast<f32>(source_u32(sample * 4u));
        if (bitcast<u32>(value) & 0x7f800000u) == 0x7f800000u {
            atomicOr(&status[0], 1u);
            return 0.0;
        }
        return value;
    }
    return f32(source_byte(sample));
}

fn high_pixel(x: u32, y: u32) -> vec4<f32> {
    let channels = params.source.z;
    let pixel = y * params.source.x + x;
    let max_alpha = select(1.0, select(255.0, 65535.0, params.source.w == 16u), params.source.w != 32u);
    if channels <= 2u {
        let luma = high_sample(pixel, 0u);
        var alpha = max_alpha;
        if channels == 2u && params.interpretation.y != 2u { alpha = high_sample(pixel, 1u); }
        if params.interpretation.y == 2u { alpha = max_alpha; }
        return vec4<f32>(luma, luma, luma, alpha);
    }
    var red_channel = 0u;
    var blue_channel = 2u;
    if params.interpretation.x == 1u { red_channel = 2u; blue_channel = 0u; }
    let red = high_sample(pixel, red_channel);
    let green = high_sample(pixel, 1u);
    let blue = high_sample(pixel, blue_channel);
    var alpha = max_alpha;
    if channels == 4u && params.interpretation.y != 2u { alpha = high_sample(pixel, 3u); }
    if params.interpretation.y == 2u { alpha = max_alpha; }
    return vec4<f32>(red, green, blue, alpha);
}

fn high_to_u16_sample(value: f32) -> f32 {
    if params.source.w == 16u { return floor(clamp(value, 0.0, 65535.0)); }
    return value;
}

fn high_display_byte(raw: f32, alpha_channel: bool) -> u32 {
    if alpha_channel {
        let alpha = clamp(raw / select(1.0, 65535.0, params.source.w == 16u), 0.0, 1.0);
        return u32(floor(alpha * 255.0 + 0.5));
    }
    var value = raw / select(1.0, 65535.0, params.source.w == 16u);
    if params.interpretation.z == 1u {
        value = select(pow((value + 0.055) / 1.055, 2.4), value / 12.92, value <= 0.04045);
    }
    let encoded = select(1.055 * pow(max(value, 0.0), 1.0 / 2.4) - 0.055, value * 12.92, value <= 0.0031308);
    return u32(floor(clamp(encoded, 0.0, 1.0) * 255.0 + 0.5));
}

fn high_admission_pixel(x: u32, y: u32) -> vec4<u32> {
    let source_width = params.source.x;
    let source_height = params.source.y;
    let width = params.admitted.x;
    let height = params.admitted.y;
    let xr = f32(source_width) / f32(width);
    let yr = f32(source_height) / f32(height);
    let leftf = f32(x) * xr;
    let rightf = leftf + xr;
    let bottomf = f32(y) * yr;
    let topf = bottomf + yr;
    let left = min(u32(ceil(leftf)), source_width - 1u);
    let right = min(max(u32(ceil(rightf)), left), source_width);
    let bottom = min(u32(ceil(bottomf)), source_height - 1u);
    let top = min(max(u32(ceil(topf)), bottom), source_height);
    var averaged = vec4<f32>(0.0);
    if bottom != top && left != right {
        for (var sy = bottom; sy < top; sy = sy + 1u) {
            for (var sx = left; sx < right; sx = sx + 1u) {
                averaged += high_pixel(sx, sy);
            }
        }
        let count = f32((right - left) * (top - bottom));
        let rounding = select(0.0, floor(count / 2.0), params.source.w == 16u);
        averaged = (averaged + vec4<f32>(rounding)) / count;
    } else if bottom != top {
        let fraction = (fract(leftf) + fract(rightf)) * 0.5;
        var left_sum = vec4<f32>(0.0);
        var right_sum = vec4<f32>(0.0);
        for (var sy = bottom; sy < top; sy = sy + 1u) {
            left_sum += high_pixel(right - 1u, sy);
            right_sum += high_pixel(right, sy);
        }
        let rows = f32(top - bottom);
        averaged = left_sum * ((1.0 - fraction) / rows) + right_sum * (fraction / rows);
        averaged = vec4<f32>(high_to_u16_sample(averaged.x), high_to_u16_sample(averaged.y), high_to_u16_sample(averaged.z), high_to_u16_sample(averaged.w));
    } else if left != right {
        let fraction = (fract(topf) + fract(bottomf)) * 0.5;
        var bottom_sum = vec4<f32>(0.0);
        var top_sum = vec4<f32>(0.0);
        for (var sx = left; sx < right; sx = sx + 1u) {
            bottom_sum += high_pixel(sx, top - 1u);
            top_sum += high_pixel(sx, top);
        }
        let columns = f32(right - left);
        averaged = bottom_sum * ((1.0 - fraction) / columns) + top_sum * (fraction / columns);
        averaged = vec4<f32>(high_to_u16_sample(averaged.x), high_to_u16_sample(averaged.y), high_to_u16_sample(averaged.z), high_to_u16_sample(averaged.w));
    } else {
        let hfrac = (fract(leftf) + fract(rightf)) * 0.5;
        let vfrac = (fract(topf) + fract(bottomf)) * 0.5;
        let x0 = right - 1u;
        let y0 = top - 1u;
        let bl = high_pixel(x0, y0);
        let tl = high_pixel(x0, y0 + 1u);
        let br = high_pixel(x0 + 1u, y0);
        let tr = high_pixel(x0 + 1u, y0 + 1u);
        averaged = mix(mix(bl, br, hfrac), mix(tl, tr, hfrac), vfrac);
        averaged = vec4<f32>(high_to_u16_sample(averaged.x), high_to_u16_sample(averaged.y), high_to_u16_sample(averaged.z), high_to_u16_sample(averaged.w));
    }
    return vec4<u32>(high_display_byte(averaged.x, false), high_display_byte(averaged.y, false), high_display_byte(averaged.z, false), high_display_byte(averaged.w, true));
}

@compute @workgroup_size(8, 8, 1)
fn admission_high(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.admitted.x || gid.y >= params.admitted.y { return; }
    let pixel = high_admission_pixel(gid.x, gid.y);
    store_packed(gid.y * params.admitted.x + gid.x, pixel.x | (pixel.y << 8u) | (pixel.z << 16u) | (pixel.w << 24u));
}

fn get_channel(word: u32, channel: u32) -> f32 {
    return f32((word >> (channel * 8u)) & 255u);
}

fn store_packed(index: u32, value: u32) {
    atomicStore(&output_words[index], value);
}

@compute @workgroup_size(8, 8, 1)
fn mask_nearest(@builtin(global_invocation_id) gid: vec3<u32>) {
    let source_width = params.source.x;
    let source_height = params.source.y;
    let width = params.destination.x;
    let height = params.destination.y;
    if gid.x >= width || gid.y >= height { return; }
    let source_x = min(u32(floor((f32(gid.x) + 0.5) * f32(source_width) / f32(width))), source_width - 1u);
    let source_y = min(u32(floor((f32(gid.y) + 0.5) * f32(source_height) / f32(height))), source_height - 1u);
    let source_index = source_y * source_width + source_x;
    var value = source_byte(source_index);
    if params.source.w == 16u {
        let byte_index = source_index * 2u;
        let first = source_byte(byte_index);
        let second = source_byte(byte_index + 1u);
        var sample = first | (second << 8u);
        if params.interpretation.w == 1u { sample = second | (first << 8u); }
        value = (sample + 128u) / 257u;
    }
    store_rgb_byte(gid.y * width + gid.x, value);
}

// Mirrors imageops::thumbnail's bounded area/edge algorithm. This stage also
// performs the legacy RGBA8 quantization before the Lanczos stage.
@compute @workgroup_size(8, 8, 1)
fn admission(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.admitted.x;
    let height = params.admitted.y;
    if gid.x >= width || gid.y >= height { return; }
    let source_width = params.source.x;
    let source_height = params.source.y;
    let xr = f32(source_width) / f32(width);
    let yr = f32(source_height) / f32(height);
    let leftf = f32(gid.x) * xr;
    let rightf = leftf + xr;
    let bottomf = f32(gid.y) * yr;
    let topf = bottomf + yr;
    let left = min(u32(ceil(leftf)), source_width - 1u);
    let right = min(max(u32(ceil(rightf)), left), source_width);
    let bottom = min(u32(ceil(bottomf)), source_height - 1u);
    let top = min(max(u32(ceil(topf)), bottom), source_height);
    var sums = vec4<f32>(0.0);
    if bottom != top && left != right {
        for (var y = bottom; y < top; y = y + 1u) {
            for (var x = left; x < right; x = x + 1u) {
                let p = source_word(x, y);
                sums += vec4<f32>(get_channel(p,0u),get_channel(p,1u),get_channel(p,2u),get_channel(p,3u));
            }
        }
        let count = (right-left)*(top-bottom);
        let rounded = floor((sums + vec4<f32>(f32(count)/2.0)) / f32(count));
        let p = vec4<u32>(rounded);
        store_packed(gid.y*width+gid.x,p.x|(p.y<<8u)|(p.z<<16u)|(p.w<<24u));
        return;
    }
    if bottom != top {
        let hfrac = (fract(leftf)+fract(rightf))*0.5;
        var a = vec4<f32>(0.0); var b = vec4<f32>(0.0);
        for (var y = bottom; y < top; y = y + 1u) {
            let pa=source_word(right-1u,y); let pb=source_word(right,y);
            a += vec4<f32>(get_channel(pa,0u),get_channel(pa,1u),get_channel(pa,2u),get_channel(pa,3u));
            b += vec4<f32>(get_channel(pb,0u),get_channel(pb,1u),get_channel(pb,2u),get_channel(pb,3u));
        }
        let out=floor((a*(1.0-hfrac)+b*hfrac)/f32(top-bottom));
        let p=vec4<u32>(out); store_packed(gid.y*width+gid.x,p.x|(p.y<<8u)|(p.z<<16u)|(p.w<<24u)); return;
    }
    if left != right {
        let vfrac=(fract(topf)+fract(bottomf))*0.5;
        var a=vec4<f32>(0.0); var b=vec4<f32>(0.0);
        for (var x=left;x<right;x=x+1u) {
            let pa=source_word(x,top-1u); let pb=source_word(x,top);
            a+=vec4<f32>(get_channel(pa,0u),get_channel(pa,1u),get_channel(pa,2u),get_channel(pa,3u));
            b+=vec4<f32>(get_channel(pb,0u),get_channel(pb,1u),get_channel(pb,2u),get_channel(pb,3u));
        }
        let out=floor((a*(1.0-vfrac)+b*vfrac)/f32(right-left));
        let p=vec4<u32>(out); store_packed(gid.y*width+gid.x,p.x|(p.y<<8u)|(p.z<<16u)|(p.w<<24u)); return;
    }
    let hfrac=(fract(leftf)+fract(rightf))*0.5;
    let vfrac=(fract(topf)+fract(bottomf))*0.5;
    let x=right-1u; let y=top-1u;
    let bl=source_word(x,y); let tl=source_word(x,y+1u);
    let br=source_word(x+1u,y); let tr=source_word(x+1u,y+1u);
    let out=vec4<f32>(
        mix(mix(get_channel(bl,0u),get_channel(br,0u),hfrac),mix(get_channel(tl,0u),get_channel(tr,0u),hfrac),vfrac),
        mix(mix(get_channel(bl,1u),get_channel(br,1u),hfrac),mix(get_channel(tl,1u),get_channel(tr,1u),hfrac),vfrac),
        mix(mix(get_channel(bl,2u),get_channel(br,2u),hfrac),mix(get_channel(tl,2u),get_channel(tr,2u),hfrac),vfrac),
        mix(mix(get_channel(bl,3u),get_channel(br,3u),hfrac),mix(get_channel(tl,3u),get_channel(tr,3u),hfrac),vfrac));
    let p=vec4<u32>(floor(out)); store_packed(gid.y*width+gid.x,p.x|(p.y<<8u)|(p.z<<16u)|(p.w<<24u));
}

fn admitted_channel(x:u32,y:u32,c:u32)->f32 {
    let p=input_words[y*params.admitted.x+x];
    return get_channel(p,c);
}

// image::resize performs vertical sampling first and retains float32 values.
@compute @workgroup_size(8, 8, 1)
fn lanczos_vertical(@builtin(global_invocation_id) gid: vec3<u32>) {
    let sw=params.admitted.x; let sh=params.admitted.y;
    let dh=params.destination.y;
    if gid.x>=sw || gid.y>=dh { return; }
    let header=params.destination.z+gid.y*3u;
    let left=weight_words[header];
    let count=weight_words[header+1u];
    let weights=weight_words[header+2u];
    var result=vec4<f32>(0.0);
    for(var tap=0u;tap<count;tap=tap+1u){
        let weight=bitcast<f32>(weight_words[weights+tap]);
        for(var c=0u;c<4u;c=c+1u){ result[c]+=admitted_channel(gid.x,left+tap,c)*weight; }
    }
    let index=(gid.y*sw+gid.x)*4u;
    atomicStore(&output_words[index],bitcast<u32>(result.x));
    atomicStore(&output_words[index+1u],bitcast<u32>(result.y));
    atomicStore(&output_words[index+2u],bitcast<u32>(result.z));
    atomicStore(&output_words[index+3u],bitcast<u32>(result.w));
}

fn vertical_channel(x:u32,y:u32,c:u32)->f32 {
    let index=(y*params.admitted.x+x)*4u+c;
    return bitcast<f32>(input_words[index]);
}
fn store_rgb_byte(index:u32,value:u32) {
    let word=index/4u; let shift=(index%4u)*8u;
    atomicOr(&output_words[word],(value&255u)<<shift);
}

@compute @workgroup_size(8, 8, 1)
fn lanczos_horizontal(@builtin(global_invocation_id) gid: vec3<u32>) {
    let sw=params.admitted.x; let sh=params.destination.y;
    let dw=params.destination.x;
    if gid.x>=dw || gid.y>=sh { return; }
    let header=params.destination.w+gid.x*3u;
    let left=weight_words[header];
    let count=weight_words[header+1u];
    let weights=weight_words[header+2u];
    var result=vec3<f32>(0.0);
    for(var tap=0u;tap<count;tap=tap+1u){
        let weight=bitcast<f32>(weight_words[weights+tap]);
        for(var c=0u;c<3u;c=c+1u){ result[c]+=vertical_channel(left+tap,gid.y,c)*weight; }
    }
    if params.admitted.z == 1u {
        let debug_base=(gid.y*dw+gid.x)*3u;
        atomicStore(&output_words[debug_base],bitcast<u32>(result.x));
        atomicStore(&output_words[debug_base+1u],bitcast<u32>(result.y));
        atomicStore(&output_words[debug_base+2u],bitcast<u32>(result.z));
        return;
    }
    let base=(gid.y*dw+gid.x)*3u;
    store_rgb_byte(base,u32(floor(clamp(result.x,0.0,255.0)+0.5)));
    store_rgb_byte(base+1u,u32(floor(clamp(result.y,0.0,255.0)+0.5)));
    store_rgb_byte(base+2u,u32(floor(clamp(result.z,0.0,255.0)+0.5)));
}
"#;

struct PipelineSet {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    admission: wgpu::ComputePipeline,
    admission_high: wgpu::ComputePipeline,
    vertical: wgpu::ComputePipeline,
    horizontal: wgpu::ComputePipeline,
    mask_nearest: wgpu::ComputePipeline,
    validate_float_source: wgpu::ComputePipeline,
}

struct FramePackPipeline {
    context: Arc<GpuContext>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

const FRAME_PACK_WGSL: &str = r#"
struct Params { bits: u32, pad0: u32, pad1: u32, pad2: u32 };
@group(0) @binding(0) var source_frame: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> output_words: array<atomic<u32>>;
@group(0) @binding(2) var<uniform> params: Params;

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 { return v / 12.92; }
    return pow((v + 0.055) / 1.055, 2.4);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let size = textureDimensions(source_frame);
    if (gid.x >= size.x || gid.y >= size.y) { return; }
    var sample = textureLoad(source_frame, vec2<i32>(gid.xy), 0);
    if params.bits == 32u {
        sample = vec4<f32>(srgb_to_linear(sample.x), srgb_to_linear(sample.y), srgb_to_linear(sample.z), sample.w);
        let base = (gid.y * size.x + gid.x) * 4u;
        atomicStore(&output_words[base], bitcast<u32>(sample.x));
        atomicStore(&output_words[base + 1u], bitcast<u32>(sample.y));
        atomicStore(&output_words[base + 2u], bitcast<u32>(sample.z));
        atomicStore(&output_words[base + 3u], bitcast<u32>(sample.w));
        return;
    }
    if params.bits == 16u {
        let r = u32(floor(clamp(sample.x, 0.0, 1.0) * 65535.0 + 0.5));
        let g = u32(floor(clamp(sample.y, 0.0, 1.0) * 65535.0 + 0.5));
        let b = u32(floor(clamp(sample.z, 0.0, 1.0) * 65535.0 + 0.5));
        let a = u32(floor(clamp(sample.w, 0.0, 1.0) * 65535.0 + 0.5));
        let base = (gid.y * size.x + gid.x) * 2u;
        atomicStore(&output_words[base], r | (g << 16u));
        atomicStore(&output_words[base + 1u], b | (a << 16u));
        return;
    }
    let r = u32(floor(clamp(sample.x, 0.0, 1.0) * 255.0 + 0.5));
    let g = u32(floor(clamp(sample.y, 0.0, 1.0) * 255.0 + 0.5));
    let b = u32(floor(clamp(sample.z, 0.0, 1.0) * 255.0 + 0.5));
    let a = u32(floor(clamp(sample.w, 0.0, 1.0) * 255.0 + 0.5));
    atomicStore(&output_words[gid.y * size.x + gid.x], r | (g << 8u) | (b << 16u) | (a << 24u));
}
"#;

static FRAME_PACK_PIPELINE: OnceLock<Mutex<Option<Arc<FramePackPipeline>>>> = OnceLock::new();

static PIPELINE: OnceLock<Mutex<Option<Arc<PipelineSet>>>> = OnceLock::new();

fn frame_pack_pipeline(context: Arc<GpuContext>) -> Result<Arc<FramePackPipeline>> {
    let cache = FRAME_PACK_PIPELINE.get_or_init(Default::default);
    let mut guard = cache.lock().map_err(|_| {
        fail(
            "GPU_ANALYSIS_ERROR",
            "frame-pack pipeline cache lock poisoned",
        )
    })?;
    if let Some(installed) = guard.as_ref() {
        if !Arc::ptr_eq(&installed.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "frame-pack pipeline belongs to another GPU context",
            ));
        }
        return Ok(installed.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_ANALYSIS_ERROR", "shared pipeline lock poisoned"))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU analysis resident-frame packing layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                    count: None,
                },
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GPU analysis resident-frame packing pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU analysis resident-frame packing kernel"),
            source: wgpu::ShaderSource::Wgsl(FRAME_PACK_WGSL.into()),
        });
    let pipeline = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU analysis resident-frame packing"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    drop(_pipeline_guard);
    let installed = Arc::new(FramePackPipeline {
        context,
        layout,
        pipeline,
    });
    *guard = Some(installed.clone());
    Ok(installed)
}

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-analysis", &message.to_string())
}

fn pipeline(context: Arc<GpuContext>) -> Result<Arc<PipelineSet>> {
    let cache = PIPELINE.get_or_init(Default::default);
    let mut guard = cache
        .lock()
        .map_err(|_| fail("GPU_ANALYSIS_ERROR", "pipeline cache lock poisoned"))?;
    if let Some(installed) = guard.as_ref() {
        if !Arc::ptr_eq(&installed.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "analysis pipeline belongs to another GPU context",
            ));
        }
        return Ok(installed.clone());
    }
    let _pipeline_guard = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("GPU_ANALYSIS_ERROR", "shared pipeline lock poisoned"))?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GPU analysis raw byte pipeline layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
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
    let layout_ref = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GPU analysis pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GPU analysis kernels"),
            source: wgpu::ShaderSource::Wgsl(ANALYSIS_WGSL.into()),
        });
    let make = |label, entry_point| {
        context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&layout_ref),
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
    };
    let admission = make("GPU analysis thumbnail admission", "admission");
    let admission_high = make(
        "GPU high-depth analysis thumbnail admission",
        "admission_high",
    );
    let vertical = make("GPU analysis Lanczos vertical", "lanczos_vertical");
    let horizontal = make("GPU analysis Lanczos horizontal", "lanczos_horizontal");
    let mask_nearest = make("GPU analysis mask nearest resize", "mask_nearest");
    let validate_float_source = make(
        "GPU analysis finite float validation",
        "validate_float_source",
    );
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    drop(_pipeline_guard);
    let installed = Arc::new(PipelineSet {
        context,
        layout,
        admission,
        admission_high,
        vertical,
        horizontal,
        mask_nearest,
        validate_float_source,
    });
    *guard = Some(installed.clone());
    Ok(installed)
}

/// Produce the legacy bounded analysis input using GPU-only pixel operations.
/// Only packed RGB24 bytes (at most 512×512×3) cross back to the host.
pub fn prepare_rgb8(
    decoded: &DecodedRaster,
    source: AnalysisSource,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<PreparedAnalysisRgb8> {
    prepare_rgb8_bounded(decoded, source, MAX_ANALYSIS_DIMENSION, cancelled)
}

/// Produce a bounded analysis input at the caller's legacy long-edge size.
/// Camera's broker uses 640 pixels; callers such as OpenMVG may request up to
/// the 1920-pixel admission bound. Roto Brush keeps the 512-pixel wrapper.
pub fn prepare_rgb8_bounded(
    decoded: &DecodedRaster,
    source: AnalysisSource,
    max_long_edge: u32,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<PreparedAnalysisRgb8> {
    prepare_rgb8_bounded_input(decoded, source, max_long_edge, cancelled, None)
}

fn prepare_resident_rgb8_bounded(
    frame: &crate::gpu_frame::GpuFrame,
    sample_bits: u8,
    source: AnalysisSource,
    max_long_edge: u32,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<PreparedAnalysisRgb8> {
    let decoded = DecodedRaster {
        source_color: None,
        width: frame.width(),
        height: frame.height(),
        channels: 4,
        sample_bits: u32::from(sample_bits),
        // 8-bit resident frames contain encoded bytes; high-depth frames are
        // converted to straight linear float samples by the GPU pack pass.
        transfer_srgb: false,
        source_transfer: 0,
        source_primaries: 0,
        channel_order: ChannelOrder::Native,
        alpha_mode: AlphaMode::Straight,
        bytes: Arc::from([]),
    };
    prepare_rgb8_bounded_input(&decoded, source, max_long_edge, cancelled, Some(frame))
}

fn prepare_rgb8_bounded_input(
    decoded: &DecodedRaster,
    source: AnalysisSource,
    max_long_edge: u32,
    cancelled: &std::sync::atomic::AtomicBool,
    resident_frame: Option<&crate::gpu_frame::GpuFrame>,
) -> Result<PreparedAnalysisRgb8> {
    use std::sync::atomic::Ordering;
    if cancelled.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "analysis preparation cancelled"));
    }
    if max_long_edge == 0 || max_long_edge > MAX_ANALYSIS_LONG_EDGE {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "analysis long edge must be between 1 and 1920 pixels",
        ));
    }
    if !matches!(decoded.sample_bits, 8 | 16 | 32) {
        return Err(fail(
            "UNSUPPORTED_MEDIA_FORMAT",
            "raw analysis supports only 8-, 16-, or 32-bit decoded pixels",
        ));
    }
    if source.decode_identity.is_empty()
        || source.decode_identity.len() > 4096
        || source.decoder.len() > 128
        || (resident_frame.is_none() && source.full_dimensions != [decoded.width, decoded.height])
        || !source.pixel_aspect.is_finite()
        || source.pixel_aspect <= 0.0
        || (source.pixel_aspect - 1.0).abs() > 1e-6
        || !matches!(source.orientation_degrees, 0 | 90 | 180 | 270)
    {
        return Err(fail(
            "INVALID_VALUE",
            "analysis source identity or geometry is invalid",
        ));
    }
    source.requested_time.validated()?;
    source.actual_pts.validated()?;
    let expected = u64::from(decoded.width)
        .checked_mul(u64::from(decoded.height))
        .and_then(|n| n.checked_mul(u64::from(decoded.channels)))
        .and_then(|n| n.checked_mul(u64::from(decoded.sample_bits / 8)))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "source size overflow"))?;
    if decoded.width == 0
        || decoded.height == 0
        || decoded.width > 8192
        || decoded.height > 8192
        || !matches!(decoded.channels, 1..=4)
        || (resident_frame.is_none() && expected != decoded.bytes.len() as u64)
        || expected > MAX_INPUT_BYTES
    {
        return Err(fail(
            "UNSUPPORTED_MEDIA_FORMAT",
            "decoded source layout is invalid or exceeds bounds",
        ));
    }
    if (decoded.channel_order == ChannelOrder::Bgra && decoded.channels != 4)
        || (decoded.channel_order == ChannelOrder::Bgr && decoded.channels != 3)
    {
        return Err(fail(
            "UNSUPPORTED_MEDIA_FORMAT",
            "BGR/BGRA channel order does not match the packed channel count",
        ));
    }
    if decoded.alpha_mode == AlphaMode::Premultiplied && !matches!(decoded.channels, 2 | 4) {
        return Err(fail(
            "UNSUPPORTED_MEDIA_FORMAT",
            "premultiplied analysis input has no alpha channel",
        ));
    }
    if decoded.sample_bits > 8 && decoded.alpha_mode == AlphaMode::Premultiplied {
        return Err(fail(
            "UNSUPPORTED_MEDIA_FORMAT",
            "high-depth analysis input must use straight or opaque alpha",
        ));
    }
    if source.full_dimensions[0] == 0
        || source.full_dimensions[1] == 0
        || source.full_dimensions.iter().any(|v| *v > 8192)
    {
        return Err(fail(
            "INVALID_VALUE",
            "full source dimensions are outside bounds",
        ));
    }
    let admitted = if decoded.width > ADMISSION_WIDTH || decoded.height > ADMISSION_HEIGHT {
        let ratio = (f64::from(ADMISSION_WIDTH) / f64::from(decoded.width))
            .min(f64::from(ADMISSION_HEIGHT) / f64::from(decoded.height));
        (
            (f64::from(decoded.width) * ratio).round().max(1.0) as u32,
            (f64::from(decoded.height) * ratio).round().max(1.0) as u32,
        )
    } else {
        (decoded.width, decoded.height)
    };
    let scale = (f64::from(max_long_edge)
        / f64::from(source.full_dimensions[0].max(source.full_dimensions[1])))
    .min(1.0);
    let width = (f64::from(source.full_dimensions[0]) * scale)
        .round()
        .max(1.0) as u32;
    let height = (f64::from(source.full_dimensions[1]) * scale)
        .round()
        .max(1.0) as u32;
    let bytes = if resident_frame.is_some() {
        expected
    } else {
        decoded.bytes.len() as u64
    };
    if bytes > MAX_INPUT_BYTES
        || u64::from(admitted.0) * u64::from(admitted.1) > 1920 * 1080
        || u64::from(width) * u64::from(height) * 3 > MAX_OUTPUT_BYTES
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "analysis buffers exceed configured bounds",
        ));
    }

    let context = gpu_context::shared().map_err(|e| fail("GPU_UNAVAILABLE", e))?;
    let pipelines = pipeline(context.clone())?;
    let source_words = resident_frame
        .is_none()
        .then(|| padded_words(&decoded.bytes));
    let (weight_bytes, horizontal_header_offset) =
        lanczos_table(admitted.0, admitted.1, width, height);
    let admitted_count = u64::from(admitted.0) * u64::from(admitted.1);
    let output_bytes = u64::from(width) * u64::from(height) * 3;
    let output_words = output_bytes.div_ceil(4);
    let source_storage_bytes = source_words
        .as_ref()
        .map_or(bytes.div_ceil(4) * 4, |words| words.len() as u64);
    let admitted_storage_bytes = admitted_count * 4;
    let intermediate_storage_bytes = u64::from(admitted.0) * u64::from(height) * 16;
    let output_storage_bytes = output_words * 4;
    let weight_storage_bytes = weight_bytes.len() as u64;
    let device_limits = context.device.limits();
    let max_storage = device_limits.max_storage_buffer_binding_size;
    if [
        source_storage_bytes,
        admitted_storage_bytes,
        intermediate_storage_bytes,
        output_storage_bytes,
        weight_storage_bytes,
    ]
    .iter()
    .any(|size| *size > max_storage || *size > device_limits.max_buffer_size)
        || admitted.0.div_ceil(8) > device_limits.max_compute_workgroups_per_dimension
        || admitted.1.div_ceil(8) > device_limits.max_compute_workgroups_per_dimension
        || width.div_ceil(8) > device_limits.max_compute_workgroups_per_dimension
        || height.div_ceil(8) > device_limits.max_compute_workgroups_per_dimension
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "raw analysis buffers or dispatch exceed requested GPU device limits",
        ));
    }
    let transient_bytes = [
        source_storage_bytes,
        4, // source validation status
        admitted_storage_bytes,
        intermediate_storage_bytes,
        output_storage_bytes,
        weight_storage_bytes,
        64,                   // uniform parameters
        output_storage_bytes, // packed result staging
        if decoded.sample_bits == 32 { 4 } else { 0 },
    ]
    .into_iter()
    .try_fold(0u64, |sum, bytes| sum.checked_add(bytes))
    .ok_or_else(|| fail("LIMIT_EXCEEDED", "analysis scratch byte count overflow"))?;
    #[cfg(test)]
    let transient_bytes = transient_bytes
        .checked_add(admitted_storage_bytes)
        .and_then(|sum| sum.checked_add(output_bytes * 4))
        .and_then(|sum| sum.checked_add(output_bytes * 4))
        .and_then(|sum| sum.checked_add(64))
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "analysis oracle scratch size overflow"))?;
    let mut transient_reservation =
        context.reserve_transient(transient_bytes, "GPU analysis preparation scratch")?;
    let source_buffer = if let Some(words) = source_words.as_ref() {
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("GPU analysis raw decoded bytes"),
                contents: words,
                usage: wgpu::BufferUsages::STORAGE
                    | if cfg!(test) {
                        wgpu::BufferUsages::COPY_SRC
                    } else {
                        wgpu::BufferUsages::empty()
                    },
            })
    } else {
        context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU analysis resident video analysis bytes"),
            size: source_storage_bytes,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | if cfg!(test) {
                    wgpu::BufferUsages::COPY_SRC
                } else {
                    wgpu::BufferUsages::empty()
                },
            mapped_at_creation: false,
        })
    };
    if let Some(frame) = resident_frame {
        if frame.width() != decoded.width || frame.height() != decoded.height {
            return Err(fail(
                "INVALID_VALUE",
                "resident analysis frame dimensions do not match its source metadata",
            ));
        }
        if !Arc::ptr_eq(&frame.context(), &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "resident analysis frame belongs to another GPU context",
            ));
        }
        let pack = frame_pack_pipeline(context.clone())?;
        let source_view = frame
            .texture()
            .create_view(&wgpu::TextureViewDescriptor::default());
        let pack_params = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("GPU analysis resident-frame precision"),
                contents: &[decoded.sample_bits, 0, 0, 0]
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("GPU analysis resident frame input bindings"),
                layout: &pack.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: source_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: pack_params.as_entire_binding(),
                    },
                ],
            });
        let mut pack_encoder =
            context
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Pack resident video pixels for GPU analysis"),
                });
        {
            let mut pass = pack_encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("GPU video analysis byte-domain input"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pack.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(decoded.width.div_ceil(8), decoded.height.div_ceil(8), 1);
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(fail(
                "CANCELLED",
                "analysis cancelled before resident-frame conversion",
            ));
        }
        let packed = context.queue.submit([pack_encoder.finish()]);
        transient_reservation.track_submission(&packed);
    }
    let status_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU analysis validation status"),
            contents: &[0u8; 4],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let admitted_usage = {
        let usage = wgpu::BufferUsages::STORAGE;
        #[cfg(test)]
        {
            usage | wgpu::BufferUsages::COPY_SRC
        }
        #[cfg(not(test))]
        {
            usage
        }
    };
    let admitted_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU analysis admitted RGBA8"),
        size: admitted_count * 4,
        usage: admitted_usage,
        mapped_at_creation: false,
    });
    let intermediate_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU analysis Lanczos float intermediate"),
        size: intermediate_storage_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let output_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU analysis packed RGB24"),
            contents: &vec![0u8; output_words as usize * 4],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    #[cfg(test)]
    let debug_output_storage_bytes = output_bytes * 4;
    #[cfg(test)]
    let debug_output_buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU analysis Lanczos float oracle"),
        size: debug_output_storage_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let weight_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU analysis Lanczos coefficients"),
            contents: &weight_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
    #[cfg(test)]
    let admission_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU analysis admission oracle readback"),
        size: admitted_storage_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    #[cfg(test)]
    let source_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU analysis source RGB8 oracle readback"),
        size: source_storage_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let params = Params {
        source: [
            decoded.width,
            decoded.height,
            decoded.channels,
            decoded.sample_bits,
        ],
        interpretation: [
            u32::from(matches!(
                decoded.channel_order,
                ChannelOrder::Bgra | ChannelOrder::Bgr
            )),
            match decoded.alpha_mode {
                AlphaMode::Straight => 0,
                AlphaMode::Premultiplied => 1,
                AlphaMode::Opaque => 2,
            },
            u32::from(decoded.transfer_srgb),
            u32::from(cfg!(target_endian = "big")),
        ],
        admitted: [admitted.0, admitted.1, 0, 0],
        destination: [width, height, 0, horizontal_header_offset],
    };
    #[cfg(test)]
    let debug_uniform = {
        let mut debug_params = params;
        debug_params.admitted[2] = 1;
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("GPU analysis Lanczos float oracle uniform"),
                contents: &debug_params.bytes(),
                usage: wgpu::BufferUsages::UNIFORM,
            })
    };
    let uniform = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU analysis uniform"),
            contents: &params.bytes(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU analysis RGB24 readback"),
        size: output_words * 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let status_staging = (decoded.sample_bits == 32).then(|| {
        context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU analysis validation status readback"),
            size: 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    });
    #[cfg(test)]
    let debug_staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU analysis Lanczos float oracle readback"),
        size: debug_output_storage_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let admission_bg = make_bind_group(
        &context.device,
        &pipelines.layout,
        &source_buffer,
        &admitted_buffer,
        &uniform,
        &weight_buffer,
        &status_buffer,
        "GPU analysis admission bindings",
    );
    let vertical_bg = make_bind_group(
        &context.device,
        &pipelines.layout,
        &admitted_buffer,
        &intermediate_buffer,
        &uniform,
        &weight_buffer,
        &status_buffer,
        "GPU analysis vertical bindings",
    );
    let horizontal_bg = make_bind_group(
        &context.device,
        &pipelines.layout,
        &intermediate_buffer,
        &output_buffer,
        &uniform,
        &weight_buffer,
        &status_buffer,
        "GPU analysis horizontal bindings",
    );
    #[cfg(test)]
    let debug_horizontal_bg = make_bind_group(
        &context.device,
        &pipelines.layout,
        &intermediate_buffer,
        &debug_output_buffer,
        &debug_uniform,
        &weight_buffer,
        &status_buffer,
        "GPU analysis Lanczos float oracle bindings",
    );
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU analysis prepare RGB8"),
        });
    if decoded.sample_bits == 32 {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU analysis finite float validation"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.validate_float_source);
        pass.set_bind_group(0, &admission_bg, &[]);
        pass.dispatch_workgroups(decoded.width.div_ceil(8), decoded.height.div_ceil(8), 1);
    }
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU analysis admission thumbnail"),
            timestamp_writes: None,
        });
        pass.set_pipeline(if decoded.sample_bits == 8 {
            &pipelines.admission
        } else {
            &pipelines.admission_high
        });
        pass.set_bind_group(0, &admission_bg, &[]);
        pass.dispatch_workgroups(admitted.0.div_ceil(8), admitted.1.div_ceil(8), 1);
    }
    #[cfg(test)]
    encoder.copy_buffer_to_buffer(
        &admitted_buffer,
        0,
        &admission_staging,
        0,
        admitted_storage_bytes,
    );
    #[cfg(test)]
    encoder.copy_buffer_to_buffer(&source_buffer, 0, &source_staging, 0, source_storage_bytes);
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU analysis vertical Lanczos"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.vertical);
        pass.set_bind_group(0, &vertical_bg, &[]);
        pass.dispatch_workgroups(admitted.0.div_ceil(8), height.div_ceil(8), 1);
    }
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU analysis horizontal Lanczos and RGB pack"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.horizontal);
        pass.set_bind_group(0, &horizontal_bg, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    #[cfg(test)]
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU analysis Lanczos float oracle"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.horizontal);
        pass.set_bind_group(0, &debug_horizontal_bg, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    #[cfg(test)]
    encoder.copy_buffer_to_buffer(
        &debug_output_buffer,
        0,
        &debug_staging,
        0,
        debug_output_storage_bytes,
    );
    encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging, 0, output_words * 4);
    if let Some(status_staging) = status_staging.as_ref() {
        encoder.copy_buffer_to_buffer(&status_buffer, 0, status_staging, 0, 4);
    }
    let submission = context.queue.submit([encoder.finish()]);
    transient_reservation.track_submission(&submission);
    let mapped = map_read(&context, &staging, Some(submission))?;
    if let Some(status_staging) = status_staging.as_ref() {
        let status = map_read(&context, status_staging, None)?;
        if u32::from_le_bytes(status[..4].try_into().expect("four byte status")) != 0 {
            return Err(fail(
                "INVALID_VALUE",
                "analysis source contains a non-finite float sample",
            ));
        }
    }
    #[cfg(test)]
    let admission_rgba8 = map_read(&context, &admission_staging, None)?
        .chunks_exact(4)
        .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]])
        .collect::<Vec<_>>();
    #[cfg(test)]
    let source_input_bytes =
        map_read(&context, &source_staging, None)?[..expected as usize].to_vec();
    #[cfg(test)]
    let lanczos_rgb_f32 = map_read(&context, &debug_staging, None)?
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().expect("four byte float")))
        .collect::<Vec<_>>()
        .chunks_exact(3)
        .map(|rgb| [rgb[0], rgb[1], rgb[2]])
        .collect::<Vec<_>>();
    if cancelled.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "analysis preparation cancelled"));
    }
    Ok(PreparedAnalysisRgb8 {
        width,
        height,
        admission_dimensions: [admitted.0, admitted.1],
        source,
        rgb: mapped[..output_bytes as usize].to_vec(),
        #[cfg(test)]
        admission_rgba8,
        #[cfg(test)]
        lanczos_rgb_f32,
        #[cfg(test)]
        source_input_bytes,
    })
}

/// Prepare a decoded video frame for a legacy RGB8 analysis helper. Packed
/// native-helper frames keep the established raw-byte path. FFmpeg fallback
/// planes are converted, oriented and packed into the analysis byte domain on
/// the GPU, then pass through the same bounded thumbnail and pinned Lanczos
/// stages as still images. Only the final bounded RGB8 helper input is read.
pub fn prepare_video_rgb8_bounded(
    decoded: &crate::media::DecodedVideoFrame,
    source: AnalysisSource,
    max_long_edge: u32,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<PreparedAnalysisRgb8> {
    match &decoded.pixels {
        crate::media::DecodedVideoPixels::Packed(raster) => {
            prepare_rgb8_bounded(raster, source, max_long_edge, cancelled)
        }
        crate::media::DecodedVideoPixels::Planar(_) => {
            use std::sync::atomic::Ordering;
            if cancelled.load(Ordering::Acquire) {
                return Err(fail("CANCELLED", "analysis preparation cancelled"));
            }
            if max_long_edge == 0 || max_long_edge > MAX_ANALYSIS_LONG_EDGE {
                return Err(fail(
                    "LIMIT_EXCEEDED",
                    "analysis long edge must be between 1 and 1920 pixels",
                ));
            }
            if source.decode_identity.is_empty()
                || source.decode_identity.len() > 4096
                || source.full_dimensions != decoded.full_size
                || source.decoder.len() > 128
                || !source.pixel_aspect.is_finite()
                || source.pixel_aspect <= 0.0
                || !matches!(source.orientation_degrees, 0 | 90 | 180 | 270)
                || !source.orientation_applied
            {
                return Err(fail(
                    "INVALID_VALUE",
                    "analysis source identity or geometry is invalid",
                ));
            }
            source.requested_time.validated()?;
            source.actual_pts.validated()?;
            let [full_width, full_height] = decoded.full_size;
            if full_width == 0 || full_height == 0 || full_width > 8192 || full_height > 8192 {
                return Err(fail(
                    "LIMIT_EXCEEDED",
                    "video analysis dimensions exceed bounds",
                ));
            }
            if decoded.display_size != [full_width, full_height] {
                return Err(fail(
                    "INVALID_VALUE",
                    "oriented display extent does not match video analysis source",
                ));
            }
            let sample_bits = match &decoded.pixels {
                crate::media::DecodedVideoPixels::Planar(planes) => planes.sample_bits,
                crate::media::DecodedVideoPixels::Packed(_) => unreachable!(),
            };
            let gpu = crate::gpu_media::upload_video_frame_analysis_cached(
                &source.decode_identity,
                decoded,
                full_width,
                full_height,
                decoded.pts,
                8,
                false,
                &|| cancelled.load(Ordering::Acquire),
            )?;
            prepare_resident_rgb8_bounded(
                &gpu,
                if sample_bits > 8 { 32 } else { 8 },
                source,
                max_long_edge,
                cancelled,
            )
        }
    }
}

/// Convert a one-channel 8- or 16-bit prior mask to Luma8 and resize with the pinned image crate's
/// nearest-neighbor coordinate mapping. Only the codec-decoded source and
/// final bounded mask cross the host boundary; sampling runs on the GPU.
pub fn resize_mask_nearest(
    decoded: &DecodedRaster,
    target: [u32; 2],
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Vec<u8>> {
    use std::sync::atomic::Ordering;
    if cancelled.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "mask resize cancelled"));
    }
    let source_bytes = u64::from(decoded.width)
        .checked_mul(u64::from(decoded.height))
        .and_then(|pixels| pixels.checked_mul(u64::from(decoded.sample_bits / 8)))
        .unwrap_or(u64::MAX);
    let output_bytes = u64::from(target[0]) * u64::from(target[1]);
    if decoded.width == 0
        || decoded.height == 0
        || decoded.width > 8192
        || decoded.height > 8192
        || decoded.channels != 1
        || !matches!(decoded.sample_bits, 8 | 16)
        || decoded.alpha_mode != AlphaMode::Opaque
        || decoded.channel_order != ChannelOrder::Native
        || decoded.bytes.len() as u64 != source_bytes
        || source_bytes > MAX_INPUT_BYTES
        || target.contains(&0)
        || target.iter().any(|dimension| *dimension > 8192)
        || output_bytes > MAX_INPUT_BYTES
    {
        return Err(fail(
            "UNSUPPORTED_MEDIA_FORMAT",
            "prior mask must be bounded, one-channel 8- or 16-bit data with valid target dimensions",
        ));
    }
    let context = gpu_context::shared().map_err(|e| fail("GPU_UNAVAILABLE", e))?;
    let pipelines = pipeline(context.clone())?;
    let input_words = padded_words(&decoded.bytes);
    let output_word_count = output_bytes.div_ceil(4);
    let output_storage_bytes = output_word_count * 4;
    let device_limits = context.device.limits();
    let max_storage = device_limits.max_storage_buffer_binding_size;
    if input_words.len() as u64 > max_storage
        || output_storage_bytes > max_storage
        || output_storage_bytes > device_limits.max_buffer_size
        || target[0].div_ceil(8) > device_limits.max_compute_workgroups_per_dimension
        || target[1].div_ceil(8) > device_limits.max_compute_workgroups_per_dimension
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "prior mask buffers or dispatch exceed requested GPU device limits",
        ));
    }
    let input = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU prior mask input"),
            contents: &input_words,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let output = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU resized prior mask"),
            contents: &vec![0u8; output_storage_bytes as usize],
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let params = Params {
        source: [decoded.width, decoded.height, 1, decoded.sample_bits],
        interpretation: [0, 2, 0, u32::from(cfg!(target_endian = "big"))],
        admitted: [0; 4],
        destination: [target[0], target[1], 0, 0],
    };
    let uniform = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU prior mask resize uniform"),
            contents: &params.bytes(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let dummy_weights = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU prior mask unused coefficients"),
            contents: &[0u8; 4],
            usage: wgpu::BufferUsages::STORAGE,
        });
    let dummy_status = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU prior mask status"),
            contents: &[0u8; 4],
            usage: wgpu::BufferUsages::STORAGE,
        });
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU resized prior mask readback"),
        size: output_storage_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bindings = make_bind_group(
        &context.device,
        &pipelines.layout,
        &input,
        &output,
        &uniform,
        &dummy_weights,
        &dummy_status,
        "GPU prior mask resize bindings",
    );
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPU prior mask nearest resize"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU prior mask nearest resize"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.mask_nearest);
        pass.set_bind_group(0, &bindings, &[]);
        pass.dispatch_workgroups(target[0].div_ceil(8), target[1].div_ceil(8), 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_storage_bytes);
    let submission = context.queue.submit([encoder.finish()]);
    let mapped = map_read(&context, &staging, Some(submission))?;
    if cancelled.load(Ordering::Acquire) {
        return Err(fail("CANCELLED", "mask resize cancelled"));
    }
    Ok(mapped[..output_bytes as usize].to_vec())
}

fn padded_words(bytes: &[u8]) -> Vec<u8> {
    let mut words = vec![0u8; (bytes.len() + 3) & !3];
    words[..bytes.len()].copy_from_slice(bytes);
    words
}

struct AxisWeights {
    headers: Vec<(u32, u32)>,
    coefficients: Vec<f32>,
}

fn sinc_f32(value: f32) -> f32 {
    let angle = value * std::f32::consts::PI;
    if value == 0.0 {
        1.0
    } else {
        angle.sin() / angle
    }
}

fn lanczos3_f32(value: f32) -> f32 {
    if value.abs() < 3.0 {
        sinc_f32(value) * sinc_f32(value / 3.0)
    } else {
        0.0
    }
}

fn axis_weights(source: u32, destination: u32) -> AxisWeights {
    let ratio = source as f32 / destination as f32;
    let sample_ratio = ratio.max(1.0);
    let support = 3.0 * sample_ratio;
    let mut headers = Vec::with_capacity(destination as usize);
    let mut coefficients = Vec::new();
    for output_index in 0..destination {
        let center = (output_index as f32 + 0.5) * ratio;
        let left = ((center - support).floor() as i64).clamp(0, i64::from(source) - 1) as u32;
        let right =
            ((center + support).ceil() as i64).clamp(i64::from(left) + 1, i64::from(source)) as u32;
        let input_center = center - 0.5;
        let first_coefficient = coefficients.len() as u32;
        let mut sum = 0.0f32;
        for sample in left..right {
            let weight = lanczos3_f32((sample as f32 - input_center) / sample_ratio);
            coefficients.push(weight);
            sum += weight;
        }
        for weight in &mut coefficients[first_coefficient as usize..] {
            *weight /= sum;
        }
        headers.push((left, right - left));
    }
    AxisWeights {
        headers,
        coefficients,
    }
}

fn lanczos_table(source_width: u32, source_height: u32, width: u32, height: u32) -> (Vec<u8>, u32) {
    let vertical = axis_weights(source_height, height);
    let horizontal = axis_weights(source_width, width);
    let vertical_header_words = (vertical.headers.len() * 3) as u32;
    let horizontal_header_start = vertical_header_words;
    let vertical_coefficients_start = vertical_header_words + (horizontal.headers.len() * 3) as u32;
    let horizontal_coefficients_start =
        vertical_coefficients_start + vertical.coefficients.len() as u32;
    let mut words = Vec::with_capacity(
        (vertical.headers.len() + horizontal.headers.len()) * 3
            + vertical.coefficients.len()
            + horizontal.coefficients.len(),
    );
    for (coefficient_index, (left, count)) in vertical.headers.iter().enumerate() {
        words.extend([
            *left,
            *count,
            vertical_coefficients_start
                + vertical
                    .headers
                    .iter()
                    .take(coefficient_index)
                    .map(|(_, count)| *count)
                    .sum::<u32>(),
        ]);
    }
    for (coefficient_index, (left, count)) in horizontal.headers.iter().enumerate() {
        words.extend([
            *left,
            *count,
            horizontal_coefficients_start
                + horizontal
                    .headers
                    .iter()
                    .take(coefficient_index)
                    .map(|(_, count)| *count)
                    .sum::<u32>(),
        ]);
    }
    words.extend(vertical.coefficients.iter().map(|value| value.to_bits()));
    words.extend(horizontal.coefficients.iter().map(|value| value.to_bits()));
    let bytes = words
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    (bytes, horizontal_header_start)
}

#[expect(
    clippy::too_many_arguments,
    reason = "This helper binds each ABI resource separately to a fixed analysis layout."
)]
fn make_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    input: &wgpu::Buffer,
    output: &wgpu::Buffer,
    uniform: &wgpu::Buffer,
    weights: &wgpu::Buffer,
    status: &wgpu::Buffer,
    label: &str,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: input.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: output.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: weights.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: status.as_entire_binding(),
            },
        ],
    })
}

fn map_read(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: Option<wgpu::SubmissionIndex>,
) -> Result<Vec<u8>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: submission,
            timeout: Some(Duration::from_secs(30)),
        })
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    receiver
        .recv_timeout(Duration::from_secs(2))
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|e| fail("GPU_READBACK_ERROR", e))?;
    let bytes = mapped.to_vec();
    drop(mapped);
    buffer.unmap();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn analysis_kernels_are_valid_wgsl() {
        for (label, source) in [
            ("analysis resize", ANALYSIS_WGSL),
            ("analysis video frame pack", FRAME_PACK_WGSL),
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|error| panic!("parse {label} WGSL: {error}"));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("validate {label} WGSL: {error:?}"));
        }
    }

    #[test]
    fn analysis_refuses_invalid_orientation_before_gpu_setup() {
        let source = AnalysisSource {
            decode_identity: "fixture".into(),
            requested_time: Time::new(0, 1).unwrap(),
            actual_pts: Time::new(0, 1).unwrap(),
            full_dimensions: [1, 1],
            pixel_aspect: 1.0,
            orientation_degrees: 0,
            orientation_applied: true,
            decoder: "fixture".into(),
        };
        let bytes = DecodedRaster::from_packed(
            1,
            1,
            3,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Opaque,
            vec![1, 2, 3],
        )
        .unwrap();
        let mut invalid_orientation = source;
        invalid_orientation.orientation_degrees = 45;
        assert!(prepare_rgb8(&bytes, invalid_orientation, &AtomicBool::new(false)).is_err());
    }

    fn expected_high_depth_rgb(
        image: image::DynamicImage,
        transfer_srgb: bool,
        max_long_edge: u32,
    ) -> (u32, u32, Vec<u8>) {
        let image = if image.width() > ADMISSION_WIDTH || image.height() > ADMISSION_HEIGHT {
            image.thumbnail(ADMISSION_WIDTH, ADMISSION_HEIGHT)
        } else {
            image
        };
        let (admitted_width, admitted_height) = image.dimensions();
        let mut rgba8 = Vec::with_capacity((admitted_width * admitted_height * 4) as usize);
        for pixel in image.to_rgba32f().pixels() {
            let mut channels = pixel.0;
            channels[3] = channels[3].clamp(0.0, 1.0);
            if transfer_srgb {
                for channel in &mut channels[..3] {
                    *channel = if *channel <= 0.04045 {
                        *channel / 12.92
                    } else {
                        ((*channel + 0.055) / 1.055).powf(2.4)
                    };
                }
            }
            for channel in &channels[..3] {
                let encoded = if *channel <= 0.0031308 {
                    *channel * 12.92
                } else {
                    1.055 * channel.powf(1.0 / 2.4) - 0.055
                };
                rgba8.push((encoded.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            rgba8.push((channels[3] * 255.0).round() as u8);
        }
        let rgba = image::RgbaImage::from_raw(admitted_width, admitted_height, rgba8).unwrap();
        let scale =
            (f64::from(max_long_edge) / f64::from(admitted_width.max(admitted_height))).min(1.0);
        let width = (f64::from(admitted_width) * scale).round().max(1.0) as u32;
        let height = (f64::from(admitted_height) * scale).round().max(1.0) as u32;
        let resized =
            image::imageops::resize(&rgba, width, height, image::imageops::FilterType::Lanczos3);
        (
            width,
            height,
            resized
                .pixels()
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect(),
        )
    }

    fn analysis_source(width: u32, height: u32, identity: &str) -> AnalysisSource {
        AnalysisSource {
            decode_identity: identity.into(),
            requested_time: Time::new(0, 1).unwrap(),
            actual_pts: Time::new(0, 1).unwrap(),
            full_dimensions: [width, height],
            pixel_aspect: 1.0,
            orientation_degrees: 0,
            orientation_applied: true,
            decoder: "native-test-fixture".into(),
        }
    }

    #[test]
    #[ignore = "requires native Metal/DX12 device"]
    fn native_gpu_analysis_u16_thumbnail_and_srgb_match_image_pipeline() {
        let width = 1921;
        let height = 1081;
        let samples = (0..width * height)
            .map(|index| ((index * 193 + index / width * 8191 + 1777) % 65_536) as u16)
            .collect::<Vec<_>>();
        let image16 =
            image::ImageBuffer::<image::Luma<u16>, _>::from_raw(width, height, samples).unwrap();
        let image = image::DynamicImage::ImageLuma16(image16);
        let decoded = DecodedRaster::from_dynamic_image(&image, true).unwrap();
        let source = analysis_source(width, height, "oracle:u16-srgb-admission");
        let expected_admission = image
            .clone()
            .thumbnail(ADMISSION_WIDTH, ADMISSION_HEIGHT)
            .dimensions();
        let (expected_width, expected_height, expected) =
            expected_high_depth_rgb(image.clone(), true, 512);
        let actual = prepare_rgb8(&decoded, source, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            (actual.width, actual.height),
            (expected_width, expected_height)
        );
        assert_eq!(
            actual.admission_dimensions,
            [expected_admission.0, expected_admission.1]
        );
        let differences = actual
            .rgb
            .iter()
            .zip(&expected)
            .filter(|(left, right)| left != right)
            .count();
        assert_eq!(differences, 0, "u16 analysis output must match exactly");
    }

    #[test]
    #[ignore = "requires native Metal/DX12 device"]
    fn native_gpu_analysis_f32_hdr_and_nonfinite_refusal() {
        let width = 7;
        let height = 5;
        let samples = (0..width * height)
            .flat_map(|index| {
                let x = (index % width) as f32;
                let y = (index / width) as f32;
                [
                    (x - 2.0) * 0.75,
                    y * 0.45,
                    0.1 + (x + y) * 0.23,
                    if index % 4 == 0 { 0.0 } else { 0.35 + x * 0.1 },
                ]
            })
            .collect::<Vec<_>>();
        let float_image = image::Rgba32FImage::from_raw(width, height, samples.clone()).unwrap();
        let image = image::DynamicImage::ImageRgba32F(float_image);
        let decoded = DecodedRaster::from_dynamic_image(&image, false).unwrap();
        let (expected_width, expected_height, expected) =
            expected_high_depth_rgb(image.clone(), false, 16);
        let actual = prepare_rgb8_bounded(
            &decoded,
            analysis_source(width, height, "oracle:f32-hdr"),
            16,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            (actual.width, actual.height),
            (expected_width, expected_height)
        );
        assert_eq!(actual.rgb, expected);

        let mut invalid = samples;
        invalid[3] = f32::NAN;
        let invalid_image = image::DynamicImage::ImageRgba32F(
            image::Rgba32FImage::from_raw(width, height, invalid).unwrap(),
        );
        let invalid_decoded = DecodedRaster::from_dynamic_image(&invalid_image, false).unwrap();
        let error = prepare_rgb8_bounded(
            &invalid_decoded,
            analysis_source(width, height, "oracle:f32-nonfinite"),
            16,
            &AtomicBool::new(false),
        )
        .expect_err("nonfinite float source must be rejected");
        assert!(error.to_string().contains("non-finite"));
    }

    #[test]
    #[ignore = "requires native Metal/DX12 device"]
    fn native_gpu_analysis_rgb_matches_legacy_byte_pipeline() {
        let width = 37;
        let height = 23;
        let rgba = (0..width * height)
            .flat_map(|i| {
                let alpha = if i % 9 == 0 {
                    0
                } else {
                    ((i * 17) % 256) as u8
                };
                [
                    ((i * 37) % 256) as u8,
                    ((i * 71) % 256) as u8,
                    ((i * 113) % 256) as u8,
                    alpha,
                ]
            })
            .collect::<Vec<_>>();
        let image = image::RgbaImage::from_raw(width, height, rgba.clone()).unwrap();
        let decoded = DecodedRaster::from_packed(
            width,
            height,
            4,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Straight,
            rgba,
        )
        .unwrap();
        let source = AnalysisSource {
            decode_identity: "oracle:alpha-zero-hidden-rgb".into(),
            requested_time: Time::new(3, 24).unwrap(),
            actual_pts: Time::new(3, 24).unwrap(),
            full_dimensions: [width, height],
            pixel_aspect: 1.0,
            orientation_degrees: 0,
            orientation_applied: true,
            decoder: "test-fixture".into(),
        };
        let cancel = AtomicBool::new(false);
        let actual = prepare_rgb8(&decoded, source.clone(), &cancel).unwrap();
        let scale = (512.0 / f64::from(width.max(height))).min(1.0);
        let out_w = (f64::from(width) * scale).round().max(1.0) as u32;
        let out_h = (f64::from(height) * scale).round().max(1.0) as u32;
        let expected =
            image::imageops::resize(&image, out_w, out_h, image::imageops::FilterType::Lanczos3);
        let expected = expected
            .pixels()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>();
        assert_eq!((actual.width, actual.height), (out_w, out_h));
        assert_eq!(actual.rgb, expected);
        assert_eq!(actual.source, source);
    }

    #[test]
    #[ignore = "requires native Metal/DX12 device"]
    fn native_gpu_analysis_unpremultiplies_video_and_keeps_hidden_rgb() {
        let width = 9;
        let height = 5;
        let rgba = (0..width * height)
            .flat_map(|i| {
                let alpha = if i % 4 == 0 { 0 } else { 128 };
                let straight = [
                    ((i * 23) % 256) as u16,
                    ((i * 47) % 256) as u16,
                    ((i * 83) % 256) as u16,
                ];
                let premultiplied = straight.map(|channel| ((channel * alpha + 127) / 255) as u8);
                [
                    premultiplied[0],
                    premultiplied[1],
                    premultiplied[2],
                    alpha as u8,
                ]
            })
            .collect::<Vec<_>>();
        let decoded = DecodedRaster::from_packed(
            width,
            height,
            4,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Premultiplied,
            rgba.clone(),
        )
        .unwrap();
        let source = AnalysisSource {
            decode_identity: "oracle:video-premultiplied".into(),
            requested_time: Time::new(2, 24).unwrap(),
            actual_pts: Time::new(2, 24).unwrap(),
            full_dimensions: [width, height],
            pixel_aspect: 1.0,
            orientation_degrees: 0,
            orientation_applied: true,
            decoder: "fixture-video".into(),
        };
        let expected = rgba
            .chunks_exact(4)
            .flat_map(|pixel| {
                let alpha = u32::from(pixel[3]);
                pixel[..3].iter().map(move |value| {
                    if alpha == 0 || alpha == 255 {
                        *value
                    } else {
                        (((u32::from(*value) * 255 + alpha / 2) / alpha).min(255)) as u8
                    }
                })
            })
            .collect::<Vec<_>>();
        let actual = prepare_rgb8(&decoded, source, &AtomicBool::new(false)).unwrap();
        assert_eq!(actual.rgb, expected);
    }

    #[test]
    #[ignore = "requires native Metal/DX12 device"]
    fn native_gpu_prior_mask_nearest_resize_matches_image_crate() {
        let width = 5;
        let height = 3;
        let bytes = (0..width * height)
            .map(|index| (index * 37 + 11) as u8)
            .collect::<Vec<_>>();
        let decoded = DecodedRaster::from_packed(
            width,
            height,
            1,
            8,
            false,
            ChannelOrder::Native,
            AlphaMode::Opaque,
            bytes.clone(),
        )
        .unwrap();
        let expected = image::imageops::resize(
            &image::GrayImage::from_raw(width, height, bytes).unwrap(),
            8,
            7,
            image::imageops::FilterType::Nearest,
        )
        .into_raw();
        let actual = resize_mask_nearest(&decoded, [8, 7], &AtomicBool::new(false)).unwrap();
        assert_eq!(actual, expected);

        let luma16 = (0..width * height)
            .map(|index| (index * 8_731 + 19_337) as u16)
            .collect::<Vec<_>>();
        let image16 =
            image::ImageBuffer::<image::Luma<u16>, _>::from_raw(width, height, luma16).unwrap();
        let dynamic16 = image::DynamicImage::ImageLuma16(image16);
        let decoded16 = DecodedRaster::from_dynamic_image(&dynamic16, false).unwrap();
        let expected16 = image::imageops::resize(
            &dynamic16.to_luma8(),
            8,
            7,
            image::imageops::FilterType::Nearest,
        )
        .into_raw();
        let actual16 = resize_mask_nearest(&decoded16, [8, 7], &AtomicBool::new(false)).unwrap();
        assert_eq!(actual16, expected16);
    }

    #[test]
    #[ignore = "requires native Metal/DX12 device"]
    fn native_gpu_analysis_admission_then_lanczos_matches_legacy_pipeline() {
        let width = 1921;
        let height = 1081;
        let rgba = (0..width * height)
            .flat_map(|i| {
                [
                    ((i * 37 + i / width * 11) % 256) as u8,
                    ((i * 71 + i / width * 19) % 256) as u8,
                    ((i * 113 + i / width * 23) % 256) as u8,
                    255,
                ]
            })
            .collect::<Vec<_>>();
        let image = image::RgbaImage::from_raw(width, height, rgba.clone()).unwrap();
        let decoded = DecodedRaster::from_packed(
            width,
            height,
            4,
            8,
            true,
            ChannelOrder::Native,
            AlphaMode::Straight,
            rgba,
        )
        .unwrap();
        let source = AnalysisSource {
            decode_identity: "oracle:admission-then-lanczos".into(),
            requested_time: Time::new(7, 24).unwrap(),
            actual_pts: Time::new(7, 24).unwrap(),
            full_dimensions: [width, height],
            pixel_aspect: 1.0,
            orientation_degrees: 0,
            orientation_applied: true,
            decoder: "test-fixture".into(),
        };
        let expected_admitted = image::DynamicImage::ImageRgba8(image.clone())
            .thumbnail(ADMISSION_WIDTH, ADMISSION_HEIGHT)
            .to_rgba8();
        for max_long_edge in [512, 640] {
            let scale = (f64::from(max_long_edge) / f64::from(width.max(height))).min(1.0);
            let out_width = (f64::from(width) * scale).round().max(1.0) as u32;
            let out_height = (f64::from(height) * scale).round().max(1.0) as u32;
            let expected = image::imageops::resize(
                &expected_admitted,
                out_width,
                out_height,
                image::imageops::FilterType::Lanczos3,
            );
            let expected = expected
                .pixels()
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect::<Vec<_>>();
            let actual = prepare_rgb8_bounded(
                &decoded,
                source.clone(),
                max_long_edge,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(
                actual.admission_dimensions,
                [expected_admitted.width(), expected_admitted.height()]
            );
            assert_eq!(actual.source, source);
            assert_eq!(
                actual.admission_rgba8,
                expected_admitted
                    .pixels()
                    .map(|pixel| pixel.0)
                    .collect::<Vec<_>>()
            );
            assert_eq!((actual.width, actual.height), (out_width, out_height));
            let mut max_delta = 0u8;
            let mut total_delta = 0u64;
            let mut mismatches = 0usize;
            let mut first_difference = None;
            for (index, (actual, expected)) in actual.rgb.iter().zip(&expected).enumerate() {
                let delta = actual.abs_diff(*expected);
                max_delta = max_delta.max(delta);
                total_delta += u64::from(delta);
                if delta != 0 {
                    mismatches += 1;
                    first_difference.get_or_insert((index, *actual, *expected));
                }
            }
            println!(
                "analysis long-edge {max_long_edge}: Lanczos mismatches={mismatches}/{} max={max_delta} mean={:.6} first={first_difference:?}",
                expected.len(),
                total_delta as f64 / expected.len() as f64,
            );
            if let Some((byte_index, gpu_byte, cpu_byte)) = first_difference {
                let pixel_index = byte_index / 3;
                let x = (pixel_index as u32) % out_width;
                let y = (pixel_index as u32) / out_width;
                let channel = byte_index % 3;
                let admitted_pixels = expected_admitted.pixels().collect::<Vec<_>>();
                let vertical = axis_weights(expected_admitted.height(), out_height);
                let horizontal = axis_weights(expected_admitted.width(), out_width);
                let (h_left, h_count) = horizontal.headers[x as usize];
                let h_start = horizontal
                    .headers
                    .iter()
                    .take(x as usize)
                    .map(|(_, count)| *count)
                    .sum::<u32>() as usize;
                let (v_left, v_count) = vertical.headers[y as usize];
                let v_start = vertical
                    .headers
                    .iter()
                    .take(y as usize)
                    .map(|(_, count)| *count)
                    .sum::<u32>() as usize;
                let mut cpu_float = 0.0f32;
                for h_tap in 0..h_count {
                    let mut vertical_float = 0.0f32;
                    for v_tap in 0..v_count {
                        vertical_float += f32::from(
                            admitted_pixels[((v_left + v_tap) * expected_admitted.width()
                                + h_left
                                + h_tap) as usize][channel],
                        ) * vertical.coefficients[v_start + v_tap as usize];
                    }
                    cpu_float += vertical_float * horizontal.coefficients[h_start + h_tap as usize];
                }
                println!(
                    "first Lanczos boundary: x={x} y={y} channel={channel} GPU float={:?} CPU float={cpu_float:?} GPU byte={gpu_byte} CPU byte={cpu_byte}",
                    actual.lanczos_rgb_f32[pixel_index],
                );
            }
            let mean_delta = total_delta as f64 / expected.len() as f64;
            if max_long_edge == MAX_ANALYSIS_DIMENSION {
                assert_eq!(mismatches, 0, "512-pixel Lanczos output must match exactly");
            } else {
                assert!(
                    max_delta <= 1 && mean_delta <= 0.00001,
                    "Lanczos exceeds the 1-byte, 0.00001-mean bound: max={max_delta} mean={mean_delta:.8}"
                );
            }
        }
    }
}
