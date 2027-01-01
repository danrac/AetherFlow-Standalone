# Composition text keyboard editing

These routes apply only while the editable flat text source owns the Composition
editor (double-click a visible text layer or select **Edit in Composition** in
the Font panel). Ordinary fields elsewhere keep standard egui text behavior.
Extruded text still edits its content through the Font panel; this pass does not
introduce an inline extruded-text editor.

| Shortcut (Mac) | Action |
| --- | --- |
| Left / Right | Move one extended grapheme; if selected, collapse to its edge |
| Shift+Left / Right | Extend or shrink selection by a grapheme |
| Up / Down, with optional Shift | Move or select on the adjacent native shaped line, retaining preferred horizontal position |
| Command+Left / Right; Home / End | Start / end of current authored line |
| Command+Shift+Left / Right; Shift+Home / End | Select to line edge |
| Command+Up / Down, with optional Shift | Beginning / end of text |
| Control+Left / Right, with optional Shift | Word movement / selection (subject to system keybindings) |
| Option+Left / Right | Tighten / loosen by 1 source px at the caret's actual pair or across internal gaps of selected text |
| Option+Shift+Left / Right | Same with 10 px steps (Command+Option remains compatible) |
| Option+Up / Down | Decrease / increase source leading by 1 px |
| Option+Shift+Up / Down | Same with 10 px steps (Command+Option remains compatible) |
| Option+Comma / Period | Decrease / increase font size by 1 px |
| Option+Shift+Comma / Period | Same with 10 px steps (Command+Option remains compatible) |
| Backspace / Delete | Delete entire selected text or one extended grapheme |
| Command+A / C / X / V | Select all / copy / cut / paste through native edit widget |
| Command+Z / Command+Shift+Z | Undo / Redo edits made in the current inline text editing session |
| Escape / Control+Return | Finish the current text edit; Command+Return remains compatible. Escape while IME composing remains with IME. |
| Return | Insert a new line |

After Effects uses Option arrows for typography in its text context. Apple uses
Option+arrows for words in ordinary text fields, so AetherFlow deliberately
scopes this override to Composition text only and retains Command+Shift line
selection as requested. Option+Shift is deliberately ten-pixel coarse typography;
Control+Shift arrows retain word selection without overloading typography. Ordinary OS shortcuts for Control arrows can
still override the application; reassign those at system level if necessary.

Adobe reference: <https://helpx.adobe.com/after-effects/desktop/get-started/keyboard-shortcuts/keyboard-shortcuts-reference.html>.
Apple reference: <https://support.apple.com/en-us/102650>.

## Spacing model and limits

A collapsed caret adds a sparse, bounded relative shift (in ems) to an
independently shaped character gap. The existing SVG text shaper receives it
as a real relative x offset before outlining; both native rendered outlines
and caret geometry derive from that same layout. Other character gaps do not
change. For a partial selection, only internal gaps change. Select all and
Option+Left/Right edits the existing global Tracking property, preserving
manual pair adjustments. Pair steps use actual source pixels converted to em-relative storage at the current font size; earlier authored gaps scale with the font. Font size and leading remain source-wide, not rich-text styling of a character subset. Leading remains a source-wide baseline distance
(Auto becomes explicit on the first adjustment), not per-paragraph rich-text
styling. Gap and leading nudges are ordinary editable project-source changes,
not a text layer transform or a post-render effect.

The first gap model supports independently shaped left-to-right pairs only.
Ligature-interior, unsupported shaped clusters and whitespace-normalized
boundaries are refused with an explicit status instead of faking a global
tracking change. Existing whitespace/shaping, font, color and native outline
rendering are untouched for no-gap legacy projects. Gap offsets are retained
across unaffected prefix/suffix graphemes when text changes; pairs touching an
edited middle span are removed rather than becoming offsets on different text.
Sparse maps require `text-gap-adjustments.v1`; older readers refuse unknown
required features rather than silently changing a saved source.

## Review checklist

1. Create two lines, e.g. `AVX` and `ABCD`, with Arial at 100 px. Double-click
   the Composition text. Path remains editable and only the native text art
   should be visible.
2. Command+Left moves to the line's beginning, Shift+Right highlights one
   grapheme, Command+Shift+Right selects to the line edge; Shift+Up extends
   across the actual preceding visible line.
3. Command+Up, Right places the caret between A and V. Option+Right should
   increase only the A/V gap by 1 px at 100 px font size; Option+Shift+Right adds 10 px. V/X spacing and
   second-line spacing remain unchanged. Undo/Redo restores the exact edit.
   Select all and Option+Right to test global Tracking; Option+Down adds 1 px to leading and Option+Shift+Down adds 10 px. Option+Period increases the font by 1 px; Option+Shift+Period by 10 px; comma decreases it. Verify selection and layer placement do not change.
4. Use a combining-accent character and an emoji cluster. Shift+Right,
   Backspace and paste must not split the cluster. Use normal clipboard or IME
   input where available; timeline playhead, playback and layer transform must
   not trigger during text editing.
5. Save/reopen and verify the exact same native text appearance and pair
   settings. Escape or Control+Return ends editing without selecting/deselecting other objects. While typing, an internal focus fluctuation alone no longer exits text editing. Outside clicks deliberately finish the edit.
   Confirm ordinary property text fields and timeline shortcuts are unchanged.

Native tests cover authored shape positions, serialization and editable
project behavior. Live desktop input, OS-level IME and the full GPU suite are
separate acceptance gates.


## Font panel

The Font panel edits selected layer typography, not Source Text. Character
contains family/style, synthesis toggles, size, tracking, leading, fill and
stroke; Paragraph contains the three supported alignments. Character and
Paragraph are separated into compact bordered sections. Manually authored
line breaks remain supported; text box wrapping, indents and full paragraph
justification are not exposed because the current outline renderer does not
implement them. Font installation and font catalog refresh live under
Preferences > Appearance > Font Library.

Design reference: EffectCraft upstream Character/Paragraph text panels
(`crates/ui-egui/src/panels/text_panels.rs`, blob
`7fabcb3b79d51f65fc00803c8b8c1939f6871d60`), inspected as a layout reference only.
No external UI code, assets, font dependencies or unsupported layout
capabilities are imported.
