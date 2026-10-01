# Current limitations — local build 1.02.33

The detailed list below began as an older alpha inventory and includes stale
statements. Use this current summary for the 1.02.33 test app; the
[implementation status](LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) and individual
feature specifications are authoritative where detail is needed.

- Release is local/test only: ad-hoc signature, no Developer ID/notarization,
  and the complete PKG/DMG install/upgrade experience is not accepted.
- Strict Clippy does not currently pass (`nonminimal_bool` in
  `src/workflows.rs:1907`). All-target Rust tests and formatting passed in the
  current local check. Current GPU parity/performance and native visual
  acceptance are NOT RUN.
- The connected-layer Position/Scale crash remains intermittent and unassigned
  to a cause. Current system crash logs do not show that interaction; capture a
  fresh macOS `.ips` or panic report from a reproduction.
- macOS plug-in sandboxing covers explicitly enrolled helpers only. Arbitrary
  third-party native workers and equivalent Windows/Linux enforcement are not
  established. The 1.02.33 local bundle manifest omitted Camera and Roto
  sandbox helpers.
- Camera tracking, Roto Brush, playback cadence, and the smart viewer still
  need live acceptance on representative footage and compositions. Passing
  automated UI tests alone does not establish artist acceptance.

## Historical alpha limitations (superseded)

- Native visual and gesture acceptance remains pending. Automated UI simulations do not establish production usability. Windows, notarization and installer delivery are not validated.
- Video output currently starts from 8-bit RGBA. ProRes support does not make the pipeline 10/12-bit or HDR. Even video dimensions are required.
- Weighted temporal curves are bounded by endpoint values, share easing across vector axes, and cannot overshoot.
- Creative effect parameters support native animation. Chroma/Luma Key have GPU processing; acceleration depends on stack eligibility, and other spatial effects can use CPU processing. Blur/feather are box-based filters. Noise/particle controls remain an initial procedural implementation.
- Composition graphs support Layer Source, Effect, Composite, Matte and Viewer/Output image connections, capped at 32 nodes and a 16,777,216 pixel-node working budget. No audio/control ports, graph groups, caching nodes or CEP project interchange yet. Sources flatten independently. Project/comp graph inputs create regular timeline instances; replacing an input leaves its previous instance available. Audio/control sockets are not implemented.
- 3D supports multiple cameras, live extruded text, native primitives, mesh textures, direct lights, bounded opaque hard shadows and diffuse environment lighting. The nearest-surface depth model still limits translucent intersections. General 3D hierarchy, bevels, PBR, reflections, soft shadows and tracing remain incomplete. Orthographic views currently display plane/bounds wireframes rather than shaded mesh geometry. Object and camera wireframes update while dragging; the rendered preview updates on release. Hover focus and independent navigation are available in all four views. Legacy 3D projects retain their old transform semantics until reconverted.
- 3D and spatial effects use composition-resolution previews. The zoomed vector-detail pass is limited to supported 2D content.
- Paths are closed and static. Point insertion/deletion, open strokes and animated path geometry remain future work.
- Admission limits include 32 compositions, 256 assets, 256 layers per composition, 16,384 total keys, 16 MiB per project document, 16 effects per layer and 3,600 frames per export. Rendering has a 2,073,600-pixel composition budget. Consult current validators for all limits.
- Workspace packaging still depends on historical evidence; a clean-clone automated release pipeline remains to be built.

Report defects with a small reproducible project, steps, expected behavior, actual behavior and platform details. Do not attach private media or credentials.

- Motion blur uses CPU temporal sampling and can substantially increase preview/render time. Five-point Curves uses straight segments; editable RGB channel curves and spline interpolation are still pending. Render Queue currently has one output module per job, fixed full resolution/frame rate, and no reusable settings templates.
