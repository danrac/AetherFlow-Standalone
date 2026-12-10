//! GPU Lanczos scaling for the FFmpeg 8.1.2 `scale=flags=lanczos` path used by
//! shot-analysis fallback.
//!
//! The implementation follows `libswscale/utils.c::initFilter` at n8.1.2;
//! the horizontal and vertical outputs use distinct Q14 and Q12 tables.
//!
//! Coefficients are scalar control data only. Source samples are never
//! filtered on the CPU.

use wgpu::util::DeviceExt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AxisTapRow {
    pub first: u32,
    pub coefficients: Vec<i16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AxisFilter {
    pub source: u32,
    pub destination: u32,
    pub coefficient_one: i32,
    pub rows: Vec<AxisTapRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PackedFilterTable {
    pub words: Vec<u32>,
    pub headers_word_offset: u32,
    pub coefficients_word_offset: u32,
}

/// Validated dimensions and word offsets for the initial 8-bit YUV420P
/// fallback scaler. The final buffer uses one byte code per u32 lane so it
/// can feed the existing GPU conversion without a CPU readback or byte-write
/// race. Q15 scratch is reused one plane at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Yuv420pScaleLayout {
    pub source_width: u32,
    pub source_height: u32,
    pub target_width: u32,
    pub target_height: u32,
    pub target_chroma_width: u32,
    pub target_chroma_height: u32,
    pub target_y_words: u32,
    pub target_u_words: u32,
    pub target_v_words: u32,
    pub total_words: u32,
    pub scratch_words: u32,
}

#[cfg(test)]
pub(crate) fn yuv420p_scale_layout(
    source_width: u32,
    source_height: u32,
    target_width: u32,
    target_height: u32,
) -> Result<Yuv420pScaleLayout, FilterError> {
    yuv420p_scale_layout_with_chroma_height(
        source_width,
        source_height,
        target_width,
        target_height,
        target_height / 2,
    )
}

/// swscale's packed RGB24 path keeps one chroma row per output row before its
/// RGB lookup, unlike a YUV420P output frame which has half as many rows.
#[cfg(test)]
pub(crate) fn yuv420p_packed_rgb_layout(
    source_width: u32,
    source_height: u32,
    target_width: u32,
    target_height: u32,
) -> Result<Yuv420pScaleLayout, FilterError> {
    yuv420p_scale_layout_with_chroma_height(
        source_width,
        source_height,
        target_width,
        target_height,
        target_height,
    )
}

fn yuv420p_scale_layout_with_chroma_height(
    source_width: u32,
    source_height: u32,
    target_width: u32,
    target_height: u32,
    chroma_target_height: u32,
) -> Result<Yuv420pScaleLayout, FilterError> {
    if source_width == 0
        || source_height == 0
        || target_width == 0
        || target_height == 0
        || source_width > 8192
        || source_height > 8192
        || target_width > 1920
        || target_height > 1920
        || target_width & 1 != 0
        || target_height & 1 != 0
        || (chroma_target_height != target_height / 2 && chroma_target_height != target_height)
    {
        return Err(FilterError::InvalidDimensions);
    }
    let cw = target_width / 2;
    let ch = chroma_target_height;
    let y = u64::from(target_width)
        .checked_mul(u64::from(target_height))
        .ok_or(FilterError::ArithmeticOverflow)?;
    let c = u64::from(cw)
        .checked_mul(u64::from(ch))
        .ok_or(FilterError::ArithmeticOverflow)?;
    let total = y
        .checked_add(c.checked_mul(2).ok_or(FilterError::ArithmeticOverflow)?)
        .ok_or(FilterError::ArithmeticOverflow)?;
    let scratch = u64::from(target_width)
        .checked_mul(u64::from(source_height))
        .ok_or(FilterError::ArithmeticOverflow)?;
    Ok(Yuv420pScaleLayout {
        source_width,
        source_height,
        target_width,
        target_height,
        target_chroma_width: cw,
        target_chroma_height: ch,
        target_y_words: 0,
        target_u_words: u32::try_from(y).map_err(|_| FilterError::ArithmeticOverflow)?,
        target_v_words: u32::try_from(y + c).map_err(|_| FilterError::ArithmeticOverflow)?,
        total_words: u32::try_from(total).map_err(|_| FilterError::ArithmeticOverflow)?,
        scratch_words: u32::try_from(scratch).map_err(|_| FilterError::ArithmeticOverflow)?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FilterError {
    InvalidDimensions,
    UnsupportedTapCount,
    ArithmeticOverflow,
    InvalidGeneratedFilter,
}

impl std::fmt::Display for FilterError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for FilterError {}

/// Two-pass integer kernel used for each 8-bit Y/U/V plane. Host code packs
/// rows as `[first, tap_count, packed_i16_offset]` followed by tap pairs. The
/// horizontal result is libswscale's signed Q15 line buffer. The vertical
/// result applies the Q12 filter and libswscale's 8-bit output shift. For
/// 8-bit source frames libswscale selects its constant 64 dither row, which
/// contributes zero after the final `>> 19`.
pub(crate) const SWSCALE_LANCZOS3_PLANES_WGSL: &str = r#"
struct Params {
    source: vec4<u32>, // width, height, byte stride (H) or int stride (V), base
    destination: vec4<u32>, // width, height, byte stride, byte base
    table: vec4<u32>,  // header word offset, packed i16 coefficient word offset
    mode: vec4<u32>,   // 0 horizontal / 1 vertical, source byte step, source lane, reserved
}
@group(0) @binding(0) var<storage, read> input_words: array<u32>;
@group(0) @binding(1) var<storage, read> filter_words: array<u32>;
@group(0) @binding(2) var<storage, read_write> output_words: array<u32>;
@group(0) @binding(3) var<uniform> params: Params;

fn read_i16(index: u32) -> i32 {
    let packed = filter_words[params.table.y + index / 2u];
    let shift = (index & 1u) * 16u;
    return bitcast<i32>((packed >> shift) << 16u) >> 16;
}

fn header(row: u32, component: u32) -> u32 {
    return filter_words[params.table.x + row * 3u + component];
}

fn input_byte(offset: u32) -> u32 {
    return (input_words[offset / 4u] >> ((offset & 3u) * 8u)) & 255u;
}

fn horizontal(x: u32, y: u32) {
    if x >= params.destination.x || y >= params.source.y { return; }
    let first = header(x, 0u);
    let count = header(x, 1u);
    let coefficient_start = header(x, 2u);
    var sum = 0i;
    for (var tap = 0u; tap < count; tap += 1u) {
        let sample_offset = params.source.w + y * params.source.z
            + (first + tap) * params.mode.y + params.mode.z;
        let sample = i32(input_byte(sample_offset));
        sum += sample * read_i16(coefficient_start + tap);
    }
    // hScale8To15_c: Q14 coefficient product reduced to a signed Q15 line.
    let destination_index = params.destination.w + y * params.destination.z + x;
    let shifted = min(sum >> 7, 32767);
    // FFmpeg stores this line in int16_t after its upper-only saturation.
    let wrapped_i16 = (shifted << 16) >> 16;
    output_words[destination_index] = bitcast<u32>(wrapped_i16);
}

fn vertical_pixel(x: u32, y: u32) -> u32 {
    let first = header(y, 0u);
    let count = header(y, 1u);
    let coefficient_start = header(y, 2u);
    // 8-bit input does not enable `should_dither` in swscale.c, so libswscale
    // installs its `sws_pb_64` row. `yuv2planeX_8_c` adds 64 << 12 before
    // shifting by 19, which is the required half-unit rounding term.
    var sum = 262144i;
    for (var tap = 0u; tap < count; tap += 1u) {
        let sample_index = params.source.w + (first + tap) * params.source.z + x;
        let sample_q15 = bitcast<i32>(input_words[sample_index]);
        sum += sample_q15 * read_i16(coefficient_start + tap);
    }
    return u32(clamp(sum >> 19, 0, 255));
}

fn table_byte_at(index: i32, base: u32) -> u32 {
    let word = filter_words[base + u32(index) / 4u];
    return (word >> ((u32(index) & 3u) * 8u)) & 255u;
}

fn table_byte(index: i32) -> u32 {
    return table_byte_at(index, params.source.x);
}

fn filter_header(base: u32, row: u32, component: u32) -> u32 {
    return filter_words[base + row * 3u + component];
}

fn filter_coefficient(base: u32, index: u32) -> i32 {
    let packed = filter_words[base + index / 2u];
    let shift = (index & 1u) * 16u;
    return bitcast<i32>((packed >> shift) << 16u) >> 16;
}

fn vertical_sum(x: u32, y: u32, chroma: bool, plane_base: u32) -> i32 {
    let header_base = select(params.table.x, params.table.z, chroma);
    let coefficient_base = select(params.table.y, params.table.w, chroma);
    let first = filter_header(header_base, y, 0u);
    let count = filter_header(header_base, y, 1u);
    let coefficient_start = filter_header(header_base, y, 2u);
    var sum = 262144i;
    for (var tap = 0u; tap < count; tap += 1u) {
        let row = first + tap;
        let sample_index = plane_base + row * select(params.destination.x, params.destination.x / 2u, chroma) + x;
        let sample = bitcast<i32>(input_words[sample_index]);
        sum += sample * filter_coefficient(coefficient_base, coefficient_start + tap);
    }
    return sum >> 19;
}

fn rgb24_pixel(x: u32, y: u32) {
    if x >= params.destination.x || y >= params.destination.y { return; }
    let pixel = y * params.destination.z + x;
    // The packed swscale path keeps signed vertical-filter overshoot through
    // the C RGB24 table lookup. Only chroma pointer formation clips to u8.
    let luma = vertical_sum(x, y, false, 0u);
    let u = clamp(vertical_sum(x / 2u, y, true, params.source.z), 0, 255);
    let v = clamp(vertical_sum(x / 2u, y, true, params.source.w), 0, 255);
    let crv = bitcast<i32>(params.mode.x);
    let cbu = bitcast<i32>(params.mode.y);
    let cgu = bitcast<i32>(params.mode.z);
    let cgv = bitcast<i32>(params.mode.w);
    let yoffs = 838i;
    let ri = yoffs - (crv >> 9) + ((v * crv) >> 16) + luma;
    let bi = yoffs - (cbu >> 9) + ((u * cbu) >> 16) + luma;
    let gi = yoffs - (cgu >> 9) + ((u * cgu) >> 16)
        - (cgv >> 9) + ((v * cgv) >> 16) + luma;
    let r = table_byte(ri);
    let g = table_byte(gi);
    let b = table_byte(bi);
    output_words[params.destination.w + pixel] = r | (g << 8u) | (b << 16u) | 0xff000000u;
}

fn rgb24_unscaled_pixel(x: u32, y: u32) {
    if x >= params.destination.x || y >= params.destination.y { return; }
    let y_offset = y * params.source.y + x;
    let chroma_x = x / 2u;
    let chroma_y = y / 2u;
    let u_base = params.source.y * params.destination.y;
    let v_base = u_base + params.source.w * (params.destination.y / 2u);
    let luma = i32(input_byte(y_offset));
    let u = i32(input_byte(u_base + chroma_y * params.source.w + chroma_x));
    let v = i32(input_byte(v_base + chroma_y * params.source.w + chroma_x));
    let crv = bitcast<i32>(params.mode.x);
    let cbu = bitcast<i32>(params.mode.y);
    let cgu = bitcast<i32>(params.mode.z);
    let cgv = bitcast<i32>(params.mode.w);
    let yoffs = 838i;
    let ri = yoffs - (crv >> 9) + ((v * crv) >> 16) + luma;
    let bi = yoffs - (cbu >> 9) + ((u * cbu) >> 16) + luma;
    let gi = yoffs - (cgu >> 9) + ((u * cgu) >> 16)
        - (cgv >> 9) + ((v * cgv) >> 16) + luma;
    let r = table_byte_at(ri, params.source.x);
    let g = table_byte_at(gi, params.source.x);
    let b = table_byte_at(bi, params.source.x);
    let pixel = y * params.destination.z + x;
    output_words[params.destination.w + pixel] = r | (g << 8u) | (b << 16u) | 0xff000000u;
}

@compute @workgroup_size(8, 8, 1)
fn rgb24_unscaled_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    rgb24_unscaled_pixel(gid.x, gid.y);
}

// Test-only stage witness for separating filter geometry from RGB LUT math.
fn rgb24_trace_pixel(x: u32, y: u32) {
    if x >= params.destination.x || y >= params.destination.y { return; }
    let pixel = y * params.destination.x + x;
    let luma = vertical_sum(x, y, false, 0u);
    let u_raw = vertical_sum(x / 2u, y, true, params.source.z);
    let v_raw = vertical_sum(x / 2u, y, true, params.source.w);
    let offset = params.destination.w + pixel * 4u;
    output_words[offset] = bitcast<u32>(luma);
    output_words[offset + 1u] = bitcast<u32>(u_raw);
    output_words[offset + 2u] = bitcast<u32>(v_raw);
    output_words[offset + 3u] = u32(clamp(luma, 0, 255))
        | (u32(clamp(u_raw, 0, 255)) << 8u)
        | (u32(clamp(v_raw, 0, 255)) << 16u);
}

@compute @workgroup_size(8, 8, 1)
fn rgb24_trace_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    rgb24_trace_pixel(gid.x, gid.y);
}

@compute @workgroup_size(8, 8, 1)
fn horizontal_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if params.mode.x != 0u { return; }
    horizontal(gid.x, gid.y);
}

@compute @workgroup_size(8, 8, 1)
fn vertical_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if params.mode.x != 1u { return; }
    let word_x = gid.x;
    let y = gid.y;
    let words_per_row = params.destination.x;
    if word_x >= words_per_row || y >= params.destination.y { return; }
    let target_word = params.destination.w + y * params.destination.z + word_x;
    output_words[target_word] = vertical_pixel(word_x, y);
}

