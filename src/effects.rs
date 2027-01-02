//! Deterministic composition-space image effects, applied in stack order.
use crate::{
    document::Effect,
    plugin_api::{BUILTIN_DIRECTIONAL_BLUR_ID, BUILTIN_DROP_SHADOW_ID},
    render::Image,
};
pub const GRADIENT_PACKAGE_ID: &str = "com.aetherflow.builtin.gradient";
pub const RAMP_START: [&str; 2] = ["ramp_start_x", "ramp_start_y"];
pub const RAMP_END: [&str; 2] = ["ramp_end_x", "ramp_end_y"];

pub fn is_gradient(kind: &str) -> bool {
    matches!(kind, "gradient" | GRADIENT_PACKAGE_ID)
}

/// Authoring defaults. Serialized legacy gradients still evaluate with shape 0.
pub fn new_effect(kind: &str) -> Effect {
    let mut effect = default_effect(kind);
    if is_gradient(kind) {
        effect.params.insert("ramp_shape".into(), 1.);
        for (channel, value) in [
            ("redA", 0.),
            ("greenA", 0.),
            ("blueA", 0.),
            ("redB", 1.),
            ("greenB", 1.),
            ("blueB", 1.),
        ] {
            effect.params.insert(channel.into(), value);
        }
    }
    effect
}

pub const GAUSSIAN_BLUR_ID: &str = "com.aetherflow.builtin.gaussian-blur";
pub const FAST_BOX_BLUR_ID: &str = "com.aetherflow.builtin.fast-box-blur";
pub const FRACTAL_NOISE_ID: &str = "com.aetherflow.builtin.fractal-noise";
pub const POSTERIZE_ID: &str = "com.aetherflow.builtin.posterize";
pub const THRESHOLD_ID: &str = "com.aetherflow.builtin.threshold";
pub const BRIGHTNESS_CONTRAST_ID: &str = "com.aetherflow.builtin.brightness-contrast";
pub const VIBRANCE_ID: &str = "com.aetherflow.builtin.vibrance";
pub const BLACK_WHITE_ID: &str = "com.aetherflow.builtin.black-white";
pub const TRITONE_ID: &str = "com.aetherflow.builtin.tritone";
pub const SHIFT_CHANNELS_ID: &str = "com.aetherflow.builtin.shift-channels";
pub const COLOR_BALANCE_ID: &str = "com.aetherflow.builtin.color-balance";
pub const CHANNEL_THRESHOLD_ID: &str = "com.aetherflow.builtin.channel-threshold";
pub const RGB_THRESHOLD_ID: &str = "com.aetherflow.builtin.rgb-threshold";
pub const ARITHMETIC_ID: &str = "com.aetherflow.builtin.arithmetic";
pub const GAUSSIAN_BLUR_LEGACY_ID: &str = "com.aetherflow.builtin.gaussian-blur-legacy";
pub const WARP_ID: &str = "com.aetherflow.builtin.warp";
pub const PAGE_CURL_ID: &str = "com.aetherflow.builtin.page-curl";
pub const PALETTE_MAP_ID: &str = "com.aetherflow.builtin.palette-map";
pub const GLASS_RELIEF_ID: &str = "com.aetherflow.builtin.glass-relief";
pub const PLASTIC_SHADING_ID: &str = "com.aetherflow.builtin.plastic-shading";
pub const RAINFALL_ID: &str = "com.aetherflow.builtin.rainfall";
pub const SNOWFALL_ID: &str = "com.aetherflow.builtin.snowfall";
pub const WATER_RIPPLES_ID: &str = "com.aetherflow.builtin.water-ripples";
pub const WAVE_WORLD_ID: &str = "com.aetherflow.builtin.wave-world";
pub const BUBBLES_ID: &str = "com.aetherflow.builtin.bubbles";
pub const STARFIELD_ID: &str = "com.aetherflow.builtin.starfield";
pub const SURFACE_FIBERS_ID: &str = "com.aetherflow.builtin.surface-fibers";
pub const CARD_WIPE_ID: &str = "com.aetherflow.builtin.card-wipe";
pub const CYLINDER_WRAP_ID: &str = "com.aetherflow.builtin.cylinder-wrap";
pub const SPHERE_WRAP_ID: &str = "com.aetherflow.builtin.sphere-wrap";
pub const BEZIER_WARP_ID: &str = "com.aetherflow.builtin.bezier-warp";
pub const ORGANIC_DISPLACEMENT_ID: &str = "com.aetherflow.builtin.organic-displacement";
pub const DETAIL_UPSCALE_ID: &str = "com.aetherflow.builtin.detail-preserving-upscale";
pub const COLOR_PROFILE_CONVERTER_ID: &str = "com.aetherflow.builtin.color-profile-converter";
pub const SCREEN_KEY_ID: &str = "com.aetherflow.builtin.screen-key";
pub const TIMECODE_OVERLAY_ID: &str = "com.aetherflow.builtin.timecode-overlay";
pub const NUMBERS_OVERLAY_ID: &str = "com.aetherflow.builtin.numbers-overlay";
pub const WRITE_ON_ID: &str = "com.aetherflow.builtin.write-on";
pub const PAINT_BEADS_ID: &str = "com.aetherflow.builtin.paint-beads";
pub const PIXEL_SCATTER_ID: &str = "com.aetherflow.builtin.pixel-scatter";
pub const BALL_GRID_ID: &str = "com.aetherflow.builtin.ball-grid";
pub const SURFACE_SPOTLIGHT_ID: &str = "com.aetherflow.builtin.surface-spotlight";
pub const BASIC_3D_ID: &str = "com.aetherflow.builtin.basic-3d";
pub const COLOR_GRADING_ID: &str = "com.aetherflow.builtin.color-grading";
pub const ADD_GRAIN_ID: &str = "com.aetherflow.builtin.add-grain";
pub const REMOVE_GRAIN_ID: &str = "com.aetherflow.builtin.remove-grain";
pub const VR_BLUR_ID: &str = "com.aetherflow.builtin.vr-blur";
pub const VR_DENOISE_ID: &str = "com.aetherflow.builtin.vr-denoise";
pub const VR_GLOW_ID: &str = "com.aetherflow.builtin.vr-glow";
pub const VR_FRACTAL_NOISE_ID: &str = "com.aetherflow.builtin.vr-fractal-noise";
pub const VR_COLOR_GRADIENTS_ID: &str = "com.aetherflow.builtin.vr-color-gradients";
pub const VR_DIGITAL_GLITCH_ID: &str = "com.aetherflow.builtin.vr-digital-glitch";
pub const VR_PLANE_TO_SPHERE_ID: &str = "com.aetherflow.builtin.vr-plane-to-sphere";
pub const VR_SPHERE_TO_PLANE_ID: &str = "com.aetherflow.builtin.vr-sphere-to-plane";
pub const VR_CONVERTER_ID: &str = "com.aetherflow.builtin.vr-converter";
pub const BEVEL_ALPHA_ID: &str = "com.aetherflow.builtin.bevel-alpha";
pub const BEVEL_EDGES_ID: &str = "com.aetherflow.builtin.bevel-edges";
pub const RADIAL_SHADOW_ID: &str = "com.aetherflow.builtin.radial-shadow";
pub const CARTOON_ID: &str = "com.aetherflow.builtin.cartoon";
pub const BRUSH_STROKES_ID: &str = "com.aetherflow.builtin.brush-strokes";
pub const VR_ROTATE_SPHERE_ID: &str = "com.aetherflow.builtin.vr-rotate-sphere";
pub const VR_SHARPEN_ID: &str = "com.aetherflow.builtin.vr-sharpen";
pub const VR_CHROMATIC_ABERRATIONS_ID: &str = "com.aetherflow.builtin.vr-chromatic-aberrations";
pub const ADVANCED_LIGHTNING_ID: &str = "com.aetherflow.builtin.advanced-lightning";
pub const WARP_DISSOLVE_ID: &str = "com.aetherflow.builtin.warp-dissolve";
pub const CINEON_CONVERTER_ID: &str = "com.aetherflow.builtin.cineon-converter";
pub const BLOCK_REVEAL_ID: &str = "com.aetherflow.builtin.block-reveal";
pub const LUMINANCE_IMAGE_WIPE_ID: &str = "com.aetherflow.builtin.luminance-image-wipe";
pub const SERRATED_WIPE_ID: &str = "com.aetherflow.builtin.serrated-wipe";
pub const TWIST_WIPE_ID: &str = "com.aetherflow.builtin.twist-wipe";
pub const GLASS_WIPE_ID: &str = "com.aetherflow.builtin.glass-wipe";
pub const AUTO_LEVELS_ID: &str = "com.aetherflow.builtin.auto-levels";
pub const AUTO_CONTRAST_ID: &str = "com.aetherflow.builtin.auto-contrast";
pub const AUTO_COLOR_ID: &str = "com.aetherflow.builtin.auto-color";
pub const EQUALIZE_ID: &str = "com.aetherflow.builtin.equalize";
pub const CURL_NOISE_ID: &str = "com.aetherflow.builtin.curl-noise";
pub const HEXAGONAL_TILES_ID: &str = "com.aetherflow.builtin.hexagonal-tiles";
pub const FILM_BURN_ID: &str = "com.aetherflow.builtin.film-burn";
pub const MEDIAN_LEGACY_ID: &str = "com.aetherflow.builtin.median-legacy";
pub const LINE_REMOVAL_ID: &str = "com.aetherflow.builtin.line-removal";
pub const REFINE_SOFT_MATTE_ID: &str = "com.aetherflow.builtin.refine-soft-matte";
pub const REFINE_HARD_MATTE_ID: &str = "com.aetherflow.builtin.refine-hard-matte";
pub const SOURCE_COMPOSITE_ID: &str = "com.aetherflow.builtin.source-composite";
pub const COLOR_KEY_ID: &str = "com.aetherflow.builtin.color-key";
pub const KEY_CLEANER_ID: &str = "com.aetherflow.builtin.key-cleaner";
pub const COLOR_RANGE_ID: &str = "com.aetherflow.builtin.color-range";
pub const COLOR_DIFFERENCE_KEY_ID: &str = "com.aetherflow.builtin.color-difference-key";
pub const SPILL_SUPPRESSOR_ID: &str = "com.aetherflow.builtin.spill-suppressor";
pub const ADVANCED_SPILL_SUPPRESSOR_ID: &str = "com.aetherflow.builtin.advanced-spill-suppressor";
pub const EXTRACT_ID: &str = "com.aetherflow.builtin.extract";
pub const LINEAR_COLOR_KEY_ID: &str = "com.aetherflow.builtin.linear-color-key";
pub const VARIABLE_RADIAL_BLUR_ID: &str = "com.aetherflow.builtin.variable-radial-blur";
pub const CAMERA_LENS_BLUR_ID: &str = "com.aetherflow.builtin.camera-lens-blur";
pub const SELECTIVE_COLOR_ID: &str = "com.aetherflow.builtin.selective-color";
pub const COLORAMA_ID: &str = "com.aetherflow.builtin.colorama";
pub const WAVE_WARP_ID: &str = "com.aetherflow.builtin.wave-warp";
pub const EYEDROPPER_FILL_ID: &str = "com.aetherflow.builtin.eyedropper-fill";
pub const RADIO_WAVES_ID: &str = "com.aetherflow.builtin.radio-waves";
pub const PERSPECTIVE_PIN_ID: &str = "com.aetherflow.builtin.perspective-pin";
pub const WOVEN_THREADS_ID: &str = "com.aetherflow.builtin.woven-threads";
pub const FRACTAL_ID: &str = "com.aetherflow.builtin.fractal";
pub const DUAL_LENS_WARP_ID: &str = "com.aetherflow.builtin.dual-lens-warp";
pub const LIGHT_RAYS_ID: &str = "com.aetherflow.builtin.light-rays";
pub const RADIAL_LIGHT_BURST_ID: &str = "com.aetherflow.builtin.radial-light-burst";
pub const LENS_FLARE_ID: &str = "com.aetherflow.builtin.lens-flare";
pub const CELL_PATTERN_ID: &str = "com.aetherflow.builtin.cell-pattern";
pub const FLEXIBLE_BEND_ID: &str = "com.aetherflow.builtin.flexible-bend";
pub const TWO_POINT_BEND_ID: &str = "com.aetherflow.builtin.two-point-bend";
pub const DIRECTIONAL_SMEAR_ID: &str = "com.aetherflow.builtin.directional-smear";
pub const SPLIT_WARP_ID: &str = "com.aetherflow.builtin.split-warp";
pub const DUAL_SPLIT_WARP_ID: &str = "com.aetherflow.builtin.dual-split-warp";
pub const COLOR_NEUTRALIZER_ID: &str = "com.aetherflow.builtin.color-neutralizer";
pub const SHADOW_HIGHLIGHT_ID: &str = "com.aetherflow.builtin.shadow-highlight";
pub const CHANNEL_BLUR_ID: &str = "com.aetherflow.builtin.channel-blur";
pub const CROSS_BLUR_ID: &str = "com.aetherflow.builtin.cross-blur";
pub const BILATERAL_BLUR_ID: &str = "com.aetherflow.builtin.bilateral-blur";
pub const SMART_BLUR_ID: &str = "com.aetherflow.builtin.smart-blur";
pub const TWIRL_LEGACY_ID: &str = "com.aetherflow.builtin.twirl-legacy";
pub const SLANT_ID: &str = "com.aetherflow.builtin.slant";
pub const REDUCE_INTERLACE_FLICKER_ID: &str = "com.aetherflow.builtin.reduce-interlace-flicker";
pub const FAST_RADIAL_BLUR_ID: &str = "com.aetherflow.builtin.fast-radial-blur";
pub const PULSED_RIPPLE_ID: &str = "com.aetherflow.builtin.pulsed-ripple";
pub const TRANSFORM_EFFECT_ID: &str = "com.aetherflow.builtin.transform";
pub const CORNER_PIN_ID: &str = "com.aetherflow.builtin.corner-pin";
pub const OPTICS_COMPENSATION_ID: &str = "com.aetherflow.builtin.optics-compensation";
pub const TILE_GRID_ID: &str = "com.aetherflow.builtin.tile-grid";
pub const MAGNIFY_ID: &str = "com.aetherflow.builtin.magnify";
pub const CHANGE_TO_COLOR_ID: &str = "com.aetherflow.builtin.change-to-color";
pub const LEVELS_INDIVIDUAL_ID: &str = "com.aetherflow.builtin.levels-individual";
pub const OCIO_CDL_TRANSFORM_ID: &str = "com.aetherflow.builtin.ocio-cdl-transform";
pub const BROADCAST_COLORS_ID: &str = "com.aetherflow.builtin.broadcast-colors";
pub const CHANGE_COLOR_ID: &str = "com.aetherflow.builtin.change-color";
pub const MATTE_CHOKER_ID: &str = "com.aetherflow.builtin.matte-choker";
pub const LIGHT_SWEEP_ID: &str = "com.aetherflow.builtin.light-sweep";
pub const LENS_DISTORTION_ID: &str = "com.aetherflow.builtin.lens-distortion";
pub const SCALED_TILES_ID: &str = "com.aetherflow.builtin.scaled-tiles";
pub const BEAM_ID: &str = "com.aetherflow.builtin.beam";
pub const RIPPLE_ID: &str = "com.aetherflow.builtin.ripple";
pub const FOUR_COLOR_GRADIENT_ID: &str = "com.aetherflow.builtin.four-color-gradient";
pub const ELLIPSE_ID: &str = "com.aetherflow.builtin.ellipse";
pub const CHECKERBOARD_ID: &str = "com.aetherflow.builtin.checkerboard";
pub const GRID_ID: &str = "com.aetherflow.builtin.grid";
pub const CIRCLE_ID: &str = "com.aetherflow.builtin.circle";
pub const TWIRL_ID: &str = "com.aetherflow.builtin.twirl";
pub const SPHERIZE_ID: &str = "com.aetherflow.builtin.spherize";
pub const BULGE_ID: &str = "com.aetherflow.builtin.bulge";
pub const OFFSET_ID: &str = "com.aetherflow.builtin.offset";
pub const POLAR_COORDINATES_ID: &str = "com.aetherflow.builtin.polar-coordinates";
pub const MIRROR_ID: &str = "com.aetherflow.builtin.mirror";
pub const HDR_COMPANDER_ID: &str = "com.aetherflow.builtin.hdr-compander";
pub const HDR_HIGHLIGHT_COMPRESSION_ID: &str = "com.aetherflow.builtin.hdr-highlight-compression";
pub const OUT_OF_RANGE_DISPLAY_ID: &str = "com.aetherflow.builtin.out-of-range-display";
pub const SCALE_WIPE_ID: &str = "com.aetherflow.builtin.scale-wipe";
pub const RADIAL_SCALE_WIPE_ID: &str = "com.aetherflow.builtin.radial-scale-wipe";
pub const LIGHT_WIPE_ID: &str = "com.aetherflow.builtin.light-wipe";
pub const NOISE_HLS_ID: &str = "com.aetherflow.builtin.noise-hls";
pub const NOISE_HLS_AUTO_ID: &str = "com.aetherflow.builtin.noise-hls-auto";
pub const CHANNEL_COMBINER_ID: &str = "com.aetherflow.builtin.channel-combiner";
pub const NOISE_ALPHA_ID: &str = "com.aetherflow.builtin.noise-alpha";
pub const MEDIAN_ID: &str = "com.aetherflow.builtin.median";
pub const DUST_SCRATCHES_ID: &str = "com.aetherflow.builtin.dust-scratches";
pub const BLOCK_DISSOLVE_ID: &str = "com.aetherflow.builtin.block-dissolve";
pub const IRIS_WIPE_ID: &str = "com.aetherflow.builtin.iris-wipe";
pub const GRID_WIPE_ID: &str = "com.aetherflow.builtin.grid-wipe";
pub const LINE_SWEEP_ID: &str = "com.aetherflow.builtin.line-sweep";
pub const MULTI_TONE_TINT_ID: &str = "com.aetherflow.builtin.multi-tone-tint";
pub const CONVOLUTION_KERNEL_ID: &str = "com.aetherflow.builtin.convolution-kernel";
pub const MOSAIC_ID: &str = "com.aetherflow.builtin.mosaic";
pub const SIMPLE_CHOKER_ID: &str = "com.aetherflow.builtin.simple-choker";
pub const CHANNEL_OFFSET_ID: &str = "com.aetherflow.builtin.channel-offset";
pub const LEAVE_COLOR_ID: &str = "com.aetherflow.builtin.leave-color";
pub const VIDEO_LIMITER_ID: &str = "com.aetherflow.builtin.video-limiter";
pub const RADIAL_BLUR_ID: &str = "com.aetherflow.builtin.radial-blur";
pub const KALEIDOSCOPE_ID: &str = "com.aetherflow.builtin.kaleidoscope";
pub const UNSHARP_MASK_ID: &str = "com.aetherflow.builtin.unsharp-mask";
pub const MINIMAX_ID: &str = "com.aetherflow.builtin.minimax";
pub const COLOR_EMBOSS_ID: &str = "com.aetherflow.builtin.color-emboss";
pub const VIGNETTE_ID: &str = "com.aetherflow.builtin.vignette";
pub const SCATTER_ID: &str = "com.aetherflow.builtin.scatter";
pub const STROBE_LIGHT_ID: &str = "com.aetherflow.builtin.strobe-light";
pub const REMOVE_COLOR_MATTING_ID: &str = "com.aetherflow.builtin.remove-color-matting";
pub const GAMMA_PEDESTAL_GAIN_ID: &str = "com.aetherflow.builtin.gamma-pedestal-gain";
pub const PHOTO_FILTER_ID: &str = "com.aetherflow.builtin.photo-filter";
pub const FIND_EDGES_ID: &str = "com.aetherflow.builtin.find-edges";
pub const NOISE_ID: &str = "com.aetherflow.builtin.noise";
pub const COLOR_BALANCE_HLS_ID: &str = "com.aetherflow.builtin.color-balance-hls";
pub const EMBOSS_ID: &str = "com.aetherflow.builtin.emboss";
pub const SOLID_COMPOSITE_ID: &str = "com.aetherflow.builtin.solid-composite";
pub const LINEAR_WIPE_ID: &str = "com.aetherflow.builtin.linear-wipe";
pub const RADIAL_WIPE_ID: &str = "com.aetherflow.builtin.radial-wipe";
pub const VENETIAN_BLINDS_ID: &str = "com.aetherflow.builtin.venetian-blinds";
pub const FILL_ID: &str = "com.aetherflow.builtin.fill";
pub const CHANNEL_MIXER_ID: &str = "com.aetherflow.builtin.channel-mixer";
pub const SHARPEN_ID: &str = "com.aetherflow.builtin.sharpen";
pub const UNMULT_ID: &str = "com.aetherflow.builtin.unmult";
pub const ROUGHEN_EDGES_ID: &str = "com.aetherflow.builtin.roughen-edges";
pub const REPEAT_TILE_ID: &str = "com.aetherflow.builtin.repeat-tile";

pub(crate) fn uses_layer_space(kind: &str) -> bool {
    matches!(
        kind,
        ROUGHEN_EDGES_ID
            | REPEAT_TILE_ID
            | FRACTAL_NOISE_ID
            | LINEAR_WIPE_ID
            | RADIAL_WIPE_ID
            | VENETIAN_BLINDS_ID
            | VIGNETTE_ID
            | RADIAL_BLUR_ID
            | KALEIDOSCOPE_ID
            | BLOCK_DISSOLVE_ID
            | IRIS_WIPE_ID
            | GRID_WIPE_ID
            | LINE_SWEEP_ID
            | LINE_REMOVAL_ID
            | SERRATED_WIPE_ID
            | TWIST_WIPE_ID
            | GLASS_WIPE_ID
            | WARP_ID
            | PAGE_CURL_ID
            | SURFACE_SPOTLIGHT_ID
            | BASIC_3D_ID
            | BEVEL_EDGES_ID
            | RADIAL_SHADOW_ID
            | ADVANCED_LIGHTNING_ID
            | WARP_DISSOLVE_ID
            | BLOCK_REVEAL_ID
            | LUMINANCE_IMAGE_WIPE_ID
            | CURL_NOISE_ID
            | HEXAGONAL_TILES_ID
            | FILM_BURN_ID
            | NOISE_HLS_ID
            | NOISE_HLS_AUTO_ID
            | SCALE_WIPE_ID
            | RADIAL_SCALE_WIPE_ID
            | LIGHT_WIPE_ID
            | MIRROR_ID
            | OFFSET_ID
            | POLAR_COORDINATES_ID
            | CHECKERBOARD_ID
            | FOUR_COLOR_GRADIENT_ID
            | ELLIPSE_ID
            | BEAM_ID
            | RIPPLE_ID
            | VARIABLE_RADIAL_BLUR_ID
            | CAMERA_LENS_BLUR_ID
            | WAVE_WARP_ID
            | EYEDROPPER_FILL_ID
            | RADIO_WAVES_ID
            | PERSPECTIVE_PIN_ID
            | WOVEN_THREADS_ID
            | FRACTAL_ID
            | DUAL_LENS_WARP_ID
            | LIGHT_RAYS_ID
            | RADIAL_LIGHT_BURST_ID
            | LENS_FLARE_ID
            | CELL_PATTERN_ID
            | FLEXIBLE_BEND_ID
            | TWO_POINT_BEND_ID
            | DIRECTIONAL_SMEAR_ID
            | SPLIT_WARP_ID
            | DUAL_SPLIT_WARP_ID
            | CHANNEL_BLUR_ID
            | CROSS_BLUR_ID
            | BILATERAL_BLUR_ID
            | SMART_BLUR_ID
            | TWIRL_LEGACY_ID
            | SLANT_ID
            | REDUCE_INTERLACE_FLICKER_ID
            | FAST_RADIAL_BLUR_ID
            | PULSED_RIPPLE_ID
            | TRANSFORM_EFFECT_ID
            | CORNER_PIN_ID
            | OPTICS_COMPENSATION_ID
            | TILE_GRID_ID
            | MAGNIFY_ID
            | LENS_DISTORTION_ID
            | LIGHT_SWEEP_ID
            | SCALED_TILES_ID
            | GRID_ID
            | CIRCLE_ID
            | TWIRL_ID
            | SPHERIZE_ID
            | BULGE_ID
    )
}

