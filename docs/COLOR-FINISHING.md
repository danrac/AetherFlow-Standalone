# Color finishing and output profiles (v1)

The working space remains fixed linear sRGB/Rec.709 primaries, D65. Source
interpretation is a separate operation; masks and numeric maps are not color
converted. Legacy remains the default for existing projects and jobs.

Composition Properties → Color Management exposes an independent Preview proof:
legacy canvas, sRGB gamut, Display P3 gamut, or Rec.709 reference viewing. The
proof performs the linear RGB transform before compositing transparency in the
existing sRGB UI surface; it is a soft proof, not a monitor ICC calibration,
wide-gamut display guarantee, ACES/OCIO, or a modification of rendered output.
Rec.709 proof uses the BT.709 OETF and gamma 2.4 reference viewing.

Project default output profile and each Render Queue Output Module are separate
from Preview. Explicit compatible choices transform actual straight RGB from
working linear sRGB in the native GPU output packer; alpha is unchanged.
PNG 8/16-bit RGBA supports sRGB, Display P3 and Rec.709 OETF. PNG has an sRGB
chunk or a deterministic matrix/TRC ICC iCCP tag, respectively. EXR float32
supports linear Rec.709, P3 and Rec.2020, including signed/extended RGB, with
explicit D65 chromaticities. The bounded standard single-part EXR chromaticity
recognizer supports these on import. Existing provenance metadata coexists with
output tags. Unsupported profile/format and numeric-data combinations refuse.

Explicit native SDR movie output supports sRGB transfer or Rec.709 OETF, with
Rec.709 primaries/matrix. sRGB PNG8 intermediates are required before the native
converter; it verifies final encoded track tags. sRGB movie transfer requires
macOS 15+. H.264, HEVC, ProRes 422 and ProRes 4444 tested as silent movies; neither
HDR movie nor arbitrary ICC movie output is implied.

Qualification: source vector [0.8, 0.4, 0.2] sRGB with alpha 0.5, pure red
signed wide-gamut sample, and zero alpha. Actual PNG8/16 encode/decode, ICC
recognition and provenance; EXR32 standard coordinates and pixel roundtrip;
GPU soft proof and source frame independence; settings independence and
legacy defaults. Native app acceptance and actual display hardware remain
separate gates.

TIFF 8/16-bit RGBA still/sequence export uses the same native SDR packer
and pinned TIFF codec: straight alpha explicitly declared unassociated, standard
ICC tag 34675 (including synthesized sRGB for legacy color default), standard
XMP tag 700 for v2 provenance and a bounded legacy locator in ImageDescription.
Source-link opt-out writes neither locator. TIFF source links use a bounded
single-directory metadata reader and verify the existing saved project identity
on explicit open, just as PNG/EXR. TIFF supports sRGB, Display P3 and Rec.709;
linear/HDR or arbitrary ICC output combinations are refused.

Composition Properties → Color Management → Still format selects the actual
File → Export Current Frame format and depth; the same project default profile
is applied. Render Queue has independent per-job format and profile settings.
