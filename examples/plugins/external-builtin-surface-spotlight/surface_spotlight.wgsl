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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis * vec2<f32>(pixel) + vec2<f32>(control(36u),control(37u)) + 0.5;
    let size = vec2<f32>(control(38u),control(39u));
    let origin = vec2<f32>(control(0u),control(1u)) * size;
    let goal = vec2<f32>(control(2u),control(3u)) * size;
    let height = max(0.001, max(size.x,size.y) * control(4u) * 0.01);
    let axis = normalize(vec3<f32>(goal-origin,-height));
    let direction = normalize(vec3<f32>(local-origin,-height));
    let cosine = dot(axis,direction);
    let cutoff = cos(radians(control(5u)));
    let full = cos(radians(control(5u)*(1.0-control(6u)*0.01)));
    let inside = select(smoothstep(cutoff,max(cutoff+1e-6,full),cosine),select(0.0,1.0,cosine>=cutoff),control(6u)==0.0);
    let brightness = inside * control(10u) * 0.01;
    let tint = vec3<f32>(control(7u),control(8u),control(9u));
    if control(11u) > 0.5 {
        let alpha = min(1.0,brightness);
        textureStore(destination,pixel,vec4<f32>(tint*alpha,alpha));
    } else {
        let original = textureLoad(source,pixel,0);
        var color = original.rgb * tint * brightness;
        if params.hdr == 0u { color = min(color,vec3<f32>(original.a)); }
        textureStore(destination,pixel,vec4<f32>(color,original.a));
    }
}
