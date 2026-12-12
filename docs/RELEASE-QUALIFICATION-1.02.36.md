# 1.02.36 updater bootstrap prerelease

The published 1.02.35 Mac release remains unchanged. This record covers the
1.02.36 bootstrap prerelease packages; it does not establish full Windows
model parity or publication of an application update offer.

## Application updates

Apple silicon Mac and Windows x64 use pinned Velopack 1.2.161. Launch checks
fetch metadata only; downloading and installing require explicit choices.
Installation goes through Save / Discard / Cancel and refuses active project
or runtime jobs. Models/preferences use directories outside the SDK app root.
Windows downloads verify a staged cache before publication and avoid the SDK's
non-atomic pre-install rewrite of Update.exe.

Both native private SDK fixtures passed 1.2.36 → 1.2.37 installation, replacement
and restart, with model/preference sentinels retained through removal. The
Windows target package was
`db5a28c1153227c49a191294b8cb8e2eeee9f4dc49ab56b91e849774f99c1d87`.
[Windows lifecycle CI](https://github.com/danrac/AetherFlow-Standalone/actions/runs/48932502002).
These are mechanism fixtures, not an installed shipping-app upgrade or Windows
GPU/UI acceptance.

The official preview feeds are public and initialized with empty Assets arrays.
The live Mac SDK copy checked them and displayed current without a bootstrap
warning or download/install offer. No application package has been offered
through these feeds. Existing application downloads need one manual bootstrap
installation before they can use this feature.

## Windows captions

The active catalog pins the model-free runtime 1.0.2, SHA-256
`1132a39a69b480d9caadb67a5b2ba24431d856b52cac9e514d6961a6a280f4bd`,
93,363,056 bytes. PyAV 18.1.1 and canonical Windows native-library paths replace
the withdrawn decoder/path behavior. Complete codec notices accompany the
qualified native binaries; the notice-only derivation preserves every qualified
nonnotice byte. Earlier immutable 1.0.0/1.0.1 manifests are retained for safe
owned-package upgrades. Models remain upstream downloads.

[Production Windows acceptance](https://github.com/danrac/AetherFlow-Standalone/actions/runs/48939925314)
passed from a fresh marked profile: anonymous public download, install/bind,
real English speech and Spanish translation, new-process restart persistence,
and idempotent reinstall with no download events. Both speech runs had WER 0.
Both Spanish results exactly matched the independently reviewed full sentence
ending “gracias por ver.” Cue ID, 500–4,320 ms bounds and Spanish language were
preserved. The worker SHA-256 was
`fd3fb60202beb8abed0a16bcd1773744dbac28be6ea5ada07cbe246d904d495a`.
CPU-dispatch overrides were unset; no Python/pip or development fallback was
available on the harness PATH. See [oracle scope](WINDOWS-CAPTION-ORACLE.md).

The harness was unoptimized Rust, so its 510-second first install and
147-second idempotent verification are not shipping-app performance results.
The actual editor candidates use normal release optimization. This is hosted
Windows CPU/API acceptance, not clean-machine or interactive editor acceptance.

## App candidates and UI

The final Mac SDK package passed Developer ID signing, notarization, stapling,
strict/deep verification and enabled Gatekeeper checks after fresh full-package
and portable extraction. Qualified helper bytes were preserved. The published
movie helper is explicitly reused after both Swift source hashes matched.
The final portable ZIP SHA-256 is
`ddcc2da002960a03c26d03c1253c7091d98ef743613cf20779207248872099fc`.

The earlier signed SDK copy passed live Help/Preferences update checks,
standalone Runtime Manager inspection and normal Quit/Discard in an owned VM.
The Preferences overflow found at 1024×768 was fixed; a separate ad-hoc UI copy
then scrolled to fully readable caption controls and checked the public feed.
Final signed executable
`886eca1be94e0b39327a88bac98cea983049fa856c4822a16a1a6c1676a366af`
passed guest signature/notarization checks and the final bounded live GUI retest:
launch, Help update check against the public empty feed, Preferences scrolling
to all caption controls at 1024×768, readable four-card Runtime Manager, and
normal Quit / Discard to Finder. No models were installed in this UI check.
These observations are distinct; no fresh clean-machine or anonymous
application-download acceptance is claimed for 1.02.36.

The Windows candidate at `c96ff22` passed native optimized compilation, the
required real Studio SDK-bootstrap check, model exclusion, six AMD64 executable
and full/portable equality checks, feed identity, and independent checksums.
Its Setup SHA-256 is
`b8d10d64a968f69baf3845b6b22286ae89472784b3170cdd7f8e041c715315f0`.
It is unsigned; no Authenticode, SmartScreen, live Windows UI or current-binary
GPU acceptance is implied.
[Windows candidate artifacts](https://github.com/danrac/AetherFlow-Standalone/actions/runs/48939267425/artifacts/16601884161).

## Source evidence and remaining boundaries

Full source validation passed 1,609 Rust tests, zero failures and 610 intentional
GPU/development ignores, plus formatting, strict Clippy, release build and
independent render/refusal/repeat checks. The serial run inventory was
`eb935569e0981ec0a84cb36f7cf1b75f9926a0258bb1a74c6ea1999aff4ee001` at
`c6c569e`. An earlier parallel run had an intermittent process-group cleanup
failure; its isolated unchanged test and the full serial suite passed. Later
caption lineage/permission changes passed 33 focused tests; UI layout changes
passed strict Clippy and the actual scroll check. Finite Spanish-equivalence
negative tests passed separately. Do not treat these as one identical snapshot.

Real Metal validation passed 164 correctness cases and 6,479 frames over
60.003 seconds with zero device errors, inventory
`1072438fac6c020c5249747a15fed91dab6b7e9afe54c6e00c8eb022b976c91e`.
Later changes concern Windows runtime data, ownership, testing and UI layout;
no new CUDA or DX12 result is claimed from that Metal run.

Windows Roto processing remains unavailable. The contributor's FLUX CUDA
candidate has reported RTX 5080 output evidence, but distribution enrollment,
an independently reviewed image baseline and a Studio Image Generator job are
still required. Qwen/Storyboard and other additional model families retain the
limits in [Windows models](WINDOWS-MODELS.md).

## Publication record

The 1.02.36 prerelease publishes the reviewed Mac ZIP, unsigned Windows Setup
and portable ZIP, the matching SDK packages, checksums and review record.
Installer bytes remain those identified above; subsequent source changes were
acceptance tests and documentation, with no production-code difference from
the Windows build source. The preview feeds stay empty pending shipping-app
upgrade qualification. Publication does not change the remaining boundaries.
