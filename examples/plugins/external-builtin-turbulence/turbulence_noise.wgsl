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

@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var output_tex: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var original_tex: texture_2d<f32>;

fn p(i: u32) -> f32 { return params.values[i / 4u][i % 4u]; }
fn cache_origin_x(i: u32) -> i32 { return i32(p(14u + i)); }
fn cache_origin_y(i: u32) -> i32 { return i32(p(18u + i)); }
fn cache_width(i: u32) -> u32 { return u32(p(22u + i)); }
fn cache_height(i: u32) -> u32 { return u32(p(26u + i)); }

fn mul32(a: u32, b: u32) -> vec2<u32> {
    let a0 = a & 65535u;
    let a1 = a >> 16u;
    let b0 = b & 65535u;
    let b1 = b >> 16u;
    let w0 = a0 * b0;
    let t = a1 * b0 + (w0 >> 16u);
    let w1 = (t & 65535u) + (a0 * b1);
    let hi = a1 * b1 + (t >> 16u) + (w1 >> 16u);
    let lo = (w1 << 16u) | (w0 & 65535u);
    return vec2<u32>(lo, hi);
}
fn mul64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let low = mul32(a.x, b.x);
    return vec2<u32>(low.x, low.y + a.y * b.x + a.x * b.y);
}
fn shr64(a: vec2<u32>, n: u32) -> vec2<u32> {
    if n == 0u { return a; }
    if n < 32u { return vec2<u32>((a.x >> n) | (a.y << (32u - n)), a.y >> n); }
    if n < 64u { return vec2<u32>(a.y >> (n - 32u), 0u); }
    return vec2<u32>(0u);
}
fn hash_value(x: i32, y: i32, seed: u32) -> f32 {
    let xx = vec2<u32>(bitcast<u32>(x), select(0u, 0xffffffffu, x < 0));
    let yy = vec2<u32>(bitcast<u32>(y), select(0u, 0xffffffffu, y < 0));
    var n = mul64(xx, vec2<u32>(0x7f4a7c15u, 0x9e3779b9u))
        ^ mul64(yy, vec2<u32>(0x1ce4e5b9u, 0xbf58476du))
        ^ vec2<u32>(seed, 0u);
    n = mul64(n ^ shr64(n, 30u), vec2<u32>(0x1ce4e5b9u, 0xbf58476du));
    n = mul64(n ^ shr64(n, 27u), vec2<u32>(0x133111ebu, 0x94d049bbu));
    n = n ^ shr64(n, 31u);
    return f32(n.y) / 4294967296.0;
}
fn noise2(x: f32, y: f32, seed: u32) -> f32 {
    let ix = i32(floor(x));
    let iy = i32(floor(y));
    let fx = x - f32(ix);
    let fy = y - f32(iy);
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let top = hash_value(ix, iy, seed) * (1.0 - sx) + hash_value(ix + 1, iy, seed) * sx;
    let bottom = hash_value(ix, iy + 1, seed) * (1.0 - sx) + hash_value(ix + 1, iy + 1, seed) * sx;
    return top * (1.0 - sy) + bottom * sy;
}
fn cached_noise2(x: f32, y: f32, octave: u32) -> f32 {
    let ix = i32(floor(x));
    let iy = i32(floor(y));
    let fx = x - f32(ix);
    let fy = y - f32(iy);
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let origin_x = cache_origin_x(octave);
    let origin_y = cache_origin_y(octave);
    let base = vec2<i32>(ix - origin_x, iy - origin_y);
    let top = textureLoad(source_tex, base, 0)[octave] * (1.0 - sx)
        + textureLoad(source_tex, base + vec2<i32>(1, 0), 0)[octave] * sx;
    let bottom = textureLoad(source_tex, base + vec2<i32>(0, 1), 0)[octave] * (1.0 - sx)
        + textureLoad(source_tex, base + vec2<i32>(1, 1), 0)[octave] * sx;
    return top * (1.0 - sy) + bottom * sy;
}
fn positive_scale(value: f32) -> f32 {
    let bits = bitcast<u32>(value);
    let finite = (bits & 0x7f800000u) != 0x7f800000u;
    let positive = (bits & 0x80000000u) == 0u;
    return select(1e-6, value, finite && positive && value > 0.0);
}

fn direct_result(src: vec4<f32>, pixel: vec2<u32>) -> vec4<f32> {
    let amount = clamp(p(0u), 0.0, 1.0);
    let scale = positive_scale(p(1u));
    let ox = p(2u);
    let oy = p(3u);
    let rot = p(4u) * 0.017453292519943295;
    let speed = p(5u);
    let phase = p(6u);
    let seed = u32(max(0.0, p(7u)));
    let octaves = u32(clamp(floor(p(8u) + 0.5), 1.0, 8.0));
    let lac = clamp(p(9u), 1.0, 4.0);
    let persistence = clamp(p(10u), 0.0, 1.0);
    let co = cos(rot);
    let si = sin(rot);
    let dx = f32(pixel.x) - f32(params.width) * 0.5;
    let dy = f32(pixel.y) - f32(params.height) * 0.5;
    var nx = (dx * co - dy * si + f32(params.width) * 0.5 + ox) / scale
        + params.time_seconds * speed + phase;
    var ny = (dx * si + dy * co + f32(params.height) * 0.5 + oy) / scale;
    var total = 0.0;
    var norm = 0.0;
    var freq = 1.0;
    var amp = 1.0;
    for (var i = 0u; i < octaves; i = i + 1u) {
        total += noise2(nx * freq, ny * freq, seed + i) * amp;
        norm += amp;
        freq *= lac;
        amp *= persistence;
    }
    let v = total / max(norm, 1e-20);
    let gen = vec3<f32>(v);
    let rgb = src.rgb * (1.0 - amount) + gen * src.a * amount;
    return vec4<f32>(rgb, src.a);
}

