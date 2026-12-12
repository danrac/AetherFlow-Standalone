# Automatic model installation

Open **Window → Runtime Manager** and use the install card for the operation you
want. The installer downloads its private runtime and model dependencies,
checks the pinned versions and file hashes, and connects the installed files to
AetherFlow. Artists do not need to install Python, pip, Homebrew, or a separate
MLX environment.

Models default to `~/Library/Application Support/AetherFlow/Models` on macOS.
They stay outside the signed application and survive app updates. Choose another
library before installation to use an external drive. An unavailable selected
library produces a reconnect message; installation does not silently switch back
to the system drive.

## Available installs

- **Roto Brush:** the enrolled SAM 2.1 small checkpoint is downloaded directly
  from Meta. The signed Roto helper comes with the app and receives the verified
  checkpoint through its bounded binary transport.
- **FLUX.2 Klein:** the private frozen MFLUX/MLX runtime is downloaded separately
  from a versioned AetherFlow runtime release. Twelve model files, approximately
  4.62 GB, are downloaded directly from the pinned upstream Hugging Face revision.
  Once both components verify, AetherFlow binds them and selects FLUX as the image
  provider. Supported image sizes remain 128 × 128 and 512 × 512 with four steps.
- **Speech and translation:** the frozen caption runtime and the models required
  by each component are installed separately. A completed speech component
  remains installed if a later translation download is cancelled or fails.

The enrolled FLUX runtime requires **Apple silicon and macOS 26.2 or newer**.
The minimum OS comes from the actual MLX binaries in this package, not a general
claim about all MLX versions. Image generation requires at least **10 GiB of
available memory**; a computer with other large applications running may need
those applications closed before generation. There is no CPU image fallback.

The cards show download size and progress. **Cancel** stops downloading or
extracting new files; cancellation before activation prevents new bindings. Completed, verified cache files can be reused on the next attempt.
Existing model files are preserved if their contents differ from the enrolled
version; the installer never overwrites an unrelated model directory.

## Caption upgrades

Use the same **Install speech & translation** action for a recognized older
managed caption package. AetherFlow verifies the existing package, prepares the
current runtime and every installed operation together, then activates the
complete replacement. An upgrade never mixes an older translation model with a
newer shared runtime. Cancelling before activation or a download/conversion
failure preserves the previous package. A cancellation arriving after activation
finishes that completed installation and its bindings.

Only source-enrolled predecessor packages can upgrade automatically. Unknown or
modified packages, extra files and links are refused without replacement. Choose
a fresh library or use supported component removal for an intentionally changed
package. New installations still install speech and translation independently,
so completing speech is useful even if a later translation download is cancelled.

## Release and verification contract

Application archives and AetherFlow runtime archives contain no model weights.
Runtime artifacts are versioned independently of the editor, with their archive
SHA-256, byte count, and complete file inventory embedded in the editor source.
Runtime extraction rejects links, unsafe paths, unexpected files, changed bytes,
and unsupported platforms. The runtime app is signed and, for a public signed
release, notarized and stapled before the final archive inventory is generated.
An ad-hoc development package is not a notarized release.

FLUX model files come from
[`mlx-community/flux2-klein-4b-4bit` at the enrolled revision](https://huggingface.co/mlx-community/flux2-klein-4b-4bit/tree/860e87183ceb29e39627c0612ebd66d8ea66e68c).
The source pins are in `native/runtime-distribution/flux-model.json`; frozen
runtime pins are in `native/runtime-distribution/flux-runtime.json`.

Model-file verification and inference qualification are separate. The enrolled
FLUX provider requires the pinned model inventory, an accepted runtime identity,
and the exact adapter sources associated with the 128/512 Metal qualification
receipts. The frozen launcher runs only the bundled adapter whose source matches
the host enrollment. Generation is network denied and does not call a system
Python installation. Legacy explicitly bound development environments remain
readable; automatic installation does not depend on them.

Developer builders live in `tools/generation/build_flux_distribution.py`,
`normalize_flux_app.py`, and `package_flux_distribution.py`. The finalizer rejects
model/test weight files and requires a valid strict deep runtime-app signature.
Finalize the runtime archive only after the signing and stapling steps; changing
signed bytes changes the pinned inventory and requires renewed acceptance.
