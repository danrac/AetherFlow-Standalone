# AFS-001 isolated experiment

Scope: this checkout only. Read README.md and CONTRACT.md before changes.
One document owner; validated atomic batches; immutable revision-tagged snapshots.
User authorized AFS-002 GPU equivalence/performance after CPU review. GPU code, dependencies, tests and evidence are now in scope. User now authorizes AFS-003 and a working bounded desktop/Python prototype. UI, protocol, packaging and verification are in scope. Do not expand into AI/Blender or touch CEP, other user homes, services or
release infrastructure. Keep independent expected-value tests independent.
Run `python3 tools/validate.py` for fast checks and `python3 tools/validate_gpu.py` for real-GPU evidence; report pass/fail/not-run and source inventory.
Use the existing scoped branch. No remotes, commits, publication or shared-state
changes unless separately requested. Unresolved design conflicts must be reported.
