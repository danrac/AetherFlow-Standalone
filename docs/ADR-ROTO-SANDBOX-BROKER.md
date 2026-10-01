# ADR: Roto analysis through a host-owned sandbox broker

**Status:** Proposed; runtime compatibility proof exists, production broker and
acceptance remain incomplete. This ADR changes no runtime code.

## Decision

In required-sandbox mode, keep footage access, decode, source identity, authored
Roto state, result validation, and project asset writes in Studio. A fixed,
first-party Roto worker receives only bounded decoded frame/mask bytes and
prompt data through a versioned stdio protocol. It receives no source URI,
project path, model path, app-data path, or caller-selected command. The host
supplies an opaque job token and frame ordinals and retains the mapping to
project IDs and media identities.

This is a distinct enrolled analysis-worker protocol and resource package;
do not enroll Roto as an ordinary effect-frame worker. Extend the existing
signed helper app with a dedicated fixed Roto dispatch/resource path: its frame
route currently bundles CPython 3.14 stdlib-only workers, while Roto uses a
frozen Python 3.12 runtime with Torch/SAM, SciPy, Numba, PyMatting, and native
libraries. The helper app remains the OS boundary. Per-job tokens and private
scratch directories provide protocol isolation and cleanup, **not a separate
OS sandbox per job**. Use a distinct worker identity/protocol so Roto cannot
inherit frame-worker assumptions or broaden that route's allowlist.

## Evidence and limits of the proof

The persisted macOS arm64 harness now reproducibly passes a signed-helper
compatibility probe with the actual SAM 2.1 small checkpoint. Command:
`python3.14 tools/roto/test_sandbox_cpu_probe_macos.py`. It ad-hoc signs a
temporary helper/runtime clone and performs one synthetic 256×256 CPU frame;
the run completed in 1.87 seconds at 1.47 GB peak RSS and verified nonempty
regular 256×256 alpha and segmentation PNG outputs before cleanup. It also
passed outside-file read/write, outbound network, inbound socket denial,
cooperative cancellation, helper-owned scratch cleanup, and checks that the
installed runtime hashes remained unchanged. Output included
`RUNTIME_SIGNED_OBJECTS=237`, `POST_OUTER_CODESIGN_MACHO_PASS=236`,
`CPU_INFERENCE=PASS`, `DENIALS_AND_CLEANUP=PASS`,
`CANCELLATION_AND_CLEANUP=PASS`, and `INSTALLED_RUNTIME_UNCHANGED=PASS`.

The reusable harness signs the cloned runtime closure inside-out. This resolved
the earlier `CODESIGNING / Invalid Page` SIGKILL (9), which occurred in dyld
while loading `libtorch_global_deps.dylib`; that was a signature-closure issue,
not evidence of an inference memory failure. It replaces only the clone's two
OpenMP libraries with Homebrew LLVM `libomp` 22.1.8, whose source dylib SHA-256
is `b6d9b621ca10f9e097de32b77b1bd50ca0b6e606168a0d7368e82fd279dbfb4f`. The
staged Torch copy after its install-name change has SHA-256
`e73f65af0e790d34f62b73b01c2e1fb562a0a5cf0346f14d3766318ca2167b2c`; Torch
loads it as `@rpath/libomp.dylib` with `LC_RPATH=@loader_path`. The original
bundled Torch libomp hash is `ad917a6d81b6a9b9c4d7de609ce5f4856672404e6fd9ef47928e2316b8e41cb6`.
Homebrew's `LICENSE.TXT` identifies Apache-2.0 with LLVM exceptions. These
library replacement/signing steps are test-only; the local runtime's worker,
`libtorch_global_deps.dylib`, and original `libomp.dylib` SHA-256 values were
`073fa4918601e4d9f0c36fa6f868a18a08a4fa3054535364c8d85d341485f083`,
`535a1de5beca1016a9f90e599e2dcc34afc320818d618cc2c83bf234ef45c866`, and
`ad917a6d81b6a9b9c4d7de609ce5f4856672404e6fd9ef47928e2316b8e41cb6`, and
the harness checked they remained unchanged. The source/notice and runtime
limitations are recorded in `native/roto/RUNTIME.md` and
`docs/PLUGIN-SANDBOX-ENFORCEMENT.md`.

