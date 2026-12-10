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

fn point(index: u32) -> vec2<f32> {
    return vec2<f32>(control(index * 2u), control(index * 2u + 1u));
}

fn cubic(p0: vec2<f32>, p1: vec2<f32>, p2: vec2<f32>, p3: vec2<f32>, t: f32) -> mat2x2<f32> {
    let s = 1.0 - t;
    let value = p0 * (s * s * s) + p1 * (3.0 * s * s * t)
        + p2 * (3.0 * s * t * t) + p3 * (t * t * t);
    let tangent = 3.0 * ((p1 - p0) * (s * s) + (p2 - p1) * (2.0 * s * t) + (p3 - p2) * (t * t));
    return mat2x2<f32>(value, tangent);
}

// Blend the four cubic boundaries, subtracting the bilinear corner patch
// so each boundary is interpolated exactly.
fn surface(uv: vec2<f32>) -> mat3x2<f32> {
    let tl = point(0u);
    let tr = point(3u);
    let br = point(6u);
    let bl = point(9u);
    let u = uv.x;
    let v = uv.y;
    let top = cubic(tl, point(1u), point(2u), tr, u);
    let right = cubic(tr, point(4u), point(5u), br, v);
    let bottom = cubic(bl, point(8u), point(7u), br, u);
    let left = cubic(tl, point(11u), point(10u), bl, v);
    let bilinear = mix(mix(tl, tr, u), mix(bl, br, u), v);
    let px = mix(top[0], bottom[0], v) + mix(left[0], right[0], u) - bilinear;
    let dx = mix(top[1], bottom[1], v) + right[0] - left[0] - mix(tr - tl, br - bl, v);
    let dy = mix(left[1], right[1], u) + bottom[0] - top[0] - mix(bl - tl, br - tr, u);
    return mat3x2<f32>(dx, dy, px);
}

fn source_at(uv: vec2<f32>, dims: vec2<f32>) -> vec4<f32> {
    let p = clamp(uv * dims - 0.5, vec2<f32>(0.0), dims - 1.0);
    let lo = vec2<i32>(floor(p));
    let hi = min(lo + 1, vec2<i32>(dims) - 1);
    let f = fract(p);
    return mix(
        mix(textureLoad(source, lo, 0), textureLoad(source, vec2<i32>(hi.x, lo.y), 0), f.x),
        mix(textureLoad(source, vec2<i32>(lo.x, hi.y), 0), textureLoad(source, hi, 0), f.x),
        f.y);
}

fn determinant2(a: vec2<f32>, b: vec2<f32>) -> f32 {
    return a.x * b.y - a.y * b.x;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let dims = vec2<f32>(f32(params.width), f32(params.height));
    let destination_uv = (vec2<f32>(pixel) + 0.5) / dims;
    let x = point(3u) - point(0u);
    let y = point(9u) - point(0u);
    let origin_delta = destination_uv - point(0u);
    let det = determinant2(x, y);
    var uv = clamp(destination_uv, vec2<f32>(0.0), vec2<f32>(1.0));
    if abs(det) > 1e-5 {
        uv = clamp(vec2<f32>(determinant2(origin_delta, y), determinant2(x, origin_delta)) / det,
            vec2<f32>(-0.5), vec2<f32>(1.5));
    }
    var output_pixel = vec4<f32>(0.0);
    let iterations = u32(control(24u));
    for (var i = 0u; i <= iterations; i += 1u) {
        let query = surface(uv);
        let error = query[2] - destination_uv;
        let residual = abs(error * dims);
        let local_det = determinant2(query[0], query[1]);
        if max(residual.x, residual.y) < 0.02 {
            if abs(local_det) > 1e-5 && all(uv >= vec2<f32>(-1e-5)) && all(uv <= vec2<f32>(1.00001)) {
                output_pixel = source_at(uv, dims);
            }
            break;
        }
        if abs(local_det) <= 1e-5 { break; }
        let delta = vec2<f32>(determinant2(error, query[1]), determinant2(query[0], error)) / local_det;
        uv = clamp(uv - clamp(delta, vec2<f32>(-0.5), vec2<f32>(0.5)), vec2<f32>(-0.5), vec2<f32>(1.5));
    }
    textureStore(destination, pixel, output_pixel);
}
