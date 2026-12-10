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

fn wave(radius:f32,front:f32,travel:f32,wave_length:f32) -> f32 {
    let age=(front-radius)/travel;
    if age<0.0 || age>1.0 { return 0.0; }
    return sin((radius-front)*6.28318530718/wave_length)*(1.0-age);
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
    let pulse=control(2u)*control(4u)*0.0001;
    if pulse==0.0 || params.time_seconds<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let center=extent*vec2<f32>(control(0u),control(1u));
    let delta=local-center;
    let radius=length(delta);
    let travel=max(extent.x,extent.y)*0.5;
    let wave_length=max(2.0,travel*0.12);
    let front=travel*(params.time_seconds/control(3u));
    let height=pulse*wave_length*0.5;
    let offset=wave(radius,front,travel,wave_length)*height;
    if offset==0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let shift=delta*(offset/max(1e-6,radius));
    let mapped=local-shift;
    var output=vec4<f32>(0.0);
    if all(mapped>=vec2<f32>(0.0)) && all(mapped<extent) {
        output=sample_clamped(pixel_f-output_basis*shift);
    }
    if control(5u)>0.5 {
        let pixel_size=max(1e-6,0.5*(length(basis[0])+length(basis[1])));
        let slope=(wave(radius+0.5*pixel_size,front,travel,wave_length)
            -wave(radius-0.5*pixel_size,front,travel,wave_length))*height/pixel_size;
        output=vec4<f32>(output.rgb*clamp(1.0-slope*0.5,0.0,2.0),output.a);
    }
    if params.hdr==0u {
        output=vec4<f32>(min(output.rgb,vec3<f32>(output.a)),output.a);
    }
    textureStore(destination,pixel,output);
}
