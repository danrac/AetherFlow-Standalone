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

fn warp_knot(position:vec2<f32>,knot:vec2<f32>,strength:f32,radius:f32,falloff:f32) -> vec2<f32> {
    let delta=position-knot;
    let weight=pow(max(0.0,1.0-length(delta)/radius),falloff);
    return knot+delta*max(0.02,1.0-clamp(strength,-4.0,0.95)*weight);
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
    let strengths=vec2<f32>(control(3u),control(6u))*select(0.01,0.001,control(0u)>0.5);
    if all(strengths==vec2<f32>(0.0)) {
        textureStore(destination,pixel,input);
        return;
    }
    let knot_1=extent*vec2<f32>(control(1u),control(2u));
    let knot_2=extent*vec2<f32>(control(4u),control(5u));
    let radius=max(0.5,0.5*length(extent));
    let falloff=control(9u);
    let samples=1+i32(control(8u));
    let tile=control(7u)>0.5;
    var total=vec4<f32>(0.0);
    for (var y=0;y<samples;y++) {
        for (var x=0;x<samples;x++) {
            let offset=(vec2<f32>(f32(x),f32(y))+0.5)/f32(samples)-0.5;
            let position=local+basis*offset;
            let warped=warp_knot(warp_knot(position,knot_1,strengths.x,radius,falloff),
                knot_2,strengths.y,radius,falloff);
            if tile {
                total+=sample_clamped(pixel_f+output_basis*(fract(warped/extent)*extent-local));
            } else if all(warped>=vec2<f32>(0.0)) && all(warped<extent) {
                total+=sample_clamped(pixel_f+output_basis*(warped-local));
            }
        }
    }
    textureStore(destination,pixel,total/f32(samples*samples));
}
