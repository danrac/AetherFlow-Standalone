struct Params {
    width: u32,
    height: u32,
    window_width: u32,
    window_height: u32,
    window_count: u32,
    stroke_count: u32,
    point_count: u32,
    group_count: u32,
    mask_plane: u32,
    selection_word_offset: u32,
    padding1: u32,
    padding2: u32,
}

@group(0) @binding(0) var<storage, read_write> source_bytes: array<u32>;
@group(0) @binding(1) var<storage, read> geometry: array<u32>;
@group(0) @binding(2) var<storage, read_write> coefficients: array<f32>;
@group(0) @binding(3) var<storage, read_write> masks: array<u32>;
@group(0) @binding(4) var<storage, read_write> trimap: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;
@group(0) @binding(6) var<storage, read_write> work: array<f32>;
@group(0) @binding(7) var<storage, read_write> partials: array<f32>;
@group(0) @binding(8) var<storage, read_write> state: array<u32>;

const WORK_X: u32 = 0u;
const WORK_R: u32 = 1u;
const WORK_Z: u32 = 2u;
const WORK_P: u32 = 3u;
const WORK_AP: u32 = 4u;
const PARTIALS_PER_GROUP: u32 = 5u;
const STATE_NORM_B: u32 = 0u;
const STATE_RZ: u32 = 1u;
const STATE_ALPHA: u32 = 2u;
const STATE_BETA: u32 = 3u;
const STATE_THRESHOLD_SQ: u32 = 4u;
const STATE_RELATIVE_RESIDUAL: u32 = 5u;
const STATE_CONVERGED: u32 = 6u;
const STATE_ERROR: u32 = 7u;
const STATE_ITERATIONS: u32 = 8u;
const STATE_UNKNOWN_COUNT: u32 = 9u;
const STATE_FOREGROUND_COUNT: u32 = 10u;
const STATE_BACKGROUND_COUNT: u32 = 11u;

fn pixel_count() -> u32 { return params.width * params.height; }

fn rgb_component(offset: u32) -> u32 {
    let word = source_bytes[offset / 4u];
    let shift = (offset % 4u) * 8u;
    return (word >> shift) & 255u;
}

fn source_rgb(index: u32) -> vec3<f32> {
    let base = index * 3u;
    return vec3<f32>(
        f32(rgb_component(base)),
        f32(rgb_component(base + 1u)),
        f32(rgb_component(base + 2u)),
    ) / 255.0;
}

fn selection_value(index: u32) -> u32 {
    let word = source_bytes[params.selection_word_offset + index / 4u];
    return (word >> ((index % 4u) * 8u)) & 255u;
}

fn solve_covariance(v: vec3<f32>, l00: f32, l10: f32, l11: f32, l20: f32, l21: f32, l22: f32) -> vec3<f32> {
    let y0 = v.x / l00;
    let y1 = (v.y - l10 * y0) / l11;
    let y2 = (v.z - l20 * y0 - l21 * y1) / l22;
    let x2 = y2 / l22;
    let x1 = (y1 - l21 * x2) / l11;
    let x0 = (y0 - l10 * x1 - l20 * x2) / l00;
    return vec3<f32>(x0, x1, x2);
}

