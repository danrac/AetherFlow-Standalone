# Effect Plugin API v1 — developer preview

This is an app-integrated developer preview of AetherFlow's plugin contract.
Nine color effects are listed in Studio from bundled manifests and rendered
through allowlisted host adapters. Third-party persistent RGBA image packages
can now be discovered and explicitly enabled in Preferences; enabled packages
appear in Effects and execute in the shared layer/node render traversal.

## First app-integrated effect

The current manifest-backed color group is Color Gain, Invert, Exposure,
Grayscale, Contrast, Saturation, Hue, Tint and Curves. Manifests supply IDs,
names, categories, units, amount bounds/defaults and the additional editable
Tint/Curves controls. Allowlisted host adapters preserve alpha in both image and
per-pixel paths. The Effects menu is generated from manifest metadata; effect
IDs use the existing document persistence and undo path. Color Gain's live
Properties UI was visually checked in an earlier debug build. This turn's
Studio command regression covers adding the color group and undoing every
addition, but native visual inspection was not run.

## Package and manifest

Each installed package has an `aetherflow-effect.json` manifest. See the
[Channel Gain example](../examples/plugins/channel-gain/aetherflow-effect.json)
and its [worker](../examples/plugins/channel-gain/gain_worker.py), plus the
[External Box Blur package](../examples/plugins/external-box-blur/aetherflow-effect.json)
and [worker](../examples/plugins/external-box-blur/blur_worker.py), plus the
[bundled Color Gain manifest](../examples/plugins/builtin-color-gain/aetherflow-effect.json)
and the manifests in `examples/plugins/builtin-{invert,exposure,grayscale,contrast,saturation,hue,tint,curves}/`.
The manifest declares:

- a stable reverse-DNS ID, package version, name, and category;
- typed ports, parameter schemas and units;
- coordinate and time conventions;
- preconditions, side effects, permissions, and undo behavior;
- a versioned implementation protocol and explicit worker command.

`EffectPluginRegistry::load_directory` reads manifests from direct child package
directories. It does not run workers or treat project/plugin text as permission.
Unknown API versions, ambiguous IDs/schemas, and duplicate plugin IDs fail
closed. `host.builtin.image.v1` selects only a host-allowlisted adapter and
cannot name or launch an executable. `worker.stdio.v1` is the external test
protocol described below.

## Worker protocol

The initial `worker.stdio.v1` adapter invokes one worker for a single image:

1. Host writes a little-endian `u32` header length, JSON header, then packed
   little-endian RGBA32F pixels.
2. Header contains protocol ID, dimensions, rational frame time, and parameters.
   Image values are premultiplied linear RGBA; coordinates use top-left pixel
   edges. There is no implicit color conversion.
3. Worker writes a length-prefixed JSON status. On success it follows with
   exactly one same-size RGBA32F image. Errors use `{code,message}`; stdout is
   protocol-only and diagnostics belong on stderr.
4. Host validates sizes, finite values, framing, protocol version and process
   exit status before accepting the output. External workers have a 30-second
   wall-clock limit and a four-megapixel request/output cap; a timed-out child
   is killed and partial output is discarded.

The executable is invoked directly without a shell. The package's relative
working directory is used for static worker arguments. A real-time bounded
worker pool, interactive cancellation, crash recovery, and renderer/UI
registration are not implemented yet. The deadline and buffer cap bound a
single one-shot operation only. The current protocol is a compatibility proof,
not a playback-performance claim.

## Cancellable analysis jobs

`worker.job.stdio.v1` is the versioned contract for work that analyzes a clip
and returns a structured solve or matte result. The package must declare
`media.read`; the host still starts it only after the user explicitly enables
the package. The host sends one JSON line containing the selected source URI,
source fingerprint, start-inclusive/end-exclusive frame range, rational frame rate, parameters,
optional effect-specific context (for example, a bounded immutable project
snapshot), stable job ID and protocol ID `aetherflow.analysis-job.v1`. Start
requests are capped at 64 MiB and individual events at 16 MiB. Workers emit JSON
lines with the same protocol and job ID: `progress` (`fraction` in 0..1 and a
short message), `result` (opaque JSON value), `error` (`code` and `message`),
or `cancelled`. Stdout is protocol-only; diagnostics belong on stderr.

The host can poll without blocking its UI. Events are bounded to 16 MiB, progress
messages to 4 KiB, and jobs to one hour. Cancellation is cooperative first; a
worker that does not acknowledge within three seconds is terminated. Source
fingerprint and effect-specific result validation remain the adapter's
responsibility before applying edits. The reference
[analysis job package](../examples/plugins/analysis-job-example/aetherflow-effect.json)
exercises progress, result, and cancellation. The [Camera Tracker package](../examples/plugins/camera-solver-job/aetherflow-effect.json)
runs OpenMVG externally and returns raw scene data for host-side quality,
source, and revision validation. Roto Brush now has a trusted package adapter
using the same contract; the adapter invokes the app-installed offline model
runtime and returns bounded matte artifact references for host validation.

