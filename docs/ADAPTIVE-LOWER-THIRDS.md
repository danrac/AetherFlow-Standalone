# Adaptive lower-thirds: native preparation and local vision

Version 1.1.0 adds [local vision review and bounded mask correction](LOCAL-VISION-REVIEW.md).
The original preparation profile below remains available as geometry-only version
1.0.0. Current qualification and desktop acceptance are tracked in the progress document.

## Original geometry preparation milestone

This Phase 5 development slice prepares three name/title variations using the
actual live-session capability queue, private scratch journal and explicit host
approval. It reuses the existing local Qwen provider, text outline/fork operation,
mask animation helpers, native GPU preview and transaction history. It does not
complete model-driven visual inspection or the full Phase 5 production acceptance.
See progress and qualification (internal report not distributed). Earlier Qwen profiles
invented mask references and repeated inspections. The
final scoped-reference profile passes the bounded masked-template fixture with
actual local inference and GPU previews. General production, vision and desktop
acceptance remain open; the package remains experimental.

## Use the experimental production agent

In the Agent Manager/node selector choose **Adaptive Lower-third Production (Geometry only)** for this legacy flow;
choose version 1.1.0 for the vision/correction flow in the linked guide.
Connect a Resource Reference bound to the template composition. Supply exactly
three name/title pairs in the task, including the difficult long name if desired.
Approve text-asset writes for this run. The agent inspects the composition and
layers to choose roles and a fully revealed reference frame, then invokes
`production.lowerThird`. Bindings are supplied from inspection, not hard-coded
composition IDs or a template name. Ambiguous roles require clarification.

The registered tool accepts `{binding, variations}`. Binding contains
`compositionId`, `nameLayerId`, `titleLayerId`, `backgroundLayerId`, `masks` (each
with `layerId`/`maskId`) and integer `frame`. Variations is exactly three objects
with `name`/`title`, each at most 1 KiB. A scoped production grant, composition
creation and a canonical host-owned asset root are mandatory; Markdown cannot
supply the filesystem path or approve edits. Discovery narrows the binding schema
to actual text/background IDs and mask owner/ID pairs in granted templates at the
live revision. Rust independently checks every call, including duplicate coupling.

The native utility creates fresh composition/layer IDs, shares existing assets,
then uses existing text-content commands to fork the six text instances. It
measures the portable outlined glyphs, computes the horizontal extent from both
text roles and preserves the original right padding and left positions. It
adapts the plate and explicitly coupled masks, including flattened Bezier mask
path keys. Bezier anchor/handle triples translate together rather than uniformly
scaling corner radii. Font family, file, weight, style, size, spacing, stroke and
color remain unchanged. Authored layer transforms, position/opacity curves,
expressions, key times/interpolation/tangents and graphic height remain intact.
Natural glyph ink heights can vary with text; this slice does not redesign
vertical typography or infer baseline/line-layout constraints absent from the
native template data.

One successful batch contributes twelve semantic commands: three shared
`duplicateComposition` operations, six existing `setTextContent` operations and
three `fitLowerThird` operations. No document replacement is exposed to the model.
Native single-composition UI duplication also uses the shared operation where
ownership remapping is supported; other existing authoring paths are preserved.

The result carries the three composition IDs and exact prepared name/title
labels. The runtime requires inspection of every created variation in the latest
scratch generation before it can finish. In Native Application Tools, choose
**Variation 1/2/3** to inspect native GPU scratch previews at entrance, hold and
exit frames. Approval commits the exact batch once with one undo action. The
Agent node returns all three validated references in structured Data, using the
first generated composition for its primary CompositionRef. Outputs still expire
on session/revision changes and cannot trigger execution during graph reevaluation.

## Supported geometry and explicit refusals

The initial profile covers directly editable two-dimensional text and a single
solid/inline-shape plate enclosing both text roles at the reference frame:

- Fixed-width rectangles and inline polygon/Bezier shape paths.
- Authored scale animation and native scalar-expression-driven scale.
- Explicitly bound native masks and topology-preserving animated Bezier mask paths.
- Existing two-dimensional parent links and internal track-matte remapping during
  generic duplication. Production layouts with track mattes, effects, modifiers,
  vector-source paths, timing overrides, motion blur or 3D remain outside this
  preparation profile and require further qualification.

At most 32 layers, eight coupled masks and 240 authored frames are evaluated.
Every enabled mask must be inspected and explicitly bound; masks on unrelated
artwork require another layout adapter. Unknown ownership references in extension
metadata are refused rather than copied with stale IDs. Project workflow
references and shared text metadata retain their original scope; the operation
never copies a second authoritative project state.

The validator checks unmasked outline/source geometry at each authored frame,
composition/background containment, newly introduced AABB intersections with
other artwork, typography and unchanged transform/animation parameters. It
reports `DESIGN_CONFLICT` if text or required padding cannot fit the canvas or
would introduce a detected overlap. It never solves overflow by reducing font
size. Existing entrance clipping is reported separately; native geometric checks
are not visible-pixel, contour-interior, effect-bound or vision-model validation.
Unusual silhouettes and design relationships still require preview inspection.

Creation and text writes are separate permissions. Portable outline files are
retained for redo/save, even if a proposal is discarded; they are not document-
undoable. A production-authorized grant permits at most eighteen text preparations
(three six-text attempts) to allow bounded recovery; ordinary text grants retain
their existing eight-preparation limit. Only one successful production batch may
exist in a scratch journal, and the existing 64-command cap still applies.

## Measurements and visual acceptance

`text.bounds` reports stroke-inclusive portable outline geometry in source and
composition coordinates at a requested frame. It reads actual bounded outline
bytes and uses native transform/parent evaluators; character-count estimates
are not used. The report explicitly excludes masks/effects and pixel occlusion.
`layer.inspect` now exposes visibility, effective color/size, transforms, tracks,
expressions, parenting, mattes and effects for role/dependency analysis.

An installed LLaVA manifest was found in the local Ollama model library. This
establishes file presence only: there is no qualified native vision-tool adapter
in this slice. Qwen is text-only and must not claim it inspected rendered images.
Native GPU previews and the human approval path remain available. The remaining
Phase 5 work includes qualified vision invocation over scratch frames, iterative
visual correction, broader template/layout adapters, native desktop acceptance
and the full reviewed production test. A geometric or GPU render pass alone does
not close those acceptance requirements.
