# Node library and Composition Input

Use a bound **Composition Input → Layers** socket as the destination for a
visual branch. A successful connection owns one destination timeline row. A bound Composition Input uses the same composition settings as the Project inspector.
Composite and time-sequencing nodes produce a single visual branch, so their
internal layers stay inside that branch. To get separate rows in the destination,
connect each source to a separate Layers socket.

| Node family | Composition Input compatibility |
| --- | --- |
| Object | Visual project items, including editable text, and whole compositions. Select a composition in the Object inspector, then choose an independent 2D layer by name, or keep Entire composition. |
| Text Input | Choose an existing editable text source or use Create Text. Text Properties updates the shared source as you make valid edits. Other instances of that source see the change. |
| Layer Transform | Insert after a directly bound Object, Text Input, Composition Input, or generated image. Outputs an independent 2D layer with offset, anchor, scale, rotation, and opacity adjustments. |
| Composite, Matte, Composition, Layer Stack | Completed visual branches feed a Layers socket. The legacy Layer Stack remains loadable. Pre-comp is the library entry for an ordered stack of directly bound layers. |
| Pre-comp | Accepts direct visual Object, Text Input, Composition Input, and generated image sources. Its output is a nested Layer. Processed branches still need to be assembled into a bound composition first. |
| Picture Sequence and Sequencer | Their Layer outputs can feed Composition Input. Picture Sequence takes direct visual sources with explicit timing; Sequencer takes Composition Input sources with per-slot offsets and source durations. |
| Effects | Image effects require a connected visual branch and the applicable runtime or GPU package. Voronoi Noise, Gradient, and Turbulence Noise also accept an empty input and use a composition-sized solid as their source. |
| Image/HDRI Generator | Select an existing completed version first. Its Image output can feed a composition directly. |
| Mesh Material / Shared 3D Scene | Route rendered Image output through the composition bridge. Geometry, Material, and Texture Maps data ports have specialized consumers. |
| Caption nodes, Audio Output, Viewer, Render, 3D Output | Captions use Publish Captions, audio has its own route, and output nodes are sinks. These are not interchangeable with visual layer sources. |

Example: **Text Input → Layer Transform → Composition Input / Layers**.
For a procedural backdrop, connect **Voronoi Noise → a second Layers socket**,
or combine both branches in **Composite** and connect that output to one socket.

Object's layer picker uses a stable layer ID. The workflow compiler copies the
selected layer into its generated branch while preserving its asset reference and
layer properties. Source-layer changes are picked up when the bridge is rebuilt.
Dependent layers such as parented, track-matted, camera, light, or 3D layers
should be represented by the whole source composition. With an animated source,
track values can override static placement values on the same property.

Next work is a common layer-branch representation so transformations can wrap
arbitrary processed outputs and stacks without duplicating route-specific logic.
A separate Text Properties node would need per-branch text source overrides.
A Text Animator node would additionally need glyph grouping, range selectors,
and animated glyph geometry on the renderer. Text Properties currently lives
in the inspector.
