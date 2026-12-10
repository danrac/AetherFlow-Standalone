#!/usr/bin/env python3
"""Exercise strict GPU package loading and dispatch inside a temporary signed app."""
from __future__ import annotations

import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SANDBOX = ROOT / "native/sandbox"


def worker_rows() -> list[tuple[str, str, str, str]]:
    rows = []
    for line in (SANDBOX / "workers.tsv").read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            fields = line.split("|")
            if len(fields) != 4:
                raise RuntimeError(f"invalid worker registry row: {line}")
            rows.append(tuple(fields))
    return rows


def gpu_rows() -> list[tuple[str, str, str]]:
    rows = []
    for line in (ROOT / "native/gpu/effects.tsv").read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            fields = line.split("|")
            if len(fields) != 3:
                raise RuntimeError(f"invalid GPU registry row: {line}")
            rows.append(tuple(fields))
    return rows


def run(*args: str, env: dict[str, str] | None = None) -> str:
    result = subprocess.run(args, text=True, capture_output=True, env=env)
    if result.returncode:
        raise RuntimeError(f"{args[0]} failed ({result.returncode}): {result.stdout}{result.stderr}")
    return result.stdout + result.stderr


def sign(path: Path, entitlements: Path | None = None) -> None:
    command = ["/usr/bin/codesign", "--force", "--sign", "-"]
    if entitlements:
        command += ["--entitlements", str(entitlements)]
    command.append(str(path))
    subprocess.run(command, check=True)


def assemble(app: Path) -> Path:
    contents = app / "Contents"
    runner = contents / "MacOS/afs-plugin-sandbox-integration"
    resources = contents / "Resources"
    helper_app = contents / "Helpers/AetherFlowPluginSandbox.app"
    helper_contents = helper_app / "Contents"
    helper = helper_contents / "MacOS/afs-plugin-sandbox"
    python_framework = helper_contents / "Frameworks/Python.framework"
    subprocess.run(["sh", str(ROOT / "tools/cargo.sh"), "build", "--offline", "--locked", "--example", "plugin_sandbox_runtime"], cwd=ROOT, check=True)
    runner.parent.mkdir(parents=True)
    shutil.copy2(ROOT / "target/debug/examples/plugin_sandbox_runtime", runner)
    resources.mkdir(parents=True)
    (resources / "plugin-execution-policy").write_text("macos-app-sandbox-required\n", encoding="utf-8")
    for folder in [row[1] for row in worker_rows()] + [row[1] for row in gpu_rows()]:
        source = ROOT / "examples/plugins" / folder
        shutil.copytree(source, resources / "Effects" / folder)
        shutil.copytree(source, helper_contents / "Resources/Effects" / folder)

    framework_source = Path(sys.executable).resolve().parents[3]
    shutil.copytree(framework_source, python_framework, symlinks=True)
    python = python_framework / "Versions/3.14/Resources/Python.app/Contents/MacOS/Python"
    old_load_path = next(
        line.strip().split(" (", 1)[0]
        for line in run("/usr/bin/otool", "-L", str(python)).splitlines()
        if "Python.framework/Versions/" in line and "/Python (" in line
    )
    subprocess.run(["/usr/bin/install_name_tool", "-change", old_load_path,
                    "@executable_path/../../../../Python", str(python)], check=True)
    helper.parent.mkdir(parents=True)
    generated = app.parent / "workers_generated.h"
    subprocess.run([sys.executable, str(ROOT / "tools/generate_sandbox_worker_header.py"), str(generated)], cwd=ROOT, check=True)
    subprocess.run(["/usr/bin/clang", "-O2", "-I", str(generated.parent), str(SANDBOX / "afs-plugin-sandbox.c"), "-o", str(helper)], check=True)
    (helper_contents / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleExecutable": "afs-plugin-sandbox",
        "CFBundleIdentifier": "org.aetherflow.PluginSandbox.RuntimeTest",
        "CFBundleName": "AetherFlowPluginSandbox",
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
    }))
    license_path = framework_source.parents[1] / "LICENSE.txt"
    if license_path.is_file():
        license_target = helper_contents / "Resources/Licenses/Python/LICENSE.txt"
        license_target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(license_path, license_target)
    sign(python, SANDBOX / "inherit.entitlements")
    sign(helper, SANDBOX / "app-sandbox.entitlements")
    # Signing the enclosing app without entitlements would replace the
    # executable's sandbox entitlement blob with an empty one.
    sign(helper_app, SANDBOX / "app-sandbox.entitlements")
    (contents / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleExecutable": runner.name,
        "CFBundleIdentifier": "org.aetherflow.SandboxRuntimeAcceptance",
        "CFBundleName": "SandboxHost",
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
    }))
    sign(app)
    run("/usr/bin/codesign", "--verify", "--strict", str(app))
    return runner


def main() -> None:
    if sys.platform != "darwin" or sys.version_info[:2] != (3, 14):
        raise SystemExit("Run on macOS with the bundled Python 3.14 runtime (python3.14 tools/test_plugin_sandbox_runtime_macos.py).")
    with tempfile.TemporaryDirectory(prefix="aetherflow-sandbox-runtime-") as temporary:
        app = Path(temporary) / "SandboxHost.app"
        runner = assemble(app)
        env = os.environ.copy()
        env["AFS_SANDBOX_TEST_SECRET"] = "must-not-reach-worker"
        output = run(str(runner), env=env)
        if "STRICT_GPU_RUNTIME_PASS:" not in output:
            raise RuntimeError(f"strict Rust runtime did not report success: {output}")
        print(output.strip())
        run("/usr/bin/codesign", "--verify", "--strict", str(app))
        print("production GPU enrollment/trust/WGSL dispatch passed with zero process-worker starts or requests")


if __name__ == "__main__":
    main()