pub const CATALOG: &[(&str, &str, &str)] = &[
    (
        "camera_tracker",
        "3D Camera Tracker",
        "Tracking & Stabilization",
    ),
    ("roto_brush", "Roto Brush", "Keying"),
    ("luma_key", "Luma Key", "Keying"),
    ("chroma_key", "Chroma Key", "Keying"),
    (UNMULT_ID, "Unmult", "Keying"),
    (ROUGHEN_EDGES_ID, "Roughen Edges", "Stylize"),
    (REPEAT_TILE_ID, "Repeat Tile", "Distort"),
    ("blur", "Blur", "Blur & Glow"),
    (SHARPEN_ID, "Sharpen", "Blur & Glow"),
    (GAUSSIAN_BLUR_ID, "Gaussian Blur", "Blur & Glow"),
    (FAST_BOX_BLUR_ID, "Fast Box Blur", "Blur & Glow"),
    (
        BUILTIN_DIRECTIONAL_BLUR_ID,
        "Directional Blur",
        "Blur & Glow",
    ),
    (BUILTIN_DROP_SHADOW_ID, "Drop Shadow", "Blur & Glow"),
    ("glow", "Glow", "Blur & Glow"),
    ("gradient", "Gradient Ramp", "Generate"),
    (FILL_ID, "Fill", "Generate"),
    ("turbulence_noise", "Turbulence Noise", "Generate"),
    (FRACTAL_NOISE_ID, "Fractal Noise", "Generate"),
    ("voronoi", "Voronoi Noise", "Generate"),
    ("density_instance", "Volume Instance", "Generate"),
    ("rain_glass", "Rain on Glass", "Distort"),
    ("density3d", "Density 3D · Preview", "Generate"),
    ("particles3d", "Particles 3D", "Generate"),
    ("particles", "Particles", "Generate"),
    ("turbulence_distort", "Turbulent Displace", "Distort"),
    ("wave", "Wave", "Distort"),
    ("fractal_distort", "Fractal Displace", "Distort"),
    (CHANNEL_MIXER_ID, "Channel Mixer", "Color"),
    (POSTERIZE_ID, "Posterize", "Stylize"),
    (THRESHOLD_ID, "Threshold", "Stylize"),
    (BRIGHTNESS_CONTRAST_ID, "Brightness & Contrast", "Color"),
    (VIBRANCE_ID, "Vibrance", "Color"),
    (BLACK_WHITE_ID, "Black & White", "Color"),
    (TRITONE_ID, "Tritone", "Color"),
    (SHIFT_CHANNELS_ID, "Shift Channels", "Color"),
    (COLOR_BALANCE_ID, "Color Balance", "Color"),
    (LINEAR_WIPE_ID, "Linear Wipe", "Transition"),
    (RADIAL_WIPE_ID, "Radial Wipe", "Transition"),
    (VENETIAN_BLINDS_ID, "Venetian Blinds", "Transition"),
    (COLOR_BALANCE_HLS_ID, "Color Balance (HLS)", "Color"),
    (EMBOSS_ID, "Emboss", "Stylize"),
    (SOLID_COMPOSITE_ID, "Solid Composite", "Color"),
    (CHANNEL_THRESHOLD_ID, "Channel Threshold", "Stylize"),
    (RGB_THRESHOLD_ID, "RGB Threshold", "Stylize"),
    (
        GAUSSIAN_BLUR_LEGACY_ID,
        "Gaussian Blur (Legacy)",
        "Blur & Glow",
    ),
    (WARP_ID, "Warp", "Distort"),
    (PAGE_CURL_ID, "Page Curl", "Distort"),
    (PALETTE_MAP_ID, "Palette Map", "Stylize"),
    (GLASS_RELIEF_ID, "Glass Relief", "Stylize"),
    (PLASTIC_SHADING_ID, "Plastic Shading", "Stylize"),
    (RAINFALL_ID, "Rainfall", "Simulation"),
    (SNOWFALL_ID, "Snowfall", "Simulation"),
    (WATER_RIPPLES_ID, "Water Ripples", "Simulation"),
    (WAVE_WORLD_ID, "Wave World", "Simulation"),
    (BUBBLES_ID, "Bubbles", "Simulation"),
    (STARFIELD_ID, "Starfield", "Simulation"),
    (SURFACE_FIBERS_ID, "Surface Fibers", "Simulation"),
    (CARD_WIPE_ID, "Card Wipe", "Transition"),
    (CYLINDER_WRAP_ID, "Cylinder Wrap", "Perspective"),
    (SPHERE_WRAP_ID, "Sphere Wrap", "Perspective"),
    (BEZIER_WARP_ID, "Bezier Warp", "Distort"),
    (ORGANIC_DISPLACEMENT_ID, "Organic Displacement", "Distort"),
    (DETAIL_UPSCALE_ID, "Detail-preserving Upscale", "Distort"),
    (SCREEN_KEY_ID, "Screen Key", "Keying"),
    (TIMECODE_OVERLAY_ID, "Timecode", "Text"),
    (NUMBERS_OVERLAY_ID, "Numbers", "Text"),
    (WRITE_ON_ID, "Write-on", "Generate"),
    (PAINT_BEADS_ID, "Paint Beads", "Generate"),
    (
        COLOR_PROFILE_CONVERTER_ID,
        "Color Profile Converter",
        "Utility",
    ),
    (PIXEL_SCATTER_ID, "Pixel Scatter", "Simulation"),
    (BALL_GRID_ID, "Ball Grid", "Simulation"),
    (SURFACE_SPOTLIGHT_ID, "Surface Spotlight", "Perspective"),
    (BASIC_3D_ID, "Basic 3D", "Perspective"),
    (COLOR_GRADING_ID, "Color Grading", "Color"),
    (ADD_GRAIN_ID, "Add Grain", "Noise & Grain"),
    (REMOVE_GRAIN_ID, "Remove Grain", "Noise & Grain"),
    (VR_BLUR_ID, "VR Blur", "Immersive Video"),
    (VR_DENOISE_ID, "VR De-Noise", "Immersive Video"),
    (VR_GLOW_ID, "VR Glow", "Immersive Video"),
    (VR_FRACTAL_NOISE_ID, "VR Fractal Noise", "Immersive Video"),
    (
        VR_COLOR_GRADIENTS_ID,
        "VR Color Gradients",
        "Immersive Video",
    ),
    (VR_DIGITAL_GLITCH_ID, "VR Digital Glitch", "Immersive Video"),
    (
        VR_PLANE_TO_SPHERE_ID,
        "VR Plane to Sphere",
        "Immersive Video",
    ),
    (
        VR_SPHERE_TO_PLANE_ID,
        "VR Sphere to Plane",
        "Immersive Video",
    ),
    (VR_CONVERTER_ID, "VR Converter", "Immersive Video"),
    (BEVEL_ALPHA_ID, "Bevel Alpha", "Perspective"),
    (BEVEL_EDGES_ID, "Bevel Edges", "Perspective"),
    (RADIAL_SHADOW_ID, "Radial Shadow", "Perspective"),
    (CARTOON_ID, "Cartoon", "Stylize"),
    (BRUSH_STROKES_ID, "Brush Strokes", "Stylize"),
    (VR_ROTATE_SPHERE_ID, "VR Rotate Sphere", "Immersive Video"),
    (VR_SHARPEN_ID, "VR Sharpen", "Immersive Video"),
    (
        VR_CHROMATIC_ABERRATIONS_ID,
        "VR Chromatic Aberrations",
        "Immersive Video",
    ),
    (ADVANCED_LIGHTNING_ID, "Advanced Lightning", "Generate"),
    (WARP_DISSOLVE_ID, "Warp Dissolve", "Transition"),
    (CINEON_CONVERTER_ID, "Cineon Converter", "Color"),
    (BLOCK_REVEAL_ID, "Block Reveal", "Stylize"),
    (
        LUMINANCE_IMAGE_WIPE_ID,
        "Luminance Image Wipe",
        "Transition",
    ),
    (SERRATED_WIPE_ID, "Serrated Wipe", "Transition"),
    (TWIST_WIPE_ID, "Twist Wipe", "Transition"),
    (GLASS_WIPE_ID, "Glass Wipe", "Transition"),
    (AUTO_LEVELS_ID, "Auto Levels", "Color"),
    (AUTO_CONTRAST_ID, "Auto Contrast", "Color"),
    (AUTO_COLOR_ID, "Auto Color", "Color"),
    (EQUALIZE_ID, "Equalize", "Color"),
    (CURL_NOISE_ID, "Curl Noise", "Noise & Grain"),
    (HEXAGONAL_TILES_ID, "Hexagonal Tiles", "Stylize"),
    (FILM_BURN_ID, "Film Burn", "Stylize"),
    (MEDIAN_LEGACY_ID, "Median (Legacy)", "Noise & Grain"),
    (LINE_REMOVAL_ID, "Line Removal", "Keying"),
    (REFINE_SOFT_MATTE_ID, "Refine Soft Matte", "Matte"),
    (REFINE_HARD_MATTE_ID, "Refine Hard Matte", "Matte"),
    (SOURCE_COMPOSITE_ID, "Source Composite", "Color"),
    (COLOR_KEY_ID, "Color Key", "Keying"),
    (KEY_CLEANER_ID, "Key Cleaner", "Keying"),
    (COLOR_RANGE_ID, "Color Range", "Keying"),
    (COLOR_DIFFERENCE_KEY_ID, "Color Difference Key", "Keying"),
    (SPILL_SUPPRESSOR_ID, "Spill Suppressor", "Keying"),
    (
        ADVANCED_SPILL_SUPPRESSOR_ID,
        "Advanced Spill Suppressor",
        "Keying",
    ),
    (EXTRACT_ID, "Extract", "Keying"),
    (LINEAR_COLOR_KEY_ID, "Linear Color Key", "Keying"),
    (
        VARIABLE_RADIAL_BLUR_ID,
        "Variable Radial Blur",
        "Blur & Glow",
    ),
    (CAMERA_LENS_BLUR_ID, "Camera Lens Blur", "Blur & Glow"),
    (SELECTIVE_COLOR_ID, "Selective Color", "Color"),
    (COLORAMA_ID, "Colorama", "Color"),
    (WAVE_WARP_ID, "Wave Warp", "Distort"),
    (EYEDROPPER_FILL_ID, "Eyedropper Fill", "Generate"),
    (RADIO_WAVES_ID, "Radio Waves", "Generate"),
    (PERSPECTIVE_PIN_ID, "Perspective Pin", "Distort"),
    (WOVEN_THREADS_ID, "Woven Threads", "Generate"),
    (FRACTAL_ID, "Fractal", "Generate"),
    (DUAL_LENS_WARP_ID, "Dual Lens Warp", "Distort"),
    (LIGHT_RAYS_ID, "Light Rays", "Generate"),
    (RADIAL_LIGHT_BURST_ID, "Radial Light Burst", "Generate"),
    (LENS_FLARE_ID, "Lens Flare", "Generate"),
    (CELL_PATTERN_ID, "Cell Pattern", "Generate"),
    (FLEXIBLE_BEND_ID, "Flexible Bend", "Distort"),
    (TWO_POINT_BEND_ID, "Two-Point Bend", "Distort"),
    (DIRECTIONAL_SMEAR_ID, "Directional Smear", "Distort"),
    (SPLIT_WARP_ID, "Split Warp", "Distort"),
    (DUAL_SPLIT_WARP_ID, "Dual Split Warp", "Distort"),
    (COLOR_NEUTRALIZER_ID, "Color Neutralizer", "Color"),
    (SHADOW_HIGHLIGHT_ID, "Shadow/Highlight", "Color"),
    (CHANNEL_BLUR_ID, "Channel Blur", "Blur & Glow"),
    (CROSS_BLUR_ID, "Cross Blur", "Blur & Glow"),
    (BILATERAL_BLUR_ID, "Bilateral Blur", "Blur & Glow"),
    (SMART_BLUR_ID, "Smart Blur", "Blur & Glow"),
    (TWIRL_LEGACY_ID, "Twirl (Legacy)", "Distort"),
    (SLANT_ID, "Slant", "Distort"),
    (
        REDUCE_INTERLACE_FLICKER_ID,
        "Reduce Interlace Flicker",
        "Blur & Glow",
    ),
    (FAST_RADIAL_BLUR_ID, "Fast Radial Blur", "Blur & Glow"),
    (PULSED_RIPPLE_ID, "Pulsed Ripple", "Distort"),
    (TRANSFORM_EFFECT_ID, "Transform", "Distort"),
    (CORNER_PIN_ID, "Corner Pin", "Distort"),
    (OPTICS_COMPENSATION_ID, "Optics Compensation", "Distort"),
    (TILE_GRID_ID, "Tile Grid", "Distort"),
    (MAGNIFY_ID, "Magnify", "Distort"),
    (CHANGE_TO_COLOR_ID, "Change to Color", "Color"),
    (
        LEVELS_INDIVIDUAL_ID,
        "Levels (Individual Controls)",
        "Color",
    ),
    (OCIO_CDL_TRANSFORM_ID, "OCIO CDL Transform", "Color"),
    (BROADCAST_COLORS_ID, "Broadcast Colors", "Color"),
    (CHANGE_COLOR_ID, "Change Color", "Color"),
    (MATTE_CHOKER_ID, "Matte Choker", "Keying"),
    (LIGHT_SWEEP_ID, "Light Sweep", "Generate"),
    (LENS_DISTORTION_ID, "Lens Distortion", "Distort"),
    (SCALED_TILES_ID, "Scaled Tiles", "Distort"),
    (BEAM_ID, "Beam", "Generate"),
    (RIPPLE_ID, "Ripple", "Distort"),
    (FOUR_COLOR_GRADIENT_ID, "4-Color Gradient", "Generate"),
    (ELLIPSE_ID, "Ellipse", "Generate"),
    (CHECKERBOARD_ID, "Checkerboard", "Generate"),
    (GRID_ID, "Grid", "Generate"),
    (CIRCLE_ID, "Circle", "Generate"),
    (TWIRL_ID, "Twirl", "Distort"),
    (SPHERIZE_ID, "Spherize", "Distort"),
    (BULGE_ID, "Bulge", "Distort"),
    (OFFSET_ID, "Offset", "Distort"),
    (POLAR_COORDINATES_ID, "Polar Coordinates", "Distort"),
    (MIRROR_ID, "Mirror", "Distort"),
    (HDR_COMPANDER_ID, "HDR Compander", "Color"),
    (
        HDR_HIGHLIGHT_COMPRESSION_ID,
        "HDR Highlight Compression",
        "Color",
    ),
    (OUT_OF_RANGE_DISPLAY_ID, "Out-of-Range Display", "Color"),
    (SCALE_WIPE_ID, "Scale Wipe", "Transition"),
    (RADIAL_SCALE_WIPE_ID, "Radial Scale Wipe", "Transition"),
    (LIGHT_WIPE_ID, "Light Wipe", "Transition"),
    (NOISE_HLS_ID, "Noise HLS", "Generate"),
    (NOISE_HLS_AUTO_ID, "Noise HLS Auto", "Generate"),
    (CHANNEL_COMBINER_ID, "Channel Combiner", "Color"),
    (NOISE_ALPHA_ID, "Noise Alpha", "Generate"),
    (MEDIAN_ID, "Median", "Stylize"),
    (DUST_SCRATCHES_ID, "Dust & Scratches", "Stylize"),
    (BLOCK_DISSOLVE_ID, "Block Dissolve", "Transition"),
    (IRIS_WIPE_ID, "Iris Wipe", "Transition"),
    (GRID_WIPE_ID, "Grid Wipe", "Transition"),
    (LINE_SWEEP_ID, "Line Sweep", "Transition"),
    (MULTI_TONE_TINT_ID, "Multi-Tone Tint", "Color"),
    (CONVOLUTION_KERNEL_ID, "Convolution Kernel", "Color"),
    (MOSAIC_ID, "Mosaic", "Stylize"),
    (SIMPLE_CHOKER_ID, "Simple Choker", "Keying"),
    (CHANNEL_OFFSET_ID, "Channel Offset", "Color"),
    (LEAVE_COLOR_ID, "Leave Color", "Color"),
    (VIDEO_LIMITER_ID, "Video Limiter", "Color"),
    (RADIAL_BLUR_ID, "Radial Blur", "Blur & Glow"),
    (KALEIDOSCOPE_ID, "Kaleidoscope", "Stylize"),
    (UNSHARP_MASK_ID, "Unsharp Mask", "Blur & Glow"),
    (MINIMAX_ID, "Minimax", "Color"),
    (COLOR_EMBOSS_ID, "Color Emboss", "Stylize"),
    (VIGNETTE_ID, "Vignette", "Stylize"),
    (SCATTER_ID, "Scatter", "Stylize"),
    (STROBE_LIGHT_ID, "Strobe Light", "Stylize"),
    (ARITHMETIC_ID, "Arithmetic", "Color"),
    (REMOVE_COLOR_MATTING_ID, "Remove Color Matting", "Color"),
    (GAMMA_PEDESTAL_GAIN_ID, "Gamma/Pedestal/Gain", "Color"),
    (PHOTO_FILTER_ID, "Photo Filter", "Color"),
    (FIND_EDGES_ID, "Find Edges", "Stylize"),
    (NOISE_ID, "Noise", "Generate"),
    ("exposure", "Exposure", "Color"),
    ("contrast", "Contrast", "Color"),
    ("saturation", "Saturation", "Color"),
    ("studio.aetherflow.color-gain", "Color Gain", "Color"),
    ("studio.aetherflow.invert", "Invert", "Color"),
    ("studio.aetherflow.exposure", "Exposure", "Color"),
    ("studio.aetherflow.grayscale", "Grayscale", "Color"),
    ("studio.aetherflow.contrast", "Contrast", "Color"),
    ("studio.aetherflow.saturation", "Saturation", "Color"),
    (
        "studio.aetherflow.hue",
        "Hue Rotate (Legacy)",
        "Legacy Color",
    ),
    ("studio.aetherflow.levels", "Levels", "Color"),
    (
        "studio.aetherflow.hue-saturation",
        "Hue/Saturation",
        "Color",
    ),
    ("studio.aetherflow.tint", "Tint", "Color"),
    ("studio.aetherflow.curves", "Curves", "Color"),
    ("hue", "Hue", "Color"),
    ("grayscale", "Grayscale", "Color"),
    ("invert", "Invert", "Color"),
    ("tint", "Tint", "Color"),
    ("curves", "Curves", "Color"),
];

/// Display catalog collapses legacy aliases when a canonical manifest-backed
/// effect is available, while keeping those IDs valid in saved documents.
pub fn menu_catalog() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    CATALOG.iter().copied().filter(|(id, _, _)| {
        crate::plugin_api::external_replacement_for_legacy_effect(id)
            .is_none_or(|replacement| crate::plugin_api::bundled_manifest(replacement).is_none())
    })
}
/// Alternate artist search vocabulary for canonical stock effects. Search
/// aliases never create a second effect ID or switch a saved mode implicitly.
pub fn search_aliases(kind:&str)->&'static str{
    if kind==FRACTAL_NOISE_ID{"marble marbling pitting pits mineral veins scratches scratch hairline gouge abrasion"}else{""}
}
/// Resolve a user-facing name while retaining the original ID for unavailable custom effects.
pub fn display_name(kind: &str) -> std::borrow::Cow<'_, str> {
    use crate::plugin_api;
    use std::borrow::Cow;

    if let Some((_, name, _)) = CATALOG.iter().find(|entry| entry.0 == kind) {
        return Cow::Borrowed(name);
    }
    if let Some(manifest) = plugin_api::external_effect_manifest(kind) {
        return Cow::Owned(manifest.name);
    }
    plugin_api::bundled_manifest(kind)
        .or_else(|| plugin_api::shipped_external_effect_manifest(kind))
        .or_else(|| plugin_api::shipped_gpu_effect_manifest(kind))
        .map_or(Cow::Borrowed(kind), |manifest| {
            Cow::Borrowed(&manifest.name)
        })
}

#[cfg(test)]
#[test]
fn effect_display_names_cover_legacy_shipped_and_unknown_effects() {
    assert_eq!(display_name("gradient"), "Gradient Ramp");
    assert_eq!(display_name(GRADIENT_PACKAGE_ID), "Gradient Ramp");
    assert_eq!(
        display_name("com.aetherflow.builtin.voronoi-noise"),
        "Voronoi Noise"
    );
    assert_eq!(display_name(BUILTIN_DROP_SHADOW_ID), "Drop Shadow");
    assert_eq!(display_name("studio.aetherflow.hue"), "Hue Rotate (Legacy)");
    assert_eq!(display_name("example.unavailable"), "example.unavailable");
}

