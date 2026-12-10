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


fn hash(cell: vec2<i32>, layer: u32, seed: u32) -> f32 {
    let p = bitcast<vec2<u32>>(cell);
    var h = p.x * 0x9e3779b1u ^ p.y * 0x85ebca77u ^ layer * 0xc2b2ae3du ^ seed;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) * (1.0 / 16777216.0);
}
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let under = select(vec4<f32>(0.0), input, control(9u) > 0.5);
    if control(0u) <= 0.0 || control(8u) <= 0.0 || control(1u) <= 0.0 {
        textureStore(destination, pixel, under);
        return;
    }
    let wh = vec2<f32>(f32(params.width), f32(params.height));
    let p = (vec2<f32>(pixel) + 0.5) / wh.y - vec2<f32>(control(14u),control(15u));
    let seed = u32(control(10u));
    let color = vec3<f32>(control(11u),control(12u),control(13u));
    let seconds = params.time_seconds;
    var coverage = 0.0;
    for (var layer = 0u; layer < 3u; layer += 1u) {
        let z = (f32(layer)+1.0) / 3.0;
        let grid = max(2.0, sqrt(control(0u) * wh.y / (3.0 * wh.x)));
        let depth = mix(1.0, z, control(5u)*0.01);
        let wind = control(3u) * depth / 1080.0;
        let fall = control(2u) * depth / 1080.0;
        let wiggle = sin(seconds * control(7u) * 6.2831853 + f32(layer)*2.1) * control(6u) / 1080.0;
        let q = (p - vec2<f32>(seconds*wind+wiggle,seconds*fall)) * grid;
        let base = vec2<i32>(floor(q));
        let pixel_width = grid / wh.y;
        let max_r = clamp(control(1u) * depth * grid / 1080.0, 0.0, 0.48);
        for (var y = -1; y <= 1; y += 1) {
            for (var x = -1; x <= 1; x += 1) {
                let cell = base + vec2<i32>(x,y);
                let corner = vec2<f32>(cell);
                let margin = max_r + pixel_width + min(0.5, max(max_r*3.0,0.024)*depth);
                if any(q < corner + vec2<f32>(0.15-margin))
                    || any(q > corner + vec2<f32>(0.85+margin)) { continue; }
                let offset = vec2<f32>(hash(cell,layer,seed),hash(cell,layer,seed ^ 0x719u));
                let r = max_r * mix(1.0-control(4u)*0.01,1.0,offset.y);
                let d = q - (vec2<f32>(cell) + mix(vec2<f32>(0.15),vec2<f32>(0.85),offset));

                let direction = normalize(vec2<f32>(wind, max(0.01,fall)));
                let streak = min(0.5,max(r*3.0,0.024)*depth);
                let nearest = clamp(dot(d,direction), -streak, streak);
                let distance = length(d-direction*nearest);
                let alpha = 1.0-smoothstep(max(0.0,r-pixel_width),r+pixel_width,distance);
                coverage = max(coverage, alpha * mix(0.55,1.0,depth));
            }
        }
    }
    let alpha = coverage * control(8u) * 0.01;
    let over = vec4<f32>(color * alpha, alpha);
    var result = over + under * (1.0-alpha);
    if control(16u) > 0.5 {
        result = vec4<f32>(max(result.rgb, under.rgb), result.a);
    }
    textureStore(destination, pixel, result);
}
