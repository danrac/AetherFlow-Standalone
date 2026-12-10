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

fn alpha_at(point: vec2<i32>) -> f32 {
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    return textureLoad(source,clamp(point,vec2<i32>(0),hi),0).a;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u))+vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u),control(39u));
    let center=extent*vec2<f32>(control(0u),control(1u));
    let angle=radians(control(2u));
    let offset=abs(dot(local-center,vec2<f32>(cos(angle),sin(angle))));
    let half=max(0.5,control(4u)*0.5);
    let shape=u32(control(3u));
    let aa=max(0.001,max(length(basis[0]),length(basis[1])));
    var band=clamp(1.0-offset/half,0.0,1.0);
    if shape==1u { band=band*band*(3.0-2.0*band); }
    if shape==2u { band=clamp(0.5+(half-offset)/aa,0.0,1.0); }
    let reception=u32(control(11u));
    if band<=0.0 {
        textureStore(destination,pixel,select(input,vec4<f32>(0.0),reception==2u));
        return;
    }
    let sweep=band*control(5u)*0.01;
    let radius=max(1,i32(round(control(7u)/aa)));
    let horizontal=vec2<i32>(radius,0);
    let vertical=vec2<i32>(0,radius);
    let gradient=vec2<f32>(alpha_at(pixel+horizontal)-alpha_at(pixel-horizontal),
        alpha_at(pixel+vertical)-alpha_at(pixel-vertical));
    let edge=clamp(length(gradient),0.0,1.0);
    let intensity=sweep+band*edge*control(6u)*0.01;
    let color=vec3<f32>(control(8u),control(9u),control(10u));
    var rgb=input.rgb+color*intensity*input.a;
    var alpha=input.a;
    if reception==1u {
        let light_alpha=clamp(sweep,0.0,1.0);
        rgb+=color*intensity*(1.0-input.a);
        alpha=input.a+light_alpha*(1.0-input.a);
    }
    if reception==2u {
        alpha=clamp(intensity*input.a,0.0,1.0);
        rgb=color*alpha;
    }
    if params.hdr==0u { rgb=min(rgb,vec3<f32>(alpha)); }
    textureStore(destination,pixel,vec4<f32>(rgb,alpha));
}
