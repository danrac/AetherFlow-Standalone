# Roto strict-broker implementation status

> **Current boundary (2026-10-03):** This is historical helper and protocol
> evidence; it is not acceptance of the current app bundle. The current dirty
> source includes the strict broker and worker paths, and the validation run
> today passed their bounded worker/broker lifecycle checks. The staged 1.02.33
> app manifest omits the Roto helper. The two-frame synthetic inference probe
> below is not full-footage, interactive, or installer acceptance. No current
> source-matched app rebuild/install was performed. See the
> [audit matrix](IMPLEMENTATION-AUDIT-2026-10-03.md#tracking-roto-captions-rendering-and-operations).

This checkpoint adds a CPU-only Roto path for `MacOsSandboxRequired` policy.
Studio starts a bounded capability probe on a background thread, caches the
result for the session, and only enables analysis after the app-enrolled helper
identity, modification time and SHA-256, signed helper bundle, worker digest,
model digest, and exact model manifest have been verified. Missing or changed
helper data leaves the controls unavailable with an explicit message. Strict
analysis calls `analyze_brokered`; it never falls through to the user-selected
runtime or the legacy scratch-file protocol. Legacy mode remains unchanged.

The optional `--roto-helper-app` packaging input verifies the helper's deep
signature, entitlements, worker/model hashes, and enrolled model manifest,
copies it to `Contents/Helpers/AetherFlowRotoSandbox.app`, and writes the helper
digest into the host app's sealed Resources. The packager rechecks that digest
after signing the outer app. The installer test pipeline repeats the helper
and digest checks against the expanded PKG payload.

## Evidence

- `roto_broker::tests`: 11 passed, including protocol caps, malformed and
  trailing data, cancellation, and missing/tampered/wrong-model enrollment.
- `roto_ui::tests`: 7 passed, including the fail-closed capability gate and
  existing stale-result/undo checks.
- The final signed helper at
  `out/prototype/AetherFlowRotoSandbox-Final-20260927.app` passed a native
  multiframe CPU inference probe: two 256×256 frames and 393,216 result bytes.
- A source-matched rebuilt runtime passed the macOS App Sandbox denial probe:
  outside reads/writes, outbound network, inbound sockets, and cancellation
  were denied/handled as expected. The existing runtime cache was unchanged.
- A disposable clone of the verified 1.02.26 test app retained the same Roto
  helper SHA after outer signing. A local PKG expanded to a payload whose
  nested helper signature and host-enrolled helper digest verified. Neither
  smoke package was installed; this does not validate the current source's
  full application bundle or installer release candidate.

## Remaining acceptance

The new Rust/UI source still needs the coordinated combined validation and a
fresh test app/PKG built from that exact source snapshot. Native Studio UI
analysis has not yet been exercised through the current build. The helper
acceptance is CPU-only and limited to the small synthetic two-frame input;
production-length, camera-tracker, broad quality, resource ceiling, and
Developer ID/notarization gates remain unclaimed. Camera Tracker remains
unavailable in strict mode; no unrestricted fallback is provided.
