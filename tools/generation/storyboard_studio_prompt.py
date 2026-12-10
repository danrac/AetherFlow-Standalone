"""Local structured prompt planner for editable, generated storyboard panels.

Only the scene/shot structure is inferred. The generated art remains a separate,
optional workflow step; supplied references are guides and are never copied into
an output image by this planner.
"""
from __future__ import annotations

import json
from pathlib import Path
import re
from typing import Any

from storyboard_prompt import request_plan

ID_RE = re.compile(r"^[a-z][a-z0-9-]{0,31}$")

SHOT_SCHEMA = {
    "type": "object", "required": ["scene_id", "title", "visual_prompt", "duration_frames", "hold_frames", "dialogue", "reference_ids", "director_note"],
    "additionalProperties": False,
    "properties": {
        "scene_id": {"type": "string"},
        "title": {"type": "string"},
        "visual_prompt": {"type": "string"},
        "duration_frames": {"type": "integer"},
        "hold_frames": {"type": "integer"},
        "dialogue": {"type": "array", "maxItems": 8, "items": {
            "type": "object", "required": ["speaker", "text"], "additionalProperties": False,
            "properties": {"speaker": {"type": "string"}, "text": {"type": "string"}},
        }},
        "reference_ids": {"type": "array", "items": {"type": "string"}},
        "director_note": {"type": "string"},
    },
}
PLAN_SCHEMA = {
    "type": "object", "required": ["version", "aspect_ratio", "shots", "unsupported"], "additionalProperties": False,
    "properties": {
        "version": {"type": "integer"}, "aspect_ratio": {"type": "string"},
        "shots": {"type": "array", "minItems": 1, "maxItems": 8, "items": SHOT_SCHEMA},
        "unsupported": {"type": "array", "items": {"type": "string"}},
    },
}


def _bounded_text(value: Any, name: str, max_bytes: int, *, optional: bool = False) -> str:
    if not isinstance(value, str) or (not optional and not value.strip()) or len(value.encode("utf-8")) > max_bytes:
        raise ValueError(f"Invalid {name} length")
    if any(ord(ch) < 32 and ch not in "\n\t" for ch in value):
        raise ValueError(f"Invalid control character in {name}")
    return value.strip()


def validate_plan(plan: Any, references: list[dict[str, str]]) -> dict[str, Any]:
    """Validate model output and normalize stable shot IDs / scalar fields."""
    if not isinstance(plan, dict) or set(plan) != {"version", "aspect_ratio", "shots", "unsupported"}:
        raise ValueError("Planner output must contain exactly version, aspect_ratio, shots, unsupported")
    if type(plan["version"]) is not int or plan["version"] != 1 or plan["aspect_ratio"] != "9:16":
        raise ValueError("Only storyboard plan version 1 at 9:16 is supported")
    if not isinstance(plan["unsupported"], list) or any(not isinstance(s, str) for s in plan["unsupported"]):
        raise ValueError("Invalid unsupported items")
    if plan["unsupported"]:
        raise ValueError("Planner reported unsupported requests: " + "; ".join(plan["unsupported"][:8])[:600])
    rows = plan["shots"]
    if not isinstance(rows, list) or not 1 <= len(rows) <= 8:
        raise ValueError("Use one to eight storyboard panels")
    allowed_refs = {row["id"] for row in references}
    if len(allowed_refs) != len(references) or any(not ID_RE.fullmatch(x) for x in allowed_refs):
        raise ValueError("Reference IDs must be unique stable lowercase IDs")
    result = []
    total = 0
    for i, row in enumerate(rows, 1):
        fields = {"scene_id", "title", "visual_prompt", "duration_frames", "hold_frames", "dialogue", "reference_ids", "director_note"}
        if not isinstance(row, dict) or set(row) != fields:
            raise ValueError(f"Invalid shot fields at index {i}")
        scene_id = row["scene_id"]
        if not isinstance(scene_id, str) or not ID_RE.fullmatch(scene_id):
            raise ValueError(f"Invalid scene_id at index {i}")
        title = _bounded_text(row["title"], "title", 120)
        visual = _bounded_text(row["visual_prompt"], "visual prompt", 1800)
        note = _bounded_text(row["director_note"], "director note", 360, optional=True)
        duration, hold = row["duration_frames"], row["hold_frames"]
        if type(duration) is not int or not 8 <= duration <= 240 or type(hold) is not int or not 0 <= hold < duration:
            raise ValueError(f"Invalid duration or initial hold for shot {i}")
        if not isinstance(row["dialogue"], list) or len(row["dialogue"]) > 8:
            raise ValueError(f"Invalid dialogue list for shot {i}")
        dialogue = []
        for line in row["dialogue"]:
            if not isinstance(line, dict) or set(line) != {"speaker", "text"}:
                raise ValueError(f"Invalid dialogue line for shot {i}")
            speaker = _bounded_text(line["speaker"], "speaker", 64)
            text = _bounded_text(line["text"], "dialogue", 240)
            dialogue.append({"speaker": speaker, "text": text})
        refs = row["reference_ids"]
        if not isinstance(refs, list) or any(not isinstance(x, str) or x not in allowed_refs for x in refs) or len(refs) != len(set(refs)):
            raise ValueError(f"Shot {i} references an unknown or repeated guide")
        result.append({"id": f"shot-{i:02d}", "scene_id": scene_id, "title": title,
                       "visual_prompt": visual, "duration_frames": duration, "hold_frames": hold,
                       "dialogue": dialogue, "reference_ids": refs, "director_note": note})
        total += duration
    if total > 2400:
        raise ValueError("Storyboard duration exceeds 2,400 frames")
    return {"version": 1, "aspect_ratio": "9:16", "fps": 24, "shots": result,
            "total_frames": total, "unsupported": []}


