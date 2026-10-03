# Timeline selection and viewer time strips — 0.71

Click the colored layer bar on the right side of the timeline to select its layer. Shift-click extends selection. Bar clicks no longer seek the playhead; the top timeline ruler remains scrubbable. Dragging a bar or its trim edges retains the existing timing behavior.

Drag from empty time-area space to draw a layer-selection rectangle. Every intersecting visible bar is selected; Shift-drag adds to the existing selection. Keyframe-row Shift-marquee remains available, and graph editing is unchanged. Selection gestures do not create document-history entries or change timing.

The Node Canvas Viewer has a bottom time strip with a visible playhead, ticks and live click/drag scrubbing. Scrubbing stops its picture preview playback. Its range follows the active workflow. The Item Viewer’s source strip now uses the matching control, and the tracking Item Viewer uses the same presentation for composition time. Roto keeps its cache/correction marks and gains the same visible triangular playhead. Project Frames/Timecode preference is respected by the shared strips.

The cube switch is now next to visibility in the timeline Switches column, so a narrow layer/name split does not hide it. It enables live extrusion for text and 3D planes for other visual layers. Motion Blur retains its separate column.

Includes all 0.70 changes: selectable workflow connections, selection-aware Rectangle/Ellipse, reordered Text/Roto tools and the CEP-inspired Runtime Manager. The Runtime Manager was inspected in the native 0.70 app: summary tiles, search and component cards were visible without overlap; the remaining component actions can be scrolled into view.

Tests: timeline bar click and Shift-click, empty-space layer marquee, unchanged playhead/document, continuous viewer-strip drag, plus existing timing, tracking and node-canvas regressions. Build/GPU results are recorded in NEXT-VERSION-HANDOFF.md. Full user acceptance and Windows validation remain separate.

Exact checks: `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio` passed the 149 non-ignored studio tests before final full validation. Final checks use `python3 tools/validate.py` and `python3 tools/validate_gpu.py`; logs are `out/prototype/validate-timeline-viewers-final.log` and `out/prototype/gpu-timeline-viewers.log`. Source inventory and binary identity are recorded by the standard report.

## Native smoke check — 2026-09-14

0.71 launched after manual unlock. Clicking the Midnight background bar selected that layer and left the composition at frame 0. Cube switches were visible. Item strip click selected source frame 14; Node Canvas strip click selected workflow frame 59 independently while composition stayed at 0. Both bottom strips were visible. The default workflow was unconnected, so node image playback was not assessed. CUA drag gestures did not conclusively change the readout; continuous native dragging and marquee remain unconfirmed despite passing egui input regressions. No user project was saved or overwritten.

## User acceptance — 2026-09-14

The user confirmed that the last round of changes is verified. This supersedes the earlier pending interaction-acceptance notes; it does not establish Windows or universal production validation.
