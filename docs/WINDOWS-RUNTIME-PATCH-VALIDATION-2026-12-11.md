# Contributor caption and FLUX fixes

Integrated from Mordenarts' PR #6 comments 7644128114, 7644377671 and
7644480973, initially reviewed at `ace288443aa6a0818fa018936582da6e3387f8f2`,
then rebased onto concurrent PR head `9e8fbe64c41c28e444eae8962bb6976ce11da893`.
The concurrent commit's equivalent receipt fix and additional regression were
preserved; this update adds the Windows reopen/reinstall regression alongside it.
This record describes source changes and local checks, not a rebuilt release.

## Caption checks

The Windows decoder pin is now PyAV 18.1.1. Managed receipt validation retains
Unix mode 0600 checking while accepting Windows' mode representation and
explicitly refusing reparse points. A Windows-only Rust regression covers
install, managed-info reopening, and idempotent reinstall.

Only the Python native-library boundary converts canonical drive/UNC paths to
ordinary Windows paths. Portable tests cover spaces, Unicode, UNC paths,
unchanged ordinary/device paths, and unchanged non-Windows behavior. Frozen
qualification now supplies canonical Windows model and audio paths without
changing the independent speech/translation oracle.

Existing limits remain 1024 entries / 512 MiB on Windows and 512 entries /
350 MiB elsewhere. The older proposed limit changes were not applied.

`python3 tools/language/test_windows_runtime.py`: 12 passed, 2 skipped because
PyAV/NumPy are unavailable. Native Windows receipt, long-path/UNC inference,
frozen packaging, installed lifecycle and clean-machine checks remain unrun
for this source revision.

## FLUX checks

The frozen builder collects kernels metadata/data, pins kernels 0.19.1, and
retains the contributed CPython 3.12 Windows x64 dependency hash lock alongside
the build inventory. The probe imports Flux2KleinPipeline. Appended compute
audit hooks preserve execution_device, and the worker refuses a pipeline whose
resulting execution device is not CUDA0. Existing active-computation audits
and CPU fallback refusal remain in place.

`python3 tools/generation/test_flux_cuda_worker.py`: 9 passed, 1 skipped.
The added real Accelerate/Diffusers hook-composition regression requires the
pinned build dependencies, which are unavailable on this host. This is not
CUDA inference acceptance.

All 56 PyPI dependency hashes in the contributed lock independently matched
published wheel hashes via PyPI's version JSON API. The Torch hash matches the
existing project input; its large Windows wheel was not downloaded. The lock
was not installed or resolved on Windows, and this check does not establish
dependency compatibility. Evidence: `out/mordenarts-lock-verification.json`.

Real RTX 5080 inference, independent image acceptance, distribution packaging,
and a Studio Image Generator job remain required on the updated source.

## Shared source and GPU checks

Both contract suites now run from `tools/validate.py`. All 22 invoked Python
check groups passed; individual dependency-dependent tests skipped, and two
Roto environment-specific groups were not invoked. The validator then failed
at formatting because Cargo is unavailable. Rust formatting, Clippy, Rust
tests, release compilation and render checks therefore remain unrun.
`git diff --check` and Python syntax checks passed.

`python3 tools/validate_gpu.py` could not run its renderer checks because
`target/release/afs-gpu` is absent. Its final binary hashing also failed for
that missing executable. No Metal, DX12 or CUDA result is claimed.

Local logs and source inventory are retained under ignored `out/`; the source
inventory excludes build/runtime trees and is computed after these changes.
No application/runtime archive was rebuilt, enrolled or published.
