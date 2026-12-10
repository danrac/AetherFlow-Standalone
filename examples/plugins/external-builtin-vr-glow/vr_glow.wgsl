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
fn highlight(p: vec4<f32>) -> vec4<f32> {
    let luma_weights = vec3<f32>(0.2126,0.7152,0.0722);
    let straight = p.rgb / select(1.0,p.a,p.a>0.0);
    let luma = dot(straight,luma_weights);
    let threshold = control(1u) * 0.01;
    let strength = clamp((luma-threshold)/max(0.001,1.0-threshold),0.0,4.0);
    let rgb = max(vec3<f32>(0.0),mix(vec3<f32>(luma),straight,control(4u)*0.01));
    let tint = vec3<f32>(control(6u),control(7u),control(8u));
    let tinted = select(rgb,tint*luma,control(5u)>0.5);
    let scale = p.a * strength;
    return vec4<f32>(tinted*scale,scale);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let eye = eye_at(pixel, u32(control(0u)));
    let local = pixel - eye.origin;
    let input = textureLoad(source, pixel, 0);
    let brightness = control(3u) * 0.01;
    if brightness == 0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let radius = control(2u);
    let lat = (0.5 - (f32(local.y) + 0.5) / f32(eye.size.y)) * pi;
    let step = vec2<f32>(radius / max(0.125,cos(lat)),radius);
    let axial = array<vec2<f32>,8>(vec2<f32>(1.0,0.0),vec2<f32>(-1.0,0.0),vec2<f32>(0.0,1.0),vec2<f32>(0.0,-1.0),
        vec2<f32>(0.7071,0.7071),vec2<f32>(-0.7071,0.7071),vec2<f32>(0.7071,-0.7071),vec2<f32>(-0.7071,-0.7071));
    var glow = highlight(input) * 4.0;
    for (var i = 0u; i < 8u; i++) {
        let delta = vec2<i32>(round(axial[i] * step));
        glow += highlight(panorama_tap(local + delta,eye));
    }
    glow *= brightness / 12.0;
    let alpha = input.a + clamp(glow.a,0.0,1.0) * (1.0 - input.a);
    let color = input.rgb + glow.rgb;
    let output = select(min(color,vec3<f32>(alpha)),color,params.hdr!=0u);
    textureStore(destination,pixel,vec4<f32>(output,alpha));
}
