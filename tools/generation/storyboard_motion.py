"""Animate a selected illustrated board into a separate review composition."""
import copy
from fractions import Fraction
import hashlib
import json
from pathlib import Path
import tempfile
import uuid

from lineart_pilot import decode_png, hash_file, ratio, read_file
from storyboard_pilot import MARKERS, PILOT, read_project, render, write_project
from storyboard_studio_writer import EXT, FPS, HEIGHT, WIDTH

SIZE = [WIDTH, HEIGHT]
MAX_MOTION_FRAMES = 33


def frame(time):
    tick = Fraction(time["num"], time["den"]) * FPS
    if tick.denominator != 1:
        raise ValueError("Align the selected shot to whole frames")
    return int(tick)


def timing(first, end):
    return {"start": ratio(Fraction(first, FPS)), "inPoint": ratio(Fraction(first, FPS)),
            "outPoint": ratio(Fraction(end, FPS))}


def read_panel(project, doc, shot_id):
    meta = doc["extensions"].get(EXT, {})
    if meta.get("version") != 1 or meta.get("compositionId") != doc["activeComposition"]:
        raise ValueError("Open the original illustrated storyboard composition")
    board = next((item for item in doc["compositions"] if item["id"] == meta["compositionId"]), None)
    shot = next((item for item in meta["shots"] if item["id"] == shot_id), None)
    if board is None or shot is None or shot["placeholder"]:
        raise ValueError("Select a storyboard shot with an illustrated panel")
    if [board["width"], board["height"]] != SIZE or board["fps"] != ratio(FPS):
        raise ValueError("Motion drafts use the original 432 × 768, 24 fps composition")
    clip = next((item for item in board["layers"] if item["id"] == shot["layerId"]), None)
    if clip is None or not clip.get("timing") or not clip.get("visible", True):
        raise ValueError("Restore the visible storyboard layer and its timing")
    first, end = (frame(clip["timing"][key]) for key in ("inPoint", "outPoint"))
    if not (0 <= first < end <= frame(board["duration"]) and end - first <= MAX_MOTION_FRAMES):
        raise ValueError("Motion previews support one shot of 1–33 frames inside the composition")
    assets = {row["id"]: row for row in doc["assets"]}
    asset = assets.get(clip["source"], {})
    if asset.get("type") != "image":
        raise ValueError("The selected shot must still reference an illustrated PNG")
    panel = project.parent / asset["path"]
    data = read_file(panel)
    source_hash = hashlib.sha256(data).hexdigest()
    if source_hash != shot["imageSha256"] or decode_png(data).size != tuple(SIZE):
        raise ValueError("The selected board’s image changed after generation")
    markers = doc["extensions"].get(MARKERS, [])
    live_notes = [row["label"] for row in markers
                  if row["composition"] == board["id"] and row["layer"] == clip["id"]]
    note = " ".join(live_notes) or shot["directorNote"]
    prompt = f"{shot['visualPrompt']} Motion direction: {note}"
    return board, clip, first, end, panel, data, source_hash, prompt


def make_frame_layers(doc, movie, anchor, count, prefix):
    layers = []
    for i in range(count):
        filename = f"{i:04d}.png"
        if i == 0:
            (movie / filename).write_bytes(anchor)
            size = SIZE
        else:
            decoded = decode_png(read_file(movie / filename))
            size = list(decoded.size)
            if size != [288, 512]:
                raise ValueError("LTX frames must be 288 × 512")
        asset = f"{prefix}-image-{i}"
        doc["assets"].append({"id": asset, "type": "image", "name": f"Draft frame {i+1}",
                              "size": size, "colorLinear": [1, 1, 1, 1], "path": f"Motion/{filename}"})
        layers.append({"id": f"{prefix}-frame-{i}", "type": "solid", "source": asset,
                       "name": f"Frame {i+1}", "size": size, "colorLinear": [1, 1, 1, 1],
                       "position": [0, 0], "opacity": 1, "visible": True, "blend": "normal", "tracks": [],
                       "transform": {"rotation": 0, "scale": [WIDTH / size[0], HEIGHT / size[1]], "anchor": [0, 0]},
                       "timing": timing(i, i+1)})
    return layers


