# Models and runtimes on Windows

This guide describes the **1.02.36 integration candidate**, not a newly qualified
Windows binary. The published Windows preview and its exact historical checks
are identified below; current native UI/inference gates remain separate.

Open **Window → Runtime Manager**. The Windows build uses the same card layout,
search, progress and cancellation controls as macOS. Installation buttons are
available only when this build has an enrolled install source for that platform.
A disabled button explains the missing source; downloading a model does not
establish that its GPU runtime can run.

Models stay outside the application and survive app updates. New Windows
libraries default to `%LOCALAPPDATA%\AetherFlow\Models`; the path shown in
Runtime Manager is authoritative. Existing explicitly selected libraries and
bindings are preserved. **Change…** selects a folder; it does not move files.
A disconnected custom drive is reported unavailable rather than silently
replaced. Keep large model files outside Program Files and the signed/runtime
package. Configuration may remain in Roaming AppData while model bytes stay local.

## Catalog and actions

| Family | Windows connection and installation | What the status establishes |
| --- | --- | --- |
| SAM 2.1 Small / Roto | **Install model** downloads the pinned checkpoint into `roto-model` and connects it. Processing separately requires a verified Windows GPU runtime. | Verified checkpoint bytes are not Roto inference readiness. A Mac MPS helper cannot supply the Windows runtime. |
| FLUX.2 Klein 4B | Windows uses the distinct **FLUX CUDA runtime** and CUDA model package. **Install image generator** and existing-folder connection are enabled only when the Windows package is enrolled. | Apple MLX 4-bit files and Mac virtual environments do not qualify a CUDA package. GPU/model-memory requirements must come from the measured Windows release, not the Mac recipe. |
| Whisper Tiny / OPUS English to Spanish | **Install speech & translation** uses the enrolled Windows 1.0.2 frozen runtime and pinned model manifest in this integration candidate. It installs both operations without artist Python or pip. | Installed/verified files remain separate from a successful Transcribe or Translate job. Supported removal/repair follows the package receipt. |
| Qwen2.5-Coder 7B / Ollama | Read-only discovery of an existing Ollama model store and executable. The Storyboard consumer is currently compiled for macOS; Windows discovery does not enable an Open or generation action. | Full manifest/blob presence is detection, not model loading, GPU execution or Storyboard acceptance. |
| Qwen3 text encoder / Z-Image Turbo | A separate image-generation recipe and dependency; it is not the Qwen2.5 planner. Listed under **Additional model families**. | Detected files do not install or qualify a Windows image runtime. |
| HDRI prompt panorama | Separate from the selected image provider. A compatible generation package must explicitly accept the HDRI operation on Windows. No automatic HDRI download is advertised by this catalog. | A model path alone does not enable HDRI generation. The existing Metal research recipe is not a Windows CUDA qualification. |
| WAN 2.1 VACE / WAN FastMetal / One-to-All | Read-only recipe discovery. Each needs its own compatible runtime, model manifest and native Windows inference qualification before a Windows action can be offered. | Mac development recipes, MLX files and source scripts are not Windows runtime packages. |
| LTX-Video / T5 XXL / RIFE Metal | Storyboard motion, prompt-encoder and interpolation dependencies are visible independently. No Windows Storyboard action is inferred from their files. | Metal RIFE binaries, AIR and metallib files cannot run on Windows. |
| SDXL inpainting / SD 1.5 line art | Additional local pilot-family detection. No automatic installer or supported Windows consumer is implied. | Discovery remains read-only and inference unverified. |
| Other local/Hugging Face models | The bounded local-store scan lists additional model entries and known cache containers. | An arbitrary folder is not an accepted generation provider. |

Search covers the automatic-install cards and **Additional model families**.
The latter opens when a matching search is entered. **Locations** reveals the
paths used for discovery. File discovery never changes a binding or starts a
model. A runtime or model must pass its own enrolled verification and actual
operation checks before being described as qualified.

## Existing Ollama and recipe folders

