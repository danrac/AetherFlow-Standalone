# Roto Brush analysis-job adapter

This package moves Roto analysis dispatch onto `worker.job.stdio.v1`. It calls
the app's already-installed offline runtime and approved SAM 2.1 model; it does
not download or bundle model weights. The host remains responsible for source
decoding, source fingerprints, matte artifact validation, project undo, and the
Freeze workflow. Install this package only alongside a compatible AetherFlow
build that exposes the packaged Roto runtime. The package must be explicitly
trusted and enabled in Preferences before it can run.

The adapter has synthetic protocol tests in `test_worker.py`. Those tests do
not substitute for checking SAM output quality in the live application.
