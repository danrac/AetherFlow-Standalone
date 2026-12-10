struct Params { data: array<vec4<f32>, 8> }
@group(0) @binding(0) var<storage, read> params: Params;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> previous: array<vec2<f32>>;
@group(0) @binding(3) var<storage, read_write> output: array<vec2<f32>>;
@group(0) @binding(4) var display_output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var<storage, read_write> pick_output: array<vec4<f32>>;

fn p(n: u32) -> f32 { return params.data[n / 4u][n % 4u]; }
fn encode(v: f32) -> f32 {
    if v <= 0.0031308 { return max(0.0, v) * 12.92; }
    return 1.055 * pow(v, 1.0 / 2.4) - 0.055;
}
fn straight(v: vec4<f32>) -> vec3<f32> {
    if v.a <= 1e-8 { return vec3<f32>(0.0); }
    return v.rgb / v.a;
}
fn chroma(c: vec3<f32>) -> vec3<f32> { return c / max(c.r + c.g + c.b, 1e-6); }
fn raw_matte(pixel: vec4<f32>) -> f32 {
    if pixel.a <= 1e-8 { return 0.0; }
    let c = straight(pixel);
    var raw = 1.0;
    if p(16u) < 0.5 {
        let rgb = vec3<f32>(encode(c.r), encode(c.g), encode(c.b));
        if rgb.r + rgb.g + rgb.b >= 1e-5 {
            let d = distance(chroma(rgb), chroma(vec3<f32>(p(4u), p(5u), p(6u))));
            let t = clamp((d - p(7u)) / max(p(8u), 1e-4), 0.0, 1.0);
            raw = t * t * (3.0 - 2.0 * t);
        }
    } else {
        let luminance = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
        let lo = min(p(17u), p(18u));
        let hi = max(p(17u), p(18u));
        let width = p(8u);
        if width <= 0.0 {
            raw = select(0.0, 1.0, luminance >= lo && luminance <= hi);
        } else {
            let low = clamp((luminance - lo + width) / width, 0.0, 1.0);
            let high = clamp((luminance - hi) / width, 0.0, 1.0);
            raw = low * low * (3.0 - 2.0 * low) * (1.0 - high * high * (3.0 - 2.0 * high));
        }
        if p(19u) >= 0.5 { raw = 1.0 - raw; }
    }
    return raw;
}

@compute @workgroup_size(16, 16)
fn pass_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(p(0u)); let h = u32(p(1u));
    if gid.x >= w || gid.y >= h { return; }
    let i = gid.y * w + gid.x;
    let stage = u32(p(2u));
    if stage == 0u {
        let pixel = textureLoad(source, vec2<i32>(gid.xy), 0);
        let raw = raw_matte(pixel);
        let shaped = pow(clamp((raw - min(p(9u), p(10u))) / max(abs(p(10u) - p(9u)), 1e-4), 0.0, 1.0), 1.0 / p(11u));
        output[i] = vec2<f32>(raw, shaped);
        return;
    }
    let morphology = stage <= 2u;
    let axis = (stage - 1u) % 2u;
    let radius = i32(select(p(13u), abs(p(12u)), morphology));
    let shrink = morphology && p(12u) < 0.0;
    var value = select(0.0, 1.0, shrink);
    for (var k = -radius; k <= radius; k += 1) {
        var x = i32(gid.x); var y = i32(gid.y);
        if axis == 0u { x = clamp(x + k, 0, i32(w) - 1); }
        else { y = clamp(y + k, 0, i32(h) - 1); }
        let v = previous[u32(y) * w + u32(x)].y;
        if morphology {
            if shrink { value = min(value, v); } else { value = max(value, v); }
        } else { value += v; }
    }
    if !morphology { value /= f32(2 * radius + 1); }
    output[i] = vec2<f32>(previous[i].x, value);
}

fn finish(pixel: vec4<f32>, raw: f32, matte: f32) -> vec4<f32> {
    var c = straight(pixel);
    let axis = select(1u, 2u, p(6u) > p(5u));
    let other = select(c.b, c.g, axis == 2u);
    let floor_value = (c.r + other) * 0.5 * (1.0 - p(15u)) + max(c.r, other) * p(15u);
    c[axis] -= max(0.0, c[axis] - floor_value) * p(14u) * (1.0 - raw);
    let alpha = pixel.a * matte;
    let keyed = vec4<f32>(c * alpha, alpha);
    return mix(pixel, keyed, p(20u));
}

@compute @workgroup_size(16, 16)
fn display_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(p(0u)); let h = u32(p(1u));
    if gid.x >= w || gid.y >= h { return; }
    let i = gid.y * w + gid.x;
    let pixel = textureLoad(source, vec2<i32>(gid.xy), 0);
    let values = previous[i];
    var result = finish(pixel, values.x, values.y);
    if p(21u) < 0.5 { result = vec4<f32>(values.x, values.x, values.x, 1.0); }
    else if p(21u) < 1.5 { result = vec4<f32>(values.y, values.y, values.y, 1.0); }
    else if p(21u) < 2.5 { result = vec4<f32>(straight(finish(pixel, values.x, 1.0)), 1.0); }
    textureStore(display_output, vec2<i32>(gid.xy), result);
}

@compute @workgroup_size(1, 1)
fn pick_main() {
    let w = u32(p(0u)); let h = u32(p(1u));
    let cx = i32(p(22u)); let cy = i32(p(23u));
    var total = vec3<f32>(0.0); var count = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let sx = clamp(cx + x, 0, i32(w) - 1);
            let sy = clamp(cy + y, 0, i32(h) - 1);
            let pixel = textureLoad(source, vec2<i32>(sx, sy), 0);
            if pixel.a > 1e-6 {
                let c = straight(pixel);
                total += vec3<f32>(encode(c.r), encode(c.g), encode(c.b));
                count += 1.0;
            }
        }
    }
    if count > 0.0 { pick_output[0] = vec4<f32>(total / count, count); }
    else { pick_output[0] = vec4<f32>(0.0); }
}
