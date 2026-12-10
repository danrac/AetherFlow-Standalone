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

fn remap_layer(pixel: vec2<f32>, sample_position: vec2<f32>, local_position: vec2<f32>,
    bounds: vec2<f32>, inverse_basis: mat2x2<f32>) -> vec4<f32> {
    if any(sample_position < vec2<f32>(0.0)) || any(sample_position >= bounds) {
        return vec4<f32>(0.0);
    }
    return sample_clamped(pixel+inverse_basis*(sample_position-local_position));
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
    let squared = control(0u)>0.5;
    let center = extent*vec2<f32>(control(1u),control(2u));
    let zoom = control(3u)*0.01;
    let link = u32(control(4u));
    let radius = control(5u)*select(1.0,zoom,link>=1u);
    let feather = min(radius,control(6u)*select(1.0,zoom,link==2u));
    let opacity = control(7u)*0.01;
    let outside_color = select(vec4<f32>(0.0),input,control(8u)>0.5);
    if radius <= 0.0 || opacity <= 0.0 {
        textureStore(destination,pixel,outside_color);
        return;
    }
    let delta = local-center;
    let distance = select(length(delta),max(abs(delta.x),abs(delta.y)),squared);
    let pixel_size = max(1e-6,0.5*(length(basis[0])+length(basis[1])));
    var coverage = clamp((radius-distance)/pixel_size+0.5,0.0,1.0);
    if feather>pixel_size {
        coverage = 1.0-smoothstep(radius-feather,radius,distance);
    }
    if coverage<=0.0 {
        textureStore(destination,pixel,outside_color);
        return;
    }
    let magnified = remap_layer(pixel_f,center+delta/zoom,local,extent,output_basis);
    textureStore(destination,pixel,mix(outside_color,magnified,opacity*coverage));
}
