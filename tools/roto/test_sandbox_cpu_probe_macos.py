#!/usr/bin/env python3
"""Temporary, ad-hoc App Sandbox proof for the packaged Roto CPU worker."""
from __future__ import annotations

import json
import hashlib
import os
from pathlib import Path
import plistlib
import shutil
import select
import signal
import subprocess
import tempfile
import time
import zlib

ROOT = Path(__file__).resolve().parents[2]
# Optional local paths let acceptance exercise the exact runtime/model inputs
# staged into a candidate helper without mutating the developer cache.
RUNTIME = Path(os.environ.get("AETHERFLOW_ROTO_RUNTIME", ROOT / "out/roto-runtime/afs-roto")).resolve()
MODEL = Path(os.environ.get("AETHERFLOW_ROTO_MODEL", ROOT / ".tooling/roto/sam2.1_hiera_small.pt")).resolve()
LIBOMP = Path("/opt/homebrew/Cellar/libomp/22.1.8/lib/libomp.dylib")
LIBOMP_SHA256 = "b6d9b621ca10f9e097de32b77b1bd50ca0b6e606168a0d7368e82fd279dbfb4f"
ENTITLEMENT = "com.apple.security.app-sandbox"
INHERIT = "com.apple.security.inherit"
MAX_PROBE_OUTPUT = 4 * 1024 * 1024
MACHO_MAGICS = {bytes.fromhex(value) for value in (
    "feedface", "feedfacf", "cefaedfe", "cffaedfe",
    "cafebabe", "bebafeca", "cafebabf", "bfbafeca",
)}


def run(command: list[str], *, timeout: int = 120) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(command, check=True, capture_output=True, timeout=timeout)


def sign(path: Path, entitlement_file: Path | None = None) -> None:
    command = ["/usr/bin/codesign", "--force", "--sign", "-"]
    if entitlement_file is not None:
        command += ["--entitlements", str(entitlement_file)]
    run(command + [str(path)])


def verify_entitlements(path: Path, expected: dict[str, bool]) -> None:
    result = subprocess.run(
        ["/usr/bin/codesign", "--display", "--entitlements", ":-", str(path)],
        check=True, capture_output=True, timeout=30,
    )
    actual = plistlib.loads(result.stdout) if result.stdout else {}
    if actual != expected:
        raise RuntimeError(f"unexpected entitlements on {path.name}: {actual!r}")


def macho_files(root: Path) -> list[Path]:
    """Return unique regular Mach-O files, excluding symlink aliases."""
    found = []
    for path in root.rglob("*"):
        if path.is_symlink() or not path.is_file():
            continue
        try:
            with path.open("rb") as stream:
                magic = stream.read(4)
        except OSError:
            continue
        if magic in MACHO_MAGICS:
            found.append(path)
    return found


def sign_runtime_closure(worker_bundle: Path, worker: Path, inherited_entitlements: Path) -> int:
    # Sign recognized nested code bundles first. Signing only their executable
    # leaf would leave a stale or incomplete framework resource seal.
    bundles = sorted(
        (p for p in worker_bundle.rglob("*")
         if p.is_dir() and p.suffix in {".framework", ".app", ".xpc", ".bundle"}),
        key=lambda p: len(p.parts), reverse=True,
    )
    for bundle in bundles:
        sign(bundle)

    files = macho_files(worker_bundle)
    covered_by_bundle = lambda path: any(path.is_relative_to(bundle) for bundle in bundles)
    for path in sorted(files, key=lambda p: len(p.parts), reverse=True):
        if path == worker or covered_by_bundle(path):
            continue
        sign(path)
    sign(worker, inherited_entitlements)

    verified = 0
    for bundle in bundles:
        run(["/usr/bin/codesign", "--verify", "--strict", str(bundle)])
        verify_entitlements(bundle, {})
        verified += 1
    for path in files:
        if covered_by_bundle(path) and path != worker:
            continue
        run(["/usr/bin/codesign", "--verify", "--strict", str(path)])
        expected = {ENTITLEMENT: True, INHERIT: True} if path == worker else {}
        verify_entitlements(path, expected)
        verified += 1
    if worker not in files:
        raise RuntimeError("Roto worker executable was not detected as Mach-O")
    return verified


