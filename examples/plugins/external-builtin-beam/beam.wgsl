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
    let start=extent*vec2<f32>(control(0u),control(1u));
    let end=extent*vec2<f32>(control(2u),control(3u));
    let fraction=control(4u)*0.01;
    if fraction<=0.0 {
        textureStore(destination,pixel,select(vec4<f32>(0.0),input,control(16u)>0.5));
        return;
    }
    let direction=end-start;
    let tail=control(5u)*0.01*(1.0-fraction);
    let t=clamp(dot(local-start,direction)/max(1e-6,dot(direction,direction)),tail,tail+fraction);
    let distance=length(local-(start+t*direction));
    let thickness=mix(control(6u),control(7u),select((t-tail)/fraction,t,control(15u)>0.5));
    let half=max(0.25,0.5*thickness);
    let aa=max(0.001,max(length(basis[0]),length(basis[1])));
    let softness=control(8u)*0.01;
    let profile=distance/half;
    let coverage=select(clamp(0.5+(half-distance)/aa,0.0,1.0),
        1.0-smoothstep(1.0-max(1e-6,softness),1.0,profile),softness>0.0);
    let inside=vec3<f32>(control(9u),control(10u),control(11u));
    let outside=vec3<f32>(control(12u),control(13u),control(14u));
    let rgb=mix(inside,outside,smoothstep(0.0,1.0,profile));
    let generated=vec4<f32>(rgb*coverage,coverage);
    textureStore(destination,pixel,generated+select(vec4<f32>(0.0),input*(1.0-coverage),control(16u)>0.5));
}