@compute @workgroup_size(8, 8, 1)
fn rgb24_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    rgb24_pixel(gid.x, gid.y);
}
"#;

const PACKED_RGB_TO_FRAME_WGSL: &str = r#"
struct Params { dimensions: vec4<u32> }
@group(0) @binding(0) var<storage, read> packed_words: array<u32>;
@group(0) @binding(1) var frame: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dimensions.x || gid.y >= params.dimensions.y { return; }
    let word = packed_words[gid.y * params.dimensions.z + gid.x];
    let rgb = vec3<f32>(f32(word & 255u), f32((word >> 8u) & 255u), f32((word >> 16u) & 255u));
    textureStore(frame, vec2<i32>(gid.xy), vec4<f32>(rgb / 255.0, 1.0));
}
"#;

const SW_SCALE_MAX_REDUCE_CUTOFF: f64 = 0.002;
const FILTER_Q_FRACTION: u32 = 54;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PackedRgbParams {
    source: [u32; 4],
    destination: [u32; 4],
    table: [u32; 4],
    mode: [u32; 4],
}

impl PackedRgbParams {
    fn words(self) -> [u32; 16] {
        [
            self.source[0],
            self.source[1],
            self.source[2],
            self.source[3],
            self.destination[0],
            self.destination[1],
            self.destination[2],
            self.destination[3],
            self.table[0],
            self.table[1],
            self.table[2],
            self.table[3],
            self.mode[0],
            self.mode[1],
            self.mode[2],
            self.mode[3],
        ]
    }
}

/// Generate the fixed-point Lanczos3 table used by FFmpeg 8.1.2's legacy
/// libswscale backend. The caller supplies filter alignment because this is
/// CPU/OS dependent in libswscale (2 for the host AArch64 NEON path).
pub(crate) fn lanczos3_axis(
    source: u32,
    destination: u32,
    coefficient_one: i32,
    filter_alignment: u32,
    source_position: i32,
    destination_position: i32,
    position_subsample: u32,
) -> Result<AxisFilter, FilterError> {
    if source == 0
        || destination == 0
        || source > 8192
        || destination > 8192
        || coefficient_one <= 0
        || filter_alignment == 0
        || !filter_alignment.is_power_of_two()
        || filter_alignment > 16
        || position_subsample > 4
    {
        return Err(FilterError::InvalidDimensions);
    }
    if source == destination {
        let coefficients =
            i16::try_from(coefficient_one).map_err(|_| FilterError::InvalidDimensions)?;
        return Ok(AxisFilter {
            source,
            destination,
            coefficient_one,
            rows: (0..destination)
                .map(|index| AxisTapRow {
                    first: index,
                    coefficients: vec![coefficients],
                })
                .collect(),
        });
    }

    // `lumXInc` / `lumYInc` in libswscale, including the nearest-integer
    // ratio used by the generic C backend.
    let increment = (u64::from(source)
        .checked_mul(1 << 16)
        .ok_or(FilterError::ArithmeticOverflow)?
        + u64::from(destination / 2))
        / u64::from(destination);
    if increment == 0 || increment > i64::MAX as u64 {
        return Err(FilterError::ArithmeticOverflow);
    }
    let downscale = increment > (1 << 16);
    let size_factor = 6u64; // default Lanczos parameter p=3: ceil(2*p)
    let mut filter_size = if downscale {
        1 + (size_factor * u64::from(source)).div_ceil(u64::from(destination))
    } else {
        1 + size_factor
    };
    filter_size = filter_size.min(u64::from(source).saturating_sub(2)).max(1);
    if filter_size > 4096 {
        return Err(FilterError::UnsupportedTapCount);
    }

    let integer_ratio = (source / destination).clamp(1, 256);
    let fone = 1i64
        .checked_shl(FILTER_Q_FRACTION - integer_ratio.ilog2())
        .ok_or(FilterError::ArithmeticOverflow)?;
    let src_pos = local_position(position_subsample, source_position);
    let dst_pos = local_position(position_subsample, destination_position);
    let mut x_dst_in_src =
        ((i64::from(dst_pos) * increment as i64) >> 7) - ((i64::from(src_pos) * 0x1_0000) >> 7);
    let mut positions = Vec::with_capacity(destination as usize);
    let mut raw_rows = Vec::with_capacity(destination as usize);
    for _ in 0..destination {
        // C signed integer division truncates toward zero; Rust has the same
        // rule. This must not become a right shift for negative edge values.
        let first_xx = (x_dst_in_src - (filter_size as i64 - 2) * (1 << 16)) / (1 << 17);
        positions.push(i32::try_from(first_xx).map_err(|_| FilterError::ArithmeticOverflow)?);
        let mut taps = Vec::with_capacity(filter_size as usize);
        for tap in 0..filter_size {
            // `filter_size` is capped at 4096 and `first_xx` was checked to fit
            // i32 above, so this addition is safely bounded in i64.
            let xx = first_xx + tap as i64;
            let mut d = (xx * (1 << 17) - x_dst_in_src)
                .checked_abs()
                .ok_or(FilterError::ArithmeticOverflow)?
                .checked_shl(13)
                .ok_or(FilterError::ArithmeticOverflow)?;
            if downscale {
                d = d
                    .checked_mul(i64::from(destination))
                    .ok_or(FilterError::ArithmeticOverflow)?
                    / i64::from(source);
            }
            let distance = d as f64 * (1.0 / (1u64 << 30) as f64);
            let coefficient = if distance == 0.0 {
                fone as f64
            } else if distance > 3.0 {
                0.0
            } else {
                let p = 3.0f64;
                (distance * std::f64::consts::PI).sin()
                    * (distance * std::f64::consts::PI / p).sin()
                    / (distance * distance * std::f64::consts::PI * std::f64::consts::PI / p)
                    * fone as f64
            };
            taps.push(coefficient as i64); // C conversion truncates toward zero.
        }
        raw_rows.push(taps);
        x_dst_in_src = x_dst_in_src
            .checked_add(2 * increment as i64)
            .ok_or(FilterError::ArithmeticOverflow)?;
    }

    // libswscale trims coefficients whose aggregate absolute contribution is
    // <= SWS_MAX_REDUCE_CUTOFF, while retaining filter-position monotonicity.
    let filter2_size = filter_size as usize;
    let mut minimum_filter_size = 0usize;
    for index in (0..destination as usize).rev() {
        let mut minimum = filter2_size;
        let mut cutoff = 0.0f64;
        loop {
            if raw_rows[index].is_empty() {
                break;
            }
            cutoff += raw_rows[index][0].abs() as f64;
            if cutoff > SW_SCALE_MAX_REDUCE_CUTOFF * fone as f64 {
                break;
            }
            if index + 1 < destination as usize && positions[index] >= positions[index + 1] {
                break;
            }
            raw_rows[index].remove(0);
            raw_rows[index].push(0);
            positions[index] += 1;
        }
        cutoff = 0.0;
        for tap in (1..filter2_size).rev() {
            cutoff += raw_rows[index][tap].abs() as f64;
            if cutoff > SW_SCALE_MAX_REDUCE_CUTOFF * fone as f64 {
                break;
            }
            minimum -= 1;
        }
        minimum_filter_size = minimum_filter_size.max(minimum);
    }
    if minimum_filter_size == 0 {
        return Err(FilterError::InvalidGeneratedFilter);
    }

    // libswscale aligns filters for its active backend, except for the
    // single-tap special case on NEON/MMX.
    let alignment = if minimum_filter_size == 1 && filter_alignment == 2 {
        1
    } else {
        filter_alignment as usize
    };
    let output_filter_size = (minimum_filter_size + alignment - 1) & !(alignment - 1);
    if output_filter_size > 4096 {
        return Err(FilterError::UnsupportedTapCount);
    }

    let mut final_rows = Vec::with_capacity(destination as usize);
    for index in 0..destination as usize {
        let mut filter = raw_rows[index].clone();
        filter.resize(output_filter_size, 0);
        let mut position = positions[index];

        // Exact left/right edge mass folding from utils.c. This makes the
        // resulting taps safe for GPU loads without changing border results.
        if position < 0 {
            for tap in 1..output_filter_size {
                let left = (tap as i32 + position).max(0) as usize;
                filter[left] += filter[tap];
                filter[tap] = 0;
            }
            position = 0;
        }
        if i64::from(position) + output_filter_size as i64 > i64::from(source) {
            let shift =
                i64::from(position) + (output_filter_size as i64 - i64::from(source)).min(0);
            let mut acc = 0i64;
            for tap in (0..output_filter_size).rev() {
                if i64::from(position) + tap as i64 >= i64::from(source) {
                    acc += filter[tap];
                    filter[tap] = 0;
                }
            }
            for tap in (0..output_filter_size).rev() {
                filter[tap] = if (tap as i64) < shift {
                    0
                } else {
                    filter[tap - shift as usize]
                };
            }
            position -= shift as i32;
            let last = (i64::from(source) - 1 - i64::from(position)) as usize;
            filter[last] += acc;
        }
        if position < 0
            || position >= source as i32
            || i64::from(position) + output_filter_size as i64 > i64::from(source)
        {
            return Err(FilterError::InvalidGeneratedFilter);
        }

        let mut sum = filter.iter().sum::<i64>();
        sum = (sum + i64::from(coefficient_one) / 2) / i64::from(coefficient_one);
        if sum == 0 {
            sum = 1;
        }
        let mut error = 0i64;
        let mut coefficients = Vec::with_capacity(output_filter_size);
        for value in filter {
            let v = value
                .checked_add(error)
                .ok_or(FilterError::ArithmeticOverflow)?;
            let coefficient = rounded_div(v, sum);
            error = v - coefficient * sum;
            coefficients
                .push(i16::try_from(coefficient).map_err(|_| FilterError::InvalidGeneratedFilter)?);
        }
        final_rows.push(AxisTapRow {
            first: position as u32,
            coefficients,
        });
    }

    Ok(AxisFilter {
        source,
        destination,
        coefficient_one,
        rows: final_rows,
    })
}

