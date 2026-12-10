//! Checked host preflight and scalar oracle for the private Q53 horizontal-row cache candidate.
//! The runtime candidate builds rows and certifies pixels on the GPU; host routines here only
//! derive bounded descriptors and provide independent test expectations.
use crate::fullwide_turbulence::WideParams;

const MAX_CANVAS: u32 = 8192;
const ROWS_PER_OCTAVE: usize = 4;
const Q44_ONE: i128 = 1i128 << 44;
const ROUND_SHIFT: u32 = 18;
const CACHE_BYTES_PER_VALUE: u64 = 8;
const CACHE_ROW_TABLE_BYTES: u64 = 64;
const CACHE_WORKGROUP_SIZE: u64 = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Q53HorizontalCacheLayout {
    pub(crate) row_start: [i32; ROWS_PER_OCTAVE],
    pub(crate) row_count: [u32; ROWS_PER_OCTAVE],
    pub(crate) row_offset: [u32; ROWS_PER_OCTAVE],
    pub(crate) cache_value_count: u64,
    pub(crate) cache_bytes: u64,
    pub(crate) cache_workgroups: u32,
    pub(crate) reservation_bytes: u64,
}

impl Q53HorizontalCacheLayout {
    /// Each 16-byte row record is `(signed_start_bits, count, global_row_offset, octave)`.
    /// The cache shader uses this table to map a flattened `(x,row)` dispatch to a row/octave.
    pub(crate) fn row_table_words(self) -> [[u32; 4]; ROWS_PER_OCTAVE] {
        let mut out = [[0u32; 4]; ROWS_PER_OCTAVE];
        for (octave, row) in out.iter_mut().enumerate() {
            *row = [
                self.row_start[octave] as u32,
                self.row_count[octave],
                self.row_offset[octave],
                octave as u32,
            ];
        }
        out
    }