@compute @workgroup_size(64, 1, 1)
fn prepare_windows(@builtin(global_invocation_id) gid: vec3<u32>) {
    let wi = gid.x;
    if wi >= params.window_count { return; }
    let wx = wi % params.window_width;
    let wy = wi / params.window_width;
    var samples: array<vec3<f32>, 9>;
    var mean = vec3<f32>(0.0);
    for (var i = 0u; i < 9u; i = i + 1u) {
        let x = wx + i % 3u;
        let y = wy + i / 3u;
        let value = source_rgb(y * params.width + x);
        samples[i] = value;
        mean += value;
    }
    mean /= 9.0;
    var centered: array<vec3<f32>, 9>;
    for (var i = 0u; i < 9u; i = i + 1u) {
        centered[i] = samples[i] - mean;
    }

    // Streaming Givens QR of the nine centered RGB rows augmented by
    // sqrt(epsilon) * I. This factors sum(v*v^T) + epsilon*I directly,
    // avoiding cancellation in the covariance Cholesky pivots.
    let sqrt_epsilon = sqrt(1.0e-7);
    var r00 = sqrt_epsilon;
    var r01 = 0.0;
    var r02 = 0.0;
    var r11 = sqrt_epsilon;
    var r12 = 0.0;
    var r22 = sqrt_epsilon;
    for (var i = 0u; i < 9u; i = i + 1u) {
        var v = centered[i];

        let rho0 = sqrt(r00 * r00 + v.x * v.x);
        let c0 = r00 / rho0;
        let s0 = v.x / rho0;
        let old_r01 = r01;
        let old_r02 = r02;
        r00 = rho0;
        r01 = c0 * old_r01 + s0 * v.y;
        v.y = -s0 * old_r01 + c0 * v.y;
        r02 = c0 * old_r02 + s0 * v.z;
        v.z = -s0 * old_r02 + c0 * v.z;

        let rho1 = sqrt(r11 * r11 + v.y * v.y);
        let c1 = r11 / rho1;
        let s1 = v.y / rho1;
        let old_r12 = r12;
        r11 = rho1;
        r12 = c1 * old_r12 + s1 * v.z;
        v.z = -s1 * old_r12 + c1 * v.z;

        r22 = sqrt(r22 * r22 + v.z * v.z);
    }

    var projected: array<vec3<f32>, 9>;
    for (var i = 0u; i < 9u; i = i + 1u) {
        let v = centered[i];
        let z0 = v.x / r00;
        let z1 = (v.y - r01 * z0) / r11;
        let z2 = (v.z - r02 * z0 - r12 * z1) / r22;
        projected[i] = vec3<f32>(z0, z1, z2);
    }
    for (var row = 0u; row < 9u; row = row + 1u) {
        for (var col = 0u; col < 9u; col = col + 1u) {
            let affinity_scaled = dot(projected[row], projected[col]);
            var value = -1.0 / 9.0 - affinity_scaled;
            if row == col { value += 1.0; }
            coefficients[wi * 81u + row * 9u + col] = value;
        }
    }
}

@compute @workgroup_size(64, 1, 1)
fn prepare_stencil(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    let count = pixel_count();
    if index >= count { return; }
    let x = i32(index % params.width);
    let y = i32(index / params.width);
    for (var dy = -2; dy <= 2; dy = dy + 1) {
        for (var dx = -2; dx <= 2; dx = dx + 1) {
            let qx = x + dx;
            let qy = y + dy;
            var coefficient = 0.0;
            if qx >= 0 && qy >= 0 && qx < i32(params.width) && qy < i32(params.height) {
                let min_wx = max(0, x - 2);
                let max_wx = min(x, i32(params.window_width) - 1);
                let min_wy = max(0, y - 2);
                let max_wy = min(y, i32(params.window_height) - 1);
                for (var wy = min_wy; wy <= max_wy; wy = wy + 1) {
                    for (var wx = min_wx; wx <= max_wx; wx = wx + 1) {
                        if qx >= wx && qx < wx + 3 && qy >= wy && qy < wy + 3 {
                            let window_index = u32(wy) * params.window_width + u32(wx);
                            let row = u32(y - wy) * 3u + u32(x - wx);
                            let col = u32(qy - wy) * 3u + u32(qx - wx);
                            coefficient += coefficients[window_index * 81u + row * 9u + col];
                        }
                    }
                }
            }
            let slot = u32(dy + 2) * 5u + u32(dx + 2);
            let stencil_offset = params.window_count * 81u;
            coefficients[stencil_offset + index * 25u + slot] = coefficient;
        }
    }
}

@compute @workgroup_size(256, 1, 1)
fn initialize_mask(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    let count = pixel_count();
    if index >= count { return; }
    let value = select(0u, 1u, selection_value(index) > 127u);
    masks[index] = value;
    masks[count * 2u + index] = value;
}

