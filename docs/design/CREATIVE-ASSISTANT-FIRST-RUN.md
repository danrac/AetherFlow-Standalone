# Creative Assistant runtime for the first-run Mac package

The model-free Apple Silicon build can include the verified programs Creative Assistant needs for local inference. The artist can open and edit projects before setup. **Download & Use** installs model weights separately through Runtime Manager and verifies readiness before selecting the model.

## Artist path

Open **Window → Creative Assistant** or the Creative Assistant section in **Runtime Manager**. A model-free install shows setup directly in the panel. **Download & Use** displays the exact enrolled file sizes and destination. **Verify & Use** checks an existing copy offline. The signed local runtime is verified before weights are fetched. The readiness request is short and uses no project data. After it succeeds, Studio opens or focuses Creative Assistant in the project that requested the check, keeping its selected conversation and draft. If another project opens during setup, **Open Creative Assistant** remains available in Runtime Manager. **Verify & Use** rechecks existing files after a temporary failure.

Send an editable design brief and review the native proposal. Apply only the desired result and use one Undo if needed. Save the project to retain its named conversations, drafts and verified approved-composition references in local application data. When you reopen the project, resume the saved conversation and select **Resume approved composition**. The current motion follow-up supports one existing track's interpolation on an approved standalone graphic. Changes outside the conversation invalidate the stored approval and require a fresh review.

## Runtime input for packaging

Supply one approved directory to `--assistant-runtime-source` in `tools/build_local_test.py` or `tools/stage_release_preview.py`. The packaging tools copy and inventory the directory and seal it with the app.

- `python/bin/python3` needs a pinned, relocatable ARM64 Python with its standard library, an ABI-matched `psutil` package and native extension, and the dependencies required to import and run them from the staged path.
- `ollama/bin/ollama` needs the executable and relative, complete runtime dependency closure for the selected pinned build, including required backend dylibs and Metal resources.
- `notices/` contains the versions, provenance, license and third-party notices for the included components. Verify redistribution terms before release.

The input accepts regular files and directories and is capped at 2 GiB and 32,768 files. Its three top-level directories are `python`, `ollama` and `notices`. Exclude links, developer caches, model weights, user state and credentials. The packager writes a SHA-256 inventory and checks that the staged payload matches. This verifies payload integrity. Relocation and inference readiness need the exact-package tests below.

## Local staging status

No enrolled payload or packaged runtime manifest was found in the isolated checkout's build/tooling outputs, Creative Assistant diagnostics, AetherFlow App Support or the known external runtime library. The installed Ollama 0.40.16 app provides a potential source for review. Its ARM64 executable targets macOS 14 and ships alongside backend libraries and Metal resources. The Homebrew Python points into the Cellar and targets macOS 26. Those installations require an approved, pinned relocatable runtime tree before use as package input.

## Qualification

Record the versions, component digests, matching Python and psutil ABI, dependency paths and minimum supported macOS version. Check the dependency closure after relocation with development dependencies absent. Stage the exact Apple Silicon app and use a clean profile to verify ordinary editing offline, explicit local model installation, and an offline Creative Assistant job after restart. The detailed acceptance steps cover Apply, Undo and save/reopen. [Model-free distribution and release acceptance](CREATIVE-ASSISTANT-DISTRIBUTION.md)

## Candidate pins for review

These pins identify the first candidate to qualify. The upstream pages were checked for release metadata only. Archive bytes, extraction, signatures, notices, ABI imports, dependency closure and inference have yet to be checked. These pins do not enroll the artifacts.

