# Local generative AI initiative

**Status:** Initial audit complete with measured line-art and storyboard pilots · 2026-12-04 · Standalone 1.02.33 working tree

AetherFlow should generate, revise, and finish shots on the artist's Mac. The first production validation is Sugi & Nawa: turn a rough or Blender-rendered shot into clean black-and-white line art while preserving the performance, framing, and timing. All required inference, asset handling, and review should work offline after explicit model provisioning.

| Workstream | Record |
| --- | --- |
| What actually exists and which models are on disk | [Infrastructure and model inventory](GENERATION-INFRASTRUCTURE-AUDIT.md) |
| Higgsfield product comparison and local alternatives | [Capability and model matrix](GENERATION-MODEL-MATRIX.md) |
| Integration, memory scheduling, provenance and automation | [Architecture proposal](GENERATION-ARCHITECTURE-PROPOSAL.md) |
| Hardware measurements, Sugi & Nawa experiment, and acceptance | [Validation plan and benchmarks](GENERATION-VALIDATION-PLAN.md) |
| Run the first line-art slice and open its native review project | [Sugi & Nawa line-art pilot](SUGI-NAWA-LINEART-PILOT.md) |
| Plan, retime, and animate a Nawa scene | [Storyboard to animation pilot](STORYBOARD-TO-ANIMATION-PILOT.md) |
| Prompt-to-storyboard and selected-shot animation in Studio | [Local Storyboard Pilot](LOCAL-STORYBOARD-WORKFLOW.md) |
| Dataset, Apple Silicon training and adapter inference | [Local video LoRA training](LOCAL-VIDEO-LORA.md) |

## Findings

1. **AetherFlow already has generator nodes, offline worker plumbing, versioned output assets, and a GPU compositor.** The currently selected legacy generation package lacks the required GPU admission fields. A separate signed HDRI research package has historical Studio integration evidence and ran on MPS in this audit. Image generation has successful historical private MPS runs and is still unaccepted by Studio's shipped policy. The audit found no Standalone video generation or model-conditioned line cleanup. The follow-up command-line pilots measured baseline cleanup, masked SDXL redraw, RIFE interpolation, and first/last-frame LTX synthesis. These verified offline jobs produce native review projects. SDXL and LTX failed artist-facing line consistency on the tested Nawa excerpt.
2. **Reuse the workflow book, Runtime Manager, typed document transactions, local job transport, render queue conventions, GPU budgets, and media/Collect path.** Add model lifecycle and generation orchestration at those boundaries. Existing Roto remains useful for protection masks. Blender can hand off files independently of MCP.
3. **The 32 GB M4 is a plausible still-image and short-draft machine.** A compact GPU image-to-image model with structure guidance is the first candidate. Quantized FLUX.2 klein 4B is an alternate for reference-guided stills and a candidate for text-to-image. Wan2.1 1.3B and bounded VACE trials are later. Model fit and throughput on this exact Mac are admission tests.
4. **Interactive generative video at full delivery resolution, routine long-clip 14B+ generation or training, and guaranteed identity or camera-path fidelity are outside the realistic baseline.** Short low-resolution video can be an offline experimental job. A conventional Blender camera and source plates provide exact timing and transforms where the production needs them.
5. **First product slice:** turn a written idea and approved character references into editable timeline boards. Apply timed notes, then generate and review shots individually. The approved-pose pilot proves catalog-based planning, retiming, and selective RIFE drafts. The local Studio preview also supports prompt-based vertical boards, reference-guided FLUX stills, and experimental LTX motion for one selected clip. The generated artwork requires artist review, and conditioned cleanup and guided novel motion remain research work.

## Roadmap and review gates

| Step | Deliverable | Exit gate |
| --- | --- | --- |
| 0. Review | Use the configured local model library for the pilot and stage an existing local research model | Confirm the production recipe and its terms. Identify a rights-cleared representative shot and approved style frames. |
| 1. Local plumbing | Registry and approved package import, typed request/events, one-job scheduler, progress/cancel, and verified sequence round trip | Fake-worker contract tests, offline/network-denial check, invalid/missing package refusals, cancel and stale-result tests, existing project round trip. |
| 2. Image pilot | One hardware-qualified conditioned still adapter and Sugi & Nawa workflow | Pass the hardware limits and artist comparison in the [validation plan](GENERATION-VALIDATION-PLAN.md). Compare Core ML with a single compatible MPS/MLX fallback candidate if the full conditioning path fails. |
| 3. Short video pilots | Separate T2V, I2V and V2V/reference/masked capability profiles with narrow limits | Prove each actual backend and mode, with clip seam checks, timing, bounded decode/encode, cancellation, and memory/quality gates. |
| 4. Finishing and control | Upscale/interpolation candidates, source-native camera and depth presets, first/last only where supported | Compare to native finishing at the same delivered frame size and timing, and protect pixels explicitly for targeted edits. |
| 5. Training and automation | LoRA inference first, optional local low-rank still training after separate qualification, typed local API and opt-in MCP | Verify legal rights, base/LoRA compatibility, offline isolation, provenance, and that queue/commit rules are shared with Studio. Add Blender automation only if file handoff becomes a measured bottleneck. |

## Decisions outstanding

- The local pilot stores models and cache on the configured local model library and refuses jobs below 10 GiB free. Set long-term quotas, backup policy, and unplug recovery before installing more model families.
- The first artist review uses a 24-frame excerpt from the approved Nawa tall toe-place sneak and scoped pose references. Choose the native Blender delivery plates, target line weight, failure examples, and a representative shot with holds and occlusion for model qualification.
- Qualify one recipe down to revision, exact files, conversion and license for each component. Start with weights already on the Mac if they form a compatible and eligible recipe. Discovery in shared storage does not grant permission to import into Standalone or imply distribution rights.
- Decide whether the first release needs alpha output and editable frame sequences, or whether an opaque review plate plus the sequence manifest is sufficient. Alpha and exact frame mapping are independent of model choice.
- The first implementation is scoped to the Standalone line-art pilot. Blender and CEP changes remain outside this slice.
