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

// Returns hue in turns and whether the pixel has a discernible hue.
fn hue_key(rgb: vec3<f32>) -> vec2<f32> {
    let c = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let hi = max(max(c.r, c.g), c.b);
    let lo = min(min(c.r, c.g), c.b);
    let chroma = hi - lo;
    if chroma <= 1e-6 { return vec2<f32>(0.0); }
    var sector = (c.r - c.g) / chroma + 4.0;
    if hi == c.r {
        sector = (c.g - c.b) / chroma;
    } else if hi == c.g {
        sector = (c.b - c.r) / chroma + 2.0;
    }
    let saturation = chroma / max(1.0 - abs(hi+lo-1.0), 1e-6);
    return vec2<f32>(fract(sector/6.0), select(0.0, 1.0, saturation>=0.02));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    if input.a <= 0.0 {
        textureStore(destination, pixel, vec4<f32>(0.0));
        return;
    }
    let rgb = input.rgb / input.a;
    let selected = vec3<f32>(control(1u), control(2u), control(3u));
    var distance = length(rgb - selected) / sqrt(3.0);
    if control(6u) > 0.5 {
        let hue = hue_key(rgb);
        let reference = hue_key(selected);
        distance = select(1.0, abs(fract(hue.x-reference.x+0.5)-0.5)*2.0,
            hue.y > 0.0 && reference.y > 0.0);
    }
    let tolerance = control(4u)*0.01;
    let softness = control(5u)*0.01;
    var outside = 0.0;
    if tolerance < 1.0 && distance > tolerance {
        outside = select(1.0, min(1.0, (distance-tolerance)/max(softness, 1e-6)), softness > 0.0);
    }
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    var output = mix(rgb, vec3<f32>(luma), outside * control(0u)*0.01);
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
