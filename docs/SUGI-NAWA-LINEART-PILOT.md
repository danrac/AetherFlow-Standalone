# Sugi & Nawa line-art pilot

Local development pilot on Apple M4, 32 GB unified memory. The pilot first verified timing on a synthetic shot, then used an approved Nawa animation-library excerpt for artist review.

## Storage and run

The workspace lives on `<local path omitted>`. Models are under `models/`, intermediate data and the baseline frame cache under `cache/`, and inputs and review projects under `pilots/sugi-nawa/`. The runner requires the configured local model library to be mounted and 10 GiB free. One job runs at a time. The baseline frame cache stops admitting entries at 2 GiB. Review projects are kept separately from that cache.

From the Standalone checkout, run the existing generation environment with the shot manifest:

```sh
.tooling/generation/venv/bin/python -B tools/generation/lineart_pilot.py \
  <local path omitted>
```

Use an explicit sequence of 1–24 input frames with a common extent. Frame paths are relative to the manifest. Repeat a path for each held frame. Masks are optional 8-bit grayscale binary PNGs with white for editable pixels and black for protected pixels. Supply sRGB 8-bit PNG frames up to 2,048 pixels per side and 2,073,600 total pixels, with no custom ICC profile or EXIF.

```json
{
  "version": 1,
  "fps": { "num": 24000, "den": 1001 },
  "startFrame": 1001,
  "frames": [
    { "image": "plates/1001.png", "mask": "masks/1001.png" },
    { "image": "plates/1001.png", "mask": "masks/1001.png" },
    { "image": "plates/1003.png", "mask": "masks/1003.png" }
  ]
}
```

Open the printed `Review.afp` path in Studio. The review comp has a visible **Clean line art** layer and a hidden **Source plates** layer. Toggle the two layer visibility switches to compare. The review starts at timeline frame zero. Source frame labels and their mapping are in the names of the nested sequence layers and `run.json`. Keep the entire output folder together when moving the project. It contains relative media paths, byte-identical source copies, and the generated sequence. Cancel with Ctrl-C. The review directory is published after all frames finish.

## Processing modes

- **Baseline** uses MPS for a deterministic grayscale and contrast pass. It preserves source framing, per-pixel alpha, and bytes outside a supplied mask. It cannot resolve missing contours, separate undersketches, or match a reference style. PNG codecs run on the CPU. A CPU pixel-processing fallback is disabled.
- **Experimental inpaint** accepts 512 × 512 source frames with a binary mask for each frame. `--mode inpaint` selects a low-strength masked SDXL pass using pinned FP16 weights. The adapter preserves outside-mask pixels and source alpha, uses one seed, and reuses holds within a job. The seed is a comparison control. Visual repeatability across independent jobs and temporal consistency on moving artwork require separate tests. The adapter has no reference-image or structure-conditioning control yet.