def motion(project, shot_id, run_local_worker):
    if not project.is_relative_to(PILOT) or project.resolve(strict=True) != project:
        raise ValueError("Open a saved the configured local model library pilot storyboard")
    before = hash_file(project)
    doc = read_project(project)
    board, clip, first, end, panel, source, asset_hash, prompt = read_panel(project, doc, shot_id)
    count = end - first
    worker_count = max(9, ((count - 1 + 7) // 8) * 8 + 1)
    prefix = "motion-" + uuid.uuid4().hex[:12]
    with tempfile.TemporaryDirectory(prefix=".motion-", dir=project.parent) as temp:
        stage = Path(temp)
        publish = stage / "publish"
        movie = publish / "Motion"
        movie.mkdir(parents=True)
        anchor = stage / "anchor.png"
        anchor.write_bytes(source)
        request = stage / "motion.json"
        request.write_text(json.dumps(dict(prompt=prompt, image=str(anchor), output=str(movie),
                                           frames=worker_count, seed=42)), encoding="utf-8")
        print("Generating selected-shot motion with local LTX", flush=True)
        receipt = run_local_worker("storyboard_ltx.py", request, stage)
        outputs = {movie / f"{i:04d}.png" for i in range(worker_count)}
        if set(movie.iterdir()) != outputs:
            raise ValueError("The motion worker returned an incomplete sequence")
        for path in sorted(outputs)[count:]:
            path.unlink()

        # Keep the original board composition and its current media references intact.
        for asset in doc["assets"]:
            if "path" in asset and not Path(asset["path"]).is_absolute():
                asset["path"] = str(project.parent / asset["path"])
        frames = make_frame_layers(doc, movie, source, count, prefix)
        nested = {"id": prefix, "name": "Motion draft · " + clip["name"], "width": WIDTH, "height": HEIGHT,
                  "fps": ratio(FPS), "duration": ratio(Fraction(count, FPS)), "workingSpace": "linear-srgb",
                  "coverage": "pixel-center-point-v1", "layerOrder": [row["id"] for row in frames], "layers": frames}
        review = copy.deepcopy(board)
        review.update(id=prefix + "-review", name="Storyboard · Motion review")
        replacement = next(row for row in review["layers"] if row["id"] == clip["id"])
        review_ids = {row["id"]: f"{prefix}-review-{idx}" for idx, row in enumerate(review["layers"])}
        review["layerOrder"] = [review_ids[layer_id] for layer_id in review["layerOrder"]]
        for row in review["layers"]:
            row["id"] = review_ids[row["id"]]
        replacement["source"] = prefix
        replacement["timing"]["start"] = replacement["timing"]["inPoint"]
        for feature in ("composition-instances.v1", "transform-2d.v1"):
            if feature not in doc["requiredFeatures"]:
                doc["requiredFeatures"].append(feature)
        doc["compositions"] += [nested, review]
        doc["activeComposition"] = review["id"]

        result = publish / "Animation.afp"
        write_project(result, doc)
        receipt.update(shotId=shot_id, startFrame=first, endFrameExclusive=end, publishedFrames=count,
                       sourceDocumentSha256=before,
                       sourcePanelSha256=asset_hash, exactFirstFrameSha256=hash_file(movie / "0000.png"))
        (publish / "Draft.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
        render(result, stage / "verify", sorted({first, end - 1}))
        if hash_file(project) != before or hash_file(panel) != asset_hash:
            raise ValueError("The source changed during generation. Save and rerun the shot.")
        destination = project.parent / (shot_id + "-" + prefix)
        publish.rename(destination)
    print(destination / "Animation.afp", flush=True)
