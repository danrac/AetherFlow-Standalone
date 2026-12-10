# Local surface synchronization patch

Based on egui-wgpu 0.36.2, upstream commit
49682f8baa058bf49e011035cfbd6e825f88a5ef. Source was extracted from the
existing cached crate. Upstream MIT and Apache licenses are included.

RenderState exposes a shared queue_submission_lock. Painter holds it only
around Surface::configure. AetherFlow adopts that same lock around GPU queue
submissions and writes, allowing window reconfiguration to wait for a stable
queue without racing worker submissions.

The patch retains upstream validation and device-loss handling. It adds no
runtime dependency. Build receipts include the vendored source in their hash.
