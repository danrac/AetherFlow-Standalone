# Native Geometry viewer time
The selected Geometry result keeps its own viewer clock; the composition
Timeline playhead, graph, layer ownership, and authored camera are never
changed. A selected live 3D Output or a bound Object Layer uses that
real owner's composition rate and duration (including fractional FPS).
A native local-geometry intermediate uses the workflow's clock. Native
Motion inputs author instance transforms on Object Layers, not generic
Geometry sockets; previewing a detached mesh intermediate does not imply
it carries a Layer transform.

When native tracks, procedural Motion, timing, parent transforms, animated
geometry sources, or time-sensitive shader dependencies are present, the
shared transport shows first/previous/play/next/last, exact clock/range,
and scrubbing. The selected layer's original trim/source timing is preserved.
The independent inspection camera fits the first active frame and stays
fixed over playback so moving geometry visibly changes position. Orbit,
zoom and inspection light remain nondestructive.

Playback paces requests: one precise native frame finishes before selecting
the newest requested clock sample. During playback a prior completed
frame may remain visible but is explicitly labelled with its actual frame
while the new sample is being rendered. Scrub, stopped seeks, scope and
revision changes never silently label the old texture as current.
Static native geometry retains the existing static orbit view.
