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

fn straight(pixel: vec4<f32>) -> vec3<f32> {
    return pixel.rgb / select(1.0, pixel.a, pixel.a > 0.0);
}

fn luminance(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.3, 0.59, 0.11));
}

fn saturation(rgb: vec3<f32>) -> f32 {
    return max(rgb.r,max(rgb.g,rgb.b)) - min(rgb.r,min(rgb.g,rgb.b));
}

fn with_saturation(rgb: vec3<f32>, desired: f32) -> vec3<f32> {
    return (rgb-min(rgb.r,min(rgb.g,rgb.b))) * (desired/max(1e-6,saturation(rgb)));
}

fn with_luminance(rgb: vec3<f32>, desired: f32) -> vec3<f32> {
    var shifted = rgb + desired - luminance(rgb);
    let low = min(shifted.r,min(shifted.g,shifted.b));
    let high = max(shifted.r,max(shifted.g,shifted.b));
    if low < 0.0 { shifted = desired + (shifted-desired)*(desired/max(1e-6,desired-low)); }
    if high > 1.0 { shifted = desired + (shifted-desired)*((1.0-desired)/max(1e-6,high-desired)); }
    return shifted;
}

fn blend_rgb(fg: vec3<f32>, bg: vec3<f32>, mode: u32) -> vec3<f32> {
    switch mode {
        case 3u: { return fg*bg; }
        case 4u: { return 1.0-(1.0-fg)*(1.0-bg); }
        case 5u: { return select(2.0*fg*bg, 1.0-2.0*(1.0-fg)*(1.0-bg), bg>vec3<f32>(0.5)); }
        case 6u: {
            let shoulder = select(((16.0*bg-12.0)*bg+4.0)*bg, sqrt(max(bg,vec3<f32>(0.0))), bg>vec3<f32>(0.25));
            return select(bg-(1.0-2.0*fg)*bg*(1.0-bg), bg+(2.0*fg-1.0)*(shoulder-bg), fg>vec3<f32>(0.5));
        }
        case 7u: { return select(2.0*fg*bg, 1.0-2.0*(1.0-fg)*(1.0-bg), fg>vec3<f32>(0.5)); }
        case 8u: { return min(fg,bg); }
        case 9u: { return max(fg,bg); }
        case 10u: { return abs(fg-bg); }
        default: {}
    }
    let s = clamp(fg,vec3<f32>(0.0),vec3<f32>(1.0));
    let d = clamp(bg,vec3<f32>(0.0),vec3<f32>(1.0));
    switch mode {
        case 11u: { return with_luminance(with_saturation(s,saturation(d)),luminance(d)); }
        case 12u: { return with_luminance(with_saturation(d,saturation(s)),luminance(d)); }
        case 13u: { return with_luminance(s,luminance(d)); }
        case 14u: { return with_luminance(d,luminance(s)); }
        default: { return fg; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let mode = u32(control(1u));
    let layer = textureLoad(original,pixel,0)*control(0u)*0.01;
    var out = input;
    switch mode {
        case 0u: { out = layer+input*(1.0-layer.a); }
        case 1u: { out = input+layer*(1.0-input.a); }
        case 2u: { out = vec4<f32>(input.rgb+layer.rgb,min(1.0,input.a+layer.a)); }
        case 15u: { out = input*layer.a; }
        default: {
            let mixed = blend_rgb(straight(layer),straight(input),mode);
            let alpha = layer.a + input.a*(1.0-layer.a);
            let rgb = layer.rgb*(1.0-input.a) + input.rgb*(1.0-layer.a) + mixed*(input.a*layer.a);
            out = vec4<f32>(rgb,alpha);
        }
    }
    if control(2u) >= 0.5 { out = vec4<f32>(straight(out)*input.a,input.a); }
    if params.hdr == 0u { out = vec4<f32>(clamp(out.rgb,vec3<f32>(0.0),vec3<f32>(out.a)),out.a); }
    textureStore(destination,pixel,out);
}
