struct Params {
    width: u32,
    height: u32,
    hdr: u32,
    parameter_count: u32,
    time_seconds: f32,
    stage_index: u32,
    pad0: u32,
    pad1: u32,
    values: array<vec4<f32>, 64>,
};

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn control(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}

fn tap(p:vec2<i32>,hi:vec2<i32>,repeat_edges:bool) -> vec4<f32> {
    if !repeat_edges && (any(p<vec2<i32>(0)) || any(p>hi)) { return vec4<f32>(0.0); }
    return textureLoad(source,clamp(p,vec2<i32>(0),hi),0);
}

// Each workgroup shares eight scanlines. A scanline contains the eight
// central pixels and up to 24 halo pixels on each side.
const tile_stride: u32 = 56u;
var<workgroup> scanlines: array<vec4<f32>, 448>;

@compute @workgroup_size(8, 8, 1)
fn main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
) {
    let pixel = vec2<i32>(gid.xy);
    let in_bounds = gid.x < params.width && gid.y < params.height;
    let radius = control(0u);
    let direction = u32(control(1u));
    let vertical = params.stage_index == 1u;
    if radius <= 0.1 || (direction == 1u && vertical) || (direction == 2u && !vertical) {
        if in_bounds { textureStore(destination, pixel, textureLoad(source, pixel, 0)); }
        return;
    }
    let sigma = max(0.05, radius / 3.0);
    let axis = select(vec2<i32>(1, 0), vec2<i32>(0, 1), vertical);
    let hi = vec2<i32>(i32(params.width) - 1, i32(params.height) - 1);
    let repeat_edges = control(2u) > 0.5;
    let halo = u32(ceil(radius));
    let tiled = halo <= 24u;
    let along = select(local.x, local.y, vertical);
    let line = select(local.y, local.x, vertical) * tile_stride;
    let center = line + along + halo;
    if tiled {
        let base = vec2<i32>(group.xy * 8u);
        let cross = vec2<i32>(i32(local.x), i32(local.y)) - axis * i32(along);
        for (var col = along; col < 8u + 2u * halo; col += 8u) {
            scanlines[line + col] = tap(base + cross + axis * (i32(col) - i32(halo)), hi, repeat_edges);
        }
        workgroupBarrier();
    }
    if !in_bounds { return; }
    let first = exp(-0.5 / (sigma * sigma));
    let growth = first * first;
    var factor = first;
    var weight = 1.0;
    var sum: vec4<f32>;
    var divisor = 1.0;
    if tiled {
        sum = scanlines[center];
        for (var i = 1u; i <= halo; i++) {
            weight *= factor;
            factor *= growth;
            sum += weight * (scanlines[center - i] + scanlines[center + i]);
            divisor += 2.0 * weight;
        }
    } else {
        sum = textureLoad(source, pixel, 0);
        for (var i = 1u; i <= halo; i++) {
            weight *= factor;
            factor *= growth;
            let q = axis * i32(i);
            sum += weight * (tap(pixel - q, hi, repeat_edges) + tap(pixel + q, hi, repeat_edges));
            divisor += 2.0 * weight;
        }
    }
    textureStore(destination, pixel, sum / divisor);
}
