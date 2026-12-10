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

fn primary(color:vec3<f32>) -> u32 {
    if color.g>=color.r && color.g>=color.b { return 1u; }
    if color.b>=color.r && color.b>=color.g { return 2u; }
    return 0u;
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
    let key=vec3<f32>(control(0u),control(1u),control(2u));
    let strength=control(4u)*0.01;
    var output=rgb;
    if control(3u)>0.5 {
        let axis=key-(key.r+key.g+key.b)/3.0;
        let direction=axis/max(1e-6,length(axis));
        let excess=max(0.0,dot(rgb-(rgb.r+rgb.g+rgb.b)/3.0,direction));
        output=rgb-direction*(excess*strength);
    } else {
        let channel=primary(key);
        let secondary=max(rgb[(channel+1u)%3u],rgb[(channel+2u)%3u]);
        output[channel]-=max(0.0,rgb[channel]-secondary)*strength;
    }
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
