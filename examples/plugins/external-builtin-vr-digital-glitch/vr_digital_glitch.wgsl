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

fn jitter(band: u32, phase: u32, seed: u32) -> f32 {
    var h = band * 0x9e3779b1u ^ phase * 0x85ebca77u ^ seed;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) * (2.0 / 16777216.0) - 1.0;
}

fn shifted(unit: vec3<f32>, yaw: f32, pitch: f32) -> vec3<f32> {
    let tilt = vec3<f32>(unit.x, unit.y * cos(pitch) - unit.z * sin(pitch),
        unit.y * sin(pitch) + unit.z * cos(pitch));
    return vec3<f32>(tilt.x * cos(yaw) + tilt.z * sin(yaw), tilt.y,
        tilt.z * cos(yaw) - tilt.x * sin(yaw));
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let eye = eye_at(pixel, u32(control(0u)));
    let local = pixel - eye.origin;
    let input = textureLoad(source, pixel, 0);
    let amplitude = control(1u) * 0.01;
    if amplitude <= 0.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let uv = (vec2<f32>(local) + 0.5) / vec2<f32>(eye.size);
    let unit = direction(uv);
    let seed = u32(control(16u));
    let tick = bitcast<u32>(i32(floor(params.time_seconds * control(2u) + control(3u) / 360.0)));
    let band = u32(floor(uv.y * control(4u)));
    let level = jitter(band, tick, seed);
    let color_split = jitter(band, tick, seed ^ 0x9e3779b9u);
    var strength = amplitude;
    let radius = radians(control(14u));
    if radius > 0.0 {
        let aim = direction(vec2<f32>(0.5 + control(12u) / 360.0, 0.5 - control(13u) / 180.0));
        let delta = acos(clamp(dot(unit, aim), -1.0, 1.0));
        let feather = radians(control(15u));
        strength *= select(select(0.0, 1.0, delta <= radius),
            1.0 - smoothstep(max(0.0, radius - feather), radius, delta), feather > 1e-5);
    }
    if strength <= 0.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let yaw = radians(control(5u)) * level * strength;
    let pitch = radians(control(6u)) * level * strength;
    let split = radians(control(7u)) * color_split * strength;
    var result = input;
    if abs(yaw) + abs(pitch) + abs(split) > 0.0 {
        let shifted_center = rotated_sample(shifted(unit, yaw, pitch), eye);
        var red = shifted_center.r;
        var blue = shifted_center.b;
        if split != 0.0 {
            let red_sample = rotated_sample(shifted(unit, yaw - split, pitch), eye);
            let blue_sample = rotated_sample(shifted(unit, yaw + split, pitch), eye);
            red = red_sample.r / select(1.0, red_sample.a, red_sample.a > 0.0) * shifted_center.a;
            blue = blue_sample.b / select(1.0, blue_sample.a, blue_sample.a > 0.0) * shifted_center.a;
        }
        result = vec4<f32>(red, shifted_center.g, blue, shifted_center.a);
    }
    let scan = clamp(control(8u) * 0.01 * strength, 0.0, 1.0);
    let spacing = max(2, i32(control(9u)));
    if local.y % spacing == 0 {
        result = vec4<f32>(result.rgb * (1.0 - scan), result.a);
    }
    let block = vec2<u32>(local / max(1, i32(control(11u))));
    let noise = jitter(block.x + block.y * 65537u, tick, seed ^ 0x27d4eb2du);
    let grain = noise * control(10u) * 0.01 * strength * result.a;
    var color = result.rgb + vec3<f32>(grain);
    if params.hdr == 0u {
        color = clamp(color, vec3<f32>(0.0), vec3<f32>(result.a));
    }
    textureStore(destination, pixel, vec4<f32>(color, result.a));
}
