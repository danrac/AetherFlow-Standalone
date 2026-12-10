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

fn half_circle(u:f32) -> f32 {
    let x=2.0*u-1.0;
    return sqrt(max(0.0,1.0-x*x));
}

fn noise(index:i32,seed:u32) -> f32 {
    var h=bitcast<u32>(index)^((seed+1u)*0x9e3779b9u);
    h=(h^(h>>16u))*0x7feb352du;
    h=(h^(h>>15u))*0x846ca68bu;
    return f32((h^(h>>16u))>>8u)/8388608.0-1.0;
}

fn shape(kind:u32,cycles:f32,seed:u32) -> f32 {
    let u=fract(cycles);
    let half=half_circle(fract(2.0*u));
    switch kind {
        case 1u: { return select(-1.0,1.0,u<0.5); }
        case 2u: { return 1.0-4.0*abs(u-0.5); }
        case 3u: { return 2.0*u-1.0; }
        case 4u: { return select(-half,half,u<0.5); }
        case 5u: { return 2.0*half-1.0; }
        case 6u: { return 1.0-2.0*half; }
        case 7u: { return noise(i32(floor(cycles*2.0)),seed); }
        case 8u: {
            let point=cycles*2.0;
            let start=i32(floor(point));
            return mix(noise(start,seed),noise(start+1,seed),smoothstep(0.0,1.0,fract(point)));
        }
        default: { return sin(u*6.28318530718); }
    }
}

fn pin_weight(position:vec2<f32>,extent:vec2<f32>,pin:u32) -> f32 {
    let uv=clamp((position-0.5)/max(vec2<f32>(1.0),extent-1.0),vec2<f32>(0.0),vec2<f32>(1.0));
    let edge=min(uv,1.0-uv)*2.0;
    switch pin {
        case 1u: { return min(edge.x,edge.y); }
        case 2u: { return min(1.0,2.0*length(position/extent-0.5)); }
        case 3u: { return uv.x; }
        case 4u: { return uv.y; }
        case 5u: { return 1.0-uv.x; }
        case 6u: { return 1.0-uv.y; }
        case 7u: { return edge.y; }
        case 8u: { return edge.x; }
        default: { return 1.0; }
    }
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
    let height=control(1u);
    if height==0.0 { textureStore(destination,pixel,input); return; }
    let direction=radians(control(3u));
    var axis=vec2<f32>(sin(direction),-cos(direction));
    axis=select(axis,vec2<f32>(0.0),abs(axis)<vec2<f32>(1e-6));
    let normal=vec2<f32>(axis.y,-axis.x);
    let phase=control(6u)/360.0+params.time_seconds*control(4u);
    let samples=1+i32(control(7u));
    let pin=u32(control(5u));
    var output=vec4<f32>(0.0);
    if pin!=0u && pin_weight(local,extent,pin)==0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    for (var y=0;y<samples;y++) {
        for (var x=0;x<samples;x++) {
            let sub=(vec2<f32>(f32(x),f32(y))+0.5)/f32(samples)-0.5;
            let position=local+basis*sub;
            let cycles=dot(position,axis)/control(2u)+phase;
            let displacement=height*shape(u32(control(0u)),cycles,u32(control(8u)))*pin_weight(position,extent,pin);
            let mapped=position+normal*displacement;
            if all(mapped>=vec2<f32>(0.0)) && all(mapped<extent) {
                output+=sample_clamped(pixel_f+output_basis*(mapped-local));
            }
        }
    }
    textureStore(destination,pixel,output/f32(samples*samples));
}
