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
    let pal=control(0u)>0.5;
    let y=dot(rgb,vec3<f32>(0.299,0.587,0.114));
    let ntsc=vec2<f32>(dot(rgb,vec3<f32>(0.596,-0.274,-0.322)),
        dot(rgb,vec3<f32>(0.211,-0.523,0.312)));
    let chroma=length(select(ntsc,vec2<f32>(0.492*(rgb.b-y),0.877*(rgb.r-y)),pal));
    let limit=(control(2u)-select(7.5,0.0,pal))/select(92.5,100.0,pal);
    let outside_limits=y+chroma>limit+1e-5;
    let mode=u32(control(1u));
    if mode>=2u {
        textureStore(destination,pixel,select(input,vec4<f32>(0.0),outside_limits==(mode==2u)));
        return;
    }
    var output=rgb;
    if outside_limits {
        if mode==1u {
            let desaturate=clamp((limit-y)/max(1e-6,chroma),0.0,1.0);
            output=(y+(rgb-y)*desaturate)*min(1.0,limit/max(1e-6,y));
        } else {
            output=rgb*limit/max(1e-6,y+chroma);
        }
    }
    textureStore(destination,pixel,vec4<f32>(output*input.a,input.a));
}
