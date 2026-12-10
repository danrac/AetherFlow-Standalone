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
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let mode=u32(control(0u));
    var sample_value=dot(rgb,vec3<f32>(0.299,0.587,0.114));
    if mode>=1u && mode<=3u { sample_value=rgb[mode-1u]; }
    if mode==4u { sample_value=input.a; }
    let value=255.0*sample_value;
    let black=control(1u);
    let white=control(2u);
    var keep=1.0;
    if value<black {
        let softness=control(3u);
        keep=select(0.0,clamp(1.0-(black-value)/max(1e-6,softness),0.0,1.0),softness>0.0);
    } else if value>white {
        let softness=control(4u);
        keep=select(0.0,clamp(1.0-(value-white)/max(1e-6,softness),0.0,1.0),softness>0.0);
    }
    keep=select(keep,1.0-keep,control(5u)>0.5);
    textureStore(destination,pixel,input*keep);
}
