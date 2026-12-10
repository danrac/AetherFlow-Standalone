#!/usr/bin/env python3
"""Prepare and validate local, immutable-source video LoRA datasets."""
import argparse
from bisect import bisect_right
from contextlib import contextmanager
from fractions import Fraction
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

from PIL import Image, ImageChops, ImageOps, ImageSequence, ImageStat

MAX_INPUT_FRAMES = 600
ID = re.compile(r"[a-z0-9][a-z0-9_-]{0,127}\Z")
FIELDS = ("character", "action", "emotion", "expression", "posture",
          "direction", "camera", "composition", "timing", "style")


def sha(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def read_json(path):
    return json.loads(path.read_text())


def write_json(path, data):
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")


def check_id(value):
    if not isinstance(value, str) or not ID.fullmatch(value):
        raise ValueError(f"Invalid clip or motion family: {value!r}")
    return value


def library_clip(entry_path, name):
    entry = read_json(entry_path)
    if entry["status"] != "approved_motion":
        raise ValueError("Only approved motion may enter this dataset")
    clip_id = check_id(entry["id"])
    library = entry_path.parents[3]
    overrides = read_json(library / "REVIEW_OVERRIDES.json")
    if any(clip_id in row.get("affected_entry_ids", [])
           and row["status"].startswith("rejected")
           for row in overrides["overrides"]):
        raise ValueError(f"Library approval revoked: {clip_id}")
    if Path(name).name != name:
        raise ValueError("Use a preview filename from the approved entry")
    media = entry_path.with_name(name)
    files = entry.get("files", {})
    expected = files.get(name, {}).get("sha256") or next(
        (item["sha256"] for item in entry.get("visuals", [])
         if Path(item["path"]).name == name), None)
    approval = entry_path.with_name("approval_source.json")
    approval_pin = (entry.get("approval_sha256")
                    or entry.get("approval_source_sha256")
                    or entry.get("approval", {}).get("sha256"))
    if not expected or sha(media) != expected or not approval_pin or sha(
            approval) != approval_pin:
        raise ValueError(f"Library media or approval hash mismatch: {clip_id}")
    return media, {
        "status": entry["status"],
        "sourceSha256": expected,
        "approvalSha256": approval_pin,
        "sourceEntry": str(entry_path),
        "sourceEntrySha256": sha(entry_path),
        "libraryFps": entry["fps"],
        "libraryFrames": entry.get("frames", entry.get("source_frames"))
    }


def normalize(image, size):
    image = ImageOps.exif_transpose(image).convert("RGBA")
    image.thumbnail((size, size), Image.Resampling.LANCZOS)
    result = Image.new("RGBA", (size, size), "white")
    result.alpha_composite(image, ((size - image.width) // 2,
                                   (size - image.height) // 2))
    return result.convert("RGB")


@contextmanager
def decoder(source, fps, start, count, size, source_fps):
    if source.suffix.lower() == ".gif":
        with Image.open(source) as gif:
            if gif.n_frames > MAX_INPUT_FRAMES:
                raise ValueError("GIF exceeds preview frame limit")
            starts, elapsed = [], 0
            for frame in ImageSequence.Iterator(gif):
                starts.append(elapsed)
                elapsed += max(10, frame.info.get("duration", 0))
            selected = [
                bisect_right(starts, start * 1000 + Fraction(i * 1000, fps)) -
                1 for i in range(count)
                if start * 1000 + Fraction(i * 1000, fps) < elapsed
            ]

            def selected_frames():
                for index in selected:
                    gif.seek(index)
                    yield normalize(gif, size)

            yield selected_frames(), selected, "gif playback clock"
    elif source.is_dir():
        files = sorted(item for item in source.glob("*.png")
                       if item.name[0].isalnum())
        if not source_fps or not files:
            raise ValueError(
                "PNG imports need sourceFps and zero-padded source PNG filenames"
            )
        samples = [
            int((start + Fraction(i, fps)) * source_fps) for i in range(count)
        ]
        selected = [index for index in samples if index < len(files)]

        def selected_frames():
            for index in selected:
                with Image.open(files[index]) as image:
                    yield normalize(image, size)

        yield selected_frames(), selected, "PNG source frame index"
    else:
        if source.suffix.lower() not in {
                ".mp4", ".mov", ".m4v", ".mkv", ".avi", ".webm"
        }:
            raise ValueError("Unsupported local video container")
        ffmpeg = shutil.which("ffmpeg")
        if ffmpeg is None:
            raise RuntimeError("ffmpeg is required to import video")
        with TemporaryDirectory(prefix="afs-lora-video-") as work:
            subprocess.run([
                ffmpeg, "-v", "error", "-nostdin", "-protocol_whitelist",
                "file,pipe", "-ss",
                str(float(start)), "-i",
                str(source), "-vf", f"fps={fps}", "-frames:v",
                str(count),
                str(Path(work) / "%04d.png")
            ],
                           check=True,
                           timeout=90)
            files = sorted(Path(work).glob("*.png"))

            def selected_frames():
                for path in files:
                    with Image.open(path) as image:
                        yield normalize(image, size)

            yield selected_frames(), None, "ffmpeg fixed-rate resampling"


def caption_for(labels):
    if not labels["character"] or not labels["action"]:
        raise ValueError("Caption requires character and action")
    if any(labels[key] is not None and (
            not isinstance(labels[key], str) or len(labels[key]) > 500)
           for key in FIELDS):
        raise ValueError("Caption metadata must hold short strings or null")
    return ". ".join(labels[key].strip().rstrip(".")
                     for key in FIELDS if labels[key]) + "."


def build_clip(root, spec, size, fps):
    clip_id = check_id(spec["id"])
    family = check_id(spec["motionFamily"])
    if spec["split"] not in {"train", "validation"}:
        raise ValueError(f"Assign train or validation to {clip_id}")
    if spec.get("entry"):
        entry = Path(spec["entry"]).resolve(strict=True)
        if entry.parent.name != clip_id:
            raise ValueError(
                f"Clip ID disagrees with approved folder for {clip_id}")
        source, provenance = library_clip(entry, spec["preview"])
    else:
        source = Path(spec["source"]).resolve(strict=True)
        if not (source.is_file() or source.is_dir()):
            raise ValueError("Source must be a local file or frame directory")
        provenance = {
            "status": "review_pending",
            "sourceSha256": sha(source) if source.is_file() else None
        }
    labels = {key: spec.get("labels", {}).get(key) for key in FIELDS}
    caption = caption_for(labels)
    start = Fraction(str(spec.get("startSeconds", 0)))
    count = spec.get("frameCount", 17)
    if not 0 <= start <= 86400 or count not in {9, 13, 17}:
        raise ValueError(
            "Require nonnegative start time and 9, 13, or 17 frames")
    if source_fps := spec.get("sourceFps"):
        if not 0 < Fraction(str(source_fps)) <= 240:
            raise ValueError(
                "Source rate must be positive and at most 240 fps")
    directory = root / "Clips" / clip_id
    directory.mkdir(parents=True)
    files, movement = [], []
    previous = None
    source_fps = Fraction(str(
        spec["sourceFps"])) if "sourceFps" in spec else None
    with decoder(source, fps, start, count, size,
                 source_fps) as (images, indices, clock):
        for index, frame in enumerate(images):
            file = directory / f"frame-{index:03}.png"
            frame.save(file)
            if previous is not None:
                movement.append(
                    sum(
                        ImageStat.Stat(ImageChops.difference(
                            frame, previous)).mean) / 3)
            previous = frame
            files.append({
                "path": str(file.relative_to(root)),
                "sha256": sha(file)
            })
    legal_count = max((n for n in (9, 13, 17) if n <= len(files)), default=0)
    for item in files[legal_count:]:
        (root / item["path"]).unlink()
    files = files[:legal_count]
    if legal_count == 0 or len({item["sha256"]
                                for item in files}) < 5 or max(
                                    movement, default=0) < 0.05:
        raise ValueError(f"Too short or visually static: {clip_id}")
    original_indices = indices[:legal_count] if indices is not None else None
    if source.is_dir():
        source_frames = sorted(item for item in source.glob("*.png")
                               if item.name[0].isalnum())
        provenance["sampledSourceFrames"] = {
            source_frames[i].name: sha(source_frames[i])
            for i in set(original_indices)
        }
    return {
        "id": clip_id,
        "motionFamily": family,
        "split": spec["split"],
        "source": str(source),
        "provenance": provenance,
        "labels": labels,
        "caption": caption,
        "startSeconds": str(start),
        "sourceClock": clock,
        "sourceFrameIndices": original_indices,
        "frames": files
    }


def validate(root, manifest, approved_only=False):
    if manifest["schemaVersion"] != 1:
        raise ValueError("Unsupported dataset schema")
    size = manifest["size"]
    if size not in (192, 256, 320, 384) or manifest["fps"] not in (8, 12, 16,
                                                                   24, 30):
        raise ValueError("Unsupported normalized size or frame rate")
    if not 0 < len(manifest["clips"]) <= 1000:
        raise ValueError("Dataset must have 1–1000 clips")
    families, sources, digests, paths, ids = {}, {}, set(), set(), set()
    count = {"train": 0, "validation": 0}
    for clip in manifest["clips"]:
        clip_id = check_id(clip["id"])
        split = clip["split"]
        if clip_id in ids or split not in count or len(
                clip["frames"]) not in {9, 13, 17}:
            raise ValueError(f"Invalid ID, split or length for {clip_id}")
        ids.add(clip_id)
        count[split] += 1
        if families.setdefault(check_id(clip["motionFamily"]), split) != split:
            raise ValueError(
                f"Motion family appears in both splits: {clip_id}")
        source = clip["provenance"].get("sourceSha256") or clip["source"]
        if sources.setdefault(source, split) != split:
            raise ValueError(f"Source appears in both splits: {clip_id}")
        if approved_only:
            p = clip["provenance"]
            if p["status"] != "approved_motion":
                raise ValueError(f"Pending approval: {clip_id}")
            entry = Path(p["sourceEntry"])
            if sha(entry) != p["sourceEntrySha256"]:
                raise ValueError(f"Source entry changed: {clip_id}")
            media, verified = library_clip(entry, Path(clip["source"]).name)
            if str(media) != clip["source"] or verified != p:
                raise ValueError(f"Approval provenance mismatch: {clip_id}")
        hashes = []
        for i, item in enumerate(clip["frames"]):
            expected = f"Clips/{clip_id}/frame-{i:03}.png"
            path = root / expected
            if item["path"] != expected or path.resolve(
                    strict=True) != path or sha(path) != item["sha256"]:
                raise ValueError(
                    f"Frame missing, redirected or changed: {expected}")
            with Image.open(path) as frame:
                if frame.format != "PNG" or frame.mode != "RGB" or frame.size != (
                        size, size):
                    raise ValueError(f"Unexpected PNG format: {expected}")
                frame.load()
            paths.add(expected)
            hashes.append(item["sha256"])
        if len(set(hashes)) < 5 or tuple(hashes) in digests:
            raise ValueError(f"Duplicate or static clip: {clip_id}")
        digests.add(tuple(hashes))
        if not clip["caption"].strip() or len(clip["caption"]) > 3000:
            raise ValueError(f"Caption missing or too long: {clip_id}")
    if {
            str(path.relative_to(root))
            for path in (root / "Clips").glob("*/*.png")
    } != paths:
        raise ValueError("Untracked PNG files in dataset")
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subcommands = parser.add_subparsers(dest="command", required=True)
    build = subcommands.add_parser("build")
    build.add_argument("selection", type=Path)
    build.add_argument("destination", type=Path)
    build.add_argument("--size",
                       type=int,
                       choices=(192, 256, 320, 384),
                       default=256)
    build.add_argument("--fps",
                       type=int,
                       choices=(8, 12, 16, 24, 30),
                       default=12)
    verify = subcommands.add_parser("validate")
    verify.add_argument("dataset", type=Path)
    verify.add_argument("--approved-only", action="store_true")
    caption = subcommands.add_parser("caption")
    caption.add_argument("dataset", type=Path)
    caption.add_argument("clip")
    caption.add_argument("text")
    args = parser.parse_args()
    if args.command == "build":
        target = args.destination.resolve()
        if target.exists():
            raise FileExistsError(target)
        specs = read_json(args.selection)
        for spec in specs:
            source = Path(spec.get("entry")
                          or spec["source"]).resolve(strict=True)
            protected = source.parent if spec.get("entry") else source
            if target == protected or (protected.is_dir()
                                       and target.is_relative_to(protected)):
                raise ValueError(
                    f"Place the dataset outside its source assets: {protected}"
                )
        with TemporaryDirectory(prefix=".afs-dataset-",
                                dir=target.parent) as temp:
            staging = Path(temp) / "dataset"
            staging.mkdir()
            clips = [
                build_clip(staging, spec, args.size, args.fps)
                for spec in specs
            ]
            manifest = {
                "schemaVersion": 1,
                "size": args.size,
                "fps": args.fps,
                "clips": clips
            }
            result = validate(staging, manifest)
            write_json(staging / "Dataset.json", manifest)
            staging.rename(target)
    else:
        root = args.dataset.resolve(strict=True)
        path = root / "Dataset.json"
        manifest = read_json(path)
        if args.command == "caption":
            matches = [
                clip for clip in manifest["clips"] if clip["id"] == args.clip
            ]
            if len(matches) != 1:
                raise ValueError("Expected exactly one matching clip")
            matches[0]["caption"] = args.text.strip()
            result = validate(root, manifest)
            with TemporaryDirectory(prefix=".afs-caption-", dir=root) as temp:
                updated = Path(temp) / "Dataset.json"
                write_json(updated, manifest)
                updated.replace(path)
        else:
            result = validate(root, manifest, approved_only=args.approved_only)
    print(json.dumps(result))


if __name__ == "__main__":
    main()
