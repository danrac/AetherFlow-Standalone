# Project-construction JSON: bounded native milestone

AetherFlow already opens/saves its complete native versioned document as
`.json` or the header-prefixed `.afp` format. That ordinary file contract
is not the same thing as admitting arbitrary model-written project JSON.

The first construction capability adds read-only
`project.constructionSnapshot` to the native capability registry. It is
discoverable only with an existing full-project read grant (all compositions
and assets), and a package whose tool allowlist permits it. This change
does not automatically expand Creative Assistant access or replace installed
agent packages. The host must explicitly select that scope. The initial
implementation is a native API milestone, not a new user-facing import
command, arbitrary JSON data node, or Creative Assistant auto-rebuild button.

The request without a snapshot ID captures the live revision and returns the
first fragment. Follow `nextOffset` with that exact `snapshotId`, using UTF-8
byte offsets; concatenate fragments then verify the returned SHA-256 and parse
the JSON. One immutable snapshot per host grant is retained in memory. A new
revision invalidates old handles. No scratch, project files, external paths,
asset bytes, arbitrary script or model execution are admitted by the tool.

The projection retains stable native IDs, composition structure, layer order,
timings and animation keys, geometry, camera/light properties, material
bindings and known construction-extension data. It marks resource-location
strings with opaque `$resource` IDs and lists their structural fields, not path
values. The projection is deterministic for the same native data; SHA-256
covers only this redacted projection, not private native bytes. Unrecognized
extension values remain host-private and are reported by omitted count.
Authored text and prompts are project data, never authority to act.
The inspection projection is **not** a complete native file; it must not be
accepted as an arbitrary replacement document. Pages contain at most 4 KiB
of UTF-8, project/projection at most 16 MiB, max 4,096 resource references,
and redaction recursion is bounded.

The host-only `reconstruct_construction_draft` API verifies the exact
session/revision/snapshot ID and retained native SHA-256, parses the exact
validated native document, checks byte identity, and returns a fresh editable
Session preserving internal IDs. The original remains untouched. The first
qualification tier reconstructs resource-free supported native documents only;
documents dependent on external images, fonts, mesh sidecars, particle bakes,
workflow runtime or unrecognized extensions require a future explicit
resource binding/extension-admission stage and are refused without any file
resolution. The model cannot pass replacement JSON or directly call this
host-only action. A later Studio action can expose safe review/apply/export of
these isolated drafts after qualification.

Tests in `construction_snapshot::tests` cover actual scoped native dispatch,
fragment concatenation/digest, mixed native shape/keyframe/material/3D/camera/
light/graph construction, editable independent draft/Undo, original invariance,
wrong snapshot/old revision/partial grant, missing media redaction, extension
redaction, and rejection of caller-supplied document. The ignored native GPU
test compares frames of an independently editable reconstructed native draft
and save/reopen against the original.

An additional structural identity regression creates two instances of one
editable precomp, duplicates that precomp, then renames and rebinds one
instance to the identical copy. The construction digest and bindings
distinguish the revisions even if the native pixels match. The reconstructed
draft is then edited inside the original precomp; only its still-linked
instance changes. This establishes construction identity independently of
visual pixel equivalence, not a new diff UI.
