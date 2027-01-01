"""Exercise a disposable Studio project through the real Windows MCP binaries.

Run on an unlocked desktop with SDK DXC installed. No model, external provider, or
pre-existing endpoint is used. All authorizations expire with the test owner.
"""
import argparse
import base64
import ctypes
from ctypes import wintypes
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from verify_png import decode

COMP = "comp-001"
OTHER = "comp-read-only"
TX = "aetherflow.transaction"
INBOX = "aetherflow.assistantMessages"


def fixture(path):
    doc = json.loads((ROOT / "examples/two-solids.json").read_bytes())
    doc["requiredFeatures"] += ["composition-instances.v1", "transform-2d.v1"]
    doc["activeComposition"] = COMP
    comp = doc["compositions"][0]
    comp.update(width=256, height=128)
    blue, red = comp["layers"]
    blue["size"] = [256, 128]
    red["size"] = [128, 128]
    red["tracks"][0]["keys"][1]["value"] = [128, 0]
    doc["compositions"].append(dict(comp, id=OTHER, name="Read only", layers=[], layerOrder=[]))
    path.write_bytes(b"AETHERFLOW PROJECT 1\n" + json.dumps(doc).encode())
    return path.read_bytes()


class Client:
    def __init__(self, child):
        self.child = child
        self.number = 0
        self.render_ms = {}
        result = self.rpc("initialize", {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "windows-acceptance", "version": "1"},
        })
        assert result["protocolVersion"] == "2025-11-25"
        self.rpc("notifications/initialized", {})
        self.tools = {tool["name"] for tool in self.rpc("tools/list", {})["tools"]}

    def rpc(self, method, params):
        self.number += 1
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if not method.startswith("notifications/"):
            msg["id"] = self.number
        self.child.stdin.write(json.dumps(msg).encode() + b"\n")
        self.child.stdin.flush()
        if "id" in msg:
            raw = self.child.stdout.readline()
            if not raw:
                raise RuntimeError("MCP child disconnected. Inspect the test log.")
            response = json.loads(raw)
            assert response["id"] == self.number and "error" not in response, response.get("error")
            return response["result"]

    def call(self, name, *, refusal=None, **args):
        response = self.rpc("tools/call", {"name": name, "arguments": args})
        if refusal:
            assert response["isError"] and refusal in response["content"][0]["text"], response
            return
        assert not response["isError"], response["content"][0]["text"]
        self.images = [base64.b64decode(c["data"], validate=True) for c in response["content"]
                       if c["type"] == "image" and c["mimeType"] == "image/png"]
        return response["structuredContent"]

    def wait(self, job):
        start = time.monotonic()
        while True:
            result = self.call("aetherflow.renderJob", jobId=job["jobId"], action="poll")
            if result["status"] == "complete":
                return result
            assert result["status"] == "running" and time.monotonic() - start < 130
            time.sleep(.05)

    def render(self, scope, frames, out, label, **options):
        job = self.call("aetherflow.render", **scope, compositionId=COMP, frames=frames, **options)
        result = self.wait(job)
        assert [sample["frame"] for sample in result["frames"]] == frames
        self.render_ms[label] = [sample["renderWallMs"] for sample in result["frames"]]
        assert all(sample["revision"] == scope["expectedRevision"] for sample in result["frames"])
        if "inspection" in options:
            assert result["frames"][0]["commitEvidence"] is False
        assert len(self.images) == len(frames)
        rows = []
        for frame, image in zip(frames, self.images):
            path = out / f"{label}-{frame}.png"
            path.write_bytes(image)
            rows.append(decode(path)["rows"])
        return rows


@contextmanager
def bridge(binary, mode, path, env, log):
    with subprocess.Popen([binary, mode, path], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=log, env=env, creationflags=subprocess.CREATE_NO_WINDOW) as child:
        watchdog = threading.Timer(240, child.kill)
        watchdog.start()
        try:
            yield Client(child)
        finally:
            watchdog.cancel()
            child.stdin.close()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
                raise
        assert child.returncode == 0


def close_studio(child):
    """Request a normal close from our own disposable Studio process only."""
    user = ctypes.windll.user32

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def close(hwnd, _):
        pid = wintypes.DWORD()
        user.GetWindowThreadProcessId(wintypes.HWND(hwnd), ctypes.byref(pid))
        if pid.value == child.pid:
            user.PostMessageW(wintypes.HWND(hwnd), 0x0010, 0, 0)  # WM_CLOSE
        return True

    user.EnumWindows(close, 0)
    assert child.wait(timeout=15) == 0