pub fn spatial(e: &Effect) -> bool {
    ![
        UNMULT_ID,
        CHANNEL_MIXER_ID,
        POSTERIZE_ID,
        THRESHOLD_ID,
        BRIGHTNESS_CONTRAST_ID,
        VIBRANCE_ID,
        BLACK_WHITE_ID,
        TRITONE_ID,
        SHIFT_CHANNELS_ID,
        COLOR_BALANCE_ID,
        COLOR_BALANCE_HLS_ID,
        CHANNEL_THRESHOLD_ID,
        RGB_THRESHOLD_ID,
        ARITHMETIC_ID,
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
        SELECTIVE_COLOR_ID,
        COLORAMA_ID,
        COLOR_NEUTRALIZER_ID,
        SHADOW_HIGHLIGHT_ID,
        CHANGE_TO_COLOR_ID,
        LEVELS_INDIVIDUAL_ID,
        OCIO_CDL_TRANSFORM_ID,
        CHANGE_COLOR_ID,
        BROADCAST_COLORS_ID,
        HDR_COMPANDER_ID,
        HDR_HIGHLIGHT_COMPRESSION_ID,
        OUT_OF_RANGE_DISPLAY_ID,
        NOISE_HLS_ID,
        NOISE_HLS_AUTO_ID,
        CHANNEL_COMBINER_ID,
        NOISE_ALPHA_ID,
        MULTI_TONE_TINT_ID,
        CHANNEL_OFFSET_ID,
        LEAVE_COLOR_ID,
        VIDEO_LIMITER_ID,
        STROBE_LIGHT_ID,
        VIGNETTE_ID,
        REMOVE_COLOR_MATTING_ID,
        GAMMA_PEDESTAL_GAIN_ID,
        PHOTO_FILTER_ID,
        "tint",
        "curves",
        "exposure",
        "invert",
        "grayscale",
        "contrast",
        "saturation",
        "hue",
        "studio.aetherflow.color-gain",
        "studio.aetherflow.invert",
        "studio.aetherflow.exposure",
        "studio.aetherflow.grayscale",
        "studio.aetherflow.contrast",
        "studio.aetherflow.saturation",
        "studio.aetherflow.hue",
        "studio.aetherflow.levels",
        "studio.aetherflow.hue-saturation",
        "studio.aetherflow.tint",
        "studio.aetherflow.curves",
    ]
    .contains(&e.kind.as_str())
}
pub fn extended(e: &Effect) -> bool {
    !e.animation.is_empty()
        || !e.expressions.is_empty()
        || !["camera_tracker", "exposure", "invert", "grayscale"].contains(&e.kind.as_str())
}
pub fn range(kind: &str) -> std::ops::RangeInclusive<f64> {
    match kind {
        "exposure" => -8.0..=8.,
        "blur" => 0.0..=100.,
        "glow" => 0.0..=5.,
        "particles" => 0.0..=500.,
        "turbulence_distort" | "wave" | "fractal_distort" => 0.0..=200.,
        "contrast" | "saturation" => 0.0..=3.,
        _ if crate::plugin_api::bundled_manifest(kind).is_some() => {
            crate::plugin_api::bundled_manifest(kind)
                .and_then(|manifest| {
                    manifest
                        .parameters
                        .iter()
                        .find(|parameter| parameter.id == "amount")
                })
                .and_then(|parameter| {
                    Some((
                        parameter.minimum.as_ref()?.as_f64()?,
                        parameter.maximum.as_ref()?.as_f64()?,
                    ))
                })
                .map_or(0.0..=1.0, |(minimum, maximum)| minimum..=maximum)
        }
        _ if crate::plugin_api::external_effect_manifest(kind).is_some() => {
            crate::plugin_api::external_effect_manifest(kind)
                .and_then(|manifest| {
                    manifest
                        .parameters
                        .into_iter()
                        .find(|parameter| parameter.id == "amount")
                })
                .and_then(|parameter| {
                    Some((parameter.minimum?.as_f64()?, parameter.maximum?.as_f64()?))
                })
                .map_or(0.0..=1.0, |(minimum, maximum)| minimum..=maximum)
        }
        BUILTIN_DIRECTIONAL_BLUR_ID
        | BUILTIN_DROP_SHADOW_ID
        | ROUGHEN_EDGES_ID
        | SHARPEN_ID
        | GAUSSIAN_BLUR_ID
        | FAST_BOX_BLUR_ID
        | NOISE_ID => crate::plugin_api::shipped_gpu_effect_manifest(kind)
            .and_then(|manifest| manifest.parameters.iter().find(|p| p.id == "amount"))
            .and_then(|parameter| {
                Some(parameter.minimum.as_ref()?.as_f64()?..=parameter.maximum.as_ref()?.as_f64()?)
            })
            .expect("shipped spatial effect has bounded amount"),
        "hue" | "studio.aetherflow.hue-saturation" => -180.0..=180.,
        _ => 0.0..=1.,
    }
}
pub fn default_effect(kind: &str) -> Effect {
    let mut params: std::collections::BTreeMap<String, f64> =
        if let Some(manifest) = crate::plugin_api::external_effect_manifest(kind) {
            manifest
                .parameters
                .iter()
                .filter(|parameter| parameter.id != "amount")
                .filter_map(|parameter| {
                    parameter
                        .default
                        .as_f64()
                        .map(|value| (parameter.id.clone(), value))
                })
                .collect()
        } else if let Some(manifest) = crate::plugin_api::shipped_external_effect_manifest(kind) {
            manifest
                .parameters
                .iter()
                .filter(|parameter| parameter.id != "amount")
                .filter_map(|parameter| {
                    parameter
                        .default
                        .as_f64()
                        .map(|value| (parameter.id.clone(), value))
                })
                .collect()
        } else if kind == "studio.aetherflow.levels" {
            LEVELS_CHANNELS
                .iter()
                .flat_map(|channel| {
                    LEVELS_FIELDS
                        .iter()
                        .map(move |(suffix, default)| (format!("{channel}{suffix}"), *default))
                })
                .collect()
        } else if kind == "camera_tracker" {
            [
                ("minimum_points_per_frame".into(), 40.),
                ("initial_focal_length_px".into(), 1000.),
            ]
            .into_iter()
            .collect()
        } else {
            Default::default()
        };
    if matches!(
        kind,
        "turbulence_noise"
            | "voronoi"
            | "com.aetherflow.builtin.turbulence-noise"
            | "com.aetherflow.builtin.voronoi-noise"
    ) {
        // Persist the new default without changing old effects that relied on the implicit rate.
        params.insert("speed".into(), 0.);
    }
    if matches!(kind,"rain_glass"|"particles3d"|"density3d"|"density_instance") {
        params.extend(parameters(kind).into_iter().map(|(id,_,v,_,_)|(id.into(),v)));
    }
    if kind=="density3d"{params.remove("depth_clip");} // preserve legacy default representation
    // New Pitting controls remain implicit until an artist authors one.
    // A newly created ordinary Fractal Noise retains its prior representation.
    if kind==FRACTAL_NOISE_ID{params.retain(|name,_|!name.starts_with("pit_")&&!name.starts_with("marble_")&&!name.starts_with("scratch_"));}
    // Missing keys on saved Lens Lab instances retain their prior behavior.
    if kind=="rain_glass" {params.insert("flow_coupling".into(),0.9);}
    Effect {
        id: None,
        animation: Default::default(),
        expressions: Default::default(),
        simulation_bake: None,
        sprite_source: None,
        curve_emitter: None,
        particle_appearance: None,
        particle_over_life: None, rain_inputs:Default::default(),
        emitter_source: None,
        kind: kind.into(),
        enabled: true,
        amount: match kind {
            _ if crate::plugin_api::bundled_manifest(kind).is_some() => {
                crate::plugin_api::bundled_manifest(kind)
                    .and_then(|manifest| {
                        manifest
                            .parameters
                            .iter()
                            .find(|parameter| parameter.id == "amount")
                    })
                    .and_then(|parameter| parameter.default.as_f64())
                    .unwrap_or(1.0)
            }
            _ if crate::plugin_api::external_effect_manifest(kind).is_some() => {
                crate::plugin_api::external_effect_manifest(kind)
                    .and_then(|manifest| {
                        manifest
                            .parameters
                            .into_iter()
                            .find(|parameter| parameter.id == "amount")
                    })
                    .and_then(|parameter| parameter.default.as_f64())
                    .unwrap_or(1.0)
            }
            BUILTIN_DIRECTIONAL_BLUR_ID
            | BUILTIN_DROP_SHADOW_ID
            | ROUGHEN_EDGES_ID
            | SHARPEN_ID
            | GAUSSIAN_BLUR_ID
            | FAST_BOX_BLUR_ID
            | NOISE_ID => crate::plugin_api::shipped_gpu_effect_manifest(kind)
                .and_then(|manifest| manifest.parameters.iter().find(|p| p.id == "amount"))
                .and_then(|parameter| parameter.default.as_f64())
                .expect("shipped spatial effect has an amount default"),
            "exposure" | "hue" | "studio.aetherflow.hue-saturation" => 0.,
            "blur" => 8.,
            "particles" => 80.,
            "turbulence_distort" | "wave" | "fractal_distort" => 20.,
            _ => 1.,
        },
        params,
    }
}
/// (id, label, default, minimum, maximum)
pub fn parameters(kind: &str) -> Vec<(&'static str, &'static str, f64, f64, f64)> {
    match kind {
        "rain_glass"=>[crate::rain_glass::CONTROLS, &crate::atmos_cache::CONTROLS[1..]].concat(),
        "density_instance" => [crate::volume_instance::CONTROLS,crate::atmos_cache::CONTROLS].concat(),
        "density3d" => [crate::volume::CONTROLS,crate::volume::SCENE_CONTROLS,crate::atmos_cache::CONTROLS].concat(),
        "particles3d" => [crate::particles3d::CONTROLS,crate::atmos_cache::CONTROLS].concat(),
        "camera_tracker" => vec![
            (
                "minimum_points_per_frame",
                "Minimum Inliers per Frame",
                40.,
                8.,
                512.,
            ),
            (
                "initial_focal_length_px",
                "Initial Focal Length (px)",
                1000.,
                10.,
                100_000.,
            ),
        ],
        "luma_key" => crate::luma::parameters(),
        "chroma_key" => crate::chroma::parameters(),
        "tint" => vec![
            ("blackR", "Map Black R", 0., 0., 1.),
            ("blackG", "Map Black G", 0., 0., 1.),
            ("blackB", "Map Black B", 0., 0., 1.),
            ("whiteR", "Map White R", 1., 0., 1.),
            ("whiteG", "Map White G", 1., 0., 1.),
            ("whiteB", "Map White B", 1., 0., 1.),
        ],
        "curves" => vec![
            ("black", "Black", 0., 0., 1.),
            ("shadow", "Shadows", 0.25, 0., 1.),
            ("mid", "Midtones", 0.5, 0., 1.),
            ("light", "Highlights", 0.75, 0., 1.),
            ("white", "White", 1., 0., 1.),
        ],
        "glow" => vec![
            ("radius", "Radius", 12., 0., 100.),
            ("threshold", "Threshold", 0.6, 0., 1.),
            ("threshold_softness", "Threshold Softness", 0., 0., 1.),
        ],
        "gradient" => vec![
            ("ramp_shape", "Ramp Shape", 0.0, 0.0, 2.0),
            ("ramp_start_x", "Start X", 0.5, -16.0, 16.0),
            ("ramp_start_y", "Start Y", 0.0, -16.0, 16.0),
            ("ramp_end_x", "End X", 0.5, -16.0, 16.0),
            ("ramp_end_y", "End Y", 1.0, -16.0, 16.0),
            ("ramp_scatter", "Ramp Scatter", 0.0, 0.0, 100.0),
            ("angle", "Angle", 0., -360., 360.),
            ("center_x", "Center X", 0.5, 0., 1.),
            ("center_y", "Center Y", 0.5, 0., 1.),
            ("spread", "Spread", 1., 0.25, 2.),
            ("midpoint", "Midpoint", 0.5, 0.1, 0.9),
            ("redA", "Start R", 0.1, 0., 1.),
            ("greenA", "Start G", 0.05, 0., 1.),
            ("blueA", "Start B", 0.3, 0., 1.),
            ("redB", "End R", 0.9, 0., 1.),
            ("greenB", "End G", 0.5, 0., 1.),
            ("blueB", "End B", 1., 0., 1.),
        ],
        "turbulence_noise" => vec![
            ("scale", "Scale", 70., 2., 1000.),
            ("offset_x", "Offset X", 0., -100_000., 100_000.),
            ("offset_y", "Offset Y", 0., -100_000., 100_000.),
            ("rotation", "Rotation", 0., -360., 360.),
            ("speed", "Evolution", 0.2, -10., 10.),
            ("phase", "Phase", 0., -1000., 1000.),
            ("seed", "Seed", 1., 0., 65535.),
            ("octaves", "Octaves", 4., 1., 8.),
            ("lacunarity", "Lacunarity", 2., 1., 4.),
            ("persistence", "Persistence", 0.5, 0., 1.),
        ],
        "particles" => vec![
            ("size", "Size", 3., 1., 30.),
            ("speed", "Speed", 40., -500., 500.),
            ("seed", "Seed", 1., 0., 65535.),
            (
                "particle_system_version",
                "Particle System Version",
                0.,
                0.,
                2.,
            ),
            ("emitter_shape", "Emitter Shape", 0., 0., 3.),
            ("emitter_x", "Center Offset X", 0., -100000., 100000.),
            ("emitter_y", "Center Offset Y", 0., -100000., 100000.),
            ("emitter_width", "Box Width", 400., 0., 100000.),
            ("emitter_height", "Box Height", 240., 0., 100000.),
            ("emission_mode", "Emission Mode", 0., 0., 1.),
            ("rate", "Particles per Second", 20., 0.001, 1000.),
            ("start_time", "Start Time (s)", 0., 0., 1000000.),
            ("end_time", "End Time (s)", 10., 0.001, 1000000.),
            ("burst_count", "Burst Count", 100., 0., 100000.),
            ("burst_time", "Burst Time (s)", 0., 0., 1000000.),
            ("lifetime", "Lifetime (s)", 2., 0.001, 31536000.),
            ("velocity_x", "Velocity X (px/s)", 0., -100000., 100000.),
            ("velocity_y", "Velocity Y (px/s)", 40., -100000., 100000.),
            ("sprite_size", "Sprite Radius (px)", 3., 0.25, 100.),
        ],
        "voronoi" => vec![
            ("scale", "Scale", 70., 2., 1000.),
            ("offset_x", "Offset X", 0., -100_000., 100_000.),
            ("offset_y", "Offset Y", 0., -100_000., 100_000.),
            ("rotation", "Rotation", 0., -360., 360.),
            ("speed", "Evolution", 0.2, -10., 10.),
            ("phase", "Phase", 0., -1000., 1000.),
            ("jitter", "Jitter", 1., 0., 1.),
            ("seed", "Seed", 1., 0., 65535.),
        ],
        "turbulence_distort" | "fractal_distort" | "wave" => vec![
            ("scale", "Scale", 70., 2., 1000.),
            ("speed", "Evolution", 0.2, -10., 10.),
            ("seed", "Seed", 1., 0., 65535.),
        ],
        _ => vec![],
    }
}

const LEVELS_CHANNELS: &[&str] = &["rgb", "red", "green", "blue", "alpha"];
const LEVELS_FIELDS: &[(&str, f64)] = &[
    ("InputBlack", 0.0),
    ("InputWhite", 1.0),
    ("Gamma", 1.0),
    ("OutputBlack", 0.0),
    ("OutputWhite", 1.0),
    ("ClipBlack", 1.0),
    ("ClipWhite", 1.0),
];

fn levels_parameter_spec(kind: &str, name: &str) -> Option<(f64, f64, f64, bool)> {
    if kind != "studio.aetherflow.levels" {
        return None;
    }
    for channel in LEVELS_CHANNELS {
        let Some(suffix) = name.strip_prefix(channel) else {
            continue;
        };
        let default = LEVELS_FIELDS.iter().find(|field| field.0 == suffix)?.1;
        if matches!(suffix, "ClipBlack" | "ClipWhite") {
            return Some((default, 0.0, 1.0, true));
        }
        if suffix == "Gamma" {
            return Some((default, 0.01, 10.0, false));
        }
        let alpha = *channel == "alpha";
        return Some((
            default,
            if alpha { 0.0 } else { -16.0 },
            if alpha { 1.0 } else { 16.0 },
            false,
        ));
    }
    None
}

/// Integer controls that represent switches must stay on discrete Hold keys.
pub fn parameter_requires_hold(kind: &str, name: &str) -> bool {
    if matches!(kind,"particles3d"|"density3d"|"density_instance")&&matches!(name,"freeze_state"|"freeze_frame"){return true;}
    if kind=="density_instance" {return name=="depth_clip";}
    if kind=="rain_glass"{return name=="freeze_frame"||crate::rain_glass::discrete(name);}
    if kind=="density3d" {return crate::volume::discrete(name);}
    if kind == "particles3d" { return crate::particles3d::discrete(name); }
    (is_gradient(kind) && name == "ramp_shape")
        || levels_parameter_spec(kind, name).is_some_and(|(_, _, _, integer)| integer)
        || (kind == "studio.aetherflow.hue-saturation" && name == "colorize")
        || (kind == BUILTIN_DROP_SHADOW_ID && name == "shadow_only")
        || (kind == CHANNEL_MIXER_ID && name == "monochrome")
        || (matches!(kind, GAUSSIAN_BLUR_ID | FAST_BOX_BLUR_ID)
            && matches!(name, "dimensions" | "repeat_edge"))
        || (kind == FAST_BOX_BLUR_ID && name == "iterations")
        || (kind == FRACTAL_NOISE_ID
            && matches!(
                name,
                "fractal_type"
                    | "noise_type"
                    | "overflow"
                    | "blend_mode"
                    | "invert"
                    | "uniform_scale"
                    | "perspective"
                    | "center_subscale"
                    | "cycle_enabled"
                    | "cycle"
                    | "seed"
                    | "tile_cells"
            ))
        || (kind == BRIGHTNESS_CONTRAST_ID && name == "use_legacy")
        || (kind == BLACK_WHITE_ID && name == "tint")
        || (kind == SHIFT_CHANNELS_ID && name.ends_with("_from"))
        || (kind == POSTERIZE_ID && name == "level")
        || (kind == COLOR_BALANCE_ID && name == "preserve_luminosity")
        || (kind == CHANNEL_THRESHOLD_ID && matches!(name, "channel" | "invert"))
        || (kind == RGB_THRESHOLD_ID && name.starts_with("invert_"))
        || (kind == ARITHMETIC_ID && matches!(name, "operator" | "clip"))
        || (kind == REMOVE_COLOR_MATTING_ID && name == "clip_hdr")
        || (kind == PHOTO_FILTER_ID && matches!(name, "filter" | "preserve_luminosity"))
        || (kind == FIND_EDGES_ID && name == "invert")
        || (kind == NOISE_ID && matches!(name, "color" | "clip"))
        || (kind == SOLID_COMPOSITE_ID && name == "blend_mode")
        || (kind == SOURCE_COMPOSITE_ID && matches!(name, "composite" | "rgb_only"))
        || (kind == EQUALIZE_ID && name == "style")
        || (kind == ADVANCED_LIGHTNING_ID && matches!(name, "complexity" | "composite"))
        || (kind == WARP_DISSOLVE_ID && name == "reactor")
        || (kind == WARP_ID && matches!(name, "style" | "axis"))
        || (kind == PAGE_CURL_ID && matches!(name, "render" | "mode"))
        || (kind == SURFACE_FIBERS_ID && matches!(name, "seed" | "composite"))
        || (kind == CARD_WIPE_ID && matches!(name, "rows" | "columns" | "axis" | "order" | "seed"))
        || (kind == STARFIELD_ID && name == "seed")
        || (kind == BUBBLES_ID && matches!(name, "reflection" | "shading" | "seed" | "composite"))
        || (kind == WAVE_WORLD_ID && matches!(name, "view" | "reflect" | "dry_transparent"))
        || (kind == WATER_RIPPLES_ID && name == "seed")
        || (kind == VR_CONVERTER_ID && matches!(name, "layout" | "source" | "target" | "invert"))
        || (matches!(kind, VR_PLANE_TO_SPHERE_ID | VR_SPHERE_TO_PLANE_ID)
            && matches!(name, "layout" | "invert"))
        || (kind == BALL_GRID_ID && name == "seed")
        || (kind == PIXEL_SCATTER_ID && matches!(name, "seed" | "transfer"))
        || (matches!(kind, RAINFALL_ID | SNOWFALL_ID)
            && matches!(name, "composite_original" | "seed" | "lighten"))
        || (matches!(kind, PALETTE_MAP_ID | GLASS_RELIEF_ID | PLASTIC_SHADING_ID)
            && name == "channel")
        || (kind == PALETTE_MAP_ID && name == "loops")
        || (kind == VR_DIGITAL_GLITCH_ID && matches!(name, "layout" | "seed"))
        || (kind == VR_COLOR_GRADIENTS_ID
            && (matches!(name, "layout" | "blend_mode") || name.ends_with("_on")))
        || (kind == VR_FRACTAL_NOISE_ID
            && matches!(
                name,
                "layout" | "invert" | "seed" | "blend_mode" | "fractal_type"
            ))
        || (kind == SURFACE_SPOTLIGHT_ID && name == "render")
        || (kind == BASIC_3D_ID && matches!(name, "specular" | "wireframe"))
        || (kind == ADD_GRAIN_ID
            && matches!(
                name,
                "preset" | "monochromatic" | "smooth_animation" | "seed"
            ))
        || (kind == REMOVE_GRAIN_ID && name == "view")
        || (matches!(kind, VR_BLUR_ID | VR_DENOISE_ID | VR_GLOW_ID)
            && matches!(name, "layout" | "noise_type" | "use_tint"))
        || (kind == RADIAL_SHADOW_ID && matches!(name, "render" | "shadow_only"))
        || (kind == CARTOON_ID && name == "render")
        || (kind == BRUSH_STROKES_ID && name == "surface")
        || (matches!(
            kind,
            VR_ROTATE_SPHERE_ID | VR_SHARPEN_ID | VR_CHROMATIC_ABERRATIONS_ID
        ) && matches!(name, "layout" | "invert"))
        || (kind == GAUSSIAN_BLUR_LEGACY_ID && matches!(name, "dimension" | "repeat_edge"))
        || (kind == CINEON_CONVERTER_ID && name == "conversion")
        || (kind == BLOCK_REVEAL_ID
            && matches!(
                name,
                "scans" | "scanlines" | "smooth" | "cleared" | "bilinear"
            ))
        || (kind == LUMINANCE_IMAGE_WIPE_ID
            && matches!(name, "auto_softness" | "property" | "invert"))
        || (kind == SERRATED_WIPE_ID && name == "shape")
        || (kind == TWIST_WIPE_ID && matches!(name, "shading" | "backside"))
        || (kind == AUTO_COLOR_ID && name == "neutral")
        || (kind == RADIAL_WIPE_ID && name == "wipe")
        || (kind == KEY_CLEANER_ID && name == "smooth_alpha")
        || (matches!(kind, REFINE_SOFT_MATTE_ID | REFINE_HARD_MATTE_ID)
            && matches!(name, "invert" | "decontaminate" | "edge_details"))
        || (kind == COLOR_RANGE_ID && name == "space")
        || (kind == COLOR_DIFFERENCE_KEY_ID && matches!(name, "view" | "accuracy"))
        || (kind == SPILL_SUPPRESSOR_ID && name == "accuracy")
        || (kind == ADVANCED_SPILL_SUPPRESSOR_ID && name == "method")
        || (kind == EXTRACT_ID && matches!(name, "channel" | "invert"))
        || (kind == LINEAR_COLOR_KEY_ID && matches!(name, "view" | "match_mode" | "operation"))
        || (kind == VARIABLE_RADIAL_BLUR_ID && name == "type")
        || (kind == CAMERA_LENS_BLUR_ID && matches!(name, "shape" | "repeat_edge"))
        || (kind == SELECTIVE_COLOR_ID && name == "method")
        || (kind == COLORAMA_ID
            && matches!(
                name,
                "phase_from" | "palette" | "interpolate" | "modify" | "match_mode"
            ))
        || (kind == WAVE_WARP_ID && matches!(name, "wave_type" | "pinning" | "quality" | "seed"))
        || (kind == EYEDROPPER_FILL_ID && matches!(name, "average" | "keep_alpha"))
        || (kind == RADIO_WAVES_ID && matches!(name, "sides" | "star" | "reflection" | "profile"))
        || (kind == PERSPECTIVE_PIN_ID && name == "unstretch")
        || (kind == WOVEN_THREADS_ID && name == "overlaps")
        || (kind == FRACTAL_ID
            && matches!(
                name,
                "set" | "equation" | "palette" | "overlay" | "transparency" | "edge" | "iterations"
            ))
        || (kind == DUAL_LENS_WARP_ID && matches!(name, "fine" | "tile_edges" | "quality"))
        || (kind == LIGHT_RAYS_ID
            && matches!(
                name,
                "shape" | "direction" | "source_color" | "brightening" | "transfer"
            ))
        || (kind == RADIAL_LIGHT_BURST_ID && matches!(name, "burst" | "halo_alpha" | "set_color"))
        || (kind == LENS_FLARE_ID && name == "lens")
        || (kind == CELL_PATTERN_ID
            && matches!(
                name,
                "pattern" | "invert" | "overflow" | "tiling" | "cells_x" | "cells_y" | "seed"
            ))
        || (kind == FLEXIBLE_BEND_ID && matches!(name, "style" | "adjust_distance"))
        || (kind == TWO_POINT_BEND_ID && matches!(name, "prestart" | "distort"))
        || (kind == DIRECTIONAL_SMEAR_ID && name == "tip")
        || (kind == COLOR_NEUTRALIZER_ID && name == "view")
        || (kind == CHANNEL_BLUR_ID && matches!(name, "dimensions" | "repeat_edge"))
        || (kind == CROSS_BLUR_ID && matches!(name, "transfer" | "repeat_edge"))
        || (kind == BILATERAL_BLUR_ID && name == "colorize")
        || (kind == SMART_BLUR_ID && name == "mode")
        || (kind == SLANT_ID && matches!(name, "stretch" | "set_color"))
        || (kind == FAST_RADIAL_BLUR_ID && name == "zoom")
        || (kind == PULSED_RIPPLE_ID && name == "render_bump")
        || (kind == TRANSFORM_EFFECT_ID && name == "uniform")
        || (kind == OPTICS_COMPENSATION_ID
            && matches!(name, "reverse" | "orientation" | "optimal_pixels"))
        || (kind == TILE_GRID_ID && name == "cut_tiles")
        || (kind == MAGNIFY_ID && matches!(name, "shape" | "link" | "mode"))
        || (kind == CHANGE_TO_COLOR_ID && matches!(name, "change" | "change_by" | "matte"))
        || (kind == LEVELS_INDIVIDUAL_ID && matches!(name, "clip_black" | "clip_white"))
        || (kind == OCIO_CDL_TRANSFORM_ID && name == "clamp")
        || (kind == BROADCAST_COLORS_ID && matches!(name, "locale" | "method"))
        || (kind == CHANGE_COLOR_ID && matches!(name, "view" | "match_mode" | "invert"))
        || (kind == MATTE_CHOKER_ID && name == "iterations")
        || (kind == LIGHT_SWEEP_ID && matches!(name, "shape" | "reception"))
        || (kind == BEAM_ID && matches!(name, "composite" | "perspective"))
        || (kind == RIPPLE_ID && name == "conversion")
        || (kind == FOUR_COLOR_GRADIENT_ID && name == "blend_mode")
        || (kind == ELLIPSE_ID && name == "composite")
        || (matches!(kind, CHECKERBOARD_ID | GRID_ID)
            && matches!(name, "size_from" | "blend_mode" | "invert"))
        || (kind==GRID_ID && matches!(name,"vertical_lines"|"horizontal_lines"|"columns"|"rows"|"noise_cells"|"noise_octaves"|"seed"|"mask_output"|"cell_value_output"))
        || (kind == CIRCLE_ID && matches!(name, "edge" | "invert" | "blend_mode"))
        || (kind == BULGE_ID && matches!(name, "quality" | "pin"))
        || (kind == POLAR_COORDINATES_ID && name == "conversion")
        || (kind == HDR_COMPANDER_ID && name == "mode")
        || (kind == OUT_OF_RANGE_DISPLAY_ID && name == "channel")
        || (kind == RADIAL_SCALE_WIPE_ID && name == "reverse")
        || (kind == LIGHT_WIPE_ID && matches!(name, "shape" | "reverse" | "color_from_source"))
        || (matches!(kind, NOISE_HLS_ID | NOISE_HLS_AUTO_ID) && name == "noise")
        || (kind == CHANNEL_COMBINER_ID && matches!(name, "from" | "to" | "invert" | "solid_alpha"))
        || (kind == NOISE_ALPHA_ID
            && matches!(
                name,
                "noise" | "original_alpha" | "overflow" | "seed" | "cycle_enabled" | "cycle"
            ))
        || (matches!(kind, MEDIAN_ID | DUST_SCRATCHES_ID) && matches!(name, "radius" | "alpha"))
        || (kind == BLOCK_DISSOLVE_ID && name == "soft_edges")
        || (kind == IRIS_WIPE_ID && matches!(name, "points" | "use_inner"))
        || (kind == GRID_WIPE_ID && matches!(name, "tiles" | "shape" | "reverse"))
        || (kind == LINE_SWEEP_ID && name == "flip")
        || (kind == LINE_REMOVAL_ID && name == "style")
        || (kind == CURL_NOISE_ID && matches!(name, "view" | "steps" | "edge" | "seed"))
        || (kind == HEXAGONAL_TILES_ID && matches!(name, "render" | "lock_center"))
        || (kind == FILM_BURN_ID && name == "seed")
        || (kind == MEDIAN_LEGACY_ID && name == "alpha")
        || (kind == MOSAIC_ID && matches!(name, "horizontal" | "vertical" | "sharp"))
        || (kind == SIMPLE_CHOKER_ID && name == "view")
        || (kind == MULTI_TONE_TINT_ID && name == "tones")
        || (kind == CONVOLUTION_KERNEL_ID && name == "absolute")
        || (kind == CHANNEL_OFFSET_ID && name == "overflow")
        || (kind == LEAVE_COLOR_ID && name == "match_mode")
        || (kind == VIDEO_LIMITER_ID
            && matches!(name, "clip_level" | "clip_method" | "compression" | "warn"))
        || (kind == RADIAL_BLUR_ID && matches!(name, "blur_type" | "quality" | "seed"))
        || (kind == KALEIDOSCOPE_ID && matches!(name, "mirroring" | "floating"))
        || (kind == MINIMAX_ID
            && matches!(
                name,
                "operation" | "radius" | "channel" | "direction" | "repeat_edge"
            ))
        || (kind == SCATTER_ID && matches!(name, "grain" | "animate" | "seed"))
        || (kind == STROBE_LIGHT_ID && matches!(name, "mode" | "operator" | "seed"))
        || (kind == FILL_ID && name == "invert")
        || (kind == UNMULT_ID && matches!(name, "white" | "remove_matting" | "clip_hdr"))
        || (kind == ROUGHEN_EDGES_ID && matches!(name, "complexity" | "seed"))
        || (kind == REPEAT_TILE_ID && matches!(name, "mirror" | "horizontal_phase"))
}
pub fn parameter(e: &Effect, name: &str) -> f64 {
    e.params.get(name).copied().unwrap_or_else(|| {
        if let Some(plugin) = crate::plugin_api::bundled_manifest(&e.kind) {
            plugin
                .parameters
                .iter()
                .find(|parameter| parameter.id == name)
                .and_then(|parameter| parameter.default.as_f64())
                .unwrap_or(0.)
        } else if let Some(plugin) = crate::plugin_api::external_effect_manifest(&e.kind) {
            plugin
                .parameters
                .iter()
                .find(|parameter| parameter.id == name)
                .and_then(|parameter| parameter.default.as_f64())
                .unwrap_or(0.)
        } else if let Some(plugin) = crate::plugin_api::shipped_external_effect_manifest(&e.kind) {
            plugin
                .parameters
                .iter()
                .find(|parameter| parameter.id == name)
                .and_then(|parameter| parameter.default.as_f64())
                .unwrap_or(0.)
        } else {
            parameters(&e.kind)
                .iter()
                .find(|p| p.0 == name)
                .map_or(0., |p| p.2)
        }
    })
}

