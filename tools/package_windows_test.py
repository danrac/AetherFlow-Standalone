"""Create a local-only ZIP from a locked Windows release build and enrolled WGSL."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target/x86_64-pc-windows-msvc/release"
EXES = ("aetherflow-studio", "afs", "afs-gpu", "afs-mcp", "afs-bridge", "afs-diagnostics")


def payload():
    for name in EXES:
        path = BIN / (name + ".exe")
        yield path.name, path.read_bytes()
    for row in (ROOT / "native/gpu/effects.tsv").read_text(encoding="utf-8").splitlines():
        if not row.strip() or row.startswith("#"):
            continue
        ident, folder, shader = row.split("|")
        if any(Path(v).name != v or v in ("", ".", "..") for v in (folder, shader)):
            raise ValueError("Unexpected GPU registry path")
        base = ROOT / "examples/plugins" / folder
        manifest = "aetherflow-effect.json"
        raw = (base / manifest).read_bytes()
        info = json.loads(raw)
        if info["id"] != ident or not shader.endswith(".wgsl"):
            raise ValueError(f"Unexpected effect registration for {folder}")
        yield f"Resources/Effects/{folder}/{manifest}", raw
        yield f"Resources/Effects/{folder}/{shader}", (base / shader).read_bytes()
    yield "TestProfile/.aetherflow-local-test-profile", b"AetherFlow local test profile v1\n"
    yield "Start-NVIDIA.cmd", (
        '@echo off\r\nsetlocal\r\ncd /d "%~dp0"\r\n'
        'set "AETHERFLOW_LOCAL_TEST_PROFILE=%~dp0TestProfile"\r\n'
        'set "AETHERFLOW_GPU_BACKEND=dx12"\r\nset "AETHERFLOW_REQUIRE_NVIDIA=1"\r\n'
        'set "AETHERFLOW_EFFECTS_BUNDLE="\r\n'
        '"%~dp0aetherflow-studio.exe" 2>"%~dp0TestProfile\\studio.log"\r\n'
        'if errorlevel 1 (type "%~dp0TestProfile\\studio.log" & pause)\r\n'
    ).encode("ascii")
    yield "READ-ME.txt", (
        "AetherFlow Standalone / Review 82 / Windows x64 NVIDIA local test only\r\n"
        "Unsigned development software. No installer, updater or support claim.\r\n"
        "Extract to a new writable local folder. Run Start-NVIDIA.cmd to use the isolated\r\n"
        "TestProfile. The first 3D shader compile can take minutes. See TestProfile\\studio.log.\r\n"
        "Requires DX12 hardware, current NVIDIA driver, x64 MSVC runtime and Windows SDK\r\n"
        "x64 DXC. For a custom SDK set AETHERFLOW_DXC_PATH to the full path of dxcompiler.dll\r\n"
        "beside dxil.dll. Optional FFmpeg and ffprobe must be installed separately.\r\n"
        "No models, media runtime, external providers, signed helpers or user projects included.\r\n"
        "Use synthetic projects. Back up any originals. See docs/WINDOWS-REVIEW82.md in source.\r\n"
    ).encode("ascii")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="New ZIP filename")
    output = parser.parse_args().output
    if output.suffix.lower() != ".zip":
        parser.error("Expected a new .zip destination")
    inventory = {}
    with zipfile.ZipFile(output, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, data in payload():
            if name in inventory:
                raise ValueError(f"Duplicate payload entry {name}")
            archive.writestr(name, data)
            inventory[name] = hashlib.sha256(data).hexdigest()
        tree = subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=ROOT, text=True).strip()
        receipt = dict(status="local test only", checkout_tree=tree, sha256=inventory)
        archive.writestr("manifest.json", json.dumps(receipt, indent=2) + "\n")
    with zipfile.ZipFile(output) as archive:
        for name, digest in inventory.items():
            if hashlib.sha256(archive.read(name)).hexdigest() != digest:
                raise ValueError(f"Archive readback failed for {name}")
    print(f"{len(inventory)} payload files verified. ZIP SHA256 {hashlib.sha256(output.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    main()
