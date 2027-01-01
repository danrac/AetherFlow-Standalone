"""Model-neutral loopback Ollama admission. No model downloads or cloud fallback."""
import base64
import json
import re
import secrets
import struct
import subprocess
import zlib

from external_assistant_client import ClientError

MAX_REPLY = 2 * 1024 * 1024
BASE = "http://127.0.0.1:11434"
# Deliberately reject registry/URL syntax and known cloud aliases; actual
# installed metadata (not the name) further certifies the local artifact.
TAG = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]*(?:/[A-Za-z0-9][A-Za-z0-9_.-]*)?(?::[A-Za-z0-9][A-Za-z0-9_.-]*)?\Z")
def loopback(path, payload=None, timeout=5):
    if path not in {"/api/tags", "/api/show", "/api/ps", "/api/chat"}:
        raise ClientError("Unsupported local model request.")
    command = ["/usr/bin/curl", "-q", "--noproxy", "*", "--proto", "=http",
               "--silent", "--show-error", "--fail", "--max-time", str(timeout),
               "--max-filesize", str(MAX_REPLY), BASE + path]
    data = None
    if payload is not None:
        command += ["-H", "Content-Type: application/json", "--data-binary", "@-"]
        data = json.dumps(payload, separators=(",", ":")).encode()
    result = subprocess.run(command, input=data, capture_output=True, timeout=timeout + 2,
                            env={"PATH": "/usr/bin:/bin"})
    if result.returncode or len(result.stdout) > MAX_REPLY:
        raise ClientError("Local Ollama request failed.")
    return json.loads(result.stdout)

def remote_fields(row):
    return any(row.get(k) for k in ("remote_host", "remote_model", "remoteHost", "remoteModel", "cloud", "is_cloud"))

def admission(tag, request=loopback):
    if not isinstance(tag, str) or len(tag) > 128 or not TAG.fullmatch(tag) or "cloud" in tag.lower().split(":")[-1]:
        raise ClientError("Choose an installed local model, not a cloud or remote alias.")
    tags = request("/api/tags").get("models", [])
    rows = [r for r in tags if isinstance(r,dict) and r.get("name")==tag]
    if len(rows) != 1 or remote_fields(rows[0]) or not isinstance(rows[0].get("size"),int) or rows[0]["size"] <= 0:
        raise ClientError("Selected model is not a verified installed local artifact.")
    row = rows[0]
    if not re.fullmatch(r"(?:sha256:)?[a-f0-9]{64}",row.get("digest","")):
        raise ClientError("Selected local model has no valid installed digest.")
    show = request("/api/show", {"model":tag})
    if remote_fields(show) or remote_fields(show.get("details",{})):
        raise ClientError("Remote model inference is not permitted.")
    if show.get("details",{}).get("format") not in ("gguf", "safetensors"):
        raise ClientError("Selected model does not report a supported local weight format.")
    caps = set(show.get("capabilities", []))
    if not {"completion","tools"} <= caps:
        raise ClientError("Selected installed model does not advertise native tool calling.")
    running = request("/api/ps").get("models", [])
    # Do not change residency policy for a pre-existing user-owned model.
    already_running = any(r.get("name") == tag or r.get("model") == tag for r in running)
    return {"tag":tag,"digest":row["digest"],"bytes":row["size"],
            "toolAdvertised":True,"visionAdvertised":"vision" in caps,
            "keepAlive":None if already_running else "30s"}

def probe_payload(model):
    nonce=secrets.token_hex(4)
    schema={"type":"function","function":{"name":"check_value","description":"Return the exact provided nonce.","parameters":{"type":"object","properties":{"value":{"type":"string"}},"required":["value"],"additionalProperties":False}}}
    return nonce, {"model":model["tag"],"messages":[{"role":"user","content":f"Call check_value with value {nonce}. Use the actual tool, no prose."}],"tools":[schema],"stream":False,"think":False,"options":{"num_ctx":4096,"num_predict":128,"temperature":0}}
def verify_tool_probe(value, nonce, model):
    msg=value.get("message",{})
    calls=msg.get("tool_calls",[])
    return bool(value.get("done") and value.get("model")==model and msg.get("role")=="assistant" and len(calls)==1 and calls[0].get("function",{}).get("name")=="check_value" and calls[0]["function"].get("arguments")=={"value":nonce})

def synthetic_vision_image(red):
    color=(255,0,0) if red else (0,0,255)
    def chunk(k,d): return struct.pack(">I",len(d))+k+d+struct.pack(">I",zlib.crc32(k+d)&0xffffffff)
    raw=(b"\x00"+bytes(color)*64)*64
    return base64.b64encode(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",64,64,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(raw))+chunk(b"IEND",b"")).decode()

def vision_payload(model, red):
    return {"model":model["tag"],"messages":[{"role":"user","content":"What solid color is this image? Answer only red or blue.","images":[synthetic_vision_image(red)]}],"stream":False,"think":False,"options":{"num_ctx":4096,"num_predict":32,"temperature":0}}
def verify_vision_probe(value, red, model):
    msg=value.get("message",{})
    return bool(value.get("done") and value.get("model")==model and msg.get("role")=="assistant" and msg.get("content","").strip().lower().rstrip(".")==("red" if red else "blue"))
