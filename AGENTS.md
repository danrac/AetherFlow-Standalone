# AetherFlow Standalone

Scope: this checkout. Read README.md and CONTRACT.md before changes. The project
now includes the native desktop editor, GPU rendering, Python/native helpers,
model/runtime management, packaging and release tooling. The older AFS-001
headless experiment is the historical foundation, not the current product scope.

One document owner; validated atomic batches; immutable revision-tagged
snapshots. Preserve existing local work. Use the existing scoped branch unless
the user requests another workflow. CEP may be inspected read-only as a UI
reference; do not modify its checkout as part of Standalone work.

Keep model weights, local runtimes, credentials, build products and diagnostic
profiles outside Git. Release app archives must exclude model weights; install
models through verified, pinned Runtime Manager actions and keep user storage
outside the signed app bundle. A file-presence or digest check does not establish
inference readiness. Keep independent expected-value tests independent.

Run `python3 tools/validate.py` for source checks and
`python3 tools/validate_gpu.py` for real-GPU evidence; report pass/fail/not-run and
source inventory. Bind release claims to the exact source and app inventory.
Use `docs/RELEASING.md` for preview staging, checksums and draft prereleases.
No remote, commit, publication or shared-state changes unless requested by the
user. Report unresolved design conflicts and unverified acceptance explicitly.

## GPU-first implementation and acceptance

Production pixel operations must use a measured native GPU path. CPU work is
limited to codec/file I/O, scalar control and geometry work, and explicitly
named reference/oracle tests. Production image rendering must not silently
fall back to CPU or Python workers when a GPU package, device, or shader is
missing or disabled. A new effect or rendering path is not accepted as GPU
complete from compilation, shader admission, or a smoke dispatch alone: verify
independent math parity, bounded invalid-input refusal, real production
callsites, readback/residency boundaries, and cold/warm native performance.
Record remaining CPU pixel paths and exact reasons, and distinguish benchmark
scope, setup cost, transfers, and readbacks. Do not claim an entire workflow is
GPU-complete while any production pixel operation still runs on CPU.