/// The new particle model is an explicit opt-in. Missing markers keep the
/// original analytic generator semantics for every existing project.
pub fn particle_system_enabled(effect: &Effect) -> bool {
    effect.kind == "particles"
        && (parameter(effect, "particle_system_version") == 1.0
            || parameter(effect, "particle_system_version") == 2.0)
}

pub fn particle_system_version(effect: &Effect) -> u32 {
    let version = parameter(effect, "particle_system_version");
    if effect.kind == "particles" && version.is_finite() && version.fract() == 0.0 {
        version as u32
    } else {
        0
    }
}

/// Validate the typed, static particle appearance configuration without
/// imposing the owning layer/node's feature-marker context.
pub(crate) fn validate_particle_appearance(effect: &Effect) -> Result<(), &'static str> {
    let Some(appearance) = &effect.particle_appearance else {
        return Ok(());
    };
    if effect.kind != "particles" || !particle_system_enabled(effect) || !appearance.validate() {
        return Err("particle appearance requires a particle system and finite bounded ranges");
    }
    Ok(())
}

pub(crate) fn validate_particle_over_life(effect: &Effect) -> Result<(), &'static str> {
    let Some(curves) = &effect.particle_over_life else {
        return Ok(());
    };
    if effect.kind != "particles" || !particle_system_enabled(effect) || !curves.validate() {
        return Err("particle over-life curves require a particle system and bounded curves");
    }
    Ok(())
}

fn particle_time_seconds(
    value: f64,
) -> Result<crate::document::Time, crate::particle_core::ParticleError> {
    if !value.is_finite() || !(0.0..=1_000_000.0).contains(&value) {
        return Err(crate::particle_core::ParticleError::Invalid(
            "particle time is out of bounds",
        ));
    }
    crate::document::Time::new((value * 1_000_000.0).round() as i64, 1_000_000)
        .map_err(|_| crate::particle_core::ParticleError::TimeOverflow)
}

/// Replace the image with deterministic white round particles for the opt-in
/// v1 system. The existing effect is a generator, so this intentionally does
/// not composite over its incoming image; emitted dots are premultiplied RGBA.
#[cfg(test)]
pub(crate) fn apply_particle_system(
    image: &mut Image,
    effect: &Effect,
) -> Result<(), crate::particle_core::ParticleError> {
    apply_particle_system_with_config(image, effect, effect)
}

pub(crate) fn apply_particle_system_with_config(
    image: &mut Image,
    effect: &Effect,
    simulation_config: &Effect,
) -> Result<(), crate::particle_core::ParticleError> {
    apply_particle_system_with_config_and_sprite(image, effect, simulation_config, None)
}

pub(crate) fn apply_particle_system_with_config_and_sprite(
    image: &mut Image,
    effect: &Effect,
    simulation_config: &Effect,
    sprite: Option<&crate::plugin_api::WorkerSprite>,
) -> Result<(), crate::particle_core::ParticleError> {
    apply_particle_system_with_config_and_sprite_atlas(
        image,
        effect,
        simulation_config,
        sprite,
        None,
    )
}

pub(crate) fn apply_particle_system_with_config_and_sprite_atlas(
    image: &mut Image,
    effect: &Effect,
    simulation_config: &Effect,
    sprite: Option<&crate::plugin_api::WorkerSprite>,
    sprite_atlas: Option<&crate::plugin_api::WorkerSpriteAtlas>,
) -> Result<(), crate::particle_core::ParticleError> {
    apply_particle_system_with_resolved_positions(
        image,
        effect,
        simulation_config,
        sprite,
        sprite_atlas,
        None,
    )
}

pub(crate) fn apply_particle_system_with_resolved_positions(
    image: &mut Image,
    effect: &Effect,
    simulation_config: &Effect,
    sprite: Option<&crate::plugin_api::WorkerSprite>,
    sprite_atlas: Option<&crate::plugin_api::WorkerSpriteAtlas>,
    resolved_positions: Option<&[[f64; 2]]>,
) -> Result<(), crate::particle_core::ParticleError> {
    apply_particle_system_with_resolved_particle_appearance(
        image,
        effect,
        simulation_config,
        sprite,
        sprite_atlas,
        resolved_positions,
        None,
    )
}

pub(crate) fn apply_particle_system_with_resolved_particle_appearance(
    image: &mut Image,
    effect: &Effect,
    simulation_config: &Effect,
    sprite: Option<&crate::plugin_api::WorkerSprite>,
    sprite_atlas: Option<&crate::plugin_api::WorkerSpriteAtlas>,
    resolved_positions: Option<&[[f64; 2]]>,
    appearance_samples: Option<&[crate::document::ParticleAppearanceSample]>,
) -> Result<(), crate::particle_core::ParticleError> {
    apply_particle_system_with_resolved_over_life_appearance(
        image,
        effect,
        simulation_config,
        sprite,
        sprite_atlas,
        resolved_positions,
        appearance_samples,
        None,
    )
}

