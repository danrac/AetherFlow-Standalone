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

const IS_SPHERE: bool = false;
const PI: f32 = 3.141592653589793;

fn rotate_x(v: vec3<f32>, a: f32) -> vec3<f32> {
    let sc = vec2<f32>(sin(a), cos(a));
    return vec3<f32>(v.x, sc.y * v.y - sc.x * v.z, sc.x * v.y + sc.y * v.z);
}

fn rotate_y(v: vec3<f32>, a: f32) -> vec3<f32> {
    let sc = vec2<f32>(sin(a), cos(a));
    return vec3<f32>(sc.y * v.x + sc.x * v.z, v.y, -sc.x * v.x + sc.y * v.z);
}

fn rotate_z(v: vec3<f32>, a: f32) -> vec3<f32> {
    let sc = vec2<f32>(sin(a), cos(a));
    return vec3<f32>(sc.y * v.x - sc.x * v.y, sc.x * v.x + sc.y * v.y, v.z);
}

fn sample_wrapped(uv: vec2<f32>, dimensions: vec2<f32>) -> vec4<f32> {
    let p = uv * dimensions - 0.5;
    let floor_p = vec2<i32>(floor(p));
    let f = fract(p);
    let size = vec2<i32>(dimensions);
    let x0 = (floor_p.x % size.x + size.x) % size.x;
    let x1 = (x0 + 1) % size.x;
    let y0 = clamp(floor_p.y, 0, size.y - 1);
    let y1 = clamp(floor_p.y + 1, 0, size.y - 1);
    return mix(
        mix(textureLoad(source, vec2<i32>(x0, y0), 0), textureLoad(source, vec2<i32>(x1, y0), 0), f.x),
        mix(textureLoad(source, vec2<i32>(x0, y1), 0), textureLoad(source, vec2<i32>(x1, y1), 0), f.x),
        f.y);
}

fn surface_at(ro: vec3<f32>, ray: vec3<f32>, inside: bool) -> vec4<f32> {
    var surface_ro = ro;
    var surface_rd = ray;
    if !IS_SPHERE {
        surface_ro.y = 0.0;
        surface_rd.y = 0.0;
    }
    let a = dot(surface_rd, surface_rd);
    if a < 1e-6 { return vec4<f32>(0.0); }
    let half_b = dot(surface_ro, surface_rd);
    let c = dot(surface_ro, surface_ro) - 1.0;
    let h = half_b * half_b - a * c;
    if h <= 0.0 { return vec4<f32>(0.0); }
    let t = (-half_b + select(-sqrt(h), sqrt(h), inside)) / a;
    let hit = ro + t * ray;
    if !IS_SPHERE && abs(hit.y) > control(17u) * 0.5 { return vec4<f32>(0.0); }
    return vec4<f32>(hit, 1.0);
}

fn shade(hit: vec3<f32>, ray: vec3<f32>, inside: bool, dimensions: vec2<f32>) -> vec4<f32> {
    var normal = hit;
    var v = 1.0 - acos(clamp(hit.y, -1.0, 1.0)) / PI;
    if !IS_SPHERE {
        normal.y = 0.0;
        v = hit.y / control(17u) + 0.5;
    }
    normal = normalize(normal) * select(1.0, -1.0, inside);
    let u = fract(0.5 + atan2(hit.x, hit.z) / (2.0 * PI));
    let src = sample_wrapped(vec2<f32>(u, v), dimensions);
    let azimuth = radians(control(7u));
    let height = radians(control(8u));
    let world_light = vec3<f32>(sin(azimuth) * cos(height), -sin(height), cos(azimuth) * cos(height));
    let x = -radians(control(3u));
    let y = -radians(control(4u));
    let z = -radians(control(5u));
    let light = rotate_x(rotate_y(rotate_z(world_light, z), y), x);
    let lambert = max(0.0, dot(normal, light));
    let gloss = pow(max(0.0, dot(reflect(-light, normal), -ray)), min(1000.0, 2.0 / control(13u)));
    let lit = control(9u) + control(10u) * lambert * control(12u) * 0.01;
    let light_color = vec3<f32>(control(14u), control(15u), control(16u));
    var rgb = src.rgb * (control(9u) + (lit - control(9u)) * light_color)
        + src.a * gloss * control(11u) * control(12u) * 0.01 * light_color * select(0.0, 1.0, lambert > 0.0);
    if params.hdr == 0u { rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(src.a)); }
    return vec4<f32>(rgb, src.a);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let dimensions = vec2<f32>(f32(params.width), f32(params.height));
    let radius = control(0u) * min(dimensions.x, dimensions.y) * 0.005;
    if radius < 1e-5 {
        textureStore(destination, pixel, vec4<f32>(0.0));
        return;
    }
    let q = (vec2<f32>(pixel) + 0.5 - dimensions * vec2<f32>(control(1u), control(2u))) / radius;
    let x = -radians(control(3u));
    let y = -radians(control(4u));
    let z = -radians(control(5u));
    // Start at the center plane to keep intersections numerically stable.
    let ro = rotate_x(rotate_y(rotate_z(vec3<f32>(q, 0.0), z), y), x);
    let ray = rotate_x(rotate_y(rotate_z(vec3<f32>(0.0, 0.0, -1.0), z), y), x);
    let mode = u32(control(6u));
    var result = vec4<f32>(0.0);
    if mode != 1u {
        let far_hit = surface_at(ro, ray, true);
        if far_hit.w > 0.0 { result = shade(far_hit.xyz, ray, true, dimensions); }
    }
    if mode != 2u {
        let near_hit = surface_at(ro, ray, false);
        if near_hit.w > 0.0 {
            let front = shade(near_hit.xyz, ray, false, dimensions);
            result = front + result * (1.0 - front.a);
        }
    }
    textureStore(destination, pixel, result);
}
