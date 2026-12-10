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

@group(0) @binding(3) var original: texture_2d<f32>;

fn load_channel_values(point: vec2<i32>, first: bool, repeat_edge: bool) -> vec4<f32> {
    let last = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    let zero = vec2<i32>(0);
    if !repeat_edge && (any(point<zero) || any(point>last)) { return vec4<f32>(0.0); }
    let src = textureLoad(source, clamp(point, zero, last), 0);
    if first {
        return vec4<f32>(src.rgb/select(1.0, src.a, src.a>0.0), src.a);
    }
    return src;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let radius = i32(control(1u));
    let initial = textureLoad(original, pixel, 0);
    if radius == 0 {
        textureStore(destination, pixel, initial);
        return;
    }
    let operation = u32(control(0u));
    let axis_mode = u32(control(3u));
    let repeat_edge = control(4u)>0.5;
    let first = params.stage_index==0u;
    let horizontal = params.stage_index%2u==0u;
    let needs_two_operations = operation>=2u;
    let last = params.stage_index==3u;
    let take_max = operation==1u || (operation==2u && params.stage_index>=2u) || (operation==3u && params.stage_index<2u);
    let active_axis = (horizontal && axis_mode!=2u) || (!horizontal && axis_mode!=1u);
    var filtered = load_channel_values(pixel, first, repeat_edge);
    if active_axis && (needs_two_operations || params.stage_index<2u) {
        let axis = select(vec2<i32>(0, 1), vec2<i32>(1, 0), horizontal);
        for (var distance = 1; distance <= radius; distance++) {
            let offset = axis*distance;
            let left = load_channel_values(pixel-offset, first, repeat_edge);
            let right = load_channel_values(pixel+offset, first, repeat_edge);
            filtered = select(min(filtered, min(left, right)), max(filtered, max(left, right)), take_max);
        }
    }
    if !last {
        textureStore(destination, pixel, filtered);
        return;
    }
    let channel = u32(control(2u));
    let alpha = clamp(select(initial.a, filtered.a, channel==1u || channel==2u), 0.0, 1.0);
    let original_rgb = initial.rgb/select(1.0, initial.a, initial.a>0.0);
    let rgb = max(vec3<f32>(0.0), select(original_rgb, filtered.rgb, vec3<bool>(
        channel==0u || channel==2u || channel==3u,
        channel==0u || channel==2u || channel==4u,
        channel==0u || channel==2u || channel==5u
    )));
    textureStore(destination, pixel, vec4<f32>(rgb*alpha, alpha));
}
