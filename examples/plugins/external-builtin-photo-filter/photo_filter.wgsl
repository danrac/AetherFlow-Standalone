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

const FILTERS = array<vec3<f32>, 20>(
    vec3<f32>(240.0, 140.0, 30.0), vec3<f32>(245.0, 155.0, 25.0),
    vec3<f32>(240.0, 180.0, 40.0), vec3<f32>(20.0, 110.0, 250.0),
    vec3<f32>(20.0, 95.0, 245.0), vec3<f32>(30.0, 180.0, 250.0),
    vec3<f32>(230.0, 30.0, 30.0), vec3<f32>(240.0, 130.0, 30.0),
    vec3<f32>(245.0, 225.0, 35.0), vec3<f32>(30.0, 200.0, 30.0),
    vec3<f32>(30.0, 200.0, 230.0), vec3<f32>(30.0, 55.0, 230.0),
    vec3<f32>(150.0, 30.0, 230.0), vec3<f32>(225.0, 30.0, 225.0),
    vec3<f32>(170.0, 120.0, 55.0), vec3<f32>(250.0, 0.0, 0.0),
    vec3<f32>(0.0, 40.0, 200.0), vec3<f32>(0.0, 135.0, 0.0),
    vec3<f32>(255.0, 210.0, 0.0), vec3<f32>(0.0, 190.0, 175.0)
);

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    if input.a <= 0.0 {
        textureStore(destination, pixel, vec4<f32>(0.0));
        return;
    }
    let rgb = input.rgb / input.a;
    let index = u32(control(0u));
    var tint = vec3<f32>(control(1u), control(2u), control(3u));
    if index < 20u {
        tint = FILTERS[index] / 255.0;
    }
    var output = mix(rgb, rgb * tint, control(4u) * 0.01);
    if control(5u) > 0.5 {
        let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
        let filtered_luma = dot(output, luma);
        if filtered_luma > 0.000001 {
            output *= dot(rgb, luma) / filtered_luma;
        }
    }
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
