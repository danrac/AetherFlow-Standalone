# Project material browser and shared surfaces

The Shaders dock has a Materials browser. A named library asset is an editable shader shared by every object or text region that references it. The existing named-material extension is the source of truth; there is no second copied shader library. Graph-backed assets retain the original graph link. A local layer surface can be promoted by assignment from the browser.

* Select 3D mesh or extruded-text instances, then open a material row's context menu to Assign Material or Remove Material (all faces). A single text region can be assigned/removed from Properties > Assigned Material.
* Drag a material row onto an object in the 3D camera/editor or orthographic viewport: the normal viewport selection hit test resolves the target on release. Current 3D selection uses projected object cages; it is not an exact triangle/depth/alpha picker for overlapping silhouettes.
* New Material creates a real named project shader. Edit it in Material Attributes, or follow the source link for graph-backed shaders.
* Remove Material changes the chosen instance/region to the protected neutral Default Matte without destroying the shared asset. Delete Material is a separate confirmed project-wide operation; every reference in all compositions is replaced with that same default in one edit. Cancel is the initial dialog focus. Enter activates the focused action and Escape cancels. An opening Enter or held repeat must never delete. Underlying graph nodes stay in place if a linked library asset is deleted.

## Document contract
`project-materials.v1` gates the optional `Layer.material` instance binding for mesh sources. Existing `Extrusion.materials` region references use the same named resource library (`org.aetherflow.text-materials`). `aetherflow.default-matte` is the reserved built-in resource, a resolved conventional neutral gray diffuse shader, roughness 1, specular 0. It cannot be authored, edited or removed as a library item. The feature flag makes it resolvable after reopening; old unassigned documents retain their original surface inheritance. Per-instance geometry normal choices are retained.

The operation uses a validated document transaction, including all nested composition layers. Undo/Redo restores resource identity and bindings, not merely rendered pixels. Existing per-layer illumination and geometry normal controls remain editable; shared optical properties must be edited through the shared asset rather than an ineffective duplicate instance copy. Texture map eligibility follows existing native renderer contracts; incompatible text-region displacement is rejected.

## Validation
- CPU three-object assignment/remove/delete/default, undo/redo and document roundtrip fixture (`shared_material_remove_delete_default_undo_redo_roundtrip`).
- Actual native Studio egui modal keyboard and text-region tests.
- GPU `shared_material_native_pixels_and_editable_save`: identical scene framing/geometry, compare per-object pixels, alpha, and reopened bytes.
- Narrow/wide material layout and actual GUI visual inspection remain required before calling the layout visually qualified. No claim of a released build is made in this contract.

The isolated shared-material native GPU fixture passed: project-wide deletion
changed 2,269 and 2,209 pixels on the two assigned objects respectively, and
zero pixels on the unaffected third object. Removing a single assignment
left the other object unchanged. Alpha and reopened-render bytes matched.
The real native sphere-preview and linked shader-map regression passed as
well. The CPU browser fixture exercised actual right-click Assign and
primary row-to-orthographic-view drag, plus narrow/wide layouts. A live GUI
screenshot remains distinct from these headless UI and GPU scene proofs.
