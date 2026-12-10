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

// A layer contribution supplies an affine from target pixel centers to its
// original source bounds. Plain Image nodes use the input canvas bounds.
fn wrap_axis(tile: f32) -> f32 {
    let whole = floor(tile);
    let fraction = tile - whole;
    let odd = whole - 2.0 * floor(whole * 0.5) > 0.5;
    return select(fraction, 1.0 - fraction, control(6u) > 0.5 && odd);
}

fn sample_at(position: vec2<f32>) -> vec4<f32> {
    let lower = vec2<i32>(floor(position));
    let fraction = fract(position);
    let size = vec2<i32>(i32(params.width), i32(params.height));
    let limit = size - vec2<i32>(1);
    let lo = clamp(lower, vec2<i32>(0), limit);
    let hi = clamp(lower + vec2<i32>(1), vec2<i32>(0), limit);
    let first = mix(textureLoad(source, lo, 0), textureLoad(source, vec2<i32>(hi.x, lo.y), 0), fraction.x);
    let second = mix(textureLoad(source, vec2<i32>(lo.x, hi.y), 0), textureLoad(source, hi, 0), fraction.x);
    let inside = all(position >= vec2<f32>(-0.5)) && all(position <= vec2<f32>(size) - vec2<f32>(0.5));
    return select(vec4<f32>(0.0), mix(first, second, fraction.y), inside);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let to_local = mat2x2<f32>(vec2<f32>(control(32u), control(33u)),
                               vec2<f32>(control(34u), control(35u)));
    let translation = vec2<f32>(control(36u), control(37u));
    let extent = vec2<f32>(control(38u), control(39u));
    let point = to_local * vec2<f32>(gid.xy) + translation + vec2<f32>(0.5);
    let centered = point / extent - vec2<f32>(0.5);
    let output_half = vec2<f32>(control(2u), control(3u)) * 0.005;
    var result = vec4<f32>(0.0);
    if all(abs(centered) <= output_half) {
        let center = vec2<f32>(control(4u), control(5u)) * 0.01;
        let tile_size = vec2<f32>(control(0u), control(1u)) * 0.01;
        var tile = (centered - center) / tile_size + vec2<f32>(0.5);
        let phase = control(7u) / 360.0;
        if control(8u) > 0.5 {
            tile.x += floor(tile.y) * phase;
        } else {
            tile.y += floor(tile.x) * phase;
        }

        // Clamp to actual source pixel centers before mapping back to the
        // resident contribution, so seams do not sample neighboring layers.
        let edge = min(vec2<f32>(0.5), vec2<f32>(0.5) / extent);
        let uv = clamp(vec2<f32>(wrap_axis(tile.x), wrap_axis(tile.y)), edge, 1.0 - edge);
        let local = uv * extent - vec2<f32>(0.5) - translation;
        let a = to_local[0];
        let b = to_local[1];
        let det = a.x * b.y - a.y * b.x;
        if abs(det) > 0.00000001 {
            let position = vec2<f32>(b.y * local.x - b.x * local.y, -a.y * local.x + a.x * local.y) / det;
            result = sample_at(position);
        }
    }
    textureStore(destination, vec2<i32>(gid.xy), result);
}