pub(crate) fn pack_filter_table(axis: &AxisFilter) -> Result<PackedFilterTable, FilterError> {
    let header_words = axis
        .rows
        .len()
        .checked_mul(3)
        .ok_or(FilterError::ArithmeticOverflow)?;
    let coefficient_count = axis.rows.iter().try_fold(0usize, |sum, row| {
        sum.checked_add(row.coefficients.len())
            .ok_or(FilterError::ArithmeticOverflow)
    })?;
    let coefficient_words = coefficient_count.div_ceil(2);
    let capacity = header_words
        .checked_add(coefficient_words)
        .ok_or(FilterError::ArithmeticOverflow)?;
    let mut words = vec![0u32; capacity];
    let coefficients_word_offset = header_words as u32;
    let offsets = axis.rows.iter().scan(0usize, |offset, row| {
        let current = *offset;
        *offset += row.coefficients.len();
        Some(current)
    });
    for (row_index, (row, coefficient_offset)) in axis.rows.iter().zip(offsets).enumerate() {
        let header = row_index * 3;
        words[header] = row.first;
        words[header + 1] = row.coefficients.len() as u32;
        words[header + 2] = coefficient_offset as u32;
        for (local_index, coefficient) in row.coefficients.iter().enumerate() {
            let coefficient_index = coefficient_offset + local_index;
            let word_index = header_words + coefficient_index / 2;
            let shift = (coefficient_index & 1) * 16;
            words[word_index] |= u32::from(*coefficient as u16) << shift;
        }
    }
    Ok(PackedFilterTable {
        words,
        headers_word_offset: 0,
        coefficients_word_offset,
    })
}

fn local_position(chroma_subsample: u32, position: i32) -> i32 {
    let position = if position == -1 || position <= -513 {
        (128i32 << chroma_subsample) - 128
    } else {
        position
    };
    (position + 128) >> chroma_subsample
}

fn rounded_div(numerator: i64, denominator: i64) -> i64 {
    if numerator < 0 {
        -((-numerator + denominator / 2) / denominator)
    } else {
        (numerator + denominator / 2) / denominator
    }
}

#[derive(Debug)]
struct ScaleRuntime {
    context: std::sync::Weak<crate::gpu_context::GpuContext>,
    layout: wgpu::BindGroupLayout,
    horizontal: wgpu::ComputePipeline,
    vertical: wgpu::ComputePipeline,
    rgb24: wgpu::ComputePipeline,
    rgb24_unscaled: wgpu::ComputePipeline,
    #[cfg(test)]
    rgb24_trace: wgpu::ComputePipeline,
    packed_frame_layout: wgpu::BindGroupLayout,
    packed_frame: wgpu::ComputePipeline,
}

static SCALE_RUNTIME: std::sync::OnceLock<std::sync::Mutex<Option<ScaleRuntime>>> =
    std::sync::OnceLock::new();

/// GPU-resident scaled 8-bit YUV420P planes. `bytes_as_words` contains one
/// numeric byte code per u32 lane, Y then U then V. Keep this value alive
/// through completion of the command encoder that consumes it.
pub(crate) struct ScaledYuv420p {
    pub layout: Yuv420pScaleLayout,
    // Retained to keep the producer buffer alive until the packed consumer completes.
    #[allow(dead_code)]
    pub bytes_as_words: wgpu::Buffer,
    _scratch: wgpu::Buffer,
    _tables: Vec<GpuFilterTable>,
    packed_rgb_vertical_filters: Option<(Vec<u32>, [u32; 4], i64)>,
    _reservation: crate::gpu_context::TransientReservation,
}

impl ScaledYuv420p {
    /// Keep all scaler allocations reserved until every queued consumer finishes.
    pub(crate) fn track_submission(&mut self, submission: &wgpu::SubmissionIndex) {
        self._reservation.track_submission(submission);
    }
}

/// Packed RGB24 output represented as one `0xAABBGGRR` lane per pixel. The
/// opaque alpha byte makes this directly consumable by the following resident
/// thumbnail upload pass without decoding or filtering pixels on the CPU.
pub(crate) struct ScaledRgb24 {
    pub layout: Yuv420pScaleLayout,
    pub texture: std::sync::Arc<wgpu::Texture>,
    _packed_words: wgpu::Buffer,
    #[cfg(test)]
    _vertical_trace: wgpu::Buffer,
    _scaled_planes: ScaledYuv420p,
    _reservation: crate::gpu_context::TransientReservation,
}

pub(crate) struct UnscaledRgb24 {
    pub layout: Yuv420pScaleLayout,
    pub texture: std::sync::Arc<wgpu::Texture>,
    _packed_words: wgpu::Buffer,
    _reservation: crate::gpu_context::TransientReservation,
}

impl UnscaledRgb24 {
    pub(crate) fn track_submission(&mut self, submission: &wgpu::SubmissionIndex) {
        self._reservation.track_submission(submission);
    }

    pub(crate) fn into_frame(
        self,
        context: std::sync::Arc<crate::gpu_context::GpuContext>,
        time: crate::document::Time,
    ) -> crate::Result<crate::gpu_frame::GpuFrame> {
        crate::gpu_frame::GpuFrame::from_texture(
            context,
            self.texture.clone(),
            self.layout.target_width,
            self.layout.target_height,
            time,
            crate::render::ImageRole::Color,
            8,
            false,
        )
    }
}

impl ScaledRgb24 {
    pub(crate) fn track_submission(&mut self, submission: &wgpu::SubmissionIndex) {
        self._scaled_planes.track_submission(submission);
        self._reservation.track_submission(submission);
    }

    pub(crate) fn into_frame(
        self,
        context: std::sync::Arc<crate::gpu_context::GpuContext>,
        time: crate::document::Time,
    ) -> crate::Result<crate::gpu_frame::GpuFrame> {
        crate::gpu_frame::GpuFrame::from_texture(
            context,
            self.texture.clone(),
            self.layout.target_width,
            self.layout.target_height,
            time,
            crate::render::ImageRole::Color,
            8,
            false,
        )
    }
}

/// Record the exact unscaled scalar-C YUV420P to RGB24 path. Pixel bytes remain
/// in the input storage buffer; only the pinned integer LUT and coefficients
/// are prepared on the host.
pub(crate) fn encode_yuv420p_unscaled_c_rgb24(
    context: &std::sync::Arc<crate::gpu_context::GpuContext>,
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    source_buffer: &wgpu::Buffer,
    cancelled: &dyn Fn() -> bool,
    encoder: &mut wgpu::CommandEncoder,
) -> crate::Result<UnscaledRgb24> {
    decoded.validate()?;
    let (width, height) = (decoded.width, decoded.height);
    let chroma_width = width / 2;
    let chroma_height = height / 2;
    if decoded.sample_bits != 8
        || decoded.interleaved_chroma
        || decoded.planar_rgb
        || decoded.has_alpha
        || decoded.subsample_x != 2
        || decoded.subsample_y != 2
        || decoded.uv_reversed
        || decoded.matrix != 1
        || decoded.full_range
        || decoded.chroma_location != 1
        || width == 0
        || height == 0
        || width & 1 != 0
        || height & 1 != 0
        || width % 16 == 0
        || width > 8192
        || height > 8192
        || decoded.y_stride < width
        || decoded.chroma_stride < chroma_width
        || decoded.chroma_width != chroma_width
        || decoded.chroma_height != chroma_height
    {
        return Err(crate::error(
            "GPU_UNSUPPORTED",
            "gpu-media.scale",
            "unscaled C RGB24 requires unaligned-width limited-range Rec.709 8-bit YUV420P",
        ));
    }
    let source_bytes = u64::from(decoded.y_stride)
        .checked_mul(u64::from(height))
        .and_then(|y| {
            u64::from(decoded.chroma_stride)
                .checked_mul(u64::from(chroma_height))
                .and_then(|c| c.checked_mul(2))
                .and_then(|c| y.checked_add(c))
        })
        .ok_or_else(|| scaler_error("unscaled RGB input size overflow"))?;
    if (decoded.bytes.len() as u64) < source_bytes || source_buffer.size() < source_bytes {
        return Err(scaler_error("unscaled RGB source planes are truncated"));
    }
    if cancelled() {
        return Err(crate::error(
            "CANCELLED",
            "gpu-media.scale",
            "unscaled RGB conversion cancelled",
        ));
    }
    let limits = context.device.limits();
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| scaler_error("unscaled RGB pixel count overflow"))?;
    let output_bytes = pixels
        .checked_mul(4)
        .ok_or_else(|| scaler_error("unscaled RGB output overflow"))?;
    let frame_bytes = pixels
        .checked_mul(16)
        .ok_or_else(|| scaler_error("unscaled RGB frame overflow"))?;
    let table_bytes = 512u64 * 4;
    if output_bytes > limits.max_storage_buffer_binding_size
        || output_bytes > limits.max_buffer_size
        || frame_bytes > limits.max_buffer_size
        || table_bytes > limits.max_storage_buffer_binding_size
        || width > limits.max_texture_dimension_2d
        || height > limits.max_texture_dimension_2d
        || width.div_ceil(8) > limits.max_compute_workgroups_per_dimension
        || height.div_ceil(8) > limits.max_compute_workgroups_per_dimension
    {
        return Err(crate::error(
            "LIMIT_EXCEEDED",
            "gpu-media.scale",
            "unscaled RGB conversion exceeds GPU limits",
        ));
    }
    let reserved_bytes = output_bytes
        .checked_add(frame_bytes)
        .and_then(|v| v.checked_add(table_bytes))
        .and_then(|v| v.checked_add(128))
        .ok_or_else(|| scaler_error("unscaled RGB reservation overflow"))?;
    let reservation =
        context.reserve_transient(reserved_bytes, "FFmpeg unscaled C RGB24 conversion")?;
    let (table_words, coefficients) =
        crate::gpu_video_color_lut::ffmpeg_812_rgb24_709_limited_table();
    let table_bytes_le = table_words
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let table = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("FFmpeg 8.1.2 Rec.709 C RGB24 table"),
            contents: &table_bytes_le,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let packed_usage = wgpu::BufferUsages::STORAGE;
    #[cfg(test)]
    let packed_usage = packed_usage | wgpu::BufferUsages::COPY_SRC;
    let packed_words = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU unscaled RGB24 numeric codes"),
        size: output_bytes.max(4),
        usage: packed_usage,
        mapped_at_creation: false,
    });
    let params = uniform_buffer(
        &context.device,
        PackedRgbParams {
            source: [0, decoded.y_stride, width, decoded.chroma_stride],
            destination: [width, height, width, 0],
            table: [0; 4],
            mode: coefficients.map(|value| value as u32),
        }
        .words(),
    );
    let runtime_guard = scaler_runtime(context)?;
    let runtime = runtime_guard
        .as_ref()
        .ok_or_else(|| scaler_error("unscaled RGB pipeline unavailable"))?;
    let group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("FFmpeg unscaled C RGB24 bindings"),
            layout: &runtime.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: source_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: table.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: packed_words.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params.as_entire_binding(),
                },
            ],
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("FFmpeg unscaled C RGB24 lookup"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.rgb24_unscaled);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    let texture = std::sync::Arc::new(crate::gpu_frame::create_frame_texture(
        context,
        width,
        height,
        "FFmpeg unscaled C RGB24 resident frame",
    ));
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let frame_params = uniform_buffer(
        &context.device,
        [width, height, width, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    let frame_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Unscaled RGB24 frame bindings"),
            layout: &runtime.packed_frame_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: packed_words.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: frame_params.as_entire_binding(),
                },
            ],
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Unscaled RGB24 codes to encoded RGBA32F"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.packed_frame);
        pass.set_bind_group(0, &frame_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    drop(runtime_guard);
    Ok(UnscaledRgb24 {
        layout: Yuv420pScaleLayout {
            source_width: width,
            source_height: height,
            target_width: width,
            target_height: height,
            target_chroma_width: chroma_width,
            target_chroma_height: chroma_height,
            target_y_words: 0,
            target_u_words: 0,
            target_v_words: 0,
            total_words: u32::try_from(pixels)
                .map_err(|_| scaler_error("unscaled layout overflow"))?,
            scratch_words: 0,
        },
        texture,
        _packed_words: packed_words,
        _reservation: reservation,
    })
}

