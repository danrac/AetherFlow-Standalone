#!/usr/bin/env python3
"""Opt-in transfer of verified FLUX registration to an isolated review profile.

This does not install models or execute providers. It preserves current signed
worker qualification and file-stamp checks by running native inventory against
that candidate's actual bundled resources before publishing metadata.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

MARKER = b"AetherFlow local test profile v1\n"
COMPONENTS = {"flux2_klein_model", "mflux_runtime"}


def run(source: Path, profile: Path, diagnostics: Path, resources: Path) -> None:
    profile = profile.absolute()
    if profile.resolve() != profile or (profile / ".aetherflow-local-test-profile").read_bytes() != MARKER:
        raise ValueError("Target must be an existing marked, canonical review profile")
    directory = profile / "AetherFlow"
    destination = directory / "runtime-locations.json"
    if directory.is_symlink() or destination.exists() or destination.is_symlink():
        raise ValueError("Refusing to overwrite or redirect an existing runtime registration")
    origin = json.loads(source.read_bytes())
    if origin.get("format") != "aetherflow.runtime-locations" or origin.get("version") != 2:
        raise ValueError("Unsupported source registration")
    if COMPONENTS.intersection(origin.get("disabled_components", [])):
        raise ValueError("Host FLUX is disabled")
    enrollment = {
        "format": origin["format"], "version": origin["version"],
        "models_root": origin["models_root"], "backup_root": None,
        "bindings": {key: origin["bindings"][key] for key in COMPONENTS},
        "disabled_components": [], "image_provider": "flux2_klein",
        "verification_receipts": {key: origin["verification_receipts"][key] for key in COMPONENTS},
    }
    # Preserve prior verification stamps/digests, never fabricate or re-pin.
    payload = json.dumps(enrollment, separators=(",", ":")).encode()
    with tempfile.TemporaryDirectory(prefix="verified-flux-review-", dir=profile.parent) as tmp:
        probe = Path(tmp) / "profile"
        (probe / "AetherFlow").mkdir(parents=True)
        (probe / ".aetherflow-local-test-profile").write_bytes(MARKER)
        (probe / "AetherFlow/runtime-locations.json").write_bytes(payload)
        binary = Path(tmp) / "Probe/Contents/MacOS/afs-diagnostics"
        binary.parent.mkdir(parents=True)
        shutil.copy2(diagnostics, binary)
        (binary.parent.parent / "Resources").symlink_to(resources.resolve(), target_is_directory=True)
        env = dict(os.environ, AETHERFLOW_LOCAL_TEST_PROFILE=str(probe))
        env.pop("AETHERFLOW_GENERATION_DEVELOPMENT_ROOT", None)
        result = json.loads(subprocess.check_output([str(binary)], env=env, timeout=180))
        inventory = result["runtime_manager"]["inventory"]
        statuses = {component["id"]: component["status"] for component in inventory["components"]}
        if statuses.get("flux2_klein_model") != "qualified" or statuses.get("mflux_runtime") != "verified" or not inventory["flux_enabled"]:
            raise ValueError(f"Candidate's native inventory does not qualify current FLUX: {statuses}")
    directory.mkdir(exist_ok=True)
    fd, temp = tempfile.mkstemp(prefix=".runtime-enrollment-", dir=directory)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(payload)
            stream.flush()
            os.fsync(stream.fileno())
        # Hard link publishes without overwriting a concurrently created config.
        os.link(temp, destination)
    finally:
        os.unlink(temp)
    print("FLUX qualified; MFLUX verified; existing registration reused. No model bytes, legacy package, backup paths, settings, or user project copied.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-registration", type=Path, required=True)
    parser.add_argument("--review-profile", type=Path, required=True)
    parser.add_argument("--diagnostics", type=Path, required=True)
    parser.add_argument("--candidate-resources", type=Path, required=True)
    args = parser.parse_args()
    run(args.source_registration, args.review_profile, args.diagnostics, args.candidate_resources)
