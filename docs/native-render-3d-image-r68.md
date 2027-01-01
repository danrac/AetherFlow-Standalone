# Native Render 3D to Image

In a normal mixed Workflow, add **Render 3D to Image** from Outputs. Connect
the Geometry of an existing Object Layer, a supported native modeling /
Set Material branch rooted in that object, an exactly applied live
3D Output branch, or a native 3D Instance's Instances output. The result is
an actual transparent Image. Connect ordinary unary 2D Effects (for example
Blur) and the Viewer. The image is evaluated at the requested frame using
the source scene's authored camera, lights, renderer settings, native
transforms and procedural/keyframed animation. Other drawing layers do not
participate in this isolated subject pass; shared surrounding occlusion is
not a complete render-pass compositor.

On the connected Viewer, **Create live Image layer (hide 3D subject)**
creates one ordinary timeline-visible native 2D output in the same
composition. Its original subject remains editable and is explicitly hidden
to avoid drawing both. Other timeline layers remain unchanged. Changing
the upstream model, placement, material or 2D effect changes that live
Image. Detach removes the output and restores the subject's previous
visibility. Undo/Redo is one native document transaction.

Safety boundaries: one pass per source composition; default working color
and coverage; workflow extent and clock must match the source composition;
no composition-node override, active Motion Blur, unrelated 2D modifier
expansion or Solo switches, no separate Timeline matte on the subject.
The live output is a fixed full-frame 2D pass; author 2D effects upstream,
not on the carrier. Detach before retargeting or transforming its native
carrier. It is not a shader/material input or a workflow Object Layer source.
The existing isolated Shared 3D Scene node retains its legacy contract.
The new pass publishes explicitly at the Viewer, not through a recursive
Composition Input/Pre-comp cable. MCP does not yet expose this new node or
live publication action.