fn morph_pixel(index: u32, src_plane: u32, dst_plane: u32) {
    let count = pixel_count();
    let x = i32(index % params.width);
    let y = i32(index / params.width);
    let source_offset = src_plane * count;
    let destination_offset = dst_plane * count;
    let source_background_offset = 2u * count + source_offset;
    let destination_background_offset = 2u * count + destination_offset;
    let center = masks[source_offset + index];
    var eroded = center != 0u;
    let background_center = masks[source_background_offset + index] != 0u;
    var dilated = background_center;
    if x == 0 { eroded = false; }
    if y == 0 { eroded = false; }
    if x + 1 == i32(params.width) { eroded = false; }
    if y + 1 == i32(params.height) { eroded = false; }
    if x > 0 {
        let value = masks[source_offset + index - 1u] != 0u;
        eroded = eroded && value;
        dilated = dilated || (masks[source_background_offset + index - 1u] != 0u);
    }
    if x + 1 < i32(params.width) {
        let value = masks[source_offset + index + 1u] != 0u;
        eroded = eroded && value;
        dilated = dilated || (masks[source_background_offset + index + 1u] != 0u);
    }
    if y > 0 {
        let value = masks[source_offset + index - params.width] != 0u;
        eroded = eroded && value;
        dilated = dilated || (masks[source_background_offset + index - params.width] != 0u);
    }
    if y + 1 < i32(params.height) {
        let value = masks[source_offset + index + params.width] != 0u;
        eroded = eroded && value;
        dilated = dilated || (masks[source_background_offset + index + params.width] != 0u);
    }
    masks[destination_offset + index] = select(0u, 1u, eroded);
    masks[destination_background_offset + index] = select(0u, 1u, dilated);
}

@compute @workgroup_size(256, 1, 1)
fn morph_even(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x < pixel_count() { morph_pixel(gid.x, 0u, 1u); }
}

@compute @workgroup_size(256, 1, 1)
fn morph_odd(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x < pixel_count() { morph_pixel(gid.x, 1u, 0u); }
}

fn stroke_touches(pixel: vec2<f32>, stroke_index: u32) -> bool {
    let base = stroke_index * 8u;
    let mode = geometry[base];
    let point_start = geometry[base + 1u];
    let point_count = geometry[base + 2u];
    let radius = bitcast<f32>(geometry[base + 3u]);
    let min_x = bitcast<f32>(geometry[base + 4u]);
    let min_y = bitcast<f32>(geometry[base + 5u]);
    let max_x = bitcast<f32>(geometry[base + 6u]);
    let max_y = bitcast<f32>(geometry[base + 7u]);
    let line_radius = f32(max(1u, u32(radius * 2.0))) * 0.5;
    let pad = max(radius, line_radius);
    if pixel.x < min_x - pad || pixel.y < min_y - pad || pixel.x > max_x + pad || pixel.y > max_y + pad {
        return false;
    }
    let point_base = params.stroke_count * 8u + point_start * 2u;
    for (var i = 0u; i < point_count; i = i + 1u) {
        let p = vec2<f32>(bitcast<f32>(geometry[point_base + i * 2u]), bitcast<f32>(geometry[point_base + i * 2u + 1u]));
        let delta = pixel - p;
        if dot(delta, delta) <= radius * radius { return true; }
        if i + 1u < point_count {
            let q = vec2<f32>(bitcast<f32>(geometry[point_base + (i + 1u) * 2u]), bitcast<f32>(geometry[point_base + (i + 1u) * 2u + 1u]));
            let segment = q - p;
            let length_sq = max(dot(segment, segment), 1.0e-12);
            let t = clamp(dot(pixel - p, segment) / length_sq, 0.0, 1.0);
            let nearest = p + t * segment;
            let line_delta = pixel - nearest;
            if dot(line_delta, line_delta) <= line_radius * line_radius { return true; }
        }
    }
    return false;
}

@compute @workgroup_size(256, 1, 1)
fn build_trimap(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    let count = pixel_count();
    if index >= count { return; }
    let base = params.mask_plane * count;
    let foreground = masks[base + index] != 0u;
    let dilated_background = masks[2u * count + base + index] == 0u;
    var label = 1u;
    if foreground { label = 2u; }
    if dilated_background { label = 0u; }
    let pixel = vec2<f32>(f32(index % params.width), f32(index / params.width));
    for (var i = 0u; i < params.stroke_count; i = i + 1u) {
        let mode = geometry[i * 8u];
        if mode <= 2u && stroke_touches(pixel, i) {
            label = select(select(0u, 2u, mode == 1u), 1u, mode == 0u);
        }
    }
    trimap[index] = label;
}

var<workgroup> reduce_values: array<vec4<f32>, 256>;
var<workgroup> reduce_extra: array<f32, 256>;

fn reduce_init_values(local_index: u32) -> vec4<f32> {
    let groups = params.group_count;
    var value = vec4<f32>(0.0);
    for (var i = local_index; i < groups; i = i + 256u) {
        value.x += partials[i];
        value.y += partials[groups + i];
        value.z += partials[groups * 2u + i];
        value.w += partials[groups * 3u + i];
    }
    return value;
}