The probe still uses helper-owned scratch PNGs and a path-bearing test
protocol, not the proposed in-memory broker. It does **not** exercise
production packaging, multiframe propagation, broker cancellation, forced
timeout/crash cleanup, or restart. It proves repeatable one-frame CPU runtime
compatibility under the tested helper profile—not production Roto support. The
first broker implementation gate is therefore complete; the remaining stages
below still gate any strict-mode enablement.

## Broker contract

1. **Identity stays with the host.** Capture composition ID, layer ID, Roto
   object revision, source item ID/fingerprint, timing, frame rate, requested
   source-time identities, and the active project/session revision before
   decoding. Generate a random opaque job token unrelated to those IDs. The
   worker sees only that token, local frame ordinals, dimensions, model/profile
   version, controls, and strokes. The host maps ordinals back to captured PTS
   and object/frame identities.
2. **Decode and stage in Studio.** Studio decodes source footage and verifies
   the source fingerprint before and after the job. It downsamples each
   oriented sRGB analysis frame using the existing Roto processing scale
   (maximum long edge 512), then streams RGB bytes to the helper. Existing
   segmentation estimates are sent as one-byte masks for refinement. Do not
   copy media into helper scratch or pass a file handle/bookmark in this first
   design.
3. **Hard protocol admission limits.** Retain the existing maximum 48-frame
   span; require 1–48 unique requested frames, valid seed/range, source width
   and height no greater than 16,384, and source raster no greater than
   4,096×4,096 pixels (the current worker input ceiling). Processed dimensions
   are 1–512 per edge. Bound aggregate input pixel payload (RGB frames plus
   prior masks) to 64 MiB per job; bound prompt/metadata JSON to 1 MiB. Reject
   the request before launching inference if a bound would be exceeded. Keep
   only one active Roto job in this initial profile; do not queue arbitrary
   concurrent model instances.
4. **Model/runtime enrollment is fixed.** The helper accepts only the compiled
   Roto worker identity and exact worker/runtime digests from the signed
   resource bundle. Pin Python/dependency versions, architecture, model ID,
   model manifest, and SAM checkpoint SHA-256. The worker loads the model only
   from its fixed helper resource path and verifies the digest before use.
   User-imported model copies remain usable only where the host can verify and
   safely stage them; the first strict release should use the single bundled
   approved copy. No model URL lookup or package mutation is allowed during a
   job.
5. **CPU is the first strict acceptance target.** Force `device=cpu` in the
   strict broker. MPS/CUDA and device auto-selection stay unavailable until
   each platform/device combination has separate sandbox, dependency, parity,
   cancellation, and resource acceptance. Keep `NUMBA_DISABLE_JIT=1` and the
   tested local OpenMP dependency explicit in the runtime manifest until
   profiling establishes a safe alternative.
6. **Return values are bytes, not paths.** Each frame result is tagged with job
   token, ordinal, dimensions, and fixed output roles. Require unique in-range
   ordinals; dimensions must equal the expected processed size and be at most
   512×512. Alpha is exact-length unsigned 16-bit linear coverage; segmentation
   is exact-length unsigned 8-bit selection. Reject unknown roles, duplicate
   frames, malformed lengths, extra payload, bad dimensions, non-finite scalar
   metadata, or outputs after cancellation. Set a 48 MiB aggregate result-byte
   ceiling (bounded by 48 frames of 512² L16 alpha plus L8 segmentation, with
   protocol overhead counted separately). Hash validated bytes in the host and
   write ProjectItems only through host storage code.
7. **Cancellation and deadlines are host-owned.** Send a token-bound cancel
   message; stop accepting results immediately. Allow up to five seconds for a
   cooperative stop, then terminate and reap the helper worker/process group.
   Keep the existing 120-second initialization and 180-second no-progress
   limits as initial ceilings, and add a measured total-job ceiling before
   release. Cancellation policy must be explicit: retain only already
   validated completed frames as partial estimates if the existing UI contract
   says they are useful; discard unvalidated/in-flight outputs. Never turn
   cancellation or an uncertain frame into an authored “absent” matte.
8. **Scratch lifecycle is bounded.** The initial binary protocol does not need
   worker-writable scratch. If model libraries require temporary files, use a
   unique helper-container subdirectory derived from a random job token,
   permit access only inside that helper container, enforce aggregate byte and
   file-count limits, and remove it on complete, error, timeout, cancellation,
   crash, and startup recovery. Studio's host scratch is separately RAII-owned
   and removed on all terminal paths; only host-validated result assets survive
   as normal project resources.
