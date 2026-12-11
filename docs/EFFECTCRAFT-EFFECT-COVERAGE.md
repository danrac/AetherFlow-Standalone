# EffectCraft effect coverage

Inventory for the unpublished AetherFlow checkout on 2026-12-09. This is an
implementation checklist. A matching name means an enrolled local package
exists and its controls and behavior can be reviewed. Related indicates an
existing path worth checking. Unmapped entries still need an implementation
or a verified mapping. The catalog includes audio, tracking, time sampling,
3D, and host controls as well as pixel processing.

[EffectCraft catalog](https://github.com/storytold/effectcraft/blob/main/docs/effects.md)

**308 entries** · 205 name matches · 29 related · 74 unmapped

## 3D Channel

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.3d.channelextract` | 3D Channel Extract | — | Unmapped |
| `ec.3d.instance3d` | 3D Layer Instance | — | Unmapped |
| `ec.3d.cryptomatte` | Cryptomatte | — | Unmapped |
| `ec.3d.depthmatte` | Depth Matte | — | Unmapped |
| `ec.3d.depthoffield` | Depth of Field | — | Unmapped |
| `ec.3d.extractor` | EXtractoR | — | Unmapped |
| `ec.3d.fog3d` | Fog 3D | — | Unmapped |
| `ec.3d.idmatte` | ID Matte | — | Unmapped |
| `ec.3d.identifier` | IDentifier | — | Unmapped |

## Audio

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.audio.backwards` | Backwards | — | Unmapped |
| `ec.audio.basstreble` | Bass & Treble | — | Unmapped |
| `ec.audio.compressor` | Compressor | — | Unmapped |
| `ec.audio.delay` | Delay | — | Unmapped |
| `ec.audio.distortion` | Distortion | — | Unmapped |
| `ec.audio.flangechorus` | Flange & Chorus | — | Unmapped |
| `ec.audio.gate` | Gate | — | Unmapped |
| `ec.audio.highlowpass` | High-Low Pass | — | Unmapped |
| `ec.audio.modulator` | Modulator | — | Unmapped |
| `ec.audio.parametriceq` | Parametric EQ | — | Unmapped |
| `ec.audio.reverb` | Reverb | — | Unmapped |
| `ec.audio.stereomixer` | Stereo Mixer | — | Unmapped |
| `ec.audio.tone` | Tone | — | Unmapped |

## Blur & Sharpen

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.blur.bilateral` | Bilateral Blur | com.aetherflow.builtin.bilateral-blur | Gaussian spatial and RGBA weights; bounded sampling grid, 24 px radius maximum. |
| `ec.blur.cameralens` | Camera Lens Blur | com.aetherflow.builtin.camera-lens-blur | Related; uniform aperture with shaped bokeh and highlights. Up to 20 samples and 80 px radius. Depth/blur maps and output padding remain open. |
| `ec.blur.camerashakedeblur` | Camera-Shake Deblur | — | Unmapped |
| `ec.blur.channel` | Channel Blur | com.aetherflow.builtin.channel-blur | Independent RGBA weights and transparent/repeated edges. Gaussian sampling is capped at 8 px blurriness and uses a bounded grid. |
| `ec.blur.compound` | Compound Blur | Compound Blur node | Related; optional luminance guide or self-map, invert, and two GPU passes with a bounded blur radius. Timeline effect placement and expanded bounds remain open. |
| `ec.blur.cccross` | Cross Blur | com.aetherflow.builtin.cross-blur | Triple-box axis filters and four transfer modes. Radius capped at 24 px, sampled beyond 6 px; no layer padding. |
| `ec.blur.directional` | Directional Blur | com.aetherflow.builtin.directional-blur | Name match; parity review open. |
| `ec.blur.fastbox` | Fast Box Blur | com.aetherflow.builtin.fast-box-blur | Current 50 px / four iterations; fractional passes differ. |
| `ec.blur.ccradialfast` | Fast Radial Blur | com.aetherflow.builtin.fast-radial-blur | Standard/Brightest/Darkest zoom; up to 12 taps and clamped texture edges, with no extent expansion. |
| `ec.blur.gaussian` | Gaussian Blur | com.aetherflow.builtin.gaussian-blur | Current 50 px bound and input extent. |
| `ec.blur.radial` | Radial Blur | com.aetherflow.builtin.radial-blur | Clamped edges, 8/16 samples, optional jitter; sample spread and quality differ. |
| `ec.blur.sharpen` | Sharpen | com.aetherflow.builtin.sharpen | Name match; parity review open. |
| `ec.blur.smart` | Smart Blur | com.aetherflow.builtin.smart-blur | Hard luminance thresholds and Sobel previews, with a 24 px capped radius and bounded sampling grid. |
| `ec.blur.unsharp` | Unsharp Mask | com.aetherflow.builtin.unsharp-mask | Radius capped at 16 px; clamped edges. |
| `ec.blur.ccradial` | Variable Radial Blur | com.aetherflow.builtin.variable-radial-blur | Five zoom/rotation profiles and adaptive sampling up to 24 taps. Output retains current bounds. |
| `ec.blur.ccvector` | Vector Blur | Vector Blur node | Related; optional image map, five direction modes, eight channel selectors and angle offset. Full map/ridge smoothing and direct Timeline effect placement remain open. |

## Channel

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.channel.arithmetic` | Arithmetic | com.aetherflow.builtin.arithmetic | Name match; parity review open. |
| `ec.channel.blend` | Blend | Blend node | Related; two rendered inputs, five modes and Blend With Original. Timeline effect placement and independent input fitting remain open. |
| `ec.channel.calculations` | Calculations | Calculations node | Related; channel extraction, optional secondary Image, nine blend modes and transparency preservation. Additional blend modes and Timeline effect placement remain open. |
| `ec.channel.combiner` | Channel Combiner | com.aetherflow.builtin.channel-combiner | Related; same-image routing and conversions. A second source layer still needs host support. |
| `ec.channel.compoundarithmetic` | Compound Arithmetic | Compound Arithmetic node | Related; two rendered inputs, 15 operators and channel/overflow controls. Timeline effect placement and independent input fitting remain open. |
| `ec.channel.invert` | Invert | studio.aetherflow.invert | Name match; parity review open. |
| `ec.channel.minimax` | Minimax | com.aetherflow.builtin.minimax | Radius capped at 32 px; output stays within the input extent. |
| `ec.channel.removecolormatting` | Remove Color Matting | com.aetherflow.builtin.remove-color-matting | Name match; parity review open. |
| `ec.channel.setchannels` | Set Channels | — | Unmapped |
| `ec.channel.setmatte` | Set Matte | Timeline Track Matte and Matte Layer node | Related; GPU alpha/luma and inverted mattes already render from a second layer or graph branch. A stack-positioned effect and independent source sampling controls remain open. |
| `ec.channel.shiftchannels` | Shift Channels | com.aetherflow.builtin.shift-channels | Name match; parity review open. |
| `ec.channel.solidcomposite` | Solid Composite | com.aetherflow.builtin.solid-composite | Normal and nine other blend modes; Color and Luminosity open. |
| `ec.channel.cccomposite` | Source Composite | com.aetherflow.builtin.source-composite | Original GPU stack input, opacity, 16 blend modes and RGB Only. Alternate Top Layer selection requires the shared secondary-layer input. |

## Color Correction

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.color.autocolor` | Auto Color | com.aetherflow.builtin.auto-color | Current-frame per-channel thresholds and optional mean-to-midgray correction. Temporal smoothing and scene detection deferred. |
| `ec.color.autocontrast` | Auto Contrast | com.aetherflow.builtin.auto-contrast | Current-frame combined RGB clip thresholds, using one transfer across RGB. Temporal smoothing and scene detection deferred. |
| `ec.color.autolevels` | Auto Levels | com.aetherflow.builtin.auto-levels | Current-frame per-channel clip thresholds and GPU transfer tables. Temporal smoothing and scene detection deferred. |
| `ec.color.blackwhite` | Black & White | com.aetherflow.builtin.black-white | Tint uses AetherFlow's gamut compression. |
| `ec.color.brightnesscontrast` | Brightness & Contrast | com.aetherflow.builtin.brightness-contrast | Name match; parity review open. |
| `ec.color.broadcast` | Broadcast Colors | com.aetherflow.builtin.broadcast-colors | NTSC/PAL positive signal limiting in the current linear-RGB working space. |
| `ec.color.changecolor` | Change Color | com.aetherflow.builtin.change-color | RGB, hue, and chroma matching with mask preview; HLS correction uses normalized colors. |
| `ec.color.changetocolor` | Change to Color | com.aetherflow.builtin.change-to-color | From/To swatches, component matching and matte preview; matching uses normalized HLS. |
| `ec.color.channelmixer` | Channel Mixer | com.aetherflow.builtin.channel-mixer | Name match; parity review open. |
| `ec.color.cccoloroffset` | Channel Offset | com.aetherflow.builtin.channel-offset | HDR overflow follows the selected phase mode. |
| `ec.color.colorbalance` | Color Balance | com.aetherflow.builtin.color-balance | Name match; parity review open. |
| `ec.color.colorbalancehls` | Color Balance (HLS) | com.aetherflow.builtin.color-balance-hls | Name match; HDR behavior review open. |
| `ec.color.lumetri` | Color Grading | com.aetherflow.builtin.color-grading | Name match; basic white balance, tone, saturation and creative fade, vibrance and split tint. Custom LUT, curves, HSL secondary, and vignette controls remain open. |
| `ec.color.colorlink` | Color Link | Composition Graph node | Alpha-weighted average of a second image with Normal, Multiply and Screen. Median/extreme samples and direct Timeline placement remain open. |
| `ec.color.cccolorneutralizer` | Color Neutralizer | com.aetherflow.builtin.color-neutralizer | Six balance swatches, correction view, and pinning in linear working RGB. |
| `ec.color.colorstabilizer` | Color Stabilizer | — | Unmapped |
| `ec.color.colorama` | Colorama | com.aetherflow.builtin.colorama | Related; single-layer phases, nine palettes, channel modification, matching, and three custom stops. Alpha mod and external phase/mask layers remain open. |
| `ec.color.cckernel` | Convolution Kernel | com.aetherflow.builtin.convolution-kernel | Clamped edge sampling with preserved center alpha. |
| `ec.color.curves` | Curves | studio.aetherflow.curves | Name match; parity review open. |
| `ec.color.equalize` | Equalize | com.aetherflow.builtin.equalize | Current-frame cumulative histogram transfer with RGB, luminance and combined RGB modes. |
| `ec.color.exposure` | Exposure | studio.aetherflow.exposure | Name match; parity review open. |
| `ec.color.gammapedestalgain` | Gamma/Pedestal/Gain | com.aetherflow.builtin.gamma-pedestal-gain | Name match; parity review open. |
| `ec.color.huesaturation` | Hue/Saturation | studio.aetherflow.hue-saturation | Name match; parity review open. |
| `ec.color.leavecolor` | Leave Color | com.aetherflow.builtin.leave-color | RGB and hue matching use normalized distances and linear-light luminance. |
| `ec.color.levels` | Levels | studio.aetherflow.levels | Name match; parity review open. |
| `ec.color.levelsic` | Levels (Individual Controls) | com.aetherflow.builtin.levels-individual | Separate RGB, R, G, B and Alpha levels; channel curves precede the RGB curve, with SDR/HDR clip options. |
| `ec.color.cctoner` | Multi-Tone Tint | com.aetherflow.builtin.multi-tone-tint | Uses linear-light luminance to interpolate between color stops. |
| `ec.color.ociocdl` | OCIO CDL Transform | com.aetherflow.builtin.ocio-cdl-transform | Inline ASC CDL formula in working RGB; file import and OCIO config integration remain open. |
| `ec.color.ociocolorspace` | OCIO Color Space Transform | — | Unmapped |
| `ec.color.ociodisplay` | OCIO Display Transform | — | Unmapped |
| `ec.color.ociofile` | OCIO File Transform | — | Unmapped |
| `ec.color.ociolook` | OCIO Look Transform | — | Unmapped |
| `ec.color.psarbitrarymap` | PS Arbitrary Map | — | Unmapped |
| `ec.color.photofilter` | Photo Filter | com.aetherflow.builtin.photo-filter | Name match; parity review open. |
| `ec.color.selectivecolor` | Selective Color | com.aetherflow.builtin.selective-color | Nine named color ranges with separate CMYK values, grouping, and Relative/Absolute modes. |
| `ec.color.shadowhighlight` | Shadow/Highlight | com.aetherflow.builtin.shadow-highlight | Related; manual per-pixel tonal controls. Spatial radius, automatic amounts, clip histograms and temporal smoothing remain open. |
| `ec.color.tint` | Tint | studio.aetherflow.tint | Name match; parity review open. |
| `ec.color.tritone` | Tritone | com.aetherflow.builtin.tritone | Name match; parity review open. |
| `ec.color.vibrance` | Vibrance | com.aetherflow.builtin.vibrance | Name match; parity review open. |
| `ec.color.videolimiter` | Video Limiter | com.aetherflow.builtin.video-limiter | Operates on linear RGB; levels above 100% require HDR output to retain overbrights. |

## Distort

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.distort.bezierwarp` | Bezier Warp | com.aetherflow.builtin.bezier-warp | Four cubic boundaries, inverse mapping, and numeric vertex and tangent controls. Viewer handles and folded patch coverage remain open. |
| `ec.distort.bulge` | Bulge | com.aetherflow.builtin.bulge | Bilinear low quality and four-sample high quality, with optional edge pinning. |
| `ec.distort.cornerpin` | Corner Pin | com.aetherflow.builtin.corner-pin | Projective inverse mapping for convex quads. Numeric points, transparent outside the quad, preserved incoming extent. |
| `ec.distort.upscale` | Detail-preserving Upscale | com.aetherflow.builtin.detail-preserving-upscale | Centered cubic magnification, alpha-filter choice and optional denoise. Output surface dimensions are unchanged. |
| `ec.distort.ccsmear` | Directional Smear | com.aetherflow.builtin.directional-smear | Layer-local endpoints and tip shape, with no expansion beyond incoming bounds. |
| `ec.distort.displacementmap` | Displacement Map | Displacement Map node | Related; separate resident map, independent channels and signed strength, preview scaling and optional wrap. Timeline layer selector, placement modes, and expanding output remain open. |
| `ec.distort.ccflomotion` | Dual Lens Warp | com.aetherflow.builtin.dual-lens-warp | Two radial knots, edge tiling and 1×1 to 3×3 sampling, within incoming bounds. |
| `ec.distort.ccsplit2` | Dual Split Warp | com.aetherflow.builtin.dual-split-warp | Independent seam sides, tapered at both endpoints, inside incoming bounds. |
| `ec.distort.ccbender` | Flexible Bend | com.aetherflow.builtin.flexible-bend | Four bend profiles and distance scaling inside incoming bounds. |
| `ec.distort.cclens` | Lens Distortion | com.aetherflow.builtin.lens-distortion | Layer-local lens radius with transparent output beyond its footprint. |
| `ec.distort.liquify` | Liquify | — | Unmapped |
| `ec.distort.magnify` | Magnify | com.aetherflow.builtin.magnify | Bilinear circle/square magnification with feather, linked size, and original/isolated output. No layer extent expansion. |
| `ec.distort.meshwarp` | Mesh Warp | — | Unmapped |
| `ec.distort.mirror` | Mirror | com.aetherflow.builtin.mirror | Normalized layer-local reflection center. |
| `ec.distort.offset` | Offset | com.aetherflow.builtin.offset | Normalized layer-local shift and wrapped bilinear seams. |
| `ec.distort.opticscompensation` | Optics Compensation | com.aetherflow.builtin.optics-compensation | Forward/reverse FOV, orientation and Optimal Pixels; preserves incoming bounds. |
| `ec.distort.ccblobbylize` | Organic Displacement | com.aetherflow.builtin.organic-displacement | Source-channel height field, softened threshold, refraction and local directional lighting. Separate blob layers and composition lights remain open. |
| `ec.distort.ccpageturn` | Page Curl | com.aetherflow.builtin.page-curl | Name match; local fold position, direction, cylindrical radius, corner presets and front/underside modes. Exact corner geometry and a separate back-page layer remain open. |
| `ec.distort.ccpowerpin` | Perspective Pin | com.aetherflow.builtin.perspective-pin | Projective and bilinear pinning, reverse unwarp and source-edge expansion within incoming bounds. |
| `ec.distort.polar` | Polar Coordinates | com.aetherflow.builtin.polar-coordinates | Layer-local remap with clamped bounds. |
| `ec.distort.ccripplepulse` | Pulsed Ripple | com.aetherflow.builtin.pulsed-ripple | Layer-local traveling pulse; starts at zero strength. Time Span controls travel speed and trail duration. |
| `ec.distort.puppet` | Puppet | — | Unmapped |
| `ec.distort.reshape` | Reshape | — | Unmapped |
| `ec.distort.ripple` | Ripple | com.aetherflow.builtin.ripple | Static by default. Wave Speed or Phase controls animation. |
| `ec.distort.rollingshutterrepair` | Rolling Shutter Repair | — | Unmapped |
| `ec.distort.cctiler` | Scaled Tiles | com.aetherflow.builtin.scaled-tiles | Tiles repeat within the incoming texture. No automatic expansion beyond its extent. |
| `ec.distort.ccslant` | Slant | com.aetherflow.builtin.slant | Numeric floor point and premultiplied gap color; operates inside incoming bounds. |
| `ec.distort.smear` | Smear | — | Unmapped |
| `ec.distort.spherize` | Spherize | com.aetherflow.builtin.spherize | Layer-local spherical remapping within the input extent. |
| `ec.distort.ccsplit` | Split Warp | com.aetherflow.builtin.split-warp | Symmetric seam, tapered at both endpoints, inside incoming bounds. |
| `ec.distort.ccgriddler` | Tile Grid | com.aetherflow.builtin.tile-grid | Layer-local tile scale, rotation and cutout; samples within the input extent. |
| `ec.distort.transform` | Transform | com.aetherflow.builtin.transform | Effect-stack affine transform with skew and opacity. Bilinear sampling; extent expansion and effect shutter sampling remain open. |
| `ec.distort.turbulentdisplace` | Turbulent Displace | com.aetherflow.builtin.turbulence-distort | Name match; parity review open. |
| `ec.distort.twirl` | Twirl | com.aetherflow.builtin.twirl | Layer-local percentage radius and clamped input footprint. |
| `ec.distort.twirllegacy` | Twirl (Legacy) | com.aetherflow.builtin.twirl-legacy | Linear radial falloff, with radius measured against the shorter layer side. |
| `ec.distort.ccbendit` | Two-Point Bend | com.aetherflow.builtin.two-point-bend | Circular arc, static/hidden prestart, and optional length preservation inside incoming bounds. |
| `ec.distort.warp` | Warp | com.aetherflow.builtin.warp | Fifteen warp shapes, two axes, horizontal and vertical distortion, and bounded inverse mapping. Output remains cropped to the input extent. |
| `ec.distort.warpstabilizer` | Warp Stabilizer | — | Unmapped |
| `ec.distort.wavewarp` | Wave Warp | com.aetherflow.builtin.wave-warp | Nine waveforms and edge pinning, plus low/high sampling in existing bounds. Wave Speed starts at zero. |

## Expression Controls

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.control.point3d` | 3D Point Control | — | Unmapped |
| `ec.control.angle` | Angle Control | — | Unmapped |
| `ec.control.checkbox` | Checkbox Control | — | Unmapped |
| `ec.control.color` | Color Control | — | Unmapped |
| `ec.control.dropdown` | Dropdown Menu Control | — | Unmapped |
| `ec.control.layer` | Layer Control | — | Unmapped |
| `ec.control.point` | Point Control | — | Unmapped |
| `ec.control.slider` | Slider Control | — | Unmapped |
| `ec.control.stereo3d` | Stereo 3D Controls | — | Unmapped |

## Generate

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.generate.fourcolor` | 4-Color Gradient | com.aetherflow.builtin.four-color-gradient | Four numeric control points. Four blend choices; jitter hash differs. |
| `ec.generate.advancedlightning` | Advanced Lightning | com.aetherflow.builtin.advanced-lightning | Seeded two-point strike, three root forks, core/glow and decay. Alternate lightning patterns and alpha collision deferred. |
| `ec.generate.audiospectrum` | Audio Spectrum | — | Unmapped |
| `ec.generate.audiowaveform` | Audio Waveform | — | Unmapped |
| `ec.generate.beam` | Beam | com.aetherflow.builtin.beam | Numeric endpoints; perspective changes the thickness interpolation along the path. |
| `ec.generate.cellpattern` | Cell Pattern | com.aetherflow.builtin.cell-pattern | Eight cellular styles, seed, periodic tiling and manual Evolution. Uses a bounded 3×3 neighborhood; HQ variants remain open. |
| `ec.generate.checkerboard` | Checkerboard | com.aetherflow.builtin.checkerboard | Six blend choices with per-axis tile sizes and feather. |
| `ec.generate.circle` | Circle | com.aetherflow.builtin.circle | Five edge settings and six blend choices. Numeric center. |
| `ec.generate.ellipse` | Ellipse | com.aetherflow.builtin.ellipse | Numeric center and two-color stroke; output stays inside incoming bounds. |
| `ec.generate.eyedropperfill` | Eyedropper Fill | com.aetherflow.builtin.eyedropper-fill | Four averaging modes and optional original alpha. GPU samples once with no readback; 128 px radius with bounded large-area sampling. |
| `ec.generate.fill` | Fill | com.aetherflow.builtin.fill | Per-mask selection remains open. |
| `ec.generate.fractal` | Fractal | com.aetherflow.builtin.fractal | Six set variants with four palettes and layer-local alpha. FP32 zoom capped at 2^17 and iterations at 256; HQ oversampling remains open. |
| `ec.generate.gradientramp` | Gradient Ramp | com.aetherflow.builtin.gradient | Name match; parity review open. |
| `ec.generate.grid` | Grid | com.aetherflow.builtin.grid | Six blend choices with independent grid feather and inversion. |
| `ec.generate.lensflare` | Lens Flare | com.aetherflow.builtin.lens-flare | Procedural ghosts, spikes, and HDR light. Preserves layer alpha; lens signatures differ from the reference. |
| `ec.generate.cclightrays` | Light Rays | com.aetherflow.builtin.light-rays | Four transfer modes, directional radial sampling up to 12 taps, and clamped input extent. |
| `ec.generate.cclightsweep` | Light Sweep | com.aetherflow.builtin.light-sweep | Uses a bounded four-tap alpha gradient for edge lighting. |
| `ec.generate.ccgluegun` | Paint Beads | com.aetherflow.builtin.paint-beads | Seeded lit bead cluster at a keyframeable brush position, with wobble and transparent output. Point and comp-light integration remain open. |
| `ec.generate.paintbucket` | Paint Bucket | — | Unmapped |
| `ec.generate.cclightburst` | Radial Light Burst | com.aetherflow.builtin.radial-light-burst | Brightest, weighted and uniform radial modes, up to 12 taps with optional halo alpha. |
| `ec.generate.radiowaves` | Radio Waves | com.aetherflow.builtin.radio-waves | Related; polygon and star waves with live controls, fade, velocity and reflection. Up to 16 live waves; contour, mask, and birth-time sampling remain open. |
| `ec.generate.scribble` | Scribble | — | Unmapped |
| `ec.generate.stroke` | Stroke | — | Unmapped |
| `ec.generate.vegas` | Vegas | — | Unmapped |
| `ec.generate.ccthreads` | Woven Threads | com.aetherflow.builtin.woven-threads | Layer-local twill with center-line sampling, analytic edge coverage, and seeded fiber shading. |
| `ec.generate.writeon` | Write-on | com.aetherflow.builtin.write-on | Keyframed brush position, persistent/recent stroke, hardness and paint/reveal modes. Bounded polyline sampling; per-dab property variation and comp handles remain open. |

## Immersive Video

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.vr.blur` | VR Blur | com.aetherflow.builtin.vr-blur | Name match; bounded spatial filter for full equirectangular frames. Filter response and partial FOV remain open. |
| `ec.vr.chromaticaberrations` | VR Chromatic Aberrations | com.aetherflow.builtin.vr-chromatic-aberrations | Name match; full equirectangular frame and independent stereo eyes. Partial fields of view remain open. |
| `ec.vr.colorgradients` | VR Color Gradients | com.aetherflow.builtin.vr-color-gradients | Name match; Up to eight weighted color points with per-eye spherical mapping, gradient power, opacity and blend. Point coordinates are numeric. |
| `ec.vr.converter` | VR Converter | com.aetherflow.builtin.vr-converter | Name match; equirectangular, one 3:2 cube atlas, perspective and fisheye. Rotation, stereo layouts and source/target FOV. Alternate cube layouts and custom output size remain open. |
| `ec.vr.denoise` | VR De-Noise | com.aetherflow.builtin.vr-denoise | Name match; bounded spatial filter for full equirectangular frames. Filter response and partial FOV remain open. |
| `ec.vr.digitalglitch` | VR Digital Glitch | com.aetherflow.builtin.vr-digital-glitch | Name match; Per-eye band displacement, color split, scanlines, seeded noise and a feathered spherical target. Advanced cycle, per-channel offsets and sub-settings remain open. |
| `ec.vr.fractalnoise` | VR Fractal Noise | com.aetherflow.builtin.vr-fractal-noise | Name match; Seeded noise on an equirectangular sphere, static by default, with four styles, rotation and up to eight octaves. Sub-rotation and partial fields of view remain open. |
| `ec.vr.glow` | VR Glow | com.aetherflow.builtin.vr-glow | Name match; bounded spatial filter for full equirectangular frames. Filter response and partial FOV remain open. |
| `ec.vr.planetosphere` | VR Plane to Sphere | com.aetherflow.builtin.vr-plane-to-sphere | Name match; perspective insert in a full equirectangular frame, with rotation, feather and stereo disparity. Existing output dimensions retained. |
| `ec.vr.rotatesphere` | VR Rotate Sphere | com.aetherflow.builtin.vr-rotate-sphere | Name match; full equirectangular frame and independent stereo eyes. Partial fields of view remain open. |
| `ec.vr.sharpen` | VR Sharpen | com.aetherflow.builtin.vr-sharpen | Name match; full equirectangular frame and independent stereo eyes. Partial fields of view remain open. |
| `ec.vr.spheretoplane` | VR Sphere to Plane | com.aetherflow.builtin.vr-sphere-to-plane | Name match; perspective extraction from an equirectangular input, view rotation and horizontal FOV. Alternate input projections and output dimensions remain open. |

## Keying

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.key.advancedspill` | Advanced Spill Suppressor | com.aetherflow.builtin.advanced-spill-suppressor | Related; explicit key color, range, hue tolerance and luma recovery. Automatic dominant-color analysis remains open. |
| `ec.key.colordifference` | Color Difference Key | com.aetherflow.builtin.color-difference-key | Two partial mattes, levels, and four-up preview. Accuracy mode uses perceptual encoding of working RGB. |
| `ec.key.colorrange` | Color Range | com.aetherflow.builtin.color-range | Lab uses linear D65 RGB. Lab, YUV, and RGB limits are numeric; no viewer eyedropper. |
| `ec.key.differencematte` | Difference Matte | Difference Matte node | Related; GPU comparison takes two resident inputs and preserves primary layer provenance. Tolerance, softness, and output views work. Timeline effect picker, independent size handling, and pre-blur remain open. |
| `ec.key.extract` | Extract | com.aetherflow.builtin.extract | Luma, RGB or alpha with independent linear softness and inversion. |
| `ec.key.innerouter` | Inner/Outer Key | — | Unmapped |
| `ec.key.keycleaner` | Key Cleaner | com.aetherflow.builtin.key-cleaner | Related; spatial partial-edge recovery, alpha contrast and strength; no temporal chatter suppression. |
| `ec.key.ccsimplewireremoval` | Line Removal | com.aetherflow.builtin.line-removal | Bounded two-point repair with Fade, Displace and Displace Horizontal. Frame Offset requires temporal input. |
| `ec.key.linearcolor` | Linear Color Key | com.aetherflow.builtin.linear-color-key | Linear working RGB, hue and chroma matching with source/matte views. |
| `ec.keying.keylight` | Screen Color Key | com.aetherflow.builtin.chroma-key | Related; compare keying and spill controls |
| `ec.key.screen` | Screen Key | com.aetherflow.builtin.screen-key | Screen color, gain, balance, edge finishing, despill and diagnostic views. Spatial filter kernels and bounds differ. |
| `ec.key.unmult` | Unmult | com.aetherflow.builtin.unmult | Name match; parity review open. |

## Matte

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.matte.mattechoker` | Matte Choker | com.aetherflow.builtin.matte-choker | Two stages with 0–16 px softness and up to two iterations; fixed input extent. |
| `ec.matte.objectmatte` | Object Matte | — | Unmapped |
| `ec.matte.refinehard` | Refine Hard Matte | com.aetherflow.builtin.refine-hard-matte | Single-frame spatial refinement, color-guided smoothing and edge color correction. Radius capped at 16 px. Temporal chatter, motion blur, and diagnostic views deferred. |
| `ec.matte.refinesoft` | Refine Soft Matte | com.aetherflow.builtin.refine-soft-matte | Single-frame spatial refinement, color-guided smoothing and edge color correction. Radius capped at 16 px. Temporal chatter, motion blur, and diagnostic views deferred. |
| `ec.matte.rotobrush` | Roto Brush & Refine Edge | com.aetherflow.builtin.roto-brush | Related; compare edge refinements |
| `ec.matte.simplechoker` | Simple Choker | com.aetherflow.builtin.simple-choker | Square morphology capped at ±24 px; spread stays inside the input extent. |
| `ec.obsolete.mochashape` | Tracked Shape Matte | — | Unmapped |

## Noise & Grain

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.noise.addgrain` | Add Grain | com.aetherflow.builtin.add-grain | Name match; seeded grain, film-look presets, tone weights and optional animation. Stock texture, tint and preview parity remain open. |
| `ec.noise.curlnoise` | Curl Noise | com.aetherflow.builtin.curl-noise | Resident curl-vector prepass and streamline displacement. Seed and evolution are user controlled. Complexity capped at eight octaves. |
| `ec.noise.dustscratches` | Dust & Scratches | com.aetherflow.builtin.dust-scratches | Separable median capped at 4 px; threshold is applied after both passes. |
| `ec.noise.fractal` | Fractal Noise | com.aetherflow.builtin.fractal-noise | AetherFlow hash and seven blend options. |
| `ec.noise.matchgrain` | Match Grain | — | Unmapped |
| `ec.noise.median` | Median | com.aetherflow.builtin.median | Separable median capped at 4 px; differs from a full 2D median. |
| `ec.noise.medianlegacy` | Median (Legacy) | com.aetherflow.builtin.median-legacy | Full two-dimensional component median, radius up to 3 px. Modern Median has a separable implementation. |
| `ec.noise.noise` | Noise | com.aetherflow.builtin.noise | AetherFlow seed and temporal sampling differ. |
| `ec.noise.noisealpha` | Noise Alpha | com.aetherflow.builtin.noise-alpha | Static by default with optional animated and cycling modes; the seed hash differs. |
| `ec.noise.noisehls` | Noise HLS | com.aetherflow.builtin.noise-hls | Static by default. Phase can be keyframed. |
| `ec.noise.noisehlsauto` | Noise HLS Auto | com.aetherflow.builtin.noise-hls-auto | Noise speed zero holds the pattern. HLS uses normalized SDR primaries. |
| `ec.noise.removegrain` | Remove Grain | com.aetherflow.builtin.remove-grain | Name match; one spatial pass with edge weighting, chroma suppression and channel balance. Temporal denoise, noise analysis and multi-pass controls remain open. |
| `ec.noise.turbulent` | Turbulent Noise | com.aetherflow.builtin.turbulence-noise | Related; compare fractal modes and transform controls |

## Obsolete

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.obsolete.basic3d` | Basic 3D | com.aetherflow.builtin.basic-3d | Name match; local perspective swivel, tilt, distance, glint and wireframe overlay. Render target clips the result. |
| `ec.obsolete.basictext` | Basic Text | — | Unmapped |
| `ec.key.colorkey` | Color Key | com.aetherflow.builtin.color-key | RGB tolerance, fractional square erosion/dilation and Gaussian feather capped at 16 px. |
| `ec.obsolete.gaussianlegacy` | Gaussian Blur (Legacy) | com.aetherflow.builtin.gaussian-blur-legacy | Finite-support separable blur, horizontal/vertical controls, repeat edge pixels and a 96 px radius cap. Output stays within its render extent. |
| `ec.obsolete.lightning` | Lightning | — | Unmapped |
| `ec.key.luma` | Luma Key | com.aetherflow.builtin.luma-key | Name match; parity review open. |
| `ec.obsolete.pathtext` | Path Text | — | Unmapped |
| `ec.blur.reduceflicker` | Reduce Interlace Flicker | com.aetherflow.builtin.reduce-interlace-flicker | Separable vertical Gaussian capped at 8 px sigma; clamped image edges. |
| `ec.key.spill` | Spill Suppressor | com.aetherflow.builtin.spill-suppressor | Dominant-channel and chroma-axis suppression with original alpha. |

## Paint

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.paint.paint` | Paint | — | Unmapped |

## Perspective

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.perspective.cameratracker` | 3D Camera Tracker | com.aetherflow.builtin.camera-tracker | Tracking panel uses sandboxed OpenMVG with host GPU feature analysis. Reconstructed points can be selected in the viewer for a tracked 3D null or three-point solid. Creation reuses the solved camera. Supports three-point ground alignment before camera creation, editable tracked text, and a GPU shadow catcher with a directional light. |
| `ec.perspective.3dglasses` | 3D Glasses | 3D Glasses node | Related; combines two GPU Image branches with nine stereo, interlaced or anaglyph views, eye swap and pixel alignment. Host-layer effect placement and percentage units remain open. |
| `ec.perspective.bevelalpha` | Bevel Alpha | com.aetherflow.builtin.bevel-alpha | Name match; bounded alpha-contour smoothing differs. |
| `ec.perspective.beveledges` | Bevel Edges | com.aetherflow.builtin.bevel-edges | Name match; uses local layer bounds, color, and directional light. Corner response may differ. |
| `ec.perspective.cccylinder` | Cylinder Wrap | com.aetherflow.builtin.cylinder-wrap | Finite uncapped cylinder, fixed rotation order, inside/outside shading and transparency. |
| `ec.perspective.dropshadow` | Drop Shadow | com.aetherflow.builtin.drop-shadow | Name match; parity review open. |
| `ec.perspective.ccenvironment` | Environment Map | Composition Graph node | Reflects an optional secondary environment with spherical, probe or vertical-cross mapping. Bilinear filter and primary alpha; scene HDRI and Timeline stack placement remain open. |
| `ec.perspective.radialshadow` | Radial Shadow | com.aetherflow.builtin.radial-shadow | Name match; supports a layer-local light point and shadow-only output. Extent expansion and softness parity remain open. |
| `ec.perspective.ccsphere` | Sphere Wrap | com.aetherflow.builtin.sphere-wrap | Shaded spherical wrap with outside and inside render modes. Reflection maps and extra optical controls remain open. |
| `ec.perspective.ccspotlight` | Surface Spotlight | com.aetherflow.builtin.surface-spotlight | Name match; layer-local from/to points, cone, height, tint and Light Only output. Gel layer input remains open. |

## Simulation

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.sim.ccballaction` | Ball Grid | com.aetherflow.builtin.ball-grid | Name match; source-color sphere grid with signed shading, ball size, seeded scatter and Z rotation. Per-ball depth displacement and other rotation axes remain open. |
| `ec.sim.ccbubbles` | Bubbles | com.aetherflow.builtin.bubbles | Name match; seeded rise, wobble, refraction and liquid/metal shading. Transparent and over-source modes. Exact particle counts remain open. |
| `ec.sim.carddance` | Card Dance | — | Unmapped |
| `ec.sim.caustics` | Caustics | — | Unmapped |
| `ec.sim.foam` | Foam | — | Unmapped |
| `ec.sim.ccmrmercury` | Liquid Particles | — | Unmapped |
| `ec.sim.ccparticlesystems2` | Particle Emitter 2D | AetherFlow Particles | Related; resident emitter, lifetime, particle variation and source controls. Reference presets and parameter parity remain open. |
| `ec.sim.ccparticleworld` | Particle Emitter 3D | — | Unmapped |
| `ec.sim.particleplayground` | Particle Playground | — | Unmapped |
| `ec.sim.ccscatterize` | Pixel Scatter | com.aetherflow.builtin.pixel-scatter | Name match; seeded tile redistribution, bounded scatter, left/right skew, two transfer modes and optional animation. Per-pixel 3D sphere projection remains open. |
| `ec.sim.ccpixelpolly` | Pixel Shatter | — | Unmapped |
| `ec.sim.ccrainfall` | Rainfall | com.aetherflow.builtin.rainfall | Name match; seeded GPU weather with depth layers, movement, color, opacity and compositing. Density controls procedural coverage. Exact particle counts and full reference optics remain open. |
| `ec.sim.shatter` | Shatter | — | Unmapped |
| `ec.sim.ccsnowfall` | Snowfall | com.aetherflow.builtin.snowfall | Name match; seeded GPU weather with depth layers, movement, color, opacity and compositing. Density controls procedural coverage. Exact particle counts and full reference optics remain open. |
| `ec.sim.ccstarburst` | Starfield | com.aetherflow.builtin.starfield | Name match; four depth bands of source-colored stars, controls for scatter, speed and phase. Separate 3D particle layout remains open. |
| `ec.sim.cchair` | Surface Fibers | com.aetherflow.builtin.surface-fibers | Seeded tapered strands from source alpha, source tint and lighting. External maps and 3D remain open. |
| `ec.sim.ccdrizzle` | Water Ripples | com.aetherflow.builtin.water-ripples | Name match; deterministic time-sampled drips, refraction, light and specular controls. No fluid-state solve or full reference shading model. |
| `ec.sim.waveworld` | Wave World | com.aetherflow.builtin.wave-world | Name match; analytic dual producers with damping, reflected edges, height map and 2D contour preview. Ground layers and 3D wireframe are open. |

## Stylize

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.stylize.ccblockload` | Block Reveal | com.aetherflow.builtin.block-reveal | Progressive loading with scanlines, smoothing and bilinear block boundaries. Large block averages use a 4 × 4 stratified sample. |
| `ec.stylize.brushstrokes` | Brush Strokes | com.aetherflow.builtin.brush-strokes | Name match; seeded directional sampling, coverage and surface controls. Stroke sample placement and randomness differ. |
| `ec.stylize.cartoon` | Cartoon | com.aetherflow.builtin.cartoon | Name match; residency-optimized bilateral shading and outlines. Guided smoothing and shock enhancement remain open. |
| `ec.stylize.ccthreshold` | Channel Threshold | com.aetherflow.builtin.channel-threshold | Name match; parity review open. |
| `ec.stylize.coloremboss` | Color Emboss | com.aetherflow.builtin.color-emboss | Name match; parity review open. |
| `ec.stylize.ccrepetile` | Edge Tile Repeat | com.aetherflow.builtin.repeat-tile | Related; compare edge and phase controls |
| `ec.stylize.emboss` | Emboss | com.aetherflow.builtin.emboss | Name match; parity review open. |
| `ec.stylize.ccburnfilm` | Film Burn | com.aetherflow.builtin.film-burn | Keyframeable seeded burn progression with char, hot edge and alpha holes. |
| `ec.stylize.findedges` | Find Edges | com.aetherflow.builtin.find-edges | Name match; parity review open. |
| `ec.stylize.ccglass` | Glass Relief | com.aetherflow.builtin.glass-relief | Name match; Local channel relief, refraction, directional light and independent light/ambient tints. External bump inputs and scene lighting remain open. |
| `ec.stylize.glow` | Glow | com.aetherflow.builtin.glow | Name match; parity review open. |
| `ec.stylize.cchextile` | Hexagonal Tiles | com.aetherflow.builtin.hexagonal-tiles | Point-top hex geometry, normal/mirrored/rotated tiling, locked grid origin and smearing. |
| `ec.stylize.cckaleida` | Kaleidoscope | com.aetherflow.builtin.kaleidoscope | Five fold modes. Center is edited numerically. |
| `ec.stylize.mosaic` | Mosaic | com.aetherflow.builtin.mosaic | Exact average up to eight pixels per axis per block; wider blocks use stratified samples. |
| `ec.stylize.motiontile` | Motion Tile | com.aetherflow.builtin.repeat-tile | Related; existing Repeat Tile already has independent tile and output size, center, mirror, phase and horizontal phase. Clipped to the composition extent. |
| `ec.stylize.ccmrsmoothie` | Palette Map | com.aetherflow.builtin.palette-map | Name match; Self-sourced channel mapping along a sampled color line, eight channel options, bounded smoothing, phase and looping. An external flow layer remains open. |
| `ec.stylize.ccplastic` | Plastic Shading | com.aetherflow.builtin.plastic-shading | Name match; Local channel relief, directional diffuse/specular light, ambient color and seeded dust. External bump inputs and scene lighting remain open. |
| `ec.stylize.posterize` | Posterize | com.aetherflow.builtin.posterize | Name match; parity review open. |
| `ec.stylize.ccthresholdrgb` | RGB Threshold | com.aetherflow.builtin.rgb-threshold | Name match; parity review open. |
| `ec.stylize.roughenedges` | Roughen Edges | com.aetherflow.builtin.roughen-edges | Name match; parity review open. |
| `ec.stylize.scatter` | Scatter | com.aetherflow.builtin.scatter | Name match; seeded randomness differs. |
| `ec.stylize.strobe` | Strobe Light | com.aetherflow.builtin.strobe-light | Name match; seeded randomness differs. |
| `ec.stylize.texturize` | Texturize | Composition Graph node | Resident luminance relief from a second image. Direct Timeline effect placement, placement modes and Gaussian smoothing remain open. |
| `ec.stylize.threshold` | Threshold | com.aetherflow.builtin.threshold | Name match; parity review open. |
| `ec.stylize.ccvignette` | Vignette | com.aetherflow.builtin.vignette | Name match; parity review open. |

## Text

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.text.numbers` | Numbers | com.aetherflow.builtin.numbers-overlay | Signed decimals, leading zeros, keyframeable value and seeded animation. Fixed seven-segment face; date, hex and custom fonts remain open. |
| `ec.text.timecode` | Timecode | com.aetherflow.builtin.timecode-overlay | Non-drop HH:MM:SS:FF and frame numbering at a manually selected integer rate. Backdrop and alpha options, fixed seven-segment face. |

## Time

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.time.echo` | Echo | Echo node | Related; GPU trails with up to eight echoes at a signed frame interval, intensity, decay and seven operators. Timeline effect placement remains open. |
| `ec.time.pixelmotionblur` | Pixel Motion Blur | — | Unmapped |
| `ec.time.posterizetime` | Posterize Time | Posterize Time node | Related; rational frame-rate hold on the upstream graph branch. Setting is fixed per node, and the Timeline effect stack counterpart remains open. |
| `ec.time.ccwidetime` | Temporal Blend | Temporal Blend node | Related; GPU average of the current frame and up to eight neighboring frames in each direction. Timeline effect placement and the native motion blur toggle remain open. |
| `ec.time.ccforcemotionblur` | Temporal Motion Blur | Composition and layer motion blur | Related; native temporal samples across the shutter. Standalone effect for placement in an effect chain remains open. |
| `ec.time.timedifference` | Time Difference | Time Difference node | Related; GPU comparison against the same branch or another Image sampled at a signed composition-frame offset. Timeline effect entry and fractional-second offset remain open. |
| `ec.time.timedisplacement` | Time Displacement | — | Unmapped |
| `ec.time.timewarp` | Timewarp | Timewarp node | Related; Whole Frames and GPU Frame Mix at constant speed or a fixed source frame. Pixel Motion, reverse speed with an origin control, keyframed Timewarp controls and Timeline effect placement remain open. |

## Transition

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.transition.blockdissolve` | Block Dissolve | com.aetherflow.builtin.block-dissolve | Uses a fixed deterministic hash and a bounded nine-tap feather. |
| `ec.transition.cardwipe` | Card Wipe | com.aetherflow.builtin.card-wipe | Ordered perspective flips to transparency. Independent back face and card overlap remain open. |
| `ec.transition.ccglasswipe` | Glass Wipe | com.aetherflow.builtin.glass-wipe | Self luminance, soft edge, and local refraction. External gradient and reveal layer deferred. |
| `ec.transition.gradientwipe` | Gradient Wipe | Gradient Wipe node | Related; separate GPU gradient branch, completion, softness and invert. Uses composition-sized inputs. Animated node completion and other placement policies remain open. |
| `ec.transition.ccgridwipe` | Grid Wipe | com.aetherflow.builtin.grid-wipe | Uses layer bounds and allows numeric center placement. |
| `ec.transition.iriswipe` | Iris Wipe | com.aetherflow.builtin.iris-wipe | Animated radius defines progression; the center is numeric. |
| `ec.transition.cclightwipe` | Light Wipe | com.aetherflow.builtin.light-wipe | Glow is generated on the visible side of the wipe edge. |
| `ec.transition.cclinesweep` | Line Sweep | com.aetherflow.builtin.line-sweep | Stripe spacing follows the layer-local extent. |
| `ec.transition.linearwipe` | Linear Wipe | com.aetherflow.builtin.linear-wipe | Smoothstep feather uses a different profile from the reference. |
| `ec.transition.ccimagewipe` | Luminance Image Wipe | com.aetherflow.builtin.luminance-image-wipe | Self-sourced channel selection, inverse ramp, softness and separable blur up to 16 px. External layer selection still requires the shared secondary input. |
| `ec.transition.ccradialscalewipe` | Radial Scale Wipe | com.aetherflow.builtin.radial-scale-wipe | Layer-local center and reversible radial remapping. |
| `ec.transition.radialwipe` | Radial Wipe | com.aetherflow.builtin.radial-wipe | Numeric center controls; feather profile differs. |
| `ec.transition.ccscalewipe` | Scale Wipe | com.aetherflow.builtin.scale-wipe | Layer-local directional stretching with clamped edges. |
| `ec.transition.ccjaws` | Serrated Wipe | com.aetherflow.builtin.serrated-wipe | Four tooth shapes, rotated seam, adjustable tooth width, and GPU image translation. |
| `ec.transition.cctwister` | Twist Wipe | com.aetherflow.builtin.twist-wipe | Clear or mirrored self backside with optional shading. Separate backside layer deferred. |
| `ec.transition.venetian` | Venetian Blinds | com.aetherflow.builtin.venetian-blinds | Smoothstep feather and wide-feather approximation. |
| `ec.transition.ccwarpomatic` | Warp Dissolve | com.aetherflow.builtin.warp-dissolve | Self-source brightness, contrast differences, or local differences. Separate reactor and reveal layers deferred. |

## Utility

| Reference ID | Effect | AetherFlow package | Status |
| --- | --- | --- | --- |
| `ec.utility.applylut` | Apply Color LUT | — | Unmapped |
| `ec.utility.cineon` | Cineon Converter | com.aetherflow.builtin.cineon-converter | Linear to Log, Log to Linear, and Log to Log. Adjustable code/linear ranges, gamma and highlight knee. Default gamma 1 is linear. |
| `ec.utility.colorprofileconverter` | Color Profile Converter | com.aetherflow.builtin.color-profile-converter | sRGB/709, P3 and Rec. 2020 primaries; linear, sRGB and gamma 2.4 curves. ICC profiles and project color-management links remain open. |
| `ec.utility.facemeasurements` | Face Measurements | — | Unmapped |
| `ec.utility.facetrackpoints` | Face Track Points | — | Unmapped |
| `ec.utility.growbounds` | Grow Bounds | — | Unmapped |
| `ec.utility.hdrcompander` | HDR Compander | com.aetherflow.builtin.hdr-compander | Use 32-bpc HDR through the chain to retain signed values and overbrights. |
| `ec.utility.hdrcompression` | HDR Highlight Compression | com.aetherflow.builtin.hdr-highlight-compression | Luma compression with a signed power-domain blend. |
| `ec.utility.ccoverbrights` | Out-of-Range Display | com.aetherflow.builtin.out-of-range-display | Requires HDR source values to identify scene-linear overbrights. |
