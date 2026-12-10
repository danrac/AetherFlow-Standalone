# Sparkle 2.10.0 provenance

The optional macOS updater bridge uses the official `Sparkle-2.10.0.tar.xz`
asset from the immutable Sparkle `2.10.0` release tag:

- Asset: <https://github.com/sparkle-project/Sparkle/releases/download/2.10.0/Sparkle-2.10.0.tar.xz>
- Release metadata: <https://api.github.com/repos/sparkle-project/Sparkle/releases/tags/2.10.0>
- SHA-256 (published as the release asset `digest`):
  `c2bf58aa8387266ac179357b1415d6f2635f044da8be41042af32425dae6da0c`
- Release date: 2026-09-13
- License: MIT; full upstream `LICENSE` is copied to
  [`Sparkle-LICENSE.txt`](Sparkle-LICENSE.txt).

The framework is fetched and checksum-verified on explicit request by
`tools/fetch_sparkle.py`; it is not downloaded during builds. Builds retain the
current manual release-page checker unless all three configuration inputs are
provided: verified framework directory, trusted HTTPS feed URL, and canonical
base64 EdDSA public key decoding to exactly 32 bytes. Invalid partial
configuration fails the build. No private key is required or stored here.

The fetch tool records a deterministic inventory of every selected framework
file and symlink. Configured builds re-extract the adjacent archive into a
temporary directory and compare this inventory and the current cache against
the pinned SHA-256, then verify the framework code signature and version. The
temporary verification extraction is removed after the comparison.

Sparkle 2.10.0 requires macOS 12 or later. AetherFlow's current macOS build
target is 13.0. See the upstream documentation for programmatic setup,
customization, sandboxing, and update publishing.
