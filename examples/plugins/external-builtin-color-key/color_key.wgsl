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

fn tap(pos:vec2<i32>) -> f32 {
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    return textureLoad(source,clamp(pos,vec2<i32>(0),hi),0).a;
}

fn extreme(a:f32,b:f32,shrink:bool) -> f32 { return select(max(a,b),min(a,b),shrink); }

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let stage=params.stage_index;
    if stage==0u {
        let difference=abs(rgb-vec3<f32>(control(0u),control(1u),control(2u)));
        let distance=max(difference.r,max(difference.g,difference.b));
        let matte=select(0.0,1.0,distance>control(3u)/255.0);
        textureStore(destination,pixel,vec4<f32>(matte));
        return;
    }
    if stage<=2u {
        let axis=select(vec2<i32>(0,1),vec2<i32>(1,0),stage==1u);
        let thin=control(4u);
        let radius=i32(floor(abs(thin)));
        let shrink=thin>=0.0;
        var core=input.a;
        for (var i=1;i<=radius;i++) {
            core=extreme(extreme(core,tap(pixel-axis*i),shrink),tap(pixel+axis*i),shrink);
        }
        let next=axis*(radius+1);
        let outer=extreme(extreme(core,tap(pixel-next),shrink),tap(pixel+next),shrink);
        textureStore(destination,pixel,vec4<f32>(mix(core,outer,fract(abs(thin)))));
        return;
    }
    let sigma=control(5u)*0.5;
    let axis=select(vec2<i32>(0,1),vec2<i32>(1,0),stage==3u);
    var matte=input.a;
    if sigma>=0.05 {
        let radius=i32(ceil(3.0*sigma));
        let first=exp(-0.5/(sigma*sigma));
        let growth=first*first;
        var next=first;
        var factor=1.0;
        var divisor=1.0;
        for (var i=1;i<=radius;i++) {
            factor*=next;
            next*=growth;
            matte+=factor*(tap(pixel-axis*i)+tap(pixel+axis*i));
            divisor+=2.0*factor;
        }
        matte/=divisor;
    }
    if stage==3u {
        textureStore(destination,pixel,vec4<f32>(matte));
    } else {
        textureStore(destination,pixel,textureLoad(original,pixel,0)*matte);
    }
}
