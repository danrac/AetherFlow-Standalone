struct Params {
    dims: vec4<u32>, // width, height, page_rows, page_index
    scan: vec4<u32>, // axis, radius, block_count, words_per_line
    roi: vec4<u32>, // first packed word, local first row, word count, actual row count
}
@group(0) @binding(0) var<storage, read> previous_page: array<u32>;
@group(0) @binding(1) var<storage, read> current_page: array<u32>;
@group(0) @binding(2) var<storage, read> next_page: array<u32>;
@group(0) @binding(3) var<storage, read> previous_prefix: array<u32>;
@group(0) @binding(4) var<storage, read> current_prefix: array<u32>;
@group(0) @binding(5) var<storage, read> next_prefix: array<u32>;
@group(0) @binding(6) var<storage, read> block_offsets: array<u32>;
@group(0) @binding(7) var<storage, read_write> output_page: array<u32>;
@group(0) @binding(8) var<uniform> params: Params;

fn source_word(line: u32, position: u32) -> u32 {
    let words_per_row = params.dims.x / 4u;
    let page_start = params.dims.w * params.dims.z;
    if params.scan.x == 0u {
        return current_page[(line - page_start) * words_per_row + position / 4u];
    }
    let current_end = min(params.dims.y, page_start + params.dims.z);
    if position < page_start {
        let previous_start = page_start - params.dims.z;
        return previous_page[(position - previous_start) * words_per_row + line / 4u];
    }
    if position >= current_end {
        let next_start = page_start + params.dims.z;
        return next_page[(position - next_start) * words_per_row + line / 4u];
    }
    return current_page[(position - page_start) * words_per_row + line / 4u];
}

fn source_byte(line: u32, position: u32) -> u32 {
    let packed = source_word(line, position);
    let lane = select(position % 4u, line % 4u, params.scan.x == 1u);
    return (packed >> (lane * 8u)) & 255u;
}

fn byte_sum(word: u32, count: u32) -> u32 {
    var sum = 0u;
    for (var lane = 0u; lane < count; lane += 1u) {
        sum += (word >> (lane * 8u)) & 255u;
    }
    return sum;
}

fn prefix_at(line: u32, end: u32) -> u32 {
    if end == 0u { return 0u; }
    let position = end - 1u;
    let block = position / 256u;
    let word = position / 4u;
    let word_start = word * 4u;
    let current_start = params.dims.w * params.dims.z;
    let current_end = min(params.dims.y, current_start + params.dims.z);
    var page_start = current_start;
    var actual_rows = current_end - current_start;
    var use_previous = false;
    var use_next = false;
    if params.scan.x == 1u {
        if position < current_start {
            use_previous = true;
            page_start = current_start - params.dims.z;
            actual_rows = params.dims.z;
        } else if position >= current_end {
            use_next = true;
            page_start = current_start + params.dims.z;
            actual_rows = min(params.dims.z, params.dims.y - page_start);
        }
    }
    var prefix_index = 0u;
    if params.scan.x == 0u {
        let prefix_words_per_line = (params.scan.w + 1u) / 2u;
        let local_line = line - current_start;
        prefix_index = local_line * prefix_words_per_line + word / 2u;
    } else {
        let page_word = (position - page_start) / 4u;
        let page_words_per_line = (actual_rows / 4u + 1u) / 2u;
        prefix_index = line * page_words_per_line + page_word / 2u;
    }
    var packed_prefix = 0u;
    if use_previous {
        packed_prefix = previous_prefix[prefix_index];
    } else if use_next {
        packed_prefix = next_prefix[prefix_index];
    } else {
        packed_prefix = current_prefix[prefix_index];
    }
    let shift = (word % 2u) * 16u;
    var value = block_offsets[line * params.scan.z + block]
        + ((packed_prefix >> shift) & 65535u);
    if params.scan.x == 0u {
        let partial_word = source_word(line, word_start);
        value += byte_sum(partial_word, position - word_start + 1u);
    } else {
        for (var sample = word_start; sample <= position; sample += 1u) {
            value += source_byte(line, sample);
        }
    }
    return value;
}

fn line_length() -> u32 {
    return select(params.dims.x, params.dims.y, params.scan.x == 1u);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let words_per_row = params.dims.x / 4u;
    let page_start = params.dims.w * params.dims.z;
    let y_count = min(params.dims.z, params.dims.y - page_start);
    if gid.x >= params.roi.z { return; }
    let word = params.roi.x + gid.x;
    if params.scan.x == 0u {
        if gid.y >= params.roi.w { return; }
        let local_y = params.roi.y + gid.y;
        let global_y = page_start + local_y;
        var packed = 0u;
        let line = global_y;
        let length = line_length();
        let first_center = word * 4u;
        var start = select(first_center - params.scan.y, 0u, first_center < params.scan.y);
        var end = min(length, first_center + params.scan.y + 1u);
        var count = end - start;
        var sum = prefix_at(line, end) - prefix_at(line, start);
        for (var lane = 0u; lane < 4u; lane += 1u) {
            if lane > 0u {
                let center = first_center + lane;
                let next_start = select(center - params.scan.y, 0u, center < params.scan.y);
                let next_end = min(length, center + params.scan.y + 1u);
                if next_start > start {
                    sum -= source_byte(line, start);
                }
                if next_end > end {
                    sum += source_byte(line, end);
                }
                start = next_start;
                end = next_end;
                count = end - start;
            }
            let value = (sum + count / 2u) / count;
            packed |= value << (lane * 8u);
        }
        output_page[local_y * words_per_row + word] = packed;
    } else {
        let band_start = params.roi.y + gid.y * 4u;
        if gid.y * 4u >= params.roi.w || band_start >= y_count { return; }
        let first_center = page_start + band_start;
        let length = line_length();
        var packed_rows: array<u32, 4>;
        for (var lane = 0u; lane < 4u; lane += 1u) {
            let x = word * 4u + lane;
            var start = select(first_center - params.scan.y, 0u, first_center < params.scan.y);
            var end = min(length, first_center + params.scan.y + 1u);
            var count = end - start;
            var sum = prefix_at(x, end) - prefix_at(x, start);
            for (var row_offset = 0u; row_offset < 4u; row_offset += 1u) {
                if row_offset > 0u {
                    let center = first_center + row_offset;
                    let next_start = select(center - params.scan.y, 0u, center < params.scan.y);
                    let next_end = min(length, center + params.scan.y + 1u);
                    if next_start > start {
                        sum -= source_byte(x, start);
                    }
                    if next_end > end {
                        sum += source_byte(x, end);
                    }
                    start = next_start;
                    end = next_end;
                    count = end - start;
                }
                let value = (sum + count / 2u) / count;
                packed_rows[row_offset] |= value << (lane * 8u);
            }
        }
        for (var row_offset = 0u; row_offset < 4u; row_offset += 1u) {
            let output_y = band_start + row_offset;
            if output_y < y_count && output_y < params.roi.y + params.roi.w {
                output_page[output_y * words_per_row + word] = packed_rows[row_offset];
            }
        }
    }
}
