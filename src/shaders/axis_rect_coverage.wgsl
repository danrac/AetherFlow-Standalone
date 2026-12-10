struct Params {
    dims: vec4<u32>, // tile width, tile height, global origin x, global origin y
    rect: vec4<f32>, // left, top, right, bottom; finite half-open device bounds
    mode: vec4<u32>, // byte-grid PDF mask, padding
}

@group(0) @binding(0) var coverage_out: texture_storage_2d<rgba32float, write>;
@group(0) @binding(1) var<uniform> params: Params;

fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    return max(0.0, min(a1, b1) - max(a0, b0));
}

fn byte_grid_code(overlap_fraction: f32) -> u32 {
    let code = clamp(ceil(clamp(overlap_fraction, 0.0, 1.0) * 256.0) - 1.0, 0.0, 255.0);
    return u32(code);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let x0 = f32(params.dims.z + gid.x);
    let y0 = f32(params.dims.w + gid.y);
    let x_overlap = overlap(x0, x0 + 1.0, params.rect.x, params.rect.z);
    let y_overlap = overlap(y0, y0 + 1.0, params.rect.y, params.rect.w);
    var coverage = x_overlap * y_overlap;
    if params.mode.x != 0u {
        let x_byte = byte_grid_code(x_overlap);
        let y_byte = byte_grid_code(y_overlap);
        let coverage_byte = (x_byte * y_byte) / 255u;
        coverage = f32(coverage_byte) / 255.0;
    }
    textureStore(coverage_out, vec2<i32>(gid.xy), vec4<f32>(0.0, 0.0, 0.0, clamp(coverage, 0.0, 1.0)));
}
