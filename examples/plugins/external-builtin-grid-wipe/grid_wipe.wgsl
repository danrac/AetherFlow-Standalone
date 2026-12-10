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

fn metric(point: vec2<f32>, mode: u32) -> f32 {
    if mode==0u { return abs(point.x); }
    if mode==2u { return max(abs(point.x),abs(point.y)); }
    return length(point);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let completion = control(0u)*0.01;
    if completion<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    if completion>=1.0 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u))+vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u),control(39u));
    let center = extent*vec2<f32>(control(1u),control(2u));
    let angle = radians(control(3u));
    let matrix = mat2x2<f32>(vec2<f32>(cos(angle),-sin(angle)),vec2<f32>(sin(angle),cos(angle)));
    let shape = u32(control(6u));
    let far = max(max(metric(matrix*(-center),shape),metric(matrix*(extent-center),shape)),
        max(metric(matrix*(vec2<f32>(extent.x,0.0)-center),shape),
            metric(matrix*(vec2<f32>(0.0,extent.y)-center),shape)));
    let point = matrix*(local-center);
    let size = max(1.0,extent.x/control(5u));
    let cell = (floor(point/size)+0.5)*size;
    let order = clamp(metric(cell,shape)/max(far,1e-6),0.0,1.0);
    let rank = select(order,1.0-order,control(7u)>0.5);
    let shrink = clamp((completion*1.25-rank)*4.0,0.0,1.0);
    let dist = max(abs(point.x-cell.x),abs(point.y-cell.y));
    let lo = (1.0-shrink)*size*0.5-dist;
    let border = control(4u);
    let inside = select(select(0.0,1.0,lo>0.0),clamp(0.5+lo/max(border,1e-6),0.0,1.0),border>0.0);
    let coverage = select(select(inside,0.0,shrink>=1.0),1.0,shrink<=0.0);
    textureStore(destination,pixel,input*coverage);
}
