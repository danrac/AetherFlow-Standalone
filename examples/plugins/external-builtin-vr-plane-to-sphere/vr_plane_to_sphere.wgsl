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

fn plane_tap(pixel: vec2<i32>,eye:Eye) -> vec4<f32> {
    if any(pixel<vec2<i32>(0)) || any(pixel>=eye.size) { return vec4<f32>(0.0); }
    return textureLoad(source,eye.origin+pixel,0);
}
fn plane_sample(uv:vec2<f32>,eye:Eye) -> vec4<f32> {
    let p=uv*vec2<f32>(eye.size)-0.5;
    let i=vec2<i32>(floor(p));
    let f=fract(p);
    return mix(mix(plane_tap(i,eye),plane_tap(i+vec2<i32>(1,0),eye),f.x),
        mix(plane_tap(i+vec2<i32>(0,1),eye),plane_tap(i+vec2<i32>(1,1),eye),f.x),f.y);
}
fn turn_x(v:vec3<f32>,a:f32)->vec3<f32> {
    return vec3<f32>(v.x,v.y*cos(a)-v.z*sin(a),v.y*sin(a)+v.z*cos(a));
}
fn turn_y(v:vec3<f32>,a:f32)->vec3<f32> {
    return vec3<f32>(v.x*cos(a)+v.z*sin(a),v.y,v.z*cos(a)-v.x*sin(a));
}
fn turn_z(v:vec3<f32>,a:f32)->vec3<f32> {
    return vec3<f32>(v.x*cos(a)-v.y*sin(a),v.x*sin(a)+v.y*cos(a),v.z);
}
fn orient(v:vec3<f32>,a:vec3<f32>)->vec3<f32> {
    return turn_y(turn_x(turn_z(v,a.z),a.x),a.y);
}
fn disorient(v:vec3<f32>,a:vec3<f32>)->vec3<f32> {
    return turn_z(turn_x(turn_y(v,-a.y),-a.x),-a.z);
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let eye = eye_at(pixel, u32(control(0u)));
    let local = pixel - eye.origin;
    let input = textureLoad(source, pixel, 0);
    let uv = (vec2<f32>(local) + 0.5) / vec2<f32>(eye.size);
    let tangent = tan(radians(control(1u))*0.5);
    let lens = tangent * vec2<f32>(1.0,f32(eye.size.y)/f32(eye.size.x));
    let angles = radians(vec3<f32>(control(2u),control(3u),control(4u)));
    let other_eye = any(eye.origin != vec2<i32>(0));
    let stereo_pan = select(0.0,select(-0.5,0.5,other_eye)*control(6u),control(0u)>0.5);
    let view = vec3<f32>(angles.x,angles.y+radians(stereo_pan),angles.z);
    let ray = disorient(direction(uv),view);
    if ray.z <= 0.0 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let plane = 0.5 + vec2<f32>(ray.x,-ray.y)/(2.0*ray.z*lens);
    if any(plane < vec2<f32>(0.0)) || any(plane > vec2<f32>(1.0)) {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let edge = min(min(plane.x,1.0-plane.x),min(plane.y,1.0-plane.y));
    let feather = control(5u)*0.005;
    let coverage = select(1.0,smoothstep(0.0,max(1e-6,feather),edge),feather>0.0);
    textureStore(destination,pixel,plane_sample(plane,eye)*coverage);
}