@compute @workgroup_size(256, 1, 1)
fn reduce_init(@builtin(local_invocation_index) local_index: u32) {
    let value = reduce_init_values(local_index);
    var extra = 0.0;
    for (var i = local_index; i < params.group_count; i = i + 256u) {
        extra += partials[params.group_count * 4u + i];
    }
    reduce_values[local_index] = value;
    reduce_extra[local_index] = extra;
    workgroupBarrier();
    for (var stride = 128u; stride > 0u; stride = stride / 2u) {
        if local_index < stride {
            reduce_values[local_index] += reduce_values[local_index + stride];
            reduce_extra[local_index] += reduce_extra[local_index + stride];
        }
        workgroupBarrier();
    }
    if local_index == 0u {
        let rhs_sq = reduce_values[0].x;
        let rz = reduce_values[0].y;
        state[STATE_UNKNOWN_COUNT] = u32(reduce_values[0].z);
        state[STATE_FOREGROUND_COUNT] = u32(reduce_values[0].w);
        state[STATE_BACKGROUND_COUNT] = u32(reduce_extra[0]);
        let missing_constraints = state[STATE_FOREGROUND_COUNT] < 4u || state[STATE_BACKGROUND_COUNT] < 4u;
        state[STATE_ERROR] = select(0u, 1u, missing_constraints);
        state[STATE_CONVERGED] = 0u;
        state[STATE_BETA] = bitcast<u32>(0.0);
        if missing_constraints {
            state[STATE_NORM_B] = bitcast<u32>(sqrt(max(rhs_sq, 0.0)));
            state[STATE_RZ] = bitcast<u32>(rz);
            state[STATE_THRESHOLD_SQ] = bitcast<u32>(rhs_sq * 1.0e-12);
            state[STATE_CONVERGED] = select(0u, 1u, rhs_sq == 0.0);
            return;
        }
        let invalid_rhs = (bitcast<u32>(rhs_sq) & 0x7f800000u) == 0x7f800000u || rhs_sq < 0.0;
        let invalid_rz = (bitcast<u32>(rz) & 0x7f800000u) == 0x7f800000u || rz < 0.0;
        if invalid_rhs || invalid_rz {
            state[STATE_ERROR] = 6u;
            state[STATE_NORM_B] = bitcast<u32>(0.0);
            state[STATE_RZ] = bitcast<u32>(0.0);
            state[STATE_THRESHOLD_SQ] = bitcast<u32>(0.0);
            return;
        }
        state[STATE_NORM_B] = bitcast<u32>(sqrt(rhs_sq));
        state[STATE_RZ] = bitcast<u32>(rz);
        state[STATE_THRESHOLD_SQ] = bitcast<u32>(rhs_sq * 1.0e-12);
        state[STATE_CONVERGED] = select(0u, 1u, rhs_sq == 0.0);
    }
}

fn stencil_value(pixel_index: u32, dx: i32, dy: i32) -> f32 {
    let x = i32(pixel_index % params.width);
    let y = i32(pixel_index / params.width);
    let qx = x + dx;
    let qy = y + dy;
    if qx < 0 || qy < 0 || qx >= i32(params.width) || qy >= i32(params.height) { return 0.0; }
    let offset = u32(dy + 2) * 5u + u32(dx + 2);
    let stencil_offset = params.window_count * 81u;
    return coefficients[stencil_offset + pixel_index * 25u + offset];
}

