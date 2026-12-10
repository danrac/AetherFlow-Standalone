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

const CODE_SCALE:f32=0.002/0.6;
const LOG2_10:f32=3.32192809489;

fn decode(code:vec3<f32>,black:f32,white:f32,gamma:f32,knee:f32) -> vec3<f32> {
    let offset=exp2((black-white)*CODE_SCALE*LOG2_10/gamma);
    let exposure=exp2((code*1023.0-white)*CODE_SCALE*LOG2_10/gamma);
    let linear=max(vec3<f32>(0.0),(exposure-offset)/max(1e-6,1.0-offset));
    if knee>=1.0 { return linear; }
    let width=1.0-knee;
    let shoulder=knee+width*(1.0-exp(-max(vec3<f32>(0.0),linear-knee)/width));
    return select(linear,shoulder,linear>vec3<f32>(knee));
}

fn encode(exposure:vec3<f32>,black:f32,white:f32,gamma:f32,knee:f32) -> vec3<f32> {
    var linear=max(vec3<f32>(0.0),exposure);
    if knee<1.0 {
        let width=1.0-knee;
        let shoulder=knee-width*log(max(vec3<f32>(1e-6),1.0-(linear-knee)/width));
        linear=select(linear,shoulder,linear>vec3<f32>(knee));
    }
    let offset=exp2((black-white)*CODE_SCALE*LOG2_10/gamma);
    let code=white+log2(max(vec3<f32>(1e-12),offset+linear*(1.0-offset)))*gamma/(CODE_SCALE*LOG2_10);
    return code/1023.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let mode=u32(control(0u));
    let black=control(1u);
    let white=control(2u);
    let inner_black=control(3u);
    let inner_white=control(4u);
    let gamma=control(5u);
    let knee=1.0-min(control(6u)*0.01,0.99);
    if white<=black || inner_white<=inner_black || input.a<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    var output=rgb;
    switch mode {
        case 0u: {
            output=encode((rgb-inner_black)/(inner_white-inner_black),black,white,gamma,knee);
        }
        case 1u: {
            output=inner_black+decode(rgb,black,white,gamma,knee)*(inner_white-inner_black);
        }
        default: {
            let normalized=inner_black+decode(rgb,black,white,1.0,1.0)*(inner_white-inner_black);
            let standard=encode(normalized,95.0,685.0,1.0,1.0);
            let identity=black==95.0 && white==685.0 && inner_black==0.0 && inner_white==1.0;
            output=pow(max(vec3<f32>(0.0),select(standard,rgb,identity)),vec3<f32>(1.0/gamma));
        }
    }
    if params.hdr==0u { output=clamp(output,vec3<f32>(0.0),vec3<f32>(1.0)); }
    textureStore(destination,pixel,vec4<f32>(output*input.a,input.a));
}
