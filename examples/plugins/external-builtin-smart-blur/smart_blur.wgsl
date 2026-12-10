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

fn sample_clamped(position: vec2<f32>) -> vec4<f32> {
    let hi = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    let position_clamped = clamp(position, vec2<f32>(0.0), vec2<f32>(hi));
    let corner = vec2<i32>(floor(position_clamped));
    let adjacent = min(corner + vec2<i32>(1), hi);
    let f = fract(position_clamped);
    let top = mix(textureLoad(source, corner, 0),
        textureLoad(source, vec2<i32>(adjacent.x, corner.y), 0), f.x);
    let bottom = mix(textureLoad(source, vec2<i32>(corner.x, adjacent.y), 0),
        textureLoad(source, adjacent, 0), f.x);
    return mix(top, bottom, f.y);
}

const LUMA: vec3<f32> = vec3<f32>(0.2126,0.7152,0.0722);

fn tap(pixel: vec2<i32>) -> vec4<f32> {
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    return textureLoad(source,clamp(pixel,vec2<i32>(0),hi),0);
}

fn neighborhood(pixel: vec2<i32>, center: vec4<f32>, radius: f32, range: f32, gaussian: bool) -> vec4<f32> {
    if radius<0.5 { return center; }
    let r=clamp(i32(ceil(radius)),1,24);
    let step=max(1,(r+2)/3);
    let spatial_denom=2.0*pow(max(radius*0.5,0.5),2.0);
    let range_denom=2.0*pow(max(range,0.001),2.0);
    let center_luma=dot(center.rgb,LUMA);
    var total=center;
    var divisor=1.0;
    let grid=r/step;
    for (var y=-grid;y<=grid;y++) {
        for (var x=-grid;x<=grid;x++) {
            let offset=vec2<i32>(x,y)*step;
            let distance_sq=f32(offset.x*offset.x+offset.y*offset.y);
            if distance_sq==0.0 || distance_sq>radius*radius+0.5 { continue; }
            let sample_color=tap(pixel+offset);
            var weight=0.0;
            if gaussian {
                let delta=sample_color-center;
                weight=exp(-distance_sq/spatial_denom-dot(delta,delta)/range_denom);
            } else {
                weight=select(0.0,1.0,abs(dot(sample_color.rgb,LUMA)-center_luma)<=range);
            }
            total+=sample_color*weight;
            divisor+=weight;
        }
    }
    return total/divisor;
}

fn luma_at(p: vec2<i32>) -> f32 { return dot(tap(p).rgb,LUMA); }

fn sobel(p: vec2<i32>) -> f32 {
    let a=luma_at(p+vec2<i32>(-1,-1));
    let b=luma_at(p+vec2<i32>(0,-1));
    let c=luma_at(p+vec2<i32>(1,-1));
    let d=luma_at(p+vec2<i32>(-1,0));
    let f=luma_at(p+vec2<i32>(1,0));
    let g=luma_at(p+vec2<i32>(-1,1));
    let h=luma_at(p+vec2<i32>(0,1));
    let i=luma_at(p+vec2<i32>(1,1));
    return length(vec2<f32>(c+2.0*f+i-a-2.0*d-g,g+2.0*h+i-a-2.0*b-c))*0.25;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let basis = mat2x2<f32>(
        vec2<f32>(control(32u), control(33u)),
        vec2<f32>(control(34u), control(35u))
    );
    let extent = vec2<f32>(control(38u), control(39u));
    let pixel_f = vec2<f32>(gid.xy);
    let local = basis * pixel_f + vec2<f32>(control(36u), control(37u)) + vec2<f32>(0.5);
    let det = determinant(basis);
    if abs(det) < 1e-12 {
        textureStore(destination, pixel, input);
        return;
    }
    let output_basis = mat2x2<f32>(
        vec2<f32>(basis[1].y, -basis[0].y),
        vec2<f32>(-basis[1].x, basis[0].x)
    ) * (1.0 / det);
    let radius=control(0u)*0.5*(length(output_basis[0])+length(output_basis[1]));
    let range=control(1u)*0.01;
    let mode=u32(control(2u));
    if params.stage_index==0u {
        textureStore(destination,pixel,neighborhood(pixel,input,radius,range,false));
        return;
    }
    if mode==0u {
        textureStore(destination,pixel,input);
        return;
    }
    let edge=sobel(pixel)>max(range,0.01)*0.5;
    let mask=select(0.0,input.a,edge);
    let output=select(input,vec4<f32>(vec3<f32>(mask),input.a),mode==1u || edge);
    textureStore(destination,pixel,output);
}
