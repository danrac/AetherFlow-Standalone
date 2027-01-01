struct Dimensions {
    width: u32,
    height: u32,
    denoise: u32,
    _pad1: u32,
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> dimensions: Dimensions;
@group(0) @binding(3) var<storage, read> reflection_radiance: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> reflection_guides: array<vec4<u32>>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= dimensions.width || id.y >= dimensions.height {
        return;
    }
    let index = id.y * dimensions.width + id.x;
    textureStore(output, vec2<i32>(id.xy), guided_reflection(index,id.xy));
}
