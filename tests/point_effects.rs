use aetherflow_headless::{
    document::Time,
    effects::BALL_GRID_ID,
    effects::BASIC_3D_ID,
    effects::BEZIER_WARP_ID,
    effects::BUBBLES_ID,
    effects::CAMERA_LENS_BLUR_ID,
    effects::CARD_WIPE_ID,
    effects::CINEON_CONVERTER_ID,
    effects::COLORAMA_ID,
    effects::COLOR_GRADING_ID,
    effects::COLOR_KEY_ID,
    effects::COLOR_PROFILE_CONVERTER_ID,
    effects::CORNER_PIN_ID,
    effects::CURL_NOISE_ID,
    effects::DETAIL_UPSCALE_ID,
    effects::DUAL_LENS_WARP_ID,
    effects::EYEDROPPER_FILL_ID,
    effects::FRACTAL_ID,
    effects::GAUSSIAN_BLUR_LEGACY_ID,
    effects::KEY_CLEANER_ID,
    effects::LIGHT_SWEEP_ID,
    effects::LINE_REMOVAL_ID,
    effects::MATTE_CHOKER_ID,
    effects::NUMBERS_OVERLAY_ID,
    effects::ORGANIC_DISPLACEMENT_ID,
    effects::PAGE_CURL_ID,
    effects::PAINT_BEADS_ID,
    effects::PERSPECTIVE_PIN_ID,
    effects::PIXEL_SCATTER_ID,
    effects::RADIO_WAVES_ID,
    effects::SCREEN_KEY_ID,
    effects::SELECTIVE_COLOR_ID,
    effects::SOURCE_COMPOSITE_ID,
    effects::STARFIELD_ID,
    effects::SURFACE_FIBERS_ID,
    effects::SURFACE_SPOTLIGHT_ID,
    effects::TIMECODE_OVERLAY_ID,
    effects::TRANSFORM_EFFECT_ID,
    effects::VARIABLE_RADIAL_BLUR_ID,
    effects::VR_COLOR_GRADIENTS_ID,
    effects::VR_CONVERTER_ID,
    effects::VR_DIGITAL_GLITCH_ID,
    effects::WARP_ID,
    effects::WATER_RIPPLES_ID,
    effects::WAVE_WARP_ID,
    effects::WAVE_WORLD_ID,
    effects::WOVEN_THREADS_ID,
    effects::WRITE_ON_ID,
    effects::{
        default_effect, BLACK_WHITE_ID, BRIGHTNESS_CONTRAST_ID, POSTERIZE_ID, SHIFT_CHANNELS_ID,
        THRESHOLD_ID, TRITONE_ID, VIBRANCE_ID,
    },
    effects::{ADD_GRAIN_ID, REMOVE_GRAIN_ID},
    effects::{ADVANCED_LIGHTNING_ID, WARP_DISSOLVE_ID},
    effects::{ADVANCED_SPILL_SUPPRESSOR_ID, SPILL_SUPPRESSOR_ID},
    effects::{ARITHMETIC_ID, GAMMA_PEDESTAL_GAIN_ID, PHOTO_FILTER_ID, REMOVE_COLOR_MATTING_ID},
    effects::{AUTO_COLOR_ID, AUTO_CONTRAST_ID, AUTO_LEVELS_ID, EQUALIZE_ID},
    effects::{BEAM_ID, RIPPLE_ID},
    effects::{BEVEL_ALPHA_ID, BEVEL_EDGES_ID, RADIAL_SHADOW_ID},
    effects::{BILATERAL_BLUR_ID, SMART_BLUR_ID, TWIRL_LEGACY_ID},
    effects::{BLOCK_DISSOLVE_ID, GRID_WIPE_ID, IRIS_WIPE_ID, LINE_SWEEP_ID},
    effects::{BLOCK_REVEAL_ID, LUMINANCE_IMAGE_WIPE_ID},
    effects::{BROADCAST_COLORS_ID, CHANGE_COLOR_ID},
    effects::{BRUSH_STROKES_ID, CARTOON_ID},
    effects::{BULGE_ID, SPHERIZE_ID, TWIRL_ID},
    effects::{CELL_PATTERN_ID, LENS_FLARE_ID},
    effects::{CHANGE_TO_COLOR_ID, LEVELS_INDIVIDUAL_ID, OCIO_CDL_TRANSFORM_ID},
    effects::{CHANNEL_BLUR_ID, CROSS_BLUR_ID},
    effects::{CHANNEL_COMBINER_ID, DUST_SCRATCHES_ID, MEDIAN_ID, NOISE_ALPHA_ID},
    effects::{
        CHANNEL_OFFSET_ID, KALEIDOSCOPE_ID, LEAVE_COLOR_ID, RADIAL_BLUR_ID, VIDEO_LIMITER_ID,
    },
    effects::{CHANNEL_THRESHOLD_ID, COLOR_BALANCE_ID, FIND_EDGES_ID, NOISE_ID, RGB_THRESHOLD_ID},
    effects::{CHECKERBOARD_ID, CIRCLE_ID, GRID_ID},
    effects::{COLOR_BALANCE_HLS_ID, EMBOSS_ID, SOLID_COMPOSITE_ID},
    effects::{COLOR_DIFFERENCE_KEY_ID, COLOR_RANGE_ID},
    effects::{COLOR_EMBOSS_ID, SCATTER_ID, STROBE_LIGHT_ID, VIGNETTE_ID},
    effects::{COLOR_NEUTRALIZER_ID, SHADOW_HIGHLIGHT_ID},
    effects::{CONVOLUTION_KERNEL_ID, MOSAIC_ID, MULTI_TONE_TINT_ID, SIMPLE_CHOKER_ID},
    effects::{CYLINDER_WRAP_ID, SPHERE_WRAP_ID},
    effects::{DIRECTIONAL_SMEAR_ID, DUAL_SPLIT_WARP_ID, SPLIT_WARP_ID},
    effects::{ELLIPSE_ID, FOUR_COLOR_GRADIENT_ID},
    effects::{EXTRACT_ID, LINEAR_COLOR_KEY_ID},
    effects::{FAST_RADIAL_BLUR_ID, PULSED_RIPPLE_ID},
    effects::{FILM_BURN_ID, HEXAGONAL_TILES_ID, MEDIAN_LEGACY_ID},
    effects::{FLEXIBLE_BEND_ID, TWO_POINT_BEND_ID},
    effects::{GLASS_RELIEF_ID, PALETTE_MAP_ID, PLASTIC_SHADING_ID},
    effects::{GLASS_WIPE_ID, SERRATED_WIPE_ID, TWIST_WIPE_ID},
    effects::{HDR_COMPANDER_ID, HDR_HIGHLIGHT_COMPRESSION_ID, MIRROR_ID, OUT_OF_RANGE_DISPLAY_ID},
    effects::{LENS_DISTORTION_ID, SCALED_TILES_ID},
    effects::{LIGHT_RAYS_ID, RADIAL_LIGHT_BURST_ID},
    effects::{LIGHT_WIPE_ID, RADIAL_SCALE_WIPE_ID, SCALE_WIPE_ID},
    effects::{LINEAR_WIPE_ID, RADIAL_WIPE_ID, VENETIAN_BLINDS_ID},
    effects::{MAGNIFY_ID, OPTICS_COMPENSATION_ID, TILE_GRID_ID},
    effects::{MINIMAX_ID, UNSHARP_MASK_ID},
    effects::{NOISE_HLS_AUTO_ID, NOISE_HLS_ID},
    effects::{OFFSET_ID, POLAR_COORDINATES_ID},
    effects::{RAINFALL_ID, SNOWFALL_ID},
    effects::{REDUCE_INTERLACE_FLICKER_ID, SLANT_ID},
    effects::{REFINE_HARD_MATTE_ID, REFINE_SOFT_MATTE_ID},
    effects::{VR_BLUR_ID, VR_DENOISE_ID, VR_FRACTAL_NOISE_ID, VR_GLOW_ID},
    effects::{VR_CHROMATIC_ABERRATIONS_ID, VR_ROTATE_SPHERE_ID, VR_SHARPEN_ID},
    effects::{VR_PLANE_TO_SPHERE_ID, VR_SPHERE_TO_PLANE_ID},
    gpu_effects,
    gpu_frame::GpuFrame,
    render::{Image, ImageRole},
};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

