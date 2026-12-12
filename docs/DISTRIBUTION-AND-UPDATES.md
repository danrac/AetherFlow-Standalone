# Distribution, Updates, and Plugin Catalog

## Application downloads and updates

The public download is [GitHub Releases](https://github.com/danrac/AetherFlow-Standalone/releases). The 1.02.36 prerelease supplies a signed/notarized Apple silicon Mac ZIP and unsigned Windows x64 Setup/portable downloads. Older 1.02.35 Mac and Windows preview binaries do not contain the new updater. Windows model limits are documented in [Windows models](WINDOWS-MODELS.md). Source archives are for developers and do not install the application.

The 1.02.36 prerelease adds the same explicit update workflow on Apple silicon Mac and Windows x64. Launch checks run in the background when **Check for updates on launch** is enabled in Preferences. **Help → Check for updates** opens the controls at any time. A check downloads metadata only. When a newer package is available, choose **Download update**, then **Install and restart**. **Later** dismisses the notice for this run; **Skip this version** persists that choice. Offline and failed launch checks leave the editor usable; manual checks show their status.

Before restarting, AetherFlow handles unsaved work through **Save / Discard / Cancel** and refuses installation while project or model jobs are active. It closes normally after preparing the updater, then the updater installs the package and reopens AetherFlow. A saved project path is retained for relaunch. Downloading an update alone never requests installation, and a normal Quit does not wait for an unfinished network transfer.

Existing 1.02.35 Mac ZIPs and older Windows previews need a **one-time manual installation of an update-enabled package**. Their existing executables cannot acquire this feature through a launch check. Development and unpackaged copies show a link to Releases when the SDK installation metadata is absent. The 1.02.36 bootstrap is a prerelease; its exact acceptance scope and remaining checks are recorded in [qualification](RELEASE-QUALIFICATION-1.02.36.md).

## Packaging and release channels

The new workflow uses the pinned Velopack **1.2.161** SDK on both platforms. The earlier browser-only checker and optional Sparkle bridge are not started alongside it. The updater accepts only the fixed official repository feed, the installed platform/architecture/channel, a newer version, and a bounded full package with the expected package ID and SHA-256. Downloads are independently checked again before installation, including an existing cached file. Production builds do not accept a custom feed through environment variables or command-line arguments.

The fixed SDK package ID is `AetherFlowStudio`; the Mac bundle identifier stays `org.aetherflow.studio`. The app version `1.02.36` is normalized to SDK version `1.2.36`. Preview and stable feeds are separate: `updates-preview` and `updates-stable` are GitHub release tags holding platform-specific feed JSON and immutable versioned packages. Channels are `osx-arm64-preview`, `win-x64-preview`, `osx-arm64-stable`, and `win-x64-stable`. Stable channels reject prerelease versions. Publish the immutable package first and its matching feed last; do not replace a published version's bytes.

On Windows, the SDK application lives under `%LOCALAPPDATA%\AetherFlowStudio`, separate from models in `%LOCALAPPDATA%\AetherFlow\Models` and runtime settings in `%APPDATA%\AetherFlow`. On Mac, user models and settings remain outside the application bundle. Updating the application does not bundle or redownload model weights. An existing explicitly selected model library stays selected. See [Runtime Manager](RUNTIME-MANAGER.md) for model-specific installation and upgrades.

Mac release packaging must preserve the already signed native helpers, sign the SDK-injected updater and outer application, notarize the final application, and recheck signatures and helper inventories after packaging. Windows unsigned test candidates are explicitly identified as such and do not establish Authenticode or SmartScreen acceptance. HTTPS and package hashes do not themselves constitute a publisher signature.

## Acceptance status

The SDK controller has focused tests for explicit download consent, restart guards, version/platform/channel refusal, package integrity, and bounded shutdown while checking or downloading. UI checks exercise download/install controls and unsaved-work choices. These tests are separate from a native installed older-to-newer update.

An owned macOS 26.6.2 arm64 VM passed a real SDK fixture update from 1.2.36 to 1.2.37 at the same install path, with a new process and changed version marker. External model and preference sentinels survived update and removal of the owned app. Target package SHA-256: `326fda924345717cd4ce185213fd831a35da3bfc15e5af24bdf704b4e9c1e08f`. This is an unsigned private mechanism fixture, not acceptance of a signed shipping application. The Windows x64 SDK fixture also passed native Setup installation, 1.2.36-to-1.2.37 replacement/restart, and native uninstall with both sentinels intact. Its target package SHA-256 is `db5a28c1153227c49a191294b8cb8e2eeee9f4dc49ab56b91e849774f99c1d87`; [native CI](https://github.com/danrac/AetherFlow-Standalone/actions/runs/48932502002) used a private fixture, not a shipping application or GPU test.

Native two-version installation, replacement, relaunch, and user-data preservation are release gates for each platform. Test an installed SDK package rather than a hand-copied payload. Keep actual acceptance evidence tied to the exact source and package hashes. A packaging probe or compilation alone does not establish a successful in-place update, rollback, signing trust, or clean-machine acceptance. The official preview feeds are initialized and anonymously readable for both platforms. They currently contain **no application packages**, so checks report current without offering a download or installation. Publishing an update-enabled application bootstrap and offering a later package through these feeds remain distinct release steps; no automatic application update offer has been published.

## Plugin management and future catalog

Keep application updates and plugin distribution as separate systems. The application update feed updates AetherFlow itself. The existing Plugin Manager controls installed plugin packages and which packages load on the next launch. Bundled first-party plugins remain enabled by default; third-party packages require explicit user choice and must not be silently enabled by a catalog listing.

A future in-app storefront can be a signed remote catalog consumed by the Plugin Manager. A catalog entry should identify the publisher, plugin ID and version, supported Plugin API versions, supported operating systems, package digest/signature, permissions, and download URL. The manager should show this information before the user chooses Install. Installation should verify the package before placing it in the user plugin directory, preserve the user's current enable/disable choice, and explain when a restart is needed. Catalog discovery alone must never install or execute a plugin.

## Refreshing bundled effect packages

On startup, the app copies missing bundled effect packages and refreshes a prior copy only when its complete package-tree digest matches the per-user ownership ledger or an exact digest from a known shipped build. The ledger is stored as `.aetherflow-bundled-effects-v1.json` inside the Effects directory. It records package ID, directory, and SHA-256 tree digest; staged replacement and recovery metadata let a later launch finish or roll back an interrupted update. Package discovery ignores these internal transaction entries. This is byte provenance for the local bundle, not a cryptographic publisher signature.

The migration inventory recognizes exact package trees observed in each of the captured 1.02.15–1.02.21 app payloads. The listed hashes were byte-identical across those seven app payloads. Paths are included because a few package directories were renamed later.

| Historical directory | Plug-in ID | Package-tree SHA-256 |
| --- | --- | --- |
| `camera-solver-job` | `com.aetherflow.builtin.camera-tracker` | `9165f968305b0eae35c0c0eb024747a682b25f9c3992a54fb22a3ab5968c468c` |
| `external-builtin-glow` | `com.aetherflow.builtin.glow` | `2d62542eef257114aeda928acf82f37353bfd273ee3bde3617e0bbe44a305923` |
| `external-builtin-gradient` | `com.aetherflow.builtin.gradient` | `b28412680abb4bcfda96d9a53fc071c4d4546d61678fa823541983a16b33949f` |
| `external-builtin-particles` | `com.aetherflow.builtin.particles` | `53629632977abeb8d389397f1fa462858f0cb877cc4fd2c5b111f7cadb7176f8` |
| `external-builtin-turbulence` | `com.aetherflow.builtin.turbulence-noise` | `51cf8e4d9e0afe8d7785793c375f9fad2653198671a584a9abecffdc6810ae54` |
| `external-builtin-voronoi` | `com.aetherflow.builtin.voronoi-noise` | `351ab8440bf2886b9875de9aa4b97df53beb26a8883d4568d5343547c6ee5b1b` |
| `external-color-gain` | `studio.aetherflow.color-gain` | `b1963cf550341dc768bc83451cb24553913b054f5bd82829ed0944a6d91d025a` |
| `external-contrast` | `studio.aetherflow.contrast` | `96f0811fce7bb052f231e5df3ec4594f7575fc60becd14176d59cb3ae017331d` |
| `external-curves` | `studio.aetherflow.curves` | `51dd3c50ac41f8c50f59ded371ac08dbcde2ec109199897996feba4a614acc27` |
| `external-grayscale` | `studio.aetherflow.grayscale` | `a6de149b33375a23b130dd56e39bd76e0a0428ea8a07d553e3c8a8251904e8c5` |
| `external-invert` | `studio.aetherflow.invert` | `9b5ed59fc455586d8b064c9068889c37e343dbcd3eba4a6b9d210077f93e4bd9` |
| `external-tint` | `studio.aetherflow.tint` | `1bce9bdcefe7e22474353ae516d7e81d62532b4a5f08fa7ffa37077fce9e0da4` |
| `roto-brush` | `com.aetherflow.builtin.roto-brush` | `d09e98077fdb6a3d6936f2452dc0bf714c5d039aa878551fb9af50cfc5486578` |

A package with different bytes is preserved and labeled **Bundled update skipped** in Plugin Manager. This avoids using the ID, name, or version alone to claim ownership. The explicit **Restore bundled copy…** action first saves the current package under the sibling `Effect Package Backups` folder, then replaces it with the app-bundled package. Existing enabled and disabled choices remain unchanged; new defaults are applied only by the existing one-time preference migration.
