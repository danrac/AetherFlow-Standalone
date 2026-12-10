//! Bounded rendering for outlined text and supported SVG asset content.
//!
//! Parsing, text shaping, stroke expansion, and embedded codec decoding run on
//! the CPU. Pixel conversion, path coverage, raster sampling, and compositing
//! run on the GPU.

use crate::{
    error,
    gpu_context::GpuContext,
    gpu_frame::{create_frame_texture, GpuFrame},
    Result,
};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, OnceLock},
};
use wgpu::util::DeviceExt;

const MAX_SVG_BYTES: usize = 2 * 1024 * 1024;
const MAX_PATH_OPERATIONS: usize = 4096;
const MAX_FILTER_GRAPH_PRIMITIVES: usize = 16;
const MAX_GROUP_FILTERS: usize = 16;
const MAX_MORPHOLOGY_SAMPLE_WORK: u64 = 268_435_456;
const MAX_CONVOLVE_SAMPLE_WORK: u64 = 67_108_864;
const MAX_DISPLACEMENT_SAMPLE_WORK: u64 = 67_108_864;
const MAX_TURBULENCE_SAMPLE_WORK: u64 = 67_108_864;
const MAX_CONVOLVE_COEFFICIENTS: usize = 4096;
const MAX_PATH_SEGMENTS: usize = 131_072;
const MAX_WIDTH: f32 = 1920.0;
const MAX_HEIGHT: f32 = 1080.0;
const MAX_SVG_PIXELS: u64 = 1920 * 1080;
const MAX_IMPORTED_VECTOR_WIDTH: f32 = 3840.0;
const MAX_IMPORTED_VECTOR_HEIGHT: f32 = 2160.0;
const MAX_IMPORTED_VECTOR_PIXELS: u64 = 3840 * 2160;
const MAX_SVG_PATTERN_TILES: usize = 256;
const MAX_SVG_PATTERN_WORK: u64 = 64 * 1024 * 1024;
const MAX_EMBEDDED_IMAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_DECODED_IMAGE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_EMBEDDED_DIMENSION: u32 = 8192;
// Exact byte conversion tables from the pinned resvg 0.48.1 filter implementation.
// SPDX-License-Identifier: Apache-2.0 OR MIT
const SVG_COLORSPACE_LUTS: [u32; 512] = [
    0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3,
    4, 4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6, 7, 7, 7, 8, 8, 8, 8, 9, 9, 9, 10, 10, 10, 11, 11, 12,
    12, 12, 13, 13, 13, 14, 14, 15, 15, 16, 16, 17, 17, 17, 18, 18, 19, 19, 20, 20, 21, 22, 22, 23,
    23, 24, 24, 25, 25, 26, 27, 27, 28, 29, 29, 30, 30, 31, 32, 32, 33, 34, 35, 35, 36, 37, 37, 38,
    39, 40, 41, 41, 42, 43, 44, 45, 45, 46, 47, 48, 49, 50, 51, 51, 52, 53, 54, 55, 56, 57, 58, 59,
    60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 76, 77, 78, 79, 80, 81, 82, 84, 85,
    86, 87, 88, 90, 91, 92, 93, 95, 96, 97, 99, 100, 101, 103, 104, 105, 107, 108, 109, 111, 112,
    114, 115, 116, 118, 119, 121, 122, 124, 125, 127, 128, 130, 131, 133, 134, 136, 138, 139, 141,
    142, 144, 146, 147, 149, 151, 152, 154, 156, 157, 159, 161, 163, 164, 166, 168, 170, 171, 173,
    175, 177, 179, 181, 183, 184, 186, 188, 190, 192, 194, 196, 198, 200, 202, 204, 206, 208, 210,
    212, 214, 216, 218, 220, 222, 224, 226, 229, 231, 233, 235, 237, 239, 242, 244, 246, 248, 250,
    253, 255, 0, 13, 22, 28, 34, 38, 42, 46, 50, 53, 56, 59, 61, 64, 66, 69, 71, 73, 75, 77, 79,
    81, 83, 85, 86, 88, 90, 92, 93, 95, 96, 98, 99, 101, 102, 104, 105, 106, 108, 109, 110, 112,
    113, 114, 115, 117, 118, 119, 120, 121, 122, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133,
    134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 148, 149, 150, 151,
    152, 153, 154, 155, 155, 156, 157, 158, 159, 159, 160, 161, 162, 163, 163, 164, 165, 166, 167,
    167, 168, 169, 170, 170, 171, 172, 173, 173, 174, 175, 175, 176, 177, 178, 178, 179, 180, 180,
    181, 182, 182, 183, 184, 185, 185, 186, 187, 187, 188, 189, 189, 190, 190, 191, 192, 192, 193,
    194, 194, 195, 196, 196, 197, 197, 198, 199, 199, 200, 200, 201, 202, 202, 203, 203, 204, 205,
    205, 206, 206, 207, 208, 208, 209, 209, 210, 210, 211, 212, 212, 213, 213, 214, 214, 215, 215,
    216, 216, 217, 218, 218, 219, 219, 220, 220, 221, 221, 222, 222, 223, 223, 224, 224, 225, 226,
    226, 227, 227, 228, 228, 229, 229, 230, 230, 231, 231, 232, 232, 233, 233, 234, 234, 235, 235,
    236, 236, 237, 237, 238, 238, 238, 239, 239, 240, 240, 241, 241, 242, 242, 243, 243, 244, 244,
    245, 245, 246, 246, 246, 247, 247, 248, 248, 249, 249, 250, 250, 251, 251, 251, 252, 252, 253,
    253, 254, 254, 255, 255,
];
const SVG_HAIRLINE_WGSL: &str = include_str!("shaders/svg_hairline.wgsl");
const SVG_CLEAR_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x + gid.y * 4194240u) < arrayLength(&pixels) { pixels[(gid.x + gid.y * 4194240u)] = 0u; }
}
"#;
const SVG_INIT_CLIP_MASK_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> outside_coverage: array<u32>;
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x + gid.y * 4194240u) < arrayLength(&outside_coverage) { outside_coverage[(gid.x + gid.y * 4194240u)] = 255u; }
}
"#;
const SVG_COLOR_MATRIX_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, flags: bit0 target LinearRGB, bit1 preserve alpha, bit2 input LinearRGB, bit3 SourceAlpha, bit4 final result
    subregion: vec4<u32>, // x, y, width, height, relative to filter region
    matrix: array<vec4<f32>, 5>, // row-major 4x5 SVG color matrix
    trace: vec4<u32>, // local x/y, enabled, padding
}
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read_write> matrix_trace: array<u32>;
@group(0) @binding(4) var<storage, read> alpha_byte_lut: array<u32>;
var<workgroup> matrix_products: array<vec4<f32>, 64>;
var<workgroup> matrix_sums: array<vec4<f32>, 64>;
fn unpack(pixel: u32) -> vec4<u32> {
    return vec4<u32>(pixel & 255u, (pixel >> 8u) & 255u, (pixel >> 16u) & 255u, (pixel >> 24u) & 255u);
}
fn pack(pixel: vec4<u32>) -> u32 {
    return pixel.x | (pixel.y << 8u) | (pixel.z << 16u) | (pixel.w << 24u);
}
fn bound_byte(value: f32) -> u32 {
    if value > 1.0 { return 255u; }
    if value >= 0.0 { return u32(value * 255.0); }
    return 0u;
}
fn demultiply(channel: u32, alpha: u32) -> u32 {
    return alpha_byte_lut[alpha * 256u + channel] & 255u;
}
fn multiply(channel: u32, alpha: u32) -> u32 {
    return (alpha_byte_lut[alpha * 256u + channel] >> 8u) & 255u;
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = (gid.x + gid.y * 4194240u);
    let count = params.dims.x * params.dims.y;
    let lane = idx % 64u;
    var pixel = 0u;
    if idx < count { pixel = pixels[(idx / params.dims.x) * params.dims.z + (idx % params.dims.x)]; }
    var stored = unpack(pixel);
    if (params.dims.w & 8u) != 0u { stored = vec4<u32>(0u, 0u, 0u, stored.w); }
    let alpha = stored.w;
    let demultiplied = vec4<u32>(demultiply(stored.x, alpha), demultiply(stored.y, alpha), demultiply(stored.z, alpha), alpha);
    var straight = demultiplied;
    var converted = demultiplied;
    var linear_premul = demultiplied;
    let target_linear = (params.dims.w & 1u) != 0u;
    let input_linear = (params.dims.w & 4u) != 0u;
    if target_linear != input_linear {
        let table_base = select(256u, 0u, target_linear);
        converted = vec4<u32>(
            colorspace_luts[table_base + straight.x],
            colorspace_luts[table_base + straight.y],
            colorspace_luts[table_base + straight.z], alpha);
        linear_premul = vec4<u32>(
            multiply(converted.x, alpha),
            multiply(converted.y, alpha),
            multiply(converted.z, alpha), alpha);
        straight = vec4<u32>(
            demultiply(linear_premul.x, alpha),
            demultiply(linear_premul.y, alpha),
            demultiply(linear_premul.z, alpha), alpha);
    }
    let input = vec4<f32>(straight) / 255.0;
    matrix_products[lane] = vec4<f32>(input.x * params.matrix[0].x, input.x * params.matrix[1].y, input.x * params.matrix[2].z, input.x * params.matrix[3].w);
    workgroupBarrier();
    var result = matrix_products[lane];
    matrix_products[lane] = vec4<f32>(input.y * params.matrix[0].y, input.y * params.matrix[1].z, input.y * params.matrix[2].w, input.y * params.matrix[4].x);
    workgroupBarrier();
    result = result + matrix_products[lane];
    workgroupBarrier();
    matrix_products[lane] = vec4<f32>(input.z * params.matrix[0].z, input.z * params.matrix[1].w, input.z * params.matrix[3].x, input.z * params.matrix[4].y);
    workgroupBarrier();
    result = result + matrix_products[lane];
    workgroupBarrier();
    matrix_products[lane] = vec4<f32>(input.w * params.matrix[0].w, input.w * params.matrix[2].x, input.w * params.matrix[3].y, input.w * params.matrix[4].z);
    workgroupBarrier();
    result = result + matrix_products[lane];
    workgroupBarrier();
    matrix_sums[lane] = result;
    workgroupBarrier();
    result = matrix_sums[lane] + vec4<f32>(params.matrix[1].x, params.matrix[2].y, params.matrix[3].z, params.matrix[4].w);
    let mapped = vec4<u32>(bound_byte(result.x), bound_byte(result.y), bound_byte(result.z), bound_byte(result.w));
    let output_alpha = select(mapped.w, alpha, (params.dims.w & 2u) != 0u);
    var output = vec4<u32>(multiply(mapped.x, output_alpha), multiply(mapped.y, output_alpha), multiply(mapped.z, output_alpha), output_alpha);
    if target_linear && (params.dims.w & 16u) != 0u {
        let unpremultiplied = vec3<u32>(demultiply(output.x, output.w), demultiply(output.y, output.w), demultiply(output.z, output.w));
        let encoded = vec3<u32>(colorspace_luts[256u + unpremultiplied.x], colorspace_luts[256u + unpremultiplied.y], colorspace_luts[256u + unpremultiplied.z]);
        output = vec4<u32>(multiply(encoded.x, output.w), multiply(encoded.y, output.w), multiply(encoded.z, output.w), output.w);
    }
    let x = idx % params.dims.x;
    let y = idx / params.dims.x;
    let in_subregion = x >= params.subregion.x && y >= params.subregion.y
        && x < params.subregion.x + params.subregion.z && y < params.subregion.y + params.subregion.w;
    if idx < count {
        pixels[y * params.dims.z + x] = select(0u, pack(output), in_subregion);
    }
    if params.trace.z != 0u && x == params.trace.x && y == params.trace.y {
        matrix_trace[0] = pack(stored);
        matrix_trace[1] = pack(demultiplied);
        matrix_trace[2] = pack(converted);
        matrix_trace[3] = pack(linear_premul);
        matrix_trace[4] = pack(straight);
        matrix_trace[5] = bitcast<u32>(result.x);
        matrix_trace[6] = bitcast<u32>(result.y);
        matrix_trace[7] = bitcast<u32>(result.z);
        matrix_trace[8] = bitcast<u32>(result.w);
        matrix_trace[9] = pack(mapped);
        matrix_trace[10] = pack(vec4<u32>(multiply(mapped.x, output_alpha), multiply(mapped.y, output_alpha), multiply(mapped.z, output_alpha), output_alpha));
        matrix_trace[11] = pack(output);
        matrix_trace[12] = alpha;
        matrix_trace[13] = select(0u, 1u, in_subregion);
    }
}
"#;
const SVG_COMPONENT_TRANSFER_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, flags: bit0 target LinearRGB, bit1 SourceAlpha, bit2 input LinearRGB, bit3 final result
    subregion: vec4<u32>, // x, y, width, height
}
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read> transfer_luts: array<u32>;
@group(0) @binding(4) var<storage, read> alpha_byte_lut: array<u32>;
fn unpack(pixel: u32) -> vec4<u32> {
    return vec4<u32>(pixel & 255u, (pixel >> 8u) & 255u, (pixel >> 16u) & 255u, (pixel >> 24u) & 255u);
}
fn pack(pixel: vec4<u32>) -> u32 {
    return pixel.x | (pixel.y << 8u) | (pixel.z << 16u) | (pixel.w << 24u);
}
fn demultiply(channel: u32, alpha: u32) -> u32 {
    return alpha_byte_lut[alpha * 256u + channel] & 255u;
}
fn multiply(channel: u32, alpha: u32) -> u32 {
    return (alpha_byte_lut[alpha * 256u + channel] >> 8u) & 255u;
}
fn transfer(channel: u32, index: u32) -> u32 {
    let packed = transfer_luts[index * 64u + channel / 4u];
    return (packed >> ((channel & 3u) * 8u)) & 255u;
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = (gid.x + gid.y * 4194240u);
    let count = params.dims.x * params.dims.y;
    if idx >= count { return; }
    let x = idx % params.dims.x;
    let y = idx / params.dims.x;
    let pixel = pixels[y * params.dims.z + x];
    var stored = unpack(pixel);
    if (params.dims.w & 2u) != 0u { stored = vec4<u32>(0u, 0u, 0u, stored.w); }
    let alpha = stored.w;
    var straight = vec3<u32>(demultiply(stored.x, alpha), demultiply(stored.y, alpha), demultiply(stored.z, alpha));
    let target_linear = (params.dims.w & 1u) != 0u;
    let input_linear = (params.dims.w & 4u) != 0u;
    if target_linear != input_linear {
        let table_base = select(256u, 0u, target_linear);
        let converted = vec3<u32>(
            colorspace_luts[table_base + straight.x],
            colorspace_luts[table_base + straight.y],
            colorspace_luts[table_base + straight.z]);
        let linear_premul = vec3<u32>(multiply(converted.x, alpha), multiply(converted.y, alpha), multiply(converted.z, alpha));
        straight = vec3<u32>(demultiply(linear_premul.x, alpha), demultiply(linear_premul.y, alpha), demultiply(linear_premul.z, alpha));
    }
    let mapped = vec4<u32>(transfer(straight.x, 0u), transfer(straight.y, 1u), transfer(straight.z, 2u), transfer(alpha, 3u));
    var output = vec4<u32>(multiply(mapped.x, mapped.w), multiply(mapped.y, mapped.w), multiply(mapped.z, mapped.w), mapped.w);
    if target_linear && (params.dims.w & 8u) != 0u {
        let unpremultiplied = vec3<u32>(demultiply(output.x, output.w), demultiply(output.y, output.w), demultiply(output.z, output.w));
        let encoded = vec3<u32>(colorspace_luts[256u + unpremultiplied.x], colorspace_luts[256u + unpremultiplied.y], colorspace_luts[256u + unpremultiplied.z]);
        output = vec4<u32>(multiply(encoded.x, output.w), multiply(encoded.y, output.w), multiply(encoded.z, output.w), output.w);
    }
    let in_subregion = x >= params.subregion.x && y >= params.subregion.y
        && x < params.subregion.x + params.subregion.z && y < params.subregion.y + params.subregion.w;
    pixels[y * params.dims.z + x] = select(0u, pack(output), in_subregion);
}
"#;
const SVG_FILTER_COMPOSITE_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, flags: output-linear/input1-linear/input2-linear/final
    crop: vec4<u32>,
    mode: vec4<u32>, // 0-13 composites/blend modes, 14 offset
    arithmetic: vec4<f32>,
}
@group(0) @binding(0) var<storage, read_write> output_pixels: array<u32>;
@group(0) @binding(1) var<storage, read> input1_pixels: array<u32>;
@group(0) @binding(2) var<storage, read> input2_pixels: array<u32>;
@group(0) @binding(3) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(4) var<storage, read> alpha_byte_lut: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;
var<workgroup> arithmetic_terms: array<vec4<f32>, 64>;
var<workgroup> blend_terms: array<vec4<f32>, 64>;
fn unpack(p: u32) -> vec4<u32> { return vec4<u32>(p & 255u, (p >> 8u) & 255u, (p >> 16u) & 255u, p >> 24u); }
fn pack(p: vec4<u32>) -> u32 { return p.x | (p.y << 8u) | (p.z << 16u) | (p.w << 24u); }
fn demul(c: u32, a: u32) -> u32 { return alpha_byte_lut[a * 256u + c] & 255u; }
fn mul(c: u32, a: u32) -> u32 { return (alpha_byte_lut[a * 256u + c] >> 8u) & 255u; }
fn div255(c: vec4<u32>) -> vec4<u32> { return (c + vec4<u32>(255u)) >> vec4<u32>(8u); }
fn convert(pixel: u32, input_linear: bool, target_linear: bool, source_alpha: bool) -> vec4<u32> {
    var p = unpack(pixel); if source_alpha { p = vec4<u32>(0u, 0u, 0u, p.w); } let a = p.w;
    if input_linear == target_linear { return p; }
    let straight = vec3<u32>(demul(p.x, a), demul(p.y, a), demul(p.z, a));
    let base = select(256u, 0u, target_linear);
    let converted = vec3<u32>(colorspace_luts[base + straight.x], colorspace_luts[base + straight.y], colorspace_luts[base + straight.z]);
    return vec4<u32>(mul(converted.x, a), mul(converted.y, a), mul(converted.z, a), a);
}
fn round_byte(x: f32) -> u32 {
    let v = clamp(x, 0.0, 255.0); let lo = floor(v); let f = v - lo;
    return u32(select(lo, lo + 1.0, f > 0.5 || (f == 0.5 && (u32(lo) & 1u) != 0u)));
}
fn blend_burn_channel(s: f32, d: f32, sa: f32, da: f32) -> f32 {
    if d == da { return d + s * (1.0 - da); }
    if s == 0.0 { return d * (1.0 - sa); }
    return sa * (da - min(da, (da - d) * sa / s)) + s * (1.0 - da) + d * (1.0 - sa);
}
fn blend_dodge_channel(s: f32, d: f32, sa: f32, da: f32) -> f32 {
    if d == 0.0 { return s * (1.0 - da); }
    if s == sa { return s + d * (1.0 - sa); }
    return sa * min(da, (d * sa) / (sa - s)) + s * (1.0 - da) + d * (1.0 - sa);
}
fn blend_soft_light_channel(s: f32, d: f32, sa: f32, da: f32) -> f32 {
    let m = select(0.0, d / da, da > 0.0);
    let s2 = 2.0 * s;
    let dark_src = d * (sa + (s2 - sa) * (1.0 - m));
    let m4 = 4.0 * m;
    let dark_dst = (m4 * m4 + m4) * (m - 1.0) + 7.0 * m;
    let lite_dst = sqrt(m) - m;
    let lite_src = d * sa + da * (s2 - sa) * select(lite_dst, dark_dst, 4.0 * d <= da);
    return s * (1.0 - da) + d * (1.0 - sa) + select(lite_src, dark_src, s2 <= sa);
}
fn blend_lum(rgb: vec3<f32>) -> f32 {
    return rgb.r * 0.30 + rgb.g * 0.59 + rgb.b * 0.11;
}
fn blend_sat(rgb: vec3<f32>) -> f32 {
    return max(rgb.r, max(rgb.g, rgb.b)) - min(rgb.r, min(rgb.g, rgb.b));
}
fn blend_set_sat(rgb: vec3<f32>, target_sat: f32) -> vec3<f32> {
    let mn = min(rgb.r, min(rgb.g, rgb.b));
    let mx = max(rgb.r, max(rgb.g, rgb.b));
    let span = mx - mn;
    if span == 0.0 { return vec3<f32>(0.0); }
    return (rgb - vec3<f32>(mn)) * (target_sat / span);
}
fn blend_set_lum(rgb: vec3<f32>, target_lum: f32) -> vec3<f32> {
    return rgb + vec3<f32>(target_lum - blend_lum(rgb));
}
fn blend_clip_color(rgb: vec3<f32>, alpha: f32) -> vec3<f32> {
    let mn = min(rgb.r, min(rgb.g, rgb.b));
    let mx = max(rgb.r, max(rgb.g, rgb.b));
    let l = blend_lum(rgb);
    var clipped = rgb;
    if mx < 0.0 {
        clipped = vec3<f32>(l) + (rgb - vec3<f32>(l)) * (l / (l - mn));
    }
    if mx > alpha {
        clipped = vec3<f32>(l) + (clipped - vec3<f32>(l)) * ((alpha - l) / (mx - l));
    }
    return max(clipped, vec3<f32>(0.0));
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = (gid.x + gid.y * 4194240u); let count = params.dims.x * params.dims.y;
    let x = idx % params.dims.x; let y = idx / params.dims.x;
    var source1 = 0u; var source2 = 0u;
    if idx < count {
        if params.mode.x == 14u {
            let sx = i32(x) - bitcast<i32>(params.mode.z);
            let sy = i32(y) - bitcast<i32>(params.mode.w);
            if sx >= 0 && sy >= 0 && sx < i32(params.dims.x) && sy < i32(params.dims.y) {
                source1 = input1_pixels[u32(sy) * params.dims.z + u32(sx)];
            }
        } else if params.mode.x == 22u {
            let tile_x = u32(params.arithmetic.x);
            let tile_y = u32(params.arithmetic.y);
            let tile_width = u32(params.arithmetic.z);
            let tile_height = u32(params.arithmetic.w);
            if tile_width > 0u && tile_height > 0u
                && tile_x + tile_width <= params.dims.x
                && tile_y + tile_height <= params.dims.y {
                let local_x = i32(x) - i32(tile_x);
                let local_y = i32(y) - i32(tile_y);
                let wrapped_x = ((local_x % i32(tile_width)) + i32(tile_width)) % i32(tile_width);
                let wrapped_y = ((local_y % i32(tile_height)) + i32(tile_height)) % i32(tile_height);
                source1 = input1_pixels[(tile_y + u32(wrapped_y)) * params.dims.z + tile_x + u32(wrapped_x)];
            }
        } else {
            source1 = input1_pixels[y * params.dims.z + x];
            source2 = input2_pixels[y * params.dims.z + x];
        }
    }
    let src = convert(source1, (params.dims.w & 2u) != 0u, (params.dims.w & 1u) != 0u, (params.mode.y & 1u) != 0u);
    let dst = convert(source2, (params.dims.w & 4u) != 0u, (params.dims.w & 1u) != 0u, (params.mode.y & 2u) != 0u);
    let s = vec4<f32>(src) / 255.0; let d = vec4<f32>(dst) / 255.0;
    let inverse_source_f = vec4<f32>(1.0 - s.w);
    let inverse_destination_f = vec4<f32>(1.0 - d.w);
    let lane = idx % 64u;
    var out_f = s;
    if params.mode.x == 0u {
        blend_terms[lane] = d * inverse_source_f;
        workgroupBarrier();
        out_f = s + blend_terms[lane];
    } else if params.mode.x == 1u {
        blend_terms[lane] = s * vec4<f32>(d.w);
        workgroupBarrier();
        out_f = blend_terms[lane];
    } else if params.mode.x == 2u {
        blend_terms[lane] = s * inverse_destination_f;
        workgroupBarrier();
        out_f = blend_terms[lane];
    } else if params.mode.x == 3u || params.mode.x == 4u {
        let first_factor = select(inverse_destination_f, vec4<f32>(d.w), params.mode.x == 3u);
        let second_factor = select(vec4<f32>(s.w), inverse_source_f, params.mode.x == 3u);
        blend_terms[lane] = s * first_factor;
        workgroupBarrier();
        let first = blend_terms[lane];
        blend_terms[lane] = d * second_factor;
        workgroupBarrier();
        out_f = first + blend_terms[lane];
    } else if params.mode.x == 5u {
        blend_terms[lane] = s * inverse_destination_f;
        workgroupBarrier();
        let first = blend_terms[lane];
        blend_terms[lane] = d * inverse_source_f;
        workgroupBarrier();
        let second = first + blend_terms[lane];
        workgroupBarrier();
        blend_terms[lane] = s * d;
        workgroupBarrier();
        out_f = second + blend_terms[lane];
    } else if params.mode.x == 6u {
        blend_terms[lane] = s * d;
        workgroupBarrier();
        out_f = s + d - blend_terms[lane];
    } else if params.mode.x == 8u || params.mode.x == 13u {
        let base_first_factor = s * inverse_destination_f;
        blend_terms[lane] = base_first_factor;
        workgroupBarrier();
        let base_first = blend_terms[lane];
        blend_terms[lane] = d * inverse_source_f;
        workgroupBarrier();
        let base = base_first + blend_terms[lane];
        let multiply_part = s * d;
        let lower = vec4<f32>(s.w * d.w) - vec4<f32>(2.0) * (vec4<f32>(s.w) - s) * (vec4<f32>(d.w) - d);
        let use_multiply = select(d + d <= vec4<f32>(d.w), s + s <= vec4<f32>(s.w), params.mode.x == 13u);
        let blend = select(lower, vec4<f32>(2.0) * multiply_part, use_multiply);
        blend_terms[lane] = blend;
        workgroupBarrier();
        out_f = base + blend_terms[lane];
        out_f.w = s.w + d.w * inverse_source_f.w;
    } else if params.mode.x == 9u || params.mode.x == 10u || params.mode.x == 11u {
        let source_alpha = vec4<f32>(s.w);
        let destination_alpha = vec4<f32>(d.w);
        let first_product = s * destination_alpha;
        let second_product = d * source_alpha;
        let blend_value = select(
            max(first_product, second_product),
            min(first_product, second_product),
            params.mode.x == 10u || params.mode.x == 11u,
        );
        blend_terms[lane] = blend_value;
        workgroupBarrier();
        let scale = select(1.0, 2.0, params.mode.x == 11u);
        out_f = s + d - vec4<f32>(scale) * blend_terms[lane];
        out_f.w = s.w + d.w * inverse_source_f.w;
    } else if params.mode.x == 12u {
        blend_terms[lane] = s * d;
        workgroupBarrier();
        out_f = s + d - vec4<f32>(2.0) * blend_terms[lane];
        out_f.w = s.w + d.w * inverse_source_f.w;
    } else if params.mode.x == 15u || params.mode.x == 16u {
        let r = select(blend_dodge_channel(s.r, d.r, s.w, d.w), blend_burn_channel(s.r, d.r, s.w, d.w), params.mode.x == 16u);
        let g = select(blend_dodge_channel(s.g, d.g, s.w, d.w), blend_burn_channel(s.g, d.g, s.w, d.w), params.mode.x == 16u);
        let b = select(blend_dodge_channel(s.b, d.b, s.w, d.w), blend_burn_channel(s.b, d.b, s.w, d.w), params.mode.x == 16u);
        out_f = vec4<f32>(r, g, b, s.w + d.w * inverse_source_f.w);
    } else if params.mode.x == 17u {
        out_f = vec4<f32>(
            blend_soft_light_channel(s.r, d.r, s.w, d.w),
            blend_soft_light_channel(s.g, d.g, s.w, d.w),
            blend_soft_light_channel(s.b, d.b, s.w, d.w),
            s.w + d.w * inverse_source_f.w);
    } else if params.mode.x >= 18u && params.mode.x <= 21u {
        var blended = d.xyz * s.w;
        if params.mode.x == 18u {
            blended = blend_set_sat(s.xyz * s.w, blend_sat(d.xyz) * s.w);
            blended = blend_set_lum(blended, blend_lum(d.xyz) * s.w);
        } else if params.mode.x == 19u {
            blended = blend_set_sat(d.xyz * s.w, blend_sat(s.xyz) * d.w);
            blended = blend_set_lum(blended, blend_lum(d.xyz) * s.w);
        } else if params.mode.x == 20u {
            blended = blend_set_lum(s.xyz * d.w, blend_lum(d.xyz) * s.w);
        } else {
            blended = blend_set_lum(d.xyz * s.w, blend_lum(s.xyz) * d.w);
        }
        blended = blend_clip_color(blended, s.w * d.w);
        out_f = vec4<f32>(
            s.r * inverse_destination_f.r + d.r * inverse_source_f.r + blended.r,
            s.g * inverse_destination_f.g + d.g * inverse_source_f.g + blended.g,
            s.b * inverse_destination_f.b + d.b * inverse_source_f.b + blended.b,
            s.w + d.w - s.w * d.w);
    } else if params.mode.x == 7u {
        arithmetic_terms[lane] = params.arithmetic.x * s;
        workgroupBarrier();
        let k1_input1 = arithmetic_terms[lane];
        arithmetic_terms[lane] = k1_input1 * d;
        workgroupBarrier();
        let first = arithmetic_terms[lane];
        arithmetic_terms[lane] = params.arithmetic.y * s;
        workgroupBarrier();
        let second = first + arithmetic_terms[lane];
        workgroupBarrier();
        arithmetic_terms[lane] = params.arithmetic.z * d;
        workgroupBarrier();
        let third = second + arithmetic_terms[lane];
        workgroupBarrier();
        arithmetic_terms[lane] = vec4<f32>(params.arithmetic.w);
        workgroupBarrier();
        let result = third + arithmetic_terms[lane];
        let alpha = clamp(result.w, 0.0, 1.0);
        var arithmetic_result = clamp(result, vec4<f32>(0.0), vec4<f32>(alpha));
        if alpha == 0.0 { arithmetic_result = vec4<f32>(0.0); }
        out_f = arithmetic_result;
    }
    var out = vec4<u32>(round_byte(out_f.x * 255.0), round_byte(out_f.y * 255.0), round_byte(out_f.z * 255.0), round_byte(out_f.w * 255.0));
    if params.mode.x == 7u {
        out = vec4<u32>(
            u32(clamp(out_f.x, 0.0, 1.0) * 255.0),
            u32(clamp(out_f.y, 0.0, 1.0) * 255.0),
            u32(clamp(out_f.z, 0.0, 1.0) * 255.0),
            u32(clamp(out_f.w, 0.0, 1.0) * 255.0));
    }
    let target_linear = (params.dims.w & 1u) != 0u;
    if target_linear && (params.dims.w & 8u) != 0u {
        let straight = vec3<u32>(demul(out.x, out.w), demul(out.y, out.w), demul(out.z, out.w));
        let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
        out = vec4<u32>(mul(encoded.x, out.w), mul(encoded.y, out.w), mul(encoded.z, out.w), out.w);
    }
    let inside = x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w;
    if idx < count { output_pixels[y * params.dims.z + x] = select(0u, pack(out), inside); }
}
"#;
const SVG_GAUSSIAN_BOX_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, stage (2 = colorspace-copy)
    flags: vec4<u32>, // axis, radius, input linear, output linear
    crop: vec4<u32>, // x, y, width, height; applied only by final stage
    extra: vec4<u32>, // source-alpha, final-stage, unused, unused
}
@group(0) @binding(0) var<storage, read_write> dst: array<u32>;
@group(0) @binding(1) var<storage, read> src: array<u32>;
@group(0) @binding(2) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(3) var<storage, read> alpha_lut: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;
fn unpack(p: u32) -> vec4<u32> { return vec4<u32>(p & 255u, (p >> 8u) & 255u, (p >> 16u) & 255u, p >> 24u); }
fn pack(p: vec4<u32>) -> u32 { return p.x | (p.y << 8u) | (p.z << 16u) | (p.w << 24u); }
fn demul(c: u32, a: u32) -> u32 { return alpha_lut[a * 256u + c] & 255u; }
fn mul(c: u32, a: u32) -> u32 { return (alpha_lut[a * 256u + c] >> 8u) & 255u; }
fn converted(pixel: u32) -> u32 {
    var p = unpack(pixel);
    if params.extra.x != 0u { p = vec4<u32>(0u, 0u, 0u, p.w); }
    if params.flags.z == params.flags.w { return pack(p); }
    let a = p.w;
    let straight = vec3<u32>(demul(p.x, a), demul(p.y, a), demul(p.z, a));
    let base = select(256u, 0u, params.flags.w != 0u);
    let c = vec3<u32>(colorspace_luts[base + straight.x], colorspace_luts[base + straight.y], colorspace_luts[base + straight.z]);
    return pack(vec4<u32>(mul(c.x, a), mul(c.y, a), mul(c.z, a), a));
}
fn sample(index: i32, line: u32, vertical: bool) -> vec4<u32> {
    let extent = select(params.dims.x, params.dims.y, vertical);
    if index < 0 || index >= i32(extent) { return vec4<u32>(0u); }
    let x = select(u32(index), line, vertical);
    let y = select(line, u32(index), vertical);
    return unpack(src[y * params.dims.z + x]);
}
fn rounded_byte(sum: u32, divisor: u32) -> u32 {
    let scaled = f32(sum) * (1.0 / f32(divisor));
    return min(u32(floor(scaled + 0.5)), 255u);
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if params.dims.w == 2u {
        let count = params.dims.x * params.dims.y;
        let i = (gid.x + gid.y * 4194240u);
        if i < count {
            let x = i % params.dims.x;
            let y = i / params.dims.x;
            dst[y * params.dims.z + x] = converted(src[y * params.dims.z + x]);
        }
        return;
    }
    let vertical = params.flags.x == 0u;
    let line_count = select(params.dims.y, params.dims.x, vertical);
    let extent = select(params.dims.x, params.dims.y, vertical);
    let line = (gid.x + gid.y * 4194240u);
    if line >= line_count { return; }
    let radius = params.flags.y;
    let divisor = radius * 2u + 1u;
    var sum = vec4<u32>(0u);
    let initial_end = min(radius, extent - 1u);
    for (var j = 0u; j <= initial_end; j += 1u) { sum += sample(i32(j), line, vertical); }
    if radius > extent { sum += vec4<u32>(0u); }
    for (var pos = 0u; pos < extent; pos += 1u) {
        if pos > 0u {
            sum += sample(i32(pos + radius), line, vertical);
            sum -= sample(i32(pos) - i32(radius) - 1, line, vertical);
        }
        var out = vec4<u32>(rounded_byte(sum.x, divisor), rounded_byte(sum.y, divisor), rounded_byte(sum.z, divisor), rounded_byte(sum.w, divisor));
        if params.extra.z != 0u && params.flags.w != 0u {
            let straight = vec3<u32>(demul(out.x, out.w), demul(out.y, out.w), demul(out.z, out.w));
            let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
            out = vec4<u32>(mul(encoded.x, out.w), mul(encoded.y, out.w), mul(encoded.z, out.w), out.w);
        }
        let x = select(pos, line, vertical);
        let y = select(line, pos, vertical);
        let inside = params.extra.y == 0u || (x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w);
        dst[y * params.dims.z + x] = select(0u, pack(out), inside);
    }
}
"#;
const SVG_DROP_SHADOW_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, output/input/source-alpha/final flags
    crop: vec4<u32>,
    offset_color: vec4<u32>, // signed dx/dy bits, flood rgba bytes
    spare: vec4<u32>,
}
@group(0) @binding(0) var<storage, read_write> output_pixels: array<u32>;
@group(0) @binding(1) var<storage, read> blurred_pixels: array<u32>;
@group(0) @binding(2) var<storage, read> input_pixels: array<u32>;
@group(0) @binding(3) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(4) var<storage, read> alpha_lut: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;
fn unpack(p: u32) -> vec4<u32> { return vec4<u32>(p & 255u, (p >> 8u) & 255u, (p >> 16u) & 255u, p >> 24u); }
fn pack(p: vec4<u32>) -> u32 { return p.x | (p.y << 8u) | (p.z << 16u) | (p.w << 24u); }
fn demul(c: u32, a: u32) -> u32 { return alpha_lut[a * 256u + c] & 255u; }
fn mul(c: u32, a: u32) -> u32 { return (alpha_lut[a * 256u + c] >> 8u) & 255u; }
fn round_byte(value: f32) -> u32 { let v = clamp(value, 0.0, 255.0); let lo = floor(v); let f = v - lo; return u32(select(lo, lo + 1.0, f > 0.5 || (f == 0.5 && (u32(lo) & 1u) != 0u))); }
fn round_color_byte(value: f32) -> u32 { return u32(floor(clamp(value, 0.0, 255.0) + 0.5)); }
fn convert(pixel: u32, is_linear: bool, target_linear: bool, source_alpha: bool) -> vec4<f32> {
    var p = unpack(pixel); if source_alpha { p = vec4<u32>(0u, 0u, 0u, p.w); }
    if is_linear == target_linear { return vec4<f32>(p) / 255.0; }
    let a = p.w;
    let straight = vec3<u32>(demul(p.x, a), demul(p.y, a), demul(p.z, a));
    let base = select(256u, 0u, target_linear);
    let c = vec3<u32>(colorspace_luts[base + straight.x], colorspace_luts[base + straight.y], colorspace_luts[base + straight.z]);
    return vec4<f32>(f32(mul(c.x, a)), f32(mul(c.y, a)), f32(mul(c.z, a)), f32(a)) / 255.0;
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = (gid.x + gid.y * 4194240u); let count = params.dims.x * params.dims.y; if idx >= count { return; }
    let x = idx % params.dims.x; let y = idx / params.dims.x;
    let dx = bitcast<i32>(params.offset_color.x); let dy = bitcast<i32>(params.offset_color.y);
    let sx = i32(x) - dx; let sy = i32(y) - dy;
    var shadow_alpha = 0u;
    if sx >= 0 && sy >= 0 && sx < i32(params.dims.x) && sy < i32(params.dims.y) {
        shadow_alpha = unpack(blurred_pixels[u32(sy) * params.dims.z + u32(sx)]).w;
    }
    let tint = params.offset_color.zw;
    let tint_r = tint.x & 255u; let tint_g = (tint.x >> 8u) & 255u;
    let tint_b = (tint.x >> 16u) & 255u; let tint_a = tint.y & 255u;
    let shadow_opacity = (f32(tint_a) / 255.0) * (f32(shadow_alpha) / 255.0);
    let shadow_a = round_color_byte(shadow_opacity * 255.0);
    var shadow = vec4<u32>(round_color_byte((f32(tint_r) / 255.0) * shadow_opacity * 255.0), round_color_byte((f32(tint_g) / 255.0) * shadow_opacity * 255.0), round_color_byte((f32(tint_b) / 255.0) * shadow_opacity * 255.0), shadow_a);
    let target_linear = (params.dims.w & 1u) != 0u;
    let s = vec3<u32>(demul(shadow.x, shadow.w), demul(shadow.y, shadow.w), demul(shadow.z, shadow.w));
    let color_base = select(256u, 0u, target_linear);
    let c = vec3<u32>(colorspace_luts[color_base + s.x], colorspace_luts[color_base + s.y], colorspace_luts[color_base + s.z]);
    shadow = vec4<u32>(mul(c.x, shadow.w), mul(c.y, shadow.w), mul(c.z, shadow.w), shadow.w);
    let input_pixel = input_pixels[y * params.dims.z + x];
    let source_alpha = (params.dims.w & 4u) != 0u;
    let source = convert(input_pixel, (params.dims.w & 2u) != 0u, target_linear, source_alpha);
    let destination = vec4<f32>(shadow) / 255.0;
    let inverse_source_alpha = 1.0 - source.a;
    let alpha = fma(destination.a, inverse_source_alpha, source.a);
    let color = fma(destination.rgb, vec3<f32>(inverse_source_alpha), source.rgb);
    var out = vec4<u32>(round_byte(color.r * 255.0), round_byte(color.g * 255.0), round_byte(color.b * 255.0), round_byte(alpha * 255.0));
    if target_linear && (params.dims.w & 8u) != 0u {
        let straight = vec3<u32>(demul(out.x, out.w), demul(out.y, out.w), demul(out.z, out.w));
        let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
        out = vec4<u32>(mul(encoded.x, out.w), mul(encoded.y, out.w), mul(encoded.z, out.w), out.w);
    }
    let inside = x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w;
    output_pixels[y * params.dims.z + x] = select(0u, pack(out), inside);
}
"#;
const SVG_GAUSSIAN_IIR_WGSL: &str = r#"
struct U64Pair { lo: u32, hi: u32 }
struct U128Words { words: array<u32, 8> }
struct SignedPair { magnitude: U64Pair, negative: u32 }

// Orientation pixels are prepared by all workgroup lanes; lane zero folds
// the exact binary64 contributions in canonical dy-major/dx-minor order.

fn pair_exponent(value: U64Pair) -> u32 { return (value.hi >> 20u) & 2047u; }
fn pair_significand(value: U64Pair) -> U64Pair {
    return U64Pair(value.lo, (value.hi & 1048575u) | 1048576u);
}
fn pair_zero() -> U64Pair { return U64Pair(0u, 0u); }
fn pair_is_zero(value: U64Pair) -> bool { return (value.lo | value.hi) == 0u; }
fn pair_equal(left: U64Pair, right: U64Pair) -> bool { return left.lo == right.lo && left.hi == right.hi; }

fn pair_shift_jam(value: U64Pair, shift: u32) -> U64Pair {
    if shift == 0u { return value; }
    var result = pair_zero();
    var lost = false;
    if shift < 32u {
        lost = (value.lo & ((1u << shift) - 1u)) != 0u;
        result.lo = (value.lo >> shift) | (value.hi << (32u - shift));
        result.hi = value.hi >> shift;
    } else if shift == 32u {
        lost = value.lo != 0u;
        result.lo = value.hi;
    } else if shift < 64u {
        let high_shift = shift - 32u;
        lost = value.lo != 0u || (value.hi & ((1u << high_shift) - 1u)) != 0u;
        result.lo = value.hi >> high_shift;
    } else {
        lost = !pair_is_zero(value);
    }
    if lost { result.lo |= 1u; }
    return result;
}

fn pair_add_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(left) { return right; }
    if pair_is_zero(right) { return left; }
    var a = left;
    var b = right;
    var exp_a = pair_exponent(a);
    var exp_b = pair_exponent(b);
    if exp_a < exp_b || (exp_a == exp_b && (a.hi < b.hi || (a.hi == b.hi && a.lo < b.lo))) {
        let swap = a; a = b; b = swap;
        exp_a = pair_exponent(a); exp_b = pair_exponent(b);
    }
    let sig_a = pair_significand(a);
    let sig_b = pair_significand(b);
    let ext_a = U64Pair(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    let ext_b = pair_shift_jam(U64Pair(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u)), exp_a - exp_b);
    let low_sum = ext_a.lo + ext_b.lo;
    var sum = U64Pair(low_sum, ext_a.hi + ext_b.hi + select(0u, 1u, low_sum < ext_a.lo));
    var result_exp = exp_a;
    if (sum.hi & 16777216u) != 0u {
        sum = pair_shift_jam(sum, 1u);
        result_exp += 1u;
    }
    var significand = U64Pair((sum.lo >> 3u) | (sum.hi << 29u), sum.hi >> 3u);
    let round_bits = sum.lo & 7u;
    if round_bits > 4u || (round_bits == 4u && (significand.lo & 1u) != 0u) {
        let rounded_low = significand.lo + 1u;
        significand.lo = rounded_low;
        significand.hi += select(0u, 1u, rounded_low == 0u);
    }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        result_exp += 1u;
    }
    return U64Pair(significand.lo, (result_exp << 20u) | (significand.hi & 1048575u));
}

fn pair_subtract_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(right) { return left; }
    if left.lo == right.lo && left.hi == right.hi { return pair_zero(); }
    var a = left;
    var b = right;
    let exp_a = pair_exponent(a);
    let exp_b = pair_exponent(b);
    let sig_a = pair_significand(a);
    let sig_b = pair_significand(b);
    let ext_a = U64Pair(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    let ext_b = pair_shift_jam(U64Pair(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u)), exp_a - exp_b);
    let borrow = select(0u, 1u, ext_a.lo < ext_b.lo);
    var difference = U64Pair(ext_a.lo - ext_b.lo, ext_a.hi - ext_b.hi - borrow);
    var result_exp = exp_a;
    loop {
        if (difference.hi & 8388608u) != 0u || result_exp == 0u { break; }
        difference = U64Pair((difference.lo << 1u), (difference.hi << 1u) | (difference.lo >> 31u));
        result_exp -= 1u;
    }
    let round_bits = difference.lo & 7u;
    var significand = U64Pair((difference.lo >> 3u) | (difference.hi << 29u), difference.hi >> 3u);
    if round_bits > 4u || (round_bits == 4u && (significand.lo & 1u) != 0u) {
        let rounded_low = significand.lo + 1u;
        significand.lo = rounded_low;
        significand.hi += select(0u, 1u, rounded_low == 0u);
    }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        result_exp += 1u;
    }
    return U64Pair(significand.lo, (result_exp << 20u) | (significand.hi & 1048575u));
}

fn product_word(product: U128Words, index: u32) -> u32 { return product.words[index]; }
fn product_bit(product: U128Words, bit: u32) -> u32 {
    return (product_word(product, bit / 16u) >> (bit & 15u)) & 1u;
}
fn pair_multiply_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(left) || pair_is_zero(right) { return pair_zero(); }
    let a = pair_significand(left);
    let b = pair_significand(right);
    let a0 = a.lo & 65535u;
    let a1 = a.lo >> 16u;
    let a2 = a.hi & 65535u;
    let a3 = a.hi >> 16u;
    let b0 = b.lo & 65535u;
    let b1 = b.lo >> 16u;
    let b2 = b.hi & 65535u;
    let b3 = b.hi >> 16u;
    var words: array<u32, 8>;
    // Unrolled limb row 0; 16-bit limbs keep each product-plus-carry in u32.
    var carry0 = 0u;
    let accum_0_0 = words[0] + a0 * b0 + carry0;
    words[0] = accum_0_0 & 65535u;
    carry0 = accum_0_0 >> 16u;
    let accum_0_1 = words[1] + a0 * b1 + carry0;
    words[1] = accum_0_1 & 65535u;
    carry0 = accum_0_1 >> 16u;
    let accum_0_2 = words[2] + a0 * b2 + carry0;
    words[2] = accum_0_2 & 65535u;
    carry0 = accum_0_2 >> 16u;
    let accum_0_3 = words[3] + a0 * b3 + carry0;
    words[3] = accum_0_3 & 65535u;
    carry0 = accum_0_3 >> 16u;
    let carry_sum_0_4 = words[4] + carry0;
    words[4] = carry_sum_0_4 & 65535u;
    carry0 = carry_sum_0_4 >> 16u;
    let carry_sum_0_5 = words[5] + carry0;
    words[5] = carry_sum_0_5 & 65535u;
    carry0 = carry_sum_0_5 >> 16u;
    let carry_sum_0_6 = words[6] + carry0;
    words[6] = carry_sum_0_6 & 65535u;
    carry0 = carry_sum_0_6 >> 16u;
    let carry_sum_0_7 = words[7] + carry0;
    words[7] = carry_sum_0_7 & 65535u;
    carry0 = carry_sum_0_7 >> 16u;
    // Unrolled limb row 1; 16-bit limbs keep each product-plus-carry in u32.
    var carry1 = 0u;
    let accum_1_0 = words[1] + a1 * b0 + carry1;
    words[1] = accum_1_0 & 65535u;
    carry1 = accum_1_0 >> 16u;
    let accum_1_1 = words[2] + a1 * b1 + carry1;
    words[2] = accum_1_1 & 65535u;
    carry1 = accum_1_1 >> 16u;
    let accum_1_2 = words[3] + a1 * b2 + carry1;
    words[3] = accum_1_2 & 65535u;
    carry1 = accum_1_2 >> 16u;
    let accum_1_3 = words[4] + a1 * b3 + carry1;
    words[4] = accum_1_3 & 65535u;
    carry1 = accum_1_3 >> 16u;
    let carry_sum_1_5 = words[5] + carry1;
    words[5] = carry_sum_1_5 & 65535u;
    carry1 = carry_sum_1_5 >> 16u;
    let carry_sum_1_6 = words[6] + carry1;
    words[6] = carry_sum_1_6 & 65535u;
    carry1 = carry_sum_1_6 >> 16u;
    let carry_sum_1_7 = words[7] + carry1;
    words[7] = carry_sum_1_7 & 65535u;
    carry1 = carry_sum_1_7 >> 16u;
    // Unrolled limb row 2; 16-bit limbs keep each product-plus-carry in u32.
    var carry2 = 0u;
    let accum_2_0 = words[2] + a2 * b0 + carry2;
    words[2] = accum_2_0 & 65535u;
    carry2 = accum_2_0 >> 16u;
    let accum_2_1 = words[3] + a2 * b1 + carry2;
    words[3] = accum_2_1 & 65535u;
    carry2 = accum_2_1 >> 16u;
    let accum_2_2 = words[4] + a2 * b2 + carry2;
    words[4] = accum_2_2 & 65535u;
    carry2 = accum_2_2 >> 16u;
    let accum_2_3 = words[5] + a2 * b3 + carry2;
    words[5] = accum_2_3 & 65535u;
    carry2 = accum_2_3 >> 16u;
    let carry_sum_2_6 = words[6] + carry2;
    words[6] = carry_sum_2_6 & 65535u;
    carry2 = carry_sum_2_6 >> 16u;
    let carry_sum_2_7 = words[7] + carry2;
    words[7] = carry_sum_2_7 & 65535u;
    carry2 = carry_sum_2_7 >> 16u;
    // Unrolled limb row 3; 16-bit limbs keep each product-plus-carry in u32.
    var carry3 = 0u;
    let accum_3_0 = words[3] + a3 * b0 + carry3;
    words[3] = accum_3_0 & 65535u;
    carry3 = accum_3_0 >> 16u;
    let accum_3_1 = words[4] + a3 * b1 + carry3;
    words[4] = accum_3_1 & 65535u;
    carry3 = accum_3_1 >> 16u;
    let accum_3_2 = words[5] + a3 * b2 + carry3;
    words[5] = accum_3_2 & 65535u;
    carry3 = accum_3_2 >> 16u;
    let accum_3_3 = words[6] + a3 * b3 + carry3;
    words[6] = accum_3_3 & 65535u;
    carry3 = accum_3_3 >> 16u;
    let carry_sum_3_7 = words[7] + carry3;
    words[7] = carry_sum_3_7 & 65535u;
    carry3 = carry_sum_3_7 >> 16u;
    let product = U128Words(words);
    var highest = 105u;
    if (product.words[6] & 512u) == 0u { highest = 104u; }
    let shift = highest - 52u;
    // The normalized 53-bit product begins at bit 52 or 53. Pack its
    // 16-bit limbs into four 32-bit words and extract the retained bits,
    // guard, and sticky bits with constant shifts. The former per-bit loops
    // were on the hot descriptor path and compiled into thousands of
    // dependent integer operations for each Gaussian sample.
    let word0 = product.words[0] | (product.words[1] << 16u);
    let word1 = product.words[2] | (product.words[3] << 16u);
    let word2 = product.words[4] | (product.words[5] << 16u);
    let word3 = product.words[6] | (product.words[7] << 16u);
    let low_shift = shift - 32u; // 20 or 21 for the normalized product.
    let high_shift = 32u - low_shift;
    var significand = U64Pair(
        (word1 >> low_shift) | (word2 << high_shift),
        ((word2 >> low_shift) | (word3 << high_shift)) & 2097151u,
    );
    let guard_shift = low_shift - 1u;
    let guard = (word1 >> guard_shift) & 1u;
    let sticky_mask = (1u << guard_shift) - 1u;
    let sticky = word0 != 0u || (word1 & sticky_mask) != 0u;
    if guard != 0u && (sticky || (significand.lo & 1u) != 0u) {
        let next = significand.lo + 1u;
        significand.lo = next;
        significand.hi += select(0u, 1u, next == 0u);
    }
    var exponent = i32(pair_exponent(left)) + i32(pair_exponent(right)) - 1023;
    if highest == 105u { exponent += 1; }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        exponent += 1;
    }
    // IIR inputs and coefficients are nonnegative normal values or zero. A
    // product below the normal range is safely represented as zero for the
    // byte-valued output: at most eight positive recurrence passes per active
    // axis can amplify one omitted subnormal-range product by < 152, while
    // the bounded post-scale is <= 1, far below the 1/255 output threshold.
    if exponent <= 0 { return pair_zero(); }
    if exponent >= 2047 { return U64Pair(0xffffffffu, 0x7fefffffu); }
    return U64Pair(significand.lo, (u32(exponent) << 20u) | (significand.hi & 1048575u));
}

fn pair_from_f32(value: f32) -> U64Pair {
    let bits = bitcast<u32>(value);
    let exponent = (bits >> 23u) & 255u;
    let fraction = bits & 8388607u;
    if exponent == 0u && fraction == 0u { return pair_zero(); }
    var normalized = fraction;
    var double_exponent = 0u;
    if exponent != 0u {
        double_exponent = exponent + 896u;
    } else {
        var highest = 0u;
        for (var bit = 0u; bit < 23u; bit += 1u) { if fraction >= (1u << bit) { highest = bit; } }
        normalized = fraction << (23u - highest);
        double_exponent = highest + 874u;
    }
    normalized &= 8388607u;
    return U64Pair(normalized << 29u, (double_exponent << 20u) | (normalized >> 3u));
}

fn pair_floor_u32(value: U64Pair) -> u32 {
    let exponent = pair_exponent(value);
    if exponent < 1023u { return 0u; }
    let shift = exponent - 1023u;
    let significand = pair_significand(value);
    if shift >= 32u { return 0xffffffffu; }
    if shift >= 20u { return (significand.hi << (shift - 20u)) | (significand.lo >> (52u - shift)); }
    return significand.hi >> (20u - shift);
}

fn pair_from_u32(value: u32) -> U64Pair {
    if value == 0u { return pair_zero(); }
    var highest = 0u;
    for (var bit = 0u; bit < 32u; bit += 1u) { if value >= (1u << bit) { highest = bit; } }
    let normalized = value << (20u - highest);
    return U64Pair(0u, ((1023u + highest) << 20u) | (normalized & 1048575u));
}

fn pair_to_f32(value: U64Pair) -> f32 {
    let exponent = pair_exponent(value);
    if pair_is_zero(value) { return 0.0; }
    let significand = pair_significand(value);
    let f32_exp = exponent - 896u;
    var mantissa = (significand.hi << 3u) | (significand.lo >> 29u);
    let discarded = significand.lo & 0x1fffffffu;
    let halfway = 0x10000000u;
    if discarded > halfway || (discarded == halfway && (mantissa & 1u) != 0u) { mantissa += 1u; }
    var out_exp = f32_exp;
    if mantissa >= 16777216u { mantissa >>= 1u; out_exp += 1u; }
    return bitcast<f32>((out_exp << 23u) | (mantissa & 8388607u));
}

fn pair_less_positive(left: U64Pair, right: U64Pair) -> bool {
    let left_exp = pair_exponent(left);
    let right_exp = pair_exponent(right);
    return left_exp < right_exp
        || (left_exp == right_exp && (left.hi < right.hi || (left.hi == right.hi && left.lo < right.lo)));
}

fn pair_scale_pow2(value: U64Pair, exponent: u32) -> U64Pair {
    if pair_is_zero(value) { return value; }
    return U64Pair(value.lo, value.hi + (exponent << 20u));
}

fn pair_unscale_pow2(value: U64Pair, exponent: u32) -> U64Pair {
    if pair_is_zero(value) { return value; }
    return U64Pair(value.lo, value.hi - (exponent << 20u));
}


fn signed_from_f32(value: f32) -> SignedPair {
    let bits = bitcast<u32>(value);
    let magnitude = bitcast<f32>(bits & 0x7fffffffu);
    return SignedPair(pair_from_f32(magnitude), bits >> 31u);
}

fn signed_add(left: SignedPair, right: SignedPair) -> SignedPair {
    if left.negative == right.negative {
        return SignedPair(pair_add_positive(left.magnitude, right.magnitude), left.negative);
    }
    if pair_less_positive(left.magnitude, right.magnitude) {
        return SignedPair(pair_subtract_positive(right.magnitude, left.magnitude), right.negative);
    }
    return SignedPair(pair_subtract_positive(left.magnitude, right.magnitude), left.negative);
}

fn signed_multiply(left: SignedPair, right: SignedPair) -> SignedPair {
    return SignedPair(pair_multiply_positive(left.magnitude, right.magnitude), left.negative ^ right.negative);
}


struct Params {
    dims: vec4<u32>,
    crop: vec4<u32>,
    coeffs0: vec4<u32>, // dnu x low/high, dnu y low/high
    coeffs1: vec4<u32>, // post-scale low/high, reserved
    flags: vec4<u32>, // reserved, final-result, output-linear, current channel
}
@group(0) @binding(0) var<storage, read_write> work: array<u32>;
@group(0) @binding(1) var<storage, read> input_pixels: array<u32>;
@group(0) @binding(2) var<storage, read_write> output_pixels: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(4) var<storage, read> alpha_lut: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;
@group(0) @binding(6) var<storage, read> normalization_lut: array<u32>;
fn unpack(p: u32) -> vec4<u32> { return vec4<u32>(p & 255u, (p >> 8u) & 255u, (p >> 16u) & 255u, p >> 24u); }
fn pack(p: vec4<u32>) -> u32 { return p.x | (p.y << 8u) | (p.z << 16u) | (p.w << 24u); }
fn demul(c: u32, a: u32) -> u32 { return alpha_lut[a * 256u + c] & 255u; }
fn mul(c: u32, a: u32) -> u32 { return (alpha_lut[a * 256u + c] >> 8u) & 255u; }
fn read_pair(index: u32) -> U64Pair { return U64Pair(work[index], work[index + 1u]); }
fn write_pair(index: u32, value: U64Pair) { work[index] = value.lo; work[index + 1u] = value.hi; }
fn coefficient(low: u32, high: u32) -> U64Pair { return U64Pair(low, high); }
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.dims.x; let height = params.dims.y; let stride = params.dims.z;
    let stage = params.dims.w;
    if stage == 0u {
        let i = gid.x + gid.y * 4194240u; if i >= width * height { return; }
        let x = i % width; let y = i / width; let index = y * stride + x;
        let pixel = unpack(input_pixels[index]);
        let channel = params.flags.w;
        let lut = pixel[channel] * 2u;
        work[index * 2u] = normalization_lut[lut];
        work[index * 2u + 1u] = normalization_lut[lut + 1u];
        return;
    }
    if stage == 1u || stage == 2u {
        let line = gid.x + gid.y * 4194240u;
        let line_count = select(height, width, stage == 2u);
        if line >= line_count { return; }
        let extent = select(width, height, stage == 2u);
        var dnu = coefficient(params.coeffs0.x, params.coeffs0.y);
        if stage == 2u { dnu = coefficient(params.coeffs0.z, params.coeffs0.w); }
        for (var step = 0u; step < 4u; step += 1u) {
            var cached_forward_input = pair_zero();
            var cached_forward_product = pair_zero();
            var forward_cache_valid = false;
            for (var p = 1u; p < extent; p += 1u) {
                let x = select(p, line, stage == 2u);
                let y = select(line, p, stage == 2u);
                let index = y * stride + x;
                let previous = select(index - 1u, index - stride, stage == 2u);
                let prev = read_pair(previous * 2u);
                let current = read_pair(index * 2u);
                var product = cached_forward_product;
                if !forward_cache_valid || !pair_equal(prev, cached_forward_input) {
                    product = pair_multiply_positive(dnu, prev);
                    cached_forward_input = prev;
                    cached_forward_product = product;
                    forward_cache_valid = true;
                }
                write_pair(index * 2u, pair_add_positive(current, product));
            }
            var cached_backward_input = pair_zero();
            var cached_backward_product = pair_zero();
            var backward_cache_valid = false;
            var p = extent - 1u;
            loop {
                if p == 0u { break; }
                let x = select(p, line, stage == 2u);
                let y = select(line, p, stage == 2u);
                let index = y * stride + x;
                let previous = select(index - 1u, index - stride, stage == 2u);
                let current = read_pair(index * 2u);
                let neighbor = read_pair(previous * 2u);
                var product = cached_backward_product;
                if !backward_cache_valid || !pair_equal(current, cached_backward_input) {
                    product = pair_multiply_positive(dnu, current);
                    cached_backward_input = current;
                    cached_backward_product = product;
                    backward_cache_valid = true;
                }
                write_pair(previous * 2u, pair_add_positive(neighbor, product));
                p -= 1u;
            }
        }
        return;
    }
    if stage == 3u {
        let i = gid.x + gid.y * 4194240u; if i >= width * height { return; }
        let x = i % width; let y = i / width;
        let inside = x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w;
        if !inside { return; }
        let index = y * stride + x;
        let value = read_pair(index * 2u);
        let scale = coefficient(params.coeffs1.x, params.coeffs1.y);
        // Keep the reference's post-scale and byte conversion as distinct
        // binary64 operations: normalized recurrence values are scaled to a
        // byte only after the recurrence post-scale has been applied.
        let scaled = pair_multiply_positive(value, scale);
        let byte_scaled = pair_multiply_positive(scaled, pair_from_u32(255u));
        let byte_value = min(pair_floor_u32(byte_scaled), 255u);
        let shift = params.flags.w * 8u;
        atomicOr(&output_pixels[index], byte_value << shift);
        return;
    }
    let i = gid.x + gid.y * 4194240u; if i >= width * height { return; }
    let x = i % width; let y = i / width;
    let inside = x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w;
    if !inside { return; }
    let index = y * stride + x;
    let packed = atomicLoad(&output_pixels[index]);
    var out = unpack(packed);
    if params.flags.y != 0u && params.flags.z != 0u {
        let straight = vec3<u32>(demul(out.x, out.w), demul(out.y, out.w), demul(out.z, out.w));
        let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
        out = vec4<u32>(mul(encoded.x, out.w), mul(encoded.y, out.w), mul(encoded.z, out.w), out.w);
        atomicStore(&output_pixels[index], pack(out));
    }
}
"#;
const SVG_MORPHOLOGY_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, stage: horizontal/vertical/clear
    crop: vec4<u32>,
    window: vec4<u32>, // columns, rows, target x, target y
    flags: vec4<u32>, // erode, input-linear, target-linear, source-alpha/final/clear
}
@group(0) @binding(0) var<storage, read_write> output_pixels: array<u32>;
@group(0) @binding(1) var<storage, read> input_pixels: array<u32>;
@group(0) @binding(2) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(3) var<storage, read> alpha_lut: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;
fn unpack(p: u32) -> vec4<u32> { return vec4<u32>(p & 255u, (p >> 8u) & 255u, (p >> 16u) & 255u, p >> 24u); }
fn pack(p: vec4<u32>) -> u32 { return p.x | (p.y << 8u) | (p.z << 16u) | (p.w << 24u); }
fn demul(c: u32, a: u32) -> u32 { return alpha_lut[a * 256u + c] & 255u; }
fn mul(c: u32, a: u32) -> u32 { return (alpha_lut[a * 256u + c] >> 8u) & 255u; }
fn convert(pixel: u32, source_alpha: bool) -> vec4<u32> {
    var p = unpack(pixel);
    if source_alpha { p = vec4<u32>(0u, 0u, 0u, p.w); }
    if params.flags.y == params.flags.z { return p; }
    let straight = vec3<u32>(demul(p.x, p.w), demul(p.y, p.w), demul(p.z, p.w));
    let base = select(256u, 0u, params.flags.z != 0u);
    let c = vec3<u32>(colorspace_luts[base + straight.x], colorspace_luts[base + straight.y], colorspace_luts[base + straight.z]);
    return vec4<u32>(mul(c.x, p.w), mul(c.y, p.w), mul(c.z, p.w), p.w);
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.dims.x; let height = params.dims.y; let stride = params.dims.z;
    let count = width * height;
    if params.dims.w == 2u {
        let i = (gid.x + gid.y * 4194240u); if i >= count { return; }
        output_pixels[(i / width) * stride + (i % width)] = 0u;
        return;
    }
    if params.dims.w == 0u {
        let i = (gid.x + gid.y * 4194240u); if i >= count { return; }
        let x = i % width; let y = i / width;
        var value = select(vec4<u32>(0u), vec4<u32>(255u), params.flags.x != 0u);
        for (var ox = 0u; ox < params.window.x; ox += 1u) {
            let sx = i32(x) - i32(params.window.z) + i32(ox);
            if sx < 0 || sx >= i32(width) { continue; }
            let sample = convert(input_pixels[y * stride + u32(sx)], (params.flags.w & 1u) != 0u);
            if params.flags.x != 0u { value = min(value, sample); } else { value = max(value, sample); }
        }
        output_pixels[y * stride + x] = pack(value);
        return;
    }
    let i = (gid.x + gid.y * 4194240u); if i >= count { return; }
    let x = i % width; let y = i / width;
    var value = select(vec4<u32>(0u), vec4<u32>(255u), params.flags.x != 0u);
    for (var oy = 0u; oy < params.window.y; oy += 1u) {
        let sy = i32(y) - i32(params.window.w) + i32(oy);
        if sy < 0 || sy >= i32(height) { continue; }
        let sample = unpack(input_pixels[u32(sy) * stride + x]);
        if params.flags.x != 0u { value = min(value, sample); } else { value = max(value, sample); }
    }
    if (params.flags.w & 2u) != 0u && params.flags.z != 0u {
        let straight = vec3<u32>(demul(value.x, value.w), demul(value.y, value.w), demul(value.z, value.w));
        let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
        value = vec4<u32>(mul(encoded.x, value.w), mul(encoded.y, value.w), mul(encoded.z, value.w), value.w);
    }
    let inside = x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w;
    output_pixels[y * stride + x] = select(0u, pack(value), inside);
}
"#;
const SVG_CONVOLVE_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, kernel element count
    kernel: vec4<u32>, // columns, rows, target x, target y
    flags: vec4<u32>, // edge mode, preserve alpha, input linear, target linear
    crop: vec4<u32>,
    values: vec4<f32>, // divisor, bias, source alpha, final result
    trace: vec4<u32>, // target x/y, enabled, padding
}
@group(0) @binding(0) var<storage, read_write> output_pixels: array<u32>;
@group(0) @binding(1) var<storage, read> input_pixels: array<u32>;
@group(0) @binding(2) var<storage, read> coefficients: array<f32>;
@group(0) @binding(3) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(4) var<storage, read> alpha_lut: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;
@group(0) @binding(6) var<storage, read_write> trace_words: array<u32>;
@group(0) @binding(7) var<storage, read> normalized_products: array<f32>;
fn unpack(p: u32) -> vec4<u32> { return vec4<u32>(p & 255u, (p >> 8u) & 255u, (p >> 16u) & 255u, p >> 24u); }
fn pack(p: vec4<u32>) -> u32 { return p.x | (p.y << 8u) | (p.z << 16u) | (p.w << 24u); }
fn demul(c: u32, a: u32) -> u32 { return alpha_lut[a * 256u + c] & 255u; }
fn mul(c: u32, a: u32) -> u32 { return (alpha_lut[a * 256u + c] >> 8u) & 255u; }
fn converted(pixel: u32) -> vec4<u32> {
    var p = unpack(pixel);
    if params.values.z != 0.0 { p = vec4<u32>(0u, 0u, 0u, p.w); }
    if params.flags.z == params.flags.w { return p; }
    let straight = vec3<u32>(demul(p.x, p.w), demul(p.y, p.w), demul(p.z, p.w));
    let base = select(256u, 0u, params.flags.w != 0u);
    let encoded = vec3<u32>(colorspace_luts[base + straight.x], colorspace_luts[base + straight.y], colorspace_luts[base + straight.z]);
    return vec4<u32>(mul(encoded.x, p.w), mul(encoded.y, p.w), mul(encoded.z, p.w), p.w);
}
fn unpremultiplied(p: vec4<u32>) -> vec4<u32> {
    return vec4<u32>(demul(p.x, p.w), demul(p.y, p.w), demul(p.z, p.w), p.w);
}
fn edge_coordinate(value: i32, extent: u32) -> i32 {
    if params.flags.x == 1u { return clamp(value, 0, i32(extent) - 1); }
    if params.flags.x == 2u {
        var wrapped = value;
        while wrapped < 0 { wrapped += i32(extent); }
        return wrapped % i32(extent);
    }
    return value;
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = params.dims.x * params.dims.y;
    let i = (gid.x + gid.y * 4194240u);
    if i >= count { return; }
    let x = i % params.dims.x; let y = i / params.dims.x;
    var original = converted(input_pixels[y * params.dims.z + x]);
    if params.flags.y != 0u { original = unpremultiplied(original); }
    let tracing = params.trace.z != 0u && x == params.trace.x && y == params.trace.y;
    if tracing {
        trace_words[0] = pack(original);
        trace_words[1] = params.kernel.x;
        trace_words[2] = params.kernel.y;
        trace_words[3] = 0u;
    }
    var sums = vec4<f32>(0.0);
    for (var oy = 0u; oy < params.kernel.y; oy += 1u) {
        for (var ox = 0u; ox < params.kernel.x; ox += 1u) {
            var sx = i32(x) - i32(params.kernel.z) + i32(ox);
            var sy = i32(y) - i32(params.kernel.w) + i32(oy);
            if params.flags.x != 0u {
                sx = edge_coordinate(sx, params.dims.x);
                sy = edge_coordinate(sy, params.dims.y);
            } else if sx < 0 || sy < 0 || sx >= i32(params.dims.x) || sy >= i32(params.dims.y) {
                continue;
            }
            var p = converted(input_pixels[u32(sy) * params.dims.z + u32(sx)]);
            if params.flags.y != 0u { p = unpremultiplied(p); }
            let coefficient = coefficients[(params.kernel.y - 1u - oy) * params.kernel.x + (params.kernel.x - 1u - ox)];
            let product_base = ((params.kernel.y - 1u - oy) * params.kernel.x + (params.kernel.x - 1u - ox)) * 256u;
            sums.x = sums.x + normalized_products[product_base + p.x];
            sums.y = sums.y + normalized_products[product_base + p.y];
            sums.z = sums.z + normalized_products[product_base + p.z];
            if params.flags.y == 0u { sums.w = sums.w + normalized_products[product_base + p.w]; }
            if tracing {
                let tap = oy * params.kernel.x + ox;
                let base = 4u + tap * 6u;
                trace_words[base] = pack(p);
                trace_words[base + 1u] = bitcast<u32>(coefficient);
                trace_words[base + 2u] = bitcast<u32>(sums.x);
                trace_words[base + 3u] = bitcast<u32>(sums.y);
                trace_words[base + 4u] = bitcast<u32>(sums.z);
                trace_words[base + 5u] = bitcast<u32>(sums.w);
            }
        }
    }
    var alpha = f32(original.w) / 255.0;
    if params.flags.y == 0u { alpha = sums.w / params.values.x + params.values.y; }
    let bounded_alpha = clamp(alpha, 0.0, 1.0);
    var out: vec4<u32>;
    if params.flags.y != 0u {
        out = vec4<u32>(
            u32(floor(clamp(sums.x / params.values.x + params.values.y * alpha, 0.0, 1.0) * bounded_alpha * 255.0 + 0.5)),
            u32(floor(clamp(sums.y / params.values.x + params.values.y * alpha, 0.0, 1.0) * bounded_alpha * 255.0 + 0.5)),
            u32(floor(clamp(sums.z / params.values.x + params.values.y * alpha, 0.0, 1.0) * bounded_alpha * 255.0 + 0.5)),
            u32(floor(bounded_alpha * 255.0 + 0.5)));
    } else {
        out = vec4<u32>(
            u32(floor(clamp(sums.x / params.values.x + params.values.y * alpha, 0.0, bounded_alpha) * 255.0 + 0.5)),
            u32(floor(clamp(sums.y / params.values.x + params.values.y * alpha, 0.0, bounded_alpha) * 255.0 + 0.5)),
            u32(floor(clamp(sums.z / params.values.x + params.values.y * alpha, 0.0, bounded_alpha) * 255.0 + 0.5)),
            u32(floor(bounded_alpha * 255.0 + 0.5)));
    }
    if params.flags.w != 0u && params.values.w != 0.0 {
        let straight = vec3<u32>(demul(out.x, out.w), demul(out.y, out.w), demul(out.z, out.w));
        let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
        out = vec4<u32>(mul(encoded.x, out.w), mul(encoded.y, out.w), mul(encoded.z, out.w), out.w);
    }
    let inside = x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w;
    output_pixels[y * params.dims.z + x] = select(0u, pack(out), inside);
}
"#;
const SVG_DISPLACEMENT_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, padding
    flags: vec4<u32>, // input1 linear, input2 linear, target linear, final result
    channels: vec4<u32>, // x selector, y selector, source-alpha input1, source-alpha input2
    scales: vec4<f32>, // transform x/y scales, authored displacement scale, padding
    crop: vec4<u32>,
}
@group(0) @binding(0) var<storage, read_write> output_pixels: array<u32>;
@group(0) @binding(1) var<storage, read> source_pixels: array<u32>;
@group(0) @binding(2) var<storage, read> map_pixels: array<u32>;
@group(0) @binding(3) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(4) var<storage, read> alpha_lut: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;
@group(0) @binding(6) var<storage, read_write> trace: array<u32>;
fn unpack(p: u32) -> vec4<u32> { return vec4<u32>(p & 255u, (p >> 8u) & 255u, (p >> 16u) & 255u, p >> 24u); }
fn pack(p: vec4<u32>) -> u32 { return p.x | (p.y << 8u) | (p.z << 16u) | (p.w << 24u); }
fn demul(c: u32, a: u32) -> u32 { return alpha_lut[a * 256u + c] & 255u; }
fn mul(c: u32, a: u32) -> u32 { return (alpha_lut[a * 256u + c] >> 8u) & 255u; }
fn converted(pixel: u32, input_linear: u32, target_linear: u32, source_alpha: u32) -> vec4<u32> {
    var p = unpack(pixel);
    if source_alpha != 0u { p = vec4<u32>(0u, 0u, 0u, p.w); }
    if input_linear == target_linear { return p; }
    let straight = vec3<u32>(demul(p.x, p.w), demul(p.y, p.w), demul(p.z, p.w));
    let base = select(256u, 0u, target_linear != 0u);
    let c = vec3<u32>(colorspace_luts[base + straight.x], colorspace_luts[base + straight.y], colorspace_luts[base + straight.z]);
    return vec4<u32>(mul(c.x, p.w), mul(c.y, p.w), mul(c.z, p.w), p.w);
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = params.dims.x * params.dims.y;
    let i = (gid.x + gid.y * 4194240u);
    if i >= count { return; }
    let x = i % params.dims.x;
    let y = i / params.dims.x;
    var result = 0u;
    var map_raw = 0u;
    var map_converted = vec4<u32>(0u);
    var mapped = vec2<i32>(-1, -1);
    var source_raw = 0u;
    var source_converted = vec4<u32>(0u);
    let inside = x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w;
    if inside {
        map_raw = map_pixels[y * params.dims.z + x];
        let map = converted(map_raw, params.flags.y, params.flags.z, params.channels.w);
        map_converted = map;
        let dx = f32(map[params.channels.x]) / 255.0 - 0.5;
        let dy = f32(map[params.channels.y]) / 255.0 - 0.5;
        let ox = i32(round(f32(x) + dx * params.scales.x * params.scales.z));
        let oy = i32(round(f32(y) + dy * params.scales.y * params.scales.z));
        mapped = vec2<i32>(ox, oy);
        if ox >= 0 && oy >= 0 && ox < i32(params.dims.x) && oy < i32(params.dims.y) {
            source_raw = source_pixels[u32(oy) * params.dims.z + u32(ox)];
            let source = converted(source_raw, params.flags.x, params.flags.z, params.channels.z);
            source_converted = source;
            if params.flags.w != 0u && params.flags.z != 0u {
                let straight = vec3<u32>(demul(source.x, source.w), demul(source.y, source.w), demul(source.z, source.w));
                let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
                result = pack(vec4<u32>(mul(encoded.x, source.w), mul(encoded.y, source.w), mul(encoded.z, source.w), source.w));
            } else {
                result = pack(source);
            }
        }
    }
    output_pixels[y * params.dims.z + x] = result;
    if params.dims.w != 0u && x == 8u && y == 6u {
        trace[0] = map_raw;
        trace[1] = pack(map_converted);
        trace[2] = bitcast<u32>(f32(mapped.x));
        trace[3] = bitcast<u32>(f32(mapped.y));
        trace[4] = source_raw;
        trace[5] = pack(source_converted);
        trace[6] = result;
        trace[7] = select(0u, 1u, inside);
    }
}
"#;
const SVG_TURBULENCE_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, output color-space flags
    values_hi: vec4<f32>,
    values_lo: vec4<f32>,
    offsets_hi: vec4<f32>,
    offsets_lo: vec4<f32>,
    config: vec4<u32>, // octaves, fractal-noise, stitch-tiles, padding
    crop: vec4<u32>,
    trace: vec4<u32>, // test-only traced local pixel x/y, enabled, padding
}
struct Wide { hi: f32, lo: f32 }
@group(0) @binding(0) var<storage, read_write> output_pixels: array<u32>;
@group(0) @binding(1) var<storage, read> permutation: array<u32>;
@group(0) @binding(2) var<storage, read> gradients: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(4) var<storage, read> alpha_lut: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;
@group(0) @binding(6) var<storage, read_write> trace: array<u32>;
fn wide(value: f32) -> Wide { return Wide(value, 0.0); }
fn wide_add(a: Wide, b: Wide) -> Wide {
    let sum = a.hi + b.hi;
    let virtual_b = sum - a.hi;
    let error = ((a.hi - (sum - virtual_b)) + (b.hi - virtual_b)) + a.lo + b.lo;
    let hi = sum + error;
    return Wide(hi, error - (hi - sum));
}
fn wide_neg(a: Wide) -> Wide { return Wide(-a.hi, -a.lo); }
fn wide_sub(a: Wide, b: Wide) -> Wide { return wide_add(a, wide_neg(b)); }
fn wide_mul(a: Wide, b: Wide) -> Wide {
    let product = a.hi * b.hi;
    let error = fma(a.hi, b.hi, -product) + a.hi * b.lo + a.lo * b.hi;
    let hi = product + error;
    return Wide(hi, error - (hi - product));
}
fn wide_div(a: Wide, b: Wide) -> Wide {
    let q1 = a.hi / b.hi;
    let remainder = wide_sub(a, wide_mul(wide(q1), b));
    let q2 = (remainder.hi + remainder.lo) / b.hi;
    return wide_add(wide(q1), wide(q2));
}
fn wide_trunc_i32(a: Wide) -> i32 {
    var value = i32(a.hi);
    if f32(value) == a.hi {
        if a.hi > 0.0 && a.lo < 0.0 { value -= 1; }
        if a.hi < 0.0 && a.lo > 0.0 { value += 1; }
    }
    return value;
}
fn wide_abs(a: Wide) -> Wide {
    if a.hi < 0.0 || (a.hi == 0.0 && a.lo < 0.0) { return wide_neg(a); }
    return a;
}
fn wide_less(a: Wide, b: Wide) -> bool {
    return a.hi < b.hi || (a.hi == b.hi && a.lo < b.lo);
}
fn wide_is_zero(a: Wide) -> bool { return a.hi == 0.0 && a.lo == 0.0; }
struct LatticeCoordinate { base: i32, fraction: Wide }
fn lattice_coordinate(value: Wide) -> LatticeCoordinate {
    // Resvg truncates (value + 4096) toward zero, then subtracts that
    // integer to get the fractional coordinate. Adding and subtracting 4096
    // in f32 loses low bits near ordinary fractional pixel positions, so
    // derive the same result from the small coordinate and exact integer
    // identities instead.
    let integer = wide_trunc_i32(value);
    let remainder = wide_sub(value, wide(f32(integer)));
    let zero = wide(0.0);
    let negative_perlin = wide(-4096.0);
    let positive_half_ulp_at_perlin = wide(4.547473508864641e-13);
    let negative_half_ulp_at_perlin = wide(2.2737367544323206e-13);
    var rounds_to_perlin = false;
    if wide_less(value, zero) {
        rounds_to_perlin = !wide_less(negative_half_ulp_at_perlin, wide_abs(value));
    } else {
        rounds_to_perlin = !wide_less(positive_half_ulp_at_perlin, value);
    }
    if rounds_to_perlin {
        // The pinned f64 addition itself rounds values inside half an ulp of
        // 4096 back to exactly 4096. Preserve that behavior at the origin.
        return LatticeCoordinate(4096, zero);
    }
    if !wide_less(value, negative_perlin) && wide_less(value, zero)
        && !wide_is_zero(remainder)
    {
        return LatticeCoordinate(integer + 4095, wide_add(remainder, wide(1.0)));
    }
    return LatticeCoordinate(integer + 4096, remainder);
}
fn wide_f32(a: Wide) -> f32 { return a.hi + a.lo; }
fn wide_lerp(t: Wide, a: Wide, b: Wide) -> Wide {
    return wide_add(a, wide_mul(t, wide_sub(b, a)));
}
fn smooth_curve(t: Wide) -> Wide {
    return wide_mul(wide_mul(t, t), wide_sub(wide(3.0), wide_mul(wide(2.0), t)));
}
fn grad(channel: u32, idx: u32) -> vec4<f32> {
    return gradients[channel * 514u + idx];
}
fn noise(channel: u32, x: Wide, y: Wide, stitch: vec4<i32>) -> Wide {
    let lattice_x = lattice_coordinate(x);
    let lattice_y = lattice_coordinate(y);
    var bx0 = lattice_x.base;
    var bx1 = bx0 + 1;
    let rx0 = lattice_x.fraction;
    let rx1 = wide_sub(rx0, wide(1.0));
    var by0 = lattice_y.base;
    var by1 = by0 + 1;
    let ry0 = lattice_y.fraction;
    let ry1 = wide_sub(ry0, wide(1.0));
    if params.config.z != 0u {
        if bx0 >= stitch.z { bx0 -= stitch.x; }
        if bx1 >= stitch.z { bx1 -= stitch.x; }
        if by0 >= stitch.w { by0 -= stitch.y; }
        if by1 >= stitch.w { by1 -= stitch.y; }
    }
    bx0 = bx0 & 255; bx1 = bx1 & 255;
    by0 = by0 & 255; by1 = by1 & 255;
    let i = permutation[u32(bx0)];
    let j = permutation[u32(bx1)];
    let b00 = permutation[i + u32(by0)];
    let b10 = permutation[j + u32(by0)];
    let b01 = permutation[i + u32(by1)];
    let b11 = permutation[j + u32(by1)];
    let q00 = grad(channel, b00); let q10 = grad(channel, b10);
    let q01 = grad(channel, b01); let q11 = grad(channel, b11);
    let u = wide_add(wide_mul(rx0, Wide(q00.x, q00.y)), wide_mul(ry0, Wide(q00.z, q00.w)));
    let v = wide_add(wide_mul(rx1, Wide(q10.x, q10.y)), wide_mul(ry0, Wide(q10.z, q10.w)));
    let a = wide_lerp(smooth_curve(rx0), u, v);
    let u1 = wide_add(wide_mul(rx0, Wide(q01.x, q01.y)), wide_mul(ry1, Wide(q01.z, q01.w)));
    let v1 = wide_add(wide_mul(rx1, Wide(q11.x, q11.y)), wide_mul(ry1, Wide(q11.z, q11.w)));
    let b = wide_lerp(smooth_curve(rx0), u1, v1);
    return wide_lerp(smooth_curve(ry0), a, b);
}
fn turbulence(channel: u32, px: u32, py: u32) -> f32 {
    let offset_x = Wide(params.offsets_hi.x, params.offsets_lo.x);
    let offset_y = Wide(params.offsets_hi.y, params.offsets_lo.y);
    let scale_x = Wide(params.values_hi.z, params.values_lo.z);
    let scale_y = Wide(params.values_hi.w, params.values_lo.w);
    let frequency_x = Wide(params.values_hi.x, params.values_lo.x);
    let frequency_y = Wide(params.values_hi.y, params.values_lo.y);
    var x = wide_mul(wide_div(wide_add(wide(f32(px)), offset_x), scale_x), frequency_x);
    var y = wide_mul(wide_div(wide_add(wide(f32(py)), offset_y), scale_y), frequency_y);
    var sum = wide(0.0);
    var ratio = 1.0;
    var stitch = vec4<i32>(0);
    if params.config.z != 0u {
        let tile_width = Wide(params.offsets_hi.z, params.offsets_lo.z);
        let tile_height = Wide(params.offsets_hi.w, params.offsets_lo.w);
        stitch.x = wide_trunc_i32(wide_add(wide_mul(tile_width, frequency_x), wide(0.5)));
        stitch.y = wide_trunc_i32(wide_add(wide_mul(tile_height, frequency_y), wide(0.5)));
        stitch.z = wide_trunc_i32(wide_add(wide_add(wide_mul(wide(f32(px)), frequency_x), wide(4096.0)), wide(f32(stitch.x))));
        stitch.w = wide_trunc_i32(wide_add(wide_add(wide_mul(wide(f32(py)), frequency_y), wide(4096.0)), wide(f32(stitch.y))));
    }
    for (var octave = 0u; octave < params.config.x; octave += 1u) {
        var n = noise(channel, x, y, stitch);
        if params.config.y == 0u { n = wide_abs(n); }
        let contribution = wide_mul(n, wide(1.0 / ratio));
        if params.trace.z != 0u && px == params.trace.x && py == params.trace.y && octave < 2u {
            trace[7u + octave * 4u + channel] = bitcast<u32>(wide_f32(contribution));
        }
        sum = wide_add(sum, contribution);
        x = wide_mul(x, wide(2.0)); y = wide_mul(y, wide(2.0)); ratio *= 2.0;
        if params.config.z != 0u {
            stitch.x *= 2; stitch.z = 2 * stitch.z - 4096;
            stitch.y *= 2; stitch.w = 2 * stitch.w - 4096;
        }
    }
    if params.config.y != 0u { sum = wide_mul(wide_add(wide_mul(sum, wide(255.0)), wide(255.0)), wide(0.5)); }
    else { sum = wide_mul(sum, wide(255.0)); }
    return wide_f32(sum);
}
fn bounded(value: f32) -> u32 { return u32(clamp(value, 0.0, 255.0) + 0.5); }
fn pack(c: vec4<u32>) -> u32 { return c.x | (c.y << 8u) | (c.z << 16u) | (c.w << 24u); }
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = (gid.x + gid.y * 4194240u);
    let count = params.dims.x * params.dims.y;
    if i >= count { return; }
    let x = i % params.dims.x;
    let y = i / params.dims.x;
    var out = vec4<u32>(0u);
    if x >= params.crop.x && y >= params.crop.y && x < params.crop.x + params.crop.z && y < params.crop.y + params.crop.w {
        let alpha = bounded(turbulence(3u, x, y));
        var c = vec4<u32>(
            bounded(turbulence(0u, x, y)),
            bounded(turbulence(1u, x, y)),
            bounded(turbulence(2u, x, y)), alpha);
        if params.trace.z != 0u && x == params.trace.x && y == params.trace.y {
            trace[0] = bitcast<u32>(turbulence(0u, x, y));
            trace[1] = bitcast<u32>(turbulence(1u, x, y));
            trace[2] = bitcast<u32>(turbulence(2u, x, y));
            trace[3] = bitcast<u32>(turbulence(3u, x, y));
            trace[4] = pack(c);
        }
        c = vec4<u32>(
            (alpha_lut[alpha * 256u + c.x] >> 8u) & 255u,
            (alpha_lut[alpha * 256u + c.y] >> 8u) & 255u,
            (alpha_lut[alpha * 256u + c.z] >> 8u) & 255u, alpha);
        if params.trace.z != 0u && x == params.trace.x && y == params.trace.y {
            trace[5] = pack(c);
        }
        if (params.dims.w & 2u) != 0u {
            let straight = vec3<u32>(
                alpha_lut[c.w * 256u + c.x] & 255u,
                alpha_lut[c.w * 256u + c.y] & 255u,
                alpha_lut[c.w * 256u + c.z] & 255u);
            let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
            c = vec4<u32>(
                (alpha_lut[c.w * 256u + encoded.x] >> 8u) & 255u,
                (alpha_lut[c.w * 256u + encoded.y] >> 8u) & 255u,
                (alpha_lut[c.w * 256u + encoded.z] >> 8u) & 255u, c.w);
        }
        if params.trace.z != 0u && x == params.trace.x && y == params.trace.y {
            trace[6] = pack(c);
        }
        out = c;
    }
    output_pixels[y * params.dims.z + x] = pack(out);
}
"#;
const SVG_LIGHTING_WGSL: &str = r#"
struct Params {
    dims: vec4<u32>, // width, height, stride, flags: linear output, specular, final
    surface: vec4<f32>, // surface scale, diffuse constant, specular constant, exponent
    light0: vec4<f32>, // distant vector or transformed point origin
    light1: vec4<f32>, // transformed spot target and spot exponent
    light2: vec4<f32>, // spot cone cosine and enabled flag
    color: vec4<u32>, // lighting RGB bytes
    crop: vec4<u32>,
}
@group(0) @binding(0) var<storage, read_write> output_pixels: array<u32>;
@group(0) @binding(1) var<storage, read> input_pixels: array<u32>;
@group(0) @binding(2) var<storage, read> colorspace_luts: array<u32>;
@group(0) @binding(3) var<storage, read> alpha_lut: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;
fn alpha_at(x: u32, y: u32) -> i32 {
    return i32((input_pixels[y * params.dims.z + x] >> 24u) & 255u);
}
fn normal_data(x: u32, y: u32) -> vec4<f32> {
    let w = params.dims.x;
    let h = params.dims.y;
    let c = alpha_at(x, y);
    var nx: i32;
    var ny: i32;
    var fx = 0.25;
    var fy = 0.25;
    if x == 0u && y == 0u {
        let r = alpha_at(1u, 0u); let b = alpha_at(0u, 1u); let br = alpha_at(1u, 1u);
        nx = -2 * c + 2 * r - b + br; ny = -2 * c - r + 2 * b + br; fx = 2.0 / 3.0; fy = 2.0 / 3.0;
    } else if x + 1u == w && y == 0u {
        let l = alpha_at(x - 1u, 0u); let bl = alpha_at(x - 1u, 1u); let b = alpha_at(x, 1u);
        nx = -2 * l + 2 * c - bl + b; ny = -l - 2 * c + bl + 2 * b; fx = 2.0 / 3.0; fy = 2.0 / 3.0;
    } else if x == 0u && y + 1u == h {
        let t = alpha_at(0u, y - 1u); let tr = alpha_at(1u, y - 1u); let r = alpha_at(1u, y);
        nx = -t + tr - 2 * c + 2 * r; ny = -2 * t - tr + 2 * c + r; fx = 2.0 / 3.0; fy = 2.0 / 3.0;
    } else if x + 1u == w && y + 1u == h {
        let tl = alpha_at(x - 1u, y - 1u); let t = alpha_at(x, y - 1u); let l = alpha_at(x - 1u, y);
        nx = -tl + t - 2 * l + 2 * c; ny = -tl - 2 * t + l + 2 * c; fx = 2.0 / 3.0; fy = 2.0 / 3.0;
    } else if y == 0u {
        let l = alpha_at(x - 1u, 0u); let r = alpha_at(x + 1u, 0u);
        let bl = alpha_at(x - 1u, 1u); let b = alpha_at(x, 1u); let br = alpha_at(x + 1u, 1u);
        nx = -2 * l + 2 * r - bl + br; ny = -l - 2 * c - r + bl + 2 * b + br; fx = 1.0 / 3.0; fy = 0.5;
    } else if y + 1u == h {
        let tl = alpha_at(x - 1u, y - 1u); let t = alpha_at(x, y - 1u); let tr = alpha_at(x + 1u, y - 1u);
        let l = alpha_at(x - 1u, y); let r = alpha_at(x + 1u, y);
        nx = -tl + tr - 2 * l + 2 * r; ny = -tl - 2 * t - tr + l + 2 * c + r; fx = 1.0 / 3.0; fy = 0.5;
    } else if x == 0u {
        let t = alpha_at(0u, y - 1u); let tr = alpha_at(1u, y - 1u); let r = alpha_at(1u, y);
        let b = alpha_at(0u, y + 1u); let br = alpha_at(1u, y + 1u);
        nx = -t + tr - 2 * c + 2 * r - b + br; ny = -2 * t - tr + 2 * b + br; fx = 0.5; fy = 1.0 / 3.0;
    } else if x + 1u == w {
        let tl = alpha_at(x - 1u, y - 1u); let t = alpha_at(x, y - 1u); let l = alpha_at(x - 1u, y);
        let b = alpha_at(x, y + 1u); let bl = alpha_at(x - 1u, y + 1u);
        nx = -tl + t - 2 * l + 2 * c - bl + b; ny = -tl - 2 * t + bl + 2 * b; fx = 0.5; fy = 1.0 / 3.0;
    } else {
        let tl = alpha_at(x - 1u, y - 1u); let t = alpha_at(x, y - 1u); let tr = alpha_at(x + 1u, y - 1u);
        let l = alpha_at(x - 1u, y); let r = alpha_at(x + 1u, y);
        let bl = alpha_at(x - 1u, y + 1u); let b = alpha_at(x, y + 1u); let br = alpha_at(x + 1u, y + 1u);
        nx = -tl + tr - 2 * l + 2 * r - bl + br; ny = -tl - 2 * t - tr + bl + 2 * b + br;
    }
    return vec4<f32>(f32(nx), f32(ny), fx, fy);
}
fn round_byte(value: f32) -> u32 { return u32(clamp(value, 0.0, 255.0) + 0.5); }
fn lighting_pow(value: f32, exponent: f32) -> f32 {
    if value <= 0.0 { return 0.0; }
    if abs(exponent - 1.0) <= 0.00000048 { return value; }
    return pow(value, exponent);
}
fn demul(c: u32, a: u32) -> u32 { return alpha_lut[a * 256u + c] & 255u; }
fn mul(c: u32, a: u32) -> u32 { return (alpha_lut[a * 256u + c] >> 8u) & 255u; }
fn pack(c: vec4<u32>) -> u32 { return c.x | (c.y << 8u) | (c.z << 16u) | (c.w << 24u); }
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = params.dims.x * params.dims.y;
    let idx = (gid.x + gid.y * 4194240u);
    if idx >= count || params.dims.x < 3u || params.dims.y < 3u { return; }
    let x = idx % params.dims.x; let y = idx / params.dims.x;
    if x < params.crop.x || y < params.crop.y || x >= params.crop.x + params.crop.z || y >= params.crop.y + params.crop.w { output_pixels[y * params.dims.z + x] = 0u; return; }
    let nd = normal_data(x, y);
    let nx = nd.x; let ny = nd.y;
    let light_kind = (params.dims.w >> 3u) & 3u;
    var light = params.light0.xyz;
    var spot_color_factor = 1.0;
    if light_kind != 0u {
        let surface_z = f32(alpha_at(x, y)) / 255.0 * params.surface.x;
        let vector = params.light0.xyz - vec3<f32>(f32(x), f32(y), surface_z);
        let vector_length = length(vector);
        if vector_length > 0.0 { light = vector / vector_length; } else { light = vector; }
    }
    if light_kind == 2u {
        let direction = params.light1.xyz - params.light0.xyz;
        let direction_length = length(direction);
        var normalized_direction = direction;
        if direction_length > 0.0 { normalized_direction = direction / direction_length; }
        let minus_l_dot_s = -dot(light, normalized_direction);
        if minus_l_dot_s <= 0.0 || (params.light2.y != 0.0 && minus_l_dot_s < params.light2.x) {
            spot_color_factor = 0.0;
        } else {
            spot_color_factor = lighting_pow(minus_l_dot_s, params.light1.w);
        }
    }
    var factor: f32;
    if nx == 0.0 && ny == 0.0 {
        if (params.dims.w & 2u) != 0u {
            let h = light + vec3<f32>(0.0, 0.0, 1.0);
            let hl = length(h);
            factor = 0.0;
            if hl > 0.0 { factor = lighting_pow(h.z / hl, params.surface.w) * params.surface.z; }
        } else { factor = light.z * params.surface.y; }
    } else {
        let surface_depth = params.surface.x / 255.0;
        var n = vec3<f32>(-nx * surface_depth, -ny * surface_depth, 1.0);
        n.x = n.x * nd.z;
        n.y = n.y * nd.w;
        let nl = length(n);
        if (params.dims.w & 2u) != 0u {
            let h = light + vec3<f32>(0.0, 0.0, 1.0); let hl = length(h);
            factor = 0.0;
            if nl > 0.0 && hl > 0.0 { factor = lighting_pow(dot(n, h) / nl / hl, params.surface.w) * params.surface.z; }
        } else { factor = dot(n, light) / nl * params.surface.y; }
    }
    let light_color = vec3<u32>(
        round_byte(f32(params.color.x) * spot_color_factor),
        round_byte(f32(params.color.y) * spot_color_factor),
        round_byte(f32(params.color.z) * spot_color_factor));
    let color = vec3<u32>(round_byte(f32(light_color.x) * factor), round_byte(f32(light_color.y) * factor), round_byte(f32(light_color.z) * factor));
    var alpha = 255u;
    if (params.dims.w & 2u) != 0u { alpha = max(color.x, max(color.y, color.z)); }
    var out = vec4<u32>(color, alpha);
    if (params.dims.w & 1u) != 0u && (params.dims.w & 4u) != 0u {
        let straight = vec3<u32>(demul(out.x, alpha), demul(out.y, alpha), demul(out.z, alpha));
        let encoded = vec3<u32>(colorspace_luts[256u + straight.x], colorspace_luts[256u + straight.y], colorspace_luts[256u + straight.z]);
        out = vec4<u32>(mul(encoded.x, alpha), mul(encoded.y, alpha), mul(encoded.z, alpha), alpha);
    }
    output_pixels[y * params.dims.z + x] = pack(out);
}
"#;
const SVG_UNION_CLIP_MASK_WGSL: &str = r#"
struct Params { dims: vec4<u32>, storage: vec4<u32> } // tile width/height, origin x/y; canvas stride
@group(0) @binding(0) var coverage_texture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> outside_coverage: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
fn div255(value: u32) -> u32 { return (value + 255u) >> 8u; }
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let path_coverage = u32(clamp(textureLoad(coverage_texture, vec2<i32>(gid.xy), 0).a, 0.0, 1.0) * 255.0 + 0.5);
    let coverage_byte = path_coverage;
    if coverage_byte == 0u { return; }
    let index = (params.dims.w + gid.y) * params.storage.x + (params.dims.z + gid.x);
    outside_coverage[index] = div255(outside_coverage[index] * (255u - coverage_byte));
}
"#;
const SVG_APPLY_CLIP_MASK_WGSL: &str = r#"
struct Params { dims: vec4<u32> } // width/height/stride/padding
@group(0) @binding(0) var<storage, read> outside_coverage: array<u32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
fn div255(value: u32) -> u32 { return (value + 255u) >> 8u; }
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = params.dims.x * params.dims.y;
    if (gid.x + gid.y * 4194240u) >= count { return; }
    let x = (gid.x + gid.y * 4194240u) % params.dims.x;
    let y = (gid.x + gid.y * 4194240u) / params.dims.x;
    let mask = 255u - outside_coverage[y * params.dims.z + x];
    if mask == 255u { return; }
    let pixel = pixels[y * params.dims.z + x];
    let red = div255((pixel & 255u) * mask);
    let green = div255(((pixel >> 8u) & 255u) * mask);
    let blue = div255(((pixel >> 16u) & 255u) * mask);
    let alpha = div255(((pixel >> 24u) & 255u) * mask);
    pixels[y * params.dims.z + x] = red | (green << 8u) | (blue << 16u) | (alpha << 24u);
}
"#;
const SVG_APPLY_RENDERED_MASK_WGSL: &str = r#"
struct Params { dims: vec4<u32> } // width/height/stride/type
@group(0) @binding(0) var<storage, read> mask_pixels: array<u32>;
@group(0) @binding(1) var<storage, read_write> destination: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read> neutral_luma_mask_lut: array<u32>;
fn div255(value: u32) -> u32 { return (value + 255u) >> 8u; }
fn mask_alpha(pixel: u32) -> u32 {
    let alpha = (pixel >> 24u) & 255u;
    if params.dims.w == 1u { return alpha; }
    if alpha == 0u { return 0u; }
    let red = pixel & 255u;
    let green = (pixel >> 8u) & 255u;
    let blue = (pixel >> 16u) & 255u;
    if red == green && green == blue {
        return neutral_luma_mask_lut[red * 256u + alpha];
    }
    let a = f32(alpha) / 255.0;
    let r = f32(red) / 255.0;
    let g = f32(green) / 255.0;
    let b = f32(blue) / 255.0;
    let straight_r = r / a;
    let straight_g = g / a;
    let straight_b = b / a;
    let luma = straight_r * 0.2126 + straight_g * 0.7152 + straight_b * 0.0722;
    return u32(ceil(clamp((luma * a) * 255.0, 0.0, 255.0)));
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = params.dims.x * params.dims.y;
    if (gid.x + gid.y * 4194240u) >= count { return; }
    let index = ((gid.x + gid.y * 4194240u) / params.dims.x) * params.dims.z + ((gid.x + gid.y * 4194240u) % params.dims.x);
    let mask = mask_alpha(mask_pixels[index]);
    if mask == 255u { return; }
    let pixel = destination[index];
    let red = div255((pixel & 255u) * mask);
    let green = div255(((pixel >> 8u) & 255u) * mask);
    let blue = div255(((pixel >> 16u) & 255u) * mask);
    let alpha = div255(((pixel >> 24u) & 255u) * mask);
    destination[index] = red | (green << 8u) | (blue << 16u) | (alpha << 24u);
}
"#;
const SVG_GROUP_COMPOSITE_WGSL: &str = r#"
struct Params {
    source: vec4<u32>, // width, height, opacity bits, stride
    destination: vec4<u32>, // origin x/y, stride, width
    destination_height: vec4<u32>, // height, blend mode, padding, padding
}
@group(0) @binding(0) var<storage, read> source_pixels: array<u32>;
@group(0) @binding(1) var<storage, read_write> destination_pixels: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
var<workgroup> normalized_source: array<vec4<f32>, 64>;
const INV_255: f32 = 0.00392156862745098;
fn round_nearest_even_u8(value: f32) -> u32 {
    let bounded = clamp(value, 0.0, 255.0);
    let base = floor(bounded);
    let fraction = bounded - base;
    var rounded = base;
    if fraction > 0.5 {
        rounded = base + 1.0;
    } else if fraction == 0.5 && (u32(base) & 1u) != 0u {
        rounded = base + 1.0;
    }
    return u32(rounded);
}
fn blend_burn_channel(s: f32, d: f32, sa: f32, da: f32) -> f32 {
    if d == da { return d + s * (1.0 - da); }
    if s == 0.0 { return d * (1.0 - sa); }
    return sa * (da - min(da, (da - d) * sa / s)) + s * (1.0 - da) + d * (1.0 - sa);
}
fn blend_dodge_channel(s: f32, d: f32, sa: f32, da: f32) -> f32 {
    if d == 0.0 { return s * (1.0 - da); }
    if s == sa { return s + d * (1.0 - sa); }
    return sa * min(da, (d * sa) / (sa - s)) + s * (1.0 - da) + d * (1.0 - sa);
}
fn blend_soft_light_channel(s: f32, d: f32, sa: f32, da: f32) -> f32 {
    let m = select(0.0, d / da, da > 0.0);
    let s2 = 2.0 * s;
    let dark_src = d * (sa + (s2 - sa) * (1.0 - m));
    let m4 = 4.0 * m;
    let dark_dst = (m4 * m4 + m4) * (m - 1.0) + 7.0 * m;
    let lite_dst = sqrt(m) - m;
    let lite_src = d * sa + da * (s2 - sa) * select(lite_dst, dark_dst, 4.0 * d <= da);
    return s * (1.0 - da) + d * (1.0 - sa) + select(lite_src, dark_src, s2 <= sa);
}
fn blend_lum(rgb: vec3<f32>) -> f32 {
    return rgb.r * 0.30 + rgb.g * 0.59 + rgb.b * 0.11;
}
fn blend_sat(rgb: vec3<f32>) -> f32 {
    return max(rgb.r, max(rgb.g, rgb.b)) - min(rgb.r, min(rgb.g, rgb.b));
}
fn blend_set_sat(rgb: vec3<f32>, target_sat: f32) -> vec3<f32> {
    let mn = min(rgb.r, min(rgb.g, rgb.b));
    let mx = max(rgb.r, max(rgb.g, rgb.b));
    let span = mx - mn;
    if span == 0.0 { return vec3<f32>(0.0); }
    return (rgb - vec3<f32>(mn)) * (target_sat / span);
}
fn blend_set_lum(rgb: vec3<f32>, target_lum: f32) -> vec3<f32> {
    return rgb + vec3<f32>(target_lum - blend_lum(rgb));
}
fn blend_clip_color(rgb: vec3<f32>, alpha: f32) -> vec3<f32> {
    let mn = min(rgb.r, min(rgb.g, rgb.b));
    let mx = max(rgb.r, max(rgb.g, rgb.b));
    let l = blend_lum(rgb);
    var clipped = rgb;
    if mx < 0.0 {
        clipped = vec3<f32>(l) + (rgb - vec3<f32>(l)) * (l / (l - mn));
    }
    if mx > alpha {
        clipped = vec3<f32>(l) + (clipped - vec3<f32>(l)) * ((alpha - l) / (mx - l));
    }
    return max(clipped, vec3<f32>(0.0));
}
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = (gid.x + gid.y * 4194240u);
    let count = params.source.x * params.source.y;
    let lane = (gid.x + gid.y * 4194240u) % 64u;
    let opacity = bitcast<f32>(params.source.z);
    var valid = index < count;
    var x = 0u;
    var y = 0u;
    var dx = 0;
    var dy = 0;
    var dst = 0u;
    var normalized = vec4<f32>(0.0);
    if valid {
        x = index % params.source.x;
        y = index / params.source.x;
        dx = i32(x) + bitcast<i32>(params.destination.x);
        dy = i32(y) + bitcast<i32>(params.destination.y);
        valid = dx >= 0 && dy >= 0 && dx < i32(params.destination.w) && dy < i32(params.destination_height.x);
        if valid {
            let src = source_pixels[y * params.source.w + x];
            normalized = vec4<f32>(
                f32(src & 255u),
                f32((src >> 8u) & 255u),
                f32((src >> 16u) & 255u),
                f32((src >> 24u) & 255u),
            ) * INV_255;
            dst = destination_pixels[u32(dy) * params.destination.z + u32(dx)];
        }
    }
    normalized_source[lane] = normalized;
    workgroupBarrier();
    if !valid { return; }
    let src = normalized_source[lane] * opacity;
    let dst_color = vec4<f32>(
        f32(dst & 255u),
        f32((dst >> 8u) & 255u),
        f32((dst >> 16u) & 255u),
        f32((dst >> 24u) & 255u),
    ) * INV_255;
    let sr = src.r;
    let sg = src.g;
    let sb = src.b;
    let sa = src.a;
    let da = dst_color.a;
    let inverse_source = 1.0 - sa;
    let inverse_destination = 1.0 - da;
    let mode = params.destination_height.y;
    var out = src + dst_color * inverse_source;
    if mode == 5u {
        out = src * inverse_destination + dst_color * inverse_source + src * dst_color;
    } else if mode == 6u {
        out = src + dst_color - src * dst_color;
    } else if mode == 8u || mode == 13u {
        let multiply_part = src * dst_color;
        let lower = vec4<f32>(sa * da) - vec4<f32>(2.0) * (vec4<f32>(sa) - src) * (vec4<f32>(da) - dst_color);
        let use_multiply = select(dst_color + dst_color <= vec4<f32>(da), src + src <= vec4<f32>(sa), mode == 13u);
        let blended = select(lower, vec4<f32>(2.0) * multiply_part, use_multiply);
        out = src * inverse_destination + dst_color * inverse_source + blended;
        out.a = sa + da * inverse_source;
    } else if mode == 9u || mode == 10u || mode == 11u {
        let source_alpha = vec4<f32>(sa);
        let destination_alpha = vec4<f32>(da);
        let first = src * destination_alpha;
        let second = dst_color * source_alpha;
        var blend_value = min(first, second);
        if mode == 9u { blend_value = max(first, second); }
        let scale = select(1.0, 2.0, mode == 11u);
        out = src + dst_color - vec4<f32>(scale) * blend_value;
        out.a = sa + da * inverse_source;
    } else if mode == 12u {
        out = src + dst_color - vec4<f32>(2.0) * src * dst_color;
        out.a = sa + da * inverse_source;
    } else if mode == 15u || mode == 16u {
        out = vec4<f32>(
            select(blend_dodge_channel(sr, dst_color.r, sa, da), blend_burn_channel(sr, dst_color.r, sa, da), mode == 16u),
            select(blend_dodge_channel(sg, dst_color.g, sa, da), blend_burn_channel(sg, dst_color.g, sa, da), mode == 16u),
            select(blend_dodge_channel(sb, dst_color.b, sa, da), blend_burn_channel(sb, dst_color.b, sa, da), mode == 16u),
            sa + da * inverse_source,
        );
    } else if mode == 17u {
        out = vec4<f32>(
            blend_soft_light_channel(sr, dst_color.r, sa, da),
            blend_soft_light_channel(sg, dst_color.g, sa, da),
            blend_soft_light_channel(sb, dst_color.b, sa, da),
            sa + da * inverse_source,
        );
    } else if mode >= 18u && mode <= 21u {
        var blended = dst_color.rgb * sa;
        if mode == 18u {
            blended = blend_set_sat(src.rgb * sa, blend_sat(dst_color.rgb) * sa);
            blended = blend_set_lum(blended, blend_lum(dst_color.rgb) * sa);
        } else if mode == 19u {
            blended = blend_set_sat(dst_color.rgb * sa, blend_sat(src.rgb) * da);
            blended = blend_set_lum(blended, blend_lum(dst_color.rgb) * sa);
        } else if mode == 20u {
            blended = blend_set_lum(src.rgb * da, blend_lum(dst_color.rgb) * sa);
        } else {
            blended = blend_set_lum(dst_color.rgb * sa, blend_lum(src.rgb) * da);
        }
        blended = blend_clip_color(blended, sa * da);
        out = vec4<f32>(
            sr * inverse_destination + dst_color.r * inverse_source + blended.r,
            sg * inverse_destination + dst_color.g * inverse_source + blended.g,
            sb * inverse_destination + dst_color.b * inverse_source + blended.b,
            sa + da - sa * da,
        );
    }
    let r = round_nearest_even_u8(out.r * 255.0);
    let g = round_nearest_even_u8(out.g * 255.0);
    let b = round_nearest_even_u8(out.b * 255.0);
    let a = round_nearest_even_u8(out.a * 255.0);
    destination_pixels[u32(dy) * params.destination.z + u32(dx)] = r | (g << 8u) | (b << 16u) | (a << 24u);
}
"#;
const SVG_RASTER_WGSL: &str = r#"
struct Params {
    canvas_source: vec4<u32>, // canvas width/height, source width/height
    sample: vec4<u32>, // channels, bits per sample, row bytes, filter mode
    inverse0: vec4<f32>, // sx, kx, tx, ky
    inverse1: vec4<f32>, // sy, ty, padding, padding
    special: vec4<u32>, // indexed, transparency kind, key0, key1
    special2: vec4<u32>, // key2, palette bytes, palette alpha bytes, PDF raw layout
    tile: vec4<u32>, // origin x/y, width/height
    trace: vec4<u32>, // optional test pixel x/y, enabled, padding
    storage: vec4<u32>, // destination stride, op index, opaque source, radial mode/flags
}
@group(0) @binding(0) var coverage_texture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> source_bytes: array<u32>;
@group(0) @binding(2) var<storage, read> palette_bytes: array<u32>;
@group(0) @binding(3) var<storage, read_write> destination: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;
@group(0) @binding(5) var<storage, read_write> raster_trace: array<u32>;
var<workgroup> inverse_products: array<vec4<f32>, 64>;

const INV_255: f32 = 0.00392156862745098;
fn no_contract_mad4(a: vec4<f32>, b: vec4<f32>, c: vec4<f32>, local_index: u32) -> vec4<f32> {
    inverse_products[local_index] = a * b;
    workgroupBarrier();
    return inverse_products[local_index] + c;
}
fn source_byte(index: u32) -> u32 {
    let word = source_bytes[index >> 2u];
    return (word >> ((index & 3u) * 8u)) & 255u;
}
fn palette_byte(index: u32) -> u32 {
    let word = palette_bytes[index >> 2u];
    return (word >> ((index & 3u) * 8u)) & 255u;
}
fn raw_sample(x: u32, y: u32, channel: u32) -> u32 {
    let bits = params.sample.y;
    let channels = params.sample.x;
    let row_start = y * params.sample.z;
    let sample_index = x * channels + channel;
    if bits < 8u {
        let bit_index = sample_index * bits;
        let packed = source_byte(row_start + (bit_index >> 3u));
        let shift = 8u - bits - (bit_index & 7u);
        let value = (packed >> shift) & ((1u << bits) - 1u);
        return value;
    }
    let bytes_per_sample = bits >> 3u;
    let offset = row_start + sample_index * bytes_per_sample;
    if bits == 16u {
        return (source_byte(offset) << 8u) | source_byte(offset + 1u);
    }
    return source_byte(offset);
}
fn decoded_sample(x: u32, y: u32, channel: u32) -> u32 {
    let value = raw_sample(x, y, channel);
    let bits = params.sample.y;
    if bits == 16u { return value >> 8u; }
    if bits == 1u { return value * 255u; }
    if bits == 2u { return value * 85u; }
    if bits == 4u { return value * 17u; }
    return value;
}
fn rgba8_at(x: u32, y: u32) -> vec4<u32> {
    var r = 0u;
    var g = 0u;
    var b = 0u;
    var a = 255u;
    if params.special.x == 1u {
        let index = raw_sample(x, y, 0u);
        let palette_len = params.special2.y / 3u;
        if index >= palette_len { return vec4<u32>(0u); }
        r = palette_byte(index * 3u);
        g = palette_byte(index * 3u + 1u);
        b = palette_byte(index * 3u + 2u);
        if index < params.special2.z { a = palette_byte(params.special2.y + index); }
    } else {
        let channels = params.sample.x;
        if channels == 1u || channels == 2u {
            r = decoded_sample(x, y, 0u);
            g = r;
            b = r;
            if channels == 2u { a = decoded_sample(x, y, 1u); }
        } else {
            r = decoded_sample(x, y, 0u);
            g = decoded_sample(x, y, 1u);
            b = decoded_sample(x, y, 2u);
            if channels == 4u { a = decoded_sample(x, y, 3u); }
        }
        let kind = params.special.y;
        if kind == 1u && raw_sample(x, y, 0u) == params.special.z { a = 0u; }
        if kind == 2u && raw_sample(x, y, 0u) == params.special.z
            && raw_sample(x, y, 1u) == params.special.w
            && raw_sample(x, y, 2u) == params.special2.x { a = 0u; }
    }
    let raw_format = params.special2.w & 255u;
    let raw_alpha_mode = (params.special2.w >> 8u) & 255u;
    if raw_format == 2u || (raw_format == 4u && raw_alpha_mode == 0u) {
        a = 255u; // RGBx filler and opaque RGBA alpha are ignored.
    }
    if params.storage.y == 2u {
        g = r;
        b = r;
    }
    return vec4<u32>(r, g, b, a);
}
fn premul_channel(channel: u32, alpha: u32) -> u32 {
    let product = channel * alpha + 128u;
    return (product + (product >> 8u)) >> 8u;
}
fn sample_pixel(x: i32, y: i32) -> vec4<f32> {
    let sx = u32(clamp(x, 0, i32(params.canvas_source.z) - 1));
    let sy = u32(clamp(y, 0, i32(params.canvas_source.w) - 1));
    let rgba = rgba8_at(sx, sy);
    let raw_layout = params.special2.w;
    let raw_alpha_mode = (raw_layout >> 8u) & 255u;
    let premultiply = raw_layout == 0u || raw_alpha_mode == 1u;
    return vec4<f32>(
        f32(select(rgba.x, premul_channel(rgba.x, rgba.w), premultiply)),
        f32(select(rgba.y, premul_channel(rgba.y, rgba.w), premultiply)),
        f32(select(rgba.z, premul_channel(rgba.z, rgba.w), premultiply)),
        f32(rgba.w)
    ) * INV_255;
}
fn gather_index(value: f32, limit: u32) -> i32 {
    let next_down_limit = bitcast<f32>(bitcast<u32>(f32(limit)) - 1u);
    return i32(clamp(value, 0.0, next_down_limit));
}
fn sample_image(x: f32, y: f32, canvas: vec2<u32>, wx_in: vec4<f32>, wy_in: vec4<f32>) -> vec4<f32> {
    let mode = params.sample.w;
    if mode == 0u { return sample_pixel(i32(x), i32(y)); }
    let fx = fract(x + 0.5);
    let fy = fract(y + 0.5);
    let tracing = params.trace.z != 0u && all(canvas == params.trace.xy);
    if tracing {
        raster_trace[0] = bitcast<u32>(x);
        raster_trace[1] = bitcast<u32>(y);
        raster_trace[2] = bitcast<u32>(fx);
        raster_trace[3] = bitcast<u32>(fy);
        raster_trace[4] = mode;
        raster_trace[5] = canvas.x;
        raster_trace[6] = canvas.y;
    }
    var color = vec4<f32>(0.0);
    if mode == 1u {
        let wx = vec2<f32>(1.0 - fx, fx);
        let wy = vec2<f32>(1.0 - fy, fy);
        var tap_y = y - 0.5;
        for (var j = 0u; j < 2u; j++) {
            var tap_x = x - 0.5;
            for (var i = 0u; i < 2u; i++) {
                let weight = wx[i] * wy[j];
                let sample_x = gather_index(tap_x, params.canvas_source.z);
                let sample_y = gather_index(tap_y, params.canvas_source.w);
                let sample = sample_pixel(sample_x, sample_y);
                if tracing {
                    let tap = j * 2u + i;
                    let base = 7u + tap * 7u;
                    raster_trace[base] = u32(sample_x);
                    raster_trace[base + 1u] = u32(sample_y);
                    raster_trace[base + 2u] = bitcast<u32>(weight);
                    raster_trace[base + 3u] = bitcast<u32>(sample.r);
                    raster_trace[base + 4u] = bitcast<u32>(sample.g);
                    raster_trace[base + 5u] = bitcast<u32>(sample.b);
                    raster_trace[base + 6u] = bitcast<u32>(sample.a);
                }
                color += sample * weight;
                tap_x += 1.0;
            }
            tap_y += 1.0;
        }
    } else {
        let wx = wx_in;
        let wy = wy_in;
        var tap_y = y - 1.5;
        for (var j = 0u; j < 4u; j++) {
            var tap_x = x - 1.5;
            for (var i = 0u; i < 4u; i++) {
                let weight = wx[i] * wy[j];
                let sample_x = gather_index(tap_x, params.canvas_source.z);
                let sample_y = gather_index(tap_y, params.canvas_source.w);
                let sample = sample_pixel(sample_x, sample_y);
                if tracing {
                    let tap = j * 4u + i;
                    let base = 7u + tap * 7u;
                    raster_trace[base] = u32(sample_x);
                    raster_trace[base + 1u] = u32(sample_y);
                    raster_trace[base + 2u] = bitcast<u32>(weight);
                    raster_trace[base + 3u] = bitcast<u32>(sample.r);
                    raster_trace[base + 4u] = bitcast<u32>(sample.g);
                    raster_trace[base + 5u] = bitcast<u32>(sample.b);
                    raster_trace[base + 6u] = bitcast<u32>(sample.a);
                }
                color += sample * weight;
                tap_x += 1.0;
            }
            tap_y += 1.0;
        }
        color = clamp(color, vec4<f32>(0.0), vec4<f32>(1.0));
    }
    if tracing {
        raster_trace[119] = bitcast<u32>(color.r);
        raster_trace[120] = bitcast<u32>(color.g);
        raster_trace[121] = bitcast<u32>(color.b);
        raster_trace[122] = bitcast<u32>(color.a);
    }
    return color;
}
fn round_even_u8(value: f32) -> u32 {
    let bounded = clamp(value, 0.0, 255.0);
    let base = floor(bounded);
    let fraction = bounded - base;
    var rounded = base;
    if fraction > 0.5 || (fraction == 0.5 && (u32(base) & 1u) != 0u) { rounded = base + 1.0; }
    return u32(rounded);
}
@compute @workgroup_size(8, 8, 1)
fn main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_index) local_index: u32,
) {
    let in_bounds = gid.x < params.tile.z && gid.y < params.tile.w;
    let local = vec2<i32>(gid.xy);
    let canvas = vec2<u32>(params.tile.xy + gid.xy);
    let px = f32(canvas.x) + 0.5;
    let py = f32(canvas.y) + 0.5;
    // TinySkia evaluates the inverse affine transform as separate f32
    // multiply/add operations. Materialize products across a workgroup
    // barrier so Metal cannot contract those operations into FMAs.
    inverse_products[local_index] = vec4<f32>(
        params.inverse0.x * px,
        params.inverse0.y * py,
        params.inverse0.w * px,
        params.inverse1.x * py,
    );
    workgroupBarrier();
    let products = inverse_products[local_index];
    let u = products.x + (products.y + params.inverse0.z);
    let v = products.z + (products.w + params.inverse1.y);
    var wx = vec4<f32>(0.0);
    var wy = vec4<f32>(0.0);
    if params.sample.w == 2u {
        let fx = fract(u + 0.5);
        let fy = fract(v + 0.5);
        let t = vec4<f32>(1.0 - fx, fx, 1.0 - fy, fy);
        let inner0 = no_contract_mad4(vec4<f32>(-21.0 / 18.0), t, vec4<f32>(27.0 / 18.0), local_index);
        let inner1 = no_contract_mad4(t, inner0, vec4<f32>(9.0 / 18.0), local_index);
        let near = no_contract_mad4(t, inner1, vec4<f32>(1.0 / 18.0), local_index);
        let linear = no_contract_mad4(vec4<f32>(7.0 / 18.0), t, vec4<f32>(-6.0 / 18.0), local_index);
        let far = (t * t) * linear;
        wx = vec4<f32>(far.x, near.x, near.y, far.y);
        wy = vec4<f32>(far.z, near.z, near.w, far.w);
    }
    if !in_bounds { return; }
    // Row-event coverage writes alpha-only RGBA32F values.
    let coverage = textureLoad(coverage_texture, local, 0).a;
    if coverage <= 0.0 { return; }
    let pdf_opacity = select(1.0, bitcast<f32>(params.storage.z), params.storage.y != 0u);
    let src = sample_image(u, v, canvas, wx, wy) * coverage * pdf_opacity;
    if params.trace.z != 0u && all(canvas == params.trace.xy) {
        raster_trace[123] = bitcast<u32>(coverage);
        raster_trace[124] = bitcast<u32>(src.r);
        raster_trace[125] = bitcast<u32>(src.g);
        raster_trace[126] = bitcast<u32>(src.b);
        raster_trace[127] = bitcast<u32>(src.a);
    }
    let index = canvas.y * params.storage.x + canvas.x;
    let dst_word = destination[index];
    let dst = vec4<f32>(
        f32(dst_word & 255u),
        f32((dst_word >> 8u) & 255u),
        f32((dst_word >> 16u) & 255u),
        f32((dst_word >> 24u) & 255u)
    ) * INV_255;
    let inverse_alpha = 1.0 - src.a;
    let out = src + dst * inverse_alpha;
    if params.trace.z != 0u && all(canvas == params.trace.xy) {
        raster_trace[132] = bitcast<u32>(out.r * 255.0);
        raster_trace[133] = bitcast<u32>(out.g * 255.0);
        raster_trace[134] = bitcast<u32>(out.b * 255.0);
        raster_trace[135] = bitcast<u32>(out.a * 255.0);
    }
    let r = round_even_u8(out.r * 255.0);
    let g = round_even_u8(out.g * 255.0);
    let b = round_even_u8(out.b * 255.0);
    let a = round_even_u8(out.a * 255.0);
    destination[index] = r | (g << 8u) | (b << 16u) | (a << 24u);
    if params.trace.z != 0u && all(canvas == params.trace.xy) {
        raster_trace[128] = r;
        raster_trace[129] = g;
        raster_trace[130] = b;
        raster_trace[131] = a;
    }
}
"#;
const SVG_COMPOSITE_WGSL: &str = r#"
struct Params {
    canvas: vec4<u32>, // width, height, region x, region y
    region: vec4<u32>, // region width, region height, padding, padding
    paint: vec4<f32>, // straight sRGB rgb, opacity
    gradient: vec4<f32>, // linear gradient x1, y1, x2, y2
    inverse0: vec4<f32>, // inverse transform sx, kx, tx, ky
    inverse1: vec4<f32>, // inverse transform sy, ty, padding, padding
    kind: vec4<u32>, // paint kind, spread method, stop count, padding
    storage: vec4<u32>, // destination byte-canvas stride
}
@group(0) @binding(0) var coverage_texture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read> gradient_stops: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> gradient_trace: array<u32>;
@group(0) @binding(5) var<storage, read> pattern_pixels: array<u32>;

const INV_255: f32 = 0.00392156862745098;
fn div255(value: u32) -> u32 {
    return (value + 255u) >> 8u;
}
fn premultiply_paint_channel(channel: u32, alpha: u32) -> u32 {
    // Resvg first converts paint opacity to an 8-bit alpha. TinySkia then
    // premultiplies its normalized byte color by that normalized alpha.
    return u32(f32(channel) * f32(alpha) * INV_255 + 0.5);
}
fn round_even_u8(value: f32) -> u32 {
    let bounded = clamp(value, 0.0, 255.0);
    let base = floor(bounded);
    let fraction = bounded - base;
    var rounded = base;
    if fraction > 0.5 || (fraction == 0.5 && (u32(base) & 1u) != 0u) { rounded = base + 1.0; }
    return u32(rounded);
}
fn spread_t(value: f32) -> f32 {
    if params.kind.y == 1u { return fract(value); }
    if params.kind.y == 2u {
        let repeated = value - floor(value / 2.0) * 2.0;
        return select(2.0 - repeated, repeated, repeated <= 1.0);
    }
    return clamp(value, 0.0, 1.0);
}
fn gradient_paint(x: f32, y: f32) -> vec4<f32> {
    let gx = params.inverse0.x * x + (params.inverse0.y * y + params.inverse0.z);
    let gy = params.inverse0.w * x + (params.inverse1.x * y + params.inverse1.y);
    var raw_t = 0.0;
    var radial_degenerate = false;
    if params.kind.x == 1u {
        let start = params.gradient.xy;
        let direction = params.gradient.zw - start;
        let length_squared = dot(direction, direction);
        if length_squared <= 1.0e-12 {
            let last = (params.kind.z - 1u) * 2u;
            return vec4<f32>(gradient_stops[last].yzw, gradient_stops[last + 1u].x);
        }
        // The uploaded transform is TinySkia's inverse gradient transform
        // post-concatenated with its points-to-unit matrix.
        raw_t = gx;
    } else {
        let radial_mode = params.storage.w & 255u;
        let radial_flags = params.storage.w >> 8u;
        if radial_mode == 0u && params.gradient.z <= 1.0e-12 {
            let last = (params.kind.z - 1u) * 2u;
            return vec4<f32>(gradient_stops[last].yzw, gradient_stops[last + 1u].x);
        }
        if radial_mode == 0u {
            raw_t = length(vec2<f32>(gx, gy));
        } else if radial_mode == 1u {
            raw_t = length(vec2<f32>(gx, gy)) * params.gradient.z + params.gradient.w;
        } else if radial_mode == 2u {
            raw_t = gx + gy * gy / gx;
        } else if radial_mode == 3u {
            raw_t = sqrt(gx * gx + gy * gy) - gx * params.gradient.z;
        } else if radial_mode == 4u {
            raw_t = -sqrt(gx * gx - gy * gy) - gx * params.gradient.z;
        } else {
            raw_t = sqrt(gx * gx - gy * gy) - gx * params.gradient.z;
        }
        if (radial_flags & 2u) != 0u { raw_t = -raw_t; }
        if (radial_flags & 4u) != 0u { raw_t = raw_t + params.gradient.w; }
        if (radial_flags & 8u) != 0u { raw_t = 1.0 - raw_t; }
        if (radial_flags & 1u) != 0u && (raw_t <= 0.0 || raw_t != raw_t) {
            radial_degenerate = true;
            raw_t = 0.0;
        }
    }
    let t = spread_t(raw_t);
    var lower = 0u;
    var upper = params.kind.z - 1u;
    for (var i = 0u; i < params.kind.z; i += 1u) {
        if gradient_stops[i * 2u].x <= t { lower = i; }
        if gradient_stops[i * 2u].x > t { upper = i; break; }
    }
    if lower == upper {
        let stop = gradient_stops[lower * 2u];
        var sampled = vec4<f32>(stop.yzw, gradient_stops[lower * 2u + 1u].x);
        if radial_degenerate { sampled = vec4<f32>(0.0); }
        if params.kind.w != 0u && x == f32(params.region.z) + 0.5 && y == f32(params.region.w) + 0.5 {
            gradient_trace[0] = bitcast<u32>(raw_t);
            gradient_trace[1] = bitcast<u32>(t);
            gradient_trace[2] = lower;
            gradient_trace[3] = upper;
            gradient_trace[4] = bitcast<u32>(sampled.r);
            gradient_trace[5] = bitcast<u32>(sampled.g);
            gradient_trace[6] = bitcast<u32>(sampled.b);
            gradient_trace[7] = bitcast<u32>(sampled.a);
        }
        return sampled;
    }
    let left = gradient_stops[lower * 2u];
    let right = gradient_stops[upper * 2u];
    let left_alpha = gradient_stops[lower * 2u + 1u].x;
    let right_alpha = gradient_stops[upper * 2u + 1u].x;
    let interval = right.x - left.x;
    let color_factor = (right.yzw - left.yzw) / interval;
    let alpha_factor = (right_alpha - left_alpha) / interval;
    let color_bias = left.yzw - color_factor * left.x;
    let alpha_bias = left_alpha - alpha_factor * left.x;
    // TinySkia evaluates stored gradient factors as factor * t + bias.
    // Keep that operation order; computing a normalized mix can round a
    // channel to the adjacent byte at fractional-opacity edges.
    var sampled = vec4<f32>(color_factor * t + color_bias, alpha_factor * t + alpha_bias);
    if radial_degenerate { sampled = vec4<f32>(0.0); }
    if params.kind.w != 0u && x == f32(params.region.z) + 0.5 && y == f32(params.region.w) + 0.5 {
        gradient_trace[0] = bitcast<u32>(raw_t);
        gradient_trace[1] = bitcast<u32>(t);
        gradient_trace[2] = lower;
        gradient_trace[3] = upper;
        gradient_trace[4] = bitcast<u32>(sampled.r);
        gradient_trace[5] = bitcast<u32>(sampled.g);
        gradient_trace[6] = bitcast<u32>(sampled.b);
        gradient_trace[7] = bitcast<u32>(sampled.a);
    }
    return sampled;
}
fn pattern_near(t: f32) -> f32 {
    return fma(t, fma(t, fma(-21.0 / 18.0, t, 27.0 / 18.0), 9.0 / 18.0), 1.0 / 18.0);
}
fn pattern_far(t: f32) -> f32 {
    return (t * t) * fma(7.0 / 18.0, t, -6.0 / 18.0);
}
fn pattern_pixel(x: f32, y: f32) -> vec4<f32> {
    let width = params.kind.z;
    let height = params.storage.y;
    let wrapped_x = x - floor(x / f32(width)) * f32(width);
    let wrapped_y = y - floor(y / f32(height)) * f32(height);
    if params.storage.w != 0u {
        let sx = u32(wrapped_x);
        let sy = u32(wrapped_y);
        let packed = pattern_pixels[sy * width + sx];
        return vec4<f32>(
            f32(packed & 255u),
            f32((packed >> 8u) & 255u),
            f32((packed >> 16u) & 255u),
            f32((packed >> 24u) & 255u),
        ) * INV_255;
    }
    let x0 = wrapped_x - 1.5;
    let y0 = wrapped_y - 1.5;
    let fx = fract(wrapped_x + 0.5);
    let fy = fract(wrapped_y + 0.5);
    let wx = vec4<f32>(pattern_far(1.0 - fx), pattern_near(1.0 - fx), pattern_near(fx), pattern_far(fx));
    let wy = vec4<f32>(pattern_far(1.0 - fy), pattern_near(1.0 - fy), pattern_near(fy), pattern_far(fy));
    var sampled = vec4<f32>(0.0);
    for (var j = 0; j < 4; j += 1) {
        let tap_y = y0 + f32(j);
        let wrapped_tap_y = tap_y - floor(tap_y / f32(height)) * f32(height);
        let sy = u32(wrapped_tap_y);
        for (var i = 0; i < 4; i += 1) {
            let tap_x = x0 + f32(i);
            let wrapped_tap_x = tap_x - floor(tap_x / f32(width)) * f32(width);
            let sx = u32(wrapped_tap_x);
            let packed = pattern_pixels[sy * width + sx];
            let pixel = vec4<f32>(
                f32(packed & 255u),
                f32((packed >> 8u) & 255u),
                f32((packed >> 16u) & 255u),
                f32((packed >> 24u) & 255u),
            ) * INV_255;
            sampled = fma(vec4<f32>(wx[i] * wy[j]), pixel, sampled);
        }
    }
    return clamp(sampled, vec4<f32>(0.0), vec4<f32>(1.0));
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.region.x || gid.y >= params.region.y { return; }
    let x = params.canvas.z + gid.x;
    let y = params.canvas.w + gid.y;
    if x >= params.canvas.x || y >= params.canvas.y { return; }
    let index = y * params.storage.x + x;
    let coverage_byte = u32(clamp(textureLoad(coverage_texture, vec2<i32>(gid.xy), 0).a, 0.0, 1.0) * 255.0 + 0.5);
    if coverage_byte == 0u { return; }
    var paint_color = params.paint.rgb;
    var opacity = clamp(params.paint.a, 0.0, 1.0);
    if params.kind.x == 3u {
        let tx = params.inverse0.x * (f32(x) + 0.5) + params.inverse0.y * (f32(y) + 0.5) + params.inverse0.z;
        let ty = params.inverse0.w * (f32(x) + 0.5) + params.inverse1.x * (f32(y) + 0.5) + params.inverse1.y;
        let sampled = pattern_pixel(tx, ty);
        opacity = sampled.a * opacity;
        paint_color = select(vec3<f32>(0.0), sampled.rgb / max(sampled.a, 1.0e-20), sampled.a > 0.0);
    } else if params.kind.x != 0u {
        let sampled = gradient_paint(f32(x) + 0.5, f32(y) + 0.5);
        paint_color = sampled.rgb;
        // resvg folds fill/stroke opacity into each gradient stop and
        // quantizes that alpha to u8 before TinySkia interpolates the stops.
        // Host-side stop packing mirrors that conversion.
        opacity = sampled.a;
    }
    // TinySkia routes two-point conical gradients and concentric gradients
    // with a nonzero inner radius through its high-precision pipeline: their
    // coordinate stages have no lowp implementation. Preserve that path's
    // float premultiply, coverage, source-over, and nearest-even store instead
    // of quantizing the sampled paint to bytes before compositing.
    let requires_highp_gradient = params.kind.x == 3u || (params.kind.x == 2u && (params.storage.w & 255u) != 0u);
    if params.kind.x != 0u && requires_highp_gradient {
        let coverage = clamp(textureLoad(coverage_texture, vec2<i32>(gid.xy), 0).a, 0.0, 1.0);
        let source_alpha = opacity * coverage;
        let destination = pixels[index];
        let destination_color = vec4<f32>(
            f32(destination & 255u),
            f32((destination >> 8u) & 255u),
            f32((destination >> 16u) & 255u),
            f32((destination >> 24u) & 255u),
        ) * INV_255;
        let source = vec4<f32>(paint_color * opacity, opacity) * coverage;
        let output = source + destination_color * (1.0 - source_alpha);
        let result = round_even_u8(output.r * 255.0)
            | (round_even_u8(output.g * 255.0) << 8u)
            | (round_even_u8(output.b * 255.0) << 16u)
            | (round_even_u8(output.a * 255.0) << 24u);
        pixels[index] = result;
        if params.kind.w != 0u && x == params.region.z && y == params.region.w {
            gradient_trace[8] = bitcast<u32>(coverage);
            gradient_trace[9] = bitcast<u32>(opacity);
            gradient_trace[10] = bitcast<u32>(paint_color.r);
            gradient_trace[11] = bitcast<u32>(paint_color.g);
            gradient_trace[12] = bitcast<u32>(paint_color.b);
            gradient_trace[13] = bitcast<u32>(source_alpha);
            gradient_trace[14] = result;
            gradient_trace[15] = 1u;
            gradient_trace[16] = destination;
            gradient_trace[17] = result;
        }
        return;
    }
    let paint_alpha = u32(clamp(opacity, 0.0, 1.0) * 255.0 + 0.5);
    let source_alpha = div255(paint_alpha * coverage_byte);
    if source_alpha == 0u { return; }
    let red_paint = u32(clamp(paint_color.r, 0.0, 1.0) * 255.0 + 0.5);
    let green_paint = u32(clamp(paint_color.g, 0.0, 1.0) * 255.0 + 0.5);
    let blue_paint = u32(clamp(paint_color.b, 0.0, 1.0) * 255.0 + 0.5);
    // TinySkia's gradient lowp pipeline quantizes the interpolated color and
    // alpha to u8 first, then applies its integer div255 premultiply stage.
    // Solid colors use the separate float-opacity premultiply path above.
    var premultiplied_red = premultiply_paint_channel(red_paint, paint_alpha);
    var premultiplied_green = premultiply_paint_channel(green_paint, paint_alpha);
    var premultiplied_blue = premultiply_paint_channel(blue_paint, paint_alpha);
    if params.kind.x != 0u {
        premultiplied_red = div255(red_paint * paint_alpha);
        premultiplied_green = div255(green_paint * paint_alpha);
        premultiplied_blue = div255(blue_paint * paint_alpha);
    }
    let source_red = div255(premultiplied_red * coverage_byte);
    let source_green = div255(premultiplied_green * coverage_byte);
    let source_blue = div255(premultiplied_blue * coverage_byte);
    if params.kind.w != 0u && x == params.region.z && y == params.region.w {
        gradient_trace[8] = coverage_byte;
        gradient_trace[9] = bitcast<u32>(opacity);
        gradient_trace[10] = red_paint;
        gradient_trace[11] = green_paint;
        gradient_trace[12] = blue_paint;
        gradient_trace[13] = paint_alpha;
        gradient_trace[14] = source_alpha;
        gradient_trace[15] = source_red | (source_green << 8u) | (source_blue << 16u);
    }
    let destination = pixels[index];
    var red: u32;
    var green: u32;
    var blue: u32;
    var alpha: u32;
    if params.storage.z != 0u {
        // TinySkia changes opaque SourceOver paints into Source. Its AA path
        // then lerps the unscaled source against destination in one lowp step.
        let inverse_coverage = 255u - coverage_byte;
        red = div255(red_paint * coverage_byte + ((destination >> 0u) & 255u) * inverse_coverage);
        green = div255(green_paint * coverage_byte + ((destination >> 8u) & 255u) * inverse_coverage);
        blue = div255(blue_paint * coverage_byte + ((destination >> 16u) & 255u) * inverse_coverage);
        alpha = div255(255u * coverage_byte + ((destination >> 24u) & 255u) * inverse_coverage);
    } else {
        let inverse = 255u - source_alpha;
        red = min(source_red + div255(((destination >> 0u) & 255u) * inverse), 255u);
        green = min(source_green + div255(((destination >> 8u) & 255u) * inverse), 255u);
        blue = min(source_blue + div255(((destination >> 16u) & 255u) * inverse), 255u);
        alpha = min(source_alpha + div255(((destination >> 24u) & 255u) * inverse), 255u);
    }
    let result = red | (green << 8u) | (blue << 16u) | (alpha << 24u);
    pixels[index] = result;
    if params.kind.w != 0u && x == params.region.z && y == params.region.w {
        if params.storage.y < 2u {
            let trace_base = 16u + params.storage.y * 8u;
            gradient_trace[trace_base] = destination;
            gradient_trace[trace_base + 1u] = result;
            gradient_trace[trace_base + 2u] = coverage_byte;
            gradient_trace[trace_base + 3u] = source_alpha;
            gradient_trace[trace_base + 4u] = source_red;
            gradient_trace[trace_base + 5u] = source_green;
            gradient_trace[trace_base + 6u] = source_blue;
            gradient_trace[trace_base + 7u] = params.storage.y;
        }
    }
}
"#;

// PDF source paints retain their original straight float components until
// the GPU performs TinySkia's paint-alpha and premultiply byte conversion.
// This stays in its own pipeline so ordinary SVG shader codegen is unchanged.
const PDF_SVG_SOLID_COMPOSITE_WGSL: &str = r#"
struct Params {
    canvas: vec4<u32>, // width, height, region x, region y
    region: vec4<u32>, // region width, region height, padding, padding
    paint: vec4<f32>, // original straight sRGB rgba
    storage: vec4<u32>, // destination stride, byte-grid rectangle flag, padding
}
@group(0) @binding(0) var coverage_texture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
fn mul255_nearest(value: u32) -> u32 { return (value + 127u) / 255u; }
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.region.x || gid.y >= params.region.y { return; }
    let x = params.canvas.z + gid.x;
    let y = params.canvas.w + gid.y;
    if x >= params.canvas.x || y >= params.canvas.y { return; }
    let coverage = u32(clamp(textureLoad(coverage_texture, vec2<i32>(gid.xy), 0).a, 0.0, 1.0) * 255.0 + 0.5);
    if coverage == 0u { return; }
    let alpha = u32(clamp(params.paint.a, 0.0, 1.0) * 255.0 + 0.5);
    let source_alpha = mul255_nearest(alpha * coverage);
    if source_alpha == 0u { return; }
    let red = u32(clamp(params.paint.r * params.paint.a * 255.0 + 0.5, 0.0, 255.0));
    let green = u32(clamp(params.paint.g * params.paint.a * 255.0 + 0.5, 0.0, 255.0));
    let blue = u32(clamp(params.paint.b * params.paint.a * 255.0 + 0.5, 0.0, 255.0));
    let opaque_byte_grid_rect = params.storage.y != 0u && alpha == 255u;
    let source_red = select(mul255_nearest(red * coverage), (red * coverage) / 255u, opaque_byte_grid_rect);
    let source_green = select(mul255_nearest(green * coverage), (green * coverage) / 255u, opaque_byte_grid_rect);
    let source_blue = select(mul255_nearest(blue * coverage), (blue * coverage) / 255u, opaque_byte_grid_rect);
    let index = y * params.storage.x + x;
    let destination = pixels[index];
    let inverse = 255u - source_alpha;
    var out_red: u32;
    var out_green: u32;
    var out_blue: u32;
    var out_alpha: u32;
    if opaque_byte_grid_rect {
        let paint_alpha = clamp(params.paint.a, 0.0, 1.0);
        let destination_attenuation = 255.0 - paint_alpha * f32(coverage);
        out_red = u32(floor(clamp(
            (f32(red * coverage) + f32(destination & 255u) * destination_attenuation) / 255.0,
            0.0,
            255.0,
        )));
        out_green = u32(floor(clamp(
            (f32(green * coverage) + f32((destination >> 8u) & 255u) * destination_attenuation) / 255.0,
            0.0,
            255.0,
        )));
        out_blue = u32(floor(clamp(
            (f32(blue * coverage) + f32((destination >> 16u) & 255u) * destination_attenuation) / 255.0,
            0.0,
            255.0,
        )));
        out_alpha = u32(floor(clamp(
            (255.0 * f32(coverage) + f32((destination >> 24u) & 255u) * destination_attenuation) / 255.0,
            0.0,
            255.0,
        )));
    } else {
        out_red = min(source_red + mul255_nearest((destination & 255u) * inverse), 255u);
        out_green = min(source_green + mul255_nearest(((destination >> 8u) & 255u) * inverse), 255u);
        out_blue = min(source_blue + mul255_nearest(((destination >> 16u) & 255u) * inverse), 255u);
        out_alpha = min(source_alpha + mul255_nearest(((destination >> 24u) & 255u) * inverse), 255u);
    }
    pixels[index] = out_red | (out_green << 8u) | (out_blue << 16u) | (out_alpha << 24u);
}
"#;
// PDF Type 2 axial shading keeps function evaluation and float color
// interpolation on the GPU, with the source paint converted to premultiplied
// bytes only at the PDF-specific compositing boundary.
const PDF_SVG_AXIAL_COMPOSITE_WGSL: &str = r#"
struct Params {
    canvas: vec4<u32>, // width, height, region x, region y
    region: vec4<u32>, // region width, region height, destination stride, padding
    p0_domain: vec4<f32>, // p0.xy, shading domain min/max
    p1_function: vec4<f32>, // p1.xy, function domain min/max
    c0_exponent: vec4<f32>, // C0.rgb, exponent
    c1_opacity: vec4<f32>, // C1.rgb, paint opacity
    inverse0: vec4<f32>, // sx, kx, tx, ky
    inverse1: vec4<f32>, // sy, ty, padding, padding
    flags: vec4<u32>, // extend start/end, has FunctionRange, padding
    range0: vec4<f32>, // minR, maxR, minG, maxG
    range1: vec4<f32>, // minB, maxB, padding, padding
}
@group(0) @binding(0) var coverage_texture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
fn mul255_nearest(value: u32) -> u32 { return (value + 127u) / 255u; }
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.region.x || gid.y >= params.region.y { return; }
    let x = params.canvas.z + gid.x;
    let y = params.canvas.w + gid.y;
    if x >= params.canvas.x || y >= params.canvas.y { return; }
    let coverage = u32(clamp(textureLoad(coverage_texture, vec2<i32>(gid.xy), 0).a, 0.0, 1.0) * 255.0 + 0.5);
    if coverage == 0u { return; }
    let px = f32(x) + 0.5;
    let py = f32(y) + 0.5;
    let sx = params.inverse0.x * px + (params.inverse0.y * py + params.inverse0.z);
    let sy = params.inverse0.w * px + (params.inverse1.x * py + params.inverse1.y);
    let dx = params.p1_function.x - params.p0_domain.x;
    let dy = params.p1_function.y - params.p0_domain.y;
    let length_squared = dx * dx + dy * dy;
    let raw_t = ((sx - params.p0_domain.x) * dx + (sy - params.p0_domain.y) * dy) / length_squared;
    let domain_min = params.p0_domain.z;
    let domain_max = params.p0_domain.w;
    if raw_t < 0.0 && params.flags.x == 0u { return; }
    if raw_t > 1.0 && params.flags.y == 0u { return; }
    let shading_t = domain_min + (domain_max - domain_min) * clamp(raw_t, 0.0, 1.0);
    let function_t = clamp(shading_t, params.p1_function.z, params.p1_function.w);
    let exponent = params.c0_exponent.w;
    var factor = 0.0;
    if function_t < 0.0 {
        if exponent != floor(exponent) { return; }
        factor = pow(-function_t, exponent);
        if exponent - floor(exponent * 0.5) * 2.0 == 1.0 { factor = -factor; }
    } else {
        factor = pow(function_t, exponent);
    }
    var color = params.c0_exponent.rgb + (params.c1_opacity.rgb - params.c0_exponent.rgb) * factor;
    if params.flags.z != 0u {
        color.r = clamp(color.r, params.range0.x, params.range0.y);
        color.g = clamp(color.g, params.range0.z, params.range0.w);
        color.b = clamp(color.b, params.range1.x, params.range1.y);
    }
    let opacity = clamp(params.c1_opacity.w, 0.0, 1.0);
    let alpha = u32(opacity * 255.0 + 0.5);
    let source_alpha = mul255_nearest(alpha * coverage);
    if source_alpha == 0u { return; }
    let red = u32(clamp(color.r * opacity * 255.0 + 0.5, 0.0, 255.0));
    let green = u32(clamp(color.g * opacity * 255.0 + 0.5, 0.0, 255.0));
    let blue = u32(clamp(color.b * opacity * 255.0 + 0.5, 0.0, 255.0));
    let source_red = mul255_nearest(red * coverage);
    let source_green = mul255_nearest(green * coverage);
    let source_blue = mul255_nearest(blue * coverage);
    let index = y * params.region.z + x;
    let destination = pixels[index];
    let inverse = 255u - source_alpha;
    let out_red = min(source_red + mul255_nearest((destination & 255u) * inverse), 255u);
    let out_green = min(source_green + mul255_nearest(((destination >> 8u) & 255u) * inverse), 255u);
    let out_blue = min(source_blue + mul255_nearest(((destination >> 16u) & 255u) * inverse), 255u);
    let out_alpha = min(source_alpha + mul255_nearest(((destination >> 24u) & 255u) * inverse), 255u);
    pixels[index] = out_red | (out_green << 8u) | (out_blue << 16u) | (out_alpha << 24u);
}
"#;

const SVG_HAIRLINE_COMPOSITE_WGSL: &str = r#"
struct Params {
    canvas: vec4<u32>, // width, height, region x, region y
    region: vec4<u32>, // region width, region height, padding, padding
    paint: vec4<f32>, // straight sRGB rgb, opacity
    gradient: vec4<f32>, // linear gradient x1, y1, x2, y2
    inverse0: vec4<f32>, // inverse transform sx, kx, tx, ky
    inverse1: vec4<f32>, // inverse transform sy, ty, padding, padding
    kind: vec4<u32>, // paint kind, spread method, stop count, padding
    storage: vec4<u32>, // destination byte-canvas stride
}
@group(0) @binding(0) var coverage_texture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read> gradient_stops: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> gradient_trace: array<u32>;
@group(0) @binding(5) var<storage, read> pattern_pixels: array<u32>;

const INV_255: f32 = 0.00392156862745098;
fn div255(value: u32) -> u32 {
    return (value + 255u) >> 8u;
}
fn premultiply_paint_channel(channel: u32, alpha: u32) -> u32 {
    // Resvg first converts paint opacity to an 8-bit alpha. TinySkia then
    // premultiplies its normalized byte color by that normalized alpha.
    return u32(f32(channel) * f32(alpha) * INV_255 + 0.5);
}
fn round_even_u8(value: f32) -> u32 {
    let bounded = clamp(value, 0.0, 255.0);
    let base = floor(bounded);
    let fraction = bounded - base;
    var rounded = base;
    if fraction > 0.5 || (fraction == 0.5 && (u32(base) & 1u) != 0u) { rounded = base + 1.0; }
    return u32(rounded);
}
fn spread_t(value: f32) -> f32 {
    if params.kind.y == 1u { return fract(value); }
    if params.kind.y == 2u {
        let repeated = value - floor(value / 2.0) * 2.0;
        return select(2.0 - repeated, repeated, repeated <= 1.0);
    }
    return clamp(value, 0.0, 1.0);
}
fn gradient_paint(x: f32, y: f32) -> vec4<f32> {
    let gx = params.inverse0.x * x + (params.inverse0.y * y + params.inverse0.z);
    let gy = params.inverse0.w * x + (params.inverse1.x * y + params.inverse1.y);
    var raw_t = 0.0;
    var radial_degenerate = false;
    if params.kind.x == 1u {
        let start = params.gradient.xy;
        let direction = params.gradient.zw - start;
        let length_squared = dot(direction, direction);
        if length_squared <= 1.0e-12 {
            let last = (params.kind.z - 1u) * 2u;
            return vec4<f32>(gradient_stops[last].yzw, gradient_stops[last + 1u].x);
        }
        // The uploaded transform is TinySkia's inverse gradient transform
        // post-concatenated with its points-to-unit matrix.
        raw_t = gx;
    } else {
        let radial_mode = params.storage.w & 255u;
        let radial_flags = params.storage.w >> 8u;
        if radial_mode == 0u && params.gradient.z <= 1.0e-12 {
            let last = (params.kind.z - 1u) * 2u;
            return vec4<f32>(gradient_stops[last].yzw, gradient_stops[last + 1u].x);
        }
        if radial_mode == 0u {
            raw_t = length(vec2<f32>(gx, gy));
        } else if radial_mode == 1u {
            raw_t = length(vec2<f32>(gx, gy)) * params.gradient.z + params.gradient.w;
        } else if radial_mode == 2u {
            raw_t = gx + gy * gy / gx;
        } else if radial_mode == 3u {
            raw_t = sqrt(gx * gx + gy * gy) - gx * params.gradient.z;
        } else if radial_mode == 4u {
            raw_t = -sqrt(gx * gx - gy * gy) - gx * params.gradient.z;
        } else {
            raw_t = sqrt(gx * gx - gy * gy) - gx * params.gradient.z;
        }
        if (radial_flags & 2u) != 0u { raw_t = -raw_t; }
        if (radial_flags & 4u) != 0u { raw_t = raw_t + params.gradient.w; }
        if (radial_flags & 8u) != 0u { raw_t = 1.0 - raw_t; }
        if (radial_flags & 1u) != 0u && (raw_t <= 0.0 || raw_t != raw_t) {
            radial_degenerate = true;
            raw_t = 0.0;
        }
    }
    let t = spread_t(raw_t);
    var lower = 0u;
    var upper = params.kind.z - 1u;
    for (var i = 0u; i < params.kind.z; i += 1u) {
        if gradient_stops[i * 2u].x <= t { lower = i; }
        if gradient_stops[i * 2u].x > t { upper = i; break; }
    }
    if lower == upper {
        let stop = gradient_stops[lower * 2u];
        var sampled = vec4<f32>(stop.yzw, gradient_stops[lower * 2u + 1u].x);
        if radial_degenerate { sampled = vec4<f32>(0.0); }
        if params.kind.w != 0u && x == f32(params.region.z) + 0.5 && y == f32(params.region.w) + 0.5 {
            gradient_trace[0] = bitcast<u32>(raw_t);
            gradient_trace[1] = bitcast<u32>(t);
            gradient_trace[2] = lower;
            gradient_trace[3] = upper;
            gradient_trace[4] = bitcast<u32>(sampled.r);
            gradient_trace[5] = bitcast<u32>(sampled.g);
            gradient_trace[6] = bitcast<u32>(sampled.b);
            gradient_trace[7] = bitcast<u32>(sampled.a);
        }
        return sampled;
    }
    let left = gradient_stops[lower * 2u];
    let right = gradient_stops[upper * 2u];
    let left_alpha = gradient_stops[lower * 2u + 1u].x;
    let right_alpha = gradient_stops[upper * 2u + 1u].x;
    let interval = right.x - left.x;
    let color_factor = (right.yzw - left.yzw) / interval;
    let alpha_factor = (right_alpha - left_alpha) / interval;
    let color_bias = left.yzw - color_factor * left.x;
    let alpha_bias = left_alpha - alpha_factor * left.x;
    // TinySkia evaluates stored gradient factors as factor * t + bias.
    // Keep that operation order; computing a normalized mix can round a
    // channel to the adjacent byte at fractional-opacity edges.
    var sampled = vec4<f32>(color_factor * t + color_bias, alpha_factor * t + alpha_bias);
    if radial_degenerate { sampled = vec4<f32>(0.0); }
    if params.kind.w != 0u && x == f32(params.region.z) + 0.5 && y == f32(params.region.w) + 0.5 {
        gradient_trace[0] = bitcast<u32>(raw_t);
        gradient_trace[1] = bitcast<u32>(t);
        gradient_trace[2] = lower;
        gradient_trace[3] = upper;
        gradient_trace[4] = bitcast<u32>(sampled.r);
        gradient_trace[5] = bitcast<u32>(sampled.g);
        gradient_trace[6] = bitcast<u32>(sampled.b);
        gradient_trace[7] = bitcast<u32>(sampled.a);
    }
    return sampled;
}
fn pattern_near(t: f32) -> f32 {
    return fma(t, fma(t, fma(-21.0 / 18.0, t, 27.0 / 18.0), 9.0 / 18.0), 1.0 / 18.0);
}
fn pattern_far(t: f32) -> f32 {
    return (t * t) * fma(7.0 / 18.0, t, -6.0 / 18.0);
}
fn pattern_pixel(x: f32, y: f32, trace: bool) -> vec4<f32> {
    let width = params.kind.z;
    let height = params.storage.y;
    let wrapped_x = x - floor(x / f32(width)) * f32(width);
    let wrapped_y = y - floor(y / f32(height)) * f32(height);
    if params.storage.w != 0u {
        let sx = u32(wrapped_x);
        let sy = u32(wrapped_y);
        let packed = pattern_pixels[sy * width + sx];
        if trace {
            gradient_trace[2] = bitcast<u32>(wrapped_x);
            gradient_trace[3] = bitcast<u32>(wrapped_y);
            gradient_trace[4] = sx;
            gradient_trace[5] = sy;
            gradient_trace[6] = packed;
        }
        return vec4<f32>(
            f32(packed & 255u),
            f32((packed >> 8u) & 255u),
            f32((packed >> 16u) & 255u),
            f32((packed >> 24u) & 255u),
        ) * INV_255;
    }
    let x0 = wrapped_x - 1.5;
    let y0 = wrapped_y - 1.5;
    if trace {
        gradient_trace[2] = bitcast<u32>(wrapped_x);
        gradient_trace[3] = bitcast<u32>(wrapped_y);
        gradient_trace[4] = 0xffffffffu;
        gradient_trace[5] = 0xffffffffu;
    }
    let fx = fract(wrapped_x + 0.5);
    let fy = fract(wrapped_y + 0.5);
    let wx = vec4<f32>(pattern_far(1.0 - fx), pattern_near(1.0 - fx), pattern_near(fx), pattern_far(fx));
    let wy = vec4<f32>(pattern_far(1.0 - fy), pattern_near(1.0 - fy), pattern_near(fy), pattern_far(fy));
    var sampled = vec4<f32>(0.0);
    for (var j = 0; j < 4; j += 1) {
        let tap_y = y0 + f32(j);
        let wrapped_tap_y = tap_y - floor(tap_y / f32(height)) * f32(height);
        let sy = u32(wrapped_tap_y);
        for (var i = 0; i < 4; i += 1) {
            let tap_x = x0 + f32(i);
            let wrapped_tap_x = tap_x - floor(tap_x / f32(width)) * f32(width);
            let sx = u32(wrapped_tap_x);
            let packed = pattern_pixels[sy * width + sx];
            if trace {
                gradient_trace[4u + u32(j * 4 + i)] = packed;
            }
            let pixel = vec4<f32>(
                f32(packed & 255u),
                f32((packed >> 8u) & 255u),
                f32((packed >> 16u) & 255u),
                f32((packed >> 24u) & 255u),
            ) * INV_255;
            sampled = fma(vec4<f32>(wx[i] * wy[j]), pixel, sampled);
        }
    }
    sampled = clamp(sampled, vec4<f32>(0.0), vec4<f32>(1.0));
    if trace {
        gradient_trace[2] = bitcast<u32>(x);
        gradient_trace[3] = bitcast<u32>(y);
        gradient_trace[20] = bitcast<u32>(sampled.r);
        gradient_trace[21] = bitcast<u32>(sampled.g);
        gradient_trace[22] = bitcast<u32>(sampled.b);
        gradient_trace[23] = bitcast<u32>(sampled.a);
    }
    return sampled;
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.region.x || gid.y >= params.region.y { return; }
    let x = params.canvas.z + gid.x;
    let y = params.canvas.w + gid.y;
    if x >= params.canvas.x || y >= params.canvas.y { return; }
    let index = y * params.storage.x + x;
    let coverage_sample = textureLoad(coverage_texture, vec2<i32>(gid.xy), 0);
    let ordered_hairline = coverage_sample.b > 0.5;
    let ordered_coverage_first = u32(clamp(coverage_sample.r, 0.0, 1.0) * 255.0 + 0.5);
    let ordered_coverage_second = u32(clamp(coverage_sample.g, 0.0, 1.0) * 255.0 + 0.5);
    let coverage_byte = select(
        u32(clamp(coverage_sample.a, 0.0, 1.0) * 255.0 + 0.5),
        ordered_coverage_first,
        ordered_hairline,
    );
    if coverage_byte == 0u && (!ordered_hairline || ordered_coverage_second == 0u) { return; }
    var paint_color = params.paint.rgb;
    var opacity = clamp(params.paint.a, 0.0, 1.0);
    if params.kind.x == 3u {
        let tx = params.inverse0.x * (f32(x) + 0.5) + params.inverse0.y * (f32(y) + 0.5) + params.inverse0.z;
        let ty = params.inverse0.w * (f32(x) + 0.5) + params.inverse1.x * (f32(y) + 0.5) + params.inverse1.y;
        let pattern_trace = params.kind.w != 0u
            && x == params.region.z
            && y == params.region.w;
        if pattern_trace {
            gradient_trace[0] = bitcast<u32>(tx);
            gradient_trace[1] = bitcast<u32>(ty);
        }
        let sampled = pattern_pixel(tx, ty, pattern_trace);
        opacity = sampled.a * opacity;
        paint_color = select(vec3<f32>(0.0), sampled.rgb / max(sampled.a, 1.0e-20), sampled.a > 0.0);
    } else if params.kind.x != 0u {
        let sampled = gradient_paint(f32(x) + 0.5, f32(y) + 0.5);
        paint_color = sampled.rgb;
        // resvg folds fill/stroke opacity into each gradient stop and
        // quantizes that alpha to u8 before TinySkia interpolates the stops.
        // Host-side stop packing mirrors that conversion.
        opacity = sampled.a;
    }
    // TinySkia routes two-point conical gradients and concentric gradients
    // with a nonzero inner radius through its high-precision pipeline: their
    // coordinate stages have no lowp implementation. Preserve that path's
    // float premultiply, coverage, source-over, and nearest-even store instead
    // of quantizing the sampled paint to bytes before compositing.
    let requires_highp_gradient = params.kind.x == 3u || (params.kind.x == 2u && (params.storage.w & 255u) != 0u);
    if params.kind.x != 0u && requires_highp_gradient {
        let coverage = clamp(textureLoad(coverage_texture, vec2<i32>(gid.xy), 0).a, 0.0, 1.0);
        let source_alpha = opacity * coverage;
        let destination = pixels[index];
        let destination_color = vec4<f32>(
            f32(destination & 255u),
            f32((destination >> 8u) & 255u),
            f32((destination >> 16u) & 255u),
            f32((destination >> 24u) & 255u),
        ) * INV_255;
        let source = vec4<f32>(paint_color * opacity, opacity) * coverage;
        var output = source + destination_color * (1.0 - source_alpha);
        if ordered_hairline {
            let second_coverage = f32(ordered_coverage_second) * INV_255;
            let second_source_alpha = opacity * second_coverage;
            let second_source = vec4<f32>(paint_color * opacity, opacity) * second_coverage;
            output = second_source + output * (1.0 - second_source_alpha);
        }
        let result = round_even_u8(output.r * 255.0)
            | (round_even_u8(output.g * 255.0) << 8u)
            | (round_even_u8(output.b * 255.0) << 16u)
            | (round_even_u8(output.a * 255.0) << 24u);
        pixels[index] = result;
        if params.kind.w != 0u && x == params.region.z && y == params.region.w {
            if params.kind.x == 3u {
                gradient_trace[24] = bitcast<u32>(coverage);
                gradient_trace[25] = bitcast<u32>(opacity);
                gradient_trace[26] = bitcast<u32>(paint_color.r);
                gradient_trace[27] = bitcast<u32>(paint_color.g);
                gradient_trace[28] = bitcast<u32>(paint_color.b);
                gradient_trace[29] = bitcast<u32>(source_alpha);
                gradient_trace[30] = result;
                gradient_trace[31] = destination;
            } else {
                gradient_trace[8] = bitcast<u32>(coverage);
                gradient_trace[9] = bitcast<u32>(opacity);
                gradient_trace[10] = bitcast<u32>(paint_color.r);
                gradient_trace[11] = bitcast<u32>(paint_color.g);
                gradient_trace[12] = bitcast<u32>(paint_color.b);
                gradient_trace[13] = bitcast<u32>(source_alpha);
                gradient_trace[14] = result;
                gradient_trace[15] = 1u;
                gradient_trace[16] = destination;
                gradient_trace[17] = result;
            }
        }
        return;
    }
    let paint_alpha = u32(clamp(opacity, 0.0, 1.0) * 255.0 + 0.5);
    let source_alpha = div255(paint_alpha * coverage_byte);
    if source_alpha == 0u && !ordered_hairline { return; }
    let red_paint = u32(clamp(paint_color.r, 0.0, 1.0) * 255.0 + 0.5);
    let green_paint = u32(clamp(paint_color.g, 0.0, 1.0) * 255.0 + 0.5);
    let blue_paint = u32(clamp(paint_color.b, 0.0, 1.0) * 255.0 + 0.5);
    // TinySkia's gradient lowp pipeline quantizes the interpolated color and
    // alpha to u8 first, then applies its integer div255 premultiply stage.
    // Solid colors use the separate float-opacity premultiply path above.
    var premultiplied_red = premultiply_paint_channel(red_paint, paint_alpha);
    var premultiplied_green = premultiply_paint_channel(green_paint, paint_alpha);
    var premultiplied_blue = premultiply_paint_channel(blue_paint, paint_alpha);
    if params.kind.x != 0u {
        premultiplied_red = div255(red_paint * paint_alpha);
        premultiplied_green = div255(green_paint * paint_alpha);
        premultiplied_blue = div255(blue_paint * paint_alpha);
    }
    let source_red = div255(premultiplied_red * coverage_byte);
    let source_green = div255(premultiplied_green * coverage_byte);
    let source_blue = div255(premultiplied_blue * coverage_byte);
    if params.kind.w != 0u && x == params.region.z && y == params.region.w {
        gradient_trace[8] = coverage_byte;
        gradient_trace[9] = bitcast<u32>(opacity);
        gradient_trace[10] = red_paint;
        gradient_trace[11] = green_paint;
        gradient_trace[12] = blue_paint;
        gradient_trace[13] = paint_alpha;
        gradient_trace[14] = source_alpha;
        gradient_trace[15] = source_red | (source_green << 8u) | (source_blue << 16u);
    }
    let destination = pixels[index];
    var red: u32;
    var green: u32;
    var blue: u32;
    var alpha: u32;
    if params.storage.z != 0u {
        // TinySkia changes opaque SourceOver paints into Source. Its AA path
        // then lerps the unscaled source against destination in one lowp step.
        let inverse_coverage = 255u - coverage_byte;
        red = div255(red_paint * coverage_byte + ((destination >> 0u) & 255u) * inverse_coverage);
        green = div255(green_paint * coverage_byte + ((destination >> 8u) & 255u) * inverse_coverage);
        blue = div255(blue_paint * coverage_byte + ((destination >> 16u) & 255u) * inverse_coverage);
        alpha = div255(255u * coverage_byte + ((destination >> 24u) & 255u) * inverse_coverage);
    } else {
        let inverse = 255u - source_alpha;
        red = min(source_red + div255(((destination >> 0u) & 255u) * inverse), 255u);
        green = min(source_green + div255(((destination >> 8u) & 255u) * inverse), 255u);
        blue = min(source_blue + div255(((destination >> 16u) & 255u) * inverse), 255u);
        alpha = min(source_alpha + div255(((destination >> 24u) & 255u) * inverse), 255u);
    }
    if ordered_hairline {
        let inverse_second = 255u - ordered_coverage_second;
        if params.storage.z != 0u {
            red = div255(red_paint * ordered_coverage_second + red * inverse_second);
            green = div255(green_paint * ordered_coverage_second + green * inverse_second);
            blue = div255(blue_paint * ordered_coverage_second + blue * inverse_second);
            alpha = div255(255u * ordered_coverage_second + alpha * inverse_second);
        } else {
            let second_alpha = div255(paint_alpha * ordered_coverage_second);
            let second_red = div255(premultiplied_red * ordered_coverage_second);
            let second_green = div255(premultiplied_green * ordered_coverage_second);
            let second_blue = div255(premultiplied_blue * ordered_coverage_second);
            let inverse_alpha = 255u - second_alpha;
            red = min(second_red + div255(red * inverse_alpha), 255u);
            green = min(second_green + div255(green * inverse_alpha), 255u);
            blue = min(second_blue + div255(blue * inverse_alpha), 255u);
            alpha = min(second_alpha + div255(alpha * inverse_alpha), 255u);
        }
    }
    let result = red | (green << 8u) | (blue << 16u) | (alpha << 24u);
    pixels[index] = result;
    if params.kind.w != 0u && x == params.region.z && y == params.region.w {
        if params.storage.y < 2u {
            let trace_base = 16u + params.storage.y * 8u;
            gradient_trace[trace_base] = destination;
            gradient_trace[trace_base + 1u] = result;
            gradient_trace[trace_base + 2u] = coverage_byte;
            gradient_trace[trace_base + 3u] = source_alpha;
            gradient_trace[trace_base + 4u] = source_red;
            gradient_trace[trace_base + 5u] = source_green;
            gradient_trace[trace_base + 6u] = source_blue;
            gradient_trace[trace_base + 7u] = params.storage.y;
        }
    }
}
"#;
const SVG_FINISH_WGSL: &str = r#"
struct Params { dims: vec4<u32> }
@group(0) @binding(0) var<storage, read> pixels: array<u32>;
@group(0) @binding(1) var output_texture: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 { return value / 12.92; }
    return pow((value + 0.055) / 1.055, 2.4);
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let packed = pixels[gid.y * params.dims.x + gid.x];
    let alpha_byte = (packed >> 24u) & 255u;
    if alpha_byte == 0u {
        textureStore(output_texture, vec2<i32>(gid.xy), vec4<f32>(0.0));
        return;
    }
    let alpha = f32(alpha_byte) / 255.0;
    let unpremultiply = 255u;
    let half_alpha = alpha_byte / 2u;
    let red_byte = min((((packed >> 0u) & 255u) * unpremultiply + half_alpha) / alpha_byte, 255u);
    let green_byte = min((((packed >> 8u) & 255u) * unpremultiply + half_alpha) / alpha_byte, 255u);
    let blue_byte = min((((packed >> 16u) & 255u) * unpremultiply + half_alpha) / alpha_byte, 255u);
    let red = srgb_to_linear(f32(red_byte) / 255.0) * alpha;
    let green = srgb_to_linear(f32(green_byte) / 255.0) * alpha;
    let blue = srgb_to_linear(f32(blue_byte) / 255.0) * alpha;
    textureStore(output_texture, vec2<i32>(gid.xy), vec4<f32>(red, green, blue, alpha));
}
"#;
static CLEAR_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static INIT_CLIP_MASK_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static UNION_CLIP_MASK_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static APPLY_CLIP_MASK_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static APPLY_RENDERED_MASK_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static GROUP_COMPOSITE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static COLOR_MATRIX_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static COMPONENT_TRANSFER_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static SVG_FILTER_COMPOSITE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static SVG_HAIRLINE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static SVG_GAUSSIAN_BOX_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static SVG_DROP_SHADOW_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static SVG_GAUSSIAN_IIR_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static SVG_MORPHOLOGY_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static SVG_CONVOLVE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static SVG_DISPLACEMENT_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static SVG_TURBULENCE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static SVG_LIGHTING_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
// GpuContext is process-wide, so this retained lookup is device-bound for the
// lifetime of the shared device. Its quota reservation lives with the buffer.
struct CachedAlphaByteLut {
    buffer: Arc<wgpu::Buffer>,
    reservation: Mutex<crate::gpu_context::TransientReservation>,
}
static ALPHA_BYTE_LUT: OnceLock<Mutex<Option<Arc<CachedAlphaByteLut>>>> = OnceLock::new();
struct CachedNeutralLumaMaskLut {
    buffer: Arc<wgpu::Buffer>,
    reservation: Mutex<crate::gpu_context::TransientReservation>,
}
static NEUTRAL_LUMA_MASK_LUT: OnceLock<Mutex<Option<Arc<CachedNeutralLumaMaskLut>>>> =
    OnceLock::new();
static RASTER_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static COMPOSITE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
static PDF_SOLID_COMPOSITE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static PDF_AXIAL_COMPOSITE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static HAIRLINE_COMPOSITE_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> =
    OnceLock::new();
static FINISH_PIPELINE: OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>> = OnceLock::new();
const SVG_MAX_GEOMETRY_BYTES: u64 = 128 * 1024 * 1024;
const SVG_GEOMETRY_IN_FLIGHT: u64 = 4;
const SVG_COVERAGE_TILE: u32 = 128;
const SVG_PAINT_BATCH_TILES: u32 = 16;
// A hairline tile records both its coverage uniform (64 B) and compositor
// uniform (up to 176 B for the typed axial paint path).
const SVG_PAINT_TILE_UNIFORM_BYTES: u64 = 240;
// Bind-group backing is implementation-owned rather than a wgpu Buffer; keep
// its conservative bookkeeping estimate separate from exact uniform bytes.
const SVG_PAINT_TILE_BIND_GROUP_BUDGET_BYTES: u64 = 512;

#[cfg(test)]
thread_local! {
    static SVG_GRADIENT_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_GRADIENT_TRACE_RESULT: std::cell::RefCell<Option<[u32; 32]>> = const { std::cell::RefCell::new(None) };
    static SVG_RASTER_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_RASTER_TRACE_RESULT: std::cell::RefCell<Option<[u32; 136]>> =
        const { std::cell::RefCell::new(None) };
    static SVG_GROUP_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_GROUP_TRACE_RESULT: std::cell::RefCell<Option<[u8; 4]>> = const { std::cell::RefCell::new(None) };
    static SVG_MASK_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_MASK_TRACE_RESULT: std::cell::RefCell<Option<Vec<u32>>> = const { std::cell::RefCell::new(None) };
    static SVG_COLOR_MATRIX_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_COLOR_MATRIX_TRACE_RESULT: std::cell::RefCell<Option<[u32; 16]>> = const { std::cell::RefCell::new(None) };
    static SVG_CONVOLVE_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_CONVOLVE_TRACE_RESULT: std::cell::RefCell<Option<Vec<u32>>> = const { std::cell::RefCell::new(None) };
    static SVG_DISPLACEMENT_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_DISPLACEMENT_TRACE_RESULT: std::cell::RefCell<Option<[u32; 8]>> = const { std::cell::RefCell::new(None) };
    static SVG_TURBULENCE_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_TURBULENCE_TRACE_RESULT: std::cell::RefCell<Option<[u32; 16]>> = const { std::cell::RefCell::new(None) };
    static SVG_IIR_TRACE_TARGET: std::cell::Cell<Option<[u32; 2]>> = const { std::cell::Cell::new(None) };
    static SVG_IIR_TRACE_RESULT: std::cell::RefCell<Option<SvgIirTrace>> = const { std::cell::RefCell::new(None) };
    static SVG_QUEUE_SUBMISSION_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static SVG_PAINT_TILES_RECORDED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
#[derive(Debug)]
struct SvgIirTrace {
    pixel: [u32; 2],
    canvas_origin: [i32; 2],
    size: [u32; 2],
    stride: u32,
    original_row: Vec<[u8; 4]>,
    converted_row: Vec<[u8; 4]>,
    gpu_result: [u8; 4],
    coefficients: [f32; 3],
    enabled_axes: [bool; 2],
}

#[cfg(test)]
fn trace_gradient_at(pixel: [u32; 2]) {
    SVG_GRADIENT_TRACE_TARGET.with(|target| target.set(Some(pixel)));
}

#[cfg(test)]
fn take_gradient_trace() -> Option<[u32; 32]> {
    SVG_GRADIENT_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
fn trace_raster_at(pixel: [u32; 2]) {
    SVG_RASTER_TRACE_TARGET.with(|target| target.set(Some(pixel)));
}

#[cfg(test)]
fn take_raster_trace() -> Option<[u32; 136]> {
    SVG_RASTER_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
fn trace_group_at(local_pixel: [u32; 2]) {
    SVG_GROUP_TRACE_TARGET.with(|target| target.set(Some(local_pixel)));
}

#[cfg(test)]
fn take_group_trace() -> Option<[u8; 4]> {
    SVG_GROUP_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
fn trace_filter_composite_inputs(
    context: &GpuContext,
    input1: &wgpu::Buffer,
    input2: &wgpu::Buffer,
    output: &wgpu::Buffer,
    stride: u32,
    pixel: [u32; 2],
) -> Result<[u32; 3]> {
    let offset = (u64::from(pixel[1]) * u64::from(stride) + u64::from(pixel[0])) * 4;
    let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("SVG filter composite input trace"),
        size: 12,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Read SVG filter composite inputs"),
        });
    for (index, source) in [input1, input2, output].into_iter().enumerate() {
        encoder.copy_buffer_to_buffer(source, offset, &readback, index as u64 * 4, 4);
    }
    let submission = context.queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|problem| fail_gpu(format!("SVG filter trace did not finish: {problem}")))?;
    receiver
        .recv()
        .map_err(|_| fail_gpu("SVG filter trace map channel closed"))?
        .map_err(|problem| fail_gpu(format!("SVG filter trace map failed: {problem}")))?;
    let mapped = slice
        .get_mapped_range()
        .map_err(|problem| fail_gpu(format!("SVG filter trace read failed: {problem}")))?;
    let values = std::array::from_fn(|index| {
        u32::from_le_bytes(mapped[index * 4..index * 4 + 4].try_into().unwrap())
    });
    drop(mapped);
    readback.unmap();
    Ok(values)
}

#[cfg(test)]
fn trace_mask_at(local_pixel: [u32; 2]) {
    SVG_MASK_TRACE_TARGET.with(|target| target.set(Some(local_pixel)));
}

#[cfg(test)]
fn take_mask_trace() -> Option<Vec<u32>> {
    SVG_MASK_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
fn trace_color_matrix_at(pixel: [u32; 2]) {
    SVG_COLOR_MATRIX_TRACE_TARGET.with(|target| target.set(Some(pixel)));
}

#[cfg(test)]
fn take_color_matrix_trace() -> Option<[u32; 16]> {
    SVG_COLOR_MATRIX_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
fn trace_convolve_at(pixel: [u32; 2]) {
    SVG_CONVOLVE_TRACE_TARGET.with(|target| target.set(Some(pixel)));
}

#[cfg(test)]
fn take_convolve_trace() -> Option<Vec<u32>> {
    SVG_CONVOLVE_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
fn trace_displacement_at(pixel: [u32; 2]) {
    SVG_DISPLACEMENT_TRACE_TARGET.with(|target| target.set(Some(pixel)));
}

#[cfg(test)]
fn take_displacement_trace() -> Option<[u32; 8]> {
    SVG_DISPLACEMENT_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
fn trace_turbulence_at(pixel: [u32; 2]) {
    SVG_TURBULENCE_TRACE_TARGET.with(|target| target.set(Some(pixel)));
}

#[cfg(test)]
fn take_turbulence_trace() -> Option<[u32; 16]> {
    SVG_TURBULENCE_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
fn trace_iir_at(pixel: [u32; 2]) {
    SVG_IIR_TRACE_TARGET.with(|target| target.set(Some(pixel)));
}

#[cfg(test)]
fn take_iir_trace() -> Option<SvgIirTrace> {
    SVG_IIR_TRACE_RESULT.with(|result| result.borrow_mut().take())
}

#[cfg(test)]
struct SvgIirBufferTraceRequest<'a> {
    context: &'a GpuContext,
    original: &'a wgpu::Buffer,
    converted: &'a wgpu::Buffer,
    output: &'a wgpu::Buffer,
    stride: u32,
    size: [u32; 2],
    pixel: [u32; 2],
    canvas_origin: [i32; 2],
    coefficients: [f32; 3],
    enabled_axes: [bool; 2],
}

#[cfg(test)]
fn trace_iir_buffers(request: SvgIirBufferTraceRequest<'_>) -> Result<SvgIirTrace> {
    let SvgIirBufferTraceRequest {
        context,
        original,
        converted,
        output,
        stride,
        size,
        pixel,
        canvas_origin,
        coefficients,
        enabled_axes,
    } = request;
    let row_bytes = u64::from(size[0]) * 4;
    let result_offset = u64::from(pixel[1]) * u64::from(stride) * 4 + u64::from(pixel[0]) * 4;
    let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("SVG IIR source row/result trace"),
        size: row_bytes * 2 + 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Read SVG IIR source row and result pixel"),
        });
    // Both rows are captured before the recurrence mutates its work buffer:
    // source bytes identify the pre-filter graphic, and converted bytes are
    // the exact input used by the scalar recurrence comparison.
    encoder.copy_buffer_to_buffer(original, 0, &readback, 0, row_bytes);
    encoder.copy_buffer_to_buffer(converted, 0, &readback, row_bytes, row_bytes);
    encoder.copy_buffer_to_buffer(output, result_offset, &readback, row_bytes * 2, 4);
    let submission = context.queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|problem| fail_gpu(format!("SVG IIR trace did not finish: {problem}")))?;
    receiver
        .recv()
        .map_err(|_| fail_gpu("SVG IIR trace map channel closed"))?
        .map_err(|problem| fail_gpu(format!("SVG IIR trace map failed: {problem}")))?;
    let mapped = slice
        .get_mapped_range()
        .map_err(|problem| fail_gpu(format!("SVG IIR trace read failed: {problem}")))?;
    let source_row = mapped[..row_bytes as usize]
        .chunks_exact(4)
        .map(|pixel| pixel.try_into().unwrap())
        .collect();
    let converted_row = mapped[row_bytes as usize..(row_bytes * 2) as usize]
        .chunks_exact(4)
        .map(|pixel| pixel.try_into().unwrap())
        .collect();
    let gpu_result = mapped[(row_bytes * 2) as usize..(row_bytes * 2 + 4) as usize]
        .try_into()
        .unwrap();
    drop(mapped);
    readback.unmap();
    Ok(SvgIirTrace {
        pixel,
        canvas_origin,
        size,
        stride,
        original_row: source_row,
        converted_row,
        gpu_result,
        coefficients,
        enabled_axes,
    })
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_VECTOR_ERROR", "gpu-svg", &message.to_string())
}

fn svg_group_blend_mode(mode: resvg::usvg::BlendMode) -> u32 {
    match mode {
        resvg::usvg::BlendMode::Normal => 0,
        resvg::usvg::BlendMode::Multiply => 5,
        resvg::usvg::BlendMode::Screen => 6,
        resvg::usvg::BlendMode::Overlay => 8,
        resvg::usvg::BlendMode::Darken => 9,
        resvg::usvg::BlendMode::Lighten => 10,
        resvg::usvg::BlendMode::Difference => 11,
        resvg::usvg::BlendMode::Exclusion => 12,
        resvg::usvg::BlendMode::HardLight => 13,
        resvg::usvg::BlendMode::ColorDodge => 15,
        resvg::usvg::BlendMode::ColorBurn => 16,
        resvg::usvg::BlendMode::SoftLight => 17,
        resvg::usvg::BlendMode::Hue => 18,
        resvg::usvg::BlendMode::Saturation => 19,
        resvg::usvg::BlendMode::Color => 20,
        resvg::usvg::BlendMode::Luminosity => 21,
    }
}

fn pinned_alpha_byte_lut() -> Vec<u32> {
    let mut values = Vec::with_capacity(256 * 256);
    for alpha in 0..=255u32 {
        let normalized_alpha = alpha as f32 / 255.0;
        for channel in 0..=255u32 {
            // Keep the pinned Rust f32 operation order. Metal's fast divide
            // differs by one byte for a small set of pairs near half ties.
            let demultiplied = if alpha == 0 {
                0
            } else {
                ((channel as f32 / normalized_alpha + 0.5).clamp(0.0, 255.0)) as u32
            };
            let multiplied = ((channel as f32 * normalized_alpha + 0.5).clamp(0.0, 255.0)) as u32;
            values.push(demultiplied | (multiplied << 8));
        }
    }
    values
}

fn alpha_byte_lut_buffer(context: &Arc<GpuContext>) -> crate::Result<Arc<CachedAlphaByteLut>> {
    let cache = ALPHA_BYTE_LUT.get_or_init(|| Mutex::new(None));
    let mut cached = cache
        .lock()
        .map_err(|_| fail("SVG alpha byte lookup cache is unavailable"))?;
    if let Some(lut) = cached.as_ref() {
        return Ok(lut.clone());
    }
    const LUT_BYTES: u64 = 256 * 256 * 4;
    let reservation = context.reserve_transient(LUT_BYTES, "SVG color-matrix alpha byte lookup")?;
    let values = pinned_alpha_byte_lut();
    let bytes = values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect::<Vec<_>>();
    let buffer = Arc::new(
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pinned scalar color-matrix alpha byte conversions"),
                contents: &bytes,
                usage: wgpu::BufferUsages::STORAGE,
            }),
    );
    let lut = Arc::new(CachedAlphaByteLut {
        buffer,
        reservation: Mutex::new(reservation),
    });
    *cached = Some(lut.clone());
    Ok(lut)
}

fn pinned_neutral_luma_mask_lut() -> Vec<u32> {
    let mut values = Vec::with_capacity(256 * 256);
    for gray in 0..=255u32 {
        for alpha in 0..=255u32 {
            let mask = if alpha == 0 {
                0
            } else {
                let normalized_alpha = alpha as f32 / 255.0;
                let channel = gray as f32 / 255.0;
                let straight = channel / normalized_alpha;
                let luma = straight * 0.2126 + straight * 0.7152 + straight * 0.0722;
                ((luma * normalized_alpha) * 255.0).clamp(0.0, 255.0).ceil() as u32
            };
            values.push(mask);
        }
    }
    values
}

fn neutral_luma_mask_lut_buffer(
    context: &Arc<GpuContext>,
) -> crate::Result<Arc<CachedNeutralLumaMaskLut>> {
    let cache = NEUTRAL_LUMA_MASK_LUT.get_or_init(|| Mutex::new(None));
    let mut cached = cache
        .lock()
        .map_err(|_| fail("SVG neutral luminance lookup cache is unavailable"))?;
    if let Some(lut) = cached.as_ref() {
        return Ok(lut.clone());
    }
    const LUT_BYTES: u64 = 256 * 256 * 4;
    let reservation = context.reserve_transient(LUT_BYTES, "SVG neutral luminance mask lookup")?;
    let values = pinned_neutral_luma_mask_lut();
    let bytes = values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect::<Vec<_>>();
    let buffer = Arc::new(
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pinned neutral luminance mask byte conversions"),
                contents: &bytes,
                usage: wgpu::BufferUsages::STORAGE,
            }),
    );
    let lut = Arc::new(CachedNeutralLumaMaskLut {
        buffer,
        reservation: Mutex::new(reservation),
    });
    *cached = Some(lut.clone());
    Ok(lut)
}

fn track_neutral_luma_mask_lut_submission(
    lut: &CachedNeutralLumaMaskLut,
    submission: &wgpu::SubmissionIndex,
) -> crate::Result<()> {
    lut.reservation
        .lock()
        .map_err(|_| fail("SVG neutral luminance mask reservation is unavailable"))?
        .track_submission(submission);
    Ok(())
}

fn track_alpha_byte_lut_submission(
    lut: &CachedAlphaByteLut,
    submission: &wgpu::SubmissionIndex,
) -> crate::Result<()> {
    lut.reservation
        .lock()
        .map_err(|_| fail("SVG alpha byte lookup reservation is unavailable"))?
        .track_submission(submission);
    Ok(())
}

fn affine_values(transform: resvg::tiny_skia::Transform) -> [f32; 6] {
    [
        transform.sx,
        transform.kx,
        transform.tx,
        transform.ky,
        transform.sy,
        transform.ty,
    ]
}

fn svg_effective_raster_sampling(
    rendering: resvg::usvg::ImageRendering,
    inverse: resvg::tiny_skia::Transform,
) -> u32 {
    // TinySkia's Pattern shader forces nearest sampling for identity and
    // translation-only inverse transforms, regardless of the requested
    // quality. Image rendering uses that same Pattern path in Resvg.
    if inverse.is_identity() || inverse.is_translate() {
        return 0;
    }
    match rendering {
        resvg::usvg::ImageRendering::OptimizeSpeed
        | resvg::usvg::ImageRendering::CrispEdges
        | resvg::usvg::ImageRendering::Pixelated => 0,
        resvg::usvg::ImageRendering::Smooth => 1,
        resvg::usvg::ImageRendering::OptimizeQuality | resvg::usvg::ImageRendering::HighQuality => {
            2
        }
    }
}

fn linear_canvas_to_unit(
    transform: resvg::tiny_skia::Transform,
    coordinates: [f32; 4],
) -> Option<[f32; 6]> {
    let [x1, y1, x2, y2] = coordinates;
    let dx = x2 - x1;
    let dy = y2 - y1;
    let magnitude_squared = dx * dx + dy * dy;
    let magnitude = if magnitude_squared.is_finite() {
        magnitude_squared.sqrt()
    } else {
        ((f64::from(dx) * f64::from(dx) + f64::from(dy) * f64::from(dy)).sqrt()) as f32
    };
    let inverse_magnitude = if magnitude != 0.0 {
        1.0 / magnitude
    } else {
        0.0
    };
    let vx = dx * inverse_magnitude;
    let vy = dy * inverse_magnitude;
    let sin = -vy;
    let cos = vx;
    let cos_inverse = 1.0 - cos;
    let points_to_unit = resvg::tiny_skia::Transform::from_row(
        cos,
        sin,
        -sin,
        cos,
        sin * y1 + cos_inverse * x1,
        -sin * x1 + cos_inverse * y1,
    )
    .post_translate(-x1, -y1)
    .post_scale(inverse_magnitude, inverse_magnitude);
    Some(affine_values(
        transform.invert()?.post_concat(points_to_unit),
    ))
}

fn radial_canvas_to_unit(
    transform: resvg::tiny_skia::Transform,
    center: [f32; 2],
    radius: f32,
) -> Option<[f32; 6]> {
    let inverse_radius = if radius != 0.0 { 1.0 / radius } else { 0.0 };
    let points_to_unit = resvg::tiny_skia::Transform::from_translate(-center[0], -center[1])
        .post_scale(inverse_radius, inverse_radius);
    Some(affine_values(
        transform.invert()?.post_concat(points_to_unit),
    ))
}

fn focal_radial_canvas_to_unit(
    transform: resvg::tiny_skia::Transform,
    focus: [f32; 2],
    focal_radius: f32,
    center: [f32; 2],
    radius: f32,
) -> Option<([f32; 6], u32, f32, f32)> {
    use resvg::tiny_skia::{Point, Transform};

    const NEAR_ZERO: f32 = 1.0 / 4096.0;
    let from_poly2 = |p0: Point, p1: Point| {
        Transform::from_row(
            p1.y - p0.y,
            p0.x - p1.x,
            p1.x - p0.x,
            p1.y - p0.y,
            p0.x,
            p0.y,
        )
    };
    let map_to_unit_x = |p0: Point, p1: Point| {
        let inverse = from_poly2(p0, p1).invert()?;
        let unit = from_poly2(Point::from_xy(0.0, 0.0), Point::from_xy(1.0, 0.0));
        Some(unit.pre_concat(inverse))
    };

    let focus_point = Point::from_xy(focus[0], focus[1]);
    let center_point = Point::from_xy(center[0], center[1]);
    let center_distance = ((focus[0] - center[0]).powi(2) + (focus[1] - center[1]).powi(2)).sqrt();
    if !center_distance.is_finite() || center_distance <= NEAR_ZERO {
        if radius <= NEAR_ZERO || (focal_radius - radius).abs() <= NEAR_ZERO {
            return None;
        }
        let max_radius = focal_radius.max(radius);
        let points_to_unit = Transform::from_translate(-center[0], -center[1])
            .post_scale(1.0 / max_radius, 1.0 / max_radius);
        let inverse = transform.invert()?.post_concat(points_to_unit);
        let scale = max_radius / (radius - focal_radius);
        let bias = -focal_radius / (radius - focal_radius);
        return Some((affine_values(inverse), 1, scale, bias));
    }

    let mut gradient_matrix = map_to_unit_x(focus_point, center_point)?;
    let mut start_radius = focal_radius / center_distance;
    let mut end_radius = radius / center_distance;
    let mut focal_x = start_radius / (start_radius - end_radius);
    let mut swapped = false;
    if (focal_x - 1.0).abs() <= NEAR_ZERO {
        gradient_matrix = gradient_matrix
            .post_translate(-1.0, 0.0)
            .post_scale(-1.0, 1.0);
        std::mem::swap(&mut start_radius, &mut end_radius);
        focal_x = 0.0;
        swapped = true;
    }
    let focal_matrix = map_to_unit_x(Point::from_xy(focal_x, 0.0), Point::from_xy(1.0, 0.0))?;
    gradient_matrix = gradient_matrix.post_concat(focal_matrix);
    let adjusted_radius = end_radius / (1.0 - focal_x).abs();
    let focal_on_circle = (1.0 - adjusted_radius).abs() <= NEAR_ZERO;
    if focal_on_circle {
        gradient_matrix = gradient_matrix.post_scale(0.5, 0.5);
    } else {
        let denominator = adjusted_radius * adjusted_radius - 1.0;
        gradient_matrix = gradient_matrix.post_scale(
            adjusted_radius / denominator,
            1.0 / denominator.abs().sqrt(),
        );
    }
    gradient_matrix = gradient_matrix.post_scale((1.0 - focal_x).abs(), (1.0 - focal_x).abs());
    let inverse = transform.invert()?.post_concat(gradient_matrix);
    let well_behaved = !focal_on_circle && adjusted_radius > 1.0;
    let mode = if focal_on_circle {
        2
    } else if well_behaved {
        3
    } else if swapped || (1.0 - focal_x) < 0.0 {
        4
    } else {
        5
    };
    let flags = u32::from(!well_behaved)
        | (u32::from((1.0 - focal_x) < 0.0) << 1)
        | (u32::from(focal_x.abs() > NEAR_ZERO) << 2)
        | (u32::from(swapped) << 3);
    Some((
        affine_values(inverse),
        mode | (flags << 8),
        1.0 / adjusted_radius,
        focal_x,
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SvgFillRule {
    Winding,
    EvenOdd,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SvgSolidPaint {
    /// Straight sRGB bytes as represented by usvg's solid SVG paint.
    pub srgb: [u8; 3],
    pub opacity: f32,
    /// Original straight sRGB PDF paint components, when supplied by the
    /// PDF importer. Kept separate so ordinary SVG byte quantization stays
    /// unchanged.
    pdf_rgba: Option<[f32; 4]>,
    pdf_axial: Option<PdfAxialShadingInput>,
    pub gradient: Option<SvgGradient>,
    pattern: Option<SvgPatternPaint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PdfPaintKind {
    Fill,
    Stroke,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PdfPaintInput {
    pub id: String,
    pub kind: PdfPaintKind,
    /// Original straight sRGB RGBA components in the normalized 0..=1 range.
    pub rgba: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PdfImageColorSpace {
    DeviceRgb,
    DeviceGray,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PdfImagePixelFormat {
    #[expect(
        dead_code,
        reason = "Recognized PDF layout retained for typed validation; the current payload producer emits RGBX8 and Gray8"
    )]
    Rgb8,
    Rgbx8,
    Gray8,
    Rgba8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PdfImageAlphaMode {
    Opaque,
    #[expect(
        dead_code,
        reason = "Recognized PDF alpha layout retained for typed validation; the current payload producer emits opaque pixels"
    )]
    Straight,
    #[expect(
        dead_code,
        reason = "Recognized PDF alpha layout retained for typed validation; the current payload producer emits opaque pixels"
    )]
    Premultiplied,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PdfImageRawPixels {
    pub width: u32,
    pub height: u32,
    pub row_bytes: u32,
    pub format: PdfImagePixelFormat,
    pub alpha_mode: PdfImageAlphaMode,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PdfImageInput {
    pub id: String,
    pub color_space: PdfImageColorSpace,
    pub opacity: f32,
    pub raw_pixels: Option<PdfImageRawPixels>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PdfAxialShadingInput {
    pub id: String,
    pub kind: PdfPaintKind,
    pub p0: [f32; 2],
    pub p1: [f32; 2],
    pub domain: [f32; 2],
    pub function_domain: [f32; 2],
    pub c0: [f32; 3],
    pub c1: [f32; 3],
    pub exponent: f32,
    pub extend: [bool; 2],
    /// Inverse transform from emitted page coordinates to PDF shading coordinates.
    pub inverse: [f32; 6],
    pub opacity: f32,
    /// Optional [minR,maxR,minG,maxG,minB,maxB] FunctionRange.
    pub function_range: Option<[f32; 6]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PdfPaintSidecar {
    pub paints: Vec<PdfPaintInput>,
    pub images: Vec<PdfImageInput>,
    pub axial_shadings: Vec<PdfAxialShadingInput>,
}

#[derive(Clone, Debug, PartialEq)]
struct SvgPatternPaint {
    slot: usize,
    size: [u32; 2],
    inverse: [f32; 6],
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SvgLinearGradient {
    pub coordinates: [f32; 4],
    /// Canvas-to-gradient affine coefficients: sx, kx, tx, ky, sy, ty.
    pub inverse: [f32; 6],
    /// 0=pad, 1=repeat, 2=reflect.
    pub spread: u32,
    /// Each stop is (offset, sRGB red, green, blue, alpha), normalized to 0..1.
    pub stops: Vec<[f32; 5]>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SvgRadialGradient {
    pub center: [f32; 2],
    pub radius: f32,
    pub inverse: [f32; 6],
    pub spread: u32,
    /// Low byte of `radial_mode` is the TinySkia conical formula; upper bits
    /// carry its degenerate, negate, focal-compensation, and swap stages.
    pub radial_mode: u32,
    pub radial_scale: f32,
    pub radial_bias: f32,
    pub stops: Vec<[f32; 5]>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SvgGradient {
    Linear(SvgLinearGradient),
    Radial(SvgRadialGradient),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SvgPaintKind {
    Fill,
    Stroke,
}

#[derive(Clone, Debug)]
pub(crate) struct SvgPaintOperation {
    /// Absolute path geometry, with the complete usvg transform applied.
    pub path: resvg::tiny_skia::Path,
    pub rule: SvgFillRule,
    pub paint: SvgSolidPaint,
    pub kind: SvgPaintKind,
    /// Device-space FDot6 endpoints for the bounded axis-aligned hairline
    /// kernel; ordinary paint operations leave this empty.
    pub hairline_fixed: Option<[i32; 4]>,
}

#[derive(Clone, Debug)]
pub(crate) struct SvgRasterOperation {
    pub source: SvgRasterSource,
    /// Transformed rectangle used by TinySkia's antialiased fill_rect path.
    pub path: resvg::tiny_skia::Path,
    /// Inverse image-to-canvas transform in TinySkia row order.
    pub inverse: [f32; 6],
    /// 0 = nearest, 1 = bilinear, 2 = bicubic.
    pub sampling: u32,
    pub pdf_color_space: Option<PdfImageColorSpace>,
    pub pdf_opacity: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct SvgClipShape {
    pub path: resvg::tiny_skia::Path,
    pub rule: SvgFillRule,
}

#[derive(Clone, Debug)]
pub(crate) struct SvgRasterSource {
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub bits_per_channel: u32,
    pub row_bytes: u32,
    /// Untouched decoder samples. PNG sub-byte samples remain packed as decoded.
    pub samples: Arc<[u8]>,
    /// Optional PNG palette (RGB triples); palette expansion stays in WGSL.
    pub palette_rgb: Arc<[u8]>,
    /// Optional indexed PNG alpha table. Missing entries are opaque.
    pub palette_alpha: Arc<[u8]>,
    /// 0 = none, 1 = grayscale key, 2 = RGB key.
    pub transparency_kind: u32,
    pub transparency_key: [u32; 3],
    /// PNG indexed format uses a one-channel packed index stream.
    pub indexed: bool,
    /// PDF-only packed raw format and alpha mode override; zero for decoded SVG.
    pub pdf_raw_layout: u32,
}

#[derive(Clone, Debug)]
enum SvgOperation {
    Paint(SvgPaintOperation),
    Hairline(SvgPaintOperation),
    Raster(SvgRasterOperation),
    BeginPatternCanvas {
        slot: usize,
    },
    EndPatternCanvas {
        slot: usize,
    },
    BeginMaskCanvas {
        mode: u32,
    },
    EndMaskCanvas,
    BeginOpacityGroup {
        opacity: f32,
        /// tiny-skia blend opcode; zero is normal/source-over.
        blend_mode: u32,
        /// Integer crop origin in the parent canvas coordinate space.
        origin: [i32; 2],
        /// The local offscreen dimensions after resvg's padded-bounds clip.
        size: [u32; 2],
    },
    EndOpacityGroup,
    BeginFilterGraph {
        result_count: usize,
    },
    EndFilterGraph {
        last_result: usize,
    },
    ApplyColorMatrix {
        /// Row-major SVG 4×5 matrix after expanding the usvg shorthand kind.
        matrix: [f32; 20],
        /// Bit 0 selects pinned resvg LinearRGB byte tables; bit 1 preserves alpha
        /// exactly, as Saturate and HueRotate do in the pinned implementation.
        color_space: u32,
        input: SvgFilterInput,
        input_is_linear: bool,
        result_slot: usize,
        final_result: bool,
        /// Primitive subregion relative to the filter region, clipped to the
        /// isolated pixmap. Pixels outside it are cleared by the filter.
        subregion: [u32; 4],
    },
    ApplyComponentTransfer {
        /// Four packed-by-channel byte lookup tables in RGBA order.
        tables: Box<[u8; 1024]>,
        /// Bit 0 selects pinned resvg LinearRGB byte tables.
        color_space: u32,
        input: SvgFilterInput,
        input_is_linear: bool,
        result_slot: usize,
        final_result: bool,
        /// Primitive crop relative to its isolated filter canvas.
        subregion: [u32; 4],
    },
    ApplyByteComposite {
        input1: SvgFilterInput,
        input2: SvgFilterInput,
        input1_is_linear: bool,
        input2_is_linear: bool,
        color_space: u32,
        /// 0-4 composite Porter-Duff modes, 5-13 supported blend modes.
        mode: u32,
        arithmetic: [f32; 4],
        result_slot: usize,
        subregion: [u32; 4],
    },
    ApplyByteMerge {
        inputs: Vec<(SvgFilterInput, bool)>,
        color_space: u32,
        result_slot: usize,
        final_result: bool,
        subregion: [u32; 4],
    },
    ApplyByteOffset {
        input: SvgFilterInput,
        input_is_linear: bool,
        color_space: u32,
        offset: [i32; 2],
        input_region: [u32; 4],
        result_slot: usize,
    },
    ApplyGaussianBoxBlur {
        input: SvgFilterInput,
        input_is_linear: bool,
        color_space: u32,
        radii: [[u32; 2]; 5],
        iir: Option<GaussianIirParameters>,
        iir_enabled_axes: [bool; 2],
        result_slot: usize,
        final_result: bool,
        subregion: [u32; 4],
    },
    ApplyDropShadowComposite {
        input: SvgFilterInput,
        input_is_linear: bool,
        color_space: u32,
        offset: [i32; 2],
        color: [u32; 4],
        result_slot: usize,
        subregion: [u32; 4],
    },
    ApplyMorphology {
        input: SvgFilterInput,
        input_is_linear: bool,
        /// Bit 0 target linear, bit 1 input linear, bit 2 SourceAlpha,
        /// bit 3 final output, bit 4 Resvg's zero-radius clear case.
        color_space: u32,
        /// Window columns/rows and the pinned floor(window/2) target offsets.
        window: [u32; 4],
        /// 0=dilate, 1=erode.
        mode: u32,
        result_slot: usize,
        final_result: bool,
        subregion: [u32; 4],
    },
    ApplyConvolveMatrix {
        input: SvgFilterInput,
        input_is_linear: bool,
        target_is_linear: bool,
        final_result: bool,
        preserve_alpha: bool,
        source_alpha: bool,
        coefficients: Vec<f32>,
        kernel: [u32; 4], // columns, rows, target x, target y
        edge_mode: u32,
        divisor: f32,
        bias: f32,
        result_slot: usize,
        subregion: [u32; 4],
    },
    ApplyDisplacementMap {
        input: SvgFilterInput,
        map: SvgFilterInput,
        input_is_linear: bool,
        map_is_linear: bool,
        target_is_linear: bool,
        final_result: bool,
        input_source_alpha: bool,
        map_source_alpha: bool,
        channels: [u32; 2],
        scales: [f32; 3],
        result_slot: usize,
        subregion: [u32; 4],
    },
    ApplyTurbulence {
        permutation: Vec<u32>,
        gradients: Vec<[f64; 2]>,
        values: [f64; 4],
        offsets: [f64; 4],
        config: [u32; 3],
        color_space: u32,
        result_slot: usize,
        subregion: [u32; 4],
    },
    ApplyDistantLighting {
        input: SvgFilterInput,
        /// 0 = diffuse, 1 = specular.
        mode: u32,
        surface: [f32; 4],
        light_kind: u32,
        light: [f32; 12],
        color: [u32; 3],
        color_space: u32,
        result_slot: usize,
        subregion: [u32; 4],
    },
    ApplyClipMask {
        /// Each list is one clip-path layer; paths within a layer form a union,
        /// and linked clip paths are intersected in list order.
        masks: Vec<Vec<SvgClipShape>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SvgFilterInput {
    SourceGraphic,
    SourceAlpha,
    Result(usize),
}

fn resolve_filter_input(
    input: &resvg::usvg::filter::Input,
    named_results: &[(String, usize, bool)],
) -> (SvgFilterInput, bool) {
    use resvg::usvg::filter::Input;
    match input {
        Input::SourceGraphic => (SvgFilterInput::SourceGraphic, false),
        Input::SourceAlpha => (SvgFilterInput::SourceAlpha, false),
        Input::Reference(name) => named_results
            .iter()
            .rev()
            .find(|(result_name, _, _)| result_name == name)
            .map(|(_, slot, is_linear)| (SvgFilterInput::Result(*slot), *is_linear))
            .unwrap_or((SvgFilterInput::SourceGraphic, false)),
    }
}

fn gaussian_box_radii(sigma_x: f32, sigma_y: f32) -> Result<[[u32; 2]; 5]> {
    const MAX_SIGMA: f32 = 8192.0;
    if !sigma_x.is_finite() || !sigma_y.is_finite() || sigma_x > MAX_SIGMA || sigma_y > MAX_SIGMA {
        return Err(fail(
            "GPU SVG Gaussian blur sigma exceeds its bounded kernel limits",
        ));
    }
    fn widths(sigma: f32) -> [u32; 5] {
        if sigma <= 0.0 {
            return [1; 5];
        }
        const STEPS: f32 = 5.0;
        let ideal = (12.0 * sigma * sigma / STEPS).sqrt() + 1.0;
        let mut low = ideal.floor() as i32;
        if low % 2 == 0 {
            low -= 1;
        }
        let high = low + 2;
        let low_f = low as f32;
        let m = ((12.0 * sigma * sigma - STEPS * low_f * low_f - 4.0 * STEPS * low_f - 3.0 * STEPS)
            / (-4.0 * low_f - 4.0))
            .round() as usize;
        std::array::from_fn(|index| if index < m { low as u32 } else { high as u32 })
    }
    let horizontal = widths(sigma_x);
    let vertical = widths(sigma_y);
    Ok(std::array::from_fn(|index| {
        [(horizontal[index] - 1) / 2, (vertical[index] - 1) / 2]
    }))
}

#[derive(Clone, Copy, Debug)]
struct GaussianIirParameters {
    #[cfg(test)]
    legacy_f32: [f32; 3],
    binary64_bits: [u64; 3],
}

fn gaussian_iir_parameters(sigma_x: f32, sigma_y: f32) -> Result<GaussianIirParameters> {
    fn coefficients(sigma: f32) -> Result<(f64, f64)> {
        if !(0.0..2.0).contains(&sigma) {
            return Err(fail(
                "GPU SVG Gaussian IIR sigma is outside the supported range",
            ));
        }
        if sigma == 0.0 {
            return Ok((1.0, 1.0));
        }
        let sigma = f64::from(sigma);
        let lambda = sigma * sigma / 8.0;
        let dnu = (1.0 + 2.0 * lambda - (1.0 + 4.0 * lambda).sqrt()) / (2.0 * lambda);
        if !lambda.is_finite()
            || lambda <= 0.0
            || !dnu.is_finite()
            || dnu <= 0.0
            || dnu < f64::MIN_POSITIVE
        {
            return Err(fail(
                "GPU SVG Gaussian IIR coefficient is outside its supported range",
            ));
        }
        Ok((lambda, dnu))
    }
    let (lambda_x, dnu_x) = coefficients(sigma_x)?;
    let (lambda_y, dnu_y) = coefficients(sigma_y)?;
    let post_scale = ((dnu_x * dnu_y).sqrt() / (lambda_x * lambda_y).sqrt()).powi(8);
    let exact = [dnu_x, dnu_y, post_scale];
    if exact
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.0 || *value < f64::MIN_POSITIVE)
    {
        return Err(fail(
            "GPU SVG Gaussian IIR post-scale is outside its supported range",
        ));
    }
    Ok(GaussianIirParameters {
        #[cfg(test)]
        legacy_f32: exact.map(|value| value as f32),
        binary64_bits: exact.map(f64::to_bits),
    })
}

struct ActiveSvgFilterGraph {
    depth: usize,
    byte_size: u64,
    source_graphic: wgpu::Buffer,
    results: Vec<wgpu::Buffer>,
    scratch: wgpu::Buffer,
    last_result: Option<usize>,
}

#[derive(Clone, Debug)]
struct OutlinedSvgGeometry {
    pub width: u32,
    pub height: u32,
    /// Paths stay in SVG document order, with each path's paint-order applied.
    pub operations: Vec<SvgOperation>,
    pub max_isolation_depth: usize,
    /// Maximum cropped offscreen dimensions required at each nesting depth.
    pub group_canvas_sizes: Vec<[u32; 2]>,
    pattern_canvas_sizes: Vec<[u32; 2]>,
    #[cfg(test)]
    pub total_segments: usize,
}

fn filter_primitive_subregion(
    filter: &resvg::usvg::filter::Filter,
    primitive: &resvg::usvg::filter::Primitive,
    transform: resvg::tiny_skia::Transform,
    width: u32,
    height: u32,
) -> Result<[u32; 4]> {
    let canvas = resvg::tiny_skia::IntRect::from_xywh(0, 0, width, height)
        .ok_or_else(|| fail("GPU SVG filter canvas bounds are invalid"))?;
    let filter_rect = filter
        .rect()
        .transform(transform)
        .ok_or_else(|| fail("GPU SVG filter region transform is invalid"))?
        .to_int_rect();
    let region = filter_rect
        .intersect(&canvas)
        .ok_or_else(|| fail("GPU SVG filter region does not intersect its canvas"))?;
    let subregion = primitive
        .rect()
        .transform(transform)
        .ok_or_else(|| fail("GPU SVG primitive region transform is invalid"))?
        .to_int_rect();
    let local_x = subregion
        .left()
        .checked_sub(region.left())
        .ok_or_else(|| fail("GPU SVG primitive region x overflow"))?;
    let local_y = subregion
        .top()
        .checked_sub(region.top())
        .ok_or_else(|| fail("GPU SVG primitive region y overflow"))?;
    let local_right = subregion
        .right()
        .checked_sub(region.left())
        .ok_or_else(|| fail("GPU SVG primitive region right overflow"))?;
    let local_bottom = subregion
        .bottom()
        .checked_sub(region.top())
        .ok_or_else(|| fail("GPU SVG primitive region bottom overflow"))?;
    let left = local_x.max(0).min(i32::try_from(width).unwrap_or(i32::MAX));
    let top = local_y
        .max(0)
        .min(i32::try_from(height).unwrap_or(i32::MAX));
    let right = local_right
        .max(left)
        .min(i32::try_from(width).unwrap_or(i32::MAX));
    let bottom = local_bottom
        .max(top)
        .min(i32::try_from(height).unwrap_or(i32::MAX));
    let subregion = [
        u32::try_from(left).map_err(|_| fail("GPU SVG filter x is invalid"))?,
        u32::try_from(top).map_err(|_| fail("GPU SVG filter y is invalid"))?,
        u32::try_from(right - left).map_err(|_| fail("GPU SVG filter width is invalid"))?,
        u32::try_from(bottom - top).map_err(|_| fail("GPU SVG filter height is invalid"))?,
    ];

    Ok(subregion)
}

fn svg_lighting_source_parameters(
    source: resvg::usvg::filter::LightSource,
    filter: &resvg::usvg::filter::Filter,
    transform: resvg::tiny_skia::Transform,
    width: u32,
    height: u32,
) -> Result<(u32, [f32; 12])> {
    use resvg::usvg::filter::LightSource;
    let mut values = [0.0f32; 12];
    let kind = match source {
        LightSource::DistantLight(light) => {
            let azimuth = light.azimuth.to_radians();
            let elevation = light.elevation.to_radians();
            values[0] = azimuth.cos() * elevation.cos();
            values[1] = azimuth.sin() * elevation.cos();
            values[2] = elevation.sin();
            0
        }
        LightSource::PointLight(light) => {
            let canvas = resvg::tiny_skia::IntRect::from_xywh(0, 0, width, height)
                .ok_or_else(|| fail("GPU SVG point-light canvas bounds are invalid"))?;
            let region = filter
                .rect()
                .transform(transform)
                .ok_or_else(|| fail("GPU SVG point-light region transform is invalid"))?
                .to_int_rect()
                .intersect(&canvas)
                .ok_or_else(|| fail("GPU SVG point-light region does not intersect its canvas"))?;
            let mut point = resvg::tiny_skia::Point::from_xy(light.x, light.y);
            transform.map_point(&mut point);
            let (sx, sy) = transform.get_scale();
            let z_scale = (sx * sx + sy * sy).sqrt() / std::f32::consts::SQRT_2;
            values[0] = point.x - region.x() as f32;
            values[1] = point.y - region.y() as f32;
            values[2] = light.z * z_scale;
            1
        }
        LightSource::SpotLight(light) => {
            let canvas = resvg::tiny_skia::IntRect::from_xywh(0, 0, width, height)
                .ok_or_else(|| fail("GPU SVG spot-light canvas bounds are invalid"))?;
            let region = filter
                .rect()
                .transform(transform)
                .ok_or_else(|| fail("GPU SVG spot-light region transform is invalid"))?
                .to_int_rect()
                .intersect(&canvas)
                .ok_or_else(|| fail("GPU SVG spot-light region does not intersect its canvas"))?;
            let (sx, sy) = transform.get_scale();
            let z_scale = (sx * sx + sy * sy).sqrt() / std::f32::consts::SQRT_2;
            let mut origin = resvg::tiny_skia::Point::from_xy(light.x, light.y);
            transform.map_point(&mut origin);
            let mut target = resvg::tiny_skia::Point::from_xy(light.points_at_x, light.points_at_y);
            transform.map_point(&mut target);
            values[0] = origin.x - region.x() as f32;
            values[1] = origin.y - region.y() as f32;
            values[2] = light.z * z_scale;
            values[4] = target.x - region.x() as f32;
            values[5] = target.y - region.y() as f32;
            values[6] = light.points_at_z * z_scale;
            values[7] = light.specular_exponent.get();
            if let Some(angle) = light.limiting_cone_angle {
                values[8] = angle.to_radians().cos();
                values[9] = 1.0;
            }
            2
        }
    };
    if values.iter().any(|value| !value.is_finite()) {
        return Err(fail("GPU SVG lighting source parameters are invalid"));
    }
    Ok((kind, values))
}

fn turbulence_coordinate_range_fits_i32(
    offset: f64,
    scale: f64,
    frequency: f64,
    extent: u32,
    octaves: u32,
    stitched: bool,
) -> bool {
    if !offset.is_finite()
        || !scale.is_finite()
        || scale == 0.0
        || !frequency.is_finite()
        || !frequency.is_sign_positive()
        || extent == 0
        || octaves == 0
    {
        return false;
    }
    let Some(exponent) = i32::try_from(octaves - 1).ok() else {
        return false;
    };
    let octave_scale = 2.0f64.powi(exponent);
    if !octave_scale.is_finite() {
        return false;
    }
    let limit_low = f64::from(i32::MIN) + 1.0;
    let limit_high = f64::from(i32::MAX) - 1.0;
    for pixel in [0.0, f64::from(extent - 1)] {
        let coordinate = (pixel + offset) / scale * frequency;
        for octave in 0..octaves {
            let sample = coordinate * 2.0f64.powi(i32::try_from(octave).unwrap_or(i32::MAX));
            let shifted = sample + 4096.0;
            if !sample.is_finite()
                || !shifted.is_finite()
                || shifted < limit_low
                || shifted > limit_high
            {
                return false;
            }
        }
    }
    if stitched {
        let tile_width = f64::from(extent);
        let width = (tile_width * frequency + 0.5).trunc();
        let max_tile_x = f64::from(extent - 1) * frequency;
        for octave in 0..octaves {
            let octave_scale = 2.0f64.powi(i32::try_from(octave).unwrap_or(i32::MAX));
            let stitch_width = width * octave_scale;
            let wrap = 4096.0 + (max_tile_x + width) * octave_scale;
            if !stitch_width.is_finite()
                || !wrap.is_finite()
                || stitch_width < 0.0
                || stitch_width > limit_high
                || wrap > limit_high
                || wrap < limit_low
            {
                return false;
            }
        }
    }
    true
}

struct SvgFilterPrimitiveContext<'a> {
    filter: &'a resvg::usvg::filter::Filter,
    primitive: &'a resvg::usvg::filter::Primitive,
    transform: resvg::tiny_skia::Transform,
    size: [u32; 2],
    input: SvgFilterInput,
    input_is_linear: bool,
    result_slot: usize,
    final_result: bool,
}

fn color_matrix_filter_operation(ctx: SvgFilterPrimitiveContext<'_>) -> Result<SvgOperation> {
    use resvg::usvg::filter::{ColorInterpolation, ColorMatrixKind, Kind};
    let Kind::ColorMatrix(color_matrix) = ctx.primitive.kind() else {
        return Err(fail(
            "GPU SVG filter primitive is outside the supported color-matrix subset",
        ));
    };
    let subregion = filter_primitive_subregion(
        ctx.filter,
        ctx.primitive,
        ctx.transform,
        ctx.size[0],
        ctx.size[1],
    )?;

    let mut matrix = [0.0; 20];
    let preserve_alpha = matches!(
        color_matrix.kind(),
        ColorMatrixKind::Saturate(_) | ColorMatrixKind::HueRotate(_)
    );
    match color_matrix.kind() {
        ColorMatrixKind::Matrix(values) if values.len() == 20 => {
            matrix.copy_from_slice(values);
        }
        ColorMatrixKind::Matrix(_) => {
            return Err(fail("GPU SVG color matrix must contain 20 values"));
        }
        ColorMatrixKind::Saturate(amount) => {
            let value = amount.get().max(0.0);
            matrix = [
                0.213 + 0.787 * value,
                0.715 - 0.715 * value,
                0.072 - 0.072 * value,
                0.0,
                0.0,
                0.213 - 0.213 * value,
                0.715 + 0.285 * value,
                0.072 - 0.072 * value,
                0.0,
                0.0,
                0.213 - 0.213 * value,
                0.715 - 0.715 * value,
                0.072 + 0.928 * value,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                0.0,
            ];
        }
        ColorMatrixKind::HueRotate(degrees) => {
            let angle = degrees.to_radians();
            let a1 = angle.cos();
            let a2 = angle.sin();
            matrix = [
                0.213 + 0.787 * a1 - 0.213 * a2,
                0.715 - 0.715 * a1 - 0.715 * a2,
                0.072 - 0.072 * a1 + 0.928 * a2,
                0.0,
                0.0,
                0.213 - 0.213 * a1 + 0.143 * a2,
                0.715 + 0.285 * a1 + 0.140 * a2,
                0.072 - 0.072 * a1 - 0.283 * a2,
                0.0,
                0.0,
                0.213 - 0.213 * a1 - 0.787 * a2,
                0.715 - 0.715 * a1 + 0.715 * a2,
                0.072 + 0.928 * a1 + 0.072 * a2,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                0.0,
            ];
        }
        ColorMatrixKind::LuminanceToAlpha => {
            matrix = [
                0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.2125,
                0.7154, 0.0721, 0.0, 0.0,
            ];
        }
    }
    let color_space =
        u32::from(ctx.primitive.color_interpolation() == ColorInterpolation::LinearRGB)
            | (u32::from(preserve_alpha) << 1)
            | (u32::from(ctx.input_is_linear) << 2)
            | (u32::from(matches!(ctx.input, SvgFilterInput::SourceAlpha)) << 3)
            | (u32::from(ctx.final_result) << 4);
    Ok(SvgOperation::ApplyColorMatrix {
        matrix,
        color_space,
        input: ctx.input,
        input_is_linear: ctx.input_is_linear,
        result_slot: ctx.result_slot,
        final_result: ctx.final_result,
        subregion,
    })
}

fn component_transfer_lut(function: &resvg::usvg::filter::TransferFunction) -> [u8; 256] {
    use resvg::usvg::filter::TransferFunction;

    if matches!(function, TransferFunction::Identity)
        || matches!(function, TransferFunction::Table(values) | TransferFunction::Discrete(values) if values.is_empty())
    {
        return std::array::from_fn(|value| value as u8);
    }

    std::array::from_fn(|value| {
        let c = value as f32 / 255.0;
        let mapped = match function {
            TransferFunction::Identity => c,
            TransferFunction::Table(values) => {
                let n = values.len() - 1;
                let k = (c * n as f32).floor() as usize;
                let k = std::cmp::min(k, n);
                if k == n {
                    values[k]
                } else {
                    let vk = values[k];
                    let vk1 = values[k + 1];
                    let k = k as f32;
                    let n = n as f32;
                    vk + (c - k / n) * n * (vk1 - vk)
                }
            }
            TransferFunction::Discrete(values) => {
                let n = values.len();
                let k = (c * n as f32).floor() as usize;
                values[std::cmp::min(k, n - 1)]
            }
            TransferFunction::Linear { slope, intercept } => slope * c + intercept,
            TransferFunction::Gamma {
                amplitude,
                exponent,
                offset,
            } => amplitude * c.powf(*exponent) + offset,
        };
        (mapped.clamp(0.0, 1.0) * 255.0) as u8
    })
}

fn turbulence_seed_tables(seed: i32) -> (Vec<u32>, Vec<[f64; 2]>) {
    const RAND_M: i64 = 2_147_483_647;
    const RAND_A: i64 = 16_807;
    const RAND_Q: i64 = 127_773;
    const RAND_R: i64 = 2_836;
    let random = |seed: i64| {
        let mut next = RAND_A * (seed % RAND_Q) - RAND_R * (seed / RAND_Q);
        if next <= 0 {
            next += RAND_M;
        }
        next
    };
    let mut seed = i64::from(seed);
    if seed <= 0 {
        seed = (-seed).rem_euclid(RAND_M - 1) + 1;
    }
    if seed > RAND_M - 1 {
        seed = RAND_M - 1;
    }
    let mut permutation = vec![0u32; 514];
    let mut gradients = vec![[0.0f64; 2]; 4 * 514];
    for channel in 0..4 {
        for index in 0..256 {
            permutation[index] = index as u32;
            for component in &mut gradients[channel * 514 + index] {
                seed = random(seed);
                let value = ((seed % 512) - 256) as f64 / 256.0;
                *component = value;
            }
            let grad = gradients[channel * 514 + index];
            let norm = (grad[0].powi(2) + grad[1].powi(2)).sqrt();
            gradients[channel * 514 + index][0] = grad[0] / norm;
            gradients[channel * 514 + index][1] = grad[1] / norm;
        }
    }
    for index in (1..256).rev() {
        let saved = permutation[index];
        seed = random(seed);
        let swap = (seed % 256) as usize;
        permutation[index] = permutation[swap];
        permutation[swap] = saved;
    }
    for index in 0..258 {
        permutation[256 + index] = permutation[index];
        for channel in 0..4 {
            gradients[channel * 514 + 256 + index] = gradients[channel * 514 + index];
        }
    }
    (permutation, gradients)
}

fn component_transfer_filter_operation(ctx: SvgFilterPrimitiveContext<'_>) -> Result<SvgOperation> {
    use resvg::usvg::filter::{ColorInterpolation, Kind};
    let Kind::ComponentTransfer(transfer) = ctx.primitive.kind() else {
        return Err(fail(
            "GPU SVG filter primitive is outside the supported component-transfer subset",
        ));
    };
    let subregion = filter_primitive_subregion(
        ctx.filter,
        ctx.primitive,
        ctx.transform,
        ctx.size[0],
        ctx.size[1],
    )?;
    let mut tables = [0u8; 1024];
    for (index, function) in [
        transfer.func_r(),
        transfer.func_g(),
        transfer.func_b(),
        transfer.func_a(),
    ]
    .into_iter()
    .enumerate()
    {
        let start = index * 256;
        tables[start..start + 256].copy_from_slice(&component_transfer_lut(function));
    }
    Ok(SvgOperation::ApplyComponentTransfer {
        tables: Box::new(tables),
        color_space: u32::from(
            ctx.primitive.color_interpolation() == ColorInterpolation::LinearRGB,
        ) | (u32::from(matches!(ctx.input, SvgFilterInput::SourceAlpha)) << 1)
            | (u32::from(ctx.input_is_linear) << 2)
            | (u32::from(ctx.final_result) << 3),
        input: ctx.input,
        input_is_linear: ctx.input_is_linear,
        result_slot: ctx.result_slot,
        final_result: ctx.final_result,
        subregion,
    })
}

fn is_supported_filter_graph(filter: &resvg::usvg::filter::Filter) -> bool {
    !filter.primitives().is_empty()
        && filter.primitives().len() <= MAX_FILTER_GRAPH_PRIMITIVES
        && filter
            .primitives()
            .iter()
            .all(|primitive| match primitive.kind() {
                resvg::usvg::filter::Kind::ColorMatrix(_)
                | resvg::usvg::filter::Kind::ComponentTransfer(_) => true,
                resvg::usvg::filter::Kind::Blend(blend) => matches!(
                    blend.mode(),
                    resvg::usvg::BlendMode::Normal
                        | resvg::usvg::BlendMode::Multiply
                        | resvg::usvg::BlendMode::Screen
                        | resvg::usvg::BlendMode::Overlay
                        | resvg::usvg::BlendMode::Darken
                        | resvg::usvg::BlendMode::Lighten
                        | resvg::usvg::BlendMode::ColorDodge
                        | resvg::usvg::BlendMode::ColorBurn
                        | resvg::usvg::BlendMode::Difference
                        | resvg::usvg::BlendMode::Exclusion
                        | resvg::usvg::BlendMode::HardLight
                        | resvg::usvg::BlendMode::SoftLight
                        | resvg::usvg::BlendMode::Hue
                        | resvg::usvg::BlendMode::Saturation
                        | resvg::usvg::BlendMode::Color
                        | resvg::usvg::BlendMode::Luminosity
                ),
                resvg::usvg::filter::Kind::Composite(composite) => matches!(
                    composite.operator(),
                    resvg::usvg::filter::CompositeOperator::Over
                        | resvg::usvg::filter::CompositeOperator::In
                        | resvg::usvg::filter::CompositeOperator::Out
                        | resvg::usvg::filter::CompositeOperator::Atop
                        | resvg::usvg::filter::CompositeOperator::Xor
                        | resvg::usvg::filter::CompositeOperator::Arithmetic { .. }
                ),
                resvg::usvg::filter::Kind::Merge(merge) => {
                    !merge.inputs().is_empty()
                        && merge.inputs().len() <= MAX_FILTER_GRAPH_PRIMITIVES
                }
                resvg::usvg::filter::Kind::Offset(_) => true,
                resvg::usvg::filter::Kind::GaussianBlur(_) => true,
                resvg::usvg::filter::Kind::DropShadow(_) => true,
                resvg::usvg::filter::Kind::Morphology(_) => true,
                resvg::usvg::filter::Kind::DisplacementMap(_) => true,
                resvg::usvg::filter::Kind::Turbulence(_) => true,
                resvg::usvg::filter::Kind::Tile(_) => true,
                resvg::usvg::filter::Kind::DiffuseLighting(_) => true,
                resvg::usvg::filter::Kind::SpecularLighting(_) => true,
                resvg::usvg::filter::Kind::ConvolveMatrix(matrix) => {
                    let columns = matrix.matrix().columns();
                    let rows = matrix.matrix().rows();
                    let coefficients = matrix.matrix().data().len();
                    columns != 0
                        && rows != 0
                        && coefficients != 0
                        && coefficients <= MAX_CONVOLVE_COEFFICIENTS
                        && coefficients == (columns as usize).saturating_mul(rows as usize)
                        && matrix.matrix().data().iter().all(|value| value.is_finite())
                        && matrix.divisor().get().is_finite()
                        && matrix.bias().is_finite()
                }
                _ => false,
            })
}

fn append_filter_graph_operations(
    filter: &resvg::usvg::filter::Filter,
    transform: resvg::tiny_skia::Transform,
    width: u32,
    height: u32,
    operations: &mut Vec<SvgOperation>,
) -> Result<()> {
    use resvg::usvg::filter::{Input, Kind};

    if !is_supported_filter_graph(filter) {
        return Err(fail(
            "GPU SVG filter graph contains an unsupported primitive or exceeds its bounded operator limits",
        ));
    }
    let primitives = filter.primitives();
    operations.push(SvgOperation::BeginFilterGraph {
        result_count: primitives.len(),
    });
    let mut named_results = Vec::<(String, usize, bool)>::new();
    let mut result_regions = Vec::<[u32; 4]>::new();
    let mut convolution_sample_work = 0u64;
    let mut displacement_sample_work = 0u64;
    let mut turbulence_sample_work = 0u64;
    for (result_slot, primitive) in primitives.iter().enumerate() {
        let (input, input_is_linear) = match primitive.kind() {
            Kind::ColorMatrix(matrix) => match matrix.input() {
                Input::SourceGraphic => (SvgFilterInput::SourceGraphic, false),
                Input::SourceAlpha => (SvgFilterInput::SourceAlpha, false),
                Input::Reference(name) => named_results
                    .iter()
                    .rev()
                    .find(|(result_name, _, _)| result_name == name)
                    .map(|(_, slot, is_linear)| (SvgFilterInput::Result(*slot), *is_linear))
                    .unwrap_or((SvgFilterInput::SourceGraphic, false)),
            },
            Kind::ComponentTransfer(transfer) => match transfer.input() {
                Input::SourceGraphic => (SvgFilterInput::SourceGraphic, false),
                Input::SourceAlpha => (SvgFilterInput::SourceAlpha, false),
                Input::Reference(name) => named_results
                    .iter()
                    .rev()
                    .find(|(result_name, _, _)| result_name == name)
                    .map(|(_, slot, is_linear)| (SvgFilterInput::Result(*slot), *is_linear))
                    .unwrap_or((SvgFilterInput::SourceGraphic, false)),
            },
            Kind::Blend(blend) => resolve_filter_input(blend.input1(), &named_results),
            Kind::Composite(composite) => resolve_filter_input(composite.input1(), &named_results),
            Kind::Merge(merge) => merge
                .inputs()
                .first()
                .map(|input| resolve_filter_input(input, &named_results))
                .unwrap_or((SvgFilterInput::SourceGraphic, false)),
            Kind::Offset(offset) => resolve_filter_input(offset.input(), &named_results),
            Kind::GaussianBlur(blur) => resolve_filter_input(blur.input(), &named_results),
            Kind::DropShadow(shadow) => resolve_filter_input(shadow.input(), &named_results),
            Kind::Morphology(morphology) => {
                resolve_filter_input(morphology.input(), &named_results)
            }
            Kind::ConvolveMatrix(matrix) => resolve_filter_input(matrix.input(), &named_results),
            Kind::DisplacementMap(map) => resolve_filter_input(map.input1(), &named_results),
            Kind::Turbulence(_) => (SvgFilterInput::SourceGraphic, false),
            Kind::Tile(tile) => resolve_filter_input(tile.input(), &named_results),
            Kind::DiffuseLighting(lighting) => {
                resolve_filter_input(lighting.input(), &named_results)
            }
            Kind::SpecularLighting(lighting) => {
                resolve_filter_input(lighting.input(), &named_results)
            }
            _ => unreachable!("filter graph kind was validated"),
        };
        let output_is_linear =
            primitive.color_interpolation() == resvg::usvg::filter::ColorInterpolation::LinearRGB;
        let final_result = result_slot + 1 == primitives.len();
        let operation = match primitive.kind() {
            Kind::ColorMatrix(_) => color_matrix_filter_operation(SvgFilterPrimitiveContext {
                filter,
                primitive,
                transform,
                size: [width, height],
                input,
                input_is_linear,
                result_slot,
                final_result,
            })?,
            Kind::ComponentTransfer(_) => {
                component_transfer_filter_operation(SvgFilterPrimitiveContext {
                    filter,
                    primitive,
                    transform,
                    size: [width, height],
                    input,
                    input_is_linear,
                    result_slot,
                    final_result,
                })?
            }
            Kind::Blend(blend) => {
                let (input1, input1_is_linear) =
                    resolve_filter_input(blend.input1(), &named_results);
                let (input2, input2_is_linear) =
                    resolve_filter_input(blend.input2(), &named_results);
                let mode = match blend.mode() {
                    resvg::usvg::BlendMode::Normal => 0,
                    resvg::usvg::BlendMode::Multiply => 5,
                    resvg::usvg::BlendMode::Screen => 6,
                    resvg::usvg::BlendMode::Overlay => 8,
                    resvg::usvg::BlendMode::Darken => 9,
                    resvg::usvg::BlendMode::Lighten => 10,
                    resvg::usvg::BlendMode::Difference => 11,
                    resvg::usvg::BlendMode::Exclusion => 12,
                    resvg::usvg::BlendMode::HardLight => 13,
                    resvg::usvg::BlendMode::ColorDodge => 15,
                    resvg::usvg::BlendMode::ColorBurn => 16,
                    resvg::usvg::BlendMode::SoftLight => 17,
                    resvg::usvg::BlendMode::Hue => 18,
                    resvg::usvg::BlendMode::Saturation => 19,
                    resvg::usvg::BlendMode::Color => 20,
                    resvg::usvg::BlendMode::Luminosity => 21,
                };
                let subregion =
                    filter_primitive_subregion(filter, primitive, transform, width, height)?;
                SvgOperation::ApplyByteComposite {
                    input1,
                    input2,
                    input1_is_linear,
                    input2_is_linear,
                    color_space: u32::from(output_is_linear)
                        | (u32::from(input1_is_linear) << 1)
                        | (u32::from(input2_is_linear) << 2)
                        | (u32::from(final_result) << 3),
                    mode,
                    arithmetic: [0.0; 4],
                    result_slot,
                    subregion,
                }
            }
            Kind::Composite(composite) => {
                let (input1, input1_is_linear) =
                    resolve_filter_input(composite.input1(), &named_results);
                let (input2, input2_is_linear) =
                    resolve_filter_input(composite.input2(), &named_results);
                let mode = match composite.operator() {
                    resvg::usvg::filter::CompositeOperator::Over => 0,
                    resvg::usvg::filter::CompositeOperator::In => 1,
                    resvg::usvg::filter::CompositeOperator::Out => 2,
                    resvg::usvg::filter::CompositeOperator::Atop => 3,
                    resvg::usvg::filter::CompositeOperator::Xor => 4,
                    resvg::usvg::filter::CompositeOperator::Arithmetic { .. } => 7,
                };
                let arithmetic = match composite.operator() {
                    resvg::usvg::filter::CompositeOperator::Arithmetic { k1, k2, k3, k4 } => {
                        [k1, k2, k3, k4]
                    }
                    _ => [0.0; 4],
                };
                let subregion =
                    filter_primitive_subregion(filter, primitive, transform, width, height)?;
                SvgOperation::ApplyByteComposite {
                    input1,
                    input2,
                    input1_is_linear,
                    input2_is_linear,
                    color_space: u32::from(output_is_linear)
                        | (u32::from(input1_is_linear) << 1)
                        | (u32::from(input2_is_linear) << 2)
                        | (u32::from(final_result) << 3),
                    mode,
                    arithmetic,
                    result_slot,
                    subregion,
                }
            }
            Kind::Merge(merge) => {
                let inputs = merge
                    .inputs()
                    .iter()
                    .map(|input| resolve_filter_input(input, &named_results))
                    .collect::<Vec<_>>();
                let subregion =
                    filter_primitive_subregion(filter, primitive, transform, width, height)?;
                SvgOperation::ApplyByteMerge {
                    inputs,
                    color_space: u32::from(output_is_linear) | (u32::from(final_result) << 1),
                    result_slot,
                    final_result,
                    subregion,
                }
            }
            Kind::Offset(offset) => {
                let (input, input_is_linear) = resolve_filter_input(offset.input(), &named_results);
                let input_region = match offset.input() {
                    Input::Reference(name) => named_results
                        .iter()
                        .rev()
                        .find(|(result_name, _, _)| result_name == name)
                        .and_then(|(_, slot, _)| result_regions.get(*slot).copied())
                        .unwrap_or([0, 0, width, height]),
                    Input::SourceGraphic | Input::SourceAlpha => [0, 0, width, height],
                };
                let (sx, sy) = transform.get_scale();
                let offset = [(offset.dx() * sx) as i32, (offset.dy() * sy) as i32];
                SvgOperation::ApplyByteOffset {
                    input,
                    input_is_linear,
                    color_space: u32::from(input_is_linear)
                        | (u32::from(input_is_linear) << 1)
                        | (u32::from(input_is_linear) << 2)
                        | (u32::from(final_result) << 3),
                    offset,
                    input_region,
                    result_slot,
                }
            }
            Kind::GaussianBlur(blur) => {
                let (sx, sy) = transform.get_scale();
                let mut sigma_x = blur.std_dev_x().get() * sx;
                let mut sigma_y = blur.std_dev_y().get() * sy;
                if sigma_x < 0.05 {
                    sigma_x = 0.0;
                }
                if sigma_y < 0.05 {
                    sigma_y = 0.0;
                }
                let (input, input_is_linear) = resolve_filter_input(blur.input(), &named_results);
                let no_blur = sigma_x == 0.0 && sigma_y == 0.0;
                let use_box_blur = sigma_x >= 2.0 || sigma_y >= 2.0;
                let radii = if use_box_blur {
                    gaussian_box_radii(sigma_x, sigma_y)?
                } else {
                    [[0; 2]; 5]
                };
                let subregion =
                    filter_primitive_subregion(filter, primitive, transform, width, height)?;
                let iir = if !use_box_blur && !no_blur {
                    Some(gaussian_iir_parameters(sigma_x, sigma_y)?)
                } else {
                    None
                };
                SvgOperation::ApplyGaussianBoxBlur {
                    input,
                    input_is_linear,
                    color_space: u32::from(if no_blur {
                        input_is_linear
                    } else {
                        output_is_linear
                    }) | (u32::from(input_is_linear) << 1)
                        | (u32::from(matches!(input, SvgFilterInput::SourceAlpha)) << 2)
                        | (u32::from(final_result) << 3),
                    radii,
                    iir,
                    iir_enabled_axes: [sigma_x > 0.0, sigma_y > 0.0],
                    result_slot,
                    final_result,
                    subregion,
                }
            }
            Kind::DropShadow(shadow) => {
                let (sx, sy) = transform.get_scale();
                let mut sigma_x = shadow.std_dev_x().get() * sx;
                let mut sigma_y = shadow.std_dev_y().get() * sy;
                if sigma_x < 0.05 {
                    sigma_x = 0.0;
                }
                if sigma_y < 0.05 {
                    sigma_y = 0.0;
                }
                let (input, input_is_linear) = resolve_filter_input(shadow.input(), &named_results);
                let no_blur = sigma_x == 0.0 && sigma_y == 0.0;
                let use_box_blur = sigma_x >= 2.0 || sigma_y >= 2.0;
                let iir = if !use_box_blur && !no_blur {
                    Some(gaussian_iir_parameters(sigma_x, sigma_y)?)
                } else {
                    None
                };
                let radii = if use_box_blur {
                    gaussian_box_radii(sigma_x, sigma_y)?
                } else {
                    [[0; 2]; 5]
                };
                operations.push(SvgOperation::ApplyGaussianBoxBlur {
                    input,
                    input_is_linear,
                    color_space: u32::from(output_is_linear)
                        | (u32::from(input_is_linear) << 1)
                        | (u32::from(matches!(input, SvgFilterInput::SourceAlpha)) << 2),
                    radii,
                    iir,
                    iir_enabled_axes: [sigma_x > 0.0, sigma_y > 0.0],
                    result_slot,
                    final_result: false,
                    subregion: [0, 0, width, height],
                });
                let dx = shadow.dx() * sx;
                let dy = shadow.dy() * sy;
                if !dx.is_finite() || !dy.is_finite() {
                    return Err(fail("GPU SVG drop-shadow offset is invalid"));
                }
                let color = shadow.color();
                SvgOperation::ApplyDropShadowComposite {
                    input,
                    input_is_linear,
                    color_space: u32::from(output_is_linear)
                        | (u32::from(input_is_linear) << 1)
                        | (u32::from(matches!(input, SvgFilterInput::SourceAlpha)) << 2)
                        | (u32::from(final_result) << 3),
                    offset: [dx as i32, dy as i32],
                    color: [
                        u32::from(color.red),
                        u32::from(color.green),
                        u32::from(color.blue),
                        u32::from(shadow.opacity().to_u8()),
                    ],
                    result_slot,
                    subregion: filter_primitive_subregion(
                        filter, primitive, transform, width, height,
                    )?,
                }
            }
            Kind::Morphology(morphology) => {
                let (sx, sy) = transform.get_scale();
                let rx = morphology.radius_x().get() * sx;
                let ry = morphology.radius_y().get() * sy;
                if !rx.is_finite() || !ry.is_finite() {
                    return Err(fail("GPU SVG morphology radius is invalid"));
                }
                let clear = !(rx > 0.0 && ry > 0.0);
                let columns = if clear {
                    0
                } else {
                    (rx.ceil() as u32).saturating_mul(2).min(width)
                };
                let rows = if clear {
                    0
                } else {
                    (ry.ceil() as u32).saturating_mul(2).min(height)
                };
                let work = u64::from(width)
                    .checked_mul(u64::from(height))
                    .and_then(|pixels| {
                        pixels.checked_mul(u64::from(columns).checked_add(u64::from(rows))?)
                    })
                    .ok_or_else(|| fail("GPU SVG morphology work estimate overflow"))?;
                if work > MAX_MORPHOLOGY_SAMPLE_WORK {
                    return Err(fail(
                        "GPU SVG morphology exceeds its bounded sample-work budget",
                    ));
                }
                let mode = match morphology.operator() {
                    resvg::usvg::filter::MorphologyOperator::Dilate => 0,
                    resvg::usvg::filter::MorphologyOperator::Erode => 1,
                };
                SvgOperation::ApplyMorphology {
                    input,
                    input_is_linear,
                    color_space: u32::from(output_is_linear)
                        | (u32::from(input_is_linear) << 1)
                        | (u32::from(matches!(input, SvgFilterInput::SourceAlpha)) << 2)
                        | (u32::from(final_result) << 3)
                        | (u32::from(clear) << 4),
                    window: [columns, rows, columns / 2, rows / 2],
                    mode,
                    result_slot,
                    final_result,
                    subregion: filter_primitive_subregion(
                        filter, primitive, transform, width, height,
                    )?,
                }
            }
            Kind::ConvolveMatrix(matrix) => {
                let kernel = [
                    matrix.matrix().columns(),
                    matrix.matrix().rows(),
                    matrix.matrix().target_x(),
                    matrix.matrix().target_y(),
                ];
                let samples = u64::from(width)
                    .checked_mul(u64::from(height))
                    .and_then(|pixels| {
                        pixels.checked_mul(u64::from(kernel[0]).checked_mul(u64::from(kernel[1]))?)
                    })
                    .ok_or_else(|| fail("GPU SVG convolution work estimate overflow"))?;
                if matrix.matrix().data().len()
                    != (kernel[0] as usize).saturating_mul(kernel[1] as usize)
                    || samples > MAX_CONVOLVE_SAMPLE_WORK
                {
                    return Err(fail(
                        "GPU SVG convolution exceeds its bounded sample-work budget",
                    ));
                }
                convolution_sample_work = convolution_sample_work
                    .checked_add(samples)
                    .ok_or_else(|| fail("GPU SVG convolution work estimate overflow"))?;
                if convolution_sample_work > MAX_CONVOLVE_SAMPLE_WORK {
                    return Err(fail(
                        "GPU SVG convolution graph exceeds its bounded sample-work budget",
                    ));
                }
                SvgOperation::ApplyConvolveMatrix {
                    input,
                    input_is_linear,
                    target_is_linear: output_is_linear,
                    final_result,
                    preserve_alpha: matrix.preserve_alpha(),
                    source_alpha: matches!(input, SvgFilterInput::SourceAlpha),
                    coefficients: matrix.matrix().data().to_vec(),
                    kernel,
                    edge_mode: match matrix.edge_mode() {
                        resvg::usvg::filter::EdgeMode::None => 0,
                        resvg::usvg::filter::EdgeMode::Duplicate => 1,
                        resvg::usvg::filter::EdgeMode::Wrap => 2,
                    },
                    divisor: matrix.divisor().get(),
                    bias: matrix.bias(),
                    result_slot,
                    subregion: filter_primitive_subregion(
                        filter, primitive, transform, width, height,
                    )?,
                }
            }
            Kind::DisplacementMap(map) => {
                let (sx, sy) = transform.get_scale();
                let scale = map.scale();
                if !sx.is_finite() || !sy.is_finite() || !scale.is_finite() {
                    return Err(fail("GPU SVG displacement-map scale is invalid"));
                }
                let scaled_x = scale * sx;
                let scaled_y = scale * sy;
                if !scaled_x.is_finite() || !scaled_y.is_finite() {
                    return Err(fail("GPU SVG displacement-map scale exceeds finite bounds"));
                }
                let samples = u64::from(width)
                    .checked_mul(u64::from(height))
                    .and_then(|pixels| pixels.checked_mul(2))
                    .ok_or_else(|| fail("GPU SVG displacement-map work estimate overflow"))?;
                displacement_sample_work = displacement_sample_work
                    .checked_add(samples)
                    .ok_or_else(|| fail("GPU SVG displacement-map work estimate overflow"))?;
                if displacement_sample_work > MAX_DISPLACEMENT_SAMPLE_WORK {
                    return Err(fail(
                        "GPU SVG displacement-map graph exceeds its bounded sample-work budget",
                    ));
                }
                let (map_input, map_is_linear) = resolve_filter_input(map.input2(), &named_results);
                SvgOperation::ApplyDisplacementMap {
                    input,
                    map: map_input,
                    input_is_linear,
                    map_is_linear,
                    target_is_linear: output_is_linear,
                    final_result,
                    input_source_alpha: matches!(input, SvgFilterInput::SourceAlpha),
                    map_source_alpha: matches!(map_input, SvgFilterInput::SourceAlpha),
                    channels: [
                        match map.x_channel_selector() {
                            resvg::usvg::filter::ColorChannel::R => 0,
                            resvg::usvg::filter::ColorChannel::G => 1,
                            resvg::usvg::filter::ColorChannel::B => 2,
                            resvg::usvg::filter::ColorChannel::A => 3,
                        },
                        match map.y_channel_selector() {
                            resvg::usvg::filter::ColorChannel::R => 0,
                            resvg::usvg::filter::ColorChannel::G => 1,
                            resvg::usvg::filter::ColorChannel::B => 2,
                            resvg::usvg::filter::ColorChannel::A => 3,
                        },
                    ],
                    // Pinned resvg first applies scale_coordinates(scale,scale,ts)
                    // and then multiplies the offset by the authored scale again.
                    scales: [scaled_x, scaled_y, scale],
                    result_slot,
                    subregion: filter_primitive_subregion(
                        filter, primitive, transform, width, height,
                    )?,
                }
            }
            Kind::Turbulence(turbulence) => {
                let (sx, sy) = transform.get_scale();
                if !sx.is_finite() || !sy.is_finite() || sx == 0.0 || sy == 0.0 {
                    return Err(fail("GPU SVG turbulence transform scale is invalid"));
                }
                let canvas = resvg::tiny_skia::IntRect::from_xywh(0, 0, width, height)
                    .ok_or_else(|| fail("GPU SVG turbulence canvas bounds are invalid"))?;
                let raw_region = filter
                    .rect()
                    .transform(transform)
                    .ok_or_else(|| fail("GPU SVG turbulence region transform is invalid"))?
                    .to_int_rect();
                // Resvg fits the transformed filter region to the source pixmap
                // before evaluating turbulence. Stitch dimensions and coordinate
                // origin must use that fitted region as well.
                let region = raw_region.intersect(&canvas).ok_or_else(|| {
                    fail("GPU SVG turbulence region does not intersect its canvas")
                })?;
                let origin_x = region.left() as f64 - transform.tx as f64;
                let origin_y = region.top() as f64 - transform.ty as f64;
                let canvas_width = f64::from(region.width());
                let canvas_height = f64::from(region.height());
                let mut freq_x = f64::from(turbulence.base_frequency_x().get());
                let mut freq_y = f64::from(turbulence.base_frequency_y().get());
                let stitch = turbulence.stitch_tiles();
                if stitch {
                    use resvg::usvg::ApproxZeroUlps;
                    if !freq_x.approx_zero_ulps(4) {
                        let low = (canvas_width * freq_x).floor() / canvas_width;
                        let high = (canvas_width * freq_x).ceil() / canvas_width;
                        freq_x = if freq_x / low < high / freq_x {
                            low
                        } else {
                            high
                        };
                    }
                    if !freq_y.approx_zero_ulps(4) {
                        let low = (canvas_height * freq_y).floor() / canvas_height;
                        let high = (canvas_height * freq_y).ceil() / canvas_height;
                        freq_y = if freq_y / low < high / freq_y {
                            low
                        } else {
                            high
                        };
                    }
                }
                let octaves = turbulence.num_octaves();
                if !turbulence_coordinate_range_fits_i32(
                    origin_x,
                    f64::from(sx),
                    freq_x,
                    width,
                    octaves,
                    stitch,
                ) || !turbulence_coordinate_range_fits_i32(
                    origin_y,
                    f64::from(sy),
                    freq_y,
                    height,
                    octaves,
                    stitch,
                ) {
                    return Err(fail(
                        "GPU SVG turbulence coordinates exceed the safe lattice-index range",
                    ));
                }
                let work = u64::from(width)
                    .checked_mul(u64::from(height))
                    .and_then(|pixels| pixels.checked_mul(u64::from(octaves)))
                    .and_then(|samples| samples.checked_mul(4))
                    .ok_or_else(|| fail("GPU SVG turbulence work estimate overflow"))?;
                turbulence_sample_work = turbulence_sample_work
                    .checked_add(work)
                    .ok_or_else(|| fail("GPU SVG turbulence work estimate overflow"))?;
                if turbulence_sample_work > MAX_TURBULENCE_SAMPLE_WORK {
                    return Err(fail(
                        "GPU SVG turbulence graph exceeds its bounded sample-work budget",
                    ));
                }
                let (permutation, gradients) = turbulence_seed_tables(turbulence.seed());
                SvgOperation::ApplyTurbulence {
                    permutation,
                    gradients,
                    values: [freq_x, freq_y, f64::from(sx), f64::from(sy)],
                    offsets: [origin_x, origin_y, canvas_width, canvas_height],
                    config: [
                        octaves,
                        u32::from(
                            turbulence.kind() == resvg::usvg::filter::TurbulenceKind::FractalNoise,
                        ),
                        u32::from(stitch),
                    ],
                    color_space: u32::from(output_is_linear) | (u32::from(final_result) << 1),
                    result_slot,
                    subregion: filter_primitive_subregion(
                        filter, primitive, transform, width, height,
                    )?,
                }
            }
            Kind::Tile(tile) => {
                let (input, _) = resolve_filter_input(tile.input(), &named_results);
                let input_region = match tile.input() {
                    Input::Reference(name) => named_results
                        .iter()
                        .rev()
                        .find(|(result_name, _, _)| result_name == name)
                        .and_then(|(_, slot, _)| result_regions.get(*slot).copied())
                        .unwrap_or([0, 0, width, height]),
                    Input::SourceGraphic | Input::SourceAlpha => [0, 0, width, height],
                };
                let subregion =
                    filter_primitive_subregion(filter, primitive, transform, width, height)?;
                SvgOperation::ApplyByteComposite {
                    input1: input,
                    input2: input,
                    // apply_tile copies the input image into a repeated pattern
                    // without calling Image::into_color_space. Its output is
                    // then tagged SRGB, so preserve the source bytes verbatim.
                    input1_is_linear: false,
                    input2_is_linear: false,
                    // Resvg's Tile result is always tagged SRGB, independent of
                    // the primitive's color-interpolation-filters value.
                    color_space: 0,
                    mode: 22,
                    arithmetic: input_region.map(|value| value as f32),
                    result_slot,
                    subregion,
                }
            }
            Kind::DiffuseLighting(lighting) => {
                let (input, _) = resolve_filter_input(lighting.input(), &named_results);
                let (light_kind, light) = svg_lighting_source_parameters(
                    lighting.light_source(),
                    filter,
                    transform,
                    width,
                    height,
                )?;
                let surface = [
                    lighting.surface_scale(),
                    lighting.diffuse_constant(),
                    0.0,
                    1.0,
                ];
                if surface
                    .iter()
                    .chain(light.iter())
                    .any(|value| !value.is_finite())
                {
                    return Err(fail("GPU SVG diffuse-lighting parameters are invalid"));
                }
                let color = lighting.lighting_color();
                SvgOperation::ApplyDistantLighting {
                    input,
                    mode: 0,
                    surface,
                    light_kind,
                    light,
                    color: [
                        u32::from(color.red),
                        u32::from(color.green),
                        u32::from(color.blue),
                    ],
                    color_space: u32::from(output_is_linear) | (u32::from(final_result) << 2),
                    result_slot,
                    subregion: filter_primitive_subregion(
                        filter, primitive, transform, width, height,
                    )?,
                }
            }
            Kind::SpecularLighting(lighting) => {
                let (input, _) = resolve_filter_input(lighting.input(), &named_results);
                let (light_kind, light) = svg_lighting_source_parameters(
                    lighting.light_source(),
                    filter,
                    transform,
                    width,
                    height,
                )?;
                let surface = [
                    lighting.surface_scale(),
                    0.0,
                    lighting.specular_constant(),
                    lighting.specular_exponent(),
                ];
                if surface
                    .iter()
                    .chain(light.iter())
                    .any(|value| !value.is_finite())
                {
                    return Err(fail("GPU SVG specular-lighting parameters are invalid"));
                }
                let color = lighting.lighting_color();
                SvgOperation::ApplyDistantLighting {
                    input,
                    mode: 1,
                    surface,
                    light_kind,
                    light,
                    color: [
                        u32::from(color.red),
                        u32::from(color.green),
                        u32::from(color.blue),
                    ],
                    color_space: u32::from(output_is_linear) | (u32::from(final_result) << 2),
                    result_slot,
                    subregion: filter_primitive_subregion(
                        filter, primitive, transform, width, height,
                    )?,
                }
            }
            _ => unreachable!("filter graph kind was validated"),
        };
        let result_is_linear = match &operation {
            SvgOperation::ApplyByteComposite { mode: 22, .. } => false,
            SvgOperation::ApplyByteOffset {
                input_is_linear, ..
            } => *input_is_linear,
            SvgOperation::ApplyGaussianBoxBlur { color_space, .. } => color_space & 1 != 0,
            SvgOperation::ApplyMorphology { color_space, .. } => color_space & 1 != 0,
            _ => output_is_linear,
        };
        let result_region = match &operation {
            SvgOperation::ApplyByteOffset { input_region, .. } => *input_region,
            _ => filter_primitive_subregion(filter, primitive, transform, width, height)?,
        };
        operations.push(operation);
        if operations.len() > MAX_PATH_OPERATIONS {
            return Err(fail("SVG filter operations exceed the document limit"));
        }
        named_results.push((
            primitive.result().to_string(),
            result_slot,
            result_is_linear,
        ));
        result_regions.push(result_region);
    }
    operations.push(SvgOperation::EndFilterGraph {
        last_result: primitives.len() - 1,
    });
    if operations.len() > MAX_PATH_OPERATIONS {
        return Err(fail("SVG filter operations exceed the document limit"));
    }
    Ok(())
}

fn solid_paint(
    paint: &resvg::usvg::Paint,
    opacity: f32,
    root_transform: resvg::tiny_skia::Transform,
) -> Result<SvgSolidPaint> {
    match paint {
        resvg::usvg::Paint::Color(color) => Ok(SvgSolidPaint {
            srgb: [color.red, color.green, color.blue],
            opacity,
            pdf_rgba: None,
            pdf_axial: None,
            gradient: None,
            pattern: None,
        }),
        resvg::usvg::Paint::LinearGradient(gradient) => {
            let coordinates = [gradient.x1(), gradient.y1(), gradient.x2(), gradient.y2()];
            let transform = gradient.transform().post_concat(root_transform);
            let inverse = linear_canvas_to_unit(transform, coordinates)
                .ok_or_else(|| fail("SVG linear gradient transform is not invertible"))?;
            let spread = match gradient.spread_method() {
                resvg::usvg::SpreadMethod::Pad => 0,
                resvg::usvg::SpreadMethod::Repeat => 1,
                resvg::usvg::SpreadMethod::Reflect => 2,
            };
            let stops = gradient
                .stops()
                .iter()
                .map(|stop| {
                    let color = stop.color();
                    [
                        stop.offset().get(),
                        f32::from(color.red) / 255.0,
                        f32::from(color.green) / 255.0,
                        f32::from(color.blue) / 255.0,
                        stop.opacity().get(),
                    ]
                })
                .collect::<Vec<_>>();
            if stops.len() < 2 || stops.len() > 256 {
                return Err(fail(
                    "SVG linear gradient stop count is outside supported bounds",
                ));
            }
            Ok(SvgSolidPaint {
                srgb: [0, 0, 0],
                opacity,
                pdf_rgba: None,
                pdf_axial: None,
                gradient: Some(SvgGradient::Linear(SvgLinearGradient {
                    coordinates,
                    inverse,
                    spread,
                    stops,
                })),
                pattern: None,
            })
        }
        resvg::usvg::Paint::RadialGradient(gradient) => {
            let center = [gradient.cx(), gradient.cy()];
            let radius = gradient.r().get();
            let focus = [gradient.fx(), gradient.fy()];
            let focal_radius = gradient.fr().get();
            let transform = gradient.transform().post_concat(root_transform);
            let (inverse, radial_mode, radial_scale, radial_bias) = if focus == center
                && focal_radius == 0.0
            {
                (
                    radial_canvas_to_unit(transform, center, radius)
                        .ok_or_else(|| fail("SVG radial gradient transform is not invertible"))?,
                    0,
                    1.0,
                    0.0,
                )
            } else {
                focal_radial_canvas_to_unit(transform, focus, focal_radius, center, radius)
                    .ok_or_else(|| fail("SVG focal radial gradient is degenerate"))?
            };
            let spread = match gradient.spread_method() {
                resvg::usvg::SpreadMethod::Pad => 0,
                resvg::usvg::SpreadMethod::Repeat => 1,
                resvg::usvg::SpreadMethod::Reflect => 2,
            };
            let stops = gradient
                .stops()
                .iter()
                .map(|stop| {
                    let color = stop.color();
                    [
                        stop.offset().get(),
                        f32::from(color.red) / 255.0,
                        f32::from(color.green) / 255.0,
                        f32::from(color.blue) / 255.0,
                        stop.opacity().get(),
                    ]
                })
                .collect::<Vec<_>>();
            if stops.len() < 2 || stops.len() > 256 {
                return Err(fail(
                    "SVG radial gradient stop count is outside supported bounds",
                ));
            }
            Ok(SvgSolidPaint {
                srgb: [0, 0, 0],
                opacity,
                pdf_rgba: None,
                pdf_axial: None,
                gradient: Some(SvgGradient::Radial(SvgRadialGradient {
                    center,
                    radius,
                    inverse,
                    spread,
                    radial_mode,
                    radial_scale,
                    radial_bias,
                    stops,
                })),
                pattern: None,
            })
        }
        resvg::usvg::Paint::Pattern(_) => Err(fail("SVG patterns are not supported yet")),
    }
}

/// Builds the same expanded stroke path used by TinySkia's painter: dash the
/// source geometry in local coordinates first, then expand the stroke and
/// apply the path's canvas transform.
fn outlined_stroke_path(
    path: &resvg::tiny_skia::Path,
    stroke: &resvg::usvg::Stroke,
    transform: resvg::tiny_skia::Transform,
) -> Result<resvg::tiny_skia::Path> {
    let tiny_stroke = stroke.to_tiny_skia();
    let resolution_scale = resvg::tiny_skia::PathStroker::compute_resolution_scale(&transform);
    let dashed_path = if let Some(dash) = &tiny_stroke.dash {
        path.dash(dash, resolution_scale)
            .ok_or_else(|| fail("SVG stroke dash expansion failed"))?
    } else {
        path.clone()
    };
    dashed_path
        .stroke(&tiny_stroke, resolution_scale)
        .and_then(|path| path.transform(transform))
        .ok_or_else(|| fail("SVG stroke cannot be expanded"))
}

fn apply_hairline_opacity_scale(paint: &mut SvgSolidPaint, opacity_scale: f32) {
    if paint.pdf_rgba.is_none()
        && paint.pdf_axial.is_none()
        && paint.gradient.is_none()
        && paint.pattern.is_none()
    {
        // Resvg converts an ordinary solid stroke opacity to an 8-bit color
        // before TinySkia applies its hairline width scale to that color.
        let alpha = (paint.opacity.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8;
        paint.opacity = f32::from(alpha) / 255.0 * opacity_scale;
    } else {
        // Keep the established gradient, pattern, and PDF float-paint paths.
        paint.opacity *= opacity_scale;
    }
    if let Some(rgba) = paint.pdf_rgba.as_mut() {
        rgba[3] *= opacity_scale;
    }
}

fn opacity_scale_for_hairline(
    stroke: &resvg::usvg::Stroke,
    transform: resvg::tiny_skia::Transform,
) -> Option<f32> {
    let width = stroke.width().get();
    let fast_len = |x: f32, y: f32| x.abs().max(y.abs()) + x.abs().min(y.abs()) * 0.5;
    let scale = if width == 0.0 {
        256
    } else {
        let len_x = fast_len(transform.sx * width, transform.ky * width);
        let len_y = fast_len(transform.kx * width, transform.sy * width);
        if !len_x.is_finite() || !len_y.is_finite() || len_x > 1.0 || len_y > 1.0 {
            return None;
        }
        (((len_x + len_y) * 0.5 * 256.0) as i32).clamp(0, 256)
    };
    let opacity = ((255 * scale) >> 8) as f32 / 255.0;
    (opacity > 0.0).then_some(opacity)
}

type PreparedHairlineSegments = Vec<(resvg::tiny_skia::Path, [i32; 4])>;

fn prepare_hairline_segments(
    path: &resvg::tiny_skia::Path,
    stroke: &resvg::usvg::Stroke,
    transform: resvg::tiny_skia::Transform,
    canvas_size: [u32; 2],
) -> Option<(PreparedHairlineSegments, f32)> {
    use resvg::tiny_skia::PathSegment::{CubicTo, LineTo, MoveTo};
    let tiny_stroke = stroke.to_tiny_skia();
    let source = if let Some(dash) = &tiny_stroke.dash {
        path.dash(
            dash,
            resvg::tiny_skia::PathStroker::compute_resolution_scale(&transform),
        )?
    } else {
        path.clone()
    };
    let source_segments = source.segments().collect::<Vec<_>>();
    let map = |point: resvg::tiny_skia::Point| {
        resvg::tiny_skia::Point::from_xy(
            transform.sx * point.x + transform.kx * point.y + transform.tx,
            transform.ky * point.x + transform.sy * point.y + transform.ty,
        )
    };
    let fixed = |value: f32| -> Option<i32> {
        let scaled = value * 64.0;
        (scaled.is_finite() && scaled >= i32::MIN as f32 && scaled <= i32::MAX as f32)
            .then_some(scaled as i32)
    };
    // Port of tiny-skia 0.12's line_clipper::intersect (BSD-licensed). The
    // reference clips in float space, first to its Fixed-safe rectangle and
    // then to a one-pixel outset of the active canvas, before FDot6 rounding.
    fn clip_segment(
        source: [resvg::tiny_skia::Point; 2],
        rect: resvg::tiny_skia::Rect,
    ) -> Option<[resvg::tiny_skia::Point; 2]> {
        fn nested_lt(a: f32, b: f32, dim: f32) -> bool {
            a <= b && (a < b || dim > 0.0)
        }
        fn contains(outer: resvg::tiny_skia::Rect, inner: resvg::tiny_skia::Rect) -> bool {
            outer.left() <= inner.left()
                && outer.top() <= inner.top()
                && outer.right() >= inner.right()
                && outer.bottom() >= inner.bottom()
        }
        let bounds = resvg::tiny_skia::Rect::from_ltrb(
            source[0].x.min(source[1].x),
            source[0].y.min(source[1].y),
            source[0].x.max(source[1].x),
            source[0].y.max(source[1].y),
        );
        if let Some(bounds) = bounds {
            if contains(rect, bounds) {
                return Some(source);
            }
            if nested_lt(bounds.right(), rect.left(), bounds.width())
                || nested_lt(rect.right(), bounds.left(), bounds.width())
                || nested_lt(bounds.bottom(), rect.top(), bounds.height())
                || nested_lt(rect.bottom(), bounds.top(), bounds.height())
            {
                return None;
            }
        }
        let (mut i0, mut i1) = if source[0].y < source[1].y {
            (0, 1)
        } else {
            (1, 0)
        };
        let mut points = source;
        if points[i0].y < rect.top() {
            let dy = source[1].y - source[0].y;
            let x = if dy.abs() <= 1.0 / 4096.0 {
                (source[0].x + source[1].x) * 0.5
            } else {
                let (x0, y0, x1, y1) = (
                    f64::from(source[0].x),
                    f64::from(source[0].y),
                    f64::from(source[1].x),
                    f64::from(source[1].y),
                );
                (x0 + (f64::from(rect.top()) - y0) * (x1 - x0) / (y1 - y0))
                    .clamp(x0.min(x1), x0.max(x1)) as f32
            };
            points[i0] = resvg::tiny_skia::Point::from_xy(x, rect.top());
        }
        if points[i1].y > rect.bottom() {
            let dy = source[1].y - source[0].y;
            let x = if dy.abs() <= 1.0 / 4096.0 {
                (source[0].x + source[1].x) * 0.5
            } else {
                let (x0, y0, x1, y1) = (
                    f64::from(source[0].x),
                    f64::from(source[0].y),
                    f64::from(source[1].x),
                    f64::from(source[1].y),
                );
                (x0 + (f64::from(rect.bottom()) - y0) * (x1 - x0) / (y1 - y0))
                    .clamp(x0.min(x1), x0.max(x1)) as f32
            };
            points[i1] = resvg::tiny_skia::Point::from_xy(x, rect.bottom());
        }
        (i0, i1) = if points[0].x < points[1].x {
            (0, 1)
        } else {
            (1, 0)
        };
        if (points[i1].x <= rect.left() || points[i0].x >= rect.right())
            && (points[0].x != points[1].x
                || points[0].x < rect.left()
                || points[0].x > rect.right())
        {
            return None;
        }
        let intersect_y = |src: [resvg::tiny_skia::Point; 2], x: f32| {
            let dx = src[1].x - src[0].x;
            if dx.abs() <= 1.0 / 4096.0 {
                (src[0].y + src[1].y) * 0.5
            } else {
                let (x0, y0, x1, y1) = (
                    f64::from(src[0].x),
                    f64::from(src[0].y),
                    f64::from(src[1].x),
                    f64::from(src[1].y),
                );
                (y0 + (f64::from(x) - x0) * (y1 - y0) / (x1 - x0)) as f32
            }
        };
        if points[i0].x < rect.left() {
            points[i0] =
                resvg::tiny_skia::Point::from_xy(rect.left(), intersect_y(source, rect.left()));
        }
        if points[i1].x > rect.right() {
            points[i1] =
                resvg::tiny_skia::Point::from_xy(rect.right(), intersect_y(source, rect.right()));
        }
        Some(points)
    }
    let fixed_rect = resvg::tiny_skia::Rect::from_ltrb(-32767.0, -32767.0, 32767.0, 32767.0)?;
    let canvas_rect = resvg::tiny_skia::Rect::from_ltrb(
        -1.0,
        -1.0,
        canvas_size[0] as f32 + 1.0,
        canvas_size[1] as f32 + 1.0,
    )?;
    let clipped_fixed = |a, b| {
        let pair = clip_segment([a, b], fixed_rect)?;
        clip_segment(pair, canvas_rect)
    };
    // TinySkia's anti-hairline rasterizer subdivides in FDot6 space before
    // deriving each segment's Q16 recurrence. Preserve that ordered split on
    // the GPU path too: it bounds the recurrence and, critically, retains the
    // reference's per-segment rounding/blending on long lines.
    fn split_fixed_hairline(
        line: [i32; 4],
        output: &mut Vec<(resvg::tiny_skia::Path, [i32; 4])>,
    ) -> Option<()> {
        const MAX_DELTA: i64 = 511 * 64;
        let dx = (i64::from(line[2]) - i64::from(line[0])).abs();
        let dy = (i64::from(line[3]) - i64::from(line[1])).abs();
        if dx > MAX_DELTA || dy > MAX_DELTA {
            let middle = [
                (line[0] >> 1).checked_add(line[2] >> 1)?,
                (line[1] >> 1).checked_add(line[3] >> 1)?,
            ];
            split_fixed_hairline([line[0], line[1], middle[0], middle[1]], output)?;
            split_fixed_hairline([middle[0], middle[1], line[2], line[3]], output)?;
            return Some(());
        }
        let mut builder = resvg::tiny_skia::PathBuilder::new();
        builder.move_to(line[0] as f32 / 64.0, line[1] as f32 / 64.0);
        builder.line_to(line[2] as f32 / 64.0, line[3] as f32 / 64.0);
        output.push((builder.finish()?, line));
        Some(())
    }
    // Preserve separate line subpaths as separate GPU hairline operations.
    // TinySkia composites each subpath in order; joining these endpoints into
    // one polyline would introduce a spurious connector and changing them to
    // expanded fills would lose the fixed-point hairline coverage path.
    let line_subpaths = if source_segments.len() >= 2
        && source_segments.len() % 2 == 0
        && source_segments
            .chunks_exact(2)
            .all(|pair| matches!(pair, [MoveTo(_), LineTo(_)]))
    {
        Some(
            source_segments
                .chunks_exact(2)
                .filter_map(|pair| match pair {
                    [MoveTo(start), LineTo(end)] => Some((map(*start), map(*end))),
                    _ => None,
                })
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let mut points = if let Some(lines) = line_subpaths.as_ref() {
        if stroke.linecap() != resvg::usvg::LineCap::Butt && lines.len() > 1 {
            return None;
        }
        Vec::new()
    } else {
        let [MoveTo(start), CubicTo(control1, control2, end)] = source_segments.as_slice() else {
            return None;
        };
        let start = *start;
        let control1 = *control1;
        let control2 = *control2;
        let end = *end;
        {
            let mut points = [map(start), map(control1), map(control2), map(end)];
            if stroke.linecap() != resvg::usvg::LineCap::Butt {
                let outset = match stroke.linecap() {
                    resvg::usvg::LineCap::Butt => 0.0,
                    resvg::usvg::LineCap::Square => 0.5,
                    resvg::usvg::LineCap::Round => core::f32::consts::PI / 8.0,
                };
                extend_hairline_cubic_caps(&mut points, outset);
            }
            let delta = |a: f32, b: f32| a - b;
            let p0 = points[0];
            let p1 = points[1];
            let p2 = points[2];
            let p3 = points[3];
            let a = [
                p3.x + 3.0 * delta(p1.x, p2.x) - p0.x,
                p3.y + 3.0 * delta(p1.y, p2.y) - p0.y,
            ];
            let b = [
                3.0 * (p2.x - 2.0 * p1.x + p0.x),
                3.0 * (p2.y - 2.0 * p1.y + p0.y),
            ];
            let c = [3.0 * delta(p1.x, p0.x), 3.0 * delta(p1.y, p0.y)];
            let one_third = 1.0f32 / 3.0;
            let two_third = 2.0f32 / 3.0;
            let p13 = [
                one_third * p3.x + two_third * p0.x,
                one_third * p3.y + two_third * p0.y,
            ];
            let p23 = [
                one_third * p0.x + two_third * p3.x,
                one_third * p0.y + two_third * p3.y,
            ];
            let diff = (p1.x - p13[0])
                .abs()
                .max((p1.y - p13[1]).abs())
                .max((p2.x - p23[0]).abs())
                .max((p2.y - p23[1]).abs());
            let mut tolerance = 1.0 / 8.0;
            let mut count = 1usize;
            for _ in 0..9 {
                if diff < tolerance {
                    break;
                }
                count *= 2;
                tolerance *= 4.0;
            }
            let mut result = Vec::with_capacity(count + 1);
            result.push(p0);
            let mut t = 0.0f32;
            let dt = 1.0 / count as f32;
            for _ in 1..count {
                t += dt;
                let x = ((a[0] * t + b[0]) * t + c[0]) * t + p0.x;
                let y = ((a[1] * t + b[1]) * t + c[1]) * t + p0.y;
                result.push(resvg::tiny_skia::Point::from_xy(x, y));
            }
            result.push(p3);
            result
        }
    };
    if let Some(lines) = line_subpaths {
        if lines.is_empty() || lines.iter().any(|(a, b)| !a.is_finite() || !b.is_finite()) {
            return None;
        }
        let single_line = lines.len() == 1;
        let mut output = Vec::with_capacity(lines.len());
        for (mut start, mut end) in lines {
            if single_line && stroke.linecap() != resvg::usvg::LineCap::Butt {
                let outset = match stroke.linecap() {
                    resvg::usvg::LineCap::Butt => 0.0,
                    resvg::usvg::LineCap::Square => 0.5,
                    resvg::usvg::LineCap::Round => core::f32::consts::PI / 8.0,
                };
                extend_hairline_line_caps(&mut start, &mut end, outset);
            }
            let Some([start, end]) = clipped_fixed(start, end) else {
                continue;
            };
            let fixed = [
                fixed(start.x)?,
                fixed(start.y)?,
                fixed(end.x)?,
                fixed(end.y)?,
            ];
            if fixed.iter().any(|value| value.unsigned_abs() > 2_095_000) {
                return None;
            }
            split_fixed_hairline(fixed, &mut output)?;
        }
        if output.is_empty() {
            return None;
        }
        return Some((output, opacity_scale_for_hairline(stroke, transform)?));
    }
    if points.len() < 2 || points.iter().any(|point| !point.is_finite()) {
        return None;
    }
    if stroke.linecap() != resvg::usvg::LineCap::Butt && source.segments().count() == 2 {
        let outset = match stroke.linecap() {
            resvg::usvg::LineCap::Butt => 0.0,
            resvg::usvg::LineCap::Square => 0.5,
            resvg::usvg::LineCap::Round => core::f32::consts::PI / 8.0,
        };
        let last = points.len() - 1;
        let (mut start, mut end) = (points[0], points[last]);
        extend_hairline_line_caps(&mut start, &mut end, outset);
        points[0] = start;
        points[last] = end;
    }
    let opacity_scale = opacity_scale_for_hairline(stroke, transform)?;
    if opacity_scale <= 0.0 {
        return None;
    }
    let mut output = Vec::with_capacity(points.len() - 1);
    for pair in points.windows(2) {
        let Some([start, end]) = clipped_fixed(pair[0], pair[1]) else {
            continue;
        };
        let fixed = [
            fixed(start.x)?,
            fixed(start.y)?,
            fixed(end.x)?,
            fixed(end.y)?,
        ];
        if fixed.iter().any(|value| value.unsigned_abs() > 2_095_000) {
            return None;
        }
        split_fixed_hairline(fixed, &mut output)?;
    }
    if output.is_empty() {
        return None;
    }
    Some((output, opacity_scale))
}

// Prepare the fixed-point recurrence at a tile's major-axis origin. TinySkia
// uses an i32 Q16 slope, but evaluating that slope from a whole HD/UHD line's
// first pixel can overflow the shader's per-pixel multiply. Re-basing the
// recurrence per 128-pixel tile keeps the exact integer slope and rounding
// while bounding the GPU multiply independently of total line length.
fn hairline_tile_step(line: [i32; 4], horizontal: bool, tile_major: u32) -> Option<[i32; 4]> {
    let (mut p_major, mut p_minor, mut q_major, mut q_minor) = if horizontal {
        (line[0], line[1], line[2], line[3])
    } else {
        (line[1], line[0], line[3], line[2])
    };
    if p_major > q_major {
        core::mem::swap(&mut p_major, &mut q_major);
        core::mem::swap(&mut p_minor, &mut q_minor);
    }
    let delta_major = i64::from(q_major) - i64::from(p_major);
    if delta_major <= 0 {
        return None;
    }
    let delta_minor = i64::from(q_minor) - i64::from(p_minor);
    let slope = (delta_minor << 16) / delta_major;
    let first = i64::from(p_major >> 6);
    let stop = (i64::from(q_major) + 63) >> 6;
    let tile_major = i64::from(tile_major);
    let at_first =
        (i64::from(p_minor) << 10) + ((slope * (32 - i64::from(p_major & 63)) + 32) >> 6);
    let at_tile = at_first + (tile_major - first) * slope;
    Some([
        i32::try_from(first).ok()?,
        i32::try_from(stop).ok()?,
        i32::try_from(slope).ok()?,
        i32::try_from(at_tile).ok()?,
    ])
}

fn extend_hairline_line_caps(
    start: &mut resvg::tiny_skia::Point,
    end: &mut resvg::tiny_skia::Point,
    outset: f32,
) {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let mut tangent = resvg::tiny_skia::Point::from_xy(dx, dy);
    if !tangent.normalize() {
        return;
    }
    start.x -= tangent.x * outset;
    start.y -= tangent.y * outset;
    end.x += tangent.x * outset;
    end.y += tangent.y * outset;
}

fn extend_hairline_cubic_caps(points: &mut [resvg::tiny_skia::Point; 4], outset: f32) {
    let mut controls = 3usize;
    let mut offset = 1usize;
    let mut start_tangent = loop {
        let tangent = points[0] - points[offset];
        if tangent.x != 0.0 || tangent.y != 0.0 {
            break tangent;
        }
        controls -= 1;
        if controls == 0 {
            break tangent;
        }
        offset += 1;
    };
    if start_tangent.x == 0.0 && start_tangent.y == 0.0 {
        start_tangent = resvg::tiny_skia::Point::from_xy(1.0, 0.0);
        controls = 3;
    } else if !start_tangent.normalize() {
        return;
    }
    for point in points.iter_mut().take(4 - controls) {
        point.x += start_tangent.x * outset;
        point.y += start_tangent.y * outset;
    }

    let last = points[3];
    controls = 3;
    offset = 2;
    let mut tangent;
    loop {
        tangent = last - points[offset];
        if tangent.x != 0.0 || tangent.y != 0.0 {
            break;
        }
        controls -= 1;
        if controls == 0 {
            break;
        }
        offset -= 1;
    }
    if tangent.x == 0.0 && tangent.y == 0.0 {
        tangent = resvg::tiny_skia::Point::from_xy(-1.0, 0.0);
        controls = 3;
    } else if !tangent.normalize() {
        return;
    }
    for point in points.iter_mut().skip(controls) {
        point.x += tangent.x * outset;
        point.y += tangent.y * outset;
    }
}

fn collect_clip_masks(
    clip: &resvg::usvg::ClipPath,
    transform: resvg::tiny_skia::Transform,
    segment_count: &mut usize,
    clip_shape_count: &mut usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Vec<SvgClipShape>>> {
    fn walk_group(
        group: &resvg::usvg::Group,
        transform: resvg::tiny_skia::Transform,
        shapes: &mut Vec<SvgClipShape>,
        segment_count: &mut usize,
        clip_shape_count: &mut usize,
        cancelled: &dyn Fn() -> bool,
        depth: usize,
    ) -> Result<()> {
        if depth > 64 {
            return Err(fail("SVG clip group tree depth exceeds 64"));
        }
        let transform = transform.pre_concat(group.transform());
        for node in group.children() {
            if cancelled() {
                return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
            }
            match node {
                resvg::usvg::Node::Group(child) => {
                    if child.clip_path().is_some() {
                        return Err(fail(
                            "nested clipping inside SVG clip content is unsupported",
                        ));
                    }
                    walk_group(
                        child,
                        transform,
                        shapes,
                        segment_count,
                        clip_shape_count,
                        cancelled,
                        depth + 1,
                    )?;
                }
                resvg::usvg::Node::Path(path) if path.is_visible() => {
                    let Some(fill) = path.fill() else {
                        continue;
                    };
                    let transformed = path
                        .data()
                        .clone()
                        .transform(transform)
                        .ok_or_else(|| fail("SVG clip path transform is invalid"))?;
                    let count = transformed.segments().count();
                    *segment_count = segment_count
                        .checked_add(count)
                        .filter(|count| *count <= MAX_PATH_SEGMENTS)
                        .ok_or_else(|| fail("SVG clip geometry exceeds the segment limit"))?;
                    *clip_shape_count = clip_shape_count
                        .checked_add(1)
                        .filter(|count| *count <= MAX_PATH_OPERATIONS)
                        .ok_or_else(|| {
                            fail("SVG clip shapes exceed the document operation limit")
                        })?;
                    shapes.push(SvgClipShape {
                        path: transformed,
                        rule: match fill.rule() {
                            resvg::usvg::FillRule::NonZero => SvgFillRule::Winding,
                            resvg::usvg::FillRule::EvenOdd => SvgFillRule::EvenOdd,
                        },
                    });
                }
                // resvg's clip renderer only fills paths; text is flattened
                // to the same path/group topology and images contribute none.
                resvg::usvg::Node::Text(text) => {
                    walk_group(
                        text.flattened(),
                        transform,
                        shapes,
                        segment_count,
                        clip_shape_count,
                        cancelled,
                        depth + 1,
                    )?;
                }
                resvg::usvg::Node::Path(_) | resvg::usvg::Node::Image(_) => {}
            }
        }
        Ok(())
    }

    fn collect_chain(
        clip: &resvg::usvg::ClipPath,
        transform: resvg::tiny_skia::Transform,
        masks: &mut Vec<Vec<SvgClipShape>>,
        segment_count: &mut usize,
        clip_shape_count: &mut usize,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        if cancelled() {
            return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
        }
        if masks.len() >= 8 {
            return Err(fail("linked SVG clip-path depth exceeds 8"));
        }
        let mut shapes = Vec::new();
        walk_group(
            clip.root(),
            transform.pre_concat(clip.transform()),
            &mut shapes,
            segment_count,
            clip_shape_count,
            cancelled,
            0,
        )?;
        masks.push(shapes);
        if let Some(next) = clip.clip_path() {
            collect_chain(
                next,
                transform,
                masks,
                segment_count,
                clip_shape_count,
                cancelled,
            )?;
        }
        Ok(())
    }

    let mut masks = Vec::new();
    collect_chain(
        clip,
        transform,
        &mut masks,
        segment_count,
        clip_shape_count,
        cancelled,
    )?;
    Ok(masks)
}

/// Expands a mask tree into ordered GPU paint operations. Its RGBA canvas is
/// converted to a scalar mask only after all child paints have composited.
type SvgTreeWalk = for<'a> fn(
    &resvg::usvg::Group,
    &mut SvgGeometryWalkContext<'a>,
    usize,
    usize,
    bool,
    [u32; 2],
    resvg::tiny_skia::Transform,
) -> Result<()>;

fn append_mask_operations(
    mask: &resvg::usvg::Mask,
    transform: resvg::tiny_skia::Transform,
    ctx: &mut SvgGeometryWalkContext<'_>,
    canvas_depth: usize,
    canvas_size: [u32; 2],
    depth: usize,
    walk_svg: SvgTreeWalk,
) -> Result<()> {
    if depth >= 8 {
        return Err(fail("linked SVG mask depth exceeds 8"));
    }
    if (ctx.cancelled)() {
        return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
    }
    let mode = match mask.kind() {
        resvg::usvg::MaskType::Alpha => 1,
        resvg::usvg::MaskType::Luminance => 2,
    };
    ctx.operations.push(SvgOperation::BeginMaskCanvas { mode });
    fn walk(
        group: &resvg::usvg::Group,
        transform: resvg::tiny_skia::Transform,
        ctx: &mut SvgGeometryWalkContext<'_>,
        isolated_depth: usize,
        canvas_bounds: [i64; 4],
        tree_depth: usize,
        walk_svg: SvgTreeWalk,
    ) -> Result<()> {
        if tree_depth > 64 {
            return Err(fail("SVG mask group tree depth exceeds 64"));
        }
        if group.filters().len() > MAX_GROUP_FILTERS
            || group
                .filters()
                .iter()
                .any(|filter| !is_supported_filter_graph(filter))
        {
            return Err(fail("SVG mask filter graph is unsupported"));
        }
        let current_transform = transform.pre_concat(group.transform());
        let mut child_transform = current_transform;
        let mut opened_isolation = false;
        let mut child_bounds = canvas_bounds;
        if group.should_isolate() {
            if isolated_depth >= 8 {
                return Err(fail("SVG mask group nesting exceeds depth 8"));
            }
            let bbox = group
                .layer_bounding_box()
                .transform(current_transform)
                .ok_or_else(|| fail("SVG mask group bounds cannot be transformed"))?;
            // Match the main SVG traversal: Resvg's filtered group bounds
            // already describe the filter canvas, while unfiltered isolated
            // groups need two pixels of antialiasing padding on each side.
            let has_filter = !group.filters().is_empty();
            let pad = if has_filter { 0 } else { 2 };
            let extra = if has_filter { 0 } else { 4 };
            let left = (bbox.x().floor() as i64).checked_sub(pad);
            let top = (bbox.y().floor() as i64).checked_sub(pad);
            let rect_width = (bbox.width().ceil().max(1.0) as i64).checked_add(extra);
            let rect_height = (bbox.height().ceil().max(1.0) as i64).checked_add(extra);
            let (Some(left), Some(top), Some(rect_width), Some(rect_height)) =
                (left, top, rect_width, rect_height)
            else {
                return Err(fail("SVG mask group bounds overflow"));
            };
            let right = left
                .checked_add(rect_width)
                .ok_or_else(|| fail("SVG mask group bounds overflow"))?;
            let bottom = top
                .checked_add(rect_height)
                .ok_or_else(|| fail("SVG mask group bounds overflow"))?;
            let crop_left = left.max(canvas_bounds[0]);
            let crop_top = top.max(canvas_bounds[1]);
            let crop_right = right.min(canvas_bounds[2]);
            let crop_bottom = bottom.min(canvas_bounds[3]);
            if crop_right <= crop_left || crop_bottom <= crop_top {
                return Ok(());
            }
            let crop_width = u32::try_from(crop_right - crop_left)
                .map_err(|_| fail("SVG mask group width is invalid"))?;
            let crop_height = u32::try_from(crop_bottom - crop_top)
                .map_err(|_| fail("SVG mask group height is invalid"))?;
            if ctx.group_canvas_sizes.len() <= isolated_depth {
                ctx.group_canvas_sizes.resize(isolated_depth + 1, [0, 0]);
            }
            ctx.group_canvas_sizes[isolated_depth][0] =
                ctx.group_canvas_sizes[isolated_depth][0].max(crop_width);
            ctx.group_canvas_sizes[isolated_depth][1] =
                ctx.group_canvas_sizes[isolated_depth][1].max(crop_height);
            ctx.operations.push(SvgOperation::BeginOpacityGroup {
                opacity: group.opacity().get(),
                blend_mode: svg_group_blend_mode(group.blend_mode()),
                origin: [
                    i32::try_from(crop_left)
                        .map_err(|_| fail("SVG mask group x origin is invalid"))?,
                    i32::try_from(crop_top)
                        .map_err(|_| fail("SVG mask group y origin is invalid"))?,
                ],
                size: [crop_width, crop_height],
            });
            if ctx.operations.len() > MAX_PATH_OPERATIONS {
                return Err(fail("SVG mask operations exceed the document limit"));
            }
            let mut dx = bbox.x();
            let mut dy = bbox.y();
            dx -= bbox.x() - crop_left as f32;
            dy -= bbox.y() - crop_top as f32;
            child_transform =
                resvg::tiny_skia::Transform::from_translate(-dx, -dy).pre_concat(current_transform);
            child_bounds = [0, 0, i64::from(crop_width), i64::from(crop_height)];
            *ctx.max_isolation_depth = (*ctx.max_isolation_depth).max(isolated_depth + 1);
            opened_isolation = true;
        }
        for node in group.children() {
            if (ctx.cancelled)() {
                return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
            }
            match node {
                resvg::usvg::Node::Group(child) => walk(
                    child,
                    child_transform,
                    ctx,
                    isolated_depth + usize::from(opened_isolation),
                    child_bounds,
                    tree_depth + 1,
                    walk_svg,
                )?,
                resvg::usvg::Node::Path(path) if path.is_visible() => {
                    let transformed = path
                        .data()
                        .clone()
                        .transform(child_transform)
                        .ok_or_else(|| fail("SVG mask path transform is invalid"))?;
                    let rule = match path.fill().map(resvg::usvg::Fill::rule).unwrap_or_default() {
                        resvg::usvg::FillRule::NonZero => SvgFillRule::Winding,
                        resvg::usvg::FillRule::EvenOdd => SvgFillRule::EvenOdd,
                    };
                    let mut fill = path
                        .fill()
                        .map(|fill| {
                            Ok::<_, crate::Error>((
                                svg_pattern_paint(
                                    fill.paint(),
                                    fill.opacity().get(),
                                    child_transform,
                                    ctx,
                                    isolated_depth + usize::from(opened_isolation),
                                    tree_depth + 1,
                                    walk_svg,
                                )?,
                                rule,
                            ))
                        })
                        .transpose()?;
                    let mut stroke = path
                        .stroke()
                        .map(|stroke| {
                            let paint = svg_pattern_paint(
                                stroke.paint(),
                                stroke.opacity().get(),
                                child_transform,
                                ctx,
                                isolated_depth + usize::from(opened_isolation),
                                tree_depth + 1,
                                walk_svg,
                            )?;
                            if let Some((lines, opacity_scale)) = prepare_hairline_segments(
                                path.data(),
                                stroke,
                                child_transform,
                                [
                                    u32::try_from(child_bounds[2] - child_bounds[0])
                                        .map_err(|_| fail("SVG mask width is invalid"))?,
                                    u32::try_from(child_bounds[3] - child_bounds[1])
                                        .map_err(|_| fail("SVG mask height is invalid"))?,
                                ],
                            ) {
                                Ok::<_, crate::Error>((
                                    lines
                                        .into_iter()
                                        .map(|(path, fixed)| (path, Some(fixed)))
                                        .collect::<Vec<_>>(),
                                    paint,
                                    opacity_scale,
                                ))
                            } else {
                                let outline =
                                    outlined_stroke_path(path.data(), stroke, child_transform)?;
                                Ok::<_, crate::Error>((vec![(outline, None)], paint, 1.0))
                            }
                        })
                        .transpose()?;
                    if let Some((paint, _)) = fill.as_mut() {
                        attach_pdf_paint(
                            path.id(),
                            SvgPaintKind::Fill,
                            paint,
                            child_transform,
                            ctx,
                        )?;
                    }
                    if let Some((_, paint, _)) = stroke.as_mut() {
                        attach_pdf_paint(
                            path.id(),
                            SvgPaintKind::Stroke,
                            paint,
                            child_transform,
                            ctx,
                        )?;
                    }
                    if let Some((_, paint, opacity_scale)) = stroke.as_mut() {
                        apply_hairline_opacity_scale(paint, *opacity_scale);
                    }
                    let fill_op = || {
                        fill.as_ref().map(|(paint, rule)| {
                            SvgOperation::Paint(SvgPaintOperation {
                                path: transformed.clone(),
                                rule: *rule,
                                paint: paint.clone(),
                                kind: SvgPaintKind::Fill,
                                hairline_fixed: None,
                            })
                        })
                    };
                    let stroke_ops = || {
                        stroke
                            .as_ref()
                            .map(|(segments, paint, _)| {
                                segments
                                    .iter()
                                    .map(|(path, fixed)| {
                                        let operation = SvgPaintOperation {
                                            path: path.clone(),
                                            rule: SvgFillRule::Winding,
                                            paint: paint.clone(),
                                            kind: SvgPaintKind::Stroke,
                                            hairline_fixed: *fixed,
                                        };
                                        if fixed.is_some() {
                                            SvgOperation::Hairline(operation)
                                        } else {
                                            SvgOperation::Paint(operation)
                                        }
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    };
                    let mut ordered = Vec::new();
                    match path.paint_order() {
                        resvg::usvg::PaintOrder::FillAndStroke => {
                            ordered.extend(fill_op());
                            ordered.extend(stroke_ops());
                        }
                        resvg::usvg::PaintOrder::StrokeAndFill => {
                            ordered.extend(stroke_ops());
                            ordered.extend(fill_op());
                        }
                    }
                    for operation in ordered {
                        if let SvgOperation::Paint(paint) | SvgOperation::Hairline(paint) =
                            &operation
                        {
                            *ctx.total_segments = ctx
                                .total_segments
                                .checked_add(paint.path.segments().count())
                                .filter(|count| *count <= MAX_PATH_SEGMENTS)
                                .ok_or_else(|| fail("SVG mask exceeds the segment limit"))?;
                        }
                        ctx.operations.push(operation);
                        if ctx.operations.len() > MAX_PATH_OPERATIONS {
                            return Err(fail("SVG mask operations exceed the document limit"));
                        }
                    }
                }
                resvg::usvg::Node::Text(text) => walk(
                    text.flattened(),
                    child_transform,
                    ctx,
                    isolated_depth + usize::from(opened_isolation),
                    child_bounds,
                    tree_depth + 1,
                    walk_svg,
                )?,
                resvg::usvg::Node::Image(image) if image.is_visible() => {
                    if let resvg::usvg::ImageKind::SVG(nested) = image.kind() {
                        if !ctx.allow_nested_svg {
                            return Err(fail("outlined text nested SVG images are unsupported"));
                        }
                        // resvg renders an SVG image into a transparent pixmap
                        // matching the current destination, then draws that
                        // pixmap once. Keep the byte-store/composite boundary
                        // even though the nested tree shares our operation list.
                        let nested_depth = isolated_depth + usize::from(opened_isolation);
                        if nested_depth >= 8 {
                            return Err(fail("nested SVG image isolation exceeds depth 8"));
                        }
                        let nested_size = [
                            u32::try_from(child_bounds[2] - child_bounds[0])
                                .map_err(|_| fail("nested SVG image canvas width is invalid"))?,
                            u32::try_from(child_bounds[3] - child_bounds[1])
                                .map_err(|_| fail("nested SVG image canvas height is invalid"))?,
                        ];
                        if ctx.group_canvas_sizes.len() <= nested_depth {
                            ctx.group_canvas_sizes.resize(nested_depth + 1, [0, 0]);
                        }
                        ctx.group_canvas_sizes[nested_depth][0] =
                            ctx.group_canvas_sizes[nested_depth][0].max(nested_size[0]);
                        ctx.group_canvas_sizes[nested_depth][1] =
                            ctx.group_canvas_sizes[nested_depth][1].max(nested_size[1]);
                        ctx.operations.push(SvgOperation::BeginOpacityGroup {
                            opacity: 1.0,
                            blend_mode: 0,
                            origin: [0, 0],
                            size: nested_size,
                        });
                        if ctx.operations.len() > MAX_PATH_OPERATIONS {
                            return Err(fail("SVG mask operations exceed the document limit"));
                        }
                        *ctx.max_isolation_depth = (*ctx.max_isolation_depth).max(nested_depth + 1);
                        walk(
                            nested.root(),
                            child_transform,
                            ctx,
                            nested_depth + 1,
                            child_bounds,
                            tree_depth + 1,
                            walk_svg,
                        )?;
                        ctx.operations.push(SvgOperation::EndOpacityGroup);
                        if ctx.operations.len() > MAX_PATH_OPERATIONS {
                            return Err(fail("SVG mask operations exceed the document limit"));
                        }
                    } else {
                        let remaining =
                            MAX_DECODED_IMAGE_BYTES.saturating_sub(*ctx.decoded_image_bytes);
                        let source_id = pdf_image_source_id(image.id(), group.id(), ctx);
                        let (pdf_color_space, pdf_opacity) = pdf_image_profile(source_id, ctx)?;
                        let source = match pdf_image_raw_pixels(source_id, ctx)? {
                            Some(raw) => decode_pdf_raw_pixels(image, raw)?,
                            None => decode_embedded_raster(image, remaining)?,
                        };
                        let bytes = source.samples.len() as u64
                            + source.palette_rgb.len() as u64
                            + source.palette_alpha.len() as u64;
                        *ctx.decoded_image_bytes = ctx
                            .decoded_image_bytes
                            .checked_add(bytes)
                            .filter(|bytes| *bytes <= MAX_DECODED_IMAGE_BYTES)
                            .ok_or_else(|| fail("SVG mask raster bytes exceed the limit"))?;
                        let inverse = child_transform
                            .invert()
                            .ok_or_else(|| fail("SVG mask image transform is not invertible"))?;
                        let rect = resvg::tiny_skia::Rect::from_xywh(
                            0.0,
                            0.0,
                            source.width as f32,
                            source.height as f32,
                        )
                        .ok_or_else(|| fail("SVG mask image bounds are invalid"))?;
                        let path = resvg::tiny_skia::PathBuilder::from_rect(rect)
                            .transform(child_transform)
                            .ok_or_else(|| fail("SVG mask image bounds cannot be transformed"))?;
                        let sampling =
                            svg_effective_raster_sampling(image.rendering_mode(), inverse);
                        ctx.operations
                            .push(SvgOperation::Raster(SvgRasterOperation {
                                source,
                                path,
                                inverse: [
                                    inverse.sx, inverse.kx, inverse.tx, inverse.ky, inverse.sy,
                                    inverse.ty,
                                ],
                                sampling,
                                pdf_color_space,
                                pdf_opacity,
                            }));
                    }
                }
                _ => {}
            }
        }
        if opened_isolation {
            for filter in group.filters() {
                let group_size = *ctx
                    .group_canvas_sizes
                    .get(isolated_depth)
                    .ok_or_else(|| fail("SVG mask filter canvas plan is inconsistent"))?;
                append_filter_graph_operations(
                    filter,
                    child_transform,
                    group_size[0],
                    group_size[1],
                    ctx.operations,
                )?;
            }
            // Resvg renders group filters, then applies the clip, then the
            // mask to the filtered layer. Preserve that order for nested
            // groups inside a mask canvas as well as the document canvas.
            if let Some(clip) = group.clip_path() {
                let masks = collect_clip_masks(
                    clip,
                    child_transform,
                    ctx.total_segments,
                    ctx.clip_shapes,
                    ctx.cancelled,
                )?;
                if !masks.is_empty() {
                    ctx.operations.push(SvgOperation::ApplyClipMask { masks });
                }
            }
            if let Some(child_mask) = group.mask() {
                let child_size = *ctx
                    .group_canvas_sizes
                    .get(isolated_depth)
                    .ok_or_else(|| fail("nested SVG mask canvas plan is inconsistent"))?;
                append_mask_operations(
                    child_mask,
                    child_transform,
                    ctx,
                    isolated_depth,
                    child_size,
                    tree_depth + 1,
                    walk_svg,
                )?;
            }
            ctx.operations.push(SvgOperation::EndOpacityGroup);
            if ctx.operations.len() > MAX_PATH_OPERATIONS {
                return Err(fail("SVG mask operations exceed the document limit"));
            }
        }
        Ok(())
    }

    walk(
        mask.root(),
        transform,
        ctx,
        canvas_depth + 1,
        [0, 0, i64::from(canvas_size[0]), i64::from(canvas_size[1])],
        0,
        walk_svg,
    )?;
    let region = resvg::tiny_skia::PathBuilder::from_rect(mask.rect().to_rect())
        .transform(transform)
        .ok_or_else(|| fail("SVG mask region transform is invalid"))?;
    *ctx.total_segments = ctx
        .total_segments
        .checked_add(region.segments().count())
        .filter(|count| *count <= MAX_PATH_SEGMENTS)
        .ok_or_else(|| fail("SVG mask region exceeds the segment limit"))?;
    ctx.operations.push(SvgOperation::ApplyClipMask {
        masks: vec![vec![SvgClipShape {
            path: region,
            rule: SvgFillRule::Winding,
        }]],
    });
    ctx.operations.push(SvgOperation::EndMaskCanvas);
    if ctx.operations.len() > MAX_PATH_OPERATIONS {
        return Err(fail("SVG mask operation stack exceeds its bound"));
    }
    if let Some(next) = mask.mask() {
        append_mask_operations(
            next,
            transform,
            ctx,
            canvas_depth,
            canvas_size,
            depth + 1,
            walk_svg,
        )?;
    }
    Ok(())
}

fn decode_embedded_raster(
    image: &resvg::usvg::Image,
    remaining_budget: u64,
) -> Result<SvgRasterSource> {
    use resvg::usvg::ImageKind;
    let fail_decode = || fail("embedded SVG raster cannot be decoded within its bounds");
    let (
        width,
        height,
        channels,
        bits_per_channel,
        row_bytes,
        samples,
        palette_rgb,
        palette_alpha,
        transparency_kind,
        transparency_key,
        indexed,
    ) = match image.kind() {
        ImageKind::PNG(encoded) => {
            if encoded.len() > MAX_EMBEDDED_IMAGE_BYTES {
                return Err(fail("embedded SVG image exceeds the encoded byte limit"));
            }
            let decoder = png::Decoder::new_with_limits(
                std::io::Cursor::new(encoded.as_slice()),
                png::Limits {
                    bytes: remaining_budget.min(MAX_DECODED_IMAGE_BYTES) as usize,
                },
            );
            let mut reader = decoder.read_info().map_err(|_| fail_decode())?;
            let info = reader.info();
            let (width, height, channels, bits_per_channel, indexed) = match info.color_type {
                png::ColorType::Grayscale => {
                    (info.width, info.height, 1, info.bit_depth as u32, false)
                }
                png::ColorType::Rgb => (info.width, info.height, 3, info.bit_depth as u32, false),
                png::ColorType::GrayscaleAlpha => {
                    (info.width, info.height, 2, info.bit_depth as u32, false)
                }
                png::ColorType::Rgba => (info.width, info.height, 4, info.bit_depth as u32, false),
                png::ColorType::Indexed => {
                    (info.width, info.height, 1, info.bit_depth as u32, true)
                }
            };
            if width == 0
                || height == 0
                || width > MAX_EMBEDDED_DIMENSION
                || height > MAX_EMBEDDED_DIMENSION
                || !matches!(bits_per_channel, 1 | 2 | 4 | 8 | 16)
                || (indexed && (info.palette.is_none() || bits_per_channel == 16))
                || (!indexed && bits_per_channel < 8 && channels != 1)
            {
                return Err(fail(
                    "embedded PNG sample layout or dimensions are unsupported",
                ));
            }
            let row_bits = u64::from(width) * u64::from(channels) * u64::from(bits_per_channel);
            let row_bytes = row_bits.div_ceil(8);
            let expected = row_bytes
                .checked_mul(u64::from(height))
                .ok_or_else(fail_decode)?;
            if expected > remaining_budget.min(MAX_DECODED_IMAGE_BYTES) {
                return Err(fail("embedded PNG decoded samples exceed the byte limit"));
            }
            let palette_rgb = info.palette.as_deref().unwrap_or_default().to_vec();
            let trns = info.trns.as_deref().unwrap_or_default();
            let mut transparency_kind = 0;
            let mut transparency_key = [0u32; 3];
            let palette_alpha = if indexed {
                trns.to_vec()
            } else if !trns.is_empty() {
                match (info.color_type, trns.len()) {
                    (png::ColorType::Grayscale, 1) => {
                        transparency_kind = 1;
                        transparency_key[0] = u32::from(trns[0]);
                    }
                    (png::ColorType::Grayscale, 2) => {
                        transparency_kind = 1;
                        transparency_key[0] = u32::from(u16::from_be_bytes([trns[0], trns[1]]));
                    }
                    (png::ColorType::Rgb, 3) => {
                        transparency_kind = 2;
                        for i in 0..3 {
                            transparency_key[i] = u32::from(trns[i]);
                        }
                    }
                    (png::ColorType::Rgb, 6) => {
                        transparency_kind = 2;
                        for i in 0..3 {
                            transparency_key[i] =
                                u32::from(u16::from_be_bytes([trns[i * 2], trns[i * 2 + 1]]));
                        }
                    }
                    _ => {
                        return Err(fail(format!(
                            "embedded PNG transparency key is malformed for {:?} with {} bytes",
                            info.color_type,
                            trns.len()
                        )));
                    }
                }
                Vec::new()
            } else {
                Vec::new()
            };
            let output_size = reader.output_buffer_size();
            if output_size as u64 != expected {
                return Err(fail("embedded PNG decoder changed its raw sample layout"));
            }
            let mut samples = vec![0u8; output_size];
            let frame = reader.next_frame(&mut samples).map_err(|_| fail_decode())?;
            if frame.width != width || frame.height != height || frame.buffer_size() != output_size
            {
                return Err(fail("embedded PNG frame dimensions changed during decode"));
            }
            (
                width,
                height,
                channels,
                bits_per_channel,
                row_bytes as u32,
                Arc::<[u8]>::from(samples),
                Arc::<[u8]>::from(palette_rgb),
                Arc::<[u8]>::from(palette_alpha),
                transparency_kind,
                transparency_key,
                indexed,
            )
        }
        ImageKind::JPEG(encoded) | ImageKind::GIF(encoded) | ImageKind::WEBP(encoded) => {
            if encoded.len() > MAX_EMBEDDED_IMAGE_BYTES {
                return Err(fail("embedded SVG image exceeds the encoded byte limit"));
            }
            let format = match image.kind() {
                ImageKind::JPEG(_) => image::ImageFormat::Jpeg,
                ImageKind::GIF(_) => image::ImageFormat::Gif,
                ImageKind::WEBP(_) => image::ImageFormat::WebP,
                _ => unreachable!(),
            };
            let mut reader =
                image::ImageReader::with_format(std::io::Cursor::new(encoded.as_slice()), format);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(MAX_EMBEDDED_DIMENSION);
            limits.max_image_height = Some(MAX_EMBEDDED_DIMENSION);
            limits.max_alloc = Some(remaining_budget.min(MAX_DECODED_IMAGE_BYTES));
            reader.limits(limits);
            let decoded = reader.decode().map_err(|_| fail_decode())?;
            let decoded = crate::gpu_media::DecodedRaster::from_dynamic_image(&decoded, false)
                .map_err(|_| fail_decode())?;
            if decoded.sample_bits != 8
                || decoded.width > MAX_EMBEDDED_DIMENSION
                || decoded.height > MAX_EMBEDDED_DIMENSION
            {
                return Err(fail("embedded raster decoder returned unsupported samples"));
            }
            (
                decoded.width,
                decoded.height,
                decoded.channels,
                decoded.sample_bits,
                decoded.width * decoded.channels,
                decoded.bytes,
                Arc::<[u8]>::from([]),
                Arc::<[u8]>::from([]),
                0,
                [0; 3],
                false,
            )
        }
        ImageKind::SVG(_) => {
            return Err(fail(
                "nested SVG trees must be expanded as GPU path operations",
            ));
        }
    };
    let expected_size = image.size();
    if (expected_size.width() - width as f32).abs() > 0.01
        || (expected_size.height() - height as f32).abs() > 0.01
    {
        return Err(fail(
            "embedded image dimensions do not match the parsed SVG tree",
        ));
    }
    Ok(SvgRasterSource {
        width,
        height,
        channels,
        bits_per_channel,
        row_bytes,
        samples,
        palette_rgb,
        palette_alpha,
        transparency_kind,
        transparency_key,
        indexed,
        pdf_raw_layout: 0,
    })
}

fn decode_pdf_raw_pixels(
    image: &resvg::usvg::Image,
    raw: &PdfImageRawPixels,
) -> Result<SvgRasterSource> {
    let (channels, format_code) = match raw.format {
        PdfImagePixelFormat::Rgb8 => (3, 1),
        PdfImagePixelFormat::Rgbx8 => (4, 2),
        PdfImagePixelFormat::Gray8 => (1, 3),
        PdfImagePixelFormat::Rgba8 => (4, 4),
    };
    let alpha_code = match raw.alpha_mode {
        PdfImageAlphaMode::Opaque => 0,
        PdfImageAlphaMode::Straight => 1,
        PdfImageAlphaMode::Premultiplied => 2,
    };
    let expected_size = image.size();
    if raw.width == 0
        || raw.height == 0
        || raw.width > MAX_EMBEDDED_DIMENSION
        || raw.height > MAX_EMBEDDED_DIMENSION
        || (raw.width as f32 - expected_size.width()).abs() > 0.01
        || (raw.height as f32 - expected_size.height()).abs() > 0.01
        || (raw.format != PdfImagePixelFormat::Rgba8 && raw.alpha_mode != PdfImageAlphaMode::Opaque)
    {
        return Err(fail("PDF raw image dimensions or alpha layout are invalid"));
    }
    let min_row = u64::from(raw.width)
        .checked_mul(u64::from(channels))
        .ok_or_else(|| fail("PDF raw image row size overflowed"))?;
    let total = u64::from(raw.row_bytes)
        .checked_mul(u64::from(raw.height))
        .filter(|bytes| *bytes <= MAX_DECODED_IMAGE_BYTES)
        .ok_or_else(|| fail("PDF raw image byte size exceeds its bound"))?;
    if u64::from(raw.row_bytes) < min_row || total != raw.bytes.len() as u64 {
        return Err(fail("PDF raw image row stride or byte length is invalid"));
    }
    Ok(SvgRasterSource {
        width: raw.width,
        height: raw.height,
        channels,
        bits_per_channel: 8,
        row_bytes: raw.row_bytes,
        samples: Arc::clone(&raw.bytes),
        palette_rgb: Arc::from([]),
        palette_alpha: Arc::from([]),
        transparency_kind: 0,
        transparency_key: [0; 3],
        indexed: false,
        pdf_raw_layout: format_code | (alpha_code << 8),
    })
}

const SVG_LINEAR_MAX_GROUPS_X: u32 = 65_535;
const SVG_PREPARED_FILL_CACHE_BYTES: u64 = 128 * 1024 * 1024;

struct SvgPreparedFill {
    cached: Option<crate::vector_coverage::PreparedFill>,
    upload_bytes: u64,
    canvas: [u32; 2],
    /// Strictly recognized already-transformed device-space axis rectangle.
    rect_bounds: Option<[f32; 4]>,
}

enum SvgPreparedOperation {
    None,
    Paint(Option<SvgPreparedFill>),
    Raster(Option<SvgPreparedFill>),
    Clip(Vec<Vec<Option<SvgPreparedFill>>>),
}

struct SvgPreparedGeometryPlan {
    operations: Vec<SvgPreparedOperation>,
    upload_bytes: Vec<u64>,
    tile_dispatches: Vec<u64>,
}

fn prepared_fill_upload_bytes(prepared: &crate::vector_coverage::PreparedFill) -> Option<u64> {
    u64::try_from(prepared.segments.len().max(1))
        .ok()?
        .checked_mul(32)?
        .checked_add(u64::try_from(prepared.ranges.len()).ok()?.checked_mul(8)?)?
        .checked_add(
            u64::try_from(prepared.indices.len().max(1))
                .ok()?
                .checked_mul(4)?,
        )
}

fn prepared_fill_host_bytes(prepared: &crate::vector_coverage::PreparedFill) -> Option<u64> {
    let vector_bytes = u64::try_from(prepared.segments.capacity())
        .ok()?
        .checked_mul(32)?
        .checked_add(
            u64::try_from(prepared.ranges.capacity())
                .ok()?
                .checked_mul(8)?,
        )?
        .checked_add(
            u64::try_from(prepared.indices.capacity())
                .ok()?
                .checked_mul(4)?,
        )?;
    vector_bytes.checked_add(u64::try_from(std::mem::size_of_val(prepared)).ok()?)
}

fn svg_fill_tile_count(
    path: &resvg::tiny_skia::Path,
    canvas: [u32; 2],
    margin: f32,
) -> Option<u64> {
    let Some(bounds) = path.compute_tight_bounds() else {
        return Some(0);
    };
    let x0 = ((bounds.left() - margin).floor() as i64).clamp(0, i64::from(canvas[0])) as u32;
    let y0 = ((bounds.top() - margin).floor() as i64).clamp(0, i64::from(canvas[1])) as u32;
    let x1 = ((bounds.right() + margin).ceil() as i64).clamp(0, i64::from(canvas[0])) as u32;
    let y1 = ((bounds.bottom() + margin).ceil() as i64).clamp(0, i64::from(canvas[1])) as u32;
    if x1 <= x0 || y1 <= y0 {
        return Some(0);
    }
    u64::from((x1 - 1) / SVG_COVERAGE_TILE - x0 / SVG_COVERAGE_TILE + 1).checked_mul(u64::from(
        (y1 - 1) / SVG_COVERAGE_TILE - y0 / SVG_COVERAGE_TILE + 1,
    ))
}

fn prepare_svg_geometry_plan(
    geometry: &OutlinedSvgGeometry,
    cancelled: &dyn Fn() -> bool,
) -> Result<SvgPreparedGeometryPlan> {
    prepare_svg_geometry_plan_with_cache_limit(geometry, cancelled, SVG_PREPARED_FILL_CACHE_BYTES)
}

fn prepare_svg_geometry_plan_with_cache_limit(
    geometry: &OutlinedSvgGeometry,
    cancelled: &dyn Fn() -> bool,
    cache_limit: u64,
) -> Result<SvgPreparedGeometryPlan> {
    use crate::vector_coverage::{prepare_tiny_path_fill_centered, PreparedFill};

    let mut operations = Vec::with_capacity(geometry.operations.len());
    let mut upload_bytes = Vec::with_capacity(geometry.operations.len());
    let mut tile_dispatches = Vec::with_capacity(geometry.operations.len());
    let mut cached_host_bytes = 0u64;
    let mut group_stack = Vec::<[u32; 2]>::with_capacity(geometry.max_isolation_depth);
    let mut pattern_stack = Vec::<(usize, usize)>::with_capacity(8);
    let mut mask_canvas_depth = 0usize;
    let plan_clip_rectangles = geometry
        .operations
        .iter()
        .filter_map(|operation| match operation {
            SvgOperation::ApplyClipMask { masks } => Some(masks),
            _ => None,
        })
        .flat_map(|masks| masks.iter().flatten())
        .map(|shape| crate::gpu_axis_rect::axis_aligned_rect_bounds(&shape.path));
    let allow_root_rect_paint =
        crate::gpu_axis_rect::clips_allow_separate_area_coverage(plan_clip_rectangles);
    let has_pdf_paint = geometry.operations.iter().any(|operation| {
        matches!(
            operation,
            SvgOperation::Paint(paint) | SvgOperation::Hairline(paint)
                if paint.paint.pdf_rgba.is_some() || paint.paint.pdf_axial.is_some()
        )
    });
    for operation in &geometry.operations {
        if cancelled() {
            return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
        }
        let regular_canvas = group_stack
            .last()
            .copied()
            .unwrap_or([geometry.width, geometry.height]);
        let paint_canvas = pattern_stack
            .last()
            .filter(|(_, depth)| group_stack.len() == *depth)
            .map(|(slot, _)| geometry.pattern_canvas_sizes[*slot])
            .unwrap_or(regular_canvas);
        let mut operation_bytes = 0u64;
        let mut operation_tile_dispatches = 0u64;
        let mut cache_fill = |fill: PreparedFill, canvas: [u32; 2]| -> Result<SvgPreparedFill> {
            let gpu_bytes = prepared_fill_upload_bytes(&fill)
                .ok_or_else(|| fail("prepared SVG geometry byte count overflow"))?;
            if gpu_bytes > SVG_MAX_GEOMETRY_BYTES {
                return Err(fail("prepared geometry exceeds the GPU buffer budget"));
            }
            operation_bytes = operation_bytes
                .checked_add(gpu_bytes)
                .ok_or_else(|| fail("prepared SVG geometry byte count overflow"))?;
            let host_bytes = prepared_fill_host_bytes(&fill)
                .ok_or_else(|| fail("prepared SVG host geometry byte count overflow"))?;
            let cached = if cached_host_bytes
                .checked_add(host_bytes)
                .is_some_and(|total| total <= cache_limit)
            {
                cached_host_bytes += host_bytes;
                Some(fill)
            } else {
                None
            };
            Ok(SvgPreparedFill {
                cached,
                upload_bytes: gpu_bytes,
                canvas,
                rect_bounds: None,
            })
        };
        let prepared_operation = match operation {
            SvgOperation::Paint(paint) | SvgOperation::Hairline(paint) => {
                if paint.hairline_fixed.is_some() || paint.paint.opacity <= 0.0 {
                    SvgPreparedOperation::None
                } else if svg_fill_tile_count(&paint.path, paint_canvas, 0.0)
                    .ok_or_else(|| fail("outlined SVG tile count overflow"))?
                    == 0
                {
                    SvgPreparedOperation::Paint(None)
                } else {
                    let rect_bounds = if crate::gpu_axis_rect::rect_paint_fast_path_allowed(
                        paint.paint.pdf_rgba.is_some(),
                        paint.kind == SvgPaintKind::Fill,
                        group_stack.is_empty(),
                        pattern_stack.is_empty(),
                        mask_canvas_depth == 0,
                        allow_root_rect_paint,
                    ) {
                        crate::gpu_axis_rect::axis_aligned_rect_bounds(&paint.path)
                    } else {
                        None
                    };
                    if let Some(rect_bounds) = rect_bounds {
                        SvgPreparedOperation::Paint(Some(SvgPreparedFill {
                            cached: None,
                            upload_bytes: 0,
                            canvas: paint_canvas,
                            rect_bounds: Some(rect_bounds),
                        }))
                    } else {
                        let winding = paint.kind == SvgPaintKind::Stroke
                            || paint.rule == SvgFillRule::Winding;
                        let fill = prepare_tiny_path_fill_centered(
                            &paint.path,
                            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                            paint_canvas[0],
                            paint_canvas[1],
                            winding,
                        )
                        .ok_or_else(|| fail("outlined text path exceeds GPU geometry bounds"))?;
                        SvgPreparedOperation::Paint(Some(cache_fill(fill, paint_canvas)?))
                    }
                }
            }
            SvgOperation::Raster(raster) => {
                let tile_count = svg_fill_tile_count(&raster.path, regular_canvas, 0.0)
                    .ok_or_else(|| fail("embedded image tile count overflow"))?;
                if tile_count == 0 {
                    SvgPreparedOperation::Raster(None)
                } else {
                    operation_tile_dispatches = tile_count
                        .checked_mul(2)
                        .ok_or_else(|| fail("embedded image tile count overflow"))?;
                    let fill = prepare_tiny_path_fill_centered(
                        &raster.path,
                        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                        regular_canvas[0],
                        regular_canvas[1],
                        true,
                    )
                    .ok_or_else(|| fail("embedded image rectangle exceeds GPU geometry bounds"))?;
                    SvgPreparedOperation::Raster(Some(cache_fill(fill, regular_canvas)?))
                }
            }
            SvgOperation::ApplyClipMask { masks } => {
                let clip_canvas = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail("SVG clip path has no isolated group canvas"))?;
                let mut prepared_layers = Vec::with_capacity(masks.len());
                for layer in masks {
                    let mut prepared_shapes = Vec::with_capacity(layer.len());
                    for shape in layer {
                        if cancelled() {
                            return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
                        }
                        let tile_count = svg_fill_tile_count(&shape.path, clip_canvas, 0.0)
                            .ok_or_else(|| fail("SVG clip tile count overflow"))?;
                        if tile_count == 0 {
                            prepared_shapes.push(None);
                            continue;
                        }
                        operation_tile_dispatches = operation_tile_dispatches
                            .checked_add(
                                tile_count
                                    .checked_mul(2)
                                    .ok_or_else(|| fail("SVG clip tile count overflow"))?,
                            )
                            .ok_or_else(|| fail("SVG clip tile count overflow"))?;
                        let rect_bounds = has_pdf_paint
                            .then(|| crate::gpu_axis_rect::axis_aligned_rect_bounds(&shape.path))
                            .flatten()
                            .filter(|bounds| crate::gpu_axis_rect::pixel_aligned_clip(*bounds));
                        if let Some(rect_bounds) = rect_bounds {
                            prepared_shapes.push(Some(SvgPreparedFill {
                                cached: None,
                                upload_bytes: 0,
                                canvas: clip_canvas,
                                rect_bounds: Some(rect_bounds),
                            }));
                        } else {
                            let fill = prepare_tiny_path_fill_centered(
                                &shape.path,
                                [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                                clip_canvas[0],
                                clip_canvas[1],
                                shape.rule == SvgFillRule::Winding,
                            )
                            .ok_or_else(|| fail("SVG clip path exceeds GPU geometry bounds"))?;
                            prepared_shapes.push(Some(cache_fill(fill, clip_canvas)?));
                        }
                    }
                    prepared_layers.push(prepared_shapes);
                }
                SvgPreparedOperation::Clip(prepared_layers)
            }
            _ => SvgPreparedOperation::None,
        };
        operations.push(prepared_operation);
        upload_bytes.push(operation_bytes);
        tile_dispatches.push(operation_tile_dispatches);
        match operation {
            SvgOperation::BeginOpacityGroup { size, .. } => group_stack.push(*size),
            SvgOperation::EndOpacityGroup => {
                group_stack
                    .pop()
                    .ok_or_else(|| fail("SVG opacity group stack is inconsistent"))?;
            }
            SvgOperation::BeginPatternCanvas { slot } => {
                if *slot >= geometry.pattern_canvas_sizes.len() {
                    return Err(fail("SVG pattern canvas slot is invalid"));
                }
                pattern_stack.push((*slot, group_stack.len()));
            }
            SvgOperation::EndPatternCanvas { slot } => {
                let (active, base_group_depth) = pattern_stack
                    .pop()
                    .ok_or_else(|| fail("SVG pattern canvas stack is inconsistent"))?;
                if active != *slot || group_stack.len() != base_group_depth {
                    return Err(fail("SVG pattern canvas stack is inconsistent"));
                }
            }
            SvgOperation::BeginMaskCanvas { .. } => {
                mask_canvas_depth = mask_canvas_depth
                    .checked_add(1)
                    .ok_or_else(|| fail("SVG mask canvas depth overflow"))?;
            }
            SvgOperation::EndMaskCanvas => {
                mask_canvas_depth = mask_canvas_depth
                    .checked_sub(1)
                    .ok_or_else(|| fail("SVG mask canvas stack is inconsistent"))?;
            }
            _ => {}
        }
    }
    if !group_stack.is_empty() || !pattern_stack.is_empty() || mask_canvas_depth != 0 {
        return Err(fail("SVG geometry preparation stacks are not balanced"));
    }
    Ok(SvgPreparedGeometryPlan {
        operations,
        upload_bytes,
        tile_dispatches,
    })
}

fn svg_linear_dispatch_shape(groups: u32) -> (u32, u32) {
    (
        groups.min(SVG_LINEAR_MAX_GROUPS_X),
        groups.div_ceil(SVG_LINEAR_MAX_GROUPS_X),
    )
}

fn dispatch_svg_linear(pass: &mut wgpu::ComputePass<'_>, groups: u32) {
    let (groups_x, groups_y) = svg_linear_dispatch_shape(groups);
    pass.dispatch_workgroups(groups_x, groups_y, 1);
}

fn svg_geometry_upload_reservation(events: &[(u64, bool, bool, u64)]) -> Option<u64> {
    let mut operation_count = 0u64;
    let mut live_bytes = 0u64;
    let mut peak_bytes = 0u64;
    for &(upload_bytes, advances, checks_wait, _) in events {
        live_bytes = live_bytes.checked_add(upload_bytes)?;
        peak_bytes = peak_bytes.max(live_bytes);
        if advances {
            operation_count = operation_count.checked_add(1)?;
        }
        if checks_wait && operation_count.is_multiple_of(SVG_GEOMETRY_IN_FLIGHT) {
            live_bytes = 0;
        }
    }
    (peak_bytes <= 1024 * 1024 * 1024).then_some(peak_bytes)
}

fn svg_paint_batch_resource_reservation(events: &[(u64, bool, bool, u64)]) -> Option<u64> {
    let mut operation_count = 0u64;
    let mut live_tiles = 0u64;
    let mut peak_tiles = 0u64;
    for &(_, advances, checks_wait, paint_tiles) in events {
        live_tiles = live_tiles.checked_add(paint_tiles)?;
        peak_tiles = peak_tiles.max(live_tiles);
        if advances {
            operation_count = operation_count.checked_add(1)?;
        }
        if checks_wait && operation_count.is_multiple_of(SVG_GEOMETRY_IN_FLIGHT) {
            live_tiles = 0;
        }
    }
    peak_tiles.checked_mul(SVG_PAINT_TILE_UNIFORM_BYTES + SVG_PAINT_TILE_BIND_GROUP_BUDGET_BYTES)
}

fn fail_gpu(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_VECTOR_ERROR", "gpu-svg", &message.to_string())
}

fn svg_pipeline(
    context: &GpuContext,
    cache: &'static OnceLock<Mutex<Option<Arc<wgpu::ComputePipeline>>>>,
    label: &'static str,
    source: &'static str,
    entries: &[wgpu::BindGroupLayoutEntry],
) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = cache.get_or_init(|| Mutex::new(None));
    let mut guard = cache
        .lock()
        .map_err(|_| fail_gpu(format!("{label} cache lock poisoned")))?;
    if let Some(pipeline) = guard.as_ref() {
        return Ok(pipeline.clone());
    }
    let _lock = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail_gpu("shared GPU pipeline lock poisoned"))?;
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries,
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(&bind_layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        }),
    );
    if let Some(problem) = pollster::block_on(scope.pop()) {
        return Err(fail_gpu(problem));
    }
    *guard = Some(pipeline.clone());
    Ok(pipeline)
}

fn svg_layout_entry(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty,
        count: None,
    }
}

fn svg_storage_buffer(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    svg_layout_entry(
        binding,
        wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    )
}

fn svg_read_only_storage_buffer(binding: u32) -> wgpu::BindGroupLayoutEntry {
    svg_storage_buffer(binding, true)
}

fn svg_read_write_storage_buffer(binding: u32) -> wgpu::BindGroupLayoutEntry {
    svg_storage_buffer(binding, false)
}

fn padded_storage_bytes(length: usize) -> Option<u64> {
    let length = u64::try_from(length).ok()?.max(4);
    length.checked_add(3).map(|value| value & !3)
}

fn pad_bytes(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().max(4).div_ceil(4) * 4, 0);
}

fn padded_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(bytes.len().max(4).div_ceil(4) * 4);
    result.extend_from_slice(bytes);
    pad_bytes(&mut result);
    result
}

fn svg_uniform(context: &GpuContext, label: &'static str, bytes: &[u8]) -> wgpu::Buffer {
    context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        })
}

fn f32_slice_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn wait_svg(context: &GpuContext, submission: wgpu::SubmissionIndex) -> Result<()> {
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|failure| fail_gpu(format!("outlined SVG GPU work did not finish: {failure}")))?;
    Ok(())
}

/// Rasterize the bounded path-only SVG subset used by app-generated outlined
/// text. Geometry parsing and font shaping are CPU work; coverage, ordered
/// sRGB-byte source-over, and conversion into the renderer's premultiplied
/// linear frame are GPU work. This emits an intrinsic-size source frame for
/// the regular GPU layer-transform path to place in the composition.
pub(crate) fn render_outlined_svg(
    bytes: &[u8],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    render_svg_with_profile(
        bytes,
        time,
        depth,
        hdr,
        cancelled,
        SvgRenderProfile::OutlinedText,
        None,
    )
}

/// Render an imported SVG using the legacy vector-asset sizing contract:
/// preserve intrinsic dimensions unless the document exceeds 1920×1080,
/// then scale it uniformly to fit without upscaling. The parser still refuses
/// external resources and unsupported SVG constructs.
pub(crate) fn render_vector_svg(
    bytes: &[u8],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    render_svg_with_profile(
        bytes,
        time,
        depth,
        hdr,
        cancelled,
        SvgRenderProfile::ImportedVector,
        None,
    )
}

/// Render PDF-generated SVG while retaining source float paints supplied by
/// the PDF importer. The ordinary SVG entrypoint intentionally keeps usvg's
/// byte paint conversion.
pub(crate) fn render_vector_svg_with_pdf_paints(
    bytes: &[u8],
    sidecar: &PdfPaintSidecar,
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    validate_pdf_paint_sidecar(sidecar)?;
    render_svg_with_profile(
        bytes,
        time,
        depth,
        hdr,
        cancelled,
        SvgRenderProfile::ImportedVector,
        Some(sidecar),
    )
}

#[derive(Clone, Copy)]
enum SvgRenderProfile {
    OutlinedText,
    ImportedVector,
}

pub(crate) fn record_svg_queue_submission() {
    #[cfg(test)]
    SVG_QUEUE_SUBMISSION_COUNT.with(|count| count.set(count.get() + 1));
}

fn record_svg_paint_tile() {
    #[cfg(test)]
    SVG_PAINT_TILES_RECORDED.with(|count| count.set(count.get() + 1));
}

#[cfg(test)]
fn svg_test_queue_submission_count() -> u64 {
    SVG_QUEUE_SUBMISSION_COUNT.with(std::cell::Cell::get)
}

#[cfg(test)]
fn svg_test_paint_tiles_recorded() -> u64 {
    SVG_PAINT_TILES_RECORDED.with(std::cell::Cell::get)
}

fn render_svg_with_profile(
    bytes: &[u8],
    time: crate::document::Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
    profile: SvgRenderProfile,
    pdf_sidecar: Option<&PdfPaintSidecar>,
) -> Result<GpuFrame> {
    #[cfg(test)]
    SVG_QUEUE_SUBMISSION_COUNT.with(|count| count.set(0));
    #[cfg(test)]
    SVG_PAINT_TILES_RECORDED.with(|count| count.set(0));

    #[cfg(test)]
    let trace_target = SVG_GRADIENT_TRACE_TARGET.with(|target| target.take());
    #[cfg(test)]
    let raster_trace_target = SVG_RASTER_TRACE_TARGET.with(|target| target.take());
    #[cfg(test)]
    let group_trace_target = SVG_GROUP_TRACE_TARGET.with(|target| target.take());
    #[cfg(test)]
    let mask_trace_target = SVG_MASK_TRACE_TARGET.with(|target| target.take());
    #[cfg(test)]
    let color_matrix_trace_target = SVG_COLOR_MATRIX_TRACE_TARGET.with(|target| target.take());
    #[cfg(test)]
    let convolve_trace_target = SVG_CONVOLVE_TRACE_TARGET.with(|target| target.take());
    #[cfg(test)]
    let displacement_trace_target = SVG_DISPLACEMENT_TRACE_TARGET.with(|target| target.take());
    #[cfg(test)]
    let turbulence_trace_target = SVG_TURBULENCE_TRACE_TARGET.with(|target| target.take());
    #[cfg(test)]
    let mut iir_trace_target = SVG_IIR_TRACE_TARGET.with(|target| target.take());
    #[cfg(not(test))]
    let trace_target: Option<[u32; 2]> = None;
    #[cfg(not(test))]
    let raster_trace_target: Option<[u32; 2]> = None;
    #[cfg(not(test))]
    let color_matrix_trace_target: Option<[u32; 2]> = None;
    #[cfg(not(test))]
    let convolve_trace_target: Option<[u32; 2]> = None;
    #[cfg(not(test))]
    let displacement_trace_target: Option<[u32; 2]> = None;
    #[cfg(not(test))]
    let turbulence_trace_target: Option<[u32; 2]> = None;
    #[cfg(test)]
    SVG_GRADIENT_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    #[cfg(test)]
    SVG_RASTER_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    #[cfg(test)]
    SVG_GROUP_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    #[cfg(test)]
    SVG_MASK_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    #[cfg(test)]
    SVG_COLOR_MATRIX_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    #[cfg(test)]
    SVG_CONVOLVE_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    #[cfg(test)]
    SVG_DISPLACEMENT_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    #[cfg(test)]
    SVG_TURBULENCE_TRACE_RESULT.with(|result| *result.borrow_mut() = None);
    if cancelled() {
        return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
    }
    let geometry = match profile {
        SvgRenderProfile::OutlinedText => outlined_text_geometry_cancelable(bytes, cancelled)?,
        SvgRenderProfile::ImportedVector => {
            vector_svg_geometry_with_pdf_sidecar(bytes, cancelled, pdf_sidecar)?
        }
    };
    let width = geometry.width;
    let height = geometry.height;
    let count = u64::from(width)
        .checked_mul(u64::from(height))
        .filter(|count| {
            let limit = match profile {
                SvgRenderProfile::OutlinedText => MAX_SVG_PIXELS,
                SvgRenderProfile::ImportedVector => MAX_IMPORTED_VECTOR_PIXELS,
            };
            *count > 0 && *count <= limit
        })
        .ok_or_else(|| fail("outlined text pixel count exceeds its bound"))?;
    let prepared_geometry = prepare_svg_geometry_plan(&geometry, cancelled)?;
    let context = crate::gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "gpu-svg", &message))?;
    let device_limits = context.device.limits();
    let packed_bytes = count
        .checked_mul(4)
        .ok_or_else(|| fail("outlined text buffer size overflow"))?;
    let output_bytes = count
        .checked_mul(16)
        .ok_or_else(|| fail("outlined text output texture size overflow"))?;
    if packed_bytes > device_limits.max_storage_buffer_binding_size
        || packed_bytes > device_limits.max_buffer_size
    {
        return Err(fail("outlined text exceeds the GPU storage-buffer limit"));
    }
    let coverage_bytes = u64::from(SVG_COVERAGE_TILE)
        .checked_mul(u64::from(SVG_COVERAGE_TILE))
        .and_then(|pixels| pixels.checked_mul(8))
        .ok_or_else(|| fail("outlined text coverage size overflow"))?;
    let group_buffer_sizes = geometry.group_canvas_sizes.clone();
    if group_buffer_sizes.len() != geometry.max_isolation_depth {
        return Err(fail("outlined SVG group canvas plan is inconsistent"));
    }
    let group_bytes = group_buffer_sizes
        .iter()
        .try_fold(0u64, |sum, size| {
            let bytes = u64::from(size[0])
                .checked_mul(u64::from(size[1]))?
                .checked_mul(4)?;
            sum.checked_add(bytes)
        })
        .ok_or_else(|| fail("outlined SVG group scratch budget overflow"))?;
    let pattern_bytes = geometry
        .pattern_canvas_sizes
        .iter()
        .try_fold(0u64, |sum, size| {
            let bytes = u64::from(size[0])
                .checked_mul(u64::from(size[1]))?
                .checked_mul(4)?;
            sum.checked_add(bytes)
        })
        .ok_or_else(|| fail("outlined SVG pattern tile budget overflow"))?;
    let has_clip_masks = geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyClipMask { .. }));
    let has_rendered_masks = geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::BeginMaskCanvas { .. }));
    let clip_mask_bytes = if has_clip_masks {
        group_buffer_sizes
            .iter()
            .map(|size| u64::from(size[0]) * u64::from(size[1]) * 4)
            .max()
            .unwrap_or(4)
    } else {
        0
    };
    if group_buffer_sizes
        .iter()
        .chain(geometry.pattern_canvas_sizes.iter())
        .any(|size| {
            u64::from(size[0]) * u64::from(size[1]) * 4
                > device_limits.max_storage_buffer_binding_size
                || u64::from(size[0]) * u64::from(size[1]) * 4 > device_limits.max_buffer_size
        })
        || clip_mask_bytes > device_limits.max_storage_buffer_binding_size
        || clip_mask_bytes > device_limits.max_buffer_size
    {
        return Err(fail(
            "outlined SVG opacity group exceeds GPU storage limits",
        ));
    }
    let image_source_bytes = geometry
        .operations
        .iter()
        .filter_map(|operation| match operation {
            SvgOperation::Raster(raster) => Some(
                padded_storage_bytes(raster.source.samples.len())?.checked_add(
                    padded_storage_bytes(
                        raster.source.palette_rgb.len() + raster.source.palette_alpha.len(),
                    )?,
                )?,
            ),
            _ => None,
        })
        .try_fold(0u64, |sum, bytes| sum.checked_add(bytes))
        .ok_or_else(|| fail("embedded SVG GPU sample buffer size overflow"))?;
    let color_matrix_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyColorMatrix { .. }))
        .count() as u64;
    let color_matrix_bytes = if color_matrix_count == 0 {
        0
    } else {
        // Trace scratch stays resident; each operation owns a 128-byte uniform.
        64 + color_matrix_count * 128
    };
    let component_transfer_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyComponentTransfer { .. }))
        .count() as u64;
    let component_transfer_bytes = component_transfer_count * (1024 + 32);
    let filter_composite_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyByteComposite { .. }))
        .count() as u64;
    let filter_merge_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyByteMerge { .. }))
        .count() as u64;
    let filter_offset_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyByteOffset { .. }))
        .count() as u64;
    let filter_blur_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyGaussianBoxBlur { .. }))
        .count() as u64;
    let filter_morphology_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyMorphology { .. }))
        .count() as u64;
    let filter_convolve_coefficients = geometry
        .operations
        .iter()
        .map(|operation| match operation {
            SvgOperation::ApplyConvolveMatrix { coefficients, .. } => coefficients.len() as u64,
            _ => 0,
        })
        .sum::<u64>();
    let filter_convolve_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyConvolveMatrix { .. }))
        .count() as u64;
    let displacement_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyDisplacementMap { .. }))
        .count() as u64;
    let turbulence_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyTurbulence { .. }))
        .count() as u64;
    let lighting_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyDistantLighting { .. }))
        .count() as u64;
    let has_iir_blur = geometry.operations.iter().any(|operation| {
        matches!(
            operation,
            SvgOperation::ApplyGaussianBoxBlur { iir: Some(_), .. }
        )
    });
    let iir_normalization_lut_bytes = if has_iir_blur { 256u64 * 8 } else { 0 };
    let iir_scratch_bytes = if has_iir_blur {
        group_buffer_sizes
            .iter()
            .map(|size| {
                u64::from(size[0])
                    .checked_mul(u64::from(size[1]))
                    .and_then(|pixels| pixels.checked_mul(16))
            })
            .collect::<Option<Vec<_>>>()
            .and_then(|sizes| sizes.into_iter().max())
            .ok_or_else(|| fail("SVG IIR scratch size overflow"))?
    } else {
        0
    };
    let drop_shadow_count = geometry
        .operations
        .iter()
        .filter(|operation| matches!(operation, SvgOperation::ApplyDropShadowComposite { .. }))
        .count() as u64;
    let filter_merge_input_count = geometry
        .operations
        .iter()
        .map(|operation| match operation {
            SvgOperation::ApplyByteMerge { inputs, .. } => inputs.len() as u64,
            _ => 0,
        })
        .sum::<u64>();
    let filter_composite_bytes = (filter_composite_count + filter_merge_input_count + filter_offset_count) * 64
            + filter_merge_count * 64
            + filter_blur_count * 11 * 64
            + filter_morphology_count * 64
            + filter_convolve_count * 80
            + displacement_count * 80
            + turbulence_count * (514 * 4 + 4 * 514 * 4 * 4 + 160)
            + lighting_count * 112
            // Each coefficient has a 256-entry f32 product table. CPU scalar
            // preparation preserves the pinned Rust operation order; pixels
            // and ordered accumulation remain GPU-resident.
            + filter_convolve_coefficients * 1028
            + drop_shadow_count * 64;
    let color_space_lut_bytes = if color_matrix_count
        + component_transfer_count
        + filter_composite_count
        + filter_merge_count
        + filter_offset_count
        + filter_blur_count
        + filter_morphology_count
        + filter_convolve_count
        + displacement_count
        + turbulence_count
        + lighting_count
        + drop_shadow_count
        == 0
    {
        0
    } else {
        512 * 4
    };
    let mut planned_group_depth = 0usize;
    let mut filter_graph_bytes = 0u64;
    for operation in &geometry.operations {
        match operation {
            SvgOperation::BeginOpacityGroup { .. } => planned_group_depth += 1,
            SvgOperation::EndOpacityGroup => {
                planned_group_depth = planned_group_depth.saturating_sub(1);
            }
            SvgOperation::BeginFilterGraph { result_count } => {
                let depth = planned_group_depth
                    .checked_sub(1)
                    .ok_or_else(|| fail("SVG filter graph has no isolated canvas"))?;
                let size = *group_buffer_sizes
                    .get(depth)
                    .ok_or_else(|| fail("SVG filter graph canvas depth is invalid"))?;
                let canvas_bytes = u64::from(size[0])
                    .checked_mul(u64::from(size[1]))
                    .and_then(|pixels| pixels.checked_mul(4))
                    .ok_or_else(|| fail("SVG filter graph canvas size overflow"))?;
                let buffer_count = u64::try_from(*result_count)
                    .ok()
                    .and_then(|count| count.checked_add(2))
                    .ok_or_else(|| fail("SVG filter graph result count overflow"))?;
                filter_graph_bytes = filter_graph_bytes
                    .checked_add(
                        canvas_bytes
                            .checked_mul(buffer_count)
                            .ok_or_else(|| fail("SVG filter graph scratch size overflow"))?,
                    )
                    .ok_or_else(|| fail("SVG filter graph scratch size overflow"))?;
            }
            _ => {}
        }
    }
    let batch_canvas_width = group_buffer_sizes
        .iter()
        .chain(geometry.pattern_canvas_sizes.iter())
        .map(|size| size[0])
        .chain(std::iter::once(width))
        .max()
        .unwrap_or(width);
    let batch_canvas_height = group_buffer_sizes
        .iter()
        .chain(geometry.pattern_canvas_sizes.iter())
        .map(|size| size[1])
        .chain(std::iter::once(height))
        .max()
        .unwrap_or(height);
    let max_paint_tiles = u64::from(batch_canvas_width.div_ceil(SVG_COVERAGE_TILE))
        .checked_mul(u64::from(batch_canvas_height.div_ceil(SVG_COVERAGE_TILE)))
        .ok_or_else(|| fail("SVG paint tile resource count overflow"))?;
    let geometry_upload_events = geometry
        .operations
        .iter()
        .enumerate()
        .map(|(index, operation)| {
            let upload_bytes = prepared_geometry.upload_bytes[index];
            let advances = matches!(
                operation,
                SvgOperation::ApplyColorMatrix { .. }
                    | SvgOperation::ApplyComponentTransfer { .. }
                    | SvgOperation::ApplyByteComposite { .. }
                    | SvgOperation::ApplyByteMerge { .. }
                    | SvgOperation::ApplyByteOffset { .. }
                    | SvgOperation::ApplyMorphology { .. }
                    | SvgOperation::ApplyConvolveMatrix { .. }
                    | SvgOperation::ApplyDisplacementMap { .. }
                    | SvgOperation::ApplyTurbulence { .. }
                    | SvgOperation::ApplyDistantLighting { .. }
                    | SvgOperation::ApplyGaussianBoxBlur { .. }
                    | SvgOperation::ApplyDropShadowComposite { .. }
                    | SvgOperation::ApplyClipMask { .. }
                    | SvgOperation::Paint(_)
                    | SvgOperation::Hairline(_)
            );
            let checks_wait = matches!(
                operation,
                SvgOperation::Paint(_) | SvgOperation::Hairline(_)
            );
            let tile_resources = if checks_wait {
                max_paint_tiles
            } else {
                prepared_geometry.tile_dispatches[index]
            };
            (upload_bytes, advances, checks_wait, tile_resources)
        })
        .collect::<Vec<_>>();
    #[cfg(test)]
    if std::env::var_os("AFS_TRACE_PDF_RESERVATION").is_some() {
        eprintln!("SVG reservation trace canvas={width}x{height} operations={} events={geometry_upload_events:?}", geometry.operations.len());
    }
    let geometry_upload_bytes = svg_geometry_upload_reservation(&geometry_upload_events)
        .ok_or_else(|| fail("SVG geometry upload reservation overflow"))?;
    let paint_batch_resource_bytes = svg_paint_batch_resource_reservation(&geometry_upload_events)
        .ok_or_else(|| fail("SVG paint batch reservation overflow"))?;
    // Reserve the operation's full live working set before allocating any
    // large resource: packed byte accumulation canvas, returned RGBA32F
    // texture, all per-depth group canvases, and coverage/filter scratch.
    // Geometry is budgeted from exact prepared buffer payloads retained until
    // the renderer's actual Paint/Hairline wait site. The host-side plan keeps
    // at most SVG_PREPARED_FILL_CACHE_BYTES; uncached fills are reproducibly
    // prepared again at their upload point.
    let reservation_bytes = packed_bytes
        .checked_add(output_bytes)
        .and_then(|bytes| bytes.checked_add(group_bytes))
        .and_then(|bytes| bytes.checked_add(pattern_bytes))
        .and_then(|bytes| bytes.checked_add(if has_rendered_masks { group_bytes } else { 0 }))
        .and_then(|bytes| bytes.checked_add(clip_mask_bytes))
        .and_then(|bytes| bytes.checked_add(image_source_bytes))
        .and_then(|bytes| bytes.checked_add(color_matrix_bytes))
        .and_then(|bytes| bytes.checked_add(component_transfer_bytes))
        .and_then(|bytes| bytes.checked_add(filter_composite_bytes))
        .and_then(|bytes| bytes.checked_add(color_space_lut_bytes))
        .and_then(|bytes| bytes.checked_add(filter_graph_bytes))
        .and_then(|bytes| bytes.checked_add(iir_scratch_bytes))
        .and_then(|bytes| bytes.checked_add(iir_normalization_lut_bytes))
        .and_then(|bytes| bytes.checked_add(coverage_bytes))
        .and_then(|bytes| bytes.checked_add(128))
        // Reserve all tile uniforms that may still be retained until the
        // renderer's actual wait site; bind-group bookkeeping is budgeted
        // separately from exact GPU buffer bytes.
        .and_then(|bytes| bytes.checked_add(paint_batch_resource_bytes))
        .and_then(|bytes| bytes.checked_add(geometry_upload_bytes))
        .ok_or_else(|| fail("outlined text transient budget overflow"))?;
    let mut reservation =
        GpuContext::reserve_transient(&context, reservation_bytes, "outlined SVG raster")?;
    if iir_scratch_bytes > context.device.limits().max_storage_buffer_binding_size {
        return Err(fail_gpu(
            "SVG Gaussian IIR scratch exceeds the GPU storage binding limit",
        ));
    }
    let iir_scratch = if has_iir_blur {
        Some(context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Outlined SVG Gaussian IIR binary64-pair scratch"),
            size: iir_scratch_bytes.max(16),
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        }))
    } else {
        None
    };
    let iir_normalization_lut = if has_iir_blur {
        let words = (0u32..=255)
            .flat_map(|byte| {
                let bits = (f64::from(byte) / 255.0).to_bits();
                [bits as u32, (bits >> 32) as u32]
            })
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        Some(
            context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("SVG IIR exact byte normalization LUT"),
                    contents: &words,
                    usage: wgpu::BufferUsages::STORAGE,
                }),
        )
    } else {
        None
    };
    let output_texture = Arc::new(create_frame_texture(
        &context,
        width,
        height,
        "Outlined SVG linear source",
    ));
    let output = GpuFrame::from_texture(
        context.clone(),
        output_texture.clone(),
        width,
        height,
        time,
        crate::render::ImageRole::Color,
        depth,
        hdr,
    )?;
    let coverage_texture = Arc::new(create_frame_texture(
        &context,
        SVG_COVERAGE_TILE,
        SVG_COVERAGE_TILE,
        "Outlined SVG operation coverage",
    ));
    let coverage_template = GpuFrame::from_texture(
        context.clone(),
        coverage_texture.clone(),
        SVG_COVERAGE_TILE,
        SVG_COVERAGE_TILE,
        time,
        crate::render::ImageRole::Color,
        depth,
        hdr,
    )?;
    let packed = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Outlined SVG sRGB byte canvas"),
        size: packed_bytes.max(4),
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let pattern_canvases = geometry
        .pattern_canvas_sizes
        .iter()
        .map(|size| {
            context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Outlined SVG GPU-generated pattern tile"),
                size: (u64::from(size[0]) * u64::from(size[1]) * 4).max(4),
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
        .collect::<Vec<_>>();
    let empty_pattern = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Outlined SVG empty pattern binding"),
            contents: &[0; 4],
            usage: wgpu::BufferUsages::STORAGE,
        });
    let group_canvases = (0..geometry.max_isolation_depth)
        .map(|depth| {
            let size = group_buffer_sizes[depth];
            let bytes = u64::from(size[0]) * u64::from(size[1]) * 4;
            context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(if depth == 0 {
                    "Outlined SVG opacity group canvas"
                } else {
                    "Outlined SVG nested opacity group canvas"
                }),
                size: bytes.max(4),
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
        .collect::<Vec<_>>();
    let mask_canvases = if has_rendered_masks {
        (0..geometry.max_isolation_depth)
            .map(|depth| {
                let size = group_buffer_sizes[depth];
                let bytes = u64::from(size[0]) * u64::from(size[1]) * 4;
                context.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Outlined SVG ordered RGBA mask canvas"),
                    size: bytes.max(4),
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let clip_mask_scratch = has_clip_masks.then(|| {
        context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Outlined SVG clip-path coverage scratch"),
            size: clip_mask_bytes.max(4),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        })
    });
    let mut group_stack =
        Vec::<(usize, f32, [i32; 2], [u32; 2])>::with_capacity(geometry.max_isolation_depth);
    let mut group_blend_modes = Vec::<u32>::with_capacity(geometry.max_isolation_depth);
    let mut mask_stack = Vec::<(usize, u32)>::with_capacity(8);
    let mut pattern_stack = Vec::<(usize, usize)>::with_capacity(8);
    let trace_zero = [0u32; 32];
    let trace_buffer = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Outlined SVG gradient trace"),
            contents: &trace_zero
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let raster_trace_zero = [0u32; 136];
    let raster_trace_buffer =
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Outlined SVG raster sample trace"),
                contents: &raster_trace_zero
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>(),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            });

    let clear = svg_pipeline(
        &context,
        &CLEAR_PIPELINE,
        "Outlined SVG clear pipeline",
        SVG_CLEAR_WGSL,
        &[svg_storage_buffer(0, false)],
    )?;
    let init_clip_mask = if has_clip_masks {
        Some(svg_pipeline(
            &context,
            &INIT_CLIP_MASK_PIPELINE,
            "Outlined SVG initialize clip mask",
            SVG_INIT_CLIP_MASK_WGSL,
            &[svg_storage_buffer(0, false)],
        )?)
    } else {
        None
    };
    let union_clip_mask = if has_clip_masks {
        Some(svg_pipeline(
            &context,
            &UNION_CLIP_MASK_PIPELINE,
            "Outlined SVG union clip coverage",
            SVG_UNION_CLIP_MASK_WGSL,
            &[
                svg_layout_entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                svg_storage_buffer(1, false),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let apply_clip_mask = if has_clip_masks {
        Some(svg_pipeline(
            &context,
            &APPLY_CLIP_MASK_PIPELINE,
            "Outlined SVG apply clip mask",
            SVG_APPLY_CLIP_MASK_WGSL,
            &[
                svg_storage_buffer(0, true),
                svg_storage_buffer(1, false),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let neutral_luma_mask_lut = if has_rendered_masks {
        Some(neutral_luma_mask_lut_buffer(&context)?)
    } else {
        None
    };
    let apply_rendered_mask = if has_rendered_masks {
        Some(svg_pipeline(
            &context,
            &APPLY_RENDERED_MASK_PIPELINE,
            "Outlined SVG apply rendered RGBA mask",
            SVG_APPLY_RENDERED_MASK_WGSL,
            &[
                svg_storage_buffer(0, true),
                svg_storage_buffer(1, false),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                ),
                svg_storage_buffer(3, true),
            ],
        )?)
    } else {
        None
    };
    let clear_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Outlined SVG clear canvas"),
            layout: &clear.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: packed.as_entire_binding(),
            }],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Clear outlined SVG canvas"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Clear outlined SVG canvas"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&clear);
        pass.set_bind_group(0, &clear_group, &[]);
        dispatch_svg_linear(&mut pass, (count as u32).div_ceil(64));
    }
    record_svg_queue_submission();
    let mut last = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&last);

    let composite_layout = [
        svg_layout_entry(
            0,
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
        ),
        svg_storage_buffer(1, false),
        svg_layout_entry(
            2,
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(128),
            },
        ),
        svg_storage_buffer(3, true),
        svg_storage_buffer(4, false),
        svg_storage_buffer(5, true),
    ];
    let composite = svg_pipeline(
        &context,
        &COMPOSITE_PIPELINE,
        "Outlined SVG byte compositor",
        SVG_COMPOSITE_WGSL,
        &composite_layout,
    )?;
    let pdf_axial_composite = if geometry.operations.iter().any(|operation| {
        matches!(operation, SvgOperation::Paint(paint) | SvgOperation::Hairline(paint) if paint.paint.pdf_axial.is_some())
    }) {
        Some(svg_pipeline(
            &context,
            &PDF_AXIAL_COMPOSITE_PIPELINE,
            "PDF SVG Type 2 axial shading compositor",
            PDF_SVG_AXIAL_COMPOSITE_WGSL,
            &[
                svg_layout_entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                svg_storage_buffer(1, false),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(176),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let hairline_composite = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::Hairline(_)))
    {
        Some(svg_pipeline(
            &context,
            &HAIRLINE_COMPOSITE_PIPELINE,
            "Outlined SVG ordered hairline compositor",
            SVG_HAIRLINE_COMPOSITE_WGSL,
            &composite_layout,
        )?)
    } else {
        None
    };
    let pdf_solid_composite = if geometry.operations.iter().any(|operation| {
        matches!(operation, SvgOperation::Paint(paint) | SvgOperation::Hairline(paint) if paint.paint.pdf_rgba.is_some())
    }) {
        Some(svg_pipeline(
            &context,
            &PDF_SOLID_COMPOSITE_PIPELINE,
            "PDF SVG original-float paint compositor",
            PDF_SVG_SOLID_COMPOSITE_WGSL,
            &[
                svg_layout_entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                svg_storage_buffer(1, false),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let group_composite = if geometry.max_isolation_depth > 0 {
        Some(svg_pipeline(
            &context,
            &GROUP_COMPOSITE_PIPELINE,
            "Outlined SVG opacity group compositor",
            SVG_GROUP_COMPOSITE_WGSL,
            &[
                svg_storage_buffer(0, true),
                svg_storage_buffer(1, false),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(48),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let color_matrix_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyColorMatrix { .. }))
    {
        Some(svg_pipeline(
            &context,
            &COLOR_MATRIX_PIPELINE,
            "Outlined SVG color matrix filter",
            SVG_COLOR_MATRIX_WGSL,
            &[
                svg_storage_buffer(0, false),
                svg_storage_buffer(1, true),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(128),
                    },
                ),
                svg_storage_buffer(3, false),
                svg_storage_buffer(4, true),
            ],
        )?)
    } else {
        None
    };
    let component_transfer_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyComponentTransfer { .. }))
    {
        Some(svg_pipeline(
            &context,
            &COMPONENT_TRANSFER_PIPELINE,
            "Outlined SVG component transfer filter",
            SVG_COMPONENT_TRANSFER_WGSL,
            &[
                svg_storage_buffer(0, false),
                svg_storage_buffer(1, true),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                ),
                svg_storage_buffer(3, true),
                svg_storage_buffer(4, true),
            ],
        )?)
    } else {
        None
    };
    let byte_composite_pipeline = if geometry.operations.iter().any(|operation| {
        matches!(
            operation,
            SvgOperation::ApplyByteComposite { .. }
                | SvgOperation::ApplyByteMerge { .. }
                | SvgOperation::ApplyByteOffset { .. }
        )
    }) {
        Some(svg_pipeline(
            &context,
            &SVG_FILTER_COMPOSITE_PIPELINE,
            "Outlined SVG filter byte compositor",
            SVG_FILTER_COMPOSITE_WGSL,
            &[
                svg_storage_buffer(0, false),
                svg_storage_buffer(1, true),
                svg_storage_buffer(2, true),
                svg_storage_buffer(3, true),
                svg_storage_buffer(4, true),
                svg_layout_entry(
                    5,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let hairline_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::Hairline(_)))
    {
        Some(svg_pipeline(
            &context,
            &SVG_HAIRLINE_PIPELINE,
            "Outlined SVG hairline coverage",
            SVG_HAIRLINE_WGSL,
            &[
                svg_layout_entry(
                    0,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
                svg_layout_entry(
                    1,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let gaussian_box_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyGaussianBoxBlur { .. }))
    {
        Some(svg_pipeline(
            &context,
            &SVG_GAUSSIAN_BOX_PIPELINE,
            "Outlined SVG Gaussian box blur",
            SVG_GAUSSIAN_BOX_WGSL,
            &[
                svg_read_write_storage_buffer(0),
                svg_read_only_storage_buffer(1),
                svg_read_only_storage_buffer(2),
                svg_read_only_storage_buffer(3),
                svg_layout_entry(
                    4,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let gaussian_iir_pipeline = if has_iir_blur {
        Some(svg_pipeline(
            &context,
            &SVG_GAUSSIAN_IIR_PIPELINE,
            "Outlined SVG Gaussian IIR blur",
            SVG_GAUSSIAN_IIR_WGSL,
            &[
                svg_read_write_storage_buffer(0),
                svg_read_only_storage_buffer(1),
                svg_read_write_storage_buffer(2),
                svg_read_only_storage_buffer(3),
                svg_read_only_storage_buffer(4),
                svg_layout_entry(
                    5,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(80),
                    },
                ),
                svg_read_only_storage_buffer(6),
            ],
        )?)
    } else {
        None
    };
    let morphology_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyMorphology { .. }))
    {
        Some(svg_pipeline(
            &context,
            &SVG_MORPHOLOGY_PIPELINE,
            "Outlined SVG morphology filter",
            SVG_MORPHOLOGY_WGSL,
            &[
                svg_read_write_storage_buffer(0),
                svg_read_only_storage_buffer(1),
                svg_read_only_storage_buffer(2),
                svg_read_only_storage_buffer(3),
                svg_layout_entry(
                    4,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let convolve_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyConvolveMatrix { .. }))
    {
        Some(svg_pipeline(
            &context,
            &SVG_CONVOLVE_PIPELINE,
            "Outlined SVG convolution filter",
            SVG_CONVOLVE_WGSL,
            &[
                svg_read_write_storage_buffer(0),
                svg_read_only_storage_buffer(1),
                svg_read_only_storage_buffer(2),
                svg_read_only_storage_buffer(3),
                svg_read_only_storage_buffer(4),
                svg_layout_entry(
                    5,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(96),
                    },
                ),
                svg_read_write_storage_buffer(6),
                svg_read_only_storage_buffer(7),
            ],
        )?)
    } else {
        None
    };
    let displacement_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyDisplacementMap { .. }))
    {
        Some(svg_pipeline(
            &context,
            &SVG_DISPLACEMENT_PIPELINE,
            "Outlined SVG displacement map",
            SVG_DISPLACEMENT_WGSL,
            &[
                svg_read_write_storage_buffer(0),
                svg_read_only_storage_buffer(1),
                svg_read_only_storage_buffer(2),
                svg_read_only_storage_buffer(3),
                svg_read_only_storage_buffer(4),
                svg_layout_entry(
                    5,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(80),
                    },
                ),
                svg_read_write_storage_buffer(6),
            ],
        )?)
    } else {
        None
    };
    let turbulence_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyTurbulence { .. }))
    {
        Some(svg_pipeline(
            &context,
            &SVG_TURBULENCE_PIPELINE,
            "Outlined SVG turbulence",
            SVG_TURBULENCE_WGSL,
            &[
                svg_read_write_storage_buffer(0),
                svg_read_only_storage_buffer(1),
                svg_read_only_storage_buffer(2),
                svg_read_only_storage_buffer(3),
                svg_read_only_storage_buffer(4),
                svg_layout_entry(
                    5,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(128),
                    },
                ),
                svg_read_write_storage_buffer(6),
            ],
        )?)
    } else {
        None
    };
    let lighting_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyDistantLighting { .. }))
    {
        Some(svg_pipeline(
            &context,
            &SVG_LIGHTING_PIPELINE,
            "Outlined SVG distant lighting",
            SVG_LIGHTING_WGSL,
            &[
                svg_read_write_storage_buffer(0),
                svg_read_only_storage_buffer(1),
                svg_read_only_storage_buffer(2),
                svg_read_only_storage_buffer(3),
                svg_layout_entry(
                    4,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(112),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let drop_shadow_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::ApplyDropShadowComposite { .. }))
    {
        Some(svg_pipeline(
            &context,
            &SVG_DROP_SHADOW_PIPELINE,
            "Outlined SVG drop shadow",
            SVG_DROP_SHADOW_WGSL,
            &[
                svg_read_write_storage_buffer(0),
                svg_read_only_storage_buffer(1),
                svg_read_only_storage_buffer(2),
                svg_read_only_storage_buffer(3),
                svg_read_only_storage_buffer(4),
                svg_layout_entry(
                    5,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                ),
            ],
        )?)
    } else {
        None
    };
    let has_byte_color_filter = color_matrix_pipeline.is_some()
        || component_transfer_pipeline.is_some()
        || byte_composite_pipeline.is_some()
        || gaussian_box_pipeline.is_some()
        || morphology_pipeline.is_some()
        || convolve_pipeline.is_some()
        || displacement_pipeline.is_some()
        || turbulence_pipeline.is_some()
        || lighting_pipeline.is_some()
        || drop_shadow_pipeline.is_some();
    let colorspace_lut_buffer = has_byte_color_filter.then(|| {
        let lut_contents = SVG_COLORSPACE_LUTS
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pinned resvg sRGB and LinearRGB byte tables"),
                contents: &lut_contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
    });
    let alpha_byte_lut = if has_byte_color_filter {
        Some(alpha_byte_lut_buffer(&context)?)
    } else {
        None
    };
    let color_matrix_trace_buffer = color_matrix_pipeline.as_ref().map(|_| {
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Outlined SVG color-matrix trace scratch"),
                contents: &[0; 64],
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            })
    });
    let convolve_trace_buffer = convolve_pipeline.as_ref().map(|_| {
        let words = if convolve_trace_target.is_some() {
            (4 + MAX_CONVOLVE_COEFFICIENTS * 6) as u64 * 4
        } else {
            4
        };
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Outlined SVG convolution trace scratch"),
                contents: &vec![0; words as usize],
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            })
    });
    let displacement_trace_buffer = displacement_pipeline.as_ref().map(|_| {
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Outlined SVG displacement trace scratch"),
                contents: &[0; 32],
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            })
    });
    let turbulence_trace_buffer = turbulence_pipeline.as_ref().map(|_| {
        context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Outlined SVG turbulence trace scratch"),
                contents: &[0; 64],
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            })
    });
    let raster_pipeline = if geometry
        .operations
        .iter()
        .any(|operation| matches!(operation, SvgOperation::Raster(_)))
    {
        Some(svg_pipeline(
            &context,
            &RASTER_PIPELINE,
            "Outlined SVG embedded raster compositor",
            SVG_RASTER_WGSL,
            &[
                svg_layout_entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                svg_storage_buffer(1, true),
                svg_storage_buffer(2, true),
                svg_storage_buffer(3, false),
                svg_layout_entry(
                    4,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(144),
                    },
                ),
                svg_storage_buffer(5, false),
            ],
        )?)
    } else {
        None
    };
    let coverage_view = coverage_texture.create_view(&Default::default());
    let mut retained_raster_buffers = Vec::<(wgpu::Buffer, wgpu::Buffer)>::new();
    let mut operation_count = 0u64;
    let mut paint_operation_count = 0u32;
    // Coverage and paint for each tile are recorded in order in one bounded
    // encoder, then submitted in groups of at most sixteen tiles.
    let mut paint_batch_encoder: Option<wgpu::CommandEncoder> = None;
    let mut paint_batch_tiles = 0u32;
    let mut active_filter_graph: Option<ActiveSvgFilterGraph> = None;
    for (operation_index, operation) in geometry.operations.iter().enumerate() {
        if cancelled() {
            paint_batch_encoder.take();
            wait_svg(&context, last)?;
            return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
        }
        if !matches!(
            operation,
            SvgOperation::Paint(_) | SvgOperation::Hairline(_)
        ) {
            if let Some(encoder) = paint_batch_encoder.take() {
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                paint_batch_tiles = 0;
            }
        }
        match operation {
            SvgOperation::BeginFilterGraph { result_count } => {
                if active_filter_graph.is_some() || *result_count == 0 {
                    return Err(fail_gpu("SVG filter graph boundaries are inconsistent"));
                }
                let (depth, _, _, _) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG filter graph has no isolated canvas"))?;
                let stride_size = group_buffer_sizes[depth];
                let byte_size = u64::from(stride_size[0]) * u64::from(stride_size[1]) * 4;
                let target = &group_canvases[depth];
                let scratch = || {
                    context.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("Outlined SVG filter graph image"),
                        size: byte_size.max(4),
                        usage: wgpu::BufferUsages::STORAGE
                            | wgpu::BufferUsages::COPY_SRC
                            | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                };
                let source_graphic = scratch();
                let results = (0..*result_count).map(|_| scratch()).collect::<Vec<_>>();
                let merge_scratch = scratch();
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Snapshot SVG SourceGraphic filter input"),
                        });
                encoder.copy_buffer_to_buffer(target, 0, &source_graphic, 0, byte_size);
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                active_filter_graph = Some(ActiveSvgFilterGraph {
                    depth,
                    byte_size,
                    source_graphic,
                    results,
                    scratch: merge_scratch,
                    last_result: None,
                });
            }
            SvgOperation::EndFilterGraph { last_result } => {
                let graph = active_filter_graph
                    .take()
                    .ok_or_else(|| fail_gpu("SVG filter graph ended without beginning"))?;
                if graph.last_result != Some(*last_result) {
                    return Err(fail_gpu("SVG filter graph result count is inconsistent"));
                }
                let target = &group_canvases[graph.depth];
                let result = graph
                    .results
                    .get(*last_result)
                    .ok_or_else(|| fail_gpu("SVG filter graph final result is missing"))?;
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply SVG filter graph result"),
                        });
                encoder.copy_buffer_to_buffer(result, 0, target, 0, graph.byte_size);
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
            }
            SvgOperation::BeginPatternCanvas { slot } => {
                let target = pattern_canvases
                    .get(*slot)
                    .ok_or_else(|| fail_gpu("SVG pattern tile slot is missing"))?;
                let size = geometry.pattern_canvas_sizes[*slot];
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Clear SVG GPU pattern tile"),
                        layout: &clear.get_bind_group_layout(0),
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: target.as_entire_binding(),
                        }],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Clear SVG GPU pattern tile"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Clear SVG GPU pattern tile"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&clear);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                pattern_stack.push((*slot, group_stack.len()));
            }
            SvgOperation::EndPatternCanvas { slot } => {
                let (active_slot, base_group_depth) = pattern_stack
                    .pop()
                    .ok_or_else(|| fail_gpu("SVG pattern canvas end is unmatched"))?;
                if active_slot != *slot || group_stack.len() != base_group_depth {
                    return Err(fail_gpu("SVG pattern canvas stack is inconsistent"));
                }
            }
            SvgOperation::BeginOpacityGroup {
                opacity,
                blend_mode,
                origin,
                size,
            } => {
                let depth = group_stack.len();
                let target = group_canvases
                    .get(depth)
                    .ok_or_else(|| fail_gpu("SVG opacity group depth exceeded its allocation"))?;
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Clear SVG opacity group canvas"),
                        layout: &clear.get_bind_group_layout(0),
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: target.as_entire_binding(),
                        }],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Clear SVG opacity group canvas"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Clear SVG opacity group canvas"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&clear);
                    pass.set_bind_group(0, &bind_group, &[]);
                    let target_pixels = u64::from(group_buffer_sizes[depth][0])
                        * u64::from(group_buffer_sizes[depth][1]);
                    dispatch_svg_linear(&mut pass, (target_pixels as u32).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                group_stack.push((depth, *opacity, *origin, *size));
                group_blend_modes.push(*blend_mode);
            }
            SvgOperation::BeginMaskCanvas { mode } => {
                let (depth, _, _, _) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG mask canvas has no isolated group"))?;
                let target = mask_canvases
                    .get(depth)
                    .ok_or_else(|| fail_gpu("SVG mask canvas exceeds its allocation"))?;
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Clear SVG RGBA mask canvas"),
                        layout: &clear.get_bind_group_layout(0),
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: target.as_entire_binding(),
                        }],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Clear SVG RGBA mask canvas"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Clear SVG RGBA mask canvas"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&clear);
                    pass.set_bind_group(0, &bind_group, &[]);
                    let pixels = u64::from(group_buffer_sizes[depth][0])
                        * u64::from(group_buffer_sizes[depth][1]);
                    dispatch_svg_linear(&mut pass, (pixels as u32).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                mask_stack.push((depth, *mode));
            }
            SvgOperation::EndMaskCanvas => {
                let (depth, mode) = mask_stack
                    .pop()
                    .ok_or_else(|| fail_gpu("SVG mask canvas end is unmatched"))?;
                let (_, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG mask canvas lost its parent group"))?;
                let pipeline = apply_rendered_mask
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG rendered-mask pipeline is unavailable"))?;
                let params = svg_uniform(
                    &context,
                    "SVG rendered-mask parameters",
                    &[size[0], size[1], group_buffer_sizes[depth][0], mode]
                        .into_iter()
                        .flat_map(u32::to_le_bytes)
                        .collect::<Vec<_>>(),
                );
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply ordered SVG rendered mask"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: mask_canvases[depth].as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: group_canvases[depth].as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: params.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: neutral_luma_mask_lut
                                    .as_ref()
                                    .ok_or_else(|| {
                                        fail_gpu("SVG neutral luminance mask lookup is unavailable")
                                    })?
                                    .buffer
                                    .as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply ordered SVG rendered mask"),
                        });
                #[cfg(test)]
                let mask_byte_trace = mask_trace_target
                    .filter(|[x, y]| *x < size[0] && *y < size[1])
                    .map(|[x, y]| {
                        let offset = (u64::from(y) * u64::from(group_buffer_sizes[depth][0])
                            + u64::from(x))
                            * 4;
                        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("Outlined SVG rendered-mask before/after trace"),
                            size: 12,
                            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                        encoder.copy_buffer_to_buffer(
                            &group_canvases[depth],
                            offset,
                            &readback,
                            0,
                            4,
                        );
                        encoder.copy_buffer_to_buffer(
                            &mask_canvases[depth],
                            offset,
                            &readback,
                            4,
                            4,
                        );
                        (readback, offset, [x, y])
                    });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply ordered SVG rendered mask"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    let pixels = u64::from(size[0]) * u64::from(size[1]);
                    dispatch_svg_linear(&mut pass, (pixels as u32).div_ceil(64));
                }
                #[cfg(test)]
                if let Some((readback, offset, _)) = &mask_byte_trace {
                    encoder.copy_buffer_to_buffer(&group_canvases[depth], *offset, readback, 8, 4);
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                if let Some(lut) = neutral_luma_mask_lut.as_ref() {
                    track_neutral_luma_mask_lut_submission(lut, &last)?;
                }
                #[cfg(test)]
                if let Some((readback, _, [trace_x, trace_y])) = mask_byte_trace {
                    let slice = readback.slice(..);
                    let (sender, receiver) = std::sync::mpsc::channel();
                    slice.map_async(wgpu::MapMode::Read, move |result| {
                        let _ = sender.send(result);
                    });
                    context
                        .device
                        .poll(wgpu::PollType::Wait {
                            submission_index: None,
                            timeout: Some(std::time::Duration::from_secs(30)),
                        })
                        .map_err(|problem| {
                            fail_gpu(format!(
                                "outlined SVG rendered-mask trace did not finish: {problem}"
                            ))
                        })?;
                    receiver
                        .recv()
                        .map_err(|_| fail_gpu("outlined SVG rendered-mask trace channel closed"))?
                        .map_err(fail_gpu)?;
                    let mapped = slice.get_mapped_range().map_err(|problem| {
                        fail_gpu(format!(
                            "outlined SVG rendered-mask trace map failed: {problem}"
                        ))
                    })?;
                    let before = u32::from_le_bytes(mapped[..4].try_into().unwrap());
                    let mask_pixel = u32::from_le_bytes(mapped[4..8].try_into().unwrap());
                    let after = u32::from_le_bytes(mapped[8..12].try_into().unwrap());
                    eprintln!(
                        "SVG_RENDERED_MASK_TRACE mode={mode} point=[{trace_x},{trace_y}] before=0x{before:08x} mask=0x{mask_pixel:08x} after=0x{after:08x}"
                    );
                    drop(mapped);
                    readback.unmap();
                }
            }
            SvgOperation::ApplyColorMatrix {
                matrix,
                color_space,
                subregion,
                input,
                input_is_linear,
                result_slot,
                final_result,
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG color-matrix filter has no isolated canvas"))?;
                let pipeline = color_matrix_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG color-matrix pipeline is unavailable"))?;
                let lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG color-matrix tables are unavailable"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG color-matrix has no active filter graph"))?;
                let input_buffer = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG color-matrix input result is missing"))?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG color-matrix output slot is missing"))?;
                let stride = group_buffer_sizes[depth][0];
                let mut params_bytes = Vec::with_capacity(128);
                let flags = (*color_space & !((1 << 2) | (1 << 4)))
                    | (u32::from(*input_is_linear) << 2)
                    | (u32::from(*final_result) << 4);
                for value in [size[0], size[1], stride, flags]
                    .into_iter()
                    .chain(subregion.iter().copied())
                {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                for value in matrix {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                for value in [
                    color_matrix_trace_target.map_or(0, |target| target[0]),
                    color_matrix_trace_target.map_or(0, |target| target[1]),
                    u32::from(color_matrix_trace_target.is_some()),
                    0,
                ] {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params = svg_uniform(&context, "SVG color-matrix parameters", &params_bytes);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG color matrix"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: params.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: color_matrix_trace_buffer
                                    .as_ref()
                                    .ok_or_else(|| {
                                        fail_gpu("SVG color-matrix trace buffer is unavailable")
                                    })?
                                    .as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: alpha_byte_lut
                                    .as_ref()
                                    .ok_or_else(|| {
                                        fail_gpu("SVG alpha byte lookup is unavailable")
                                    })?
                                    .buffer
                                    .as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply SVG color matrix"),
                        });
                encoder.copy_buffer_to_buffer(input_buffer, 0, target, 0, graph.byte_size);
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG color matrix"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(
                    alpha_byte_lut
                        .as_ref()
                        .ok_or_else(|| fail_gpu("SVG alpha byte lookup is unavailable"))?,
                    &last,
                )?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyComponentTransfer {
                tables,
                color_space,
                subregion,
                input,
                input_is_linear,
                result_slot,
                final_result,
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, _, size) = group_stack.last().copied().ok_or_else(|| {
                    fail_gpu("SVG component-transfer filter has no isolated canvas")
                })?;
                let pipeline = component_transfer_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG component-transfer pipeline is unavailable"))?;
                let colorspace_lut = colorspace_lut_buffer.as_ref().ok_or_else(|| {
                    fail_gpu("SVG component-transfer color tables are unavailable")
                })?;
                let alpha_lut = alpha_byte_lut.as_ref().ok_or_else(|| {
                    fail_gpu("SVG component-transfer alpha lookup is unavailable")
                })?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG component-transfer has no active filter graph"))?;
                let input_buffer = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph.results.get(*slot).ok_or_else(|| {
                        fail_gpu("SVG component-transfer input result is missing")
                    })?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG component-transfer output slot is missing"))?;
                let stride = group_buffer_sizes[depth][0];
                let mut params_bytes = Vec::with_capacity(32);
                let flags = (*color_space & !((1 << 2) | (1 << 3)))
                    | (u32::from(*input_is_linear) << 2)
                    | (u32::from(*final_result) << 3);
                for value in [size[0], size[1], stride, flags]
                    .into_iter()
                    .chain(subregion.iter().copied())
                {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params =
                    svg_uniform(&context, "SVG component-transfer parameters", &params_bytes);
                let transfer_luts =
                    context
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("SVG component-transfer byte tables"),
                            contents: tables.as_ref(),
                            usage: wgpu::BufferUsages::STORAGE,
                        });
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG component transfer"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: colorspace_lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: params.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: transfer_luts.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: alpha_lut.buffer.as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply SVG component transfer"),
                        });
                encoder.copy_buffer_to_buffer(input_buffer, 0, target, 0, graph.byte_size);
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG component transfer"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyByteComposite {
                input1,
                input2,
                input1_is_linear: _input1_is_linear,
                input2_is_linear: _input2_is_linear,
                color_space,
                mode,
                arithmetic,
                result_slot,
                subregion,
                ..
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG byte-composite filter has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG byte-composite has no active filter graph"))?;
                let resolve = |input: &SvgFilterInput| -> Result<&wgpu::Buffer> {
                    match input {
                        SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                            Ok(&graph.source_graphic)
                        }
                        SvgFilterInput::Result(slot) => graph
                            .results
                            .get(*slot)
                            .ok_or_else(|| fail_gpu("SVG byte-composite input result is missing")),
                    }
                };
                let input1_buffer = resolve(input1)?;
                let input2_buffer = resolve(input2)?;
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG byte-composite output slot is missing"))?;
                let pipeline = byte_composite_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG byte-composite pipeline is unavailable"))?;
                let lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG byte-composite color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG byte-composite alpha lookup is unavailable"))?;
                let mut bytes = Vec::with_capacity(64);
                for value in [size[0], size[1], group_buffer_sizes[depth][0], *color_space]
                    .into_iter()
                    .chain(subregion.iter().copied())
                    .chain([
                        *mode,
                        u32::from(matches!(input1, SvgFilterInput::SourceAlpha))
                            | (u32::from(matches!(input2, SvgFilterInput::SourceAlpha)) << 1),
                        0,
                        0,
                    ])
                {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                for value in arithmetic {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params = svg_uniform(&context, "SVG filter byte-composite parameters", &bytes);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG filter byte composite"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: input1_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: input2_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: alpha_lut.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: params.as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply SVG filter byte composite"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG filter byte composite"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                #[cfg(test)]
                if *mode == 5 || *mode == 7 {
                    if let Some(pixel) = group_trace_target {
                        if pixel[0] < size[0] && pixel[1] < size[1] {
                            let values = trace_filter_composite_inputs(
                                &context,
                                input1_buffer,
                                input2_buffer,
                                target,
                                group_buffer_sizes[depth][0],
                                pixel,
                            )?;
                            eprintln!(
                                "SVG_FILTER_COMPOSITE_TRACE mode={mode} pixel={pixel:?} input1_linear={} input2_linear={} output_linear={} input1_source_alpha={} input2_source_alpha={} input1={:#010x} input2={:#010x} output={:#010x}",
                                _input1_is_linear,
                                _input2_is_linear,
                                color_space & 1 != 0,
                                matches!(input1, SvgFilterInput::SourceAlpha),
                                matches!(input2, SvgFilterInput::SourceAlpha),
                                values[0],
                                values[1],
                                values[2],
                            );
                        }
                    }
                }
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyByteMerge {
                inputs,
                color_space,
                result_slot,
                final_result,
                subregion,
            } => {
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG merge filter has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG merge has no active filter graph"))?;
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG merge output slot is missing"))?;
                let pipeline = byte_composite_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG merge pipeline is unavailable"))?;
                let lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG merge color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG merge alpha lookup is unavailable"))?;
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply ordered SVG merge inputs"),
                        });
                encoder.clear_buffer(&graph.scratch, 0, Some(graph.byte_size));
                let mut accumulator_is_scratch = true;
                for (input_index, (input, input_is_linear)) in inputs.iter().enumerate() {
                    let input_buffer = match input {
                        SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                            &graph.source_graphic
                        }
                        SvgFilterInput::Result(slot) => graph
                            .results
                            .get(*slot)
                            .ok_or_else(|| fail_gpu("SVG merge input result is missing"))?,
                    };
                    let accumulator = if accumulator_is_scratch {
                        &graph.scratch
                    } else {
                        target
                    };
                    let output_is_scratch = !accumulator_is_scratch;
                    let output = if output_is_scratch {
                        &graph.scratch
                    } else {
                        target
                    };
                    let last_input = input_index + 1 == inputs.len();
                    let crop = if last_input {
                        *subregion
                    } else {
                        [0, 0, size[0], size[1]]
                    };
                    let flags = (*color_space & 1)
                        | (u32::from(*input_is_linear) << 1)
                        | (u32::from(*color_space & 1 != 0) << 2)
                        | (u32::from(*final_result && last_input) << 3);
                    let mut bytes = Vec::with_capacity(64);
                    for value in [size[0], size[1], group_buffer_sizes[depth][0], flags]
                        .into_iter()
                        .chain(crop)
                        .chain([
                            0,
                            u32::from(matches!(input, SvgFilterInput::SourceAlpha)),
                            0,
                            0,
                        ])
                    {
                        bytes.extend_from_slice(&value.to_le_bytes());
                    }
                    bytes.extend_from_slice(&[0u8; 16]);
                    let params = svg_uniform(&context, "SVG merge input parameters", &bytes);
                    let bind_group = context
                        .device
                        .create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("Apply SVG merge input"),
                            layout: &pipeline.get_bind_group_layout(0),
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: output.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: input_buffer.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: accumulator.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 3,
                                    resource: lut.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 4,
                                    resource: alpha_lut.buffer.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 5,
                                    resource: params.as_entire_binding(),
                                },
                            ],
                        });
                    {
                        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("Apply ordered SVG merge input"),
                            timestamp_writes: None,
                        });
                        pass.set_pipeline(pipeline);
                        pass.set_bind_group(0, &bind_group, &[]);
                        dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                    }
                    accumulator_is_scratch = output_is_scratch;
                }
                if accumulator_is_scratch {
                    encoder.copy_buffer_to_buffer(&graph.scratch, 0, target, 0, graph.byte_size);
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyByteOffset {
                input,
                color_space,
                offset,
                result_slot,
                ..
            } => {
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG offset filter has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG offset has no active filter graph"))?;
                let input_buffer = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG offset input result is missing"))?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG offset output slot is missing"))?;
                let pipeline = byte_composite_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG offset pipeline is unavailable"))?;
                let lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG offset color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG offset alpha lookup is unavailable"))?;
                let mut bytes = Vec::with_capacity(64);
                for value in [
                    size[0],
                    size[1],
                    group_buffer_sizes[depth][0],
                    *color_space,
                    0,
                    0,
                    size[0],
                    size[1],
                    14,
                    u32::from(matches!(input, SvgFilterInput::SourceAlpha)),
                    offset[0] as u32,
                    offset[1] as u32,
                ]
                .into_iter()
                .chain([0u32; 4])
                {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params = svg_uniform(&context, "SVG offset parameters", &bytes);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG offset"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: input_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: input_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: alpha_lut.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: params.as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply SVG offset"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG offset"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyMorphology {
                input,
                input_is_linear,
                color_space,
                window,
                mode,
                result_slot,
                final_result,
                subregion,
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG morphology has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG morphology has no active filter graph"))?;
                let input_buffer = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG morphology input result is missing"))?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG morphology output slot is missing"))?;
                let pipeline = morphology_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG morphology pipeline is unavailable"))?;
                let colorspace_lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG morphology color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG morphology alpha lookup is unavailable"))?;
                let stride = group_buffer_sizes[depth][0];
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply pinned SVG morphology filter"),
                        });
                let mut dispatch = |dst: &wgpu::Buffer, src: &wgpu::Buffer, stage: u32| {
                    let flags = [
                        *mode,
                        u32::from(*input_is_linear),
                        u32::from(*color_space & 1 != 0),
                        u32::from(*color_space & 4 != 0)
                            | (u32::from(*final_result) << 1)
                            | (u32::from(*color_space & 16 != 0) << 2),
                    ];
                    let mut params_bytes = Vec::with_capacity(64);
                    for value in [size[0], size[1], stride, stage]
                        .into_iter()
                        .chain(subregion.iter().copied())
                        .chain(window.iter().copied())
                        .chain(flags)
                    {
                        params_bytes.extend_from_slice(&value.to_le_bytes());
                    }
                    let params = svg_uniform(&context, "SVG morphology parameters", &params_bytes);
                    let bind_group = context
                        .device
                        .create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("Apply SVG morphology pass"),
                            layout: &pipeline.get_bind_group_layout(0),
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: dst.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: src.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: colorspace_lut.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 3,
                                    resource: alpha_lut.buffer.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 4,
                                    resource: params.as_entire_binding(),
                                },
                            ],
                        });
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG morphology pass"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                };
                if color_space & 16 != 0 {
                    dispatch(target, input_buffer, 2);
                } else {
                    dispatch(&graph.scratch, input_buffer, 0);
                    dispatch(target, &graph.scratch, 1);
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyConvolveMatrix {
                input,
                input_is_linear,
                target_is_linear,
                final_result,
                preserve_alpha,
                source_alpha,
                coefficients,
                kernel,
                edge_mode,
                divisor,
                bias,
                result_slot,
                subregion,
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG convolution has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG convolution has no active filter graph"))?;
                let input_buffer = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG convolution input result is missing"))?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG convolution output slot is missing"))?;
                let pipeline = convolve_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG convolution pipeline is unavailable"))?;
                let colorspace_lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG convolution color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG convolution alpha lookup is unavailable"))?;
                let coefficient_bytes = coefficients
                    .iter()
                    .flat_map(|value| value.to_le_bytes())
                    .collect::<Vec<_>>();
                let mut product_bytes = Vec::with_capacity(coefficients.len() * 256 * 4);
                for coefficient in coefficients {
                    for byte in 0..=255u32 {
                        let product = byte as f32 / 255.0 * *coefficient;
                        product_bytes.extend_from_slice(&product.to_le_bytes());
                    }
                }
                let coefficient_buffer =
                    context
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Pinned SVG convolution coefficients"),
                            contents: &coefficient_bytes,
                            usage: wgpu::BufferUsages::STORAGE,
                        });
                let product_buffer =
                    context
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Pinned SVG convolution scalar products"),
                            contents: &product_bytes,
                            usage: wgpu::BufferUsages::STORAGE,
                        });
                let stride = group_buffer_sizes[depth][0];
                let mut params_bytes = Vec::with_capacity(96);
                for value in [size[0], size[1], stride, coefficients.len() as u32]
                    .into_iter()
                    .chain(kernel.iter().copied())
                    .chain([
                        *edge_mode,
                        u32::from(*preserve_alpha),
                        u32::from(*input_is_linear),
                        u32::from(*target_is_linear),
                    ])
                    .chain(subregion.iter().copied())
                {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                for value in [
                    *divisor,
                    *bias,
                    if *source_alpha { 1.0 } else { 0.0 },
                    if *final_result { 1.0 } else { 0.0 },
                ] {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                for value in [
                    convolve_trace_target.map_or(0, |target| target[0]),
                    convolve_trace_target.map_or(0, |target| target[1]),
                    u32::from(convolve_trace_target.is_some()),
                    0,
                ] {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params = svg_uniform(&context, "SVG convolution parameters", &params_bytes);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG convolution matrix"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: input_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: coefficient_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: colorspace_lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: alpha_lut.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: params.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 6,
                                resource: convolve_trace_buffer
                                    .as_ref()
                                    .ok_or_else(|| {
                                        fail_gpu("SVG convolution trace buffer is unavailable")
                                    })?
                                    .as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 7,
                                resource: product_buffer.as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply pinned SVG convolution"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply pinned SVG convolution"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyDisplacementMap {
                input,
                map,
                input_is_linear,
                map_is_linear,
                target_is_linear,
                final_result,
                input_source_alpha,
                map_source_alpha,
                channels,
                scales,
                result_slot,
                subregion,
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG displacement map has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG displacement map has no active filter graph"))?;
                let source_buffer = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG displacement-map input result is missing"))?,
                };
                let map_buffer = match map {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG displacement-map input result is missing"))?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG displacement-map output slot is missing"))?;
                let pipeline = displacement_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG displacement-map pipeline is unavailable"))?;
                let colorspace_lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG displacement-map color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG displacement-map alpha lookup is unavailable"))?;
                let mut params_bytes = Vec::with_capacity(80);
                for value in [
                    size[0],
                    size[1],
                    group_buffer_sizes[depth][0],
                    u32::from(displacement_trace_target.is_some()),
                ]
                .into_iter()
                .chain([
                    u32::from(*input_is_linear),
                    u32::from(*map_is_linear),
                    u32::from(*target_is_linear),
                    u32::from(*final_result),
                ])
                .chain([
                    channels[0],
                    channels[1],
                    u32::from(*input_source_alpha),
                    u32::from(*map_source_alpha),
                ]) {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                for value in [scales[0], scales[1], scales[2], 0.0] {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                for value in subregion {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params =
                    svg_uniform(&context, "SVG displacement-map parameters", &params_bytes);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG displacement map"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: source_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: map_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: colorspace_lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: alpha_lut.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: params.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 6,
                                resource: displacement_trace_buffer
                                    .as_ref()
                                    .ok_or_else(|| {
                                        fail_gpu("SVG displacement trace buffer is unavailable")
                                    })?
                                    .as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply SVG displacement map"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG displacement map"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyTurbulence {
                permutation,
                gradients,
                values,
                offsets,
                config,
                color_space,
                result_slot,
                subregion,
                ..
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, origin, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG turbulence has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG turbulence has no active filter graph"))?;
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG turbulence output slot is missing"))?;
                let pipeline = turbulence_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG turbulence pipeline is unavailable"))?;
                let lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG turbulence color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG turbulence alpha lookup is unavailable"))?;
                let permutation_bytes = permutation
                    .iter()
                    .flat_map(|value| value.to_le_bytes())
                    .collect::<Vec<_>>();
                let permutation_buffer =
                    context
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Pinned SVG turbulence permutation table"),
                            contents: &permutation_bytes,
                            usage: wgpu::BufferUsages::STORAGE,
                        });
                let gradient_bytes = gradients
                    .iter()
                    .flat_map(|gradient| {
                        let x_hi = gradient[0] as f32;
                        let x_lo = (gradient[0] - f64::from(x_hi)) as f32;
                        let y_hi = gradient[1] as f32;
                        let y_lo = (gradient[1] - f64::from(y_hi)) as f32;
                        [x_hi, x_lo, y_hi, y_lo]
                    })
                    .flat_map(f32::to_le_bytes)
                    .collect::<Vec<_>>();
                let gradient_buffer =
                    context
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Pinned SVG turbulence gradient table"),
                            contents: &gradient_bytes,
                            usage: wgpu::BufferUsages::STORAGE,
                        });
                let trace_local = turbulence_trace_target.map(|pixel| {
                    [
                        i32::try_from(pixel[0])
                            .unwrap_or(i32::MAX)
                            .saturating_sub(origin[0]),
                        i32::try_from(pixel[1])
                            .unwrap_or(i32::MAX)
                            .saturating_sub(origin[1]),
                    ]
                });
                let split = |items: [f64; 4]| {
                    let hi = items.map(|value| value as f32);
                    let lo =
                        std::array::from_fn(|index| (items[index] - f64::from(hi[index])) as f32);
                    (hi, lo)
                };
                let (values_hi, values_lo) = split(*values);
                let (offsets_hi, offsets_lo) = split(*offsets);
                let mut params_bytes = Vec::with_capacity(128);
                for value in [size[0], size[1], group_buffer_sizes[depth][0], *color_space] {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                for values in [values_hi, values_lo, offsets_hi, offsets_lo] {
                    for value in values {
                        params_bytes.extend_from_slice(&value.to_le_bytes());
                    }
                }
                for value in [config[0], config[1], config[2], 0]
                    .into_iter()
                    .chain(subregion.iter().copied())
                    .chain([
                        trace_local.map_or(0, |pixel| pixel[0].max(0) as u32),
                        trace_local.map_or(0, |pixel| pixel[1].max(0) as u32),
                        u32::from(turbulence_trace_target.is_some()),
                        0,
                    ])
                {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params = svg_uniform(&context, "SVG turbulence parameters", &params_bytes);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG turbulence"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: permutation_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: gradient_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: alpha_lut.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: params.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 6,
                                resource: turbulence_trace_buffer
                                    .as_ref()
                                    .ok_or_else(|| {
                                        fail_gpu("SVG turbulence trace buffer is unavailable")
                                    })?
                                    .as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply pinned SVG turbulence"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply pinned SVG turbulence"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyDistantLighting {
                input,
                mode,
                light_kind,
                surface,
                light,
                color,
                color_space,
                result_slot,
                subregion,
                ..
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG lighting has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG lighting has no active filter graph"))?;
                let source = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG lighting input result is missing"))?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG lighting output slot is missing"))?;
                let pipeline = lighting_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG distant-lighting pipeline is unavailable"))?;
                let colorspace_lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG lighting color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG lighting alpha lookup is unavailable"))?;
                let mut bytes = Vec::with_capacity(112);
                for value in [
                    size[0],
                    size[1],
                    group_buffer_sizes[depth][0],
                    color_space | (mode << 1) | (light_kind << 3),
                ]
                .into_iter()
                .chain(surface.iter().map(|value| value.to_bits()))
                .chain(light.iter().map(|value| value.to_bits()))
                .chain(color.iter().copied().chain([0]))
                .chain(subregion.iter().copied())
                {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params = svg_uniform(&context, "SVG distant-lighting parameters", &bytes);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG distant lighting"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: source.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: colorspace_lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: alpha_lut.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: params.as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply SVG distant lighting"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG distant lighting"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyGaussianBoxBlur {
                input,
                input_is_linear,
                color_space,
                radii,
                iir,
                iir_enabled_axes,
                result_slot,
                final_result,
                subregion,
            } => {
                context.ensure_healthy().map_err(|problem| {
                    fail_gpu(format!("GPU SVG filter context failed: {problem}"))
                })?;
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG blur has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG blur has no active filter graph"))?;
                let input_buffer = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG blur input result is missing"))?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG blur output slot is missing"))?;
                let scratch = &graph.scratch;
                let pipeline = gaussian_box_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG Gaussian blur pipeline is unavailable"))?;
                let colorspace_lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG blur color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG blur alpha lookup is unavailable"))?;
                let stride = group_buffer_sizes[depth][0];
                let output_linear = color_space & 1 != 0;
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply pinned SVG Gaussian box blur"),
                        });
                #[cfg(test)]
                let iir_trace_origin = {
                    let base_depth = pattern_stack.last().map(|(_, depth)| *depth).unwrap_or(0);
                    group_stack
                        .iter()
                        .skip(base_depth)
                        .try_fold([0i32; 2], |mut origin, (_, _, local, _)| {
                            origin[0] = origin[0].checked_add(local[0])?;
                            origin[1] = origin[1].checked_add(local[1])?;
                            Some(origin)
                        })
                        .unwrap_or([0, 0])
                };
                #[cfg(test)]
                let iir_local_trace_target = iir_trace_target.and_then(|pixel| {
                    let x = i64::from(pixel[0]) - i64::from(iir_trace_origin[0]);
                    let y = i64::from(pixel[1]) - i64::from(iir_trace_origin[1]);
                    if x >= 0 && y >= 0 {
                        Some([u32::try_from(x).ok()?, u32::try_from(y).ok()?])
                    } else {
                        None
                    }
                });
                #[cfg(test)]
                let iir_original_trace = iir_local_trace_target
                    .filter(|[x, y]| iir.is_some() && *x < size[0] && *y < size[1])
                    .map(|_| {
                        context.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("SVG IIR original source row"),
                            size: u64::from(size[0]) * 4,
                            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
                            mapped_at_creation: false,
                        })
                    });
                #[cfg(test)]
                let iir_source_trace = iir_local_trace_target
                    .filter(|[x, y]| iir.is_some() && *x < size[0] && *y < size[1])
                    .map(|_| {
                        context.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("SVG IIR pre-recurrence source row"),
                            size: u64::from(size[0]) * 4,
                            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
                            mapped_at_creation: false,
                        })
                    });
                let mut dispatch = |dst: &wgpu::Buffer,
                                    src: &wgpu::Buffer,
                                    stage: u32,
                                    axis: u32,
                                    radius: u32,
                                    crop_output: bool,
                                    final_output: bool| {
                    let mut params_bytes = Vec::with_capacity(64);
                    for value in [
                        size[0],
                        size[1],
                        stride,
                        stage,
                        axis,
                        radius,
                        u32::from(*input_is_linear),
                        u32::from(output_linear),
                    ]
                    .into_iter()
                    .chain(subregion.iter().copied())
                    .chain([
                        u32::from(matches!(input, SvgFilterInput::SourceAlpha)),
                        u32::from(crop_output),
                        u32::from(final_output),
                        0,
                    ]) {
                        params_bytes.extend_from_slice(&value.to_le_bytes());
                    }
                    let params =
                        svg_uniform(&context, "SVG Gaussian blur parameters", &params_bytes);
                    let bind_group = context
                        .device
                        .create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("Apply SVG Gaussian box pass"),
                            layout: &pipeline.get_bind_group_layout(0),
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: dst.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: src.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: colorspace_lut.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 3,
                                    resource: alpha_lut.buffer.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 4,
                                    resource: params.as_entire_binding(),
                                },
                            ],
                        });
                    #[cfg(test)]
                    if stage == 2 {
                        if let (Some(pixel), Some(trace_buffer)) =
                            (iir_local_trace_target, iir_original_trace.as_ref())
                        {
                            let row_offset = u64::from(pixel[1]) * u64::from(stride) * 4;
                            encoder.copy_buffer_to_buffer(
                                src,
                                row_offset,
                                trace_buffer,
                                0,
                                u64::from(size[0]) * 4,
                            );
                        }
                    }
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG Gaussian box pass"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    let dispatch_count = if stage == 2 {
                        size[0] * size[1]
                    } else if axis == 0 {
                        size[0]
                    } else {
                        size[1]
                    };
                    dispatch_svg_linear(&mut pass, dispatch_count.div_ceil(64));
                    drop(pass);
                    #[cfg(test)]
                    if stage == 2 {
                        if let (Some(pixel), Some(trace_buffer)) =
                            (iir_local_trace_target, iir_source_trace.as_ref())
                        {
                            let row_offset = u64::from(pixel[1]) * u64::from(stride) * 4;
                            encoder.copy_buffer_to_buffer(
                                scratch,
                                row_offset,
                                trace_buffer,
                                0,
                                u64::from(size[0]) * 4,
                            );
                        }
                    }
                };
                dispatch(scratch, input_buffer, 2, 0, 0, false, false);
                if let Some(coefficients) = iir {
                    let iir_pipeline = gaussian_iir_pipeline
                        .as_ref()
                        .ok_or_else(|| fail_gpu("SVG Gaussian IIR pipeline is unavailable"))?;
                    let iir_work = iir_scratch
                        .as_ref()
                        .ok_or_else(|| fail_gpu("SVG Gaussian IIR scratch is unavailable"))?;
                    let normalization_lut = iir_normalization_lut
                        .as_ref()
                        .ok_or_else(|| fail_gpu("SVG IIR normalization table is unavailable"))?;
                    encoder.clear_buffer(target, 0, Some(graph.byte_size));
                    let mut dispatch_iir = |stage: u32, channel: u32| {
                        let bits = coefficients.binary64_bits;
                        let words = [
                            size[0],
                            size[1],
                            stride,
                            stage,
                            subregion[0],
                            subregion[1],
                            subregion[2],
                            subregion[3],
                            bits[0] as u32,
                            (bits[0] >> 32) as u32,
                            bits[1] as u32,
                            (bits[1] >> 32) as u32,
                            bits[2] as u32,
                            (bits[2] >> 32) as u32,
                            0,
                            0,
                            0,
                            u32::from(stage == 4 && *final_result),
                            u32::from(output_linear),
                            channel,
                        ];
                        let params_bytes = words
                            .into_iter()
                            .flat_map(u32::to_le_bytes)
                            .collect::<Vec<_>>();
                        let params =
                            svg_uniform(&context, "SVG Gaussian IIR parameters", &params_bytes);
                        let bind_group =
                            context
                                .device
                                .create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("Apply SVG Gaussian IIR stage"),
                                    layout: &iir_pipeline.get_bind_group_layout(0),
                                    entries: &[
                                        wgpu::BindGroupEntry {
                                            binding: 0,
                                            resource: iir_work.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 1,
                                            resource: scratch.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 2,
                                            resource: target.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 3,
                                            resource: colorspace_lut.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 4,
                                            resource: alpha_lut.buffer.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 5,
                                            resource: params.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 6,
                                            resource: normalization_lut.as_entire_binding(),
                                        },
                                    ],
                                });
                        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("Apply SVG Gaussian IIR stage"),
                            timestamp_writes: None,
                        });
                        pass.set_pipeline(iir_pipeline);
                        pass.set_bind_group(0, &bind_group, &[]);
                        let dispatch_count = match stage {
                            0 | 3 | 4 => size[0] * size[1],
                            1 => size[1],
                            _ => size[0],
                        };
                        dispatch_svg_linear(&mut pass, dispatch_count.div_ceil(64));
                    };
                    for channel in 0..4 {
                        dispatch_iir(0, channel);
                        if iir_enabled_axes[0] {
                            dispatch_iir(1, channel);
                        }
                        if iir_enabled_axes[1] {
                            dispatch_iir(2, channel);
                        }
                        dispatch_iir(3, channel);
                    }
                    if *final_result && output_linear {
                        dispatch_iir(4, 0);
                    }
                } else {
                    for (step, [horizontal_radius, vertical_radius]) in
                        radii.iter().copied().enumerate()
                    {
                        let final_step = step == radii.len() - 1;
                        dispatch(target, scratch, 0, 0, vertical_radius, false, false);
                        dispatch(
                            scratch,
                            target,
                            0,
                            1,
                            horizontal_radius,
                            final_step,
                            final_step && *final_result,
                        );
                    }
                    encoder.copy_buffer_to_buffer(scratch, 0, target, 0, graph.byte_size);
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                #[cfg(test)]
                if let (Some(coefficients), Some(pixel)) = (
                    iir,
                    iir_local_trace_target.filter(|[x, y]| *x < size[0] && *y < size[1]),
                ) {
                    let values = trace_iir_buffers(SvgIirBufferTraceRequest {
                        context: &context,
                        original: iir_original_trace.as_ref().ok_or_else(|| {
                            fail_gpu("SVG IIR original source trace buffer is unavailable")
                        })?,
                        converted: iir_source_trace.as_ref().ok_or_else(|| {
                            fail_gpu("SVG IIR converted source trace buffer is unavailable")
                        })?,
                        output: target,
                        stride,
                        size,
                        pixel,
                        canvas_origin: iir_trace_origin,
                        coefficients: coefficients.legacy_f32,
                        enabled_axes: *iir_enabled_axes,
                    })?;
                    eprintln!("SVG_IIR_STAGE_TRACE words={values:?}");
                    SVG_IIR_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(values));
                    iir_trace_target = None;
                }
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyDropShadowComposite {
                input,
                input_is_linear,
                color_space,
                offset,
                color,
                result_slot,
                subregion,
            } => {
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG drop shadow has no isolated canvas"))?;
                let graph = active_filter_graph
                    .as_mut()
                    .filter(|graph| graph.depth == depth)
                    .ok_or_else(|| fail_gpu("SVG drop shadow has no active filter graph"))?;
                let input_buffer = match input {
                    SvgFilterInput::SourceGraphic | SvgFilterInput::SourceAlpha => {
                        &graph.source_graphic
                    }
                    SvgFilterInput::Result(slot) => graph
                        .results
                        .get(*slot)
                        .ok_or_else(|| fail_gpu("SVG drop-shadow input result is missing"))?,
                };
                let target = graph
                    .results
                    .get(*result_slot)
                    .ok_or_else(|| fail_gpu("SVG drop-shadow output slot is missing"))?;
                let pipeline = drop_shadow_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG drop-shadow pipeline is unavailable"))?;
                let colorspace_lut = colorspace_lut_buffer
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG drop-shadow color tables are unavailable"))?;
                let alpha_lut = alpha_byte_lut
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG drop-shadow alpha lookup is unavailable"))?;
                let mut params_bytes = Vec::with_capacity(64);
                let flags = *color_space
                    | (u32::from(*input_is_linear) << 1)
                    | (u32::from(matches!(input, SvgFilterInput::SourceAlpha)) << 2);
                for value in [size[0], size[1], group_buffer_sizes[depth][0], flags]
                    .into_iter()
                    .chain(subregion.iter().copied())
                    .chain([
                        offset[0] as u32,
                        offset[1] as u32,
                        color[0] | (color[1] << 8) | (color[2] << 16),
                        color[3],
                    ])
                    .chain([0u32; 4])
                {
                    params_bytes.extend_from_slice(&value.to_le_bytes());
                }
                let params = svg_uniform(&context, "SVG drop-shadow parameters", &params_bytes);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Apply SVG drop shadow"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: graph.scratch.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: target.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: input_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: colorspace_lut.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: alpha_lut.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: params.as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Apply SVG drop shadow"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Apply SVG drop shadow"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    dispatch_svg_linear(&mut pass, (size[0] * size[1]).div_ceil(64));
                }
                encoder.copy_buffer_to_buffer(&graph.scratch, 0, target, 0, graph.byte_size);
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
                track_alpha_byte_lut_submission(alpha_lut, &last)?;
                graph.last_result = Some(*result_slot);
                operation_count += 1;
            }
            SvgOperation::ApplyClipMask { masks } => {
                let (depth, _, _, size) = group_stack
                    .last()
                    .copied()
                    .ok_or_else(|| fail_gpu("SVG clip mask has no isolated group canvas"))?;
                let canvas_width = size[0];
                let canvas_height = size[1];
                let canvas_stride = group_buffer_sizes[depth][0];
                let clip_buffer = clip_mask_scratch
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG clip-mask scratch was not allocated"))?;
                let init_pipeline = init_clip_mask
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG clip-mask initializer is unavailable"))?;
                let union_pipeline = union_clip_mask
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG clip-mask union pipeline is unavailable"))?;
                let apply_pipeline = apply_clip_mask
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG clip-mask apply pipeline is unavailable"))?;
                for (mask_layer_index, mask_shapes) in masks.iter().enumerate() {
                    if cancelled() {
                        wait_svg(&context, last.clone())?;
                        return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
                    }
                    let init_bind = context
                        .device
                        .create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("Initialize SVG clip outside coverage"),
                            layout: &init_pipeline.get_bind_group_layout(0),
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: clip_buffer.as_entire_binding(),
                            }],
                        });
                    let mut init_encoder =
                        context
                            .device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("Initialize SVG clip outside coverage"),
                            });
                    {
                        let mut pass =
                            init_encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                label: Some("Initialize SVG clip outside coverage"),
                                timestamp_writes: None,
                            });
                        pass.set_pipeline(init_pipeline);
                        pass.set_bind_group(0, &init_bind, &[]);
                        dispatch_svg_linear(&mut pass, (clip_mask_bytes as u32 / 4).div_ceil(64));
                    }
                    record_svg_queue_submission();
                    last = context.queue.submit([init_encoder.finish()]);
                    reservation.track_submission(&last);

                    for (shape_index, shape) in mask_shapes.iter().enumerate() {
                        let Some(bounds) = shape.path.compute_tight_bounds() else {
                            continue;
                        };
                        let region_x =
                            (bounds.left().floor() as i64).clamp(0, i64::from(canvas_width)) as u32;
                        let region_y =
                            (bounds.top().floor() as i64).clamp(0, i64::from(canvas_height)) as u32;
                        let region_right =
                            (bounds.right().ceil() as i64).clamp(0, i64::from(canvas_width)) as u32;
                        let region_bottom = (bounds.bottom().ceil() as i64)
                            .clamp(0, i64::from(canvas_height))
                            as u32;
                        if region_right <= region_x || region_bottom <= region_y {
                            continue;
                        }
                        let planned = match &prepared_geometry.operations[operation_index] {
                            SvgPreparedOperation::Clip(layers) => layers
                                .get(mask_layer_index)
                                .and_then(|shapes| shapes.get(shape_index))
                                .and_then(Option::as_ref),
                            _ => None,
                        }
                        .ok_or_else(|| fail("SVG clip geometry plan is inconsistent"))?;
                        if planned.canvas != [canvas_width, canvas_height] {
                            return Err(fail("SVG clip geometry canvas changed after preflight"));
                        }
                        let cached = planned.cached.as_ref();
                        let fallback = if planned.rect_bounds.is_none() && cached.is_none() {
                            Some(
                                crate::vector_coverage::prepare_tiny_path_fill_centered(
                                    &shape.path,
                                    [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                                    canvas_width,
                                    canvas_height,
                                    shape.rule == SvgFillRule::Winding,
                                )
                                .ok_or_else(|| fail("SVG clip path exceeds GPU geometry bounds"))?,
                            )
                        } else {
                            None
                        };
                        let prepared = cached.or(fallback.as_ref());
                        let edge_buffers = if planned.rect_bounds.is_some() {
                            None
                        } else {
                            let prepared = prepared
                                .ok_or_else(|| fail("SVG clip geometry plan is inconsistent"))?;
                            if prepared_fill_upload_bytes(prepared) != Some(planned.upload_bytes) {
                                return Err(fail(
                                    "SVG clip geometry bytes changed after preflight",
                                ));
                            }
                            Some(crate::gpu_vector_rows::upload_fill(&context, prepared)?)
                        };
                        let tile_x_start = region_x / SVG_COVERAGE_TILE;
                        let tile_x_end = (region_right - 1) / SVG_COVERAGE_TILE;
                        let tile_y_start = region_y / SVG_COVERAGE_TILE;
                        let tile_y_end = (region_bottom - 1) / SVG_COVERAGE_TILE;
                        for tile_y in tile_y_start..=tile_y_end {
                            for tile_x in tile_x_start..=tile_x_end {
                                if cancelled() {
                                    wait_svg(&context, last.clone())?;
                                    return Err(error(
                                        "RENDER_SUPERSEDED",
                                        "gpu-svg",
                                        "render canceled",
                                    ));
                                }
                                let origin_x = tile_x * SVG_COVERAGE_TILE;
                                let origin_y = tile_y * SVG_COVERAGE_TILE;
                                let tile_width = SVG_COVERAGE_TILE.min(canvas_width - origin_x);
                                let tile_height = SVG_COVERAGE_TILE.min(canvas_height - origin_y);
                                let mut rect_encoder = None;
                                if let Some(rect_bounds) = planned.rect_bounds {
                                    let mut encoder = context.device.create_command_encoder(
                                        &wgpu::CommandEncoderDescriptor {
                                            label: Some("GPU axis-aligned clip coverage"),
                                        },
                                    );
                                    crate::gpu_axis_rect::render_region_into_encoder(
                                        &context,
                                        &coverage_texture,
                                        rect_bounds,
                                        [tile_width, tile_height],
                                        [origin_x, origin_y],
                                        &mut encoder,
                                        cancelled,
                                    )?;
                                    rect_encoder = Some(encoder);
                                } else {
                                    let prepared = prepared.ok_or_else(|| {
                                        fail("SVG clip geometry plan is inconsistent")
                                    })?;
                                    let edge_buffers = edge_buffers.as_ref().ok_or_else(|| {
                                        fail("SVG clip edge buffers are unavailable")
                                    })?;
                                    crate::gpu_vector_rows::render_region_into(
                                        &coverage_template,
                                        prepared,
                                        edge_buffers,
                                        [tile_width, tile_height],
                                        [origin_x, origin_y],
                                        &coverage_texture,
                                        cancelled,
                                    )?;
                                }
                                let params_bytes = [
                                    tile_width,
                                    tile_height,
                                    origin_x,
                                    origin_y,
                                    canvas_stride,
                                    0,
                                    0,
                                    0,
                                ]
                                .into_iter()
                                .flat_map(u32::to_le_bytes)
                                .collect::<Vec<_>>();
                                let params = svg_uniform(
                                    &context,
                                    "SVG clip union parameters",
                                    &params_bytes,
                                );
                                let bind_group =
                                    context
                                        .device
                                        .create_bind_group(&wgpu::BindGroupDescriptor {
                                            label: Some("Union SVG clip shape coverage"),
                                            layout: &union_pipeline.get_bind_group_layout(0),
                                            entries: &[
                                                wgpu::BindGroupEntry {
                                                    binding: 0,
                                                    resource: wgpu::BindingResource::TextureView(
                                                        &coverage_view,
                                                    ),
                                                },
                                                wgpu::BindGroupEntry {
                                                    binding: 1,
                                                    resource: clip_buffer.as_entire_binding(),
                                                },
                                                wgpu::BindGroupEntry {
                                                    binding: 2,
                                                    resource: params.as_entire_binding(),
                                                },
                                            ],
                                        });
                                let mut encoder = rect_encoder.unwrap_or_else(|| {
                                    context.device.create_command_encoder(
                                        &wgpu::CommandEncoderDescriptor {
                                            label: Some("Union SVG clip shape coverage"),
                                        },
                                    )
                                });
                                {
                                    let mut pass =
                                        encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                            label: Some("Union SVG clip shape coverage"),
                                            timestamp_writes: None,
                                        });
                                    pass.set_pipeline(union_pipeline);
                                    pass.set_bind_group(0, &bind_group, &[]);
                                    pass.dispatch_workgroups(
                                        tile_width.div_ceil(8),
                                        tile_height.div_ceil(8),
                                        1,
                                    );
                                }
                                record_svg_queue_submission();
                                last = context.queue.submit([encoder.finish()]);
                                reservation.track_submission(&last);
                            }
                        }
                    }

                    #[cfg(test)]
                    if let Some([trace_x, trace_y]) = mask_trace_target {
                        if trace_x < canvas_width && trace_y < canvas_height {
                            let source_offset = (u64::from(trace_y) * u64::from(canvas_stride)
                                + u64::from(trace_x))
                                * 4;
                            let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
                                label: Some("Outlined SVG mask coverage trace"),
                                size: 4,
                                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                                mapped_at_creation: false,
                            });
                            let mut encoder = context.device.create_command_encoder(
                                &wgpu::CommandEncoderDescriptor {
                                    label: Some("Read outlined SVG mask coverage trace"),
                                },
                            );
                            encoder.copy_buffer_to_buffer(
                                clip_buffer,
                                source_offset,
                                &readback,
                                0,
                                4,
                            );
                            record_svg_queue_submission();
                            let submission = context.queue.submit([encoder.finish()]);
                            reservation.track_submission(&submission);
                            let slice = readback.slice(..);
                            let (sender, receiver) = std::sync::mpsc::channel();
                            slice.map_async(wgpu::MapMode::Read, move |result| {
                                let _ = sender.send(result);
                            });
                            context
                                .device
                                .poll(wgpu::PollType::Wait {
                                    submission_index: Some(submission),
                                    timeout: Some(std::time::Duration::from_secs(30)),
                                })
                                .map_err(|problem| {
                                    fail_gpu(format!(
                                        "outlined SVG mask trace did not finish: {problem}"
                                    ))
                                })?;
                            receiver
                                .recv()
                                .map_err(|_| {
                                    fail_gpu("outlined SVG mask trace map channel closed")
                                })?
                                .map_err(fail_gpu)?;
                            let mapped = slice.get_mapped_range().map_err(|problem| {
                                fail_gpu(format!("outlined SVG mask trace map failed: {problem}"))
                            })?;
                            let outside = u32::from_le_bytes(mapped[..4].try_into().unwrap());
                            drop(mapped);
                            readback.unmap();
                            SVG_MASK_TRACE_RESULT.with(|result| {
                                let mut result = result.borrow_mut();
                                let values = result.get_or_insert_with(Vec::new);
                                values.extend_from_slice(&[
                                    mask_layer_index as u32,
                                    outside,
                                    255u32.saturating_sub(outside),
                                ]);
                            });
                        }
                    }

                    let params_bytes = [canvas_width, canvas_height, canvas_stride, 0]
                        .into_iter()
                        .flat_map(u32::to_le_bytes)
                        .collect::<Vec<_>>();
                    let params = svg_uniform(&context, "SVG clip apply parameters", &params_bytes);
                    let bind_group = context
                        .device
                        .create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("Apply SVG clip coverage"),
                            layout: &apply_pipeline.get_bind_group_layout(0),
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: clip_buffer.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: mask_stack
                                        .last()
                                        .filter(|(mask_depth, _)| *mask_depth == depth)
                                        .map(|_| mask_canvases[depth].as_entire_binding())
                                        .unwrap_or_else(|| {
                                            group_canvases[depth].as_entire_binding()
                                        }),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: params.as_entire_binding(),
                                },
                            ],
                        });
                    let mut encoder =
                        context
                            .device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("Apply SVG clip coverage"),
                            });
                    {
                        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("Apply SVG clip coverage"),
                            timestamp_writes: None,
                        });
                        pass.set_pipeline(apply_pipeline);
                        pass.set_bind_group(0, &bind_group, &[]);
                        dispatch_svg_linear(&mut pass, (canvas_width * canvas_height).div_ceil(64));
                    }
                    record_svg_queue_submission();
                    last = context.queue.submit([encoder.finish()]);
                    reservation.track_submission(&last);
                }
            }
            SvgOperation::EndOpacityGroup => {
                let (depth, opacity, origin, size) = group_stack
                    .pop()
                    .ok_or_else(|| fail_gpu("SVG opacity group end is unmatched"))?;
                let blend_mode = group_blend_modes
                    .pop()
                    .ok_or_else(|| fail_gpu("SVG opacity group blend stack is unmatched"))?;
                let source = &group_canvases[depth];
                #[cfg(test)]
                if let Some([x, y]) = group_trace_target {
                    let already_captured =
                        SVG_GROUP_TRACE_RESULT.with(|result| result.borrow().is_some());
                    if !already_captured && x < size[0] && y < size[1] {
                        let source_offset =
                            (u64::from(y) * u64::from(group_buffer_sizes[depth][0]) + u64::from(x))
                                * 4;
                        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("Outlined SVG group intermediate pixel"),
                            size: 4,
                            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                        let mut encoder = context.device.create_command_encoder(
                            &wgpu::CommandEncoderDescriptor {
                                label: Some("Read outlined SVG group intermediate pixel"),
                            },
                        );
                        encoder.copy_buffer_to_buffer(source, source_offset, &readback, 0, 4);
                        record_svg_queue_submission();
                        let submission = context.queue.submit([encoder.finish()]);
                        reservation.track_submission(&submission);
                        let slice = readback.slice(..);
                        let (sender, receiver) = std::sync::mpsc::channel();
                        slice.map_async(wgpu::MapMode::Read, move |result| {
                            let _ = sender.send(result);
                        });
                        context
                            .device
                            .poll(wgpu::PollType::Wait {
                                submission_index: Some(submission),
                                timeout: Some(std::time::Duration::from_secs(30)),
                            })
                            .map_err(|problem| {
                                fail_gpu(format!(
                                    "outlined SVG group trace did not finish: {problem}"
                                ))
                            })?;
                        receiver
                            .recv()
                            .map_err(|_| fail_gpu("outlined SVG group trace map channel closed"))?
                            .map_err(fail_gpu)?;
                        let mapped = slice.get_mapped_range().map_err(|problem| {
                            fail_gpu(format!("outlined SVG group trace map failed: {problem}"))
                        })?;
                        let pixel = mapped[..4].try_into().unwrap();
                        drop(mapped);
                        readback.unmap();
                        SVG_GROUP_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(pixel));
                    }
                }
                let (destination, destination_size, destination_stride, destination_origin) =
                    if let Some((slot, _)) = pattern_stack
                        .last()
                        .filter(|(_, base_depth)| group_stack.len() == *base_depth)
                    {
                        let size = geometry.pattern_canvas_sizes[*slot];
                        (&pattern_canvases[*slot], size, size[0], origin)
                    } else if let Some((parent, _, _, parent_size)) = group_stack.last() {
                        if let Some((mask_depth, _)) = mask_stack
                            .last()
                            .filter(|(mask_depth, _)| mask_depth == parent)
                        {
                            let _ = mask_depth;
                            (
                                &mask_canvases[*parent],
                                *parent_size,
                                group_buffer_sizes[*parent][0],
                                origin,
                            )
                        } else {
                            (
                                &group_canvases[*parent],
                                *parent_size,
                                group_buffer_sizes[*parent][0],
                                origin,
                            )
                        }
                    } else {
                        (&packed, [width, height], width, origin)
                    };
                let group_pipeline = group_composite
                    .as_ref()
                    .ok_or_else(|| fail_gpu("SVG opacity group pipeline was not initialized"))?;
                let parameters = [
                    size[0],
                    size[1],
                    opacity.to_bits(),
                    group_buffer_sizes[depth][0],
                    destination_origin[0] as u32,
                    destination_origin[1] as u32,
                    destination_stride,
                    destination_size[0],
                    destination_size[1],
                    blend_mode,
                    0,
                    0,
                ]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>();
                let params = svg_uniform(&context, "SVG opacity group parameters", &parameters);
                let bind_group = context
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Composite SVG opacity group"),
                        layout: &group_pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: source.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: destination.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: params.as_entire_binding(),
                            },
                        ],
                    });
                let mut encoder =
                    context
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Composite SVG opacity group"),
                        });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Composite SVG opacity group"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(group_pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    let group_pixels = u64::from(size[0]) * u64::from(size[1]);
                    dispatch_svg_linear(&mut pass, (group_pixels as u32).div_ceil(64));
                }
                record_svg_queue_submission();
                last = context.queue.submit([encoder.finish()]);
                reservation.track_submission(&last);
            }
            SvgOperation::Raster(operation) => {
                let (canvas_width, canvas_height, canvas_stride) = group_stack
                    .last()
                    .map(|(depth, _, _, size)| (*size, group_buffer_sizes[*depth][0]))
                    .map(|(size, stride)| (size[0], size[1], stride))
                    .unwrap_or((width, height, width));
                let source = &operation.source;
                let source_bytes = padded_bytes(&source.samples);
                let mut palette_bytes =
                    Vec::with_capacity(source.palette_rgb.len() + source.palette_alpha.len() + 4);
                palette_bytes.extend_from_slice(&source.palette_rgb);
                palette_bytes.extend_from_slice(&source.palette_alpha);
                pad_bytes(&mut palette_bytes);
                let max_binding = device_limits.max_storage_buffer_binding_size;
                if source_bytes.len() as u64 > max_binding
                    || palette_bytes.len() as u64 > max_binding
                    || source_bytes.len() as u64 > device_limits.max_buffer_size
                    || palette_bytes.len() as u64 > device_limits.max_buffer_size
                {
                    wait_svg(&context, last.clone())?;
                    return Err(fail("embedded SVG samples exceed GPU storage limits"));
                }
                let source_buffer =
                    context
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Embedded SVG raw decoded samples"),
                            contents: &source_bytes,
                            usage: wgpu::BufferUsages::STORAGE,
                        });
                let palette_buffer =
                    context
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Embedded SVG palette metadata"),
                            contents: &palette_bytes,
                            usage: wgpu::BufferUsages::STORAGE,
                        });
                retained_raster_buffers.push((source_buffer, palette_buffer));
                let source_buffer = &retained_raster_buffers.last().unwrap().0;
                let palette_buffer = &retained_raster_buffers.last().unwrap().1;
                let Some(bounds) = operation.path.compute_tight_bounds() else {
                    continue;
                };
                let region_x =
                    (bounds.left().floor() as i64).clamp(0, i64::from(canvas_width)) as u32;
                let region_y =
                    (bounds.top().floor() as i64).clamp(0, i64::from(canvas_height)) as u32;
                let region_right =
                    (bounds.right().ceil() as i64).clamp(0, i64::from(canvas_width)) as u32;
                let region_bottom =
                    (bounds.bottom().ceil() as i64).clamp(0, i64::from(canvas_height)) as u32;
                if region_right <= region_x || region_bottom <= region_y {
                    continue;
                }
                let planned = match &prepared_geometry.operations[operation_index] {
                    SvgPreparedOperation::Raster(fill) => fill.as_ref(),
                    _ => None,
                }
                .ok_or_else(|| fail("SVG raster geometry plan is inconsistent"))?;
                if planned.canvas != [canvas_width, canvas_height] {
                    return Err(fail("SVG raster geometry canvas changed after preflight"));
                }
                let cached = planned.cached.as_ref();
                let fallback = if cached.is_none() {
                    Some(
                        crate::vector_coverage::prepare_tiny_path_fill_centered(
                            &operation.path,
                            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                            canvas_width,
                            canvas_height,
                            true,
                        )
                        .ok_or_else(|| {
                            fail("embedded image rectangle exceeds GPU geometry bounds")
                        })?,
                    )
                } else {
                    None
                };
                let prepared = cached
                    .or(fallback.as_ref())
                    .ok_or_else(|| fail("SVG raster geometry plan is inconsistent"))?;
                if prepared_fill_upload_bytes(prepared) != Some(planned.upload_bytes) {
                    return Err(fail("SVG raster geometry bytes changed after preflight"));
                }
                let edge_buffers = crate::gpu_vector_rows::upload_fill(&context, prepared)?;
                let pipeline = raster_pipeline
                    .as_ref()
                    .ok_or_else(|| fail_gpu("embedded SVG raster pipeline is unavailable"))?;
                let tile_x_start = region_x / SVG_COVERAGE_TILE;
                let tile_x_end = (region_right - 1) / SVG_COVERAGE_TILE;
                let tile_y_start = region_y / SVG_COVERAGE_TILE;
                let tile_y_end = (region_bottom - 1) / SVG_COVERAGE_TILE;
                for tile_y in tile_y_start..=tile_y_end {
                    for tile_x in tile_x_start..=tile_x_end {
                        if cancelled() {
                            wait_svg(&context, last.clone())?;
                            return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
                        }
                        let origin_x = tile_x * SVG_COVERAGE_TILE;
                        let origin_y = tile_y * SVG_COVERAGE_TILE;
                        let tile_width = SVG_COVERAGE_TILE.min(canvas_width - origin_x);
                        let tile_height = SVG_COVERAGE_TILE.min(canvas_height - origin_y);
                        if let Err(problem) = crate::gpu_vector_rows::render_region_into(
                            &coverage_template,
                            prepared,
                            &edge_buffers,
                            [tile_width, tile_height],
                            [origin_x, origin_y],
                            &coverage_texture,
                            cancelled,
                        ) {
                            record_svg_queue_submission();
                            last = context.queue.submit([]);
                            reservation.track_submission(&last);
                            let _ = wait_svg(&context, last);
                            return Err(problem);
                        }
                        let words0 = [
                            canvas_width,
                            canvas_height,
                            source.width,
                            source.height,
                            source.channels,
                            source.bits_per_channel,
                            source.row_bytes,
                            operation.sampling,
                        ];
                        let pdf_image_profile = match operation.pdf_color_space {
                            None => 0,
                            Some(PdfImageColorSpace::DeviceRgb) => 1,
                            Some(PdfImageColorSpace::DeviceGray) => 2,
                        };
                        let words1 = [
                            u32::from(source.indexed),
                            source.transparency_kind,
                            source.transparency_key[0],
                            source.transparency_key[1],
                            source.transparency_key[2],
                            source.palette_rgb.len() as u32,
                            source.palette_alpha.len() as u32,
                            source.pdf_raw_layout,
                            origin_x,
                            origin_y,
                            tile_width,
                            tile_height,
                        ];
                        let mut parameter_bytes = words0
                            .into_iter()
                            .flat_map(u32::to_le_bytes)
                            .collect::<Vec<_>>();
                        for value in operation.inverse[..4].iter().copied() {
                            parameter_bytes.extend_from_slice(&value.to_le_bytes());
                        }
                        for value in [operation.inverse[4], operation.inverse[5], 0.0, 0.0] {
                            parameter_bytes.extend_from_slice(&value.to_le_bytes());
                        }
                        parameter_bytes.extend(words1.into_iter().flat_map(u32::to_le_bytes));
                        parameter_bytes.extend(
                            [
                                raster_trace_target.map_or(0, |target| target[0]),
                                raster_trace_target.map_or(0, |target| target[1]),
                                if raster_trace_target.is_some() { 1 } else { 0 },
                                0,
                            ]
                            .into_iter()
                            .flat_map(u32::to_le_bytes),
                        );
                        parameter_bytes.extend(
                            [
                                canvas_stride,
                                pdf_image_profile,
                                operation.pdf_opacity.to_bits(),
                                0,
                            ]
                            .into_iter()
                            .flat_map(u32::to_le_bytes),
                        );
                        let parameters = svg_uniform(
                            &context,
                            "Embedded SVG image parameters",
                            &parameter_bytes,
                        );
                        let bind_group =
                            context
                                .device
                                .create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("Sample embedded SVG image into byte canvas"),
                                    layout: &pipeline.get_bind_group_layout(0),
                                    entries: &[
                                        wgpu::BindGroupEntry {
                                            binding: 0,
                                            resource: wgpu::BindingResource::TextureView(
                                                &coverage_view,
                                            ),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 1,
                                            resource: source_buffer.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 2,
                                            resource: palette_buffer.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 3,
                                            resource: group_stack
                                                .last()
                                                .map(|(depth, _, _, _)| {
                                                    mask_stack
                                                        .last()
                                                        .filter(|(mask_depth, _)| {
                                                            mask_depth == depth
                                                        })
                                                        .map(|_| {
                                                            mask_canvases[*depth]
                                                                .as_entire_binding()
                                                        })
                                                        .unwrap_or_else(|| {
                                                            group_canvases[*depth]
                                                                .as_entire_binding()
                                                        })
                                                })
                                                .unwrap_or_else(|| packed.as_entire_binding()),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 4,
                                            resource: parameters.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 5,
                                            resource: raster_trace_buffer.as_entire_binding(),
                                        },
                                    ],
                                });
                        let mut encoder = context.device.create_command_encoder(
                            &wgpu::CommandEncoderDescriptor {
                                label: Some("Composite embedded SVG image"),
                            },
                        );
                        {
                            let mut pass =
                                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                    label: Some("Composite embedded SVG image"),
                                    timestamp_writes: None,
                                });
                            pass.set_pipeline(pipeline);
                            pass.set_bind_group(0, &bind_group, &[]);
                            pass.dispatch_workgroups(
                                tile_width.div_ceil(8),
                                tile_height.div_ceil(8),
                                1,
                            );
                        }
                        record_svg_queue_submission();
                        last = context.queue.submit([encoder.finish()]);
                        reservation.track_submission(&last);
                    }
                }
            }
            SvgOperation::Paint(operation) | SvgOperation::Hairline(operation) => {
                let active_pattern = pattern_stack.last().copied();
                let pattern_canvas_is_target =
                    active_pattern.is_some_and(|(_, group_depth)| group_stack.len() == group_depth);
                // Restrict test tracing to the consumer paint. Recording a
                // traced pixel while drawing the tile contents would race
                // with the repeated-sample tap trace in the shared buffer.
                let operation_trace_target =
                    active_pattern.is_none().then_some(trace_target).flatten();
                let (canvas_width, canvas_height, canvas_stride) = if pattern_canvas_is_target {
                    let (slot, _) = active_pattern.unwrap();
                    let size = geometry.pattern_canvas_sizes[slot];
                    (size[0], size[1], size[0])
                } else {
                    group_stack
                        .last()
                        .map(|(depth, _, _, size)| (*size, group_buffer_sizes[*depth][0]))
                        .map(|(size, stride)| (size[0], size[1], stride))
                        .unwrap_or((width, height, width))
                };
                if operation.paint.opacity <= 0.0 {
                    continue;
                }
                let bounds = if let Some(line) = operation.hairline_fixed {
                    [
                        line[0].min(line[2]) as f32 / 64.0,
                        line[1].min(line[3]) as f32 / 64.0,
                        line[0].max(line[2]) as f32 / 64.0,
                        line[1].max(line[3]) as f32 / 64.0,
                    ]
                } else if let Some(bounds) = operation.path.compute_tight_bounds() {
                    [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
                } else {
                    continue;
                };
                let margin = if operation.hairline_fixed.is_some() {
                    1.0
                } else {
                    0.0
                };
                let region_x =
                    ((bounds[0] - margin).floor() as i64).clamp(0, i64::from(canvas_width)) as u32;
                let region_y =
                    ((bounds[1] - margin).floor() as i64).clamp(0, i64::from(canvas_height)) as u32;
                let region_right =
                    ((bounds[2] + margin).ceil() as i64).clamp(0, i64::from(canvas_width)) as u32;
                let region_bottom =
                    ((bounds[3] + margin).ceil() as i64).clamp(0, i64::from(canvas_height)) as u32;
                if region_right <= region_x || region_bottom <= region_y {
                    continue;
                }
                let winding = operation.kind == SvgPaintKind::Stroke
                    || operation.rule == SvgFillRule::Winding;
                let planned = match &prepared_geometry.operations[operation_index] {
                    SvgPreparedOperation::Paint(fill) => fill.as_ref(),
                    _ => None,
                };
                let planned = if operation.hairline_fixed.is_none() {
                    Some(planned.ok_or_else(|| fail("SVG paint geometry plan is inconsistent"))?)
                } else {
                    None
                };
                if let Some(planned) = planned {
                    if planned.canvas != [canvas_width, canvas_height] {
                        return Err(fail("SVG paint geometry canvas changed after preflight"));
                    }
                }
                let rect_bounds = planned.and_then(|fill| fill.rect_bounds);
                let cached = planned
                    .filter(|fill| fill.rect_bounds.is_none())
                    .and_then(|fill| fill.cached.as_ref());
                let fallback = if operation.hairline_fixed.is_none()
                    && rect_bounds.is_none()
                    && cached.is_none()
                {
                    Some(
                        crate::vector_coverage::prepare_tiny_path_fill_centered(
                            &operation.path,
                            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                            canvas_width,
                            canvas_height,
                            winding,
                        )
                        .ok_or_else(|| fail("outlined text path exceeds GPU geometry bounds"))?,
                    )
                } else {
                    None
                };
                if let (Some(planned), Some(prepared)) = (planned, cached.or(fallback.as_ref())) {
                    if prepared_fill_upload_bytes(prepared) != Some(planned.upload_bytes) {
                        return Err(fail("SVG paint geometry bytes changed after preflight"));
                    }
                }
                let prepared = cached.or(fallback.as_ref());
                let edge_buffers = if rect_bounds.is_some() {
                    None
                } else {
                    prepared
                        .as_ref()
                        .map(|prepared| crate::gpu_vector_rows::upload_fill(&context, prepared))
                        .transpose()?
                };
                let tile_x_start = region_x / SVG_COVERAGE_TILE;
                let tile_x_end = (region_right - 1) / SVG_COVERAGE_TILE;
                let tile_y_start = region_y / SVG_COVERAGE_TILE;
                let tile_y_end = (region_bottom - 1) / SVG_COVERAGE_TILE;
                let mut stop_words = Vec::<f32>::new();
                let (
                    gradient_params,
                    inverse0,
                    inverse1,
                    paint_kind,
                    spread,
                    stop_count,
                    radial_mode,
                ) = if let Some(gradient) = &operation.paint.gradient {
                    let (coordinates, inverse, spread, stops) = match gradient {
                        SvgGradient::Linear(gradient) => (
                            gradient.coordinates,
                            gradient.inverse,
                            gradient.spread,
                            gradient.stops.as_slice(),
                        ),
                        SvgGradient::Radial(gradient) => {
                            let mode = gradient.radial_mode & 255;
                            let coordinates = if mode == 0 {
                                [gradient.center[0], gradient.center[1], gradient.radius, 0.0]
                            } else {
                                [0.0, 0.0, gradient.radial_scale, gradient.radial_bias]
                            };
                            (
                                coordinates,
                                gradient.inverse,
                                gradient.spread,
                                gradient.stops.as_slice(),
                            )
                        }
                    };
                    let radial_mode = match gradient {
                        SvgGradient::Radial(gradient) => gradient.radial_mode,
                        SvgGradient::Linear(_) => 0,
                    };
                    for stop in stops {
                        stop_words.extend_from_slice(&stop[..4]);
                        let stop_alpha =
                            ((stop[4] * operation.paint.opacity * 255.0 + 0.5).floor() / 255.0)
                                .clamp(0.0, 1.0);
                        stop_words.extend_from_slice(&[stop_alpha, 0.0, 0.0, 0.0]);
                    }
                    (
                        coordinates,
                        [inverse[0], inverse[1], inverse[2], inverse[3]],
                        [inverse[4], inverse[5], 0.0, 0.0],
                        match gradient {
                            SvgGradient::Linear(_) => 1u32,
                            SvgGradient::Radial(_) => 2u32,
                        },
                        spread,
                        stops.len() as u32,
                        radial_mode,
                    )
                } else if let Some(pattern) = &operation.paint.pattern {
                    stop_words.resize(8, 0.0);
                    let inverse_is_translation = pattern.inverse[0] == 1.0
                        && pattern.inverse[1] == 0.0
                        && pattern.inverse[3] == 0.0
                        && pattern.inverse[4] == 1.0;
                    (
                        [0.0; 4],
                        [
                            pattern.inverse[0],
                            pattern.inverse[1],
                            pattern.inverse[2],
                            pattern.inverse[3],
                        ],
                        [pattern.inverse[4], pattern.inverse[5], 0.0, 0.0],
                        3,
                        0,
                        pattern.size[0],
                        u32::from(inverse_is_translation),
                    )
                } else {
                    // Solid operations bind one zero stop to keep the same shader
                    // layout while avoiding a separate solid-color pipeline.
                    stop_words.resize(8, 0.0);
                    (
                        [0.0; 4],
                        [1.0, 0.0, 0.0, 0.0],
                        [1.0, 0.0, 0.0, 0.0],
                        0,
                        0,
                        0,
                        0,
                    )
                };
                // TinySkia's blitter selects Source + Lerp1Float for a
                // globally opaque shader. Linear gradients qualify only when
                // every opacity-adjusted stop remains fully opaque; radial
                // gradients are conservatively non-opaque in TinySkia.
                let opaque_source = match paint_kind {
                    0 => {
                        ((operation.paint.opacity.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u32)
                            == 255
                    }
                    1 => stop_words.chunks_exact(8).all(|stop| stop[4] == 1.0),
                    _ => false,
                };
                let stops_buffer =
                    context
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Outlined SVG linear gradient stops"),
                            contents: &f32_slice_bytes(&stop_words),
                            usage: wgpu::BufferUsages::STORAGE,
                        });
                for tile_y in tile_y_start..=tile_y_end {
                    for tile_x in tile_x_start..=tile_x_end {
                        if cancelled() {
                            paint_batch_encoder.take();
                            wait_svg(&context, last.clone())?;
                            return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
                        }
                        let origin_x = tile_x * SVG_COVERAGE_TILE;
                        let origin_y = tile_y * SVG_COVERAGE_TILE;
                        let tile_width = SVG_COVERAGE_TILE.min(canvas_width - origin_x);
                        let tile_height = SVG_COVERAGE_TILE.min(canvas_height - origin_y);
                        if let Some(line) = operation.hairline_fixed {
                            let horizontal = (line[2] - line[0]).abs() > (line[3] - line[1]).abs();
                            let Some(step) = hairline_tile_step(
                                line,
                                horizontal,
                                if horizontal { origin_x } else { origin_y },
                            ) else {
                                continue;
                            };
                            if paint_batch_encoder.is_none() {
                                paint_batch_encoder = Some(context.device.create_command_encoder(
                                    &wgpu::CommandEncoderDescriptor {
                                        label: Some("Outlined SVG paint tile batch"),
                                    },
                                ));
                            }
                            let pipeline = hairline_pipeline
                                .as_ref()
                                .ok_or_else(|| fail_gpu("SVG hairline pipeline is unavailable"))?;
                            let parameter_words = [
                                origin_x,
                                origin_y,
                                tile_width,
                                tile_height,
                                canvas_width,
                                canvas_height,
                                u32::from(!horizontal),
                                0,
                                line[0] as u32,
                                line[1] as u32,
                                line[2] as u32,
                                line[3] as u32,
                                step[0] as u32,
                                step[1] as u32,
                                step[2] as u32,
                                step[3] as u32,
                            ];
                            let parameters = svg_uniform(
                                &context,
                                "Outlined SVG hairline parameters",
                                &parameter_words
                                    .into_iter()
                                    .flat_map(u32::to_le_bytes)
                                    .collect::<Vec<_>>(),
                            );
                            let bind_group =
                                context
                                    .device
                                    .create_bind_group(&wgpu::BindGroupDescriptor {
                                        label: Some("Outlined SVG hairline coverage"),
                                        layout: &pipeline.get_bind_group_layout(0),
                                        entries: &[
                                            wgpu::BindGroupEntry {
                                                binding: 0,
                                                resource: wgpu::BindingResource::TextureView(
                                                    &coverage_view,
                                                ),
                                            },
                                            wgpu::BindGroupEntry {
                                                binding: 1,
                                                resource: parameters.as_entire_binding(),
                                            },
                                        ],
                                    });
                            let encoder = paint_batch_encoder
                                .as_mut()
                                .ok_or_else(|| fail_gpu("SVG paint tile batch is unavailable"))?;
                            {
                                let mut pass =
                                    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                        label: Some("Rasterize outlined SVG hairline"),
                                        timestamp_writes: None,
                                    });
                                pass.set_pipeline(pipeline);
                                pass.set_bind_group(0, &bind_group, &[]);
                                pass.dispatch_workgroups(
                                    tile_width.div_ceil(8),
                                    tile_height.div_ceil(8),
                                    1,
                                );
                            }
                        } else if let Some(rect_bounds) = rect_bounds {
                            if paint_batch_encoder.is_none() {
                                paint_batch_encoder = Some(context.device.create_command_encoder(
                                    &wgpu::CommandEncoderDescriptor {
                                        label: Some("Outlined SVG rectangle paint tile batch"),
                                    },
                                ));
                            }
                            let encoder = paint_batch_encoder
                                .as_mut()
                                .ok_or_else(|| fail_gpu("SVG paint tile batch is unavailable"))?;
                            let render_rect = if operation.paint.pdf_rgba.is_some() {
                                crate::gpu_axis_rect::render_pdf_rect_region_into_encoder
                            } else {
                                crate::gpu_axis_rect::render_region_into_encoder
                            };
                            if let Err(problem) = render_rect(
                                &context,
                                &coverage_texture,
                                rect_bounds,
                                [tile_width, tile_height],
                                [origin_x, origin_y],
                                encoder,
                                cancelled,
                            ) {
                                paint_batch_encoder.take();
                                let _ = wait_svg(&context, last);
                                return Err(problem);
                            }
                        } else if let (Some(prepared), Some(edge_buffers)) =
                            (prepared.as_ref(), edge_buffers.as_ref())
                        {
                            if paint_batch_encoder.is_none() {
                                paint_batch_encoder = Some(context.device.create_command_encoder(
                                    &wgpu::CommandEncoderDescriptor {
                                        label: Some("Outlined SVG paint tile batch"),
                                    },
                                ));
                            }
                            let encoder = paint_batch_encoder
                                .as_mut()
                                .ok_or_else(|| fail_gpu("SVG paint tile batch is unavailable"))?;
                            if let Err(problem) =
                                crate::gpu_vector_rows::render_region_into_encoder_with_timestamp(
                                    crate::gpu_vector_rows::GpuVectorRegionRequest {
                                        template: &coverage_template,
                                        prepared,
                                        buffers: edge_buffers,
                                        logical_size: [tile_width, tile_height],
                                        global_origin: [origin_x, origin_y],
                                        output: &coverage_texture,
                                        packed_mask: None,
                                        timestamp_writes: None,
                                        suppress_default_timestamp: false,
                                    },
                                    encoder,
                                    cancelled,
                                )
                            {
                                paint_batch_encoder.take();
                                let _ = wait_svg(&context, last);
                                return Err(problem);
                            }
                        }
                        if let Some(shading) = operation.paint.pdf_axial.as_ref() {
                            let pipeline = pdf_axial_composite.as_ref().ok_or_else(|| {
                                fail_gpu("PDF axial shading pipeline is unavailable")
                            })?;
                            let params_words = [
                                canvas_width,
                                canvas_height,
                                origin_x,
                                origin_y,
                                tile_width,
                                tile_height,
                                canvas_stride,
                                0,
                            ];
                            let mut params_bytes = params_words
                                .into_iter()
                                .flat_map(u32::to_le_bytes)
                                .collect::<Vec<_>>();
                            let range = shading
                                .function_range
                                .unwrap_or([0.0, 1.0, 0.0, 1.0, 0.0, 1.0]);
                            let floats = [
                                shading.p0[0],
                                shading.p0[1],
                                shading.domain[0],
                                shading.domain[1],
                                shading.p1[0],
                                shading.p1[1],
                                shading.function_domain[0],
                                shading.function_domain[1],
                                shading.c0[0],
                                shading.c0[1],
                                shading.c0[2],
                                shading.exponent,
                                shading.c1[0],
                                shading.c1[1],
                                shading.c1[2],
                                operation.paint.opacity,
                                shading.inverse[0],
                                shading.inverse[1],
                                shading.inverse[2],
                                shading.inverse[3],
                                shading.inverse[4],
                                shading.inverse[5],
                                0.0,
                                0.0,
                            ];
                            params_bytes.extend(floats.into_iter().flat_map(f32::to_le_bytes));
                            params_bytes.extend(
                                [
                                    u32::from(shading.extend[0]),
                                    u32::from(shading.extend[1]),
                                    u32::from(shading.function_range.is_some()),
                                    0,
                                ]
                                .into_iter()
                                .flat_map(u32::to_le_bytes),
                            );
                            params_bytes.extend(
                                [range[0], range[1], range[2], range[3]]
                                    .into_iter()
                                    .flat_map(f32::to_le_bytes),
                            );
                            params_bytes.extend(
                                [range[4], range[5], 0.0, 0.0]
                                    .into_iter()
                                    .flat_map(f32::to_le_bytes),
                            );
                            if params_bytes.len() != 176 {
                                return Err(fail_gpu("PDF axial shading parameters are invalid"));
                            }
                            let parameters = svg_uniform(
                                &context,
                                "PDF SVG axial shading parameters",
                                &params_bytes,
                            );
                            let destination = if pattern_canvas_is_target {
                                let (slot, _) = active_pattern
                                    .ok_or_else(|| fail_gpu("SVG pattern stack is inconsistent"))?;
                                pattern_canvases[slot].as_entire_binding()
                            } else {
                                group_stack
                                    .last()
                                    .map(|(depth, _, _, _)| {
                                        mask_stack
                                            .last()
                                            .filter(|(mask_depth, _)| mask_depth == depth)
                                            .map(|_| mask_canvases[*depth].as_entire_binding())
                                            .unwrap_or_else(|| {
                                                group_canvases[*depth].as_entire_binding()
                                            })
                                    })
                                    .unwrap_or_else(|| packed.as_entire_binding())
                            };
                            let bind_group =
                                context
                                    .device
                                    .create_bind_group(&wgpu::BindGroupDescriptor {
                                        label: Some("Composite PDF SVG axial shading"),
                                        layout: &pipeline.get_bind_group_layout(0),
                                        entries: &[
                                            wgpu::BindGroupEntry {
                                                binding: 0,
                                                resource: wgpu::BindingResource::TextureView(
                                                    &coverage_view,
                                                ),
                                            },
                                            wgpu::BindGroupEntry {
                                                binding: 1,
                                                resource: destination,
                                            },
                                            wgpu::BindGroupEntry {
                                                binding: 2,
                                                resource: parameters.as_entire_binding(),
                                            },
                                        ],
                                    });
                            let encoder = paint_batch_encoder
                                .as_mut()
                                .ok_or_else(|| fail_gpu("SVG paint tile batch is unavailable"))?;
                            {
                                let mut pass =
                                    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                        label: Some("Composite PDF SVG axial shading"),
                                        timestamp_writes: None,
                                    });
                                pass.set_pipeline(pipeline);
                                pass.set_bind_group(0, &bind_group, &[]);
                                pass.dispatch_workgroups(
                                    tile_width.div_ceil(8),
                                    tile_height.div_ceil(8),
                                    1,
                                );
                            }
                            paint_batch_tiles += 1;
                            record_svg_paint_tile();
                            if paint_batch_tiles == SVG_PAINT_BATCH_TILES {
                                let encoder = paint_batch_encoder.take().ok_or_else(|| {
                                    fail_gpu("SVG paint tile batch is unavailable")
                                })?;
                                record_svg_queue_submission();
                                last = context.queue.submit([encoder.finish()]);
                                reservation.track_submission(&last);
                                paint_batch_tiles = 0;
                            }
                            continue;
                        }
                        if let Some(rgba) = operation.paint.pdf_rgba {
                            let pipeline = pdf_solid_composite.as_ref().ok_or_else(|| {
                                fail_gpu("PDF original-float paint pipeline is unavailable")
                            })?;
                            let params_words = [
                                canvas_width,
                                canvas_height,
                                origin_x,
                                origin_y,
                                tile_width,
                                tile_height,
                                0,
                                0,
                            ];
                            let params_bytes = params_words
                                .into_iter()
                                .flat_map(u32::to_le_bytes)
                                .chain(rgba.into_iter().flat_map(f32::to_le_bytes))
                                .chain(
                                    [canvas_stride, u32::from(rect_bounds.is_some()), 0, 0]
                                        .into_iter()
                                        .flat_map(u32::to_le_bytes),
                                )
                                .collect::<Vec<_>>();
                            if params_bytes.len() != 64 {
                                return Err(fail_gpu("PDF paint parameter layout is invalid"));
                            }
                            let parameters = svg_uniform(
                                &context,
                                "PDF SVG original-float paint parameters",
                                &params_bytes,
                            );
                            let destination = if pattern_canvas_is_target {
                                let (slot, _) = active_pattern
                                    .ok_or_else(|| fail_gpu("SVG pattern stack is inconsistent"))?;
                                pattern_canvases[slot].as_entire_binding()
                            } else {
                                group_stack
                                    .last()
                                    .map(|(depth, _, _, _)| {
                                        mask_stack
                                            .last()
                                            .filter(|(mask_depth, _)| mask_depth == depth)
                                            .map(|_| mask_canvases[*depth].as_entire_binding())
                                            .unwrap_or_else(|| {
                                                group_canvases[*depth].as_entire_binding()
                                            })
                                    })
                                    .unwrap_or_else(|| packed.as_entire_binding())
                            };
                            let bind_group =
                                context
                                    .device
                                    .create_bind_group(&wgpu::BindGroupDescriptor {
                                        label: Some("Composite PDF SVG paint"),
                                        layout: &pipeline.get_bind_group_layout(0),
                                        entries: &[
                                            wgpu::BindGroupEntry {
                                                binding: 0,
                                                resource: wgpu::BindingResource::TextureView(
                                                    &coverage_view,
                                                ),
                                            },
                                            wgpu::BindGroupEntry {
                                                binding: 1,
                                                resource: destination,
                                            },
                                            wgpu::BindGroupEntry {
                                                binding: 2,
                                                resource: parameters.as_entire_binding(),
                                            },
                                        ],
                                    });
                            let encoder = paint_batch_encoder
                                .as_mut()
                                .ok_or_else(|| fail_gpu("SVG paint tile batch is unavailable"))?;
                            {
                                let mut pass =
                                    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                        label: Some("Composite PDF SVG paint"),
                                        timestamp_writes: None,
                                    });
                                pass.set_pipeline(pipeline);
                                pass.set_bind_group(0, &bind_group, &[]);
                                pass.dispatch_workgroups(
                                    tile_width.div_ceil(8),
                                    tile_height.div_ceil(8),
                                    1,
                                );
                            }
                            paint_batch_tiles += 1;
                            record_svg_paint_tile();
                            if paint_batch_tiles == SVG_PAINT_BATCH_TILES {
                                let encoder = paint_batch_encoder.take().ok_or_else(|| {
                                    fail_gpu("SVG paint tile batch is unavailable")
                                })?;
                                record_svg_queue_submission();
                                last = context.queue.submit([encoder.finish()]);
                                reservation.track_submission(&last);
                                paint_batch_tiles = 0;
                            }
                            continue;
                        }
                        let params_words = [
                            canvas_width,
                            canvas_height,
                            origin_x,
                            origin_y,
                            tile_width,
                            tile_height,
                            operation_trace_target.map_or(0, |target| target[0]),
                            operation_trace_target.map_or(0, |target| target[1]),
                        ];
                        let mut params_bytes = params_words
                            .into_iter()
                            .flat_map(u32::to_le_bytes)
                            .chain(
                                [
                                    f32::from(operation.paint.srgb[0]) / 255.0,
                                    f32::from(operation.paint.srgb[1]) / 255.0,
                                    f32::from(operation.paint.srgb[2]) / 255.0,
                                    operation.paint.opacity,
                                ]
                                .into_iter()
                                .flat_map(f32::to_le_bytes),
                            )
                            .chain(
                                gradient_params
                                    .into_iter()
                                    .chain(inverse0)
                                    .chain(inverse1)
                                    .flat_map(f32::to_le_bytes),
                            )
                            .collect::<Vec<_>>();
                        params_bytes.extend(
                            [
                                paint_kind,
                                spread,
                                stop_count,
                                if operation_trace_target.is_some() {
                                    1
                                } else {
                                    0
                                },
                            ]
                            .into_iter()
                            .flat_map(u32::to_le_bytes),
                        );
                        params_bytes.extend(
                            [
                                canvas_stride,
                                if paint_kind == 3 {
                                    operation
                                        .paint
                                        .pattern
                                        .as_ref()
                                        .map_or(0, |pattern| pattern.size[1])
                                } else {
                                    paint_operation_count
                                },
                                u32::from(opaque_source),
                                radial_mode,
                            ]
                            .into_iter()
                            .flat_map(u32::to_le_bytes),
                        );
                        let params = svg_uniform(
                            &context,
                            "Outlined SVG composite parameters",
                            &params_bytes,
                        );
                        let operation_composite = if operation.hairline_fixed.is_some() {
                            hairline_composite.as_ref().ok_or_else(|| {
                                fail_gpu("SVG ordered hairline compositor is unavailable")
                            })?
                        } else {
                            &composite
                        };
                        let bind_group =
                            context
                                .device
                                .create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("Composite outlined SVG path"),
                                    layout: &operation_composite.get_bind_group_layout(0),
                                    entries: &[
                                        wgpu::BindGroupEntry {
                                            binding: 0,
                                            resource: wgpu::BindingResource::TextureView(
                                                &coverage_view,
                                            ),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 1,
                                            resource: if pattern_canvas_is_target {
                                                let (slot, _) =
                                                    active_pattern.ok_or_else(|| {
                                                        fail_gpu(
                                                            "SVG pattern stack is inconsistent",
                                                        )
                                                    })?;
                                                pattern_canvases[slot].as_entire_binding()
                                            } else {
                                                group_stack
                                                    .last()
                                                    .map(|(depth, _, _, _)| {
                                                        mask_stack
                                                            .last()
                                                            .filter(|(mask_depth, _)| {
                                                                mask_depth == depth
                                                            })
                                                            .map(|_| {
                                                                mask_canvases[*depth]
                                                                    .as_entire_binding()
                                                            })
                                                            .unwrap_or_else(|| {
                                                                group_canvases[*depth]
                                                                    .as_entire_binding()
                                                            })
                                                    })
                                                    .unwrap_or_else(|| packed.as_entire_binding())
                                            },
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 2,
                                            resource: params.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 3,
                                            resource: stops_buffer.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 4,
                                            resource: trace_buffer.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 5,
                                            resource: operation
                                                .paint
                                                .pattern
                                                .as_ref()
                                                .map(|pattern| {
                                                    pattern_canvases[pattern.slot]
                                                        .as_entire_binding()
                                                })
                                                .unwrap_or_else(|| {
                                                    empty_pattern.as_entire_binding()
                                                }),
                                        },
                                    ],
                                });
                        let encoder = paint_batch_encoder
                            .as_mut()
                            .ok_or_else(|| fail_gpu("SVG paint tile batch is unavailable"))?;
                        {
                            let mut pass =
                                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                    label: Some("Composite outlined SVG operation"),
                                    timestamp_writes: None,
                                });
                            pass.set_pipeline(operation_composite);
                            pass.set_bind_group(0, &bind_group, &[]);
                            pass.dispatch_workgroups(
                                tile_width.div_ceil(8),
                                tile_height.div_ceil(8),
                                1,
                            );
                        }
                        paint_batch_tiles += 1;
                        record_svg_paint_tile();
                        if paint_batch_tiles == SVG_PAINT_BATCH_TILES {
                            let encoder = paint_batch_encoder
                                .take()
                                .ok_or_else(|| fail_gpu("SVG paint tile batch is unavailable"))?;
                            record_svg_queue_submission();
                            last = context.queue.submit([encoder.finish()]);
                            reservation.track_submission(&last);
                            paint_batch_tiles = 0;
                        }
                    }
                }
                paint_operation_count += 1;
                operation_count += 1;
                if operation_count.is_multiple_of(SVG_GEOMETRY_IN_FLIGHT) {
                    if let Some(encoder) = paint_batch_encoder.take() {
                        record_svg_queue_submission();
                        last = context.queue.submit([encoder.finish()]);
                        reservation.track_submission(&last);
                        paint_batch_tiles = 0;
                    }
                    wait_svg(&context, last.clone())?;
                }
            }
        }
    }
    if let Some(encoder) = paint_batch_encoder.take() {
        record_svg_queue_submission();
        last = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&last);
    }
    if !group_stack.is_empty() {
        return Err(fail_gpu("SVG opacity group stack was not closed"));
    }

    let finish = svg_pipeline(
        &context,
        &FINISH_PIPELINE,
        "Outlined SVG linear conversion",
        SVG_FINISH_WGSL,
        &[
            svg_storage_buffer(0, true),
            svg_layout_entry(
                1,
                wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba32Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
            ),
            svg_layout_entry(
                2,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
            ),
        ],
    )?;
    if cancelled() {
        wait_svg(&context, last)?;
        return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
    }
    let dims = [width, height, 0, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let params = svg_uniform(&context, "Outlined SVG finish parameters", &dims);
    let output_view = output_texture.create_view(&Default::default());
    let finish_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Finish outlined SVG frame"),
            layout: &finish.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: packed.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params.as_entire_binding(),
                },
            ],
        });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Convert outlined SVG to linear RGBA"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Convert outlined SVG to linear RGBA"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&finish);
        pass.set_bind_group(0, &finish_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    record_svg_queue_submission();
    last = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&last);
    output.wait_for_gpu_completion()?;
    #[cfg(test)]
    if color_matrix_trace_target.is_some() {
        let trace_buffer = color_matrix_trace_buffer
            .as_ref()
            .ok_or_else(|| fail_gpu("SVG color-matrix trace buffer is unavailable"))?;
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Outlined SVG color-matrix trace readback"),
            size: 64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Read outlined SVG color-matrix trace"),
            });
        encoder.copy_buffer_to_buffer(trace_buffer, 0, &readback, 0, 64);
        record_svg_queue_submission();
        let trace_submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&trace_submission);
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(trace_submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|problem| {
                fail_gpu(format!(
                    "outlined SVG color-matrix trace did not finish: {problem}"
                ))
            })?;
        receiver
            .recv()
            .map_err(|_| fail_gpu("outlined SVG color-matrix trace map channel closed"))?
            .map_err(fail_gpu)?;
        let mapped = slice.get_mapped_range().map_err(|problem| {
            fail_gpu(format!(
                "outlined SVG color-matrix trace map failed: {problem}"
            ))
        })?;
        let mut values = [0u32; 16];
        for (index, bytes) in mapped.chunks_exact(4).enumerate() {
            values[index] = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        drop(mapped);
        readback.unmap();
        SVG_COLOR_MATRIX_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(values));
    }
    #[cfg(test)]
    if convolve_trace_target.is_some() {
        let trace_buffer = convolve_trace_buffer
            .as_ref()
            .ok_or_else(|| fail_gpu("SVG convolution trace buffer is unavailable"))?;
        let byte_len = (4 + MAX_CONVOLVE_COEFFICIENTS * 6) as u64 * 4;
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Outlined SVG convolution trace readback"),
            size: byte_len,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Read outlined SVG convolution trace"),
            });
        encoder.copy_buffer_to_buffer(trace_buffer, 0, &readback, 0, byte_len);
        record_svg_queue_submission();
        let trace_submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&trace_submission);
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(trace_submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|problem| {
                fail_gpu(format!(
                    "outlined SVG convolution trace did not finish: {problem}"
                ))
            })?;
        receiver
            .recv()
            .map_err(|_| fail_gpu("outlined SVG convolution trace map channel closed"))?
            .map_err(fail_gpu)?;
        let mapped = slice.get_mapped_range().map_err(|problem| {
            fail_gpu(format!(
                "outlined SVG convolution trace map failed: {problem}"
            ))
        })?;
        let values = mapped
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        drop(mapped);
        readback.unmap();
        SVG_CONVOLVE_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(values));
    }
    #[cfg(test)]
    if displacement_trace_target.is_some() {
        let trace_buffer = displacement_trace_buffer
            .as_ref()
            .ok_or_else(|| fail_gpu("SVG displacement trace buffer is unavailable"))?;
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Outlined SVG displacement trace readback"),
            size: 32,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Read outlined SVG displacement trace"),
            });
        encoder.copy_buffer_to_buffer(trace_buffer, 0, &readback, 0, 32);
        record_svg_queue_submission();
        let trace_submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&trace_submission);
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(trace_submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|problem| {
                fail_gpu(format!(
                    "outlined SVG displacement trace did not finish: {problem}"
                ))
            })?;
        receiver
            .recv()
            .map_err(|_| fail_gpu("outlined SVG displacement trace map channel closed"))?
            .map_err(fail_gpu)?;
        let mapped = slice.get_mapped_range().map_err(|problem| {
            fail_gpu(format!(
                "outlined SVG displacement trace map failed: {problem}"
            ))
        })?;
        let values = std::array::from_fn(|index| {
            u32::from_le_bytes(mapped[index * 4..index * 4 + 4].try_into().unwrap())
        });
        drop(mapped);
        readback.unmap();
        SVG_DISPLACEMENT_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(values));
    }
    #[cfg(test)]
    if turbulence_trace_target.is_some() {
        let trace_buffer = turbulence_trace_buffer
            .as_ref()
            .ok_or_else(|| fail_gpu("SVG turbulence trace buffer is unavailable"))?;
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Outlined SVG turbulence trace readback"),
            size: 64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Read outlined SVG turbulence trace"),
            });
        encoder.copy_buffer_to_buffer(trace_buffer, 0, &readback, 0, 64);
        record_svg_queue_submission();
        let trace_submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&trace_submission);
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(trace_submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|problem| {
                fail_gpu(format!(
                    "outlined SVG turbulence trace did not finish: {problem}"
                ))
            })?;
        receiver
            .recv()
            .map_err(|_| fail_gpu("outlined SVG turbulence trace map channel closed"))?
            .map_err(fail_gpu)?;
        let mapped = slice.get_mapped_range().map_err(|problem| {
            fail_gpu(format!(
                "outlined SVG turbulence trace map failed: {problem}"
            ))
        })?;
        let values = std::array::from_fn(|index| {
            u32::from_le_bytes(mapped[index * 4..index * 4 + 4].try_into().unwrap())
        });
        drop(mapped);
        readback.unmap();
        SVG_TURBULENCE_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(values));
    }
    #[cfg(test)]
    if trace_target.is_some() {
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Outlined SVG gradient trace readback"),
            size: 128,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Read outlined SVG gradient trace"),
            });
        encoder.copy_buffer_to_buffer(&trace_buffer, 0, &readback, 0, 128);
        record_svg_queue_submission();
        let trace_submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&trace_submission);
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(trace_submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|problem| fail_gpu(format!("outlined SVG trace did not finish: {problem}")))?;
        receiver
            .recv()
            .map_err(|_| fail_gpu("outlined SVG trace map channel closed"))?
            .map_err(fail_gpu)?;
        let mapped = slice
            .get_mapped_range()
            .map_err(|problem| fail_gpu(format!("outlined SVG trace map failed: {problem}")))?;
        let mut values = [0u32; 32];
        for (index, bytes) in mapped.chunks_exact(4).enumerate() {
            values[index] = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        drop(mapped);
        readback.unmap();
        SVG_GRADIENT_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(values));
    }
    #[cfg(test)]
    if raster_trace_target.is_some() {
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Outlined SVG raster trace readback"),
            size: 544,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Read outlined SVG raster trace"),
            });
        encoder.copy_buffer_to_buffer(&raster_trace_buffer, 0, &readback, 0, 544);
        record_svg_queue_submission();
        let trace_submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&trace_submission);
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(trace_submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .map_err(|problem| {
                fail_gpu(format!(
                    "outlined SVG raster trace did not finish: {problem}"
                ))
            })?;
        receiver
            .recv()
            .map_err(|_| fail_gpu("outlined SVG raster trace map channel closed"))?
            .map_err(fail_gpu)?;
        let mapped = slice.get_mapped_range().map_err(|problem| {
            fail_gpu(format!("outlined SVG raster trace map failed: {problem}"))
        })?;
        let mut values = [0u32; 136];
        for (index, bytes) in mapped.chunks_exact(4).enumerate() {
            values[index] = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        drop(mapped);
        readback.unmap();
        SVG_RASTER_TRACE_RESULT.with(|result| *result.borrow_mut() = Some(values));
    }
    Ok(output)
}

/// Parse supported SVG content into ordered draw operations. External
/// resources are disabled by `from_data_nested`; isolated opacity groups are
/// represented explicitly so opacity, supported filters, and masks are
/// applied once to their combined offscreen result. Unsupported filter graphs
/// and non-normal blending are refused explicitly.
#[cfg(test)]
#[cfg(test)]
fn outlined_text_geometry(bytes: &[u8]) -> Result<OutlinedSvgGeometry> {
    outlined_text_geometry_cancelable(bytes, &|| false)
}

fn outlined_text_geometry_cancelable(
    bytes: &[u8],
    cancelled: &dyn Fn() -> bool,
) -> Result<OutlinedSvgGeometry> {
    svg_geometry_cancelable(bytes, cancelled, SvgRenderProfile::OutlinedText, None)
}

#[cfg(test)]
fn vector_svg_geometry_cancelable(
    bytes: &[u8],
    cancelled: &dyn Fn() -> bool,
) -> Result<OutlinedSvgGeometry> {
    svg_geometry_cancelable(bytes, cancelled, SvgRenderProfile::ImportedVector, None)
}

fn vector_svg_geometry_with_pdf_sidecar(
    bytes: &[u8],
    cancelled: &dyn Fn() -> bool,
    sidecar: Option<&PdfPaintSidecar>,
) -> Result<OutlinedSvgGeometry> {
    svg_geometry_cancelable(bytes, cancelled, SvgRenderProfile::ImportedVector, sidecar)
}

#[cfg(test)]
pub(crate) struct SvgRasterOperationDebug {
    /// Active canvas origin; pattern tiles reset this to their own local space.
    pub(crate) canvas_origin: [i32; 2],
    /// Active offscreen pattern and mask nesting at the raster operation.
    pub(crate) pattern_depth: usize,
    pub(crate) mask_depth: usize,
    pub(crate) source_dimensions: [u32; 2],
    pub(crate) source_channels: u32,
    pub(crate) source_bits_per_channel: u32,
    pub(crate) source_row_bytes: u32,
    pub(crate) sampling: u32,
    pub(crate) inverse: [f32; 6],
    pub(crate) path_bounds: Option<[f32; 4]>,
    pub(crate) samples: Vec<u8>,
}

/// Expose parsed image metadata to cross-module native fixtures without
/// changing the production rendering API. This is especially useful for
/// generated PDF SVG wrappers, where a wrong viewport transform can look
/// like a bad decoder or texture fetch.
#[cfg(test)]
pub(crate) fn inspect_svg_raster_operation(bytes: &[u8]) -> Result<SvgRasterOperationDebug> {
    let geometry = vector_svg_geometry_cancelable(bytes, &|| false)?;
    let mut origin = [0i32; 2];
    let mut origin_stack = Vec::new();
    let mut pattern_origin_stack = Vec::new();
    let mut mask_depth = 0usize;
    let mut inspected = None;
    for candidate in &geometry.operations {
        match candidate {
            SvgOperation::BeginPatternCanvas { .. } => {
                pattern_origin_stack.push((origin, origin_stack.len()));
                origin = [0, 0];
            }
            SvgOperation::EndPatternCanvas { .. } => {
                let (saved_origin, saved_depth) = pattern_origin_stack
                    .pop()
                    .ok_or_else(|| fail("SVG raster inspection pattern stack is unmatched"))?;
                if origin_stack.len() != saved_depth {
                    return Err(fail(
                        "SVG raster inspection pattern group stack is inconsistent",
                    ));
                }
                origin = saved_origin;
            }
            SvgOperation::BeginOpacityGroup {
                origin: local_origin,
                ..
            } => {
                origin_stack.push(origin);
                origin = [
                    origin[0]
                        .checked_add(local_origin[0])
                        .ok_or_else(|| fail("SVG raster inspection origin overflowed"))?,
                    origin[1]
                        .checked_add(local_origin[1])
                        .ok_or_else(|| fail("SVG raster inspection origin overflowed"))?,
                ];
            }
            SvgOperation::EndOpacityGroup => {
                origin = origin_stack
                    .pop()
                    .ok_or_else(|| fail("SVG raster inspection group stack is unmatched"))?;
            }
            SvgOperation::BeginMaskCanvas { .. } => {
                mask_depth = mask_depth
                    .checked_add(1)
                    .ok_or_else(|| fail("SVG raster inspection mask depth overflowed"))?;
            }
            SvgOperation::EndMaskCanvas => {
                mask_depth = mask_depth
                    .checked_sub(1)
                    .ok_or_else(|| fail("SVG raster inspection mask stack is unmatched"))?;
            }
            SvgOperation::Raster(operation) => {
                inspected = Some((operation, origin, pattern_origin_stack.len(), mask_depth));
                break;
            }
            _ => {}
        }
    }
    let (operation, canvas_origin, pattern_depth, mask_depth) =
        inspected.ok_or_else(|| fail("SVG raster inspection found no image operation"))?;
    let path_bounds = operation
        .path
        .compute_tight_bounds()
        .map(|bounds| [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]);
    Ok(SvgRasterOperationDebug {
        canvas_origin,
        pattern_depth,
        mask_depth,
        source_dimensions: [operation.source.width, operation.source.height],
        source_channels: operation.source.channels,
        source_bits_per_channel: operation.source.bits_per_channel,
        source_row_bytes: operation.source.row_bytes,
        sampling: operation.sampling,
        inverse: operation.inverse,
        path_bounds,
        samples: operation.source.samples.to_vec(),
    })
}

struct SvgGeometryWalkContext<'a> {
    operations: &'a mut Vec<SvgOperation>,
    total_segments: &'a mut usize,
    clip_shapes: &'a mut usize,
    decoded_image_bytes: &'a mut u64,
    cancelled: &'a dyn Fn() -> bool,
    max_isolation_depth: &'a mut usize,
    group_canvas_sizes: &'a mut Vec<[u32; 2]>,
    pattern_canvas_sizes: &'a mut Vec<[u32; 2]>,
    pattern_work: &'a mut u64,
    pattern_ancestors: Vec<usize>,
    max_bbox: [i64; 4],
    allow_nested_svg: bool,
    pdf_sidecar: Option<&'a PdfPaintSidecar>,
    consumed_pdf_paints: &'a mut HashSet<String>,
    consumed_pdf_images: &'a mut HashSet<String>,
    consumed_pdf_axial_shadings: &'a mut HashSet<String>,
}

fn validate_pdf_paint_sidecar(sidecar: &PdfPaintSidecar) -> Result<()> {
    if sidecar
        .paints
        .len()
        .saturating_add(sidecar.images.len())
        .saturating_add(sidecar.axial_shadings.len())
        > MAX_PATH_OPERATIONS
    {
        return Err(fail("PDF paint sidecar exceeds the operation limit"));
    }
    let mut ids = HashSet::new();
    let mut raw_image_bytes = 0u64;
    for paint in &sidecar.paints {
        if paint.id.is_empty()
            || paint.id.len() > 128
            || !paint
                .id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
            || !ids.insert(paint.id.as_str())
            || paint
                .rgba
                .iter()
                .any(|component| !component.is_finite() || !(0.0..=1.0).contains(component))
        {
            return Err(fail(
                "PDF paint sidecar contains an invalid or duplicate paint",
            ));
        }
    }
    for image in &sidecar.images {
        if image.id.is_empty()
            || image.id.len() > 128
            || !image
                .id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
            || !ids.insert(image.id.as_str())
            || !image.opacity.is_finite()
            || !(0.0..=1.0).contains(&image.opacity)
        {
            return Err(fail(
                "PDF paint sidecar contains an invalid or duplicate image",
            ));
        }
        if let Some(raw) = &image.raw_pixels {
            let channels = match raw.format {
                PdfImagePixelFormat::Rgb8 => 3u64,
                PdfImagePixelFormat::Rgbx8 | PdfImagePixelFormat::Rgba8 => 4,
                PdfImagePixelFormat::Gray8 => 1,
            };
            let required_row = u64::from(raw.width).checked_mul(channels);
            let declared_size = u64::from(raw.row_bytes).checked_mul(u64::from(raw.height));
            let valid_alpha = raw.format == PdfImagePixelFormat::Rgba8
                || raw.alpha_mode == PdfImageAlphaMode::Opaque;
            let valid_dimensions = raw.width > 0
                && raw.height > 0
                && raw.width <= MAX_EMBEDDED_DIMENSION
                && raw.height <= MAX_EMBEDDED_DIMENSION;
            if !valid_dimensions
                || !valid_alpha
                || required_row.is_none_or(|minimum| u64::from(raw.row_bytes) < minimum)
                || declared_size != Some(raw.bytes.len() as u64)
            {
                return Err(fail("PDF raw image sidecar layout is invalid"));
            }
            raw_image_bytes = raw_image_bytes
                .checked_add(raw.bytes.len() as u64)
                .filter(|size| *size <= MAX_DECODED_IMAGE_BYTES)
                .ok_or_else(|| fail("PDF raw image sidecar exceeds the byte limit"))?;
        }
    }
    for shading in &sidecar.axial_shadings {
        let valid_range = shading.function_range.is_none_or(|range| {
            range
                .iter()
                .all(|value| value.is_finite() && value.abs() <= 1.0e6)
                && range.chunks_exact(2).all(|pair| pair[0] <= pair[1])
        });
        let dx = shading.p1[0] - shading.p0[0];
        let dy = shading.p1[1] - shading.p0[1];
        let length_squared = f64::from(dx).powi(2) + f64::from(dy).powi(2);
        let max_function_input = shading
            .function_domain
            .iter()
            .map(|value| value.abs())
            .fold(0.0_f32, f32::max);
        let power_log_bound = if max_function_input <= 1.0 {
            0.0
        } else {
            f64::from(shading.exponent) * f64::from(max_function_input).ln()
        };
        // Keep pow and the following RGB interpolation/multiplication in the
        // finite f32 range used by WGSL, including the final byte scale.
        let max_color = shading
            .c0
            .iter()
            .chain(shading.c1.iter())
            .map(|value| f64::from(value.abs()))
            .fold(0.0_f64, f64::max);
        let color_envelope_is_bounded = power_log_bound.is_finite()
            && (power_log_bound <= 0.0
                || power_log_bound <= 60.0
                || (power_log_bound.exp() * max_color * 2.0 * 255.0) <= f64::from(f32::MAX) * 0.25);
        let inverse_maps_finite_canvas = [
            [0.0_f64, 0.0_f64],
            [f64::from(MAX_WIDTH), 0.0],
            [0.0, f64::from(MAX_HEIGHT)],
            [f64::from(MAX_WIDTH), f64::from(MAX_HEIGHT)],
        ]
        .into_iter()
        .all(|[x, y]| {
            let sx = f64::from(shading.inverse[0]) * x
                + f64::from(shading.inverse[1]) * y
                + f64::from(shading.inverse[2]);
            let sy = f64::from(shading.inverse[3]) * x
                + f64::from(shading.inverse[4]) * y
                + f64::from(shading.inverse[5]);
            sx.is_finite()
                && sy.is_finite()
                && sx.abs() <= f64::from(f32::MAX) * 0.25
                && sy.abs() <= f64::from(f32::MAX) * 0.25
        });
        // Affine layout is sx, kx, tx, ky, sy, ty, matching
        // SvgLinearGradient and the PDF sidecar contract.
        let determinant =
            shading.inverse[0] * shading.inverse[4] - shading.inverse[1] * shading.inverse[3];
        if shading.id.is_empty()
            || shading.id.len() > 128
            || !shading
                .id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
            || !ids.insert(shading.id.as_str())
            || shading
                .p0
                .iter()
                .chain(shading.p1.iter())
                .chain(shading.domain.iter())
                .chain(shading.function_domain.iter())
                .chain(shading.c0.iter())
                .chain(shading.c1.iter())
                .chain(shading.inverse.iter())
                .any(|value| !value.is_finite() || value.abs() > 1.0e6)
            || shading.domain[0] >= shading.domain[1]
            || shading.function_domain[0] >= shading.function_domain[1]
            || shading.function_domain[0] > shading.domain[0]
            || shading.function_domain[1] < shading.domain[1]
            || (shading.function_domain[0] < 0.0 && shading.exponent.fract() != 0.0)
            || !shading.exponent.is_finite()
            || shading.exponent <= 0.0
            || shading.exponent > 8_388_608.0
            || !color_envelope_is_bounded
            || !inverse_maps_finite_canvas
            || !shading.opacity.is_finite()
            || !(0.0..=1.0).contains(&shading.opacity)
            || determinant == 0.0
            || !determinant.is_finite()
            || !dx.is_finite()
            || !dy.is_finite()
            || (dx == 0.0 && dy == 0.0)
            || !length_squared.is_finite()
            || length_squared < 1.0e-12
            || !valid_range
        {
            return Err(fail(
                "PDF paint sidecar contains an invalid or duplicate axial shading",
            ));
        }
    }
    Ok(())
}

fn svg_source_mentions_id(bytes: &[u8], id: &str) -> bool {
    let Ok(source) = std::str::from_utf8(bytes) else {
        return false;
    };
    [format!("id=\"{id}\""), format!("id='{id}'")]
        .iter()
        .any(|needle| source.contains(needle))
}

fn attach_pdf_paint(
    path_id: &str,
    kind: SvgPaintKind,
    paint: &mut SvgSolidPaint,
    canvas_transform: resvg::tiny_skia::Transform,
    ctx: &mut SvgGeometryWalkContext<'_>,
) -> Result<()> {
    let Some(sidecar) = ctx.pdf_sidecar else {
        return Ok(());
    };
    let expected_kind = match kind {
        SvgPaintKind::Fill => PdfPaintKind::Fill,
        SvgPaintKind::Stroke => PdfPaintKind::Stroke,
    };
    if let Some(source) = sidecar.paints.iter().find(|source| source.id == path_id) {
        if source.kind != expected_kind || paint.gradient.is_some() || paint.pattern.is_some() {
            return Err(fail(
                "PDF paint sidecar does not match its SVG paint operation",
            ));
        }
        if !ctx.consumed_pdf_paints.insert(source.id.clone()) {
            return Err(fail(
                "PDF paint sidecar ID matched more than one paint operation",
            ));
        }
        paint.pdf_rgba = Some(source.rgba);
        paint.opacity = source.rgba[3];
        return Ok(());
    }
    if let Some(source) = sidecar
        .axial_shadings
        .iter()
        .find(|source| source.id == path_id)
    {
        if source.kind != expected_kind || paint.gradient.is_some() || paint.pattern.is_some() {
            return Err(fail(
                "PDF axial shading sidecar does not match its SVG paint operation",
            ));
        }
        if !ctx.consumed_pdf_axial_shadings.insert(source.id.clone()) {
            return Err(fail(
                "PDF axial shading ID matched more than one paint operation",
            ));
        }
        let mut source = source.clone();
        source.inverse = compose_pdf_canvas_inverse(source.inverse, canvas_transform)?;
        paint.opacity = source.opacity;
        paint.pdf_axial = Some(source);
    }
    Ok(())
}

fn compose_pdf_canvas_inverse(
    shading_inverse: [f32; 6],
    canvas_transform: resvg::tiny_skia::Transform,
) -> Result<[f32; 6]> {
    // Path geometry is transformed into the current canvas before coverage is
    // rasterized. Map those local sample coordinates back to SVG/page space,
    // then through the sidecar's page-to-shading inverse.
    let canvas_to_page = canvas_transform
        .invert()
        .ok_or_else(|| fail("PDF axial shading canvas transform is singular"))?;
    let [a, b, tx, c, d, ty] = shading_inverse;
    let [e, f, g, h, i, j] = [
        canvas_to_page.sx,
        canvas_to_page.kx,
        canvas_to_page.tx,
        canvas_to_page.ky,
        canvas_to_page.sy,
        canvas_to_page.ty,
    ];
    let composed = [
        a * e + b * h,
        a * f + b * i,
        a * g + b * j + tx,
        c * e + d * h,
        c * f + d * i,
        c * g + d * j + ty,
    ];
    if composed.iter().any(|value| !value.is_finite()) {
        return Err(fail("PDF axial shading canvas transform overflowed"));
    }
    Ok(composed)
}

fn pdf_image_profile(
    image_id: &str,
    ctx: &mut SvgGeometryWalkContext<'_>,
) -> Result<(Option<PdfImageColorSpace>, f32)> {
    let Some(sidecar) = ctx.pdf_sidecar else {
        return Ok((None, 1.0));
    };
    let Some(source) = sidecar.images.iter().find(|source| source.id == image_id) else {
        return Ok((None, 1.0));
    };
    if source.opacity == 0.0 {
        return Ok((Some(source.color_space), 0.0));
    }
    if !ctx.consumed_pdf_images.insert(source.id.clone()) {
        return Err(fail(
            "PDF image sidecar ID matched more than one raster operation",
        ));
    }
    Ok((Some(source.color_space), source.opacity))
}

fn pdf_image_raw_pixels<'a>(
    image_id: &str,
    ctx: &SvgGeometryWalkContext<'a>,
) -> Result<Option<&'a PdfImageRawPixels>> {
    let Some(sidecar) = ctx.pdf_sidecar else {
        return Ok(None);
    };
    let Some(image) = sidecar.images.iter().find(|image| image.id == image_id) else {
        return Ok(None);
    };
    if image.opacity == 0.0 {
        return Ok(None);
    }
    Ok(image.raw_pixels.as_ref())
}

fn pdf_image_source_id<'a>(
    image_id: &'a str,
    parent_group_id: &'a str,
    ctx: &SvgGeometryWalkContext<'_>,
) -> &'a str {
    // usvg stores an SVG <image id="…"> ID on a wrapper Group and clears the
    // child Image ID. Match only a known sidecar ID on the immediate parent;
    // this preserves strict unknown/unconsumed-ID validation.
    if ctx.pdf_sidecar.is_some_and(|sidecar| {
        sidecar
            .images
            .iter()
            .any(|source| source.id == parent_group_id)
    }) {
        parent_group_id
    } else {
        image_id
    }
}

/// Conservative per-pixel work multiplier for bounded pattern tiles. Path
/// and raster operations are charged only for their clipped output bounds;
/// filters also account for their kernel taps.
fn svg_pattern_operation_weight(operation: &SvgOperation) -> Option<u64> {
    let weight = match operation {
        SvgOperation::Paint(paint) | SvgOperation::Hairline(paint) => {
            if paint.paint.pattern.is_some() {
                16
            } else {
                1
            }
        }
        SvgOperation::Raster(raster) => match raster.sampling {
            0 => 1,
            1 => 4,
            _ => 16,
        },
        SvgOperation::ApplyMorphology { window, .. } => {
            u64::from(window[0].max(1)).checked_mul(u64::from(window[1].max(1)))?
        }
        SvgOperation::ApplyConvolveMatrix { kernel, .. } => {
            u64::try_from(kernel.len()).ok()?.max(1)
        }
        SvgOperation::ApplyGaussianBoxBlur { radii, iir, .. } => {
            if iir.is_some() {
                32
            } else {
                radii.iter().try_fold(0u64, |sum, radius| {
                    sum.checked_add(4 * (2 * (u64::from(radius[0]) + u64::from(radius[1])) + 2))
                })?
            }
        }
        SvgOperation::ApplyByteMerge { inputs, .. } => 4 * u64::try_from(inputs.len()).ok()?.max(1),
        SvgOperation::ApplyDisplacementMap { .. } => 4,
        SvgOperation::ApplyTurbulence { config, .. } => 8 * u64::from(config[0].max(1)),
        SvgOperation::ApplyDistantLighting { .. } => 9,
        SvgOperation::ApplyClipMask { masks } => {
            u64::try_from(masks.iter().map(Vec::len).sum::<usize>())
                .ok()?
                .max(1)
        }
        SvgOperation::ApplyColorMatrix { .. }
        | SvgOperation::ApplyComponentTransfer { .. }
        | SvgOperation::ApplyByteComposite { .. }
        | SvgOperation::ApplyByteOffset { .. }
        | SvgOperation::ApplyDropShadowComposite { .. }
        | SvgOperation::BeginPatternCanvas { .. }
        | SvgOperation::EndPatternCanvas { .. }
        | SvgOperation::BeginMaskCanvas { .. }
        | SvgOperation::EndMaskCanvas
        | SvgOperation::BeginOpacityGroup { .. }
        | SvgOperation::EndOpacityGroup
        | SvgOperation::BeginFilterGraph { .. }
        | SvgOperation::EndFilterGraph { .. } => 1,
    };
    Some(weight)
}

fn svg_pattern_region_pixels(region: [u32; 4], extent: [u32; 2]) -> Option<u64> {
    let x0 = region[0].min(extent[0]);
    let y0 = region[1].min(extent[1]);
    let x1 = region[0].checked_add(region[2])?.min(extent[0]);
    let y1 = region[1].checked_add(region[3])?.min(extent[1]);
    u64::from(x1.saturating_sub(x0)).checked_mul(u64::from(y1.saturating_sub(y0)))
}

fn svg_pattern_path_pixels(path: &resvg::tiny_skia::Path, extent: [u32; 2]) -> Option<u64> {
    let Some(bounds) = path.compute_tight_bounds() else {
        return Some(0);
    };
    let values = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()];
    if values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    // Include two pixels around each geometric edge for antialiasing and
    // stroke expansion before clipping to the finite tile canvas.
    let left = (bounds.left().floor() as i64)
        .saturating_sub(2)
        .clamp(0, i64::from(extent[0]));
    let top = (bounds.top().floor() as i64)
        .saturating_sub(2)
        .clamp(0, i64::from(extent[1]));
    let right = (bounds.right().ceil() as i64)
        .saturating_add(2)
        .clamp(0, i64::from(extent[0]));
    let bottom = (bounds.bottom().ceil() as i64)
        .saturating_add(2)
        .clamp(0, i64::from(extent[1]));
    u64::try_from(right.saturating_sub(left))
        .ok()?
        .checked_mul(u64::try_from(bottom.saturating_sub(top)).ok()?)
}

fn svg_pattern_operation_work(
    operation: &SvgOperation,
    tile_extent: [u32; 2],
    pattern_extents: &[[u32; 2]],
) -> Option<u64> {
    let default_pixels = u64::from(tile_extent[0]).checked_mul(u64::from(tile_extent[1]))?;
    let pixels = match operation {
        SvgOperation::Paint(paint) | SvgOperation::Hairline(paint) => {
            svg_pattern_path_pixels(&paint.path, tile_extent)?
        }
        SvgOperation::Raster(raster) => svg_pattern_path_pixels(&raster.path, tile_extent)?,
        SvgOperation::ApplyColorMatrix { subregion, .. }
        | SvgOperation::ApplyComponentTransfer { subregion, .. }
        | SvgOperation::ApplyByteComposite { subregion, .. }
        | SvgOperation::ApplyByteMerge { subregion, .. }
        | SvgOperation::ApplyGaussianBoxBlur { subregion, .. }
        | SvgOperation::ApplyDropShadowComposite { subregion, .. }
        | SvgOperation::ApplyMorphology { subregion, .. }
        | SvgOperation::ApplyConvolveMatrix { subregion, .. }
        | SvgOperation::ApplyDisplacementMap { subregion, .. }
        | SvgOperation::ApplyTurbulence { subregion, .. }
        | SvgOperation::ApplyDistantLighting { subregion, .. } => {
            svg_pattern_region_pixels(*subregion, tile_extent)?
        }
        SvgOperation::ApplyByteOffset { input_region, .. } => {
            svg_pattern_region_pixels(*input_region, tile_extent)?
        }
        SvgOperation::ApplyClipMask { masks } => masks
            .iter()
            .flat_map(|layer| layer.iter())
            .try_fold(0u64, |total, shape| {
                total.checked_add(svg_pattern_path_pixels(&shape.path, tile_extent)?)
            })?,
        SvgOperation::BeginOpacityGroup { size, .. } => {
            u64::from(size[0]).checked_mul(u64::from(size[1]))?
        }
        SvgOperation::BeginPatternCanvas { slot } => {
            let size = pattern_extents.get(*slot)?;
            u64::from(size[0]).checked_mul(u64::from(size[1]))?
        }
        SvgOperation::EndPatternCanvas { .. } => 0,
        _ => default_pixels,
    };
    pixels.checked_mul(svg_pattern_operation_weight(operation)?)
}

fn svg_pattern_operations_work(
    operations: &[SvgOperation],
    tile_extent: [u32; 2],
    pattern_extents: &[[u32; 2]],
) -> Option<u64> {
    let mut current_extent = tile_extent;
    let mut extent_stack = Vec::new();
    let mut total = 0u64;
    for operation in operations {
        total = total.checked_add(svg_pattern_operation_work(
            operation,
            current_extent,
            pattern_extents,
        )?)?;
        match operation {
            SvgOperation::BeginOpacityGroup { size, .. } => {
                extent_stack.push(current_extent);
                current_extent = *size;
            }
            SvgOperation::EndOpacityGroup => current_extent = extent_stack.pop()?,
            SvgOperation::BeginPatternCanvas { slot } => {
                extent_stack.push(current_extent);
                current_extent = *pattern_extents.get(*slot)?;
            }
            SvgOperation::EndPatternCanvas { .. } => current_extent = extent_stack.pop()?,
            _ => {}
        }
    }
    if extent_stack.is_empty() {
        Some(total)
    } else {
        None
    }
}

fn svg_pattern_accumulate_work(current: u64, added: u64) -> Option<u64> {
    current
        .checked_add(added)
        .filter(|total| *total <= MAX_SVG_PATTERN_WORK)
}

fn svg_pattern_paint(
    paint: &resvg::usvg::Paint,
    opacity: f32,
    transform: resvg::tiny_skia::Transform,
    ctx: &mut SvgGeometryWalkContext<'_>,
    isolated_depth: usize,
    tree_depth: usize,
    walk_svg: SvgTreeWalk,
) -> Result<SvgSolidPaint> {
    let resvg::usvg::Paint::Pattern(pattern) = paint else {
        return solid_paint(paint, opacity, transform);
    };
    if ctx.pattern_ancestors.len() >= 8 {
        return Err(fail("SVG pattern nesting exceeds depth 8"));
    }
    let pattern_identity = std::sync::Arc::as_ptr(pattern) as usize;
    if ctx.pattern_ancestors.contains(&pattern_identity) {
        return Err(fail("SVG pattern reference cycle is unsupported"));
    }
    if ctx.pattern_canvas_sizes.len() >= MAX_SVG_PATTERN_TILES {
        return Err(fail("SVG pattern tile count exceeds its bound"));
    }
    let pattern_transform = transform.pre_concat(pattern.transform());
    let transform_values = [
        pattern_transform.sx,
        pattern_transform.kx,
        pattern_transform.tx,
        pattern_transform.ky,
        pattern_transform.sy,
        pattern_transform.ty,
    ];
    let (scale_x, scale_y) = pattern_transform.get_scale();
    if transform_values.iter().any(|value| !value.is_finite())
        || !scale_x.is_finite()
        || !scale_y.is_finite()
        || scale_x <= 0.0
        || scale_y <= 0.0
    {
        return Err(fail("SVG pattern transform is not finite and invertible"));
    }
    let rect = pattern.rect();
    let tile_width = (rect.width() * scale_x).round();
    let tile_height = (rect.height() * scale_y).round();
    if !tile_width.is_finite()
        || !tile_height.is_finite()
        || tile_width < 1.0
        || tile_height < 1.0
        || tile_width > MAX_WIDTH
        || tile_height > MAX_HEIGHT
    {
        return Err(fail("SVG pattern tile extent is outside GPU bounds"));
    }
    let size = [tile_width as u32, tile_height as u32];
    let tile_pixels = u64::from(size[0])
        .checked_mul(u64::from(size[1]))
        .ok_or_else(|| fail("SVG pattern tile pixel count overflow"))?;
    if tile_pixels == 0 || tile_pixels > MAX_SVG_PIXELS {
        return Err(fail("SVG pattern tile pixel count exceeds its bound"));
    }
    let mut tile_to_canvas = resvg::tiny_skia::Transform::default();
    tile_to_canvas = tile_to_canvas.pre_concat(pattern.transform());
    tile_to_canvas = tile_to_canvas.pre_translate(rect.x(), rect.y());
    tile_to_canvas = tile_to_canvas.pre_scale(1.0 / scale_x, 1.0 / scale_y);
    // TinySkia post-concatenates the consuming path transform onto the
    // pattern shader before inverting it for sampling.
    let inverse = tile_to_canvas
        .post_concat(transform)
        .invert()
        .filter(|value| {
            [value.sx, value.kx, value.tx, value.ky, value.sy, value.ty]
                .iter()
                .all(|component| component.is_finite())
        })
        .ok_or_else(|| fail("SVG pattern sampling transform is not invertible"))?;
    let slot = ctx.pattern_canvas_sizes.len();
    ctx.pattern_canvas_sizes.push(size);
    let operation_start = ctx.operations.len();
    ctx.operations
        .push(SvgOperation::BeginPatternCanvas { slot });
    // Give the tile a real isolated target while its tree is rendered.
    // Besides preserving the tile as one paint result, this lets child
    // masks and filters use the same group-relative GPU canvases as the
    // main document walker.
    if ctx.group_canvas_sizes.len() <= isolated_depth {
        ctx.group_canvas_sizes.resize(isolated_depth + 1, [0, 0]);
    }
    ctx.group_canvas_sizes[isolated_depth][0] =
        ctx.group_canvas_sizes[isolated_depth][0].max(size[0]);
    ctx.group_canvas_sizes[isolated_depth][1] =
        ctx.group_canvas_sizes[isolated_depth][1].max(size[1]);
    *ctx.max_isolation_depth = (*ctx.max_isolation_depth).max(isolated_depth + 1);
    ctx.operations.push(SvgOperation::BeginOpacityGroup {
        opacity: 1.0,
        blend_mode: 0,
        origin: [0, 0],
        size,
    });
    // Resvg renders pattern.root with the caller's geometry context. In
    // particular, nested filter groups use the inherited max_bbox so their
    // expanded transparent border survives until the pattern is sampled.
    // The tile allocation remains bounded independently by `size` above.
    ctx.pattern_ancestors.push(pattern_identity);
    let content_result = walk_svg(
        pattern.root(),
        ctx,
        isolated_depth + 1,
        tree_depth + 1,
        true,
        size,
        resvg::tiny_skia::Transform::from_scale(scale_x, scale_y),
    );
    ctx.pattern_ancestors.pop();
    content_result?;
    ctx.operations.push(SvgOperation::EndOpacityGroup);
    ctx.operations.push(SvgOperation::EndPatternCanvas { slot });
    if ctx.operations.len() > MAX_PATH_OPERATIONS {
        return Err(fail("SVG pattern operations exceed the document limit"));
    }
    let operation_work = svg_pattern_operations_work(
        &ctx.operations[operation_start..],
        size,
        ctx.pattern_canvas_sizes,
    )
    .ok_or_else(|| fail("SVG pattern operation-work estimate overflow"))?;
    let work = svg_pattern_accumulate_work(*ctx.pattern_work, operation_work)
        .ok_or_else(|| fail("SVG pattern GPU work exceeds its bound"))?;
    *ctx.pattern_work = work;
    Ok(SvgSolidPaint {
        srgb: [0, 0, 0],
        opacity,
        pdf_rgba: None,
        pdf_axial: None,
        gradient: None,
        pattern: Some(SvgPatternPaint {
            slot,
            size,
            inverse: affine_values(inverse),
        }),
    })
}
fn svg_geometry_cancelable(
    bytes: &[u8],
    cancelled: &dyn Fn() -> bool,
    profile: SvgRenderProfile,
    pdf_sidecar: Option<&PdfPaintSidecar>,
) -> Result<OutlinedSvgGeometry> {
    if let Some(sidecar) = pdf_sidecar {
        if !matches!(profile, SvgRenderProfile::ImportedVector) {
            return Err(fail("PDF paint sidecars require imported-vector rendering"));
        }
        validate_pdf_paint_sidecar(sidecar)?;
    }
    let max_input = match profile {
        SvgRenderProfile::OutlinedText => MAX_SVG_BYTES,
        SvgRenderProfile::ImportedVector => 16 * 1024 * 1024,
    };
    if bytes.is_empty() || bytes.len() > max_input {
        return Err(fail(format!(
            "SVG input exceeds its {} MiB limit",
            max_input / (1024 * 1024)
        )));
    }
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data_nested(bytes, &options)
        .map_err(|_| fail("outlined text SVG is invalid"))?;
    let size = tree.size();
    if !size.width().is_finite()
        || !size.height().is_finite()
        || size.width() <= 0.0
        || size.height() <= 0.0
    {
        return Err(fail("SVG dimensions are invalid"));
    }
    let (scale, output_width, output_height) = match profile {
        SvgRenderProfile::OutlinedText => {
            if size.width() > MAX_WIDTH || size.height() > MAX_HEIGHT {
                return Err(fail("outlined text dimensions exceed 1920 × 1080"));
            }
            (
                1.0,
                size.width().ceil().max(1.0) as u32,
                size.height().ceil().max(1.0) as u32,
            )
        }
        SvgRenderProfile::ImportedVector => {
            let scale = (MAX_IMPORTED_VECTOR_WIDTH / size.width())
                .min(MAX_IMPORTED_VECTOR_HEIGHT / size.height())
                .min(1.0);
            let width = (size.width() * scale).ceil().max(1.0) as u32;
            let height = (size.height() * scale).ceil().max(1.0) as u32;
            if u64::from(width) * u64::from(height) > MAX_IMPORTED_VECTOR_PIXELS {
                return Err(fail("scaled imported SVG pixel count exceeds 3840 × 2160"));
            }
            (scale, width, height)
        }
    };
    let root_transform = resvg::tiny_skia::Transform::from_scale(scale, scale);

    fn walk(
        group: &resvg::usvg::Group,
        ctx: &mut SvgGeometryWalkContext<'_>,
        isolated_depth: usize,
        tree_depth: usize,
        render_enabled: bool,
        canvas_size: [u32; 2],
        root_transform: resvg::tiny_skia::Transform,
    ) -> Result<()> {
        if tree_depth > 64 {
            return Err(fail("SVG group tree depth exceeds 64"));
        }
        // Match resvg's recursive transform composition order instead of
        // relying on usvg's precomputed absolute matrices. Group crops add
        // another translation at each isolation boundary.
        let current_transform = root_transform.pre_concat(group.transform());
        let isolated = group.should_isolate();
        if group.filters().len() > MAX_GROUP_FILTERS
            || group
                .filters()
                .iter()
                .any(|filter| !is_supported_filter_graph(filter))
        {
            return Err(fail(
                "GPU SVG filter chain contains an unsupported graph or exceeds its bounded filter-count limit",
            ));
        }
        let mut child_transform = current_transform;
        let mut child_canvas_size = canvas_size;
        let mut child_render_enabled = render_enabled;
        let mut opened_isolation = false;
        if isolated && render_enabled {
            if isolated_depth >= 8 {
                return Err(fail("SVG opacity-group nesting exceeds depth 8"));
            }
            let bbox = group
                .layer_bounding_box()
                .transform(current_transform)
                .ok_or_else(|| fail("SVG opacity group bounds cannot be transformed"))?;
            // Filter group bounds are already the filter's clipping region;
            // resvg does not add the two-pixel anti-alias padding used by a
            // plain isolated opacity group.
            let has_filter = !group.filters().is_empty();
            let pad = if has_filter { 0 } else { 2 };
            let left = (bbox.x().floor() as i64).checked_sub(pad);
            let top = (bbox.y().floor() as i64).checked_sub(pad);
            let rect_width =
                (bbox.width().ceil().max(1.0) as i64).checked_add(if has_filter { 0 } else { 4 });
            let rect_height =
                (bbox.height().ceil().max(1.0) as i64).checked_add(if has_filter { 0 } else { 4 });
            let (Some(left), Some(top), Some(rect_width), Some(rect_height)) =
                (left, top, rect_width, rect_height)
            else {
                return Err(fail("SVG opacity group bounds overflow"));
            };
            let right = left
                .checked_add(rect_width)
                .ok_or_else(|| fail("SVG opacity group bounds overflow"))?;
            let bottom = top
                .checked_add(rect_height)
                .ok_or_else(|| fail("SVG opacity group bounds overflow"))?;
            // resvg computes ctx.max_bbox once from the root pixmap and reuses it
            // at every nesting depth, even after a parent has made a crop.
            let crop_left = left.max(ctx.max_bbox[0]);
            let crop_top = top.max(ctx.max_bbox[1]);
            let crop_right = right.min(ctx.max_bbox[2]);
            let crop_bottom = bottom.min(ctx.max_bbox[3]);
            if crop_right <= crop_left || crop_bottom <= crop_top {
                // resvg emits no pixels for an empty crop. Keep walking the
                // tree for the independent nesting/cancellation bounds.
                child_render_enabled = false;
            } else {
                let crop_width = u32::try_from(crop_right - crop_left)
                    .map_err(|_| fail("SVG opacity group width is invalid"))?;
                let crop_height = u32::try_from(crop_bottom - crop_top)
                    .map_err(|_| fail("SVG opacity group height is invalid"))?;
                let depth = isolated_depth;
                if ctx.group_canvas_sizes.len() <= depth {
                    ctx.group_canvas_sizes.resize(depth + 1, [0, 0]);
                }
                ctx.group_canvas_sizes[depth][0] = ctx.group_canvas_sizes[depth][0].max(crop_width);
                ctx.group_canvas_sizes[depth][1] =
                    ctx.group_canvas_sizes[depth][1].max(crop_height);
                child_canvas_size = [crop_width, crop_height];
                ctx.operations.push(SvgOperation::BeginOpacityGroup {
                    opacity: group.opacity().get(),
                    blend_mode: svg_group_blend_mode(group.blend_mode()),
                    origin: [
                        i32::try_from(crop_left)
                            .map_err(|_| fail("SVG opacity group x origin is invalid"))?,
                        i32::try_from(crop_top)
                            .map_err(|_| fail("SVG opacity group y origin is invalid"))?,
                    ],
                    size: [crop_width, crop_height],
                });
                if ctx.operations.len() > MAX_PATH_OPERATIONS {
                    return Err(fail("SVG operation stack exceeds its bound"));
                }
                *ctx.max_isolation_depth = (*ctx.max_isolation_depth).max(isolated_depth + 1);
                // Match resvg's two-step subpixel-origin adjustment exactly;
                // simplifying this to `-crop_left` can change f32 rounding.
                let mut dx = bbox.x();
                let mut dy = bbox.y();
                dx -= bbox.x() - crop_left as f32;
                dy -= bbox.y() - crop_top as f32;
                let shift = resvg::tiny_skia::Transform::from_translate(-dx, -dy);
                child_transform = shift.pre_concat(current_transform);
                opened_isolation = true;
            }
        }
        for node in group.children() {
            if (ctx.cancelled)() {
                return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
            }
            match node {
                resvg::usvg::Node::Group(child) => walk(
                    child,
                    ctx,
                    isolated_depth + usize::from(opened_isolation),
                    tree_depth + 1,
                    child_render_enabled,
                    child_canvas_size,
                    child_transform,
                )?,
                resvg::usvg::Node::Path(path) => {
                    if !child_render_enabled || !path.is_visible() {
                        continue;
                    }
                    // Direct contents render into this group's cropped
                    // pixmap, so they must include the crop shift. The
                    // group's own bbox above remains in parent coordinates.
                    let transform = child_transform;
                    let transformed = path
                        .data()
                        .clone()
                        .transform(transform)
                        .ok_or_else(|| fail("outlined text path transform is invalid"))?;
                    let fill_rule =
                        match path.fill().map(resvg::usvg::Fill::rule).unwrap_or_default() {
                            resvg::usvg::FillRule::NonZero => SvgFillRule::Winding,
                            resvg::usvg::FillRule::EvenOdd => SvgFillRule::EvenOdd,
                        };
                    let mut fill = path
                        .fill()
                        .map(|fill| {
                            let opacity = fill.opacity().get();
                            paint_for_walk(
                                fill.paint(),
                                opacity,
                                child_transform,
                                ctx,
                                isolated_depth,
                                tree_depth,
                            )
                        })
                        .transpose()?;
                    if let Some(paint) = fill.as_mut() {
                        attach_pdf_paint(path.id(), SvgPaintKind::Fill, paint, transform, ctx)?;
                    }
                    let stroke = path
                        .stroke()
                        .map(|stroke| {
                            let mut paint = paint_for_walk(
                                stroke.paint(),
                                stroke.opacity().get(),
                                child_transform,
                                ctx,
                                isolated_depth,
                                tree_depth,
                            )?;
                            attach_pdf_paint(
                                path.id(),
                                SvgPaintKind::Stroke,
                                &mut paint,
                                transform,
                                ctx,
                            )?;
                            // Dash in local coordinates before selecting a
                            // bounded axis-aligned hairline or expanded path.
                            if let Some((lines, opacity_scale)) = prepare_hairline_segments(
                                path.data(),
                                stroke,
                                transform,
                                child_canvas_size,
                            ) {
                                apply_hairline_opacity_scale(&mut paint, opacity_scale);
                                Ok::<_, crate::Error>((
                                    lines
                                        .into_iter()
                                        .map(|(path, fixed)| (path, Some(fixed)))
                                        .collect(),
                                    paint,
                                ))
                            } else {
                                let outline = outlined_stroke_path(path.data(), stroke, transform)?;
                                Ok::<_, crate::Error>((vec![(outline, None)], paint))
                            }
                        })
                        .transpose()?;
                    let fill_op = || {
                        fill.map(|paint| {
                            SvgOperation::Paint(SvgPaintOperation {
                                path: transformed.clone(),
                                rule: fill_rule,
                                paint,
                                kind: SvgPaintKind::Fill,
                                hairline_fixed: None,
                            })
                        })
                    };
                    let stroke_ops = || {
                        stroke
                            .as_ref()
                            .map(|(segments, paint)| {
                                segments
                                    .iter()
                                    .map(|(path, fixed)| {
                                        let operation = SvgPaintOperation {
                                            path: path.clone(),
                                            rule: SvgFillRule::Winding,
                                            paint: paint.clone(),
                                            kind: SvgPaintKind::Stroke,
                                            hairline_fixed: *fixed,
                                        };
                                        if fixed.is_some() {
                                            SvgOperation::Hairline(operation)
                                        } else {
                                            SvgOperation::Paint(operation)
                                        }
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    };
                    let mut ordered = Vec::new();
                    match path.paint_order() {
                        resvg::usvg::PaintOrder::FillAndStroke => {
                            ordered.extend(fill_op());
                            ordered.extend(stroke_ops());
                        }
                        resvg::usvg::PaintOrder::StrokeAndFill => {
                            ordered.extend(stroke_ops());
                            ordered.extend(fill_op());
                        }
                    }
                    for operation in ordered {
                        let paint = match &operation {
                            SvgOperation::Paint(paint) | SvgOperation::Hairline(paint) => paint,
                            _ => unreachable!("path walker emits only paint operations"),
                        };
                        let count = paint.path.segments().count();
                        *ctx.total_segments = ctx
                            .total_segments
                            .checked_add(count)
                            .filter(|count| *count <= MAX_PATH_SEGMENTS)
                            .ok_or_else(|| fail("outlined text exceeds the segment limit"))?;
                        ctx.operations.push(operation);
                        if ctx.operations.len() > MAX_PATH_OPERATIONS {
                            return Err(fail("outlined text exceeds the path-operation limit"));
                        }
                    }
                }
                resvg::usvg::Node::Image(image) => {
                    if !child_render_enabled || !image.is_visible() {
                        continue;
                    }
                    if (ctx.cancelled)() {
                        return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
                    }
                    if let resvg::usvg::ImageKind::SVG(nested) = image.kind() {
                        if !ctx.allow_nested_svg {
                            return Err(fail("outlined text nested SVG images are unsupported"));
                        }
                        let nested_depth = isolated_depth + usize::from(opened_isolation);
                        if nested_depth >= 8 {
                            return Err(fail("nested SVG image isolation exceeds depth 8"));
                        }
                        if ctx.group_canvas_sizes.len() <= nested_depth {
                            ctx.group_canvas_sizes.resize(nested_depth + 1, [0, 0]);
                        }
                        ctx.group_canvas_sizes[nested_depth][0] =
                            ctx.group_canvas_sizes[nested_depth][0].max(child_canvas_size[0]);
                        ctx.group_canvas_sizes[nested_depth][1] =
                            ctx.group_canvas_sizes[nested_depth][1].max(child_canvas_size[1]);
                        ctx.operations.push(SvgOperation::BeginOpacityGroup {
                            opacity: 1.0,
                            blend_mode: 0,
                            origin: [0, 0],
                            size: child_canvas_size,
                        });
                        if ctx.operations.len() > MAX_PATH_OPERATIONS {
                            return Err(fail("outlined SVG operation stack exceeds its bound"));
                        }
                        *ctx.max_isolation_depth = (*ctx.max_isolation_depth).max(nested_depth + 1);
                        walk(
                            nested.root(),
                            ctx,
                            nested_depth + 1,
                            tree_depth + 1,
                            child_render_enabled,
                            child_canvas_size,
                            child_transform,
                        )?;
                        ctx.operations.push(SvgOperation::EndOpacityGroup);
                        if ctx.operations.len() > MAX_PATH_OPERATIONS {
                            return Err(fail("outlined SVG operation stack exceeds its bound"));
                        }
                        continue;
                    }
                    let remaining =
                        MAX_DECODED_IMAGE_BYTES.saturating_sub(*ctx.decoded_image_bytes);
                    let source_id = pdf_image_source_id(image.id(), group.id(), ctx);
                    let (pdf_color_space, pdf_opacity) = pdf_image_profile(source_id, ctx)?;
                    let source = match pdf_image_raw_pixels(source_id, ctx)? {
                        Some(raw) => decode_pdf_raw_pixels(image, raw)?,
                        None => decode_embedded_raster(image, remaining)?,
                    };
                    if (ctx.cancelled)() {
                        return Err(error("RENDER_SUPERSEDED", "gpu-svg", "render canceled"));
                    }
                    let source_bytes = source.samples.len() as u64
                        + source.palette_rgb.len() as u64
                        + source.palette_alpha.len() as u64;
                    *ctx.decoded_image_bytes = ctx
                        .decoded_image_bytes
                        .checked_add(source_bytes)
                        .filter(|bytes| *bytes <= MAX_DECODED_IMAGE_BYTES)
                        .ok_or_else(|| {
                            fail("combined embedded SVG raster bytes exceed the limit")
                        })?;
                    let transform = child_transform;
                    let inverse = transform
                        .invert()
                        .ok_or_else(|| fail("embedded SVG image transform is not invertible"))?;
                    let sampling = svg_effective_raster_sampling(image.rendering_mode(), inverse);
                    let image_rect = resvg::tiny_skia::Rect::from_xywh(
                        0.0,
                        0.0,
                        source.width as f32,
                        source.height as f32,
                    )
                    .ok_or_else(|| fail("embedded SVG image bounds are invalid"))?;
                    let path = resvg::tiny_skia::PathBuilder::from_rect(image_rect)
                        .transform(transform)
                        .ok_or_else(|| fail("embedded SVG image bounds cannot be transformed"))?;
                    ctx.operations
                        .push(SvgOperation::Raster(SvgRasterOperation {
                            source,
                            path,
                            inverse: [
                                inverse.sx, inverse.kx, inverse.tx, inverse.ky, inverse.sy,
                                inverse.ty,
                            ],
                            sampling,
                            pdf_color_space,
                            pdf_opacity,
                        }));
                    if ctx.operations.len() > MAX_PATH_OPERATIONS {
                        return Err(fail("outlined SVG operation stack exceeds its bound"));
                    }
                }
                resvg::usvg::Node::Text(_) => {
                    return Err(fail("outlined SVG text has not been flattened to paths"));
                }
            }
        }
        if opened_isolation && child_render_enabled {
            for filter in group.filters() {
                append_filter_graph_operations(
                    filter,
                    child_transform,
                    child_canvas_size[0],
                    child_canvas_size[1],
                    ctx.operations,
                )?;
            }
            // Match resvg::render_group: filter the isolated pixels first,
            // then apply its clip path, and apply the rendered mask last.
            let mut masks = Vec::new();
            if let Some(clip) = group.clip_path() {
                masks.extend(collect_clip_masks(
                    clip,
                    child_transform,
                    ctx.total_segments,
                    ctx.clip_shapes,
                    ctx.cancelled,
                )?);
            }
            if !masks.is_empty() {
                ctx.operations.push(SvgOperation::ApplyClipMask { masks });
                if ctx.operations.len() > MAX_PATH_OPERATIONS {
                    return Err(fail("SVG operation stack exceeds its bound"));
                }
            }
            if let Some(mask) = group.mask() {
                let mask_canvas_size = *ctx
                    .group_canvas_sizes
                    .get(isolated_depth)
                    .ok_or_else(|| fail("SVG mask canvas plan is inconsistent"))?;
                append_mask_operations(
                    mask,
                    child_transform,
                    ctx,
                    isolated_depth,
                    mask_canvas_size,
                    0,
                    walk,
                )?;
            }
        }
        if opened_isolation {
            ctx.operations.push(SvgOperation::EndOpacityGroup);
            if ctx.operations.len() > MAX_PATH_OPERATIONS {
                return Err(fail("outlined SVG operation stack exceeds its bound"));
            }
        }
        Ok(())
    }

    fn paint_for_walk(
        paint: &resvg::usvg::Paint,
        opacity: f32,
        transform: resvg::tiny_skia::Transform,
        ctx: &mut SvgGeometryWalkContext<'_>,
        isolated_depth: usize,
        tree_depth: usize,
    ) -> Result<SvgSolidPaint> {
        svg_pattern_paint(
            paint,
            opacity,
            transform,
            ctx,
            isolated_depth,
            tree_depth,
            walk,
        )
    }

    let (
        operations,
        _total_segments,
        max_isolation_depth,
        group_canvas_sizes,
        pattern_canvas_sizes,
        consumed_pdf_paints,
        consumed_pdf_images,
        consumed_pdf_axial_shadings,
    ) = {
        let mut operations = Vec::new();
        let mut total_segments = 0;
        let mut total_clip_shapes = 0;
        let mut decoded_image_bytes = 0;
        let mut max_isolation_depth = 0;
        let mut group_canvas_sizes = Vec::new();
        let mut pattern_canvas_sizes = Vec::new();
        let mut pattern_work = 0;
        let mut consumed_pdf_paints = HashSet::new();
        let mut consumed_pdf_images = HashSet::new();
        let mut consumed_pdf_axial_shadings = HashSet::new();
        let mut ctx = SvgGeometryWalkContext {
            operations: &mut operations,
            total_segments: &mut total_segments,
            clip_shapes: &mut total_clip_shapes,
            decoded_image_bytes: &mut decoded_image_bytes,
            cancelled,
            max_isolation_depth: &mut max_isolation_depth,
            group_canvas_sizes: &mut group_canvas_sizes,
            pattern_canvas_sizes: &mut pattern_canvas_sizes,
            pattern_work: &mut pattern_work,
            pattern_ancestors: Vec::new(),
            max_bbox: [
                -2 * i64::from(output_width),
                -2 * i64::from(output_height),
                3 * i64::from(output_width),
                3 * i64::from(output_height),
            ],
            allow_nested_svg: matches!(profile, SvgRenderProfile::ImportedVector),
            pdf_sidecar,
            consumed_pdf_paints: &mut consumed_pdf_paints,
            consumed_pdf_images: &mut consumed_pdf_images,
            consumed_pdf_axial_shadings: &mut consumed_pdf_axial_shadings,
        };
        walk(
            tree.root(),
            &mut ctx,
            0,
            0,
            true,
            [output_width, output_height],
            root_transform,
        )?;
        (
            std::mem::take(ctx.operations),
            *ctx.total_segments,
            *ctx.max_isolation_depth,
            std::mem::take(ctx.group_canvas_sizes),
            std::mem::take(ctx.pattern_canvas_sizes),
            std::mem::take(ctx.consumed_pdf_paints),
            std::mem::take(ctx.consumed_pdf_images),
            std::mem::take(ctx.consumed_pdf_axial_shadings),
        )
    };
    if let Some(sidecar) = pdf_sidecar {
        if sidecar.paints.iter().any(|paint| {
            !consumed_pdf_paints.contains(&paint.id)
                && (paint.rgba[3] > 0.0 || !svg_source_mentions_id(bytes, &paint.id))
        }) || sidecar.images.iter().any(|image| {
            !consumed_pdf_images.contains(&image.id)
                && (image.opacity > 0.0 || !svg_source_mentions_id(bytes, &image.id))
        }) || sidecar.axial_shadings.iter().any(|shading| {
            !consumed_pdf_axial_shadings.contains(&shading.id)
                && (shading.opacity > 0.0 || !svg_source_mentions_id(bytes, &shading.id))
        }) {
            return Err(fail("PDF paint sidecar contains an unused source ID"));
        }
    }
    if operations.len() > MAX_PATH_OPERATIONS {
        return Err(fail("outlined SVG operation stack exceeds its bound"));
    }
    let geometry = OutlinedSvgGeometry {
        width: output_width,
        height: output_height,
        operations,
        max_isolation_depth,
        group_canvas_sizes,
        pattern_canvas_sizes,
        #[cfg(test)]
        total_segments: _total_segments,
    };
    Ok(geometry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sample_fingerprint(pixels: &[[f32; 4]], width: u32, points: &[[u32; 2]]) -> u64 {
        points.iter().fold(0xcbf29ce484222325, |hash, [x, y]| {
            pixels[(*y * width + *x) as usize]
                .iter()
                .fold(hash, |hash, channel| {
                    (hash ^ u64::from(channel.to_bits())).wrapping_mul(0x100000001b3)
                })
        })
    }

    #[test]
    fn svg_linear_dispatch_stays_within_metal_x_limit() {
        assert_eq!(svg_linear_dispatch_shape(0), (0, 0));
        assert_eq!(svg_linear_dispatch_shape(1), (1, 1));
        assert_eq!(svg_linear_dispatch_shape(65_535), (65_535, 1));
        assert_eq!(svg_linear_dispatch_shape(65_536), (65_535, 2));
        let uhd_groups = (3840 * 2160_u32).div_ceil(64);
        assert_eq!(svg_linear_dispatch_shape(uhd_groups), (65_535, 2));
        assert!(svg_linear_dispatch_shape(uhd_groups).0 <= 65_535);
        assert!(SVG_CLEAR_WGSL.contains("gid.y * 4194240u"));
    }

    #[test]
    fn svg_geometry_reservation_resets_only_at_actual_paint_waits() {
        let events = [
            (0, true, false, 0),
            (0, true, false, 0),
            (0, true, false, 0),
            (1, true, true, 510),
            (1, true, true, 510),
            (1, true, true, 510),
            (1, true, true, 510),
        ];
        assert_eq!(svg_geometry_upload_reservation(&events), Some(3));
        // A filter at operation four does not wait. Paint at operation five
        // therefore remains in the same live batch with operation-one paint.
        let no_wait_at_four = [
            (1, true, true, 510),
            (0, true, false, 0),
            (0, true, false, 0),
            (0, true, false, 0),
            (1, true, true, 510),
            (1, true, true, 510),
            (1, true, true, 510),
            (1, true, true, 510),
        ];
        assert_eq!(svg_geometry_upload_reservation(&no_wait_at_four), Some(5));
        assert_eq!(
            svg_geometry_upload_reservation(&[(u64::MAX, false, false, 0)]),
            None
        );
        assert_eq!(
            svg_paint_batch_resource_reservation(&no_wait_at_four),
            Some(5 * 510 * (SVG_PAINT_TILE_UNIFORM_BYTES + SVG_PAINT_TILE_BIND_GROUP_BUDGET_BYTES))
        );
        let exact_sizes = [
            (100, true, false, 0),
            (200, true, false, 0),
            (300, true, false, 0),
            (400, true, true, 0),
            (50, false, false, 0),
        ];
        assert_eq!(svg_geometry_upload_reservation(&exact_sizes), Some(1_000));
        // Two individually valid clip fills in one operation can exceed the
        // per-fill cap in aggregate; only the total live-resource cap applies.
        let two_clip_fills = [(140 * 1024 * 1024, false, false, 0)];
        assert_eq!(
            svg_geometry_upload_reservation(&two_clip_fills),
            Some(140 * 1024 * 1024)
        );
        let one_gib = [
            (SVG_MAX_GEOMETRY_BYTES, true, false, 0),
            (SVG_MAX_GEOMETRY_BYTES, true, false, 0),
            (SVG_MAX_GEOMETRY_BYTES, true, false, 0),
            (SVG_MAX_GEOMETRY_BYTES, true, false, 0),
            (SVG_MAX_GEOMETRY_BYTES, true, false, 0),
            (SVG_MAX_GEOMETRY_BYTES, true, false, 0),
            (SVG_MAX_GEOMETRY_BYTES, true, false, 0),
            (SVG_MAX_GEOMETRY_BYTES, true, false, 0),
        ];
        assert_eq!(
            svg_geometry_upload_reservation(&one_gib),
            Some(1024 * 1024 * 1024)
        );
        let mut over_one_gib = one_gib.to_vec();
        over_one_gib.push((1, true, false, 0));
        assert_eq!(svg_geometry_upload_reservation(&over_one_gib), None);
    }

    #[test]
    fn svg_prepared_fill_upload_bytes_match_gpu_buffer_payloads() {
        let empty = crate::vector_coverage::PreparedFill {
            segments: Vec::new(),
            ranges: Vec::new(),
            indices: Vec::new(),
            tile_columns: 0,
            winding_rule: false,
            bin_origin: [0, 0],
            coverage_bounds: [0; 4],
        };
        assert_eq!(prepared_fill_upload_bytes(&empty), Some(36));
        let populated = crate::vector_coverage::PreparedFill {
            segments: vec![[0; 8]; 2],
            ranges: vec![[0; 2]; 3],
            indices: vec![0; 4],
            tile_columns: 1,
            winding_rule: false,
            bin_origin: [0, 0],
            coverage_bounds: [0; 4],
        };
        assert_eq!(prepared_fill_upload_bytes(&populated), Some(104));
    }

    #[test]
    fn pdf_rect_clip_uses_analytic_plan_with_sidecar_paint_provenance() {
        let svg = fixture(
            r##"<defs><clipPath id="pdf-clip"><path d="M1 1 H18 V14 H1 Z"/></clipPath></defs><g clip-path="url(#pdf-clip)"><path id="pdf-fill" fill="#d03050" d="M0 0 H20 V16 H0 Z"/></g>"##,
        );
        let sidecar = PdfPaintSidecar {
            paints: vec![PdfPaintInput {
                id: "pdf-fill".to_owned(),
                kind: PdfPaintKind::Fill,
                rgba: [0.82, 0.19, 0.31, 1.0],
            }],
            images: Vec::new(),
            axial_shadings: Vec::new(),
        };
        let geometry =
            vector_svg_geometry_with_pdf_sidecar(&svg, &|| false, Some(&sidecar)).unwrap();
        let plan = prepare_svg_geometry_plan(&geometry, &|| false).unwrap();
        let clip_fill = plan
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgPreparedOperation::Clip(layers) => {
                    layers.iter().flatten().find_map(|shape| shape.as_ref())
                }
                _ => None,
            });
        let clip_fill = clip_fill.expect("PDF clip rectangle is present in the plan");
        assert_eq!(clip_fill.rect_bounds, Some([3.0, 3.0, 20.0, 16.0]));
        assert!(clip_fill.cached.is_none());
    }

    #[test]
    fn svg_geometry_plan_preserves_exact_fill_slots_with_or_without_cache() {
        let svg = fixture(
            r##"<defs>
                <clipPath id="clip"><path d="M1 1 H18 V14 H1 Z"/></clipPath>
                <pattern id="p" patternUnits="userSpaceOnUse" width="5" height="4">
                    <path fill="#d03050" d="M0 0 H5 V4 H0 Z"/>
                </pattern>
            </defs>
            <g opacity="0.7" clip-path="url(#clip)">
                <path fill="url(#p)" d="M2 2 H16 V12 H2 Z"/>
            </g>"##,
        );
        let geometry = vector_svg_geometry_cancelable(&svg, &|| false).unwrap();
        assert!(geometry.operations.iter().any(|operation| matches!(
            operation,
            SvgOperation::ApplyClipMask { masks } if !masks.is_empty()
        )));
        assert!(!geometry.pattern_canvas_sizes.is_empty());

        let cached =
            prepare_svg_geometry_plan_with_cache_limit(&geometry, &|| false, u64::MAX).unwrap();
        let uncached = prepare_svg_geometry_plan_with_cache_limit(&geometry, &|| false, 0).unwrap();
        assert_eq!(cached.upload_bytes, uncached.upload_bytes);
        assert_eq!(cached.tile_dispatches, uncached.tile_dispatches);
        assert_eq!(cached.operations.len(), uncached.operations.len());

        let mut saw_pattern_canvas = false;
        let mut saw_group_canvas = false;
        let mut saw_clip_fill = false;
        for (index, (left, right)) in cached
            .operations
            .iter()
            .zip(&uncached.operations)
            .enumerate()
        {
            match (left, right) {
                (
                    SvgPreparedOperation::Paint(Some(left)),
                    SvgPreparedOperation::Paint(Some(right)),
                )
                | (
                    SvgPreparedOperation::Raster(Some(left)),
                    SvgPreparedOperation::Raster(Some(right)),
                ) => {
                    assert_eq!(left.canvas, right.canvas);
                    assert_eq!(left.upload_bytes, right.upload_bytes);
                    assert!(left.cached.is_some());
                    assert!(right.cached.is_none());
                    assert_eq!(
                        prepared_fill_upload_bytes(left.cached.as_ref().unwrap()),
                        Some(left.upload_bytes)
                    );
                    saw_pattern_canvas |= geometry.pattern_canvas_sizes.contains(&left.canvas);
                    saw_group_canvas |= geometry.group_canvas_sizes.contains(&left.canvas);
                }
                (
                    SvgPreparedOperation::Clip(left_layers),
                    SvgPreparedOperation::Clip(right_layers),
                ) => {
                    assert_eq!(left_layers.len(), right_layers.len());
                    for (left_shapes, right_shapes) in left_layers.iter().zip(right_layers) {
                        assert_eq!(left_shapes.len(), right_shapes.len());
                        for (left, right) in left_shapes.iter().zip(right_shapes) {
                            match (left, right) {
                                (Some(left), Some(right)) => {
                                    assert_eq!(left.canvas, right.canvas);
                                    assert_eq!(left.upload_bytes, right.upload_bytes);
                                    assert!(left.cached.is_some());
                                    assert!(right.cached.is_none());
                                    assert_eq!(
                                        prepared_fill_upload_bytes(left.cached.as_ref().unwrap()),
                                        Some(left.upload_bytes)
                                    );
                                    saw_clip_fill = true;
                                    saw_group_canvas |=
                                        geometry.group_canvas_sizes.contains(&left.canvas);
                                }
                                (None, None) => {}
                                _ => panic!("cached and uncached clip slots differ at {index}"),
                            }
                        }
                    }
                }
                (SvgPreparedOperation::None, SvgPreparedOperation::None)
                | (SvgPreparedOperation::Paint(None), SvgPreparedOperation::Paint(None))
                | (SvgPreparedOperation::Raster(None), SvgPreparedOperation::Raster(None)) => {}
                _ => panic!("cached and uncached operation plans differ at {index}"),
            }
        }
        assert!(saw_pattern_canvas);
        assert!(saw_group_canvas);
        assert!(saw_clip_fill);

        let canceled = prepare_svg_geometry_plan_with_cache_limit(&geometry, &|| true, 0)
            .err()
            .expect("canceled preflight must not return a plan");
        assert_eq!(canceled.code, "RENDER_SUPERSEDED");
    }

    #[derive(Debug)]
    struct SvgPatternTrace {
        source_coordinate: [f32; 2],
        wrapped_coordinate: [f32; 2],
        sampled_texel: [u32; 2],
        sampled_srgba: [u8; 4],
        coverage: f32,
        paint_opacity: f32,
        paint_rgb: [f32; 3],
        result_srgba: [u8; 4],
    }

    fn decode_pattern_trace(words: [u32; 32]) -> SvgPatternTrace {
        let sampled = words[6];
        let result = words[30];
        SvgPatternTrace {
            source_coordinate: [f32::from_bits(words[0]), f32::from_bits(words[1])],
            wrapped_coordinate: [f32::from_bits(words[2]), f32::from_bits(words[3])],
            sampled_texel: [words[4], words[5]],
            sampled_srgba: [
                sampled as u8,
                (sampled >> 8) as u8,
                (sampled >> 16) as u8,
                (sampled >> 24) as u8,
            ],
            coverage: f32::from_bits(words[24]),
            paint_opacity: f32::from_bits(words[25]),
            paint_rgb: [
                f32::from_bits(words[26]),
                f32::from_bits(words[27]),
                f32::from_bits(words[28]),
            ],
            result_srgba: [
                result as u8,
                (result >> 8) as u8,
                (result >> 16) as u8,
                (result >> 24) as u8,
            ],
        }
    }

    fn prepared_row_event_coverage_at(
        prepared: &crate::vector_coverage::PreparedFill,
        x: u32,
        y: u32,
    ) -> u32 {
        let tile_x = x / 16;
        let tile_y = y / 16;
        let tile = tile_y * prepared.tile_columns + tile_x;
        let [start, count] = prepared.ranges[tile as usize];
        let edge_indices = &prepared.indices[start as usize..(start + count) as usize];
        let block_pixel_x = x / 16 * 16;
        let block_left_q = (block_pixel_x as i32 - prepared.bin_origin[0]) * 4;
        let pixel_slot = (x - block_pixel_x) * 4;
        let mut alpha = 0;
        for subrow in 0..4 {
            let scan_y = (y as i32 - prepared.bin_origin[1]) * 4 + subrow;
            let mut events = [0_i32; 64];
            let mut right_seed = 0_i32;
            for &edge_index in edge_indices {
                let edge = prepared.segments[edge_index as usize];
                if scan_y < edge[2] || scan_y > edge[3] {
                    continue;
                }
                let fixed_x = edge[0] + (scan_y - edge[2]) * edge[1];
                let whole = fixed_x >> 16;
                let crossing_q = whole + ((fixed_x & 65_535) >= 32_768) as i32;
                if crossing_q >= block_left_q + 64 {
                    right_seed += edge[5];
                } else if crossing_q >= block_left_q {
                    events[(crossing_q - block_left_q) as usize] += edge[5];
                }
            }
            let suffix = right_seed + events[pixel_slot as usize + 1..].iter().sum::<i32>();
            let mut inside = if prepared.winding_rule {
                suffix != 0
            } else {
                suffix & 1 != 0
            };
            let mut winding = suffix;
            let pixel_left_q = block_left_q + pixel_slot as i32;
            let mut cursor = pixel_left_q;
            let row_max = if subrow == 3 { 63 } else { 64 };
            let mut row_alpha = 0_u32;
            for local in 1..=3 {
                let event_slot = pixel_slot + local;
                let event = events[event_slot as usize];
                if event == 0 {
                    continue;
                }
                let crossing_q = pixel_left_q + local as i32;
                if prepared.winding_rule {
                    let was_inside = inside;
                    winding -= event;
                    inside = winding != 0;
                    if was_inside != inside {
                        if was_inside {
                            row_alpha = add_row_span_alpha(
                                row_alpha,
                                pixel_left_q,
                                cursor,
                                crossing_q,
                                row_max,
                            );
                        }
                        cursor = crossing_q;
                    }
                } else if event & 1 != 0 {
                    if inside {
                        row_alpha = add_row_span_alpha(
                            row_alpha,
                            pixel_left_q,
                            cursor,
                            crossing_q,
                            row_max,
                        );
                    }
                    inside = !inside;
                    cursor = crossing_q;
                } else {
                    if inside {
                        row_alpha = add_row_span_alpha(
                            row_alpha,
                            pixel_left_q,
                            cursor,
                            crossing_q,
                            row_max,
                        );
                    }
                    cursor = crossing_q;
                }
            }
            if inside {
                row_alpha =
                    add_row_span_alpha(row_alpha, pixel_left_q, cursor, pixel_left_q + 4, row_max);
            }
            alpha = alpha + row_alpha - (alpha + row_alpha) / 256;
        }
        alpha.min(255)
    }

    fn add_row_span_alpha(
        current: u32,
        pixel_left: i32,
        left: i32,
        right: i32,
        row_max: u32,
    ) -> u32 {
        let overlap = (right.min(pixel_left + 4) - left.max(pixel_left)).max(0) as u32;
        let increment = if overlap == 4 { row_max } else { overlap * 16 };
        let sum = current + increment;
        sum - (sum >> 8)
    }

    fn fixture(body: &str) -> Vec<u8> {
        fixture_with_size(24, 20, body)
    }

    fn fixture_with_size(width: u32, height: u32, body: &str) -> Vec<u8> {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>"#
        )
        .into_bytes()
    }

    fn expect_paint(operation: &SvgOperation) -> &SvgPaintOperation {
        match operation {
            SvgOperation::Paint(operation) | SvgOperation::Hairline(operation) => operation,
            SvgOperation::Raster(_)
            | SvgOperation::BeginPatternCanvas { .. }
            | SvgOperation::EndPatternCanvas { .. }
            | SvgOperation::BeginMaskCanvas { .. }
            | SvgOperation::EndMaskCanvas
            | SvgOperation::BeginOpacityGroup { .. }
            | SvgOperation::EndOpacityGroup
            | SvgOperation::BeginFilterGraph { .. }
            | SvgOperation::EndFilterGraph { .. }
            | SvgOperation::ApplyColorMatrix { .. }
            | SvgOperation::ApplyComponentTransfer { .. }
            | SvgOperation::ApplyByteComposite { .. }
            | SvgOperation::ApplyByteMerge { .. }
            | SvgOperation::ApplyByteOffset { .. }
            | SvgOperation::ApplyGaussianBoxBlur { .. }
            | SvgOperation::ApplyDropShadowComposite { .. }
            | SvgOperation::ApplyMorphology { .. }
            | SvgOperation::ApplyConvolveMatrix { .. }
            | SvgOperation::ApplyDisplacementMap { .. }
            | SvgOperation::ApplyTurbulence { .. }
            | SvgOperation::ApplyDistantLighting { .. }
            | SvgOperation::ApplyClipMask { .. } => {
                panic!("expected SVG paint operation")
            }
        }
    }

    fn pinned_turbulence_cpu_trace(
        seed: i32,
        values: [f64; 4],
        offsets: [f64; 4],
        config: [u32; 3],
        x: u32,
        y: u32,
    ) -> ([f64; 4], [f32; 4], [u8; 4], Vec<[f64; 4]>) {
        let (permutation, gradients) = turbulence_seed_tables(seed);
        let mut frequencies = [values[0], values[1]];
        let stitched = config[2] != 0;
        let mut stitch_params = [0i32; 4];
        if stitched {
            for axis in 0..2 {
                let tile = offsets[2 + axis];
                if frequencies[axis] != 0.0 {
                    let low = (tile * frequencies[axis]).floor() / tile;
                    let high = (tile * frequencies[axis]).ceil() / tile;
                    frequencies[axis] = if frequencies[axis] / low < high / frequencies[axis] {
                        low
                    } else {
                        high
                    };
                }
                stitch_params[axis] = (tile * frequencies[axis] + 0.5) as i32;
                stitch_params[axis + 2] =
                    (f64::from(if axis == 0 { x } else { y }) * frequencies[axis]
                        + 4096.0
                        + f64::from(stitch_params[axis])) as i32;
            }
        }
        let mut totals = [0.0f64; 4];
        let mut octave_rows = Vec::new();
        let mut ratio = 1.0;
        let mut coord = [
            (f64::from(x) + offsets[0]) / values[2] * frequencies[0],
            (f64::from(y) + offsets[1]) / values[3] * frequencies[1],
        ];
        for _ in 0..config[0] {
            let mut row = [0.0; 4];
            for channel in 0..4 {
                let noise = |px: f64, py: f64, stitch: [i32; 4]| {
                    let tx = px + 4096.0;
                    let ty = py + 4096.0;
                    let mut bx0 = tx as i32;
                    let mut by0 = ty as i32;
                    let mut bx1 = bx0 + 1;
                    let mut by1 = by0 + 1;
                    let rx0 = tx - tx as i64 as f64;
                    let ry0 = ty - ty as i64 as f64;
                    let rx1 = rx0 - 1.0;
                    let ry1 = ry0 - 1.0;
                    if stitched {
                        if bx0 >= stitch[2] {
                            bx0 -= stitch[0];
                        }
                        if bx1 >= stitch[2] {
                            bx1 -= stitch[0];
                        }
                        if by0 >= stitch[3] {
                            by0 -= stitch[1];
                        }
                        if by1 >= stitch[3] {
                            by1 -= stitch[1];
                        }
                    }
                    bx0 &= 255;
                    bx1 &= 255;
                    by0 &= 255;
                    by1 &= 255;
                    let i = permutation[bx0 as usize] as usize;
                    let j = permutation[bx1 as usize] as usize;
                    let b00 = permutation[i + by0 as usize] as usize;
                    let b10 = permutation[j + by0 as usize] as usize;
                    let b01 = permutation[i + by1 as usize] as usize;
                    let b11 = permutation[j + by1 as usize] as usize;
                    let g = |idx: usize| gradients[channel * 514 + idx];
                    let dot = |rx: f64, ry: f64, grad: [f64; 2]| rx * grad[0] + ry * grad[1];
                    let sx = rx0 * rx0 * (3.0 - 2.0 * rx0);
                    let sy = ry0 * ry0 * (3.0 - 2.0 * ry0);
                    let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
                    let a = lerp(sx, dot(rx0, ry0, g(b00)), dot(rx1, ry0, g(b10)));
                    let b = lerp(sx, dot(rx0, ry1, g(b01)), dot(rx1, ry1, g(b11)));
                    lerp(sy, a, b)
                };
                let mut value = noise(coord[0], coord[1], stitch_params);
                if config[1] == 0 {
                    value = value.abs();
                }
                row[channel] = value / ratio;
                totals[channel] += row[channel];
            }
            octave_rows.push(row);
            coord[0] *= 2.0;
            coord[1] *= 2.0;
            ratio *= 2.0;
            if stitched {
                stitch_params[0] *= 2;
                stitch_params[2] = 2 * stitch_params[2] - 4096;
                stitch_params[1] *= 2;
                stitch_params[3] = 2 * stitch_params[3] - 4096;
            }
        }
        let floats = std::array::from_fn(|channel| {
            let value = if config[1] != 0 {
                (totals[channel] * 255.0 + 255.0) / 2.0
            } else {
                totals[channel] * 255.0
            };
            value as f32
        });
        let bytes = floats.map(|value| (value.clamp(0.0, 255.0) + 0.5) as u8);
        (totals, floats, bytes, octave_rows)
    }

    #[test]
    fn outlined_svg_turbulence_lattice_identity_matches_pinned_truncation() {
        let cases = [
            -8192.25,
            -4097.25,
            -4096.25,
            -4096.0,
            -4095.75,
            -1.25,
            -1.0,
            -0.25,
            -2.0f64.powi(-40),
            -2.0f64.powi(-41),
            -2.0f64.powi(-42),
            -f64::EPSILON,
            0.0,
            f64::EPSILON,
            2.0f64.powi(-42),
            2.0f64.powi(-41),
            2.0f64.powi(-40),
            0.25,
            0.999_999_999,
            1.0,
            1.25,
            4095.75,
            4096.25,
        ];
        for value in cases {
            let pinned = value + 4096.0;
            let expected_base = pinned as i32;
            let expected_fraction = pinned - pinned as i64 as f64;
            let integer = value as i32;
            let remainder = value - integer as f64;
            let rounds_to_perlin = if value < 0.0 {
                value.abs() <= 2.0f64.powi(-42)
            } else {
                value <= 2.0f64.powi(-41)
            };
            let (actual_base, actual_fraction) = if rounds_to_perlin {
                (4096, 0.0)
            } else if (-4096.0..0.0).contains(&value) && remainder != 0.0 {
                (integer + 4095, remainder + 1.0)
            } else {
                (integer + 4096, remainder)
            };
            assert_eq!(actual_base, expected_base, "lattice index for {value}");
            assert!(
                (actual_fraction - expected_fraction).abs() <= 1e-12,
                "fraction for {value}: derived={actual_fraction:?}, pinned={expected_fraction:?}"
            );
        }
        assert!(turbulence_coordinate_range_fits_i32(
            -2.0, 1.0, 0.08, 26, 2, false
        ));
        assert!(!turbulence_coordinate_range_fits_i32(
            0.0, 1.0, 1.0e12, 1920, 8, false
        ));
        assert!(!turbulence_coordinate_range_fits_i32(
            1.0, 1.0, 0.08, 1, 128, false
        ));
    }

    fn trace_geometry_operations(svg: &[u8]) {
        let geometry = outlined_text_geometry(svg).unwrap();
        trace_geometry(&geometry);
    }

    fn trace_vector_geometry_operations(svg: &[u8]) {
        let geometry = vector_svg_geometry_cancelable(svg, &|| false).unwrap();
        trace_geometry(&geometry);
    }

    fn trace_geometry(geometry: &OutlinedSvgGeometry) {
        eprintln!("SVG_GROUP_GEOMETRY_BEGIN");
        for (index, operation) in geometry.operations.iter().enumerate() {
            match operation {
                SvgOperation::BeginPatternCanvas { slot } => {
                    eprintln!("SVG_GROUP_OP {index} begin-pattern slot={slot}");
                }
                SvgOperation::EndPatternCanvas { slot } => {
                    eprintln!("SVG_GROUP_OP {index} end-pattern slot={slot}");
                }
                SvgOperation::BeginOpacityGroup {
                    blend_mode,
                    origin,
                    size,
                    ..
                } => {
                    eprintln!(
                        "SVG_GROUP_OP {index} begin blend={blend_mode} origin={origin:?} size={size:?}"
                    );
                }
                SvgOperation::EndOpacityGroup => eprintln!("SVG_GROUP_OP {index} end"),
                SvgOperation::BeginFilterGraph { result_count } => {
                    eprintln!("SVG_GROUP_OP {index} begin-filter results={result_count}")
                }
                SvgOperation::EndFilterGraph { last_result } => {
                    eprintln!("SVG_GROUP_OP {index} end-filter last_result={last_result}")
                }
                SvgOperation::ApplyColorMatrix {
                    color_space,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} color-matrix color_space={color_space} subregion={subregion:?}"
                ),
                SvgOperation::ApplyComponentTransfer {
                    color_space,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} component-transfer color_space={color_space} subregion={subregion:?}"
                ),
                SvgOperation::ApplyByteComposite {
                    color_space,
                    mode,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} byte-composite color_space={color_space} mode={mode} subregion={subregion:?}"
                ),
                SvgOperation::ApplyByteMerge {
                    color_space,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} byte-merge color_space={color_space} subregion={subregion:?}"
                ),
                SvgOperation::ApplyByteOffset {
                    color_space,
                    offset,
                    input_region,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} byte-offset color_space={color_space} offset={offset:?} input_region={input_region:?}"
                ),
                SvgOperation::ApplyGaussianBoxBlur {
                    color_space,
                    radii,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} gaussian-box color_space={color_space} radii={radii:?} subregion={subregion:?}"
                ),
                SvgOperation::ApplyMorphology {
                    color_space,
                    window,
                    mode,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} morphology color_space={color_space} mode={mode} window={window:?} subregion={subregion:?}"
                ),
                SvgOperation::ApplyConvolveMatrix {
                    kernel,
                    edge_mode,
                    preserve_alpha,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} convolve kernel={kernel:?} edge={edge_mode} preserve_alpha={preserve_alpha} subregion={subregion:?}"
                ),
                SvgOperation::ApplyDisplacementMap {
                    channels,
                    scales,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} displacement channels={channels:?} scales={scales:?} subregion={subregion:?}"
                ),
                SvgOperation::ApplyTurbulence {
                    values,
                    config,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} turbulence values={values:?} config={config:?} subregion={subregion:?}"
                ),
                SvgOperation::ApplyDistantLighting {
                    mode,
                    color_space,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} distant-lighting mode={mode} color_space={color_space} subregion={subregion:?}"
                ),
                SvgOperation::ApplyDropShadowComposite {
                    color_space,
                    offset,
                    subregion,
                    ..
                } => eprintln!(
                    "SVG_GROUP_OP {index} drop-shadow color_space={color_space} offset={offset:?} subregion={subregion:?}"
                ),
                SvgOperation::BeginMaskCanvas { mode } => {
                    eprintln!("SVG_GROUP_OP {index} begin-mask mode={mode}");
                }
                SvgOperation::EndMaskCanvas => eprintln!("SVG_GROUP_OP {index} end-mask"),
                SvgOperation::Paint(operation) | SvgOperation::Hairline(operation) => eprintln!(
                    "SVG_GROUP_OP {index} paint bounds={:?}",
                    operation.path.compute_tight_bounds()
                ),
                SvgOperation::Raster(operation) => eprintln!(
                    "SVG_GROUP_OP {index} raster bounds={:?} inverse={:?}",
                    operation.path.compute_tight_bounds(),
                    operation.inverse
                ),
                SvgOperation::ApplyClipMask { masks } => eprintln!(
                    "SVG_GROUP_OP {index} clip layers={} shapes={}",
                    masks.len(),
                    masks.iter().map(Vec::len).sum::<usize>()
                ),
            }
        }
        eprintln!("SVG_GROUP_GEOMETRY_END");
    }

    fn assert_gpu_matches_resvg_bytes(svg: &[u8], case: &str) {
        assert_resvg_bytes(svg, case, false);
    }

    fn assert_imported_svg_matches_resvg_bytes(svg: &[u8], case: &str) {
        assert_resvg_bytes(svg, case, true);
    }

    fn iir_f64_channel_at(trace: &SvgIirTrace, channel: usize, sigma_x: f64) -> f64 {
        let mut row = trace
            .converted_row
            .iter()
            .map(|pixel| f64::from(pixel[channel]) / 255.0)
            .collect::<Vec<_>>();
        let sigma_y = 0.0f64;
        let (lambda_x, dnu_x) = if sigma_x > 0.0 {
            let lambda = sigma_x * sigma_x / 8.0;
            let dnu = (1.0 + 2.0 * lambda - (1.0 + 4.0 * lambda).sqrt()) / (2.0 * lambda);
            (lambda, dnu)
        } else {
            (1.0, 1.0)
        };
        let (lambda_y, dnu_y) = if sigma_y > 0.0 {
            let lambda = sigma_y * sigma_y / 8.0;
            let dnu = (1.0 + 2.0 * lambda - (1.0 + 4.0 * lambda).sqrt()) / (2.0 * lambda);
            (lambda, dnu)
        } else {
            (1.0, 1.0)
        };
        for _ in 0..4 {
            for index in 1..row.len() {
                row[index] += dnu_x * row[index - 1];
            }
            for index in (1..row.len()).rev() {
                row[index - 1] += dnu_x * row[index];
            }
        }
        let post_scale = ((dnu_x * dnu_y).sqrt() / (lambda_x * lambda_y).sqrt()).powi(8);
        row[trace.pixel[0] as usize] * post_scale * 255.0
    }

    fn iir_f64_byte_at(trace: &SvgIirTrace, channel: usize, sigma_x: f64) -> u8 {
        iir_f64_channel_at(trace, channel, sigma_x).clamp(0.0, 255.0) as u8
    }

    fn iir_f32_channel_at(trace: &SvgIirTrace, channel: usize) -> f32 {
        let mut row = trace
            .converted_row
            .iter()
            .map(|pixel| f32::from(pixel[channel]) / 255.0)
            .collect::<Vec<_>>();
        let dnu_x = trace.coefficients[0];
        for _ in 0..4 {
            for index in 1..row.len() {
                let product = dnu_x * row[index - 1];
                row[index] += product;
            }
            for index in (1..row.len()).rev() {
                let product = dnu_x * row[index];
                row[index - 1] += product;
            }
        }
        row[trace.pixel[0] as usize] * trace.coefficients[2] * 255.0
    }

    fn iir_f32_byte_at(trace: &SvgIirTrace, channel: usize) -> u8 {
        iir_f32_channel_at(trace, channel).clamp(0.0, 255.0) as u8
    }

    fn iir_encode_linear_premul_bytes(linear: [u8; 4]) -> [u8; 4] {
        let alpha = usize::from(linear[3]);
        let alpha_lut = pinned_alpha_byte_lut();
        let mut output = linear;
        for channel in 0..3 {
            let packed = alpha_lut[alpha * 256 + usize::from(linear[channel])];
            let straight_linear = (packed & 255) as usize;
            let encoded_srgb = SVG_COLORSPACE_LUTS[256 + straight_linear] as usize;
            output[channel] = ((alpha_lut[alpha * 256 + encoded_srgb] >> 8) & 255) as u8;
        }
        output
    }

    fn assert_resvg_bytes(svg: &[u8], case: &str, imported_vector: bool) {
        use crate::document::Time;
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data_nested(svg, &options).unwrap();
        let size = tree.size().to_int_size();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let expected = pixmap
            .data()
            .chunks_exact(4)
            .map(|rgba| {
                let alpha_byte = u32::from(rgba[3]);
                if alpha_byte == 0 {
                    return [0.0; 4];
                }
                let alpha = alpha_byte as f32 / 255.0;
                let linear = |channel: u8| {
                    let straight = ((u32::from(channel) * 255 + alpha_byte / 2) / alpha_byte)
                        .min(255) as f32
                        / 255.0;
                    let value = if straight <= 0.04045 {
                        straight / 12.92
                    } else {
                        ((straight + 0.055) / 1.055).powf(2.4)
                    };
                    value * alpha
                };
                [linear(rgba[0]), linear(rgba[1]), linear(rgba[2]), alpha]
            })
            .collect::<Vec<_>>();
        let expected_packed = pixmap.data().to_vec();
        if case.contains("gradient") {
            trace_gradient_at(if case.contains("radial") {
                [0, 0]
            } else {
                [1, 1]
            });
        } else if case.contains("viewBox pattern") {
            trace_gradient_at([1, 1]);
        } else if case.contains("pattern tile with nested") {
            trace_gradient_at([1, 1]);
            trace_iir_at([1, 1]);
        } else if case.contains("small-sigma horizontal-only IIR") {
            let output_pixel = [56 % size.width() as usize, 56 / size.width() as usize];
            eprintln!("SVG_IIR_TRACE_TARGET case={case:?} output_canvas_pixel={output_pixel:?}");
            trace_iir_at([output_pixel[0] as u32, output_pixel[1] as u32]);
        } else if case.contains("dashed stroke expansion") {
            trace_gradient_at([0, 5]);
        }
        let mask_trace_point = if case.contains("mask") {
            let geometry = if imported_vector {
                vector_svg_geometry_cancelable(svg, &|| false).unwrap()
            } else {
                outlined_text_geometry(svg).unwrap()
            };
            let origin = geometry
                .operations
                .iter()
                .find_map(|operation| match operation {
                    SvgOperation::BeginOpacityGroup { origin, .. } => Some(*origin),
                    _ => None,
                });
            let output_pixel = if case.contains("multi-subpath alpha-mask hairline") {
                [19_i64, 2_i64]
            } else if case.contains("pattern tile with nested") {
                [1_i64, 1_i64]
            } else {
                [2_i64, 1_i64]
            };
            origin.and_then(|origin| {
                let x = output_pixel[0] - i64::from(origin[0]);
                let y = output_pixel[1] - i64::from(origin[1]);
                let local = (x >= 0 && y >= 0).then_some([x as u32, y as u32]);
                eprintln!(
                    "SVG_MASK_TRACE_TARGET case={case:?} output={output_pixel:?} group_origin={origin:?} local={local:?}"
                );
                local
            })
        } else {
            None
        };
        if let Some(point) = mask_trace_point {
            trace_group_at(point);
            trace_mask_at(point);
        }
        if case.contains("matrix") || case.contains("saturation") || case.contains("hue") {
            let geometry = if imported_vector {
                vector_svg_geometry_cancelable(svg, &|| false).unwrap()
            } else {
                outlined_text_geometry(svg).unwrap()
            };
            let mut origins = Vec::new();
            for operation in &geometry.operations {
                match operation {
                    SvgOperation::BeginOpacityGroup { origin, .. } => origins.push(*origin),
                    SvgOperation::EndOpacityGroup => {
                        origins.pop();
                    }
                    SvgOperation::ApplyColorMatrix { .. } => {
                        if let Some(origin) = origins.last() {
                            let x = -i64::from(origin[0]);
                            let y = -i64::from(origin[1]);
                            if x >= 0 && y >= 0 {
                                trace_color_matrix_at([x as u32, y as u32]);
                            }
                        }
                        break;
                    }
                    SvgOperation::ApplyComponentTransfer { .. } => break,
                    _ => {}
                }
            }
        }
        if case.contains("filter-graph trace") {
            let geometry = if imported_vector {
                vector_svg_geometry_cancelable(svg, &|| false).unwrap()
            } else {
                outlined_text_geometry(svg).unwrap()
            };
            let origin = geometry
                .operations
                .iter()
                .find_map(|operation| match operation {
                    SvgOperation::BeginOpacityGroup { origin, .. } => Some(*origin),
                    _ => None,
                });
            if let Some(origin) = origin {
                let pixel_index = if case.contains("multiply only") {
                    25usize
                } else {
                    56usize
                };
                let x = (pixel_index % size.width() as usize) as i64 - i64::from(origin[0]);
                let y = (pixel_index / size.width() as usize) as i64 - i64::from(origin[1]);
                if x >= 0 && y >= 0 {
                    trace_group_at([x as u32, y as u32]);
                }
            }
        }
        if case.contains("convolution") {
            let geometry = if imported_vector {
                vector_svg_geometry_cancelable(svg, &|| false).unwrap()
            } else {
                outlined_text_geometry(svg).unwrap()
            };
            let origin = geometry
                .operations
                .iter()
                .find_map(|operation| match operation {
                    SvgOperation::BeginOpacityGroup { origin, .. } => Some(*origin),
                    _ => None,
                });
            if let Some(origin) = origin {
                let x = 132i64 % i64::from(size.width()) - i64::from(origin[0]);
                let y = 132i64 / i64::from(size.width()) - i64::from(origin[1]);
                if x >= 0 && y >= 0 {
                    trace_convolve_at([x as u32, y as u32]);
                }
            }
        }
        let actual_frame = if imported_vector {
            render_vector_svg(svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
        } else {
            render_outlined_svg(svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
        }
        .unwrap();
        let actual = actual_frame.readback_image().unwrap();
        let trace = take_gradient_trace();
        let iir_trace = take_iir_trace();
        if let Some(iir_trace) = iir_trace.as_ref() {
            if case.contains("small-sigma horizontal-only IIR") {
                let expected_pixel: [u8; 4] =
                    expected_packed[56 * 4..56 * 4 + 4].try_into().unwrap();
                let f64_raw: [f64; 4] =
                    std::array::from_fn(|channel| iir_f64_channel_at(iir_trace, channel, 0.35));
                let f64_bytes: [u8; 4] =
                    std::array::from_fn(|channel| iir_f64_byte_at(iir_trace, channel, 0.35));
                let f32_raw: [f32; 4] =
                    std::array::from_fn(|channel| iir_f32_channel_at(iir_trace, channel));
                let f32_bytes: [u8; 4] =
                    std::array::from_fn(|channel| iir_f32_byte_at(iir_trace, channel));
                let f64_final = iir_encode_linear_premul_bytes(f64_bytes);
                let f32_final = iir_encode_linear_premul_bytes(f32_bytes);
                eprintln!(
                    "SVG_IIR_SCALAR_COMPARE canvas_pixel={} local_pixel={:?} canvas_origin={:?} size={:?} stride={} coefficients={:?} axes={:?} original_row={:?} converted_row={:?} gpu_result={:?} expected_resvg={:?} f64_linear_raw={f64_raw:?} f64_linear_bytes={f64_bytes:?} f64_final_srgba={f64_final:?} f32_linear_raw={f32_raw:?} f32_linear_bytes={f32_bytes:?} f32_final_srgba={f32_final:?}",
                    (iir_trace.pixel[1] as i64 + i64::from(iir_trace.canvas_origin[1])) as usize
                        * size.width() as usize
                        + (iir_trace.pixel[0] as i64 + i64::from(iir_trace.canvas_origin[0]))
                            as usize,
                    iir_trace.pixel,
                    iir_trace.canvas_origin,
                    iir_trace.size,
                    iir_trace.stride,
                    iir_trace.coefficients,
                    iir_trace.enabled_axes,
                    iir_trace.original_row,
                    iir_trace.converted_row,
                    iir_trace.gpu_result,
                    expected_pixel,
                );
            }
        }
        let group_trace = if case.contains("mask") || case.contains("filter-graph trace") {
            take_group_trace()
        } else {
            None
        };
        let mask_trace = if case.contains("mask") {
            take_mask_trace()
        } else {
            None
        };
        let color_matrix_trace = take_color_matrix_trace();
        let convolve_trace = take_convolve_trace();
        assert_eq!([actual.width, actual.height], [size.width(), size.height()]);
        for (index, (actual, expected)) in actual.pixels.iter().zip(expected).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 2e-5,
                    "outlined SVG byte mismatch in {case} at pixel {index}, channel {channel}: GPU={} CPU={} resvg_premul_srgba={:?} gpu_linear_pixel={:?} shader_trace={:?} shader_trace_words={:?} pattern_trace_words={:?} pattern_trace={:?} gpu_group_intermediate={:?} gpu_mask_layers={:?} mask_trace_point={:?} color_matrix_trace={:?} convolve_trace={:?}",
                    actual[channel],
                    expected[channel],
                    &expected_packed[index * 4..index * 4 + 4],
                    actual,
                    trace.map(|values| {
                        [
                            f32::from_bits(values[0]),
                            f32::from_bits(values[1]),
                            values[2] as f32,
                            values[3] as f32,
                            f32::from_bits(values[4]),
                            f32::from_bits(values[5]),
                            f32::from_bits(values[6]),
                            f32::from_bits(values[7]),
                            values[8] as f32,
                            f32::from_bits(values[9]),
                            values[10] as f32,
                            values[11] as f32,
                            values[12] as f32,
                            values[13] as f32,
                            values[14] as f32,
                            values[15] as f32,
                        ]
                    }),
                    trace.map(|values| {
                        [
                            values[24], values[25], values[26], values[27], values[28], values[29],
                            values[30], values[31],
                        ]
                    }),
                    trace.map(|values| values[..24].to_vec()),
                    trace.filter(|_| case.contains("pattern")).map(|words| {
                        let trace = decode_pattern_trace(words);
                        (
                            trace.source_coordinate,
                            trace.wrapped_coordinate,
                            trace.sampled_texel,
                            trace.sampled_srgba,
                            trace.coverage,
                            trace.paint_opacity,
                            trace.paint_rgb,
                            trace.result_srgba,
                        )
                    }),
                    group_trace,
                    mask_trace,
                    mask_trace_point,
                    color_matrix_trace,
                    convolve_trace.as_ref().map(|words| {
                        let columns = words[1] as usize;
                        let rows = words[2] as usize;
                        let mut cpu_sums = [0.0f32; 4];
                        let taps = (0..columns * rows)
                            .map(|tap| {
                                let base = 4 + tap * 6;
                                let pixel = words[base];
                                let coefficient = f32::from_bits(words[base + 1]);
                                for (channel, sum) in cpu_sums.iter_mut().enumerate() {
                                    let value = (pixel >> (channel * 8)) & 255;
                                    *sum += value as f32 / 255.0 * coefficient;
                                }
                                (
                                    pixel,
                                    coefficient,
                                    [
                                        f32::from_bits(words[base + 2]),
                                        f32::from_bits(words[base + 3]),
                                        f32::from_bits(words[base + 4]),
                                        f32::from_bits(words[base + 5]),
                                    ],
                                )
                            })
                            .collect::<Vec<_>>();
                        (words[0], taps, cpu_sums)
                    }),
                );
            }
        }
    }

    fn assert_gpu_matches_scaled_vector_bytes(svg: &[u8], case: &str) {
        use crate::document::Time;
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data_nested(svg, &options).unwrap();
        let size = tree.size();
        let scale = (MAX_IMPORTED_VECTOR_WIDTH / size.width())
            .min(MAX_IMPORTED_VECTOR_HEIGHT / size.height())
            .min(1.0);
        let width = (size.width() * scale).ceil().max(1.0) as u32;
        let height = (size.height() * scale).ceil().max(1.0) as u32;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        let expected = pixmap
            .data()
            .chunks_exact(4)
            .map(|rgba| {
                let alpha_byte = u32::from(rgba[3]);
                if alpha_byte == 0 {
                    return [0.0; 4];
                }
                let alpha = alpha_byte as f32 / 255.0;
                let linear = |channel: u8| {
                    let straight = ((u32::from(channel) * 255 + alpha_byte / 2) / alpha_byte)
                        .min(255) as f32
                        / 255.0;
                    let value = if straight <= 0.04045 {
                        straight / 12.92
                    } else {
                        ((straight + 0.055) / 1.055).powf(2.4)
                    };
                    value * alpha
                };
                [linear(rgba[0]), linear(rgba[1]), linear(rgba[2]), alpha]
            })
            .collect::<Vec<_>>();
        let expected_packed = pixmap.data().to_vec();
        let geometry = vector_svg_geometry_cancelable(svg, &|| false).unwrap();
        let raster_inverse = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::Raster(raster) => Some(raster.inverse),
                SvgOperation::Paint(_)
                | SvgOperation::Hairline(_)
                | SvgOperation::BeginPatternCanvas { .. }
                | SvgOperation::EndPatternCanvas { .. }
                | SvgOperation::BeginMaskCanvas { .. }
                | SvgOperation::EndMaskCanvas
                | SvgOperation::BeginOpacityGroup { .. }
                | SvgOperation::EndOpacityGroup
                | SvgOperation::BeginFilterGraph { .. }
                | SvgOperation::EndFilterGraph { .. }
                | SvgOperation::ApplyColorMatrix { .. }
                | SvgOperation::ApplyComponentTransfer { .. }
                | SvgOperation::ApplyByteComposite { .. }
                | SvgOperation::ApplyByteMerge { .. }
                | SvgOperation::ApplyByteOffset { .. }
                | SvgOperation::ApplyGaussianBoxBlur { .. }
                | SvgOperation::ApplyDropShadowComposite { .. }
                | SvgOperation::ApplyMorphology { .. }
                | SvgOperation::ApplyConvolveMatrix { .. }
                | SvgOperation::ApplyDisplacementMap { .. }
                | SvgOperation::ApplyTurbulence { .. }
                | SvgOperation::ApplyDistantLighting { .. }
                | SvgOperation::ApplyClipMask { .. } => None,
            });
        let actual = render_vector_svg(svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let first_mismatch = actual
            .pixels
            .iter()
            .zip(expected.iter())
            .enumerate()
            .find(|(_, (actual, expected))| {
                (0..4).any(|channel| (actual[channel] - expected[channel]).abs() > 2e-5)
            })
            .map(|(pixel, _)| pixel);
        if case == "unrotated PNG alone" {
            if let Some(pixel) = first_mismatch {
                trace_raster_at([pixel as u32 % width, pixel as u32 / width]);
                let _ = render_vector_svg(svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
                    .unwrap()
                    .readback_image()
                    .unwrap();
            }
        }
        let raster_trace = take_raster_trace().map(|words| {
            let f = |index: usize| f32::from_bits(words[index]);
            let taps = (0..16)
                .map(|tap| {
                    let base = 7 + tap * 7;
                    (
                        [words[base], words[base + 1]],
                        f(base + 2),
                        [f(base + 3), f(base + 4), f(base + 5), f(base + 6)],
                    )
                })
                .collect::<Vec<_>>();
            let mut ordered_sum = [0.0f32; 4];
            let mut fused_sum = [0.0f32; 4];
            for (_, weight, sample) in &taps {
                for channel in 0..4 {
                    ordered_sum[channel] += sample[channel] * weight;
                    fused_sum[channel] = sample[channel].mul_add(*weight, fused_sum[channel]);
                }
            }
            let near_plain = |t: f32| {
                t * (t * ((-21.0_f32 / 18.0) * t + 27.0_f32 / 18.0) + 9.0_f32 / 18.0)
                    + 1.0_f32 / 18.0
            };
            let far_plain = |t: f32| {
                (t * t) * (7.0_f32 / 18.0 * t - 6.0_f32 / 18.0)
            };
            let near_fused = |t: f32| {
                t.mul_add(
                    t.mul_add((-21.0_f32 / 18.0).mul_add(t, 27.0_f32 / 18.0), 9.0_f32 / 18.0),
                    1.0_f32 / 18.0,
                )
            };
            let far_fused = |t: f32| {
                (t * t) * (7.0_f32 / 18.0).mul_add(t, -6.0_f32 / 18.0)
            };
            let weights = |fx: f32, fy: f32, near: &dyn Fn(f32) -> f32, far: &dyn Fn(f32) -> f32| {
                let wx = [far(1.0 - fx), near(1.0 - fx), near(fx), far(fx)];
                let wy = [far(1.0 - fy), near(1.0 - fy), near(fy), far(fy)];
                (0..4)
                    .flat_map(|j| (0..4).map(move |i| wx[i] * wy[j]))
                    .collect::<Vec<_>>()
            };
            let fx = f(2);
            let fy = f(3);
            let tiny_plain_weights = weights(fx, fy, &near_plain, &far_plain);
            let tiny_fused_weights = weights(fx, fy, &near_fused, &far_fused);
            let mut tiny_plain_sum = [0.0f32; 4];
            let mut tiny_fused_sum = [0.0f32; 4];
            for (index, (_, _, sample)) in taps.iter().enumerate() {
                for channel in 0..4 {
                    tiny_plain_sum[channel] += sample[channel] * tiny_plain_weights[index];
                    tiny_fused_sum[channel] = sample[channel]
                        .mul_add(tiny_fused_weights[index], tiny_fused_sum[channel]);
                }
            }
            let gpu_weight_bits = taps
                .iter()
                .map(|(_, weight, _)| weight.to_bits())
                .collect::<Vec<_>>();
            let gpu_coordinate_bits = [words[0], words[1], words[2], words[3]];
            let gpu_tap_sample_bits = taps
                .iter()
                .map(|(_, _, sample)| sample.map(f32::to_bits))
                .collect::<Vec<_>>();
            let gpu_accumulator_bits = [words[119], words[120], words[121], words[122]];
            let plain_weight_bits = tiny_plain_weights
                .iter()
                .map(|weight| weight.to_bits())
                .collect::<Vec<_>>();
            let fused_weight_bits = tiny_fused_weights
                .iter()
                .map(|weight| weight.to_bits())
                .collect::<Vec<_>>();
            (
                [words[5], words[6]],
                format!(
                    "sample(canvas=[{},{}], inverse={raster_inverse:?}, u={}, v={}, fx={}, fy={}, coordinate_bits_gpu={gpu_coordinate_bits:?}, mode={}, taps={taps:?}, weight_bits_gpu={gpu_weight_bits:?}, sample_bits_gpu={gpu_tap_sample_bits:?}, accumulator_bits_gpu={gpu_accumulator_bits:?}, weight_bits_plain={plain_weight_bits:?}, weight_bits_fused={fused_weight_bits:?}, ordered_f32_sum={ordered_sum:?}, fused_sum={fused_sum:?}, tiny_plain_sum={tiny_plain_sum:?}, tiny_fused_sum={tiny_fused_sum:?}, rgba_before_coverage=[{}, {}, {}, {}], coverage={}, rgba_after_coverage=[{}, {}, {}, {}], rgba_times_255=[{},{},{},{}], packed_output=[{},{},{},{}])",
                    words[5],
                    words[6],
                    f(0),
                    f(1),
                    f(2),
                    f(3),
                    words[4],
                    f(119),
                    f(120),
                    f(121),
                    f(122),
                    f(123),
                    f(124),
                    f(125),
                    f(126),
                    f(127),
                    f(132),
                    f(133),
                    f(134),
                    f(135),
                    words[128],
                    words[129],
                    words[130],
                    words[131]
                ),
            )
        });
        if let Some(pixel) = first_mismatch.filter(|_| case == "unrotated PNG alone") {
            let trace = raster_trace
                .as_ref()
                .expect("raster trace target must be captured");
            assert_eq!(
                trace.0,
                [pixel as u32 % width, pixel as u32 / width],
                "raster trace must correspond to the first failing output pixel"
            );
        }
        assert_eq!([actual.width, actual.height], [width, height]);
        for (pixel, (actual, expected)) in actual.pixels.iter().zip(expected).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 2e-5,
                    "{case} scaled vector mismatch at ({},{}), channel {channel}: GPU={actual:?} CPU={expected:?} CPU_premul_srgba={:?} trace={raster_trace:?}",
                    pixel as u32 % width,
                    pixel as u32 / width,
                    &expected_packed[pixel * 4..pixel * 4 + 4],
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; exercises the full-resolution ImportedVector UHD route"]
    fn imported_vector_uhd_production_dispatch_matches_resvg_samples() {
        use crate::document::Time;
        use std::time::Instant;

        let uhd_points = [[1, 1], [1920, 1080], [3838, 2158], [11, 2157], [3821, 31]];

        let svg = fixture_with_size(
            3840,
            2160,
            r##"<path fill="#f04090" d="M0 0 H3840 V2160 H0 Z"/>"##,
        );
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data_nested(&svg, &options).unwrap();
        let mut reference = resvg::tiny_skia::Pixmap::new(3840, 2160).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut reference.as_mut(),
        );

        let warmup =
            render_vector_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| false).unwrap();
        assert_eq!(svg_test_queue_submission_count(), 34);
        assert_eq!(warmup.readback_image().unwrap().width, 3840);
        let start = Instant::now();
        let frame =
            render_vector_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| false).unwrap();
        let submissions = svg_test_queue_submission_count();
        let actual = frame.readback_image().unwrap();
        let elapsed = start.elapsed();
        assert_eq!([actual.width, actual.height], [3840, 2160]);
        // One canvas clear, ceil(510 tiles / 16) paint batches, and one final
        // linear conversion submission. This is the observed renderer count,
        // not a tile-count estimate.
        assert_eq!(submissions, 34);
        for [x, y] in uhd_points {
            let index = (y * 3840 + x) as usize;
            let rgba = &reference.data()[index * 4..index * 4 + 4];
            assert_eq!(rgba, &[240, 64, 144, 255]);
            let linear = |byte: u8| {
                let srgb = f32::from(byte) / 255.0;
                if srgb <= 0.04045 {
                    srgb / 12.92
                } else {
                    ((srgb + 0.055) / 1.055).powf(2.4)
                }
            };
            let expected = [linear(rgba[0]), linear(rgba[1]), linear(rgba[2]), 1.0];
            for channel in 0..4 {
                assert!(
                    (actual.pixels[index][channel] - expected[channel]).abs() <= 2e-5,
                    "UHD imported vector at ({x},{y}) channel {channel}: GPU={:?}, CPU={expected:?}",
                    actual.pixels[index]
                );
            }
        }
        eprintln!(
            "ImportedVector UHD production render completed in {:.3} ms ({:.2} MPix/s), queue_submissions={submissions}",
            elapsed.as_secs_f64() * 1000.0,
            3840.0 * 2160.0 / elapsed.as_secs_f64() / 1_000_000.0
        );

        let warm_start = Instant::now();
        let warm_frame =
            render_vector_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| false).unwrap();
        let warm_submissions = svg_test_queue_submission_count();
        let warm = warm_frame.readback_image().unwrap();
        let warm_elapsed = warm_start.elapsed();
        assert_eq!(warm_submissions, 34);
        assert_eq!([warm.width, warm.height], [3840, 2160]);
        let uhd_fingerprint = sample_fingerprint(&actual.pixels, 3840, &uhd_points);
        assert_eq!(
            sample_fingerprint(&warm.pixels, 3840, &uhd_points),
            uhd_fingerprint
        );
        for [x, y] in uhd_points {
            assert_eq!(
                warm.pixels[(y * 3840 + x) as usize],
                actual.pixels[(y * 3840 + x) as usize]
            );
        }
        let mut uhd_sample_ms = vec![
            elapsed.as_secs_f64() * 1000.0,
            warm_elapsed.as_secs_f64() * 1000.0,
        ];
        for _ in 2..5 {
            let started = Instant::now();
            let frame =
                render_vector_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| false).unwrap();
            assert_eq!(svg_test_queue_submission_count(), 34);
            let image = frame.readback_image().unwrap();
            uhd_sample_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(
                sample_fingerprint(&image.pixels, 3840, &uhd_points),
                uhd_fingerprint
            );
        }
        uhd_sample_ms.sort_by(f64::total_cmp);
        eprintln!(
            "ImportedVector UHD five matched render+readback timings ms={uhd_sample_ms:?}, median_ms={}, queue_submissions={submissions}/{warm_submissions}, five-pixel fingerprint={uhd_fingerprint:016x}",
            uhd_sample_ms[2],
        );

        let hd_svg = fixture_with_size(
            1920,
            1080,
            r##"<path fill="#f04090" d="M0 0 H1920 V1080 H0 Z"/>"##,
        );
        let hd_options = resvg::usvg::Options::default();
        let hd_tree = resvg::usvg::Tree::from_data_nested(&hd_svg, &hd_options).unwrap();
        let mut hd_reference = resvg::tiny_skia::Pixmap::new(1920, 1080).unwrap();
        resvg::render(
            &hd_tree,
            resvg::tiny_skia::Transform::identity(),
            &mut hd_reference.as_mut(),
        );
        let hd_warmup =
            render_vector_svg(&hd_svg, Time::new(0, 24).unwrap(), 32, false, &|| false).unwrap();
        assert_eq!(svg_test_queue_submission_count(), 11);
        assert_eq!(hd_warmup.readback_image().unwrap().width, 1920);
        let hd_start = Instant::now();
        let hd_frame =
            render_vector_svg(&hd_svg, Time::new(0, 24).unwrap(), 32, false, &|| false).unwrap();
        let hd_submissions = svg_test_queue_submission_count();
        let hd = hd_frame.readback_image().unwrap();
        let hd_elapsed = hd_start.elapsed();
        assert_eq!(hd_submissions, 11);
        assert_eq!([hd.width, hd.height], [1920, 1080]);
        let hd_points = [[1, 1], [960, 540], [1918, 1078], [11, 1077], [1901, 31]];
        for [x, y] in hd_points {
            let index = (y * 1920 + x) as usize;
            let pixel = &hd_reference.data()[index * 4..index * 4 + 4];
            assert_eq!(pixel, &[240, 64, 144, 255]);
            for (channel, byte) in pixel.iter().enumerate().take(3) {
                let srgb = f32::from(*byte) / 255.0;
                let expected = if srgb <= 0.04045 {
                    srgb / 12.92
                } else {
                    ((srgb + 0.055) / 1.055).powf(2.4)
                };
                assert!((hd.pixels[index][channel] - expected).abs() <= 2e-5);
            }
            assert!((hd.pixels[index][3] - 1.0).abs() <= 2e-5);
        }
        eprintln!(
            "ImportedVector HD render completed in {:.3} ms, queue_submissions={hd_submissions}",
            hd_elapsed.as_secs_f64() * 1000.0
        );

        let hd_warm_start = Instant::now();
        let hd_warm_frame =
            render_vector_svg(&hd_svg, Time::new(0, 24).unwrap(), 32, false, &|| false).unwrap();
        let hd_warm_submissions = svg_test_queue_submission_count();
        let hd_warm = hd_warm_frame.readback_image().unwrap();
        assert_eq!(hd_warm_submissions, 11);
        assert_eq!([hd_warm.width, hd_warm.height], [1920, 1080]);
        let hd_fingerprint = sample_fingerprint(&hd.pixels, 1920, &hd_points);
        assert_eq!(
            sample_fingerprint(&hd_warm.pixels, 1920, &hd_points),
            hd_fingerprint
        );
        for [x, y] in hd_points {
            let index = (y * 1920 + x) as usize;
            assert_eq!(hd_warm.pixels[index], hd.pixels[index]);
        }
        let mut hd_sample_ms = vec![hd_elapsed.as_secs_f64() * 1000.0];
        hd_sample_ms.push(hd_warm_start.elapsed().as_secs_f64() * 1000.0);
        for _ in 2..5 {
            let started = Instant::now();
            let frame = render_vector_svg(&hd_svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
                .unwrap();
            assert_eq!(svg_test_queue_submission_count(), 11);
            let image = frame.readback_image().unwrap();
            hd_sample_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(
                sample_fingerprint(&image.pixels, 1920, &hd_points),
                hd_fingerprint
            );
        }
        hd_sample_ms.sort_by(f64::total_cmp);
        eprintln!(
            "ImportedVector HD five matched render+readback timings ms={hd_sample_ms:?}, median_ms={}, queue_submissions={hd_submissions}/{hd_warm_submissions}, five-pixel fingerprint={hd_fingerprint:016x}",
            hd_sample_ms[2],
        );
    }

    #[test]
    #[ignore = "requires native GPU; verifies partial-batch discard and reservation release"]
    fn imported_vector_paint_batch_cancellation_discards_partial_batch_and_releases_reservation() {
        use crate::document::Time;

        let context = crate::gpu_context::shared().expect("native GPU context");
        let (reserved_before, _, _) = context.transient_usage().unwrap();
        let svg = fixture_with_size(
            3840,
            2160,
            r##"<path fill="#f04090" d="M0 0 H3840 V2160 H0 Z"/>"##,
        );
        let result = render_vector_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| {
            svg_test_paint_tiles_recorded() >= 20
        });
        let error = result
            .err()
            .expect("the render should cancel after four tiles of batch two");
        assert_eq!(error.code, "RENDER_SUPERSEDED");
        // The first sixteen-tile batch was submitted, then four more tiles
        // were encoded but not submitted. Cancellation at tile 21 drops that
        // partial encoder and waits the earlier batch.
        assert_eq!(svg_test_paint_tiles_recorded(), 20);
        assert_eq!(svg_test_queue_submission_count(), 2);

        // Drain the deferred release callback, then prove the reservation is
        // no longer held by this canceled render.
        let fence = context.queue.submit([]);
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(fence),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .expect("canceled render and reservation callback should complete");
        let (reserved_after, _, _) = context.transient_usage().unwrap();
        assert_eq!(reserved_after, reserved_before);

        // Reuse the device and renderer after discarding the encoder.
        let small = fixture_with_size(8, 8, r##"<path fill="#f04090" d="M0 0 H8 V8 H0 Z"/>"##);
        let image = render_vector_svg(&small, Time::new(0, 24).unwrap(), 32, false, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!([image.width, image.height], [8, 8]);
        assert_eq!(svg_test_queue_submission_count(), 3);
        let pixel = image.pixels[4 * 8 + 4];
        assert!(pixel[0] > 0.8 && pixel[3] > 0.99);
    }

    #[test]
    fn outlined_text_profile_keeps_its_1920_by_1080_limit() {
        let svg = fixture_with_size(1921, 2, r##"<path fill="#f00" d="M0 0 H1921 V2 H0 Z"/>"##);
        let error = render_svg_with_profile(
            &svg,
            crate::document::Time::new(0, 24).unwrap(),
            32,
            false,
            &|| false,
            SvgRenderProfile::OutlinedText,
            None,
        )
        .err()
        .expect("outlined text keeps the existing dimension cap");
        assert_eq!(error.code, "GPU_VECTOR_ERROR");
    }

    #[test]
    fn imported_vector_rejects_paths_beyond_the_existing_segment_bound() {
        use std::fmt::Write as _;

        let mut path = String::from("M0 0");
        for index in 0..=MAX_PATH_SEGMENTS {
            let x = (index.wrapping_mul(37) % 23) as u32;
            let y = (index.wrapping_mul(19) % 17) as u32;
            write!(&mut path, " L{x} {y}").unwrap();
        }
        let svg = fixture(&format!(r##"<path fill="#30a060" d="{path}"/>"##));
        let error = vector_svg_geometry_cancelable(&svg, &|| false)
            .expect_err("over-complex vector paths remain explicitly bounded");
        assert!(
            error.message.contains("segment limit"),
            "unexpected refusal: {error}"
        );
    }

    #[test]
    #[ignore = "requires native GPU; verifies valid finite offscreen geometry is transparent"]
    fn imported_vector_fully_offscreen_path_renders_transparent() {
        use crate::document::Time;

        let svg = fixture(r##"<path fill="#f04090" d="M40 30 L52 30 L52 42 L40 42 Z"/>"##);
        let image = render_vector_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!([image.width, image.height], [24, 20]);
        assert!(
            image.pixels.iter().all(|pixel| *pixel == [0.0; 4]),
            "fully offscreen bounded path should leave a transparent frame"
        );

        let enclosing = fixture(r##"<path fill="#f04090" d="M-2 -2 L26 -2 L26 22 L-2 22 Z"/>"##);
        assert_imported_svg_matches_resvg_bytes(
            &enclosing,
            "canvas-enclosing path remains visible after empty-coverage support",
        );
    }

    #[test]
    fn outlined_svg_keeps_document_order_transforms_rules_and_stroke() {
        let svg = fixture(
            r##"<g transform="translate(3 4)" fill="#204080" fill-opacity="0.5"><path fill-rule="evenodd" paint-order="stroke fill" stroke="#ff0000" stroke-width="2" d="M1 1 C4 0 7 0 8 2 L8 8 Z M3 3 L5 3 L5 5 L3 5 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        assert_eq!([geometry.width, geometry.height], [24, 20]);
        assert_eq!(geometry.operations.len(), 2);
        assert!(geometry.total_segments > 9);
        let stroke = expect_paint(&geometry.operations[0]);
        assert_eq!(stroke.kind, SvgPaintKind::Stroke);
        assert_eq!(stroke.rule, SvgFillRule::Winding);
        assert_eq!(stroke.paint.srgb, [255, 0, 0]);
        let fill = expect_paint(&geometry.operations[1]);
        assert_eq!(fill.kind, SvgPaintKind::Fill);
        assert_eq!(fill.rule, SvgFillRule::EvenOdd);
        assert_eq!(fill.paint.srgb, [32, 64, 128]);
        assert!((fill.paint.opacity - 0.5).abs() < 1e-6);
        let bounds = fill.path.compute_tight_bounds().unwrap();
        assert!((bounds.left() - 4.0).abs() < 1e-5);
        // The transformed cubic rises above its start point; the tight bounds
        // must retain that curve extremum while also applying the group offset.
        assert!(bounds.top() > 4.0 && bounds.top() < 5.0);
    }

    #[test]
    fn outlined_svg_accepts_linear_gradients_and_refuses_other_unsupported_objects() {
        let gradient = fixture(
            r##"<defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="20"><stop offset="0" stop-color="#102030"/><stop offset="1" stop-color="#f0c080" stop-opacity="0.6"/></linearGradient></defs><path fill="url(#g)" d="M0 0 L10 0 L10 10 Z"/>"##,
        );
        let parsed = outlined_text_geometry(&gradient).unwrap();
        let paint = &expect_paint(&parsed.operations[0]).paint;
        let Some(SvgGradient::Linear(gradient)) = &paint.gradient else {
            panic!("linear paint server did not produce a linear gradient");
        };
        assert_eq!(gradient.stops.len(), 2);

        let radial = fixture(
            r##"<defs><radialGradient id="g"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></radialGradient></defs><path fill="url(#g)" d="M0 0 L10 0 L10 10 Z"/>"##,
        );
        let parsed_radial = outlined_text_geometry(&radial).unwrap();
        assert!(matches!(
            expect_paint(&parsed_radial.operations[0])
                .paint
                .gradient
                .as_ref(),
            Some(SvgGradient::Radial(_))
        ));

        let focal_radial = fixture(
            r##"<defs><radialGradient id="g" fx="20%" fy="20%"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></radialGradient></defs><path fill="url(#g)" d="M0 0 L10 0 L10 10 Z"/>"##,
        );
        let focal_geometry = outlined_text_geometry(&focal_radial).unwrap();
        let focal_paint = expect_paint(&focal_geometry.operations[0]);
        let Some(SvgGradient::Radial(focal_gradient)) = &focal_paint.paint.gradient else {
            panic!("focal radial gradient was not retained");
        };
        assert_ne!(focal_gradient.radial_mode & 255, 0);

        let image = fixture(
            r#"<image width="2" height="2" href="data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIxIiBoZWlnaHQ9IjEiPjxwYXRoIGQ9Ik0wIDAgTDEgMCIvPjwvc3ZnPg=="/>"#,
        );
        assert!(outlined_text_geometry(&image).is_err());

        let group =
            fixture(r##"<g opacity="0.5"><path fill="#fff" d="M0 0 L10 0 L10 10 Z"/></g>"##);
        let grouped = outlined_text_geometry(&group).unwrap();
        assert_eq!(grouped.max_isolation_depth, 1);
        assert_eq!(grouped.group_canvas_sizes, vec![[14, 14]]);
        assert!(matches!(
            grouped.operations.as_slice(),
            [
                SvgOperation::BeginOpacityGroup {
                    opacity,
                    blend_mode: 0,
                    origin: [-2, -2],
                    size: [14, 14],
                },
                SvgOperation::Paint(_),
                SvgOperation::EndOpacityGroup
            ] if (*opacity - 0.5).abs() < f32::EPSILON
        ));

        let nested = fixture(
            r##"<g opacity="0.7"><g opacity="0.4"><path fill="#fff" d="M0 0 L10 0 L10 10 Z"/></g></g>"##,
        );
        let nested = outlined_text_geometry(&nested).unwrap();
        assert_eq!(nested.max_isolation_depth, 2);

        // resvg reuses the root pixmap's max_bbox for nested groups. The
        // outer layer is clipped to the 24×20 root's right edge (x=72); the
        // nested layer at x=80 is therefore empty even though the outer
        // cropped canvas is 74 pixels wide.
        let nested_past_root_limit = fixture(
            r##"<g opacity="0.7"><path fill="#fff" d="M0 0 L10 0 L10 10 Z"/><g opacity="0.4"><path fill="#f00" d="M80 0 L90 0 L90 10 Z"/></g></g>"##,
        );
        let nested_past_root_limit = outlined_text_geometry(&nested_past_root_limit).unwrap();
        assert_eq!(nested_past_root_limit.max_isolation_depth, 1);
        assert_eq!(nested_past_root_limit.group_canvas_sizes, vec![[74, 14]]);
        assert_eq!(
            nested_past_root_limit
                .operations
                .iter()
                .filter(|operation| matches!(operation, SvgOperation::BeginOpacityGroup { .. }))
                .count(),
            1
        );
        let mut deeply_nested_offscreen = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="20"><g opacity="0.5" transform="translate(100000 0)">"#,
        );
        for _ in 0..66 {
            deeply_nested_offscreen.push_str(r#"<g opacity="0.9">"#);
        }
        deeply_nested_offscreen.push_str(r##"<path fill="#fff" d="M0 0L1 0L1 1Z"/>"##);
        for _ in 0..66 {
            deeply_nested_offscreen.push_str("</g>");
        }
        deeply_nested_offscreen.push_str("</g></svg>");
        assert!(outlined_text_geometry(deeply_nested_offscreen.as_bytes()).is_err());

        let filtered_group = fixture(
            r##"<defs><filter id="f"><feGaussianBlur stdDeviation="1"/></filter></defs><g opacity="0.5" filter="url(#f)"><path fill="#fff" d="M0 0 L10 0 L10 10 Z"/></g>"##,
        );
        assert!(outlined_text_geometry(&filtered_group).is_ok());
    }

    #[test]
    fn outlined_svg_color_matrix_filter_graph_accepts_supported_chains() {
        let two_primitives = fixture(
            r##"<defs><filter id="f"><feColorMatrix type="saturate" values="0.5"/><feColorMatrix type="saturate" values="1.2"/></filter></defs><g filter="url(#f)"><path fill="#f08030" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        assert!(outlined_text_geometry(&two_primitives).is_ok());

        let source_alpha = fixture(
            r##"<defs><filter id="f"><feColorMatrix in="SourceAlpha" type="saturate" values="0.5"/></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.6" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        assert!(outlined_text_geometry(&source_alpha).is_ok());
    }

    #[test]
    fn outlined_svg_component_transfer_operation_builds_four_bounded_luts() {
        let svg = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feComponentTransfer><feFuncR type="linear" slope="1.2" intercept="-0.1"/><feFuncG type="table" tableValues="0 0.2 0.8 1"/><feFuncB type="discrete" tableValues="0 0.25 0.5 1"/><feFuncA type="gamma" amplitude="1.4" exponent="0.65" offset="-0.12"/></feComponentTransfer></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let transfer = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyComponentTransfer {
                    tables,
                    color_space,
                    subregion,
                    ..
                } => Some((tables, color_space, subregion)),
                _ => None,
            });
        let (tables, color_space, subregion) = transfer.expect("component-transfer operation");
        assert_eq!(*color_space & 1, 0, "filter requests sRGB");
        assert!(subregion[2] > 0 && subregion[3] > 0);
        assert_eq!(tables[0], 0, "linear channel clamps its low endpoint");
        assert_eq!(tables[255], 255, "linear channel clamps its high endpoint");
        assert_eq!(tables[256 + 255], 255, "table channel preserves endpoint");
        assert_eq!(
            tables[512 + 255],
            255,
            "discrete channel selects final entry"
        );
        assert!(
            tables[768] < tables[768 + 255],
            "gamma channel increases alpha"
        );
    }

    #[test]
    fn outlined_svg_component_transfer_accepts_source_alpha_and_multiple_primitives() {
        let source_alpha = fixture(
            r##"<defs><filter id="f"><feComponentTransfer in="SourceAlpha"><feFuncA type="linear" slope="0.5"/></feComponentTransfer></filter></defs><g filter="url(#f)"><path fill="#f08030" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        let source_alpha_geometry = outlined_text_geometry(&source_alpha).unwrap();
        assert!(source_alpha_geometry
            .operations
            .iter()
            .any(|operation| matches!(
                operation,
                SvgOperation::ApplyComponentTransfer {
                    input: SvgFilterInput::SourceAlpha,
                    ..
                }
            )));

        let multiple = fixture(
            r##"<defs><filter id="f"><feComponentTransfer><feFuncR type="linear" slope="0.5"/></feComponentTransfer><feComponentTransfer><feFuncG type="linear" slope="0.5"/></feComponentTransfer></filter></defs><g filter="url(#f)"><path fill="#f08030" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        let multiple_geometry = outlined_text_geometry(&multiple).unwrap();
        assert_eq!(
            multiple_geometry
                .operations
                .iter()
                .filter(|operation| matches!(
                    operation,
                    SvgOperation::ApplyComponentTransfer { .. }
                ))
                .count(),
            2
        );
    }

    #[test]
    fn outlined_svg_filter_graph_refuses_more_than_its_primitive_bound() {
        let primitives = (0..=MAX_FILTER_GRAPH_PRIMITIVES)
            .map(|_| "<feComponentTransfer><feFuncR type=\"identity\"/></feComponentTransfer>")
            .collect::<String>();
        let svg = fixture(&format!(
            "<defs><filter id=\"f\">{primitives}</filter></defs><g filter=\"url(#f)\"><path fill=\"#f08030\" d=\"M1 1 H20 V18 H1 Z\"/></g>"
        ));
        assert!(outlined_text_geometry(&svg).is_err());
    }

    #[test]
    fn outlined_svg_filter_graph_resolves_latest_names_and_unknown_fallback() {
        let svg = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feComponentTransfer result="stage"><feFuncR type="linear" slope="0.8"/></feComponentTransfer><feColorMatrix in="stage" result="stage" color-interpolation-filters="linearRGB" type="saturate" values="0.4"/><feComponentTransfer in="stage"><feFuncG type="linear" slope="0.7"/></feComponentTransfer><feColorMatrix in="missing" type="hueRotate" values="23"/></filter></defs><g filter="url(#f)"><path fill="#f08030" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let filter_ops = geometry
            .operations
            .iter()
            .filter_map(|operation| match operation {
                SvgOperation::ApplyColorMatrix {
                    input,
                    input_is_linear,
                    result_slot,
                    ..
                }
                | SvgOperation::ApplyComponentTransfer {
                    input,
                    input_is_linear,
                    result_slot,
                    ..
                } => Some((*input, *input_is_linear, *result_slot)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            filter_ops,
            vec![
                (SvgFilterInput::SourceGraphic, false, 0),
                (SvgFilterInput::Result(0), false, 1),
                (SvgFilterInput::Result(1), true, 2),
                (SvgFilterInput::Result(2), false, 3),
            ]
        );
    }

    #[test]
    fn outlined_svg_filter_graph_builds_blend_composite_and_ordered_merge_ops() {
        let svg = fixture(
            r##"<defs><filter id="f"><feComponentTransfer result="stage"><feFuncR type="linear" slope="0.8"/></feComponentTransfer><feBlend in="stage" in2="SourceAlpha" mode="screen" result="blended"/><feComposite in="blended" in2="stage" operator="arithmetic" k1="0.2" k2="0.3" k3="0.4" k4="0.05" result="composed"/><feMerge><feMergeNode in="composed"/><feMergeNode in="SourceAlpha"/></feMerge></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.7" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let composites = geometry
            .operations
            .iter()
            .filter_map(|operation| match operation {
                SvgOperation::ApplyByteComposite {
                    input1,
                    input2,
                    mode,
                    arithmetic,
                    result_slot,
                    ..
                } => Some((*input1, *input2, *mode, *arithmetic, *result_slot)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(composites.len(), 2);
        assert_eq!(composites[0].0, SvgFilterInput::Result(0));
        assert_eq!(composites[0].1, SvgFilterInput::SourceAlpha);
        assert_eq!(composites[0].2, 6);
        assert_eq!(composites[1].2, 7);
        assert_eq!(composites[1].4, 2);
        assert_eq!(composites[1].3, [0.2, 0.3, 0.4, 0.05]);
        let merge = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyByteMerge {
                    inputs,
                    result_slot,
                    ..
                } => Some((inputs, result_slot)),
                _ => None,
            });
        let (inputs, result_slot) = merge.expect("ordered merge operation");
        assert_eq!(*result_slot, 3);
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[0].0, SvgFilterInput::Result(2));
        assert_eq!(inputs[1].0, SvgFilterInput::SourceAlpha);
    }

    #[test]
    fn outlined_svg_gaussian_box_blur_geometry_matches_pinned_kernel_plan() {
        let svg = fixture(
            r##"<defs><filter id="f"><feGaussianBlur in="SourceAlpha" stdDeviation="2.4 3.1" result="blurred"/></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.6" d="M7 5 H16 V14 H7 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let blur = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyGaussianBoxBlur {
                    input,
                    radii,
                    subregion,
                    ..
                } => Some((*input, *radii, *subregion)),
                _ => None,
            });
        let (input, radii, subregion) = blur.expect("GPU Gaussian box operation");
        assert_eq!(input, SvgFilterInput::SourceAlpha);
        assert_eq!(radii, gaussian_box_radii(2.4, 3.1).unwrap());
        assert!(subregion[2] > 0 && subregion[3] > 0);

        let anisotropic = fixture(
            r##"<defs><filter id="f"><feGaussianBlur stdDeviation="0 2"/></filter></defs><g filter="url(#f)"><path fill="#fff" d="M2 2 H8 V8 H2 Z"/></g>"##,
        );
        let anisotropic = outlined_text_geometry(&anisotropic).unwrap();
        assert!(anisotropic.operations.iter().any(|operation| matches!(
            operation,
            SvgOperation::ApplyGaussianBoxBlur { radii, .. }
                if radii.iter().all(|radius| radius[0] == 0) && radii.iter().any(|radius| radius[1] > 0)
        )));
    }

    #[test]
    fn outlined_svg_drop_shadow_expands_to_gpu_blur_and_composite() {
        let svg = fixture(
            r##"<defs><filter id="f"><feDropShadow dx="-2.5" dy="3" stdDeviation="2.2 3.4" flood-color="#123456" flood-opacity="0.7"/></filter></defs><g transform="scale(1.5)" filter="url(#f)"><path fill="#f08030" fill-opacity="0.62" d="M5 4 H15 V13 H5 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let blur = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyGaussianBoxBlur { result_slot, .. } => Some(*result_slot),
                _ => None,
            });
        let shadow = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyDropShadowComposite {
                    offset,
                    color,
                    result_slot,
                    ..
                } => Some((*offset, *color, *result_slot)),
                _ => None,
            });
        assert_eq!(blur, Some(0));
        assert_eq!(shadow, Some(([-3, 4], [18, 52, 86, 179], 0)));
    }

    #[test]
    fn outlined_svg_morphology_builds_pinned_windows_and_bounds_work() {
        let svg = fixture(
            r##"<defs><filter id="f" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="1" y="2" width="21" height="16"><feMorphology operator="erode" radius="1.4 2.1" x="3" y="4" width="15" height="11"/></filter></defs><g transform="scale(1.5 0.75)" filter="url(#f)"><path fill="#e08030" fill-opacity="0.63" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let morphology = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyMorphology {
                    window,
                    mode,
                    color_space,
                    subregion,
                    ..
                } => Some((*window, *mode, *color_space, *subregion)),
                _ => None,
            })
            .expect("GPU morphology operation");
        assert_eq!(morphology.0, [6, 4, 3, 2]);
        assert_eq!(morphology.1, 1);
        assert!(morphology.2 & 16 == 0);
        assert!(morphology.3[2] > 0 && morphology.3[3] > 0);

        let zero_radius = fixture(
            r##"<defs><filter id="f"><feMorphology radius="0 1"/></filter></defs><g filter="url(#f)"><path fill="#fff" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        let normalized_zero_radius = outlined_text_geometry(&zero_radius).unwrap();
        assert!(normalized_zero_radius
            .operations
            .iter()
            .any(|operation| matches!(
                operation,
                SvgOperation::ApplyMorphology { window, color_space, .. }
                    if *window == [2, 2, 1, 1] && color_space & 16 == 0
            )));

        let oversized = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080"><defs><filter id="f"><feMorphology radius="1000"/></filter></defs><g filter="url(#f)"><path fill="#fff" d="M0 0 H1920 V1080 H0 Z"/></g></svg>"##;
        assert!(outlined_text_geometry(oversized)
            .unwrap_err()
            .to_string()
            .contains("morphology exceeds its bounded sample-work budget"));
    }

    #[test]
    fn outlined_svg_convolution_prepares_bounded_pinned_kernel() {
        let svg = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feConvolveMatrix in="SourceAlpha" order="3 2" kernelMatrix="0 1 0 1 4 1" divisor="7" bias="0.02" targetX="1" targetY="0" edgeMode="wrap" preserveAlpha="true"/></filter></defs><g filter="url(#f)"><path fill="#e08030" fill-opacity="0.63" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let operation = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyConvolveMatrix {
                    kernel,
                    edge_mode,
                    preserve_alpha,
                    source_alpha,
                    target_is_linear,
                    coefficients,
                    divisor,
                    bias,
                    ..
                } => Some((
                    *kernel,
                    *edge_mode,
                    *preserve_alpha,
                    *source_alpha,
                    *target_is_linear,
                    coefficients.clone(),
                    *divisor,
                    *bias,
                )),
                _ => None,
            });
        let Some((kernel, edge, preserve_alpha, source_alpha, linear, coefficients, divisor, bias)) =
            operation
        else {
            panic!("GPU convolution operation");
        };
        assert_eq!(kernel, [3, 2, 1, 0]);
        assert_eq!(edge, 2);
        assert!(preserve_alpha && source_alpha && linear);
        assert_eq!(coefficients, vec![0.0, 1.0, 0.0, 1.0, 4.0, 1.0]);
        assert_eq!(divisor, 7.0);
        assert_eq!(bias, 0.02);

        let wide = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080"><defs><filter id="f"><feConvolveMatrix order="17" kernelMatrix="{}"/></filter></defs><g filter="url(#f)"><path fill="#fff" d="M0 0 H1920 V1080 H0 Z"/></g></svg>"##,
            std::iter::repeat_n("1", 17 * 17)
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert!(outlined_text_geometry(wide.as_bytes())
            .unwrap_err()
            .to_string()
            .contains("convolution exceeds its bounded sample-work budget"));
    }

    #[test]
    #[ignore = "requires native GPU; compares displacement-map bytes with pinned resvg"]
    fn outlined_svg_displacement_map_matches_resvg_bytes() {
        let selectors = fixture(
            r##"<defs><filter id="f"><feDisplacementMap in="SourceGraphic" in2="SourceGraphic" scale="7.25" xChannelSelector="R" yChannelSelector="B"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.53" d="M2 2 H15 V14 H2 Z"/><path fill="#2080e0" fill-opacity="0.37" d="M9 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&selectors, "red/blue displacement selectors");

        let named_linear = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feColorMatrix in="SourceGraphic" type="saturate" values="0.35" result="map"/><feDisplacementMap in="SourceGraphic" in2="map" scale="5.5" xChannelSelector="G" yChannelSelector="R"/></filter></defs><g transform="scale(1.5 0.75)" filter="url(#f)"><path fill="#40d080" fill-opacity="0.67" d="M1 1 H20 V18 H1 Z"/><path fill="#d03090" fill-opacity="0.42" d="M6 3 C19 1 21 17 7 17 Z"/></g>"##,
        );
        use crate::document::Time;
        trace_displacement_at([8, 6]);
        let _ = render_vector_svg(&named_linear, Time::new(0, 24).unwrap(), 32, false, &|| {
            false
        })
        .unwrap()
        .readback_image()
        .unwrap();
        if let Some(trace) = take_displacement_trace() {
            eprintln!(
                "SVG_DISPLACEMENT_TRACE map_raw={:#010x} map_converted={:#010x} offset=({}, {}) source_raw={:#010x} source_converted={:#010x} output={:#010x} inside={}",
                trace[0],
                trace[1],
                f32::from_bits(trace[2]),
                f32::from_bits(trace[3]),
                trace[4],
                trace[5],
                trace[6],
                trace[7]
            );
        }
        assert_gpu_matches_resvg_bytes(&named_linear, "named linearRGB displacement input");

        let alpha = fixture(
            r##"<defs><filter id="f"><feDisplacementMap in="SourceGraphic" in2="SourceAlpha" scale="9" xChannelSelector="A" yChannelSelector="R"/></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.61" d="M2 2 H20 V17 H2 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&alpha, "SourceAlpha displacement map");
    }

    #[test]
    #[ignore = "requires native GPU; compares turbulence bytes with pinned resvg"]
    fn outlined_svg_turbulence_matches_resvg_bytes() {
        let turbulence = fixture(
            r##"<defs><filter id="f"><feTurbulence baseFrequency="0.08 0.11" numOctaves="2" seed="7" type="turbulence"/></filter></defs><rect x="1" y="1" width="21" height="17" filter="url(#f)"/>"##,
        );
        use crate::document::Time;
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data_nested(&turbulence, &options).unwrap();
        let output_size = tree.size().to_int_size();
        let mismatch = [
            46usize % output_size.width() as usize,
            46usize / output_size.width() as usize,
        ];
        let geometry = outlined_text_geometry(&turbulence).unwrap();
        let mut group_origins = Vec::new();
        let mut turbulence_parameters = None;
        for operation in &geometry.operations {
            match operation {
                SvgOperation::BeginOpacityGroup { origin, .. } => group_origins.push(*origin),
                SvgOperation::EndOpacityGroup => {
                    group_origins.pop();
                }
                SvgOperation::ApplyTurbulence {
                    values,
                    offsets,
                    config,
                    subregion,
                    ..
                } => {
                    turbulence_parameters = Some((
                        *values,
                        *offsets,
                        *config,
                        *subregion,
                        group_origins.last().copied(),
                    ));
                    break;
                }
                _ => {}
            }
        }
        eprintln!(
            "SVG_TURBULENCE_CPU_META output={}x{} mismatch={:?} operation={:?}",
            output_size.width(),
            output_size.height(),
            mismatch,
            turbulence_parameters
        );
        if let Some((values, offsets, config, subregion, group_origin)) = turbulence_parameters {
            let origin = group_origin.unwrap_or([0, 0]);
            let local_x = i32::try_from(mismatch[0]).unwrap() - origin[0];
            let local_y = i32::try_from(mismatch[1]).unwrap() - origin[1];
            if local_x >= 0 && local_y >= 0 {
                let trace = pinned_turbulence_cpu_trace(
                    7,
                    values,
                    offsets,
                    config,
                    local_x as u32,
                    local_y as u32,
                );
                eprintln!(
                    "SVG_TURBULENCE_CPU_TRACE group_origin={origin:?} local=({local_x},{local_y}) subregion={subregion:?} octave_contributions={:?} total={:?} f32={:?} bytes={:?}",
                    trace.3, trace.0, trace.1, trace.2
                );
            }
        }
        // This fixture is 24px wide, so flattened pixel 46 is (22, 1).
        trace_turbulence_at([22, 1]);
        let _ = render_vector_svg(&turbulence, Time::new(0, 24).unwrap(), 32, false, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        if let Some(trace) = take_turbulence_trace() {
            eprintln!(
                "SVG_TURBULENCE_TRACE samples={:?} raw={:#010x} premultiplied={:#010x} final={:#010x} octave_contributions={:?}",
                trace[..4]
                    .iter()
                    .map(|value| f32::from_bits(*value))
                    .collect::<Vec<_>>(),
                trace[4],
                trace[5],
                trace[6],
                trace[7..15]
                    .iter()
                    .map(|value| f32::from_bits(*value))
                    .collect::<Vec<_>>()
            );
        }
        assert_gpu_matches_resvg_bytes(&turbulence, "turbulence noise octaves");

        let stitch = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feTurbulence baseFrequency="0.07 0.09" numOctaves="1" seed="13" type="fractalNoise" stitchTiles="stitch"/></filter></defs><rect x="2" y="1" width="19" height="18" filter="url(#f)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&stitch, "stitched linearRGB fractal noise");
    }

    #[test]
    #[ignore = "requires native GPU; compares tile filtering bytes with pinned resvg"]
    fn outlined_svg_tile_matches_resvg_bytes() {
        let named_crop = fixture(
            r##"<defs><filter id="f" x="-20%" y="-20%" width="140%" height="140%"><feTurbulence baseFrequency="0.13 0.19" numOctaves="1" seed="5" result="patch" x="20%" y="20%" width="35%" height="30%"/><feTile in="patch"/></filter></defs><rect x="2" y="1" width="21" height="18" filter="url(#f)"/>"##,
        );
        let geometry = outlined_text_geometry(&named_crop).unwrap();
        for operation in &geometry.operations {
            if matches!(operation, SvgOperation::ApplyByteComposite { mode: 22, .. }) {
                eprintln!("SVG_TILE_OP {operation:?}");
            }
        }
        assert_gpu_matches_resvg_bytes(&named_crop, "named cropped tile input");

        let source_alpha = fixture(
            r##"<defs><filter id="f"><feTile in="SourceAlpha"/></filter></defs><path fill="#e04080" fill-opacity="0.53" d="M3 2 H15 V13 H3 Z" filter="url(#f)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&source_alpha, "SourceAlpha tile input");
    }

    #[test]
    #[ignore = "requires native GPU; compares distant lighting bytes with pinned resvg"]
    fn outlined_svg_distant_lighting_matches_resvg_bytes() {
        let diffuse = fixture(
            r##"<defs><filter id="f"><feDiffuseLighting in="SourceAlpha" surfaceScale="5.5" diffuseConstant="1.2" lighting-color="#e08030"><feDistantLight azimuth="45" elevation="55"/></feDiffuseLighting></filter></defs><path d="M3 2 H18 V15 H3 Z" fill="#fff" fill-opacity="0.67" filter="url(#f)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&diffuse, "distant diffuse lighting from SourceAlpha");

        let specular = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feSpecularLighting in="SourceAlpha" surfaceScale="4" specularConstant="0.8" specularExponent="7" lighting-color="#80d0f0"><feDistantLight azimuth="120" elevation="35"/></feSpecularLighting></filter></defs><path d="M4 3 H19 V16 H4 Z" fill="#f08030" fill-opacity="0.59" filter="url(#f)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&specular, "linearRGB distant specular lighting");

        let point = fixture(
            r##"<defs><filter id="f"><feDiffuseLighting in="SourceAlpha" surfaceScale="3.2" diffuseConstant="0.9" lighting-color="#60c0e0"><fePointLight x="6" y="4" z="15"/></feDiffuseLighting></filter></defs><g transform="scale(1.25 0.8)" filter="url(#f)"><path d="M3 2 H18 V15 H3 Z" fill="#fff" fill-opacity="0.67"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&point, "transformed point diffuse lighting");

        let spot = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feSpecularLighting in="SourceAlpha" surfaceScale="4" specularConstant="0.7" specularExponent="4" lighting-color="#d080f0"><feSpotLight x="15" y="3" z="18" pointsAtX="9" pointsAtY="15" pointsAtZ="0" specularExponent="2" limitingConeAngle="52"/></feSpecularLighting></filter></defs><g transform="translate(1 0)" filter="url(#f)"><path d="M4 3 H19 V16 H4 Z" fill="#fff" fill-opacity="0.59"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&spot, "spot specular cone lighting");
    }

    #[test]
    #[ignore = "requires native GPU; compares chained filter graphs with pinned resvg"]
    fn outlined_svg_multiple_filter_graphs_match_resvg_bytes() {
        let chained = fixture(
            r##"<defs><filter id="blur"><feGaussianBlur stdDeviation="0.8 1.1"/></filter><filter id="color"><feColorMatrix type="saturate" values="0.4"/></filter></defs><g filter="url(#blur) url(#color)"><path fill="#e04080" fill-opacity="0.53" d="M3 2 H17 V14 H3 Z"/><path fill="#2080e0" fill-opacity="0.37" d="M9 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&chained, "two sequential URL filters");

        let masked_chain = fixture(
            r##"<defs><filter id="blur"><feGaussianBlur stdDeviation="0.7"/></filter><filter id="color"><feColorMatrix type="saturate" values="0.25"/></filter><mask id="m"><g filter="url(#blur) url(#color)"><path fill="#fff" fill-opacity="0.7" d="M3 2 H18 V15 H3 Z"/></g></mask></defs><rect x="1" y="1" width="22" height="18" fill="#d08040" mask="url(#m)"/>"##,
        );
        let masked_single = fixture(
            r##"<defs><filter id="blur"><feGaussianBlur stdDeviation="0.7"/></filter><mask id="m"><g filter="url(#blur)"><path fill="#fff" fill-opacity="0.7" d="M3 2 H18 V15 H3 Z"/></g></mask></defs><rect x="1" y="1" width="22" height="18" fill="#d08040" mask="url(#m)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&masked_single, "one URL filter inside a mask");
        trace_geometry_operations(&masked_chain);
        assert_gpu_matches_resvg_bytes(&masked_chain, "sequential URL filters inside a mask");
    }

    #[test]
    #[ignore = "requires native GPU; compares convolution byte operations with pinned resvg"]
    fn outlined_svg_convolution_matches_resvg_bytes() {
        let duplicate = fixture(
            r##"<defs><filter id="f"><feConvolveMatrix order="3" kernelMatrix="0 1 0 1 4 1 0 1 0" divisor="8"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.53" d="M3 3 H17 V15 H3 Z"/><path fill="#2080e0" fill-opacity="0.37" d="M8 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&duplicate, "duplicate-edge translucent convolution");

        let none = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feConvolveMatrix in="SourceAlpha" order="2 3" kernelMatrix="1 -1 0 0 1 0" divisor="1" bias="0.04" edgeMode="none" targetX="0" targetY="2" preserveAlpha="true"/></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.61" d="M2 2 H20 V17 H2 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&none, "none-edge SourceAlpha preserve-alpha convolution");

        let wrap_chain = fixture(
            r##"<defs><filter id="f"><feConvolveMatrix order="3 2" kernelMatrix="1 0 -1 0 2 0" divisor="2" edgeMode="wrap" targetX="2" targetY="0" result="edge"/><feConvolveMatrix in="edge" order="2" kernelMatrix="0 1 1 0" edgeMode="wrap"/></filter></defs><g filter="url(#f)"><path fill="#40d080" fill-opacity="0.67" d="M1 1 H22 V18 H1 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&wrap_chain, "wrap-edge named convolution chain");
    }

    #[test]
    #[ignore = "requires native GPU; compares morphology byte operations with pinned resvg"]
    fn outlined_svg_morphology_matches_resvg_bytes() {
        let dilate = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feMorphology operator="dilate" radius="0.7 1.2"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.53" d="M3.2 2.7 H14.5 V11.8 H3.2 Z"/><path fill="#2080e0" fill-opacity="0.37" d="M8 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&dilate, "dilate with fractional radii and overlaps");

        let erode = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feMorphology operator="erode" radius="1.4 2.1"/></filter></defs><g filter="url(#f)"><path fill="#40d080" fill-opacity="0.67" d="M1.2 1.8 H22.4 V18.2 H1.2 Z"/><path fill="#d03090" fill-opacity="0.42" d="M6 3 C19 1 21 17 7 17 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&erode, "erode with odd radii and translucent overlap");

        let scaled_source_alpha = fixture(
            r##"<defs><filter id="f" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="1" y="1" width="21" height="18" color-interpolation-filters="linearRGB"><feMorphology in="SourceAlpha" operator="dilate" radius="1.25 0.75" x="3" y="2" width="16" height="13" result="expanded"/><feMorphology in="expanded" operator="erode" radius="0.8 1.1"/></filter></defs><g transform="scale(1.5 0.75)" filter="url(#f)"><path fill="#f08030" fill-opacity="0.61" d="M2 2 H18 V16 H2 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &scaled_source_alpha,
            "scaled SourceAlpha morphology chain and primitive crops",
        );

        let zero_axis = fixture(
            r##"<defs><filter id="f"><feMorphology operator="dilate" radius="0 1.5"/></filter></defs><g filter="url(#f)"><path fill="#f08030" d="M1 1 H22 V18 H1 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &zero_axis,
            "usvg normalizes one zero radius before morphology",
        );
    }

    #[test]
    #[ignore = "requires native GPU; checks bounded tails of a wide sparse IIR impulse"]
    fn outlined_svg_gaussian_iir_wide_sparse_impulse_matches_resvg_bytes() {
        let sparse_wide = fixture_with_size(
            1920,
            1,
            r##"<defs><filter id="iir"><feGaussianBlur stdDeviation="0.35 0"/></filter></defs><g filter="url(#iir)"><rect x="0" y="0" width="1" height="1" fill="#ffffff"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &sparse_wide,
            "wide sparse IIR impulse includes subnormal-tail byte bounds",
        );
    }

    #[test]
    #[ignore = "requires native GPU; profiles bounded Pair64 IIR at HD and UHD"]
    fn outlined_svg_iir_hd_uhd_three_sample_performance_probe() {
        use crate::document::Time;
        use std::time::Instant;

        for (width, height) in [(1920u32, 1080u32), (3840u32, 2160u32)] {
            let svg = fixture_with_size(
                width,
                height,
                &format!(
                    r##"<defs><filter id="iir" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="0.35 0.35"/></filter></defs><g filter="url(#iir)"><rect x="0" y="0" width="{width}" height="{height}" fill="#40c080"/></g>"##
                ),
            );
            let geometry = vector_svg_geometry_cancelable(&svg, &|| false).unwrap();
            let max_group_pixels = geometry
                .group_canvas_sizes
                .iter()
                .map(|size| u64::from(size[0]) * u64::from(size[1]))
                .max()
                .unwrap_or(0);
            let pair64_scratch_upper_bytes = max_group_pixels * 16;
            let context = crate::gpu_context::shared().expect("native GPU context");
            assert!(
                pair64_scratch_upper_bytes
                    <= context.device.limits().max_storage_buffer_binding_size
            );

            let options = resvg::usvg::Options::default();
            let tree = resvg::usvg::Tree::from_data_nested(&svg, &options).unwrap();
            let size = tree.size().to_int_size();
            let mut reference = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::identity(),
                &mut reference.as_mut(),
            );
            let points = [
                [1, 1],
                [width / 2, height / 2],
                [width - 2, height - 2],
                [width / 4, height * 3 / 4],
                [width * 3 / 4, height / 4],
            ];
            let expected_pixel = |[x, y]: [u32; 2]| {
                let offset = (y as usize * width as usize + x as usize) * 4;
                let rgba = &reference.data()[offset..offset + 4];
                let alpha_byte = u32::from(rgba[3]);
                if alpha_byte == 0 {
                    return [0.0; 4];
                }
                let alpha = alpha_byte as f32 / 255.0;
                let linear = |channel: u8| {
                    let straight = ((u32::from(channel) * 255 + alpha_byte / 2) / alpha_byte)
                        .min(255) as f32
                        / 255.0;
                    let value = if straight <= 0.04045 {
                        straight / 12.92
                    } else {
                        ((straight + 0.055) / 1.055).powf(2.4)
                    };
                    value * alpha
                };
                [linear(rgba[0]), linear(rgba[1]), linear(rgba[2]), alpha]
            };
            let verify_samples = |pixels: &[[f32; 4]]| {
                for point in points {
                    let index = (point[1] * width + point[0]) as usize;
                    let expected = expected_pixel(point);
                    for channel in 0..4 {
                        assert!(
                            (pixels[index][channel] - expected[channel]).abs() <= 2e-5,
                            "Pair64 IIR {width}x{height} mismatch at {point:?} channel {channel}: GPU={:?}, Resvg={expected:?}",
                            pixels[index],
                        );
                    }
                }
            };
            let render_readback = || {
                let started = Instant::now();
                let frame =
                    render_vector_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
                        .unwrap();
                let submissions = svg_test_queue_submission_count();
                let image = frame.readback_image().unwrap();
                (started.elapsed(), submissions, image)
            };

            let (warmup_elapsed, warmup_submissions, warmup) = render_readback();
            assert_eq!([warmup.width, warmup.height], [width, height]);
            verify_samples(&warmup.pixels);
            let mut samples_ms = Vec::with_capacity(3);
            let mut submission_counts = Vec::with_capacity(3);
            for _ in 0..3 {
                let (elapsed, submissions, image) = render_readback();
                assert_eq!([image.width, image.height], [width, height]);
                verify_samples(&image.pixels);
                samples_ms.push(elapsed.as_secs_f64() * 1000.0);
                submission_counts.push(submissions);
            }
            samples_ms.sort_by(f64::total_cmp);
            eprintln!(
                "SVG_PAIR64_IIR_PERF dims={width}x{height} warmup_render_readback_ms={:.3} measured_render_readback_ms={samples_ms:?} median_ms={:.3} warmup_queue_submissions={warmup_submissions} measured_queue_submissions={submission_counts:?} max_group_pixels={max_group_pixels} pair64_scratch_upper_bytes={pair64_scratch_upper_bytes} verified_samples={points:?}",
                warmup_elapsed.as_secs_f64() * 1000.0,
                samples_ms[1],
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; isolates small anisotropic IIR parity"]
    fn outlined_svg_gaussian_iir_anisotropic_matches_resvg_bytes() {
        let source = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="0.8 1.35"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.53" d="M3.2 2.7 H19.5 V16.8 H3.2 Z"/><path fill="#2080e0" fill-opacity="0.31" d="M8 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&source, "small anisotropic IIR Gaussian blur isolated");
    }

    #[test]
    #[ignore = "requires native GPU; isolates horizontal-only small-sigma IIR parity"]
    fn outlined_svg_gaussian_iir_horizontal_only_matches_resvg_bytes() {
        let source = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="0.35 0"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.53" d="M3.2 2.7 H19.5 V16.8 H3.2 Z"/><path fill="#2080e0" fill-opacity="0.31" d="M8 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&source, "small-sigma horizontal-only IIR blur isolated");
    }

    #[test]
    #[ignore = "requires native GPU; validates exact Pair64 product reuse across mixed long runs"]
    fn outlined_svg_gaussian_iir_pair64_reuse_mixed_runs_matches_resvg_bytes() {
        let source = fixture_with_size(
            256,
            64,
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="0.35 0.55"/></filter></defs><g filter="url(#f)"><rect fill="#d04090" x="0" y="0" width="256" height="64"/><rect fill="#2080e0" x="48" y="8" width="160" height="48"/><path fill="#f0c020" d="M21 11 C73 2 96 59 142 37 S218 6 239 55 L190 61 Z"/><path fill="#30d080" d="M0 32 H256 V34 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &source,
            "Pair64 product cache on constant runs and mixed transitions",
        );
    }

    #[test]
    #[ignore = "requires native GPU; bounds exact Pair64 cache overhead on alternating inputs"]
    fn outlined_svg_gaussian_iir_pair64_reuse_alternating_input_matches_resvg_bytes() {
        let mut squares = [String::new(), String::new()];
        for y in 0..64 {
            for x in 0..128 {
                let parity = (x + y) & 1;
                squares[parity].push_str(&format!("M{x} {y}h1v1h-1Z"));
            }
        }
        let body = format!(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="0.35 0.55"/></filter></defs><g filter="url(#f)"><path fill="#e02040" d="{}"/><path fill="#2050f0" d="{}"/></g>"##,
            squares[0], squares[1],
        );
        let source = fixture_with_size(128, 64, &body);
        let started = Instant::now();
        assert_gpu_matches_resvg_bytes(&source, "Pair64 product cache on alternating pixel inputs");
        eprintln!(
            "SVG_PAIR64_ALTERNATING_CACHE elapsed_ms={:.3} dimensions=128x64 strict_parity=true",
            started.elapsed().as_secs_f64() * 1000.0,
        );
    }

    #[test]
    #[ignore = "requires native GPU; compares blur bytes with pinned resvg"]
    fn outlined_svg_gaussian_box_blur_matches_resvg_bytes() {
        let impulse = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="2.3 3.2"/></filter></defs><g filter="url(#f)"><path fill="#fff" d="M11 9 H12 V10 H11 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&impulse, "anisotropic Gaussian impulse with expanded crop");

        let threshold = fixture(
            r##"<defs><filter id="f"><feGaussianBlur stdDeviation="2"/></filter></defs><g filter="url(#f)"><path fill="#fff" d="M11 9 H12 V10 H11 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&threshold, "Gaussian box threshold impulse");

        let one_axis = fixture(
            r##"<defs><filter id="f"><feGaussianBlur stdDeviation="0 2.3"/></filter></defs><g filter="url(#f)"><path fill="#40d080" fill-opacity="0.57" d="M7 4 H18 V16 H7 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&one_axis, "one-axis Gaussian box blur");

        let small_sigma = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="0.8 1.35"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.53" d="M3.2 2.7 H19.5 V16.8 H3.2 Z"/><path fill="#2080e0" fill-opacity="0.31" d="M8 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&small_sigma, "small anisotropic IIR Gaussian blur");

        let horizontal_iir_only = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="0.35 0"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.53" d="M3.2 2.7 H19.5 V16.8 H3.2 Z"/><path fill="#2080e0" fill-opacity="0.31" d="M8 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &horizontal_iir_only,
            "small-sigma horizontal-only IIR blur",
        );

        let vertical_iir_only = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="0 0.35"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.53" d="M3.2 2.7 H19.5 V16.8 H3.2 Z"/><path fill="#2080e0" fill-opacity="0.31" d="M8 4 C20 3 21 16 9 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&vertical_iir_only, "small-sigma vertical-only IIR blur");

        let iir_shadow = fixture(
            r##"<defs><filter id="f"><feDropShadow dx="2" dy="-1" stdDeviation="0.9 1.4" flood-color="#8040c0" flood-opacity="0.61"/></filter></defs><g filter="url(#f)"><path fill="#50d090" fill-opacity="0.68" d="M4 3 H17 V15 H4 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&iir_shadow, "small-sigma IIR drop shadow");

        let translucent = fixture(
            r##"<defs><filter id="f"><feGaussianBlur in="SourceAlpha" stdDeviation="3 2"/></filter></defs><g filter="url(#f)"><path fill="#e03090" fill-opacity="0.41" d="M2.2 3.1 H18.7 V15.9 H2.2 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&translucent, "translucent SourceAlpha blur");

        let shadow = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feDropShadow dx="-1.5" dy="2" stdDeviation="2.5 3.1" flood-color="#1648ac" flood-opacity="0.67"/></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.59" d="M5 4 H18 V15 H5 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &shadow,
            "drop shadow with negative offset and translucent source",
        );
    }

    #[test]
    fn outlined_svg_filter_offset_tracks_signed_pixels_and_inherited_region() {
        let svg = fixture(
            r##"<defs><filter id="f" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="1" y="1" width="22" height="18"><feComponentTransfer x="3" y="3" width="14" height="12" result="cropped"><feFuncA type="linear" slope="0.8"/></feComponentTransfer><feOffset in="cropped" dx="-2" dy="3"/></filter></defs><g filter="url(#f)" transform="scale(1.5)"><path fill="#f08030" fill-opacity="0.7" d="M1 1 H20 V18 H1 Z"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let prior_region = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyComponentTransfer { subregion, .. } => Some(*subregion),
                _ => None,
            })
            .expect("cropped predecessor region");
        let offset = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::ApplyByteOffset {
                    input,
                    offset,
                    input_region,
                    result_slot,
                    ..
                } => Some((*input, *offset, *input_region, *result_slot)),
                _ => None,
            });
        let (input, delta, region, result_slot) = offset.expect("GPU offset operation");
        assert_eq!(input, SvgFilterInput::Result(0));
        assert_eq!(delta, [-3, 4]);
        assert_eq!(region, prior_region);
        assert_eq!(result_slot, 1);
    }

    #[test]
    fn outlined_svg_mask_walker_admits_supported_component_transfer() {
        let svg = fixture(
            r##"<defs><filter id="f"><feComponentTransfer><feFuncA type="linear" slope="0.7" intercept="0.1"/></feComponentTransfer></filter><mask id="m"><g filter="url(#f)"><path fill="#fff" fill-opacity="0.8" d="M1 1 H20 V18 H1 Z"/></g></mask></defs><path mask="url(#m)" fill="#f08030" d="M0 0 H24 V20 H0 Z"/>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        assert!(geometry
            .operations
            .iter()
            .any(|operation| matches!(operation, SvgOperation::ApplyComponentTransfer { .. })));
    }

    #[test]
    #[ignore = "requires native GPU; compares component-transfer output against pinned resvg bytes"]
    fn outlined_svg_component_transfer_filters_match_resvg_bytes() {
        let all_functions = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feComponentTransfer><feFuncR type="linear" slope="1.2" intercept="-0.1"/><feFuncG type="table" tableValues="0 0.2 0.8 1"/><feFuncB type="discrete" tableValues="0 0.25 0.5 1"/><feFuncA type="gamma" amplitude="1.4" exponent="0.65" offset="-0.12"/></feComponentTransfer></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M6 3 C21 1 21 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&all_functions, "component transfer all functions in sRGB");

        let default_linear_and_crop = fixture(
            r##"<defs><filter id="f" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="3" y="2" width="17" height="15"><feComponentTransfer x="5" y="4" width="11" height="9"><feFuncR type="gamma" amplitude="0.9" exponent="1.7" offset="0.08"/><feFuncG type="table" tableValues="0.1 0.9"/><feFuncB type="linear" slope="-0.8" intercept="0.9"/></feComponentTransfer></filter></defs><g filter="url(#f)"><path fill="#31d078" fill-opacity="0.61" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &default_linear_and_crop,
            "component transfer LinearRGB and crop",
        );

        let mask_filter = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feComponentTransfer><feFuncA type="linear" slope="0.7" intercept="0.1"/></feComponentTransfer></filter><mask id="m"><g filter="url(#f)"><path fill="#fff" fill-opacity="0.8" d="M1 1 H20 V18 H1 Z"/></g></mask></defs><path mask="url(#m)" fill="#f08030" d="M0 0 H24 V20 H0 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&mask_filter, "component transfer in rendered mask");
    }

    #[test]
    #[ignore = "requires native GPU; compares named filter results and SourceAlpha against pinned resvg bytes"]
    fn outlined_svg_named_filter_graphs_and_source_alpha_match_resvg_bytes() {
        let source_alpha_matrix = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feColorMatrix in="SourceAlpha" type="matrix" values="0 0 0 1 0 0 0 0 1 0 0 0 0 0 1 0 0 0 1 0"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M6 3 C21 1 21 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&source_alpha_matrix, "SourceAlpha color matrix");

        let source_alpha_identity = fixture(
            r##"<defs><filter id="f"><feColorMatrix in="SourceAlpha" type="saturate" values="0.2"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M6 3 C21 1 21 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &source_alpha_identity,
            "SourceAlpha keeps alpha with zero RGB",
        );

        let source_alpha_transfer = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feComponentTransfer in="SourceAlpha"><feFuncR type="linear" slope="0.5" intercept="0.2"/><feFuncG type="table" tableValues="0.1 0.8"/><feFuncB type="discrete" tableValues="0.2 0.9"/><feFuncA type="gamma" amplitude="0.8" exponent="0.7" offset="0.1"/></feComponentTransfer></filter></defs><g filter="url(#f)"><path fill="#f04090" fill-opacity="0.74" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&source_alpha_transfer, "SourceAlpha component transfer");

        let named_results_spaces_and_crops = fixture(
            r##"<defs><filter id="f" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="2" y="2" width="20" height="16" color-interpolation-filters="sRGB"><feColorMatrix x="3" y="3" width="17" height="13" type="saturate" values="0.35" result="stage"/><feComponentTransfer in="stage" x="4" y="4" width="14" height="10" color-interpolation-filters="linearRGB" result="stage"><feFuncR type="gamma" amplitude="0.9" exponent="1.4" offset="0.03"/><feFuncG type="linear" slope="0.8" intercept="0.07"/><feFuncA type="linear" slope="0.92" intercept="0.02"/></feComponentTransfer><feColorMatrix in="stage" type="hueRotate" values="39" color-interpolation-filters="sRGB"/></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.73" d="M0 0 H24 V20 H0 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M5 2 C22 1 22 18 7 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &named_results_spaces_and_crops,
            "named results latest match and per-primitive colorspace/crop",
        );

        let branched_named_results = fixture(
            r##"<defs><filter id="f" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="1" y="1" width="22" height="18" color-interpolation-filters="sRGB"><feColorMatrix type="saturate" values="0.45" result="base"/><feComponentTransfer in="base" x="2" y="2" width="12" height="12" color-interpolation-filters="linearRGB" result="linear-branch"><feFuncR type="gamma" amplitude="0.8" exponent="1.5" offset="0.1"/></feComponentTransfer><feComponentTransfer in="base" x="9" y="4" width="12" height="10" color-interpolation-filters="sRGB" result="srgb-branch"><feFuncG type="linear" slope="0.7" intercept="0.14"/></feComponentTransfer><feColorMatrix in="linear-branch" type="hueRotate" values="61" color-interpolation-filters="sRGB"/></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.73" d="M0 0 H24 V20 H0 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M4 3 C21 0 23 17 7 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &branched_named_results,
            "two branches reuse SourceGraphic result with independent crops and color spaces",
        );

        let unknown_reference = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feComponentTransfer in="missing-result"><feFuncR type="linear" slope="0.6" intercept="0.12"/><feFuncA type="linear" slope="0.8"/></feComponentTransfer></filter></defs><g filter="url(#f)"><path fill="#31d078" fill-opacity="0.61" d="M1 1 H22 V18 H1 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &unknown_reference,
            "unknown result keeps pinned SourceGraphic fallback",
        );

        let blend_and_composite = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feBlend in="SourceGraphic" in2="SourceAlpha" mode="multiply" result="blend"/><feComposite in="blend" in2="SourceGraphic" operator="arithmetic" k1="0.2" k2="0.3" k3="0.4" k4="0.05"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M6 3 C21 1 21 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &blend_and_composite,
            "multiply blend then arithmetic composite filter-graph trace with overlapping translucent paths",
        );

        for mode in [
            "overlay",
            "darken",
            "lighten",
            "color-dodge",
            "color-burn",
            "difference",
            "exclusion",
            "hard-light",
            "soft-light",
            "hue",
            "saturation",
            "color",
            "luminosity",
        ] {
            let blend_mode = fixture(&format!(
                r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feBlend in="SourceGraphic" in2="SourceAlpha" mode="{mode}"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M6 3 C21 1 21 17 8 18 Z"/></g>"##
            ));
            assert_gpu_matches_resvg_bytes(
                &blend_mode,
                &format!("{mode} blend with overlapping translucent inputs"),
            );
        }

        let merge_and_named_branches = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="1" y="1" width="22" height="18"><feComponentTransfer result="base"><feFuncR type="linear" slope="0.8"/></feComponentTransfer><feColorMatrix in="base" x="2" y="2" width="12" height="12" color-interpolation-filters="linearRGB" type="saturate" values="0.55" result="linear"/><feComponentTransfer in="base" x="8" y="3" width="13" height="12" result="srgb"><feFuncG type="gamma" amplitude="0.9" exponent="1.2" offset="0.04"/></feComponentTransfer><feMerge><feMergeNode in="linear"/><feMergeNode in="srgb"/><feMergeNode in="SourceAlpha"/></feMerge></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M0 0 H24 V20 H0 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M4 3 C21 0 23 17 7 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &merge_and_named_branches,
            "merge list order with branched named results, independent regions and color spaces",
        );

        let scaled_negative_offset = fixture(
            r##"<defs><filter id="f" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="1" y="1" width="22" height="18" color-interpolation-filters="linearRGB"><feComponentTransfer x="3" y="3" width="14" height="12" result="cropped"><feFuncA type="linear" slope="0.8"/></feComponentTransfer><feOffset in="cropped" dx="-2" dy="3"/></filter></defs><g filter="url(#f)" transform="scale(1.5)"><path fill="#e04080" fill-opacity="0.73" d="M0 0 H24 V20 H0 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M4 3 C21 0 23 17 7 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &scaled_negative_offset,
            "negative scaled offset inherits its named input region",
        );
    }

    #[test]
    #[ignore = "requires native GPU; checks high precision blend edge cases against pinned resvg"]
    fn outlined_svg_high_precision_blend_edges_match_resvg_bytes() {
        let fixture_svg = r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feBlend in="SourceGraphic" in2="SourceAlpha" mode="MODE"/></filter></defs><g filter="url(#f)"><path fill="#000000" fill-opacity="0.25" d="M0 0 H12 V20 H0 Z"/><path fill="#ffffff" fill-opacity="0.72" d="M12 0 H24 V20 H12 Z"/><path fill="#7f2060" fill-opacity="0.45" d="M2 2 C15 0 24 8 16 18 H4 Z"/><path fill="#e0b020" fill-opacity="0.93" d="M7 1 C13 3 20 12 11 19 H5 Z"/></g>"##;
        for mode in [
            "color-dodge",
            "color-burn",
            "soft-light",
            "hue",
            "saturation",
            "color",
            "luminosity",
        ] {
            let svg = fixture(&fixture_svg.replace("MODE", mode));
            assert_gpu_matches_resvg_bytes(
                &svg,
                &format!("{mode} blend extreme overlapping alpha"),
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; compares isolated SVG group blend modes with pinned resvg bytes"]
    fn outlined_svg_isolated_group_blend_modes_match_resvg_bytes() {
        let modes = [
            "normal",
            "multiply",
            "screen",
            "overlay",
            "darken",
            "lighten",
            "difference",
            "exclusion",
            "hard-light",
            "color-dodge",
            "color-burn",
            "soft-light",
            "hue",
            "saturation",
            "color",
            "luminosity",
        ];
        for mode in modes {
            let direct = fixture(&format!(
                r##"<rect width="24" height="20" fill="#1870d0" fill-opacity="0.77"/><path fill="#e0a030" fill-opacity="0.56" d="M2 2 H16 V18 H2 Z"/><g style="mix-blend-mode:{mode}" opacity="0.73"><path fill="#40d080" fill-opacity="0.68" d="M7 1 C23 3 21 18 9 19 Z"/><path fill="#d040a0" fill-opacity="0.39" d="M13 3 H23 V16 H13 Z"/></g>"##
            ));
            assert_gpu_matches_resvg_bytes(&direct, &format!("{mode} isolated group blend"));

            let nested = fixture(&format!(
                r##"<defs><clipPath id="clip"><path d="M1 1 H22 V18 H1 Z"/></clipPath></defs><path fill="#1840b0" fill-opacity="0.74" d="M0 0 H24 V20 H0 Z"/><g opacity="0.71" clip-path="url(#clip)"><path fill="#e08020" fill-opacity="0.47" d="M1 2 C18 0 18 19 2 18 Z"/><g style="mix-blend-mode:{mode}" opacity="0.63"><path fill="#38c0e8" fill-opacity="0.59" d="M5 1 H21 V17 H5 Z"/><path fill="#f03080" fill-opacity="0.34" d="M8 4 C23 4 18 18 9 15 Z"/></g></g>"##
            ));
            assert_gpu_matches_resvg_bytes(
                &nested,
                &format!("nested {mode} blend with opacity and clip"),
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; isolates the filter graph Multiply byte stage"]
    fn outlined_svg_filter_graph_trace_multiply_only() {
        let svg = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feBlend in="SourceGraphic" in2="SourceAlpha" mode="multiply"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M6 3 C21 1 21 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "multiply only filter-graph trace stage");
    }

    #[test]
    #[ignore = "requires native GPU; isolates the filter graph Arithmetic byte stage"]
    fn outlined_svg_filter_graph_trace_arithmetic_only() {
        let svg = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feComposite in="SourceGraphic" in2="SourceGraphic" operator="arithmetic" k1="0.2" k2="0.3" k3="0.4" k4="0.05"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M6 3 C21 1 21 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "arithmetic only filter-graph trace stage");
    }

    #[test]
    #[ignore = "requires native GPU; isolates the filter graph Multiply-to-Arithmetic handoff"]
    fn outlined_svg_filter_graph_trace_multiply_then_arithmetic() {
        let svg = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feBlend in="SourceGraphic" in2="SourceAlpha" mode="multiply" result="blend"/><feComposite in="blend" in2="SourceGraphic" operator="arithmetic" k1="0.2" k2="0.3" k3="0.4" k4="0.05"/></filter></defs><g filter="url(#f)"><path fill="#e04080" fill-opacity="0.73" d="M1 1 H22 V18 H1 Z"/><path fill="#2080e0" fill-opacity="0.38" d="M6 3 C21 1 21 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &svg,
            "multiply blend then arithmetic composite filter-graph trace with overlapping translucent paths",
        );
    }

    #[test]
    #[ignore = "requires native GPU; exhaustively checks pinned alpha-byte conversions"]
    fn outlined_svg_color_matrix_alpha_lookup_matches_all_pinned_byte_pairs() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let lut = alpha_byte_lut_buffer(&context).expect("cached alpha byte lookup");
        let output_bytes = 256 * 256 * 4;
        let mut reservation = context
            .reserve_transient((output_bytes * 2) as u64, "SVG alpha LUT exhaustive oracle")
            .expect("bounded LUT oracle buffers");
        let output = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("SVG alpha LUT exhaustive output"),
            size: output_bytes as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("SVG alpha LUT exhaustive readback"),
            size: output_bytes as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let shader = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("SVG alpha LUT exhaustive probe"),
                source: wgpu::ShaderSource::Wgsl(
                    r#"
@group(0) @binding(0) var<storage, read> lut: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<u32>;
@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if ((gid.x + gid.y * 4194240u) < arrayLength(&output)) { output[(gid.x + gid.y * 4194240u)] = lut[(gid.x + gid.y * 4194240u)]; }
}
"#
                    .into(),
                ),
            });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("SVG alpha LUT exhaustive probe"),
                layout: None,
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("SVG alpha LUT exhaustive probe bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: lut.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("SVG alpha LUT exhaustive probe"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("SVG alpha LUT exhaustive probe"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            dispatch_svg_linear(&mut pass, (256 * 256 / 64) as u32);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, output_bytes as u64);
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        track_alpha_byte_lut_submission(&lut, &submission)
            .expect("cached table lifetime tracks probe use");
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .expect("native alpha LUT probe completion");
        receiver
            .recv()
            .expect("alpha LUT map callback")
            .expect("alpha LUT readback map");
        let mapped = slice
            .get_mapped_range()
            .expect("alpha LUT mapped readback range");
        for index in 0..(256 * 256) {
            let alpha = (index / 256) as u32;
            let channel = (index % 256) as u32;
            // Independent scalar oracle: the pinned operation sequence is
            // represented here directly, not by calling the table builder.
            let normalized_alpha = alpha as f32 / 255.0;
            let expected_demultiply = if alpha == 0 {
                0
            } else {
                ((channel as f32 / normalized_alpha + 0.5).clamp(0.0, 255.0)) as u32
            };
            let expected_multiply =
                ((channel as f32 * normalized_alpha + 0.5).clamp(0.0, 255.0)) as u32;
            let expected = expected_demultiply | (expected_multiply << 8);
            let actual = u32::from_le_bytes(
                mapped[index * 4..index * 4 + 4]
                    .try_into()
                    .expect("four byte lookup result"),
            );
            assert_eq!(actual, expected, "alpha={alpha}, channel={channel}");
        }
        drop(mapped);
        readback.unmap();
    }

    #[test]
    fn outlined_svg_neutral_luma_mask_lookup_matches_pinned_scalar_all_byte_pairs() {
        let actual = pinned_neutral_luma_mask_lut();
        assert_eq!(actual.len(), 256 * 256);
        for gray in 0..=255u32 {
            for alpha in 0..=255u32 {
                let expected = if alpha == 0 {
                    0
                } else {
                    let normalized_alpha = alpha as f32 / 255.0;
                    let normalized_channel = gray as f32 / 255.0;
                    let straight = normalized_channel / normalized_alpha;
                    let red = straight * 0.2126;
                    let green = straight * 0.7152;
                    let blue = straight * 0.0722;
                    let luma = (red + green) + blue;
                    ((luma * normalized_alpha) * 255.0).clamp(0.0, 255.0).ceil() as u32
                };
                assert_eq!(
                    actual[(gray * 256 + alpha) as usize],
                    expected,
                    "gray={gray}, alpha={alpha}"
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; exhaustively checks neutral luminance mask byte conversions"]
    fn outlined_svg_neutral_luma_mask_lookup_matches_all_gpu_byte_pairs() {
        let context = crate::gpu_context::shared().expect("native GPU context");
        let lut =
            neutral_luma_mask_lut_buffer(&context).expect("cached neutral luminance mask lookup");
        const PAIR_COUNT: usize = 256 * 256;
        const BUFFER_BYTES: usize = PAIR_COUNT * 4;
        let input_values = (0..=255u32)
            .flat_map(|gray| {
                (0..=255u32).map(move |alpha| gray | (gray << 8) | (gray << 16) | (alpha << 24))
            })
            .collect::<Vec<_>>();
        let input_bytes = input_values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        let destination_bytes = vec![0xff; BUFFER_BYTES];
        let mut reservation = context
            .reserve_transient(
                (BUFFER_BYTES * 3) as u64,
                "SVG neutral luminance LUT exhaustive probe",
            )
            .expect("bounded neutral luminance probe buffers");
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("SVG neutral luminance lookup pair inputs"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let destination = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("SVG neutral luminance lookup all-pairs destination"),
                contents: &destination_bytes,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            });
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("SVG neutral luminance lookup all-pairs readback"),
            size: BUFFER_BYTES as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let pipeline = svg_pipeline(
            &context,
            &APPLY_RENDERED_MASK_PIPELINE,
            "Outlined SVG neutral luminance lookup exhaustive probe",
            SVG_APPLY_RENDERED_MASK_WGSL,
            &[
                svg_storage_buffer(0, true),
                svg_storage_buffer(1, false),
                svg_layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                ),
                svg_storage_buffer(3, true),
            ],
        )
        .expect("neutral luminance mask pipeline");
        let params = svg_uniform(
            &context,
            "SVG neutral luminance lookup exhaustive parameters",
            &[256, 256, 256, 2]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("SVG neutral luminance lookup exhaustive bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: destination.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: lut.buffer.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("SVG neutral luminance lookup exhaustive dispatch"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("SVG neutral luminance lookup exhaustive dispatch"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            dispatch_svg_linear(&mut pass, (PAIR_COUNT as u32).div_ceil(64));
        }
        encoder.copy_buffer_to_buffer(&destination, 0, &readback, 0, BUFFER_BYTES as u64);
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        track_neutral_luma_mask_lut_submission(&lut, &submission)
            .expect("cached neutral luminance table lifetime tracks probe use");
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .expect("native neutral luminance LUT probe completion");
        receiver
            .recv()
            .expect("neutral luminance LUT map callback")
            .expect("neutral luminance LUT readback map");
        let mapped = slice
            .get_mapped_range()
            .expect("neutral luminance LUT mapped range");
        for gray in 0..=255u32 {
            for alpha in 0..=255u32 {
                let expected = if alpha == 0 {
                    0
                } else {
                    let normalized_alpha = alpha as f32 / 255.0;
                    let normalized_channel = gray as f32 / 255.0;
                    let straight = normalized_channel / normalized_alpha;
                    let luma = (straight * 0.2126 + straight * 0.7152) + straight * 0.0722;
                    ((luma * normalized_alpha) * 255.0).clamp(0.0, 255.0).ceil() as u32
                };
                let index = (gray * 256 + alpha) as usize;
                let actual = u32::from_le_bytes(
                    mapped[index * 4..index * 4 + 4]
                        .try_into()
                        .expect("four byte pixel"),
                );
                let expected_pixel = expected * 0x0101_0101;
                assert_eq!(actual, expected_pixel, "gray={gray}, alpha={alpha}");
            }
        }
        drop(mapped);
        readback.unmap();
    }

    #[test]
    #[ignore = "requires native GPU; compares SourceGraphic color matrices against pinned resvg bytes"]
    fn outlined_svg_color_matrix_filters_match_resvg_bytes() {
        let alpha_and_channels = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feColorMatrix type="matrix" values="0.8 0.1 0.1 0 0.03 0.05 0.9 0.05 0 0 0.1 0.15 0.7 0 0 0.1 0.05 0.15 0.55 0.12"/></filter></defs><g filter="url(#f)"><path fill="#f08030" fill-opacity="0.73" d="M1.25 1 H22 V18 H1.25 Z"/><path fill="#2070e0" fill-opacity="0.37" d="M7 3 C19 1 21 15 11 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&alpha_and_channels, "matrix alpha and channel mix in sRGB");

        let saturate_linear = fixture(
            r##"<defs><filter id="f"><feColorMatrix type="saturate" values="0.15"/></filter></defs><g filter="url(#f)"><path fill="#d43791" fill-opacity="0.61" d="M0 0 H24 V20 H0 Z"/><path fill="#31d078" fill-opacity="0.48" d="M5.25 2 C22 1 19 19 7 17 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&saturate_linear, "default LinearRGB saturation");

        let hue_rotate = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feColorMatrix type="hueRotate" values="137"/></filter></defs><g filter="url(#f)"><path fill="#f0a020" fill-opacity="0.83" d="M2 1 H21 V19 H2 Z"/><path fill="#2080e0" fill-opacity="0.52" d="M4 6 C18 0 23 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&hue_rotate, "sRGB hue rotation");

        let luminance_alpha = fixture(
            r##"<defs><filter id="f" color-interpolation-filters="sRGB"><feColorMatrix type="luminanceToAlpha"/></filter></defs><g filter="url(#f)"><path fill="#f0a020" fill-opacity="0.83" d="M0 0 H24 V20 H0 Z"/><path fill="#2080e0" fill-opacity="0.52" d="M4 6 C18 0 23 17 8 18 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&luminance_alpha, "sRGB luminance to alpha with overlap");

        let clipped_region = fixture(
            r##"<defs><filter id="f" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" x="4" y="3" width="12" height="11" color-interpolation-filters="sRGB"><feColorMatrix x="6" y="5" width="7" height="6" type="matrix" values="1 0 0 0 0 0 0.5 0 0 0 0 0 1 0 0 0 0 0 1 0"/></filter></defs><g filter="url(#f)"><path fill="#e04080" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&clipped_region, "filter and primitive subregions");

        let scaled = br##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160" viewBox="0 0 3840 2160"><defs><filter id="f" color-interpolation-filters="sRGB"><feColorMatrix type="hueRotate" values="41"/></filter></defs><g filter="url(#f)"><path fill="#f04090" fill-opacity="0.74" d="M0 0 H3840 V2160 H0 Z"/><path fill="#20a0e0" fill-opacity="0.45" d="M700 100 C3500 200 3400 2100 900 2050 Z"/></g></svg>"##;
        assert_gpu_matches_scaled_vector_bytes(scaled, "scaled imported vector color matrix");
    }

    #[test]
    fn outlined_svg_accepts_bounded_embedded_png_sources() {
        let png8 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP4z8DwHwgbGIC0w38gDwA+Gga7gEXrwwAAAABJRU5ErkJggg==";
        let svg = fixture(&format!(
            r#"<image x="3" y="4" width="12" height="10" href="data:image/png;base64,{png8}"/>"#
        ));
        let geometry = outlined_text_geometry(&svg).unwrap();
        assert!(matches!(
            geometry.operations.as_slice(),
            [SvgOperation::Raster(_)]
        ));
        let SvgOperation::Raster(image) = &geometry.operations[0] else {
            unreachable!();
        };
        assert_eq!([image.source.width, image.source.height], [2, 2]);
        assert_eq!(image.source.channels, 4);
        assert_eq!(image.source.bits_per_channel, 8);
        assert_eq!(image.sampling, 2);

        let png16 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACEAYAAAAiJtFnAAAAI0lEQVR4nGP4/5+BgYHx/39GhgYgA4j//2NgBgo6/AcDBgYA4+IPN5axSvAAAAAASUVORK5CYII=";
        let svg16 = fixture(&format!(
            r#"<image x="2" y="1" width="14" height="16" preserveAspectRatio="none" href="data:image/png;base64,{png16}"/>"#
        ));
        let geometry16 = outlined_text_geometry(&svg16).unwrap();
        let SvgOperation::Raster(image16) = &geometry16.operations[0] else {
            unreachable!();
        };
        assert_eq!(image16.source.bits_per_channel, 16);
        assert!((image16.inverse[0] - 2.0 / 14.0).abs() < 1e-6);
        assert!((image16.inverse[4] - 2.0 / 16.0).abs() < 1e-6);
    }

    #[test]
    #[ignore = "requires native GPU; compares raw embedded raster conversion/sampling against resvg"]
    fn outlined_svg_embedded_png_sampling_matches_resvg_bytes() {
        let png8 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP4z8DwHwgbGIC0w38gDwA+Gga7gEXrwwAAAABJRU5ErkJggg==";
        for (rendering, label) in [
            ("pixelated", "nearest"),
            ("smooth", "bilinear"),
            ("optimizeQuality", "bicubic"),
        ] {
            let svg8 = fixture(&format!(
                r#"<image x="0.35" y="0.2" width="9.75" height="8.4" preserveAspectRatio="none" image-rendering="{rendering}" href="data:image/png;base64,{png8}"/>"#
            ));
            assert_gpu_matches_resvg_bytes(
                &svg8,
                &format!("embedded PNG8 {label} fractional edge"),
            );
        }

        let optimize_identity = fixture(&format!(
            r#"<image x="0" y="0" width="2" height="2" image-rendering="optimizeQuality" href="data:image/png;base64,{png8}"/>"#
        ));
        let identity_geometry = outlined_text_geometry(&optimize_identity).unwrap();
        let SvgOperation::Raster(identity_image) = &identity_geometry.operations[0] else {
            panic!("expected identity raster operation");
        };
        assert_eq!(identity_image.sampling, 0);
        assert_gpu_matches_resvg_bytes(
            &optimize_identity,
            "OptimizeQuality with identity image sampling transform",
        );

        let optimize_translation = fixture(&format!(
            r#"<image x="0.25" y="0.5" width="2" height="2" image-rendering="optimizeQuality" href="data:image/png;base64,{png8}"/>"#
        ));
        let translation_geometry = outlined_text_geometry(&optimize_translation).unwrap();
        let SvgOperation::Raster(translation_image) = &translation_geometry.operations[0] else {
            panic!("expected translated raster operation");
        };
        assert_eq!(translation_image.sampling, 0);
        assert_gpu_matches_resvg_bytes(
            &optimize_translation,
            "OptimizeQuality with translation-only image sampling transform",
        );

        let png16 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACEAYAAAAiJtFnAAAAI0lEQVR4nGP4/5+BgYHx/39GhgYgA4j//2NgBgo6/AcDBgYA4+IPN5axSvAAAAAASUVORK5CYII=";
        let svg16 = fixture(&format!(
            r#"<image x="2" y="1" width="14" height="16" preserveAspectRatio="none" image-rendering="pixelated" href="data:image/png;base64,{png16}"/>"#
        ));
        assert_gpu_matches_resvg_bytes(&svg16, "embedded PNG16 nearest image fixture");

        let indexed2 = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAABAgMAAACEUudeAAAADFBMVEX/AAAA/wAAAP/////7AGD2AAAAA3RSTlP/gAB/bWh4AAAACklEQVR4nGOQBgAAHQAcjvT1IQAAAABJRU5ErkJggg==";
        let svg_indexed = fixture(&format!(
            r#"<image x="2" y="2" width="12" height="5" preserveAspectRatio="none" image-rendering="pixelated" href="data:image/png;base64,{indexed2}"/>"#
        ));
        assert_gpu_matches_resvg_bytes(&svg_indexed, "embedded indexed PNG palette alpha fixture");

        let gray2 = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAABAgAAAACW50iwAAAAAnRSTlMAApidrBQAAAAKSURBVHicY5AGAAAdAByO9PUhAAAAAElFTkSuQmCC";
        let svg_gray_key = fixture(&format!(
            r#"<image x="3" y="1" width="12" height="4" preserveAspectRatio="none" image-rendering="pixelated" href="data:image/png;base64,{gray2}"/>"#
        ));
        assert_gpu_matches_resvg_bytes(&svg_gray_key, "embedded grayscale2 tRNS key fixture");

        let rgb16_key = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABEAIAAAAr0DSeAAAABnRSTlMSNEVnias+DpaPAAAAFUlEQVR4nGMQMnFN71wt9N91VedZABy/BX06hVz5AAAAAElFTkSuQmCC";
        let svg_rgb_key = fixture(&format!(
            r#"<image x="4" y="2" width="8" height="4" preserveAspectRatio="none" image-rendering="pixelated" href="data:image/png;base64,{rgb16_key}"/>"#
        ));
        assert_gpu_matches_resvg_bytes(&svg_rgb_key, "embedded RGB16 exact tRNS key fixture");
    }

    #[test]
    #[ignore = "requires native GPU; checks imported-vector root scaling before stroke expansion"]
    fn imported_scaled_vector_curves_gradients_and_images_match_resvg() {
        use crate::document::Time;
        let png8 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP4z8DwHwgbGIC0w38gDwA+Gga7gEXrwwAAAABJRU5ErkJggg==";
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160" viewBox="0 0 3840 2160"><defs><linearGradient id="g" x1="0" y1="0" x2="3840" y2="2160"><stop offset="0" stop-color="#1648d8"/><stop offset="1" stop-color="#e8c31a"/></linearGradient></defs><g opacity="0.63"><path fill="url(#g)" d="M20 20 C1900 0 1900 2160 3820 2140 Z"/><path fill="none" stroke="#f02070" stroke-width="13" d="M-120 1500 C900 100 2500 2150 3900 300"/><image x="1400" y="750" width="760" height="530" transform="rotate(7 1400 750)" image-rendering="smooth" href="data:image/png;base64,{png8}"/></g></svg>"##
        );
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &options).unwrap();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(3840, 2160).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let expected = pixmap
            .data()
            .chunks_exact(4)
            .map(|rgba| {
                let alpha_byte = u32::from(rgba[3]);
                if alpha_byte == 0 {
                    return [0.0; 4];
                }
                let alpha = alpha_byte as f32 / 255.0;
                let linear = |channel: u8| {
                    let straight = ((u32::from(channel) * 255 + alpha_byte / 2) / alpha_byte)
                        .min(255) as f32
                        / 255.0;
                    let value = if straight <= 0.04045 {
                        straight / 12.92
                    } else {
                        ((straight + 0.055) / 1.055).powf(2.4)
                    };
                    value * alpha
                };
                [linear(rgba[0]), linear(rgba[1]), linear(rgba[2]), alpha]
            })
            .collect::<Vec<_>>();
        let actual = render_vector_svg(
            &svg.into_bytes(),
            Time::new(0, 24).unwrap(),
            32,
            false,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!([actual.width, actual.height], [3840, 2160]);
        for (pixel, (actual, expected)) in actual.pixels.iter().zip(expected).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 2e-5,
                    "scaled imported SVG mismatch at pixel {pixel}, channel {channel}: GPU={} CPU={expected:?}",
                    actual[channel],
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; localizes imported-vector root-scale parity by operation type"]
    fn imported_scaled_vector_raster_and_group_components_match_resvg() {
        let png8 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP4z8DwHwgbGIC0w38gDwA+Gga7gEXrwwAAAABJRU5ErkJggg==";
        let unrotated = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160" viewBox="0 0 3840 2160"><image x="1400" y="750" width="760" height="530" image-rendering="smooth" href="data:image/png;base64,{png8}"/></svg>"##
        );
        assert_gpu_matches_scaled_vector_bytes(unrotated.as_bytes(), "unrotated PNG alone");

        let raster = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160" viewBox="0 0 3840 2160"><image x="1400" y="750" width="760" height="530" transform="rotate(7 1400 750)" image-rendering="smooth" href="data:image/png;base64,{png8}"/></svg>"##
        );
        assert_gpu_matches_scaled_vector_bytes(raster.as_bytes(), "rotated PNG alone");

        let grouped_raster = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160" viewBox="0 0 3840 2160"><g opacity="0.63"><image x="1400" y="750" width="760" height="530" transform="rotate(7 1400 750)" image-rendering="smooth" href="data:image/png;base64,{png8}"/></g></svg>"##
        );
        // Inspect a fixed group-local location, then derive its global CPU
        // reference from the actual parsed group origin at this profile scale.
        // The trace captures the group before its 0.63 opacity is applied.
        let trace_local = [285, 137];
        trace_group_at(trace_local);
        assert_gpu_matches_scaled_vector_bytes(grouped_raster.as_bytes(), "PNG in opacity group");
        let geometry =
            vector_svg_geometry_cancelable(grouped_raster.as_bytes(), &|| false).unwrap();
        let group_origin = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::BeginOpacityGroup { origin, .. } => Some(*origin),
                _ => None,
            })
            .unwrap();
        let global_trace = [
            u32::try_from(
                group_origin[0]
                    .checked_add(i32::try_from(trace_local[0]).unwrap())
                    .unwrap(),
            )
            .unwrap(),
            u32::try_from(
                group_origin[1]
                    .checked_add(i32::try_from(trace_local[1]).unwrap())
                    .unwrap(),
            )
            .unwrap(),
        ];
        let unopacity_svg = grouped_raster.replace("opacity=\"0.63\"", "opacity=\"1\"");
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data_nested(unopacity_svg.as_bytes(), &options).unwrap();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(geometry.width, geometry.height).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let expected_group_trace = <[u8; 4]>::try_from(
            &pixmap.data()[(global_trace[1] as usize * geometry.width as usize
                + global_trace[0] as usize)
                * 4..][..4],
        )
        .unwrap();
        assert_eq!(
            take_group_trace(),
            Some(expected_group_trace),
            "group-local trace at {trace_local:?}, global {global_trace:?}"
        );

        let group_gradient_and_stroke = br##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160" viewBox="0 0 3840 2160"><defs><linearGradient id="g" x1="0" y1="0" x2="3840" y2="2160"><stop offset="0" stop-color="#1648d8"/><stop offset="1" stop-color="#e8c31a"/></linearGradient></defs><g opacity="0.63"><path fill="url(#g)" d="M20 20 C1900 0 1900 2160 3820 2140 Z"/><path fill="none" stroke="#f02070" stroke-width="13" d="M-120 1500 C900 100 2500 2150 3900 300"/></g></svg>"##;
        let gradient_only = br##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160" viewBox="0 0 3840 2160"><defs><linearGradient id="g" x1="0" y1="0" x2="3840" y2="2160"><stop offset="0" stop-color="#1648d8"/><stop offset="1" stop-color="#e8c31a"/></linearGradient></defs><g opacity="0.63"><path fill="url(#g)" d="M20 20 C1900 0 1900 2160 3820 2140 Z"/></g></svg>"##;
        trace_vector_geometry_operations(gradient_only);
        assert_gpu_matches_scaled_vector_bytes(gradient_only, "scaled gradient-only group");
        let stroke_only = br##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160" viewBox="0 0 3840 2160"><g opacity="0.63"><path fill="none" stroke="#f02070" stroke-width="13" d="M-120 1500 C900 100 2500 2150 3900 300"/></g></svg>"##;
        trace_vector_geometry_operations(stroke_only);
        assert_gpu_matches_scaled_vector_bytes(stroke_only, "scaled stroke-only group");
        trace_vector_geometry_operations(group_gradient_and_stroke);
        let geometry =
            vector_svg_geometry_cancelable(group_gradient_and_stroke, &|| false).unwrap();
        let group_origin = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::BeginOpacityGroup { origin, .. } => Some(*origin),
                _ => None,
            })
            .unwrap();
        let target = [954u32, 542u32];
        let local_target = [
            (i32::try_from(target[0]).unwrap() - group_origin[0]) as u32,
            (i32::try_from(target[1]).unwrap() - group_origin[1]) as u32,
        ];
        trace_group_at(local_target);
        trace_gradient_at(local_target);
        let cpu_unopacity_pixel = |svg: &[u8]| {
            let unopacity_svg = String::from_utf8(svg.to_vec())
                .unwrap()
                .replace("opacity=\"0.63\"", "opacity=\"1\"");
            let options = resvg::usvg::Options::default();
            let tree =
                resvg::usvg::Tree::from_data_nested(unopacity_svg.as_bytes(), &options).unwrap();
            let mut pixmap = resvg::tiny_skia::Pixmap::new(1920, 1080).unwrap();
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::from_scale(0.5, 0.5),
                &mut pixmap.as_mut(),
            );
            let offset = (target[1] as usize * 1920 + target[0] as usize) * 4;
            <[u8; 4]>::try_from(&pixmap.data()[offset..offset + 4]).unwrap()
        };
        let cpu_gradient_pixel = cpu_unopacity_pixel(gradient_only);
        let cpu_stroke_pixel = cpu_unopacity_pixel(stroke_only);
        let cpu_group_pixel = cpu_unopacity_pixel(group_gradient_and_stroke);
        let diagnostic_gpu = render_vector_svg(
            group_gradient_and_stroke,
            crate::document::Time::new(0, 24).unwrap(),
            32,
            false,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        let gpu_group_pixel = take_group_trace();
        let gpu_gradient_trace = take_gradient_trace();
        eprintln!(
            "SVG_OVERLAP_TRACE target={target:?} origin={group_origin:?} local={local_target:?} gpu_output={:?} gpu_group={gpu_group_pixel:?} gpu_ops={gpu_gradient_trace:?} cpu_gradient={cpu_gradient_pixel:?} cpu_stroke={cpu_stroke_pixel:?} cpu_group={cpu_group_pixel:?}",
            diagnostic_gpu.pixels[target[1] as usize * 1920 + target[0] as usize]
        );
        assert_gpu_matches_scaled_vector_bytes(
            group_gradient_and_stroke,
            "gradient group and curved stroke",
        );
    }

    #[test]
    fn outlined_svg_enforces_byte_and_dimension_budgets() {
        assert!(outlined_text_geometry(&[]).is_err());
        assert!(outlined_text_geometry(&vec![b' '; MAX_SVG_BYTES + 1]).is_err());
        let oversized = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1921" height="20"><path d="M0 0L1 0L1 1Z"/></svg>"#;
        assert!(outlined_text_geometry(oversized).is_err());
    }

    #[test]
    fn imported_vector_profile_preserves_intrinsic_size_and_admits_uhd_roots() {
        let intrinsic = fixture(r##"<path fill="#f00" d="M0 0 L20 0 L20 10 Z"/>"##);
        let intrinsic = vector_svg_geometry_cancelable(&intrinsic, &|| false).unwrap();
        assert_eq!([intrinsic.width, intrinsic.height], [24, 20]);

        let oversized = br##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160"><path fill="#f00" d="M0 0 L3840 0 L3840 2160 Z"/></svg>"##;
        assert!(outlined_text_geometry(oversized).is_err());
        let admitted = vector_svg_geometry_cancelable(oversized, &|| false).unwrap();
        assert_eq!([admitted.width, admitted.height], [3840, 2160]);
        let SvgOperation::Paint(paint) = &admitted.operations[0] else {
            panic!("UHD SVG path was not retained");
        };
        let bounds = paint.path.bounds();
        assert!((bounds.right() - 3840.0).abs() < 0.01);
        assert!((bounds.bottom() - 2160.0).abs() < 0.01);

        let above_uhd = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4800" height="2160"><path fill="#f00" d="M0 0 L4800 0 L4800 2160 Z"/></svg>"##;
        let downscaled = vector_svg_geometry_cancelable(above_uhd, &|| false).unwrap();
        assert_eq!([downscaled.width, downscaled.height], [3840, 1728]);
        let SvgOperation::Paint(paint) = &downscaled.operations[0] else {
            panic!("above-UHD SVG path was not retained");
        };
        let bounds = paint.path.bounds();
        assert!((bounds.right() - 3840.0).abs() < 0.01);
        assert!((bounds.bottom() - 1728.0).abs() < 0.01);

        let intrinsic_gradient = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="20"><defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="0"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient></defs><rect width="24" height="20" fill="url(#g)"/></svg>"##;
        let scaled_gradient = br##"<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160"><defs><linearGradient id="g" x1="0" y1="0" x2="3840" y2="0"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient></defs><rect width="3840" height="2160" fill="url(#g)"/></svg>"##;
        let source_geometry =
            vector_svg_geometry_cancelable(intrinsic_gradient, &|| false).unwrap();
        let scaled_geometry = vector_svg_geometry_cancelable(scaled_gradient, &|| false).unwrap();
        let SvgOperation::Paint(source_paint) = &source_geometry.operations[0] else {
            panic!("intrinsic gradient path was not retained");
        };
        let SvgOperation::Paint(scaled_paint) = &scaled_geometry.operations[0] else {
            panic!("scaled gradient path was not retained");
        };
        let Some(SvgGradient::Linear(source_gradient)) = &source_paint.paint.gradient else {
            panic!("intrinsic linear gradient was not retained");
        };
        let Some(SvgGradient::Linear(scaled_gradient)) = &scaled_paint.paint.gradient else {
            panic!("scaled linear gradient was not retained");
        };
        // With the default objectBoundingBox units, x2 is a fraction of the
        // path's own width. The scaled file therefore applies root scale to
        // a 3840-fold bbox-relative gradient extent.
        let source_bbox_extent = 24.0_f32 * 24.0;
        let scaled_bbox_extent = 3840.0_f32 * 3840.0;
        assert!((source_gradient.inverse[0] - source_bbox_extent.recip()).abs() < 1e-8);
        assert!((scaled_gradient.inverse[0] - scaled_bbox_extent.recip()).abs() < 1e-12);

        let user_space_gradient = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="20">
            <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="0">
                <stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/>
            </linearGradient></defs><rect width="24" height="20" fill="url(#g)"/>
        </svg>"##;
        let user_space_geometry =
            vector_svg_geometry_cancelable(user_space_gradient, &|| false).unwrap();
        let SvgOperation::Paint(user_space_paint) = &user_space_geometry.operations[0] else {
            panic!("user-space gradient path was not retained");
        };
        let Some(SvgGradient::Linear(user_space_gradient)) = &user_space_paint.paint.gradient
        else {
            panic!("user-space linear gradient was not retained");
        };
        assert!((user_space_gradient.inverse[0] - 1.0 / 24.0).abs() < 1e-6);
    }

    #[test]
    fn hairline_solid_opacity_quantizes_before_width_scale() {
        let mut paint = SvgSolidPaint {
            srgb: [208, 128, 64],
            opacity: 0.63,
            pdf_rgba: None,
            pdf_axial: None,
            gradient: None,
            pattern: None,
        };
        apply_hairline_opacity_scale(&mut paint, 164.0 / 255.0);
        assert_eq!(paint.opacity, (161.0 / 255.0) * (164.0 / 255.0));
        assert_eq!((paint.opacity * 255.0 + 0.5).floor() as u8, 104);
    }

    #[test]
    fn hairline_tile_rebase_preserves_global_fixed_recurrence() {
        for (line, horizontal, origin) in [
            ([-12_800, 32_017, 120_000, 150_113], true, 1024),
            ([12_801, -95_003, 150_009, 88_007], false, 768),
            ([-400_000, -350_000, 125_000, 175_000], true, 1_536),
        ] {
            let step = hairline_tile_step(line, horizontal, origin).unwrap();
            let (mut major0, mut minor0, mut major1, minor1) = if horizontal {
                (line[0], line[1], line[2], line[3])
            } else {
                (line[1], line[0], line[3], line[2])
            };
            if major0 > major1 {
                core::mem::swap(&mut major0, &mut major1);
                minor0 = minor1;
            }
            let delta_major = i64::from(major1) - i64::from(major0);
            let slope = ((i64::from(minor1) - i64::from(minor0)) << 16) / delta_major;
            assert_eq!(i64::from(step[2]), slope);
            let first = i64::from(major0 >> 6);
            let global = (i64::from(minor0) << 10)
                + ((slope * (32 - i64::from(major0 & 63)) + 32) >> 6)
                + (i64::from(origin) - first) * slope;
            assert_eq!(i64::from(step[3]), global);
            assert_eq!(step[0], i32::try_from(first).unwrap());
        }
    }

    #[test]
    fn outlined_svg_iir_coefficients_reject_nonfinite_or_unnormalized_values() {
        assert!(gaussian_iir_parameters(f32::NAN, 0.0).is_err());
        assert!(gaussian_iir_parameters(f32::INFINITY, 0.0).is_err());
        assert!(gaussian_iir_parameters(-0.35, 0.0).is_err());
        assert!(gaussian_iir_parameters(1.0e20, 0.0).is_err());
        let ordinary = gaussian_iir_parameters(0.35, 0.0).unwrap();
        assert!(ordinary.binary64_bits.iter().all(|bits| {
            let value = f64::from_bits(*bits);
            value.is_finite() && value >= f64::MIN_POSITIVE
        }));
    }

    #[test]
    fn outlined_svg_iir_subnormal_zero_bound_stays_below_byte_output() {
        for sigma_x in [0.05_f64, 0.1, 0.35, 0.8, 1.35, 1.99] {
            for sigma_y in [0.0_f64, 0.35, 1.99] {
                let (lambda_x, dnu_x) = if sigma_x == 0.0 {
                    (1.0, 1.0)
                } else {
                    let lambda = sigma_x * sigma_x / 8.0;
                    let dnu = (1.0 + 2.0 * lambda - (1.0 + 4.0 * lambda).sqrt()) / (2.0 * lambda);
                    (lambda, dnu)
                };
                let (lambda_y, dnu_y) = if sigma_y == 0.0 {
                    (1.0, 1.0)
                } else {
                    let lambda = sigma_y * sigma_y / 8.0;
                    let dnu = (1.0 + 2.0 * lambda - (1.0 + 4.0 * lambda).sqrt()) / (2.0 * lambda);
                    (lambda, dnu)
                };
                let post_scale = ((dnu_x * dnu_y).sqrt() / (lambda_x * lambda_y).sqrt()).powi(8);
                assert!(post_scale.is_finite() && (0.0..=1.0).contains(&post_scale));
                let x_gain = if sigma_x == 0.0 {
                    1.0
                } else {
                    (1.0 / (1.0 - dnu_x)).powi(8)
                };
                let y_gain = if sigma_y == 0.0 {
                    1.0
                } else {
                    (1.0 / (1.0 - dnu_y)).powi(8)
                };
                let maximum_final_byte = f64::MIN_POSITIVE * x_gain * y_gain * post_scale * 255.0;
                assert!(
                    maximum_final_byte < 1.0,
                    "sigma=({sigma_x},{sigma_y}) bound={maximum_final_byte:e}"
                );
            }
        }
    }

    #[test]
    fn outlined_svg_gpu_shaders_are_valid_wgsl() {
        for source in [
            SVG_HAIRLINE_WGSL,
            SVG_CLEAR_WGSL,
            SVG_INIT_CLIP_MASK_WGSL,
            SVG_UNION_CLIP_MASK_WGSL,
            SVG_APPLY_CLIP_MASK_WGSL,
            SVG_APPLY_RENDERED_MASK_WGSL,
            SVG_GROUP_COMPOSITE_WGSL,
            SVG_COLOR_MATRIX_WGSL,
            SVG_COMPONENT_TRANSFER_WGSL,
            SVG_FILTER_COMPOSITE_WGSL,
            SVG_GAUSSIAN_BOX_WGSL,
            SVG_GAUSSIAN_IIR_WGSL,
            SVG_DROP_SHADOW_WGSL,
            SVG_MORPHOLOGY_WGSL,
            SVG_CONVOLVE_WGSL,
            SVG_DISPLACEMENT_WGSL,
            SVG_TURBULENCE_WGSL,
            SVG_LIGHTING_WGSL,
            SVG_RASTER_WGSL,
            SVG_COMPOSITE_WGSL,
            PDF_SVG_SOLID_COMPOSITE_WGSL,
            PDF_SVG_AXIAL_COMPOSITE_WGSL,
            SVG_HAIRLINE_COMPOSITE_WGSL,
            SVG_HAIRLINE_WGSL,
            SVG_FINISH_WGSL,
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|problem| panic!("{}", problem.emit_to_string(source)));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("outlined SVG WGSL is valid");
        }
    }

    #[test]
    fn pdf_paint_sidecar_matches_stable_usvg_node_ids() {
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP4z8DwHwgbGIC0w38gDwA+Gga7gEXrwwAAAABJRU5ErkJggg==";
        let svg = fixture(&format!(
            r##"<path id="pdf-path-0-fill" fill="#1a334d" d="M1 1 H7 V7 H1 Z"/><image id="pdf-image-0" x="8" y="1" width="4" height="4" href="data:image/png;base64,{png}"/>"##
        ));
        let sidecar = PdfPaintSidecar {
            paints: vec![PdfPaintInput {
                id: "pdf-path-0-fill".to_owned(),
                kind: PdfPaintKind::Fill,
                rgba: [0.1, 0.2, 0.3, 0.25],
            }],
            images: vec![PdfImageInput {
                id: "pdf-image-0".to_owned(),
                color_space: PdfImageColorSpace::DeviceGray,
                opacity: 0.75,
                raw_pixels: None,
            }],
            axial_shadings: Vec::new(),
        };
        let geometry = vector_svg_geometry_with_pdf_sidecar(&svg, &|| false, Some(&sidecar))
            .expect("PDF sidecar IDs are resolved by usvg");
        let paint = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::Paint(operation) if operation.kind == SvgPaintKind::Fill => {
                    Some(&operation.paint)
                }
                _ => None,
            });
        assert_eq!(
            paint.and_then(|paint| paint.pdf_rgba),
            Some([0.1, 0.2, 0.3, 0.25])
        );
        let raster = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::Raster(operation) => Some(operation),
                _ => None,
            });
        assert_eq!(
            raster.and_then(|operation| operation.pdf_color_space),
            Some(PdfImageColorSpace::DeviceGray)
        );
        assert_eq!(raster.map(|operation| operation.pdf_opacity), Some(0.75));

        let mut unknown = sidecar.clone();
        unknown.images[0].id = "pdf-image-missing".to_owned();
        assert!(vector_svg_geometry_with_pdf_sidecar(&svg, &|| false, Some(&unknown)).is_err());

        let mut duplicate = sidecar.clone();
        duplicate.images[0].id = duplicate.paints[0].id.clone();
        assert!(validate_pdf_paint_sidecar(&duplicate).is_err());

        let mut invalid = sidecar;
        invalid.images[0].opacity = f32::NAN;
        assert!(validate_pdf_paint_sidecar(&invalid).is_err());
    }

    #[test]
    fn pdf_raw_image_sidecar_preserves_provider_bytes_and_stride() {
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP4z8DwHwgbGIC0w38gDwA+Gga7gEXrwwAAAABJRU5ErkJggg==";
        let svg = fixture(&format!(
            r##"<image id="pdf-image-raw" x="0" y="0" width="2" height="2" href="data:image/png;base64,{png}"/>"##
        ));
        let bytes: Arc<[u8]> = Arc::from(vec![
            1, 2, 3, 255, 4, 5, 6, 255, 90, 91, 7, 8, 9, 255, 10, 11, 12, 255, 92, 93,
        ]);
        let sidecar = PdfPaintSidecar {
            images: vec![PdfImageInput {
                id: "pdf-image-raw".to_owned(),
                color_space: PdfImageColorSpace::DeviceRgb,
                opacity: 1.0,
                raw_pixels: Some(PdfImageRawPixels {
                    width: 2,
                    height: 2,
                    row_bytes: 10,
                    format: PdfImagePixelFormat::Rgbx8,
                    alpha_mode: PdfImageAlphaMode::Opaque,
                    bytes: Arc::clone(&bytes),
                }),
            }],
            ..PdfPaintSidecar::default()
        };
        let geometry = vector_svg_geometry_with_pdf_sidecar(&svg, &|| false, Some(&sidecar))
            .expect("typed source bytes are attached to the exact image ID");
        let raster = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::Raster(operation) => Some(operation),
                _ => None,
            })
            .expect("PDF image emits a raster operation");
        assert_eq!(raster.source.samples.as_ref(), bytes.as_ref());
        assert_eq!(raster.source.row_bytes, 10);
        assert_eq!(raster.source.channels, 4);
        assert_eq!(raster.source.pdf_raw_layout, 2);

        let mut malformed = sidecar;
        malformed.images[0].raw_pixels.as_mut().unwrap().row_bytes = 7;
        assert!(validate_pdf_paint_sidecar(&malformed).is_err());
    }

    #[test]
    fn pdf_axial_shading_sidecar_validation_is_bounded_and_finite() {
        let input = PdfAxialShadingInput {
            id: "pdf-shading-0".to_owned(),
            kind: PdfPaintKind::Fill,
            p0: [0.0, 0.0],
            p1: [10.0, 0.0],
            domain: [0.2, 0.8],
            function_domain: [0.0, 1.0],
            c0: [0.0, 0.1, 0.2],
            c1: [0.9, 0.8, 0.7],
            exponent: 2.5,
            extend: [true, false],
            inverse: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            opacity: 0.75,
            function_range: Some([0.0, 1.0, 0.0, 1.0, 0.0, 1.0]),
        };
        let sidecar = PdfPaintSidecar {
            axial_shadings: vec![input.clone()],
            ..PdfPaintSidecar::default()
        };
        assert!(validate_pdf_paint_sidecar(&sidecar).is_ok());

        let svg = fixture(r##"<path id="pdf-shading-0" fill="#000000" d="M1 1 H11 V9 H1 Z"/>"##);
        let geometry = vector_svg_geometry_with_pdf_sidecar(&svg, &|| false, Some(&sidecar))
            .expect("known axial shading ID is consumed by its path paint");
        let attached = geometry
            .operations
            .iter()
            .find_map(|operation| match operation {
                SvgOperation::Paint(operation) => operation.paint.pdf_axial.as_ref(),
                _ => None,
            });
        assert_eq!(attached, Some(&input));
        let mut unknown = sidecar.clone();
        unknown.axial_shadings[0].id = "pdf-shading-missing".to_owned();
        assert!(vector_svg_geometry_with_pdf_sidecar(&svg, &|| false, Some(&unknown)).is_err());

        let mut invalid = input;
        invalid.exponent = f32::NAN;
        let sidecar = PdfPaintSidecar {
            axial_shadings: vec![invalid],
            ..PdfPaintSidecar::default()
        };
        assert!(validate_pdf_paint_sidecar(&sidecar).is_err());

        let mut unsafe_power = PdfAxialShadingInput {
            id: "pdf-shading-0".to_owned(),
            kind: PdfPaintKind::Fill,
            p0: [0.0, 0.0],
            p1: [10.0, 0.0],
            domain: [0.0, 1.0],
            function_domain: [0.0, 1.0e6],
            c0: [0.0; 3],
            c1: [1.0; 3],
            exponent: 1000.0,
            extend: [true, true],
            inverse: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            opacity: 1.0,
            function_range: None,
        };
        assert!(validate_pdf_paint_sidecar(&PdfPaintSidecar {
            axial_shadings: vec![unsafe_power.clone()],
            ..PdfPaintSidecar::default()
        })
        .is_err());

        unsafe_power.function_domain = [0.0, 1.0];
        unsafe_power.exponent = 2.5;
        unsafe_power.p1 = [1.0e-7, 0.0];
        assert!(validate_pdf_paint_sidecar(&PdfPaintSidecar {
            axial_shadings: vec![unsafe_power],
            ..PdfPaintSidecar::default()
        })
        .is_err());

        let mut invalid_domain = PdfAxialShadingInput {
            id: "pdf-shading-0".to_owned(),
            kind: PdfPaintKind::Fill,
            p0: [0.0, 0.0],
            p1: [10.0, 0.0],
            domain: [0.2, 0.8],
            function_domain: [0.0, 1.0],
            c0: [0.0; 3],
            c1: [1.0; 3],
            exponent: 2.5,
            extend: [true, true],
            inverse: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            opacity: 1.0,
            function_range: None,
        };
        invalid_domain.inverse[0] = f32::MAX;
        assert!(validate_pdf_paint_sidecar(&PdfPaintSidecar {
            axial_shadings: vec![invalid_domain.clone()],
            ..PdfPaintSidecar::default()
        })
        .is_err());
        invalid_domain.inverse = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        invalid_domain.function_domain = [0.3, 0.9];
        assert!(validate_pdf_paint_sidecar(&PdfPaintSidecar {
            axial_shadings: vec![invalid_domain],
            ..PdfPaintSidecar::default()
        })
        .is_err());

        let crop = resvg::tiny_skia::Transform::from_translate(-5.0, -7.0);
        assert_eq!(
            compose_pdf_canvas_inverse([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], crop).unwrap(),
            [1.0, 0.0, 5.0, 0.0, 1.0, 7.0]
        );
    }

    #[test]
    #[ignore = "requires native GPU; validates PDF Type 2 axial projection and byte resolve"]
    fn outlined_svg_pdf_axial_type2_matches_independent_scalar_pixels() {
        let svg = fixture(r##"<path id="pdf-shading-0" fill="#000000" d="M0 0 H20 V18 H0 Z"/>"##);
        let sidecar = PdfPaintSidecar {
            axial_shadings: vec![PdfAxialShadingInput {
                id: "pdf-shading-0".to_owned(),
                kind: PdfPaintKind::Fill,
                p0: [4.0, 0.0],
                p1: [14.0, 0.0],
                domain: [0.2, 0.8],
                function_domain: [0.0, 1.0],
                c0: [0.05, 0.2, 0.7],
                c1: [0.9, 0.8, 0.1],
                exponent: 2.5,
                extend: [false, false],
                inverse: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
                opacity: 0.75,
                function_range: None,
            }],
            ..PdfPaintSidecar::default()
        };
        let frame = render_vector_svg_with_pdf_paints(
            &svg,
            &sidecar,
            crate::document::Time::new(0, 24).unwrap(),
            32,
            false,
            &|| false,
        )
        .unwrap();
        let actual = frame.readback_image().unwrap();
        let alpha_byte = (0.75_f32 * 255.0 + 0.5).floor() as u32;
        let expected_at = |page_x: f32, page_y: f32| -> [f32; 4] {
            let raw_t = (page_x - 4.0) / 10.0;
            if !(0.0..=1.0).contains(&raw_t) || page_y >= 18.0 || page_x >= 20.0 {
                return [0.0; 4];
            }
            let shading_t = 0.2 + (0.8 - 0.2) * raw_t;
            let function_t = shading_t.clamp(0.0, 1.0);
            let factor = function_t.powf(2.5);
            let colors = [
                0.05 + (0.9 - 0.05) * factor,
                0.2 + (0.8 - 0.2) * factor,
                0.7 + (0.1 - 0.7) * factor,
            ];
            let straight_byte = colors.map(|color| {
                let premul = (color * 0.75 * 255.0 + 0.5).floor() as u32;
                ((premul * 255 + alpha_byte / 2) / alpha_byte).min(255) as u8
            });
            let alpha = alpha_byte as f32 / 255.0;
            let to_linear = |byte: u8| {
                let value = f32::from(byte) / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            [
                to_linear(straight_byte[0]) * alpha,
                to_linear(straight_byte[1]) * alpha,
                to_linear(straight_byte[2]) * alpha,
                alpha,
            ]
        };
        for [x, y] in [[1, 4], [5, 4], [10, 4], [18, 4]] {
            let expected = expected_at(x as f32 + 0.5, y as f32 + 0.5);
            let pixel = actual.pixels[(y * actual.width + x) as usize];
            for channel in 0..4 {
                assert!(
                    (pixel[channel] - expected[channel]).abs() <= 2e-5,
                    "PDF axial scalar mismatch at ({x},{y}) channel {channel}: GPU={} expected={}",
                    pixel[channel],
                    expected[channel]
                );
            }
        }

        let translated_svg = fixture(
            r##"<g transform="translate(5 3)"><path id="pdf-shading-0" fill="#000000" d="M0 0 H20 V18 H0 Z"/></g>"##,
        );
        let translated = render_vector_svg_with_pdf_paints(
            &translated_svg,
            &sidecar,
            crate::document::Time::new(0, 24).unwrap(),
            32,
            false,
            &|| false,
        )
        .unwrap();
        let translated = translated.readback_image().unwrap();
        let translated_expected = expected_at(5.5, 1.5);
        let translated_pixel = translated.pixels[(4 * translated.width + 10) as usize];
        for channel in 0..4 {
            assert!(
                (translated_pixel[channel] - translated_expected[channel]).abs() <= 2e-5,
                "translated PDF axial mismatch at (10,4) channel {channel}: GPU={} expected={}",
                translated_pixel[channel],
                translated_expected[channel]
            );
        }

        let scaled_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="2400" height="18" viewBox="0 0 2400 18"><path id="pdf-shading-0" fill="#000000" d="M0 0 H20 V18 H0 Z"/></svg>"##;
        let scaled = render_vector_svg_with_pdf_paints(
            scaled_svg.as_bytes(),
            &sidecar,
            crate::document::Time::new(0, 24).unwrap(),
            32,
            false,
            &|| false,
        )
        .unwrap();
        let scaled = scaled.readback_image().unwrap();
        assert_eq!([scaled.width, scaled.height], [2400, 18]);
        let scaled_expected = expected_at(8.5, 5.5);
        let scaled_pixel = scaled.pixels[(5 * scaled.width + 8) as usize];
        for channel in 0..4 {
            assert!(
                (scaled_pixel[channel] - scaled_expected[channel]).abs() <= 2e-5,
                "scaled PDF axial mismatch at (8,5) channel {channel}: GPU={} expected={}",
                scaled_pixel[channel],
                scaled_expected[channel]
            );
        }

        let above_uhd_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4800" height="36" viewBox="0 0 4800 36"><path id="pdf-shading-0" fill="#000000" d="M0 0 H20 V18 H0 Z"/></svg>"##;
        let above_uhd = render_vector_svg_with_pdf_paints(
            above_uhd_svg.as_bytes(),
            &sidecar,
            crate::document::Time::new(0, 24).unwrap(),
            32,
            false,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!([above_uhd.width, above_uhd.height], [3840, 29]);
        let authored_scale = 3840.0_f32 / 4800.0;
        let above_uhd_expected = expected_at(8.5 / authored_scale, 5.5 / authored_scale);
        let above_uhd_pixel = above_uhd.pixels[(5 * above_uhd.width + 8) as usize];
        for channel in 0..4 {
            assert!(
                (above_uhd_pixel[channel] - above_uhd_expected[channel]).abs() <= 2e-5,
                "above-UHD PDF axial mismatch at (8,5) channel {channel}: GPU={} expected={}",
                above_uhd_pixel[channel],
                above_uhd_expected[channel]
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks ordered SVG byte-composite parity"]
    fn outlined_svg_gpu_composite_matches_resvg_byte_boundary() {
        let svg = fixture(
            r##"<path fill="#f02040" fill-opacity="0.65" d="M1 1 L15 1 L15 15 L1 15 Z"/><path fill="#20d090" fill-opacity="0.35" d="M6 3 C14 2 18 8 13 16 L4 13 Z"/><path fill="#3040ff" fill-opacity="0.8" d="M9 0 L20 9 L8 18 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "base overlap fixture");
    }

    #[test]
    #[ignore = "requires native GPU; checks opaque-source AA optimization and nonopaque fallback"]
    fn outlined_svg_opaque_and_near_opaque_overlaps_match_resvg_bytes() {
        let opaque = fixture(
            r##"<path fill="#182838" d="M0 0 H24 V20 H0 Z"/><defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="20"><stop offset="0" stop-color="#f02040"/><stop offset="1" stop-color="#20d090"/></linearGradient></defs><path fill="url(#g)" d="M2.25 2.5 C18 1 22 10 14 18 H4 Z"/><path fill="#4050e0" d="M8 3 C18 2 20 11 13 17 H6 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&opaque, "globally opaque gradient and solid overlap");

        let near_opaque = fixture(
            r##"<path fill="#182838" d="M0 0 H24 V20 H0 Z"/><defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="20"><stop offset="0" stop-color="#f02040" stop-opacity="0.999"/><stop offset="1" stop-color="#20d090"/></linearGradient></defs><path fill="url(#g)" d="M2.25 2.5 C18 1 22 10 14 18 H4 Z"/><path fill="#4050e0" fill-opacity="0.999" d="M8 3 C18 2 20 11 13 17 H6 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&near_opaque, "near-opaque gradient and solid overlap");

        let mixed_alpha = fixture(
            r##"<path fill="#182838" d="M0 0 H24 V20 H0 Z"/><defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="20"><stop offset="0" stop-color="#f02040"/><stop offset="1" stop-color="#20d090" stop-opacity="0.75"/></linearGradient></defs><path fill="url(#g)" d="M2.25 2.5 C18 1 22 10 14 18 H4 Z"/><path fill="#4050e0" d="M8 3 C18 2 20 11 13 17 H6 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&mixed_alpha, "mixed-alpha gradient and solid overlap");

        let fractional_alpha = fixture(
            r##"<path fill="#182838" d="M0 0 H24 V20 H0 Z"/><defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="20"><stop offset="0" stop-color="#bc3456" stop-opacity="0.9"/><stop offset="1" stop-color="#d090e0" stop-opacity="0.9"/></linearGradient></defs><path fill="url(#g)" d="M2.25 2.5 C18 1 22 10 14 18 H4 Z"/><path fill="#bc3456" fill-opacity="0.9" d="M8 3 C18 2 20 11 13 17 H6 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &fractional_alpha,
            "90-percent premultiplication uses converted alpha byte",
        );
    }

    #[test]
    fn outlined_svg_clip_paths_build_bounded_union_and_intersection_ops() {
        let svg = fixture(
            r##"<defs>
                <clipPath id="left" clipPathUnits="userSpaceOnUse">
                    <path d="M1.25 1 H16.5 V19 H1.25 Z"/>
                    <path d="M11 2 C21 2 22 18 11 18 Z"/>
                </clipPath>
                <clipPath id="window" clipPathUnits="userSpaceOnUse" clip-path="url(#left)">
                    <path d="M4 3 H20 V17 H4 Z"/>
                </clipPath>
            </defs>
            <g clip-path="url(#left)" opacity="0.73">
                <path fill="#f02040" d="M0 0 H24 V20 H0 Z"/>
                <path fill="#20d090" d="M7 1 C21 1 23 17 8 19 Z"/>
            </g>
            <g clip-path="url(#window)">
                <path fill="#3040ff" d="M0 0 H24 V20 H0 Z"/>
            </g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let clip_ops = geometry
            .operations
            .iter()
            .filter_map(|operation| match operation {
                SvgOperation::ApplyClipMask { masks } => Some(masks),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(clip_ops.len(), 2);
        assert!(clip_ops
            .iter()
            .any(|masks| { masks.len() == 2 && masks.iter().all(|shapes| !shapes.is_empty()) }));
        assert!(clip_ops.iter().all(|masks| masks.len() <= 8));
    }

    #[test]
    fn outlined_svg_clip_shapes_share_the_document_operation_budget() {
        let repeated_paths = || {
            (0..2049)
                .map(|_| "<path d=\"M0 0 H1 V1 H0 Z\"/>")
                .collect::<String>()
        };
        let svg = format!(
            r###"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="20">
                <defs>
                    <clipPath id="a" clipPathUnits="userSpaceOnUse">{}</clipPath>
                    <clipPath id="b" clipPathUnits="userSpaceOnUse">{}</clipPath>
                </defs>
                <g clip-path="url(#a)"><path fill="#fff" d="M0 0 H20 V20 H0 Z"/></g>
                <g clip-path="url(#b)"><path fill="#fff" d="M0 0 H20 V20 H0 Z"/></g>
            </svg>"###,
            repeated_paths(),
            repeated_paths(),
        );
        assert!(outlined_text_geometry(svg.as_bytes()).is_err());
    }

    #[test]
    #[ignore = "requires native GPU; checks SVG clip union/intersection and group byte parity"]
    fn outlined_svg_clip_paths_match_resvg_bytes() {
        let svg = fixture(
            r##"<defs>
                <clipPath id="left" clipPathUnits="userSpaceOnUse">
                    <path d="M1.25 1 H16.5 V19 H1.25 Z"/>
                    <path d="M11 2 C21 2 22 18 11 18 Z"/>
                </clipPath>
                <clipPath id="window" clipPathUnits="userSpaceOnUse" clip-path="url(#left)">
                    <path d="M4 3 H20 V17 H4 Z"/>
                </clipPath>
                <clipPath id="hole" clipPathUnits="userSpaceOnUse">
                    <path fill-rule="evenodd" d="M0 0 H24 V20 H0 Z M7 5 H17 V15 H7 Z"/>
                </clipPath>
                <clipPath id="object-box" clipPathUnits="objectBoundingBox">
                    <path d="M0 0 H0.63 V1 H0 Z"/>
                </clipPath>
                <clipPath id="moved" clipPathUnits="userSpaceOnUse" transform="translate(1 0) rotate(2 12 10)">
                    <path d="M1 2 H18 V18 H1 Z"/>
                </clipPath>
                <clipPath id="empty" clipPathUnits="userSpaceOnUse"></clipPath>
            </defs>
            <g clip-path="url(#left)" opacity="0.73">
                <path fill="#f02040" d="M0 0 H24 V20 H0 Z"/>
                <path fill="#20d090" d="M7 1 C21 1 23 17 8 19 Z"/>
            </g>
            <g clip-path="url(#window)">
                <path fill="#3040ff" d="M0 0 H24 V20 H0 Z"/>
            </g>
            <g clip-path="url(#hole)"><path fill="#e0a010" d="M0 0 H24 V20 H0 Z"/></g>
            <g transform="translate(2 1)" clip-path="url(#object-box)"><path fill="#40c0e0" d="M1 1 H20 V16 H1 Z"/></g>
            <g clip-path="url(#moved)"><path fill="#8040d0" d="M0 0 H24 V20 H0 Z"/></g>
            <g clip-path="url(#empty)"><path fill="#fff" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "clip union and linked intersection");
    }

    #[test]
    fn outlined_svg_simple_mask_subset_is_bounded_and_explicit() {
        let alpha_mask = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="alpha"><path fill="#d02040" d="M2 2 H16 V16 H2 Z"/></mask></defs><g mask="url(#m)"><path fill="#20c080" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        let alpha_geometry = outlined_text_geometry(&alpha_mask).unwrap();
        assert!(alpha_geometry
            .operations
            .iter()
            .any(|operation| { matches!(operation, SvgOperation::BeginMaskCanvas { mode: 1 }) }));
        assert!(alpha_geometry
            .operations
            .iter()
            .any(|operation| matches!(operation, SvgOperation::EndMaskCanvas)));

        let luminance_mask = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><path fill="white" d="M4 3 H19 V17 H4 Z"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert!(outlined_text_geometry(&luminance_mask).is_ok());

        let colored_luminance = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><path fill="#202020" fill-opacity="0.7" d="M4 3 H19 V17 H4 Z"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert!(outlined_text_geometry(&colored_luminance).is_ok());
    }

    #[test]
    #[ignore = "requires native GPU; checks bounded alpha and white luminance masks"]
    fn outlined_svg_simple_masks_match_resvg_bytes() {
        let alpha_mask = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="alpha"><path fill="#d02040" d="M2.25 2.5 C12 1 17 5 16 16 H2 Z"/></mask></defs><g mask="url(#m)"><path fill="#20c080" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&alpha_mask, "alpha mask gradient-compatible coverage");

        let luminance_mask = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><path fill="white" d="M3 1 H20 V18 H3 Z"/></mask></defs><g opacity="0.7" mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&luminance_mask, "white luminance mask");

        let colored_luminance = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><path fill="#6080c0" fill-opacity="0.7" d="M3 1 H20 V18 H3 Z"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&colored_luminance, "colored luminance mask opacity");

        let fractional_alpha = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="alpha"><path fill="#204080" fill-opacity="0.6" d="M3 1 H20 V18 H3 Z"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&fractional_alpha, "fractional alpha mask opacity");

        let white_then_black = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><path fill="white" d="M2 2 H20 V18 H2 Z"/><path fill="black" d="M2 2 H20 V18 H2 Z"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&white_then_black, "luminance mask white then black");

        let black_then_white = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><path fill="black" d="M2 2 H20 V18 H2 Z"/><path fill="white" d="M2 2 H20 V18 H2 Z"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&black_then_white, "luminance mask black then white");

        let gradient_luminance = fixture(
            r##"<defs><linearGradient id="mask-gradient" gradientUnits="userSpaceOnUse" x1="2" y1="2" x2="21" y2="18"><stop offset="0" stop-color="#102030" stop-opacity="0.25"/><stop offset="1" stop-color="#e0c080" stop-opacity="0.85"/></linearGradient><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><path fill="url(#mask-gradient)" d="M2 2 H22 V18 H2 Z"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&gradient_luminance, "gradient luminance mask");

        let embedded_png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP4z8DwHwgbGIC0w38gDwA+Gga7gEXrwwAAAABJRU5ErkJggg==";
        let image_alpha = fixture(&format!(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="alpha"><image x="2" y="1" width="20" height="18" href="data:image/png;base64,{embedded_png}"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##
        ));
        assert_gpu_matches_resvg_bytes(&image_alpha, "embedded PNG alpha mask");

        let image_luminance = fixture(&format!(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><image x="2" y="1" width="20" height="18" href="data:image/png;base64,{embedded_png}"/></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##
        ));
        assert_gpu_matches_resvg_bytes(&image_luminance, "embedded PNG luminance mask");

        let nested_opacity = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><g opacity="0.6"><path fill="#e0a040" d="M2 2 H21 V18 H2 Z"/><path fill="#204080" d="M8 4 H18 V16 H8 Z"/></g></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&nested_opacity, "nested opacity group in luminance mask");

        let nested_clip = fixture(
            r##"<defs><clipPath id="clip" clipPathUnits="userSpaceOnUse"><path d="M4 1 H20 V19 H4 Z"/></clipPath><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="alpha"><g clip-path="url(#clip)"><path fill="#c08040" d="M0 0 H24 V20 H0 Z"/></g></mask></defs><g mask="url(#m)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&nested_clip, "clipped child group in alpha mask");

        let nested_mask = fixture(
            r##"<defs><mask id="inner" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="alpha"><path fill="#fff" fill-opacity="0.55" d="M2 1 H17 V19 H2 Z"/></mask><mask id="outer" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><g mask="url(#inner)"><path fill="#80c040" d="M7 3 H22 V17 H7 Z"/></g></mask></defs><g mask="url(#outer)"><path fill="#e06020" d="M0 0 H24 V20 H0 Z"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&nested_mask, "nested alpha mask inside luminance mask");
    }

    #[test]
    #[ignore = "requires native GPU; compares isolated group blends inside alpha and luminance masks"]
    fn outlined_svg_mask_group_blends_match_resvg_bytes() {
        for (mask_type, mode) in [
            ("alpha", "multiply"),
            ("alpha", "soft-light"),
            ("alpha", "hue"),
            ("luminance", "screen"),
            ("luminance", "color-dodge"),
            ("luminance", "luminosity"),
        ] {
            let svg = fixture(&format!(
                r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="{mask_type}"><path fill="#40a0d0" fill-opacity="0.67" d="M1 1 H22 V19 H1 Z"/><g style="mix-blend-mode:{mode}" opacity="0.71"><path fill="#e03080" fill-opacity="0.73" d="M3 2 C20 1 21 18 5 18 Z"/><path fill="#30d060" fill-opacity="0.46" d="M9 3 H23 V16 H9 Z"/></g></mask></defs><path fill="#e8a020" fill-opacity="0.82" d="M0 0 H24 V20 H0 Z" mask="url(#m)"/>"##
            ));
            assert_gpu_matches_resvg_bytes(
                &svg,
                &format!("{mask_type} mask with {mode} isolated group"),
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks nested SVG image expansion and ordered raster content"]
    fn outlined_svg_nested_svg_images_match_resvg_bytes() {
        let nested_uri = "PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI4IiBoZWlnaHQ9IjYiIHZpZXdCb3g9IjIgMSA4IDYiPjxkZWZzPjxsaW5lYXJHcmFkaWVudCBpZD0iZyIgeDI9IjEwIiB5Mj0iNyI+PHN0b3Agc3RvcC1jb2xvcj0iI2QwMjA0MCIgc3RvcC1vcGFjaXR5PSIwLjM1Ii8+PHN0b3Agb2Zmc2V0PSIxIiBzdG9wLWNvbG9yPSIjMjBjMDgwIi8+PC9saW5lYXJHcmFkaWVudD48L2RlZnM+PHJlY3QgeD0iMiIgeT0iMSIgd2lkdGg9IjgiIGhlaWdodD0iNiIgZmlsbD0idXJsKCNnKSIvPjxpbWFnZSB4PSI0IiB5PSIyIiB3aWR0aD0iNCIgaGVpZ2h0PSI0IiBocmVmPSJkYXRhOmltYWdlL3BuZztiYXNlNjQsaVZCT1J3MEtHZ29BQUFBTlNVaEVVZ0FBQUFJQUFBQUNDQVlBQUFCeXRnMGtBQUFBRmtsRVFWUjRuR1A0ejhEd0h3Z2JHSUMwdzM4Z0R3QStHZ2E3Z0VYcnd3QUFBQUJKUlU1RXJrSmdnZz09Ii8+PC9zdmc+";
        let outer = fixture(&format!(
            r##"<path fill="#182838" d="M0 0 H24 V20 H0 Z"/><g opacity="0.73" transform="rotate(5 12 10)"><image x="2" y="1" width="20" height="18" href="data:image/svg+xml;base64,{nested_uri}"/></g>"##
        ));
        assert_imported_svg_matches_resvg_bytes(&outer, "nested SVG image with gradient and PNG");

        let nested_mask = fixture(&format!(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20" mask-type="luminance"><image x="2" y="1" width="20" height="18" href="data:image/svg+xml;base64,{nested_uri}"/></mask></defs><path fill="#e06020" d="M0 0 H24 V20 H0 Z" mask="url(#m)"/>"##
        ));
        assert_imported_svg_matches_resvg_bytes(
            &nested_mask,
            "nested SVG image inside luminance mask",
        );

        let sliced_viewport = fixture(&format!(
            r##"<path fill="#182838" d="M0 0 H24 V20 H0 Z"/><image x="2" y="1" width="20" height="18" preserveAspectRatio="xMidYMid slice" href="data:image/svg+xml;base64,{nested_uri}"/>"##
        ));
        assert_imported_svg_matches_resvg_bytes(
            &sliced_viewport,
            "nested SVG image with nonzero viewBox and sliced viewport",
        );

        // The nested document must first store into its own transparent
        // pixmap, including its group opacity and paint order, before the
        // parent applies its clip and opacity. This catches direct tree
        // expansion that happens to match when the nested tree has one layer.
        let overlapping_nested_uri = "PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIxMiIgaGVpZ2h0PSIxMCIgdmlld0JveD0iMSAxIDEyIDEwIj48ZGVmcz48Y2xpcFBhdGggaWQ9ImMiPjxwYXRoIGQ9Ik0wIDAgSDExIFYxMCBIMCBaIi8+PC9jbGlwUGF0aD48L2RlZnM+PGcgb3BhY2l0eT0iMC42NyIgY2xpcC1wYXRoPSJ1cmwoI2MpIj48cGF0aCBmaWxsPSIjZjAyMDQwIiBmaWxsLW9wYWNpdHk9IjAuNjEiIGQ9Ik0wIDAgSDkgVjkgSDAgWiIvPjxnIG9wYWNpdHk9IjAuNTMiPjxwYXRoIGZpbGw9IiMyMGQwOTAiIGZpbGwtb3BhY2l0eT0iMC43MiIgZD0iTTMgMSBDMTIgMCAxMiA5IDQgMTAgWiIvPjxwYXRoIGZpbGw9IiMzMDQwZmYiIGZpbGwtb3BhY2l0eT0iMC40NCIgZD0iTTEgMyBIMTAgVjggSDEgWiIvPjwvZz48L2c+PC9zdmc+";
        let nested_overlap = fixture(&format!(
            r##"<defs><clipPath id="parent"><path d="M3 2 H20 V18 H3 Z"/></clipPath></defs><path fill="#182838" d="M0 0 H24 V20 H0 Z"/><g opacity="0.74" clip-path="url(#parent)"><g opacity="0.61"><path fill="#d0a040" d="M0 0 H24 V20 H0 Z"/><image x="1" y="1" width="22" height="18" href="data:image/svg+xml;base64,{overlapping_nested_uri}"/></g></g>"##
        ));
        assert_imported_svg_matches_resvg_bytes(
            &nested_overlap,
            "nested SVG transparent isolation with overlapping opacity and parent clip",
        );
    }

    #[test]
    #[ignore = "requires native GPU; checks fractional paint/stroke byte compositing"]
    fn outlined_svg_fractional_opacity_strokes_match_resvg_bytes() {
        let svg = include_bytes!("../tests/fixtures/gpu_svg_fractional_compositing.svg");
        assert_gpu_matches_resvg_bytes(svg, "fractional fill/stroke fixture");
    }

    #[test]
    #[ignore = "requires native GPU; compares dashed path outlines with pinned resvg"]
    fn outlined_svg_dashed_strokes_match_resvg_bytes() {
        let stroke = fixture(
            r##"<path d="M1 3 C5 17 12 1 22 16" fill="none" stroke="#e06030" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="bevel" stroke-dasharray="4 2 1.5" stroke-dashoffset="-1.25"/>"##,
        );
        let tree =
            resvg::usvg::Tree::from_data_nested(&stroke, &resvg::usvg::Options::default()).unwrap();
        let resvg::usvg::Node::Path(path) = &tree.root().children()[0] else {
            panic!("expected dashed fixture path");
        };
        let outline =
            outlined_stroke_path(path.data(), path.stroke().unwrap(), path.abs_transform())
                .unwrap();
        let size = tree.size().to_int_size();
        let prepared = crate::vector_coverage::prepare_tiny_path_fill_centered(
            &outline,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            size.width(),
            size.height(),
            false,
        )
        .unwrap();
        let local_outline_segments = outline
            .segments()
            .filter(|segment| {
                let points: Vec<_> = match segment {
                    resvg::tiny_skia::PathSegment::MoveTo(point)
                    | resvg::tiny_skia::PathSegment::LineTo(point) => vec![*point],
                    resvg::tiny_skia::PathSegment::QuadTo(a, b) => vec![*a, *b],
                    resvg::tiny_skia::PathSegment::CubicTo(a, b, c) => vec![*a, *b, *c],
                    resvg::tiny_skia::PathSegment::Close => Vec::new(),
                };
                points
                    .iter()
                    .any(|point| point.x < 2.5 && (3.5..=6.5).contains(&point.y))
            })
            .collect::<Vec<_>>();
        eprintln!("SVG_DASH_OUTLINE_EDGE_INPUT near=(0,5): {local_outline_segments:?}");
        let prepared_edges_near = prepared
            .segments
            .iter()
            .enumerate()
            .filter_map(|(index, edge)| {
                let mut crossings = Vec::new();
                for subrow in 0..4 {
                    let scan_y = (5_i32 - prepared.bin_origin[1]) * 4 + subrow;
                    if scan_y < edge[2] || scan_y > edge[3] {
                        continue;
                    }
                    let fixed_x = edge[0] + (scan_y - edge[2]) * edge[1];
                    let global_x_q = (fixed_x >> 16) + prepared.bin_origin[0] * 4;
                    if (-8..=12).contains(&global_x_q) {
                        crossings.push((subrow, global_x_q, edge[5]));
                    }
                }
                (!crossings.is_empty()).then_some((index, *edge, crossings))
            })
            .collect::<Vec<_>>();
        eprintln!("SVG_DASH_PREPARED_EDGES near=(0,5): {prepared_edges_near:?}");
        eprintln!(
            "SVG_DASH_PREPARED_EVENT_REPLAY pixel=(0,5) alpha={}",
            prepared_row_event_coverage_at(&prepared, 0, 5)
        );
        let mut resvg_pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut resvg_pixmap.as_mut(),
        );
        let mut outline_pixmap =
            resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        let mut white = resvg::tiny_skia::Paint::default();
        white.set_color_rgba8(255, 255, 255, 255);
        outline_pixmap.as_mut().fill_path(
            &outline,
            &white,
            resvg::tiny_skia::FillRule::Winding,
            resvg::tiny_skia::Transform::identity(),
            None,
        );
        let first_alpha_mismatch = resvg_pixmap
            .data()
            .chunks_exact(4)
            .zip(outline_pixmap.data().chunks_exact(4))
            .position(|(resvg_pixel, outline_pixel)| resvg_pixel[3] != outline_pixel[3]);
        eprintln!(
            "SVG_DASH_OUTLINE_ALPHA expected_at120={} expanded_at120={} first_alpha_mismatch={first_alpha_mismatch:?}",
            resvg_pixmap.data()[120 * 4 + 3],
            outline_pixmap.data()[120 * 4 + 3],
        );
        assert_eq!(
            first_alpha_mismatch, None,
            "CPU expanded dashed outline must match Resvg coverage"
        );
        let flattened = crate::vector_coverage::tiny_path_flattened_coverage_reference(
            &outline,
            size.width(),
            size.height(),
        )
        .expect("prepared line geometry reference should stay bounded");
        let mut flattened_pixmap =
            resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        flattened_pixmap.as_mut().fill_path(
            &flattened,
            &white,
            resvg::tiny_skia::FillRule::Winding,
            resvg::tiny_skia::Transform::identity(),
            None,
        );
        let first_flattened_mismatch = resvg_pixmap
            .data()
            .chunks_exact(4)
            .zip(flattened_pixmap.data().chunks_exact(4))
            .position(|(expected, actual)| expected[3] != actual[3]);
        eprintln!(
            "SVG_DASH_FLATTENED_GEOMETRY target_expected={} target_flattened={} first_alpha_mismatch={first_flattened_mismatch:?}",
            resvg_pixmap.data()[120 * 4 + 3],
            flattened_pixmap.data()[120 * 4 + 3],
        );
        assert_gpu_matches_resvg_bytes(&stroke, "dashed stroke expansion");

        let masked = fixture(
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20"><path d="M1 3 C5 17 12 1 22 16" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round" stroke-dasharray="3 1.75" stroke-dashoffset="0.5"/></mask></defs><rect width="24" height="20" fill="#30a0d0" mask="url(#m)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&masked, "dashed stroke inside alpha mask");
    }

    #[test]
    #[ignore = "requires native GPU; checks TinySkia right-edge cubic clipping against Resvg"]
    fn outlined_svg_right_clipped_cubic_matches_resvg_bytes() {
        let svg =
            fixture(r##"<path fill="#d04080" d="M4 2 C10 2 22 3 30 9 C24 16 10 19 3 10 Z"/>"##);
        assert_gpu_matches_resvg_bytes(&svg, "right-clipped cubic path");
    }

    #[test]
    #[ignore = "requires native GPU; checks clipped quadratic direction against Resvg"]
    fn outlined_svg_clipped_quadratic_winding_matches_resvg_bytes() {
        let svg = fixture(
            r##"<path fill="#d04080" d="M-3 1 Q8 10 27 1 L27 9 L-3 9 Z"/><path fill="#40a0d0" d="M27 11 Q8 20 -3 11 L-3 19 L27 19 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "forward and reversed clipped quadratic contours");
    }

    #[test]
    fn svg_pattern_work_charges_expanded_filter_group_canvas() {
        let pattern_extents = [[6, 5]];
        let operations = [
            SvgOperation::BeginPatternCanvas { slot: 0 },
            SvgOperation::BeginOpacityGroup {
                opacity: 1.0,
                blend_mode: 0,
                origin: [0, 0],
                size: [6, 5],
            },
            SvgOperation::BeginOpacityGroup {
                opacity: 1.0,
                blend_mode: 0,
                origin: [-7, -5],
                size: [20, 15],
            },
            SvgOperation::ApplyColorMatrix {
                matrix: [0.0; 20],
                color_space: 0,
                input: SvgFilterInput::SourceGraphic,
                input_is_linear: false,
                result_slot: 0,
                final_result: false,
                subregion: [0, 0, 20, 15],
            },
            SvgOperation::EndOpacityGroup,
            SvgOperation::EndOpacityGroup,
            SvgOperation::EndPatternCanvas { slot: 0 },
        ];
        assert_eq!(
            svg_pattern_operations_work(&operations, [6, 5], &pattern_extents),
            Some(990)
        );
    }

    #[test]
    fn svg_pattern_work_admission_uses_clipped_operation_bounds() {
        assert_eq!(
            svg_pattern_accumulate_work(MAX_SVG_PATTERN_WORK - 2, 1),
            Some(MAX_SVG_PATTERN_WORK - 1)
        );
        assert_eq!(
            svg_pattern_accumulate_work(MAX_SVG_PATTERN_WORK - 1, 1),
            Some(MAX_SVG_PATTERN_WORK)
        );
        assert_eq!(
            svg_pattern_accumulate_work(MAX_SVG_PATTERN_WORK, 0),
            Some(MAX_SVG_PATTERN_WORK)
        );
        assert_eq!(svg_pattern_accumulate_work(MAX_SVG_PATTERN_WORK, 1), None);

        let content = (0..34)
            .map(|_| r##"<path d="M0 0 H1 V1 H0 Z" fill="#f08040"/>"##)
            .collect::<Vec<_>>()
            .join("");
        let svg = fixture(&format!(
            r##"<defs><pattern id="p" patternUnits="userSpaceOnUse" width="1920" height="1080">{content}</pattern></defs><path d="M0 0 H24 V20 H0 Z" fill="url(#p)"/>"##
        ));
        let geometry = vector_svg_geometry_cancelable(&svg, &|| false).unwrap();
        assert_eq!(
            geometry
                .operations
                .iter()
                .filter(|operation| matches!(operation, SvgOperation::BeginPatternCanvas { .. }))
                .count(),
            1
        );
    }

    #[test]
    #[ignore = "requires native GPU; checks linear gradient paint and coverage parity"]
    fn outlined_svg_linear_gradient_matches_resvg_bytes() {
        let svg = fixture(
            r##"<defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="20" spreadMethod="reflect"><stop offset="0" stop-color="#102030" stop-opacity="0.35"/><stop offset="0.4" stop-color="#e06020"/><stop offset="1" stop-color="#f0c080" stop-opacity="0.6"/></linearGradient></defs><path fill="url(#g)" d="M1 1 C18 0 20 6 18 18 L2 16 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "linear gradient fixture");
    }

    #[test]
    #[ignore = "requires native GPU; checks concentric radial gradient parity"]
    fn outlined_svg_radial_gradient_matches_resvg_bytes() {
        let svg = fixture(
            r##"<defs><radialGradient id="g" cx="45%" cy="50%" r="70%" spreadMethod="repeat"><stop offset="0" stop-color="#f03020" stop-opacity="0.45"/><stop offset="0.55" stop-color="#20c0e0"/><stop offset="1" stop-color="#101820" stop-opacity="0.75"/></radialGradient></defs><path fill="url(#g)" d="M0 0 L24 0 L24 20 L0 20 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "radial gradient fixture");
    }

    #[test]
    #[ignore = "requires native GPU; compares repeated pattern fill and stroke with pinned resvg"]
    fn outlined_svg_pattern_fill_and_stroke_matches_resvg_bytes() {
        let svg = fixture(
            r##"<defs><pattern id="p" patternUnits="userSpaceOnUse" x="-1.25" y="0.5" width="6" height="5" patternTransform="rotate(9)"><rect width="6" height="5" fill="#e04020"/><path d="M0 0 L6 5 M6 0 L0 5" fill="none" stroke="#2040e0" stroke-width="1.2"/></pattern></defs><path d="M2 2 C18 0 21 9 19 18 H3 Z" fill="url(#p)" stroke="url(#p)" stroke-width="2.5"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "repeated pattern fill and stroke");

        let translated = fixture(
            r##"<defs><pattern id="p" patternUnits="userSpaceOnUse" width="5" height="4" patternTransform="translate(0.25 0.5)"><rect width="5" height="4" fill="#d04020"/><path d="M0 1 H5 M2 0 V4" stroke="#2040e0" stroke-width="1"/></pattern></defs><path d="M1 1 H23 V19 H1 Z" fill="url(#p)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&translated, "fractionally translated repeated pattern");

        let object_bbox = fixture(
            r##"<defs><pattern id="p" width="0.35" height="0.4" patternUnits="objectBoundingBox" patternContentUnits="objectBoundingBox"><rect width="1" height="1" fill="#d04020"/><path d="M0 0 L1 1 M1 0 L0 1" stroke="#2040e0" stroke-width="0.08"/></pattern></defs><path d="M2 2 H21 V17 H2 Z" fill="url(#p)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&object_bbox, "objectBoundingBox repeated pattern");

        let view_box = fixture(
            r##"<defs><pattern id="p" x="-2.5" y="-1.25" width="7" height="6" patternUnits="userSpaceOnUse" viewBox="0 0 8 6" preserveAspectRatio="xMidYMid meet"><rect width="8" height="6" fill="#30a060"/><path d="M0 0 L8 6 M8 0 L0 6" stroke="#e0c020" stroke-width="0.8"/></pattern></defs><g transform="translate(1.5 0.75) scale(1.2 0.9)"><path d="M1 1 H21 V17 H1 Z" fill="url(#p)" stroke="url(#p)" stroke-width="1.7"/></g>"##,
        );
        let tile_tree =
            resvg::usvg::Tree::from_data_nested(&view_box, &resvg::usvg::Options::default())
                .unwrap();
        let pattern = tile_tree.patterns().first().unwrap();
        let root = pattern.root().clone();
        let bounds = root.abs_layer_bounding_box();
        let pattern_root = resvg::usvg::Node::Group(Box::new(root));
        let mut cpu_tile = resvg::tiny_skia::Pixmap::new(8, 5).unwrap();
        resvg::render_node(
            &pattern_root,
            resvg::tiny_skia::Transform::from_scale(1.2, 0.9).pre_translate(bounds.x(), bounds.y()),
            &mut cpu_tile.as_mut(),
        )
        .unwrap();
        eprintln!(
            "SVG_PATTERN_CPU_TILE size=[8,5] nearest_sample[3,1]={:?} row1={:?} bicubic_neighbor[3,2]={:?}",
            &cpu_tile.data()[(8 + 3) * 4..(8 + 4) * 4],
            &cpu_tile.data()[8 * 4..2 * 8 * 4],
            &cpu_tile.data()[(2 * 8 + 3) * 4..(2 * 8 + 4) * 4]
        );
        assert_gpu_matches_resvg_bytes(&view_box, "negative-origin viewBox pattern");

        let alpha_mask = fixture(
            r##"<defs><pattern id="p" patternUnits="userSpaceOnUse" width="6" height="5"><rect width="6" height="5" fill="#ffffff"/><path d="M0 0 L6 5" stroke="#000000" stroke-width="2"/></pattern><mask id="m" mask-type="alpha" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20"><path d="M0 0 H24 V20 H0 Z" fill="url(#p)"/></mask></defs><rect width="24" height="20" fill="#d05030" mask="url(#m)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&alpha_mask, "pattern-painted alpha mask");

        let luminance_mask = fixture(
            r##"<defs><pattern id="p" patternUnits="userSpaceOnUse" width="6" height="5"><rect width="6" height="5" fill="#e0e0e0"/><path d="M0 0 L6 5" stroke="#202020" stroke-width="2"/></pattern><mask id="m" mask-type="luminance" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20"><path d="M0 0 H24 V20 H0 Z" fill="url(#p)"/></mask></defs><rect width="24" height="20" fill="#30a0d0" mask="url(#m)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&luminance_mask, "pattern-painted luminance mask");

        let nested_tile = fixture(
            r##"<defs><clipPath id="c"><path d="M0 0 H6 V5 H0 Z"/></clipPath><mask id="tm" mask-type="alpha"><path d="M0 0 H6 V5 H0 Z" fill="#ffffff" fill-opacity="0.8"/></mask><filter id="f"><feGaussianBlur stdDeviation="0.35"/></filter><pattern id="p" patternUnits="userSpaceOnUse" width="6" height="5"><g clip-path="url(#c)" mask="url(#tm)" filter="url(#f)"><rect width="6" height="5" fill="#e04020"/><path d="M0 0 L6 5" stroke="#2040e0" stroke-width="1"/></g></pattern></defs><path d="M1 1 H23 V19 H1 Z" fill="url(#p)"/>"##,
        );
        let nested_tree =
            resvg::usvg::Tree::from_data_nested(&nested_tile, &resvg::usvg::Options::default())
                .unwrap();
        let nested_pattern = nested_tree.patterns().first().unwrap();
        let nested_root = nested_pattern.root().clone();
        let nested_node = resvg::usvg::Node::Group(Box::new(nested_root));
        let mut nested_cpu_tile = resvg::tiny_skia::Pixmap::new(6, 5).unwrap();
        resvg::render_node(
            &nested_node,
            resvg::tiny_skia::Transform::identity(),
            &mut nested_cpu_tile.as_mut(),
        )
        .unwrap();
        let nested_geometry = vector_svg_geometry_cancelable(&nested_tile, &|| false).unwrap();
        trace_geometry(&nested_geometry);
        eprintln!(
            "SVG_NESTED_PATTERN_CPU_TILE size=[6,5] rows={:?}",
            nested_cpu_tile
                .data()
                .chunks_exact(6 * 4)
                .collect::<Vec<_>>()
        );
        let filtered_probe = fixture_with_size(
            6,
            5,
            r##"<defs><filter id="f"><feGaussianBlur stdDeviation="0.35"/></filter></defs><g filter="url(#f)"><rect width="6" height="5" fill="#e04020"/><path d="M0 0 L6 5" stroke="#2040e0" stroke-width="1"/></g>"##,
        );
        let filtered_tree =
            resvg::usvg::Tree::from_data_nested(&filtered_probe, &resvg::usvg::Options::default())
                .unwrap();
        let mut filtered_pixmap = resvg::tiny_skia::Pixmap::new(6, 5).unwrap();
        resvg::render(
            &filtered_tree,
            resvg::tiny_skia::Transform::identity(),
            &mut filtered_pixmap.as_mut(),
        );
        let source_probe = fixture_with_size(
            6,
            5,
            r##"<rect width="6" height="5" fill="#e04020"/><path d="M0 0 L6 5" stroke="#2040e0" stroke-width="1"/>"##,
        );
        let source_tree =
            resvg::usvg::Tree::from_data_nested(&source_probe, &resvg::usvg::Options::default())
                .unwrap();
        let mut source_pixmap = resvg::tiny_skia::Pixmap::new(6, 5).unwrap();
        resvg::render(
            &source_tree,
            resvg::tiny_skia::Transform::identity(),
            &mut source_pixmap.as_mut(),
        );
        eprintln!(
            "SVG_NESTED_PATTERN_CPU_FILTER_TRACE size=[6,5] source={:?} filtered={:?}",
            &source_pixmap.data()[28..32],
            &filtered_pixmap.data()[28..32],
        );
        assert_gpu_matches_resvg_bytes(&nested_tile, "pattern tile with nested mask/filter/clip");
    }

    #[test]
    #[ignore = "requires native GPU; isolates viewBox pattern tile fill from stroke geometry"]
    fn outlined_svg_pattern_viewbox_fill_control_matches_resvg_bytes() {
        let svg = fixture(
            r##"<defs><pattern id="p" x="-2.5" y="-1.25" width="7" height="6" patternUnits="userSpaceOnUse" viewBox="0 0 8 6" preserveAspectRatio="xMidYMid meet"><rect width="8" height="6" fill="#30a060"/></pattern></defs><g transform="translate(1.5 0.75) scale(1.2 0.9)"><path d="M1 1 H21 V17 H1 Z" fill="url(#p)"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "viewBox pattern fill-only control");
    }

    #[test]
    #[ignore = "requires native GPU; isolates thin TinySkia hairline pattern stroke"]
    fn outlined_svg_pattern_hairline_transform_matches_resvg_bytes() {
        let svg = fixture(
            r##"<defs><pattern id="p" x="-2.5" y="-1.25" width="7" height="6" patternUnits="userSpaceOnUse" viewBox="0 0 8 6" preserveAspectRatio="xMidYMid meet"><path d="M0 0 L8 6 M8 0 L0 6" fill="none" stroke="#e0c020" stroke-width="0.8"/></pattern></defs><g transform="translate(1.5 0.75) scale(1.2 0.9)"><path d="M1 1 H21 V17 H1 Z" fill="url(#p)"/></g>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "viewBox pattern thin hairline stroke");
    }

    #[test]
    #[ignore = "requires native GPU; checks ordered hairline coverage inside SVG masks"]
    fn outlined_svg_mask_hairlines_match_resvg_bytes() {
        let alpha = fixture(
            r##"<defs><mask id="m" mask-type="alpha" maskUnits="userSpaceOnUse" x="1" y="1" width="22" height="18"><g transform="translate(0.25 0.5) scale(0.9 0.95)"><path d="M1.25 2.5 L22.75 17.25 M22 2 L2 17" fill="none" stroke="#d08040" stroke-width="0.7" stroke-opacity="0.63" stroke-linecap="butt"/></g></mask></defs><rect x="1" y="1" width="22" height="18" fill="#3090e0" mask="url(#m)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&alpha, "fractional multi-subpath alpha-mask hairline");

        let luminance = fixture(
            r##"<defs><mask id="m" mask-type="luminance" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="20"><g transform="translate(0.5 0.25) scale(0.92 0.88)"><path d="M1 1.5 L23 18.25 M22.5 1 L1.5 18" fill="none" stroke="#d0d0d0" stroke-width="0.8" stroke-opacity="0.71" stroke-linecap="butt"/></g></mask></defs><rect width="24" height="20" fill="#e05030" mask="url(#m)"/>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &luminance,
            "transformed multi-subpath luminance-mask hairline",
        );
    }

    #[test]
    #[ignore = "requires native GPU; checks the axis-aligned SVG hairline route"]
    fn outlined_svg_axis_aligned_hairline_matches_resvg_bytes() {
        let svg = fixture(
            r##"<path d="M2.25 7.28125 H21.5" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&svg, "axis-aligned subpixel hairline");

        let integer_endpoint = fixture(
            r##"<path d="M2.25 4 H20" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&integer_endpoint, "hairline with integer endpoint");

        let top_edge = fixture(
            r##"<path d="M2 0 H21" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&top_edge, "horizontal hairline on top edge");

        let left_edge = fixture(
            r##"<path d="M0 2 V18" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&left_edge, "vertical hairline on left edge");

        let diagonal = fixture(
            r##"<path d="M2.25 2.5 L21.5 16.75" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&diagonal, "sloped butt hairline");

        let square_caps = fixture(
            r##"<path d="M3.25 4.5 L20.75 15.25" fill="none" stroke="#40c080" stroke-width="0.7" stroke-linecap="square"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&square_caps, "sloped square-cap hairline");

        let round_caps = fixture(
            r##"<path d="M3.25 15.25 L20.75 4.5" fill="none" stroke="#40c080" stroke-width="0.7" stroke-linecap="round"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&round_caps, "sloped round-cap hairline");

        let vertical = fixture(
            r##"<path d="M8.28125 18 V2.25" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&vertical, "reversed vertical hairline");

        let clipped = fixture(
            r##"<path d="M-4 7.28125 H28" fill="none" stroke="#e04080" stroke-width="0.6" stroke-opacity="0.63" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&clipped, "clipped opacity-adjusted hairline");

        let tiled = fixture_with_size(
            160,
            160,
            r##"<path d="M130.25 132.28125 H151.5" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&tiled, "hairline in coverage tile beyond x/y 128");

        let cubic = fixture(
            r##"<path d="M2.25 17.5 C6.75 1.25 18.25 1.25 21.5 16.75" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&cubic, "TinySkia-subdivided cubic hairline");

        let hd = fixture_with_size(
            1920,
            1080,
            r##"<path d="M-128 511.28125 H1920" fill="none" stroke="#e04080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&hd, "HD hairline across long tile-rebased span");

        let uhd = fixture_with_size(
            3840,
            2160,
            r##"<path d="M-64 100.375 L3840 2059.625" fill="none" stroke="#40c080" stroke-width="0.6" stroke-linecap="butt"/>"##,
        );
        assert_gpu_matches_scaled_vector_bytes(
            &uhd,
            "scaled UHD diagonal hairline across bounded tile spans",
        );
    }

    #[test]
    #[ignore = "requires native GPU; checks focal and two-circle radial gradient parity"]
    fn outlined_svg_focal_radial_gradients_match_resvg_bytes() {
        let offset_focus = fixture(
            r##"<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="12" cy="10" r="15" fx="7" fy="6" fr="2" gradientTransform="rotate(7 12 10)" spreadMethod="reflect"><stop offset="0" stop-color="#f03020" stop-opacity="0.35"/><stop offset="0.55" stop-color="#20c0e0"/><stop offset="1" stop-color="#101820" stop-opacity="0.75"/></radialGradient></defs><path fill="url(#g)" d="M0 0 H24 V20 H0 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(
            &offset_focus,
            "radial gradient with offset focal point and focal radius",
        );

        let smaller_branch = fixture(
            r##"<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="12" cy="10" r="14" fx="22" fy="10" fr="0" spreadMethod="repeat"><stop offset="0" stop-color="#f03020"/><stop offset="0.4" stop-color="#20c0e0" stop-opacity="0.7"/><stop offset="1" stop-color="#101820"/></radialGradient></defs><path fill="url(#g)" d="M0 0 H24 V20 H0 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&smaller_branch, "focal gradient smaller-circle branch");

        let concentric_inner_radius = fixture(
            r##"<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="12" cy="10" r="14" fx="12" fy="10" fr="3" spreadMethod="pad"><stop offset="0" stop-color="#f03020"/><stop offset="1" stop-color="#101820"/></radialGradient></defs><path fill="url(#g)" d="M0 0 H24 V20 H0 Z"/>"##,
        );
        assert_gpu_matches_resvg_bytes(&concentric_inner_radius, "concentric two-radius gradient");
    }

    #[test]
    #[ignore = "requires native GPU; checks isolated nested group opacity byte parity"]
    fn outlined_svg_nested_group_opacity_matches_resvg_bytes() {
        let svg = fixture(
            r##"<path fill="#182838" d="M0 0 H24 V20 H0 Z"/><g opacity="0.63"><path fill="#f02040" d="M2 2 H17 V17 H2 Z"/><path fill="#20d090" d="M8 3 C18 1 21 10 14 18 H5 Z"/><g opacity="0.47"><path fill="#3040ff" d="M9 0 L22 8 L12 19 Z"/></g></g>"##,
        );
        trace_geometry_operations(&svg);
        assert_gpu_matches_resvg_bytes(&svg, "nested group opacity fixture");
    }

    #[test]
    #[ignore = "requires native GPU; checks TinySkia highp group-opacity tie rounding"]
    fn outlined_svg_group_opacity_uses_highp_nearest_even_store() {
        let svg = fixture(r##"<g opacity="0.5"><path fill="#010305" d="M1 1 H12 V12 H1 Z"/></g>"##);
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data_nested(&svg, &options).unwrap();
        let size = tree.size().to_int_size();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let pixel_offset = (5 * size.width() + 5) as usize * 4;
        assert_eq!(
            &pixmap.data()[pixel_offset..pixel_offset + 4],
            &[0, 2, 2, 128]
        );
        trace_geometry_operations(&svg);
        trace_group_at([1, 1]);
        assert_gpu_matches_resvg_bytes(&svg, "group opacity half-tie fixture");
        eprintln!("SVG_GROUP_HALF_TIE_SOURCE={:?}", take_group_trace());
    }

    #[test]
    #[ignore = "requires native GPU; localizes fractional SVG operation parity"]
    fn outlined_svg_fractional_operation_prefixes_match_resvg_bytes() {
        let first_fill = r##"<path fill="#d02040" fill-opacity="0.35" d="M2.25 2.5 C8 0.75 13.5 5 11.25 10.5 L3 13 Z"/>"##;
        let first_stroke = r##"<path fill="none" stroke="#2040e0" stroke-opacity="0.4" stroke-width="2.25" d="M2.25 2.5 C8 0.75 13.5 5 11.25 10.5 L3 13 Z"/>"##;
        let first = r##"<path fill="#d02040" fill-opacity="0.35" stroke="#2040e0" stroke-opacity="0.4" stroke-width="2.25" d="M2.25 2.5 C8 0.75 13.5 5 11.25 10.5 L3 13 Z"/>"##;
        let second = r##"<path fill="#20c080" fill-opacity="0.65" paint-order="stroke fill" stroke="#f0b020" stroke-opacity="0.55" stroke-width="1.5" d="M7 3 L21.5 5.25 L16 17.5 L6.5 13 Z"/>"##;
        let third = r##"<path fill="#3040ff" fill-opacity="0.27" d="M10.25 1.5 C17 2 20 9 14 15.75 L9 10 Z"/>"##;
        for (label, body) in [
            ("first fill only", first_fill.to_owned()),
            ("first stroke only", first_stroke.to_owned()),
            ("first stroked path", first.to_owned()),
            ("second operation prefix", format!("{first}{second}")),
            ("third operation prefix", format!("{first}{second}{third}")),
        ] {
            assert_gpu_matches_resvg_bytes(&fixture(&body), label);
        }
    }

    #[test]
    #[ignore = "requires native GPU; compares raw fill coverage to TinySkia bytes"]
    fn outlined_svg_white_fill_coverage_matches_tiny_skia_bytes() {
        use crate::document::Time;

        let svg =
            fixture(r##"<path fill="#ffffff" d="M2.25 2.5 C8 0.75 13.5 5 11.25 10.5 L3 13 Z"/>"##);
        let geometry = outlined_text_geometry(&svg).unwrap();
        let operation = expect_paint(geometry.operations.first().unwrap());
        assert_eq!(operation.kind, SvgPaintKind::Fill);
        let prepared = crate::vector_coverage::prepare_tiny_path_fill_centered(
            &operation.path,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            geometry.width,
            geometry.height,
            false,
        )
        .unwrap();
        let scan_y = (5 - prepared.bin_origin[1] as i32) * 4;
        let origin_raw_x = prepared.bin_origin[0] as i32 * 4 * 65_536;
        for (index, edge) in prepared.segments.iter().enumerate() {
            if scan_y < edge[2] || scan_y > edge[3] {
                continue;
            }
            let relative_raw = edge[0] + (scan_y - edge[2]) * edge[1];
            let global_raw = relative_raw + origin_raw_x;
            let whole = relative_raw >> 16;
            let rounded = whole
                + if (relative_raw & 65_535) >= 32_768 {
                    1
                } else {
                    0
                };
            eprintln!(
                "WHITE_FILL_ROW20_EDGE index={index} global_raw={global_raw} relative_raw={relative_raw} fixed_x={} slope={} first={} last={} winding={} rounded_q={rounded}",
                edge[0], edge[1], edge[2], edge[3], edge[5]
            );
        }
        let mut expected = resvg::tiny_skia::Pixmap::new(geometry.width, geometry.height).unwrap();
        let mut paint = resvg::tiny_skia::Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        expected.as_mut().fill_path(
            &operation.path,
            &paint,
            match operation.rule {
                SvgFillRule::Winding => resvg::tiny_skia::FillRule::Winding,
                SvgFillRule::EvenOdd => resvg::tiny_skia::FillRule::EvenOdd,
            },
            resvg::tiny_skia::Transform::identity(),
            None,
        );
        let actual = render_outlined_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!(
            [actual.width, actual.height],
            [geometry.width, geometry.height]
        );
        for (index, (pixel, expected)) in actual
            .pixels
            .iter()
            .zip(expected.data().chunks_exact(4))
            .enumerate()
        {
            let gpu_alpha = (pixel[3].clamp(0.0, 1.0) * 255.0).round() as u8;
            assert_eq!(
                gpu_alpha, expected[3],
                "white fill coverage differs at pixel {index}: GPU byte={gpu_alpha}, TinySkia byte={}",
                expected[3]
            );
        }
        assert_eq!(expected.data()[130 * 4 + 3], 239);
    }

    #[test]
    #[ignore = "requires native GPU; compares prepared stroke outline coverage directly"]
    fn outlined_svg_gpu_coverage_matches_tiny_skia_on_prepared_stroke_outline() {
        use crate::document::Time;
        let svg = fixture(
            r##"<path fill="none" stroke="#ffffff" stroke-opacity="1" stroke-width="2.25" d="M2.25 2.5 C8 0.75 13.5 5 11.25 10.5 L3 13 Z"/>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let operation = expect_paint(geometry.operations.first().unwrap());
        let mut expected = resvg::tiny_skia::Pixmap::new(geometry.width, geometry.height).unwrap();
        let mut paint = resvg::tiny_skia::Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        expected.as_mut().fill_path(
            &operation.path,
            &paint,
            resvg::tiny_skia::FillRule::Winding,
            resvg::tiny_skia::Transform::identity(),
            None,
        );
        let actual = render_outlined_svg(&svg, Time::new(0, 24).unwrap(), 32, false, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let prepared = crate::vector_coverage::prepare_tiny_path_fill_centered(
            &operation.path,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            geometry.width,
            geometry.height,
            true,
        )
        .unwrap();
        let trace_subrow = |scan_y: i32, include_left_boundary: bool| {
            let left_q = (10 - prepared.bin_origin[0] as i32) * 4;
            let right_q = left_q + 4;
            let mut active = Vec::new();
            for edge in &prepared.segments {
                if scan_y < edge[2] || scan_y > edge[3] {
                    continue;
                }
                let x_fixed = edge[0] + (scan_y - edge[2]) * edge[1];
                let crossing = (x_fixed + 32_768) >> 16;
                active.push((crossing, edge[5]));
            }
            active.sort_by_key(|(crossing, _)| *crossing);
            let is_right = |crossing: i32| {
                if include_left_boundary {
                    crossing >= left_q
                } else {
                    crossing > left_q
                }
            };
            let mut winding = active
                .iter()
                .filter(|(crossing, _)| is_right(*crossing))
                .map(|(_, direction)| *direction)
                .sum::<i32>();
            let mut events = active
                .iter()
                .filter(|(crossing, _)| *crossing > left_q && *crossing < right_q)
                .copied()
                .collect::<Vec<_>>();
            events.sort_by_key(|(crossing, _)| *crossing);
            let mut alpha = 0u32;
            let mut cursor = left_q;
            let mut grouped = Vec::new();
            let mut event_index = 0;
            while event_index < events.len() {
                let crossing = events[event_index].0;
                let mut delta = 0;
                while event_index < events.len() && events[event_index].0 == crossing {
                    delta += events[event_index].1;
                    event_index += 1;
                }
                if winding != 0 {
                    let overlap = (crossing.min(right_q) - cursor.max(left_q)).max(0) as u32;
                    let increment = if overlap == 4 {
                        if scan_y & 3 == 3 {
                            63
                        } else {
                            64
                        }
                    } else {
                        overlap * 16
                    };
                    let sum = alpha + increment;
                    alpha = sum - (sum >> 8);
                }
                grouped.push((crossing, delta));
                winding -= delta;
                cursor = crossing;
            }
            if winding != 0 {
                let overlap = (right_q - cursor.max(left_q)).max(0) as u32;
                let increment = if overlap == 4 {
                    if scan_y & 3 == 3 {
                        63
                    } else {
                        64
                    }
                } else {
                    overlap * 16
                };
                let sum = alpha + increment;
                alpha = sum - (sum >> 8);
            }
            (alpha, active, grouped)
        };
        let diagnostic_trace = |target_y: i32| {
            (0..4)
                .map(|subrow| {
                    let scan_y = (target_y - prepared.bin_origin[1] as i32) * 4 + subrow;
                    let current = trace_subrow(scan_y, false);
                    let inclusive = trace_subrow(scan_y, true);
                    (scan_y, current, inclusive)
                })
                .collect::<Vec<_>>()
        };
        for (index, (pixel, expected)) in actual
            .pixels
            .iter()
            .zip(expected.data().chunks_exact(4))
            .enumerate()
        {
            if index == 82 || index == 226 {
                let target_y = if index == 82 { 3 } else { 9 };
                for subrow in 0..4 {
                    let scan_y = (target_y - prepared.bin_origin[1] as i32) * 4 + subrow;
                    let row_edges = prepared
                        .segments
                        .iter()
                        .enumerate()
                        .filter_map(|(edge_index, edge)| {
                            if scan_y < edge[2] || scan_y > edge[3] {
                                return None;
                            }
                            let raw = edge[0] + (scan_y - edge[2]) * edge[1];
                            Some((
                                edge_index,
                                raw,
                                edge[1],
                                edge[2],
                                edge[3],
                                edge[5],
                                (raw + 32_768) >> 16,
                            ))
                        })
                        .collect::<Vec<_>>();
                    eprintln!("GPU_STROKE_ROW scan_y={scan_y} edges={row_edges:?}");
                }
                let scan_y = (target_y - prepared.bin_origin[1] as i32) * 4 + 1;
                let origin_x_q = prepared.bin_origin[0] as i32 * 4;
                for (edge_index, edge) in prepared.segments.iter().enumerate() {
                    if scan_y < edge[2] || scan_y > edge[3] {
                        continue;
                    }
                    let relative_raw = edge[0] + (scan_y - edge[2]) * edge[1];
                    let global_raw = relative_raw + origin_x_q * 65_536;
                    eprintln!(
                        "GPU_PREP_EDGE row={scan_y} index={edge_index} raw={global_raw} relative_raw={relative_raw} fixed_x={} slope={} first={} last={} winding={} crossing={}",
                        edge[0],
                        edge[1],
                        edge[2],
                        edge[3],
                        edge[5],
                        (relative_raw + 32_768) >> 16
                    );
                }
            }
            let cpu_coverage = f32::from(expected[3]) / 255.0;
            assert!(
                (pixel[3] - cpu_coverage).abs() <= 2e-5,
                "prepared outline coverage differs at pixel {index}: GPU={} CPU byte={} subrow_trace={:?}",
                pixel[3],
                expected[3],
                if index == 82 || index == 226 {
                    Some(diagnostic_trace(if index == 82 { 3 } else { 9 }))
                } else {
                    None
                }
            );
        }
    }

    #[test]
    #[ignore = "diagnoses SVG stroke expansion separately from GPU fill coverage"]
    fn outlined_svg_stroke_outline_matches_tiny_skia_expansion() {
        let svg = fixture(
            r##"<path fill="none" stroke="#ffffff" stroke-opacity="1" stroke-width="2.25" d="M2.25 2.5 C8 0.75 13.5 5 11.25 10.5 L3 13 Z"/>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let operation = expect_paint(geometry.operations.first().unwrap());
        assert_eq!(operation.kind, SvgPaintKind::Stroke);

        let mut builder = resvg::tiny_skia::PathBuilder::new();
        builder.move_to(2.25, 2.5);
        builder.cubic_to(8.0, 0.75, 13.5, 5.0, 11.25, 10.5);
        builder.line_to(3.0, 13.0);
        builder.close();
        let centerline = builder.finish().unwrap();
        let stroke = resvg::tiny_skia::Stroke {
            width: 2.25,
            ..Default::default()
        };
        let independent_outline = centerline
            .stroke(&stroke, 1.0)
            .expect("TinySkia expands the reference stroke");
        assert_eq!(operation.path, independent_outline);
        assert_eq!(
            operation.path.segments().count(),
            independent_outline.segments().count()
        );
        assert_eq!(
            operation.path.compute_tight_bounds(),
            independent_outline.compute_tight_bounds()
        );
    }

    #[test]
    #[ignore = "requires native GPU; checks exact Pair64 products against binary64"]
    fn outlined_svg_pair64_multiply_unrolled_matches_f64_products() {
        use wgpu::util::DeviceExt;

        let context = crate::gpu_context::shared().expect("native GPU context");
        let one_bits = 1023u64 << 52;
        let ties = [
            (one_bits | 1, one_bits | (1 << 51)), // exact half, odd retained bit
            (one_bits | 3, one_bits | (1 << 51)), // exact half, even retained bit
        ];
        let max_fraction = (1u64 << 52) - 1;
        let mut cases = vec![
            (0.0f64, 1.75f64),
            (1.0, 1.0), // significand product highest bit 104
            (
                f64::from_bits((1023u64 << 52) | max_fraction),
                f64::from_bits((1023u64 << 52) | max_fraction),
            ), // highest bit 105
            (f64::from_bits(ties[0].0), f64::from_bits(ties[0].1)),
            (f64::from_bits(ties[1].0), f64::from_bits(ties[1].1)),
            (
                f64::from_bits((1000u64 << 52) | 0x000f_ffff_ffff_ffff),
                f64::from_bits((1026u64 << 52) | 0x0008_0000_0000_0001),
            ),
        ];
        let mut rng = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..256 {
            let mut next = || {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                rng
            };
            let a = (995u64 + next() % 58) << 52 | (next() & ((1u64 << 52) - 1));
            let b = (995u64 + next() % 58) << 52 | (next() & ((1u64 << 52) - 1));
            cases.push((f64::from_bits(a), f64::from_bits(b)));
        }
        let mut input_words = Vec::with_capacity(cases.len() * 4);
        let mut expected = Vec::with_capacity(cases.len());
        for (left, right) in &cases {
            let left = left.to_bits();
            let right = right.to_bits();
            input_words.extend([
                left as u32,
                (left >> 32) as u32,
                right as u32,
                (right >> 32) as u32,
            ]);
            expected.push(f64::from_bits(left) * f64::from_bits(right));
        }
        let input_bytes = input_words
            .iter()
            .flat_map(|word| word.to_ne_bytes())
            .collect::<Vec<_>>();
        let output_bytes = (cases.len() * 8) as u64;
        let mut reservation = context
            .reserve_transient(
                input_bytes.len() as u64 + output_bytes * 2,
                "SVG Pair64 multiply oracle",
            )
            .expect("small Pair64 oracle reservation");
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("SVG Pair64 multiply inputs"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("SVG Pair64 multiply outputs"),
            size: output_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("SVG Pair64 multiply readback"),
            size: output_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let library = SVG_GAUSSIAN_IIR_WGSL
            .split("@group(0) @binding(0)")
            .next()
            .expect("Pair64 library precedes its resource bindings");
        let source = format!(
            "{library}\n@group(0) @binding(0) var<storage, read> pair_input: array<u32>;\n@group(0) @binding(1) var<storage, read_write> pair_output: array<u32>;\n@compute @workgroup_size(64, 1, 1) fn main(@builtin(global_invocation_id) gid: vec3<u32>) {{ let i = gid.x; if (i >= arrayLength(&pair_output) / 2u) {{ return; }} let base = i * 4u; let left = U64Pair(pair_input[base], pair_input[base + 1u]); let right = U64Pair(pair_input[base + 2u], pair_input[base + 3u]); let product = pair_multiply_positive(left, right); pair_output[i * 2u] = product.lo; pair_output[i * 2u + 1u] = product.hi; }}"
        );
        let scope = context
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let module = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("SVG Pair64 multiply native oracle"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("SVG Pair64 multiply native oracle"),
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        if let Some(problem) = pollster::block_on(scope.pop()) {
            panic!("Pair64 multiply shader validation failed: {problem}");
        }
        let bind_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("SVG Pair64 multiply oracle bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("SVG Pair64 multiply oracle"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("SVG Pair64 multiply oracle"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups((cases.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, output_bytes);
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(30)),
            })
            .expect("Pair64 multiply completion");
        receiver
            .recv()
            .expect("Pair64 multiply map callback")
            .expect("Pair64 multiply mapping");
        let mapped = slice
            .get_mapped_range()
            .expect("Pair64 multiply mapped range");
        let mut mismatches = Vec::new();
        for (index, expected) in expected.iter().enumerate() {
            let lo = u32::from_le_bytes(mapped[index * 8..index * 8 + 4].try_into().unwrap());
            let hi = u32::from_le_bytes(mapped[index * 8 + 4..index * 8 + 8].try_into().unwrap());
            let actual_bits = u64::from(lo) | (u64::from(hi) << 32);
            if actual_bits != expected.to_bits() {
                mismatches.push((index, actual_bits, expected.to_bits()));
            }
        }
        assert!(
            mismatches.is_empty(),
            "Pair64 exact product mismatches: {mismatches:?}"
        );
    }

    #[test]
    #[ignore = "requires native GPU; verifies ordinary SVG clip rectangles retain resvg coverage"]
    fn outlined_svg_integer_clip_rectangle_retains_resvg_coverage() {
        let svg = fixture_with_size(
            40,
            8,
            r##"<defs><clipPath id="clip"><path d="M4 1 H36 V7 H4 Z"/></clipPath></defs><g clip-path="url(#clip)"><rect x="1.25" y="1" width="36" height="6" fill="#d02040"/></g>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        assert!(geometry.operations.iter().any(|operation| matches!(
            operation,
            SvgOperation::ApplyClipMask { masks } if !masks.is_empty()
        )));
        crate::gpu_axis_rect::reset_analytic_dispatch_count();
        assert_gpu_matches_resvg_bytes(&svg, "ordinary SVG integer clip rectangle");
        assert_eq!(
            crate::gpu_axis_rect::analytic_dispatch_count(),
            0,
            "ordinary SVG clip rectangles must retain the resvg geometry route"
        );
    }

    #[test]
    #[ignore = "requires native GPU; verifies the PDF-only area guard at the outlined SVG callsite"]
    fn outlined_svg_fractional_root_rectangle_keeps_resvg_row_coverage() {
        // This is ordinary SVG input with no PDF sidecar. Its x=132/7 edge
        // crosses pixel 18 by 1/7; the adjacent pixel 17 remains outside.
        let svg = fixture_with_size(
            40,
            8,
            r##"<rect x="18.85714285714286" y="1" width="18" height="6" fill="#d02040"/>"##,
        );
        let geometry = outlined_text_geometry(&svg).unwrap();
        let operation = expect_paint(geometry.operations.first().unwrap());
        assert_eq!(operation.kind, SvgPaintKind::Fill);
        assert!(
            operation.paint.pdf_rgba.is_none(),
            "fixture must remain ordinary SVG"
        );

        crate::gpu_axis_rect::reset_analytic_dispatch_count();
        // Reuse the established strict, pixel-by-pixel resvg comparison.
        assert_gpu_matches_resvg_bytes(&svg, "ordinary SVG non-PDF non-dyadic root rectangle");

        // Explicitly witness fractional coverage at (18,3) and no coverage at
        // (17,3) in the actual outlined renderer. The strict helper above
        // checks every corresponding premultiplied-linear channel against the
        // packed resvg oracle with its existing tolerance.
        let actual = render_outlined_svg(
            &svg,
            crate::document::Time::new(0, 24).unwrap(),
            32,
            false,
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!([actual.width, actual.height], [40, 8]);
        let edge_alpha = actual.pixels[(3 * actual.width + 18) as usize][3];
        let outside_alpha = actual.pixels[(3 * actual.width + 17) as usize][3];
        assert!(edge_alpha > 0.0, "fractional edge pixel must have coverage");
        assert_eq!(
            outside_alpha, 0.0,
            "adjacent exterior pixel must be transparent"
        );
        assert_eq!(
            crate::gpu_axis_rect::analytic_dispatch_count(),
            0,
            "ordinary SVG must not enter the PDF analytic rectangle route"
        );
    }
}