def png_rgb(width: int, height: int) -> bytes:
    """Create a tiny synthetic RGB fixture using only Python's standard library."""
    rows = []
    for y in range(height):
        row = bytearray([0])
        for x in range(width):
            inside = (x - 128) ** 2 / 60**2 + (y - 128) ** 2 / 92**2 <= 1
            row.extend((220, 135, 75) if inside else (32, 38, 48))
        rows.append(bytes(row))

    def chunk(kind: bytes, content: bytes) -> bytes:
        body = kind + content
        return len(content).to_bytes(4, "big") + body + (zlib.crc32(body) & 0xFFFFFFFF).to_bytes(4, "big")

    header = width.to_bytes(4, "big") + height.to_bytes(4, "big") + bytes([8, 2, 0, 0, 0])
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(b"".join(rows))) + chunk(b"IEND", b"")


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def run_probe(executable: Path, *, timeout: int = 930, matte_artifacts: bool = False) -> str:
    process = subprocess.Popen(
        [str(executable)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        start_new_session=True, bufsize=0,
    )
    output = bytearray()
    deadline = time.monotonic() + timeout
    try:
        assert process.stdout is not None
        fd = process.stdout.fileno()
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError
            readable, _, _ = select.select([fd], [], [], min(1.0, remaining))
            if readable:
                block = os.read(fd, 64 * 1024)
                if not block:
                    break
                if len(output) + len(block) > MAX_PROBE_OUTPUT:
                    raise BufferError("sandbox probe output exceeded 4 MiB")
                output.extend(block)
            elif process.poll() is not None:
                break
        process.wait(timeout=max(0.1, deadline - time.monotonic()))
    except (TimeoutError, BufferError, subprocess.TimeoutExpired) as error:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()
        reason = "exceeded its bounded deadline" if isinstance(error, (TimeoutError, subprocess.TimeoutExpired)) else str(error)
        raise RuntimeError(f"sandbox probe {reason}") from error
    text = output.decode("utf-8", errors="replace")
    if process.returncode != 0:
        raise RuntimeError(f"sandbox probe failed with exit {process.returncode}:\n{text}")
    for status in ("DENY_OUTSIDE_READ=PASS", "DENY_OUTSIDE_WRITE=PASS",
                   "DENY_OUTBOUND_NETWORK=PASS", "DENY_INBOUND_SOCKET=PASS",
                   "SCRATCH_CLEANUP=PASS", "WORKER_EXIT=0"):
        if status not in text:
            raise RuntimeError(f"sandbox probe omitted {status}:\n{text}")
    if matte_artifacts:
        for status in ("MATTE_ALPHA=PASS", "MATTE_SEGMENTATION=PASS"):
            if status not in text:
                raise RuntimeError(f"sandbox probe omitted valid matte artifact {status}:\n{text}")
    return text


def main() -> int:
    if os.uname().sysname != "Darwin" or os.uname().machine != "arm64":
        raise SystemExit("This local acceptance probe requires macOS arm64.")
    if not RUNTIME.is_dir() or not MODEL.is_file() or not LIBOMP.is_file():
        raise SystemExit("Build the local Roto runtime/model and install Homebrew libomp 22.1.8 first.")
    if sha256(LIBOMP) != LIBOMP_SHA256:
        raise SystemExit("Homebrew libomp source hash differs from the reviewed 22.1.8 binary.")
    free_bytes = shutil.disk_usage("/private/tmp").free
    if free_bytes < 2 * 1024**3:
        raise SystemExit("At least 2 GiB free space is required for this bounded temporary test.")

    temporary = Path(tempfile.mkdtemp(prefix="afs-roto-sandbox-cpu-", dir="/private/tmp"))
    app = temporary / "RotoSandboxProbe.app"
    contents = app / "Contents"
    resources = contents / "Resources"
    macos = contents / "MacOS"
    worker_bundle = resources / "afs-roto"
    host_sentinel = temporary / "host-sentinel"
    host_write_probe = temporary / "host-write-probe"
    source_hashes = {
        "worker": sha256(RUNTIME / "afs-roto"),
        "torch_global_deps": sha256(RUNTIME / "_internal/torch/lib/libtorch_global_deps.dylib"),
        "torch_libomp": sha256(RUNTIME / "_internal/torch/lib/libomp.dylib"),
    }
    try:
        host_sentinel.write_text("outside sandbox fixture", encoding="ascii")
        resources.mkdir(parents=True)
        macos.mkdir()
        run(["/bin/cp", "-cR", str(RUNTIME), str(worker_bundle)], timeout=240)
        run(["/bin/cp", "-c", str(MODEL), str(resources / "model.pt")])
        (resources / "input.png").write_bytes(png_rgb(256, 256))
        info = {
            "CFBundleExecutable": "roto-probe",
            "CFBundleIdentifier": "org.aetherflow.RotoSandboxProbe",
            "CFBundleName": "RotoSandboxProbe",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": "1",
            "CFBundleVersion": "1",
        }
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        (contents / "PkgInfo").write_bytes(b"APPL????")
        app_entitlements = temporary / "app.entitlements.plist"
        inherited_entitlements = temporary / "inherit.entitlements.plist"
        app_entitlements.write_bytes(plistlib.dumps({ENTITLEMENT: True}))
        inherited_entitlements.write_bytes(plistlib.dumps({ENTITLEMENT: True, INHERIT: True}))

        # Torch loads its OpenMP runtime from its own lib directory. Replace
        # only the disposable clone; keep all runtime libraries entitlement-free.
        for relative in ("_internal/libomp.dylib", "_internal/torch/lib/libomp.dylib"):
            destination = worker_bundle / relative
            run(["/bin/cp", "-c", str(LIBOMP), str(destination)])
            run(["/usr/bin/install_name_tool", "-id", "@rpath/libomp.dylib", str(destination)])
        print(f"SOURCE_TORCH_LIBOMP_SHA256={source_hashes['torch_libomp']}")
        print(f"REPLACEMENT_LIBOMP_SOURCE_SHA256={sha256(LIBOMP)}")
        print(f"STAGED_TORCH_LIBOMP_SHA256={sha256(worker_bundle / '_internal/torch/lib/libomp.dylib')}")
        loaded_library = run([
            "/usr/bin/otool", "-L",
            str(worker_bundle / "_internal/torch/lib/libtorch_cpu.dylib"),
        ]).stdout.decode("utf-8", errors="replace")
        if "@rpath/libomp.dylib" not in loaded_library:
            raise RuntimeError("Torch CPU library does not load the expected OpenMP dylib name")
        print("TORCH_LIBOMP_LOAD_NAME=@rpath/libomp.dylib; LC_RPATH=@loader_path")
        worker = worker_bundle / "afs-roto"
        signed_objects = sign_runtime_closure(worker_bundle, worker, inherited_entitlements)
        print(f"RUNTIME_SIGNED_OBJECTS={signed_objects}")

        launcher_source = ROOT / "native/roto/sandbox_cpu_probe.c"
        launcher_source_text = launcher_source.read_text(encoding="utf-8")
        launcher_source_text = launcher_source_text.replace(
            "/private/tmp/afs-roto-host-sentinel", str(host_sentinel)
        ).replace("/private/tmp/afs-roto-host-write-probe", str(host_write_probe))
        compiled_source = temporary / "sandbox_cpu_probe.c"
        compiled_source.write_text(launcher_source_text, encoding="utf-8")
        launcher = macos / "roto-probe"
        run(["/usr/bin/clang", "-O2", "-Wall", "-Wextra", "-Werror",
             str(compiled_source), "-o", str(launcher)])
        sign(launcher, app_entitlements)
        sign(app, app_entitlements)
        run(["/usr/bin/codesign", "--verify", "--strict", "--deep", str(app)], timeout=120)
        verify_entitlements(launcher, {ENTITLEMENT: True})
        verify_entitlements(app, {ENTITLEMENT: True})
        verify_entitlements(worker, {ENTITLEMENT: True, INHERIT: True})
        post_outer_verified = 0
        for path in macho_files(worker_bundle):
            if any(path.is_relative_to(bundle) for bundle in worker_bundle.rglob("*")
                   if bundle.is_dir() and bundle.suffix in {".framework", ".app", ".xpc", ".bundle"}):
                continue
            run(["/usr/bin/codesign", "--verify", "--strict", str(path)])
            verify_entitlements(path, {ENTITLEMENT: True, INHERIT: True} if path == worker else {})
            post_outer_verified += 1
        for bundle in (p for p in worker_bundle.rglob("*")
                       if p.is_dir() and p.suffix in {".framework", ".app", ".xpc", ".bundle"}):
            run(["/usr/bin/codesign", "--verify", "--strict", str(bundle)])
            verify_entitlements(bundle, {})
        print(f"POST_OUTER_CODESIGN_MACHO_PASS={post_outer_verified}")
        if os.environ.get("AFS_SANDBOX_PROBE_SIGNATURE_ONLY") == "1":
            print("SIGNATURE_CLOSURE_ONLY=PASS")
            return 0

        success_output = run_probe(launcher, matte_artifacts=True)
        expected_loaded = str(worker_bundle / "_internal/torch/lib/libomp.dylib")
        if expected_loaded not in success_output:
            raise RuntimeError("dyld trace did not confirm the cloned Torch libomp path")
        if '"stage":"complete"' not in success_output:
            raise RuntimeError(f"CPU inference did not complete:\n{success_output}")
        print("CPU_INFERENCE=PASS")
        for line in success_output.splitlines():
            if '"stage":"complete"' in line:
                print(line)
        print("DENIALS_AND_CLEANUP=PASS")

        # Reuse the same disposable bundle for a separate cancellation check.
        run(["/usr/bin/clang", "-O2", "-Wall", "-Wextra", "-Werror", "-DCANCEL_PROBE",
             str(compiled_source), "-o", str(launcher)])
        sign(launcher, app_entitlements)
        sign(app, app_entitlements)
        run(["/usr/bin/codesign", "--verify", "--strict", "--deep", str(app)], timeout=120)
        cancel_output = run_probe(launcher)
        if '"stage":"cancelled"' not in cancel_output or "CANCEL_MARKER_WRITTEN=yes" not in cancel_output:
            raise RuntimeError(f"Roto cancellation was not observed:\n{cancel_output}")
        print("CANCELLATION_AND_CLEANUP=PASS")
        for name, relative in (
            ("worker", "afs-roto"),
            ("torch_global_deps", "_internal/torch/lib/libtorch_global_deps.dylib"),
            ("torch_libomp", "_internal/torch/lib/libomp.dylib"),
        ):
            if sha256(RUNTIME / relative) != source_hashes[name]:
                raise RuntimeError(f"installed runtime source changed during probe: {name}")
        print("INSTALLED_RUNTIME_UNCHANGED=PASS")
        return 0
    finally:
        shutil.rmtree(temporary, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
