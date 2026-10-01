# Node navigation and Layer menu patch — 0.64.1

Space over Node Editor or Node Canvas Viewer belongs to local navigation and no longer toggles composition timeline playback. Timeline Space playback remains available. Node panels also no longer route the fallback arrow-key layer movement into the active composition.

The macOS Layer menu now has disabled Create, Edit and View section headings, separated visually. Existing command IDs and keyboard shortcuts are unchanged. Creation commands are together; split, shot detection, text editing, pre-compose, duplicate, reorder, delete and layer markers are under Edit; the existing toggles are under View.

Validation: the egui keyboard regression exercises both stopped and running timeline states over both node panels and the Timeline, and confirms Space remains down for navigation. Full validation results are recorded in `out/prototype/validate-node-navigation.log` and `out/prototype/gpu-node-navigation.log`. Native mouse/keyboard acceptance remains pending.

Inline expressions in numeric fields were requested next, but the spoken example was incomplete. This patch does not change expression authoring.
