struct Plan { words: array<u32> }
@group(0) @binding(0) var<storage, read> plan: Plan;
@group(0) @binding(1) var result: texture_storage_2d<rgba32float, write>;
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= plan.words[0] || id.y >= plan.words[1] { return; }
    var dst = vec4<f32>(0.0);
    for (var i = 0u; i < plan.words[2]; i += 1u) {
        let base=4u+i*8u;
        let rect=vec4<u32>(plan.words[base],plan.words[base+1u],plan.words[base+2u],plan.words[base+3u]);
        var covered=false;
        if rect.w == 0xffffffffu {
            let row=rect.x+id.y*2u;
            covered=id.x>=plan.words[row] && id.x<plan.words[row+1u];
        } else {covered=id.x>=rect.x && id.y>=rect.y && id.x<rect.z && id.y<rect.w;}
        if covered {
            let color=vec4<f32>(bitcast<f32>(plan.words[base+4u]),bitcast<f32>(plan.words[base+5u]),bitcast<f32>(plan.words[base+6u]),bitcast<f32>(plan.words[base+7u]));
            dst=color+dst*(1.0-color.a);
        }
    }
    textureStore(result, vec2<i32>(id.xy), dst);
}
