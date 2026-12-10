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

fn straight(p: vec4<f32>) -> vec3<f32> { return p.rgb / max(1e-6,p.a); }

fn neighborhood(pixel: vec2<i32>, axis: vec2<i32>, sigma: f32, guided: bool) -> vec4<f32> {
    let center=textureLoad(source,pixel,0);
    if sigma<0.05 { return center; }
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let guide=textureLoad(original,pixel,0);
    let first=exp(-0.5/(sigma*sigma));
    let growth=first*first;
    let extent=i32(ceil(3.0*sigma));
    var weight=1.0;
    var factor=first;
    var sum=center;
    var normalization=1.0;
    for (var i=1;i<=extent;i++) {
        weight*=factor;
        factor*=growth;
        for (var side=-1;side<=1;side+=2) {
            let p=clamp(pixel+axis*(i*side),vec2<i32>(0),hi);
            let sample=textureLoad(source,p,0);
            var w=weight;
            if guided && guide.a>0.01 && sample.a>0.01 {
                let delta=straight(guide)-straight(textureLoad(original,p,0));
                w/=1.0+12.0*dot(delta,delta);
            }
            sum+=w*sample;
            normalization+=w;
        }
    }
    return sum/normalization;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let radius=control(0u);
    let sigma=radius*0.005*sqrt(control(1u)*control(1u)+control(2u)*control(2u));
    let axis=select(vec2<i32>(0,1),vec2<i32>(1,0),params.stage_index==0u);
    let filtered=neighborhood(pixel,axis,sigma,control(8u)>0.5);
    if params.stage_index==0u {
        textureStore(destination,pixel,filtered);
        return;
    }
    let base=textureLoad(original,pixel,0);
    let choke=(-control(3u))*0.005;
    var matte=filtered.a;
    if choke>0.0 { matte=(matte-choke)/(1.0-choke); }
    if choke<0.0 { matte/=1.0+choke; }
    matte=clamp((matte-0.5)*(1.0+control(4u)*0.03)+0.5,0.0,1.0);
    if control(5u)>0.5 { matte=1.0-matte; }
    let nearby=straight(filtered);
    let amount=select(0.0,control(7u)*0.01*(1.0-base.a),control(6u)>0.5 && filtered.a>1e-6);
    let color=mix(select(nearby,straight(base),base.a>1e-6),nearby,amount);
    textureStore(destination,pixel,vec4<f32>(color*matte,matte));
}
