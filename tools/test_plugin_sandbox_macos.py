#!/usr/bin/env python3
"""Build and exercise a disposable, locally signed App Sandbox frame worker."""
from __future__ import annotations

import json
import os
from pathlib import Path
import plistlib
import resource
import shutil
import socket
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SANDBOX = ROOT / "native/sandbox"
HELPER_SOURCE = SANDBOX / "afs-plugin-sandbox.c"
APP_ENTITLEMENTS = SANDBOX / "app-sandbox.entitlements"
INHERIT_ENTITLEMENTS = SANDBOX / "inherit.entitlements"
WORKERS = {
    "studio.example.channel-gain": (
        "channel-gain",
        "gain_worker.py",
        ROOT / "examples/plugins/channel-gain/gain_worker.py",
        "aetherflow.effect-worker.v1",
        {"gain": 2.0},
        (0.25, 0.5, 0.75, 1.0),
        (0.5, 1.0, 1.5, 1.0),
    ),
    "com.aetherflow.builtin.glow": (
        "external-builtin-glow",
        "glow_worker.py",
        ROOT / "examples/plugins/external-builtin-glow/glow_worker.py",
        "aetherflow.effect-worker.persistent.v1",
        {"amount": 1.0, "radius": 0.0, "threshold": 0.5, "threshold_softness": 0.0},
        (1.0, 0.5, 0.25, 1.0),
        (1.0, 1.0, 0.5, 1.0),
    ),
}


def run(*args: str) -> str:
    result = subprocess.run(args, check=False, text=True, capture_output=True)
    if result.returncode:
        raise RuntimeError(
            f"{args[0]} failed ({result.returncode}): {result.stdout}{result.stderr}"
        )
    return result.stdout + result.stderr


def sign(path: Path, entitlements: Path | None = None) -> None:
    command = ["/usr/bin/codesign", "--force", "--sign", "-"]
    if entitlements:
        command += ["--entitlements", str(entitlements)]
    command.append(str(path))
    subprocess.run(command, check=True)


def hostile_prefix(sentinel: Path) -> str:
    return f'''import errno, os, socket, sys
try:
    open({str(sentinel)!r}, "rb").read(1)
    print("outside-read=allowed", file=sys.stderr)
except OSError as error:
    print(f"outside-read=denied errno={{error.errno}}", file=sys.stderr)
try:
    socket.create_connection(("1.1.1.1", 53), timeout=1)
    print("network=allowed", file=sys.stderr)
except OSError as error:
    print(f"network=denied errno={{error.errno}}", file=sys.stderr)
try:
    os.fstat(4096)
    print("inherited-fd=present", file=sys.stderr)
except OSError as error:
    print(f"inherited-fd=closed errno={{error.errno}}", file=sys.stderr)
print("host-python-env=" + str("AFS_TEST_SECRET" in os.environ or "PYTHONPATH" in os.environ), file=sys.stderr)
'''


def build(root: Path, sentinel: Path) -> tuple[Path, Path]:
    helper_app = root / "AetherFlowPluginSandbox.app"
    contents = helper_app / "Contents"
    helper = contents / "MacOS/afs-plugin-sandbox"
    resources = contents / "Resources"
    framework_target = contents / "Frameworks/Python.framework"
    if not sys.platform == "darwin":
        raise RuntimeError("App Sandbox acceptance requires macOS")
    if sys.version_info[:2] != (3, 14):
        raise RuntimeError("this checked-in probe currently expects the Python 3.14 runtime")

    framework_source = Path(sys.executable).resolve().parents[3]
    contents.mkdir(parents=True, exist_ok=True)
    shutil.copytree(framework_source, framework_target, symlinks=True)
    version = f"{sys.version_info.major}.{sys.version_info.minor}"
    python = (
        framework_target
        / "Versions"
        / version
        / "Resources/Python.app/Contents/MacOS/Python"
    )
    old_load_path = next(
        line.strip().split(" (", 1)[0]
        for line in run("/usr/bin/otool", "-L", str(python)).splitlines()
        if "Python.framework/Versions/" in line and "/Python (" in line
    )
    subprocess.run(
        [
            "/usr/bin/install_name_tool",
            "-change",
            old_load_path,
            "@executable_path/../../../../Python",
            str(python),
        ],
        check=True,
    )

    for plugin_id, (folder, script_name, source, *_rest) in WORKERS.items():
        del plugin_id
        plugin_dir = resources / "Effects" / folder
        plugin_dir.mkdir(parents=True)
        (plugin_dir / script_name).write_text(
            hostile_prefix(sentinel) + source.read_text(), encoding="utf-8"
        )

    helper.parent.mkdir(parents=True)
    header_dir = root / "generated"
    header_dir.mkdir()
    subprocess.run(
        [sys.executable, str(ROOT / "tools/generate_sandbox_worker_header.py"),
         str(header_dir / "workers_generated.h")],
        check=True,
    )
    subprocess.run(
        ["/usr/bin/clang", "-O2", "-I", str(header_dir), str(HELPER_SOURCE), "-o", str(helper)],
        check=True,
    )
    info = {
        "CFBundleExecutable": "afs-plugin-sandbox",
        "CFBundleIdentifier": "org.aetherflow.PluginSandbox.Probe",
        "CFBundleName": "AetherFlowPluginSandbox",
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))

    license_path = framework_source.parents[1] / "LICENSE.txt"
    if license_path.is_file():
        license_target = resources / "Licenses/Python/LICENSE.txt"
        license_target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(license_path, license_target)

    sign(python, INHERIT_ENTITLEMENTS)
    sign(helper, APP_ENTITLEMENTS)
    sign(helper_app, APP_ENTITLEMENTS)
    run("/usr/bin/codesign", "--verify", "--strict", str(helper_app))
    run("/usr/bin/codesign", "--verify", "--strict", str(helper))
    run("/usr/bin/codesign", "--verify", "--strict", str(python))
    return helper_app, helper


