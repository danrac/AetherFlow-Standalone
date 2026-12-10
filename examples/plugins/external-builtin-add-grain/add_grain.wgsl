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

fn mix_hash(bits: u32) -> u32 {
    var hash = bits;
    hash = (hash ^ (hash >> 16u)) * 0x7feb352du;
    hash = (hash ^ (hash >> 15u)) * 0x846ca68bu;
    return hash ^ (hash >> 16u);
}

fn random_cell(point: vec2<u32>,seed: u32) -> vec3<f32> {
    let hash = mix_hash((point.x * 0x9e3779b9u) ^ (point.y * 0xc2b2ae35u) ^ seed);
    let lanes = vec3<u32>(hash & 1023u,(hash >> 10u) & 1023u,(hash >> 20u) & 1023u);
    return vec3<f32>(lanes)/511.5-1.0;
}

fn grain(p: vec2<f32>,seed: u32,softness: f32) -> vec3<f32> {
    let cell = vec2<u32>(floor(p));
    let a = random_cell(cell,seed);
    if softness == 0.0 { return a; }
    let f = smoothstep(vec2<f32>(0.0),vec2<f32>(1.0),fract(p));
    let b = random_cell(cell + vec2<u32>(1,0),seed);
    let c = random_cell(cell + vec2<u32>(0,1),seed);
    let d = random_cell(cell + vec2<u32>(1,1),seed);
    return mix(a,mix(mix(a,b,f.x),mix(c,d,f.x),f.y),softness);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    if input.a <= 0.0 { textureStore(destination, pixel, input); return; }
    let rgb = input.rgb / input.a;
    let amount = control(1u) * 0.045 * (1.0 - control(13u) * 0.01);
    if amount <= 0.0 { textureStore(destination, pixel, input); return; }
    let preset = u32(control(0u));
    let stock = array<vec2<f32>,6>(vec2<f32>(1.0,1.0),vec2<f32>(0.8,0.75),vec2<f32>(1.2,1.2),
        vec2<f32>(1.45,1.6),vec2<f32>(0.8,1.0),vec2<f32>(1.05,1.4));
    let softness = control(3u) * 0.01;
    let size = max(0.5, control(2u) * stock[preset].x);
    let point = (vec2<f32>(pixel) + 0.5) / vec2<f32>(size * control(4u),size);
    let phase = max(0.0,params.time_seconds) * control(10u) * 24.0;
    let seed = u32(control(12u)) ^ u32(floor(phase)) * 0x85ebca6bu;
    let next_seed = u32(control(12u)) ^ (u32(floor(phase)) + 1u) * 0x85ebca6bu;
    var variation = grain(point,seed,softness);
    if control(11u) > 0.5 && fract(phase) > 0.0 {
        variation = mix(variation,grain(point,next_seed,softness),fract(phase));
    }
    let monochromatic = control(5u) > 0.5 || preset == 5u;
    let saturation = select(control(6u),0.0,monochromatic);
    variation = mix(variation.xxx,variation,saturation);
    let value = clamp(dot(rgb,vec3<f32>(0.2126,0.7152,0.0722)),0.0,1.0);
    let range = select(mix(control(8u),control(9u),value*2.0-1.0),
        mix(control(7u),control(8u),value*2.0),value<=0.5);
    var output = max(vec3<f32>(0.0),rgb + variation * (amount * range * stock[preset].y));
    if params.hdr==0u { output=min(output,vec3<f32>(1.0)); }
    textureStore(destination,pixel,vec4<f32>(output*input.a,input.a));
}
