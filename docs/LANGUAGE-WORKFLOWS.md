# Offline speech and caption languages — 0.68

## Artist workflow

Open **Window → Captions → Transcription & languages**. Import an audio/video item into the Project first, select it in the source menu, choose source In/Out and Comp start in milliseconds, then **Transcribe source range**. Review the proposed text and use the result explicitly. Save corrections in the SRT editor before translating or switching languages. **Translate saved English captions → Spanish** operates on that corrected text; it does not transcribe again. Review and accept Spanish, then switch between saved source/English/Spanish versions. Publication remains a separate **Publish / Update text layers** action. Export saved SRT exports the selected language.

Analysis does not replace captions automatically. Save unsaved caption edits before starting an analysis, accepting a proposal, or switching language. Accepting a result and publishing text are separate undoable document transactions. Existing published layer edits remain protected by the explicit replacement choice. Switching a caption language alone does not modify already published layers; publish when ready.

**Window → Runtime Manager** shows a separate language component, local model sizes and paths, and an entry point to Captions. This local build includes an isolated language package in the app Resources; it does not use the CEP installation, Homebrew Python, cloud inference or an account. Models load only for a job and are released afterward. Opening a project or Runtime Manager does not download models or start inference. Adding/replacing arbitrary language model packages through the manager is not implemented; this build contains the two audited model versions below.

## Deliberate baseline limits

- At most 120 seconds per source request and 64 non-overlapping cues per composition, with up to eight saved language records. Source times are item-relative, before composition trims, retiming, layer effects or mixing. This is not transcription of a rendered composition mix.
- Whisper Tiny can identify multiple languages, but this release's real speech fixtures validate English only. Translation is specifically **English → Spanish**; the UI refuses translation from a known non-English version. Imported SRT is treated as user-declared English when that explicitly labeled translation action is chosen.
- Results require review. Tiny-model word timestamps and recognition are estimates, not forced alignment or a general accuracy guarantee. Word measurements remain provenance, not synchronized editable karaoke timing after text corrections.
- Styling uses the existing font system. Line breaks are editable SRT text; there is no automatic reading-speed/line-length layout or cross-language resegmentation yet. Long captions may need line breaks or a smaller font. Publication uses normal editable text layers.
- Caption graph nodes, reusable language workflow packages, broader language-pair installation and speech capability/script API coverage are still open. Do not describe this UI baseline as the completed language-node roadmap.
- Native macOS decoder is implemented. A 16 kHz mono PCM16 WAV path is retained for other platforms; Windows runtime packaging and execution are **NOT RUN**.
- Native menu → Runtime Manager → Captions → transcription controls have been exercised successfully in 0.68. Full hands-on inference/publication acceptance remains **NOT RUN**. Synthetic egui input and actual inference/render tests are distinct evidence.

## Data and execution contracts

`src/captions.rs` retains the authoritative composition caption track in `org.aetherflow.captions.v1`. Optional language/versions fields preserve older project compatibility in the new app. Older applications can still render published ordinary text but are not language-metadata editors. Each saved version contains editable cues, source cues supplied to translation, original word measurements where supplied, model identity, source item ID and source/destination range. The active editable cues are archived before switching language or accepting a replacement. Shared caption style and publication ownership use the existing track and text model.

Cue and word boundaries are integer milliseconds. The existing rational `Time(ms,1000)` maps published layers into composition time without frame-rate accumulation. The macOS helper reads source presentation timestamps and writes 16 kHz mono float32 PCM into the selected source range; initial silence/gaps are retained. An Out beyond available audio is zero-padded if the range contains audio; a range with no audio is rejected. Resampling happens in AVFoundation. There is no application of a layer's trim/rate/parent transforms to source analysis.

`src/language.rs` starts a bundled worker with a bounded JSON request, an eight-event bounded queue and 1 MiB response-line limit. Audio storage is bounded to 120 × 16,000 float samples (7.68 MB), in addition to decoder/model memory. `language_ui.rs` captures session/revision/composition identity and local source length/modification time; edits, undo, reopening or source changes invalidate running and pending results. Thirty-minute job timeout and cancellation kill the owned worker process group on Unix, including its decoder child. No project-supplied executable or script is run.

The worker is one-shot and strictly offline. Whisper uses CPU int8, four threads, beam 5, word timestamps, no previous-text conditioning, and VAD with 80 ms padding/350 ms minimum silence. This shorter padding avoids assigning a large leading silence to the first word in the delayed fixture. Translation uses CTranslate2 int8, SentencePiece, beam 5 and a 400-source-token cue limit. Each translated cue retains its ID and time interval; no synthetic word timings are manufactured for translations. No smoothing/interpolation is applied to caption timing.

