# Timeline layer keyboard controls · 0.76

Eight additional configurable commands bring the keyboard library to 56 entries.
Hover the Timeline and use these commands outside text editing:

| Action | macOS | Windows |
| --- | --- | --- |
| Select layer above / below | Command + Up / Down | Ctrl + Up / Down |
| Add adjacent layer to selection | Command + Shift + Up / Down | Ctrl + Shift + Up / Down |
| Move selected layers one stack level | Command + Option + Up / Down | Ctrl + Alt + Up / Down |
| Send selected layers to top / bottom | Command + Option + Shift + Up / Down | Ctrl + Alt + Shift + Up / Down |

Selection navigation follows the most recently selected layer. Shift adds layers and preserves the existing selection; reversing direction does not subtract selected layers. Without a selection, Down starts at the top and Up at the bottom. Selection stops at the edges without wrapping. Holding an arrow repeats the command.

Reordering preserves relative order of selected layers, uses normal undo, and leaves selection intact. At the stack boundary a no-op creates no history entry. Selection changes do not create document history. These commands apply only in the Timeline, not the Node Editor or viewers, and do not run while typing in a field.

Customize in Application Preferences → Keyboard Commands. Command/Ctrl bindings are accepted only for stack Up/Down arrows; native menu shortcuts remain reserved. Existing custom bindings remain saved. Plain arrows continue to nudge layer position; Shift arrows nudge by ten units.

Reference: [Adobe keyboard shortcuts](https://helpx.adobe.com/after-effects/desktop/get-started/keyboard-shortcuts/keyboard-shortcuts-reference.html). This increment implements layer selection and stacking shortcuts, not every Adobe panel command.

## Validation

Focused native event tests cover selection extension, boundaries, order preservation, undo, and Node Editor focus exclusion. Full-suite results are recorded in NEXT-VERSION-HANDOFF.md. Physical keyboard and Windows validation remain NOT RUN.