#[test]
#[ignore = "requires native GPU; invoked by the GPU migration checks"]
fn native_point_effects_match_known_pixels_and_preserve_gpu_residency() {
    type PixelCase = (&'static str, &'static [(&'static str, f64)], [f32; 4]);
    let cases: [PixelCase; 268] = [
        (
            COLOR_BALANCE_ID,
            &[("midtonered", 50.)],
            [0.19659, 0.2, 0.4, 0.5],
        ),
        (
            CHANNEL_THRESHOLD_ID,
            &[("channel", 3.)],
            [0.2, 0.4, 0.8, 1.],
        ),
        (RGB_THRESHOLD_ID, &[], [0., 0., 0.5, 0.5]),
        (FIND_EDGES_ID, &[], [0.5, 0.5, 0.5, 0.5]),
        (ARITHMETIC_ID, &[("red", 51.0)], [0.2, 0.2, 0.4, 0.5]),
        (
            GAMMA_PEDESTAL_GAIN_ID,
            &[("red_pedestal", 0.25), ("red_gain", 0.75)],
            [0.175, 0.2, 0.4, 0.5],
        ),
        (
            REMOVE_COLOR_MATTING_ID,
            &[
                ("backgroundr", 0.2),
                ("backgroundg", 0.4),
                ("backgroundb", 0.8),
            ],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (REMOVE_COLOR_MATTING_ID, &[], [0.2, 0.4, 0.5, 0.5]),
        (
            PHOTO_FILTER_ID,
            &[
                ("filter", 20.0),
                ("colorr", 0.5),
                ("colorg", 0.5),
                ("colorb", 1.0),
                ("density", 100.0),
                ("preserve_luminosity", 0.0),
            ],
            [0.05, 0.1, 0.4, 0.5],
        ),
        (COLOR_EMBOSS_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (VIGNETTE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (SCATTER_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (STROBE_LIGHT_ID, &[], [0.5, 0.5, 0.5, 0.5]),
        (STROBE_LIGHT_ID, &[("mode", 1.)], [0.; 4]),
        (STROBE_LIGHT_ID, &[("period", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (
            CHANNEL_OFFSET_ID,
            &[("blue_phase", 180.)],
            [0.1, 0.2, 0.15, 0.5],
        ),
        (
            CHANNEL_OFFSET_ID,
            &[("blue_phase", 180.), ("overflow", 1.)],
            [0.1, 0.2, 0.35, 0.5],
        ),
        (
            LEAVE_COLOR_ID,
            &[("decolor", 100.)],
            [0.19318, 0.19318, 0.19318, 0.5],
        ),
        (
            LEAVE_COLOR_ID,
            &[("decolor", 100.), ("tolerance", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            VIDEO_LIMITER_ID,
            &[("clip_level", 0.), ("compression", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (RADIAL_BLUR_ID, &[("strength", 1000.)], [0.1, 0.2, 0.4, 0.5]),
        (
            KALEIDOSCOPE_ID,
            &[("mirroring", 3.), ("floating", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            MULTI_TONE_TINT_ID,
            &[("tones", 3.)],
            [0.275, 0.215, 0.14, 0.5],
        ),
        (
            CONVOLUTION_KERNEL_ID,
            &[("k5", -1.), ("absolute", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (MOSAIC_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (SIMPLE_CHOKER_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            SIMPLE_CHOKER_ID,
            &[("choke", 0.5)],
            [0.025, 0.05, 0.1, 0.125],
        ),
        (SIMPLE_CHOKER_ID, &[("view", 1.)], [0.5, 0.5, 0.5, 1.0]),
        (BLOCK_DISSOLVE_ID, &[("completion", 100.)], [0.; 4]),
        (GRID_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (LINE_SWEEP_ID, &[("completion", 100.)], [0.; 4]),
        (IRIS_WIPE_ID, &[("outer", 10.)], [0.; 4]),
        (CHANNEL_COMBINER_ID, &[], [0.25, 0.25, 0.25, 0.5]),
        (
            CHANNEL_COMBINER_ID,
            &[("from", 5.), ("to", 3.)],
            [0.4, 0.4, 0.4, 0.4],
        ),
        (NOISE_ALPHA_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            NOISE_ALPHA_ID,
            &[("strength", 100.), ("original_alpha", 2.)],
            [0.; 4],
        ),
        (MEDIAN_ID, &[("radius", 4.)], [0.1, 0.2, 0.4, 0.5]),
        (DUST_SCRATCHES_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (NOISE_HLS_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (NOISE_HLS_AUTO_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (NOISE_HLS_ID, &[("lightness", 1000.)], [0.5; 4]),
        (SCALE_WIPE_ID, &[("stretch", 10.)], [0.1, 0.2, 0.4, 0.5]),
        (RADIAL_SCALE_WIPE_ID, &[("completion", 50.)], [0.; 4]),
        (LIGHT_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (MIRROR_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (HDR_COMPANDER_ID, &[("gain", 2.)], [0.05, 0.1, 0.2, 0.5]),
        (
            HDR_HIGHLIGHT_COMPRESSION_ID,
            &[("strength", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (OUT_OF_RANGE_DISPLAY_ID, &[], [0.14, 0.14, 0.14, 0.5]),
        (OFFSET_ID, &[("shift_x", 0.75)], [0.1, 0.2, 0.4, 0.5]),
        (
            POLAR_COORDINATES_ID,
            &[("interpolation", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (TWIRL_ID, &[("angle", 90.)], [0.1, 0.2, 0.4, 0.5]),
        (SPHERIZE_ID, &[("radius", 20.)], [0.1, 0.2, 0.4, 0.5]),
        (BULGE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (CHECKERBOARD_ID, &[], [0.5; 4]),
        (GRID_ID, &[], [0.5; 4]),
        (GRID_ID, &[("invert", 1.)], [0.; 4]),
        (CIRCLE_ID, &[], [0.5; 4]),
        (CIRCLE_ID, &[("radius", 0.)], [0.; 4]),
        (FOUR_COLOR_GRADIENT_ID, &[], [0.25, 0.25, 0.25, 0.5]),
        (FOUR_COLOR_GRADIENT_ID, &[("opacity", 0.)], [0.; 4]),
        (ELLIPSE_ID, &[], [0.; 4]),
        (BEAM_ID, &[("length", 100.)], [1.; 4]),
        (BEAM_ID, &[("length", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (RIPPLE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (LENS_DISTORTION_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (LENS_DISTORTION_ID, &[("size", 0.)], [0.; 4]),
        (SCALED_TILES_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (LIGHT_SWEEP_ID, &[], [0.35, 0.45, 0.65, 0.5]),
        (LIGHT_SWEEP_ID, &[("reception", 2.)], [0.25; 4]),
        (
            MATTE_CHOKER_ID,
            &[("geometric_1", 0.), ("choke_1", 0.), ("gray_1", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            MATTE_CHOKER_ID,
            &[("geometric_1", 0.), ("choke_1", 127.)],
            [0.; 4],
        ),
        (BROADCAST_COLORS_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (BROADCAST_COLORS_ID, &[("method", 3.)], [0.; 4]),
        (
            CHANGE_COLOR_ID,
            &[("hue", 180.), ("keyr", 0.2), ("keyg", 0.4), ("keyb", 0.8)],
            [0.4, 0.3, 0.1, 0.5],
        ),
        (
            CHANGE_COLOR_ID,
            &[("view", 1.), ("invert", 1.)],
            [0.5, 0.5, 0.5, 0.5],
        ),
        (
            CHANGE_TO_COLOR_ID,
            &[
                ("fromr", 0.2),
                ("fromg", 0.4),
                ("fromb", 0.8),
                ("tor", 1.),
                ("tob", 0.),
                ("change", 3.),
            ],
            [0.5, 0., 0., 0.5],
        ),
        (
            CHANGE_TO_COLOR_ID,
            &[("matte", 1.), ("softness", 0.)],
            [0., 0., 0., 0.5],
        ),
        (LEVELS_INDIVIDUAL_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            LEVELS_INDIVIDUAL_ID,
            &[
                ("red_output_white", 2.),
                ("rgb_gamma", 2.),
                ("alpha_output_white", 0.5),
            ],
            [0.15811, 0.15811, 0.22361, 0.25],
        ),
        (
            OCIO_CDL_TRANSFORM_ID,
            &[("sloper", 2.), ("offsetg", 0.2), ("powerb", 2.)],
            [0.2, 0.3, 0.32, 0.5],
        ),
        (
            OCIO_CDL_TRANSFORM_ID,
            &[("saturation", 0.)],
            [0.19318, 0.19318, 0.19318, 0.5],
        ),
        (OPTICS_COMPENSATION_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            OPTICS_COMPENSATION_ID,
            &[("fov", 90.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            TILE_GRID_ID,
            &[("cut_tiles", 1.), ("rotation", 30.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (TILE_GRID_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (MAGNIFY_ID, &[("mode", 0.), ("size", 0.)], [0.; 4]),
        (
            MAGNIFY_ID,
            &[("mode", 0.), ("opacity", 50.)],
            [0.05, 0.1, 0.2, 0.25],
        ),
        (CORNER_PIN_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (CORNER_PIN_ID, &[("ur_x", 0.), ("lr_x", 0.)], [0.; 4]),
        (TRANSFORM_EFFECT_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            TRANSFORM_EFFECT_ID,
            &[("opacity", 50.)],
            [0.05, 0.1, 0.2, 0.25],
        ),
        (TRANSFORM_EFFECT_ID, &[("height", 0.)], [0.; 4]),
        (FAST_RADIAL_BLUR_ID, &[("amount", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (
            PULSED_RIPPLE_ID,
            &[("pulse_level", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (SLANT_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            SLANT_ID,
            &[
                ("height", 0.),
                ("set_color", 1.),
                ("fillg", 1.),
                ("fill_alpha", 30.),
            ],
            [0., 0.3, 0., 0.3],
        ),
        (REDUCE_INTERLACE_FLICKER_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            REDUCE_INTERLACE_FLICKER_ID,
            &[("softness", 8.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (BILATERAL_BLUR_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            BILATERAL_BLUR_ID,
            &[("colorize", 0.)],
            [0.19318, 0.19318, 0.19318, 0.5],
        ),
        (SMART_BLUR_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (SMART_BLUR_ID, &[("mode", 1.)], [0., 0., 0., 0.5]),
        (SMART_BLUR_ID, &[("mode", 2.)], [0.1, 0.2, 0.4, 0.5]),
        (TWIRL_LEGACY_ID, &[("angle", 120.)], [0.1, 0.2, 0.4, 0.5]),
        (CHANNEL_BLUR_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            CHANNEL_BLUR_ID,
            &[("red_blur", 2.), ("repeat_edge", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (CROSS_BLUR_ID, &[("repeat_edge", 1.)], [0.1, 0.2, 0.4, 0.5]),
        (
            CROSS_BLUR_ID,
            &[
                ("radius_x", 1.),
                ("radius_y", 0.),
                ("transfer", 1.),
                ("repeat_edge", 1.),
            ],
            [0.2, 0.4, 0.8, 1.],
        ),
        (COLOR_NEUTRALIZER_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            COLOR_NEUTRALIZER_ID,
            &[("view", 1.)],
            [0.25, 0.25, 0.25, 0.5],
        ),
        (SHADOW_HIGHLIGHT_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            SHADOW_HIGHLIGHT_ID,
            &[("shadow_amount", 100.), ("blend_original", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (DIRECTIONAL_SMEAR_ID, &[("reach", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (SPLIT_WARP_ID, &[], [0.; 4]),
        (SPLIT_WARP_ID, &[("split", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (DUAL_SPLIT_WARP_ID, &[("split_1", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (DUAL_SPLIT_WARP_ID, &[("split_2", 0.)], [0.; 4]),
        (FLEXIBLE_BEND_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            FLEXIBLE_BEND_ID,
            &[("amount", 200.), ("base_y", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (TWO_POINT_BEND_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            TWO_POINT_BEND_ID,
            &[("bend", 90.), ("start_y", 0.8)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (LENS_FLARE_ID, &[("brightness", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (
            LENS_FLARE_ID,
            &[("blend_original", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            CELL_PATTERN_ID,
            &[("contrast", 0.)],
            [0.25, 0.25, 0.25, 0.5],
        ),
        (
            CELL_PATTERN_ID,
            &[("disperse", 0.), ("offset_x", 0.5), ("offset_y", 0.5)],
            [0.0403806, 0.0403806, 0.0403806, 0.5],
        ),
        (LIGHT_RAYS_ID, &[("intensity", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (
            LIGHT_RAYS_ID,
            &[("intensity", 50.), ("transfer", 3.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (LIGHT_RAYS_ID, &[("intensity", 50.)], [0.2, 0.4, 0.8, 0.75]),
        (
            RADIAL_LIGHT_BURST_ID,
            &[("ray_length", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            RADIAL_LIGHT_BURST_ID,
            &[("intensity", 50.)],
            [0.05, 0.1, 0.2, 0.5],
        ),
        (
            DUAL_LENS_WARP_ID,
            &[("strength_1", 0.), ("strength_2", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            FRACTAL_ID,
            &[("m_x", 0.), ("m_y", 0.), ("palette", 3.)],
            [0.5, 0., 0., 0.5],
        ),
        (
            FRACTAL_ID,
            &[("m_x", 2.), ("m_y", 2.), ("palette", 3.)],
            [0.; 4],
        ),
        (
            FRACTAL_ID,
            &[("m_x", 2.), ("m_y", 2.), ("palette", 3.), ("overlay", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (WOVEN_THREADS_ID, &[("coverage", 0.)], [0.; 4]),
        (
            WOVEN_THREADS_ID,
            &[
                ("width", 1.),
                ("height", 1.),
                ("center_x", 0.),
                ("center_y", 0.),
                ("coverage", 100.),
                ("shadow", 0.),
                ("texture", 0.),
            ],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (PERSPECTIVE_PIN_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (PERSPECTIVE_PIN_ID, &[("expand_left", -100.)], [0.; 4]),
        (RADIO_WAVES_ID, &[], [0.5, 0.5, 0.5, 0.5]),
        (RADIO_WAVES_ID, &[("fade_in", 0.5)], [0.1, 0.2, 0.4, 0.5]),
        (EYEDROPPER_FILL_ID, &[], [0.2, 0.4, 0.8, 1.]),
        (
            EYEDROPPER_FILL_ID,
            &[("keep_alpha", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (EYEDROPPER_FILL_ID, &[("average", 2.)], [0.1, 0.2, 0.4, 1.]),
        (WAVE_WARP_ID, &[("height", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (
            WAVE_WARP_ID,
            &[("height", 10.), ("pinning", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (COLORAMA_ID, &[("phase_from", 9.)], [0.5, 0., 0., 0.5]),
        (
            COLORAMA_ID,
            &[("phase_from", 8.), ("palette", 4.), ("modify", 8.)],
            [0.25, 0., 0.4, 0.5],
        ),
        (
            COLORAMA_ID,
            &[("phase_from", 9.), ("palette", 8.), ("phase_shift", 60.)],
            [0.25, 0.25, 0., 0.5],
        ),
        (COLORAMA_ID, &[("match_mode", 1.)], [0.1, 0.2, 0.4, 0.5]),
        (SELECTIVE_COLOR_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            SELECTIVE_COLOR_ID,
            &[("blues_cyan", 50.), ("method", 1.)],
            [0., 0.2, 0.4, 0.5],
        ),
        (
            SELECTIVE_COLOR_ID,
            &[("blues_cyan", 50.)],
            [0.02, 0.2, 0.4, 0.5],
        ),
        (CAMERA_LENS_BLUR_ID, &[("radius", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (
            CAMERA_LENS_BLUR_ID,
            &[("repeat_edge", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            CAMERA_LENS_BLUR_ID,
            &[
                ("repeat_edge", 1.),
                ("gain", 25.),
                ("threshold", 0.),
                ("saturation", 0.),
            ],
            [0.5, 0.6, 0.8, 0.5],
        ),
        (
            VARIABLE_RADIAL_BLUR_ID,
            &[("amount", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            VARIABLE_RADIAL_BLUR_ID,
            &[("amount", 100.), ("type", 4.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (EXTRACT_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            EXTRACT_ID,
            &[
                ("channel", 1.),
                ("black_point", 61.),
                ("black_softness", 20.),
            ],
            [0.05, 0.1, 0.2, 0.25],
        ),
        (
            EXTRACT_ID,
            &[
                ("channel", 4.),
                ("white_point", 112.5),
                ("white_softness", 30.),
                ("invert", 1.),
            ],
            [0.05, 0.1, 0.2, 0.25],
        ),
        (
            LINEAR_COLOR_KEY_ID,
            &[("keyr", 0.2), ("keyg", 0.4), ("keyb", 0.8)],
            [0.; 4],
        ),
        (
            LINEAR_COLOR_KEY_ID,
            &[
                ("keyr", 0.2),
                ("keyg", 0.4),
                ("keyb", 0.8),
                ("operation", 1.),
                ("view", 2.),
            ],
            [0.5, 0.5, 0.5, 1.],
        ),
        (
            LINEAR_COLOR_KEY_ID,
            &[("operation", 1.), ("view", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (SPILL_SUPPRESSOR_ID, &[], [0.1, 0.2, 0.2, 0.5]),
        (
            SPILL_SUPPRESSOR_ID,
            &[("accuracy", 1.)],
            [0.18333333, 0.28333333, 0.23333333, 0.5],
        ),
        (
            ADVANCED_SPILL_SUPPRESSOR_ID,
            &[("keyg", 0.), ("keyb", 1.)],
            [0.1, 0.2, 0.175, 0.5],
        ),
        (
            ADVANCED_SPILL_SUPPRESSOR_ID,
            &[("method", 1.), ("tolerance", 1.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            COLOR_RANGE_ID,
            &[("space", 2.), ("max_a", 255.), ("min_b", 0.)],
            [0.; 4],
        ),
        (
            COLOR_RANGE_ID,
            &[("space", 2.), ("max_a", 92.), ("fuzziness", 20.)],
            [0.05, 0.1, 0.2, 0.25],
        ),
        (COLOR_DIFFERENCE_KEY_ID, &[], [0.06, 0.12, 0.24, 0.3]),
        (
            COLOR_DIFFERENCE_KEY_ID,
            &[("view", 1.)],
            [0.2, 0.2, 0.2, 1.],
        ),
        (
            COLOR_DIFFERENCE_KEY_ID,
            &[("view", 4.)],
            [0.3, 0.3, 0.3, 1.],
        ),
        (
            COLOR_DIFFERENCE_KEY_ID,
            &[("view", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (KEY_CLEANER_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            KEY_CLEANER_ID,
            &[("strength", 0.), ("contrast", 500.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (COLOR_KEY_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (COLOR_KEY_ID, &[("tolerance", 120.)], [0.; 4]),
        (SOURCE_COMPOSITE_ID, &[], [0.15, 0.3, 0.6, 0.75]),
        (
            SOURCE_COMPOSITE_ID,
            &[("composite", 15.)],
            [0.05, 0.1, 0.2, 0.25],
        ),
        (REFINE_SOFT_MATTE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            REFINE_SOFT_MATTE_ID,
            &[("radius", 0.), ("edge", 50.)],
            [0.13333333, 0.26666667, 0.533_333_3, 0.666_666_7],
        ),
        (REFINE_HARD_MATTE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            REFINE_HARD_MATTE_ID,
            &[("radius", 0.), ("edge", 50.)],
            [0.; 4],
        ),
        (LINE_REMOVAL_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (HEXAGONAL_TILES_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (FILM_BURN_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (FILM_BURN_ID, &[("burn", 100.)], [0.; 4]),
        (MEDIAN_LEGACY_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (CURL_NOISE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (AUTO_LEVELS_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (AUTO_CONTRAST_ID, &[], [0., 1. / 6., 0.5, 0.5]),
        (AUTO_COLOR_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (EQUALIZE_ID, &[("strength", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (SERRATED_WIPE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (SERRATED_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (TWIST_WIPE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (TWIST_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (GLASS_WIPE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (GLASS_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (BLOCK_REVEAL_ID, &[], [0.; 4]),
        (
            BLOCK_REVEAL_ID,
            &[("completion", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (LUMINANCE_IMAGE_WIPE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (LUMINANCE_IMAGE_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (
            CINEON_CONVERTER_ID,
            &[("conversion", 2.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            ADVANCED_LIGHTNING_ID,
            &[("core_opacity", 0.), ("glow_opacity", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (WARP_DISSOLVE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (WARP_DISSOLVE_ID, &[("completion", 100.)], [0.; 4]),
        (WARP_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            PAGE_CURL_ID,
            &[("mode", 1.), ("fold_x", 0.), ("fold_y", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            SURFACE_SPOTLIGHT_ID,
            &[("intensity", 0.)],
            [0.0, 0.0, 0.0, 0.5],
        ),
        (BASIC_3D_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (COLOR_GRADING_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (COLOR_GRADING_ID, &[("exposure", 1.0)], [0.2, 0.4, 0.8, 0.5]),
        (
            COLOR_GRADING_ID,
            &[("saturation", 0.0)],
            [0.19318, 0.19318, 0.19318, 0.5],
        ),
        (ADD_GRAIN_ID, &[("intensity", 0.0)], [0.1, 0.2, 0.4, 0.5]),
        (REMOVE_GRAIN_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (REMOVE_GRAIN_ID, &[("view", 2.0)], [0.0, 0.0, 0.0, 0.5]),
        (VR_BLUR_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (VR_DENOISE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (VR_GLOW_ID, &[("brightness", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (SURFACE_FIBERS_ID, &[("length", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (CARD_WIPE_ID, &[("completion", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (CARD_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (STARFIELD_ID, &[("original", 100.)], [0.1, 0.2, 0.4, 0.5]),
        (BUBBLES_ID, &[("density", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (
            WAVE_WORLD_ID,
            &[("first_strength", 0.)],
            [0.5, 0.5, 0.5, 1.0],
        ),
        (WATER_RIPPLES_ID, &[("rate", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (VR_CONVERTER_ID, &[("target", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (VR_PLANE_TO_SPHERE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (VR_SPHERE_TO_PLANE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (BALL_GRID_ID, &[("mix", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (PIXEL_SCATTER_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (
            PIXEL_SCATTER_ID,
            &[("scatter", 30.), ("spacing", 1.), ("original", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (RAINFALL_ID, &[("density", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (SNOWFALL_ID, &[("density", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (PALETTE_MAP_ID, &[("mix", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (GLASS_RELIEF_ID, &[("mix", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (PLASTIC_SHADING_ID, &[("mix", 0.)], [0.1, 0.2, 0.4, 0.5]),
        (
            VR_DIGITAL_GLITCH_ID,
            &[("amplitude", 0.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            VR_COLOR_GRADIENTS_ID,
            &[("point2_on", 0.), ("point3_on", 0.), ("point4_on", 0.)],
            [0.5, 0., 0., 0.5],
        ),
        (
            VR_FRACTAL_NOISE_ID,
            &[("contrast", 0.)],
            [0.25, 0.25, 0.25, 0.5],
        ),
        (BEVEL_ALPHA_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (BEVEL_EDGES_ID, &[("intensity", 0.0)], [0.1, 0.2, 0.4, 0.5]),
        (
            RADIAL_SHADOW_ID,
            &[("distance", 0.0), ("shadow_only", 1.0)],
            [0.0, 0.0, 0.0, 0.25],
        ),
        (CARTOON_ID, &[("render", 1.0)], [0.5, 0.5, 0.5, 0.5]),
        (
            CARTOON_ID,
            &[
                ("render", 0.0),
                ("shading_steps", 1.0),
                ("shading_smoothness", 0.0),
            ],
            [0.0, 0.0, 0.0, 0.5],
        ),
        (
            BRUSH_STROKES_ID,
            &[("density", 0.0), ("surface", 1.0)],
            [0.; 4],
        ),
        (
            BRUSH_STROKES_ID,
            &[("density", 0.0), ("surface", 2.0)],
            [1.; 4],
        ),
        (VR_ROTATE_SPHERE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (VR_SHARPEN_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (VR_CHROMATIC_ABERRATIONS_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (GAUSSIAN_BLUR_LEGACY_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (LINEAR_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (RADIAL_WIPE_ID, &[("completion", 100.)], [0.; 4]),
        (VENETIAN_BLINDS_ID, &[("completion", 100.)], [0.; 4]),
        (
            COLOR_BALANCE_HLS_ID,
            &[("saturation", -100.)],
            [0.25, 0.25, 0.25, 0.5],
        ),
        (EMBOSS_ID, &[], [0.25, 0.25, 0.25, 0.5]),
        (SOLID_COMPOSITE_ID, &[], [0.6, 0.7, 0.9, 1.]),
        (NOISE_ID, &[], [0.1, 0.2, 0.4, 0.5]),
        (POSTERIZE_ID, &[("level", 6.)], [0.1, 0.2, 0.4, 0.5]),
        (THRESHOLD_ID, &[("level", 128.)], [0., 0., 0., 0.5]),
        (THRESHOLD_ID, &[("level", 90.)], [0.5, 0.5, 0.5, 0.5]),
        (
            BRIGHTNESS_CONTRAST_ID,
            &[("brightness", 20.), ("use_legacy", 1.)],
            [0.2, 0.3, 0.5, 0.5],
        ),
        (
            VIBRANCE_ID,
            &[("saturation", -100.)],
            [0.25, 0.25, 0.25, 0.5],
        ),
        (BLACK_WHITE_ID, &[], [0.2, 0.2, 0.2, 0.5]),
        (
            TRITONE_ID,
            &[("blend_original", 100.)],
            [0.1, 0.2, 0.4, 0.5],
        ),
        (
            SHIFT_CHANNELS_ID,
            &[("red_from", 3.), ("blue_from", 1.)],
            [0.4, 0.2, 0.1, 0.5],
        ),
        (
            SHIFT_CHANNELS_ID,
            &[("alpha_from", 8.)],
            [0.2, 0.4, 0.8, 1.],
        ),
    ];
    let ids = [
        GAUSSIAN_BLUR_LEGACY_ID,
        WARP_ID,
        PAGE_CURL_ID,
        PALETTE_MAP_ID,
        GLASS_RELIEF_ID,
        PLASTIC_SHADING_ID,
        RAINFALL_ID,
        SNOWFALL_ID,
        WATER_RIPPLES_ID,
        WAVE_WORLD_ID,
        BUBBLES_ID,
        STARFIELD_ID,
        SURFACE_FIBERS_ID,
        CARD_WIPE_ID,
        CYLINDER_WRAP_ID,
        SPHERE_WRAP_ID,
        BEZIER_WARP_ID,
        ORGANIC_DISPLACEMENT_ID,
        DETAIL_UPSCALE_ID,
        COLOR_PROFILE_CONVERTER_ID,
        SCREEN_KEY_ID,
        TIMECODE_OVERLAY_ID,
        NUMBERS_OVERLAY_ID,
        WRITE_ON_ID,
        PAINT_BEADS_ID,
        PIXEL_SCATTER_ID,
        BALL_GRID_ID,
        SURFACE_SPOTLIGHT_ID,
        BASIC_3D_ID,
        COLOR_GRADING_ID,
        ADD_GRAIN_ID,
        REMOVE_GRAIN_ID,
        VR_BLUR_ID,
        VR_DENOISE_ID,
        VR_GLOW_ID,
        VR_FRACTAL_NOISE_ID,
        VR_COLOR_GRADIENTS_ID,
        VR_DIGITAL_GLITCH_ID,
        VR_PLANE_TO_SPHERE_ID,
        VR_SPHERE_TO_PLANE_ID,
        VR_CONVERTER_ID,
        BEVEL_ALPHA_ID,
        BEVEL_EDGES_ID,
        RADIAL_SHADOW_ID,
        CARTOON_ID,
        BRUSH_STROKES_ID,
        VR_ROTATE_SPHERE_ID,
        VR_SHARPEN_ID,
        VR_CHROMATIC_ABERRATIONS_ID,
        ADVANCED_LIGHTNING_ID,
        WARP_DISSOLVE_ID,
        CINEON_CONVERTER_ID,
        BLOCK_REVEAL_ID,
        LUMINANCE_IMAGE_WIPE_ID,
        SERRATED_WIPE_ID,
        TWIST_WIPE_ID,
        GLASS_WIPE_ID,
        AUTO_LEVELS_ID,
        AUTO_CONTRAST_ID,
        AUTO_COLOR_ID,
        EQUALIZE_ID,
        CURL_NOISE_ID,
        HEXAGONAL_TILES_ID,
        FILM_BURN_ID,
        MEDIAN_LEGACY_ID,
        LINE_REMOVAL_ID,
        REFINE_SOFT_MATTE_ID,
        REFINE_HARD_MATTE_ID,
        SOURCE_COMPOSITE_ID,
        COLOR_KEY_ID,
        KEY_CLEANER_ID,
        COLOR_RANGE_ID,
        COLOR_DIFFERENCE_KEY_ID,
        SPILL_SUPPRESSOR_ID,
        ADVANCED_SPILL_SUPPRESSOR_ID,
        EXTRACT_ID,
        LINEAR_COLOR_KEY_ID,
        VARIABLE_RADIAL_BLUR_ID,
        CAMERA_LENS_BLUR_ID,
        SELECTIVE_COLOR_ID,
        COLORAMA_ID,
        WAVE_WARP_ID,
        EYEDROPPER_FILL_ID,
        RADIO_WAVES_ID,
        PERSPECTIVE_PIN_ID,
        WOVEN_THREADS_ID,
        FRACTAL_ID,
        DUAL_LENS_WARP_ID,
        LIGHT_RAYS_ID,
        RADIAL_LIGHT_BURST_ID,
        LENS_FLARE_ID,
        CELL_PATTERN_ID,
        FLEXIBLE_BEND_ID,
        TWO_POINT_BEND_ID,
        DIRECTIONAL_SMEAR_ID,
        SPLIT_WARP_ID,
        DUAL_SPLIT_WARP_ID,
        COLOR_NEUTRALIZER_ID,
        SHADOW_HIGHLIGHT_ID,
        CHANNEL_BLUR_ID,
        CROSS_BLUR_ID,
        BILATERAL_BLUR_ID,
        SMART_BLUR_ID,
        TWIRL_LEGACY_ID,
        SLANT_ID,
        REDUCE_INTERLACE_FLICKER_ID,
        FAST_RADIAL_BLUR_ID,
        PULSED_RIPPLE_ID,
        TRANSFORM_EFFECT_ID,
        CORNER_PIN_ID,
        OPTICS_COMPENSATION_ID,
        TILE_GRID_ID,
        MAGNIFY_ID,
        CHANGE_TO_COLOR_ID,
        LEVELS_INDIVIDUAL_ID,
        OCIO_CDL_TRANSFORM_ID,
        BROADCAST_COLORS_ID,
        CHANGE_COLOR_ID,
        MATTE_CHOKER_ID,
        LIGHT_SWEEP_ID,
        LENS_DISTORTION_ID,
        SCALED_TILES_ID,
        BEAM_ID,
        RIPPLE_ID,
        FOUR_COLOR_GRADIENT_ID,
        ELLIPSE_ID,
        CHECKERBOARD_ID,
        GRID_ID,
        CIRCLE_ID,
        TWIRL_ID,
        SPHERIZE_ID,
        BULGE_ID,
        OFFSET_ID,
        POLAR_COORDINATES_ID,
        MIRROR_ID,
        HDR_COMPANDER_ID,
        HDR_HIGHLIGHT_COMPRESSION_ID,
        OUT_OF_RANGE_DISPLAY_ID,
        SCALE_WIPE_ID,
        RADIAL_SCALE_WIPE_ID,
        LIGHT_WIPE_ID,
        NOISE_HLS_ID,
        NOISE_HLS_AUTO_ID,
        CHANNEL_COMBINER_ID,
        NOISE_ALPHA_ID,
        MEDIAN_ID,
        DUST_SCRATCHES_ID,
        BLOCK_DISSOLVE_ID,
        IRIS_WIPE_ID,
        GRID_WIPE_ID,
        LINE_SWEEP_ID,
        MULTI_TONE_TINT_ID,
        CONVOLUTION_KERNEL_ID,
        MOSAIC_ID,
        SIMPLE_CHOKER_ID,
        CHANNEL_OFFSET_ID,
        LEAVE_COLOR_ID,
        VIDEO_LIMITER_ID,
        RADIAL_BLUR_ID,
        KALEIDOSCOPE_ID,
        UNSHARP_MASK_ID,
        MINIMAX_ID,
        COLOR_EMBOSS_ID,
        VIGNETTE_ID,
        SCATTER_ID,
        STROBE_LIGHT_ID,
        ARITHMETIC_ID,
        REMOVE_COLOR_MATTING_ID,
        GAMMA_PEDESTAL_GAIN_ID,
        PHOTO_FILTER_ID,
        LINEAR_WIPE_ID,
        RADIAL_WIPE_ID,
        VENETIAN_BLINDS_ID,
        COLOR_BALANCE_HLS_ID,
        EMBOSS_ID,
        SOLID_COMPOSITE_ID,
        COLOR_BALANCE_ID,
        CHANNEL_THRESHOLD_ID,
        RGB_THRESHOLD_ID,
        FIND_EDGES_ID,
        NOISE_ID,
        POSTERIZE_ID,
        THRESHOLD_ID,
        BRIGHTNESS_CONTRAST_ID,
        VIBRANCE_ID,
        BLACK_WHITE_ID,
        TRITONE_ID,
        SHIFT_CHANNELS_ID,
    ];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        width: 1,
        height: 1,
        role: ImageRole::Color,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.1, 0.2, 0.4, 0.5]],
    };
    let resident = GpuFrame::upload_image(&image, 32, true).unwrap();
    for (id, controls, expected) in cases {
        let mut effect = default_effect(id);
        for (name, value) in controls {
            if *name == "amount" {
                effect.amount = *value;
            } else {
                effect.params.insert((*name).to_owned(), *value);
            }
        }
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0), "{id}");
        let pixel = output.readback_image().unwrap().pixels[0];
        assert!(
            pixel
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-5),
            "{id} {controls:?}: {pixel:?} != {expected:?}"
        );
    }
    let source_pixel = image.pixels[0];
    let strip = Image {
        width: 4,
        height: 2,
        pixels: vec![source_pixel; 8],
        ..image
    };
    let resident = GpuFrame::upload_image(&strip, 32, true).unwrap();
    for (id, visible) in [
        (LINEAR_WIPE_ID, [false, false, true, true]),
        (RADIAL_WIPE_ID, [true, true, false, false]),
        (VENETIAN_BLINDS_ID, [true, false, true, false]),
    ] {
        let mut effect = default_effect(id);
        effect.params.insert("completion".to_owned(), 50.);
        if id == VENETIAN_BLINDS_ID {
            effect.params.insert("direction".to_owned(), 0.);
            effect.params.insert("width".to_owned(), 2.);
        }
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0), "{id}");
        let expected = visible.map(|keep| if keep { source_pixel } else { [0.; 4] });
        for row in output.readback_image().unwrap().pixels.chunks_exact(4) {
            assert_eq!(row, expected, "{id}");
        }
    }
    let vignette = default_effect(VIGNETTE_ID);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[vignette], true, 32, &|| false).unwrap();
    let pixels = output.readback_image().unwrap().pixels;
    let corner = pixels[0];
    let inward = pixels[1];
    // The 4 × 2 image has a half-diagonal of sqrt(5). The outer sample
    // is sqrt(2.5) from center. At a 60° angle of view, falloff is (6/7)².
    assert!((corner[2] - 0.4 * 0.5 * (1. + (6_f32 / 7.).powi(2))).abs() < 1e-5);
    assert!(corner[2] < inward[2]);
    assert_eq!(corner[3], 0.5);

    let later = Image {
        time: Time::new(1, 2).unwrap(),
        ..strip
    };
    let resident_later = GpuFrame::upload_image(&later, 32, true).unwrap();
    let strobe = default_effect(STROBE_LIGHT_ID);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident_later, &[strobe], true, 32, &|| false).unwrap();
    assert_eq!(output.readback_image().unwrap().pixels, later.pixels);

    let impulse = Image {
        width: 3,
        height: 1,
        pixels: vec![
            [0.25, 0.25, 0.25, 1.],
            [0.5, 0.5, 0.5, 1.],
            [0.25, 0.25, 0.25, 1.],
        ],
        ..later
    };
    let resident = GpuFrame::upload_image(&impulse, 32, true).unwrap();
    let mut minimax = default_effect(MINIMAX_ID);
    minimax.params.insert("radius".into(), 1.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[minimax], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    assert_eq!(
        output.readback_image().unwrap().pixels,
        vec![[0.5, 0.5, 0.5, 1.]; 3]
    );

    let mut unsharp = default_effect(UNSHARP_MASK_ID);
    unsharp.params.insert("strength".into(), 100.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[unsharp], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    // With a clamped 1D impulse, only the center weight of the normalized
    // sigma-1 Gaussian sees the brighter center at the center output pixel.
    let central_weight = 1.
        / (1.
            + 2. * (1..=3)
                .map(|i| (-0.5_f32 * (i * i) as f32).exp())
                .sum::<f32>());
    let center = output.readback_image().unwrap().pixels[1];
    assert!((center[0] - (0.75 - 0.25 * central_weight)).abs() < 1e-5);
    assert_eq!(center[3], 1.);

    let pattern = Image {
        width: 6,
        height: 4,
        time: Time::new(0, 1).unwrap(),
        role: ImageRole::Color,
        pixels: (0..24)
            .map(|i| [(i % 6) as f32 / 5., (i / 6) as f32 / 3., 0.2, 1.])
            .collect(),
    };
    let resident = GpuFrame::upload_image(&pattern, 32, true).unwrap();
    let mut radial = default_effect(RADIAL_BLUR_ID);
    radial
        .params
        .extend([("blur_type".into(), 1.), ("strength".into(), 100.)]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[radial], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    // The red ramp depends only on X. At the right edge, eight evenly
    // spaced zoom samples move along the ray through x=5. The upper four
    // clamp to the last texel, so the average is 0.9375.
    let pixels = output.readback_image().unwrap().pixels;
    assert!((pixels[5][0] - 0.9375).abs() < 1e-5);
    assert_eq!(pixels[5][3], 1.);

    let mut kaleidoscope = default_effect(KALEIDOSCOPE_ID);
    kaleidoscope.params.insert("mirroring".into(), 2.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[kaleidoscope], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = output.readback_image().unwrap().pixels;
    assert!(pixels[5]
        .iter()
        .zip(pixels[23])
        .all(|(a, b)| (a - b).abs() < 1e-5));

    let hdr = Image {
        width: 1,
        height: 1,
        pixels: vec![[1.5, 1.5, 1.5, 1.]],
        ..pattern
    };
    let resident = GpuFrame::upload_image(&hdr, 32, true).unwrap();
    let mut limiter = default_effect(VIDEO_LIMITER_ID);
    limiter
        .params
        .extend([("clip_level".into(), 4.), ("compression".into(), 0.)]);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[limiter], true, 32, &|| false).unwrap();
    assert_eq!(
        output.readback_image().unwrap().pixels,
        vec![[1.09, 1.09, 1.09, 1.]]
    );

    let row = Image {
        width: 4,
        height: 1,
        pixels: vec![
            [0., 0., 0., 1.],
            [0.2, 0.2, 0.2, 1.],
            [0.4, 0.4, 0.4, 1.],
            [0.6, 0.6, 0.6, 1.],
        ],
        time: Time::new(0, 1).unwrap(),
        role: ImageRole::Color,
    };
    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut mosaic = default_effect(MOSAIC_ID);
    mosaic.params.insert("horizontal".into(), 2.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[mosaic], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = output.readback_image().unwrap().pixels;
    for (pixel, expected) in pixels.iter().zip([0.1, 0.1, 0.5, 0.5]) {
        assert!((pixel[0] - expected).abs() < 1e-5);
        assert_eq!(pixel[3], 1.);
    }

    let mut sweep = default_effect(LINE_SWEEP_ID);
    sweep
        .params
        .extend([("completion".into(), 50.), ("slant".into(), 0.)]);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[sweep], true, 32, &|| false).unwrap();
    assert_eq!(
        output.readback_image().unwrap().pixels,
        [vec![[0.; 4]; 2], row.pixels[2..].to_vec()].concat()
    );

    let isolated = Image {
        width: 3,
        height: 1,
        pixels: vec![[0.; 4], [0.75, 0.25, 0.125, 1.], [0.; 4]],
        time: Time::new(0, 1).unwrap(),
        role: ImageRole::Color,
    };
    let resident = GpuFrame::upload_image(&isolated, 32, true).unwrap();
    let mut spread = default_effect(SIMPLE_CHOKER_ID);
    spread.params.insert("choke".into(), -1.);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[spread], true, 32, &|| false).unwrap();
    assert_eq!(
        output.readback_image().unwrap().pixels,
        vec![isolated.pixels[1]; 3]
    );

    for id in [MEDIAN_ID, DUST_SCRATCHES_ID] {
        let mut effect = default_effect(id);
        effect
            .params
            .extend([("radius".into(), 1.), ("alpha".into(), 1.)]);
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        assert_eq!(
            output.readback_image().unwrap().pixels,
            vec![[0.; 4]; 3],
            "{id}"
        );
    }

    let low_noise = Image {
        width: 2,
        height: 1,
        pixels: vec![[0.2, 0.2, 0.2, 0.5]; 2],
        time: Time::new(0, 1).unwrap(),
        role: ImageRole::Color,
    };
    let noise_result = |effect: &_, time: Time| {
        let image = Image {
            time,
            ..low_noise.clone()
        };
        let frame = GpuFrame::upload_image(&image, 32, true).unwrap();
        gpu_effects::apply_chain_frame(&frame, std::slice::from_ref(effect), true, 32, &|| false)
            .unwrap()
            .0
            .readback_image()
            .unwrap()
            .pixels
    };
    let mut automatic = default_effect(NOISE_HLS_AUTO_ID);
    automatic
        .params
        .extend([("lightness".into(), 20.), ("speed".into(), 1.)]);
    let start = Time::new(0, 1).unwrap();
    let later = Time::new(1, 1).unwrap();
    assert_ne!(
        noise_result(&automatic, start),
        noise_result(&automatic, later)
    );
    automatic.params.insert("speed".into(), 0.);
    assert_eq!(
        noise_result(&automatic, start),
        noise_result(&automatic, later)
    );
    let mut manual = default_effect(NOISE_HLS_ID);
    manual.params.insert("lightness".into(), 20.);
    assert_eq!(noise_result(&manual, start), noise_result(&manual, later));

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut stretch = default_effect(SCALE_WIPE_ID);
    stretch.params.insert("stretch".into(), 2.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[stretch], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = output.readback_image().unwrap().pixels;
    assert_eq!(&pixels[..2], &row.pixels[..2]);
    assert!((pixels[3][0] - 0.4).abs() < 1e-5);

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mirror = default_effect(MIRROR_ID);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[mirror], true, 32, &|| false).unwrap();
    assert_eq!(
        output.readback_image().unwrap().pixels,
        vec![row.pixels[0], row.pixels[1], row.pixels[1], row.pixels[0]]
    );

    let resident = GpuFrame::upload_image(&hdr, 32, true).unwrap();
    let mut compress = default_effect(HDR_COMPANDER_ID);
    compress
        .params
        .extend([("gain".into(), 4.), ("gamma".into(), 2.)]);
    let mut expand = compress.clone();
    expand.params.insert("mode".into(), 1.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[compress, expand], true, 32, &|| false)
            .unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let actual = output.readback_image().unwrap().pixels[0];
    assert!(actual
        .iter()
        .zip(hdr.pixels[0])
        .all(|(a, b)| (a - b).abs() < 1e-5));
    let show = default_effect(OUT_OF_RANGE_DISPLAY_ID);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[show], true, 32, &|| false).unwrap();
    assert_eq!(output.readback_image().unwrap().pixels[0], [1., 0., 0., 1.]);

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut offset = default_effect(OFFSET_ID);
    offset.params.insert("shift_x".into(), 0.625);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[offset], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let shifted = output.readback_image().unwrap().pixels;
    for (pixel, expected) in shifted.iter().zip([0.3, 0.1, 0.3, 0.5]) {
        assert!((pixel[0] - expected).abs() < 1e-5);
        assert_eq!(pixel[3], 1.);
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut spherize = default_effect(SPHERIZE_ID);
    spherize.params.insert("radius".into(), 2.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[spherize], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let actual = output.readback_image().unwrap().pixels;
    let left = 0.2_f32 * (1.5 - 2.0 * 0.75_f32.asin() / std::f32::consts::FRAC_PI_2);
    assert!((actual[0][0] - left).abs() < 1e-5);
    assert!((actual[3][0] - (0.6 - left)).abs() < 1e-5);

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut board = default_effect(CHECKERBOARD_ID);
    board.params.insert("width".into(), 2.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[board], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    assert_eq!(
        output.readback_image().unwrap().pixels,
        vec![[1.; 4], [1.; 4], [0.; 4], [0.; 4]]
    );

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let tiles = default_effect(SCALED_TILES_ID);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[tiles], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    for (pixel, expected) in output
        .readback_image()
        .unwrap()
        .pixels
        .iter()
        .zip([0.5, 0.1, 0.5, 0.1])
    {
        assert!((pixel[0] - expected).abs() < 1e-5);
        assert_eq!(pixel[3], 1.);
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let outer_delta = 2.0 * (1.5 * std::f32::consts::FRAC_PI_8).tan();
    let inner_delta = 2.0 * (0.5 * std::f32::consts::FRAC_PI_8).tan();
    for (id, params, expected) in [
        (
            OPTICS_COMPENSATION_ID,
            &[("fov", 90.)][..],
            [
                (1.5 - outer_delta) * 0.2,
                (1.5 - inner_delta) * 0.2,
                (1.5 + inner_delta) * 0.2,
                (1.5 + outer_delta) * 0.2,
            ],
        ),
        (
            TILE_GRID_ID,
            &[("scale_x", 200.), ("tile_size", 50.)][..],
            [0.05, 0.15, 0.45, 0.55],
        ),
        (MAGNIFY_ID, &[][..], [0.15, 0.25, 0.35, 0.45]),
    ] {
        let mut effect = default_effect(id);
        for (name, value) in params {
            effect.params.insert((*name).into(), *value);
        }
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        for (pixel, value) in output.readback_image().unwrap().pixels.iter().zip(expected) {
            assert!(
                (pixel[0] - value).abs() < 1e-5,
                "{id}: {pixel:?}, expected {value}"
            );
            assert_eq!(pixel[3], 1.);
        }
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut choker = default_effect(MATTE_CHOKER_ID);
    choker.params.extend([
        ("geometric_1".into(), 0.),
        ("choke_1".into(), 0.),
        ("gray_1".into(), 100.),
    ]);
    for (iterations, passes) in [(1., 5), (2., 8)] {
        choker.params.insert("iterations".into(), iterations);
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[choker.clone()], true, 32, &|| false)
                .unwrap();
        assert_eq!(report.effect_passes, passes);
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        assert_eq!(output.readback_image().unwrap().pixels, row.pixels);
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut pin = default_effect(CORNER_PIN_ID);
    pin.params.extend([
        ("ul_x".into(), 0.25),
        ("ur_x".into(), 1.25),
        ("ll_x".into(), 0.25),
        ("lr_x".into(), 1.25),
    ]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[pin], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    assert_eq!(
        output.readback_image().unwrap().pixels,
        vec![[0.; 4], row.pixels[0], row.pixels[1], row.pixels[2]]
    );

    let mut trapezoid = default_effect(CORNER_PIN_ID);
    trapezoid
        .params
        .extend([("ll_x".into(), 0.25), ("lr_x".into(), 0.75)]);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[trapezoid], true, 32, &|| false).unwrap();
    let pixels = output.readback_image().unwrap().pixels;
    assert!((pixels[1][0] - 1.0 / 6.0).abs() < 1e-5);
    assert!((pixels[2][0] - 13.0 / 30.0).abs() < 1e-5);

    let mut transform = default_effect(TRANSFORM_EFFECT_ID);
    transform
        .params
        .extend([("uniform".into(), 0.), ("width".into(), -100.)]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[transform], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    assert_eq!(
        output.readback_image().unwrap().pixels,
        row.pixels.iter().copied().rev().collect::<Vec<_>>()
    );

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    for (mode, expected) in [
        (0., [0.075, 0.225, 0.375, 0.525]),
        (1., [0.15, 0.25, 0.4, 0.6]),
        (2., [0., 0.2, 0.35, 0.45]),
    ] {
        let mut blur = default_effect(FAST_RADIAL_BLUR_ID);
        blur.amount = 100.;
        blur.params.insert("zoom".into(), mode);
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[blur], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        for (pixel, value) in output.readback_image().unwrap().pixels.iter().zip(expected) {
            assert!(
                (pixel[0] - value).abs() < 1e-5,
                "mode {mode}: {pixel:?}, expected {value}"
            );
        }
    }

    let mut pulse = default_effect(PULSED_RIPPLE_ID);
    pulse.params.insert("pulse_level".into(), 100.);
    let mut timed = row.clone();
    timed.time = Time::new(3, 8).unwrap();
    pulse.params.insert("center_x".into(), 0.125);
    let resident = GpuFrame::upload_image(&timed, 32, true).unwrap();
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[pulse], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    // The nearest noncentral sample is outside the pulse front at 0.75 px.
    assert_eq!(output.readback_image().unwrap().pixels, row.pixels);
    timed.time = Time::new(5, 8).unwrap();
    let resident = GpuFrame::upload_image(&timed, 32, true).unwrap();
    let mut pulse = default_effect(PULSED_RIPPLE_ID);
    pulse
        .params
        .extend([("pulse_level".into(), 100.), ("center_x".into(), 0.125)]);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[pulse], true, 32, &|| false).unwrap();
    let expected = 0.2 * (1.0 + std::f32::consts::FRAC_1_SQRT_2 * 0.875);
    assert!((output.readback_image().unwrap().pixels[1][0] - expected).abs() < 1e-5);

    let mut columns = row.clone();
    columns.width = 2;
    columns.height = 2;
    columns.pixels = vec![
        [0., 0., 0., 1.],
        [0.8, 0.8, 0.8, 1.],
        [0.2, 0.2, 0.2, 1.],
        [0.6, 0.6, 0.6, 1.],
    ];
    let resident = GpuFrame::upload_image(&columns, 32, true).unwrap();
    let mut flicker = default_effect(REDUCE_INTERLACE_FLICKER_ID);
    flicker.params.insert("softness".into(), 1.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[flicker], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let outer: f32 = (1..=3).map(|k| (-(k * k) as f32 / 2.).exp()).sum();
    let delta = 0.2 * outer / (1. + 2. * outer);
    for (pixel, value) in output.readback_image().unwrap().pixels.iter().zip([
        delta,
        0.8 - delta,
        0.2 - delta,
        0.6 + delta,
    ]) {
        assert!((pixel[0] - value).abs() < 1e-5);
        assert_eq!(pixel[3], 1.);
    }

    let edge = Image {
        width: 5,
        height: 1,
        pixels: [0., 0., 0.1, 0.9, 1.].map(|v| [v, v, v, 1.]).to_vec(),
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&edge, 32, true).unwrap();
    let mut smart = default_effect(SMART_BLUR_ID);
    smart
        .params
        .extend([("radius".into(), 1.), ("threshold".into(), 20.)]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[smart], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = output.readback_image().unwrap().pixels;
    assert!((pixels[2][0] - 0.075).abs() < 1e-5);
    assert!((pixels[3][0] - 0.925).abs() < 1e-5);

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut channel = default_effect(CHANNEL_BLUR_ID);
    channel
        .params
        .extend([("red_blur".into(), 1.), ("repeat_edge".into(), 1.)]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[channel], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = output.readback_image().unwrap().pixels;
    let red = 0.2 * (-2.0f32).exp() / (1.0 + (-2.0f32).exp() * 2.0);
    assert!((pixels[0][0] - red).abs() < 1e-5);
    assert_eq!(pixels[0][1..], row.pixels[0][1..]);

    let mut cross = default_effect(CROSS_BLUR_ID);
    cross.params.extend([
        ("radius_x".into(), 1.),
        ("radius_y".into(), 0.),
        ("repeat_edge".into(), 1.),
    ]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[cross], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = output.readback_image().unwrap().pixels;
    let expected_red = (6.0 * 0.2 + 3.0 * 0.4 + 0.6) / 54.0;
    assert!((pixels[0][0] - expected_red).abs() < 1e-5);
    assert!((pixels[3][0] - (0.6 - expected_red)).abs() < 1e-5);

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    for (id, controls, expected) in [
        (
            SHADOW_HIGHLIGHT_ID,
            &[("shadow_amount", 100.), ("color_correction", 0.)][..],
            0.344,
        ),
        (
            COLOR_NEUTRALIZER_ID,
            &[("shadow_balancer", 0.25)][..],
            0.362,
        ),
    ] {
        let mut effect = default_effect(id);
        for (name, value) in controls {
            effect.params.insert((*name).into(), *value);
        }
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        let pixel = output.readback_image().unwrap().pixels[1];
        assert!(
            (pixel[0] - expected).abs() < 1e-5,
            "{id}: {pixel:?}, expected {expected}"
        );
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut smear = default_effect(DIRECTIONAL_SMEAR_ID);
    smear.params.extend([
        ("from_x".into(), 0.125),
        ("to_x".into(), 0.875),
        ("reach".into(), 50.),
    ]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[smear], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    for (pixel, value) in output
        .readback_image()
        .unwrap()
        .pixels
        .iter()
        .zip([0.0, 0.1, 0.2, 0.3])
    {
        assert!((pixel[0] - value).abs() < 1e-5);
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut flex = default_effect(FLEXIBLE_BEND_ID);
    flex.amount = 200.;
    flex.params.insert("style".into(), 2.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[flex], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    for (pixel, value) in output
        .readback_image()
        .unwrap()
        .pixels
        .iter()
        .zip([0.0, 0.1, 0.3, 0.5])
    {
        assert!((pixel[0] - value).abs() < 1e-5);
    }

    let periodic = Image {
        width: 8,
        height: 1,
        pixels: vec![[0.8, 0.3, 0.1, 1.]; 8],
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&periodic, 32, true).unwrap();
    let mut cell = default_effect(CELL_PATTERN_ID);
    cell.params.extend([
        ("tiling".into(), 1.),
        ("cells_x".into(), 2.),
        ("size".into(), 2.),
        ("seed".into(), 928.),
    ]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[cell], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = output.readback_image().unwrap().pixels;
    assert_eq!(pixels[..4], pixels[4..]);
    assert!(pixels[..4].windows(2).any(|pair| pair[0] != pair[1]));

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut burst = default_effect(RADIAL_LIGHT_BURST_ID);
    burst.params.insert("ray_length".into(), 100.);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[burst], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    for (pixel, value) in output
        .readback_image()
        .unwrap()
        .pixels
        .iter()
        .zip([0.3, 0.3, 0.4, 0.6])
    {
        assert!((pixel[0] - value).abs() < 1e-5);
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut warp = default_effect(DUAL_LENS_WARP_ID);
    warp.params.extend([
        ("knot_1_x".into(), 0.125),
        ("strength_1".into(), 50.),
        ("strength_2".into(), 0.),
        ("falloff".into(), 1.),
        ("quality".into(), 0.),
    ]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[warp], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let radius = 17.0f32.sqrt() * 0.5;
    for (x, pixel) in output.readback_image().unwrap().pixels.iter().enumerate() {
        let d = x as f32;
        let expected = 0.2 * d * (1.0 - 0.5 * (1.0 - d / radius).max(0.0));
        assert!((pixel[0] - expected).abs() < 1e-5);
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    for (perspective, unstretch, expected) in [
        (0., 0., [0.0, 0.0, 0.2, 0.4]),
        (100., 0., [0.0, 0.0, 0.2, 0.4]),
        (100., 1., [0.2, 0.4, 0.6, 0.0]),
    ] {
        let mut pin = default_effect(PERSPECTIVE_PIN_ID);
        pin.params.extend([
            ("ul_x".into(), 0.25),
            ("ur_x".into(), 1.25),
            ("ll_x".into(), 0.25),
            ("lr_x".into(), 1.25),
            ("perspective".into(), perspective),
            ("unstretch".into(), unstretch),
        ]);
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[pin], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        for (pixel, value) in output.readback_image().unwrap().pixels.iter().zip(expected) {
            assert!((pixel[0] - value).abs() < 1e-5);
        }
    }

    let timed = Image {
        width: 9,
        height: 1,
        pixels: vec![[0., 0., 0., 1.]; 9],
        time: Time::new(1, 2).unwrap(),
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&timed, 32, true).unwrap();
    let mut waves = default_effect(RADIO_WAVES_ID);
    waves.params.extend([
        ("expansion".into(), 4.),
        ("start_width".into(), 1.),
        ("end_width".into(), 1.),
    ]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[waves], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    for (pixel, value) in output
        .readback_image()
        .unwrap()
        .pixels
        .iter()
        .zip([0., 0., 1., 0., 0., 0., 1., 0., 0.])
    {
        assert!((pixel[0] - value).abs() < 1e-5);
        assert_eq!(pixel[3], 1.);
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut dropper = default_effect(EYEDROPPER_FILL_ID);
    dropper
        .params
        .extend([("radius".into(), 1.), ("average".into(), 3.)]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[dropper], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    for pixel in output.readback_image().unwrap().pixels {
        assert!((pixel[0] - 0.4).abs() < 1e-5);
        assert_eq!(pixel[3], 1.);
    }

    for (time, speed, expected) in [
        (Time::new(0, 1).unwrap(), 0., [0., 0., 0.2, 0.4]),
        (Time::new(1, 2).unwrap(), 0., [0., 0., 0.2, 0.4]),
        (Time::new(1, 2).unwrap(), 1., [0.2, 0.4, 0.6, 0.]),
    ] {
        let image = Image {
            time,
            ..row.clone()
        };
        let resident = GpuFrame::upload_image(&image, 32, true).unwrap();
        let mut wave = default_effect(WAVE_WARP_ID);
        wave.params.extend([
            ("wave_type".into(), 1.),
            ("height".into(), 1.),
            ("direction".into(), 0.),
            ("phase".into(), 90.),
            ("speed".into(), speed),
        ]);
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[wave], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        for (pixel, value) in output.readback_image().unwrap().pixels.iter().zip(expected) {
            assert!((pixel[0] - value).abs() < 1e-5);
        }
    }

    let resident = GpuFrame::upload_image(&row, 32, true).unwrap();
    let mut variable = default_effect(VARIABLE_RADIAL_BLUR_ID);
    variable.amount = 100.;
    variable
        .params
        .extend([("quality".into(), 100.), ("type".into(), 0.)]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[variable], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    for (pixel, value) in output
        .readback_image()
        .unwrap()
        .pixels
        .iter()
        .zip([0.075, 0.2, 0.4, 0.525])
    {
        assert!((pixel[0] - value).abs() < 1e-5);
    }

    let image = Image {
        pixels: vec![[0.3, 0.15, 0., 0.75]; 4],
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut clean = default_effect(KEY_CLEANER_ID);
    clean
        .params
        .extend([("radius".into(), 0.), ("contrast".into(), 200.)]);
    let (output, report) =
        gpu_effects::apply_chain_frame(&resident, &[clean], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = output.readback_image().unwrap().pixels;
    for (actual, expected) in pixels[0].iter().zip([0.4, 0.2, 0., 1.]) {
        assert!((actual - expected).abs() < 1e-5);
    }

    let strip = Image {
        width: 5,
        pixels: vec![
            [1., 0., 0., 1.],
            [1., 0., 0., 1.],
            [0., 0., 1., 1.],
            [1., 0., 0., 1.],
            [1., 0., 0., 1.],
        ],
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&strip, 32, true).unwrap();
    for (thin, passes, expected) in [(0., 2, [1., 1., 0., 1., 1.]), (1., 4, [1., 0., 0., 0., 1.])] {
        let mut key = default_effect(COLOR_KEY_ID);
        key.params.insert("thin".into(), thin);
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[key], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        assert_eq!(report.effect_passes, passes);
        for (px, alpha) in output.readback_image().unwrap().pixels.iter().zip(expected) {
            assert_eq!(px[3], alpha);
        }
    }

    let source = Image {
        width: 1,
        height: 1,
        pixels: vec![[0.5, 0., 0., 0.5]],
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&source, 32, true).unwrap();
    let mut shift = default_effect(SHIFT_CHANNELS_ID);
    shift.params.insert("red_from".into(), 3.);
    shift.params.insert("blue_from".into(), 1.);
    for (composite, opacity, rgb_only, expected) in [
        (0., 100., 0., [0.5, 0., 0.25, 0.75]),
        (1., 100., 0., [0.25, 0., 0.5, 0.75]),
        (0., 50., 0., [0.25, 0., 0.375, 0.625]),
        (0., 100., 1., [1. / 3., 0., 1. / 6., 0.5]),
    ] {
        let mut combine = default_effect(SOURCE_COMPOSITE_ID);
        combine.params.insert("composite".into(), composite);
        combine.params.insert("opacity".into(), opacity);
        combine.params.insert("rgb_only".into(), rgb_only);
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[shift.clone(), combine], true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!(
            (
                report.upload_bytes,
                report.readback_bytes,
                report.effect_passes
            ),
            (0, 0, 2)
        );
        for (value, want) in output.readback_image().unwrap().pixels[0]
            .into_iter()
            .zip(expected)
        {
            assert!(
                (value - want).abs() < 1e-5,
                "unexpected Source Composite pixel for {composite}: {value} vs {want}"
            );
        }
    }

    let edge = Image {
        width: 3,
        height: 1,
        pixels: vec![[0.0; 4], [1.0, 0.0, 0.0, 1.0], [0.0; 4]],
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&edge, 32, true).unwrap();
    let mut soft = default_effect(REFINE_SOFT_MATTE_ID);
    soft.params.insert("radius".into(), 4.0);
    soft.params.insert("smooth".into(), 50.0);
    soft.params.insert("feather".into(), 0.0);
    let (refined, report) =
        gpu_effects::apply_chain_frame(&resident, &[soft], true, 32, &|| false).unwrap();
    assert_eq!(
        (
            report.upload_bytes,
            report.readback_bytes,
            report.effect_passes
        ),
        (0, 0, 2)
    );
    let refined = refined.readback_image().unwrap();
    assert!((refined.pixels[0][3] - 0.2420362).abs() < 1e-5);
    assert!((refined.pixels[1][3] - 0.3990503).abs() < 1e-5);
    assert!((refined.pixels[0][0] - refined.pixels[0][3]).abs() < 1e-6);
    for (left, right) in refined.pixels[0].into_iter().zip(refined.pixels[2]) {
        assert!((left - right).abs() < 1e-6);
    }

    let wire = Image {
        width: 7,
        height: 7,
        pixels: (0..49)
            .map(|index| {
                if index % 7 == 3 {
                    [0., 0., 0., 1.]
                } else {
                    [0.5, 0.5, 0.5, 1.]
                }
            })
            .collect(),
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&wire, 32, true).unwrap();
    for style in 0..3 {
        let mut remove = default_effect(LINE_REMOVAL_ID);
        for (key, value) in [
            ("a_x", 0.5),
            ("a_y", 2.5 / 7.),
            ("b_x", 0.5),
            ("b_y", 4.5 / 7.),
            ("thickness", 2.),
            ("style", f64::from(style)),
        ] {
            remove.params.insert(key.into(), value);
        }
        let repaired = gpu_effects::apply_chain_frame(&resident, &[remove], true, 32, &|| false)
            .unwrap()
            .0
            .readback_image()
            .unwrap();
        assert_eq!(repaired.pixels[24], [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(repaired.pixels[3], wire.pixels[3]);
    }

    let samples = Image {
        width: 3,
        height: 3,
        pixels: vec![
            [0., 0., 0., 1.],
            [1., 1., 1., 1.],
            [0., 0., 0., 1.],
            [1., 1., 1., 1.],
            [1., 1., 1., 1.],
            [1., 1., 1., 1.],
            [0., 0., 0., 1.],
            [0., 0., 0., 1.],
            [0., 0., 0., 1.],
        ],
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&samples, 32, true).unwrap();
    let median = gpu_effects::apply_chain_frame(
        &resident,
        &[default_effect(MEDIAN_LEGACY_ID)],
        true,
        32,
        &|| false,
    )
    .unwrap()
    .0
    .readback_image()
    .unwrap();
    assert_eq!(median.pixels[4], [0., 0., 0., 1.]);

    let gradient = Image {
        width: 21,
        height: 11,
        pixels: (0..231)
            .map(|index| {
                let value = (index % 21) as f32 / 20.0;
                [value, 0., 0., 1.]
            })
            .collect(),
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&gradient, 32, true).unwrap();
    let mut tiles = default_effect(HEXAGONAL_TILES_ID);
    tiles.params.insert("radius".into(), 4.0 / 3.0f64.sqrt());
    let tiled = gpu_effects::apply_chain_frame(&resident, &[tiles.clone()], true, 32, &|| false)
        .unwrap()
        .0
        .readback_image()
        .unwrap();
    for index in [5 * 21 + 6, 5 * 21 + 10, 5 * 21 + 14] {
        assert!((tiled.pixels[index][0] - 0.5).abs() < 1e-5);
    }
    tiles.params.insert("smearing".into(), 100.0);
    let smeared = gpu_effects::apply_chain_frame(&resident, &[tiles], true, 32, &|| false)
        .unwrap()
        .0
        .readback_image()
        .unwrap();
    assert_eq!(smeared.pixels, gradient.pixels);

    let mut burn = default_effect(FILM_BURN_ID);
    burn.params.insert("burn".into(), 50.0);
    let frame_at = |time| {
        let input = Image {
            time: Time::new(time, 1).unwrap(),
            ..gradient.clone()
        };
        let resident = GpuFrame::upload_image(&input, 32, true).unwrap();
        gpu_effects::apply_chain_frame(&resident, &[burn.clone()], true, 32, &|| false)
            .unwrap()
            .0
            .readback_image()
            .unwrap()
    };
    let burned = frame_at(0);
    assert!(burned.pixels.iter().any(|p| p[3] < 0.01));
    assert!(burned.pixels.iter().any(|p| p[3] > 0.99));
    assert_eq!(burned.pixels, frame_at(1).pixels);

    let mut curl = default_effect(CURL_NOISE_ID);
    curl.params.insert("scale".into(), 6.0);
    let resident = GpuFrame::upload_image(&gradient, 32, true).unwrap();
    let (warped, report) =
        gpu_effects::apply_chain_frame(&resident, &[curl.clone()], true, 32, &|| false).unwrap();
    assert_eq!(
        (
            report.upload_bytes,
            report.readback_bytes,
            report.effect_passes
        ),
        (0, 0, 2)
    );
    let warped = warped.readback_image().unwrap();
    assert!(warped
        .pixels
        .iter()
        .zip(&gradient.pixels)
        .any(|(a, b)| (a[0] - b[0]).abs() > 0.1));
    curl.params.insert("view".into(), 1.0);
    let (field, report) =
        gpu_effects::apply_chain_frame(&resident, &[curl], true, 32, &|| false).unwrap();
    assert_eq!(report.effect_passes, 1);
    let field = field.readback_image().unwrap();
    assert!(field.pixels.iter().all(|p| p[2] == 0.5 && p[3] == 1.0));
    assert!(field.pixels.iter().any(|p| (p[0] - 0.5).abs() > 0.02));

    let source = Image {
        width: 4,
        height: 1,
        pixels: vec![
            [51. / 255., 51. / 255., 51. / 255., 1.],
            [102. / 255., 102. / 255., 102. / 255., 1.],
            [153. / 255., 153. / 255., 153. / 255., 1.],
            [0.; 4],
        ],
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&source, 32, true).unwrap();
    for id in [AUTO_LEVELS_ID, AUTO_CONTRAST_ID, AUTO_COLOR_ID, EQUALIZE_ID] {
        let effect = default_effect(id);
        let (output, report) =
            gpu_effects::apply_chain_frame(&resident, &[effect], true, 32, &|| false).unwrap();
        assert_eq!(
            (
                report.upload_bytes,
                report.readback_bytes,
                report.effect_passes
            ),
            (0, 0, 3)
        );
        let pixels = output.readback_image().unwrap().pixels;
        let expected = if id == EQUALIZE_ID {
            [1. / 3., 2. / 3., 1.0]
        } else {
            [0., 0.5, 1.]
        };
        for (pixel, want) in pixels[..3].iter().zip(expected) {
            for value in &pixel[..3] {
                assert!((*value - want).abs() < 1e-5, "{id}: {pixel:?} vs {want}");
            }
            assert_eq!(pixel[3], 1.0);
        }
        assert_eq!(pixels[3], [0.; 4]);
    }

    let input = GpuFrame::upload_image(&gradient, 32, true).unwrap();
    let mut twist = default_effect(TWIST_WIPE_ID);
    for (key, value) in [
        ("completion", 100.),
        ("axis", 90.),
        ("shading", 0.),
        ("backside", 1.),
    ] {
        twist.params.insert(key.into(), value);
    }
    let flipped = gpu_effects::apply_chain_frame(&input, &[twist], true, 32, &|| false)
        .unwrap()
        .0
        .readback_image()
        .unwrap();
    assert!((flipped.pixels[5 * 21 + 4][0] - 0.8).abs() < 1e-5);
    let mut glass = default_effect(GLASS_WIPE_ID);
    glass.params.insert("completion".into(), 10.0);
    let wiped = gpu_effects::apply_chain_frame(&input, &[glass], true, 32, &|| false)
        .unwrap()
        .0
        .readback_image()
        .unwrap();
    assert!(wiped.pixels[5 * 21][3] < 0.1);
    assert!(wiped.pixels[5 * 21 + 18][3] > 0.99);

    let input = GpuFrame::upload_image(&gradient, 32, true).unwrap();
    let mut wipe = default_effect(LUMINANCE_IMAGE_WIPE_ID);
    for (key, value) in [("completion", 50.), ("property", 0.), ("blur", 2.)] {
        wipe.params.insert(key.into(), value);
    }
    let (out, report) =
        gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&wipe), true, 32, &|| false)
            .unwrap();
    assert_eq!(report.effect_passes, 2);
    let out = out.readback_image().unwrap();
    assert_eq!(out.pixels[5 * 21][3], 0.0);
    assert_eq!(out.pixels[5 * 21 + 20][3], 1.0);
    wipe.params.insert("blur".into(), 0.0);
    wipe.params.insert("invert".into(), 1.0);
    let (out, report) =
        gpu_effects::apply_chain_frame(&input, &[wipe], true, 32, &|| false).unwrap();
    assert_eq!(report.effect_passes, 1);
    let out = out.readback_image().unwrap();
    assert_eq!(out.pixels[5 * 21][3], 1.0);
    assert_eq!(out.pixels[5 * 21 + 20][3], 0.0);

    let cineon = Image {
        width: 1,
        height: 1,
        pixels: vec![[95.0 / 2046.0, 400.0 / 2046.0, 685.0 / 2046.0, 0.5]],
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&cineon, 32, true).unwrap();
    let decode = default_effect(CINEON_CONVERTER_ID);
    let (linear, _) =
        gpu_effects::apply_chain_frame(&resident, std::slice::from_ref(&decode), true, 32, &|| {
            false
        })
        .unwrap();
    let pixel = linear.readback_image().unwrap().pixels[0];
    let black = 10.0_f64.powf((95.0 - 685.0) / 300.0);
    let expected = ((10.0_f64.powf((400.0 - 685.0) / 300.0) - black) / (1.0 - black)) as f32;
    for (actual, expected) in pixel.into_iter().zip([0., expected * 0.5, 0.5, 0.5]) {
        assert!((actual - expected).abs() < 1e-6);
    }
    let mut encode = decode.clone();
    encode.params.insert("conversion".into(), 0.0);
    let (roundtrip, report) =
        gpu_effects::apply_chain_frame(&resident, &[decode, encode], true, 32, &|| false).unwrap();
    assert_eq!(
        (
            report.effect_passes,
            report.upload_bytes,
            report.readback_bytes
        ),
        (2, 0, 0)
    );
    for (actual, expected) in roundtrip.readback_image().unwrap().pixels[0]
        .into_iter()
        .zip(cineon.pixels[0])
    {
        assert!((actual - expected).abs() < 1e-6);
    }

    let input = GpuFrame::upload_image(&gradient, 32, true).unwrap();
    let mut bolt = default_effect(ADVANCED_LIGHTNING_ID);
    for (key, value) in [
        ("origin_x", 0.2),
        ("origin_y", 0.5),
        ("direction_x", 0.8),
        ("direction_y", 0.5),
        ("core_radius", 1.0),
        ("core_opacity", 100.),
        ("glow_radius", 0.),
        ("turbulence", 0.),
        ("forking", 0.),
        ("decay", 0.),
        ("composite", 0.),
    ] {
        bolt.params.insert(key.into(), value);
    }
    let result = gpu_effects::apply_chain_frame(&input, &[bolt], true, 32, &|| false)
        .unwrap()
        .0
        .readback_image()
        .unwrap();
    assert_eq!(result.pixels[5 * 21 + 10], [1.; 4]);
    assert_eq!(result.pixels[10], [0.; 4]);

    let source = Image {
        width: 9,
        height: 9,
        pixels: (0..81).map(|i| [(i / 9) as f32 / 8., 0., 0., 1.]).collect(),
        ..row.clone()
    };
    let input = GpuFrame::upload_image(&source, 32, true).unwrap();
    let mut warp = default_effect(WARP_ID);
    warp.params.insert("style".into(), 3.0);
    warp.params.insert("bend".into(), 100.0 / 4.5);
    let result = gpu_effects::apply_chain_frame(&input, &[warp], true, 32, &|| false)
        .unwrap()
        .0
        .readback_image()
        .unwrap();
    assert!((result.pixels[4 * 9 + 4][0] - 0.625).abs() < 1e-5);
    assert_eq!(result.pixels[8 * 9 + 4], [0.; 4]);

    // At normalized output (2/9, 0), this bend maps the input (2/9, 2/9)
    // onto the output. Wave therefore samples row 5 of the linear ramp.
    let mut wave = default_effect(WARP_ID);
    wave.params.insert("style".into(), 8.0);
    wave.params.insert(
        "bend".into(),
        100.0 * (4.0 / 9.0) / (std::f64::consts::PI / 3.0).sin(),
    );
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, &[wave], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    assert!((result.readback_image().unwrap().pixels[4 * 9 + 5][0] - 0.625).abs() < 1e-5);

    let mut pixels = vec![[0.0; 4]; 49];
    pixels[24] = [1.; 4];
    let source = Image {
        width: 7,
        height: 7,
        pixels,
        ..row.clone()
    };
    let input = GpuFrame::upload_image(&source, 32, true).unwrap();
    let mut blur = default_effect(GAUSSIAN_BLUR_LEGACY_ID);
    blur.params.insert("radius".into(), 3.0);
    for axis in 0..3 {
        blur.params.insert("dimension".into(), f64::from(axis));
        let (image, report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&blur), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!(report.effect_passes, if axis == 0 { 2 } else { 1 });
        let image = image.readback_image().unwrap();
        assert_eq!(image.pixels[23][3] > 0.01, axis != 2);
        assert_eq!(image.pixels[17][3] > 0.01, axis != 1);
        let total = image.pixels.iter().map(|p| p[3]).sum::<f32>();
        assert!((total - 1.0).abs() < 1e-5);
    }

    // Cross the workgroup tiling boundary, comparing edge sampling to
    // independently calculated Gaussian weights on the same narrow input.
    blur.params.insert("dimension".into(), 1.0);
    for radius in [3.0_f64, 24.0, 25.0] {
        blur.params.insert("radius".into(), radius);
        for repeat in [0.0, 1.0] {
            blur.params.insert("repeat_edge".into(), repeat);
            let (actual, _) = gpu_effects::apply_chain_frame(
                &input,
                std::slice::from_ref(&blur),
                true,
                32,
                &|| false,
            )
            .unwrap();
            let alpha = actual.readback_image().unwrap().pixels[21][3];
            let sigma = radius / 3.0;
            let weight = |offset: i32| (-0.5 * (f64::from(offset) / sigma).powi(2)).exp();
            let support = radius as i32;
            let total: f64 = (-support..=support).map(weight).sum();
            assert!((f64::from(alpha) - weight(3) / total).abs() < 3.0e-6);
        }
    }

    // The left and right eyes are shifted independently. A quarter turn of
    // an 8-pixel eye is exactly two pixels, including across its seam.
    let stereo = Image {
        width: 16,
        height: 3,
        pixels: (0..48)
            .map(|i| [(i % 8) as f32 / 8.0, ((i % 16) / 8) as f32, 0.0, 1.0])
            .collect(),
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&stereo, 32, true).unwrap();
    let mut rotate = default_effect(VR_ROTATE_SPHERE_ID);
    rotate.params.insert("layout".into(), 2.0);
    rotate.params.insert("pan".into(), 90.0);
    for invert in [0.0, 1.0] {
        rotate.params.insert("invert".into(), invert);
        let (result, report) = gpu_effects::apply_chain_frame(
            &resident,
            std::slice::from_ref(&rotate),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            (
                report.effect_passes,
                report.upload_bytes,
                report.readback_bytes
            ),
            (1, 0, 0)
        );
        let pixels = result.readback_image().unwrap().pixels;
        for x in 0..16 {
            let eye_origin = x / 8 * 8;
            let offset = if invert == 0.0 { 2 } else { 6 };
            assert_eq!(
                pixels[16 + x],
                stereo.pixels[16 + eye_origin + (x + offset) % 8]
            );
        }
    }

    let input = Image {
        width: 16,
        height: 3,
        pixels: (0..48)
            .map(|i| {
                [
                    if i % 16 == 7 { 1.0 } else { 0.2 },
                    ((i % 16) / 8) as f32,
                    0.0,
                    1.0,
                ]
            })
            .collect(),
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&input, 32, true).unwrap();
    let mut sharpen = default_effect(VR_SHARPEN_ID);
    sharpen.params.insert("layout".into(), 2.0);
    sharpen.params.insert("sharpen_amount".into(), 100.0);
    let (result, report) =
        gpu_effects::apply_chain_frame(&resident, &[sharpen], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = result.readback_image().unwrap().pixels;
    assert!((pixels[16][0] - 0.1).abs() < 1e-6);
    assert!((pixels[24][0] - 0.2).abs() < 1e-6 && pixels[24][1] == 1.0);

    let input = Image {
        width: 16,
        height: 3,
        pixels: (0..48)
            .map(|i| {
                let line = (i % 8) as f32 / 8.0;
                [line, ((i % 16) / 8) as f32, line, 1.0]
            })
            .collect(),
        ..row.clone()
    };
    let resident = GpuFrame::upload_image(&input, 32, true).unwrap();
    let mut aberration = default_effect(VR_CHROMATIC_ABERRATIONS_ID);
    for (key, value) in [
        ("layout", 2.0),
        ("red", 100.0),
        ("blue", -100.0),
        ("falloff", 0.0),
    ] {
        aberration.params.insert(key.into(), value);
    }
    let (result, report) =
        gpu_effects::apply_chain_frame(&resident, &[aberration], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = result.readback_image().unwrap().pixels;
    assert!(pixels.iter().any(|p| (p[0] - p[2]).abs() > 0.01));
    for (src, dst) in input.pixels.iter().zip(pixels) {
        assert_eq!(src[1], dst[1]);
        assert!((dst[3] - 1.0).abs() < 1e-6);
    }

    let input = Image {
        width: 9,
        height: 9,
        pixels: (0..81)
            .map(|i| {
                if (2..=6).contains(&(i % 9)) {
                    [0.5, 0.5, 0.5, 1.0]
                } else {
                    [0.; 4]
                }
            })
            .collect(),
        ..row.clone()
    };
    let uploaded = GpuFrame::upload_image(&input, 32, true).unwrap();
    let mut bevel = default_effect(BEVEL_ALPHA_ID);
    bevel.params.insert("angle".into(), -90.0);
    let (out, report) =
        gpu_effects::apply_chain_frame(&uploaded, &[bevel], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let out = out.readback_image().unwrap();
    assert!(out.pixels[38][0] > 0.5 && out.pixels[42][0] < 0.5);
    assert_eq!(out.pixels[40], [0.5, 0.5, 0.5, 1.0]);
    let mut shadow = default_effect(RADIAL_SHADOW_ID);
    for (name, value) in [
        ("light_x", 0.5),
        ("light_y", 0.5),
        ("distance", 100.0),
        ("opacity", 100.0),
        ("shadow_only", 1.0),
    ] {
        shadow.params.insert(name.into(), value);
    }
    let (out, report) =
        gpu_effects::apply_chain_frame(&uploaded, &[shadow], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let out = out.readback_image().unwrap();
    assert_eq!(out.pixels[36], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(out.pixels[44], [0.0, 0.0, 0.0, 1.0]);

    let pano = Image {
        width: 16,
        height: 5,
        pixels: (0..80)
            .map(|i| {
                let color = if i % 16 == 7 { 1.0 } else { 0.0 };
                [color, color, color, 1.0]
            })
            .collect(),
        ..row.clone()
    };
    let input = GpuFrame::upload_image(&pano, 32, true).unwrap();
    let mut effect = default_effect(VR_BLUR_ID);
    effect.params.insert("layout".into(), 2.0);
    effect.params.insert("blurriness".into(), 4.0);
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, &[effect], true, 32, &|| false).unwrap();
    assert_eq!(
        (
            report.effect_passes,
            report.upload_bytes,
            report.readback_bytes
        ),
        (2, 0, 0)
    );
    let pixels = result.readback_image().unwrap().pixels;
    // At the equator and adjacent rows, the stripe across the seam
    // contributes one first-neighbor tap. Near the poles the wider
    // horizontal kernel contributes different taps after reflection.
    let first = 0.194_594_59;
    let third = 0.054_054_055;
    let fourth = 0.016_216_217;
    let expected = first * (0.227_027_03 + 2.0 * first)
        + 2.0 * third * (first + fourth)
        + 2.0 * fourth * fourth;
    assert!((pixels[32][0] - expected).abs() < 1e-6, "{:?}", pixels[32]);
    assert_eq!(pixels[40][0], 0.0);

    let mut effect = default_effect(VR_DENOISE_ID);
    effect.params.insert("layout".into(), 2.0);
    effect.params.insert("noise_type".into(), 1.0);
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, &[effect], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    assert_eq!(
        result.readback_image().unwrap().pixels[39],
        [0.0, 0.0, 0.0, 1.0]
    );

    let mut effect = default_effect(VR_GLOW_ID);
    effect.params.insert("layout".into(), 2.0);
    effect.params.insert("radius".into(), 1.0);
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, &[effect], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = result.readback_image().unwrap().pixels;
    assert!(pixels[32][0] > 0.05);
    assert_eq!(pixels[40], [0.0, 0.0, 0.0, 1.0]);

    let gray = Image {
        width: 9,
        height: 5,
        pixels: vec![[0.25, 0.25, 0.25, 0.5]; 45],
        ..row.clone()
    };
    let grain = default_effect(ADD_GRAIN_ID);
    let input = GpuFrame::upload_image(&gray, 32, true).unwrap();
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&grain), true, 32, &|| false)
            .unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let first = result.readback_image().unwrap().pixels;
    assert!(first.iter().any(|p| (p[0] - 0.25).abs() > 0.005));
    assert!(first.iter().all(|p| p[3] == 0.5));
    let mut later = gray.clone();
    later.time = Time::new(1, 24).unwrap();
    let later = GpuFrame::upload_image(&later, 32, true).unwrap();
    let (result, _) =
        gpu_effects::apply_chain_frame(&later, std::slice::from_ref(&grain), true, 32, &|| false)
            .unwrap();
    assert_eq!(result.readback_image().unwrap().pixels, first);
    let mut moving = grain;
    moving.params.insert("speed".into(), 1.0);
    let (result, _) =
        gpu_effects::apply_chain_frame(&later, &[moving], true, 32, &|| false).unwrap();
    assert_ne!(result.readback_image().unwrap().pixels, first);

    let mut speckle = gray.clone();
    speckle.pixels[22] = [0.3, 0.3, 0.3, 0.5];
    let input = GpuFrame::upload_image(&speckle, 32, true).unwrap();
    let mut denoise = default_effect(REMOVE_GRAIN_ID);
    denoise.params.insert("strength".into(), 10.0);
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, &[denoise], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixel = result.readback_image().unwrap().pixels[22];
    let neighbor_weight = 1.0_f64 / (1.0 + (0.1_f64 / 1.0).powi(2));
    let center_weight = 2.0 / (2.0 + 8.0 * neighbor_weight);
    let expected = 0.25 + 0.05 * center_weight;
    assert!(
        (f64::from(pixel[0]) - expected).abs() < 1e-6 && pixel[3] == 0.5,
        "{pixel:?}"
    );

    let fixture = Image {
        width: 9,
        height: 9,
        pixels: (0..81)
            .map(|i| [(i % 9) as f32 * 0.125, 0.0, 0.0, 1.0])
            .collect(),
        ..row.clone()
    };
    let input = GpuFrame::upload_image(&fixture, 32, true).unwrap();
    let mut turn = default_effect(BASIC_3D_ID);
    // A 90-degree swivel presents the plane edge-on to the focal ray.
    turn.params.insert("swivel".into(), 90.0);
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, &[turn.clone()], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    assert_eq!(result.readback_image().unwrap().pixels[40], [0.; 4]);
    turn.params.insert("swivel".into(), 0.0);
    // One focal length backward maps the central pixel identically
    // and doubles a one-pixel step in the sampled layer coordinates.
    turn.params.insert("distance".into(), 12.6);
    let (result, _) = gpu_effects::apply_chain_frame(&input, &[turn], true, 32, &|| false).unwrap();
    let pixels = result.readback_image().unwrap().pixels;
    assert_eq!(pixels[40], [0.5, 0.0, 0.0, 1.0]);
    assert!((pixels[41][0] - 0.75).abs() < 1e-5);
    assert_eq!(pixels[44], [0.; 4]);

    let field = Image {
        width: 9,
        height: 9,
        pixels: vec![[0.5, 0.5, 0.5, 1.0]; 81],
        ..row.clone()
    };
    let input = GpuFrame::upload_image(&field, 32, true).unwrap();
    let mut spot = default_effect(SURFACE_SPOTLIGHT_ID);
    for (name, value) in [
        ("from_x", 0.5),
        ("from_y", 0.5),
        ("to_x", 0.5),
        ("to_y", 0.5),
        ("height", 50.0),
        ("cone", 20.0),
        ("softness", 0.0),
        ("render", 1.0),
    ] {
        spot.params.insert(name.into(), value);
    }
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, &[spot], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = result.readback_image().unwrap().pixels;
    assert_eq!(pixels[40], [1.0; 4]);
    assert_eq!(pixels[0], [0.; 4]);

    let field = Image {
        width: 9,
        height: 9,
        pixels: vec![[0.5, 0.5, 0.5, 1.0]; 81],
        ..row.clone()
    };
    let input = GpuFrame::upload_image(&field, 32, true).unwrap();
    let mut curl = default_effect(PAGE_CURL_ID);
    for (name, value) in [
        ("fold_x", 0.5),
        ("fold_y", 0.5),
        ("direction", 0.0),
        ("radius", 1.0),
        ("render", 2.0),
    ] {
        curl.params.insert(name.into(), value);
    }
    let (result, report) =
        gpu_effects::apply_chain_frame(&input, &[curl], true, 32, &|| false).unwrap();
    assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
    let pixels = result.readback_image().unwrap().pixels;
    assert_eq!(pixels[22], [0.5, 0.5, 0.5, 1.0]);
    assert_eq!(pixels[67], [0.; 4]);

    let mut invalid = default_effect(SHIFT_CHANNELS_ID);
    invalid.params.insert("red_from".into(), 11.);
    assert!(!aetherflow_headless::effects::valid(&invalid));
    let mut invalid = default_effect(POSTERIZE_ID);
    invalid.params.insert("level".into(), 3.5);
    assert!(!aetherflow_headless::effects::valid(&invalid));
}

#[test]
#[ignore = "requires native GPU"]
fn spherical_fractal_noise_is_seeded_static_and_stereo_consistent() {
    let ids = [VR_FRACTAL_NOISE_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 128,
        height: 32,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.1, 0.2, 0.4, 0.5]; 128 * 32],
    };
    let gpu = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(VR_FRACTAL_NOISE_ID);
    effect.params.insert("layout".into(), 2.0);
    let sample = |effect: &aetherflow_headless::document::Effect, time| {
        let frame = gpu.with_time(time).unwrap();
        let (out, report) =
            gpu_effects::apply_chain_frame(&frame, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let later = Time::new(1, 1).unwrap();
    let pixels = sample(&effect, image.time);
    assert_eq!(pixels, sample(&effect, later));
    for row in pixels.chunks_exact(128) {
        assert_eq!(row[..64], row[64..]);
        assert!(row
            .iter()
            .all(|p| p[3] == 0.5 && p[0] == p[1] && p[1] == p[2]));
    }
    assert!(pixels.iter().any(|p| (p[0] - pixels[0][0]).abs() > 0.1));
    effect.params.insert("seed".into(), 123.0);
    assert_ne!(pixels, sample(&effect, image.time));
    effect.params.insert("speed".into(), 1.0);
    assert_ne!(sample(&effect, image.time), sample(&effect, later));
}

#[test]
#[ignore = "requires native GPU"]
fn vr_glitch_respects_stereo_boundaries_and_uses_explicit_rate() {
    let ids = [VR_DIGITAL_GLITCH_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 32,
        height: 10,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..320)
            .map(|i| {
                let x = i % 32;
                let value = 0.2 + (x % 16) as f32 / 30.0;
                if x < 16 {
                    [value, 0.0, 0.0, 1.0]
                } else {
                    [0.0, 0.0, value, 1.0]
                }
            })
            .collect(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(VR_DIGITAL_GLITCH_ID);
    effect
        .params
        .extend([("layout".into(), 2.0), ("rate".into(), 0.0)]);
    let sample = |effect: &aetherflow_headless::document::Effect, time| {
        let (out, report) = gpu_effects::apply_chain_frame(
            &input.with_time(time).unwrap(),
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let now = image.time;
    let later = Time::new(1, 1).unwrap();
    let still = sample(&effect, now);
    assert_eq!(still, sample(&effect, later));
    assert_ne!(still, image.pixels);
    for row in still.chunks_exact(32) {
        assert!(row[..16].iter().all(|p| p[2] == 0.0));
        assert!(row[16..].iter().all(|p| p[0] == 0.0));
    }
    effect.params.insert("rate".into(), 5.0);
    assert_ne!(sample(&effect, now), sample(&effect, later));
}

#[test]
#[ignore = "requires native GPU"]
fn palette_map_samples_its_gradient_and_relief_preserves_source_alpha() {
    let ids = [PALETTE_MAP_ID, GLASS_RELIEF_ID, PLASTIC_SHADING_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 9,
        height: 1,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..9)
            .map(|i| [i as f32 / 16.0, 0.1, (8 - i) as f32 / 16.0, 0.5])
            .collect(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let apply = |effect: &aetherflow_headless::document::Effect| {
        let (frame, report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        frame.readback_image().unwrap().pixels
    };
    let mut palette = default_effect(PALETTE_MAP_ID);
    palette.params.extend([
        ("channel".into(), 0.0),
        ("softness".into(), 0.0),
        ("sample_a_x".into(), 0.0),
        ("sample_b_x".into(), 1.0),
    ]);
    let out = apply(&palette);
    for (pixel, expected) in [
        (0, image.pixels[0]),
        (2, image.pixels[4]),
        (4, image.pixels[8]),
        (6, image.pixels[4]),
        (8, image.pixels[0]),
    ] {
        assert!(out[pixel]
            .into_iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-6));
    }
    for id in [GLASS_RELIEF_ID, PLASTIC_SHADING_ID] {
        let mut effect = default_effect(id);
        effect.params.extend([
            ("channel".into(), 0.0),
            ("light_angle".into(), 0.0),
            ("specular".into(), 0.0),
        ]);
        let raised = apply(&effect);
        assert!(raised.iter().all(|p| p[3] == 0.5));
        effect.params.insert("height".into(), 0.0);
        let flat = apply(&effect);
        let factor = 0.45 + 0.70 * 55.0_f32.to_radians().sin();
        for (actual, source) in flat.iter().zip(&image.pixels) {
            assert!(
                (actual[0] - source[0] * factor).abs() < 1e-5,
                "{id}: {actual:?}"
            );
        }
        assert!((raised[4][0] - flat[4][0]).abs() > 0.01, "{id}");
    }
}

#[test]
#[ignore = "requires native GPU"]
fn weather_effects_keep_seeded_motion_and_composite_on_transparent_layers() {
    let ids = [RAINFALL_ID, SNOWFALL_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 640,
        height: 360,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.0; 4]; 640 * 360],
    };
    let src = GpuFrame::upload_image(&image, 32, true).unwrap();
    let sample = |effect: &aetherflow_headless::document::Effect, time| {
        let frame = src.with_time(time).unwrap();
        let (out, report) =
            gpu_effects::apply_chain_frame(&frame, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    for id in ids {
        let mut effect = default_effect(id);
        effect.params.insert("composite_original".into(), 0.0);
        let frame = sample(&effect, image.time);
        assert!(frame.iter().any(|p| p[3] > 0.05), "{id}");
        assert!(frame.iter().any(|p| p[3] == 0.0), "{id}");
        assert!(
            frame
                .iter()
                .all(|p| p[..3].iter().all(|c| (0.0..=p[3]).contains(c))),
            "{id}"
        );
        assert_eq!(frame, sample(&effect, image.time));
        assert_ne!(frame, sample(&effect, Time::new(1, 1).unwrap()));
        effect.params.insert("seed".into(), 450.0);
        assert_ne!(frame, sample(&effect, image.time));
        effect.params.insert("opacity".into(), 0.0);
        assert_eq!(sample(&effect, image.time), image.pixels);
    }
}

#[test]
#[ignore = "requires native GPU"]
fn ball_grid_samples_the_cell_center_and_keeps_gaps() {
    let ids = [BALL_GRID_ID, PIXEL_SCATTER_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 21,
        height: 21,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..441)
            .map(|i| [((i % 21) / 7) as f32 * 0.25, 0.1, 0.2, 0.5])
            .collect(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let sample = |effect: &aetherflow_headless::document::Effect, time| {
        let (out, report) = gpu_effects::apply_chain_frame(
            &input.with_time(time).unwrap(),
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let mut grid = default_effect(BALL_GRID_ID);
    grid.params.extend([
        ("spacing".into(), 7.0),
        ("size".into(), 56.0),
        ("shading".into(), 0.0),
    ]);
    let pixels = sample(&grid, image.time);
    for i in [66, 73, 80] {
        assert_eq!(pixels[i], image.pixels[i]);
    }
    assert_eq!(pixels[0], [0.0; 4]);
    grid.params.insert("scatter".into(), 40.0);
    assert_ne!(sample(&grid, image.time), pixels);
    let mut scatter = default_effect(PIXEL_SCATTER_ID);
    scatter.params.extend([
        ("scatter".into(), 60.0),
        ("speed".into(), 1.0),
        ("size".into(), 50.0),
    ]);
    let first = sample(&scatter, image.time);
    assert_ne!(first, image.pixels);
    assert_eq!(first, sample(&scatter, image.time));
    assert_ne!(first, sample(&scatter, Time::new(1, 2).unwrap()));
}

#[test]
#[ignore = "requires native GPU"]
fn spherical_projection_centers_the_view_and_excludes_the_opposite_hemisphere() {
    let ids = [VR_PLANE_TO_SPHERE_ID, VR_SPHERE_TO_PLANE_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 17,
        height: 9,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..153)
            .map(|index| {
                let x = index % 17;
                if (6..=10).contains(&x) {
                    [0.5, 0.0, 0.0, 0.5]
                } else {
                    [0.0, 0.0, 0.5, 0.5]
                }
            })
            .collect(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let apply = |id, pan| {
        let mut effect = default_effect(id);
        effect.params.insert("pan".into(), pan);
        let (out, report) =
            gpu_effects::apply_chain_frame(&input, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let center = 4 * 17 + 8;
    let embed = apply(VR_PLANE_TO_SPHERE_ID, 0.0);
    assert_eq!(embed[center], image.pixels[center]);
    assert_eq!(embed[center - 8], [0.0; 4]);
    assert_eq!(embed[center + 8], [0.0; 4]);
    let extracted = apply(VR_SPHERE_TO_PLANE_ID, 0.0);
    assert_eq!(extracted[center], image.pixels[center]);
    let turned = apply(VR_SPHERE_TO_PLANE_ID, 180.0);
    assert_eq!(turned[center], [0.0, 0.0, 0.5, 0.5]);
}

#[test]
#[ignore = "requires native GPU"]
fn vr_converter_reads_all_six_cube_faces_and_respects_dome_boundary() {
    let ids = [VR_CONVERTER_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let eye_colors = [
        [1.0, 0.0, 0.0, 1.0],
        [0.0, 1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0, 1.0],
        [1.0, 1.0, 0.0, 1.0],
        [1.0, 0.0, 1.0, 1.0],
        [0.0, 1.0, 1.0, 1.0],
    ];
    let image = Image {
        role: ImageRole::Color,
        width: 18,
        height: 12,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..216)
            .map(|i| eye_colors[(i / 18) / 6 * 3 + (i % 18) / 6])
            .collect(),
    };
    let frame = GpuFrame::upload_image(&image, 32, true).unwrap();
    let convert = |target, tilt, pan| {
        let mut node = default_effect(VR_CONVERTER_ID);
        node.params.extend([
            ("source".into(), 1.0),
            ("target".into(), target),
            (
                "target_fov".into(),
                if target == 2.0 { 90.0 } else { 180.0 },
            ),
            ("tilt".into(), tilt),
            ("pan".into(), pan),
        ]);
        let (out, report) =
            gpu_effects::apply_chain_frame(&frame, &[node], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    for (tilt, pan, index) in [
        (0.0, 90.0, 0),
        (0.0, -90.0, 1),
        (-90.0, 0.0, 2),
        (90.0, 0.0, 3),
        (0.0, 0.0, 4),
        (0.0, 180.0, 5),
    ] {
        assert_eq!(convert(2.0, tilt, pan)[6 * 18 + 9], eye_colors[index]);
    }
    let dome = convert(3.0, 0.0, 0.0);
    assert_eq!(dome[0], [0.0; 4]);
    assert_eq!(dome[6 * 18 + 9], eye_colors[4]);
}

#[test]
#[ignore = "requires native GPU"]
fn water_ripples_refract_the_source_deterministically() {
    let ids = [WATER_RIPPLES_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 64,
        height: 32,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..2048)
            .map(|i| [((i % 64) % 4) as f32 / 6.0, 0.1, 0.2, 0.5])
            .collect(),
    };
    let resident = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(WATER_RIPPLES_ID);
    effect.params.insert("light".into(), 0.0);
    let apply = |effect: &aetherflow_headless::document::Effect, time| {
        let (out, report) = gpu_effects::apply_chain_frame(
            &resident.with_time(time).unwrap(),
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let time = Time::new(1, 2).unwrap();
    let moved = apply(&effect, time);
    assert_ne!(moved, image.pixels);
    assert_eq!(moved, apply(&effect, time));
    assert!(moved.iter().all(|p| p[3] == 0.5));
    effect.params.insert("displacement".into(), 0.0);
    assert_eq!(apply(&effect, time), image.pixels);
}

#[test]
#[ignore = "requires native GPU"]
fn wave_world_height_front_and_transparent_dry_area_match_analytic_samples() {
    let ids = [WAVE_WORLD_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 17,
        height: 17,
        time: Time::new(1, 2).unwrap(),
        pixels: vec![[0.0; 4]; 289],
    };
    let source = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(WAVE_WORLD_ID);
    effect.params.extend([
        ("speed".into(), 0.5),
        ("damping".into(), 0.0),
        ("frequency".into(), 1.0),
        ("first_strength".into(), 0.5),
        ("first_x".into(), 0.5),
        ("first_y".into(), 0.5),
        ("dry_transparent".into(), 1.0),
    ]);
    let sample = |effect: &aetherflow_headless::document::Effect, time| {
        let (out, report) = gpu_effects::apply_chain_frame(
            &source.with_time(time).unwrap(),
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let pixels = sample(&effect, image.time);
    assert_eq!(pixels[0], [0.0; 4]);
    assert!((pixels[8 * 17 + 8][0] - 0.875).abs() < 1e-6);
    assert_eq!(pixels[8 * 17 + 8][3], 1.0);
    assert_eq!(
        sample(&effect, Time::new(0, 1).unwrap())[8 * 17 + 8],
        [0.0; 4]
    );
    effect.params.insert("view".into(), 0.0);
    let contour = sample(&effect, image.time);
    assert_eq!(contour[8 * 17 + 8][3], 1.0);
    assert_ne!(contour[8 * 17 + 8], pixels[8 * 17 + 8]);
}

#[test]
#[ignore = "requires native GPU"]
fn bubbles_generate_transparent_sprites_and_move_with_time() {
    let ids = [BUBBLES_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 128,
        height: 72,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.0; 4]; 128 * 72],
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(BUBBLES_ID);
    effect.params.extend([
        ("density".into(), 200.0),
        ("size".into(), 1.5),
        ("composite".into(), 0.0),
    ]);
    let sample = |effect: &aetherflow_headless::document::Effect, time| {
        let (out, report) = gpu_effects::apply_chain_frame(
            &input.with_time(time).unwrap(),
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let pixels = sample(&effect, image.time);
    assert!(pixels.iter().any(|p| p[3] > 0.1));
    assert!(pixels.iter().any(|p| p[3] == 0.0));
    assert_eq!(pixels, sample(&effect, image.time));
    assert_ne!(pixels, sample(&effect, Time::new(1, 1).unwrap()));
    effect.params.insert("reflection".into(), 1.0);
    assert_ne!(pixels, sample(&effect, image.time));
}

#[test]
#[ignore = "requires native GPU"]
fn starfield_uses_source_colors_and_moves_at_the_configured_rate() {
    let ids = [STARFIELD_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 128,
        height: 72,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.5, 0.0, 0.0, 0.5]; 128 * 72],
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(STARFIELD_ID);
    effect.params.insert("spacing".into(), 8.0);
    let sample = |effect: &aetherflow_headless::document::Effect, time| {
        let (out, report) = gpu_effects::apply_chain_frame(
            &input.with_time(time).unwrap(),
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let pixels = sample(&effect, image.time);
    assert!(pixels.iter().any(|p| p[3] > 0.1));
    assert!(pixels.iter().any(|p| p[3] == 0.0));
    assert!(pixels
        .iter()
        .all(|p| p[0] == p[3] && p[1] == 0.0 && p[2] == 0.0));
    assert_ne!(pixels, sample(&effect, Time::new(1, 3).unwrap()));
    effect.params.insert("speed".into(), 0.0);
    assert_eq!(pixels, sample(&effect, Time::new(1, 3).unwrap()));
}

#[test]
#[ignore = "requires native GPU"]
fn fibers_grow_from_source_alpha_and_inherit_root_color() {
    let ids = [SURFACE_FIBERS_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let img = Image {
        role: ImageRole::Color,
        width: 32,
        height: 32,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..1024)
            .map(|i| {
                if i / 32 >= 22 {
                    [0.0, 0.0, 0.7, 1.0]
                } else {
                    [0.0; 4]
                }
            })
            .collect(),
    };
    let input = GpuFrame::upload_image(&img, 32, true).unwrap();
    let mut effect = default_effect(SURFACE_FIBERS_ID);
    effect.params.extend([
        ("length".into(), 16.0),
        ("inherit".into(), 100.0),
        ("weight".into(), 0.0),
        ("density".into(), 120.0),
        ("composite".into(), 0.0),
    ]);
    let render = |effect: &aetherflow_headless::document::Effect| {
        let (out, report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let pixels = render(&effect);
    assert!(pixels[..22 * 32].iter().any(|p| p[2] > 0.01 && p[3] > 0.01));
    assert!(pixels.iter().all(|p| p[0] == 0.0 && p[1] == 0.0));
    assert!(pixels[..32].iter().all(|p| *p == [0.0; 4]));
    assert_eq!(pixels, render(&effect));
    effect.params.insert("seed".into(), 77.0);
    assert_ne!(pixels, render(&effect));
}

#[test]
#[ignore = "requires native GPU"]
fn card_wipe_orders_tiles_and_preserves_untouched_pixels() {
    let ids = [CARD_WIPE_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let left = [0.5, 0.0, 0.0, 0.5];
    let right = [0.0, 0.0, 0.75, 0.75];
    let image = Image {
        role: ImageRole::Color,
        width: 32,
        height: 16,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..32 * 16)
            .map(|index| if index % 32 < 16 { left } else { right })
            .collect(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(CARD_WIPE_ID);
    effect.params.extend([
        ("completion".into(), 50.0),
        ("columns".into(), 2.0),
        ("rows".into(), 1.0),
    ]);
    let render = |effect: &aetherflow_headless::document::Effect| {
        let (out, report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let pixels = render(&effect);
    assert!(pixels.chunks_exact(32).all(|row| {
        row[..16].iter().all(|p| *p == [0.0; 4]) && row[16..].iter().all(|p| *p == right)
    }));
    effect.params.insert("order".into(), 1.0);
    let pixels = render(&effect);
    assert!(pixels.chunks_exact(32).all(|row| {
        row[..16].iter().all(|p| *p == left) && row[16..].iter().all(|p| *p == [0.0; 4])
    }));
    effect.params.insert("perspective".into(), 0.0);
    effect.params.insert("completion".into(), 10.0);
    let pixels = render(&effect);
    // A quarter-phase flip projects the 16 px card to 16 × cos(pi/4) px.
    assert_eq!(pixels[16..32].iter().filter(|p| **p == right).count(), 12);
}

#[test]
#[ignore = "requires native GPU"]
fn surface_wrap_uses_finite_geometry_and_renders_separate_sides() {
    let ids = [CYLINDER_WRAP_ID, SPHERE_WRAP_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let red = [0.5, 0.0, 0.0, 0.5];
    let blue = [0.0, 0.0, 0.5, 0.5];
    let img = Image {
        role: ImageRole::Color,
        width: 33,
        height: 33,
        time: Time::new(0, 1).unwrap(),
        pixels: (0usize..33 * 33)
            .map(|i| {
                if (i % 33).abs_diff(16) <= 4 {
                    red
                } else {
                    blue
                }
            })
            .collect(),
    };
    let input = GpuFrame::upload_image(&img, 32, true).unwrap();
    let read = |kind, render| {
        let mut effect = default_effect(kind);
        effect.params.extend([
            ("radius".into(), 50.0),
            ("ambient".into(), 1.0),
            ("diffuse".into(), 0.0),
            ("specular".into(), 0.0),
            ("render".into(), render),
        ]);
        let (out, report) =
            gpu_effects::apply_chain_frame(&input, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let center = 16 * 33 + 16;
    for id in ids {
        let front = read(id, 1.0);
        let back = read(id, 2.0);
        let both = read(id, 0.0);
        assert_eq!(front[0], [0.0; 4]);
        assert_eq!(front[center], red);
        assert_eq!(back[center], blue);
        assert_eq!(both[center], [0.5, 0.0, 0.25, 0.75]);
    }
    let cylinder = read(CYLINDER_WRAP_ID, 1.0);
    let sphere = read(SPHERE_WRAP_ID, 1.0);
    assert_eq!(cylinder[6 * 33 + 16], red);
    assert_eq!(sphere[6 * 33 + 16], [0.0; 4]);
}

#[test]
#[ignore = "requires native GPU"]
fn bezier_warp_identity_and_cubic_top_edge_follow_independent_samples() {
    let ids = [BEZIER_WARP_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 65,
        height: 64,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..65 * 64)
            .map(|i| {
                let y = (i / 65) as f32 + 0.5;
                [y / 64.0, 0.0, 0.0, 1.0]
            })
            .collect(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let read = |effect| {
        let (out, report) =
            gpu_effects::apply_chain_frame(&input, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let mut effect = default_effect(BEZIER_WARP_ID);
    let identity = read(effect.clone());
    for (actual, expected) in identity.iter().zip(&image.pixels) {
        assert!((actual[0] - expected[0]).abs() < 1e-5);
        assert_eq!(actual[3], 1.0);
    }
    effect.params.extend([
        ("top_left_tangent_y".into(), 0.25),
        ("top_right_tangent_y".into(), 0.25),
    ]);
    let warped = read(effect);
    // The cubic top edge at u=0.5 is 0.1875. At this x the
    // patch maps v linearly onto [0.1875, 1].
    assert_eq!(warped[11 * 65 + 32], [0.0; 4]);
    assert_eq!(warped[12 * 65 + 32][3], 1.0);
    let expected = (32.5 / 64.0 - 0.1875) / 0.8125;
    assert!((warped[32 * 65 + 32][0] - expected).abs() < 1e-4);
}

#[test]
#[ignore = "requires native GPU"]
fn organic_displacement_thresholds_the_selected_channel_and_preserves_source_alpha() {
    let ids = [ORGANIC_DISPLACEMENT_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 24,
        height: 8,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..24 * 8)
            .map(|i| [(i % 24) as f32 * 0.02, 0.0, 0.0, 0.5])
            .collect(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(ORGANIC_DISPLACEMENT_ID);
    effect.params.extend([
        ("channel".into(), 1.0),
        ("softness".into(), 0.0),
        ("cut".into(), 20.0),
        ("refraction".into(), 0.0),
        ("ambient".into(), 1.0),
        ("diffuse".into(), 0.0),
        ("specular".into(), 0.0),
    ]);
    let render = |effect: &aetherflow_headless::document::Effect| {
        let (frame, report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        frame.readback_image().unwrap().pixels
    };
    let pixels = render(&effect);
    assert_eq!(pixels[9], [0.0; 4]);
    assert!((pixels[10][3] - 0.25).abs() < 1e-5);
    assert_eq!(pixels[12], image.pixels[12]);
    effect.params.insert("channel".into(), 4.0);
    assert_eq!(render(&effect), image.pixels);
    effect.params.insert("cut".into(), 100.0);
    assert!(render(&effect).iter().all(|p| *p == [0.0; 4]));
}

#[test]
#[ignore = "requires native GPU"]
fn detail_upscale_magnifies_about_center_and_preserves_premultiplication() {
    let ids = [DETAIL_UPSCALE_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 9,
        height: 9,
        time: Time::new(0, 1).unwrap(),
        pixels: (0..81)
            .map(|i| {
                let alpha = (i % 9) as f32 / 8.0;
                [alpha, 0.0, 0.0, alpha]
            })
            .collect(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let render = |effect| {
        let (out, report) =
            gpu_effects::apply_chain_frame(&input, &[effect], true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let mut effect = default_effect(DETAIL_UPSCALE_ID);
    assert_eq!(render(effect.clone()), image.pixels);
    effect.params.insert("scale".into(), 200.0);
    for alpha_sampling in [0.0, 1.0] {
        effect.params.insert("alpha".into(), alpha_sampling);
        let pixels = render(effect.clone());
        for (i, pixel) in pixels.iter().enumerate() {
            let expected = ((i % 9) as f32 * 0.5 + 2.0) / 8.0;
            assert!((pixel[3] - expected).abs() < 1e-6);
            assert!((pixel[0] - pixel[3]).abs() < 1e-6);
        }
    }
}

#[test]
#[ignore = "requires native GPU"]
fn color_profiles_preserve_alpha_and_follow_independent_gamut_samples() {
    let ids = [COLOR_PROFILE_CONVERTER_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let pixels = [[0.5, 0.0, 0.0, 0.5], [0.25, 0.25, 0.25, 0.5], [0.0; 4]];
    let image = Image {
        role: ImageRole::Color,
        width: 3,
        height: 1,
        time: Time::new(0, 1).unwrap(),
        pixels: pixels.to_vec(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut convert = default_effect(COLOR_PROFILE_CONVERTER_ID);
    convert.params.insert("output_gamut".into(), 1.0);
    let run = |chain: &[aetherflow_headless::document::Effect]| {
        let (frame, report) =
            gpu_effects::apply_chain_frame(&input, chain, true, 32, &|| false).unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        frame.readback_image().unwrap().pixels
    };
    let rendered = run(std::slice::from_ref(&convert));
    // Linear sRGB red expressed in Display P3, scaled by half alpha.
    for (actual, expected) in rendered[0].iter().zip([0.411231, 0.016597, 0.008543, 0.5]) {
        assert!((actual - expected).abs() < 1e-5);
    }
    for (actual, expected) in rendered[1].iter().zip(pixels[1]) {
        assert!((actual - expected).abs() < 1e-6);
    }
    assert_eq!(rendered[2], [0.0; 4]);
    let mut reverse = default_effect(COLOR_PROFILE_CONVERTER_ID);
    reverse.params.insert("input_gamut".into(), 1.0);
    for (actual, expected) in run(&[convert, reverse])
        .iter()
        .flatten()
        .zip(pixels.into_iter().flatten())
    {
        assert!((actual - expected).abs() < 1e-6);
    }
    let mut transfer = default_effect(COLOR_PROFILE_CONVERTER_ID);
    transfer.params.insert("input_transfer".into(), 1.0);
    assert!((run(&[transfer])[1][0] - 0.10702057).abs() < 1e-7);
}

#[test]
#[ignore = "requires native GPU"]
fn screen_key_extracts_green_and_retains_alpha_in_matte_views() {
    let ids = [SCREEN_KEY_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let pixels = [
        [0.0, 0.75, 0.0, 0.75],
        [0.6, 0.0, 0.0, 0.6],
        [0.0, 0.125, 0.0, 0.5],
    ];
    let image = Image {
        role: ImageRole::Color,
        width: 3,
        height: 1,
        time: Time::new(0, 1).unwrap(),
        pixels: pixels.to_vec(),
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(SCREEN_KEY_ID);
    effect.params.extend([
        ("screen_r".into(), 0.0),
        ("screen_g".into(), 1.0),
        ("screen_b".into(), 0.0),
    ]);
    let render = |effect: &aetherflow_headless::document::Effect| {
        let (frame, report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        frame.readback_image().unwrap().pixels
    };
    let rendered = render(&effect);
    assert_eq!(rendered, [[0.0; 4], pixels[1], [0.0, 0.0, 0.0, 0.375]]);
    effect.params.insert("view".into(), 1.0);
    assert_eq!(
        render(&effect),
        [
            [0., 0., 0., 1.],
            [0.6, 0.6, 0.6, 1.],
            [0.375, 0.375, 0.375, 1.]
        ]
    );
    effect.params.insert("view".into(), 2.0);
    assert_eq!(render(&effect)[2], [0.5, 0.5, 0.5, 1.]);
    effect.params.insert("view".into(), 3.0);
    assert_eq!(render(&effect), pixels);
}

#[test]
#[ignore = "requires native GPU"]
fn timecode_draws_advancing_frame_digits_over_transparency() {
    let ids = [TIMECODE_OVERLAY_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 320,
        height: 80,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.12, 0.0, 0.0, 0.5]; 320 * 80],
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(TIMECODE_OVERLAY_ID);
    effect.params.extend([
        ("center_y".into(), 0.5),
        ("box".into(), 0.0),
        ("composite".into(), 0.0),
        ("size".into(), 20.0),
        ("format".into(), 1.0),
    ]);
    let render = |effect: &aetherflow_headless::document::Effect, frame| {
        let source = input.with_time(Time::new(frame, 24).unwrap()).unwrap();
        let (out, report) = gpu_effects::apply_chain_frame(
            &source,
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        out.readback_image().unwrap().pixels
    };
    let zero = render(&effect, 0);
    let one = render(&effect, 1);
    // On the last digit, the top segment exists in 0 but is absent from 1.
    assert!(zero[32 * 320 + 215][3] > 0.5);
    assert_eq!(one[32 * 320 + 215], [0.0; 4]);
    assert_eq!(zero[0], [0.0; 4]);
    effect.params.insert("offset".into(), 1.0);
    assert_eq!(render(&effect, 0), one);
    effect.params.insert("composite".into(), 1.0);
    assert_eq!(render(&effect, 0)[0], image.pixels[0]);
}

#[test]
#[ignore = "requires native GPU"]
fn numbers_displays_decimal_and_sign_with_transparent_output() {
    let ids = [NUMBERS_OVERLAY_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let source = Image {
        role: ImageRole::Color,
        width: 80,
        height: 40,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.0; 4]; 80 * 40],
    };
    let input = GpuFrame::upload_image(&source, 32, true).unwrap();
    let mut effect = default_effect(NUMBERS_OVERLAY_ID);
    effect.params.extend([
        ("size".into(), 20.0),
        ("value".into(), 1.5),
        ("decimals".into(), 1.0),
    ]);
    let render = |effect: &aetherflow_headless::document::Effect| {
        let (frame, report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        frame.readback_image().unwrap().pixels
    };
    let positive = render(&effect);
    assert!(positive[27 * 80 + 39][3] > 0.5);
    assert_eq!(positive[0], [0.0; 4]);
    effect.params.insert("value".into(), -1.5);
    let negative = render(&effect);
    assert!(negative[19 * 80 + 18][3] > 0.5);
    assert_eq!(positive[19 * 80 + 18], [0.0; 4]);
    effect.params.insert("opacity".into(), 0.0);
    assert_eq!(render(&effect), source.pixels);
}

#[test]
#[ignore = "requires native GPU"]
fn write_on_preserves_the_animated_stroke_history_and_limits_lifetime() {
    use aetherflow_headless::document::{Key, Track};
    let ids = [WRITE_ON_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 64,
        height: 32,
        time: Time::new(1, 1).unwrap(),
        pixels: vec![[0.0; 4]; 64 * 32],
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(WRITE_ON_ID);
    effect
        .params
        .extend([("size".into(), 4.0), ("style".into(), 1.0)]);
    effect.animation.insert(
        "brush_x".into(),
        Track {
            property: "brush_x".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.125),
                    tangents: None,
                },
                Key {
                    time: image.time,
                    value: serde_json::json!(0.875),
                    tangents: None,
                },
            ],
        },
    );
    let render = |effect: &aetherflow_headless::document::Effect| {
        let (frame, report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(effect), true, 32, &|| {
                false
            })
            .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        frame.readback_image().unwrap().pixels
    };
    let persistent = render(&effect);
    for x in [8, 31, 55] {
        assert!(persistent[16 * 64 + x][3] > 0.9);
    }
    assert_eq!(persistent[12 * 64 + 31], [0.0; 4]);
    effect.params.insert("length".into(), 0.25);
    let recent = render(&effect);
    assert_eq!(recent[16 * 64 + 31], [0.0; 4]);
    assert!(recent[16 * 64 + 55][3] > 0.9);
}

#[test]
#[ignore = "requires native GPU"]
fn paint_beads_respects_brush_position_and_seeded_wobble() {
    let ids = [PAINT_BEADS_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let image = Image {
        role: ImageRole::Color,
        width: 64,
        height: 32,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.0, 0.25, 0.0, 0.5]; 64 * 32],
    };
    let input = GpuFrame::upload_image(&image, 32, true).unwrap();
    let mut effect = default_effect(PAINT_BEADS_ID);
    effect.params.extend([
        ("width".into(), 8.0),
        ("style".into(), 1.0),
        ("density".into(), 1.0),
        ("brush_x".into(), 0.25),
    ]);
    let render = |effect: &aetherflow_headless::document::Effect, time| {
        let (frame, report) = gpu_effects::apply_chain_frame(
            &input.with_time(time).unwrap(),
            std::slice::from_ref(effect),
            true,
            32,
            &|| false,
        )
        .unwrap();
        assert_eq!((report.upload_bytes, report.readback_bytes), (0, 0));
        frame.readback_image().unwrap().pixels
    };
    let next_time = Time::new(1, 4).unwrap();
    let pixels = render(&effect, image.time);
    assert!(pixels[16 * 64 + 16][3] > 0.9);
    assert_eq!(pixels[16 * 64 + 32], [0.0; 4]);
    assert_eq!(render(&effect, next_time), pixels);
    effect.params.insert("wobble_x".into(), 10.0);
    assert_ne!(render(&effect, image.time), render(&effect, next_time));
    assert_eq!(render(&effect, next_time), render(&effect, next_time));
    effect.params.insert("density".into(), 0.0);
    effect.params.insert("style".into(), 0.0);
    assert_eq!(render(&effect, image.time), image.pixels);
}
