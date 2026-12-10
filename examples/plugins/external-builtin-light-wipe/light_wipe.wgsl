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

fn metric(xy: vec2<f32>, shape: u32) -> f32 {
    if shape==0u { return abs(xy.x); }
    if shape==2u { return max(abs(xy.x),abs(xy.y)); }
    return length(xy);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let completion = control(0u)*0.01;
    if completion<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    if completion>=1.0 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u))+vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u),control(39u));
    let center=extent*vec2<f32>(control(1u),control(2u));
    let angle=radians(control(5u));
    let rotation=mat2x2<f32>(vec2<f32>(cos(angle),-sin(angle)),vec2<f32>(sin(angle),cos(angle)));
    let shape=u32(control(4u));
    let far=max(max(metric(rotation*(-center),shape),metric(rotation*(extent-center),shape)),
        max(metric(rotation*(vec2<f32>(extent.x,0.0)-center),shape),
            metric(rotation*(vec2<f32>(0.0,extent.y)-center),shape)));
    let reverse=control(10u)>0.5;
    let pos=metric(rotation*(local-center),shape);
    let boundary=far*select(completion,1.0-completion,reverse);
    if !select(pos>boundary,pos<boundary,reverse) {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let distance=(pos-boundary)/max(far*0.06,2.0);
    let envelope=min(completion*20.0,1.0)*min((1.0-completion)*20.0,1.0);
    let intensity=exp(-distance*distance)*control(3u)*0.01*envelope;
    let tint=select(vec3<f32>(control(7u),control(8u),control(9u))*input.a,input.rgb,control(6u)>0.5);
    var rgb=input.rgb+tint*intensity;
    if params.hdr==0u { rgb=min(rgb,vec3<f32>(input.a)); }
    textureStore(destination,pixel,vec4<f32>(rgb,input.a));
}