/// Prove the signed luma contribution and all possible 8-bit chroma
/// contributions stay inside FFmpeg's allocated RGB24 lookup table. The
/// horizontal scaler stores Q15 values in i16, so the vertical pass can see
/// any value in [-32768, 32767]; use that full range rather than assuming a
/// well-behaved image cannot ring beyond its nominal byte range.
fn packed_rgb_luma_table_indices_safe(max_vertical_abs_sum: i64, coefficients: [i32; 4]) -> bool {
    const TABLE_LEN: i64 = 2048;
    const TABLE_OFFSET: i64 = 838;
    const VERTICAL_DENOMINATOR: i64 = 1 << 19;
    let Some(max_luma) = 32768i64
        .checked_mul(max_vertical_abs_sum)
        .and_then(|sum| sum.checked_add(VERTICAL_DENOMINATOR - 1))
        .map(|sum| sum / VERTICAL_DENOMINATOR + 1)
    else {
        return false;
    };
    let component_index = |u: i64, v: i64| {
        let [crv, cbu, cgu, cgv] = coefficients.map(i64::from);
        [
            TABLE_OFFSET - (crv >> 9) + ((v * crv) >> 16),
            TABLE_OFFSET - (cbu >> 9) + ((u * cbu) >> 16),
            TABLE_OFFSET - (cgu >> 9) + ((u * cgu) >> 16) - (cgv >> 9) + ((v * cgv) >> 16),
        ]
    };
    let mut minimum_color = i64::MAX;
    let mut maximum_color = i64::MIN;
    for u in [0, 255] {
        for v in [0, 255] {
            for component in component_index(u, v) {
                minimum_color = minimum_color.min(component);
                maximum_color = maximum_color.max(component);
            }
        }
    }
    minimum_color
        .checked_sub(max_luma)
        .is_some_and(|index| index >= 0)
        && maximum_color
            .checked_add(max_luma)
            .is_some_and(|index| index < TABLE_LEN)
}

/// Scale supported 8-bit YUV420P input using the packed RGB24 swscale path's
/// 4:2:2 vertical chroma intermediate, then apply FFmpeg's exact limited-range
/// Rec.709 RGB24 lookup-table procedure on the GPU.
pub(crate) fn encode_yuv420p_packed_rgb24(
    context: &std::sync::Arc<crate::gpu_context::GpuContext>,
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    source_buffer: &wgpu::Buffer,
    target_width: u32,
    target_height: u32,
    cancelled: &dyn Fn() -> bool,
    encoder: &mut wgpu::CommandEncoder,
) -> crate::Result<ScaledRgb24> {
    let scaled = encode_yuv420p_packed_rgb_scale(
        context,
        decoded,
        source_buffer,
        target_width,
        target_height,
        cancelled,
        encoder,
    )?;
    if cancelled() {
        return Err(crate::error(
            "CANCELLED",
            "gpu-media.scale",
            "packed RGB conversion cancelled before dispatch",
        ));
    }
    let layout = scaled.layout;
    let (mut table_words, table_offsets, max_vertical_abs_sum) = scaled
        .packed_rgb_vertical_filters
        .as_ref()
        .ok_or_else(|| scaler_error("packed RGB vertical filter tables were not retained"))?
        .clone();
    let (luma_words, coefficients) =
        crate::gpu_video_color_lut::ffmpeg_812_rgb24_709_limited_table();
    if !packed_rgb_luma_table_indices_safe(max_vertical_abs_sum, coefficients) {
        return Err(crate::error(
            "LIMIT_EXCEEDED",
            "gpu-media.scale",
            "packed RGB filter overshoot exceeds the FFmpeg lookup-table headroom",
        ));
    }
    let luma_table_base = u32::try_from(table_words.len())
        .map_err(|_| scaler_error("packed RGB luma table offset overflow"))?;
    table_words.extend_from_slice(&luma_words);
    let limits = context.device.limits();
    let pixel_count = u64::from(target_width)
        .checked_mul(u64::from(target_height))
        .ok_or_else(|| scaler_error("packed RGB output size overflow"))?;
    let output_bytes = pixel_count
        .checked_mul(4)
        .ok_or_else(|| scaler_error("packed RGB output size overflow"))?;
    let frame_bytes = pixel_count
        .checked_mul(16)
        .ok_or_else(|| scaler_error("packed RGB frame size overflow"))?;
    let table_bytes = u64::try_from(table_words.len())
        .ok()
        .and_then(|words| words.checked_mul(4))
        .ok_or_else(|| scaler_error("packed RGB table size overflow"))?;
    if output_bytes > limits.max_storage_buffer_binding_size
        || table_bytes > limits.max_storage_buffer_binding_size
        || output_bytes > limits.max_buffer_size
        || table_bytes > limits.max_buffer_size
        || frame_bytes > limits.max_buffer_size
        || target_width > limits.max_texture_dimension_2d
        || target_height > limits.max_texture_dimension_2d
        || target_width.div_ceil(8) > limits.max_compute_workgroups_per_dimension
        || target_height.div_ceil(8) > limits.max_compute_workgroups_per_dimension
    {
        return Err(crate::error(
            "LIMIT_EXCEEDED",
            "gpu-media.scale",
            "packed RGB conversion exceeds GPU resource limits",
        ));
    }
    let test_trace_bytes = if cfg!(test) {
        output_bytes
            .checked_mul(4)
            .ok_or_else(|| scaler_error("packed RGB trace reservation overflow"))?
    } else {
        0
    };
    let reservation = context.reserve_transient(
        output_bytes
            .checked_add(frame_bytes)
            .and_then(|bytes| bytes.checked_add(table_bytes))
            .and_then(|bytes| bytes.checked_add(test_trace_bytes))
            .and_then(|bytes| bytes.checked_add(2 * 64))
            .ok_or_else(|| scaler_error("packed RGB reservation overflow"))?,
        "FFmpeg-compatible GPU packed RGB conversion",
    )?;
    if cancelled() {
        return Err(crate::error(
            "CANCELLED",
            "gpu-media.scale",
            "packed RGB conversion cancelled before allocation",
        ));
    }
    let table_capacity = usize::try_from(table_bytes)
        .map_err(|_| scaler_error("packed RGB table allocation exceeds address space"))?;
    let mut table_bytes_le = Vec::with_capacity(table_capacity);
    for word in &table_words {
        table_bytes_le.extend_from_slice(&word.to_le_bytes());
    }
    let table = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("FFmpeg 8.1.2 Rec.709 packed RGB tables"),
            contents: &table_bytes_le,
            usage: wgpu::BufferUsages::STORAGE,
        });
    let packed_words_usage = wgpu::BufferUsages::STORAGE;
    #[cfg(test)]
    let packed_words_usage = packed_words_usage | wgpu::BufferUsages::COPY_SRC;
    let packed_words = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GPU packed RGB24 codes in opaque RGBA words"),
        size: output_bytes.max(4),
        usage: packed_words_usage,
        mapped_at_creation: false,
    });
    let params = uniform_buffer(
        &context.device,
        PackedRgbParams {
            source: [
                luma_table_base,
                decoded.chroma_height,
                target_width
                    .checked_mul(decoded.height)
                    .ok_or_else(|| scaler_error("packed RGB U scratch offset overflow"))?,
                target_width
                    .checked_mul(decoded.height)
                    .and_then(|base| {
                        base.checked_add((target_width / 2).checked_mul(decoded.chroma_height)?)
                    })
                    .ok_or_else(|| scaler_error("packed RGB V scratch offset overflow"))?,
            ],
            destination: [target_width, target_height, target_width, 0],
            table: [
                table_offsets[0],
                table_offsets[1],
                table_offsets[2],
                table_offsets[3],
            ],
            mode: [
                coefficients[0] as u32,
                coefficients[1] as u32,
                coefficients[2] as u32,
                coefficients[3] as u32,
            ],
        }
        .words(),
    );
    let runtime_guard = scaler_runtime(context)?;
    let runtime = runtime_guard
        .as_ref()
        .ok_or_else(|| scaler_error("packed RGB pipeline unavailable"))?;
    let group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("FFmpeg packed RGB24 conversion bindings"),
            layout: &runtime.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scaled._scratch.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: table.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: packed_words.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params.as_entire_binding(),
                },
            ],
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("FFmpeg packed RGB24 exact lookup conversion"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.rgb24);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
    }
    let texture = std::sync::Arc::new(crate::gpu_frame::create_frame_texture(
        context,
        target_width,
        target_height,
        "FFmpeg packed RGB24 encoded resident frame",
    ));
    let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    #[cfg(test)]
    let vertical_trace = {
        let trace_bytes = output_bytes
            .checked_mul(4)
            .ok_or_else(|| scaler_error("packed RGB trace size overflow"))?;
        if trace_bytes > limits.max_storage_buffer_binding_size
            || trace_bytes > limits.max_buffer_size
        {
            return Err(crate::error(
                "LIMIT_EXCEEDED",
                "gpu-media.scale",
                "packed RGB trace exceeds GPU resource limits",
            ));
        }
        let trace = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Test-only signed packed RGB vertical stage trace"),
            size: trace_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let trace_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Test-only packed RGB vertical trace bindings"),
                layout: &runtime.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: scaled._scratch.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: table.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: trace.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: params.as_entire_binding(),
                    },
                ],
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Test-only packed RGB vertical stage trace"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.rgb24_trace);
        pass.set_bind_group(0, &trace_group, &[]);
        pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
        trace
    };
    let frame_params = uniform_buffer(
        &context.device,
        [
            target_width,
            target_height,
            target_width,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ],
    );
    let frame_group = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Packed RGB24 to encoded frame bindings"),
            layout: &runtime.packed_frame_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: packed_words.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: frame_params.as_entire_binding(),
                },
            ],
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Packed RGB24 codes to encoded RGBA32F texture"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&runtime.packed_frame);
        pass.set_bind_group(0, &frame_group, &[]);
        pass.dispatch_workgroups(target_width.div_ceil(8), target_height.div_ceil(8), 1);
    }
    drop(runtime_guard);
    Ok(ScaledRgb24 {
        layout,
        texture,
        _packed_words: packed_words,
        #[cfg(test)]
        _vertical_trace: vertical_trace,
        _scaled_planes: scaled,
        _reservation: reservation,
    })
}

