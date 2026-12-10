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
    if input.a <= 0.0 { textureStore(destination, pixel, input); return; }
    let rgb = input.rgb / input.a;
    let view = u32(control(0u));
    let reduction = control(1u);
    if reduction == 0.0 || view == 1u {
        textureStore(destination,pixel,input);
        return;
    }
    let radius = max(1,i32(round(control(2u))));
    let limit = vec2<i32>(i32(params.width),i32(params.height))-1;
    let y_weights = vec3<f32>(0.2126,0.7152,0.0722);
    let base_luma = dot(rgb,y_weights);
    let sigma = clamp(reduction * 0.12,0.002,1.0);
    let scale = 1.0 / (sigma * sigma);
    let offsets = array<vec2<i32>,8>(vec2<i32>(1,0),vec2<i32>(-1,0),vec2<i32>(0,1),vec2<i32>(0,-1),
        vec2<i32>(1,1),vec2<i32>(1,-1),vec2<i32>(-1,1),vec2<i32>(-1,-1));
    var total = 1.0;
    var sum = rgb;
    for (var i=0u;i<8u;i++) {
        let value=textureLoad(source,clamp(pixel+offsets[i]*radius,vec2<i32>(0),limit),0);
        let sample=value.rgb/select(1.0,value.a,value.a>0.0);
        let diff=dot(sample,y_weights)-base_luma;
        let weight=value.a/(1.0+diff*diff*scale);
        sum+=sample*weight;
        total+=weight;
    }
    let average=sum/total;
    let chop=vec3<f32>(control(5u),control(6u),control(7u));
    let mix_factor=clamp(chop*(1.0-control(4u))*(1.0-control(8u)*0.01),vec3<f32>(0.0),vec3<f32>(1.0));
    var output=mix(rgb,average,mix_factor);
    let luma=dot(output,y_weights);
    output=mix(output,vec3<f32>(luma),min(1.0,control(3u)*0.1));
    if view==2u { output=abs(rgb-output); }
    textureStore(destination,pixel,vec4<f32>(output*input.a,input.a));
}
