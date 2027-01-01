# Reference-driven creative harness — model-neutral, version 1

**Purpose:** make a capable connected model faster at translating a visual reference and brief into original, editable, native AetherFlow work. This is a decision framework, not a preset, task dropdown, style template, automatic commitment, or separate model. Quinn, an external MCP client and any other authorized reasoner share the same knowledge and native capability discovery surface. Start with the actual requested result, not with this checklist. Omit irrelevant stages.

## Discover and establish scope

1. Ask `aetherflow.session` and `aetherflow.capabilities` for current scope, revision, IDs, grants and contracts. Inspect the target composition/project/assets; determine whether the request is a new scene, a repair or a reference comparison. In Studio, the host exposes its own authorized context to the local reasoner. Never invent IDs, schema fields, installed effects, models or GPU support.
2. If useful, retrieve the compact practice cards from `design.library`, kind `reference3d`. The built-in notes supply *guidance*, not permission, plans or commands. Query 1–4 cards at a time to avoid burdening small local models. Empty query + limit 8 gets the whole library. Existing `principles`, `editorial`, `references` continue unchanged.
3. Inspect only the authorized reference image: `design.library(kind=references)` then `design.referenceImage` when available and appropriate, or a user-supplied image with its approved context. A local text-only model lacking qualified vision may reason from host-provided pixel statistics/advisory observations, not pretend it saw the image. Reference rights, provenance and digest must remain separate from host grants.
4. Use the latest direct user correction and explicitly protected content first. Prior examples and project recipes are evidence only. Ask a question only if a consequential ambiguity blocks progress; otherwise choose a reversible default and record the assumption.

### Retrieval over MCP (valid envelope shape)

Initialize, send `notifications/initialized`, list tools, then call session/capabilities. The placeholders below are *strings/integers to replace from actual responses*, not literal IDs to submit.

```json
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"design.library","arguments":{"sessionId":1,"expectedRevision":0,"arguments":{"kind":"reference3d","query":"reference geometry material lighting","limit":3}}}}
```

Use returned current session/revision instead of example numbers; include current previewId where a tool operates on a scratch. The new library kind requires a rebuilt candidate; signed R53 rejects it as expected. The existing native capabilities are checked via actual R53 headless MCP. This knowledge change does not enlarge any grants.

## 1 — Decompose the reference, establish look targets

Make a short design brief based on **observation versus inference**.

| Observed feature | Ask what it contributes | Native acceptance example |
| --- | --- | --- |
| Composition, framing and perspective | focal point; eye line, image hierarchy, scale, negative space, camera angle, silhouette | matched hero-frame framing; intentional foreground/background relationships |
| Material scale and variation | smooth areas vs localized granular areas, directional cleavage, worn edges, corrosion, texture scale | actual close-up at final pixel density; variation belongs to specific objects |
| Light and value | key/fill ratio, cast-shadow direction/width, shadow softness, selected reflected glints, dark vs lit values | fixed-camera light test and matched reference crop; no baked shadow in albedo |
| Geometry | thickness, edge bevel, recession, breakage, facets, occlusion, counter topology | actual native mesh/source; silhouette, lighting or reflection responds to geometry toggle |
| Typography and motion | type hierarchy, read order, legibility, depth, reveal/hold/timing | native font IDs, editable text, real glyph bounds, exact sampled frames |

Keep 3–6 observable criteria. Example (not a preset): “main title fills central negative space, stone face has irregular quiet/gritty areas, lateral grazing light reveals one sloped face, crack center dark with single face-side gradient, main title remains legible.” For a smooth polished product, replace the fracture criterion with mirror reflection and surface quality. Do not use stone/Voronoi simply because this guide mentions them.

Create one hero-frame composition or use a disposable authorized copy. Record actual composition aspect, rational fps/duration, frame index, camera, render profile and color space. Do not optimize a full wall or motion sequence until the hero look is credible.

## 2 — Choose geometry, projection and native authoring

A composition may combine real 3D, flat graphic elements, projected textures and media cards. Choose per element:

