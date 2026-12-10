# AetherFlow storage locations

Verified local relocation completed 2026-12-07. APP_VERSION remains 1.02.33;
no new model download, dependency upgrade, release or Git publication occurred.

## Current stores and independence

The active Standalone checkout, builds and test apps are at
`/Volumes/FrameFusion_C/AetherFlow-Standalone`. The common user model library is
`/Volumes/FrameFusion_C/AetherFlow-Local-AI`, with `models`, `runtime`, `cache`,
`pilots`, `cep-shared-models` and `app-support-models` layouts. It lives outside
source checkouts and signed app bundles. Keep FrameFusion_C mounted while using
its data; moving files frees disk space, not the Mac's 32 GiB unified memory.
The volume is APFS, UUID `17D16EC6-8446-4B3F-BB28-82681D999D4C`.

| Relocated internal root | Current physical target |
| --- | --- |
| Main CEP source checkout | `/Volumes/FrameFusion_C/AetherFlow_CEP_Source` |
| Installed CEP source checkout | `/Volumes/FrameFusion_C/AetherFlow_CEP_Installed_Source` |
| Hugging Face hub | `/Volumes/FrameFusion_C/AetherFlow-Local-AI/cache/imported-huggingface-hub` |
| Torch hub | `/Volumes/FrameFusion_C/AetherFlow-Local-AI/cache/imported-torch-hub` |
| HDRI prompt weights | `/Volumes/FrameFusion_C/AetherFlow-Local-AI/models/aetherflow__hdri-prompt-generation` |
| Person-matting CoreML cache | `/Volumes/FrameFusion_C/AetherFlow-Local-AI/cache/person-matting/coreml-cache` |
| Ollama model store | `/Volumes/FrameFusion_C/AetherFlow-Local-AI/models/ollama-library` |
| Extracted native-plugin package | `/Volumes/FrameFusion_C/AetherFlow-Local-AI/cache/imported-native-plugin-update/aetherflow-native-plugins_macos_plugin-aetherflow-native-plugins-macos-v0.1.311_extracted` |
| Legacy Silero VAD assets | `/Volumes/FrameFusion_C/AetherFlow-Local-AI/models/imported-silero-vad-assets` |

All nine old root paths are direct compatibility symlinks to those verified
targets. Hugging Face and Ollama authentication/configuration siblings remain
physical internally and were not moved. Only the Torch hub and relevant model
subtrees moved. The faster-whisper Python environment remains internal; its
model-assets child points externally. Mixed settings parents remain physical.

The 34 legacy App Support model aliases now point directly to canonical library
folders rather than passing through CEP; eight already-direct aliases were
preserved. A separate verified VideoDepth copy lives at
`<library>/models/depth-anything__Video-Depth-Anything-Small`. Its tracked source
remains physical in the now-external CEP repo; no tracked model file was replaced
with a symlink. The new app profile's six active paths, 50 helper links and
118 HDRI package links had zero CEP dependency hits.

The qualified HDRI package was separately byte-verified into
`<library>/runtime/hdri-research-20261207` (2,411,470,332 logical bytes, 3,724 files,
118 relative internal links). The new test profile selects it through the public
API. Its original source-tree package is retained for older profiles. Captions
are installed at `<library>/captions-runtime`; sealed Roto model deployment
remains inside its external signed helper. See
[model-library management](MODEL-LIBRARY-MANAGEMENT.md) for controls/backup limits.

## Latest verified cleanup and measurements

The nine internal source roots contained **54,310,542,205 logical file bytes**.
The complete external copies total 54,666,771,951 bytes including the additional
356,229,746-byte canonical VideoDepth copy whose already-external tracked source
was retained. These content totals are not estimates of recovered allocated space.

Immediately before/after the verified internal-backup cleanup, available space
increased from **338,087,047,168** to **392,730,566,656 bytes**:
**54,643,519,488 bytes recovered (50.89 GiB), 365.76 GiB free afterward**.
OS activity can change these dated measurements. Source/target SHA-256,
path/type/mode/link comparisons, unchanged-source checks, volume and inode
witnesses passed before atomic compatibility swaps. All nine identity-matched
internal backups and 34 displaced legacy links were removed; final root/alias
and path-smoke checks passed.

Main CEP remains clean at `f30ce32f347131a93550e6148e2c17ff2ded9acb`. Installed CEP
retains HEAD `3a42ecd2ca68fdf24116973e8fccea517df05a2c` and both pre-existing edits:
`M docs/agent_work_queue.md` and `?? docs/video-cleanup-local-inference.md`.
Deferred post-cleanup porcelain checks matched through both old and external
paths. No source edits, branch changes, resets, commits or force pushes occurred
as part of data relocation.

Final guard SHA-256:
`4689dce88dd59e1eb29e1487661e8911b00db2f071ac07ce2db59c4598848646`.
Two earlier attempts stopped before any swap when an empty Git LFS temp directory's
timestamps changed. A controlled Git status probe demonstrated this effect.
The final guard permits only mtime/ctime drift of empty `.git/lfs/tmp` in the main
CEP source/target; type/device/inode/mode/size/emptiness, all other metadata and
all payload hashes remain strict. Failed scripts, logs and witnesses are retained.

Mirrored final receipts:
`<library>/migration-library-independence-20261207/final-verification.json` and
`RESULTS.md`, with matching internal diagnostics under
`~/Documents/AetherFlow/diagnostics/library-independence-20261207`.
Final JSON SHA-256:
`83e1fb574756fd8508d412a8cb3430f5c294ca001fcec359fabd8a35471c11a2`.

## Earlier 46-directory relocation

Earlier on the same date, 38 legacy CEP model directories and eight physical
App Support model directories passed full copy verification, compatibility swaps
and internal-backup cleanup. Logical data copied: 212,212,307,694 bytes. The
separately measured net gain was about 197.8 GiB, leaving about 315.3 GiB free at
that time. Its immutable journals remain at `<library>/migration-20261207` and
matching internal `diagnostics/storage-migration-20261207`. The later 34-alias
retargeting above intentionally supersedes those aliases' original raw targets.

## Retained data and scope limits

The final metadata scan found zero remaining regular files with the checked
model-weight extensions under the scoped AetherFlow model/runtime/cache/rollback
roots. This is not an exhaustive audit of every model on the Mac. Active
CameraTrackerBackend generated depth/confidence output, runtime/venv program
files, Blender bundles, preferences/credentials and unrelated archives were
retained. The known Silero weights within the Python environment were explicitly
relocated. Rollback trees contained no checked weight-file extensions. Sugi &
Nawa archives and existing source edits were preserved.

The legacy CEP `onnx-community__depth-anything-v2-small/onnx/model_quantized.onnx`
was already absent before migration; its DepthV2/NormalMaps CMake consumers remain
**preexisting_missing**. Available VideoDepth, Depth Anything V2 and RealESRGAN
paths were preserved, without claiming inference acceptance. Detection/copy hashes
do not qualify every legacy model. Current GPU Roto uses its sealed helper,
not an arbitrary loose SAM binding. Full-library backup and native app interaction
remain separate acceptance work; no automatic large backup was performed.