fn cache_coordinates(pixel: vec2<u32>) -> array<vec2<f32>, 4> {
    let ox = p(2u);
    let oy = p(3u);
    let rot = p(4u) * 0.017453292519943295;
    let speed = p(5u);
    let phase = p(6u);
    let scale = positive_scale(p(1u));
    let lac = clamp(p(9u), 1.0, 4.0);
    let co = cos(rot);
    let si = sin(rot);
    let dx = f32(pixel.x) - f32(params.width) * 0.5;
    let dy = f32(pixel.y) - f32(params.height) * 0.5;
    let nx = (dx * co - dy * si + f32(params.width) * 0.5 + ox) / scale
        + params.time_seconds * speed + phase;
    let ny = (dx * si + dy * co + f32(params.height) * 0.5 + oy) / scale;
    var coords: array<vec2<f32>, 4>;
    var freq = 1.0;
    for (var i = 0u; i < 4u; i = i + 1u) {
        coords[i] = vec2<f32>(nx * freq, ny * freq);
        freq *= lac;
    }
    return coords;
}

@compute @workgroup_size(8, 8, 1)
fn prepare(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = gid.xy;
    if p(11u) != 1.0 {
        let src = textureLoad(source_tex, vec2<i32>(pixel), 0);
        textureStore(output_tex, vec2<i32>(pixel), direct_result(src, pixel));
        return;
    }
    let atlas_width = u32(p(12u));
    let atlas_height = u32(p(13u));
    if pixel.x >= atlas_width || pixel.y >= atlas_height { return; }
    let seed = u32(max(0.0, p(7u)));
    var values = vec4<f32>(0.0);
    let octaves = u32(clamp(floor(p(8u) + 0.5), 1.0, 4.0));
    for (var octave = 0u; octave < octaves; octave = octave + 1u) {
        if pixel.x < cache_width(octave) && pixel.y < cache_height(octave) {
            let x = cache_origin_x(octave) + i32(pixel.x);
            let y = cache_origin_y(octave) + i32(pixel.y);
            values[octave] = hash_value(x, y, seed + octave);
        }
    }
    textureStore(output_tex, vec2<i32>(pixel), values);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = gid.xy;
    if params.stage_index != 1u {
        let src = textureLoad(source_tex, vec2<i32>(pixel), 0);
        textureStore(output_tex, vec2<i32>(pixel), direct_result(src, pixel));
        return;
    }
    if p(11u) != 1.0 {
        textureStore(output_tex, vec2<i32>(pixel), textureLoad(source_tex, vec2<i32>(pixel), 0));
        return;
    }
    let coords = cache_coordinates(pixel);
    var use_cache = true;
    let octaves = u32(clamp(floor(p(8u) + 0.5), 1.0, 4.0));
    for (var octave = 0u; octave < octaves; octave = octave + 1u) {
        let ix = i32(floor(coords[octave].x));
        let iy = i32(floor(coords[octave].y));
        let origin_x = cache_origin_x(octave);
        let origin_y = cache_origin_y(octave);
        if ix < origin_x || iy < origin_y
            || ix + 1 >= origin_x + i32(cache_width(octave))
            || iy + 1 >= origin_y + i32(cache_height(octave)) {
            use_cache = false;
        }
    }
    let src = textureLoad(original_tex, vec2<i32>(pixel), 0);
    if !use_cache {
        textureStore(output_tex, vec2<i32>(pixel), direct_result(src, pixel));
        return;
    }
    let amount = clamp(p(0u), 0.0, 1.0);
    let seed = u32(max(0.0, p(7u)));
    let lac = clamp(p(9u), 1.0, 4.0);
    let persistence = clamp(p(10u), 0.0, 1.0);
    var total = 0.0;
    var norm = 0.0;
    var amp = 1.0;
    for (var octave = 0u; octave < octaves; octave = octave + 1u) {
        total += cached_noise2(coords[octave].x, coords[octave].y, octave) * amp;
        norm += amp;
        amp *= persistence;
    }
    let v = total / max(norm, 1e-20);
    let gen = vec3<f32>(v);
    let rgb = src.rgb * (1.0 - amount) + gen * src.a * amount;
    textureStore(output_tex, vec2<i32>(pixel), vec4<f32>(rgb, src.a));
}