def _system_prompt(refs: list[dict[str, str]]) -> str:
    guide_list = [{"id": r["id"], "label": r.get("label", r["id"])} for r in refs]
    return (
        "Turn an artist's prompt into an editable storyboard plan. Return JSON only matching the provided schema. "
        "Make one panel per shot, from 1 to 8, always vertical 9:16 and 24 fps. Choose a useful scene count from the requested beats; "
        "do not add filler. Use stable scene_id values such as scene-01, scene-02. Use generated still-panel prompts, not claims about motion synthesis. "
        "Each visual_prompt should describe a single clear 9:16 image including subject, action, setting, framing, lighting, and style where specified. "
        "Preserve the artist's names, pronouns, actions, style, persistent props and counts between shots. Put any explicit continuity constraints in the director notes and relevant image prompts. Do not add unrequested plot. "
        "Put spoken words only in dialogue as speaker/text lines; leave dialogue empty when no speech is requested. "
        "Keep director_note for staging or timing guidance; do not merge dialogue into it. "
        "duration_frames is each panel's exact total display duration, 8 through 240 frames; hold_frames is an initial static hold within that duration, 0 if absent. "
        "Honor explicit frame counts and explicit durations converted at 24 fps. If timing cannot be represented in whole frames, report it as unsupported. "
        "When timing is omitted, choose a simple readable default; do not add unnecessary holds. "
        "Use only the supplied reference IDs; references guide appearance/style but do not imply copying the image. "
        "If the request depends on an unsupported requirement, put a concise explanation in unsupported and leave shots empty. "
        "Supplied visual guides: " + json.dumps(guide_list, ensure_ascii=False)
    )


def plan(prompt: str, references: list[dict[str, str]], store: Path, log: Path,
         runtime_home: Path) -> tuple[dict[str, Any], dict[str, Any]]:
    """Generate a typed plan using the staged local model and loopback-only service."""
    if not isinstance(prompt, str) or not 1 <= len(prompt.encode("utf-8")) <= 4000:
        raise ValueError("Supply a prompt of 1–4,000 UTF-8 bytes")
    if len(references) > 2:
        raise ValueError("Use at most two visual guide references")
    raw, receipt = request_plan(prompt, _system_prompt(references), PLAN_SCHEMA, store, log, runtime_home,
                                context=4096, prediction=1600, timeout=180)
    return validate_plan(raw, references), receipt
