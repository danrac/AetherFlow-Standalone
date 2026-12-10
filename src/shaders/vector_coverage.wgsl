struct Params {
    dims: vec4<u32>, // width, height, tile columns, tile size
    flags: vec4<u32>, // fill rule, global pixel origin x/y, reserved
    bin_origin: vec4<u32>, // origin subtracted from fixed-point edges
}

struct Edge {
    fixed: vec4<i32>, // x at top (FDot16), slope, first scan row, last scan row
    bounds: vec4<i32>, // max endpoint x in 1/256 px, reserved
}

@group(0) @binding(0) var<storage, read> segments: array<Edge>;
@group(0) @binding(1) var<storage, read> tile_ranges: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read> tile_indices: array<u32>;
@group(0) @binding(3) var coverage_out: texture_storage_2d<rgba32float, write>;
@group(0) @binding(4) var<uniform> params: Params;

fn crossing_at(edge: Edge, scan_y: i32) -> i32 {
    let x_fixed = edge.fixed.x + (scan_y - edge.fixed.z) * edge.fixed.y;
    let whole = x_fixed >> 16;
    let fraction = x_fixed & 65535;
    return whole + select(0, 1, fraction >= 32768);
}

fn winding_at_q(pixel_left_q: i32, scan_y: i32, first: u32, count: u32) -> i32 {
    var winding = 0;
    for (var offset = 0u; offset < count; offset += 1u) {
        let edge = segments[tile_indices[first + offset]];
        if scan_y >= edge.fixed.z && scan_y <= edge.fixed.w && crossing_at(edge, scan_y) > pixel_left_q {
            winding += edge.bounds.y;
        }
    }
    return winding;
}

fn add_alpha(current: u32, increment: u32) -> u32 {
    let sum = current + increment;
    return sum - (sum >> 8u);
}

// Match TinySkia's fixed-point SuperBlitter: edge x coordinates are rounded
// to quarter-pixel units, partial spans contribute 16 alpha units per
// quarter, and complete spans use the row's vertical maximum.
fn add_span_alpha(pixel_x: i32, left_q: i32, right_q: i32, row_max: u32) -> u32 {
    let pixel_left = pixel_x * 4;
    let pixel_right = pixel_left + 4;
    let overlap = max(0, min(right_q, pixel_right) - max(left_q, pixel_left));
    if overlap == 4 {
        return row_max;
    }
    return u32(overlap) * 16u;
}

// Quarter-pixel crossings inside a pixel have exactly three possible
// positions. Accumulate coincident counts/winding in those fixed slots during
// one edge-list scan, then consume them from left to right.
fn subrow_alpha(pixel_x: i32, scan_y: i32, first: u32, count: u32, row_max: u32) -> u32 {
    let pixel_left_q = pixel_x * 4;
    let pixel_right_q = pixel_left_q + 4;
    var winding = 0;
    var event_counts = array<u32, 3>(0u, 0u, 0u);
    var event_windings = array<i32, 3>(0, 0, 0);
    var has_local_event = false;
    for (var offset = 0u; offset < count; offset += 1u) {
        let edge = segments[tile_indices[first + offset]];
        if scan_y >= edge.fixed.z && scan_y <= edge.fixed.w {
            let edge_q = crossing_at(edge, scan_y);
            if edge_q > pixel_left_q {
                winding += edge.bounds.y;
                if edge_q < pixel_right_q {
                    has_local_event = true;
                    let slot = u32(edge_q - pixel_left_q - 1);
                    event_counts[slot] += 1u;
                    event_windings[slot] += edge.bounds.y;
                }
            }
        }
    }
    let rule_winding = params.flags.x != 0u;
    var inside = select((winding & 1) != 0, winding != 0, rule_winding);
    if !has_local_event {
        return select(0u, row_max, inside);
    }
    var alpha = 0u;
    var cursor_q = pixel_left_q;
    for (var slot = 0u; slot < 3u; slot += 1u) {
        if event_counts[slot] == 0u { continue; }
        let event_q = pixel_left_q + i32(slot) + 1;
        if rule_winding {
            let was_inside = inside;
            winding -= event_windings[slot];
            inside = winding != 0;
            if was_inside != inside {
                if was_inside {
                    alpha = add_alpha(alpha, add_span_alpha(pixel_x, cursor_q, event_q, row_max));
                }
                cursor_q = event_q;
            }
        } else if (event_counts[slot] & 1u) == 1u {
            if inside {
                alpha = add_alpha(alpha, add_span_alpha(pixel_x, cursor_q, event_q, row_max));
            }
            inside = !inside;
            cursor_q = event_q;
        } else {
            // TinySkia's EvenOdd path keeps coincident events as run
            // boundaries even when their parity cancels.
            if inside {
                alpha = add_alpha(alpha, add_span_alpha(pixel_x, cursor_q, event_q, row_max));
            }
            cursor_q = event_q;
        }
    }
    if inside {
        alpha = add_alpha(alpha, add_span_alpha(pixel_x, cursor_q, pixel_right_q, row_max));
    }
    return alpha;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.dims.x;
    let height = params.dims.y;
    if gid.x >= width || gid.y >= height { return; }

    let global = gid.xy + params.flags.yz;
    let local = vec2<i32>(global) - vec2<i32>(params.bin_origin.xy);
    let tile = (global.y / params.dims.w) * params.dims.z + global.x / params.dims.w;
    let range = tile_ranges[tile];
    if range.y == 0u {
        textureStore(coverage_out, vec2<i32>(gid.xy), vec4<f32>(0.0));
        return;
    }
    var alpha = 0u;
    for (var sy = 0u; sy < 4u; sy += 1u) {
        let scan_y = local.y * 4 + i32(sy);
        let row_max = select(64u, 63u, sy == 3u);
        alpha = add_alpha(alpha, subrow_alpha(local.x, scan_y, range.x, range.y, row_max));
    }
    let coverage = f32(min(alpha, 255u)) / 255.0;
    textureStore(coverage_out, vec2<i32>(gid.xy), vec4<f32>(0.0, 0.0, 0.0, coverage));
}