| Component | Exact published asset | Published SHA-256 | Published size and target |
| --- | --- | --- | --- |
| Astral CPython 3.12.16, build 20261215 | `cpython-3.12.16+20261215-aarch64-apple-darwin-install_only.tar.gz` | `8f49cf65aeaf5f9e412ba809c8fd298bdd062e51995dcbe68fc566d70495ead4` | 21.8 MB. ARM64, configured to target macOS 11. [Release assets](https://github.com/astral-sh/python-build-standalone/releases/expanded_assets/20261215) · [Pinned build target](https://raw.githubusercontent.com/astral-sh/python-build-standalone/20261215/cpython-unix/targets.yml) |
| psutil 7.2.2 | `psutil-7.2.2-cp36-abi3-macosx_11_0_arm64.whl` | `1a7b04c10f32cc88ab39cbf606e117fd74721c831c98a27dc04578deb0c16979` | 129.9 kB. ARM64 macOS 11 wheel. The CPython stable ABI tag admits CPython 3.12 in principle. PyPI records this upload without Trusted Publishing provenance. [PyPI wheel record](https://pypi.org/project/psutil/7.2.2/#psutil-7.2.2-cp36-abi3-macosx_11_0_arm64.whl) |
| Ollama 0.40.16 | `ollama-darwin.tgz` | `a743717494315da7cd352982b805f6b992d4b4452ca117fd5fbf86c4ee46fca0` | 177 MB. The same version as the locally installed candidate. The tag’s release workflow targets macOS 14. The archive packaging script includes runner programs, libraries, Metal resources and notices. [Release assets](https://github.com/ollama/ollama/releases/expanded_assets/v0.40.16) · [Pinned build workflow](https://github.com/ollama/ollama/blob/v0.40.16/.github/workflows/release.yaml) · [Pinned archive script](https://github.com/ollama/ollama/blob/v0.40.16/scripts/build_darwin.sh) |

The current 1.02.34 Studio preview floor is macOS 26.0. The published targets above fit that floor on paper. Ollama 0.40.16 exceeds the historical macOS 13 base target. The highest actual Mach-O deployment minimum in the final app controls its declared floor. The final clean-profile run must use the advertised platform. [Studio build requirements](../BUILDING.md) · [Ollama macOS requirements](https://docs.ollama.com/macos)

The upstream archive sizes total about 199 MB. The prepared runtime tree is capped at 2 GiB. Budget disk for the input archives, extracted tree, staging copy and final app archive separately. Exact extracted and packaged sizes depend on the inspected bytes. The separate Qwen setup currently budgets 6,550,825,550 bytes of weights plus a 2 GiB reserve, 8,698,309,198 bytes total for an empty model library. Keep that library outside the app. Studio's 12 GiB available-memory setup threshold is separate from disk space.

### Prepare and qualify after approval

1. Obtain the three exact assets and compare SHA-256 before extraction. Retain the release, URL, hash, size and any independently verified attestation or code-signature evidence. A matching archive digest establishes identity with the published archive. Use the pinned upstream metadata as the comparison record.
2. Extract into a disposable staging directory. Inspect archive names and links before writing. Lay out the standalone Python under `python/`, place the verified wheel into that Python's own site-packages offline, and retain wheel metadata. Confirm it imports under the same isolated interpreter flags Studio uses and that its native extension comes from the staged tree. Assign `python/bin/python3` to a regular ARM64 executable. When an upstream alias is a symlink, flatten only its verified internal target and retest the relocated path. Keep compatible Python stdlib and bundled libraries.
3. Preserve Ollama’s shipped relative layout and place the runner at `ollama/bin/ollama`. Confirm how it discovers the sibling runner programs, backend dylibs and Metal resources when launched from that layout. Inspect all dynamic load commands and rpaths with `otool`, compare arm64 deployment metadata, and resolve all non-system dependencies inside the runtime tree. Discover the actual backend resources from the verified archive. Keep the Metal backend resources with their corresponding libraries.
4. Copy the exact upstream notices into `notices/` and record component versions and modifications. Keep CPython’s PSF and bundled third-party notices, the standalone distribution’s applicable license files, the psutil BSD-3-Clause notice, Ollama’s MIT license, and the verbatim license/notice files for the included Go, llama.cpp/GGML, MLX and other native dependencies. Confirm the archive’s notice coverage and any separate source or notice obligations during release review. [CPython license](https://docs.python.org/3.12/license.html) · [psutil license](https://github.com/giampaolo/psutil/blob/release-7.2.2/LICENSE) · [Ollama license](https://github.com/ollama/ollama/blob/v0.40.16/LICENSE)
5. Run `python3 -B tools/build_local_test.py --inspect-assistant-runtime /absolute/path/to/approved-tree`. This reports file counts, size and deployment metadata, checks the three required ARM64 objects, and rejects outside absolute library references. It does not execute the staged files. Verify relative dependencies and backend discovery in a relocated clean environment before running qualification. Preserve the prepared tree and review receipts before staging or signing. The exact sealed app still needs the offline first-run and native preview acceptance described above.

The next step requires authorization to obtain or supply these three candidate archives. Approval to use them in a redistributed Studio package and the release identity remain separate gates. No binaries or weights were downloaded while preparing this dossier.
