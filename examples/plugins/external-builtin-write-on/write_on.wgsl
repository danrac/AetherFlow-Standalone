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

fn stroke_radius(p: vec2<f32>, a: vec3<f32>, b: vec3<f32>) -> f32 {
    let v = b.xy - a.xy;
    let t = clamp(dot(p - a.xy, v) / max(dot(v,v),1e-6), 0.0, 1.0);
    let center = mix(a.xy,b.xy,t);
    return length(p-center) / max(mix(a.z,b.z,t),0.05);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let dims = vec2<f32>(f32(params.width), f32(params.height));
    let p = vec2<f32>(pixel) + 0.5;
    let original = textureLoad(source,pixel,0);
    let style = u32(control(9u));
    let radius = max(0.05, control(2u)*0.5);
    let box_min = vec2<f32>(control(33u),control(34u)) * dims - radius - 1.0;
    let box_max = vec2<f32>(control(35u),control(36u)) * dims + radius + 1.0;
    let count = u32(control(32u));
    var mask = 0.0;
    if count > 0u && all(p >= box_min) && all(p <= box_max) {
        let hardness = control(3u)*0.01;
        let edge = max(0.5 / radius, 0.0001);
        var previous = vec3<f32>(vec2<f32>(control(40u),control(41u)) * dims, radius);
        for (var i = 0u; i < count; i += 1u) {
            let first = 40u + i*2u;
            let point = vec3<f32>(vec2<f32>(control(first),control(first+1u)) * dims, radius);
            let reach = radius+1.0;
            if all(p >= min(previous.xy,point.xy)-reach) && all(p <= max(previous.xy,point.xy)+reach) {
                let distance = stroke_radius(p,previous,point);
                mask = max(mask, 1.0 - smoothstep(max(0.0,hardness-edge),1.0+edge,distance));
            }
            previous = point;
        }
    }
    let alpha = mask * control(4u)*0.01;
    let color = vec3<f32>(control(6u),control(7u),control(8u));
    let paint = vec4<f32>(color*alpha,alpha);
    var output_pixel = paint + original*(1.0-alpha);
    if style == 1u { output_pixel = paint; }
    if style == 2u { output_pixel = original*alpha; }
    textureStore(destination,pixel,output_pixel);
}
