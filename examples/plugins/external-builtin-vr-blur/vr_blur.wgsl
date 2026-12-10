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


const pi: f32 = 3.141592653589793;

struct Eye {
    origin: vec2<i32>,
    size: vec2<i32>,
}

fn eye_at(pixel: vec2<i32>, packing: u32) -> Eye {
    let full = vec2<i32>(i32(params.width), i32(params.height));
    let axis = vec2<i32>(select(0, 1, packing == 2u), select(0, 1, packing == 1u));
    let split = (full / 2) * axis;
    let second = dot(vec2<f32>(pixel), vec2<f32>(axis)) >= f32(split.x + split.y);
    let offset = select(vec2<i32>(0), split, second);
    let size = select(full - split, full * (vec2<i32>(1) - axis) + split,
        !second && (split.x + split.y > 0));
    return Eye(offset, size);
}

fn panorama_tap(p: vec2<i32>, eye: Eye) -> vec4<f32> {
    // Reflect across each pole and rotate longitude 180 degrees on the
    // neighboring hemisphere. Wrapping never crosses into the other eye.
    let period = 2 * eye.size.y;
    let y = (p.y % period + period) % period;
    let across = y >= eye.size.y;
    let x = p.x + select(0, eye.size.x / 2, across);
    let wrapped = (x % eye.size.x + eye.size.x) % eye.size.x;
    return textureLoad(source, eye.origin + vec2<i32>(wrapped, select(y, period - 1 - y, across)), 0);
}

fn direction(uv: vec2<f32>) -> vec3<f32> {
    let lon = (2.0 * uv.x - 1.0) * pi;
    let lat = (0.5 - uv.y) * pi;
    let c = cos(lat);
    return vec3<f32>(sin(lon) * c, sin(lat), cos(lon) * c);
}

fn rotated_sample(d: vec3<f32>, eye: Eye) -> vec4<f32> {
    let lon = atan2(d.x, d.z);
    let lat = asin(clamp(d.y, -1.0, 1.0));
    let xy = vec2<f32>(0.5 + lon / (2.0 * pi), 0.5 - lat / pi) * vec2<f32>(eye.size) - 0.5;
    let p = vec2<i32>(floor(xy));
    let f = fract(xy);
    let a = mix(panorama_tap(p, eye), panorama_tap(p + vec2<i32>(1, 0), eye), f.x);
    let b = mix(panorama_tap(p + vec2<i32>(0, 1), eye), panorama_tap(p + vec2<i32>(1, 1), eye), f.x);
    return mix(a, b, f.y);
}
fn blur_panorama(p: vec2<i32>, eye: Eye, radius: f32) -> vec4<f32> {
    let lat = (0.5 - (f32(p.y) + 0.5) / f32(eye.size.y)) * pi;
    let latitude_scale = 1.0 / max(0.125, cos(lat));
    let extent = vec2<f32>(radius * latitude_scale, radius);
    let axis = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), params.stage_index == 0u);
    let spacing = axis * extent * 0.25;
    var accum = panorama_tap(p, eye) * 0.227027027;
    let weights = array<f32,4>(0.194594595, 0.121621622, 0.054054054, 0.016216216);
    for (var i = 1u; i <= 4u; i++) {
        let delta = vec2<i32>(round(spacing * f32(i)));
        accum += weights[i-1u] * (panorama_tap(p - delta, eye) + panorama_tap(p + delta, eye));
    }
    return accum;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let eye = eye_at(pixel, u32(control(0u)));
    let local = pixel - eye.origin;
    let input = textureLoad(source, pixel, 0);
    let radius = control(1u);
    if radius <= 0.5 {
        textureStore(destination, pixel, input);
        return;
    }
    textureStore(destination, pixel, blur_panorama(local, eye, radius));
}
