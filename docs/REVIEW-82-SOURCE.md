# AetherFlow Standalone — Review 82 source preview

**Source development preview, not a supported Windows binary release.**
This is the public, source-only handoff for the independently qualified
Apple Silicon Review 82 application. The native project is still evolving.

The internal exact qualification source inventory was SHA-256
`db75f1c569a00d0183bce99086eac019f9fb338dbf5fd25146af08d6a76bf740`
(2,516 source files); the production native core used for its qualification
was `8f65e4507c40e66a99c98589a212318b287004018dd16130a0ed27cfdfee69dd`.
That private signed application is not a public download. This branch contains
the application source and portable development tests, with the distribution
changes described below; it intentionally is not a byte-identical archive of
private qualification files.

## Branch for Windows/NVIDIA development

From a normal Windows x86-64 developer PowerShell:

```powershell
git clone https://github.com/danrac/AetherFlow-Standalone.git
cd AetherFlow-Standalone
git switch -c windows/review82 origin/review/82
rustup show
cargo metadata --locked --no-deps --format-version 1
cargo check --locked --target x86_64-pc-windows-msvc --all-targets
cargo build --locked --target x86_64-pc-windows-msvc --bin afs --bin afs-gpu --bin aetherflow-studio --bin afs-mcp
```

Prerequisites: Git, Rust via rustup (the checked-in toolchain pins **1.95.0**),
Visual Studio 2022 Build Tools with Desktop development with C++, MSVC x64
and Windows SDK. Use the vendor's current NVIDIA DirectX 12 driver; record
actual model and driver version, VRAM, Windows version, adapter/backend and
first compiler/runtime error. Do not install arbitrary model runtime packages
or update locked dependencies merely to bypass a build problem. See
[Windows development](WINDOWS-DEVELOPMENT.md) for the earlier baseline, then
use this branch/tag rather than the old checkout command in that guide.

The published main branch at `0271f30070cda46597caf87d8eb0b4dde3b264eb`
(`v1.02.36`) has newer Windows runtime/updater work not in the qualified
Review 82 source line. This preview is deliberately based on the published
headless development commit `3918d7c2488edb9b63efcdf153e16c04c88e9b57`,
not a forced update of main. Main adds 46 commits relative to that base;
24 paths have different overlapping changes in the Review 82 and main
snapshots and 129 paths are main-only updates/additions. Reconcile them on a
dedicated contributor branch after first identifying which Review 82 native
and renderer paths build and work on Windows. No claim is made that Windows
Studio, NVIDIA rendering, optional Python model runtimes or a Windows
installer pass for this Review 82 source.

## Public distribution differences

* The reviewed source preserves the internal application version metadata
  (`APP_VERSION` was `1.02.34`). The distinct Git tag `review-82` labels this
  development snapshot, not a replacement of the published version tags.
* No application or runtime binaries, model weights, private reference
  media/projects, signing material, personal profiles or local test evidence
  are distributed. Internal working reports and private-project-only
  qualification cases were omitted; optional source-only fixture tests that
  remain require explicitly supplied authorized files via environment
  variables. General native tests remain in the repository.
* Hardcoded developer-volume model-library fallbacks were replaced with the
  platform application-data default model directory. Explicitly configured
  canonical model-library locations still take precedence. Optional local
  workers still require their own actual dependencies and authorized selected
  runtime; no model or cloud service is silently installed or used.
* Native renderer, document, workflow, synchronization and permission code is
  retained from the qualified review. Source-only privacy substitutions affect
  documentation, opt-in private-fixture tests and the portable model-storage
  fallback. This public distribution variant has not itself undergone a
  Windows compile or native GPU qualification.

## Dependencies and redistribution

The lockfile and retained source vendors describe the build closure. The
vendored Manifold native library includes its Apache-2.0 license and AUTHORS;
meshoptimizer retains its MIT license; wgpu-hal and egui-wgpu retain their
MIT/Apache-2.0 license files. See [DEPENDENCIES.md](../DEPENDENCIES.md).
This is not a new license grant for the AetherFlow project or its optional
third-party models and runtimes. Obtain any optional runtime separately via
its authorized installation workflow and observe its own license.
