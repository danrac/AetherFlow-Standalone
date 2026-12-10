"""Private dual-operation protocol dispatcher; not installed or selected."""
from __future__ import annotations

import sys

# Physical-source imports in the frozen package must not write __pycache__ into
# the staged runtime. PYTHONDONTWRITEBYTECODE is read at interpreter startup;
# this explicit setting runs before any package worker imports.
sys.dont_write_bytecode = True

import multiprocessing

if __name__ == "__main__":
    # PyInstaller replaces this function with its frozen-child argv handler.
    # Run it before importing workers or handling CLI requests.
    multiprocessing.freeze_support()

import json
from pathlib import Path

import image_worker

MAX_REQUEST_BYTES = image_worker.MAX_REQUEST_BYTES


def emit(**event) -> None:
    print(json.dumps(event, allow_nan=False, sort_keys=True), flush=True)


def dispatch(models: Path, output: Path, request: dict, raw: bytes | None = None):
    kind = request.get("kind") if isinstance(request, dict) else None
    if kind == "image_generate":
        if raw is None:
            raise ValueError("image request bytes are required")
        checked = image_worker.parse_request(raw)
        image_worker.install_cancel_handlers()
        return {"result": image_worker.run(models, output, checked)}
    if kind == "hdri_generate":
        # Keep the currently validated HDRI operation implementation and its
        # result event intact; the candidate only chooses which worker runs.
        import hdri_worker

        hdri_worker.run(models, output, request)
        return {"already_emitted": True}
    raise ValueError("unsupported generation operation")


def main(argv=None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if argv == ["--internal-mps-probe"]:
        return image_worker.internal_mps_probe()
    if len(argv) == 2 and argv[0] == "--internal-image-import-gate":
        return image_worker.internal_image_import_gate(Path(argv[1]))
    if len(argv) != 2:
        emit(error="worker requires model-root and output-directory arguments")
        return 2
    try:
        raw = sys.stdin.buffer.readline(MAX_REQUEST_BYTES + 1)
        if len(raw) > MAX_REQUEST_BYTES:
            raise ValueError("request exceeds size limit")
        request = json.loads(raw)
        result = dispatch(Path(argv[0]), Path(argv[1]), request, raw)
        if not result.get("already_emitted"):
            emit(**result)
        return 0
    except Exception as error:
        emit(error=str(error)[:2048])
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
