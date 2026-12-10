struct Params {
    dims: vec4<u32>, // logical output width/height, full tile columns, bin size
    flags: vec4<u32>, // winding rule, global high-res origin x/y, reserved
    bin_origin: vec4<i32>, // signed integer high-res fixed-point origin
}

struct Edge {
    fixed: vec4<i32>, // x at top (FDot16), slope, first scan row, last scan row
    bounds: vec4<i32>, // max endpoint x, signed winding delta, reserved
}

@group(0) @binding(0) var<storage, read> segments: array<Edge>;
@group(0) @binding(1) var<storage, read> tile_ranges: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read> tile_indices: array<u32>;
@group(0) @binding(3) var coverage_out: texture_storage_2d<rgba32float, write>;
@group(0) @binding(4) var<uniform> params: Params;
@group(0) @binding(5) var<storage, read_write> packed_mask_out: array<u32>;

var<workgroup> event_delta: array<i32, 2048>;
// Presence must be tracked separately from signed winding sums. Coincident
// opposite edges have a zero sum but still split TinySkia's coverage spans.
var<workgroup> event_presence: array<u32, 64>;
var<workgroup> subrow_coverage: array<u32, 512>;
var<workgroup> flat_row_alpha: array<u32, 32>;
var<workgroup> flat_any_local_events: atomic<u32>;

fn crossing_at(edge: Edge, scan_y: i32) -> i32 {
    let x_fixed = edge.fixed.x + (scan_y - edge.fixed.z) * edge.fixed.y;
    let whole = x_fixed >> 16;
    let fraction = x_fixed & 65535;
    return whole + select(0, 1, fraction >= 32768);
}

fn add_alpha(current: u32, increment: u32) -> u32 {
    let sum = current + increment;
    return sum - (sum >> 8u);
}

fn add_span_alpha(pixel_left_q: i32, left_q: i32, right_q: i32, row_max: u32) -> u32 {
    let overlap = max(0, min(right_q, pixel_left_q + 4) - max(left_q, pixel_left_q));
    if overlap == 4 {
        return row_max;
    }
    return u32(overlap) * 16u;
}

fn store_flat_packed_block(
    block_x: u32,
    block_y: u32,
    out_width: u32,
    out_height: u32,
    lane: u32,
) {
    // Same four-subrow add_alpha sequence as the eventful path's final pack.
    for (var word = lane; word < out_height * 4u; word += 64u) {
        let word_x = word % 4u;
        let y = word / 4u;
        if word_x * 4u < out_width {
            var packed = 0u;
            for (var channel = 0u; channel < 4u; channel += 1u) {
                let x = word_x * 4u + channel;
                if x < out_width {
                    var alpha = 0u;
                    for (var sy = 0u; sy < 4u; sy += 1u) {
                        alpha = add_alpha(alpha, flat_row_alpha[(y * 4u + sy)]);
                    }
                    packed |= min(alpha, 255u) << (channel * 8u);
                }
            }
            let page_y = params.flags.z + block_y + y - u32(params.bin_origin.z);
            let page_x = (params.flags.y + block_x + word_x * 4u) / 4u;
            packed_mask_out[page_y * u32(params.bin_origin.w) + page_x] = packed;
        }
    }
}

