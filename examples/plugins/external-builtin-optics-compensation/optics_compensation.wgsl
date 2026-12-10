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
    let half = control(0u)*0.00872664626;
    if half < 1e-6 {
        textureStore(destination,pixel,input);
        return;
    }
    let mode = u32(control(2u));
    let reference_size = select(select(extent.x,extent.y,mode==1u),length(extent),mode==2u);
    let reference_radius = max(1.0,reference_size*0.5);
    let focal = reference_radius/tan(half);
    let center = extent*vec2<f32>(control(3u),control(4u));
    let delta = local-center;
    let length_delta = length(delta);
    let reverse = control(1u)>0.5;
    var fit = 1.0;
    if control(5u)>0.5 {
        let corner = max(abs(center),abs(extent-center));
        let reach = max(1.0,length(corner));
        if reverse {
            fit=max(1.0,focal*tan(min(1.5697963,reach/reference_radius*half))/reach);
        } else {
            fit=min(1.0,atan(reach/focal)*reference_radius/(half*reach));
        }
    }
    let radius = length_delta*fit;
    var mapped = local;
    if radius > 1e-6 {
        let angle = radius/reference_radius*half;
        if !reverse && angle >= 1.5706963 {
            textureStore(destination,pixel,vec4<f32>(0.0));
            return;
        }
        var input_radius = atan(radius/focal)*reference_radius/half;
        if !reverse { input_radius=focal*tan(angle); }
        mapped=center+delta*(input_radius/length_delta);
    }
    textureStore(destination,pixel,remap_layer(pixel_f,mapped,local,extent,output_basis));
}
