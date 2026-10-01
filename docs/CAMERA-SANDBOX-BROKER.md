# Strict Camera solver broker

When macOS requires sandboxed plug-in execution, Camera solving uses the
separately signed `AetherFlowCameraSandbox.app` helper. Studio decodes and
identifies the source frames, then sends only sampled PNG pixels, local frame
ordinals, and bounded numeric solver settings over a length-prefixed
stdin/stdout protocol. Project paths, layer IDs, and the user-selected runtime
path are not sent to the helper. The helper accepts only enrolled OpenMVG
resources from its own bundle and invokes fixed solver stages with generated
scratch paths. Solver child processes receive an empty environment except
`LC_ALL=C`, null stdin, and log-only stdout/stderr; application environment
values are not forwarded. At helper entry, Darwin `closefrom(3)` closes any
host-inherited file descriptor beyond protocol stdio before the solver opens
files or creates child processes.

The broker accepts 3–48 frames, 8-bit RGB/RGBA PNGs no larger than 960 pixels
on either edge, and limits aggregate encoded inputs, decoded RGBA pixels, and
scene JSON to 64 MiB each. Solver scratch output is capped at 512 MiB and the
job has a 30-minute deadline. The normal UI samples at a 640-pixel long edge.
Requests outside these bounds fail; frames are never silently dropped.

Strict-mode availability is checked asynchronously from the app's enrolled
helper hash, code signature, sandbox identity, and per-resource manifest. If
verification fails, Camera analysis is disabled with a concise status. There
is no unrestricted fallback in strict mode. Legacy mode retains the existing
direct solver path and user-selected runtime behavior.

This implementation is for local evaluation. OpenMVG and copied Homebrew
dependency redistribution/license review is pending; the package manifest
records that status. No public distribution or license-clearance claim is
made here.

## Native acceptance probes

`tools/camera/test_sandbox_helper_native.py` runs the deterministic synthetic
8-view fixture, checks the helper's framed response, and can run bounded
malformed-path and SIGTERM cancellation probes. The cancellation probe checks
that the helper's process group exits and its app-container scratch directory
is removed. `tools/camera/package_native_probe.py` builds a separate,
test-only probe app; it is not included by the production helper packager. Its
App Sandbox launcher and inherited-entitlement child attempt to read a
harness-owned canary, create a fixed `/Users/Shared` canary, and connect to a
listening loopback port. The native harness expects all access to be denied
and removes its own canary afterward. These checks verify macOS sandbox
behavior separately from protocol rejection and signature metadata.
