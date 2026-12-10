# Workflow preview performance profile — 2026-10-06

This profile measures the current Workflow render path on a task-owned copy of
the user's project. It is a direct renderer benchmark, not an interactive
Studio playback or cache-cadence measurement.

## Input and runtime

The input was
`out/perf-audit-2026-10-06/Firstmotionstudy-recovery.afp`, an isolated copy
with SHA-256
`67a269e3ee8a920cf78b40924dcee3ffa7ddcf720ddce88530afb2617b146e1c`. The
project is 640×360 at 24 fps. Measured frames were 32, 38, and 44, plus a cold
first render at frame 38. Runs used a strict macOS App Sandbox helper and a
temporary plugin registry. Wave (`com.aetherflow.builtin.wave-distort`) and
Hue (`studio.aetherflow.hue`) were enabled and discovered as persistent
workers. The document's turbulence-noise effect used the native fallback:
`com.aetherflow.builtin.turbulence-noise` was not enabled in the actual runtime
preferences. No user preference or Effects directory was changed.

The helper probe exited 134 without output inside the nested tool sandbox. A
host-authorized invalid-worker probe returned the expected exit 65, and the
strict benchmark then completed successfully through the same helper path.
The profiler calls the deterministic renderer directly; it excludes Studio's
queue, preview cache, checkerboard composition, and texture upload.

## Results

| Snapshot | Warm median | Cold first frame | Output comparison |
| --- | ---: | ---: | --- |
| Original reader and workers | 2,018.58 ms | 2,363.84 ms | Reference |
| 64 KiB response reader only | 1,415.27 ms | 1,673.23 ms | Exact f32 and RGBA8 |
| Reader plus Wave/Hue worker hoists | 1,343.49 ms | 1,720.83 ms | Exact f32 and RGBA8 |

The combined change is 33.4% faster than the original warm median. All seven
sampled frame outputs matched exactly at both f32 and RGBA8 output. The
chunked reader reduced the large response-read cost while preserving channel
bits. The worker changes hoist row-constant Wave calculations and per-request
Hue constants without changing the pixel-operation order.

With optimized workers, the Wave native-fallback comparison was byte-exact
for sampled frames 32, 38, and 44. Disabling Wave changed the rendered output;
it is not an equivalent performance baseline. Disabling Hue is likewise a
non-equivalent workload, so those reduced-effect timings are not used to claim
the total gain. The optimized default case still takes about 1.34 seconds per
warm frame. This profile does not show that the cache is fixed or establish
real-time playback.

## Validation and staged app

The full CPU run passed 904 tests, 0 failed and 19 ignored across 65 groups;
the 25-package bundled upgrade rehearsal and strict Clippy/format/build/render
gates passed. Wave's independent oracle passed 2 tests, including 52 edge and
randomized frames. Hue's oracle passed 4 tests across its color modes and
persistent-worker protocol. An earlier package-upgrade test run hit a collision
between parallel test temporary directories; the fixture now uses exclusive
unique directory creation, and the focused package-upgrade cases pass 2/2. No
user Effects directory was involved in that test.

Apple M4 / Metal validation passed 164 correctness cases and a 60-second soak
of 5,761 frames in 60,006.947 ms, with zero device errors. The CPU and GPU
reports match the 975-file source inventory SHA-256
`3855d14630c65b9ceb45e1d6d32766e1f38e53848be12ca30a9f2f88e82b9153`,
captured before the documentation updates.

The fresh local test app is
`out/local-test/perf-optimized-2026-10-06/output/AetherFlow Studio Local Test.app`
(version 1.02.33, bundle ID `org.aetherflow.studio.localtest`). Its main
executable SHA-256 is
`6ccc4e348c014b1dd6c2bf91f494e9b0fcb552e7f162dcb82fd95f7f770313be` and its
nested sandbox helper SHA-256 is
`b5e8c172c694cbff9f70e74264ed3d963aa808e4e646b0d4b60bb5c4ba9654d4`. The
outer app passed `codesign --verify --deep --strict` with an ad-hoc signature.
It contains 25 effect packages, verified Frame/Roto/Camera helpers, and a
441-entry caption install payload (320,218,873 bytes). The optimized Wave/Hue
workers and manifests match the canonical source in both the app's main
Effects directory and the nested App Sandbox helper's Effects directory.

The app was staged but not launched. The currently open app shares a managed
Effects folder that its startup path synchronizes; switching apps should be
done after saving and closing the current session. This run did not test
native GUI interaction, user Library installation, or real-time playback.

Detailed raw profiler outputs and isolated project copies remain under
`out/perf-audit-2026-10-06/`.
