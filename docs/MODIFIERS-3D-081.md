# 3D layer modifiers · 0.81

Enable the layer's **3D switch**, then add or edit modifiers in its Timeline/Properties stack. Array, Transform, Drift and Wiggle support X/Y/Z position and X/Y/Z rotation, uniform Scale and Opacity. The existing Rotation channel becomes Z rotation in 3D; its saved keys are unchanged. Z and X/Y rotation default to zero for older stacks. Their values and keys are exposed in the Timeline and Graph Editor like the other modifier channels.

**Per Instance** uses each copy's transformed source pivot. **Whole Group** uses the source layer's original world pivot. These are world-space post-transforms: changing stack order can change the result, though commuting operations can yield identical results. Array offsets are increments per copy; rotation is in degrees, distance in composition world/pixel units, drift distance/rotation per second, and wiggle frequency in Hz. Uniform scale compounds per array copy. Delay and seeded shuffle/noise retain deterministic arbitrary-frame evaluation.

Geometry remains in the native 3D group until rasterization, so copies participate in shared depth, existing material/lighting and supported shadow processing. Mesh normals use the modified basis. The source object's material/texture settings are shared. Selection outlines include copies; selecting a copy selects its source layer, whose gizmo edits the base object. Individual copies are not independent authored objects.

The same preparation serves CPU and GPU rendering. No second renderer or dependency is introduced. The authored document keeps one layer with its modifier stack; disposable world matrices and copies are never saved. Save/reopen, undo and modifier-channel editing use the existing command model. 2D stacks retain their previous behavior. Switching back to 2D retains the 3D controls/keys, which are inactive in 2D.

Limits: 16 modifiers per layer, 64 copies per array and 256 expanded layers per composition. Scale is uniform. Cameras, lights, track-matte relationships and Roto remain excluded; this does not introduce 3D object parenting or a modeling/deformation system. The existing native renderer's material, transparency and shadow limits still apply.

Example: `examples/modifier-stack-3d.json` shows a 4×3 cube array with Z spacing and per-instance three-axis wiggle. `examples/modifiers3d.rs` checks actual GPU use and CPU agreement at three frames; predeclared tolerances are ≤0.1% coverage mismatches, max shared-coverage channel error ≤0.002 and mean ≤0.00005. Standard tests independently construct equivalent objects, check XYZ pivots/order, persistence/undo, deterministic noise and old-stack defaults. Current results are in NEXT-VERSION-HANDOFF.md; physical UI and Windows checks are separate.

## 0.81.1 edge coverage correction

The original demo omitted `sceneSamples` and therefore rendered with antialiasing off. The updated demo uses Smooth · 4 samples. Adding the first modifier to a 3D layer, or enabling 3D on a layer with modifiers, selects this quality setting in the same undo transaction. Subsequent modifier parameter edits do not change quality. Existing saved projects retain their settings: select the composition and choose **3D antialiasing → Smooth · 4 samples** in Properties/Composition Settings. Coverage is computed per sample in both preview and export, rather than blurring the result. Four samples cost more rendering work and reduce, rather than eliminate, pixel stair-stepping at extreme magnification.

The same update fixes deletion with Smooth curved surfaces enabled (reported as Smooth UVs). Editor document replacement removes orphaned material bindings before source materialization/validation. Layer deletion no longer requires disabling smooth shading first. Unused project items can then be deleted normally; the existing protection against deleting an item still used by a composition remains. Undo restores the item/layer and original material settings.

## 0.81.2 viewport-resolution geometry

The composition's high-detail worker previously excluded native 3D and all modifiers, leaving a magnified composition-resolution image when zoomed. Both exclusions are removed. A disposable, composition-scoped projection preserves source camera dimensions, then applies viewport zoom and pan before native 3D rasterization. Lighting, world geometry and the render camera remain authored in the original coordinate system. The high-detail preview respects display pixel density and is bounded to the existing 2,073,600-pixel render budget by reducing detail density for oversized panels.

Zoom detail is asynchronous and revision/frame/view aware; the normal preview remains visible while detail is prepared. Compositions with spatial effects retain the existing detail-preview exclusion. Raster footage/textures remain limited by their source detail. Export stays at the selected composition resolution with the existing spatial antialiasing setting.

The regression compares a 2× viewport with an independently enlarged native scene, checks a panned crop, and requires detail within native-pixel blocks. The real GPU example writes a 1200×800 zoomed render and asserts GPU execution.
