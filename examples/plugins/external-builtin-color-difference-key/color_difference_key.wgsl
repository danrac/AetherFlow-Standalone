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

fn perceptual(c:vec3<f32>) -> vec3<f32> {
    let p=clamp(c,vec3<f32>(0.0),vec3<f32>(1.0));
    return select(12.92*p,1.055*pow(p,vec3<f32>(1.0/2.4))-0.055,p>vec3<f32>(0.0031308));
}

fn curve(value:f32,i:u32) -> f32 {
    let black=control(i);
    let white=control(i+1u);
    let t=clamp((255.0*value-black)/max(0.0255,white-black),0.0,1.0);
    return pow(t,1.0/control(i+2u));
}

fn partial(value:f32,i:u32) -> f32 {
    return mix(control(i+3u),control(i+4u),curve(value,i))/255.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    var view=u32(control(0u));
    if view==0u { textureStore(destination,pixel,input); return; }
    var sample_color=input;
    if view==8u {
        let size=vec2<i32>(i32(params.width),i32(params.height));
        let halves=max(vec2<i32>(1),size/2);
        let quadrant=pixel>=halves;
        view=select(select(2u,4u,quadrant.x),select(6u,7u,quadrant.x),quadrant.y);
        let origin=select(vec2<i32>(0),halves,quadrant);
        let dimensions=select(halves,max(vec2<i32>(1),size-halves),quadrant);
        let sample_pixel=min((pixel-origin)*size/dimensions,size-1);
        sample_color=textureLoad(source,sample_pixel,0);
    }
    var straight=select(sample_color.rgb/max(sample_color.a,1e-8),rgb,control(0u)!=8.0);
    var key=vec3<f32>(control(1u),control(2u),control(3u));
    if control(4u)>0.5 {
        straight=perceptual(straight);
        key=perceptual(key);
    }
    var channel=0u;
    if key.g>=key.r && key.g>=key.b { channel=1u; }
    else if key.b>=key.r && key.b>=key.g { channel=2u; }
    let first=select(0u,1u,channel==0u);
    let second=select(2u,1u,channel==2u);
    let a=1.0-clamp((straight[channel]-straight[first])/max(0.001,key[channel]-key[first]),0.0,1.0);
    let b=1.0-clamp((straight[channel]-straight[second])/max(0.001,key[channel]-key[second]),0.0,1.0);
    let ca=partial(a,5u);
    let cb=partial(b,10u);
    let merged=curve(max(ca,cb),15u);
    if view==7u {
        textureStore(destination,pixel,sample_color*merged);
        return;
    }
    var matte=merged;
    switch view {
        case 1u: { matte=a; }
        case 2u: { matte=ca; }
        case 3u: { matte=b; }
        case 4u: { matte=cb; }
        case 5u: { matte=max(a,b); }
        default: {}
    }
    textureStore(destination,pixel,vec4<f32>(vec3<f32>(matte*sample_color.a),1.0));
}
