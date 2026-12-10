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

@group(0) @binding(3) var original: texture_2d<f32>;

fn property(value:vec4<f32>,mode:u32) -> f32 {
    let rgb=clamp(value.rgb/max(1e-6,value.a),vec3<f32>(0.0),vec3<f32>(1.0));
    if mode<3u { return rgb[mode]*value.a; }
    let hi=max(rgb.r,max(rgb.g,rgb.b));
    let lo=min(rgb.r,min(rgb.g,rgb.b));
    switch mode {
        case 3u: { return value.a; }
        case 5u: { return (hi+lo)*0.5*value.a; }
        case 6u: { return (hi-lo)/max(1e-6,1.0-abs(hi+lo-1.0))*value.a; }
        default: { return dot(rgb,vec3<f32>(0.2126,0.7152,0.0722))*value.a; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let progress=control(0u)*0.01;
    let stage=params.stage_index;
    let base=textureLoad(original,pixel,0);
    if progress<=0.0 {
        textureStore(destination,pixel,base);
        return;
    }
    if progress>=1.0 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let mode=u32(control(3u));
    let sigma=control(4u)*0.5;
    let axis=select(vec2<i32>(0,1),vec2<i32>(1,0),stage==0u);
    var level=select(input.r,property(input,mode),stage==0u || sigma<0.05);
    if sigma>=0.05 {
        let radius=i32(ceil(3.0*sigma));
        let first=exp(-0.5/(sigma*sigma));
        let growth=first*first;
        var weight=1.0;
        var factor=first;
        var divisor=1.0;
        let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
        for(var i=1;i<=radius;i++) {
            weight*=factor;
            factor*=growth;
            let left=textureLoad(source,clamp(pixel-axis*i,vec2<i32>(0),hi),0);
            let right=textureLoad(source,clamp(pixel+axis*i,vec2<i32>(0),hi),0);
            level+=weight*select(left.r+right.r,property(left,mode)+property(right,mode),stage==0u);
            divisor+=2.0*weight;
        }
        level/=divisor;
    }
    if stage==0u {
        textureStore(destination,pixel,vec4<f32>(level));
        return;
    }
    level=select(level,1.0-level,control(5u)>0.5);
    let band=max(control(1u)*0.005,select(0.001,0.02,control(2u)>0.5));
    let front=progress*(1.0+2.0*band)-band;
    let coverage=smoothstep(front-band,front+band,level);
    textureStore(destination,pixel,base*coverage);
}
