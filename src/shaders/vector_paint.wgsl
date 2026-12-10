struct Params {
    dims: vec4<u32>,
    color: vec4<f32>, // straight linear RGBA
}
@group(0) @binding(0) var coverage: texture_2d<f32>;
@group(0) @binding(1) var output_texture: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let amount = textureLoad(coverage, vec2<i32>(gid.xy), 0).a;
    let alpha = params.color.a * amount;
    textureStore(output_texture, vec2<i32>(gid.xy), vec4<f32>(params.color.rgb * alpha, alpha));
}