def create_project(mcp, root, env, log):
    destination = root / "created project"
    with bridge(mcp, "--headless-create", destination, env, log) as client:
        ctx = client.call("aetherflow.session")
        assert ctx["mode"] == "headlessCreative" and not ctx["liveEditor"]
        scope = dict(sessionId=ctx["sessionId"], expectedRevision=ctx["revision"])
        client.call("composition.update", **scope, refusal="PERMISSION_DENIED", arguments=dict(
            compositionId=ctx["activeCompositionId"], patch=dict(name="Unauthorized")))
        comp = dict(id="created", name="Fresh", width=128, height=96,
                    fps=dict(num=24, den=1), duration=dict(num=1, den=1))
        prepared = client.call("composition.create", **scope, arguments=comp)
        assert client.call(TX, **scope, action="commit", previewId=prepared["previewId"])["committed"]
        scope["expectedRevision"] += 1
        client.call(TX, **scope, action="save")
    with bridge(mcp, "--headless-read-only", destination / "project.afp", env, log) as reader:
        assert "created" in reader.call("aetherflow.session")["compositionIds"]


def exercise(client, out, private, with_3d):
    assert INBOX in client.tools and "creative.edit" in client.tools
    assert "aetherflow.importGeneratedImages" not in client.tools
    ctx = client.call("aetherflow.session")
    assert ctx["liveEditor"] and ctx["activeCompositionId"] == COMP
    assert ctx["boundedCommitAuthorized"] and ctx["saveAuthorized"]
    assert client.call(INBOX, action="register")["status"] == "registered"
    assert client.call(INBOX, action="poll")["status"] == "waiting"
    # No artist prompt is pending. Release the 30-second idle poll lease
    # before a cold 3D shader compilation can legitimately outlast it.
    client.call(INBOX, action="unregister")
    scope = dict(sessionId=ctx["sessionId"], expectedRevision=ctx["revision"])
    operation = dict(kind="shape", id="green-card", name="Green card",
                     size=[48, 32], position=[88, 48], color=[0, 1, 0, 1])
    client.call("creative.edit", **scope, arguments=dict(compositionId=OTHER, operation=operation),
                refusal="PERMISSION_DENIED")
    original = client.render(scope, [0, 12], out, "before")
    assert original[0][64][32] == [188, 0, 188, 255] and original[0][64][192] == [0, 0, 255, 255]
    assert original[1][64][32] == [0, 0, 255, 255] and original[1][64][192] == [255, 0, 0, 255]
    prepared = client.call("creative.edit", **scope, arguments=dict(compositionId=COMP, operation=operation))
    draft = dict(scope, previewId=prepared["previewId"])
    client.call(TX, **draft, action="commit", refusal="CREATIVE_VALIDATION_REQUIRED")
    edited = client.render(draft, [0], out, "draft")
    assert edited[0][64][112] == [0, 255, 0, 255]
    client.call("design.diagnostics", **draft, arguments=dict(compositionId=COMP, frames=[0]))
    assert client.call(TX, **draft, action="commit")["committed"]
    client.call(TX, **scope, action="undo", refusal="REVISION_CONFLICT")
    scope["expectedRevision"] += 1
    client.call(TX, **scope, action="undo")
    scope["expectedRevision"] += 1
    assert client.render(scope, [0], out, "undo") == original[:1]
    client.call(TX, **scope, action="redo")
    scope["expectedRevision"] += 1
    client.call(TX, **scope, action="save")
    exported = client.wait(client.call("aetherflow.export", **scope, compositionId=COMP, first=0, last=2))
    sequences = list((private / "Previews").glob("sequence-*"))
    assert len(sequences) == 1 and Path(exported["destination"]).samefile(sequences[0])
    files = sorted(sequences[0].glob("frame-*.png"))
    assert len(files) == 3 and decode(files[0])["rows"] == edited[0]
    # The red solid translates by 128/12 pixels per frame. Pixel-center
    # coverage rounds its left edge to 0, 11 and 21. These independent
    # sRGB values are the red-over-blue blend at opacity .5 + frame/24.
    for path, (left, red, blue) in zip(files, [(0, 188, 188), (11, 194, 180), (21, 201, 173)]):
        row = [[0, 0, 255, 255]] * 256
        row[left:left + 128] = [[red, 0, blue, 255]] * 128
        marked = row.copy()
        marked[88:136] = [[0, 255, 0, 255]] * 48
        assert decode(path)["rows"] == [row] * 48 + [marked] * 32 + [row] * 48, path.name
        (out / path.name).write_bytes(path.read_bytes())
    if with_3d:
        check_region(client, out, scope, edited)
    return edited


