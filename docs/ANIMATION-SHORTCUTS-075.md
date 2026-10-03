# Animation keyboard controls — 0.75

Preferences → Keyboard Commands now contains 48 configurable entries: the existing twelve tool/property commands and 36 timeline/animation commands. The twenty added entries in this increment include:

| Default | Action |
|---|---|
| Arrow keys | Nudge selected layers one unit |
| Shift+arrows | Nudge selected layers ten units |
| Option/Alt+Left or Right | Move selected keys one frame earlier/later |
| Option/Alt+Shift+Left or Right | Move selected keys ten frames earlier/later |
| Option+P/S/R/T/A on macOS | Toggle Position/Scale/Rotation/Opacity/Anchor keys |
| Alt+Shift+P/S/R/T/A on Windows | Same property-keyframe commands |
| Shift+F3 | Toggle Graph Editor |
| F2 | Deselect layers and keys |
| Shift+F2 | Deselect keys |

The implementation follows the supported subset of [Adobe's keyboard reference](https://helpx.adobe.com/my_en/after-effects/desktop/get-started/keyboard-shortcuts/keyboard-shortcuts-reference.html). Function keys may require Fn according to system keyboard settings. Native OS/layout acceptance and Windows are not claimed by automated tests.

Commands remain scoped to Timeline, Composition and Preview, with text fields and dialogs excluded. The old independent arrow handler was removed so Project/Effects/Node/source panels no longer accidentally nudge composition layers. Held arrow/PageUp/PageDown keys repeat movement commands, but not toggles. Commands are editable using the existing Shift/Alt binding parser and conflict checks.

Nudges use composition pixels for 2D layers, including conversion into parent space; selected children that already inherit movement from a selected parent are not moved twice. Native 3D layers use scene X/Y units, retaining the hidden 2D position. Legacy 3D coordinate wrappers require the existing 3D handles. This is not Adobe's magnification-dependent screen-pixel nudge or a camera-relative 3D nudge.

Property toggles preserve existing combined or separated 2D channels. Unanimated Position/Scale follow the combined-controls preference; native 3D uses all three spatial channels. If every targeted channel already has a key at the current time, the keys are removed; otherwise missing keys are added while existing values/tangents remain. Group edits are one undo transaction and preserve layer selection. Animated 3D anchors are not supported and are explicitly refused.

Selected-keyframe movement uses the same validated operation as dragging keys in the Timeline/Graph Editor. It preserves selection and rejects collisions or out-of-range moves; it does not duplicate layers or silently overwrite other keys. No selected keys means no edit.

Regression checks cover parsing/default uniqueness, time and source preservation, keyframe movement, layer nudging, 3D channel targeting, deselection, panel focus and undo. An additional recovery/template path now safely opens an empty composition, complementing the final-layer deletion fix.
