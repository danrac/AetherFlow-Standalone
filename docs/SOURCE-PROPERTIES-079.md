# Solid and shape source properties · 0.79

Select the root solid or shape item in the **Project panel**. **Properties** shows its Width, Height, and Color immediately, even when it has no layers/instances. The Solid source / Shape source section is collapsible. These are shared source properties, not layer transforms.

The same section is available when selecting a layer that references the item. Changes update the Project thumbnail, Item Viewer, and linked composition instances. The existing Project item settings dialog uses the same validated source-edit helper.

Shape resizing scales source path points and Bézier handles by the width/height ratio. Instance paths still matching the previous source follow that change; explicitly customized instance paths are preserved. Layer transforms, animation, modifiers, and masks remain authored independently. Dimensions are 1–8192 pixels; the color control is labeled linear RGB. Changes use ordinary undo and project saving.

Regression coverage includes a selected root item with **no instances**, source geometry resizing, shared material lookup, preservation of an instance path override, save/reopen, invalid size rejection, and undo. Standard and GPU results are in NEXT-VERSION-HANDOFF.md. Physical UI and Windows checks remain separate.
