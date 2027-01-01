# Source color interpretation — first increment

The working space remains **linear sRGB / Rec.709 primaries, D65**. Existing
projects and sources without the new explicit setting retain their old decode
and rendering path, including the old still-image thumbnail and video behavior.
This change is source interpretation, not a selectable working/display/output
space, ACES integration, or a post-ingest Color Profile Converter effect.

Select a file-backed PNG, JPEG, TIFF or EXR image item in the Project panel to
open **Interpret Footage · Color** in the Properties panel. It shows detected
metadata and a separate assigned interpretation:
- Legacy (unchanged)
- Use embedded profile (available only when supported metadata was detected)
- sRGB IEC 61966-2-1
- Display P3 (D65 primaries and sRGB transfer)
- Rec.709 camera transfer (inverse BT.709 OETF, not sRGB or BT.1886 viewing gamma)
- Linear sRGB / Rec.709
- Linear Display P3
- Linear Rec.2020
- Preserve RGB (source components enter working space as-is; alpha handling remains)

The first version recognises an explicit PNG sRGB chunk and a bounded subset of
RGB ICC v2/v4 profiles with XYZ D50 connection space, r/g/b colorants and
identity, single-power or parametric type 0/3/4 TRCs. A 256–4096 sample TRC
whose every entry matches the standard sRGB transfer within one 16-bit code
is admitted as canonical sRGB (not generic sampled TRC support). The ICC coefficients and
curves, not the profile name, drive the conversion. No general ICC lookup-table
profile, arbitrary sampled TRC, CMYK, gray/Lab, PNG arbitrary cHRM/gAMA
or other metadata conversion claim is made. Single-part EXR with recognized
standard D65 Rec.709/P3/Rec.2020 chromaticities is now supported by color finishing. Unsupported profiles are reported
and require a user-assigned interpretation; an unsupported embedded choice
fails instead of silently substituting sRGB. Current supported stills with no
recognized tags can be explicitly assigned. Video's existing native HDR and
legacy SDR interpretation are unchanged; the new per-source UI deliberately
does not advertise unqualified video profile overrides.

The extension `org.aetherflow.source-color` maps stable source item identities to
an explicit mode and requires `source-color.v1`; older builds refuse unknown
required features. Normal project undo/reopen persist source choices. Normal,
roughness, metallic, height and occlusion map reads remain raw numeric
channels even if the same source is also used as a color layer. Interpret
Footage controls affect ordinary raster layers, the Item Viewer, 3D image
planes and file-backed base-color material textures, and color particle
sprites. Environment/HDRI lighting inputs, tracking, segmentation, generation
and other analysis-specific source consumers retain their separate interpretation
contracts in this increment. Raster and texture GPU upload cache identity includes the exact
matrix/curve bits. Profile inspection uses the file identity and checks for
changes during decode.

The GPU transforms straight source RGB into linear working RGB before
premultiplication. Opted-in sources use the existing native bilinear
straight-to-premultiplied linear sampling (no encoded-domain legacy thumbnail
bias); signed and over-white values are retained in explicit 32 bpc;
integer precision still quantizes/clamps at the existing composition boundaries.
The existing resident GPU path is not replaced by a CPU pixel conversion.
A separate CPU reference oracle applies the transform only for independently
testing rendering.

## Qualification fixture

A synthetic 16-bit PNG with a bounded RGB matrix/TRC ICC contains known samples
encoded [0.8, 0.4, 0.2] and alpha 32768/65535, pure red, a numeric normal, and zero
alpha. Test targets are:
- P3 assumed encoded values to linear sRGB ≈ [0.709765, 0.113061, 0.014052]
  versus sRGB ≈ [0.603827, 0.132868, 0.033105], before premultiplication.
- P3 red becomes [1.224940, -0.042057, -0.019638] in 32 bpc; integer modes clip.
- Embedded matrix/TRC profile approximates the independent conversion within
  quantized ICC coefficient tolerance. Invalid CMYK/LUT/truncated profile refused.
- Alpha is applied exactly once, zero alpha transparent.
- Actual 2D composition and base-color mesh upload match; numeric map RGB is
  unchanged. Legacy, assigned, Preserve RGB and embedded choices sharing the
  same file must never cache the wrong converted texture.
- Undo/reopen preserves settings; removing the last interpretation restores the
  previous serialized mode. EXR and PNG16 output are checked for actual sample
  values under the fixed working space. See [color finishing](COLOR-FINISHING.md) for
  explicitly selected output profile transforms and tags.

Run the focused tests in `source_color::tests`, ignoring native-GPU tests in
CPU-only environments. The native GPU test is explicit. Compile/source
qualification, native correctness, integrated app and live artist checks are
separate gates. Neither a file tag nor this document establishes a successful
color-managed workflow.
