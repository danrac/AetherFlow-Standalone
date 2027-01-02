# Review 92 — native spatial blueprint and fast structural edits

A blueprint is a read-only, revision-scoped native CPU survey rather than a screenshot or render. It makes the design loop inexpensive when the task is about geometry, position, scale, layout and approximate clearances rather than final light or material appearance.

Use `composition.inspect` with the composition ID, `stateOnly: true`, and `spatialBlueprint`:

```json
{
  "compositionId": "the-authorized-composition-id",
  "stateOnly": true,
  "spatialBlueprint": {
    "frame": 0,
    "plane": "xz",
    "limit": 16
  }
}
```

The response reports native layer and per-occurrence identities, editable parent/source links, evaluated pose, world pivot, cage bounds and footprint, and approximate camera projected bounds where qualified. It can page a large authored scene, restrict rows to known layer IDs or native world bounds, and explicitly label unresolved geometry. It neither evaluates texture/lighting imagery nor grants additional scope.

To inspect a candidate move without making a change, include `proposedMove` with exact `layerIds`, a `worldDelta` in native scene coordinates, optionally known `obstacleLayerIds`, and a nonnegative `clearance`. The resulting broad-phase cage overlap/distance survey is not exact polygon intersection, occlusion, line-of-sight, light, parenting simulation or a guarantee of placement clearance. Unsupported geometry and incomplete survey coverage remain explicitly unresolved; an instance occurrence ID is not an editable native layer ID.

For an authored structural change, prepare a native typed `creative.edit` operation using the actual layer ID. Inspect the pending preview's own blueprint at the same base revision and preview identity; after a valid explicit `commitQuick`, inspect the new revision. The existing native quick structural certificate remains restricted to qualifying existing-object/static material/light operations; it is not ordinary visual approval, cannot waive an owner vision requirement, and will refuse stale/different scope. A valid structural commit may complete synchronously before the Viewer finishes displaying its next frame. Use cheap blueprint/layout or an explicitly selected fastReview sample for look development; request exact PNG/Viewer evidence when appearance or ordinary/region-only visual approval is needed. No full beauty rerender is required merely to certify an eligible structural edit, but neither blueprint nor lossy JPEG can certify beauty pixels, continuous motion, or an ordinary commit.

## Selection-aware assistant prompts

When a prompt is sent from Studio, the assistant receives the actual authorized selection snapshot captured with the prompt's project session, composition, revision and frame, independently of the artist's words. One selected object is a useful grounding for “this object”; none, multiple selections, instance controllers or unresolved IDs are explicitly distinguished rather than guessed. The delivered prompt retains the captured target if the user changes selection while it is queued and reports that the live selection changed. Current context queries filter live selection through the existing connection's composition/item scope. A selection is context, not authorization to change another composition, a newly selected object or an ineligible occurrence. Native revision and operation guards continue to apply to every edit.
