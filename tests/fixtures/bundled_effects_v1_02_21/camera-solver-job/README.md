# 3D Camera Tracker analysis package

This external package runs the OpenMVG sequential SfM stages behind the
`worker.job.stdio.v1` plugin contract. AetherFlow decodes the selected footage
and supplies its checked frame images, exact frame identities, source
fingerprint, range, and project timing. The worker runs OpenMVG in a bounded
temporary directory and returns the raw scene JSON. AetherFlow then performs
its normal pose, reprojection, parallax, coverage, source, and revision checks
before displaying a solve for review. Applying a camera remains a separate
undoable action.

The package requires Python 3 and a compatible OpenMVG runtime selected in
Preferences. It is not an OS sandbox: only trust it if you accept that it runs
with the application's user permissions. The manifest is intended for
**Preferences → External Effects**. Copy this folder to the configured Effects
directory, scan, review the manifest and trust it. Its ID must remain
`com.aetherflow.builtin.camera-tracker` for the Tracking panel to route the
analysis job through it.

The worker is a first migration slice: extraction, project checks, quality
gates, review, and camera application remain in the host. The OpenMVG CLI
runtime is a separately licensed dependency; see the app bundle's third-party
notices. This package contains no model weights or footage.
