// Builds one block-local inclusive prefix over packed u8 mask values.
// Each work item owns one line/block pair and walks at most 256 samples.
// Horizontal lines are rows; vertical lines are columns, so page boundaries
// never split a prefix line.
struct Params {
    dims: vec4<u32>, // width, height, block_size, axis (0=x, 1=y)
    layout_data: vec4<u32>, // global_block_count, line_count, words_per_line, blocks_per_page
    page: vec4<u32>, // page_index, page_start_row, full_page_rows, actual_page_rows
}
@group(0) @binding(0) var<storage, read> previous_page: array<u32>;
@group(0) @binding(1) var<storage, read> current_page: array<u32>;
@group(0) @binding(2) var<storage, read> next_page: array<u32>;
@group(0) @binding(3) var<storage, read_write> local_prefix: array<u32>;
@group(0) @binding(4) var<storage, read_write> block_sums: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;

fn source_word(line: u32, position: u32) -> u32 {
    var x = position;
    var y = line;
    if params.dims.w == 1u {
        x = line;
        y = position;
    }
    let words_per_row = params.dims.x / 4u;
    let page_index = y / params.page.z;
    let local_y = y % params.page.z;
    let word_index = local_y * words_per_row + x / 4u;
    if page_index + 1u == params.page.x {
        return previous_page[word_index];
    }
    if page_index == params.page.x {
        return current_page[word_index];
    }
    if page_index == params.page.x + 1u {
        return next_page[word_index];
    }
    return 0u;
}

fn source_byte(line: u32, position: u32) -> u32 {
    let packed = source_word(line, position);
    let lane = select(position % 4u, line % 4u, params.dims.w == 1u);
    return (packed >> (lane * 8u)) & 255u;
}

fn byte_sum(word: u32, count: u32) -> u32 {
    var sum = 0u;
    for (var lane = 0u; lane < count; lane += 1u) {
        sum += (word >> (lane * 8u)) & 255u;
    }
    return sum;
}

@compute @workgroup_size(64, 1, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let task = gid.x;
    let page_blocks = params.layout_data.w;
    let page_lines = select(params.page.w, params.dims.x, params.dims.w == 1u);
    if task >= page_blocks * page_lines { return; }
    let line_local = task / page_blocks;
    let block_local = task % page_blocks;
    let line = select(line_local + params.page.y, line_local, params.dims.w == 1u);
    let line_length = select(params.dims.x, params.dims.y, params.dims.w == 1u);
    let block = select(block_local, block_local + params.page.y / params.dims.z, params.dims.w == 1u);
    let block_start = block * params.dims.z;
    let page_end = select(line_length, params.page.y + params.page.w, params.dims.w == 1u);
    let count = min(params.dims.z, min(line_length, page_end) - block_start);
    var sum = 0u;
    var prefixes: array<u32, 64>;
    var word_count = 0u;
    for (var word_offset = 0u; word_offset < count; word_offset += 4u) {
        let word_index = block_start + word_offset;
        prefixes[word_count] = sum;
        word_count += 1u;
        let word_count = min(4u, count - word_offset);
        if params.dims.w == 0u {
            sum += byte_sum(source_word(line, word_index), word_count);
        } else {
            for (var sample = word_index; sample < block_start + count && sample < word_index + word_count; sample += 1u) {
                sum += source_byte(line, sample);
            }
        }
    }
    for (var pair = 0u; pair < (word_count + 1u) / 2u; pair += 1u) {
        let low = prefixes[pair * 2u];
        var high = 0u;
        if pair * 2u + 1u < word_count { high = prefixes[pair * 2u + 1u]; }
        let packed = (low & 65535u) | ((high & 65535u) << 16u);
        let word = block_start / 4u + pair * 2u;
        var prefix_index = 0u;
        if params.dims.w == 0u {
            let prefix_words_per_line = (params.layout_data.z + 1u) / 2u;
            prefix_index = (line - params.page.y) * prefix_words_per_line + word / 2u;
        } else {
            let page_words_per_line = (params.page.w / 4u + 1u) / 2u;
            prefix_index = line * page_words_per_line + (word - params.page.y / 4u) / 2u;
        }
        local_prefix[prefix_index] = packed;
    }
    let block_index = line * params.layout_data.x + block;
    block_sums[block_index] = sum;
}
