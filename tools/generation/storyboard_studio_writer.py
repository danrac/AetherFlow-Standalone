"""Write a small native AetherFlow vertical storyboard with generated or placeholder panels."""
from __future__ import annotations

from fractions import Fraction
import hashlib
import json
from pathlib import Path
import shutil
import struct
import uuid

from storyboard_studio_prompt import validate_plan

MAGIC = b"AETHERFLOW PROJECT 1\n"
EXT = "org.aetherflow.storyboard.board-draft.v1"
MARKERS = "org.aetherflow.markers"
WIDTH, HEIGHT, FPS = 432, 768, 24
FEATURES = ["composition.v1", "solid.v1", "linear-tracks.v1", "normal-over.v1",
            "project-items.v1", "media-sources.v1", "layer-timing.v1"]
PALETTE = [(0.035, 0.055, 0.095, 1.0), (0.09, 0.045, 0.11, 1.0), (0.025, 0.095, 0.09, 1.0),
           (0.12, 0.075, 0.025, 1.0), (0.075, 0.04, 0.045, 1.0), (0.04, 0.075, 0.12, 1.0)]


def _rational_frames(frames: int) -> dict[str, int]:
    value = Fraction(frames, FPS)
    return {"num": value.numerator, "den": value.denominator}


def _png_dimensions(path: Path) -> tuple[int, int]:
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 64 * 1024 * 1024:
        raise ValueError(f"Invalid generated board file: {path.name}")
    with path.open("rb") as stream:
        header = stream.read(24)
    if len(header) != 24 or header[:8] != b"\x89PNG\r\n\x1a\n" or header[12:16] != b"IHDR":
        raise ValueError(f"Generated board is not a valid PNG: {path.name}")
    return struct.unpack(">II", header[16:24])


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def write_board(folder: Path, prompt: str, result: dict, receipt: dict,
                generated_paths: dict[str, Path | str | None],
                references: list[dict[str, str]] | None = None) -> dict:
    """Write `Storyboard.afp` and `Plan.json` into an existing empty staging folder.

    Missing generated panels become explicitly labeled, editable solid placeholders.
    Generated panel PNGs must be pre-cropped by the caller to exactly 432×768.
    """
    folder = Path(folder)
    references = references or []
    # The workflow passes the normalized result returned by `plan`; accept that
    # form and run it through the same strict validator before serialization.
    candidate = result
    if isinstance(result, dict) and "total_frames" in result and "fps" in result:
        candidate = {"version": result.get("version"), "aspect_ratio": result.get("aspect_ratio"),
                     "unsupported": result.get("unsupported", []), "shots": []}
        for shot in result.get("shots", []):
            candidate["shots"].append({key: value for key, value in shot.items() if key != "id"})
    plan = validate_plan(candidate, references)
    if folder.is_symlink() or not folder.is_dir() or any(folder.iterdir()):
        raise ValueError("Storyboard writer requires a new empty staging directory")
    panels_dir = folder / "Boards"
    panels_dir.mkdir()
    total = plan["total_frames"]
    assets, layers, shot_records, markers, manifest_rows = [], [], [], [], []
    offset = 0
    for index, shot in enumerate(plan["shots"], 1):
        shot_id = shot["id"]
        layer_id, asset_id = f"panel-{index:02d}", f"panel-image-{index:02d}"
        image_source = generated_paths.get(shot_id)
        placeholder = image_source is None
        if placeholder:
            color = PALETTE[(index - 1) % len(PALETTE)]
            asset = {"id": asset_id, "name": f"PLACEHOLDER · {shot['title']}", "type": "solid",
                     "size": [WIDTH, HEIGHT], "colorLinear": list(color)}
            assets.append(asset)
            src_id = asset_id
            source_sha = None
        else:
            source_path = Path(image_source)
            if source_path.is_symlink() or not source_path.is_file():
                raise ValueError(f"Generated image for {shot_id} is missing or a symlink")
            if _png_dimensions(source_path) != (WIDTH, HEIGHT):
                raise ValueError(f"Generated image for {shot_id} must be exactly {WIDTH}×{HEIGHT}")
            destination = panels_dir / f"{shot_id}.png"
            shutil.copyfile(source_path, destination)
            source_sha = _sha256(destination)
            assets.append({"id": asset_id, "name": f"Board · {shot['title']}", "type": "image",
                           "size": [WIDTH, HEIGHT], "colorLinear": [1.0, 1.0, 1.0, 1.0],
                           "path": f"Boards/{shot_id}.png"})
            src_id = asset_id
        duration = shot["duration_frames"]
        start, end = offset, offset + duration
        layer_name = ("PLACEHOLDER · " if placeholder else "BOARD · ") + shot["title"]
        layer = {"id": layer_id, "type": "solid", "name": layer_name, "size": [WIDTH, HEIGHT],
                 "colorLinear": [1.0, 1.0, 1.0, 1.0], "position": [0.0, 0.0], "opacity": 1.0,
                 "visible": True, "blend": "normal", "tracks": [], "source": src_id,
                 "timing": {"start": _rational_frames(start), "inPoint": _rational_frames(start),
                            "outPoint": _rational_frames(end)}}
        layers.append(layer)
        dialogue = "\n".join(f"{line['speaker']}: {line['text']}" for line in shot["dialogue"])
        details = [shot["director_note"]] if shot["director_note"] else []
        if shot["hold_frames"]:
            details.insert(0, f"Initial hold: {shot['hold_frames']} frames")
        if dialogue:
            details.append("Dialogue:\n" + dialogue)
        if placeholder:
            details.insert(0, "ART PLACEHOLDER — no generated image supplied")
        marker_label = "\n\n".join(details) or f"{shot['title']} · {shot['duration_frames']} frames"
        marker_label = marker_label.encode()[:512].decode("utf-8", errors="ignore")
        markers.append({"id": index, "composition": "storyboard", "layer": layer_id,
                        "time": _rational_frames(0), "label": marker_label})
        shot_records.append({"id": shot_id, "sceneId": shot["scene_id"], "layerId": layer_id,
                             "assetId": asset_id, "title": shot["title"], "visualPrompt": shot["visual_prompt"],
                             "dialogue": shot["dialogue"], "directorNote": shot["director_note"],
                             "referenceIds": shot["reference_ids"], "startFrame": start,
                             "durationFrames": duration, "holdFrames": shot["hold_frames"],
                             "placeholder": placeholder, "imageSha256": source_sha})
        manifest_rows.append({"id": shot_id, "placeholder": placeholder,
                              "image": None if placeholder else f"Boards/{shot_id}.png",
                              "sha256": source_sha})
        offset = end
    composition = {"id": "storyboard", "name": "Vertical Storyboard · 9:16", "width": WIDTH,
                   "height": HEIGHT, "fps": {"num": FPS, "den": 1}, "duration": _rational_frames(total),
                   "workingSpace": "linear-srgb", "coverage": "pixel-center-point-v1",
                   "layerOrder": [row["id"] for row in layers], "layers": layers}
    document = {"format": "aetherflow.project", "schemaVersion": 1,
                "requiredFeatures": FEATURES, "documentId": f"storyboard-{uuid.uuid4().hex}",
                "activeComposition": "storyboard", "assets": assets, "compositions": [composition],
                "extensions": {EXT: {"version": 1, "aspectRatio": "9:16", "fps": FPS,
                                     "compositionId": "storyboard", "shots": shot_records,
                                     "placeholderCount": sum(row["placeholder"] for row in shot_records)},
                               MARKERS: markers}}
    afp = folder / "Storyboard.afp"
    afp.write_bytes(MAGIC + json.dumps(document, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode() + b"\n")
    safe_receipt = {key: receipt.get(key) for key in ("model", "total_duration", "load_duration", "eval_count", "eval_duration")} if isinstance(receipt, dict) else {}
    plan_record = {"version": 1, "prompt": prompt, "planner": safe_receipt, "plan": plan,
                   "aspectRatio": "9:16", "fps": FPS, "width": WIDTH, "height": HEIGHT,
                   "panels": manifest_rows, "references": [{"id": row["id"], "label": row.get("label", row["id"])} for row in references]}
    (folder / "Plan.json").write_text(json.dumps(plan_record, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return {"project": afp, "plan": folder / "Plan.json", "frames": total, "placeholder_count": sum(row["placeholder"] for row in shot_records)}
