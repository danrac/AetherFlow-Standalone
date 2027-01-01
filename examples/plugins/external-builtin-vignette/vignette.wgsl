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
    let local = mat2x2<f32>(vec2<f32>(control(32u), control(33u)), vec2<f32>(control(34u), control(35u)))
        * vec2<f32>(gid.xy) + vec2<f32>(control(36u), control(37u)) + vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u), control(39u));
    let offset = (local - extent*vec2<f32>(control(2u), control(3u))) / max(1.0, length(extent)*0.5);
    let distance = offset*tan(radians(control(1u))*0.5);
    // Neutral settings retain the existing layer-local lens calculation.
    var r2 = dot(distance, distance);
    if control(5u) != 100.0 || control(6u) != 1.0 || control(7u) != 0.0 {
        let angle = radians(control(9u));
        let dir = vec2f(cos(angle), sin(angle));
        let axis = vec2f(dot(distance,dir),dot(distance,vec2f(-dir.y,dir.x)));
        let stretch = sqrt(control(6u));
        let q = abs(axis * vec2f(1.0/stretch,stretch)) * (100.0/control(5u));
        let power = 2.0 + control(7u)*0.08;
        let peak = max(q.x,q.y);
        let scaled = q / max(peak,0.000001);
        r2 = peak*peak*pow(pow(scaled.x,power)+pow(scaled.y,power),2.0/power);
    }
    // Blend a finite feather with the native optical response.
    var falloff = 1.0 / (1.0 + r2);
    let soft = control(8u)*0.01;
    if soft < 1.0 {
        let hard = select(0.0,1.0,r2<1.0);
        let edge = 1.0-smoothstep(1.0-soft,1.0+soft+0.000001,sqrt(r2));
        falloff = mix(select(hard,sqrt(edge),soft>0.0),falloff,soft);
    }
    let luma = clamp(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
    let delta = control(0u)*0.01*(1.0-falloff*falloff);
    var output = rgb * (1.0 - delta*(1.0-control(4u)*0.01*luma));
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
