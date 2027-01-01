# Native Pre-compose: dialog and dependency qualification

Select adjacent 2D Normal-blend layers in the Timeline, then choose
**Layer → Pre-compose Selected Layers…** (Cmd+Shift+C) or the Timeline
context menu. The dialog proposes an unused name; edit it, optionally
check **Open resulting composition**, and press Enter/OK. Escape/Cancel
changes nothing.

The supported mode moves all attributes into a same-size native child
composition: original selected layer IDs, keyframes, masks, effects and
eligible local links remain editable. The child becomes a genuine Project
composition and inherits the parent composition's folder if there is one.
A single native document action creates the child and parent instance,
places it in the old stack position, and opens the child if requested.
Undo/Redo include the new instance, child and active composition together.

Scope and limits:

- Non-adjacent selections, 3D/non-Normal selected layers, crossed parenting
  and track-matte dependencies, and workflow-owned output layers remain
  refused. Other unresolved references must pass the normal document validator.
- An adjustment reads its already-composited lower layers. If an adjustment
  is selected, the entire lower stack must accompany it, even if some of
  those layers are hidden or overlap only part of its mask. Moving it alone
  into a transparent child would no longer adjust the parent backdrop.
- The first tier refuses existing Solo scope, active composition motion blur
  and an enabled composition node graph; regrouping these can change
  visibility, temporal sampling or graph ownership.
- Leave Attributes in parent is deliberately not offered yet. Native
  source-space dimensions, timeline evaluation, texture sampling, masks,
  effects and source/parent links need an independently proven parity tier.
  No controls pretend to implement it.
- The picker is a fixed revision draft. If the project changes externally
  before confirmation, it refuses and asks the artist to reopen the dialog.
- This is not unrestricted After Effects / EffectsCraft pre-compose parity.

Validation filters (actual Studio source):

- `precompose_dialog_enter_escape_name_open_result_and_single_undo`
- `precompose_stale_draft_and_unsafe_backdrop_are_refused`
- `named_single_precomp_preserves_partial_stack_pixels_and_source_ids`
- existing `precomposition_preserves_rendered_pixels_and_undo`
- existing `precompose_refuses_owned_timeline_layer_without_mutating_document`
- ignored GPU `precompose_native_gpu_preserves_adjustment_backdrop_and_reopen`
  verifies moving normal partial selection, an actual visible adjustment,
  refusal without lower backdrop, same-scene render parity, save/reopen,
  Undo/Redo; the combined masked-adjustment feature build additionally runs
  the same native proof with a real adjustment mask.
