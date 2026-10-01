# External plug-in sandbox plan

> This is the pre-enforcement design record. The macOS frame-worker plan has
> since been implemented for the fixed enrolled registry; see
> [current enforcement and its validation](PLUGIN-SANDBOX-ENFORCEMENT.md) and
> [the 2026-09-26 phase record](PHASE-VALIDATION-2026-09-26.md). The remaining
> analysis, arbitrary third-party, cross-platform, and release-signing gates
> below are still open.

## Current boundary

The Studio host in the local 1.02.22 test app is not App-Sandboxed. Enrolled
macOS frame workers now run in a separately signed App Sandbox helper. Other
frame workers and analysis jobs are not enrolled; strict mode refuses them.
Development builds without the strict policy marker retain legacy execution
with the Studio user's permissions. The v1 manifest's `permissions` list is
descriptive and is not a general permission-to-OS-capability system. The Plugin
Manager's opt-in for third-party packages is a trust choice, not a sandbox.

The shipped worker contracts are Python-based. Image workers receive pixels
and parameters over stdio. Analysis workers receive a selected source URI,
source fingerprint, frame range, parameters, and optional context. Declared
capabilities currently include image read/write, media read, and scratch read /
write. Analysis needs read access to the chosen source and, for Roto Brush,
the installed model/runtime. These are materially different privileges and
should not be granted to every worker by default.

## Recommended direction

Use a separately signed and sandboxed helper service for external workers, with
XPC as the macOS privilege-separation boundary. Keep the Studio host responsible
for UI, project validation, effect graph dispatch, and applying validated
results. Pass image buffers and typed requests over the existing versioned
protocol. Give an analysis worker access only to the source selected by the
user and declared read-only model/runtime assets; give frame workers no media
path by default. Deny network and unrelated filesystem access unless a reviewed
capability explicitly requires it. Preserve cancellation, output-size limits,
timeouts, and host-side result validation.

Do not turn on App Sandbox for the whole Studio app as a shortcut. The app
currently works with user-selected media, project files, plug-in folders, and
app-managed model/runtime paths. Sandboxing the host changes file access and
requires a deliberate security-scoped bookmark and container migration. Apple
documentation notes that child processes inherit the parent's sandbox, while
XPC services are the preferred privilege-separation mechanism. A generic child
process therefore cannot receive a narrower entitlement set just by changing
the effect manifest.

## Acceptance gates

1. Define a permission-to-OS-capability mapping and a deny-by-default policy.
2. Prototype one external color worker in a restricted helper; prove it can
   process pixels but cannot read arbitrary files, write outside scratch, or
   access the network.
3. Prototype one analysis job using only a user-selected footage URL and
   required model assets; prove unrelated files remain inaccessible.
4. Verify helper signing, startup, cancellation, timeout cleanup, crash
   recovery, and upgrade compatibility on the supported macOS release.
5. Add equivalent boundaries for Windows and Linux before claiming the plugin
   API is cross-platform production-safe.
6. Run real-footage Camera Tracker and Roto Brush acceptance plus full-resolution
   worker latency / memory tests in the live application.

Until these gates pass, keep external packages labeled as a developer preview,
retain host fallbacks, and do not describe manifest permissions as enforced.
