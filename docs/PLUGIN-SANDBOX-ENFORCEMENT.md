# macOS plug-in sandbox enforcement

> **Artifact boundary (2026-10-03):** The source and harness evidence below
> documents implemented sandbox paths, not the contents of every app build.
> The staged 1.02.33 app manifest includes 25 effect packages and reports the
> frame helper verified, but does not include the Camera Solver or Roto Brush
> helpers. Source-level broker tests therefore do not establish those analysis
> helpers are usable from that app. This audit did not rebuild or install it.
> See the [implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md).

## Implemented frame-worker slice

Strict macOS mode routes enrolled first-party frame workers through a separately
signed App Sandbox helper app. Studio does not launch a manifest command in
strict mode. For every new worker process, it verifies the helper/runtime
signatures and exact entitlements, then checks the enabled package manifest and
worker source against the compile-time enrolled identity. The fixed helper
accepts only an enrolled package ID, maps it to a fixed script, clears the
environment and inherited descriptors, and starts a bundled CPython 3.14
stdlib runtime with isolated mode and site packages disabled.

`native/sandbox/workers.tsv` is the common definition for the Rust enrollment
table and the generated C dispatch table. `build.rs` checks each manifest's ID,
protocol, script, and operation argument before embedding its exact bytes.
`tools/generate_sandbox_worker_header.py` generates the C table from that TSV.
The helper and runtime live at
`Contents/Helpers/AetherFlowPluginSandbox.app/Contents/` in the outer app.
Only App Sandbox and child inheritance entitlements are granted; the worker has
no network entitlement, user-home grant, project path, or source URI.

The registry contains 23 compatible frame packages: 20 production workers and
three examples. Twenty-two use persistent workers; Channel Gain also includes
one one-shot example. The local app packager also preserves the Camera Solver
and Roto Brush manifests. These analysis jobs use separate brokers and helper
profiles; they are not added to the frame-worker registry or granted the frame
helper's permissions.

The outer resource marker
`Contents/Resources/plugin-execution-policy` selects immutable strict mode for
the packaged app. Development builds without that marker stay in a visibly
labeled legacy mode; this mode still launches plug-ins without OS confinement.
An explicit legacy switch is a development escape hatch; the parser rejects it
when it conflicts with a packaged strict marker. Changing policy requires
restarting Studio so a persistent worker cannot outlive the policy.
This implementation is macOS-only.

The positive macOS harness `tools/test_plugin_sandbox_runtime_macos.py`
assembles a temporary outer app, then exercises the public worker and renderer
APIs. Its recorded run verified 45 worker frames across all 23 registry rows,
Channel Gain parity, the public Glow renderer, and refusal to spawn after the
helper binary was modified. The current hostile probe also exercises outside
read/write and network denials, environment isolation, and an inherited high-FD
canary after lowering the soft descriptor limit. These are local ad-hoc
signing tests, not evidence of a Developer ID-signed or notarized release.

## Boundary and limitations

Manifest permission labels and the Plugin Manager's trust choice remain host
policy. Enrolled frame workers, strict Roto analysis, and strict Camera analysis
use separate macOS App Sandbox helpers and bounded brokers. The frame helper is
a narrow local worker supervisor, not an XPC service or a general-purpose
plug-in host. Arbitrary third-party executables and native plug-ins are not
enrolled, and strict mode must fail closed for them. Do not replace a helper
failure with direct manifest execution.

The pixel protocol passes bounded image data and parameters, not file paths.
Analysis brokers send bounded image data and numeric settings; project paths,
source URIs, and host runtime selections stay in Studio. Each analysis class
has a separately reviewed helper/profile and fixed resources. Do not grant the
whole `.tooling` tree, user home, or network to compensate for missing
dependencies. If a worker class requires broader rights, review a separate
helper/profile rather than expanding the frame helper's entitlements.

### Roto CPU feasibility probe (historical)

On 2026-09-26 a temporary arm64 helper app was ad-hoc signed with only
`com.apple.security.app-sandbox`; the bundled Roto executable inherited that
profile. The probe source and runner are
[`native/roto/sandbox_cpu_probe.c`](../native/roto/sandbox_cpu_probe.c) and
[`tools/roto/test_sandbox_cpu_probe_macos.py`](../tools/roto/test_sandbox_cpu_probe_macos.py).
Run with `python3.14 tools/roto/test_sandbox_cpu_probe_macos.py` on the local
build Mac. The runner requires the existing onedir runtime and small checkpoint,
at least 2 GiB free in `/private/tmp`, and Homebrew `libomp` 22.1.8. It uses
APFS clone copies only and removes the temporary app after the probe.

The test replaces only the cloned runtime's two `libomp.dylib` copies with the
arm64 Homebrew 22.1.8 library (`SHA-256` of source dylib
`b6d9b621ca10f9e097de32b77b1bd50ca0b6e606168a0d7368e82fd279dbfb4f`), changes
its install name to `@rpath/libomp.dylib`, and signs it as code without
entitlements. Homebrew's `LICENSE.TXT` identifies Apache-2.0 with LLVM
exceptions; any product bundle must include the applicable license/notice and
record its exact library provenance. This substitution avoids the older bundled
OpenMP runtime's fatal SHM2 error under App Sandbox. The cloned worker executable
has exactly App Sandbox plus child-inherit entitlements. Its test-only child
environment sets one OpenMP thread, zero OpenMP block time, PyTorch MPS fallback, and
`NUMBA_DISABLE_JIT=1`; no file or network entitlement is added.

