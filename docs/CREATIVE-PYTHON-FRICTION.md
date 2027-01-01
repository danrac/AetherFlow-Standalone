# Scoped Python follow-up: generic scripting friction reduction

The previous signed Python Lab remains unchanged and its real rejected Qwen script is preserved. This incremental source patch was developed separately, not used to turn that result into a pass.

## Changes

- The worker supports `print(..., sep=..., end=...)` as a **bounded broker log** (encoded as an emitted JSON object), not raw protocol stdout. It accepts scalar/JSON values, no file/flush options, and an 8 KiB per-message cap within the existing script emission budget.
- Scalar f-strings support plain interpolation, `!s`, bounded integer formatting such as `:02d`, and decimal precision 0–6 such as `:.2f`; numeric width is limited to 32. They are rewritten into host-owned scalar formatting and allocation-guarded concatenation, not ordinary arbitrary `__format__` dispatch. No `!r`/`!a`, dynamic format fields, functions, object attributes, or method access. Indexed expressions still use existing safe AST operations.
- Plain-variable augmented assignment uses the existing guarded arithmetic operations. Augmented assignment to a subscript or attribute remains unsupported.
- Explicit documentation and model-facing schema distinguish `creative.edit`'s exact callable fields `compositionId` and singular `operation` from discovery metadata (`operationSchema` / `operationSchemas`). Shapes retain linear RGBA 0..1; editable text retains byte RGBA 0..255. Native validation remains strict; no silent schema or color coercion.
- `effects.inspect` optionally searches ID, display name and group by case-insensitive `query`, returning every match; `kind` still returns exact detail. The Creative Assistant's working-history projection preserves every returned ID, human-readable name and registry-enabled flag in compact rows, while the full catalog and selected-kind schemas remain in the execution journal. This addresses the confirmed native Run context-budget failure on a whole-catalog request, not a specific Harbor effect.
- Imports, external file/network/process APIs, general dynamic execution, arbitrary attributes, function definitions, comprehensions and credential access remain denied. Existing sandbox and grant restrictions are unchanged.

## Verification scope

The actual standalone bundled Python 3.12.16 ran four focused worker tests: bounded f-string/print/loop/augmented assignment, 16 hostile syntax/resource cases, unchanged native argument payload on broker rejection, and print output-budget rejection. All four passed. A standalone lightweight Rust test extracted the exact working-history projection and search predicate; the real 225-entry catalog reduced from 49,773 to 13,810 bytes without losing an ID/name/enabled status, left the original result untouched, and preserved exact detail receipts. The Rust source adds a regular focused regression for integration. Full Rust app rebuild is intentionally not run here; apply the incremental patch to the integration branch and execute its native qualification suite.

The separate timeout on ordinary multi-tool model inference remains an integration requirement (latency/observation budgets and transparent failure recovery), not solved by these worker syntax or catalog fixes. No additional model inference or script retry is included; the genuine rejected Qwen-authored action remains a failed live diagnostic.
