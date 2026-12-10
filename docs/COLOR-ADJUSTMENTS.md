# Local Levels and Hue/Saturation controls

The current local source adds two manifest-backed effects: **Levels** and
**Hue/Saturation**. They are unpublished developer-preview controls and are not
confirmed in the staged test app. Their channel, input/output, gamma, clipping,
master hue/saturation/lightness, selective color-range, and Colorize workflows
follow familiar controls described in [Adobe's After Effects color-correction
reference](https://helpx.adobe.com/after-effects/desktop/adjust-colors/work-with-color-correction-effects/color-correction-effects.html).
The implementations are independent; exact pixel parity with After Effects
is not claimed.

Both effects process the image in the composition's linear working-space RGB
values. **Levels** maps the master RGB range first, then maps red, green, and
blue independently; Alpha has its own mapping. Each map has Input Black, Input
White, Gamma, Output Black, Output White, and separate Clip Black and Clip
White switches. The Channel selector only changes which controls are shown; it
is not a saved render parameter. Equal input endpoints form a step, and input
or output endpoints may be reversed.

For SDR output, Levels clamps final straight RGB to 0–1 and alpha to 0–1. For
HDR output, mapped RGB can retain signed and out-of-range values when the clip
switches permit them. Alpha remains bounded to 0–1. Levels uses premultiplied
image input safely. Alpha-zero input is interpreted as straight black before
mapping; full identity preserves the original source bits. Output Black can
create color from that black input, including when an Alpha adjustment raises
the output alpha.

**Hue/Saturation** includes master Hue, Saturation, and Lightness; independent
Hue, Saturation, and Lightness adjustments for red, yellow, green, cyan, blue,
and magenta ranges; and Colorize with Hue, Saturation, and Lightness controls.
The selective ranges use a center, width, and separate left/right feather
amounts. Colorize and Levels clipping switches are discrete controls and use
Hold keyframes. Other supported numeric controls can be keyframed in the
Timeline and Workflow controls. Without Colorize, achromatic input remains
achromatic. HDR processing temporarily normalizes signed RGB and headroom for
the HSL adjustment, then restores the range afterward.

These effects run as persistent external frame workers. A fresh first-run
package setup enables the 27 enrolled effects packages, including Levels and
Hue/Saturation. Existing saved package preferences are preserved on upgrade;
the two new packages are not automatically enabled for an existing preference
set. When a package is unavailable or disabled, the effect remains valid in a
project and can be saved, while the effect entry is unavailable for new use
until the package is enabled in Plugin Manager. Rendering a saved effect with
no enabled worker returns an explicit package-unavailable error.

On macOS, the Levels Python worker suite passed 15 tests and the Hue/Saturation
suite passed 12 tests on 2026-10-06. A synthetic 640×360 Levels Python run
measured 0.022 s for identity, 0.294 s for master gamma, 0.231 s for a channel
map, and 0.223 s for alpha mapping. These are local worker timings, not a
full-resolution or end-to-end Studio performance result. Production artist
acceptance, full-resolution performance, and native UI verification remain
unverified. These Python tests and timings did not include screenshots or
native UI checks. Six focused offline, locked Rust library tests passed on
2026-10-06: Levels/Hue/Saturation defaults and flag animation, persistent
worker package coverage, first-party package trust, and bundled package
installation behavior. The Levels/HueSat persistent-worker integration passed
1/1, bundled package upgrade passed 2/2, and Studio color-adjustment egui tests
passed 9/9 in the latest focused run. They cover sparse Levels defaults of
0/0.5/1, gamma and clip controls, narrow inspector widths, channel-specific
histograms, and draft invalidation when sample time changes. These are
automated UI input tests, not native GUI or production artist acceptance. Full
CPU validation passed 917 tests, 0 failed, and 19 ignored across 66 groups.
Apple M4 arm64 Metal validation passed 164 correctness cases and 5,748 frames
over 60.003144 seconds with no device errors. Strict sandbox validation passed
49 worker frames across 25 enrolled IDs, including public-renderer, one-shot,
persistent, and tamper-refusal checks. CPU and GPU reports match the same
985-entry source inventory SHA-256:
`8b5a684ba4b8a908195e0c1f952a0704715cb479c3f47d51dc0ec839734f0b2a`. The
reports cover the source snapshot before this final documentation update; only
documentation changed afterward, leaving validated application code, manifests,
and workers unchanged. The
current source binary was built, but its app bundle was not staged or launched;
the last staged app still has 25 packages, so the new controls are not confirmed
in a launchable app. Windows execution, native artist acceptance, and
full-resolution performance remain unverified.
