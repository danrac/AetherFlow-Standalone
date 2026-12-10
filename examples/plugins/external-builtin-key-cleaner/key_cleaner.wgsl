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

fn blur(p:vec2<i32>,input:vec4<f32>,axis:vec2<i32>,sigma:f32) -> vec4<f32> {
    if sigma<0.05 { return input; }
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let count=i32(ceil(3.0*sigma));
    let first=exp(-0.5/(sigma*sigma));
    let growth=first*first;
    var factor=first;
    var w=1.0;
    var sum=input;
    var normalize=1.0;
    for(var i=1;i<=count;i++) {
        let q=axis*i;
        w*=factor;
        factor*=growth;
        sum+=w*(textureLoad(source,clamp(p-q,vec2<i32>(0),hi),0)+textureLoad(source,clamp(p+q,vec2<i32>(0),hi),0));
        normalize+=2.0*w;
    }
    return sum/normalize;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let axis=select(vec2<i32>(0,1),vec2<i32>(1,0),params.stage_index==0u);
    let smooth_edges=control(1u)>0.5;
    let sigma=max(control(0u)*0.5,select(0.0,1.0,smooth_edges));
    let filtered=blur(pixel,input,axis,sigma);
    if params.stage_index==0u {
        textureStore(destination,pixel,filtered);
        return;
    }
    let base=textureLoad(original,pixel,0);
    if base.a<=1e-6 || base.a>=0.999999 || control(3u)==0.0 {
        textureStore(destination,pixel,base);
        return;
    }
    let strength=control(3u)*0.01;
    let soften=select(base.a,clamp((filtered.a-0.5)*1.5+0.5,0.0,1.0),smooth_edges);
    let refined=clamp((soften-0.5)*(control(2u)*0.01)+0.5,0.0,1.0);
    let alpha=mix(base.a,refined,strength);
    let straight=base.rgb/base.a;
    let donor=filtered.rgb/max(1e-6,filtered.a);
    let color=mix(straight,donor,select(0.0,strength*(1.0-base.a),sigma>0.0 && filtered.a>1e-6));
    textureStore(destination,pixel,vec4<f32>(color*alpha,alpha));
}
