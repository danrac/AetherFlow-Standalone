# Building and posting a release

AetherFlow's download home is [GitHub Releases](https://github.com/danrac/AetherFlow-Standalone/releases). The repository is currently private: downloads require repository access. The existing `v0.21.0` prerelease is a historical alpha; use its attached app ZIP rather than GitHub's automatically generated source archives if installing that build. Its feature and validation evidence does not apply to later source.

Application releases contain the app, helper runtimes, bundled effects, and third-party notices. Model checkpoints are separate downloads selected in Runtime Manager. Keep user data and models outside the application bundle so replacing an app preserves them. Models are never attached to an app release or committed to Git. The 1.02.34 preview requires Apple Silicon macOS 26.0+ and was validated on Apple M4 / macOS 26.5.2. Staging inspects all Mach-O deployment targets and raises the app minimum to the highest native dependency requirement; it does not reuse a historical template minimum. Windows packaging is not validated.

## Prepare the candidate

1. Update `APP_VERSION`, release notes, and affected user documentation. Keep the stable release identity `org.aetherflow.studio`, and increment the numeric `CFBundleVersion`. Commit all intended source, including worker source archives; exclude weights, environments, build products, and private evidence.
2. Run `python3 tools/validate.py`, `python3 tools/validate_gpu.py`, and the applicable native media/helper checks. Build the application from that exact source. The old `package_alpha.py` and development template pipelines are historical/local tools, not a fresh-clone public build pipeline.
3. Build Roto runtime and sandbox helper with `tools/roto/build_runtime.py` and `tools/roto/package_sandbox_helper.py --without-model`. Include the frozen runtime, enrolled model manifest, notices, and external-model transport; do not copy SAM weights. Other model-dependent tools need equivalent model-free runtime packaging and accepted downloads before being advertised as one-click ready.
4. Stage a versioned application with fresh executables, current effect packages, native sandbox helpers, notices, and worker sources. Inspect and launch it under a clean user profile. Exercise app installation, Runtime Manager model download/binding, relaunch, and an actual model-backed operation. A development machine's cached models do not establish fresh-user acceptance.
5. For trusted distribution, sign nested code inside-out with Developer ID Application, preserving each helper's sandbox entitlements. Notarize and staple the application; verify Gatekeeper acceptance. Current local ad-hoc builds do not establish this trust. Do not use `codesign --deep` to rewrite helper entitlements.

### Local review identities and external-drive privacy

Local artist review builds are currently ad-hoc signed and may request removable-volume access again after each rebuild. macOS can prompt the first time the app reads an external drive, including configured model and workspace files. Give the prompt a specific, truthful purpose via `NSRemovableVolumesUsageDescription`: projects/media, configured local AI models and plug-ins, and the chosen workspace. The description does not grant access or suppress the system prompt.

When an explicitly approved project-controlled Apple code signing identity becomes available, a stable **separate review channel** can use a single review bundle identifier, incremental build versions, and the same legitimate signing authority across updates. Keep release identity `org.aetherflow.studio` separate. Sign nested code inside-out with each helper's exact entitlements, and verify the candidate's signature and designated requirement against the previous approved channel build before replacement. Keep rollback archives and isolated profiles outside the active app. A new signing identity/channel still requires the user's first normal macOS permission approval; permissions are never promised to transfer across identities.

Changing the bundle identifier alone does not make ad-hoc code stable: its designated requirement is tied to the particular code version. Do not weaken requirements, fabricate a signing identity, modify or reset privacy databases, or request broad permissions as a workaround. Until the legitimate project identity is established and specifically authorized, retain the isolated per-review ad-hoc workflow and explicit user approval. See Apple's [removable-volume usage description](https://developer.apple.com/documentation/bundleresources/information-property-list/nsremovablevolumesusagedescription) and [TN3127: Code Signing Requirements](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/).

The local staging tool accepts `--template-app /path/to/previous.app` when changing versions, but still depends on a prior verified resource template. It does not establish a reproducible fresh-clone release. Rebuild helpers when their source/provenance changes. Never edit a signed helper after its attestation was generated.

## Generate assets and create a draft

`tools/package_release.py` validates a reviewed `.app` without changing it. It refuses a dirty source tree, a version mismatch, a local-test identity/marker, missing core executables/notices, external or broken symlinks, and known model-weight formats (including entries in ZIP/WHL resources). This is an additional distribution gate; it is not a substitute for reviewing every packaged resource. It requires Apple Silicon code, a valid deep signature, and a declared minimum macOS version covering all native Mach-O dependencies.

Calculate the reviewed bundle's inventory after signing:

```sh
PYTHONPATH=tools python3 -c 'from pathlib import Path; from package_release import app_inventory, inventory_digest; print(inventory_digest(app_inventory(Path("/path/to/AetherFlow.app"))))'
git rev-parse HEAD
```

Record the exact commit and inventory digest in an acceptance JSON outside Git:

```json
{
  "source_commit": "FULL_COMMIT_SHA",
  "app_inventory_sha256": "BUNDLE_INVENTORY_SHA256",
  "checks": {
    "source_validation": "passed",
    "gpu_validation": "passed",
    "native_launch": "passed",
    "install": "passed",
    "runtime_manager": "passed"
  },
  "evidence": "Paths or descriptions of exact-build reports and observed acceptance"
}
```

Record actual results, including `not run` or `failed`; never mark pending acceptance as passed. The packager binds this attestation to the source and bytes, but it does not execute those acceptance checks itself.

```sh
python3 tools/package_release.py \
  --app /path/to/AetherFlow.app \
  --evidence /path/to/acceptance.json \
  --notes docs/releases/v1.02.34-preview.1.md \
  --tag v1.02.34-preview.1 --draft
```

The script writes a macOS app ZIP, `BUILD-MANIFEST.json`, `RELEASE-NOTES.md`, and `SHA256SUMS` under a new `out/releases/vVERSION-COMMIT/` directory. It preserves existing output. `--draft` uses authenticated `gh` to create a **draft prerelease** targeting the exact commit and attach those assets; it never publishes. Without `--draft`, it only creates local files. The working commit must already be on GitHub before creating its release.

For an explicitly labeled internal preview, `--allow-ad-hoc --testing-candidate` permits an unnotarized app and incomplete recorded acceptance. The assets and notes state those limits. These flags do not establish installation trust or feature readiness. Normal candidates require all listed acceptance checks, Developer ID, Gatekeeper assessment, and a valid notarization staple.

Review the draft's requirements, source commit, assets, checksums, model installation instructions, and limitations before publishing from GitHub. Keep preview releases marked prerelease. The existing stable update checker intentionally uses GitHub's `releases/latest` endpoint; GitHub prereleases do not enter that stable channel. This does not implement an automatic application updater.

## What remains before a public release

The staged development app relies on local resource/runtime templates. Developer ID Application/Installer credentials and notarization are not established here. A clean-machine install and download-to-inference acceptance must pass for each advertised model workflow. Selecting a project distribution license and reviewing all runtime redistribution notices remains necessary; no open-source license has been selected. The release-tooling CI tests only packaging gates; real GPU, native install, and signing acceptance require their own evidence.
