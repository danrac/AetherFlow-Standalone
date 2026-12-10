struct Params {
    dims: vec4<u32>, // width, height, page rows, page index
    scan: vec4<u32>, // axis (0 horizontal, 1 vertical), radius, reserved, reserved
    roi: vec4<u32>, // first packed word, local first row, word count, actual row count
}

struct Window {
    start: u32,
    end: u32,
    count: u32,
    sum: u32,
}

struct VectorWindow {
    start: u32,
    end: u32,
    count: u32,
    sum: vec4<u32>,
}

@group(0) @binding(0) var<storage, read> previous_page: array<u32>;
@group(0) @binding(1) var<storage, read> current_page: array<u32>;
@group(0) @binding(2) var<storage, read> next_page: array<u32>;
@group(0) @binding(3) var<storage, read_write> output_page: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;

fn source_word(line: u32, position: u32) -> u32 {
    var x = position;
    var y = line;
    if params.scan.x == 1u {
        x = line;
        y = position;
    }
    let page_start = params.dims.w * params.dims.z;
    let words_per_row = params.dims.x / 4u;
    if params.scan.x == 0u {
        let local_y = line - page_start;
        return current_page[local_y * words_per_row + x / 4u];
    }
    let current_end = min(params.dims.y, page_start + params.dims.z);
    if y < page_start {
        let previous_start = page_start - params.dims.z;
        return previous_page[(y - previous_start) * words_per_row + x / 4u];
    }
    if y >= current_end {
        let next_start = page_start + params.dims.z;
        return next_page[(y - next_start) * words_per_row + x / 4u];
    }
    return current_page[(y - page_start) * words_per_row + x / 4u];
}

fn source_byte(line: u32, position: u32) -> u32 {
    let packed = source_word(line, position);
    let lane = select(position % 4u, line % 4u, params.scan.x == 1u);
    return (packed >> (lane * 8u)) & 255u;
}

fn line_length() -> u32 {
    return select(params.dims.x, params.dims.y, params.scan.x == 1u);
}

fn clipped_start(center: u32, radius: u32) -> u32 {
    if center < radius {
        return 0u;
    }
    return center - radius;
}

fn clipped_end(center: u32, radius: u32, length: u32) -> u32 {
    return min(length, center + radius + 1u);
}

fn seed_sum(line: u32, start: u32, end: u32) -> u32 {
    var sum = 0u;
    var position = start;
    while position < end {
        let packed = source_word(line, position);
        let lane = position % 4u;
        let count = min(end - position, 4u - lane);
        for (var byte = 0u; byte < count; byte += 1u) {
            sum += (packed >> ((lane + byte) * 8u)) & 255u;
        }
        position += count;
    }
    return sum;
}

fn unpack_bytes(packed: u32) -> vec4<u32> {
    return vec4<u32>(
        packed & 255u,
        (packed >> 8u) & 255u,
        (packed >> 16u) & 255u,
        (packed >> 24u) & 255u,
    );
}

fn pack_bytes(bytes: vec4<u32>) -> u32 {
    return bytes.x | (bytes.y << 8u) | (bytes.z << 16u) | (bytes.w << 24u);
}

fn seed_vertical_window(line: u32, center: u32, radius: u32, length: u32) -> VectorWindow {
    let start = clipped_start(center, radius);
    let end = clipped_end(center, radius, length);
    var sum = vec4<u32>(0u);
    for (var position = start; position < end; position += 1u) {
        sum += unpack_bytes(source_word(line, position));
    }
    var count = 0u;
    if end > start {
        count = end - start;
    }
    return VectorWindow(start, end, count, sum);
}

fn roll_vertical_window(
    line: u32,
    center: u32,
    radius: u32,
    length: u32,
    window: VectorWindow,
) -> VectorWindow {
    let next_start = clipped_start(center, radius);
    let next_end = clipped_end(center, radius, length);
    var sum = window.sum;
    if next_start > window.start && window.start < length {
        sum -= unpack_bytes(source_word(line, window.start));
    }
    if next_end > window.end && window.end < length {
        sum += unpack_bytes(source_word(line, window.end));
    }
    var count = 0u;
    if next_end > next_start {
        count = next_end - next_start;
    }
    return VectorWindow(next_start, next_end, count, sum);
}

fn seed_window(line: u32, center: u32, radius: u32, length: u32) -> Window {
    let start = clipped_start(center, radius);
    let end = clipped_end(center, radius, length);
    var count = 0u;
    if end > start {
        count = end - start;
    }
    return Window(start, end, count, seed_sum(line, start, end));
}

fn roll_window(line: u32, center: u32, radius: u32, length: u32, window: Window) -> Window {
    let next_start = clipped_start(center, radius);
    let next_end = clipped_end(center, radius, length);
    var sum = window.sum;
    if next_start > window.start && window.start < length {
        sum -= source_byte(line, window.start);
    }
    if next_end > window.end && window.end < length {
        sum += source_byte(line, window.end);
    }
    var count = 0u;
    if next_end > next_start {
        count = next_end - next_start;
    }
    return Window(next_start, next_end, count, sum);
}

fn rounded_average(sum: u32, count: u32) -> u32 {
    if count == 0u {
        return 0u;
    }
    return (sum + count / 2u) / count;
}

fn rounded_average_vector(sum: vec4<u32>, count: u32) -> vec4<u32> {
    if count == 0u {
        return vec4<u32>(0u);
    }
    let half_count = count / 2u;
    return vec4<u32>(
        (sum.x + half_count) / count,
        (sum.y + half_count) / count,
        (sum.z + half_count) / count,
        (sum.w + half_count) / count,
    );
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let words_per_row = params.dims.x / 4u;
    let page_start = params.dims.w * params.dims.z;
    let y_count = min(params.dims.z, params.dims.y - page_start);
    if gid.x >= params.roi.z {
        return;
    }

    let word = params.roi.x + gid.x;
    let length = line_length();
    let radius = params.scan.y;
    if params.scan.x == 0u {
        if gid.y >= params.roi.w {
            return;
        }
        let local_y = params.roi.y + gid.y;
        let line = page_start + local_y;
        let first_center = word * 4u;
        var window = seed_window(line, first_center, radius, length);
        var packed = 0u;
        for (var lane = 0u; lane < 4u; lane += 1u) {
            let center = first_center + lane;
            if lane > 0u {
                window = roll_window(line, center, radius, length, window);
            }
            packed |= rounded_average(window.sum, window.count) << (lane * 8u);
        }
        output_page[local_y * words_per_row + word] = packed;
        return;
    }

    let band_start = params.roi.y + gid.y * 4u;
    if gid.y * 4u >= params.roi.w || band_start >= y_count {
        return;
    }
    let first_center = page_start + band_start;
    var packed_rows = array<u32, 4>(0u, 0u, 0u, 0u);
    let line = word * 4u;
    var window = seed_vertical_window(line, first_center, radius, length);
    for (var row_offset = 0u; row_offset < 4u; row_offset += 1u) {
        if row_offset > 0u {
            let center = first_center + row_offset;
            window = roll_vertical_window(line, center, radius, length, window);
        }
        packed_rows[row_offset] = pack_bytes(rounded_average_vector(window.sum, window.count));
    }
    for (var row_offset = 0u; row_offset < 4u; row_offset += 1u) {
        let output_y = band_start + row_offset;
        if output_y < y_count && output_y < params.roi.y + params.roi.w {
            output_page[output_y * words_per_row + word] = packed_rows[row_offset];
        }
    }
}
