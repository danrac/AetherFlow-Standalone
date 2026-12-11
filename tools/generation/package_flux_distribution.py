"""Finalize a notarized, model-free FLUX runtime and its pinned inventory.

Use --allow-ad-hoc only for an explicitly identified development package.
Release catalogs are written only after the extracted archive passes verification.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile

from normalize_flux_app import WEIGHTS

APP_NAME = "AetherFlowFluxRuntime.app"
ARCHIVE_NAME = "aetherflow-mflux-0.24.0-macos-arm64.tar.gz"


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify_app(app: Path, *, allow_ad_hoc: bool) -> None:
    subprocess.run(
        ["/usr/bin/codesign", "--verify", "--strict", "--deep", str(app)],
        check=True, capture_output=True, timeout=120,
    )
    if not allow_ad_hoc:
        subprocess.run(
            ["/usr/bin/xcrun", "stapler", "validate", str(app)],
            check=True, capture_output=True, timeout=120,
        )
        subprocess.run(
            ["/usr/sbin/spctl", "--assess", "--type", "execute", str(app)],
            check=True, capture_output=True, timeout=120,
        )


def verify_extracted_archive(archive: Path, files: list[dict], *, allow_ad_hoc: bool) -> None:
    expected = {row["path"]: row for row in files}
    with tempfile.TemporaryDirectory(prefix="aetherflow-flux-archive-") as directory:
        extracted = Path(directory)
        with tarfile.open(archive, "r:gz") as tar:
            members = tar.getmembers()
            if len(members) != len(expected) or {row.name for row in members} != set(expected):
                raise RuntimeError("Runtime archive inventory changed during packaging")
            for member in members:
                relative = Path(member.name)
                if not member.isfile() or relative.is_absolute() or ".." in relative.parts:
                    raise RuntimeError("Runtime archive contains a link or unsafe entry")
            tar.extractall(extracted, filter="data")
        for name, row in expected.items():
            path = extracted / name
            if not path.is_file() or path.is_symlink() or path.stat().st_size != row["bytes"] or sha(path) != row["sha256"]:
                raise RuntimeError(f"Extracted runtime file differs from its inventory: {name}")
        # The artist installs the extracted payload. A valid source app alone
        # does not prove the archive preserved its signature and staple ticket.
        verify_app(extracted / APP_NAME, allow_ad_hoc=allow_ad_hoc)


def finalize(package: Path, output: Path, *, allow_ad_hoc: bool = False):
    package, output = package.resolve(), output.resolve()
    archive = output / ARCHIVE_NAME
    catalog = output / "distribution.json"
    if output.is_relative_to(package):
        raise RuntimeError("Distribution output must be outside the runtime package")
    if archive.exists() or catalog.exists():
        raise RuntimeError("Preserving an existing distribution archive or catalog")
    verify_app(package / APP_NAME, allow_ad_hoc=allow_ad_hoc)
    output.mkdir(parents=True, exist_ok=True)
    files = []
    for path in sorted(package.rglob("*")):
        if path.is_symlink():
            raise RuntimeError("Frozen distribution contains a link")
        if path.is_file() and path.relative_to(package).as_posix() != "runtime-inventory.json":
            if path.suffix.lower() in WEIGHTS:
                raise RuntimeError(f"Model/test weights must not be redistributed: {path}")
            # Do not change a signed source app while finalizing it. Canonical
            # installer modes are applied to archive headers and tested below.
            files.append(dict(
                path=path.relative_to(package).as_posix(), bytes=path.stat().st_size,
                sha256=sha(path), executable=os.access(path, os.X_OK),
            ))
    inventory = dict(format="aetherflow.frozen-mflux-runtime", version=1, files=files)
    inventory_file = package / "runtime-inventory.json"
    inventory_file.write_text(json.dumps(inventory, sort_keys=True, separators=(",", ":")) + "\n")
    identity = hashlib.sha256(json.dumps(files, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    archive_files = files + [dict(
        path="runtime-inventory.json", bytes=inventory_file.stat().st_size,
        sha256=sha(inventory_file), executable=False,
    )]
    with archive.open("xb") as target, tarfile.open(fileobj=target, mode="w:gz", compresslevel=6) as tar:
        for row in archive_files:
            path = package / row["path"]
            info = tar.gettarinfo(path, arcname=row["path"])
            info.mode = 0o755 if row["executable"] else 0o644
            info.uid = info.gid = 0
            info.uname = info.gname = ""
            info.mtime = 0
            with path.open("rb") as source:
                tar.addfile(info, source)
    verify_extracted_archive(archive, archive_files, allow_ad_hoc=allow_ad_hoc)
    manifest = dict(
        format="aetherflow.runtime-distribution", version=1, runtime_identity_sha256=identity,
        asset=dict(
            name="FLUX Metal runtime",
            url="https://github.com/danrac/AetherFlow-Standalone/releases/download/runtime-mflux-0.24.0-mlx0.32.5-v1/" + archive.name,
            bytes=archive.stat().st_size, sha256=sha(archive),
        ),
        files=archive_files,
    )
    with catalog.open("x") as target:
        target.write(json.dumps(manifest, indent=2) + "\n")
    print(json.dumps(dict(
        archive=str(archive), runtime_identity_sha256=identity, files=len(archive_files),
        bytes=archive.stat().st_size, extracted_archive_verified=True,
        qualification="ad-hoc development" if allow_ad_hoc else "notarized and assessed",
    )))
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--allow-ad-hoc", action="store_true", help="explicit development exception; never a notarized release")
    args = parser.parse_args()
    finalize(args.package, args.output, allow_ad_hoc=args.allow_ad_hoc)