Windows executable detection checks `%LOCALAPPDATA%\Programs\Ollama\ollama.exe`,
`%ProgramFiles%\Ollama\ollama.exe`, and `ollama.exe` entries on PATH. Existing
models may be detected from `OLLAMA_MODELS` or the default
`%USERPROFILE%\.ollama\models`. This does not install Ollama, download Qwen,
start a server or connect the unsupported Windows Storyboard consumer.

For an explicitly organized AetherFlow library, a known family may be directly
under the selected library or its older `models` child, for example
`Models\ollama-storyboard` or `Models\models\ollama-storyboard`.
A present direct family folder takes precedence. The catalog checks the
Qwen manifest at `manifests\registry.ollama.ai\library\qwen2.5-coder\7b`
and its referenced blobs. It does not treat the Qwen3 text encoder inside
`z-image-turbo\text_encoder` as a chat or planning model. Model families and
selected package bindings are separate: copying files into a recognized folder
does not connect a runtime or rewrite an existing project.

## Acceptance boundary

A Windows installer/source build, a verified runtime archive, and a real model
job are different checks. The Runtime Manager must not offer a Mac-only action
as though it were a working Windows install. CPU or software fallback must not
substitute for the native GPU path of a production pixel operation. Per-platform
artifact, hardware, inference, cancellation and clean-machine receipts determine
which Windows operations are qualified; this catalog is not that evidence.

## Historical Windows hardware findings

The supplied December 11, 2026 preview report describes Windows 11 Pro x64
build 26300, Ryzen 7 9850X3D, RTX 5080, driver 621.12 and 16,303 MiB reported VRAM.
Its tested release was `v1.02.34-windows-testing.1`, source
`5af4879eda9cd7cc6f19854d9e21b6fd4a97f46d`, ZIP SHA-256
`e45027bda7070a9f3f56450ea9ad5b43e0066a59b1cdc97858ef4ec648d53cc3`.
That binary selected DX12, passed 164 GPU correctness cases and completed
7,946 soak frames in 60.003 seconds without device errors. It also downloaded
the complete 184,416,285-byte SAM checkpoint with official SHA-256
`6d1aa6f30de5c92224f8172114de081d104bbd23dd9dc5c58996f0cad5dc4d38`.

The same report found that the DOS-versus-verbatim canonical settings path
comparison prevented saving the library/binding; manual settings edits were
needed in that preview. The current persistence correction must be tested
without hand editing: first and repeated saves of a folder with spaces, SAM
install/retry, refresh and app restart, plus junction/reparse refusal cases.
Those historical DX12 results do not qualify this integration's new code, nor
SAM, FLUX, caption, Qwen or video inference. A Windows NVIDIA PC is not directly available to this agent. Contributor hardware results below apply to their stated source/patches and artifacts; they do not qualify every newer installer or model family.

## Additional contributor hardware evidence

Mordenarts reported further RTX 5080 results for `6fb7417` plus the stated local
patches: 164 DX12 cases, 6,893 soak frames in 60.007 seconds without device
errors, and the four production sample frames. Runtime Manager selected a
Documents folder containing spaces, downloaded SAM, verified it and saved the
binding without a configuration edit. This is reported evidence for that build,
not a new run of the final updater-enabled installer.
[Hardware and Runtime Manager report](https://github.com/danrac/AetherFlow-Standalone/pull/6#issuecomment-7644377671).

The later report verified corrected canonical-path captions against an installed
package. Its separate frozen FLUX CUDA candidate generated two 128×128 and two
512×512 PNGs with repeated-byte agreement, CUDA-only active-computation audits
and 7,990.8 MiB peak allocation. The worker SHA-256 was
`d559817bd48bbc12ff1f27f7f830bc71af73cc7d58f9c8556f57a8d9a061d7f4`.
Formal FLUX enrollment still needs an independently reviewed image baseline,
a distribution artifact and a Studio Image Generator job. The Windows Roto
worker remains absent.
[Installed-package and FLUX report](https://github.com/danrac/AetherFlow-Standalone/pull/6#issuecomment-7644480973).
