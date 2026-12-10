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

fn hls(rgb: vec3<f32>) -> vec3<f32> {
    let c = clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0));
    let hi = max(c.r,max(c.g,c.b));
    let lo = min(c.r,min(c.g,c.b));
    let light = (hi+lo)*0.5;
    let chroma = hi-lo;
    if chroma<1e-6 { return vec3<f32>(0.0,light,0.0); }
    var sector = (c.r-c.g)/chroma+4.0;
    if hi==c.r { sector=(c.g-c.b)/chroma; }
    else if hi==c.g { sector=(c.b-c.r)/chroma+2.0; }
    return vec3<f32>(fract(sector/6.0),light,chroma/max(1e-6,1.0-abs(hi+lo-1.0)));
}

fn from_hls(h: f32,l: f32,s: f32) -> vec3<f32> {
    let light = clamp(l,0.0,1.0);
    let chroma = (1.0-abs(2.0*light-1.0))*clamp(s,0.0,1.0);
    let wave = clamp(abs(fract(h+vec3<f32>(0.0,2.0/3.0,1.0/3.0))*6.0-3.0)-1.0,
        vec3<f32>(0.0),vec3<f32>(1.0));
    return light+chroma*(wave-0.5);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let from_color = hls(vec3<f32>(control(0u),control(1u),control(2u)));
    let to_color = hls(vec3<f32>(control(3u),control(4u),control(5u)));
    let current = hls(rgb);
    let delta = current-from_color;
    let distance = vec3<f32>(2.0*abs(fract(delta.x+0.5)-0.5),abs(delta.yz));
    let tolerance = vec3<f32>(control(8u),control(9u),control(10u))*0.01;
    let excess = max(distance-tolerance,vec3<f32>(0.0));
    let outside = max(excess.x,max(excess.y,excess.z));
    let softness = control(11u)*0.01;
    var weight = select(0.0,1.0,outside==0.0);
    if softness>0.0 { weight=1.0-clamp(outside/softness,0.0,1.0); }
    if control(12u)>0.5 {
        textureStore(destination,pixel,vec4<f32>(vec3<f32>(weight*input.a),input.a));
        return;
    }
    if weight==0.0 { textureStore(destination,pixel,input); return; }
    let change = u32(control(6u));
    let difference = to_color-select(current,from_color,control(7u)>0.5);
    let shift = vec3<f32>(fract(difference.x+0.5)-0.5,
        select(0.0,difference.y,(change&1u)!=0u),select(0.0,difference.z,(change&2u)!=0u));
    let adjusted = current+shift*weight;
    let corrected = from_hls(adjusted.x,adjusted.y,adjusted.z);
    textureStore(destination,pixel,vec4<f32>(corrected*input.a,input.a));
}