@compute @workgroup_size(256, 1, 1)
fn initialize_system(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) local_index: u32, @builtin(workgroup_id) group: vec3<u32>) {
    let index = gid.x;
    let count = pixel_count();
    var rhs = 0.0;
    if index < count {
        let label = trimap[index];
        if label == 1u {
            for (var dy = -2; dy <= 2; dy = dy + 1) {
                for (var dx = -2; dx <= 2; dx = dx + 1) {
                    let x = i32(index % params.width) + dx;
                    let y = i32(index / params.width) + dy;
                    if x >= 0 && y >= 0 && x < i32(params.width) && y < i32(params.height) && trimap[u32(y) * params.width + u32(x)] == 2u {
                        rhs -= stencil_value(index, dx, dy);
                    }
                }
            }
        }
        let diagonal = max(stencil_value(index, 0, 0), 1.0e-12);
        let residual = select(0.0, rhs, label == 1u);
        let z = residual / diagonal;
        let initial = select(0.0, 1.0, label == 2u);
        work[WORK_X * count + index] = initial;
        work[WORK_R * count + index] = residual;
        work[WORK_Z * count + index] = z;
        work[WORK_P * count + index] = z;
        work[WORK_AP * count + index] = 0.0;
    }
    var sums = vec4<f32>(0.0);
    var extra = 0.0;
    if index < count {
        let label = trimap[index];
        let r = work[WORK_R * count + index];
        let z = work[WORK_Z * count + index];
        sums.x = rhs * rhs;
        sums.y = r * z;
        sums.z = f32(select(0u, 1u, label == 1u));
        sums.w = f32(select(0u, 1u, label == 2u));
        extra = f32(select(0u, 1u, label == 0u));
    }
    reduce_values[local_index] = sums;
    reduce_extra[local_index] = extra;
    workgroupBarrier();
    for (var stride = 128u; stride > 0u; stride = stride / 2u) {
        if local_index < stride {
            reduce_values[local_index] += reduce_values[local_index + stride];
            reduce_extra[local_index] += reduce_extra[local_index + stride];
        }
        workgroupBarrier();
    }
    if local_index == 0u {
        let groups = params.group_count;
        let first = group.x;
        partials[first] = reduce_values[0].x;
        partials[groups + first] = reduce_values[0].y;
        partials[groups * 2u + first] = reduce_values[0].z;
        partials[groups * 3u + first] = reduce_values[0].w;
        partials[groups * 4u + first] = reduce_extra[0];
    }
}

@compute @workgroup_size(256, 1, 1)
fn update_direction(@builtin(global_invocation_id) gid: vec3<u32>) {
    if state[STATE_CONVERGED] != 0u || state[STATE_ERROR] != 0u { return; }
    let index = gid.x;
    if index >= pixel_count() || trimap[index] != 1u { return; }
    let count = pixel_count();
    let beta = bitcast<f32>(state[STATE_BETA]);
    work[WORK_P * count + index] = work[WORK_Z * count + index] + beta * work[WORK_P * count + index];
}

@compute @workgroup_size(256, 1, 1)
fn apply_operator(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) local_index: u32, @builtin(workgroup_id) group: vec3<u32>) {
    if state[STATE_CONVERGED] != 0u || state[STATE_ERROR] != 0u { return; }
    let index = gid.x;
    let count = pixel_count();
    var sum = 0.0;
    if index < count {
        let p = work[WORK_P * count + index];
        let label = trimap[index];
        if label == 1u {
            for (var dy = -2; dy <= 2; dy = dy + 1) {
                for (var dx = -2; dx <= 2; dx = dx + 1) {
                    let x = i32(index % params.width) + dx;
                    let y = i32(index / params.width) + dy;
                    if x >= 0 && y >= 0 && x < i32(params.width) && y < i32(params.height) {
                        let neighbor = u32(y) * params.width + u32(x);
                        if trimap[neighbor] == 1u {
                            sum += stencil_value(index, dx, dy) * work[WORK_P * count + neighbor];
                        }
                    }
                }
            }
        } else {
            sum = p;
        }
        work[WORK_AP * count + index] = sum;
        sum = p * sum;
    }
    reduce_values[local_index] = vec4<f32>(sum, 0.0, 0.0, 0.0);
    workgroupBarrier();
    for (var stride = 128u; stride > 0u; stride = stride / 2u) {
        if local_index < stride { reduce_values[local_index].x += reduce_values[local_index + stride].x; }
        workgroupBarrier();
    }
    if local_index == 0u { partials[group.x] = reduce_values[0].x; }
}

@compute @workgroup_size(256, 1, 1)
fn reduce_alpha(@builtin(local_invocation_index) local_index: u32) {
    if state[STATE_CONVERGED] != 0u || state[STATE_ERROR] != 0u { return; }
    var sum = 0.0;
    for (var i = local_index; i < params.group_count; i = i + 256u) { sum += partials[i]; }
    reduce_extra[local_index] = sum;
    workgroupBarrier();
    for (var stride = 128u; stride > 0u; stride = stride / 2u) {
        if local_index < stride { reduce_extra[local_index] += reduce_extra[local_index + stride]; }
        workgroupBarrier();
    }
    if local_index == 0u {
        let denom = reduce_extra[0];
        let rz = bitcast<f32>(state[STATE_RZ]);
        if denom <= 0.0 || (bitcast<u32>(denom) & 0x7f800000u) == 0x7f800000u
            || (bitcast<u32>(rz) & 0x7f800000u) == 0x7f800000u || rz <= 0.0 {
            state[STATE_ERROR] = 2u;
        } else {
            state[STATE_ALPHA] = bitcast<u32>(rz / denom);
        }
    }
}

