# Local Storyboard Pilot

Open the side-by-side Studio test app from the FrameFusion_C checkout. Choose **File → Storyboard Pilot**, enter a prompt, and optionally add up to two opaque sRGB or color-profiled PNG references. Turn on **Illustrate panels with FLUX.2** for image drafts. With that option off, the planner produces labeled placeholders with the same editable timing. Click **Open result in AetherFlow** once the job finishes.

The board opens as a 432 × 768, 24 fps composition with one layer per panel. Retiming uses the usual Timeline controls. Direction appears as layer markers and the full text is in the adjacent `Plan.json`. Keep the project beside its `Boards` folder.

For a motion preview, save the storyboard, select one illustrated clip of up to 33 frames, and choose **Animate selected shot** in Storyboard Pilot. The first frame uses the original panel. The draft places the generated motion at its saved timeline position and retains the other clips. It opens as a separate review project. The earlier approved-pose Nawa and RIFE workflow remains available through its existing pilot project.

## Local runtime and evidence

The test app uses the active checkout and the model store at `/Volumes/FrameFusion_C/AetherFlow-Local-AI`. Keep the SSD mounted. The local Qwen planner uses a temporary loopback-only runner. FLUX and LTX run as network-denied workers. Model and package downloads are separate provisioning steps. The workflow handles one storyboard job at a time.

Measured on Apple M4 with 32 GB unified memory, macOS 26.5.2, December 4, 2026.

| Model | Result |
| --- | --- |
| Local Qwen 2.5 Coder 7B | Planned five editable balloon-scene clips. The first test run changed Sugi’s pronouns in the image prompt. The planner now instructs the model to preserve supplied pronouns and persistent props. |
| FLUX.2 klein 4B, MFLUX 0.24.0 / MLX Metal | Five illustrated panels at 432 × 768, 32–71 seconds per panel and 5.9 GiB peak MLX memory. The handoff drawing has too few balloons and the closing drawing drops them. |
| LTX-Video 2B 0.9.5, PyTorch MPS | The opening clip published 24 native timeline frames in 73 seconds via CLI and 95 seconds from Studio, with 9.4 GiB peak MPS driver allocation. Native Metal renders match pixel for pixel at the protected start and at five unselected checkpoints. Later generated frames show blurred outlines and drifting features. |
| Wan2.1 VACE 1.3B FP16, stable-diffusion.cpp f036d77 | A network-denied Metal test using one reference and a five-frame image guide rendered five 144 × 256 frames in 128 seconds. The two-step compatibility sample has blurred silhouettes. The original Q8 conversion failed model metadata validation. |
| SD 1.5 + Line-art ControlNet, stable-diffusion.cpp f036d77 | The original ControlNet checkpoint rendered one approved Nawa test pose at 384 × 512 in 28 seconds with Metal. The Diffusers-format checkpoint failed this CLI’s model metadata validation. Three adjacent approved frames ran in 14–28 seconds each. At an 8-bit luma threshold of 96, adjacent-frame ink change was 3.27% and 3.09% of pixels, compared with 3.14% and 2.94% for the corresponding source plates. This short check does not establish flicker behavior on a full shot. |

Wan VACE and ControlNet are local qualification experiments. The Studio panel currently exposes Qwen, FLUX, and LTX for general boards and the approved-pose RIFE workflow for its original project. Exact balloon counts, handoffs, contact, clean outlines, and consistent new motion require tighter guidance and artist review. The first milestone is an editable local storyboard and a selected-shot draft. Multi-shot generation, shot-specific pose/depth control, and accepting arbitrary output into a production timeline remain open.

## CLI checks

```sh
AFS=.tooling/generation/venv/bin/python
PILOTS=/Volumes/FrameFusion_C/AetherFlow-Local-AI/pilots/sugi-nawa
"$AFS" -B tools/generation/storyboard_workflow.py plan "$PILOTS/New Review" \
  --prompt "A vertical storyboard of Sugi walking in with a balloon" \
  --reference /absolute/path/to/reference.png --illustrate
"$AFS" -B tools/generation/storyboard_workflow.py animate "$PILOTS/New Review/Storyboard.afp" --shot shot-01
AFS_STORYBOARD_NATIVE_TEST=1 "$AFS" -B tools/generation/test_storyboard_workflow.py
```

See the [original approved-pose pilot](STORYBOARD-TO-ANIMATION-PILOT.md) and the [local AI initiative](GENERATION-INITIATIVE.md).