    /// Exact 64-byte little-endian uniform table consumed by the proposed cache
    /// shader. Signed starts are represented by their two's-complement bit pattern.
    pub(crate) fn row_table_bytes(self) -> [u8; CACHE_ROW_TABLE_BYTES as usize] {
        let mut bytes = [0u8; CACHE_ROW_TABLE_BYTES as usize];
        for (record_index, record) in self.row_table_words().into_iter().enumerate() {
            for (word_index, word) in record.into_iter().enumerate() {
                let offset = record_index * 16 + word_index * 4;
                bytes[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
            }
        }
        bytes
    }

    /// Checked flat cache slot for one horizontal value. The caller still validates the
    /// resulting range against the actual binding before making a bind group.
    #[cfg(test)]
    pub(crate) fn value_index(
        self,
        width: u32,
        octave: usize,
        x: u32,
        lattice_y: i32,
    ) -> Option<u64> {
        if octave >= ROWS_PER_OCTAVE || x >= width {
            return None;
        }
        let row = lattice_y.checked_sub(self.row_start[octave])?;
        if u32::try_from(row).ok()? >= self.row_count[octave] {
            return None;
        }
        u64::from(self.row_offset[octave])
            .checked_add(u64::try_from(row).ok()?)?
            .checked_mul(u64::from(width))?
            .checked_add(u64::from(x))
            .filter(|index| *index < self.cache_value_count)
    }
}

fn read_i64(bytes: &[u8; 64], word: usize) -> Option<i64> {
    let start = word.checked_mul(4)?;
    let end = start.checked_add(8)?;
    Some(i64::from_le_bytes(bytes.get(start..end)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8; 64], word: usize) -> Option<u32> {
    let start = word.checked_mul(4)?;
    let end = start.checked_add(4)?;
    Some(u32::from_le_bytes(bytes.get(start..end)?.try_into().ok()?))
}

fn round_signed_shift_ties_even(value: i128, shift: u32) -> Option<i128> {
    let divisor = 1i128.checked_shl(shift)?;
    let magnitude = value.checked_abs()?;
    let mut quotient = magnitude / divisor;
    let remainder = magnitude % divisor;
    let halfway = divisor / 2;
    if remainder > halfway || (remainder == halfway && quotient & 1 != 0) {
        quotient = quotient.checked_add(1)?;
    }
    Some(if value < 0 { -quotient } else { quotient })
}

/// Reconstructs the exact Q44 coordinate produced by `affine_q44` for identity rows.
/// It uses the already packed Q62 slope and Q44 intercept, with checked i128 intermediates.
fn q44_y_at(pixel_y: u32, slope_q62: i64, intercept_q44: i64) -> Option<i64> {
    if slope_q62 <= 0 {
        return None;
    }
    let product = i128::from(slope_q62).checked_mul(i128::from(pixel_y))?;
    let intercept = i128::from(intercept_q44).checked_shl(ROUND_SHIFT)?;
    let raw_q62 = product.checked_add(intercept)?;
    i64::try_from(round_signed_shift_ties_even(raw_q62, ROUND_SHIFT)?).ok()
}

fn floor_q44(value: i64) -> Option<i64> {
    i64::try_from(i128::from(value).div_euclid(Q44_ONE)).ok()
}

fn checked_axis_endpoints(
    last_pixel: u32,
    slope_q62: i64,
    intercept_q44: i64,
) -> Option<(i64, i64)> {
    let max_slope_q62 = 1i64 << 61;
    let max_coordinate_q44 = 1i64 << 59;
    if slope_q62 <= 0
        || slope_q62 > max_slope_q62
        || intercept_q44.checked_abs()? >= max_coordinate_q44
    {
        return None;
    }
    let first = q44_y_at(0, slope_q62, intercept_q44)?;
    let last = q44_y_at(last_pixel, slope_q62, intercept_q44)?;
    if first.checked_abs()? >= max_coordinate_q44 || last.checked_abs()? >= max_coordinate_q44 {
        return None;
    }
    Some((first, last))
}

/// Builds exact, per-octave lattice-row bounds without allocating any cache memory.
/// `packed_q53_uniform` is the 64-byte uniform produced by `prepare_q53_uniform`.
/// Every refusal occurs before a caller can allocate buffers or submit a command.
pub(crate) fn prepare_layout(
    params: WideParams,
    packed_q53_uniform: &[u8; 64],
    limits: &wgpu::Limits,
) -> Option<Q53HorizontalCacheLayout> {
    if params.width == 0
        || params.height == 0
        || params.width > MAX_CANVAS
        || params.height > MAX_CANVAS
        || params.octave_count != 4
        || params.flags != crate::fullwide_turbulence::WIDE_TRANSFORM_IDENTITY
        || read_u32(packed_q53_uniform, 0)? != params.width
        || read_u32(packed_q53_uniform, 1)? != params.height
    {
        return None;
    }
    let slope_x_q62 = read_i64(packed_q53_uniform, 6)?;
    let slope_y_q62 = read_i64(packed_q53_uniform, 8)?;
    // Q53 uniform words 10/12 are x/y intercepts respectively.
    let intercept_x_q44 = read_i64(packed_q53_uniform, 10)?;
    let intercept_y_q44 = read_i64(packed_q53_uniform, 12)?;
    let _x_endpoints =
        checked_axis_endpoints(params.width.checked_sub(1)?, slope_x_q62, intercept_x_q44)?;
    let (first, last) =
        checked_axis_endpoints(params.height.checked_sub(1)?, slope_y_q62, intercept_y_q44)?;
    let mut row_start = [0i32; ROWS_PER_OCTAVE];
    let mut row_count = [0u32; ROWS_PER_OCTAVE];
    let mut row_offset = [0u32; ROWS_PER_OCTAVE];
    let mut total_rows = 0u32;
    for octave in 0..ROWS_PER_OCTAVE {
        let shift = u32::try_from(octave).ok()?;
        let factor = 1i64.checked_shl(shift)?;
        let y0 = first.checked_mul(factor)?;
        let y1 = last.checked_mul(factor)?;
        let low = floor_q44(y0)?.min(floor_q44(y1)?);
        let high_floor = floor_q44(y0)?.max(floor_q44(y1)?);
        let high = high_floor.checked_add(1)?; // Include the vertical interpolation neighbor.
        let count = high.checked_sub(low)?.checked_add(1)?;
        let start_i32 = i32::try_from(low).ok()?;
        let count_u32 = u32::try_from(count).ok()?;
        let end_total = total_rows.checked_add(count_u32)?;
        row_start[octave] = start_i32;
        row_count[octave] = count_u32;
        row_offset[octave] = total_rows;
        total_rows = end_total;
    }
    let cache_value_count = u64::from(params.width).checked_mul(u64::from(total_rows))?;
    let cache_bytes = cache_value_count.checked_mul(CACHE_BYTES_PER_VALUE)?;
    let result_bytes = crate::q53_hybrid_runtime::q53_result_buffer_bytes(params, limits)?;
    let cache_workgroups = cache_value_count
        .checked_add(CACHE_WORKGROUP_SIZE - 1)?
        .checked_div(CACHE_WORKGROUP_SIZE)?;
    let cache_workgroups = u32::try_from(cache_workgroups).ok()?;

    // Validate every individual buffer/binding and dispatch dimension before reservation or
    // allocation. The cache table is a separate 64-byte uniform; current Q53 buffers remain.
    let storage_limit = limits.max_storage_buffer_binding_size;
    let buffer_limit = limits.max_buffer_size;
    let workgroup_limit = limits.max_compute_workgroups_per_dimension;
    if cache_bytes == 0
        || result_bytes == 0
        || cache_bytes > storage_limit
        || result_bytes > storage_limit
        || cache_bytes > buffer_limit
        || result_bytes > buffer_limit
        || cache_value_count > u64::from(u32::MAX)
        || cache_workgroups == 0
        || cache_workgroups > workgroup_limit
        || params.width.div_ceil(64) > workgroup_limit
        || params.height > workgroup_limit
        || limits.max_compute_workgroup_size_x < CACHE_WORKGROUP_SIZE as u32
        || limits.max_compute_invocations_per_workgroup < CACHE_WORKGROUP_SIZE as u32
        || limits.max_storage_buffers_per_shader_stage < 3
        || limits.max_uniform_buffers_per_shader_stage < 2
        // The cached layout reaches binding index 6. wgpu-core rejects an entry
        // when `binding >= max_bindings_per_bind_group`, so the limit must be > 6.
        || limits.max_bindings_per_bind_group < 7
        || limits.max_uniform_buffer_binding_size < CACHE_ROW_TABLE_BYTES
    {
        return None;
    }
    let reservation_bytes =
        crate::q53_hybrid_runtime::q53_transient_reservation_bytes(params, limits)?
            .checked_add(cache_bytes)?
            .checked_add(CACHE_ROW_TABLE_BYTES)?;
    Some(Q53HorizontalCacheLayout {
        row_start,
        row_count,
        row_offset,
        cache_value_count,
        cache_bytes,
        cache_workgroups,
        reservation_bytes,
    })
}

/// Adds the shared-pool admission check while still doing no allocation or submit.
/// The caller obtains `available_transient_bytes` from the context reservation ledger
/// and only selects the cache route if this returns `Some`.
pub(crate) fn prepare_layout_with_budget(
    params: WideParams,
    packed_q53_uniform: &[u8; 64],
    limits: &wgpu::Limits,
    available_transient_bytes: u64,
) -> Option<Q53HorizontalCacheLayout> {
    let layout = prepare_layout(params, packed_q53_uniform, limits)?;
    (layout.reservation_bytes <= available_transient_bytes).then_some(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    const Q53_ONE: u64 = 1u64 << 53;
    const HASH_C1: u64 = 0x9e37_79b9_7f4a_7c15;
    const HASH_C2: u64 = 0xbf58_476d_1ce4_e5b9;
    const HASH_C3: u64 = 0x94d0_49bb_1331_11eb;

    fn mul_q53(a: u64, b: u64) -> u64 {
        let product = u128::from(a) * u128::from(b);
        let mut quotient = product >> 53;
        let remainder = product & (u128::from(Q53_ONE) - 1);
        let halfway = u128::from(Q53_ONE / 2);
        if remainder > halfway || (remainder == halfway && quotient & 1 != 0) {
            quotient += 1;
        }
        u64::try_from(quotient).expect("Q53 product remains bounded")
    }

    fn smooth_q53(frac: u64) -> u64 {
        mul_q53(mul_q53(frac, frac), 3 * Q53_ONE - 2 * frac)
    }

    fn lerp_q53(a: u64, b: u64, t: u64) -> u64 {
        mul_q53(a, Q53_ONE - t) + mul_q53(b, t)
    }

    fn hash_word(ix: i32, iy: i32, seed: u64) -> u64 {
        let mut n = (ix as i64 as u64).wrapping_mul(HASH_C1)
            ^ (iy as i64 as u64).wrapping_mul(HASH_C2)
            ^ seed;
        n = (n ^ (n >> 30)).wrapping_mul(HASH_C2);
        n = (n ^ (n >> 27)).wrapping_mul(HASH_C3);
        (n ^ (n >> 31)) >> 11
    }

    fn frac_q44_q53(q: i64) -> u64 {
        let fraction = q.rem_euclid(i64::try_from(Q44_ONE).unwrap()) as u64;
        fraction << 9
    }

    fn direct_noise(x_q44: i64, y_q44: i64, seed: u64) -> u64 {
        let ix = i32::try_from(floor_q44(x_q44).unwrap()).unwrap();
        let iy = i32::try_from(floor_q44(y_q44).unwrap()).unwrap();
        let sx = smooth_q53(frac_q44_q53(x_q44));
        let sy = smooth_q53(frac_q44_q53(y_q44));
        let top = lerp_q53(hash_word(ix, iy, seed), hash_word(ix + 1, iy, seed), sx);
        let bottom = lerp_q53(
            hash_word(ix, iy + 1, seed),
            hash_word(ix + 1, iy + 1, seed),
            sx,
        );
        lerp_q53(top, bottom, sy)
    }

    fn build_horizontal_rows(
        layout: Q53HorizontalCacheLayout,
        width: u32,
        slope_x_q62: i64,
        intercept_x_q44: i64,
        seed: u64,
    ) -> Vec<u64> {
        let mut cache = vec![0u64; usize::try_from(layout.cache_value_count).unwrap()];
        for octave in 0..ROWS_PER_OCTAVE {
            let factor = 1i64 << octave;
            let octave_seed = seed.wrapping_add(octave as u64);
            for x in 0..width {
                let x_q44 = q44_y_at(x, slope_x_q62, intercept_x_q44).unwrap() * factor;
                let ix = i32::try_from(floor_q44(x_q44).unwrap()).unwrap();
                let sx = smooth_q53(frac_q44_q53(x_q44));
                for row in 0..layout.row_count[octave] {
                    let lattice_y = layout.row_start[octave] + i32::try_from(row).unwrap();
                    let index = layout
                        .value_index(width, octave, x, lattice_y)
                        .and_then(|index| usize::try_from(index).ok())
                        .unwrap();
                    cache[index] = lerp_q53(
                        hash_word(ix, lattice_y, octave_seed),
                        hash_word(ix + 1, lattice_y, octave_seed),
                        sx,
                    );
                }
            }
        }
        cache
    }

    fn cached_noise(
        layout: Q53HorizontalCacheLayout,
        cache: &[u64],
        width: u32,
        x: u32,
        octave: usize,
        y_q44: i64,
    ) -> u64 {
        let factor = 1i64 << octave;
        let y_q44 = y_q44 * factor;
        let iy = i32::try_from(floor_q44(y_q44).unwrap()).unwrap();
        let sy = smooth_q53(frac_q44_q53(y_q44));
        let row0 = layout
            .value_index(width, octave, x, iy)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| cache.get(index))
            .copied()
            .unwrap();
        let row1 = layout
            .value_index(width, octave, x, iy + 1)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| cache.get(index))
            .copied()
            .unwrap();
        lerp_q53(row0, row1, sy)
    }

    #[test]
    fn direct_and_materialized_horizontal_cache_match_every_small_fixture_pixel() {
        let width = 67u32;
        let height = 41u32;
        let slope = ((1.0f64 / 7.0) * ((1u64 << 62) as f64)).round_ties_even() as i64;
        let phase = -3.25f64;
        let intercept = (phase * ((1u64 << 44) as f64)).round_ties_even() as i64;
        let mut uniform = [0u8; 64];
        uniform[0..4].copy_from_slice(&width.to_le_bytes());
        uniform[4..8].copy_from_slice(&height.to_le_bytes());
        uniform[24..32].copy_from_slice(&slope.to_le_bytes());
        uniform[32..40].copy_from_slice(&slope.to_le_bytes());
        uniform[40..48].copy_from_slice(&intercept.to_le_bytes());
        let params = WideParams {
            width,
            height,
            octave_count: 4,
            flags: crate::fullwide_turbulence::WIDE_TRANSFORM_IDENTITY,
            amount: 0.0,
            pad: [0; 3],
            values: [[0u32; 4]; 18],
        };
        let limits = wgpu::Limits::downlevel_defaults();
        let layout = prepare_layout(params, &uniform, &limits).unwrap();
        let seed = 65_530u64;
        let cache = build_horizontal_rows(layout, width, slope, intercept, seed);
        for y in 0..height {
            let y_q44 = q44_y_at(y, slope, 0).unwrap();
            for x in 0..width {
                let x_q44 = q44_y_at(x, slope, intercept).unwrap();
                for octave in 0..ROWS_PER_OCTAVE {
                    let factor = 1i64 << octave;
                    assert_eq!(
                        direct_noise(
                            x_q44 * factor,
                            y_q44 * factor,
                            seed.wrapping_add(octave as u64),
                        ),
                        cached_noise(layout, &cache, width, x, octave, y_q44),
                        "pixel=({x},{y}) octave={octave}"
                    );
                }
            }
        }
    }

    #[test]
    fn packed_row_bounds_are_checked_before_cache_allocation() {
        let mut uniform = [0u8; 64];
        uniform[0..4].copy_from_slice(&3840u32.to_le_bytes());
        uniform[4..8].copy_from_slice(&2160u32.to_le_bytes());
        let slope = ((1.0f64 / 70.0) * ((1u64 << 62) as f64)).round_ties_even() as i64;
        uniform[24..32].copy_from_slice(&slope.to_le_bytes());
        uniform[32..40].copy_from_slice(&slope.to_le_bytes());
        let params = WideParams {
            width: 3840,
            height: 2160,
            octave_count: 4,
            flags: crate::fullwide_turbulence::WIDE_TRANSFORM_IDENTITY,
            amount: 0.0,
            pad: [0; 3],
            values: [[0u32; 4]; 18],
        };
        let limits = wgpu::Limits::downlevel_defaults();
        let layout = prepare_layout(params, &uniform, &limits).expect("UHD cache budget fits");
        assert_eq!(layout.row_count, [32, 63, 125, 248]);
        assert_eq!(layout.row_count.iter().sum::<u32>(), 468);
        assert_eq!(layout.cache_value_count, 1_797_120);
        assert_eq!(layout.cache_bytes, 14_376_960);
        assert_eq!(layout.row_offset, [0, 32, 95, 220]);
        assert_eq!(layout.cache_workgroups, 28_080);
        assert_eq!(
            layout.row_table_words()[3],
            [layout.row_start[3] as u32, 248, 220, 3]
        );
        let row_start_bits = layout.row_start[3] as u32;
        let mut expected_last_row = [0u8; 16];
        expected_last_row[0..4].copy_from_slice(&row_start_bits.to_le_bytes());
        expected_last_row[4..8].copy_from_slice(&248u32.to_le_bytes());
        expected_last_row[8..12].copy_from_slice(&220u32.to_le_bytes());
        expected_last_row[12..16].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(&layout.row_table_bytes()[48..64], &expected_last_row);
        assert!(layout.reservation_bytes > layout.cache_bytes);
        for octave in 0..4 {
            let start = layout.row_start[octave];
            let last = start + i32::try_from(layout.row_count[octave]).unwrap() - 1;
            assert!(layout.value_index(3840, octave, 0, start).is_some());
            assert!(layout.value_index(3840, octave, 3839, last).is_some());
            assert!(layout.value_index(3840, octave, 0, start - 1).is_none());
            assert!(layout.value_index(3840, octave, 0, last + 1).is_none());
        }
        let tiny = wgpu::Limits {
            max_storage_buffer_binding_size: 1024,
            max_buffer_size: 1024,
            ..limits
        };
        assert!(prepare_layout(params, &uniform, &tiny).is_none());
        let one_workgroup = wgpu::Limits {
            max_compute_workgroups_per_dimension: 1,
            ..limits
        };
        assert!(prepare_layout(params, &uniform, &one_workgroup).is_none());
        let small_workgroup = wgpu::Limits {
            max_compute_workgroup_size_x: 32,
            max_compute_invocations_per_workgroup: 32,
            ..limits
        };
        assert!(prepare_layout(params, &uniform, &small_workgroup).is_none());
        let too_few_bindings = wgpu::Limits {
            max_storage_buffers_per_shader_stage: 1,
            ..limits
        };
        assert!(prepare_layout(params, &uniform, &too_few_bindings).is_none());
        let too_few_uniforms = wgpu::Limits {
            max_uniform_buffers_per_shader_stage: 1,
            ..limits
        };
        assert!(prepare_layout(params, &uniform, &too_few_uniforms).is_none());
        for (maximum_binding_index, should_admit) in [(6, false), (7, true), (8, true)] {
            let boundary_limits = wgpu::Limits {
                max_bindings_per_bind_group: maximum_binding_index,
                ..limits
            };
            assert_eq!(
                prepare_layout(params, &uniform, &boundary_limits).is_some(),
                should_admit,
                "maximum binding index={maximum_binding_index}"
            );
        }
        let short_uniform_limit = wgpu::Limits {
            max_uniform_buffer_binding_size: 32,
            ..limits
        };
        assert!(prepare_layout(params, &uniform, &short_uniform_limit).is_none());
        assert!(prepare_layout_with_budget(
            params,
            &uniform,
            &limits,
            layout.reservation_bytes - 1
        )
        .is_none());
        assert_eq!(
            prepare_layout_with_budget(params, &uniform, &limits, layout.reservation_bytes),
            Some(layout)
        );

        let mut overflowing = uniform;
        overflowing[32..40].copy_from_slice(&i64::MAX.to_le_bytes());
        overflowing[48..56].copy_from_slice(&i64::MAX.to_le_bytes());
        assert!(prepare_layout(params, &overflowing, &limits).is_none());
        let mut invalid_x_axis = uniform;
        invalid_x_axis[24..32].copy_from_slice(&0i64.to_le_bytes());
        assert!(prepare_layout(params, &invalid_x_axis, &limits).is_none());
        let wrong_dimensions = WideParams {
            width: params.width + 1,
            ..params
        };
        assert!(prepare_layout(wrong_dimensions, &uniform, &limits).is_none());
    }

    #[test]
    fn affine_q44_endpoint_rounding_handles_negative_ties_and_checked_overflow() {
        assert_eq!(round_signed_shift_ties_even(5, 1), Some(2));
        assert_eq!(round_signed_shift_ties_even(7, 1), Some(4));
        assert_eq!(round_signed_shift_ties_even(-5, 1), Some(-2));
        assert_eq!(round_signed_shift_ties_even(-7, 1), Some(-4));
        assert_eq!(q44_y_at(0, 1 << 62, -(1 << 44)), Some(-(1 << 44)));
        assert_eq!(q44_y_at(u32::MAX, i64::MAX, 0), None);
    }
}
