# Release qualification — 1.02.35 development preview

This source follows the [1.02.34 preparation record](RELEASE-PREPARATION-2026-12-11.md).
Its old app hashes and validation inventory do not qualify the new source.
The repository is now public: [AetherFlow Standalone](https://github.com/danrac/AetherFlow-Standalone).
Full reachable Git history was checked before the visibility change; model
weights, private signing keys and credentials remain outside Git.

## Automatic installation

Runtime Manager now installs SAM, combined FLUX runtime/models, a runtime-only
MFLUX package, and speech/translation components. Models default to per-user
Application Support and remain outside the signed app. Runtime archives contain
code; weights come directly from pinned upstream sources. See
[model installation](AUTOMATIC-MODEL-INSTALLATION.md) and
[caption downloads](CAPTION-DOWNLOADS.md).

The current catalogs pin the final Developer ID-signed, notarized and stapled
runtime archives. Original ad-hoc and failed signing attempts are preserved
locally and are excluded from the final release packages.
Runtime releases must be prereleases with `make_latest=false` so they do not
replace the editor in GitHub's latest-release discovery.

## Evidence collected

- FLUX: downloaded all 12 official files (4,619,700,724 bytes) into a fresh cache,
  with exact size/hash checks and mid-transfer cancellation. A production install
  transaction extracted, enrolled and bound the frozen runtime and those models,
  then selected FLUX. Both 128 × 128 and 512 × 512 jobs using the installed private runtime and freshly
  downloaded models matched their enrolled SHA-256 outputs (18.69s and 20.26s).
  Both reported native MLX Metal, with CPU image conversion forbidden. No
  development runtime or CPU image fallback was used.
- Captions on the host: actual production install downloaded upstream Whisper,
  VAD and Helsinki translation sources, converted locally, installed and bound
  both components, and completed the independent phrase workflow with zero word
  errors and preserved cue IDs/timing.
- Fresh macOS VM: official Cirrus vanilla Tahoe image, OCI digest
  `eeec54bfe1f076e27786c5d92b89187a05b1d109b5071eb2dcdf02d596e34640`,
  macOS 26.6.2 / arm64, 4 GiB RAM, no developer tools, Homebrew or model cache.
  The acceptance harness used normal per-user storage with no profile override,
  mounted source, development runtime or injected GPU capabilities. Only the exact
  model-free caption archive was preseeded because it is not published yet;
  model sources were downloaded upstream. Installation/binding passed in 114.51s.
  A 120-second SSH transport timeout interrupted observation after installation;
  a separate caption-job run then passed: zero errors on the 11-word phrase,
  in-range word times, Spanish translation and exact preserved cue ID/time range.
- The VM's native Metal probe completed 1,024 independent integer checks with
  zero mismatches. Its Apple Paravirtual device lacks Metal 3/4 family admission;
  the probe does not establish MLX/MPS model compatibility. FLUX refused the
  VM's insufficient physical memory in 0.017s before downloading model files.
- UI evidence: actual production widgets rendered through Metal at 1000px and
  360px, including installation states, plus pointer-driven action/cancellation
  tests. This remains separate from live desktop acceptance.

Local evidence is under `out/flux-distribution`, `out/caption-download` and
`out/clean-machine`; these logs and model caches are not Git content. The
instrumented harness SHA-256 for the VM run was
`5ad87ef5d27a70ac380a4f6dcb5d2b00f736491799e2fb6b91eaa0c5aa6d03f4`.

## Source validation and signing setup

Full source validation passed: **1,575 Rust tests, zero failures, 609 ignored
across 91 result groups**, strict all-target Clippy, formatting, release build,
independent reference pixels, invalid-frame refusal and byte repeatability.
The validation source inventory is
`835feaf82d9af6535093a17e5550e9787d884e549090c00d4402b28a06c577d8`.
A regular feature-admission test initially referenced an ignored local recovery
project; it now uses the existing tracked fixture with all assertions retained.
The failed attempt is retained locally alongside the successful rerun.

Installer shutdown ownership is complete. Twenty-five UI tests and seven shared
backend regressions passed, including real process-group cancellation/reaping,
output limits and timeouts. Finalizers require notarization by default and
revalidate app signatures/tickets after extracting the actual runtime TAR.

A matching Developer ID Application certificate/private key is installed and the
notarization Keychain profile authenticates successfully. Initial signing attempts
timed out waiting for local private-key authorization; they are preserved locally.
The key is now authorized. Apple accepted both final runtime apps with no issues
in their notarization logs. Both apps have stapled, validated tickets and pass
Gatekeeper assessment. Finalizers repeated those checks after extracting the
actual release archives. The caption builder also removes redundant flattened
Python framework aliases while retaining its private standalone Python library;
actual conversion, transcription and translation passed after this change.

Native GPU validation passed 164 correctness cases and a 60.005-second soak:
6,638 completed frames, zero device errors. Its source inventory is
`5bd0345bb0e61358d6575d4e7ab4929b9e8a2cb85f97a1a70854b16803fe4933`.
Rust, shader, native-helper and test sources matched the CPU inventory; their
only differences were CI metadata, this qualification document and ignored
Finder metadata. Final runtime catalog pins were updated afterward; final source
validation is being rerun against those pins before editor staging.

Both final signed runtimes passed production host installation and jobs in new
marked profiles. Only their exact unpublished code archives were preseeded.
FLUX reused the previously real-downloaded model cache and reverified it; both
Metal image sizes matched their expected hashes with CPU conversion forbidden.
Caption model sources were downloaded upstream again; installation took 230.707s,
and transcription had zero phrase word errors with translated cue timing retained.
These cache-backed code-delivery checks do not claim anonymous public downloads.

## Remaining release gates

1. Publish only the final code archives and verify anonymous public downloads.
2. Build and qualify the exact model-free editor candidate, including live menus,
   default-folder install/cancel/restart behavior and actual model jobs. Notarize
   that exact app and validate its packaged/extracted ticket.
3. Exercise the final public download path on a clean system. Current VM API tests
   are preliminary dependency evidence, not physical-clean-Mac acceptance or
   proof of the main GUI executable's Gatekeeper behavior.

No final 1.02.35 app release or notarization success is claimed by this record.
