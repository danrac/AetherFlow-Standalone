# GPU texture upload reuse

The native 3D preview and export renderer reuse the previous mesh texture atlas upload when its complete pixel bytes and destination offset match. Camera, transform and material changes still upload current geometry and shading data. No controls or project format change is required.

This is a one-entry disposable cache owned by the existing serialized GPU context. It retains at most 64 MiB of logical atlas bytes on the CPU to compare exactly, without hash collisions (allocator capacity can be larger); existing GPU buffer and scene bounds remain in force. Changed atlas contents, a changed atlas offset, replacement buffers or cache purge force an upload. Purge advances an atomic generation even during an in-flight render, so the next dispatch cannot retain pre-purge buffers. It never removes authored images, tracks or mattes.

CPU decoding, linear conversion, atlas assembly and byte comparison still occur through the existing path. This does not eliminate those costs or cache an entire clip. Multiple different mesh groups can evict each other's atlas. No frame-rate improvement is promised from upload reduction alone.

Validation uses the textured_mesh example with eight CPU/GPU image comparisons and records texture_upload_bytes for four consecutive dispatches. The first dispatch after purge must upload; the next three must upload zero texture bytes. Save/reopen plus purge must preserve exact pixels and force a new upload. Unit coverage checks changed bytes, lengths, destinations and a fresh buffer record. Native UI and Windows validation remain separate.

## Measured validation

Apple M4/Metal: final validate_gpu.py PASS. All eight texture cases pass the predeclared peak 0.002/mean 0.00005/coverage 0.001 tolerances; observed maximum channel error below 1.44e-6, zero coverage disagreements. At 1920×1080 with a 512×512 FP32 texture, consecutive uploads were 4,194,304 / 0 / 0 / 0 bytes. Replacement and restoration without purge passed. These are upload measurements, not a frame-rate guarantee. Full CPU validation rerun: 287 passed, 11 ignored. The initial recovery-file ENOENT failure passed isolated and full reruns but remains unexplained. Logs: out/prototype/validate-texture-cache-final.log and gpu-texture-cache-final.log.
