#!/usr/bin/env python3
"""Fetch the pinned official Sparkle archive into a local build cache."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import posixpath
import shutil
import stat
import subprocess
import tarfile
import tempfile

VERSION = "2.10.0"
ARCHIVE_SHA256 = "c2bf58aa8387266ac179357b1415d6f2635f044da8be41042af32425dae6da0c"
ARCHIVE_URL = f"https://github.com/sparkle-project/Sparkle/releases/download/{VERSION}/Sparkle-{VERSION}.tar.xz"
ROOT = Path(__file__).resolve().parents[1]


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def normalize_member(name: str) -> PurePosixPath | None:
    while name.startswith("./"):
        name = name[2:]
    path = PurePosixPath(name)
    if path.parts and path.parts[0] not in ("Sparkle.framework", "LICENSE"):
        return None
    if path.is_absolute() or not path.parts or any(part in ("", ".", "..") for part in path.parts):
        raise ValueError(f"unsafe archive path: {name!r}")
    return path


def validate_link(member_path: PurePosixPath, linkname: str) -> None:
    target = PurePosixPath(linkname)
    if target.is_absolute():
        raise ValueError(f"absolute archive link: {member_path} -> {linkname}")
    base = str(member_path.parent)
    normalized = posixpath.normpath(posixpath.join(base, linkname))
    if normalized == ".." or normalized.startswith("../"):
        raise ValueError(f"archive link escapes output: {member_path} -> {linkname}")
    if member_path.parts[0] == "Sparkle.framework" and not normalized.startswith("Sparkle.framework/"):
        raise ValueError(f"archive link escapes framework: {member_path} -> {linkname}")


def verify_archive(path: Path) -> None:
    actual = sha256(path)
    if actual != ARCHIVE_SHA256:
        raise ValueError(f"Sparkle archive checksum mismatch: {actual}")


def tree_inventory(root: Path) -> list[dict[str, str]]:
    inventory = []
    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root).as_posix()
        if relative.split("/", 1)[0] not in ("Sparkle.framework", "LICENSE"):
            continue
        if path.is_symlink():
            inventory.append({"path": relative, "type": "symlink", "target": path.readlink().as_posix()})
        elif path.is_file():
            mode = f"{stat.S_IMODE(path.stat().st_mode):04o}"
            inventory.append({"path": relative, "type": "file", "mode": mode, "sha256": sha256(path)})
        elif path.is_dir():
            mode = f"{stat.S_IMODE(path.stat().st_mode):04o}"
            inventory.append({"path": relative, "type": "directory", "mode": mode})
        else:
            raise ValueError(f"unsupported Sparkle cache entry: {path}")
    return inventory


def extract_payload(archive: Path, staging: Path) -> None:
    with tarfile.open(archive, "r:xz") as bundle:
        members = []
        for member in bundle.getmembers():
            path = normalize_member(member.name)
            if path is None:
                continue
            if path.parts[0] == "LICENSE" and len(path.parts) != 1:
                raise ValueError("unexpected nested LICENSE path")
            if member.issym() or member.islnk():
                validate_link(path, member.linkname)
            members.append((member, path))
        bundle.extractall(staging, members=[member for member, _path in members], filter="data")


def verified_inventory(archive: Path, parent: Path) -> list[dict[str, str]]:
    verify_archive(archive)
    with tempfile.TemporaryDirectory(prefix="sparkle-verify-", dir=parent) as temporary:
        staging = Path(temporary)
        extract_payload(archive, staging)
        return tree_inventory(staging)


def verify_cache(cache: Path) -> bool:
    archive = cache.parent / f"Sparkle-{VERSION}.tar.xz"
    expected = verified_inventory(archive, cache.parent)
    recorded = json.loads((cache / "TREE-INVENTORY.json").read_text(encoding="utf-8"))
    actual = tree_inventory(cache)
    return recorded == expected and actual == expected


def extract_pinned_archive(archive: Path, output_root: Path) -> Path:
    verify_archive(archive)
    destination = output_root / f"Sparkle-{VERSION}"
    if destination.exists():
        raise FileExistsError(f"preserving existing Sparkle cache: {destination}")
    output_root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="sparkle-extract-", dir=output_root) as temporary:
        staging = Path(temporary) / "payload"
        staging.mkdir()
        extract_payload(archive, staging)
        framework = staging / "Sparkle.framework"
        license_file = staging / "LICENSE"
        if not (framework / "Versions/B/Sparkle").is_file() or not license_file.is_file():
            raise ValueError("pinned Sparkle archive is missing its framework or license")
        (staging / "PROVENANCE.md").write_text(
            (ROOT / "native/updater/Sparkle-2.10.0-PROVENANCE.md").read_text(),
            encoding="utf-8",
        )
        (staging / "ARCHIVE-SHA256.txt").write_text(
            f"{ARCHIVE_SHA256}  Sparkle-{VERSION}.tar.xz\n", encoding="ascii"
        )
        inventory = tree_inventory(staging)
        (staging / "TREE-INVENTORY.json").write_text(
            json.dumps(inventory, sort_keys=True, separators=(",", ":")) + "\n",
            encoding="utf-8",
        )
        staging.rename(destination)
    return destination


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / ".tooling/sparkle")
    parser.add_argument("--archive", type=Path, help="verify/extract a previously downloaded archive")
    parser.add_argument("--verify-cache", type=Path, help="verify an existing Sparkle-2.10.0 cache against the pinned archive beside it")
    args = parser.parse_args()
    if args.verify_cache:
        cache = args.verify_cache.expanduser().resolve()
        try:
            valid = verify_cache(cache)
        except (OSError, ValueError, json.JSONDecodeError) as error:
            raise SystemExit(f"Sparkle cache verification failed: {error}") from error
        if not valid:
            raise SystemExit("Sparkle framework cache differs from the pinned archive")
        print(cache)
        return 0
    output_root = args.output.expanduser().resolve()
    output_root.mkdir(parents=True, exist_ok=True)
    if args.archive:
        archive = args.archive.expanduser().resolve()
        verify_archive(archive)
        cached_archive = output_root / f"Sparkle-{VERSION}.tar.xz"
        if archive != cached_archive:
            if cached_archive.exists():
                verify_archive(cached_archive)
            else:
                shutil.copy2(archive, cached_archive)
            archive = cached_archive
    else:
        archive = output_root / f"Sparkle-{VERSION}.tar.xz"
        if archive.exists():
            verify_archive(archive)
        else:
            with tempfile.NamedTemporaryFile(prefix="sparkle-download-", dir=output_root, delete=False) as tmp:
                temporary_archive = Path(tmp.name)
            try:
                subprocess.run(
                    ["/usr/bin/curl", "--fail", "--location", "--silent", "--show-error",
                     "--proto", "=https", "--proto-redir", "=https", "--max-time", "120",
                     ARCHIVE_URL, "--output", str(temporary_archive)],
                    check=True,
                    timeout=130,
                )
                verify_archive(temporary_archive)
                temporary_archive.replace(archive)
            finally:
                temporary_archive.unlink(missing_ok=True)
    result = extract_pinned_archive(archive, output_root)
    print(result)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