`apply_external_image_effect` adapts this worker protocol to Studio's renderer
`Image` value, carrying rational frame time and preserving image role and
metadata. V1 only admits one premultiplied-linear color input/output; normal,
roughness, height and matte data require explicitly typed ports before a worker
can process them. Trusted image effects are connected to the Effects menu and
layer/node render traversal; analysis jobs are connected to the Camera Tracker
and Roto Brush workflows.

## Persistent worker v1

`worker.stdio.persistent.v1` keeps one child alive for sequential frame requests.
Each request uses the same bounded length/header/pixel framing with protocol ID
`aetherflow.effect-worker.persistent.v1`; each response uses the matching ID and
contains one result image. The host serializes requests, validates manifest
parameters/defaults, applies a 30-second per-frame deadline, and kills/reaps a
stalled process. `PersistentEffectWorker::stop` and `Drop` terminate the child.
The request header also carries rational frame time and an `hdr` boolean so
workers can preserve scene-linear values during HDR rendering. Existing workers
may ignore this additional header field.
The `channel-gain-persistent` package and regression exercise two frame requests
through one unchanged process ID plus stalled-worker teardown.

Studio integration uses this persistent protocol for effect packages. The
Effects folder defaults to the application preferences directory under
`Effects`; packages are direct child directories containing the manifest and
worker. Scan reads metadata only. Bundled packages are enabled on first launch
after byte-for-byte provenance verification. Third-party packages require an
explicit trust decision in Plugin Manager, recorded in application preferences.
Startup selections apply after restart. A worker starts only when an enabled
effect is rendered. Disabled or missing plugins fail
rendering with an effect-plugin error instead of silently changing the image.

The integration test exercises package discovery, disabled refusal, enabling,
the actual composition render traversal, serialization/reopen, and expected
worker pixels. The Plugin Manager now owns folder scanning, startup enablement,
and Python selection; discovery is metadata-only and changes take effect on
restart. Its live UI has not yet been visually accepted in this session, and
real playback performance has not been remeasured. The runtime still executes
with the user's permissions and has no OS sandbox or complete manifest
permission enforcement.
Requests serialize per worker without holding the registry lock. A 30-second
frame deadline and four-megapixel cap are not equivalent to responsive
cancellation. Treat
this as a development preview for trusted packages, not a production-safe
third-party runtime.

## Trust and safety limits

The worker is an external process, **not an OS sandbox**. Once explicitly run,
it has the permissions of the AetherFlow user. V1 does not enforce the manifest's
permission declarations, and users must not install or run untrusted packages.
The app does not execute workers merely because a project references an effect.
Before third-party runtime loading is production-ready, add an OS sandbox (or a
separately reviewed constrained runtime), enforce declared permissions, and
validate the Plugin Manager trust and restart flow in the live app. The current
manager provides explicit opt-in for third-party packages but is not itself a
sandbox. Do not load native Rust `cdylib`s as plugins: Rust has
no stable cross-version binary ABI.

## Validation and next work

The `plugin_api::tests` cover API mismatch, duplicate IDs, typed defaults and
bounds, metadata-only registry loading, premultiplied image behavior, straight
RGB pixel behavior, image-worker parity, HDR context, renderer integration,
parameter validation, timeout teardown, persistent process reuse, and
analysis-job progress/result/cancel behavior with explicit trust gating.
External worker packages cover all 20 ordinary rendered image effects: nine
color effects, Blur/Glow, four generators, three distortions, and two keyers.
The eight pre-plugin color IDs route through those same color packages when
trusted, while remaining serialized unchanged for existing documents.
Camera Tracker and Roto Brush now dispatch through trusted analysis-job packages
when installed and enabled. The host still validates results and owns undoable
project application; Roto uses the app-installed model/runtime and Camera
Tracker uses OpenMVG. The latest `python3 tools/validate.py` run passed 458 Rust
tests (0 failed, 18 ignored) and four synthetic Python worker tests. Strict
Clippy, release CLI build, reference renders, independent PNG checks,
invalid-frame refusal, and deterministic repeats passed. Real model/solver UI
acceptance, GPU, Windows, and release acceptance remain NOT RUN. The Plugin
Manager's live layout and package trust/install/restart flow are not visually
verified in this session because the Mac desktop is locked. External workers
still run with the user's permissions; OS sandboxing, complete permission
enforcement, renderer cancellation, crash recovery, and full-resolution
performance qualification remain open.
