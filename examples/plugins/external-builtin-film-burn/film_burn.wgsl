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

fn random_cell(p:vec2<i32>,seed:u32) -> f32 {
    var word=(bitcast<u32>(p.x)*0x85ebca6bu)^(bitcast<u32>(p.y)*0xc2b2ae35u)^seed;
    word=(word^(word>>16u))*0x7feb352du;
    word=(word^(word>>15u))*0x846ca68bu;
    return f32((word^(word>>16u))>>8u)*(1.0/16777216.0);
}

fn noise(p:vec2<f32>,seed:u32) -> f32 {
    let cell=vec2<i32>(floor(p));
    let f=fract(p);
    let t=f*f*(3.0-2.0*f);
    let a=mix(random_cell(cell,seed),random_cell(cell+vec2<i32>(1,0),seed),t.x);
    let b=mix(random_cell(cell+vec2<i32>(0,1),seed),random_cell(cell+vec2<i32>(1,1),seed),t.x);
    return mix(a,b,t.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let burn=control(0u)*0.01;
    if burn<=0.0 || input.a<=0.0 { textureStore(destination,pixel,input); return; }
    if burn>=1.0 { textureStore(destination,pixel,vec4<f32>(0.0)); return; }
    let size=vec2<f32>(f32(params.width),f32(params.height));
    let center=vec2<f32>(control(1u),control(2u))*size;
    let point=vec2<f32>(pixel)+0.5;
    let distance=clamp(length(point-center)/max(length(size)*0.6,1.0),0.0,1.0);
    let feature=max(3.0,min(size.x,size.y)*0.09);
    let coordinate=point/feature;
    let seed=u32(control(3u));
    let pattern=(noise(coordinate,seed)*4.0+noise(coordinate*2.0,seed+1u)*2.0+noise(coordinate*4.0,seed+2u))/7.0;
    let front=pattern*0.55+(1.0-distance)*0.45;
    let remaining=1.1-burn*1.3;
    let band=min(burn*0.8,0.08);
    let scorched=smoothstep(remaining-band*2.0,remaining,front);
    let heat=smoothstep(remaining-band,remaining+band*0.15,front);
    let alpha=input.a*(1.0-smoothstep(remaining,remaining+band,front));
    let color=mix(rgb*(1.0-0.8*scorched),vec3<f32>(1.0,0.24,0.025),0.85*heat);
    textureStore(destination,pixel,vec4<f32>(color*alpha,alpha));
}
