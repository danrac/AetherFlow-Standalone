# AFS-002 GPU equivalence and performance experiment

User-authorized after the [CPU review](CPU-REVIEW.md). Implementation and evidence
are local to this isolated checkout. No existing CEP repository, global runtime,
service, remote repository, release, or UI was modified. The original AFS-001 ZIP
is retained as the previous milestone. AFS-003 remains undispatched.

## Implemented boundary

Pinned wgpu 30.0.1 uses Metal on the observed Apple M4; D3D12 is selected as the
Windows backend but has not been built or exercised here. No software/noop/CPU
fallback can pass this experiment. The device requests baseline limits and no
optional features, checks RGBA32F storage/copy support and dimensional limits,
and records available/requested features and adapter identity. wgpu returns empty
Metal driver version fields; macOS/build identity supplements them, not an invented
driver/compiler version. Naga 30.0.1 translates WGSL; the system Metal compiler's
separate version is unavailable through this API. The shader source is hashed.

The CPU validates the document, evaluates rational-time position/opacity, and
computes clipped integer coverage rectangles by binary search using the exact f64
subtraction predicate of the CPU oracle. It computes the four premultiplied source
channels per layer. It does not compute output pixels. This avoids silently
rounding near-half-pixel positions to f32 on the GPU. One 8×8-workgroup compute
pass loops over ordered visible solids per pixel and writes premultiplied linear
FP32 RGBA into a GPU-resident rgba32float texture. This fuses the tiny supported
operator chain; it is not an effect graph, cache, tile system or viewport.

A texture-to-buffer copy uses 256-byte row alignment. Submission completion and
successful asynchronous mapping are awaited with bounded timeouts. Readback is
materialized as f32 pixels, checked for nonfinite values, and passed through the
unchanged CPU sRGB/straight-alpha PNG exporter. Device validation/loss callbacks
record failures. Explicit destruction marks the renderer unusable immediately;
new work requires a fresh device/pipeline. The original mapped-at-creation helper
could panic after device destruction; the failure test exposed it and the upload
path now uses an unmapped buffer plus queue upload with fallible GPU completion.
The original failed run is retained in the evidence directory.

A generation counter rejects cancellation before work and supersession after
submission/before acceptance. Submitted GPU work is allowed to complete and its
stale output is discarded. These are controlled synchronous scheduler-boundary
tests, not a claim of preempting a GPU kernel or implementing UI scheduling. A
future owner must assign generations from document/session snapshot revisions
and check again when presenting a result. No shared mutable document crosses the
GPU boundary in this experiment; callers pass a borrowed immutable document.

## Validation and timing

Run the existing fast CPU suite first, then the real-device suite:

```sh
python3 tools/validate.py
python3 tools/validate_gpu.py
```

The latter needs actual local GPU access; the task sandbox reports no adapters,
so execution was granted device access through the normal approval mechanism.
It uses no network once dependencies are installed. An unavailable GPU fails,
rather than marking software results as a pass.

The suite compares every FP32 channel, retaining row-major run-length encoded
records for **all nonzero pixel deviations**, including CPU/GPU values. Benchmark
samples link to separate maps written per sample, avoiding in-memory accumulation
of thirty large diagnostic trees. Unlisted
pixels have zero deviation. Absolute tolerance is unchanged at 1e-6; exact CPU
zero/one cases must remain exact, and NaN/Inf fail. All tested output RGBA8 bytes
must also match exactly. The independent Python PNG decoder validates the four
control frames against the founding hand-authored table and decodes both CPU/GPU
1080p PNGs for exact comparisons. Additional independent assertions cover alpha
order, linear half-white→sRGB188 and half-alpha→128. Fractional boundaries,
subframes, 30000/1001 timing, transparency, hidden layers and extreme coordinates
are included. Failure tests cover negative/out-point samples, cancellation,
stale completion, destruction after submission, subsequent refusal and recreation.
Actual driver crashes and memory exhaustion are not induced.

BENCH-01 is the unchanged 4×2 control. BENCH-02 is a deterministic synthetic
1920×1080, 16-layer animated solids scene. It is not an artist-designed promo.
Each uses five fresh-process cold trials and thirty warm iterations with seek
frame `(n*7)%24`, covering every frame in the one-second composition. Warm runs
reuse device/pipeline, while frame resources are recreated; there is no image
cache. Every sampled frame is fully exported with atomic write/fsync; output
paths are reused, retaining the last benchmark frame. Four stress key samples
are separately retained for independent decoded comparison.

Recorded stages: validation/evaluation/plan; resource creation plus CPU-side
upload/command encoding/submission; wait for completed compute+copy+map; CPU
readback materialization; PNG encoding; durable file replacement. Transfer and
compute are combined in the completion interval, not independently profiled GPU
timestamps. Total completed-render time includes all these render stages. Export
adds encoding and file completion. PNG/disk/CPU-oracle checks occur between warm
samples. GPU always precedes CPU, so ordering/system-noise bias remains. Fresh
application sessions are not OS-cache cold; caches were not purged. Cold entry
includes scene loading and initialization/compilation, excludes process spawn.
No display, interactive scrub, thermal control, power profiling,
AI contention, or professional workload benchmark is claimed.

Explicit resource bytes count input storage, output texture and readback buffer;
the input upload's transient staging/driver allocation is not fully observable.
CPU readback, CPU oracle, PNG staging/compression and allocator/driver overhead
increase process memory. macOS `time -l` records each process's maximum RSS.
An additional 60-second synchronous render/readback loop records completed
frames, latency samples, process peak RSS, device errors and whole-system swap
snapshots. It excludes PNG/CPU oracle/diagnostic accumulation during the loop.
System swap snapshots cannot attribute changes to this process; this is a bounded
stability check, not a leak proof or memory-pressure test.

Logical GPU bytes are not additive dedicated VRAM on unified memory and do not
constitute a physical GPU-memory peak. The 1080p cap is documented in the CPU
review; the prototype has one synchronous job in flight, no admission manager.

See [results](out/gpu/RESULT.md), [raw report](out/gpu/validation-report.json),
[correctness deviations](out/gpu/correctness.json) and
[independent PNG checks](out/gpu/independent-png.json).

## Source and dependency evidence

Inspected on 2026-09-08: [wgpu API documentation](https://docs.rs/wgpu/30.0.1/wgpu/)
and the downloaded pinned wgpu/wgpu-types 30.0.1 crate source for device request,
limits, error scopes, mapping, polling and compute pipeline descriptors. The actual
local source informed API usage where signatures differ from earlier versions.
Cargo.lock pins the full graph; [DEPENDENCIES.md](DEPENDENCIES.md) records declared
licenses. Rust 1.95.0 is task-local; no toolchain/global environment changes were
made outside this prototype. Dependency metadata is not a distribution audit.

Retain wgpu provisionally if correctness/completion gates pass. Revisit after an
optimized CPU baseline, more representative operators and Windows measurements.
There is no measured justification yet for a second direct-Metal renderer. A
Metal-only pass cannot settle cross-backend precision, UI integration, caching,
media throughput, long-duration resource behavior, or release readiness.
