/// Construct the 2048-byte limited-range Rec.709 RGB24 luma table used by
/// FFmpeg 8.1.2 `ff_yuv2rgb_c_init_tables`, the `case 24` branch. This is
/// scalar control data only; source pixels remain GPU-resident. Coefficients
/// and integer table offsets follow `libswscale/yuv2rgb.c` (n8.1.2), not a
/// floating matrix shortcut.
pub(crate) fn ffmpeg_812_rgb24_709_limited_table() -> ([u32; 512], [i32; 4]) {
    const HEADROOM: i64 = 512;
    const TABLE_SIZE: usize = 1024 + 2 * HEADROOM as usize;
    const TABLE_OFFSET: i64 = 326 + HEADROOM;
    let cy = ((1i64 << 16) * 255) / 219;
    let oy = 16i64 << 16;
    let mut yb = -(384i64 << 16) - HEADROOM * cy - oy;
    let mut table = [0u8; TABLE_SIZE];
    for entry in &mut table {
        let value = (yb + 0x8000) >> 16;
        *entry = value.clamp(0, 255) as u8;
        yb += cy;
    }
    // ff_yuv2rgb_coeffs[ITU-R Rec.709] = {117489, 138438, 13975, 34925};
    // The C initializer negates both green coefficients, then scales each
    // coefficient by cy using signed integer division truncating toward zero.
    let scale = |coefficient: i64| ((coefficient * (1 << 16)) + 0x8000) / cy;
    let coefficients = [
        scale(117_489),
        scale(138_438),
        scale(-13_975),
        scale(-34_925),
    ]
    .map(|value| i32::try_from(value).expect("bounded Rec.709 coefficient"));
    let words = std::array::from_fn(|word| {
        let offset = word * 4;
        u32::from(table[offset])
            | (u32::from(table[offset + 1]) << 8)
            | (u32::from(table[offset + 2]) << 16)
            | (u32::from(table[offset + 3]) << 24)
    });
    debug_assert_eq!(TABLE_OFFSET, 838);
    (words, coefficients)
}
