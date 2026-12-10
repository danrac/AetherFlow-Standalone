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

@group(0) @binding(3) var original: texture_2d<f32>;

fn height_tap(p: vec2<i32>, dimensions: vec2<i32>) -> f32 {
    let sample = textureLoad(source, clamp(p, vec2<i32>(0), dimensions - 1), 0);
    if params.stage_index != 0u { return sample.r; }
    switch u32(control(0u)) {
        case 1u: { return clamp(sample.r, 0.0, 1.0); }
        case 2u: { return clamp(sample.g, 0.0, 1.0); }
        case 3u: { return clamp(sample.b, 0.0, 1.0); }
        case 4u: { return sample.a; }
        default: { return clamp(dot(sample.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0); }
    }
}

fn sample_original(p: vec2<f32>, dimensions: vec2<i32>) -> vec4<f32> {
    let clipped = clamp(p, vec2<f32>(0.0), vec2<f32>(dimensions - 1));
    let a = vec2<i32>(floor(clipped));
    let b = min(a + 1, dimensions - 1);
    let f = fract(clipped);
    return mix(
        mix(textureLoad(original, a, 0), textureLoad(original, vec2<i32>(b.x, a.y), 0), f.x),
        mix(textureLoad(original, vec2<i32>(a.x, b.y), 0), textureLoad(original, b, 0), f.x),
        f.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let p = vec2<i32>(gid.xy);
    let dimensions = vec2<i32>(i32(params.width), i32(params.height));
    let cut = control(2u) * 0.01;
    if cut >= 1.0 {
        textureStore(destination, p, vec4<f32>(0.0));
        return;
    }
    let center = height_tap(p, dimensions);
    if params.stage_index < 2u {
        let step = control(1u) * 0.42;
        var height = center;
        if step >= 0.001 {
            let span = max(1, i32(round(step)));
            let axis = select(vec2<i32>(0, span), vec2<i32>(span, 0), params.stage_index == 0u);
            let lobe = min(1.0, step);
            let side = height_tap(p - axis, dimensions) + height_tap(p + axis, dimensions);
            let tail = height_tap(p - axis * 2, dimensions) + height_tap(p + axis * 2, dimensions);
            height = mix(center, (center * 6.0 + side * 4.0 + tail) * 0.0625, lobe);
        }
        textureStore(destination, p, vec4<f32>(height, 0.0, 0.0, 1.0));
        return;
    }
    let gx = height_tap(p + vec2<i32>(1, 0), dimensions) - height_tap(p - vec2<i32>(1, 0), dimensions);
    let gy = height_tap(p + vec2<i32>(0, 1), dimensions) - height_tap(p - vec2<i32>(0, 1), dimensions);
    let grad = vec2<f32>(gx, gy) * 0.5;
    let width = length(grad);
    let cover = select(
        select(0.0, 1.0, center > cut),
        clamp(0.5 + (center - cut) / max(width * 1.25, 0.0001), 0.0, 1.0),
        width > 0.00001);
    if cover <= 0.0 {
        textureStore(destination, p, vec4<f32>(0.0));
        return;
    }
    let base = textureLoad(original, p, 0);
    let bend = -grad * control(3u) / max(center, 0.05);
    let refracted = sample_original(vec2<f32>(p) + bend, dimensions);
    let alpha = cover * base.a;
    let rgb = refracted.rgb / max(0.00001, refracted.a);
    let light_angle = radians(control(4u));
    let light_elevation = radians(control(5u));
    let light = vec3<f32>(cos(light_angle) * cos(light_elevation),
        -sin(light_angle) * cos(light_elevation), sin(light_elevation));
    let normal = normalize(vec3<f32>(-grad * control(6u), 1.0));
    let lambert = max(0.0, dot(light, normal));
    let shine = pow(max(0.0, reflect(-light, normal).z), 1.0 / max(0.01, control(10u)));
    let direct = (control(8u) * lambert * rgb + control(9u) * shine)
        * vec3<f32>(control(11u), control(12u), control(13u));
    var result = control(7u) * rgb + direct;
    if params.hdr == 0u { result = clamp(result, vec3<f32>(0.0), vec3<f32>(1.0)); }
    textureStore(destination, p, vec4<f32>(result * alpha, alpha));
}