The inpaint package stages 18 existing files, approximately 6.46 GiB, with the revision and upstream fingerprints checked during copy. It uses local SDXL Inpaint 0.1 revision `115134f363124c53c7d878647567d04daf26e41e`, CreativeML Open RAIL++-M. Use it for internal research pending production review of the model terms. No weights were downloaded. `tools/generation/provision_lineart_model.py` can reproduce the local copy using the same generation interpreter. [Pinned model card](https://huggingface.co/diffusers/stable-diffusion-xl-1.0-inpainting-0.1/blob/115134f363124c53c7d878647567d04daf26e41e/README.md)

## December 4, 2026 evidence

macOS 26.5.2, Mac mini M4, Torch 2.5.1, Diffusers 0.38.0. Native `afs render` reopened the portable review project. An independent pixel comparison checked all 24 ticks at 24000/1001 FPS, including 16 held ticks, and verified original and protected bytes, alpha, and the grayscale result. Seven native GPU PNG renders matched the staged plates pixel-for-pixel. The final 24-tick job, cache repeat, and native render ran with macOS network access denied. A socket probe confirmed that profile refused connections. Four focused Python regression tests cover input refusal, masks, and project timing.

The first 24-tick run processed eight unique 512 × 512 drawings on MPS in **17.83 s** including process startup and publication. Peak RSS was **252 MiB** and process physical footprint was **280 MiB**. A fresh-process cache repeat in **0.14 s** reused all 24 outputs byte-for-byte. The final offline run in a new process with an empty recipe cache took 1.05 s, and its cache repeat took 0.10 s. The OS file cache was uncontrolled. These are process measurements, separate from total unified-memory use or a model inference benchmark.

The first inpaint probe verified the staged weights and refused admission with approximately 14.5 GiB available. A retry with 17.86 GiB available completed one synthetic 512 × 512 frame on MPS with network access denied. Eight denoising steps and the full job, including weight verification and load, took 61.86 s total. Sampled available system memory stayed above 9.77 GiB. The output preserved source alpha and every pixel outside the mask. A native AetherFlow render matched it pixel-for-pixel. This is a single-frame fit and correctness check. Steady-state latency, artist acceptance, reference-guided cleanup, temporal consistency and concurrent Studio performance still need testing. Evidence is in the `inpaint-retry.6PY3Zo/` folder under `pilots/sugi-nawa/validation-2026-12-04/` on the configured local model library.

## Approved library excerpt

The artist review uses **Nawa · Tall toe-place sneak v001**, source frames **1–24 at 24 fps** from the approved 1–48 motion range. The review project uses the original 480 × 640 Blender camera PNGs. The pilot checked all 24 PNG hashes against the source render manifest and preserved their decoded pixels when removing redundant color and camera metadata from the import copies. The approved review GIF was also exercised as a proxy input. The motion pose sheet and the approved **Nawa · Standing easy v008** frame 121, main and quarter views, accompany the output as visual references. The local intake receipts record checksums, exact approval scope, and the rig release.

All 24 native PNGs processed offline in **1.33 s**, with peak RSS **249 MiB** and process physical footprint **278 MiB**. Alpha and the one-second duration were preserved. Three native GPU checks matched the staged outputs exactly. This measures the deterministic baseline on the library's camera renders. Artist acceptance, new line reconstruction and delivery-resolution performance remain open.

## 12-frame SDXL motion test

A private offline benchmark processed approved Nawa Tall toe-place sneak v001 frames 9–20 at 24 fps. Each original 480 × 640 plate was scaled uniformly to 384 × 512 and centered on a white 512 × 512 canvas. A fixed binary mask covered the character. All 12 frames used seed 42, strength 0.35, eight effective denoise steps, and one resident MPS pipeline. The first output completed 23.85 s after launch, including hash verification and model loading. Subsequent frames took 12.23 s median (12.08–12.28 s), and the whole job took 158.74 s. Sampled available system memory reached a low of 9.49 GiB. All 12 AetherFlow renders matched exactly, with source alpha and pixels outside the mask preserved.

The shot held its overall action, but the curl and far eye change shape or disappear across nearby frames. Using optical flow from the source to account for the original motion, the median adjacent pair measured 22.97 levels of mean absolute change in the stroke neighborhood after SDXL versus 10.76 in the source, on an 8-bit scale. This proxy excludes poor flow matches and loop cuts. Blank background changes were small. The frame-independent recipe did not pass this clip's line consistency review.

The comparison videos, inspected detail sheet, timing, and per-frame metrics are in `pilots/sugi-nawa/validation-2026-12-04/nawa-sequence.PyhKZN/` on the configured local model library. The half-second clip repeats six times and each loop has a cut at its boundary. This is an internal benchmark on approved motion and a proxy resolution. Generated frames require separate artist approval.

## Storyboard in-betweening on approved Nawa motion

On December 4, 2026 the offline pilot used approved camera drawings 4 and 20 as endpoints of a 17-frame clip at 24 fps. The comparison used the real in-betweens only after generation. A follow-up supplied drawing 12 as an additional pose. The deliverables restore the supplied keyframes byte-for-byte, at each test's working resolution. Every generated sequence reopened in AetherFlow and matched its staged frames within one 8-bit code value. The comparison videos were decoded and every frame timestamp was checked.

| Test | Working resolution | Generated drawings | Time | Result |
| --- | --- | --- | --- | --- |
| RIFE Metal, two poses | 480 × 640 | 15 | 0.58 s | Recognizable line style, but lost the tall part of the step and distorted leg overlaps. |
| RIFE Metal, three poses | 480 × 640 | 14 | 1.34 s | Stronger head and body contours, with some warped or missing far-leg strokes. |
| LTX-Video 2B 0.9.5, two poses | 288 × 384 | 15 | 55.89 s | Generated movement but lost facial and foot geometry and added ghost strokes. |
| LTX-Video 2B 0.9.5, three poses | 288 × 384 | 14 | 60.06 s | More consistent outline and action, with remaining double contours and foot/contact errors. |

LTX times include load, denoising, and decode with cached text embeddings. Initial T5 encoding took 9.95 s. The verified LTX weights and the separately copied, compatible BF16 T5 encoder occupy about 14.8 GiB on the configured local model library. The experiment used the LTX first/last conditioning interface with seed 42 and 20 steps. Generation ran without networking or a CPU inference fallback. CPU work included tokenization, random noise sampling, file handling, preview encoding and comparison metrics. The lowest sampled available system memory across the two LTX runs was 9.89 GiB. No outputs are production-approved.

Adding the midpoint improved each model's match to the approved drawing sequence when tested on the same held-out frames. The two models used different working resolutions. These runs compare the effect of an extra anchor within each model and provide an artist draft, with delivery quality still open. Local review projects, original-versus-generated videos, timing, and the reproducible comparison are under `pilots/sugi-nawa/validation-2026-12-04/storyboard.Vrz1Dp/` on the configured local model library. [RIFE Metal release](https://github.com/cinemore/rife-metal/releases/tag/v0.1.8) · [LTX-Video 0.9.5 model card](https://huggingface.co/Lightricks/LTX-Video-0.9.5)

## First production comparison

Use these same camera plates for the first model comparison, then qualify a representative shot at delivery resolution. Compare the baseline against a memory-qualified line-art-conditioned still recipe, starting with the compact candidate in the [model matrix](GENERATION-MODEL-MATRIX.md). Render both into the same composition timing, then review holds, silhouettes, landmarks, line weight, and flicker in motion. Use the masked SDXL experiment only if it fits the host and its terms suit the intended use. [Acceptance criteria](GENERATION-VALIDATION-PLAN.md)