- Real 3D when silhouette, thickness, camera motion, self-occlusion, shadow or reflection must change. Use editable `object3d`, profile/extrude/Sweep/Revolve, actual 3D curve guide, or live text extrusion. Discover actual operation schemas once per phase, e.g. `creative.operations(kinds=["object3d","camera","light","batch"])`. Use exact source asset ID; inspect dimensions, not guessed size ratios. No 2D stand-ins for requested physical geometry.
- Native bevel, rounded edge and selected localized modifier for physical edge behavior. For genuine recess or chipped facet, choose a supported stone modeling operation (`attachStoneGraph`, `editStoneModifiers`, `editRoundedEdgeRelief`) only if its certified source geometry/grants apply. Source and layer IDs are different; fork with fresh asset ID rather than changing all instances. Preserve original transforms and attached Modeling graph; no arbitrary Boolean pocket claims.
- **Read the actual morphology before selecting a fracture modifier.** A long narrow fissure is a negative groove between adjacent faces. A chip removes a localized corner or margin; a facet is an oriented attached cut face. A sheared/exfoliated layered stone can instead have broad planar terraces, one side/step below another with a sharp broken ledge catching grazing light. It is not a symmetric recessed V/U canyon in an otherwise continuous face. For terrace work, prototype a few connected broad asymmetric planes and a ledge; inspect the cross-section, profile silhouette, connected faces and actual grazing highlights. Use only supported certified native geometry or clearly report missing modeling capability. The visual reference and latest artist correction decide which morphology is appropriate, not a name such as "crack".
- Fine texture, tangent Normal and roughness are for small-scale surface appearance; physical Height only on compatible certified native mesh with bounded displacement. Keep macro fracture geometry and micrograin separate; source-specific guard refusal is informative, not permission to weaken geometry or graph limits.
- Flat 2D and projection are legitimate for graphic/title overlays or distant media if they satisfy requested dimensionality. Explain if a supported approximation cannot deliver a required physical interaction.

Inspect actual model source and graph linkage. Maintain editable native controls and keep hidden source assets for history, not just a baked raster.

## 3 — Develop materials without blanket texture

Use independent channels, then test under fixed light:

| Channel | Definition / intent | Avoid |
| --- | --- | --- |
| Albedo | diffuse material pigment/reflectance, opaque when required by triplanar | shadow bars, specular glints, directional illumination, painted physical depth |
| Normal | tangent-space micro-orientation from approved normal data/native Texture Maps branch | scalar noise pretending to be a normal; painted shadow-derived normal as physical truth |
| Roughness | spread/strength character of reflected lobe under same material light | treating roughness as color correction or assuming a white mask proves a glint |
| Metallic / IOR | physically motivated response, independently authored where supported | emission or arbitrary spec intensity to counterfeit a grazing highlight |
| Occlusion | localized small-scale visibility only where appropriate | using it as broad cast light pattern |
| Height | actual native geometry displacement under certified bounds | deriving macro fracture or false relief from a diffuse photo; double-counting Normal/Height |

If procedural maps look uniform, don't paint the whole surface with the same granite noise and don't replace all grain with cloudy smooth patches. Separate regional coverage from scale: localized grit, quieter mineral planes, directional or cross-grain details, distinct physical chips and subtle pigment. Choose a different relevant pattern or independently generated map per comparable object; retain accurate material family. For example repeated masonry needs physical dimensions/IDs per stone, not one UV tile reused everywhere. Clone shared graph before modifying a single Albedo source; preserve exact current Normal/Roughness/Height, other graph channels, projection and geometry unless deliberately tested. Check neutral reflectance against target *before* tint calibration; base-color and graph multipliers can otherwise darken twice.

### Local material generation

Use an explicitly approved installed local generation workflow (native generation node/Runtime Manager, or already authorized local model workflow). Model/revision, seed, prompt, conditioning image identity, actual dimensions, inference status and raw output hash are required. An enrolled model file or reported job does not prove generated output. Avoid baked light/shadow/glints, dramatic relief shadows, frames, mortar seams, watermarks and shiny highlights. When editing a reference, use the allowed quiet diffuse face as texture conditioning rather than copying its cinematic shadows. If edit mode repeats broad cleavage across maps, generate independent text-only candidates in the same characterized mineral family. Inspect them, reject artificial patterns and shadowed edges; crop a continuous quiet face at genuine native source resolution (no upscaling claim), apply only necessary uniform color correction, preserve raw. Each physical block gets its own mapped asset and provenance. These are candidate Albedo sources, not measured scan PBR or guaranteed exact scene appearance.

