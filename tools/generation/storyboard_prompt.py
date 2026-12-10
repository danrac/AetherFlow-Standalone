"""Interpret a storyboard prompt via an isolated, temporary local Ollama runner."""
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import time
from urllib.error import URLError
from urllib.request import ProxyHandler, Request, build_opener

MODEL = "qwen2.5-coder:7b"
OLLAMA = "/opt/homebrew/bin/ollama"
PROFILE = """(version 1)
(allow default)
(deny network*)
(allow network-bind (local ip "localhost:*"))
(allow network-inbound (local ip "localhost:*"))
(allow network-outbound (remote ip "localhost:*"))
"""
PROPERTIES = {
    "action": {"type": "string"},
    "title": {"type": "string"},
    "frames": {"type": "integer"},
    "hold": {"type": "integer"},
    "note": {"type": "string"},
}
SCHEMA = {
    "type": "object", "required": ["shots", "unsupported"], "additionalProperties": False,
    "properties": {
        "shots": {"type": "array", "maxItems": 3, "items": {
            "type": "object", "required": list(PROPERTIES), "additionalProperties": False,
            "properties": PROPERTIES,
        }},
        "unsupported": {"type": "array", "items": {"type": "string"}},
    },
}


def request_plan(prompt, system, schema, store, log, runtime_home, *, context, prediction, timeout):
    import psutil
    if psutil.virtual_memory().available < 9 * 2**30:
        raise ValueError("Storyboard planning needs 9 GiB available memory")
    models = store / "models" / "ollama-storyboard"
    manifest = models / "manifests/registry.ollama.ai/library/qwen2.5-coder/7b"
    if not manifest.is_file():
        raise ValueError("The verified local Qwen model is missing")
    if manifest.resolve()!=manifest:
        raise ValueError("The local Qwen manifest is redirected")
    manifest_data = json.loads(manifest.read_text())
    for item in [manifest_data["config"], *manifest_data["layers"]]:
        digest = item["digest"]
        if len(digest) != 71 or not digest.startswith("sha256:") or any(c not in "0123456789abcdef" for c in digest[7:]):
            raise ValueError("The local model manifest has an invalid content digest")
        path = models / "blobs" / digest.replace(":", "-")
        if path.resolve() != path or not path.is_file() or path.stat().st_size != item["size"]:
            raise ValueError("The local Qwen model is incomplete")
    with socket.socket() as connection:
        connection.bind(("127.0.0.1", 0))
        port = connection.getsockname()[1]
    origin = f"http://127.0.0.1:{port}"
    opener = build_opener(ProxyHandler({}))
    runtime_home.mkdir()
    env = dict(os.environ, HOME=str(runtime_home), OLLAMA_MODELS=str(models), OLLAMA_HOST=f"127.0.0.1:{port}",
               OLLAMA_NO_CLOUD="1", OLLAMA_NOPRUNE="1", OLLAMA_NUM_PARALLEL="1",
               OLLAMA_MAX_LOADED_MODELS="1", OLLAMA_CONTEXT_LENGTH=str(context),
               OLLAMA_LOAD_TIMEOUT="60s", OLLAMA_KEEP_ALIVE="0", NO_PROXY="127.0.0.1")
    options={"temperature":0,"seed":42,"num_ctx":context,"num_predict":prediction,"num_gpu":99}
    request = dict(model=MODEL, system=system, prompt=prompt, format=schema, stream=False, keep_alive=0, options=options)
    env = {k:v for k,v in env.items() if "proxy" not in k.lower()}
    with log.open("xb") as output:
        with subprocess.Popen(["/usr/bin/sandbox-exec", "-p", PROFILE, OLLAMA, "serve"],
                              stdout=output, stderr=output, env=env, start_new_session=True) as server:
            try:
                deadline=time.monotonic()+14
                while True:
                    if server.poll() is not None or time.monotonic()>=deadline:
                        raise RuntimeError("Temporary loopback storyboard runner did not start")
                    try:
                        with opener.open(origin+"/api/tags",timeout=1) as stream:
                            entries=json.loads(stream.read(16384))["models"]
                        if not any(entry["name"]==MODEL for entry in entries):
                            raise RuntimeError("Temporary planner did not find the staged model")
                        break
                    except URLError:
                        time.sleep(.2)
                req=Request(origin+"/api/generate", data=json.dumps(request).encode(),
                            headers={"Content-Type":"application/json"})
                with opener.open(req, timeout=timeout) as response:
                    result=json.loads(response.read(512 * 1024))
                if result["done_reason"]!="stop":
                    raise ValueError("The prompt plan was truncated")
                receipt={key: result.get(key) for key in (
                    "model","total_duration","load_duration","eval_count","eval_duration")}
                return json.loads(result["response"]),receipt
            finally:
                if server.poll() is None:
                    os.killpg(server.pid,signal.SIGTERM)
                    try:
                        server.wait(timeout=6)
                    except subprocess.TimeoutExpired:
                        os.killpg(server.pid,signal.SIGKILL)
                        server.wait()


def plan(prompt, catalog, store, log, runtime_home):
    system = (
        "Create an editable storyboard plan for a local animation application. "
        "Use only the exact action IDs below. Return JSON only. Use one to three shots. "
        "Each shot has action, title, frames (total ticks including a possible start hold), "
        "hold (integer initial hold ticks, zero if absent), and note (the director's direction). "
        "Codes or details outside the catalog must go in unsupported. Never invent an action or pretend to apply arbitrary new pose or camera changes. "
        "Honor explicit timing at 24 fps, including any hold. Keep shots between 8 and 48 frames, total at most 96. "
        "Use 23 frames for an untimed sneak plus six-frame hold and 12 frames for an untimed still shot. "
        "Available actions with descriptions: " + json.dumps({key: definition["description"] for key,definition in catalog.items()})
    )
    return request_plan(prompt, system, SCHEMA, store, log, runtime_home,
                        context=2048, prediction=720, timeout=105)