#[cfg(test)]
pub(crate) fn try_apply_precision_with_resolved_particle_payload(
    image: &mut Image,
    effects: &[Effect],
    hdr: bool,
    particle_sprite: Option<&crate::plugin_api::WorkerSprite>,
    particle_sprite_atlas: Option<&crate::plugin_api::WorkerSpriteAtlas>,
    positions: Option<&[[f64; 2]]>,
    appearance_samples: Option<&[crate::document::ParticleAppearanceSample]>,
) -> Result<(), crate::plugin_api::RegistryError> {
    try_apply_precision_with_resolved_over_life_payload(
        image,
        effects,
        hdr,
        particle_sprite,
        particle_sprite_atlas,
        positions,
        appearance_samples,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_particle_system_with_resolved_over_life_appearance(
    image: &mut Image,
    effect: &Effect,
    simulation_config: &Effect,
    sprite: Option<&crate::plugin_api::WorkerSprite>,
    sprite_atlas: Option<&crate::plugin_api::WorkerSpriteAtlas>,
    resolved_positions: Option<&[[f64; 2]]>,
    appearance_samples: Option<&[crate::document::ParticleAppearanceSample]>,
    over_life_samples: Option<&[crate::document::ParticleResolvedAppearanceSample]>,
) -> Result<(), crate::particle_core::ParticleError> {
    const MAX_RASTER_PIXEL_VISITS: usize = 50_000_000;
    if effect.sprite_source.is_some() && sprite.is_none() && sprite_atlas.is_none() {
        return Err(crate::particle_core::ParticleError::Invalid(
            "particle sprite source was not resolved by the host",
        ));
    }
    if let Some(atlas) = sprite_atlas {
        let Some(first) = atlas.frames.first() else {
            if atlas.particle_positions.is_empty() && atlas.particle_frame_indices.is_empty() {
                image.pixels.fill([0.0; 4]);
                return Ok(());
            }
            return Err(crate::particle_core::ParticleError::Invalid(
                "particle sprite atlas is empty",
            ));
        };
        let pixels = atlas.frames.iter().try_fold(0usize, |total, frame| {
            let count = (frame.width as usize).checked_mul(frame.height as usize)?;
            (frame.width == first.width && frame.height == first.height)
                .then(|| total.checked_add(count))?
        });
        if atlas.frames.len() > 64
            || pixels.is_none_or(|pixels| pixels == 0 || pixels > 1024 * 1024)
            || atlas.particle_positions.len() != atlas.particle_frame_indices.len()
            || atlas
                .particle_frame_indices
                .iter()
                .any(|index| *index as usize >= atlas.frames.len())
            || atlas.frames.iter().any(|frame| {
                let count = (frame.width as usize).checked_mul(frame.height as usize);
                count != Some(frame.pixels.len())
                    || frame
                        .pixels
                        .iter()
                        .flatten()
                        .any(|value| !value.is_finite())
                    || frame
                        .pixels
                        .iter()
                        .any(|pixel| !(0.0..=1.0).contains(&pixel[3]))
            })
        {
            return Err(crate::particle_core::ParticleError::Invalid(
                "particle sprite atlas exceeds limits or has invalid pixels",
            ));
        }
    }
    let param = |key: &str| parameter(effect, key);
    let width = image.width as f64;
    let height = image.height as f64;
    let (positions, baked_scale) = if let Some(atlas) = sprite_atlas {
        if atlas.frames.is_empty()
            || atlas.particle_positions.len() != atlas.particle_frame_indices.len()
            || atlas
                .particle_frame_indices
                .iter()
                .any(|index| *index as usize >= atlas.frames.len())
        {
            return Err(crate::particle_core::ParticleError::Invalid(
                "particle sprite atlas indices are invalid",
            ));
        }
        (atlas.particle_positions.clone(), 1.0)
    } else if effect.curve_emitter.is_some() || effect.emitter_source.is_some() {
        let positions = resolved_positions.ok_or(crate::particle_core::ParticleError::Invalid(
            "Bound emitter requires host-resolved positions",
        ))?;
        (positions.to_vec(), 1.0)
    } else if let Some(reference) = effect
        .simulation_bake
        .as_ref()
        .filter(|reference| reference.frozen)
    {
        let positions = crate::particle_bake::frozen_positions_for_render(
            simulation_config,
            reference,
            image.time,
            image.width,
            image.height,
        )
        .map_err(|_| {
            crate::particle_core::ParticleError::Invalid("frozen particle bake is invalid")
        })?;
        (positions, image.width as f64 / reference.width as f64)
    } else if particle_system_version(simulation_config) == 2 {
        (
            particle_system_positions_v2(simulation_config, image.width, image.height, image.time)?,
            1.0,
        )
    } else {
        let frame = particle_system_for_effect(effect, image.width, image.height)?
            .sample_at(image.time, None)?;
        let mut positions = Vec::with_capacity(frame.particles.len());
        for state in &frame.particles {
            if let Some(sample) = state.sample_at(image.time)? {
                positions.push(sample.position);
            }
        }
        (positions, 1.0)
    };
    let radius = param("sprite_size") * baked_scale;
    if !radius.is_finite() || !(0.25..=100.0).contains(&radius) {
        return Err(crate::particle_core::ParticleError::Invalid(
            "particle size is out of bounds",
        ));
    }
    if effect.particle_appearance.is_some()
        && effect.particle_over_life.is_none()
        && appearance_samples.is_none()
    {
        return Err(crate::particle_core::ParticleError::Invalid(
            "particle appearance samples were not resolved by the host",
        ));
    }
    if appearance_samples.is_some_and(|samples| {
        samples.len() != positions.len()
            || samples.iter().any(|sample| {
                !sample.size_multiplier.is_finite()
                    || !(0.0..=4.0).contains(&sample.size_multiplier)
                    || !sample.rotation_degrees.is_finite()
                    || !(-360.0..=360.0).contains(&sample.rotation_degrees)
                    || sample
                        .color_multiplier
                        .iter()
                        .any(|value| !value.is_finite() || !(0.0..=4.0).contains(value))
            })
    }) {
        return Err(crate::particle_core::ParticleError::Invalid(
            "particle appearance samples exceed limits or do not match positions",
        ));
    }
    if over_life_samples.is_some_and(|samples| {
        samples.len() != positions.len()
            || samples.iter().any(|sample| {
                !sample.size_multiplier.is_finite()
                    || !(0.0..=16.0).contains(&sample.size_multiplier)
                    || !sample.rotation_degrees.is_finite()
                    || !(-360.0..=360.0).contains(&sample.rotation_degrees)
                    || sample
                        .color_multiplier
                        .iter()
                        .any(|value| !value.is_finite() || !(0.0..=16.0).contains(value))
                    || !sample.opacity.is_finite()
                    || !(0.0..=1.0).contains(&sample.opacity)
            })
    }) {
        return Err(crate::particle_core::ParticleError::Invalid(
            "particle over-life samples exceed limits or do not match positions",
        ));
    }
    if appearance_samples.is_some() && over_life_samples.is_some() {
        return Err(crate::particle_core::ParticleError::Invalid(
            "static and over-life appearance samples cannot be combined",
        ));
    }
    let dimensions_sprite = sprite.or_else(|| sprite_atlas.and_then(|atlas| atlas.frames.first()));
    let (radius_x, radius_y) = dimensions_sprite.map_or((radius, radius), |sprite| {
        let longest = sprite.width.max(sprite.height).max(1) as f64;
        (
            radius * sprite.width as f64 / longest,
            radius * sprite.height as f64 / longest,
        )
    });
    let mut raster = Vec::with_capacity(positions.len());
    let mut raster_visits = 0usize;
    let identity_appearance = crate::document::ParticleResolvedAppearanceSample {
        size_multiplier: 1.0,
        rotation_degrees: 0.0,
        color_multiplier: [1.0; 3],
        opacity: 1.0,
    };
    for (particle_index, [cx, cy]) in positions.into_iter().enumerate() {
        let appearance = if let Some(samples) = over_life_samples {
            samples[particle_index]
        } else if let Some(samples) = appearance_samples {
            let sample = samples[particle_index];
            crate::document::ParticleResolvedAppearanceSample {
                size_multiplier: sample.size_multiplier,
                rotation_degrees: sample.rotation_degrees,
                color_multiplier: sample.color_multiplier,
                opacity: 1.0,
            }
        } else {
            identity_appearance
        };
        let frame_sprite = sprite_atlas.map_or(sprite, |atlas| {
            let frame = atlas.particle_frame_indices[particle_index] as usize;
            Some(&atlas.frames[frame])
        });
        let particle_radius_x = radius_x * appearance.size_multiplier;
        let particle_radius_y = radius_y * appearance.size_multiplier;
        if particle_radius_x == 0.0 || particle_radius_y == 0.0 || appearance.opacity == 0.0 {
            raster.push((
                cx,
                cy,
                0,
                0,
                0,
                0,
                frame_sprite,
                appearance,
                particle_radius_x,
                particle_radius_y,
            ));
            continue;
        }
        let radians = appearance.rotation_degrees.to_radians();
        let (sin, cos) = radians.sin_cos();
        let (half_width, half_height) = if frame_sprite.is_some() {
            (
                cos.abs() * particle_radius_x + sin.abs() * particle_radius_y,
                sin.abs() * particle_radius_x + cos.abs() * particle_radius_y,
            )
        } else {
            (particle_radius_x, particle_radius_y)
        };
        let x0 = (cx - half_width - 0.5).floor().max(0.0) as usize;
        let y0 = (cy - half_height - 0.5).floor().max(0.0) as usize;
        let x1 = (cx + half_width + 0.5).ceil().min(width) as usize;
        let y1 = (cy + half_height + 0.5).ceil().min(height) as usize;
        let visits = x1
            .saturating_sub(x0)
            .checked_mul(y1.saturating_sub(y0))
            .and_then(|visits| raster_visits.checked_add(visits))
            .ok_or(crate::particle_core::ParticleError::LimitExceeded)?;
        if visits > MAX_RASTER_PIXEL_VISITS {
            return Err(crate::particle_core::ParticleError::LimitExceeded);
        }
        raster_visits = visits;
        raster.push((
            cx,
            cy,
            x0,
            y0,
            x1,
            y1,
            frame_sprite,
            appearance,
            particle_radius_x,
            particle_radius_y,
        ));
    }

    // Preflight total clipped raster area before mutating the image.
    image.pixels.fill([0.0; 4]);
    for (cx, cy, x0, y0, x1, y1, frame_sprite, appearance, particle_radius_x, particle_radius_y) in
        raster
    {
        for py in y0..y1 {
            for px in x0..x1 {
                let pixel = &mut image.pixels[py * image.width as usize + px];
                let generated = if let Some(sprite) = frame_sprite {
                    let (u, v) = if appearance_samples.is_none() && over_life_samples.is_none()
                        || (appearance.size_multiplier == 1.0 && appearance.rotation_degrees == 0.0)
                    {
                        // Preserve the pre-appearance arithmetic exactly for
                        // old projects, including asymmetric sprite sampling.
                        (
                            (px as f64 + 0.5 - (cx - radius_x)) / (2.0 * radius_x),
                            (py as f64 + 0.5 - (cy - radius_y)) / (2.0 * radius_y),
                        )
                    } else {
                        let dx = px as f64 + 0.5 - cx;
                        let dy = py as f64 + 0.5 - cy;
                        let radians = appearance.rotation_degrees.to_radians();
                        let (sin, cos) = radians.sin_cos();
                        let local_x = cos * dx + sin * dy;
                        let local_y = -sin * dx + cos * dy;
                        (
                            (local_x + particle_radius_x) / (2.0 * particle_radius_x),
                            (local_y + particle_radius_y) / (2.0 * particle_radius_y),
                        )
                    };
                    if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                        sample_particle_sprite(sprite, u, v)
                    } else {
                        [0.0; 4]
                    }
                } else {
                    let alpha = (particle_radius_x + 0.5
                        - (px as f64 + 0.5 - cx).hypot(py as f64 + 0.5 - cy))
                    .clamp(0.0, 1.0) as f32;
                    [alpha, alpha, alpha, alpha]
                };
                let generated = if appearance_samples.is_some() || over_life_samples.is_some() {
                    [
                        generated[0]
                            * appearance.color_multiplier[0] as f32
                            * appearance.opacity as f32,
                        generated[1]
                            * appearance.color_multiplier[1] as f32
                            * appearance.opacity as f32,
                        generated[2]
                            * appearance.color_multiplier[2] as f32
                            * appearance.opacity as f32,
                        generated[3] * appearance.opacity as f32,
                    ]
                } else {
                    generated
                };
                let inverse = 1.0 - generated[3];
                for channel in 0..3 {
                    pixel[channel] = generated[channel] + pixel[channel] * inverse;
                }
                pixel[3] = generated[3] + pixel[3] * inverse;
            }
        }
    }
    Ok(())
}

fn sample_particle_sprite(sprite: &crate::plugin_api::WorkerSprite, u: f64, v: f64) -> [f32; 4] {
    let x = (u * sprite.width as f64 - 0.5).clamp(0.0, sprite.width.saturating_sub(1) as f64);
    let y = (v * sprite.height as f64 - 0.5).clamp(0.0, sprite.height.saturating_sub(1) as f64);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(sprite.width as usize - 1);
    let y1 = (y0 + 1).min(sprite.height as usize - 1);
    let tx = (x - x0 as f64) as f32;
    let ty = (y - y0 as f64) as f32;
    let p00 = sprite.pixels[y0 * sprite.width as usize + x0];
    let p10 = sprite.pixels[y0 * sprite.width as usize + x1];
    let p01 = sprite.pixels[y1 * sprite.width as usize + x0];
    let p11 = sprite.pixels[y1 * sprite.width as usize + x1];
    std::array::from_fn(|channel| {
        let top = p00[channel] * (1.0 - tx) + p10[channel] * tx;
        let bottom = p01[channel] * (1.0 - tx) + p11[channel] * tx;
        top * (1.0 - ty) + bottom * ty
    })
}

pub fn particle_system_for_effect(
    effect: &Effect,
    image_width: u32,
    image_height: u32,
) -> Result<crate::particle_core::ParticleSystem, crate::particle_core::ParticleError> {
    use crate::particle_core::{
        Burst, ContinuousEmission, EmitterGeometry, ParticleSystem, Rate, RateInterpolation,
        RateKey,
    };
    let param = |key: &str| parameter(effect, key);
    let emitter_shape_value = param("emitter_shape");
    if !emitter_shape_value.is_finite() || ![0.0, 1.0, 2.0, 3.0].contains(&emitter_shape_value) {
        return Err(crate::particle_core::ParticleError::Invalid(
            "unknown emitter shape",
        ));
    }
    let emitter_shape = emitter_shape_value as i32;
    let x = param("emitter_x");
    let y = param("emitter_y");
    let width = image_width as f64;
    let height = image_height as f64;
    let geometry = match emitter_shape {
        0 => EmitterGeometry::Point {
            position: [width * 0.5 + x, height * 0.5 + y],
        },
        1 => {
            let box_width = param("emitter_width");
            let box_height = param("emitter_height");
            if !box_width.is_finite()
                || !box_height.is_finite()
                || box_width < 0.0
                || box_height < 0.0
            {
                return Err(crate::particle_core::ParticleError::Invalid(
                    "emitter box size is invalid",
                ));
            }
            EmitterGeometry::Box {
                minimum: [
                    width * 0.5 + x - box_width * 0.5,
                    height * 0.5 + y - box_height * 0.5,
                ],
                maximum: [
                    width * 0.5 + x + box_width * 0.5,
                    height * 0.5 + y + box_height * 0.5,
                ],
            }
        }
        // Curve geometry is resolved by the document-aware host resolver.
        // This placeholder is never a valid fallback for a curve binding.
        2 => EmitterGeometry::Point {
            position: [width * 0.5 + x, height * 0.5 + y],
        },
        // Image geometry is resolved by the document-aware host resolver.
        3 => EmitterGeometry::Point {
            position: [width * 0.5 + x, height * 0.5 + y],
        },
        _ => {
            return Err(crate::particle_core::ParticleError::Invalid(
                "unknown emitter shape",
            ));
        }
    };
    let emission_value = param("emission_mode");
    if !emission_value.is_finite() || (emission_value != 0.0 && emission_value != 1.0) {
        return Err(crate::particle_core::ParticleError::Invalid(
            "unknown particle emission mode",
        ));
    }
    let emission = emission_value as i32;
    if effect.animation.contains_key("rate")
        && (particle_system_version(effect) != 2 || emission != 0)
    {
        return Err(crate::particle_core::ParticleError::Invalid(
            "animated particle rate requires continuous Particle System v2 emission",
        ));
    }
    let continuous = if emission == 0 {
        let mut rate = param("rate");
        if !rate.is_finite() || !(0.001..=1000.0).contains(&rate) {
            return Err(crate::particle_core::ParticleError::Invalid(
                "particle rate is out of bounds",
            ));
        }
        let (rate_interpolation, mut rate_curve) =
            if let Some(track) = effect.animation.get("rate") {
                if track.has_side_modes() {
                    return Err(crate::particle_core::ParticleError::Invalid(
                        "animated particle rate does not support per-key interpolation",
                    ));
                }
                let interpolation = match track.interpolation.as_str() {
                    "linear" => RateInterpolation::Linear,
                    "hold" => RateInterpolation::Hold,
                    _ => {
                        return Err(crate::particle_core::ParticleError::Invalid(
                            "animated particle rate supports only Linear or Hold interpolation",
                        ));
                    }
                };
                let keys = track
                    .keys
                    .iter()
                    .map(|key| {
                        let rate = key.value.as_f64().ok_or(
                            crate::particle_core::ParticleError::Invalid(
                                "particle rate keys must be numeric",
                            ),
                        )?;
                        Ok(RateKey {
                            time: key.time,
                            rate,
                        })
                    })
                    .collect::<Result<Vec<_>, crate::particle_core::ParticleError>>()?;
                (interpolation, keys)
            } else {
                (RateInterpolation::Linear, Vec::new())
            };
        if let Some(first) = rate_curve.first() {
            if rate_curve.iter().all(|key| key.rate == first.rate) {
                rate = first.rate;
                rate_curve.clear();
            }
        }
        Some(ContinuousEmission {
            id: 1,
            rate: Rate::new((rate * 1000.0).round() as u32, 1000)?,
            rate_curve,
            rate_interpolation,
            start: particle_time_seconds(param("start_time"))?,
            end: particle_time_seconds(param("end_time"))?,
        })
    } else if emission == 1 {
        None
    } else {
        return Err(crate::particle_core::ParticleError::Invalid(
            "unknown particle emission mode",
        ));
    };
    let burst_count = param("burst_count");
    if !burst_count.is_finite()
        || !(0.0..=100_000.0).contains(&burst_count)
        || burst_count.fract() != 0.0
    {
        return Err(crate::particle_core::ParticleError::Invalid(
            "burst count is out of bounds",
        ));
    }
    let seed = param("seed");
    if !seed.is_finite() || !(0.0..=65_535.0).contains(&seed) || seed.fract() != 0.0 {
        return Err(crate::particle_core::ParticleError::Invalid(
            "particle seed is out of bounds",
        ));
    }
    let system = ParticleSystem {
        seed: seed as u64,
        emitter_id: 0,
        geometry,
        velocity: [param("velocity_x"), param("velocity_y")],
        lifetime: particle_time_seconds(param("lifetime"))?,
        continuous,
        bursts: if emission == 1 {
            vec![Burst {
                id: 1,
                time: particle_time_seconds(param("burst_time"))?,
                count: burst_count as u32,
            }]
        } else {
            Vec::new()
        },
    };
    Ok(system)
}

/// Birth-time animated v2 sampling. Continuous rate supports cumulative
/// Linear/Hold scheduling; emitter geometry, seed, velocity, and lifetime are
/// snapshotted at stable birth times. Other unsupported timing controls fail
/// closed.
pub fn particle_system_positions_v2(
    effect: &Effect,
    width: u32,
    height: u32,
    time: crate::document::Time,
) -> Result<Vec<[f64; 2]>, crate::particle_core::ParticleError> {
    validate_particle_v2_tracks(effect)?;
    let system = particle_system_for_effect(effect, width, height)?;
    let maximum_lifetime = particle_lifetime_envelope(effect)?;
    let frame =
        system.sample_at_with_birth_snapshots(time, maximum_lifetime, None, |id, birth_time| {
            particle_birth_state_v2(effect, width, height, id, birth_time)
        })?;
    frame
        .particles
        .into_iter()
        .map(|state| {
            state.sample_at(time)?.map(|sample| sample.position).ok_or(
                crate::particle_core::ParticleError::Invalid("v2 returned a dead particle"),
            )
        })
        .collect()
}

/// Return stable particle samples for host-resolved sprite selection. The
/// sample order matches the positions contract sent to the worker.
pub(crate) fn particle_samples_for_sprite(
    effect: &Effect,
    width: u32,
    height: u32,
    time: crate::document::Time,
) -> Result<Vec<crate::particle_core::ParticleSample>, crate::particle_core::ParticleError> {
    use crate::particle_core::ParticleError;
    let mut result = Vec::new();
    if let Some(reference) = effect
        .simulation_bake
        .as_ref()
        .filter(|reference| reference.frozen)
    {
        return crate::particle_bake::frozen_samples_for_render(
            effect, reference, time, width, height,
        )
        .map_err(|_| ParticleError::Invalid("frozen particle bake is invalid"));
    }

    let config = animated(effect, time);
    let version = particle_system_version(effect);
    // Keep the authored animation attached to the scheduler; `animated`
    // materializes only the value at this instant and clears its tracks.
    let system =
        particle_system_for_effect(if version == 2 { effect } else { &config }, width, height)?;
    let frame = if version == 2 {
        system.sample_at_with_birth_snapshots(
            time,
            particle_lifetime_envelope(effect)?,
            None,
            |id, birth_time| particle_birth_state_v2(effect, width, height, id, birth_time),
        )?
    } else {
        system.sample_at(time, None)?
    };
    for state in &frame.particles {
        if let Some(sample) = state.sample_at(time)? {
            result.push(sample);
        }
    }
    Ok(result)
}

pub(crate) fn validate_particle_v2_tracks(
    effect: &Effect,
) -> Result<(), crate::particle_core::ParticleError> {
    use crate::particle_core::ParticleError;
    let birth_snapshot_tracks = [
        "emitter_x",
        "emitter_y",
        "emitter_width",
        "emitter_height",
        "velocity_x",
        "velocity_y",
        "lifetime",
        "seed",
    ];
    // Sprite size is a render-time appearance property, not part of the
    // immutable motion/birth state.
    let render_time_tracks = ["sprite_size"];
    let static_emission = [
        "particle_system_version",
        "emitter_shape",
        "emission_mode",
        "start_time",
        "end_time",
        "burst_count",
        "burst_time",
    ];
    if effect.animation.keys().any(|key| {
        static_emission.contains(&key.as_str())
            || (key == "rate"
                && (particle_system_version(effect) != 2
                    || parameter(effect, "emission_mode").round() != 0.0))
            || (key != "rate"
                && !birth_snapshot_tracks.contains(&key.as_str())
                && !render_time_tracks.contains(&key.as_str()))
    }) {
        return Err(ParticleError::Invalid(
            "v2 does not support animated emission timing or this animated parameter",
        ));
    }
    if effect
        .animation
        .get("rate")
        .is_some_and(|track| track.has_side_modes() || !matches!(track.interpolation.as_str(), "linear" | "hold"))
    {
        return Err(ParticleError::Invalid(
            "animated particle rate supports only Linear or Hold interpolation",
        ));
    }
    Ok(())
}

pub fn particle_birth_state_v2(
    effect: &Effect,
    width: u32,
    height: u32,
    id: crate::particle_core::ParticleId,
    birth_time: crate::document::Time,
) -> Result<crate::particle_core::ParticleState, crate::particle_core::ParticleError> {
    validate_particle_v2_tracks(effect)?;
    let sampled = animated(effect, birth_time);
    let birth_system = particle_system_for_effect(&sampled, width, height)?;
    let mut birth_id = id;
    birth_id.seed = birth_system.seed;
    Ok(birth_system.state_for_birth(birth_id, birth_time))
}

pub(crate) fn particle_lifetime_envelope(
    effect: &Effect,
) -> Result<crate::document::Time, crate::particle_core::ParticleError> {
    // Linear, smooth, hold, and weighted interpolation all stay between key
    // values: the weighted cubic's control weights are validated in [0,1],
    // so its value curve remains within the convex hull of its endpoints.
    let maximum = effect
        .animation
        .get("lifetime")
        .into_iter()
        .flat_map(|track| track.keys.iter())
        .filter_map(|key| key.value.as_f64())
        .fold(parameter(effect, "lifetime"), f64::max);
    particle_time_seconds(maximum)
}
/// Whether this effect control is an integer in the host or plugin schema.
pub fn parameter_is_integer(kind: &str, name: &str) -> bool {
    if kind=="rain_glass"{return name=="freeze_frame"||crate::rain_glass::discrete(name);}
    if matches!(kind,"particles3d"|"density3d"|"density_instance")&&matches!(name,"freeze_state"|"freeze_frame"){return true;}
    if kind=="density_instance" {return name=="depth_clip";}
    if kind=="density3d" {return crate::volume::discrete(name);}
    if kind == "particles3d" { return crate::particles3d::discrete(name); }
    (is_gradient(kind) && name == "ramp_shape")
        || (kind == "turbulence_noise" && name == "octaves")
        || (kind == "particles"
            && matches!(
                name,
                "seed"
                    | "particle_system_version"
                    | "emitter_shape"
                    | "emission_mode"
                    | "burst_count"
            ))
        || levels_parameter_spec(kind, name).is_some_and(|(_, _, _, integer)| integer)
        || crate::plugin_api::bundled_manifest(kind).is_some_and(|plugin| {
            plugin
                .parameters
                .iter()
                .any(|parameter| parameter.id == name && parameter.value_type == "integer")
        })
        || crate::plugin_api::external_effect_manifest(kind).is_some_and(|plugin| {
            plugin
                .parameters
                .iter()
                .any(|parameter| parameter.id == name && parameter.value_type == "integer")
        })
        || crate::plugin_api::shipped_external_effect_manifest(kind).is_some_and(|plugin| {
            plugin
                .parameters
                .iter()
                .any(|parameter| parameter.id == name && parameter.value_type == "integer")
        })
}

pub(crate) fn turbulence_noise_controls(e: &Effect) -> (f64, f64, f64) {
    let octaves = parameter(e, "octaves");
    let octaves = if octaves.is_finite() {
        octaves.round().clamp(1.0, 8.0)
    } else {
        4.0
    };
    let lacunarity = parameter(e, "lacunarity");
    let lacunarity = if lacunarity.is_finite() {
        lacunarity.clamp(1.0, 4.0)
    } else {
        2.0
    };
    let persistence = parameter(e, "persistence");
    let persistence = if persistence.is_finite() {
        persistence.clamp(0.0, 1.0)
    } else {
        0.5
    };
    (octaves, lacunarity, persistence)
}

fn turbulence_transform_controls(e: &Effect) -> (f64, f64, f64, f64) {
    let bounded = |name, default, minimum, maximum| {
        let value = parameter(e, name);
        if value.is_finite() {
            value.clamp(minimum, maximum)
        } else {
            default
        }
    };
    (
        bounded("offset_x", 0.0, -100_000.0, 100_000.0),
        bounded("offset_y", 0.0, -100_000.0, 100_000.0),
        bounded("rotation", 0.0, -360.0, 360.0),
        bounded("phase", 0.0, -1000.0, 1000.0),
    )
}

fn voronoi_transform_controls(e: &Effect) -> (f64, f64, f64, f64, f64) {
    let bounded = |name, default, minimum, maximum| {
        let value = parameter(e, name);
        if value.is_finite() {
            value.clamp(minimum, maximum)
        } else {
            default
        }
    };
    (
        bounded("offset_x", 0.0, -100_000.0, 100_000.0),
        bounded("offset_y", 0.0, -100_000.0, 100_000.0),
        bounded("rotation", 0.0, -360.0, 360.0),
        bounded("phase", 0.0, -1000.0, 1000.0),
        bounded("jitter", 1.0, 0.0, 1.0),
    )
}

fn glow_extraction_mask(pixel: [f32; 4], threshold: f32, softness: f32) -> f32 {
    let alpha = pixel[3];
    let luminance = pixel[0] * 0.2126 + pixel[1] * 0.7152 + pixel[2] * 0.0722;
    if alpha <= 0.0 || luminance <= 0.0 {
        return 0.0;
    }
    if softness <= 0.0 {
        return if luminance > threshold * alpha {
            1.0
        } else {
            0.0
        };
    }
    let relative_luminance = luminance / alpha;
    let lower = threshold - softness * 0.5;
    let t = ((relative_luminance - lower) / softness).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Grid 1.1 opt-in controls; old projects need no new marker when they use
/// precisely the legacy state. Animation/expression keys are authored use.
pub const GRID_MATERIAL_FEATURE: &str = "grid-material-mask.v1";
const GRID_CONTROLS: &[(&str, f64)] = &[
    ("vertical_lines",1.),("horizontal_lines",1.),("vertical_width",-1.),("horizontal_width",-1.),
    ("vertical_softness",-1.),("horizontal_softness",-1.),("columns",0.),("rows",0.),
    ("alpha_randomness",0.),("width_randomness",0.),("edge_distortion",0.),("noise_cells",8.),
    ("noise_octaves",3.),("seed",0.),("mask_output",0.),
    ("cell_value_output",0.),("cell_min",0.),("cell_max",1.),
];
pub fn grid_uses_new_controls(e:&Effect)->bool {
    e.kind==GRID_ID && GRID_CONTROLS.iter().any(|(k,d)|e.params.get(*k).is_some_and(|v|v!=d)
        ||e.animation.contains_key(*k)||e.expressions.contains_key(*k))
}
/// Certified material Grid has input-independent opaque scalar RGB. Do not
/// reinterpret legacy premultiplied artistic Grid output as a numeric map.
pub fn grid_opaque_mask(e:&Effect)->bool {
    e.kind==GRID_ID&&e.enabled&&(e.params.get("mask_output")==Some(&1.)||e.params.get("cell_value_output")==Some(&1.))
        &&e.animation.is_empty()&&e.expressions.is_empty()&&valid(e)
}

pub fn valid(e: &Effect) -> bool {
    if crate::missing_effects::opaque_saved_effect(e){return true;}
    if e.expressions.len() > 64
        || e.expressions.iter().any(|(property, expression)| {
            parameter_bounds(e, property).is_none()
                || parameter_is_integer(&e.kind, property)
                || crate::expressions::validate_parameter_expression(expression).is_err()
        })
        || !valid_animation(e)
    {
        return false;
    }
    let manifest = crate::plugin_api::bundled_manifest(&e.kind);
    let external = crate::plugin_api::external_effect_manifest(&e.kind);
    (CATALOG.iter().any(|c| c.0 == e.kind)
        || external.is_some() && (!e.kind.starts_with("studio.aetherflow.") || manifest.is_some())
        || crate::plugin_api::shipped_external_effect_manifest(&e.kind).is_some())
        && e.amount.is_finite()
        && range(&e.kind).contains(&e.amount)
        && e.params.iter().all(|(k, v)| {
            if let Some(manifest) = manifest {
                manifest
                    .parameters
                    .iter()
                    .find(|parameter| parameter.id == *k && parameter.id != "amount")
                    .and_then(|parameter| {
                        Some((
                            parameter.minimum.as_ref()?.as_f64()?,
                            parameter.maximum.as_ref()?.as_f64()?,
                        ))
                    })
                    .is_some_and(|(min, max)| {
                        v.is_finite()
                            && (min..=max).contains(v)
                            && (!parameter_is_integer(&e.kind, k) || v.fract() == 0.0)
                    })
            } else if let Some(manifest) = &external {
                manifest
                    .parameters
                    .iter()
                    .find(|parameter| parameter.id == *k && parameter.id != "amount")
                    .and_then(|parameter| {
                        Some((
                            parameter.minimum.as_ref()?.as_f64()?,
                            parameter.maximum.as_ref()?.as_f64()?,
                        ))
                    })
                    .is_some_and(|(minimum, maximum)| {
                        v.is_finite()
                            && (minimum..=maximum).contains(v)
                            && (!parameter_is_integer(&e.kind, k) || v.fract() == 0.0)
                    })
            } else if let Some(manifest) =
                crate::plugin_api::shipped_external_effect_manifest(&e.kind)
            {
                manifest
                    .parameters
                    .iter()
                    .find(|parameter| parameter.id == *k && parameter.id != "amount")
                    .and_then(|parameter| {
                        Some((
                            parameter.minimum.as_ref()?.as_f64()?,
                            parameter.maximum.as_ref()?.as_f64()?,
                        ))
                    })
                    .is_some_and(|(minimum, maximum)| {
                        v.is_finite()
                            && (minimum..=maximum).contains(v)
                            && (!parameter_is_integer(&e.kind, k) || v.fract() == 0.0)
                    })
            } else {
                v.is_finite()
                    && levels_parameter_spec(&e.kind, k)
                        .is_some_and(|(_, minimum, maximum, _)| (minimum..=maximum).contains(v))
                        .then_some(())
                        .or_else(|| {
                            parameters(&e.kind)
                                .iter()
                                .any(|p| p.0 == k && (p.3..=p.4).contains(v))
                                .then_some(())
                        })
                        .is_some()
                    && (!parameter_is_integer(&e.kind, k) || v.fract() == 0.0)
            }
        })
        && valid_curve_slots(e)
}

pub(crate) fn valid_curve_slots(effect: &Effect) -> bool {
    if !matches!(effect.kind.as_str(), "curves" | "studio.aetherflow.curves") {
        return true;
    }
    ["master", "red", "green", "blue", "alpha"]
        .into_iter()
        .all(|channel| {
            let count = effect
                .params
                .get(&format!("curve_{channel}_count"))
                .copied()
                .unwrap_or(0.);
            if count == 0. {
                return true;
            }
            if !(2.0..=10.0).contains(&count) || count.fract() != 0. {
                return false;
            }
            let start_y = effect
                .params
                .get(&format!("curve_{channel}_start_y"))
                .copied()
                .unwrap_or(if channel == "master" {
                    parameter(effect, "black")
                } else {
                    0.
                });
            let end_y = effect
                .params
                .get(&format!("curve_{channel}_end_y"))
                .copied()
                .unwrap_or(if channel == "master" {
                    parameter(effect, "white")
                } else {
                    1.
                });
            if !(0.0..=1.0).contains(&start_y) || !(0.0..=1.0).contains(&end_y) {
                return false;
            }
            let interior_count = count as usize - 2;
            let mut previous_x = 0.;
            for index in 0..interior_count {
                let x = effect
                    .params
                    .get(&format!("curve_{channel}_x{index}"))
                    .copied()
                    .unwrap_or(0.);
                let y = effect
                    .params
                    .get(&format!("curve_{channel}_y{index}"))
                    .copied()
                    .unwrap_or(0.);
                if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) || x <= previous_x {
                    return false;
                }
                previous_x = x;
            }
            previous_x < 1.0
        })
}
fn hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut n = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (y as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ seed;
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}
fn noise(x: f64, y: f64, seed: u64) -> f64 {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let smooth = |v: f64| v * v * (3. - 2. * v);
    let a = smooth(x - x.floor());
    let b = smooth(y - y.floor());
    (hash(ix, iy, seed) * (1. - a) + hash(ix + 1, iy, seed) * a) * (1. - b)
        + (hash(ix, iy + 1, seed) * (1. - a) + hash(ix + 1, iy + 1, seed) * a) * b
}
fn fractal(x: f64, y: f64, seed: u64) -> f64 {
    (noise(x, y, seed)
        + noise(x * 2., y * 2., seed + 1) * 0.5
        + noise(x * 4., y * 4., seed + 2) * 0.25
        + noise(x * 8., y * 8., seed + 3) * 0.125)
        / 1.875
}
fn turbulence_noise(
    x: f64,
    y: f64,
    seed: u64,
    octaves: f64,
    lacunarity: f64,
    persistence: f64,
) -> f64 {
    // Preserve the established output bit-for-bit for old projects and the
    // defaults exposed by the expanded controls.
    if octaves == 4.0 && lacunarity == 2.0 && persistence == 0.5 {
        return fractal(x, y, seed);
    }
    let octaves = if octaves.is_finite() {
        octaves.round().clamp(1.0, 8.0) as usize
    } else {
        4
    };
    let lacunarity = if lacunarity.is_finite() {
        lacunarity.clamp(1.0, 4.0)
    } else {
        2.0
    };
    let persistence = if persistence.is_finite() {
        persistence.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let (mut frequency, mut amplitude) = (1.0, 1.0);
    let (mut total, mut normalization) = (0.0, 0.0);
    for octave in 0..octaves {
        total += noise(
            x * frequency,
            y * frequency,
            seed.wrapping_add(octave as u64),
        ) * amplitude;
        normalization += amplitude;
        frequency *= lacunarity;
        amplitude *= persistence;
    }
    total / normalization
}
pub(crate) fn pixel(p: &[[f32; 4]], w: usize, h: usize, x: f64, y: f64) -> [f32; 4] {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = (x - x.floor()) as f32;
    let fy = (y - y.floor()) as f32;
    let mut result = [0.; 4];
    for (dx, dy, weight) in [
        (0, 0, (1. - fx) * (1. - fy)),
        (1, 0, fx * (1. - fy)),
        (0, 1, (1. - fx) * fy),
        (1, 1, fx * fy),
    ] {
        let x = ix + dx;
        let y = iy + dy;
        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
            for (c, v) in result.iter_mut().enumerate() {
                *v += p[y as usize * w + x as usize][c] * weight;
            }
        }
    }
    result
}
pub(crate) fn blur(p: &[[f32; 4]], w: usize, h: usize, r: usize) -> Vec<[f32; 4]> {
    if r == 0 {
        return p.to_vec();
    }
    let mut temp = vec![[0.; 4]; p.len()];
    let mut out = temp.clone();
    let divisor = (2 * r + 1) as f32;
    for y in 0..h {
        let mut sum = [0.; 4];
        for x in 0..=r.min(w - 1) {
            for (c, s) in sum.iter_mut().enumerate() {
                *s += p[y * w + x][c];
            }
        }
        for x in 0..w {
            for c in 0..4 {
                temp[y * w + x][c] = sum[c] / divisor;
                if x >= r {
                    sum[c] -= p[y * w + x - r][c];
                }
                if x + r + 1 < w {
                    sum[c] += p[y * w + x + r + 1][c];
                }
            }
        }
    }
    for x in 0..w {
        let mut sum = [0.; 4];
        for y in 0..=r.min(h - 1) {
            for (c, s) in sum.iter_mut().enumerate() {
                *s += temp[y * w + x][c];
            }
        }
        for y in 0..h {
            for c in 0..4 {
                out[y * w + x][c] = sum[c] / divisor;
                if y >= r {
                    sum[c] -= temp[(y - r) * w + x][c];
                }
                if y + r + 1 < h {
                    sum[c] += temp[(y + r + 1) * w + x][c];
                }
            }
        }
    }
    out
}
pub fn apply(image: &mut Image, effects: &[Effect]) {
    apply_precision(image, effects, false);
}
pub fn apply_precision(image: &mut Image, effects: &[Effect], hdr: bool) {
    let _ = try_apply_precision(image, effects, hdr);
}
pub fn try_apply_precision(
    image: &mut Image,
    effects: &[Effect],
    hdr: bool,
) -> Result<(), crate::plugin_api::RegistryError> {
    try_apply_precision_with_particle_sprite(image, effects, hdr, None)
}

pub fn try_apply_precision_with_particle_sprite(
    image: &mut Image,
    effects: &[Effect],
    hdr: bool,
    particle_sprite: Option<&crate::plugin_api::WorkerSprite>,
) -> Result<(), crate::plugin_api::RegistryError> {
    try_apply_precision_with_particle_sprite_inputs(
        image,
        effects,
        hdr,
        ParticleRenderInputs {
            sprite: particle_sprite,
            ..Default::default()
        },
    )
}

#[derive(Clone, Copy, Default)]
struct ParticleRenderInputs<'a> {
    sprite: Option<&'a crate::plugin_api::WorkerSprite>,
    sprite_atlas: Option<&'a crate::plugin_api::WorkerSpriteAtlas>,
    positions: Option<&'a [[f64; 2]]>,
    appearance: Option<&'a [crate::document::ParticleAppearanceSample]>,
    over_life: Option<&'a [crate::document::ParticleResolvedAppearanceSample]>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn try_apply_precision_with_resolved_over_life_payload(
    image: &mut Image,
    effects: &[Effect],
    hdr: bool,
    particle_sprite: Option<&crate::plugin_api::WorkerSprite>,
    particle_sprite_atlas: Option<&crate::plugin_api::WorkerSpriteAtlas>,
    positions: Option<&[[f64; 2]]>,
    appearance_samples: Option<&[crate::document::ParticleAppearanceSample]>,
    over_life_samples: Option<&[crate::document::ParticleResolvedAppearanceSample]>,
) -> Result<(), crate::plugin_api::RegistryError> {
    try_apply_precision_with_particle_sprite_inputs(
        image,
        effects,
        hdr,
        ParticleRenderInputs {
            sprite: particle_sprite,
            sprite_atlas: particle_sprite_atlas,
            positions,
            appearance: appearance_samples,
            over_life: over_life_samples,
        },
    )
}

