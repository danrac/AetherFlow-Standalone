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

fn hash3(cell: vec3<i32>, seed: u32) -> f32 {
    let p = bitcast<vec3<u32>>(cell);
    var n = seed ^ (p.x * 0x9e3779b1u) ^ (p.y * 0x85ebca77u) ^ (p.z * 0xc2b2ae3du);
    n = (n ^ (n >> 16u)) * 0x7feb352du;
    n = (n ^ (n >> 15u)) * 0x846ca68bu;
    return f32((n ^ (n >> 16u)) >> 8u) * (1.0 / 16777216.0);
}

fn value3(position: vec3<f32>, seed: u32) -> f32 {
    let i = vec3<i32>(floor(position));
    let f = fract(position);
    let w = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i, seed), hash3(i + vec3<i32>(1, 0, 0), seed), w.x);
    let b = mix(hash3(i + vec3<i32>(0, 1, 0), seed), hash3(i + vec3<i32>(1, 1, 0), seed), w.x);
    let c = mix(hash3(i + vec3<i32>(0, 0, 1), seed), hash3(i + vec3<i32>(1, 0, 1), seed), w.x);
    let d = mix(hash3(i + vec3<i32>(0, 1, 1), seed), hash3(i + vec3<i32>(1, 1, 1), seed), w.x);
    return mix(mix(a, b, w.y), mix(c, d, w.y), w.z);
}

fn rotate_domain(d: vec3<f32>, angles: vec3<f32>) -> vec3<f32> {
    let c = cos(angles);
    let s = sin(angles);
    let x = vec3<f32>(d.x, d.y*c.x-d.z*s.x, d.y*s.x+d.z*c.x);
    let y = vec3<f32>(x.x*c.y+x.z*s.y, x.y, x.z*c.y-x.x*s.y);
    return vec3<f32>(y.x*c.z-y.y*s.z, y.x*s.z+y.y*c.z, y.z);
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let eye = eye_at(pixel, u32(control(0u)));
    let local = pixel - eye.origin;
    let input = textureLoad(source, pixel, 0);
    let opacity = control(15u) * 0.01;
    if opacity <= 0.0 || input.a <= 0.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let uv = (vec2<f32>(local) + 0.5) / vec2<f32>(eye.size);
    let unit = rotate_domain(direction(uv), radians(vec3<f32>(control(8u), control(9u), control(10u))));
    let field = unit * (400.0 / control(7u));
    let evolution = control(6u) / 90.0 + params.time_seconds * control(16u);
    let phase = vec3<f32>(0.17, 0.39, 0.51) * evolution;
    let count = clamp(control(5u), 1.0, 8.0);
    let style = u32(control(1u));
    let seed = u32(control(13u));
    var sum = 0.0;
    var total = 0.0;
    var frequency = 1.0;
    var gain = 1.0;
    for (var octave = 0u; octave < 8u; octave += 1u) {
        let weight = gain * clamp(count - f32(octave), 0.0, 1.0);
        if weight <= 0.0 { break; }
        let signal = value3(field * frequency + phase, seed + 1013u * octave);
        var value = signal;
        let center = abs(2.0 * signal - 1.0);
        switch style {
            case 1u: { value = center; }
            case 2u: { value = sqrt(center); }
            case 3u: { value = (1.0 - center) * (1.0 - center); }
            default: {}
        }
        sum += value * weight;
        total += weight;
        frequency *= 100.0 / control(12u);
        gain *= control(11u) * 0.01;
    }
    var level = (sum / total - 0.5) * control(2u) * 0.01 + 0.5 + control(3u) * 0.01;
    if control(4u) > 0.5 { level = 1.0 - level; }
    if params.hdr == 0u { level = clamp(level, 0.0, 1.0); }
    var effect = vec3<f32>(level);
    let original = input.rgb / input.a;
    switch u32(control(14u)) {
        case 1u: { effect *= original; }
        case 2u: { effect = original + effect - original * effect; }
        default: {}
    }
    let result = mix(original, effect, opacity);
    textureStore(destination, pixel, vec4<f32>(result * input.a, input.a));
}