def check_region(client, out, scope, edited):
    # Native ROI is defined for eligible 3D geometry. Keep this second
    # proposal transient and compare every pixel to the exact full preview.
    cube = dict(id="cube", assetId="cube-mesh", name="Native cube",
                geometry=dict(kind="primitive", primitive="cube"),
                position=[128, 64, 0], rotation=[12, 30, 0], scale=[.24] * 3,
                surface=dict(color=[.9, .32, .05], roughness=.5, metallic=.2))
    proposal = client.call("creative.edit", **scope, arguments=dict(
        compositionId=COMP, operation=dict(kind="object3d", object=cube)))
    draft = dict(scope, previewId=proposal["previewId"])
    full = client.render(draft, [0], out, "cube")[0]
    region = client.render(draft, [0], out, "region", intent="inspection",
                           inspection=dict(mode="full", region=[64, 16, 192, 112]))[0]
    assert full != edited[0] and region == [row[64:192] for row in full[16:112]]
    client.call(TX, **draft, action="discard")


def run(binaries, out, with_3d):
    assert __debug__
    out.mkdir(parents=True)
    studio, mcp = binaries / "aetherflow-studio.exe", binaries / "afs-mcp.exe"
    with tempfile.TemporaryDirectory(prefix="afs-mcp-") as temp, (out / "native.log").open("xb") as log:
        root = Path(temp).resolve()
        project = root / "synthetic.afp"
        original = fixture(project)
        (root / ".aetherflow-local-test-profile").write_bytes(b"AetherFlow local test profile v1\n")
        env = {k: v for k, v in os.environ.items()
               if not k.startswith("AETHERFLOW_") or k == "AETHERFLOW_DXC_PATH"}
        env.update(AETHERFLOW_LOCAL_TEST_PROFILE=str(root), AETHERFLOW_GPU_BACKEND="dx12",
                   AETHERFLOW_REQUIRE_NVIDIA="1", TMP=str(root), TEMP=str(root))
        create_project(mcp, root, env, log)
        private = root / f"aetherflow-mcp-{uuid.uuid4()}"
        endpoint = private / "connection.json"
        args = [studio, project, "--authorize-local-mcp", "--composition", COMP,
                "--connection-root", private, "--allow-edit-active", "--allow-task-commit"]
        startup = subprocess.STARTUPINFO()
        startup.dwFlags = subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        with subprocess.Popen(args, env=env, stdout=log, stderr=log, startupinfo=startup) as owner:
            try:
                deadline = time.monotonic() + 60
                while not endpoint.exists():
                    if owner.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError("Studio failed to authorize the synthetic project. See native.log.")
                    time.sleep(.1)
                with bridge(mcp, "--live", endpoint, env, log) as client:
                    edited = exercise(client, out, private, with_3d)
                close_studio(owner)
            finally:
                if owner.poll() is None:
                    owner.kill()
        assert not endpoint.exists() and project.read_bytes() == original
        with bridge(mcp, "--headless-read-only", private / "project.afp", env, log) as reader:
            ctx = reader.call("aetherflow.session")
            assert not ctx["liveEditor"] and not ctx["saveAuthorized"] and INBOX not in reader.tools
            scope = dict(sessionId=ctx["sessionId"], expectedRevision=ctx["revision"])
            reader.call(TX, **scope, action="save", refusal="PERMISSION_DENIED")
            assert reader.render(scope, [0], out, "reopened") == edited
    adapter = next(line for line in (out / "native.log").read_text(encoding="utf-8").splitlines()
                   if line.startswith("Studio presentation adapter:"))
    assert "vendor: 4318," in adapter and "backend: Dx12" in adapter
    hashes = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in [studio, mcp, *out.glob("*.png")]}
    receipt = dict(status="pass", sha256=hashes, adapter=adapter, backend="dx12", requireNvidia=True,
                   renderWallMs={**client.render_ms, **reader.render_ms},
                   region3d="pass" if with_3d else "not run",
                   checks=["new native project", "live Studio", "assistant register and poll", "composition scope",
                           "animated PNG values", "scratch approval gate", "stale revision",
                           "undo pixels", "redo and save copy", "PNG sequence",
                           "endpoint retired", "read-only reopen pixels"])
    (out / "result.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, default=ROOT / "target/x86_64-pc-windows-msvc/release")
    parser.add_argument("--output", required=True, type=Path, help="New evidence directory")
    parser.add_argument("--with-3d", action="store_true", help="Also test the 3D preview and native region")
    options = parser.parse_args()
    if not __debug__ or os.name != "nt":
        parser.error("Use Windows Python without optimization")
    run(options.bin.resolve(), options.output.resolve(), options.with_3d)
