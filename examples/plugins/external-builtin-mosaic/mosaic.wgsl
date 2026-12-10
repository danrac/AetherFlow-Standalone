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

fn block_edges(pixel: i32, extent: i32, blocks: f32) -> vec2<i32> {
    let size = max(1.0,f32(extent)/blocks);
    let index = floor(f32(pixel)/size);
    return vec2<i32>(i32(ceil(index*size)),min(extent,i32(ceil((index+1.0)*size))));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let x = block_edges(pixel.x,i32(params.width),control(0u));
    let y = block_edges(pixel.y,i32(params.height),control(1u));
    if control(2u)>0.5 {
        textureStore(destination,pixel,textureLoad(source,vec2<i32>((x.x+x.y)/2,(y.x+y.y)/2),0));
        return;
    }
    let horizontal = params.stage_index==0u;
    let range = select(y,x,horizontal);
    let length = max(1,range.y-range.x);
    let count = min(length,8);
    var sum = vec4<f32>(0.0);
    for (var i=0; i<count; i++) {
        let tap = range.x+((2*i+1)*length)/(2*count);
        let point = select(vec2<i32>(pixel.x,tap),vec2<i32>(tap,pixel.y),horizontal);
        sum += textureLoad(source,point,0);
    }
    textureStore(destination,pixel,sum/f32(count));
}
