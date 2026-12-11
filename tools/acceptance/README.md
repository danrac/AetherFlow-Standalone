# Clean-system runtime acceptance tools

`examples/runtime_acceptance.rs` exercises the production Runtime Manager, caption jobs, and FLUX generation APIs. It is an instrumented CLI acceptance tool, not the main GUI executable. Its JSONL output is bounded to 400 progress events and 1 MiB per event. Receipt summaries retain their full-file SHA-256 and component identity digests without dumping every file stamp. Artifact hashing uses the application's Rust SHA-256 with bounded reads; model weights are never loaded wholesale for reporting.

Build the standalone tools on the host; the guest needs neither developer tools nor system Python/pip:

```sh
MACOSX_DEPLOYMENT_TARGET=26.0 sh tools/cargo.sh build --offline --locked --release --example runtime_acceptance
xcrun clang -mmacosx-version-min=26.0 -fobjc-arc -Wall -Wextra -Werror -O2 tools/acceptance/metal_probe.m -framework Foundation -framework Metal -o metal-probe
```

Copy `target/release/examples/runtime_acceptance` into an **acceptance-only app copy's** `Contents/MacOS` before signing that copy. Preserve the shipping `Contents/Resources/generation` adapters beside it. The generation API requires this app layout; development-root overrides and source-tree adapters are refused. Caption-only jobs use the downloaded managed caption runtime and do not require generation resources. This proves the production APIs in an instrumented copy; it does not establish acceptance of the exact main GUI executable or its signing/Gatekeeper behavior.

With no profile override in a fresh guest, production storage defaults to the guest user's `~/Library/Application Support/AetherFlow/Models`. The harness refuses custom model-library locations, resolved components outside that library, development/fallback variables, and dynamic-library injection/search-path overrides. It does not set capability overrides or install Python, packages, or developer tools.

Commands:

```sh
runtime_acceptance snapshot
runtime_acceptance install sam
runtime_acceptance install captions
runtime_acceptance captions /absolute/known-phrase.wav
runtime_acceptance captions-only /absolute/known-phrase.wav
runtime_acceptance install flux
runtime_acceptance flux /absolute/new-flux-output-directory
runtime_acceptance all /absolute/new-flux-output-directory /absolute/known-phrase.wav
runtime_acceptance --cancel-after-ms 1000 install sam
```

`all` continues independent caption checks if a FLUX install/job fails. Failed phases and missing Metal support remain failures. A successful SAM install establishes checkpoint integrity and binding, not Roto inference. The FLUX jobs require the exact enrolled 128/512 output SHA-256, native `mlx-metal` result, one GPU image conversion, and CPU image conversion disabled. FLUX requires Apple silicon and macOS 26.2 or later; the core app and probe have a separate macOS 26.0 floor.

Host tests must pass `--profile /absolute/existing-marked-profile`. Create that directory explicitly with the production marker `.aetherflow-local-test-profile` containing exactly `AetherFlow local test profile v1` followed by a newline. The harness validates the marker and never creates or changes it. `--timeout-seconds N` bounds job waits and requests cooperative install cancellation after 1–3600 seconds.

The independent audio fixture is 7 seconds of 16 kHz mono PCM16, speaking: “Hello world. This is our shared story. Thank you for watching.” Its SHA-256 is `ee4365412b16db3cb895661716aa9c177465e0399746b53e15d30297310e7831`. Transcription accepts WER ≤ 0.15, English identification, and in-range word times. Translation must report Spanish, preserve exact cue IDs/times, and contain `historia` and `gracias`.

`metal-probe` independently enumerates native Metal devices/families, compiles a small shader through the actual runtime, dispatches 1,024 integer computations, and checks every result against an independent scalar oracle. It has no software fallback. A successful small compute probe does not establish MPS/MLX compatibility or model inference. VM results describe that VM's actual capabilities, not a physical clean Mac.
