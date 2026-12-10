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

fn blend_pattern(input: vec4<f32>, color: vec3<f32>, alpha: f32, mode: u32) -> vec4<f32> {
    if mode==0u { return vec4<f32>(color*alpha*input.a,alpha*input.a); }
    if mode==4u { return input*alpha; }
    if mode==5u { return input*(1.0-alpha); }
    let straight=input.rgb/select(1.0,input.a,input.a>0.0);
    var blended=color;
    if mode==2u { blended=straight+color; }
    if mode==3u { blended=straight*color; }
    let rgb=input.rgb*(1.0-alpha)+alpha*(color*(1.0-input.a)+blended*input.a);
    let out_alpha=alpha+input.a*(1.0-alpha);
    return vec4<f32>(select(rgb,min(rgb,vec3<f32>(out_alpha)),params.hdr==0u),out_alpha);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u))+vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u),control(39u));
    let anchor=extent*vec2<f32>(control(0u),control(1u));
    let corner=extent*vec2<f32>(control(3u),control(4u));
    let width=control(5u);
    let mode=u32(control(2u));
    var size=vec2<f32>(width,select(width,control(6u),mode==2u));
    if mode==0u { size=max(vec2<f32>(1.0),abs(corner-anchor)); }
    let phase=(local-anchor)/size;
    let local_pixel=max(vec2<f32>(0.001),abs(basis[0])+abs(basis[1]));
    let feather=max(local_pixel,vec2<f32>(control(7u),control(8u)));
    let nearest=min(fract(phase),1.0-fract(phase))*size;
    let border=control(9u);
    let caps=clamp(0.5+(border*0.5-nearest)/feather,vec2<f32>(0.0),vec2<f32>(1.0));
    let lines=select(0.0,max(caps.x,caps.y),border>0.0);
    let coverage=select(lines,1.0-lines,control(10u)>0.5)*control(14u)*0.01;
    let output=blend_pattern(input,vec3<f32>(control(11u),control(12u),control(13u)),coverage,u32(control(15u)));
    textureStore(destination,pixel,output);
}
