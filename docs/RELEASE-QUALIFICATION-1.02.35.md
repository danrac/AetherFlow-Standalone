# Release qualification — 1.02.35 development preview

The final candidate adds source-enrolled automatic caption upgrades and the
focused modal-field Select All correction. The source, signed application and
live results below describe that candidate. Earlier candidate receipts are
identified separately; they do not qualify replacement application bytes.

The [AetherFlow repository](https://github.com/danrac/AetherFlow-Standalone) is public. Reachable Git history was checked before changing visibility; model weights, credentials and private signing keys remain outside Git. Application and runtime release archives contain no model weights. Runtime Manager downloads pinned model files directly from upstream and keeps them outside the signed application, under per-user Application Support by default. See [automatic installation](AUTOMATIC-MODEL-INSTALLATION.md) and [caption downloads](CAPTION-DOWNLOADS.md).

## Exact source and application

Final source validation passed **1,582 Rust tests, zero failures and 610 ignored tests across 91 result groups**, strict all-target Clippy, formatting, release build, independent reference pixels, invalid-frame refusal and byte repeatability. Final GPU validation passed **164 correctness cases and a 60.006-second soak**, completing **6,237 frames with zero device errors**. Both reports identify the same frozen source inventory:

`7a92516843179c2140c1ddbcbd0095c142eb8a68821bd91e6c535e9faf613239`

Evidence is `out/validation-report.json`, `out/gpu/validation-report.json` and
`out/gpu/soak.json`. Subsequent qualification-document updates do not change
production code or the staged application.

The final model-free candidate is
`out/notarization/editor-10235-caption-upgrade/AetherFlow.app`, signed by
Developer ID team `PJDAZUMP73`. Apple accepted notarization submission
`597e41ac-de6a-4bf8-9404-ce5c7a8367d6`; its ticket is stapled. The full notarizer
passed strict/deep signature verification, stapler validation and Gatekeeper
assessment. Its final application inventory is:

`3fbc6ab859cb1380103a6e933669fb14844ad89ac1f4f1ed13ff6060216a46f6`

The signing and launch-readiness receipts are
`out/notarization/editor-10235-caption-upgrade/AetherFlow.signing.json` and
`launch-readiness.json`. The Studio executable SHA-256 is
`6d5b4f44f069003a71d48cc92869c8c6c62cd7bc37ea3787179f62440c10f904`.
The published [1.02.35 prerelease](https://github.com/danrac/AetherFlow-Standalone/releases/tag/v1.02.35) is bound to source commit `6c49245a85c0aea53cd412646c0dc61707675ea8`. Its ZIP is **187,480,499 bytes**, SHA-256 `55efe6d4d9bee16627e71b68fef002da75db7ec2039f1ef6762d3d7e6dfdb9f1`. Fresh extraction preserved all 7,335 inventory entries and passed ZIP CRC, the model guard, strict/deep signature, notarization, stapler and enabled Gatekeeper checks. Evidence is under `out/releases/v1.02.35-6c49245a85c0`. The earlier `editor-10235-no-jit` ZIP receipts qualify only that earlier candidate. Post-publication documentation and metadata follow-ups do not change the shipping ZIP or its source tag.

## Runtime and model acceptance

- **Final Roto, physical Apple M4 / macOS 26.5.2:** the exact final signed helper passed the MPS probe in **0.84 seconds** and the original two-frame 256 × 256 fixture in **3.76 seconds**, producing 131,072 selection bytes with inherited FD 4096 under soft limit 256. The signed-parent production broker test passed in **16.11 seconds**: the first frame appeared, cancellation returned `Interrupted` before the second frame, scratch was removed and the helper process group was reaped. Model, helper and worker hashes matched enrollment; CPU fallback was disabled. Original 120-second probe, 300-second multiframe, 150-second first-output and 10-second cleanup bounds were unchanged. Post-test strict/deep signatures passed and shipped helper hashes remained unchanged. This establishes cancellation and cleanup, not immediate GPU-kernel preemption or artistic alpha quality.
- **Roto packaging correction:** an earlier hardened helper was killed during an optional Numba/LLVM executable-memory allocation at startup. The corrected GPU-only frozen worker excludes those CPU reference dependencies. The final signed helper passes startup and the physical model tests above without adding JIT entitlements. Earlier invalid-page crash reports are preserved.
- **FLUX:** the production installer fetched all 12 official files (4,619,700,724 bytes), verified their sizes and hashes, installed and bound the signed private runtime, and selected FLUX. Both 128 × 128 and 512 × 512 image jobs matched enrolled output hashes using native MLX Metal, with CPU image conversion forbidden. Mid-transfer cancellation and transaction cleanup passed.
- **Captions, host:** the signed production package installed both components, fetched upstream Whisper, VAD and Helsinki sources, converted translation locally, and passed transcription and translation with zero errors on the independent 11-word fixture and preserved cue identity/timing.
- **Captions, anonymous clean VM:** a newly cloned official Cirrus Tahoe image, pinned to OCI digest `eeec54bfe1f076e27786c5d92b89187a05b1d109b5071eb2dcdf02d596e34640`, ran macOS 26.6.2 arm64 with 4 GiB RAM and two CPUs. It had no AetherFlow library, provisioned Python environment, Homebrew, developer tools, service credentials or host mounts. The production API fetched the final signed runtime anonymously from public GitHub and all models upstream, with **no archive or model preseed**, and installed/bound both components in **159.48 seconds** under normal per-user storage. Actual transcription and translation then passed with zero word errors, valid word times and exact preserved cue IDs/times. Strict/deep signature and notarization verification passed on the installed runtime.


The model-free runtime releases are public nonlatest prereleases, so they do not replace the editor in GitHub latest-release discovery. Their finalizers validate signature, stapled ticket and Gatekeeper assessment both before packaging and after extracting the actual release TAR. Model weights are never hosted in these releases.

Final physical Roto evidence is
`out/qualification/roto-caption-upgrade-10235/qualification-summary.json` and
its fixture logs. The final helper SHA-256 is
`a5ab57bd747e85b0bbb812f52c12354fd1c51203a07db042eae1715a76a7f96d`;
the frozen worker SHA-256 is
`25a0bb31a84c90a68ad1972b6ea6c61a9643bffcafc1990a400357fd007b5eb1`.
The checkpoint was explicitly reused from the verified official cache and bound
in a marked instrumentation profile; this is not a fresh model-download claim.
The same-team signed test parent is instrumentation, not the shipping GUI.
Final anonymous caption evidence is `out/clean-machine/final-caption-public-summary.json` and its complete JSONL. Signed host runtime evidence is under `out/flux-distribution` and `out/caption-download`. These local evidence and cache directories are excluded from Git.

## Final live UI acceptance

The final application was exercised against separate task-owned clones of the
known 441-entry caption predecessor. The original user library was preserved.

- **Upgrade cancellation — PASS:** the actual UI cancel action and normal UI quit left the complete predecessor bytes and metadata identical to the prestate. No download/install staging or owned installer processes remained. A verified content-addressed runtime archive was retained as an allowed cache. Evidence: `out/caption-upgrade-live-20261211-165333/actual-ui-cancel-receipt.json`.
- **Automatic upgrade — PASS:** the actual UI upgrade completed with both operations retained. Independent verification found the exact current 442-entry receipt, 306,734,032 file bytes, no entry mismatches or unexpected paths, and no changes to the original user library. The installed runtime passed strict/deep signature, notarization, stapler and no-cache Gatekeeper checks as Notarized Developer ID. Evidence: `out/caption-upgrade-live-20261211-165333/actual-ui-upgrade-finish-receipt.json`. The subsequent live inference and render checks are recorded below.
- **Native modal Select All — PASS:** with a Preferences text field focused, native Edit → Select All allowed replacement of `opacity` with `rotation`. The project title remained visibly clean. The automated regression independently checks whole-field replacement and an unchanged project document while modal document actions stay disabled.

- **Live caption inference and publication — PASS:** the final signed app transcribed the independent seven-second audio fixture, reviewed and accepted the English result, translated it to Spanish, and switched saved languages. Independent saved-data verification found the expected English and Spanish text in the same `cue-1`, with the exact **500–4,320 ms** cue range preserved. Repeated publication retained one caption layer, unique layer IDs and one published asset; the test composition used an 8 px caption font. Evidence: `out/ui-acceptance-10235-caption-upgrade/actual-gui-caption-data-receipt.json`.
- **Live PNG render — PASS:** the GUI render queue completed **49 frames, 0–48 at 24 fps, 320 × 180**. Independent decoding verified every PNG's dimensions, CRC and sRGB chunks, the hand-authored frame-zero colors, no caption pixels through frame 11, and the expected caption region from frame 12 (500 ms) onward. Evidence: `out/ui-acceptance-10235-caption-upgrade/actual-gui-png-export-receipt.json`. This two-second export verifies the caption start and rendered region; it does not reach the 4.32-second cue end or establish glyph-by-glyph OCR accuracy.
- **Save, restart and normal quit — PASS:** the saved task-owned project reopened cleanly in the same isolated profile with one caption layer and the managed model folder intact. The exact signed application quit normally with status 0 before and after restart. After restart the summary caption card displayed **Detected**, while Advanced Captions displayed **READY** with both operations **Available**. Verification display state is session-scoped; persisted files are not a remembered inference qualification.
- **Bounded menu and dialog inspection — PASS:** all nine native top-level menus were inspected and readable. New Solid → Cancel preserved the clean project, the native Import chooser opened, Quick Guide opened, and Plugin Manager opened with a readable long scrolling list. Runtime Manager's wide two-column layout and the narrow single-column view reached through Preferences were checked. These are the actions actually exercised, not exhaustive acceptance of every menu command or dialog.

**Anonymous public Safari download and normal Finder launch — PASS.** A newly cloned vanilla macOS 26.6.2 arm64 VM, with 4 GiB RAM and two CPUs, opened the public release without signing in and downloaded the attached ZIP through Safari's normal Allow flow. The archive matched the published size and SHA-256. Genuine Safari quarantine remained on the archive, extracted app and installed copy under `~/Applications`; no quarantine attributes were created or removed. Strict/deep signatures, notarization and fresh enabled Gatekeeper assessment passed. Normal Finder open displayed the standard internet-download confirmation stating Apple checked the app and detected no malicious software; choosing Open launched version 1.02.35. Welcome dismissal and Window → Runtime Manager then showed the default `~/Library/Application Support/AetherFlow/Models`, 0.0 MiB, 0/3 ready and four readable install actions in two columns. No Open Anyway, per-app exception or bypass was used. This establishes public delivery, trust and first-launch UI; no fresh GUI model inference in this guest is claimed.

Evidence is `out/clean-machine/public-safari-live-ui-receipt.json` and `public-safari-download-trust-receipt.json`. Independent anonymous curl transport also returned HTTPS 200 with the exact ZIP size/hash and normal TLS verification; its receipt is `out/public-download-10235-anonymous-curl/HTTP-TRANSPORT-RECEIPT.json`. The bounded prerelease live and public-delivery checks above are complete.

Known UI limits remain: Quick Guide contains two older menu-instruction labels;
Plugin Manager's accessibility surface exposed its container rather than the full
scrolling item list, so its readability was checked by screenshot. Unperformed
checks such as applying every effect, all undo paths, other creation dialogs and
a full live FLUX generation workflow are outside this acceptance scope. Backend
inference, independent GPU validation and offscreen widget tests remain separate
evidence from the live actions above.

## Earlier clean-system and live evidence

An earlier signed editor candidate passed guest trust and CLI launch checks after
the user approved changing the vanilla VM's Settings policy from App Store only
to App Store and known developers. Assessments stayed enabled; no private policy
database changes, per-app exceptions or assessment bypasses were used. Evidence:
`out/clean-machine/final-corrected-policy-launch-summary.json`. That receipt is
not a fresh guest acceptance of the replacement final application above.

The earlier corrected signed Roto helper passed MPS operator admission in the
VM, but full temporal model work returned a controlled `RuntimeError` at both
4 and 8 GiB. At 8 GiB it produced a seed preview but did not complete. Those
failures and the VM disk remain preserved independently of the successful
physical-host checks; no guest full-model claim is made.

Earlier live checks established foreground Finder launch, welcome dismissal,
the two-column Runtime Manager layout, speech search, fresh installation,
cancellation and restart persistence. The final candidate's caption, render and restart results are recorded separately above. An earlier app refused the intact
old caption package; the final candidate now supports the enrolled predecessor
upgrade tested above. Modified or unknown package trees are refused and kept
intact. FLUX installation and generation were verified through production APIs,
not a full live-button generation workflow.

## Preview scope and release handoff

Bundled documentation reflects its staging snapshot. Current qualification is maintained here without rewriting signed app resources. The public prerelease, its original source tag and ZIP remain unchanged by this documentation follow-up. The bounded checks above do not establish comprehensive GUI/artist acceptance or full model inference on every supported machine.
