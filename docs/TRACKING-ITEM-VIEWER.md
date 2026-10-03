# Tracking in the Item Viewer

In **Window → Tracking**, select a footage layer and choose **New tracker from selected footage**. When initialization completes, its source opens in the Item Viewer. For an existing tracker, choose it in the Tracking panel and click **Open in Item Viewer**.

The Tracking panel contains point settings, analysis range/direction, Stop and target/bake controls. The Item Viewer contains the source image, trajectories, feature/search rectangles and attachment handles. Drag the cyan feature box to change the tracked feature, its corner to resize, the gray corner to resize search, or the yellow handle to move attachment independently. A completed drag creates one correction/undo action. Arrow keys over the viewer nudge the feature. Scroll zoom and Space pan use the existing viewer navigation. Return to source leaves tracking mode; opening another item or layer also leaves it.

The bottom slider is explicitly **Composition frame**, synchronized with the main timeline. Decoding still maps that composition frame through the tracked layer's source timing; this is not a new source-clock interpretation. Analysis reads source imagery before effects and transforms. Unfinished or stale preview frames cannot be dragged. Scrubbing abandons an unfinished drag; existing saved corrections and samples remain document-owned.

The controls and viewer share one revision/frame-tagged draft, with committed state in the normal document. No extra tracker model, screenshot analysis or serialized viewer state is introduced. Existing tracking analysis, stale-worker rejection, correction and bake limits still apply; see TRACKING-KEYER.md. Roto editing remains a separate viewer mode. Native mouse/trackpad acceptance is not established by synthetic UI tests.
