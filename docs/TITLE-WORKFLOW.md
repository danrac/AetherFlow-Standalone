# Reusable live 3D title workflow

Generate the example with `sh tools/cargo.sh run --release --offline --locked --example live_text3d -- out/prototype/title-workflow`. This uses an installed font (optional second argument), never downloads or bundles a font. It produces `live-title.afp`, its outline assets, `live-title.png`, and `live-title.workflow.json`. Keep the generated directory together when moving the project.

Open **live-title.afp** with File → Open. The title remains editable: select its text layer, use the Font panel for content/font/fill, and Properties → Text Geometry for depth and side color. The saved outline permits rendering without the original font; changing typography requires an available font.

Open **Window → Node Editor** and select **Live 3D Title**. Its Composition Input is connected to Viewer and Render. Viewer → Preview output evaluates the current composition; Render → Add to render queue captures an output snapshot using existing queue defaults. Later composition edits update the live graph, but do not revise already queued snapshots.

To reuse the connections in another project, choose **Load preset…** and open **live-title.workflow.json**. A unique matching composition name relinks automatically; otherwise select Composition Input and choose the intended composition in its inspector. The preset contains graph settings and source slots, not title geometry, media, scripts, fonts or credentials. Open the AFP example when you want the complete editable title. This is a composition-reference workflow, not a structured 3D geometry graph or a new generated-title form.

## Validation

The generator requires actual GPU rendering and compares CPU/GPU pixels with the existing mesh tolerances. It checks both Viewer and Render against the normal composition, preset relinking, live propagation of an undoable extrusion-depth edit, undo restoration, save/reopen and cache clearing. It is included in the existing GPU validation suite. Native click/gesture acceptance remains NOT RUN. Follow the limits in [Live extruded text](LIVE-TEXT3D.md).