fn scaler_error(message: impl std::fmt::Display) -> crate::Error {
    crate::error("GPU_MEDIA_ERROR", "gpu-media.scale", &message.to_string())
}

fn scaler_runtime(
    context: &std::sync::Arc<crate::gpu_context::GpuContext>,
) -> crate::Result<std::sync::MutexGuard<'static, Option<ScaleRuntime>>> {
    let cache = SCALE_RUNTIME.get_or_init(Default::default);
    let mut guard = cache.lock().map_err(scaler_error)?;
    if guard.as_ref().is_some_and(|runtime| {
        runtime
            .context
            .upgrade()
            .is_some_and(|owner| std::sync::Arc::ptr_eq(&owner, context))
    }) {
        return Ok(guard);
    }
    let _pipeline_guard = context.pipeline_lock.lock().map_err(scaler_error)?;
    context.ensure_healthy().map_err(scaler_error)?;
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("FFmpeg Lanczos plane scaler ABI"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                    count: None,
                },
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("FFmpeg Lanczos plane scaler layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FFmpeg fixed point Lanczos plane scaler"),
            source: wgpu::ShaderSource::Wgsl(SWSCALE_LANCZOS3_PLANES_WGSL.into()),
        });
    let horizontal = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("FFmpeg Lanczos horizontal Q14 pass"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("horizontal_main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let vertical = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("FFmpeg Lanczos vertical Q12 pass"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("vertical_main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let rgb24 = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("FFmpeg packed RGB24 fixed-point table lookup"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("rgb24_main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let rgb24_unscaled = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("FFmpeg unscaled RGB24 C lookup conversion"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("rgb24_unscaled_main"),
            compilation_options: Default::default(),
            cache: None,
        });
    #[cfg(test)]
    let rgb24_trace = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Test-only packed RGB24 vertical trace"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("rgb24_trace_main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let packed_frame_layout =
        context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Packed encoded RGB8 to frame ABI"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba32Float,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(16),
                        },
                        count: None,
                    },
                ],
            });
    let packed_frame_pipeline_layout =
        context
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Packed encoded RGB8 to frame layout"),
                bind_group_layouts: &[Some(&packed_frame_layout)],
                immediate_size: 0,
            });
    let packed_frame_module = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Packed encoded RGB8 to resident frame"),
            source: wgpu::ShaderSource::Wgsl(PACKED_RGB_TO_FRAME_WGSL.into()),
        });
    let packed_frame = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Packed encoded RGB8 to resident frame"),
            layout: Some(&packed_frame_pipeline_layout),
            module: &packed_frame_module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation_error) = pollster::block_on(scope.pop()) {
        return Err(scaler_error(validation_error));
    }
    drop(_pipeline_guard);
    *guard = Some(ScaleRuntime {
        context: std::sync::Arc::downgrade(context),
        layout,
        horizontal,
        vertical,
        rgb24,
        rgb24_unscaled,
        #[cfg(test)]
        rgb24_trace,
        packed_frame_layout,
        packed_frame,
    });
    Ok(guard)
}

struct GpuFilterTable {
    buffer: wgpu::Buffer,
    coefficient_word_offset: u32,
}

fn table_buffer(
    device: &wgpu::Device,
    packed: PackedFilterTable,
    coefficient_word_offset: u32,
) -> crate::Result<GpuFilterTable> {
    let bytes = packed
        .words
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    Ok(GpuFilterTable {
        buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("FFmpeg Lanczos fixed-point taps"),
            contents: &bytes,
            usage: wgpu::BufferUsages::STORAGE,
        }),
        coefficient_word_offset,
    })
}