fn row_event_main(group: vec3<u32>, lane: u32, packed_preflight: bool) {
    let block_x = group.x * 16u;
    let block_y = group.y * 8u;
    let out_width = min(16u, params.dims.x - block_x);
    let out_height = min(8u, params.dims.y - block_y);
    let global_x = params.flags.y + block_x;
    let global_y = params.flags.z + block_y;
    let tile_x = global_x / params.dims.w;
    let tile_y = global_y / params.dims.w;
    let tile = tile_y * params.dims.z + tile_x;
    let range = tile_ranges[tile];
    let winding_rule = params.flags.x != 0u;

    if range.y == 0u {
        if params.flags.w != 0u {
            // Mask pages are cleared before rasterization, so an empty bin
            // already has its exact zero-byte output.
            return;
        }
        for (var pixel = lane; pixel < 128u; pixel += 64u) {
            let x = pixel % 16u;
            let y = pixel / 16u;
            if x < out_width && y < out_height {
                textureStore(coverage_out, vec2<i32>(i32(block_x + x), i32(block_y + y)), vec4<f32>(0.0));
            }
        }
        return;
    }

    if packed_preflight {
        // The packed pipeline disables implicit zeroing. Initialize the one
        // shared reduction word first; every lane then contributes its row's
        // *event presence*, even when signed deltas later cancel to zero.
        if lane == 0u {
            atomicStore(&flat_any_local_events, 0u);
        }
        workgroupBarrier();
        if lane < 32u {
            let row = lane;
            let scan_y = (i32(global_y) - params.bin_origin.y) * 4 + i32(row);
            let block_left_q = (i32(global_x) - params.bin_origin.x) * 4;
            let block_right_q = block_left_q + 64;
            var right_seed = 0;
            var has_local_events = false;
            for (var edge_offset = 0u; edge_offset < range.y; edge_offset += 1u) {
                let edge = segments[tile_indices[range.x + edge_offset]];
                if scan_y >= edge.fixed.z && scan_y <= edge.fixed.w {
                    let edge_q = crossing_at(edge, scan_y);
                    if edge_q >= block_right_q {
                        right_seed += edge.bounds.y;
                    } else if edge_q >= block_left_q {
                        has_local_events = true;
                    }
                }
            }
            let row_max = select(64u, 63u, row % 4u == 3u);
            let inside = select((right_seed & 1) != 0, right_seed != 0, winding_rule);
            flat_row_alpha[row] = select(0u, row_max, inside);
            if has_local_events {
                atomicOr(&flat_any_local_events, 1u);
            }
        }

        // This uniform load synchronizes the atomic reduction and makes the
        // branch uniform for every invocation before any later workgroup barrier.
        let has_any_local_events = workgroupUniformLoad(&flat_any_local_events);
        if has_any_local_events == 0u {
            store_flat_packed_block(block_x, block_y, out_width, out_height, lane);
            return;
        }
    }

    // General path: every event/presence element is written before it is read.
    // This explicit clear is retained for the packed fallback; the generic
    // pipeline also retains default zero initialization for its RGBA entrypoint.
    for (var event_index = lane; event_index < 2048u; event_index += 64u) {
        event_delta[event_index] = 0;
    }
    for (var presence_index = lane; presence_index < 64u; presence_index += 64u) {
        event_presence[presence_index] = 0u;
    }
    workgroupBarrier();

    if lane < 32u {
        let row = lane;
        let scan_y = (i32(global_y) - params.bin_origin.y) * 4 + i32(row);
        let block_left_q = (i32(global_x) - params.bin_origin.x) * 4;
        let block_right_q = block_left_q + 64;
        var right_seed = 0;
        var has_local_events = false;
        for (var edge_offset = 0u; edge_offset < range.y; edge_offset += 1u) {
            let edge = segments[tile_indices[range.x + edge_offset]];
            if scan_y >= edge.fixed.z && scan_y <= edge.fixed.w {
                let edge_q = crossing_at(edge, scan_y);
                if edge_q >= block_right_q {
                    right_seed += edge.bounds.y;
                } else if edge_q >= block_left_q {
                    let slot = u32(edge_q - block_left_q);
                    // Presence matters even when coincident signed deltas cancel:
                    // EvenOdd span splitting can change accumulated AA rounding.
                    has_local_events = true;
                    event_delta[row * 64u + slot] += edge.bounds.y;
                    event_presence[row * 2u + slot / 32u] |= 1u << (slot % 32u);
                }
            }
        }

        let row_max = select(64u, 63u, row % 4u == 3u);
        if has_local_events {
            var suffix = right_seed;
            for (var reverse = 64u; reverse > 0u; reverse -= 1u) {
                let slot = reverse - 1u;
                let event = event_delta[row * 64u + slot];
                if slot % 4u == 0u {
                    let pixel_x = slot / 4u;
                    var mut_winding = suffix;
                    var inside = select((mut_winding & 1) != 0, mut_winding != 0, winding_rule);
                    var alpha = 0u;
                    let pixel_left_q = block_left_q + i32(pixel_x * 4u);
                    var cursor_q = pixel_left_q;
                    for (var local_slot = 1u; local_slot <= 3u; local_slot += 1u) {
                        let event_slot = slot + local_slot;
                        let local_event = event_delta[row * 64u + event_slot];
                        let present = (event_presence[row * 2u + event_slot / 32u] &
                            (1u << (event_slot % 32u))) != 0u;
                        if present {
                            let event_q = pixel_left_q + i32(local_slot);
                            if winding_rule {
                                let was_inside = inside;
                                mut_winding -= local_event;
                                inside = mut_winding != 0;
                                if was_inside != inside {
                                    if was_inside {
                                        alpha = add_alpha(alpha, add_span_alpha(pixel_left_q, cursor_q, event_q, row_max));
                                    }
                                    cursor_q = event_q;
                                }
                            } else if (local_event & 1) != 0 {
                                if inside {
                                    alpha = add_alpha(alpha, add_span_alpha(pixel_left_q, cursor_q, event_q, row_max));
                                }
                                inside = !inside;
                                cursor_q = event_q;
                            } else {
                                // TinySkia's EvenOdd path retains coincident
                                // edges as span boundaries even when parity
                                // cancels.
                                if inside {
                                    alpha = add_alpha(alpha, add_span_alpha(pixel_left_q, cursor_q, event_q, row_max));
                                }
                                cursor_q = event_q;
                            }
                        }
                    }
                    if inside {
                        alpha = add_alpha(alpha, add_span_alpha(pixel_left_q, cursor_q, pixel_left_q + 4, row_max));
                    }
                    subrow_coverage[row * 16u + pixel_x] = alpha;
                }
                suffix += event;
            }
        } else {
            let inside = select((right_seed & 1) != 0, right_seed != 0, winding_rule);
            let alpha = select(0u, row_max, inside);
            for (var pixel_x = 0u; pixel_x < 16u; pixel_x += 1u) {
                subrow_coverage[row * 16u + pixel_x] = alpha;
            }
        }
    }

    workgroupBarrier();
    if params.flags.w != 0u {
        // Each lane owns one packed four-pixel word. Coverage remains the
        // same integer TinySkia accumulator; only the final storage format
        // differs from the generic RGBA row-event path.
        for (var word = lane; word < out_height * 4u; word += 64u) {
            let word_x = word % 4u;
            let y = word / 4u;
            if word_x * 4u < out_width {
                var packed = 0u;
                for (var channel = 0u; channel < 4u; channel += 1u) {
                    let x = word_x * 4u + channel;
                    if x < out_width {
                        var alpha = 0u;
                        for (var sy = 0u; sy < 4u; sy += 1u) {
                            alpha = add_alpha(alpha, subrow_coverage[(y * 4u + sy) * 16u + x]);
                        }
                        packed |= min(alpha, 255u) << (channel * 8u);
                    }
                }
                let page_y = params.flags.z + block_y + y - u32(params.bin_origin.z);
                let page_x = (params.flags.y + block_x + word_x * 4u) / 4u;
                packed_mask_out[page_y * u32(params.bin_origin.w) + page_x] = packed;
            }
        }
    } else {
        for (var pixel = lane; pixel < 128u; pixel += 64u) {
            let x = pixel % 16u;
            let y = pixel / 16u;
            if x < out_width && y < out_height {
                var alpha = 0u;
                for (var sy = 0u; sy < 4u; sy += 1u) {
                    alpha = add_alpha(alpha, subrow_coverage[(y * 4u + sy) * 16u + x]);
                }
                let coverage = f32(min(alpha, 255u)) / 255.0;
                textureStore(coverage_out, vec2<i32>(i32(block_x + x), i32(block_y + y)), vec4<f32>(0.0, 0.0, 0.0, coverage));
            }
        }
    }
}

@compute @workgroup_size(64, 1, 1)
fn main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    row_event_main(group, lane, false);
}

@compute @workgroup_size(64, 1, 1)
fn packed_mask_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    row_event_main(group, lane, true);
}
