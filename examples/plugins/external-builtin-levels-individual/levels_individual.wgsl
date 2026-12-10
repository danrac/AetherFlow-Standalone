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

fn clip_level(mode: f32) -> bool { return mode==1.0 || (mode==2.0 && params.hdr==0u); }

fn level(value: f32,index: u32) -> f32 {
    let black = control(index);
    let white = control(index+1u);
    let gamma = control(index+2u);
    let out_black = control(index+3u);
    let out_white = control(index+4u);
    if black==0.0 && white==1.0 && gamma==1.0 && out_black==0.0 && out_white==1.0 {
        return value;
    }
    let range = white-black;
    var t = select(select(0.0,1.0,value>=white),(value-black)/select(1.0,range,abs(range)>1e-6),abs(range)>1e-6);
    if clip_level(control(25u)) { t=max(0.0,t); }
    if clip_level(control(26u)) { t=min(1.0,t); }
    let curve = sign(t)*min(pow(abs(t),1.0/gamma),1e30);
    return out_black+(out_white-out_black)*curve;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let corrected = vec3<f32>(level(level(rgb.r,5u),0u),level(level(rgb.g,10u),0u),level(level(rgb.b,15u),0u));
    let alpha = clamp(level(input.a,20u),0.0,1.0);
    var output = corrected;
    if params.hdr==0u { output=clamp(corrected,vec3<f32>(0.0),vec3<f32>(1.0)); }
    textureStore(destination,pixel,vec4<f32>(output*alpha,alpha));
}
