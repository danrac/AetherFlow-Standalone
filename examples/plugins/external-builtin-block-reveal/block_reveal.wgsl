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

fn block_extent(step:f32,scans:f32,levels:f32) -> f32 {
    if scans<=1.0 { return 1.0; }
    return exp2(round(levels*(1.0-step/(scans-1.0))));
}

fn mean_block(cell:vec2<i32>,width:f32) -> vec4<f32> {
    let size=vec2<i32>(i32(params.width),i32(params.height));
    let stride=i32(width);
    let origin=clamp(cell,vec2<i32>(0),(size-1)/stride)*stride;
    let span=min(vec2<i32>(stride),size-origin);
    let taps=min(vec2<i32>(4),span);
    var sum=vec4<f32>(0.0);
    for (var y=0;y<taps.y;y++) {
        for (var x=0;x<taps.x;x++) {
            let offset=(vec2<i32>(x,y)*2+1)*span/(taps*2);
            sum+=textureLoad(source,origin+offset,0);
        }
    }
    return sum/f32(taps.x*taps.y);
}

fn block_at(pos:vec2<f32>,width:f32,bilerp:bool) -> vec4<f32> {
    if width<=1.0 { return textureLoad(source,vec2<i32>(pos),0); }
    if !bilerp { return mean_block(vec2<i32>(floor((pos+0.5)/width)),width); }
    let fp=(pos+0.5)/width-0.5;
    let cell=vec2<i32>(floor(fp));
    let amount=fract(fp);
    let a=mix(mean_block(cell,width),mean_block(cell+vec2<i32>(1,0),width),amount.x);
    let b=mix(mean_block(cell+vec2<i32>(0,1),width),mean_block(cell+vec2<i32>(1,1),width),amount.x);
    return mix(a,b,amount.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let progress=control(0u)*0.01;
    if progress>=1.0 { textureStore(destination,pixel,input); return; }
    let levels=max(1.0,ceil(log2(max(f32(params.width),f32(params.height)))));
    let scans=max(1.0,min(control(1u),levels+1.0));
    let level=progress*scans;
    let last=floor(level);
    let fraction=fract(level);
    let smoothed=control(3u)>0.5;
    let bilerp=control(5u)>0.5;
    let width=block_extent(last,scans,levels);
    let current=block_at(vec2<f32>(pixel),width,bilerp);
    var prior=select(current,vec4<f32>(0.0),control(4u)>0.5);
    if last>=1.0 {
        prior=block_at(vec2<f32>(pixel),block_extent(last-1.0,scans,levels),bilerp);
    }
    var mix_value=select(0.0,fraction,smoothed);
    if control(2u)>0.5 {
        let row=floor(f32(pixel.y)/width)+0.5;
        let rows=ceil(f32(params.height)/width);
        let soften=select(0.0,1.5,smoothed);
        let front=fraction*(rows+soften)-soften*0.5;
        mix_value=select(0.0,1.0,front>row);
        if smoothed { mix_value=smoothstep(row-soften*0.5,row+soften*0.5,front); }
    }
    textureStore(destination,pixel,mix(prior,current,mix_value));
}
