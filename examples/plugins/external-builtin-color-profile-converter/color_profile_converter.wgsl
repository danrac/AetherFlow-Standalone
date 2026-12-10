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

// D65 matrices from W3C CSS Color 4, section "Sample code for color conversions".
fn to_xyz(rgb: vec3<f32>, gamut: u32) -> vec3<f32> {
    var x = vec3<f32>(0.41239080, 0.35758434, 0.18048079);
    var y = vec3<f32>(0.21263901, 0.71516868, 0.07219232);
    var z = vec3<f32>(0.01933082, 0.11919478, 0.95053215);
    switch gamut {
        case 1u: {
            x = vec3<f32>(0.48657095, 0.26566769, 0.19821729);
            y = vec3<f32>(0.22897456, 0.69173852, 0.07928691);
            z = vec3<f32>(0.0, 0.04511338, 1.04394437);
        }
        case 2u: {
            x = vec3<f32>(0.63695805, 0.14461690, 0.16888098);
            y = vec3<f32>(0.26270021, 0.67799807, 0.05930172);
            z = vec3<f32>(0.0, 0.02807269, 1.06098506);
        }
        default: {}
    }
    return vec3<f32>(dot(rgb, x), dot(rgb, y), dot(rgb, z));
}

fn from_xyz(xyz: vec3<f32>, gamut: u32) -> vec3<f32> {
    var r = vec3<f32>(3.24096994, -1.53738318, -0.49861076);
    var g = vec3<f32>(-0.96924364, 1.87596750, 0.04155506);
    var b = vec3<f32>(0.05563008, -0.20397696, 1.05697151);
    switch gamut {
        case 1u: {
            r = vec3<f32>(2.49349691, -0.93138362, -0.40271078);
            g = vec3<f32>(-0.82948897, 1.76266406, 0.02362469);
            b = vec3<f32>(0.03584583, -0.07617239, 0.95688452);
        }
        case 2u: {
            r = vec3<f32>(1.71665119, -0.35567078, -0.25336628);
            g = vec3<f32>(-0.66668435, 1.61648124, 0.01576855);
            b = vec3<f32>(0.01763986, -0.04277061, 0.94210312);
        }
        default: {}
    }
    return vec3<f32>(dot(xyz, r), dot(xyz, g), dot(xyz, b));
}

fn decode_transfer(rgb: vec3<f32>, curve: u32) -> vec3<f32> {
    let v = abs(rgb);
    switch curve {
        case 1u: {
            return sign(rgb) * select(pow((v + 0.055) / 1.055, vec3<f32>(2.4)),
                v / 12.92, v <= vec3<f32>(0.04045));
        }
        case 2u: { return sign(rgb) * pow(v, vec3<f32>(2.4)); }
        default: { return rgb; }
    }
}

fn encode_transfer(rgb: vec3<f32>, curve: u32) -> vec3<f32> {
    let v = abs(rgb);
    switch curve {
        case 1u: {
            return sign(rgb) * select(1.055 * pow(v, vec3<f32>(1.0 / 2.4)) - 0.055,
                v * 12.92, v <= vec3<f32>(0.0031308));
        }
        case 2u: { return sign(rgb) * pow(v, vec3<f32>(1.0 / 2.4)); }
        default: { return rgb; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pos = vec2<i32>(gid.xy);
    let original = textureLoad(source, pos, 0);
    let input_gamut = u32(control(0u));
    let output_gamut = u32(control(1u));
    let input_curve = u32(control(2u));
    let output_curve = u32(control(3u));
    if original.a <= 0.0 || (input_gamut == output_gamut && input_curve == output_curve) {
        textureStore(destination, pos, original);
        return;
    }
    var linear_rgb = decode_transfer(original.rgb / original.a, input_curve);
    if input_gamut != output_gamut {
        linear_rgb = from_xyz(to_xyz(linear_rgb, input_gamut), output_gamut);
    }
    var encoded = encode_transfer(linear_rgb, output_curve);
    if control(4u) > 0.5 || params.hdr == 0u {
        encoded = clamp(encoded, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pos, vec4<f32>(encoded * original.a, original.a));
}