The saved runner now signs the runtime closure inside-out rather than applying
`codesign --deep` to the arbitrary runtime directory. It signs the nested
`Python.framework` as a bundle and the other Mach-O objects individually, then
applies the helper entitlements to the worker entry point and app executables.
The run reported 237 signed runtime objects (236 unique Mach-O paths plus the
framework bundle), and strict verification passed for all 236 Mach-O paths
after the outer app signature was applied. This resolved the earlier
`CODESIGNING / Invalid Page` SIGKILL: the crash report identified dyld while
loading `libtorch_global_deps.dylib`; it was a signature-closure failure, not
an inference memory limit.

The fixed synthetic CPU run loaded the real SAM 2.1 small model and completed a
single 256×256 matte (1.87 seconds total, 1.47 GB peak RSS). Before cleanup,
the harness confirmed both alpha and segmentation outputs were regular,
nonempty PNG files with 256×256 dimensions. A separate run observed a
cancellation marker and removed the helper-owned scratch tree. Kernel denials
passed for outside read, outside write, outbound network, and inbound loopback
socket creation. The reusable command
`python3.14 tools/roto/test_sandbox_cpu_probe_macos.py` completed successfully,
including source-runtime hash checks (`INSTALLED_RUNTIME_UNCHANGED=PASS`). This
proved feasibility for that one-frame CPU test only:
the image is copied into helper scratch, so this is not the production broker or
opaque in-memory frame transfer; temporal analysis, source-fingerprint
validation, production resource packaging, full-size memory budgets, and MPS
remain untested. The current frozen worker also fails during PyMatting import
because Numba cannot locate cached source in PyInstaller; the test-only
`NUMBA_DISABLE_JIT=1` setting works around that packaging issue and is not yet a
production default. The later Roto broker uses a separate helper, bounded
pixel packets, cancellation, and stale-result checks; a local native CPU
acceptance run completed two 256×256 frames (393,216 output bytes). That limited
run does not establish full-footage, MPS, distribution-signing, or notarization
readiness. The old one-frame probe above is not the production broker. Do not
copy the experimental OpenMP library into an installed or production runtime
as part of that probe. `DYLD_PRINT_LIBRARIES` is set only in the disposable
test worker environment; it is not forwarded by the production worker launcher.

### Camera sandbox helper (local helper acceptance)

Strict Camera analysis uses `src/camera_broker.rs` and the separately signed
`afs-camera-sandbox` helper. Studio owns source decoding and sends only bounded
PNG pixels, frame ordinals, dimensions, and validated scalar settings. The
helper runs fixed OpenMVG tools from an enrolled runtime; it receives no media
path, project identifier, user command, or arbitrary runtime selection. The
protocol caps the request at 48 frames and 64 MiB of aggregate decoded image
data, rejects malformed or mismatched PNG metadata, bounds output and runtime,
and removes helper-owned scratch on handled cancellation. At helper entry it
snapshots `/dev/fd` while single-threaded, drops the directory iterator, then
closes inherited descriptors; it does not perform descriptor enumeration in
`Command::pre_exec`.

The local ad-hoc helper acceptance on 2026-09-28 completed an eight-view
synthetic solve, passed the host scene-quality/focal/projection check, rejected
an untrusted path field, and passed cancellation with scratch cleanup. A
non-CLOEXEC FD 4096 canary was absent from the OpenMVG child even after the
parent lowered its soft descriptor limit to 256. A separate test-only signed
probe with the same App Sandbox/inherit profile verified filesystem read,
filesystem write, and network denials in both parent and inherited child. The
helper-only artifact is not proof that an outer Studio app contains or enrolls
that exact helper; full-app packaging and release acceptance are separate.

Unix process-group cleanup bounds normal worker lifetime; it is not
confinement and cannot stop descendants that leave the group or change
credentials. The kernel sandbox is the confinement boundary for strict frame
workers. Windows and Linux do not yet have equivalent enforced plug-in
boundaries.

| Capability | Strict frame-worker behavior |
| --- | --- |
| Image read/write | Bounded RGBA pixel buffers over worker stdio |
| Project/media paths | Not passed to worker |
| Network | No network-client/server entitlement |
| Host runtime | Fixed bundled Python and enrolled script only |
| Roto analysis | Separate broker/helper; limited local 2×256 CPU acceptance |
| Camera analysis | Separate broker/helper; synthetic 8-view local acceptance |
| Third-party commands | Refused; no unrestricted fallback |

## Remaining validation

1. Run the full strict frame, Roto, and Camera flows from the same freshly
   built outer-app candidate, including missing/tampered helper behavior and
   preserved project/plugin preferences. A standalone helper probe does not
   establish outer-app resource enrollment.
2. Extend long-duration analysis coverage with representative real footage,
   full-size memory budgets, repeated cancellation/crash/restart, and MPS where
   supported. Current Camera evidence is synthetic; current Roto evidence is a
   small CPU fixture.
3. Complete dependency-license review and build/verify a distribution-signed
   package on the actual release path. Local ad-hoc signing does not establish
   public redistribution clearance, notarization, or release readiness.
4. Keep arbitrary third-party executables and native plug-ins unavailable in
   strict mode. No analysis helper failure may fall back to unrestricted host
   execution.