9. **Revalidate before commit.** Before accepting any completed result, verify
   the token and captured frame map; recheck source fingerprint, layer/source
   binding, timing, FPS, session, and object revision. A stale job writes no
   project objects/assets. Commit validated partial or full results as a single
   session transaction after the stated cancellation/completion policy is
   applied.

## Staged implementation and acceptance

1. **Package identity:** add a separate immutable Roto enrollment record and
   signed helper resources for the exact PyInstaller executable, local
   OpenMP/runtime files, license notices, model manifest, and approved
   checkpoint. Verify signature, entitlements, digests, and missing/tampered
   resources fail closed. Do not alter the existing 23-entry frame-worker
   registry or let Roto fall back to direct `Command::new(runtime)` in strict
   mode.
2. **In-memory protocol:** implement a small versioned framing layer for JSON
   control records and bounded binary frame/mask/result payloads over stdio.
   Unit-test exact byte/count/length caps, IDs, duplicate/out-of-range frames,
   malformed tags, truncated streams, protocol version mismatch, and hostile
   oversized messages without spawning SAM.
3. **CPU broker vertical slice:** strict mode decodes a 256×256 source frame in
   Studio, sends bytes and strokes, runs one CPU prediction in the enrolled
   helper, receives alpha/selection bytes, validates them, and compares them
   against the current host-side result within a documented tolerance. Prove
   source path, project path, home files, network, inherited environment, and
   non-stdio descriptors remain unavailable. Keep legacy route unchanged while
   strict acceptance is gated.
4. **Multiframe and prior-mask path:** run forward/reverse propagation and
   refinement with 1, 2, and 48 frames; verify frame identity/order, existing
   correction semantics, per-frame dimensions, aggregate caps, memory/latency,
   partial results, undo/reopen, and source-change rejection.
5. **Lifecycle/security:** extend the cooperative cancellation proof to the
   broker protocol; test cancellation during model load, propagation,
   refinement, and result transfer; timeout, worker crash, forced termination,
   malformed/duplicate/late output, restart, persistent cache reset, cleanup
   after every exit, and retry. Ensure a helper failure never enables the
   unrestricted current worker path in strict mode.
6. **Acceptance gate:** run real video fixtures and measured CPU quality/perf
   checks, inspect matte values and saved output, then exercise the real signed
   application package. Only after these pass may strict Roto be added to the
   Plugin Manager's supported-analysis status. Until then, required mode returns
   the existing explicit unsupported-analysis error.

## Current product gaps

- Strict analysis intentionally returns unsupported; `start_enabled_analysis_job`
  does not launch Roto in required mode.
- The current Roto integration stages PNG files and supplies runtime/model,
  directory, and source URI in an `AnalysisJobRequest`; it is unsuitable for
  this strict boundary. Production integration must replace that path with the
  broker above rather than forward its current context object.
- Current runtime discovery permits explicit development-root environment
  paths, and user model copies live in app data. Strict mode must not inherit
  either as an arbitrary worker path.
- The saved signed-runtime inference/cancellation/denial harness is repeatable
  (see Evidence above and `docs/PLUGIN-SANDBOX-ENFORCEMENT.md`). No in-memory
  broker, propagation, broker cancellation, forced timeout/crash cleanup, CPU
  parity, or production Roto bundle acceptance has been demonstrated.
- The reported CPU proof peaks around 1.47 GB RSS on one 256×256 frame. A
  representative 48-frame memory/latency profile and an enforced worker
  resource ceiling are still needed before release.
- The proof required `NUMBA_DISABLE_JIT=1` and a local `libomp` copy. Production
  packaging, signing, license notices, update identity, and a fixed runtime
  resource manifest must establish those exact dependencies reproducibly.

## Source references

- Current host/runtime boundary: `src/roto_runtime.rs`, especially
  `analyze`, `worker`, `model_copies`, and the artifact-validation loop.
- Current SAM protocol and file assumptions: `native/roto/worker.py`.
- Existing product bounds and identity/asset rules: `src/roto.rs` and
  `native/roto/model-manifest.json`.
- Frame helper boundary and strict analysis rejection:
  `native/sandbox/afs-plugin-sandbox.c`, `native/sandbox/workers.tsv`,
  `src/plugin_api.rs`, and [sandbox enforcement](PLUGIN-SANDBOX-ENFORCEMENT.md).
- Runtime dependencies, model license, and platform notes:
  [Roto runtime](../native/roto/RUNTIME.md) and
  [Roto validation](ROTO-VALIDATION.md).