@compute @workgroup_size(256, 1, 1)
fn update_solution(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) local_index: u32, @builtin(workgroup_id) group: vec3<u32>) {
    if state[STATE_CONVERGED] != 0u || state[STATE_ERROR] != 0u { return; }
    let index = gid.x;
    let count = pixel_count();
    var sums = vec2<f32>(0.0);
    if index < count {
        let label = trimap[index];
        if label == 1u {
            let p = work[WORK_P * count + index];
            let alpha = bitcast<f32>(state[STATE_ALPHA]);
            let x = work[WORK_X * count + index] + alpha * p;
            let r = work[WORK_R * count + index] - alpha * work[WORK_AP * count + index];
            let diagonal = max(stencil_value(index, 0, 0), 1.0e-12);
            let z = r / diagonal;
            work[WORK_X * count + index] = x;
            work[WORK_R * count + index] = r;
            work[WORK_Z * count + index] = z;
            sums.x = r * z;
            sums.y = r * r;
        }
    }
    reduce_values[local_index] = vec4<f32>(sums, 0.0, 0.0);
    workgroupBarrier();
    for (var stride = 128u; stride > 0u; stride = stride / 2u) {
        if local_index < stride { reduce_values[local_index] += reduce_values[local_index + stride]; }
        workgroupBarrier();
    }
    if local_index == 0u {
        let groups = params.group_count;
        partials[group.x] = reduce_values[0].x;
        partials[groups + group.x] = reduce_values[0].y;
    }
}

@compute @workgroup_size(256, 1, 1)
fn reduce_beta(@builtin(local_invocation_index) local_index: u32) {
    if state[STATE_CONVERGED] != 0u || state[STATE_ERROR] != 0u { return; }
    var sums = vec2<f32>(0.0);
    for (var i = local_index; i < params.group_count; i = i + 256u) {
        sums.x += partials[i];
        sums.y += partials[params.group_count + i];
    }
    reduce_values[local_index] = vec4<f32>(sums, 0.0, 0.0);
    workgroupBarrier();
    for (var stride = 128u; stride > 0u; stride = stride / 2u) {
        if local_index < stride { reduce_values[local_index] += reduce_values[local_index + stride]; }
        workgroupBarrier();
    }
    if local_index == 0u {
        let rz = reduce_values[0].x;
        let residual_sq = reduce_values[0].y;
        let old_rz = bitcast<f32>(state[STATE_RZ]);
        let rhs_norm = bitcast<f32>(state[STATE_NORM_B]);
        if bitcast<u32>(rz) >= 0x7f800000u || bitcast<u32>(residual_sq) >= 0x7f800000u || rz < 0.0 || residual_sq < 0.0 {
            state[STATE_ERROR] = 3u;
        } else {
            state[STATE_RZ] = bitcast<u32>(rz);
            state[STATE_RELATIVE_RESIDUAL] = bitcast<u32>(sqrt(residual_sq) / max(rhs_norm, 1.0e-30));
            state[STATE_ITERATIONS] += 1u;
            if residual_sq <= bitcast<f32>(state[STATE_THRESHOLD_SQ]) {
                state[STATE_CONVERGED] = 1u;
            } else if old_rz <= 0.0 {
                state[STATE_ERROR] = 4u;
            } else {
                state[STATE_BETA] = bitcast<u32>(rz / old_rz);
            }
        }
    }
}

@compute @workgroup_size(256, 1, 1)
fn pack_alpha(@builtin(global_invocation_id) gid: vec3<u32>) {
    let pair = gid.x;
    let count = pixel_count();
    let first = pair * 2u;
    if first >= count { return; }
    let label0 = trimap[first];
    let alpha0 = select(select(0.0, 1.0, label0 == 2u), clamp(work[WORK_X * count + first], 0.0, 1.0), label0 == 1u);
    var packed = u32(round(alpha0 * 65535.0));
    if first + 1u < count {
        let label1 = trimap[first + 1u];
        let alpha1 = select(select(0.0, 1.0, label1 == 2u), clamp(work[WORK_X * count + first + 1u], 0.0, 1.0), label1 == 1u);
        packed |= u32(round(alpha1 * 65535.0)) << 16u;
    }
    masks[pair] = packed;
}
