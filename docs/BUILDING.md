# Building and validation

For the Review 82 Windows branch, use the [x64 NVIDIA development procedure](WINDOWS-REVIEW82.md).
The Apple prerequisites and release tooling below describe the macOS build.

## Requirements

The validated desktop platform is Apple Silicon macOS. The historical core target is macOS 13+, but the current 1.02.34 preview runtime closure requires macOS 26.0+. Release staging inspects every Mach-O leaf and sets the bundle minimum to the highest actual requirement. This preview is validated on Apple M4 / macOS 26.5.2; earlier macOS support requires compatible rebuilt runtime dependencies and separate acceptance. Development requires Rust 1.95.0, Python 3, and Xcode command-line tools with Swift and the macOS SDK. Dependencies are pinned in Cargo.lock. Other toolchains and Windows are not validated.

Install those prerequisites with your preferred tooling. Then, from a fresh clone:

```sh
rustup toolchain install 1.95.0 --profile minimal --component rustfmt --component clippy
rustup override set 1.95.0
cargo fetch --locked
sh tools/cargo.sh build --release --offline --locked
sh tools/build_movie.sh
cargo run --offline --locked --bin aetherflow-studio
```

`tools/cargo.sh` uses the isolated `.tooling` runtime when present, otherwise the installed Cargo on PATH. Build output stays in this checkout’s `target` directory. The app’s Rust package version is currently 0.1.0; the development application version is recorded separately in `APP_VERSION` (currently 1.02.33). The historical alpha source tag is `v0.21.0`.

The media helper must be beside the studio executable. For development with the release helper, launch `target/release/aetherflow-studio`. A `cargo run` debug launch can omit native video functionality unless `afs-movie` is also copied beside that debug executable.

## Checks

```sh
python3 tools/validate.py
python3 tools/validate_gpu.py
python3 tools/validate_movie.py
```

The first command runs formatting, clippy, tests, a release build and an independent CPU pixel oracle. GPU checks require real Metal access and include benchmarks/soak; they are not a headless CI substitute. Movie checks require the compiled macOS helper and exercise codec identity, timing, alpha, audio and re-import. Python validation uses the standard library. Reports are written under `out/` and excluded from Git.

## Packaging

For the current release-candidate and draft GitHub Release procedure, see [Releasing](RELEASING.md). Application archives exclude model weights. The procedure requires exact-build evidence and distinguishes ad-hoc previews from trusted notarized releases.

The 0.21.0 download was created by `tools/package_alpha.py` from a validated release build. That script also collects historical evidence already present in the original development workspace; it is **not yet a self-contained fresh-clone release pipeline**. Do not run it against missing evidence and imply a new validated release.

For local testing, the executables above are sufficient. To reproduce a published bundle, use the release source-and-evidence attachment, read the packaging script, regenerate the required checks, and update the version/test evidence before packaging. The bundle is ad-hoc signed, not notarized.

### Fast local macOS test path

For iterative Studio changes, use `python3 tools/build_local_test.py`. It incrementally builds the release executables, stages a side-by-side `out/local-test/AetherFlow Studio Local Test.app`, refreshes bundled effect workers from the checkout, and verifies the app bundle signature. It does not build a DMG or write to `/Applications`. To also create a direct, no-DMG installer package for an install-path check, use `python3 tools/build_local_test.py --pkg`; macOS Installer will require administrator authorization to install that package. Use `--skip-build` only when the release executables have already been rebuilt from the current source. The staging script replaces only its own marked local-test app; it preserves unrecognized files. When the local test is accepted, use the separate installer pipeline to build the full DMG.

The grouped offline caption package is omitted from the fast local bundle by
default. Pass `--with-caption-install-payload` to stage its verified payload and
manifest under app Resources for testing Runtime Manager Install/Remove. The
current payload is about 305 MiB; staging it does not install it into the user
profile or download models.

Camera and Roto sandbox helpers are opt-in staging inputs. Pass
`--camera-helper-app /path/to/AetherFlowCameraSandbox.app` and/or
`--roto-helper-app /path/to/AetherFlowRotoSandbox.app` to include and verify the
corresponding helper. Use `--require-sandbox-helpers` with both paths when both
must be present; staging fails if a requested helper is incomplete or fails
presence/signature verification. This verifies packaged helper presence and
signatures, not sandbox runtime behavior or artist acceptance. A previously
staged app does not acquire helpers or later source changes automatically;
rebuild and stage it again to validate the current code.

## Repository hygiene

Keep build products, toolchains, private working projects, credentials and generated evidence out of Git. Store downloadable binaries and evidence as release attachments. Use small reproducible fixtures for tests. See [Contributing](../CONTRIBUTING.md).

## Cross-platform foundation

The [source audit](CROSS-PLATFORM-AUDIT.md), [progress record](CROSS-PLATFORM-PROGRESS.md)
and [Windows handoff](WINDOWS-DEVELOPMENT.md) track Windows development separately
from native acceptance. `rust-toolchain.toml` pins the existing Rust 1.95.0 requirement.
`python tools/ci_portable.py --target x86_64-pc-windows-msvc` runs the scoped Windows
CI gates on Windows; use `aarch64-apple-darwin` on an ARM Mac. The existing
`validate.py` and `validate_gpu.py` remain the full macOS qualification entry points.
