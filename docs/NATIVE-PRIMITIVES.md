# Native 3D primitives — local 0.39.0

Layer → New 3D Cube / Sphere / Cylinder creates a project-owned mesh source and a 3D layer instance in the current composition. The source appears with the existing 3D icon in Project. Drag that item into another comp to instance it. Each instance has independent animated 3D transforms and material settings. Existing scene-light settings are preserved when adding a primitive.

Select its layer, then use Properties → Primitive Geometry to change the shape or sphere/cylinder segments. This edits the shared source: every instance updates. Use the existing X/Y/Z transforms, four-view selection/translation/rotation controls, camera, and Material & Scene Lighting controls. All creation and geometry edits use normal undoable document commands. Double-click/open the source in Item Viewer for a generated preview.

The geometry is stored as versioned parameters inside the `.afp` project, not a temporary OBJ or a hidden media file. Save/reopen, project collection and cache clearing do not discard it. The generator `examples/generate_native_primitives.py` creates the included `native-primitives.afp` through actual bridge commands. This reference scene uses no external assets.

## Contract and integration

`ProjectItem.primitive` contains `{version:1, kind: "cube"|"sphere"|"cylinder", segments:8..64}`. It is admitted only for `type:mesh`, with no media path and the required feature `native-primitives.v1`. Older apps refuse that feature. Imported OBJ sources retain their existing path/decoder behavior.

`primitives.rs` produces bounded indexed triangle geometry in local [-1,1] coordinates, with +Y up in mesh space. The existing scene adapter converts to composition world space (+Y down). It retains the established mesh-size convention: normalized radius × `min(layer.width,layer.height)*0.32`, then independent object scale, rotation and position. This is a composition-unit baseline, not a claim of real-world meters. Native creation places the pivot at comp center/Z=0 and uses a 15°/25° preview-friendly rotation.

Cube: 8 vertices/12 triangles. Sphere: latitude/longitude tessellation with unique poles and no duplicate seam vertices. Cylinder: side wall and closed cap fans. Generated meshes have a 16-entry cache keyed by authored geometry parameters; geometry remains reproducible after cache eviction. Vertex normals/UVs are not part of this baseline, so the existing flat-face shading remains visible on curved meshes.

`Command::AddPrimitive` (`op:addPrimitive`, `kind`) calls the same creation handler used by Layer menu actions. Capability `scene.primitive.create` describes parameters, units, side effects and undo. Shared-source geometry edits use the existing validated document replacement command. Schema coverage across the rest of the application remains incomplete.

`scene3d.rs` uses native or imported geometry in the same camera/depth/material evaluation. `media.rs` generates the Item Viewer raster without file access. Existing source icons, drag/drop, persistence and material inspector are reused.

## Validation and intentional limits

Tests check outward, nondegenerate triangles; closed manifold edges; finite bounds; segment rejection; real Item Viewer raster generation; undo/redo; save/reopen; cache clearing; and two overlapping cube renders that are unchanged when layer order is reversed. A Studio command test checks creation/selection of actual spatial instances. Tests do not establish native mouse acceptance.

The scene renderer is still CPU rasterization. Contiguous 3D groups share depth; a 2D layer splits those groups. Materials are the existing conventional diffuse/specular model. No GPU 3D speed claim, PBR texture inputs, shadows, environment reflections, smooth normals, extruded text, 3D hierarchy, or high-quality tracing is added here. These remain on the native 3D roadmap. This increment establishes native geometry authoring and scene integration, not completion of that roadmap.

Next: separate editor navigation/render cameras, then the shared structured GPU scene path and live text geometry. Native mouse/Windows/Linux acceptance is NOT RUN. Ordinary Metal regression validates preserved GPU compositor behavior; it is not a GPU primitive renderer test.

Commands: `python3 tools/validate.py`, `python3 tools/validate_gpu.py`, and `python3 tools/package_primitives_update.py`. Reports: `out/prototype/validate-primitives.log`, `gpu-primitives.log`, `primitives-update-validation.json`. No new runtime, model, native library or redistributed third-party code is required.