fn try_apply_precision_with_particle_sprite_inputs(
    image: &mut Image,
    effects: &[Effect],
    hdr: bool,
    inputs: ParticleRenderInputs<'_>,
) -> Result<(), crate::plugin_api::RegistryError> {
    let ParticleRenderInputs {
        sprite: particle_sprite,
        sprite_atlas: particle_sprite_atlas,
        positions: resolved_particle_positions,
        appearance: appearance_samples,
        over_life: over_life_samples,
    } = inputs;
    let w = image.width as usize;
    let h = image.height as usize;
    let time = image.time.seconds();
    for original in effects.iter().filter(|e| e.enabled) {
        let evaluated = animated(original, image.time);
        let e = &evaluated;
        if matches!(
            e.kind.as_str(),
            BUILTIN_DIRECTIONAL_BLUR_ID | BUILTIN_DROP_SHADOW_ID
        ) {
            return Err(crate::plugin_api::RegistryError::Worker(format!(
                "effect {} requires the native GPU renderer",
                e.kind
            )));
        }
        // Direct effect callers do not have a Document from which to resolve
        // bound emitters. For ordinary point/box systems, however, the shared
        // particle sampler is sufficient to derive stable IDs and positions.
        // Keep this opt-in to appearance effects so the legacy no-appearance
        // path retains its exact historical evaluation and pixel arithmetic.
        let auto_particle_samples = if e.kind == "particles"
            && (e.particle_appearance.is_some() || e.particle_over_life.is_some())
            && appearance_samples.is_none()
            && resolved_particle_positions.is_none()
            && e.curve_emitter.is_none()
            && e.emitter_source.is_none()
            && particle_sprite_atlas.is_none()
        {
            Some(
                particle_samples_for_sprite(original, image.width, image.height, image.time)
                    .map_err(|failure| {
                        crate::plugin_api::RegistryError::Worker(failure.to_string())
                    })?,
            )
        } else {
            None
        };
        let auto_particle_positions = auto_particle_samples.as_ref().map(|samples| {
            samples
                .iter()
                .map(|sample| sample.position)
                .collect::<Vec<_>>()
        });
        let auto_appearance_samples = auto_particle_samples.as_ref().and_then(|samples| {
            e.particle_appearance
                .filter(|_| e.particle_over_life.is_none())
                .map(|config| {
                    samples
                        .iter()
                        .map(|sample| config.sample(sample.id).quantized_for_worker())
                        .collect::<Vec<_>>()
                })
        });
        let auto_over_life_samples = auto_particle_samples.as_ref().and_then(|samples| {
            e.particle_over_life.as_ref().map(|over_life| {
                samples
                    .iter()
                    .map(|sample| {
                        over_life
                            .resolve(
                                e.particle_appearance.map_or(
                                    crate::document::ParticleAppearanceSample {
                                        size_multiplier: 1.0,
                                        rotation_degrees: 0.0,
                                        color_multiplier: [1.0; 3],
                                    },
                                    |config| config.sample(sample.id),
                                ),
                                sample.normalized_age,
                            )
                            .quantized_for_worker()
                    })
                    .collect::<Vec<_>>()
            })
        });
        let resolved_particle_positions =
            resolved_particle_positions.or(auto_particle_positions.as_deref());
        let appearance_samples = appearance_samples.or(auto_appearance_samples.as_deref());
        let over_life_samples = over_life_samples.or(auto_over_life_samples.as_deref());
        let external_id = crate::plugin_api::external_effect_manifest(&e.kind)
            .map(|_| e.kind.as_str())
            .or_else(|| {
                crate::plugin_api::external_replacement_for_legacy_effect(&e.kind)
                    .filter(|id| crate::plugin_api::external_effect_manifest(id).is_some())
            });
        if let Some(external_id) = external_id {
            let mut params = e.params.clone();
            if e.kind == "turbulence_noise" {
                let (octaves, lacunarity, persistence) = turbulence_noise_controls(e);
                params.insert("octaves".into(), octaves);
                params.insert("lacunarity".into(), lacunarity);
                params.insert("persistence".into(), persistence);
            }
            if crate::plugin_api::external_effect_manifest(external_id).is_some_and(|manifest| {
                manifest
                    .parameters
                    .iter()
                    .any(|parameter| parameter.id == "amount")
            }) {
                params.insert("amount".into(), e.amount);
            }
            let baked_positions = if appearance_samples.is_some() || over_life_samples.is_some() {
                Some(
                    resolved_particle_positions
                        .ok_or_else(|| {
                            crate::plugin_api::RegistryError::Worker(
                                "particle appearance requires host-resolved positions".into(),
                            )
                        })?
                        .to_vec(),
                )
            } else if let Some(atlas) = particle_sprite_atlas {
                Some(atlas.particle_positions.clone())
            } else if original.curve_emitter.is_some() || original.emitter_source.is_some() {
                Some(
                    resolved_particle_positions
                        .ok_or_else(|| {
                            crate::plugin_api::RegistryError::Worker(
                                "Bound particle emitters require host-resolved positions".into(),
                            )
                        })?
                        .to_vec(),
                )
            } else if original.kind == "particles" {
                if let Some(reference) = original
                    .simulation_bake
                    .as_ref()
                    .filter(|reference| reference.frozen)
                {
                    Some(
                        crate::particle_bake::frozen_positions_for_render(
                            original,
                            reference,
                            image.time,
                            image.width,
                            image.height,
                        )
                        .map_err(|_| {
                            crate::plugin_api::RegistryError::Worker(
                                "frozen particle bake is invalid".into(),
                            )
                        })?,
                    )
                } else if particle_system_version(original) == 2 {
                    Some(
                        particle_system_positions_v2(
                            original,
                            image.width,
                            image.height,
                            image.time,
                        )
                        .map_err(|error| {
                            crate::plugin_api::RegistryError::Worker(error.to_string())
                        })?,
                    )
                } else {
                    None
                }
            } else {
                None
            };
            if crate::plugin_api::apply_enabled_external_image_effect_with_particle_payload_and_appearance(
                external_id,
                image,
                params,
                hdr,
                baked_positions,
                particle_sprite.cloned(),
                particle_sprite_atlas.cloned(),
                appearance_samples.map(<[_]>::to_vec),
                over_life_samples.map(<[_]>::to_vec),
            )? {
                continue;
            }
            // An untrusted replacement package must never run. If this is a
            // migrated built-in ID, keep existing projects usable through the
            // host-owned fallback until the replacement is explicitly trusted.
            if crate::plugin_api::bundled_manifest(&e.kind).is_none()
                && crate::plugin_api::external_replacement_for_legacy_effect(&e.kind).is_none()
            {
                return Err(crate::plugin_api::RegistryError::Worker(format!(
                    "effect {} is installed but not trusted and enabled in Preferences",
                    e.kind
                )));
            }
        }
        if matches!(
            e.kind.as_str(),
            "studio.aetherflow.levels" | "studio.aetherflow.hue-saturation"
        ) && crate::plugin_api::external_effect_manifest(&e.kind).is_none()
        {
            return Err(crate::plugin_api::RegistryError::Worker(format!(
                "effect worker package {} is unavailable",
                e.kind
            )));
        }
        if e.kind == "particles" && particle_system_enabled(e) {
            if let Err(message) = validate_particle_over_life(e) {
                return Err(crate::plugin_api::RegistryError::Worker(message.into()));
            }
            if e.sprite_source.is_some()
                && particle_sprite.is_none()
                && particle_sprite_atlas.is_none()
            {
                return Err(crate::plugin_api::RegistryError::Worker(
                    "particle sprite source was not resolved by the host".into(),
                ));
            }
            if e.emitter_source.is_some() && resolved_particle_positions.is_none() {
                return Err(crate::plugin_api::RegistryError::Worker(
                    "Image emitter requires host-resolved positions".into(),
                ));
            }
            if e.particle_appearance.is_some()
                && e.particle_over_life.is_none()
                && appearance_samples.is_none()
            {
                return Err(crate::plugin_api::RegistryError::Worker(
                    "particle appearance samples were not resolved by the host".into(),
                ));
            }
            if e.particle_over_life.is_some() && over_life_samples.is_none() {
                return Err(crate::plugin_api::RegistryError::Worker(
                    "particle over-life samples were not resolved by the host".into(),
                ));
            }
            apply_particle_system_with_resolved_over_life_appearance(
                image,
                e,
                original,
                particle_sprite,
                particle_sprite_atlas,
                resolved_particle_positions,
                appearance_samples,
                over_life_samples,
            )
            .map_err(|error| {
                crate::plugin_api::RegistryError::Worker(format!(
                    "particle system parameters are invalid: {error}"
                ))
            })?;
            continue;
        }
        if crate::plugin_api::bundled_manifest(&e.kind).is_some() {
            // These IDs are allowlisted by bundled, versioned manifests.
            crate::plugin_api::apply_bundled_image_effect_with_params(
                &e.kind, image, e.amount, &e.params, hdr,
            )?;
            continue;
        }
        match e.kind.as_str() {
            // Analysis-only layer effect. It deliberately leaves the rendered
            // pixels unchanged; solver output is retained separately in project data.
            "camera_tracker" => {}
            "chroma_key" | "luma_key" => crate::gpu_chroma::single(image, e),
            "blur" => {
                image.pixels = blur(&image.pixels, w, h, e.amount.round() as usize);
            }
            "glow" => {
                let threshold = parameter(e, "threshold") as f32;
                let softness = parameter(e, "threshold_softness") as f32;
                let bright: Vec<_> = image
                    .pixels
                    .iter()
                    .map(|pixel| {
                        let mask = glow_extraction_mask(*pixel, threshold, softness);
                        pixel.map(|channel| channel * mask)
                    })
                    .collect();
                let glow = blur(&bright, w, h, parameter(e, "radius").round() as usize);
                for (p, g) in image.pixels.iter_mut().zip(glow) {
                    let a = (p[3] + g[3] * e.amount as f32).min(1.);
                    for c in 0..3 {
                        p[c] = (p[c] + g[c] * e.amount as f32).min(a);
                    }
                    p[3] = a;
                }
            }
            "gradient" | "turbulence_noise" | "voronoi" => {
                let scale = parameter(e, "scale").max(1.);
                let phase = time * parameter(e, "speed");
                let seed = parameter(e, "seed") as u64;
                let angle = parameter(e, "angle").to_radians();
                let (s, c) = angle.sin_cos();
                let extent = (w as f64 * c.abs() + h as f64 * s.abs()).max(1.);
                let start = ["redA", "greenA", "blueA"].map(|k| parameter(e, k));
                let end = ["redB", "greenB", "blueB"].map(|k| parameter(e, k));
                let (octaves, lacunarity, persistence) = turbulence_noise_controls(e);
                let (offset_x, offset_y, rotation, pattern_phase) =
                    turbulence_transform_controls(e);
                let voronoi_controls = if e.kind == "voronoi" {
                    voronoi_transform_controls(e)
                } else {
                    (0.0, 0.0, 0.0, 0.0, 1.0)
                };
                let (rotation_sin, rotation_cos) = rotation.to_radians().sin_cos();
                let transform_identity = offset_x == 0.0 && offset_y == 0.0 && rotation == 0.0;
                let ramp_shape = parameter(e, "ramp_shape");
                let gradient_point = |ids: [&str; 2]| {
                    [
                        parameter(e, ids[0]) * w as f64,
                        parameter(e, ids[1]) * h as f64,
                    ]
                };
                let ramp_origin = gradient_point(RAMP_START);
                let ramp_tip = gradient_point(RAMP_END);
                let ramp_delta = [ramp_tip[0] - ramp_origin[0], ramp_tip[1] - ramp_origin[1]];
                let ramp_length2 = ramp_delta[0] * ramp_delta[0] + ramp_delta[1] * ramp_delta[1];
                let ramp_scatter = parameter(e, "ramp_scatter");
                for y in 0..h {
                    for x in 0..w {
                        let p = &mut image.pixels[y * w + x];
                        let v = if e.kind == "gradient" {
                            let finite = |name, default| {
                                let value = parameter(e, name);
                                if value.is_finite() {
                                    value
                                } else {
                                    default
                                }
                            };
                            let center_x = finite("center_x", 0.5).clamp(0., 1.);
                            let center_y = finite("center_y", 0.5).clamp(0., 1.);
                            let spread = finite("spread", 1.).clamp(0.25, 2.);
                            let midpoint = finite("midpoint", 0.5).clamp(0.1, 0.9);
                            let legacy = center_x == 0.5
                                && center_y == 0.5
                                && spread == 1.
                                && midpoint == 0.5;
                            let raw = if ramp_shape != 0. {
                                let dx = x as f64 - ramp_origin[0];
                                let dy = y as f64 - ramp_origin[1];
                                if ramp_length2 < 1e-8 {
                                    0.
                                } else if ramp_shape == 2. {
                                    ((dx * dx + dy * dy) / ramp_length2).sqrt()
                                } else {
                                    (dx * ramp_delta[0] + dy * ramp_delta[1]) / ramp_length2
                                }
                            } else if legacy {
                                ((x as f64 - w as f64 / 2.) * c + (y as f64 - h as f64 / 2.) * s)
                                    / extent
                                    + 0.5
                            } else {
                                ((x as f64 - center_x * w as f64) * c
                                    + (y as f64 - center_y * h as f64) * s)
                                    / (extent * spread)
                                    + 0.5
                            }
                            .clamp(0., 1.);
                            let raw =
                                if ramp_shape != 0. && ramp_length2 >= 1e-8 && ramp_scatter > 0. {
                                    let cell_x = (x * 1024 / w) as u32;
                                    let cell_y = (y * 1024 / h) as u32;
                                    let n = (cell_x.wrapping_mul(0x9e3779b9)
                                        ^ cell_y.wrapping_mul(0x85ebca6b))
                                    .wrapping_mul(0xc2b2ae35);
                                    let signed = f64::from((n ^ (n >> 16)) & 65535) / 65535. - 0.5;
                                    (raw + signed * ramp_scatter / 1000.).clamp(0., 1.)
                                } else {
                                    raw
                                };
                            if legacy {
                                raw
                            } else if raw <= midpoint {
                                0.5 * raw / midpoint
                            } else {
                                0.5 + 0.5 * (raw - midpoint) / (1. - midpoint)
                            }
                        } else if e.kind == "voronoi" {
                            let (offset_x, offset_y, rotation, voronoi_phase, jitter) =
                                voronoi_controls;
                            let identity = offset_x == 0.0 && offset_y == 0.0 && rotation == 0.0;
                            let (nx, ny) = if identity && voronoi_phase == 0.0 {
                                // Preserve the old expression exactly for existing projects.
                                (x as f64 / scale + phase, y as f64 / scale)
                            } else if identity {
                                (x as f64 / scale + phase + voronoi_phase, y as f64 / scale)
                            } else {
                                let center_x = w as f64 / 2.0;
                                let center_y = h as f64 / 2.0;
                                let dx = x as f64 - center_x;
                                let dy = y as f64 - center_y;
                                let (sine, cosine) = rotation.to_radians().sin_cos();
                                (
                                    (dx * cosine - dy * sine + center_x + offset_x) / scale
                                        + phase
                                        + voronoi_phase,
                                    (dx * sine + dy * cosine + center_y + offset_y) / scale,
                                )
                            };
                            let ix = nx.floor() as i64;
                            let iy = ny.floor() as i64;
                            let mut distance = f64::INFINITY;
                            for dy in -1..=1 {
                                for dx in -1..=1 {
                                    let hash_x = hash(ix + dx, iy + dy, seed);
                                    let hash_y = hash(ix + dx, iy + dy, seed + 19);
                                    let feature_x = if jitter == 1.0 {
                                        hash_x
                                    } else {
                                        0.5 + (hash_x - 0.5) * jitter
                                    };
                                    let feature_y = if jitter == 1.0 {
                                        hash_y
                                    } else {
                                        0.5 + (hash_y - 0.5) * jitter
                                    };
                                    let px = (ix + dx) as f64 + feature_x;
                                    let py = (iy + dy) as f64 + feature_y;
                                    distance = distance.min((nx - px).hypot(ny - py));
                                }
                            }
                            distance.min(1.)
                        } else {
                            if transform_identity && pattern_phase == 0.0 {
                                // Exact legacy arithmetic for old projects and identity controls.
                                turbulence_noise(
                                    x as f64 / scale + phase,
                                    y as f64 / scale,
                                    seed,
                                    octaves,
                                    lacunarity,
                                    persistence,
                                )
                            } else {
                                let center_x = w as f64 / 2.0;
                                let center_y = h as f64 / 2.0;
                                let dx = x as f64 - center_x;
                                let dy = y as f64 - center_y;
                                let noise_x = if transform_identity {
                                    x as f64 / scale + phase
                                } else {
                                    (dx * rotation_cos - dy * rotation_sin + center_x + offset_x)
                                        / scale
                                        + phase
                                };
                                let noise_y = if transform_identity {
                                    y as f64 / scale
                                } else {
                                    (dx * rotation_sin + dy * rotation_cos + center_y + offset_y)
                                        / scale
                                };
                                turbulence_noise(
                                    noise_x + pattern_phase,
                                    noise_y,
                                    seed,
                                    octaves,
                                    lacunarity,
                                    persistence,
                                )
                            }
                        };
                        let color = if e.kind == "gradient" {
                            [0, 1, 2].map(|i| start[i] * (1. - v) + end[i] * v)
                        } else {
                            [v; 3]
                        };
                        for channel in 0..3 {
                            p[channel] = p[channel] * (1. - e.amount as f32)
                                + color[channel] as f32 * p[3] * e.amount as f32;
                        }
                    }
                }
            }
            "particles" => {
                let system_version = parameter(e, "particle_system_version");
                if !system_version.is_finite()
                    || (system_version != 0.0 && system_version != 1.0 && system_version != 2.0)
                {
                    return Err(crate::plugin_api::RegistryError::Worker(
                        "unsupported particle system version".into(),
                    ));
                }
                if particle_system_enabled(e) {
                    apply_particle_system_with_config(image, e, original).map_err(|error| {
                        crate::plugin_api::RegistryError::Worker(format!(
                            "particle system parameters are invalid: {error}"
                        ))
                    })?;
                    continue;
                }
                let source = image.pixels.clone();
                image.pixels.fill([0.; 4]);
                let seed = parameter(e, "seed") as u64;
                let radius = parameter(e, "size");
                for i in 0..e.amount.round() as i64 {
                    let cx = hash(i, 0, seed) * w as f64;
                    let cy = (hash(i, 1, seed) * h as f64 + time * parameter(e, "speed"))
                        .rem_euclid(h as f64);
                    for y in ((cy - radius).floor().max(0.) as usize)
                        ..((cy + radius + 1.).ceil().min(h as f64) as usize)
                    {
                        for x in ((cx - radius).floor().max(0.) as usize)
                            ..((cx + radius + 1.).ceil().min(w as f64) as usize)
                        {
                            let a = (radius + 0.5
                                - (x as f64 + 0.5 - cx).hypot(y as f64 + 0.5 - cy))
                            .clamp(0., 1.) as f32
                                * source[y * w + x][3];
                            let p = &mut image.pixels[y * w + x];
                            for v in p {
                                *v = a + *v * (1. - a);
                            }
                        }
                    }
                }
            }
            "wave" | "turbulence_distort" | "fractal_distort" => {
                let source = image.pixels.clone();
                let scale = parameter(e, "scale");
                let phase = time * parameter(e, "speed");
                let seed = parameter(e, "seed") as u64;
                for y in 0..h {
                    for x in 0..w {
                        let nx = x as f64 / scale;
                        let ny = y as f64 / scale;
                        let (dx, dy) = if e.kind == "wave" {
                            ((ny * std::f64::consts::TAU + phase).sin(), 0.)
                        } else if e.kind == "fractal_distort" {
                            (
                                fractal(nx + phase, ny, seed) * 2. - 1.,
                                fractal(nx, ny + phase, seed + 31) * 2. - 1.,
                            )
                        } else {
                            (
                                noise(nx + phase, ny, seed) * 2. - 1.,
                                noise(nx, ny + phase, seed + 31) * 2. - 1.,
                            )
                        };
                        image.pixels[y * w + x] = pixel(
                            &source,
                            w,
                            h,
                            x as f64 + dx * e.amount,
                            y as f64 + dy * e.amount,
                        );
                    }
                }
            }
            _ => {
                for p in &mut image.pixels {
                    let a = p[3] as f64;
                    let mut color = if a > 0. {
                        [p[0] as f64 / a, p[1] as f64 / a, p[2] as f64 / a, a]
                    } else {
                        [0.; 4]
                    };
                    crate::evaluate::effects_precision(&mut color, std::slice::from_ref(e), hdr);
                    for c in 0..3 {
                        p[c] = (color[c] * a) as f32;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Five fixed input positions, independently editable output values.
/// Linear segments avoid overshoot and preserve an exact identity curve.
pub fn curve(e: &Effect, x: f64) -> f64 {
    let values = ["black", "shadow", "mid", "light", "white"].map(|key| parameter(e, key));
    let x = x.clamp(0., 1.) * 4.;
    let i = (x.floor() as usize).min(3);
    values[i] + (values[i + 1] - values[i]) * (x - i as f64)
}

fn curve_slot(effect: &Effect, channel: &str, x: f64, fallback_legacy: bool) -> f64 {
    let count = parameter(effect, &format!("curve_{channel}_count")) as usize;
    if count == 0 {
        return if fallback_legacy { curve(effect, x) } else { x };
    }
    let point = |index: usize| match index {
        0 => (
            0.,
            effect
                .params
                .get(&format!("curve_{channel}_start_y"))
                .copied()
                .unwrap_or(if channel == "master" {
                    parameter(effect, "black")
                } else {
                    0.
                }),
        ),
        index if index + 1 == count => (
            1.,
            effect
                .params
                .get(&format!("curve_{channel}_end_y"))
                .copied()
                .unwrap_or(if channel == "master" {
                    parameter(effect, "white")
                } else {
                    1.
                }),
        ),
        index => (
            parameter(effect, &format!("curve_{channel}_x{}", index - 1)),
            parameter(effect, &format!("curve_{channel}_y{}", index - 1)),
        ),
    };
    let mut left = point(0);
    for index in 1..count {
        let right = point(index);
        if x <= right.0 {
            return interpolate_curve_segment(left, right, x);
        }
        left = right;
    }
    let previous = point(count - 2);
    interpolate_curve_segment(previous, left, x)
}

/// Piecewise-linear normalized curve evaluator shared by existing color
/// curves and particle over-life controls. Endpoints clamp; callers validate
/// point ordering and bounds before evaluation.
pub(crate) fn evaluate_normalized_curve(points: &[[f64; 2]], x: f64) -> f64 {
    if points.len() < 2 {
        return 1.0;
    }
    let x = x.clamp(0.0, 1.0);
    let mut left = (points[0][0], points[0][1]);
    for &right in &points[1..] {
        if x <= right[0] {
            return interpolate_curve_segment(left, (right[0], right[1]), x);
        }
        left = (right[0], right[1]);
    }
    left.1
}

fn interpolate_curve_segment(left: (f64, f64), right: (f64, f64), x: f64) -> f64 {
    let t = (x - left.0) / (right.0 - left.0);
    left.1 + (right.1 - left.1) * t
}

/// Apply curves to a premultiplied RGBA pixel. The legacy-only branch is kept
/// byte-for-byte equivalent in operation order when no editable curve exists.
pub fn apply_curves_premultiplied(effect: &Effect, color: &mut [f64; 4], hdr: bool) {
    let amount = effect.amount;
    let alpha = color[3];
    let extended = ["master", "red", "green", "blue", "alpha"]
        .into_iter()
        .any(|channel| parameter(effect, &format!("curve_{channel}_count")) > 0.);
    if extended && !valid_curve_slots(effect) {
        return;
    }
    if !extended {
        for channel in &mut color[..3] {
            let x = (*channel / alpha.max(f64::EPSILON)).clamp(0., 1.);
            let mapped = curve(effect, x) * alpha;
            let value = *channel * (1. - amount) + mapped * amount;
            *channel = if hdr { value } else { value.clamp(0., alpha) };
        }
        return;
    }

    let original = [0, 1, 2].map(|index| {
        if alpha > f64::EPSILON {
            color[index] / alpha
        } else {
            0.
        }
    });
    let master = original.map(|value| curve_slot(effect, "master", value, true));
    let mapped_rgb = ["red", "green", "blue"].map(|channel| {
        let index = match channel {
            "red" => 0,
            "green" => 1,
            _ => 2,
        };
        curve_slot(effect, channel, master[index], false)
    });
    let mapped_alpha = curve_slot(effect, "alpha", alpha, false);
    let output_alpha = alpha * (1. - amount) + mapped_alpha * amount;
    for index in 0..3 {
        let straight = original[index] * (1. - amount) + mapped_rgb[index] * amount;
        let value = straight * output_alpha;
        color[index] = if hdr {
            value
        } else {
            value.clamp(0., output_alpha)
        };
    }
    color[3] = if hdr {
        output_alpha
    } else {
        output_alpha.clamp(0., 1.)
    };
}

/// Native Track sampling shared with transform animation. Diagnostic modes are never authored here.
pub fn animated(effect: &Effect, time: crate::document::Time) -> Effect {
    let mut out = effect.clone();
    out.animation.clear();
    out.expressions.clear();
    for (key, track) in &effect.animation {
        if let Ok(value) = crate::evaluate::sample(track, time) {
            if let Some(v) = value.as_f64() {
                if key == "amount" {
                    out.amount = v;
                } else {
                    let sampled = if key.starts_with("curve_") && key.ends_with("_count")
                        || (key == "seed"
                            && effect.kind == "particles"
                            && particle_system_version(effect) == 2)
                    {
                        v.round()
                    } else {
                        v
                    };
                    out.params.insert(key.clone(), sampled);
                }
            }
        }
    }
    for (property, expression) in effect
        .expressions
        .iter()
        .filter(|(_, expression)| expression.enabled)
    {
        let authored = |at| {
            effect
                .animation
                .get(property)
                .and_then(|track| crate::evaluate::sample(track, at).ok()?.as_f64())
                .unwrap_or_else(|| {
                    if property == "amount" {
                        effect.amount
                    } else {
                        parameter(effect, property)
                    }
                })
        };
        let result = crate::expressions::sample_parameter_expression(expression, time, authored);
        if let Ok(value) = result {
            if parameter_bounds(effect, property).is_some_and(|bounds| bounds.contains(&value)) {
                if property == "amount" {
                    out.amount = value;
                } else {
                    out.params.insert(property.clone(), value);
                }
            }
        }
    }
    out
}
#[cfg(test)]
mod levels_effect_tests {
    use super::*;

    #[test]
    fn noise_generators_start_still_and_keep_legacy_evolution() {
        for kind in [
            "turbulence_noise",
            "voronoi",
            "com.aetherflow.builtin.turbulence-noise",
            "com.aetherflow.builtin.voronoi-noise",
        ] {
            let mut effect = default_effect(kind);
            assert_eq!(effect.params.remove("speed"), Some(0.), "{kind}");
            if matches!(kind, "turbulence_noise" | "voronoi") {
                assert_eq!(parameter(&effect, "speed"), 0.2, "{kind}");
            }
            effect.params.insert("speed".into(), -0.5);
            assert_eq!(parameter(&effect, "speed"), -0.5, "{kind}");
        }
    }

    #[test]
    fn invalid_bundled_adapter_parameters_are_not_silently_discarded() {
        let time = crate::document::Time::new(0, 1).unwrap();
        let mut image = crate::render::Image {
            role: crate::render::ImageRole::Color,
            width: 1,
            height: 1,
            time,
            pixels: vec![[0.2, 0.3, 0.4, 1.0]],
        };
        let original = image.pixels.clone();
        let mut effect = default_effect("studio.aetherflow.invert");
        effect.amount = 2.0;
        let result = try_apply_precision(&mut image, std::slice::from_ref(&effect), false);
        assert!(
            result.is_err(),
            "invalid bundled parameters must be reported"
        );
        assert_eq!(
            image.pixels, original,
            "failed adapter must not alter pixels"
        );
    }

    #[test]
    fn levels_defaults_cover_each_channel_and_validate_without_installed_package() {
        let effect = default_effect("studio.aetherflow.levels");
        assert_eq!(effect.params.len(), 35);
        for channel in LEVELS_CHANNELS {
            assert_eq!(parameter(&effect, &format!("{channel}InputBlack")), 0.0);
            assert_eq!(parameter(&effect, &format!("{channel}InputWhite")), 1.0);
            assert_eq!(parameter(&effect, &format!("{channel}Gamma")), 1.0);
            assert_eq!(parameter(&effect, &format!("{channel}OutputBlack")), 0.0);
            assert_eq!(parameter(&effect, &format!("{channel}OutputWhite")), 1.0);
            assert_eq!(parameter(&effect, &format!("{channel}ClipBlack")), 1.0);
            assert_eq!(parameter(&effect, &format!("{channel}ClipWhite")), 1.0);
        }
        assert!(valid(&effect));

        let mut invalid = effect;
        invalid.params.insert("redGamma".into(), 0.0);
        assert!(!valid(&invalid));
    }

    #[test]
    fn levels_clip_switches_require_discrete_hold_tracks() {
        let mut effect = default_effect("studio.aetherflow.levels");
        let make_track = |interpolation: &str, second: f64| crate::document::Track {
            property: "redClipBlack".into(),
            interpolation: interpolation.into(),
            keys: vec![
                crate::document::Key {
                    tangents: None,
                    time: crate::document::Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0),
                },
                crate::document::Key {
                    tangents: None,
                    time: crate::document::Time::new(1, 1).unwrap(),
                    value: serde_json::json!(second),
                },
            ],
        };
        effect
            .animation
            .insert("redClipBlack".into(), make_track("linear", 1.0));
        assert!(!valid_animation(&effect));
        effect
            .animation
            .insert("redClipBlack".into(), make_track("hold", 0.5));
        assert!(!valid_animation(&effect));
        effect
            .animation
            .insert("redClipBlack".into(), make_track("hold", 1.0));
        assert!(valid_animation(&effect));
    }

    #[test]
    fn hue_saturation_manifest_defaults_validate_without_a_package_scan() {
        let effect = default_effect("studio.aetherflow.hue-saturation");
        assert_eq!(effect.amount, 0.0);
        assert_eq!(effect.params.len(), 48);
        assert_eq!(parameter(&effect, "colorize"), 0.0);
        assert!(valid(&effect));
        assert!(parameter_requires_hold(&effect.kind, "colorize"));
    }
}

pub fn parameter_bounds(e: &Effect, name: &str) -> Option<std::ops::RangeInclusive<f64>> {
    if name == "amount" {
        Some(range(&e.kind))
    } else if let Some(manifest) = crate::plugin_api::bundled_manifest(&e.kind) {
        manifest
            .parameters
            .iter()
            .find(|parameter| parameter.id == name && parameter.id != "amount")
            .and_then(|parameter| {
                Some((
                    parameter.minimum.as_ref()?.as_f64()?,
                    parameter.maximum.as_ref()?.as_f64()?,
                ))
            })
            .map(|(minimum, maximum)| minimum..=maximum)
    } else if let Some(manifest) = crate::plugin_api::external_effect_manifest(&e.kind) {
        manifest
            .parameters
            .iter()
            .find(|parameter| parameter.id == name && parameter.id != "amount")
            .and_then(|parameter| {
                Some((
                    parameter.minimum.as_ref()?.as_f64()?,
                    parameter.maximum.as_ref()?.as_f64()?,
                ))
            })
            .map(|(minimum, maximum)| minimum..=maximum)
    } else if let Some(manifest) = crate::plugin_api::shipped_external_effect_manifest(&e.kind) {
        manifest
            .parameters
            .iter()
            .find(|parameter| parameter.id == name && parameter.id != "amount")
            .and_then(|parameter| {
                Some((
                    parameter.minimum.as_ref()?.as_f64()?,
                    parameter.maximum.as_ref()?.as_f64()?,
                ))
            })
            .map(|(minimum, maximum)| minimum..=maximum)
    } else {
        levels_parameter_spec(&e.kind, name)
            .map(|(_, minimum, maximum, _)| minimum..=maximum)
            .or_else(|| {
                parameters(&e.kind)
                    .iter()
                    .find(|p| p.0 == name)
                    .map(|p| p.3..=p.4)
            })
    }
}

pub fn set_parameter_expression(
    effect: &mut Effect,
    property: &str,
    source: &str,
) -> crate::Result<()> {
    if source.is_empty() {
        effect.expressions.remove(property);
        return Ok(());
    }
    let formula = crate::expressions::Expression {
        version: 1,
        enabled: true,
        source: source.into(),
    };
    crate::expressions::validate_parameter_expression(&formula)?;
    if parameter_bounds(effect, property).is_none() || parameter_is_integer(&effect.kind, property)
    {
        return Err(crate::error(
            "EXPRESSION_ERROR",
            property,
            "A continuous numeric effect parameter is required",
        ));
    }
    effect.expressions.insert(property.into(), formula);
    Ok(())
}

pub fn valid_animation(e: &Effect) -> bool {
    e.animation.len() <= 64
        && e.animation.iter().all(|(name, t)| {
            let bounds = parameter_bounds(e, name);
            bounds.is_some_and(|bounds| {
                !t.keys.is_empty()
                    && t.keys.len() <= 256
                    && ["linear", "smooth", "hold", "weighted"].contains(&t.interpolation.as_str())
                    && (!parameter_requires_hold(&e.kind, name) || t.interpolation == "hold")
                    && (!t.has_side_modes() || (!parameter_requires_hold(&e.kind, name)
                        && !(e.kind == "particles" && name == "rate")))
                    && t.keys
                        .windows(2)
                        .all(|w| w[0].time.compare(w[1].time).is_lt())
                    && t.keys.iter().all(|k| {
                        k.time.validated().is_ok()
                            && k.tangents.is_none_or(|t| {
                                t.incoming_mode != Some(crate::document::TemporalMode::Hold)
                                    && t.incoming
                                    .iter()
                                    .chain(&t.outgoing)
                                    .all(|v| v.is_finite() && (0.0..=1.).contains(v))
                            })
                            && k.time.seconds().abs() <= 86400.
                            && k.value.as_f64().is_some_and(|v| {
                                v.is_finite()
                                    && bounds.contains(&v)
                                    && (!parameter_is_integer(&e.kind, name) || v.fract() == 0.0)
                            })
                    })
            })
        })
}

#[cfg(test)]
mod camera_tracker_effect_tests {
    use super::*;

    #[test]
    fn effects_menu_uses_one_canonical_label_per_migrated_color_effect() {
        let menu = menu_catalog().collect::<Vec<_>>();
        let color = menu
            .iter()
            .filter(|(_, _, category)| *category == "Color")
            .copied()
            .collect::<Vec<_>>();
        let labels = color
            .iter()
            .map(|(_, name, _)| *name)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            labels.len(),
            color.len(),
            "color menu labels must be unique"
        );
        assert!(color
            .iter()
            .all(|(_, name, _)| !name.contains("Plugin API")));
        assert!(menu.iter().any(|(id, name, category)| {
            *id == "studio.aetherflow.hue"
                && *name == "Hue Rotate (Legacy)"
                && *category == "Legacy Color"
        }));
        assert!(menu.iter().any(|(id, name, category)| {
            *id == "studio.aetherflow.levels" && *name == "Levels" && *category == "Color"
        }));
        assert!(menu.iter().any(|(id, name, category)| {
            *id == "studio.aetherflow.hue-saturation"
                && *name == "Hue/Saturation"
                && *category == "Color"
        }));
        for legacy in [
            "exposure",
            "grayscale",
            "contrast",
            "saturation",
            "hue",
            "tint",
            "curves",
            "invert",
        ] {
            assert!(!color.iter().any(|(id, _, _)| *id == legacy));
        }
    }

    #[test]
    fn camera_tracker_quality_controls_are_serializable_and_validated() {
        let mut effect = default_effect("camera_tracker");
        assert_eq!(parameter(&effect, "minimum_points_per_frame"), 40.);
        assert_eq!(parameter(&effect, "initial_focal_length_px"), 1000.);
        assert!(valid(&effect));

        effect.params.insert("minimum_points_per_frame".into(), 72.);
        effect
            .params
            .insert("initial_focal_length_px".into(), 1850.);
        assert!(valid(&effect));
        effect.params.insert("minimum_points_per_frame".into(), 4.);
        assert!(!valid(&effect));
    }

    #[test]
    fn glow_threshold_softness_preserves_hard_default_and_has_smooth_alpha_safe_knee() {
        let threshold = 0.6;
        let hard_pixels = [
            [0.0, 0.0, 0.0, 0.0],
            [0.2, 0.2, 0.2, 0.5],
            [0.31, 0.31, 0.31, 0.5],
        ];
        assert_eq!(glow_extraction_mask(hard_pixels[0], threshold, 0.0), 0.0);
        assert_eq!(glow_extraction_mask(hard_pixels[1], threshold, 0.0), 0.0);
        assert_eq!(glow_extraction_mask(hard_pixels[2], threshold, 0.0), 1.0);

        let softness = 0.4;
        let alpha = 0.5;
        let samples = [0.4, 0.5, 0.6, 0.7, 0.8].map(|luminance| {
            glow_extraction_mask(
                [
                    luminance * alpha,
                    luminance * alpha,
                    luminance * alpha,
                    alpha,
                ],
                threshold,
                softness,
            )
        });
        assert!(samples.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(samples[0] < 0.01);
        assert!((samples[2] - 0.5).abs() < 1e-6);
        assert!(samples[4] > 0.99);
        assert_eq!(
            glow_extraction_mask([0.0, 0.0, 0.0, 0.0], threshold, softness),
            0.0
        );

        let softness_control = parameters("glow")
            .into_iter()
            .find(|parameter| parameter.0 == "threshold_softness")
            .expect("host inspector schema exposes threshold softness");
        assert_eq!(
            (softness_control.2, softness_control.3, softness_control.4),
            (0.0, 0.0, 1.0)
        );
    }
}

#[cfg(test)]
mod particle_system_effect_tests {
    use super::*;

    #[test]
    fn particle_over_life_curve_validation_and_interpolation_are_bounded() {
        let curve = crate::document::ParticleOverLifeV1 {
            size: Some(vec![[0.0, 0.5], [0.25, 1.0], [1.0, 2.0]]),
            opacity: Some(vec![[0.0, 1.0], [1.0, 0.0]]),
            red: None,
            green: None,
            blue: None,
        };
        assert!(curve.validate());
        let start = curve.evaluate(0.0);
        let quarter = curve.evaluate(0.25);
        let middle = curve.evaluate(0.625);
        let end = curve.evaluate(1.0);
        assert_eq!(start.size_multiplier, 0.5);
        assert_eq!(quarter.size_multiplier, 1.0);
        assert_eq!(middle.size_multiplier, 1.5);
        assert_eq!(end.size_multiplier, 2.0);
        assert_eq!(start.opacity, 1.0);
        assert_eq!(end.opacity, 0.0);
        assert_eq!(middle.color_multiplier, [1.0; 3]);
        let mut invalid = curve.clone();
        invalid.size.as_mut().unwrap()[1][0] = f64::NAN;
        assert!(!invalid.validate());
        invalid = curve.clone();
        invalid.size.as_mut().unwrap()[1][0] = 0.0;
        assert!(!invalid.validate());
        invalid = curve;
        invalid.opacity.as_mut().unwrap()[1][1] = 1.01;
        assert!(!invalid.validate());
    }

    fn scalar_track(name: &str, start: f64, end: f64) -> crate::document::Track {
        crate::document::Track {
            property: name.into(),
            interpolation: "linear".into(),
            keys: vec![
                crate::document::Key {
                    tangents: None,
                    time: crate::document::Time::new(0, 1).unwrap(),
                    value: serde_json::json!(start),
                },
                crate::document::Key {
                    tangents: None,
                    time: crate::document::Time::new(2, 1).unwrap(),
                    value: serde_json::json!(end),
                },
            ],
        }
    }

    #[test]
    fn v2_snapshots_motion_and_lifetime_at_exact_fractional_birth_time() {
        let mut effect = system_effect();
        effect.params.insert("particle_system_version".into(), 2.0);
        effect.params.insert("emitter_shape".into(), 0.0);
        effect.params.insert("rate".into(), 4.0);
        effect.params.insert("start_time".into(), 0.0);
        effect.params.insert("end_time".into(), 4.0);
        effect.params.insert("lifetime".into(), 3.0);
        effect.params.insert("velocity_x".into(), 0.0);
        effect.params.insert("velocity_y".into(), 0.0);
        effect
            .animation
            .insert("emitter_x".into(), scalar_track("emitter_x", 0.0, 20.0));
        effect
            .animation
            .insert("velocity_x".into(), scalar_track("velocity_x", 0.0, 10.0));
        effect
            .animation
            .insert("lifetime".into(), scalar_track("lifetime", 3.0, 0.25));

        let at_two = particle_system_positions_v2(
            &effect,
            48,
            32,
            crate::document::Time::new(2, 1).unwrap(),
        )
        .unwrap();
        let at_one_first = particle_system_positions_v2(
            &effect,
            48,
            32,
            crate::document::Time::new(1, 1).unwrap(),
        )
        .unwrap();
        let at_two_again = particle_system_positions_v2(
            &effect,
            48,
            32,
            crate::document::Time::new(2, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(at_two, at_two_again, "out-of-order seeks preserve state");
        assert_eq!(at_one_first[0], [24.0, 16.0]);
        assert_eq!(
            at_two[0],
            [24.0, 16.0],
            "first birth keeps its sampled zero velocity"
        );

        // Ordinal 5 is born at 5/4 seconds; emitter X=12.5, velocity X=6.25,
        // so at t=2 its center is 24+12.5+6.25*(3/4)=41.1875.
        assert_eq!(at_two[5][0], 41.1875);
        assert!(particle_system_positions_v2(
            &effect,
            48,
            32,
            crate::document::Time::new(3, 1).unwrap(),
        )
        .unwrap()
        .iter()
        .all(|position| position[0].is_finite()));
    }

    #[test]
    fn v2_rate_track_uses_integrated_schedule_and_rejects_unsupported_curves() {
        let mut effect = system_effect();
        effect.params.insert("particle_system_version".into(), 2.0);
        effect.params.insert("rate".into(), 2.0);
        effect.params.insert("start_time".into(), 0.0);
        effect.params.insert("end_time".into(), 2.0);
        let mut rate = scalar_track("rate", 2.0, 4.0);
        rate.keys[1].time = crate::document::Time::new(2, 1).unwrap();
        effect.animation.insert("rate".into(), rate.clone());

        validate_particle_v2_tracks(&effect).unwrap();
        let system = particle_system_for_effect(&effect, 48, 32).unwrap();
        let stream = system.continuous.as_ref().unwrap();
        assert_eq!(stream.rate_curve.len(), 2);
        // For r(t)=2+t over [0,2], cumulative emissions at t=1 and t=2
        // are 2.5 and 6. The endpoint crossing is excluded by [start,end).
        assert_eq!(
            particle_system_positions_v2(
                &effect,
                48,
                32,
                crate::document::Time::new(1, 1).unwrap()
            )
            .unwrap()
            .len(),
            3
        );
        assert_eq!(
            particle_system_positions_v2(
                &effect,
                48,
                32,
                crate::document::Time::new(2, 1).unwrap()
            )
            .unwrap()
            .len(),
            5
        );
        assert_eq!(
            particle_samples_for_sprite(&effect, 48, 32, crate::document::Time::new(1, 1).unwrap())
                .unwrap()
                .len(),
            3,
            "generic evaluated parameter snapshots must not erase the authored schedule"
        );

        let mut unsupported = effect.clone();
        unsupported.animation.get_mut("rate").unwrap().interpolation = "smooth".into();
        let error = validate_particle_v2_tracks(&unsupported).unwrap_err();
        assert!(error.to_string().contains("only Linear or Hold"));
        assert!(particle_system_for_effect(&unsupported, 48, 32)
            .unwrap_err()
            .to_string()
            .contains("only Linear or Hold"));

        let mut legacy = effect;
        legacy.params.insert("particle_system_version".into(), 1.0);
        assert!(validate_particle_v2_tracks(&legacy).is_err());
        assert!(particle_system_for_effect(&legacy, 48, 32)
            .unwrap_err()
            .to_string()
            .contains("continuous Particle System v2"));

        let mut burst = unsupported;
        burst.params.insert("particle_system_version".into(), 2.0);
        burst.params.insert("emission_mode".into(), 1.0);
        burst.animation.get_mut("rate").unwrap().interpolation = "linear".into();
        assert!(particle_system_for_effect(&burst, 48, 32)
            .unwrap_err()
            .to_string()
            .contains("continuous Particle System v2"));
    }

    #[test]
    fn v2_samples_animated_emission_rate_by_integrated_count() {
        let mut effect = system_effect();
        effect.params.insert("particle_system_version".into(), 2.0);
        effect
            .animation
            .insert("rate".into(), scalar_track("rate", 4.0, 8.0));
        assert_eq!(
            particle_system_positions_v2(
                &effect,
                48,
                32,
                crate::document::Time::new(1, 1).unwrap(),
            )
            .unwrap()
            .len(),
            6
        );
    }

    #[test]
    fn v2_birth_seed_is_discrete_and_weighted_lifetime_stays_inside_envelope() {
        let mut effect = system_effect();
        effect.params.insert("particle_system_version".into(), 2.0);
        effect.params.insert("emitter_shape".into(), 1.0);
        effect.params.insert("emitter_width".into(), 20.0);
        effect.params.insert("emitter_height".into(), 10.0);
        effect
            .animation
            .insert("seed".into(), scalar_track("seed", 1.0, 9.0));
        let mut lifetime = scalar_track("lifetime", 1.0, 3.0);
        lifetime.interpolation = "weighted".into();
        lifetime.keys[0].tangents = Some(crate::document::TemporalTangents {
            incoming: [1.0, 1.0],
            outgoing: [0.0, 0.0],
            ..Default::default()
        });
        lifetime.keys[1].tangents = Some(crate::document::TemporalTangents {
            incoming: [0.0, 0.0],
            outgoing: [1.0, 1.0],
            ..Default::default()
        });
        effect.animation.insert("lifetime".into(), lifetime.clone());
        let envelope = particle_lifetime_envelope(&effect).unwrap();
        assert_eq!(envelope, crate::document::Time::new(3, 1).unwrap());
        for numerator in 0..=200 {
            let value = crate::evaluate::sample(
                &lifetime,
                crate::document::Time::new(numerator, 100).unwrap(),
            )
            .unwrap()
            .as_f64()
            .unwrap();
            assert!((1.0..=3.0).contains(&value), "overshot lifetime: {value}");
        }

        let query = crate::document::Time::new(3, 2).unwrap();
        let first = particle_system_positions_v2(&effect, 48, 32, query).unwrap();
        let again = particle_system_positions_v2(&effect, 48, 32, query).unwrap();
        assert_eq!(first, again);
        effect.animation.remove("seed");
        let fixed_seed = particle_system_positions_v2(&effect, 48, 32, query).unwrap();
        assert_ne!(first, fixed_seed, "birth-time seed affects box sampling");
    }

    #[test]
    fn v2_birth_snapshot_bake_matches_live_across_scrub_and_stales_on_track_change() {
        let mut live_effect = system_effect();
        live_effect
            .params
            .insert("particle_system_version".into(), 2.0);
        live_effect.params.insert("emitter_shape".into(), 0.0);
        live_effect.params.insert("rate".into(), 4.0);
        live_effect.params.insert("start_time".into(), 0.0);
        live_effect.params.insert("end_time".into(), 4.0);
        live_effect.params.insert("lifetime".into(), 3.0);
        live_effect.params.insert("velocity_x".into(), 0.0);
        live_effect.params.insert("velocity_y".into(), 0.0);
        live_effect
            .animation
            .insert("emitter_x".into(), scalar_track("emitter_x", 0.0, 20.0));
        live_effect
            .animation
            .insert("velocity_x".into(), scalar_track("velocity_x", 0.0, 10.0));
        live_effect
            .animation
            .insert("lifetime".into(), scalar_track("lifetime", 3.0, 0.25));
        live_effect
            .animation
            .insert("rate".into(), scalar_track("rate", 2.0, 4.0));
        let root = std::env::temp_dir().join(format!(
            "aetherflow-v2-particle-bake-{}-{}",
            std::process::id(),
            crate::particle_bake::sha256(format!("{:?}", std::time::SystemTime::now()).as_bytes())
                [0]
        ));
        std::fs::create_dir_all(&root).unwrap();
        let bake = crate::particle_bake::build_birth_snapshot_v2_cancellable(
            &live_effect,
            48,
            32,
            crate::document::Time::new(24, 1).unwrap(),
            0,
            72,
            None,
        )
        .unwrap();
        assert_eq!(
            bake.algorithm_version,
            crate::particle_bake::ALGORITHM_VERSION_BIRTH_SNAPSHOT
        );
        let uri = crate::particle_bake::write_project_bake(&root, &bake).unwrap();
        let mut reference =
            crate::particle_bake::ParticleBakeRef::from_bake(uri, &bake, true).unwrap();
        reference.resolved_project_root = Some(root.clone());
        let mut frozen_effect = live_effect.clone();
        frozen_effect.simulation_bake = Some(reference);

        for time in [
            crate::document::Time::new(5, 4).unwrap(),
            crate::document::Time::new(2, 1).unwrap(),
            crate::document::Time::new(1, 2).unwrap(),
            crate::document::Time::new(2, 1).unwrap(),
        ] {
            let mut live = image(time);
            let mut frozen = image(time);
            apply_particle_system_with_config(&mut live, &live_effect, &live_effect).unwrap();
            apply_particle_system_with_config(&mut frozen, &frozen_effect, &live_effect).unwrap();
            assert_eq!(frozen.pixels, live.pixels, "bake mismatch at {time:?}");
        }

        let mut stale = frozen_effect;
        stale.animation.get_mut("rate").unwrap().keys[1].value = serde_json::json!(5.0);
        let mut image = image(crate::document::Time::new(1, 1).unwrap());
        let before = image.pixels.clone();
        assert!(apply_particle_system_with_config(&mut image, &stale, &stale).is_err());
        assert_eq!(image.pixels, before);
        let _ = std::fs::remove_dir_all(root);
    }

    fn system_effect() -> Effect {
        let mut effect = default_effect("particles");
        effect.params.extend(
            [
                ("particle_system_version", 1.0),
                ("emitter_shape", 1.0),
                ("emitter_x", 0.0),
                ("emitter_y", 0.0),
                ("emitter_width", 20.0),
                ("emitter_height", 10.0),
                ("emission_mode", 0.0),
                ("rate", 4.0),
                ("start_time", 0.0),
                ("end_time", 3.0),
                ("burst_count", 12.0),
                ("burst_time", 1.0),
                ("lifetime", 2.0),
                ("velocity_x", 3.0),
                ("velocity_y", 5.0),
                ("sprite_size", 2.5),
                ("seed", 37.0),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value)),
        );
        effect
    }

    fn image(time: crate::document::Time) -> Image {
        Image {
            role: crate::render::ImageRole::Color,
            width: 48,
            height: 32,
            time,
            pixels: vec![[0.2, 0.1, 0.0, 1.0]; 48 * 32],
        }
    }

    #[test]
    fn image_sprite_preserves_asymmetric_premultiplied_color_and_transparency() {
        let mut effect = system_effect();
        effect.params.insert("emitter_shape".into(), 0.0);
        effect.params.insert("emission_mode".into(), 1.0);
        effect.params.insert("burst_count".into(), 1.0);
        effect.params.insert("burst_time".into(), 0.0);
        effect.params.insert("lifetime".into(), 2.0);
        effect.params.insert("velocity_x".into(), 0.0);
        effect.params.insert("velocity_y".into(), 0.0);
        effect.params.insert("sprite_size".into(), 2.0);
        let sprite = crate::plugin_api::WorkerSprite {
            width: 2,
            height: 1,
            pixels: vec![[0.5, 0.0, 0.0, 0.5], [0.0, 0.25, 0.5, 0.5]],
        };
        assert_eq!(
            particle_system_for_effect(&effect, 48, 32)
                .unwrap()
                .sample_at(crate::document::Time::new(1, 1).unwrap(), None)
                .unwrap()
                .particles
                .len(),
            1
        );
        let mut rendered = image(crate::document::Time::new(1, 1).unwrap());
        apply_particle_system_with_config_and_sprite(
            &mut rendered,
            &effect,
            &effect,
            Some(&sprite),
        )
        .unwrap();
        let left = rendered.pixels[15 * rendered.width as usize + 22];
        let right = rendered.pixels[15 * rendered.width as usize + 25];
        assert_eq!(left, [0.5, 0.0, 0.0, 0.5]);
        assert_eq!(right, [0.0, 0.25, 0.5, 0.5]);
        assert_eq!(rendered.pixels[15 * rendered.width as usize + 21], [0.0; 4]);
        assert_eq!(rendered.pixels[15 * rendered.width as usize + 26], [0.0; 4]);
        assert!(rendered.pixels.iter().all(|pixel| pixel[3] <= 1.0));
    }

    #[test]
    fn opt_in_particle_effect_renders_repeatably_at_out_of_order_times() {
        let effect = system_effect();
        let mut early = image(crate::document::Time::new(1, 1).unwrap());
        let mut late = image(crate::document::Time::new(5, 2).unwrap());
        apply_particle_system(&mut early, &effect).unwrap();
        apply_particle_system(&mut late, &effect).unwrap();
        let mut repeated = image(crate::document::Time::new(1, 1).unwrap());
        apply_particle_system(&mut repeated, &effect).unwrap();

        assert_eq!(early.pixels, repeated.pixels);
        assert!(early.pixels.iter().any(|pixel| pixel[3] > 0.0));
        assert!(late.pixels.iter().any(|pixel| pixel[3] > 0.0));
        assert!(early
            .pixels
            .iter()
            .any(|pixel| pixel[0] == pixel[3] && pixel[1] == pixel[3]));
        assert!(early.pixels.contains(&[0.0; 4]));
    }

    #[test]
    fn particle_worker_shared_fixture_matches_host_pixel_digest() {
        let effect = system_effect();
        let mut rendered = image(crate::document::Time::new(5, 2).unwrap());
        apply_particle_system(&mut rendered, &effect).unwrap();
        let bytes: Vec<u8> = rendered
            .pixels
            .iter()
            .flat_map(|pixel| pixel.iter().flat_map(|channel| channel.to_le_bytes()))
            .collect();
        let digest = crate::particle_bake::sha256(&bytes);
        let actual: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(
            actual,
            "8e58667e45d75c0975b38019b22192cdaa2b815dcaac190b42d22f1878bff170"
        );
    }

    #[test]
    fn burst_has_exact_inclusive_birth_and_exclusive_lifetime_boundaries() {
        let mut effect = system_effect();
        effect.params.insert("emission_mode".into(), 1.0);
        effect.params.insert("emitter_shape".into(), 0.0);
        effect.params.insert("burst_count".into(), 1.0);
        effect.params.insert("burst_time".into(), 1.0);
        effect.params.insert("lifetime".into(), 1.0);
        let before = image(crate::document::Time::new(999_999, 1_000_000).unwrap());
        let mut at_birth = image(crate::document::Time::new(1, 1).unwrap());
        let mut at_death = image(crate::document::Time::new(2, 1).unwrap());
        let mut before = before;
        apply_particle_system(&mut before, &effect).unwrap();
        apply_particle_system(&mut at_birth, &effect).unwrap();
        apply_particle_system(&mut at_death, &effect).unwrap();
        assert!(before.pixels.iter().all(|pixel| *pixel == [0.0; 4]));
        assert!(at_birth.pixels.iter().any(|pixel| pixel[3] > 0.0));
        assert!(at_death.pixels.iter().all(|pixel| *pixel == [0.0; 4]));
    }

    #[test]
    fn overlapping_particle_dots_use_source_over_coverage() {
        let mut effect = system_effect();
        effect.params.insert("emitter_shape".into(), 0.0);
        effect.params.insert("emission_mode".into(), 0.0);
        effect.params.insert("rate".into(), 1.0);
        effect.params.insert("start_time".into(), 0.0);
        effect.params.insert("end_time".into(), 3.0);
        effect.params.insert("lifetime".into(), 5.0);
        effect.params.insert("velocity_x".into(), 0.5);
        effect.params.insert("velocity_y".into(), 0.0);
        effect.params.insert("sprite_size".into(), 1.5);

        // At t=2 the oldest dot fully covers this pixel and the later births
        // cover it partially. Correct source-over keeps alpha at one.
        let mut output = image(crate::document::Time::new(2, 1).unwrap());
        apply_particle_system(&mut output, &effect).unwrap();
        let pixel = output.pixels[16 * output.width as usize + 25];
        assert_eq!(pixel, [1.0; 4]);
        assert!(output.pixels.iter().all(|pixel| {
            pixel[3].is_finite()
                && (0.0..=1.0).contains(&pixel[3])
                && pixel[..3]
                    .iter()
                    .all(|channel| (0.0..=pixel[3]).contains(channel))
        }));
    }

    #[test]
    fn particle_raster_budget_rejects_atomically_but_ignores_offscreen_work() {
        let mut effect = system_effect();
        effect.params.insert("emitter_shape".into(), 0.0);
        effect.params.insert("emission_mode".into(), 1.0);
        effect.params.insert("burst_count".into(), 100_000.0);
        effect.params.insert("burst_time".into(), 0.0);
        effect.params.insert("lifetime".into(), 2.0);
        effect.params.insert("sprite_size".into(), 100.0);
        let mut expensive = Image {
            role: crate::render::ImageRole::Color,
            width: 512,
            height: 512,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![[0.2, 0.1, 0.0, 0.5]; 512 * 512],
        };
        let original = expensive.pixels.clone();
        assert!(apply_particle_system(&mut expensive, &effect).is_err());
        assert_eq!(expensive.pixels, original);

        effect.params.insert("emitter_x".into(), 10_000.0);
        let mut offscreen = Image {
            role: crate::render::ImageRole::Color,
            width: 8,
            height: 8,
            time: crate::document::Time::new(0, 1).unwrap(),
            pixels: vec![[0.2, 0.1, 0.0, 0.5]; 64],
        };
        assert!(apply_particle_system(&mut offscreen, &effect).is_ok());
        assert!(offscreen.pixels.iter().all(|pixel| *pixel == [0.0; 4]));
    }

    #[test]
    fn frozen_particle_bake_matches_live_render_and_rejects_stale_settings_atomically() {
        let mut effect = system_effect();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-frozen-particles-{}-{}",
            std::process::id(),
            crate::particle_bake::sha256(format!("{:?}", std::time::SystemTime::now()).as_bytes())
                [0]
        ));
        std::fs::create_dir_all(&root).unwrap();
        let bake = crate::particle_bake::build_static_v1(
            &effect,
            48,
            32,
            crate::document::Time::new(24, 1).unwrap(),
            0,
            48,
        )
        .unwrap();
        let uri = crate::particle_bake::write_project_bake(&root, &bake).unwrap();
        let mut reference =
            crate::particle_bake::ParticleBakeRef::from_bake(uri, &bake, true).unwrap();
        reference.resolved_project_root = Some(root.clone());
        effect.simulation_bake = Some(reference);

        let time = crate::document::Time::new(1, 1).unwrap();
        let mut live = image(time);
        let mut frozen = image(time);
        apply_particle_system(&mut live, &system_effect()).unwrap();
        apply_particle_system(&mut frozen, &effect).unwrap();
        assert_eq!(frozen.pixels, live.pixels);

        let mut half_resolution = Image {
            role: crate::render::ImageRole::Color,
            width: 24,
            height: 16,
            time,
            pixels: vec![[0.0; 4]; 24 * 16],
        };
        apply_particle_system(&mut half_resolution, &effect).unwrap();
        assert!(half_resolution.pixels.iter().any(|pixel| pixel[3] > 0.0));

        effect.params.insert("velocity_x".into(), 19.0);
        let mut stale = image(time);
        let before = stale.pixels.clone();
        assert!(apply_particle_system(&mut stale, &effect).is_err());
        assert_eq!(stale.pixels, before);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn absent_and_zero_system_marker_preserve_legacy_mode() {
        let mut legacy = default_effect("particles");
        legacy.params.remove("particle_system_version");
        assert!(!particle_system_enabled(&legacy));
        let encoded = serde_json::to_vec(&legacy).unwrap();
        assert!(!String::from_utf8(encoded.clone())
            .unwrap()
            .contains("particle_system_version"));
        let reopened: Effect = serde_json::from_slice(&encoded).unwrap();
        assert!(!particle_system_enabled(&reopened));
        legacy.params.insert("particle_system_version".into(), 0.0);
        assert!(!particle_system_enabled(&legacy));
    }

    #[test]
    fn unknown_particle_enums_and_versions_fail_closed() {
        let mut effect = system_effect();
        effect.params.insert("emitter_shape".into(), 0.5);
        assert!(!valid(&effect));
        assert!(apply_particle_system(
            &mut image(crate::document::Time::new(1, 1).unwrap()),
            &effect
        )
        .is_err());
        effect.params.insert("emitter_shape".into(), 0.0);
        effect.params.insert("particle_system_version".into(), 7.0);
        assert!(!valid(&effect));
    }

    #[test]
    fn identity_particle_appearance_preserves_legacy_sprite_pixels() {
        let mut legacy = system_effect();
        legacy.params.insert("emitter_shape".into(), 0.0);
        legacy.params.insert("burst_count".into(), 5.0);
        legacy.params.insert("sprite_size".into(), 3.25);
        let mut with_identity = legacy.clone();
        with_identity.particle_appearance = Some(crate::document::ParticleAppearanceV1::identity());
        let mut over_life_identity = with_identity.clone();
        over_life_identity.particle_over_life = Some(crate::document::ParticleOverLifeV1 {
            size: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
            opacity: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
            red: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
            green: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
            blue: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
        });
        let time = crate::document::Time::new(7, 12).unwrap();
        let sprite = crate::plugin_api::WorkerSprite {
            width: 3,
            height: 2,
            pixels: vec![
                [0.0, 0.0, 0.0, 0.0],
                [0.2, 0.0, 0.0, 0.2],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.3, 0.0, 0.3],
                [0.0, 0.0, 0.4, 0.4],
            ],
        };
        let samples = particle_samples_for_sprite(&legacy, 37, 23, time).unwrap();
        let positions = samples
            .iter()
            .map(|sample| sample.position)
            .collect::<Vec<_>>();
        let appearances = vec![
            crate::document::ParticleAppearanceSample {
                size_multiplier: 1.0,
                rotation_degrees: 0.0,
                color_multiplier: [1.0; 3],
            };
            samples.len()
        ];
        let mut old_output = Image {
            role: crate::render::ImageRole::Color,
            width: 37,
            height: 23,
            time,
            pixels: vec![[0.0; 4]; 37 * 23],
        };
        let mut identity_output = old_output.clone();
        let mut over_life_output = old_output.clone();
        apply_particle_system_with_config_and_sprite(
            &mut old_output,
            &legacy,
            &legacy,
            Some(&sprite),
        )
        .unwrap();
        apply_particle_system_with_resolved_particle_appearance(
            &mut identity_output,
            &with_identity,
            &legacy,
            Some(&sprite),
            None,
            Some(&positions),
            Some(&appearances),
        )
        .unwrap();
        let over_life_samples = samples
            .iter()
            .map(|sample| {
                over_life_identity
                    .particle_over_life
                    .as_ref()
                    .unwrap()
                    .resolve(
                        over_life_identity
                            .particle_appearance
                            .unwrap()
                            .sample(sample.id),
                        sample.normalized_age,
                    )
                    .quantized_for_worker()
            })
            .collect::<Vec<_>>();
        apply_particle_system_with_resolved_over_life_appearance(
            &mut over_life_output,
            &over_life_identity,
            &legacy,
            Some(&sprite),
            None,
            Some(&positions),
            None,
            Some(&over_life_samples),
        )
        .unwrap();
        assert_eq!(identity_output.pixels, old_output.pixels);
        assert_eq!(over_life_output.pixels, old_output.pixels);
    }
}
