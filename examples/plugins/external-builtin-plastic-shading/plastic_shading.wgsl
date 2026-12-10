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
fn noise(pixel: vec2<i32>) -> f32 {
    let p = vec2<u32>(pixel);
    var h = p.x * 0x9e3779b1u ^ p.y * 0x85ebca77u;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    return f32(h >> 8u) * (1.0 / 16777216.0);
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
    let amount = control(16u) * 0.01;
    if amount <= 0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let channel = u32(control(0u));
    let step = i32(1.0 + round(control(1u)*0.04));
    let x = vec2<i32>(step,0);
    let y = vec2<i32>(0,step);
    let gradient = vec2<f32>(field(tap(pixel+x),channel)-field(tap(pixel-x),channel),
        field(tap(pixel+y),channel)-field(tap(pixel-y),channel));
    let normal = normalize(vec3<f32>(-gradient * (control(2u)*0.125/f32(step)),1.0));
    let light_xy = radians(control(4u));
    let light_z = radians(control(5u));
    let light = vec3<f32>(cos(light_xy)*cos(light_z),sin(light_xy)*cos(light_z),sin(light_z));
    let half_angle = normalize(light + vec3<f32>(0.0,0.0,1.0));
    let diffuse = max(0.0,dot(normal,light))*control(7u)*0.01;
    let specular = pow(max(0.0,dot(normal,half_angle)),control(9u))*control(8u)*0.01;
    let tint = vec3<f32>(control(10u),control(11u),control(12u));
    let ambient_tint = vec3<f32>(control(13u),control(14u),control(15u));
    var base = straight(input);
    var output = base*(ambient_tint*control(6u)*0.01+tint*diffuse)+tint*specular;
    let fleck = noise(pixel);
    let dust = control(3u)*0.0025;
    if fleck < dust { output *= 0.5 + 0.5*fleck/max(1e-8,dust); }
    output = mix(straight(input),output,amount);
    if params.hdr == 0u {
        output = clamp(output,vec3<f32>(0.0),vec3<f32>(1.0));
    }
    textureStore(destination,pixel,vec4<f32>(output*input.a,input.a));
}