def test_worker(
    helper: Path,
    plugin_id: str,
    worker: tuple,
    sentinel: Path,
    extra_env: dict[str, str],
    inherited_fd: int,
) -> None:
    folder, script_name, source, protocol, params, pixels, expected = worker
    header = {
        "protocol": protocol,
        "width": 1,
        "height": 1,
        "timeNum": 0,
        "timeDen": 1,
        "hdr": False,
        "params": params,
    }
    encoded = json.dumps(header, separators=(",", ":")).encode("utf-8")
    packet = struct.pack("<I", len(encoded)) + encoded + struct.pack("<4f", *pixels)
    env = os.environ.copy()
    env.update(extra_env)
    process = subprocess.run(
        [str(helper), plugin_id],
        input=packet,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
        pass_fds=(inherited_fd,),
        timeout=15,
    )
    assert process.returncode == 0, (
        f"helper exit={process.returncode}; "
        f"stderr={process.stderr.decode(errors='replace')}; "
        f"stdout={process.stdout[:256]!r}"
    )
    stderr = process.stderr.decode(errors="replace")
    assert "outside-read=denied errno=1" in stderr, stderr
    assert "network=denied errno=1" in stderr, stderr
    assert "inherited-fd=closed errno=9" in stderr, stderr
    assert "host-python-env=False" in stderr, stderr
    assert "allowed" not in stderr, stderr
    assert len(process.stdout) >= 4
    header_size = struct.unpack("<I", process.stdout[:4])[0]
    response = json.loads(process.stdout[4 : 4 + header_size])
    assert response.get("ok") is True, response
    actual = struct.unpack("<4f", process.stdout[4 + header_size : 20 + header_size])
    assert len(process.stdout) == 20 + header_size, (len(process.stdout), response)
    assert all(abs(value - wanted) < 1e-6 for value, wanted in zip(actual, expected)), actual
    print(f"{plugin_id}: deny outside file/network; close inherited fd; clear Python env; {actual}")


def main() -> None:
    if sys.version_info[:2] != (3, 14):
        raise SystemExit("Run with the packaged Python 3.14 runtime (for example python3.14 tools/test_plugin_sandbox_macos.py).")
    with tempfile.TemporaryDirectory(prefix="aetherflow-plugin-sandbox-") as tmp:
        root = Path(tmp)
        sentinel = root / "outside-grant.txt"
        sentinel.write_text("outside sandbox fixture\n")
        helper_app, helper = build(root, sentinel)
        fd = os.open(sentinel, os.O_RDONLY)
        original_limits = resource.getrlimit(resource.RLIMIT_NOFILE)
        try:
            high_fd = 4096
            if original_limits[1] != resource.RLIM_INFINITY and original_limits[1] <= high_fd:
                raise RuntimeError("descriptor-table hard limit is too small for high-FD canary")
            raised_soft_limit = min(8192, original_limits[1])
            if raised_soft_limit <= high_fd:
                raise RuntimeError("could not raise soft limit to open high-FD canary")
            resource.setrlimit(resource.RLIMIT_NOFILE, (raised_soft_limit, original_limits[1]))
            os.dup2(fd, high_fd, inheritable=True)
            lowered_soft_limit = min(256, original_limits[1])
            if lowered_soft_limit >= high_fd:
                raise RuntimeError("high-FD canary did not exceed the lowered soft limit")
            resource.setrlimit(resource.RLIMIT_NOFILE, (lowered_soft_limit, original_limits[1]))
            poisoned = root / "poisoned-pythonpath"
            poisoned.mkdir()
            (poisoned / "json.py").write_text("raise RuntimeError('host PYTHONPATH injected')\n")
            extra_env = {
                "AFS_TEST_SECRET": "must-not-enter-worker",
                "PYTHONPATH": str(poisoned),
            }
            for plugin_id, worker in WORKERS.items():
                test_worker(helper, plugin_id, worker, sentinel, extra_env, high_fd)
        finally:
            resource.setrlimit(resource.RLIMIT_NOFILE, original_limits)
            os.close(fd)
            os.close(high_fd)
        denied = subprocess.run(
            [str(helper), "studio.attacker.unenrolled"],
            input=b"",
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=5,
        )
        assert denied.returncode == 65
        assert b"not enrolled" in denied.stderr
        assert not denied.stdout
        print("unenrolled plugin ID rejected before worker launch")
        print(f"signed helper verified: {helper_app}")


if __name__ == "__main__":
    main()
