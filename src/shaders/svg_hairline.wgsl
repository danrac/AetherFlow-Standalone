struct Params {
    region: vec4<u32>, // tile origin x/y, tile width/height
    canvas: vec4<u32>, // full width/height, major axis: 0 horizontal, 1 vertical
    line: vec4<i32>, // transformed endpoints in FDot6
    step: vec4<i32>, // global first/stop pixels, exact Q16 slope, minor position at tile origin
}

@group(0) @binding(0) var coverage_out: texture_storage_2d<rgba32float, write>;
@group(0) @binding(1) var<uniform> params: Params;

fn scaled_alpha(alpha: u32, scale: u32) -> u32 {
    return (alpha * scale) >> 6u;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.region.z || gid.y >= params.region.w { return; }
    let gx = i32(params.region.x + gid.x);
    let gy = i32(params.region.y + gid.y);
    var p = params.line.xy;
    var q = params.line.zw;
    let horizontal = params.canvas.z == 0u;
    var output_alpha = 0u;

    if horizontal {
        if p.x > q.x { let t = p; p = q; q = t; }
        let dx = q.x - p.x;
        let dy = q.y - p.y;
        if dx > 0 {
            let first = params.step.x;
            let stop = params.step.y;
            if gx >= first && gx < stop {
                let slope = params.step.z;
                let fy = params.step.w + (gx - i32(params.region.x)) * slope;
                var endpoint_scale = 64;
                if stop - first == 1 {
                    endpoint_scale = dx;
                } else if gx == first {
                    endpoint_scale = 64 - (p.x & 63);
                } else if gx == stop - 1 && (q.x & 63) != 0 {
                    endpoint_scale = q.x & 63;
                }
                let centered = max(fy + 32768, 0);
                let lower_y = centered >> 16;
                let fraction = u32((centered >> 8) & 255);
                let first_row = max(lower_y, 1) - 1;
                var alpha0 = 255u - fraction;
                var alpha1 = fraction;
                if endpoint_scale != 64 {
                    alpha0 = scaled_alpha(alpha0, u32(endpoint_scale));
                    alpha1 = scaled_alpha(alpha1, u32(endpoint_scale));
                }
                if dy == 0 {
                    if gy == lower_y { output_alpha = alpha1; }
                    if lower_y > 0 && gy == lower_y - 1 { output_alpha = alpha0; }
                } else {
                    if gy == first_row { output_alpha = alpha0; }
                    if gy == first_row + 1 { output_alpha = alpha1; }
                }
            }
        }
    } else {
        if p.y > q.y { let t = p; p = q; q = t; }
        let dy = q.y - p.y;
        let dx = q.x - p.x;
        if dy > 0 {
            let first = params.step.x;
            let stop = params.step.y;
            if gy >= first && gy < stop {
                let slope = params.step.z;
                let fx = params.step.w + (gy - i32(params.region.y)) * slope;
                var endpoint_scale = 64;
                if stop - first == 1 {
                    endpoint_scale = dy;
                } else if gy == first {
                    endpoint_scale = 64 - (p.y & 63);
                } else if gy == stop - 1 && (q.y & 63) != 0 {
                    endpoint_scale = q.y & 63;
                }
                let centered = max(fx + 32768, 0);
                let left_x = centered >> 16;
                let fraction = u32((centered >> 8) & 255);
                let first_column = max(left_x, 1) - 1;
                var alpha0 = 255u - fraction;
                var alpha1 = fraction;
                if endpoint_scale != 64 {
                    alpha0 = scaled_alpha(alpha0, u32(endpoint_scale));
                    alpha1 = scaled_alpha(alpha1, u32(endpoint_scale));
                }
                if dx == 0 {
                    if gx == left_x { output_alpha = alpha1; }
                    if left_x > 0 && gx == left_x - 1 { output_alpha = alpha0; }
                    if left_x == 0 && gx == 0 {
                        textureStore(
                            coverage_out,
                            vec2<i32>(gid.xy),
                            vec4<f32>(f32(alpha1) / 255.0, f32(alpha0) / 255.0, 1.0, f32(alpha1) / 255.0),
                        );
                        return;
                    }
                } else {
                    if gx == first_column { output_alpha = alpha0; }
                    if gx == first_column + 1 { output_alpha = alpha1; }
                }
            }
        }
    }
    textureStore(
        coverage_out,
        vec2<i32>(gid.xy),
        vec4<f32>(0.0, 0.0, 0.0, f32(output_alpha) / 255.0),
    );
}
