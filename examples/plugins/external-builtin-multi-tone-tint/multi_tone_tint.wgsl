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

fn stop(index: u32) -> vec3<f32> {
    return vec3<f32>(control(index), control(index+1u), control(index+2u));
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
    let luma = clamp(dot(rgb,vec3<f32>(0.2126,0.7152,0.0722)), 0.0, 1.0);
    let mode = u32(control(0u));
    var mapped = stop(7u);
    switch mode {
        case 0u: { mapped = mix(stop(13u),stop(1u),luma); }
        case 1u: {
            mapped = select(mix(stop(13u),stop(7u),luma*2.0),
                mix(stop(7u),stop(1u),luma*2.0-1.0),luma>=0.5);
        }
        case 2u: {
            let phase = luma*4.0;
            let segment = min(u32(phase),3u);
            let lower = 13u-segment*3u;
            mapped = mix(stop(lower),stop(lower-3u),phase-f32(segment));
        }
        default: {}
    }
    var output = mix(mapped,rgb,control(16u)*0.01);
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
