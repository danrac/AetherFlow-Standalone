struct Params { dims: vec4<u32> }
@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var coverage_texture: texture_2d<f32>;
@group(0) @binding(2) var output_texture: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var<uniform> params: Params;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dims.x || gid.y >= params.dims.y { return; }
    let xy = vec2<i32>(gid.xy);
    let source = textureLoad(source_texture, xy, 0);
    let coverage = textureLoad(coverage_texture, xy, 0).r;
    textureStore(output_texture, xy, source * coverage);
}
