#!/usr/bin/env python3
"""Independent adjacent-frame image-flow check for an OpenMVG reconstruction.

Uses OpenMVG's sparse 3D landmark observation tracks only to initialize and
score corresponding frame pairs. Lucas-Kanade flow is a separate image-based
measurement; it checks whether those observed tracks remain matchable and
spatially distributed throughout the full shot.
"""
import argparse
import json
from pathlib import Path

import cv2
import numpy as np


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scene", type=Path, help="OpenMVG ConvertSfM_DataFormat scene JSON")
    parser.add_argument("images", type=Path, help="ordered afs_XXXXX.png analysis frames")
    parser.add_argument("output", type=Path, help="JSON report destination")
    parser.add_argument("--window", type=int, default=41)
    parser.add_argument("--max-level", type=int, default=5)
    parser.add_argument("--forward-backward", type=float, default=1.5)
    parser.add_argument("--error-source-px", type=float, default=5.0)
    parser.add_argument("--minimum-points", type=int, default=40)
    parser.add_argument("--minimum-regions", type=int, default=5)
    args = parser.parse_args()
    if args.window < 3 or args.window % 2 == 0 or args.error_source_px <= 0:
        parser.error("window must be odd and >=3; source-pixel tolerance must be positive")
    scene = json.loads(args.scene.read_text())
    views = {}
    for entry in scene.get("views", []):
        data = entry["value"]["ptr_wrapper"]["data"]
        views[data["id_view"]] = data
    ordered = sorted(views.values(), key=lambda data: data["filename"])
    if len(ordered) < 3:
        raise SystemExit("scene must contain at least three views")
    width, height = ordered[0]["width"], ordered[0]["height"]
    if any(v["width"] != width or v["height"] != height for v in ordered):
        raise SystemExit("scene image dimensions changed within this shot")
    index_by_id = {v["id_view"]: i for i, v in enumerate(ordered)}
    frame_pairs = [[] for _ in range(len(ordered) - 1)]
    for landmark in scene.get("structure", []):
        observations = landmark["value"].get("observations", [])
        positions = {}
        for observation in observations:
            index = index_by_id.get(observation.get("key"))
            if index is None:
                continue
            xy = observation["value"].get("x")
            if xy and len(xy) == 2:
                positions[index] = xy
        for index, xy in positions.items():
            next_xy = positions.get(index + 1)
            if next_xy is not None:
                frame_pairs[index].append((xy, next_xy))

    first_path = args.images / ordered[0]["filename"]
    first_image = cv2.imread(str(first_path), cv2.IMREAD_GRAYSCALE)
    if first_image is None or first_image.shape != (height, width):
        raise SystemExit(f"cannot read analysis frame {first_path}")
    scale = 1.0
    # OpenMVG input images are the 1920x1080 AetherFlow analysis rasters. The
    # full decoded source size is in the sibling media frame map when present.
    frame_map_path = args.images.parent / "frame-map.json"
    if frame_map_path.is_file():
        source_size = json.loads(frame_map_path.read_text())["sourceSize"]
        scale = max(source_size[0] / width, source_size[1] / height)
    pair_rows = []
    for index, pairs in enumerate(frame_pairs):
        prev_path = args.images / ordered[index]["filename"]
        next_path = args.images / ordered[index + 1]["filename"]
        prev_image = cv2.imread(str(prev_path), cv2.IMREAD_GRAYSCALE)
        next_image = cv2.imread(str(next_path), cv2.IMREAD_GRAYSCALE)
        if prev_image is None or next_image is None:
            raise SystemExit(f"missing frame pair {prev_path.name} → {next_path.name}")
        if not pairs:
            pair_rows.append({"from": index, "to": index + 1, "expected": 0, "accepted": 0, "passed": False})
            continue
        source = np.asarray([pair[0] for pair in pairs], dtype=np.float32).reshape(-1, 1, 2)
        targets = np.asarray([pair[1] for pair in pairs], dtype=np.float32).reshape(-1, 1, 2)
        flowed, forward_status, _ = cv2.calcOpticalFlowPyrLK(
            prev_image, next_image, source, None,
            winSize=(args.window, args.window), maxLevel=args.max_level,
            criteria=(3, 40, 0.01),
        )
        returned, backward_status, _ = cv2.calcOpticalFlowPyrLK(
            next_image, prev_image, flowed, None,
            winSize=(args.window, args.window), maxLevel=args.max_level,
            criteria=(3, 40, 0.01),
        )
        fb_error = np.linalg.norm(source[:, 0] - returned[:, 0], axis=1)
        target_error = np.linalg.norm(flowed[:, 0] - targets[:, 0], axis=1) * scale
        valid = (
            (forward_status[:, 0] != 0)
            & (backward_status[:, 0] != 0)
            & np.isfinite(fb_error)
            & (fb_error <= args.forward_backward)
        )
        accepted = valid & np.isfinite(target_error) & (target_error <= args.error_source_px)
        occupied = set()
        for x, y in targets[accepted, 0]:
            if 0 <= x < width and 0 <= y < height:
                occupied.add((min(2, int(x * 3 / width)), min(2, int(y * 3 / height))))
        pair_rows.append({
            "from": index,
            "to": index + 1,
            "expected": len(pairs),
            "lkValid": int(valid.sum()),
            "accepted": int(accepted.sum()),
            "falseAccepts": int((valid & ~accepted).sum()),
            "regions": len(occupied),
            "medianErrorSourcePx": float(np.median(target_error[accepted])) if accepted.any() else None,
            "p95ErrorSourcePx": float(np.percentile(target_error[accepted], 95)) if accepted.any() else None,
            "passed": int(accepted.sum()) >= args.minimum_points and len(occupied) >= args.minimum_regions,
        })

    expected = sum(row["expected"] for row in pair_rows)
    accepted = sum(row["accepted"] for row in pair_rows)
    lk_valid = sum(row.get("lkValid", 0) for row in pair_rows)
    false_accepts = sum(row.get("falseAccepts", 0) for row in pair_rows)
    passed_pairs = sum(row["passed"] for row in pair_rows)
    result = {
        "method": f"OpenCV PyrLK adjacent-frame flow, {args.window}px patch, pyramid level {args.max_level}",
        "measurement": "feature correspondence error in full-resolution source pixels",
        "sourceSize": source_size if frame_map_path.is_file() else [width, height],
        "analysisSize": [width, height],
        "analysisFrames": len(ordered),
        "analysisRateFps": json.loads(frame_map_path.read_text()).get("sampleFps") if frame_map_path.is_file() else None,
        "expectedAdjacentLandmarkTransitions": expected,
        "lkValidTransitions": lk_valid,
        "acceptedTransitions": accepted,
        "coverage": accepted / expected if expected else 0.0,
        "falseAccepts": false_accepts,
        "falseAcceptRateAmongExpected": false_accepts / expected if expected else 0.0,
        "framePairsMeetingPointAndSpreadGate": passed_pairs,
        "framePairCount": len(pair_rows),
        "framePairGateCoverage": passed_pairs / len(pair_rows) if pair_rows else 0.0,
        "thresholds": {
            "sourcePixelTolerance": args.error_source_px,
            "minimumPointsPerFramePair": args.minimum_points,
            "minimumOccupied3x3Regions": args.minimum_regions,
            "minimumFramePairCoverage": 0.9,
        },
        "qualityGatePassed": expected > 0 and accepted / expected >= 0.9 and false_accepts / expected <= 0.05 and passed_pairs / len(pair_rows) >= 0.9,
        "framePairs": pair_rows,
    }
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({k: v for k, v in result.items() if k != "framePairs"}, indent=2))
    print(args.output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
