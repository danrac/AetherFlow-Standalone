# Contributing

This repository is a development home for the AetherFlow standalone alpha. No open-source license has been selected.

Start with [Building](docs/BUILDING.md), [Architecture](docs/ARCHITECTURE.md) and the applicable AGENTS.md instructions. Use a branch and a pull request for changes. Describe the user-visible problem, the resulting behavior, validation performed and remaining limits.

Preserve validated atomic edits, immutable revision-tagged render snapshots and safe undo. Add independent expected-value tests for rendering changes. Run checks appropriate to the change; renderer changes need CPU and real-GPU evidence. Do not claim native UI verification based only on simulated input tests.

Do not commit personal projects, media with unclear redistribution rights, toolchains, build output, credentials or local absolute paths. Keep a release’s binaries, checksums and test evidence consistent with its source revision.