fn uniform_buffer(device: &wgpu::Device, words: [u32; 16]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("FFmpeg Lanczos plane dispatch parameters"),
        contents: &words
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>(),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

/// Record the faithful two-pass scaler for supported 8-bit planar YUV420P.
/// The source buffer is the original FFmpeg raw-plane upload. No image pixels
/// are read back or transformed on the CPU. The returned reservation and all
/// scratch/tap buffers must remain alive until the caller's encoder completes.
#[cfg(test)]
pub(crate) fn encode_yuv420p_scale(
    context: &std::sync::Arc<crate::gpu_context::GpuContext>,
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    source_buffer: &wgpu::Buffer,
    target_width: u32,
    target_height: u32,
    cancelled: &dyn Fn() -> bool,
    encoder: &mut wgpu::CommandEncoder,
) -> crate::Result<ScaledYuv420p> {
    encode_yuv420p_scale_with_chroma_height(
        context,
        decoded,
        source_buffer,
        ScaleOptions {
            target_width,
            target_height,
            chroma_target_height: target_height / 2,
            retain_q15_planes: false,
        },
        cancelled,
        encoder,
    )
}

/// Record the packed-RGB conversion's 4:2:2 intermediate: the input remains
/// YUV420P, but the packed RGB output path filters chroma to every output row.
pub(crate) fn encode_yuv420p_packed_rgb_scale(
    context: &std::sync::Arc<crate::gpu_context::GpuContext>,
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    source_buffer: &wgpu::Buffer,
    target_width: u32,
    target_height: u32,
    cancelled: &dyn Fn() -> bool,
    encoder: &mut wgpu::CommandEncoder,
) -> crate::Result<ScaledYuv420p> {
    encode_yuv420p_scale_with_chroma_height(
        context,
        decoded,
        source_buffer,
        ScaleOptions {
            target_width,
            target_height,
            chroma_target_height: target_height,
            retain_q15_planes: true,
        },
        cancelled,
        encoder,
    )
}

struct ScaleOptions {
    target_width: u32,
    target_height: u32,
    chroma_target_height: u32,
    retain_q15_planes: bool,
}

fn encode_yuv420p_scale_with_chroma_height(
    context: &std::sync::Arc<crate::gpu_context::GpuContext>,
    decoded: &crate::gpu_media::DecodedVideoPlanes,
    source_buffer: &wgpu::Buffer,
    options: ScaleOptions,
    cancelled: &dyn Fn() -> bool,
    encoder: &mut wgpu::CommandEncoder,
) -> crate::Result<ScaledYuv420p> {
    let ScaleOptions {
        target_width,
        target_height,
        chroma_target_height,
        retain_q15_planes,
    } = options;
    decoded.validate()?;
    if decoded.sample_bits != 8
        || decoded.interleaved_chroma
        || decoded.planar_rgb
        || decoded.has_alpha
        || decoded.subsample_x != 2
        || decoded.subsample_y != 2
        || decoded.uv_reversed
    {
        return Err(crate::error(
            "GPU_UNSUPPORTED",
            "gpu-media.scale",
            "Lanczos fallback scaler currently accepts 8-bit planar YUV420P",
        ));
    }
    if retain_q15_planes
        && (decoded.matrix != 1 || decoded.full_range || decoded.chroma_location != 1)
    {
        return Err(crate::error(
            "GPU_UNSUPPORTED",
            "gpu-media.scale",
            "packed RGB scaling currently requires limited-range Rec.709 YUV420P with left chroma",
        ));
    }
    if retain_q15_planes && decoded.width == target_width && decoded.height == target_height {
        return Err(crate::error(
            "GPU_UNSUPPORTED",
            "gpu-media.scale",
            "identity-size RGB conversion must use the established unscaled conversion route",
        ));
    }
    if cancelled() {
        return Err(crate::error(
            "CANCELLED",
            "gpu-media.scale",
            "plane scaling cancelled",
        ));
    }
    let mut layout = yuv420p_scale_layout_with_chroma_height(
        decoded.width,
        decoded.height,
        target_width,
        target_height,
        chroma_target_height,
    )
    .map_err(scaler_error)?;
    if retain_q15_planes {
        let y_words = u64::from(target_width)
            .checked_mul(u64::from(decoded.height))
            .ok_or_else(|| scaler_error("packed RGB luma scratch size overflow"))?;
        let chroma_words = u64::from(target_width / 2)
            .checked_mul(u64::from(decoded.chroma_height))
            .ok_or_else(|| scaler_error("packed RGB chroma scratch size overflow"))?;
        layout.scratch_words = u32::try_from(
            y_words
                .checked_add(
                    chroma_words
                        .checked_mul(2)
                        .ok_or_else(|| scaler_error("packed RGB scratch overflow"))?,
                )
                .ok_or_else(|| scaler_error("packed RGB scratch overflow"))?,
        )
        .map_err(scaler_error)?;
    }
    let context_limits = context.device.limits();
    let output_bytes = if retain_q15_planes {
        4
    } else {
        u64::from(layout.total_words)
            .checked_mul(4)
            .ok_or_else(|| scaler_error("scaled plane output size overflow"))?
    };
    let scratch_bytes = u64::from(layout.scratch_words)
        .checked_mul(4)
        .ok_or_else(|| scaler_error("scaled plane scratch size overflow"))?;
    let source_bytes = u64::from(decoded.y_stride)
        .checked_mul(u64::from(decoded.height))
        .and_then(|bytes| {
            bytes.checked_add(
                u64::from(decoded.chroma_stride)
                    .checked_mul(u64::from(decoded.chroma_height))?
                    .checked_mul(2)?,
            )
        })
        .ok_or_else(|| scaler_error("source plane size overflow"))?;
    if output_bytes > context_limits.max_storage_buffer_binding_size
        || scratch_bytes > context_limits.max_storage_buffer_binding_size
        || source_bytes > context_limits.max_storage_buffer_binding_size
        || output_bytes > context_limits.max_buffer_size
        || scratch_bytes > context_limits.max_buffer_size
        || decoded.width.div_ceil(8) > context_limits.max_compute_workgroups_per_dimension
        || target_height.div_ceil(8) > context_limits.max_compute_workgroups_per_dimension
        || target_width.div_ceil(8) > context_limits.max_compute_workgroups_per_dimension
        || decoded.height.div_ceil(8) > context_limits.max_compute_workgroups_per_dimension
    {
        return Err(crate::error(
            "LIMIT_EXCEEDED",
            "gpu-media.scale",
            "plane scaler exceeds GPU resource limits",
        ));
    }
    if source_buffer.size() < source_bytes {
        return Err(crate::error(
            "INVALID_VALUE",
            "gpu-media.scale",
            "raw source plane buffer is truncated",
        ));
    }
    // The legacy CLI path is `scale=...:flags=lanczos` with no
    // `in_chroma_loc`. FFmpeg 8.1.2 vf_scale assigns its default
    // AVCHROMA_LOC_UNSPECIFIED to the input frame before swscale setup
    // (vf_scale.c:834; option default at 1102), so get_local_pos uses its
    // centered fallback, local position 128. The decoded frame's physical
    // LEFT metadata is still validated above; this reproduces the legacy
    // scale-filter override. Destination packed-RGB chroma is centered too.
    // Both local positions are 128, so their phase delta is zero.
    let chroma_h_source_position = 0;
    let planned_tables = [
        (decoded.width, target_width, 1 << 14, 0, 0),
        (decoded.height, target_height, 1 << 12, 0, 0),
        (
            decoded.chroma_width,
            layout.target_chroma_width,
            1 << 14,
            chroma_h_source_position,
            0,
        ),
        (
            decoded.chroma_height,
            layout.target_chroma_height,
            1 << 12,
            0,
            0,
        ),
    ];
    let mut packed_tables = Vec::with_capacity(4);
    let mut max_luma_vertical_abs_sum = 0i64;
    for (table_index, (source, target, one, source_position, destination_position)) in
        planned_tables.into_iter().enumerate()
    {
        let filter = lanczos3_axis(
            source,
            target,
            one,
            2,
            source_position,
            destination_position,
            0,
        )
        .map_err(scaler_error)?;
        let maximum_sample = if one == (1 << 14) { 255i64 } else { 32768i64 };
        let accumulator_limit =
            (i64::from(i32::MAX) - if one == (1 << 12) { 262144 } else { 0 }) / maximum_sample;
        for row in &filter.rows {
            let absolute_sum = row
                .coefficients
                .iter()
                .try_fold(0i64, |sum, coefficient| {
                    sum.checked_add(i64::from(*coefficient).abs())
                        .ok_or(FilterError::ArithmeticOverflow)
                })
                .map_err(scaler_error)?;
            if absolute_sum > accumulator_limit {
                return Err(scaler_error(
                    "fixed-point filter row can overflow the GPU i32 accumulator",
                ));
            }
            if retain_q15_planes && table_index == 1 {
                max_luma_vertical_abs_sum = max_luma_vertical_abs_sum.max(absolute_sum);
            }
        }
        let packed = pack_filter_table(&filter).map_err(scaler_error)?;
        let packed_table_bytes = u64::try_from(packed.words.len())
            .ok()
            .and_then(|words| words.checked_mul(4))
            .ok_or_else(|| scaler_error("filter table size overflow"))?;
        if packed_table_bytes > context_limits.max_storage_buffer_binding_size {
            return Err(crate::error(
                "LIMIT_EXCEEDED",
                "gpu-media.scale",
                "filter table exceeds GPU binding limit",
            ));
        }
        packed_tables.push((packed, filter.rows.len() as u32 * 3));
    }
    let packed_rgb_vertical_filters = if retain_q15_planes {
        let y_table = &packed_tables[1].0;
        let chroma_table = &packed_tables[3].0;
        let chroma_header_base = u32::try_from(y_table.words.len())
            .map_err(|_| scaler_error("packed RGB filter table offset overflow"))?;
        let offsets = [
            y_table.headers_word_offset,
            y_table.coefficients_word_offset,
            chroma_header_base
                .checked_add(chroma_table.headers_word_offset)
                .ok_or_else(|| scaler_error("packed RGB header offset overflow"))?,
            chroma_header_base
                .checked_add(chroma_table.coefficients_word_offset)
                .ok_or_else(|| scaler_error("packed RGB coefficient offset overflow"))?,
        ];
        let mut words = y_table.words.clone();
        words.extend_from_slice(&chroma_table.words);
        Some((words, offsets, max_luma_vertical_abs_sum))
    } else {
        None
    };
    let table_bytes = packed_tables
        .iter()
        .map(|(table, _)| table.words.len() as u64 * 4)
        .sum::<u64>();
    let reservation_bytes = output_bytes
        .checked_add(scratch_bytes)
        .and_then(|value| value.checked_add(table_bytes))
        .and_then(|value| value.checked_add(6 * 64))
        .ok_or_else(|| scaler_error("plane scaler reservation overflow"))?;
    let reservation =
        context.reserve_transient(reservation_bytes, "FFmpeg-compatible GPU plane scaling")?;
    if cancelled() {
        return Err(crate::error(
            "CANCELLED",
            "gpu-media.scale",
            "plane scaling cancelled before dispatch",
        ));
    }
    let runtime_guard = scaler_runtime(context)?;
    let runtime = runtime_guard
        .as_ref()
        .ok_or_else(|| scaler_error("plane scaler pipeline unavailable"))?;
    let tables = packed_tables
        .into_iter()
        .map(|(table, coefficient_offset)| table_buffer(&context.device, table, coefficient_offset))
        .collect::<crate::Result<Vec<_>>>()?;
    let output_usage = wgpu::BufferUsages::STORAGE;
    #[cfg(test)]
    let output_usage = output_usage | wgpu::BufferUsages::COPY_SRC;
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Scaled YUV420P byte codes stored as u32 lanes"),
        size: output_bytes.max(4),
        usage: output_usage,
        mapped_at_creation: false,
    });
    let scratch = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Reusable FFmpeg Lanczos Q15 plane line"),
        size: scratch_bytes.max(4),
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let source_chroma_offset =
        u32::try_from(u64::from(decoded.y_stride) * u64::from(decoded.height))
            .map_err(scaler_error)?;
    let source_v_offset = u32::try_from(
        u64::from(source_chroma_offset)
            + u64::from(decoded.chroma_stride) * u64::from(decoded.chroma_height),
    )
    .map_err(scaler_error)?;
    let y_scratch_words = target_width
        .checked_mul(decoded.height)
        .ok_or_else(|| scaler_error("packed RGB scratch offset overflow"))?;
    let chroma_scratch_words = (target_width / 2)
        .checked_mul(decoded.chroma_height)
        .ok_or_else(|| scaler_error("packed RGB scratch offset overflow"))?;
    let planes = [
        (
            decoded.width,
            decoded.height,
            decoded.y_stride,
            0,
            target_width,
            target_height,
            target_width,
            0,
            0,
            1,
        ),
        (
            decoded.chroma_width,
            decoded.chroma_height,
            decoded.chroma_stride,
            source_chroma_offset,
            layout.target_chroma_width,
            layout.target_chroma_height,
            layout.target_chroma_width,
            layout.target_u_words,
            if retain_q15_planes {
                y_scratch_words
            } else {
                0
            },
            1,
        ),
        (
            decoded.chroma_width,
            decoded.chroma_height,
            decoded.chroma_stride,
            source_v_offset,
            layout.target_chroma_width,
            layout.target_chroma_height,
            layout.target_chroma_width,
            layout.target_v_words,
            if retain_q15_planes {
                y_scratch_words
                    .checked_add(chroma_scratch_words)
                    .ok_or_else(|| scaler_error("packed RGB scratch offset overflow"))?
            } else {
                0
            },
            1,
        ),
    ];
    for (
        plane_index,
        (
            sw,
            sh,
            source_stride,
            source_base,
            dw,
            dh,
            dest_stride,
            dest_base,
            scratch_base,
            byte_step,
        ),
    ) in planes.into_iter().enumerate()
    {
        if cancelled() {
            return Err(crate::error(
                "CANCELLED",
                "gpu-media.scale",
                "plane scaling cancelled between planes",
            ));
        }
        let (h_table, v_table) = if plane_index == 0 {
            (&tables[0], &tables[1])
        } else {
            (&tables[2], &tables[3])
        };
        let horizontal_params = uniform_buffer(
            &context.device,
            [
                sw,
                sh,
                source_stride,
                source_base,
                dw,
                sh,
                dw,
                scratch_base,
                0,
                h_table.coefficient_word_offset,
                0,
                0,
                0,
                byte_step,
                0,
                0,
            ],
        );
        let horizontal_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("FFmpeg Lanczos horizontal plane bindings"),
                layout: &runtime.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: source_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: h_table.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: scratch.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: horizontal_params.as_entire_binding(),
                    },
                ],
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("FFmpeg Lanczos horizontal plane"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&runtime.horizontal);
            pass.set_bind_group(0, &horizontal_group, &[]);
            pass.dispatch_workgroups(dw.div_ceil(8), sh.div_ceil(8), 1);
        }
        if retain_q15_planes {
            continue;
        }
        let vertical_params = uniform_buffer(
            &context.device,
            [
                dw,
                sh,
                dw,
                0,
                dw,
                dh,
                dest_stride,
                dest_base,
                0,
                v_table.coefficient_word_offset,
                0,
                0,
                1,
                0,
                0,
                0,
            ],
        );
        let vertical_group = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("FFmpeg Lanczos vertical plane bindings"),
                layout: &runtime.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: scratch.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: v_table.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: output.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: vertical_params.as_entire_binding(),
                    },
                ],
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("FFmpeg Lanczos vertical plane"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&runtime.vertical);
            pass.set_bind_group(0, &vertical_group, &[]);
            pass.dispatch_workgroups(dw.div_ceil(8), dh.div_ceil(8), 1);
        }
    }
    drop(runtime_guard);
    Ok(ScaledYuv420p {
        layout,
        bytes_as_words: output,
        _scratch: scratch,
        _tables: tables,
        packed_rgb_vertical_filters,
        _reservation: reservation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires FFmpeg 8.1.2 and host Metal; compares every scaled Y/U/V byte to libswscale"]
    fn native_yuv420p_lanczos_matches_ffmpeg_812_all_plane_bytes() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        use std::sync::mpsc;
        use std::time::Duration;

        fn ffmpeg_path() -> std::path::PathBuf {
            std::env::var_os("AFS_FFMPEG")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| "ffmpeg".into())
        }

        fn ffmpeg_version(path: &std::path::Path) -> String {
            let output = Command::new(path)
                .args(["-hide_banner", "-version"])
                .output()
                .expect("FFmpeg 8.1.2 must be installed for this native oracle");
            assert!(output.status.success());
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned()
        }

        fn plane_fixture(
            width: u32,
            height: u32,
            seed: u32,
        ) -> crate::gpu_media::DecodedVideoPlanes {
            let cw = width.div_ceil(2);
            let ch = height.div_ceil(2);
            let y_len = (width * height) as usize;
            let c_len = (cw * ch) as usize;
            let mut bytes = Vec::with_capacity(y_len + 2 * c_len);
            for y in 0..height {
                for x in 0..width {
                    // Includes constant fields, sharp borders, alternating
                    // signs around the ring, and nonrepeating interior detail.
                    bytes.push(match seed % 4 {
                        0 => 96,
                        1 => ((x * 37 + y * 19 + seed * 11) & 255) as u8,
                        2 => {
                            if (x + y) & 1 == 0 {
                                0
                            } else {
                                255
                            }
                        }
                        _ => {
                            if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
                                255
                            } else {
                                ((x * 13 + y * 29 + seed * 7) & 255) as u8
                            }
                        }
                    });
                }
            }
            for plane in 0..2u32 {
                for y in 0..ch {
                    for x in 0..cw {
                        bytes.push(
                            ((x * (31 + plane * 8)
                                + y * (17 + plane * 12)
                                + seed * 43
                                + plane * 91)
                                & 255) as u8,
                        );
                    }
                }
            }
            assert_eq!(bytes.len(), y_len + 2 * c_len);
            crate::gpu_media::DecodedVideoPlanes {
                width,
                height,
                y_stride: width,
                chroma_stride: cw,
                alpha_stride: 0,
                chroma_width: cw,
                chroma_height: ch,
                sample_bits: 8,
                msb_aligned: false,
                big_endian: false,
                subsample_x: 2,
                subsample_y: 2,
                interleaved_chroma: false,
                planar_rgb: false,
                legacy_fallback_chroma_upsampling: false,
                legacy_fallback_color_conversion: false,
                avfoundation_left_vertical_chroma_compat: false,
                uv_reversed: false,
                full_range: false,
                has_alpha: false,
                matrix: 1,
                chroma_location: 0,
                source_transfer: 0,
                source_primaries: 0,
                bytes: bytes.into(),
            }
        }

        fn reference(
            path: &std::path::Path,
            input: &[u8],
            sw: u32,
            sh: u32,
            dw: u32,
            dh: u32,
        ) -> Vec<u8> {
            let mut child = Command::new(path)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "yuv420p",
                    "-video_size",
                ])
                .arg(format!("{sw}x{sh}"))
                .args(["-i", "pipe:0", "-frames:v", "1", "-vf"])
                .arg(format!("scale={dw}:{dh}:flags=lanczos"))
                .args(["-pix_fmt", "yuv420p", "-f", "rawvideo", "pipe:1"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn FFmpeg raw-plane oracle");
            child.stdin.take().unwrap().write_all(input).unwrap();
            let output = child.wait_with_output().expect("wait for FFmpeg oracle");
            assert!(
                output.status.success(),
                "FFmpeg scaler failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            output.stdout
        }

        let ffmpeg = ffmpeg_path();
        let version = ffmpeg_version(&ffmpeg);
        assert!(
            version.contains("ffmpeg version 8.1.2"),
            "expected pinned FFmpeg 8.1.2, got {version}"
        );
        let context = crate::gpu_context::shared().expect("native GPU context");
        let cases = [
            (16, 12, 16, 12, 0), // identity path
            (7, 5, 10, 8, 1),    // odd source, even enlargement
            (31, 19, 12, 8, 2),  // signed ringing and edge folding
            (35, 23, 18, 10, 3), // nonintegral downscale with border detail
        ];

        for (sw, sh, dw, dh, seed) in cases {
            let decoded = plane_fixture(sw, sh, seed);
            let expected = reference(&ffmpeg, &decoded.bytes, sw, sh, dw, dh);
            let layout = yuv420p_scale_layout(sw, sh, dw, dh).unwrap();
            let expected_bytes = layout.total_words as usize;
            let lane_bytes = expected_bytes * 4;
            assert_eq!(
                expected.len(),
                expected_bytes,
                "FFmpeg output plane layout for {sw}x{sh} -> {dw}x{dh}"
            );
            // Storage buffers require four-byte-aligned initialization data.
            // Keep FFmpeg's exact tightly packed input unchanged and zero-pad
            // only the GPU allocation for odd YUV420P byte counts.
            let mut source_bytes = decoded.bytes.to_vec();
            source_bytes.resize(source_bytes.len().div_ceil(4) * 4, 0);
            let source = context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Native FFmpeg scaler test source bytes"),
                    contents: &source_bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                });
            let mut encoder =
                context
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("Native FFmpeg scaler parity test"),
                    });
            let scaled =
                encode_yuv420p_scale(&context, &decoded, &source, dw, dh, &|| false, &mut encoder)
                    .expect("GPU scaler dispatch setup");
            let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Native FFmpeg scaler output readback"),
                size: lane_bytes as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_buffer_to_buffer(
                &scaled.bytes_as_words,
                0,
                &readback,
                0,
                lane_bytes as u64,
            );
            let submission = context.queue.submit([encoder.finish()]);
            let (sender, receiver) = mpsc::channel();
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = sender.send(result);
                });
            context
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(Duration::from_secs(60)),
                })
                .expect("GPU scaler completion");
            receiver
                .recv_timeout(Duration::from_secs(2))
                .expect("GPU output mapping callback")
                .expect("GPU output map");
            let mapped = readback
                .slice(..)
                .get_mapped_range()
                .expect("mapped output bytes");
            let actual = mapped
                .chunks_exact(4)
                .map(|word| {
                    let code = u32::from_le_bytes(word.try_into().unwrap());
                    assert!(code <= 255, "GPU plane output code out of range: {code}");
                    code as u8
                })
                .collect::<Vec<_>>();
            let first_difference = actual.iter().zip(&expected).position(|(a, b)| a != b);
            eprintln!(
                "FFMPEG_YUV420P_SCALE case={sw}x{sh}->{dw}x{dh} seed={seed} first_difference={first_difference:?} actual_len={} expected_len={}",
                actual.len(),
                expected.len()
            );
            if let Some(index) = first_difference {
                eprintln!(
                    "first differing plane byte index={index} actual={} expected={}",
                    actual[index], expected[index]
                );
            }
            assert_eq!(
                actual, expected,
                "every Y/U/V byte for {sw}x{sh} -> {dw}x{dh}"
            );
            drop(mapped);
            readback.unmap();
        }
    }

    #[test]
    fn swscale_lanczos3_planes_shader_passes_naga_parse_and_validation() {
        for (label, source) in [
            ("YUV planes", SWSCALE_LANCZOS3_PLANES_WGSL),
            ("packed RGB frame conversion", PACKED_RGB_TO_FRAME_WGSL),
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source).unwrap_or_else(|error| {
                panic!(
                    "shot scaler {label} WGSL parse error: {}",
                    error.emit_to_string(source)
                )
            });
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("shot scaler {label} WGSL validation error: {error:?}"));
        }
    }

    #[test]
    fn lanczos_table_rejects_unbounded_dimensions_and_alignment() {
        assert_eq!(
            lanczos3_axis(8193, 32, 1 << 14, 2, 0, 0, 0).unwrap_err(),
            FilterError::InvalidDimensions
        );
        assert_eq!(
            lanczos3_axis(64, 8193, 1 << 14, 2, 0, 0, 0).unwrap_err(),
            FilterError::InvalidDimensions
        );
        assert_eq!(
            lanczos3_axis(64, 32, 1 << 14, 3, 0, 0, 0).unwrap_err(),
            FilterError::InvalidDimensions
        );
        assert_eq!(
            lanczos3_axis(64, 32, 1 << 14, 32, 0, 0, 0).unwrap_err(),
            FilterError::InvalidDimensions
        );
    }

    #[test]
    fn identity_is_single_tap_and_preserves_samples() {
        let filter = lanczos3_axis(64, 64, 1 << 14, 2, 0, 0, 0).unwrap();
        assert!(filter
            .rows
            .iter()
            .enumerate()
            .all(|(x, row)| { row.first == x as u32 && row.coefficients == [1 << 14] }));
    }

    #[test]
    fn packed_rgb_layout_retains_one_chroma_row_per_output_row() {
        let layout = yuv420p_packed_rgb_layout(2560, 1440, 1920, 1080).unwrap();
        assert_eq!(layout.target_chroma_width, 960);
        assert_eq!(layout.target_chroma_height, 1080);
        assert_eq!(layout.total_words, 1920 * 1080 * 2);
        let plane_layout = yuv420p_scale_layout(2560, 1440, 1920, 1080).unwrap();
        assert_eq!(plane_layout.target_chroma_height, 540);
    }

    #[test]
    fn packed_rgb_lookup_headroom_is_proven_for_signed_filter_overshoot() {
        let (_, coefficients) = crate::gpu_video_color_lut::ffmpeg_812_rgb24_709_limited_table();
        assert!(packed_rgb_luma_table_indices_safe(1 << 12, coefficients));
        assert!(packed_rgb_luma_table_indices_safe(2 << 12, coefficients));
        assert!(!packed_rgb_luma_table_indices_safe(4 << 12, coefficients));
        assert!(!packed_rgb_luma_table_indices_safe(40 << 12, coefficients));
        assert!(!packed_rgb_luma_table_indices_safe(i64::MAX, coefficients));
    }

    #[test]
    fn packed_rgb_uniform_words_match_wgsl_vec4_field_order() {
        let params = PackedRgbParams {
            source: [11, 12, 13, 14],
            destination: [21, 22, 23, 24],
            table: [31, 32, 33, 34],
            mode: [u32::MAX, 42, u32::MAX - 1, 44],
        }
        .words();
        assert_eq!(&params[0..4], &[11, 12, 13, 14]);
        assert_eq!(&params[4..8], &[21, 22, 23, 24]);
        assert_eq!(&params[8..12], &[31, 32, 33, 34]);
        assert_eq!(&params[12..16], &[u32::MAX, 42, u32::MAX - 1, 44]);
    }

    #[test]
    #[ignore = "requires FFmpeg 8.1.2 and host Metal; compares packed RGB24 output byte-for-byte"]
    fn native_packed_rgb24_lanczos_matches_ffmpeg_812_sharp_color_edges() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        use std::sync::mpsc;
        use std::time::Duration;

        let ffmpeg = std::env::var_os("AFS_FFMPEG")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "ffmpeg".into());
        let version = Command::new(&ffmpeg)
            .args(["-hide_banner", "-version"])
            .output()
            .expect("FFmpeg 8.1.2 must be installed for this native oracle");
        assert!(version.status.success());
        let version = String::from_utf8_lossy(&version.stdout);
        assert!(version.lines().next().unwrap_or_default().contains("8.1.2"));

        let (source_width, source_height) = (32u32, 24u32);
        let (target_width, target_height) = (24u32, 16u32);
        let chroma_width = source_width / 2;
        let chroma_height = source_height / 2;
        let mut input = Vec::with_capacity((source_width * source_height * 3 / 2) as usize);
        for y in 0..source_height {
            for x in 0..source_width {
                // A hard vertical luma edge, a second horizontal edge, and a
                // short alternating run exercise negative Lanczos lobes.
                let value = if x < 9 {
                    16
                } else if x < 22 {
                    if (x + y) % 5 == 0 {
                        235
                    } else {
                        219
                    }
                } else if y < 11 {
                    81
                } else {
                    16
                };
                input.push(value);
            }
        }
        for plane in 0..2u32 {
            for y in 0..chroma_height {
                for x in 0..chroma_width {
                    let value = match plane {
                        0 if x < 5 => 16,
                        0 if x >= 11 => 240,
                        0 => 90,
                        _ if y < 4 => 240,
                        _ if y >= 8 => 16,
                        _ => 166,
                    };
                    input.push(value);
                }
            }
        }

        let mut child = Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "yuv420p",
                "-video_size",
            ])
            .arg(format!("{source_width}x{source_height}"))
            .args([
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-chroma_sample_location",
                "left",
                "-i",
                "pipe:0",
                "-frames:v",
                "1",
                "-vf",
            ])
            .arg(format!(
                "scale={target_width}:{target_height}:flags=lanczos:in_color_matrix=bt709:out_color_matrix=bt709:in_range=tv:out_range=pc"
            ))
            .args([
                "-pix_fmt",
                "rgb24",
                "-frames:v",
                "1",
                "-f",
                "image2pipe",
                "-c:v",
                "png",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn FFmpeg packed RGB24 oracle");
        child.stdin.take().unwrap().write_all(&input).unwrap();
        let output = child
            .wait_with_output()
            .expect("wait for FFmpeg RGB24 oracle");
        assert!(
            output.status.success(),
            "FFmpeg packed RGB24 oracle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let expected = image::load_from_memory(&output.stdout)
            .expect("decode FFmpeg's lossless PNG oracle")
            .to_rgb8()
            .into_raw();
        assert_eq!(expected.len(), (target_width * target_height * 3) as usize);
        let mut yuv_child = Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-video_size"])
            .arg(format!("{source_width}x{source_height}"))
            .args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-chroma_sample_location", "left", "-i", "pipe:0", "-frames:v", "1", "-vf"])
            .arg(format!("scale={target_width}:{target_height}:flags=lanczos:in_color_matrix=bt709:out_color_matrix=bt709:in_range=tv:out_range=tv:out_chroma_loc=center,format=yuv422p"))
            .args(["-pix_fmt", "yuv422p", "-frames:v", "1", "-f", "rawvideo", "pipe:1"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().expect("spawn FFmpeg YUV422 stage oracle");
        yuv_child.stdin.take().unwrap().write_all(&input).unwrap();
        let yuv_output = yuv_child
            .wait_with_output()
            .expect("wait FFmpeg YUV422 stage oracle");
        assert!(
            yuv_output.status.success(),
            "FFmpeg YUV422 oracle failed: {}",
            String::from_utf8_lossy(&yuv_output.stderr)
        );
        let expected_yuv422 = yuv_output.stdout;
        let y_bytes = (target_width * target_height) as usize;
        let c_bytes = (target_width / 2 * target_height) as usize;
        assert_eq!(expected_yuv422.len(), y_bytes + 2 * c_bytes);

        let decoded = crate::gpu_media::DecodedVideoPlanes {
            width: source_width,
            height: source_height,
            y_stride: source_width,
            chroma_stride: chroma_width,
            alpha_stride: 0,
            chroma_width,
            chroma_height,
            sample_bits: 8,
            msb_aligned: false,
            big_endian: false,
            subsample_x: 2,
            subsample_y: 2,
            interleaved_chroma: false,
            planar_rgb: false,
            legacy_fallback_chroma_upsampling: false,
            legacy_fallback_color_conversion: false,
            avfoundation_left_vertical_chroma_compat: false,
            uv_reversed: false,
            full_range: false,
            has_alpha: false,
            matrix: 1,
            chroma_location: 1,
            source_transfer: 0,
            source_primaries: 0,
            bytes: input.clone().into(),
        };
        let context = crate::gpu_context::shared().expect("native GPU context");
        let mut padded_input = input;
        padded_input.resize(padded_input.len().div_ceil(4) * 4, 0);
        let source = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Native packed RGB24 source planes"),
                contents: &padded_input,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Native packed RGB24 FFmpeg parity"),
            });
        let mut scaled = encode_yuv420p_packed_rgb24(
            &context,
            &decoded,
            &source,
            target_width,
            target_height,
            &|| false,
            &mut encoder,
        )
        .expect("record packed RGB24 GPU scaler");
        let readback_bytes = u64::from(target_width) * u64::from(target_height) * 4;
        let trace_readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Test-only vertical YUV trace readback"),
            size: readback_bytes * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Native packed RGB24 byte oracle readback"),
            size: readback_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&scaled._packed_words, 0, &readback, 0, readback_bytes);
        encoder.copy_buffer_to_buffer(
            &scaled._vertical_trace,
            0,
            &trace_readback,
            0,
            readback_bytes * 4,
        );
        let submission = context.queue.submit([encoder.finish()]);
        scaled.track_submission(&submission);
        let (sender, receiver) = mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        let (trace_sender, trace_receiver) = mpsc::channel();
        trace_readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = trace_sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(60)),
            })
            .expect("packed RGB24 GPU completion");
        receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("packed RGB24 mapping callback")
            .expect("packed RGB24 mapping result");
        trace_receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("trace map callback")
            .expect("trace map result");
        let trace_mapped = trace_readback
            .slice(..)
            .get_mapped_range()
            .expect("mapped vertical YUV trace");
        let trace_words = trace_mapped
            .chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>();
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .expect("mapped RGB24 output");
        let mut actual = Vec::with_capacity(expected.len());
        for word in mapped.chunks_exact(4) {
            let pixel = u32::from_le_bytes(word.try_into().unwrap());
            assert_eq!(pixel >> 24, 255, "packed output alpha must remain opaque");
            actual.extend_from_slice(&[pixel as u8, (pixel >> 8) as u8, (pixel >> 16) as u8]);
        }
        let first_difference = actual.iter().zip(&expected).position(|(a, b)| a != b);
        let differing = actual.iter().zip(&expected).filter(|(a, b)| a != b).count();
        if let Some(index) = first_difference {
            let pixel = index / 3;
            let trace = &trace_words[pixel * 4..pixel * 4 + 4];
            let chroma_index = (pixel / target_width as usize) * (target_width / 2) as usize
                + (pixel % target_width as usize) / 2;
            let ff_y = expected_yuv422[pixel];
            let ff_u = expected_yuv422[y_bytes + chroma_index];
            let ff_v = expected_yuv422[y_bytes + c_bytes + chroma_index];
            eprintln!(
                "PACKED_RGB_STAGE pixel=({}, {}) gpu_signed_yuv={:?} gpu_clamped_yuv=[{}, {}, {}] ffmpeg_yuv422=[{ff_y}, {ff_u}, {ff_v}]",
                pixel % target_width as usize,
                pixel / target_width as usize,
                trace[..3]
                    .iter()
                    .map(|word| *word as i32)
                    .collect::<Vec<_>>(),
                trace[3] & 255,
                (trace[3] >> 8) & 255,
                (trace[3] >> 16) & 255
            );
        }
        eprintln!(
            "FFMPEG_PACKED_RGB24 case={source_width}x{source_height}->{target_width}x{target_height} first_difference={first_difference:?} differing_channels={differing}"
        );
        if let Some(index) = first_difference {
            eprintln!(
                "first differing RGB code at pixel=({}, {}) channel={} actual={} expected={}",
                (index / 3) as u32 % target_width,
                (index / 3) as u32 / target_width,
                index % 3,
                actual[index],
                expected[index]
            );
        }
        assert_eq!(
            actual, expected,
            "every packed RGB24 code must match FFmpeg"
        );
        drop(mapped);
        drop(trace_mapped);
        readback.unmap();
        trace_readback.unmap();
    }

    #[test]
    fn downscale_tables_are_bounded_and_normalized() {
        for (source, destination) in [(3840, 1920), (4001, 1920), (8192, 1920)] {
            let filter = lanczos3_axis(source, destination, 1 << 14, 2, 0, 0, 0).unwrap();
            assert_eq!(filter.rows.len(), destination as usize);
            assert!(filter.rows.iter().all(|row| {
                row.coefficients.len() <= 32
                    && row.first + row.coefficients.len() as u32 <= source
                    && row
                        .coefficients
                        .iter()
                        .map(|value| i32::from(*value))
                        .sum::<i32>()
                        == 1 << 14
            }));
        }
    }

    #[test]
    fn packed_filter_table_preserves_signed_i16_taps_and_offsets() {
        let filter = lanczos3_axis(64, 32, 1 << 14, 2, 0, 0, 0).unwrap();
        let packed = pack_filter_table(&filter).unwrap();
        assert_eq!(packed.headers_word_offset, 0);
        assert_eq!(
            packed.coefficients_word_offset as usize,
            filter.rows.len() * 3
        );
        for (row_index, row) in filter.rows.iter().enumerate() {
            let header = row_index * 3;
            assert_eq!(packed.words[header], row.first);
            assert_eq!(packed.words[header + 1], row.coefficients.len() as u32);
            let offset = packed.words[header + 2] as usize;
            for (tap, expected) in row.coefficients.iter().enumerate() {
                let packed_word =
                    packed.words[packed.coefficients_word_offset as usize + (offset + tap) / 2];
                let bits = (packed_word >> (((offset + tap) & 1) * 16)) as u16;
                assert_eq!(bits as i16, *expected);
            }
        }
    }

    #[test]
    fn yuv420p_layout_reuses_one_plane_scratch_and_bounds_oversize() {
        let layout = yuv420p_scale_layout(3840, 2160, 1920, 1080).unwrap();
        assert_eq!(
            (layout.target_chroma_width, layout.target_chroma_height),
            (960, 540)
        );
        assert_eq!(layout.target_u_words, 1920 * 1080);
        assert_eq!(layout.target_v_words, 1920 * 1080 + 960 * 540);
        assert_eq!(layout.total_words, 1920 * 1080 + 2 * 960 * 540);
        assert_eq!(layout.scratch_words, 1920 * 2160);
        assert!(yuv420p_scale_layout(3840, 2160, 1921, 1080).is_err());
        assert!(yuv420p_scale_layout(8193, 2160, 1920, 1080).is_err());
        let max = yuv420p_scale_layout(8192, 8192, 1920, 1920).unwrap();
        assert_eq!(u64::from(max.scratch_words) * 4, 1920 * 8192 * 4);
        assert!(u64::from(max.scratch_words) * 4 < 64 * 1024 * 1024);
    }
}
