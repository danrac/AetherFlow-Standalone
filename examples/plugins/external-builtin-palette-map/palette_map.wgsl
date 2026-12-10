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


fn tap(p: vec2<i32>) -> vec4<f32> {
    return textureLoad(source, clamp(p, vec2<i32>(0), vec2<i32>(i32(params.width)-1, i32(params.height)-1)), 0);
}

fn sample_at(p: vec2<f32>) -> vec4<f32> {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    return mix(mix(tap(i), tap(i+vec2<i32>(1,0)), f.x),
        mix(tap(i+vec2<i32>(0,1)), tap(i+vec2<i32>(1,1)), f.x), f.y);
}

fn straight(value: vec4<f32>) -> vec3<f32> {
    return value.rgb / select(1.0, value.a, value.a > 0.0);
}

fn field(value: vec4<f32>, channel: u32) -> f32 {
    let rgb = straight(value);
    if channel < 3u { return rgb[channel]; }
    if channel == 3u { return value.a; }
    if channel == 4u { return dot(rgb, vec3<f32>(0.2126,0.7152,0.0722)); }
    let top = max(rgb.r, max(rgb.g, rgb.b));
    let bottom = min(rgb.r, min(rgb.g, rgb.b));
    let light = (top + bottom) * 0.5;
    if channel == 5u { return light; }
    let d = top - bottom;
    if d <= 1e-7 { return 0.0; }
    if channel == 6u {
        var h = (rgb.r-rgb.g)/d+4.0;
        if top == rgb.r { h = (rgb.g-rgb.b)/d; }
        else if top == rgb.g { h = (rgb.b-rgb.r)/d+2.0; }
        return fract(h/6.0);
    }
    return d / max(1e-6, 1.0-abs(2.0*light-1.0));
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    if input.a <= 0.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let channel = u32(control(0u));
    let radius = i32(round(control(1u) * 0.08));
    var property = field(input, channel);
    if radius > 0 {
        let x = vec2<i32>(radius,0);
        let y = vec2<i32>(0,radius);
        property = 0.5 * property + 0.125 * (field(tap(pixel-x),channel)
            + field(tap(pixel+x),channel) + field(tap(pixel-y),channel) + field(tap(pixel+y),channel));
    }
    let phase = fract(property*(control(7u)+1.0) + control(6u)/360.0);
    let along = 1.0-abs(2.0*phase-1.0);
    let uv = mix(vec2<f32>(control(2u),control(3u)),vec2<f32>(control(4u),control(5u)),along);
    let point = uv * vec2<f32>(f32(params.width-1u),f32(params.height-1u));
    let color = mix(straight(input), straight(sample_at(point)), control(8u)*0.01);
    textureStore(destination,pixel,vec4<f32>(color*input.a,input.a));
}