## Model, code and packaging record

- Faster Whisper 1.2.1 and CTranslate2 4.8.0: MIT.
- Speech weights: `Systran/faster-whisper-tiny`, revision `d90ca5fe260221311c53c58e660288d3deb8d356`, MIT.
- Translation weights: `Helsinki-NLP/opus-mt-en-es`, revision `5bc4493d463cf000c1f0b50f8d56886a392ed4ab`, model card Apache-2.0. Converted once to int8 CTranslate2 with the isolated development converter; Torch/Transformers are not artist-runtime dependencies.
- SentencePiece 0.2.1: Apache-2.0. ONNX Runtime supplies Whisper VAD; its supplied notices are included and telemetry events are explicitly disabled.
- Exact checkpoint hashes, conversion output hashes, dependencies and supplied notices live in `native/language/`. Sources: [Faster Whisper](https://github.com/SYSTRAN/faster-whisper/tree/v1.2.1), [speech model](https://huggingface.co/Systran/faster-whisper-tiny/tree/d90ca5fe260221311c53c58e660288d3deb8d356), [translation model](https://huggingface.co/Helsinki-NLP/opus-mt-en-es/tree/5bc4493d463cf000c1f0b50f8d56886a392ed4ab), [CTranslate2](https://github.com/OpenNMT/CTranslate2/tree/v4.8.0).

The default PyAV wheel was found to include GPL codecs. It is used only by the development fixture generator, **excluded from the shipped language runtime**. `build_runtime.py` applies a recorded, hash-checked MIT upstream patch deferring optional PyAV imports. Whisper receives NumPy PCM directly; its legacy PyAV decoder is not exposed. The application uses the existing `afs-movie` native helper. No model code executes during project loading. This is an ad-hoc signed local alpha, not an externally cleared/notarized release.

## Reproducible validation

The test sentence is independently authored: “Hello world. This is our shared story. Thank you for watching.” Generate it with macOS `say -v Samantha -r 145 -o out/prototype/language-fixture/speech.aiff ...`. `tools/language/make_video_fixture.py` creates an H.264/AAC MOV with a one-second audio delay. Fixtures are synthetic; no private footage is uploaded.

Commands, from this checkout:

```
.tooling/language/venv/bin/python tools/language/build_runtime.py
sh tools/build_movie.sh
cp target/release/afs-movie .tooling/language/afs-movie
.tooling/language/venv/bin/python tools/language/make_video_fixture.py
.tooling/language/venv/bin/python tools/language/validate_runtime.py
AETHERFLOW_LANGUAGE_DEVELOPMENT_ROOT="$PWD" sh tools/cargo.sh test --offline --locked --lib real_packaged_job_and_cancellation -- --ignored
sh tools/cargo.sh test --offline --locked --bin aetherflow-studio generate_language_demo -- --ignored
python3 tools/validate.py
python3 tools/validate_gpu.py
```

Native decoder/GPU tests require normal macOS process access beyond the development sandbox. The language package must be assembled at `out/language-package` for the explicit Rust worker test. `tools/language/download_models.py` is an intentional developer provisioning action, never called by the application.

Acceptance tolerances were set before judging results: word error rate ≤0.15 on the complete 11-word phrase; exact preservation of translated cue IDs/times; 16 kHz trim sample error <0.00005; delayed movie first word between 800–1400 ms for the one-second delay. The original 400 ms VAD padding failed the movie timing check (660 ms); 80 ms padding passed (980 ms). The WAV trim error measured zero and the full phrase measured zero word errors. On Apple M4/macOS 26.5.2, the recorded new-process run took 5.985 s for AIFF transcription, 0.597 s for translation and 0.740 s for the delayed MOV. These totals include startup, decoding and model loading; filesystem cache state was not controlled. See JSON for exact runs. This is not a real-time or corpus-quality claim.

Evidence: `out/prototype/language-fixture/validation.json`, `language-runtime-tests.log`, `language-job-tests.log`, `language-demo.log`, `validate-language.log`, `gpu-language.log`. The explicit demo test uses real model results, clicks the review button with synthetic pointer events, verifies atomic undo, preserves English, republishes Spanish without duplicate layers, and checks rendered save/reopen equality. `language-fixture/languages.afp` and `spanish.png` are generated outputs; the image has been inspected. UI and Windows gates remain separate.