R53 headless MCP can consume approved existing assets and native graph operations, but **no arbitrary provider inference, filesystem import, shell/Python or network authority is exposed by the observed MCP tool catalog**. The documented host environment `AETHERFLOW_MCP_ASSETS` enrolls approved assets at host launch; no model may invent file paths or grants. When no authorized generation mechanism is available, use approved image assets or supported procedural alternatives and clearly report the limit. Do not silently use cloud generation; honor the established local workflow.

## 4 — Layer masks, wear and seam geometry

Only when the reference calls for weathering, cracks or spatial variation, build mask-driven coverage. Conceptual design (not exact universal parameters):

```
independent base albedo × localized pigment/wear modulation
                   └ selective coverage (irregular patch mask)
roughness          ← independent controlled response
normal             ← separately authored microorientation; preserve accepted branch
height/mesh         ← actual bounded relief/fissure geometry; preserve accepted branch

Cross-section through a dark crack and face lip:
left face interior  ← monotonic falloff from brighter face edge
                      bright face edge | BLACK CENTER | bright face edge
                                          monotonic decline → right face interior
```

Keep groove color coverage separate from face-edge highlight coverage; a black mask center may render gray because of real light paths and finite pixel footprint. Face highlight should taper **once**, not black → bright → near-dark band → bright interior; no inner glow, no extra crest or normal band unless explicitly desired and verified. Do not blanket all faces with a rigid Voronoi network. Use local patch coverage, vary seed and scale among relevant elements, leave quieter stones alone. Voronoi is appropriate only for a reference with cell-like cracking; real long branching faults or sliced facet shapes may need native physical groove/facet geometry instead.

Inspect the actual grayscale mask at native dimensions, then same-light crop of the rendered shape. Use independent control branches so a change in groove width does not alter already approved face gradient, geometry, Normal or roughness. Establish observed value/contrast of the dark line in the actual render, not just a black mask.

**R53 native API boundary:** `graphMaterial` supports approved asset/composition/procedural pattern leaves, layered RGB Levels, Luma-mask Mix, Multiply, separately derived numeric Texture Maps and the typed six channels. Scalar patterns cannot be encoded tangent Normal, opaque Albedo is required for triplanar, and nonzero displacement requires certified compatible geometry. Exported Voronoi pattern schema has only scale/evolution/seed/jitter. The more advanced native Voronoi edge-distance/warp, legacy Curves remap and exact face-gradient recipe were made through qualified native graph state, not an advertised rich direct graphMaterial schema. Only invert is exposed as channel effect in this schema. Do not invent extra pattern fields, arbitrary graph node IDs, a Curves parameter block, or unsupported graph-edit capability. Discover effects/available graph editor, use only host-authorized native graph workflow, or provide a simpler already-supported approximation with caveat. Actual graph/node limits remain authoritative. This distinction prevents the model from losing time in validator retries.

## 5 — Camera, lighting, type and motion

Establish camera pose/focal length/view angle/roll/framing, then light placement and cast shadows. Match direction, width, relative value and softness with few motivated native lights. Match actual source palette and color space; inspect black/bright regions and text counter legibility. Native spot barn doors and receiver light linking are options, not default. Inspect actual layer IDs/settings before changing. Unlinked objects, casters and receiver linkage have distinct semantics; avoid assuming links change all transport.

For typography, discover fonts, maintain editable native text, inspect real glyph bounds and use native `textExtrusion` where dimensional. Preserve outer contours/counters; test relief and bevel under grazing light. Camera and light are independent of material. Render still hero first, then author only relevant motion (native camera/transform/track operations), evaluate start/settle/hold and representative in-between extremes. A fixed frame is not an animation certification.

## 6 — Build–preview–inspect–repair loop

A bounded phase is useful only if it produces new information:

1. **Baseline:** exact native project, current revision, hero frame/crop, camera/light/material/render settings, active profile/effect features, actual rendered PNG or lossless linear evidence. Store the comparison before modification.
2. **Edit:** discover just needed native operation kinds and valid schemas; use scoped `creative.edit` batch with at most the active budget (R53 defaults 1–32 operations per batch, 64 commands per journal). Later operations may refer to earlier actual authored IDs; no nested batch. Native validators remain canonical.
3. **Inspect:** current scratch previewId/revision; actual object/source IDs, transforms, material graph channels, and diagnostics. A valid document is not a visually credible design.
4. **Render:** actual native GPU frame(s) or contact sheet. `design.review` is advisory vision; `aetherflow.render` + `aetherflow.renderJob` supply actual images through MCP; `design.diagnostics` is measured geometry/timing/document evidence. Use low-cost native representative previews for iteration, actual Final at target density before acceptance. Use the new preview identity every time; mutations invalidate older image/diagnostic evidence.
5. **Compare:** same frame, crop, camera, light, resolution, exposure, color pipeline. Show control vs change and reference at matched bounds. State what improved and what did not. Inspect the actual image, not only statistics; a side-by-side is not proof if parameters differ invisibly.
6. **Repair:** fix one demonstrated issue; preserve accepted prior branch and avoid changing geometry, lighting, exposure, material maps and render quality simultaneously. If no improvement over two bounded targeted tries, re-evaluate hypothesis and choose a new diagnostic or reversible fallback rather than repeating prompts.

