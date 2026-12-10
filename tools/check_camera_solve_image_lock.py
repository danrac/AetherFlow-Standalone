#!/usr/bin/env python3
"""Independently check a solved 3D point against forward/backward image flow.

Development evaluation only; OpenCV is not an AetherFlow runtime dependency.
The solver's 3D projection is compared with independent Lucas-Kanade motion
between adjacent frames where that same sparse landmark was observed in both.
Gaps and off-screen projections are excluded; this is a local attachment check,
not proof that one feature remains visible for the entire clip.
"""
import json
import argparse
from pathlib import Path

import cv2
import numpy as np


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--images",
        type=Path,
        help="analysis-frame directory (defaults to OUTPUT/images)",
    )
    parser.add_argument("--window", type=int, default=31, help="odd LK patch width/height in analysis pixels")
    parser.add_argument("--max-level", type=int, default=4, help="LK image pyramid maximum level")
    parser.add_argument("--forward-backward", type=float, default=1.5, help="maximum forward/backward error in analysis pixels")
    parser.add_argument(
        "--minimum-whole-clip-coverage",
        type=float,
        default=0.90,
        help="minimum fraction of all clip transitions with adjacent measured anchor observations",
    )
    args = parser.parse_args()
    if (
        args.window < 3
        or args.window % 2 == 0
        or not 0 <= args.max_level <= 8
        or args.forward_backward <= 0
        or not 0.0 <= args.minimum_whole_clip_coverage <= 1.0
    ):
        parser.error("window must be odd and >=3, max-level 0..8, forward-backward positive, and whole-clip coverage 0..1")
    root = args.output.resolve()
    images = (args.images or (root / "images")).resolve()
    report_path = root / "img7330-camera-solve-report.json"
    report = json.loads(report_path.read_text())
    trajectory = report["attachedPoint"]["trajectory"]
    if len(trajectory) < 3:
        raise SystemExit("camera solve report needs at least three trajectory frames")
    first = cv2.imread(str(images / trajectory[0]["view"]), cv2.IMREAD_GRAYSCALE)
    if first is None:
        raise SystemExit("cannot read reference analysis frame")
    analysis_h, analysis_w = first.shape
    source_w, source_h = report["sourceSize"]
    scale_x, scale_y = source_w / analysis_w, source_h / analysis_h
    rows = []

    for index in range(1, len(trajectory)):
        previous_sample, sample = trajectory[index - 1], trajectory[index]
        previous_xy = previous_sample.get("observed")
        projected = sample.get("projected")
        if previous_xy is None or sample.get("observed") is None or projected is None:
            continue
        projected_x, projected_y = projected
        in_frame = (
            0 <= projected_x < analysis_w and 0 <= projected_y < analysis_h
        )
        if not in_frame:
            continue
        previous_frame = cv2.imread(str(images / previous_sample["view"]), cv2.IMREAD_GRAYSCALE)
        frame = cv2.imread(str(images / sample["view"]), cv2.IMREAD_GRAYSCALE)
        if previous_frame is None or frame is None or frame.shape != first.shape or previous_frame.shape != first.shape:
            raise SystemExit(f"cannot read same-size analysis frames for {sample['view']}")
        previous = np.array([[previous_xy]], dtype=np.float32)
        following, status_forward, _ = cv2.calcOpticalFlowPyrLK(
            previous_frame,
            frame,
            previous,
            None,
            winSize=(args.window, args.window),
            maxLevel=args.max_level,
            criteria=(3, 40, 0.01),
        )
        backward, status_backward, _ = cv2.calcOpticalFlowPyrLK(
            frame,
            previous_frame,
            following,
            None,
            winSize=(args.window, args.window),
            maxLevel=args.max_level,
            criteria=(3, 40, 0.01),
        )
        forward_backward = (
            float(np.linalg.norm(previous[0, 0] - backward[0, 0]))
            if status_forward[0, 0] and status_backward[0, 0]
            else float("inf")
        )
        lk_valid = bool(
            status_forward[0, 0]
            and status_backward[0, 0]
            and forward_backward <= args.forward_backward
        )
        flow_x, flow_y = following[0, 0]
        error_source_px = float(np.hypot((flow_x - projected_x) * scale_x, (flow_y - projected_y) * scale_y))
        observation_x, observation_y = sample["observed"]
        reprojection_source_px = float(np.hypot((observation_x - projected_x) * scale_x, (observation_y - projected_y) * scale_y))
        rows.append({
            "index": index,
            "frame": sample["compFrame"],
            "lkForwardBackwardValid": lk_valid,
            "forwardBackwardErrorAnalysisPx": forward_backward,
            "imageFlowToProjectionErrorSourcePx": error_source_px,
            "observedToProjectionErrorSourcePx": reprojection_source_px,
        })

    tolerance = 5.0
    in_tolerance = [
        row
        for row in rows
        if row["lkForwardBackwardValid"] and row["imageFlowToProjectionErrorSourcePx"] <= tolerance
    ]
    false_accepts = [
        row
        for row in rows
        if row["lkForwardBackwardValid"] and row["imageFlowToProjectionErrorSourcePx"] > tolerance
    ]
    missed = [row for row in rows if not row["lkForwardBackwardValid"]]
    errors = [row["imageFlowToProjectionErrorSourcePx"] for row in in_tolerance]
    flow_errors = [
        row["imageFlowToProjectionErrorSourcePx"] for row in rows if row["lkForwardBackwardValid"]
    ]
    coverage = len(in_tolerance) / len(rows) if rows else 0.0
    false_accept_rate = len(false_accepts) / len(rows) if rows else 0.0
    minimum_coverage = 0.90
    maximum_false_accept_rate = 0.05
    minimum_transitions = 20
    whole_clip_coverage = len({row["frame"] for row in rows}) / max(1, len(trajectory) - 1)
    local_gate_passed = (
        len(rows) >= minimum_transitions
        and coverage >= minimum_coverage
        and false_accept_rate <= maximum_false_accept_rate
    )
    whole_clip_gate_passed = whole_clip_coverage >= args.minimum_whole_clip_coverage
    result = {
        "method": f"OpenCV PyrLK forward/backward, {args.window}px window, pyramid level {args.max_level}; independently evaluates adjacent frames where the landmark has solver observations",
        "measurement": "full-resolution source pixels",
        "sourceSize": [source_w, source_h],
        "analysisSize": [analysis_w, analysis_h],
        "sourcePixelsPerAnalysisPixel": [scale_x, scale_y],
        "forwardBackwardThresholdAnalysisPx": args.forward_backward,
        "attachmentToleranceSourcePx": tolerance,
        "expectedInFrameTransitions": len(rows),
        "minimumTransitionsForEvaluation": minimum_transitions,
        "wholeClipCoverage": whole_clip_coverage,
        "wholeClipCoverageDefinition": "adjacent transitions with measured anchor observations divided by all source-clip transitions; does not count unobserved frames as successful",
        "acceptedTransitions": len(in_tolerance),
        "validCoverage": coverage,
        "falseAccepts": len(false_accepts),
        "falseAcceptRate": false_accept_rate,
        "missedTransitions": len(missed),
        "acceptedMedianErrorSourcePx": float(np.median(errors)) if errors else None,
        "acceptedP95ErrorSourcePx": float(np.percentile(errors, 95)) if errors else None,
        "acceptedMaximumErrorSourcePx": max(errors) if errors else None,
        "allFlowValidMedianErrorSourcePx": float(np.median(flow_errors)) if flow_errors else None,
        "allFlowValidP95ErrorSourcePx": float(np.percentile(flow_errors, 95)) if flow_errors else None,
        "localObservationGate": {
            "minimumCoverage": minimum_coverage,
            "maximumFalseAcceptRate": maximum_false_accept_rate,
            "minimumTransitions": minimum_transitions,
            "passed": local_gate_passed,
        },
        "wholeClipTrackGate": {
            "minimumWholeClipCoverage": args.minimum_whole_clip_coverage,
            "observedWholeClipCoverage": whole_clip_coverage,
            "passed": whole_clip_gate_passed,
        },
        "qualityGate": {"passed": local_gate_passed and whole_clip_gate_passed},
        "transitions": rows,
    }
    output = root / "independent-image-lock.json"
    output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({key: value for key, value in result.items() if key != "transitions"}, indent=2))
    print(output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
