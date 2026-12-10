
struct Params { dimensions: vec4<u32>, }
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> bins: array<atomic<u32>>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read_write> status: array<atomic<u32>>;

fn finite(value: f32) -> bool {
    return (bitcast<u32>(value) & 0x7f800000u) != 0x7f800000u;
}

fn histogram_bin(value: f32) -> u32 {
    let clamped = clamp(value, 0.0, 1.0);
    if clamped <= 0.0 { return 0u; }
    if clamped >= 1.0 { return 255u; }

    // Match the CPU oracle's f64 multiply from the exact f32 input. A f32
    // multiply can round a value just below a half-bin onto the tie (for
    // example 0x3f5e5e5e * 255 becomes 221.5), moving it into the next bin.
    // The f32 significand times 255 fits in u32 for inputs in [0,1], so round
    // the exact rational product by inspecting its power-of-two remainder.
    let bits = bitcast<u32>(clamped);
    let exponent = (bits >> 23u) & 255u;
    var significand = bits & 0x7fffffu;
    var shift = 149u;
    if exponent != 0u {
        significand |= 0x800000u;
        shift = 150u - exponent;
    }
    let product = significand * 255u;
    if shift > 32u { return 0u; }
    if shift == 32u {
        return select(0u, 1u, product >= 0x80000000u);
    }
    let quotient = product >> shift;
    let remainder = product & ((1u << shift) - 1u);
    let halfway = 1u << (shift - 1u);
    return quotient + select(0u, 1u, remainder >= halfway);
}

@compute @workgroup_size(16, 16, 1)
fn accumulate(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dimensions.x || gid.y >= params.dimensions.y { return; }
    let pixel = textureLoad(source_image, vec2<i32>(gid.xy), 0);
    let alpha = pixel.a;
    if !finite(pixel.r) || !finite(pixel.g) || !finite(pixel.b)
        || !finite(alpha) || alpha < 0.0 || alpha > 1.0 {
        atomicOr(&status[0], 1u);
        return;
    }
    atomicAdd(&bins[3u * 256u + histogram_bin(alpha)], 1u);
    if alpha > 1.1920928955078125e-7 {
        let red = pixel.r / alpha;
        let green = pixel.g / alpha;
        let blue = pixel.b / alpha;
        if !finite(red) || !finite(green) || !finite(blue) {
            atomicOr(&status[0], 1u);
            return;
        }
        atomicAdd(&bins[histogram_bin(red)], 1u);
        atomicAdd(&bins[256u + histogram_bin(green)], 1u);
        atomicAdd(&bins[512u + histogram_bin(blue)], 1u);
    } else if params.dimensions.z == 1u {
        atomicAdd(&bins[0u], 1u);
        atomicAdd(&bins[256u], 1u);
        atomicAdd(&bins[512u], 1u);
    }
}
