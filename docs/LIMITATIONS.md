# Alpha limitations

- Native visual and gesture acceptance remains pending. Automated UI simulations do not establish production usability. Windows, notarization and installer delivery are not validated.
- Video output currently starts from 8-bit RGBA. ProRes support does not make the pipeline 10/12-bit or HDR. Even video dimensions are required.
- Weighted temporal curves are bounded by endpoint values, share easing across vector axes, and cannot overshoot.
- Image effect parameters are static, not keyframe tracks. Spatial effects are CPU-rendered; Blur is a separable box kernel. Noise/particle controls are an initial procedural implementation.
- Node Editor supports a serial effect chain per layer, without branches, cross-layer connections or arbitrary graph evaluation.
- 3D supports one camera per composition, bounded plane textures and the existing nearest-surface depth model for translucent intersections. No 3D parenting, camera viewport gizmos or full scene/material system.
- 3D and spatial effects use composition-resolution previews. The zoomed vector-detail pass is limited to supported 2D content.
- Paths are closed and static. Point insertion/deletion, open strokes and animated path geometry remain future work.
- Admission limits include 32 compositions, 256 assets, 256 layers per composition, 4,096 total keys, 16 effects per layer and 3,600 frames per export. Rendering has a 2,073,600-pixel composition budget. Consult current validators for all limits.
- Workspace packaging still depends on historical evidence; a clean-clone automated release pipeline remains to be built.

Report defects with a small reproducible project, steps, expected behavior, actual behavior and platform details. Do not attach private media or credentials.