### Distinguish art problems from render problems

| Symptom | First narrowly controlled test | Do not conclude |
| --- | --- | --- |
| Uniform/smooth material | same geometry/light, compare actual source map or coverage-only vs prior | more Height always cures it |
| Wrong local glint | fixed camera/light, actual grayscale mask, roughness-only vs Albedo-only vs geometry-only | white mask = real highlight, or emission is correct |
| Crack center too light | compare color mask/profile and actual rendered seam; check pixel density then isolated light/transport controls | black color input necessarily renders black |
| Serif stair steps | matched native higher-density projection or supported AA control with same FOV | upscale is true UHD; all defects are aliasing |
| Bright specks/shadow blotches | direct and indirect transport controls at same image; GI-on/off or mapped-secondary changes only when supported; compare linear values and temporal evidence | all dots are texture or all dots are GI; clamp/blur is physically correct |
| Full-size timeout | record failure; render native density crop or bounded native tiles if an existing host path is supported, verify overlap/halo and disclose tiled diagnostic | full UHD Final succeeded or tile render is byte-equivalent when not proved |

A qualified renderer investigation uses isolated fixtures, independent reference math, native production dispatch, control comparisons, exact defaults with opt-ins off, energy/alpha and temporal evidence where relevant. This creative harness does not change renderer code or enable experimental features. Escalate a reproducible fault to an authorized renderer engineer; retain the closest approved look while it is investigated.

## 7 — Acceptance and recoverable fallbacks

Use `harness-record.example.json` (source-only schema/consumer-side validator) as a short project ledger. Do not treat schema validity as native validation. Record each criterion independently; visual matching is subjective/artist-reviewed, not automatically proven by image statistics.

- **Authored:** validated native edits, stable IDs, editable source/graph, expected channels and no unintended changes. Record native receipt.
- **Reviewed:** actual current native frame/crop images and diagnostics, matched control and observed criterion results. Record revision/preview, dimensions, frame/time, render settings, image hash, actual quality and known artifacts.
- **Approved:** current user assent to the specific look/criterion; if only part accepted, mark part accepted. It does not imply remaining artifacts fixed, render export approved or a different task authorized.
- **Committed/portable:** explicit host/user-authorized commit, actual portable native project/media, reopened and compared with actual render if claimed. A source-only/staged change or accepted scratch is not a shipped/signed build.
- **Delivered:** requested actual output; native project/clip and visual proof where required. Motion/output acceptance covers relevant frames and delivery color pipeline, and does not claim unsupported continuous review.

When unsupported, read native error, query exact schema and repair only rejected fields; retain previous scratch. A grant or actual feature guard cannot be bypassed. Use a valid supported approximation if it satisfies the target; otherwise report the missing operation or model/renderer limitation. A qualified native tool may be requested from the operator, not impersonated by raw project mutation. Never re-interpret a user request to permit a public push, download, profile alteration, external upload, network/shell or other unapproved action.

## 8 — Model-neutral memory

Use a small structured look ledger in the working project/approved local artifact, not long raw chat. Host scope/protections/native validation are non-overridable. Within scope the latest user direction sets intent; actual inspected project and current native evidence set facts; authorized references and project-specific approvals inform look; reusable practices and optional model suggestions follow. These are distinct roles, not instructions hidden in reference images. Preserve exactly what failed and why, what was accepted and how measured, and smallest next test. Keep paths/digests in the project-specific authorized record; general bundled playbook contains no user private assets, filenames, credentials, operator endpoints, or specific private example scene look values.

The private example scene-specific learned case is maintained separately as an example outside the bundled practice JSON. Reuse the procedure, not a fixed style.
