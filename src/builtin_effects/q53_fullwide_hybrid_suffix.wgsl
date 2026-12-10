// Appended to the exact Fullwide WGSL. The fallback helper and blend tree are
// intentionally reused byte-for-byte; only the generated scalar may come from
// a Q53 certified f32 bit pattern.
@group(0) @binding(4) var<storage, read> q53_certified_words: array<vec2<u32>>;

@compute @workgroup_size(8, 8, 1)
fn wide_turbulence_q53_hybrid_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= wide_params.width || gid.y >= wide_params.height { return; }
    let position = vec2<i32>(gid.xy);
    let source = textureLoad(wide_source, position, 0);
    if wide_params.width == 0u || wide_params.height == 0u
        || wide_params.width > 8192u || wide_params.height > 8192u {
        atomicOr(&wide_fault_status[0], W64_INVALID_CONTROL);
        textureStore(wide_output, position, source);
        return;
    }
    let index = gid.y * wide_params.width + gid.x;
    if index >= arrayLength(&q53_certified_words) {
        atomicOr(&wide_fault_status[0], W64_INVALID_CONTROL);
        textureStore(wide_output, position, source);
        return;
    }
    let certified = q53_certified_words[index];
    var route = RouteResult(W64_ZERO, W64_INVALID_CONTROL);
    if certified.y == 1u {
        let bits = certified.x;
        if (bits & 0x80000000u) != 0u
            || (bits & 0x7f800000u) == 0x7f800000u
            || bits > 0x3f800000u {
            route = RouteResult(W64_ZERO, W64_INVALID_CONTROL);
        } else {
            route = RouteResult(w64_from_f32_bits(bits), 0u);
        }
    } else if certified.y == 0u {
        route = wide_pixel_noise(gid.x, gid.y);
    } else {
        // Q53 flag 2 or an unknown flag is a fail-closed job error.
        route = RouteResult(W64_ZERO, W64_INVALID_CONTROL);
    }
    if route.fault != 0u {
        atomicOr(&wide_fault_status[0], route.fault);
        textureStore(wide_output, position, source);
        return;
    }
    let generated = wide_generated_color(route.value);
    let amount_bits = bitcast<u32>(wide_params.amount);
    let amount_exact = w64_from_f32_bits(amount_bits);
    let keep_bits = w64_to_f32_bits(w64_sub(w64_from_f32_bits(0x3f800000u), amount_exact));
    let keep_exact = w64_from_f32_bits(keep_bits);
    let alpha_exact = w64_from_f32_bits(bitcast<u32>(source.a));
    let rgb = vec3<f32>(
        bitcast<f32>(f32_blend_channel_bits(bitcast<u32>(source.r), bitcast<u32>(generated.r), alpha_exact, keep_exact, amount_exact)),
        bitcast<f32>(f32_blend_channel_bits(bitcast<u32>(source.g), bitcast<u32>(generated.g), alpha_exact, keep_exact, amount_exact)),
        bitcast<f32>(f32_blend_channel_bits(bitcast<u32>(source.b), bitcast<u32>(generated.b), alpha_exact, keep_exact, amount_exact))
    );
    textureStore(wide_output, position, vec4<f32>(rgb, source.a));
}
