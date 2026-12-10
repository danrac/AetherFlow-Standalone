"""Stage the pilot's exact local FP16 snapshot without contacting a model hub."""
import hashlib
import json
import os
from pathlib import Path
import re
import tempfile

from lineart_pilot import MODEL_ID, MODEL_REVISION, ROOT, hash_file, require_store
from lineart_mps import MODEL_FILES


def main():
    require_store()
    local = (
        Path.home() / "Library/Application Support/AetherFlow/models"
        / "diffusers__stable-diffusion-xl-inpainting"
    ).resolve(strict=True)
    dest = ROOT / "models" / MODEL_ID
    if dest.exists() or dest.is_symlink():
        raise SystemExit(f"Model directory already exists: {dest}")
    identities = {}
    for name in MODEL_FILES:
        path = local / name
        pin = local / ".cache/huggingface/download" / f"{name}.metadata"
        revision, etag, _ = pin.read_text().splitlines()
        if revision != MODEL_REVISION or not re.fullmatch(r"([0-9a-f]{40}|[0-9a-f]{64})", etag):
            raise ValueError(f"Unexpected local model revision or content hash for {name}")
        if not path.is_file() or not 0 < path.stat().st_size < 8 * 1024**3:
            raise ValueError(f"Missing or oversized local model file {name}")
        identities[name] = etag
    checksums = {}
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix=".lineart-model-", dir=dest.parent) as temporary:
        package = Path(temporary) / "package"
        for name, etag in identities.items():
            source = local / name
            target = package / "weights" / name
            target.parent.mkdir(parents=True, exist_ok=True)
            content = hashlib.sha256()
            blob = hashlib.sha1()
            size = source.stat().st_size
            blob.update(f"blob {size}\0".encode())
            written = 0
            with source.open("rb") as reader, target.open("xb") as writer:
                while chunk := reader.read(8 * 1024**2):
                    writer.write(chunk)
                    content.update(chunk)
                    if len(etag) == 40:
                        blob.update(chunk)
                    written += len(chunk)
            actual = blob.hexdigest() if len(etag) == 40 else content.hexdigest()
            if written != size or etag != actual or hash_file(target) != content.hexdigest():
                raise ValueError(f"Fingerprint mismatch for {name}")
            checksums[name] = content.hexdigest()
            print(f"Verified {name} ({size} bytes)", flush=True)
        receipt = {
            "id": MODEL_ID,
            "upstream": "diffusers/stable-diffusion-xl-1.0-inpainting-0.1",
            "revision": MODEL_REVISION,
            "license": "CreativeML Open RAIL++-M",
            "scope": "local-research",
            "files": checksums,
        }
        (package / "inventory.json").write_text(json.dumps(receipt, indent=2) + "\n")
        package.rename(dest)
    print(dest / "inventory.json", flush=True)


if __name__ == "__main__":
    main()
