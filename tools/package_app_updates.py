#!/usr/bin/env python3
"""Pinned Velopack packaging and verified, channel-isolated feed mirroring.

Legacy ZIPs need one manual bootstrap installation. This tool never pretends an
old binary contains the SDK and never publishes from a package build alone.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request
import xml.etree.ElementTree as ET
import zipfile

ROOT = Path(__file__).resolve().parents[1]
APP_ID = "AetherFlowStudio"
PRODUCT = "AetherFlow"
BUNDLE_ID = "org.aetherflow.studio"
REPOSITORY = "danrac/AetherFlow-Standalone"
VPK_VERSION = "1.2.161"
VPK_SHA256 = "ac9be73846d9a7a76483f8684abd1503cd50703b992727429dcdc045589c5e08"
VPK_URL = f"https://api.nuget.org/v3-flatcontainer/vpk/{VPK_VERSION}/vpk.{VPK_VERSION}.nupkg"
PLATFORMS = {"win-x64": ("win", "x64"), "osx-arm64": ("osx", "arm64")}
WEIGHTS = {".safetensors", ".gguf", ".ggml", ".pt", ".pth", ".ckpt", ".onnx", ".npy", ".npz", ".bin", ".h5", ".hdf5"}


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def run(args, timeout=600):
    result = subprocess.run(list(map(str, args)), stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, timeout=timeout,
                            encoding="utf-8", errors="replace")
    if result.returncode:
        raise RuntimeError(f"Command failed ({result.returncode}): {args[0]}\n{result.stdout[-6000:]}")
    return result.stdout


def normalize_version(value):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", value):
        raise ValueError("Version must contain three numeric components")
    return ".".join(str(int(part)) for part in value.split("."))


def channel(rid, track):
    if rid not in PLATFORMS or track not in ("preview", "stable"):
        raise ValueError("Unsupported update platform or track")
    return f"{rid}-{track}"


def feed_base(track):
    if track not in ("preview", "stable"):
        raise ValueError("Unsupported official feed")
    return f"https://github.com/{REPOSITORY}/releases/download/updates-{track}"


def package_name(version, name):
    if name not in {channel(r, t) for r in PLATFORMS for t in ("preview", "stable")}:
        raise ValueError("Invalid channel")
    return f"{APP_ID}-{normalize_version(version)}-{name}-full.nupkg"


def safe_member(name):
    if "\\" in name or ":" in name or name.startswith("/") or any(p in ("", ".", "..") for p in name.rstrip("/").split("/")):
        raise ValueError("Unsafe archive path")
    return PurePosixPath(name)


def reject_weight(name):
    for part in PurePosixPath(name).parts:
        if Path(part).suffix.lower() in WEIGHTS and part != "distutils-precedence.pth":
            raise ValueError("Model weights must remain outside app updates: " + name)


def audit_payload(root):
    root = root.resolve(strict=True)
    entries = {}
    for directory, dirs, files in os.walk(root, followlinks=False):
        for name in dirs + files:
            path = Path(directory) / name
            relative = path.relative_to(root).as_posix()
            reject_weight(relative)
            if path.is_symlink():
                if not path.resolve(strict=True).is_relative_to(root):
                    raise ValueError("External app symlink")
                entries[relative] = {"link": os.readlink(path)}
            elif getattr(path.lstat(), "st_file_attributes", 0) & 0x400:
                raise ValueError("App reparse point refused")
            elif path.is_file():
                if path.suffix.lower() in (".zip", ".whl"):
                    with zipfile.ZipFile(path) as archive:
                        for member in archive.namelist():
                            # Inspect only: bundled CPython includes deliberate
                            # archive-path test fixtures. These ZIPs are never
                            # extracted here; outer SDK archives stay strict.
                            reject_weight(member.replace("\\", "/"))
                entries[relative] = {"bytes": path.stat().st_size, "sha256": sha256(path)}
    if not entries:
        raise ValueError("Empty input app")
    return entries


def verify_tool_package(path):
    if sha256(path) != VPK_SHA256:
        raise ValueError("vpk NuGet archive differs from the source-pinned official artifact")
    with zipfile.ZipFile(path) as archive:
        if archive.testzip() is not None or ".signature.p7s" not in archive.namelist():
            raise ValueError("vpk NuGet archive is damaged or unsigned")
        root = ET.fromstring(archive.read("vpk.nuspec"))
        fields = {v.tag.split("}")[-1]: v.text for v in root.iter()}
        if fields.get("id") != "vpk" or fields.get("version") != VPK_VERSION:
            raise ValueError("Unexpected NuGet tool identity")


def provision(directory):
    if directory.exists():
        raise ValueError("Preserving existing tool directory")
    directory.mkdir(parents=True)
    archive = directory / f"vpk.{VPK_VERSION}.nupkg"
    with urllib.request.urlopen(VPK_URL, timeout=30) as source, archive.open("xb") as target:
        size = 0
        while block := source.read(1024 * 1024):
            size += len(block)
            if size > 200 * 2**20:
                raise ValueError("Tool archive exceeds200MiB")
            target.write(block)
    verify_tool_package(archive)
    run(["dotnet", "nuget", "verify", archive, "--all"], 180)
    destination = directory / "verified-package"
    destination.mkdir()
    with zipfile.ZipFile(archive) as package:
        for member in package.infolist():
            safe_member(member.filename)
            if (member.external_attr >> 16) & 0o170000 == 0o120000:
                raise ValueError("Tool archive link refused")
        package.extractall(destination)
    write_json(directory / "TOOL-RECEIPT.json", {"version": VPK_VERSION, "source": VPK_URL,
               "sha256": VPK_SHA256, "bytes": archive.stat().st_size,
               "NuGet_repository_signature": "passed", "system_tool_install": False})


def tool_command(directory):
    archive = directory / f"vpk.{VPK_VERSION}.nupkg"
    verify_tool_package(archive)
    receipt = json.loads((directory / "TOOL-RECEIPT.json").read_text(encoding="utf-8"))
    if receipt.get("NuGet_repository_signature") != "passed":
        raise ValueError("The private NuGet tool has not been signature verified")
    package = directory / "verified-package"
    # The executed DLL and native helpers must still equal the pinned archive.
    with zipfile.ZipFile(archive) as source:
        for info in source.infolist():
            if info.is_dir():
                continue
            path = package.joinpath(*safe_member(info.filename).parts)
            if path.is_symlink() or path.stat().st_size != info.file_size or sha256(path) != hashlib.sha256(source.read(info)).hexdigest():
                raise ValueError("Extracted vpk tool bytes changed")
    runtimes = run(["dotnet", "--list-runtimes"], 15)
    supported = [v for v in (10, 9, 8) if f"Microsoft.NETCore.App {v}." in runtimes]
    if not supported:
        raise ValueError("Builder needs an installed.NET8/9/10 SDK/runtime")
    dll = package / f"tools/net{supported[0]}.0/any/vpk.dll"
    command = ["dotnet", str(dll)]
    if f"Velopack CLI {VPK_VERSION}" not in run([*command, "--skip-updates", "-H"], 15):
        raise ValueError("Unexpected vpk CLI version")
    return command


def verify_outputs(directory, rid, track, version):
    name = channel(rid, track)
    full = directory / package_name(version, name)
    feed = directory / f"releases.{name}.json"
    if feed.stat().st_size > 2 * 2**20:
        raise ValueError("Feed exceeds2MiB")
    assets = json.loads(feed.read_text(encoding="utf-8")).get("Assets")
    if not isinstance(assets, list) or len(assets) != 1:
        raise ValueError("Expected exactly one full package in fresh feed")
    asset = assets[0]
    if (asset.get("PackageId") != APP_ID or asset.get("Type") != "Full"
            or asset.get("Version") != normalize_version(version)
            or asset.get("FileName") != full.name or asset.get("Size") != full.stat().st_size
            or asset.get("SHA256", "").lower() != sha256(full)):
        raise ValueError("Feed identity/size/digest does not match full package")
    with zipfile.ZipFile(full) as package:
        if package.testzip() is not None:
            raise ValueError("Full package CRC failed")
        for member in package.namelist():
            safe_member(member)
            reject_weight(member)
        xml = ET.fromstring(package.read(f"{APP_ID}.nuspec"))
        fields = {v.tag.split("}")[-1]: v.text for v in xml.iter()}
        os_name, arch = PLATFORMS[rid]
        for key, value in {"id": APP_ID, "version": normalize_version(version), "channel": name,
                           "os": os_name, "rid": rid, "machineArchitecture": arch}.items():
            if fields.get(key) != value:
                raise ValueError("Embedded package platform identity differs: " + key)
    return full, feed, asset


def restore_velopack_links(app):
    """Velopack full nupkgs use .__symlink records, unlike portable ZIPs."""
    for placeholder in sorted(app.rglob("*.__symlink")):
        if placeholder.stat().st_size > 4096:
            raise ValueError("Oversized Velopack symlink")
        # Match pinned Velopack bundle.rs extraction: its packer appends '/'
        # to directory-link records, and the native updater strips it again.
        target = placeholder.read_text(encoding="utf-8").rstrip("/")
        destination = placeholder.with_name(placeholder.name[:-len(".__symlink")])
        if (not target or "\x00" in target or Path(target).is_absolute()
                or not (destination.parent / target).resolve().is_relative_to(app.resolve())
                or destination.exists() or destination.is_symlink()):
            raise ValueError("Unsafe Velopack symlink")
        placeholder.unlink()
        destination.symlink_to(target)


def verify_mac_bundle(app, unsigned_test, helper_before):
    audit_payload(app)
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    minimum = tuple(int(v) for v in info.get("LSMinimumSystemVersion", "0").split("."))
    if info.get("CFBundleIdentifier") != BUNDLE_ID or (minimum + (0, 0))[:2] < (26, 0):
        raise ValueError("Packaged Mac identity/minimum OS changed")
    if helper_before is not None and audit_payload(app / "Contents/Helpers") != helper_before:
        raise ValueError("Velopack changed pre-signed helper bytes/attestations")
    run(["codesign", "--verify", "--strict", "--deep", app])
    if not unsigned_test:
        run(["codesign", "--verify", "--strict", "--deep", "--check-notarization", app])
        run(["xcrun", "stapler", "validate", app])
        if run(["spctl", "--status"], 15).strip() != "assessments enabled":
            raise ValueError("Gatekeeper must remain enabled during release qualification")
        run(["spctl", "--assess", "--type", "execute", "--ignore-cache", "--no-cache", app])


def verify_packaged_trust(directory, full, rid, unsigned_test, helper_before=None):
    with tempfile.TemporaryDirectory(prefix="aetherflow-update-verify-") as tmp:
        tmp = Path(tmp)
        if rid == "osx-arm64":
            run(["ditto", "-x", "-k", full, tmp / "full"])
            app = tmp / "full/lib/app"
            app.rename(tmp / "Full.app")
            app = tmp / "Full.app"
            restore_velopack_links(app)
            verify_mac_bundle(app, unsigned_test, helper_before)
            portable = next(directory.glob("*-Portable.zip"))
            run(["ditto", "-x", "-k", portable, tmp / "portable"])
            candidates = list((tmp / "portable").glob("*.app"))
            if len(candidates) != 1:
                raise ValueError("Expected exactly one portable Mac app")
            verify_mac_bundle(candidates[0], unsigned_test, helper_before)
            for installer in directory.glob("*.pkg"):
                if not unsigned_test:
                    run(["pkgutil", "--check-signature", installer])
                    run(["xcrun", "stapler", "validate", installer])
                    run(["spctl", "--assess", "--type", "install", installer])
        elif not unsigned_test:
            with zipfile.ZipFile(full) as package:
                package.extractall(tmp)
            paths = list(tmp.rglob("*.exe")) + list(tmp.rglob("*.dll")) + list(directory.glob("*-Setup.exe"))
            if not paths:
                raise ValueError("Windows package contains no native executables")
            literals = ",".join("'" + str(p).replace("'", "''") + "'" for p in paths)
            script = ("$ErrorActionPreference='Stop'; foreach($p in @(" + literals
                      + ")) { if((Get-AuthenticodeSignature -LiteralPath $p).Status -ne 'Valid')"
                      + " { throw 'Invalid Windows application/installer signature' } }")
            run(["powershell", "-NoProfile", "-NonInteractive", "-Command", script])


def build(args):
    rid, track = args.platform, args.track
    name = channel(rid, track)
    version = normalize_version(args.version)
    unsigned_preview = getattr(args, "allow_unsigned_preview", False)
    if unsigned_preview and (rid != "win-x64" or track != "preview"):
        raise ValueError("Unsigned preview permission is limited to Windows preview")
    args.input = args.input.resolve(strict=True)
    args.output = args.output.absolute()
    args.tool = args.tool.resolve(strict=True)
    if (rid == "win-x64" and sys.platform != "win32") or (rid == "osx-arm64" and (sys.platform != "darwin" or platform.machine() != "arm64")):
        raise ValueError("Release packaging must run natively on its target OS/architecture")
    if args.output.exists():
        raise ValueError("Choose a new output directory")
    original = audit_payload(args.input)
    if rid == "osx-arm64":
        info = plistlib.loads((args.input / "Contents/Info.plist").read_bytes())
        if info.get("CFBundleIdentifier") != BUNDLE_ID or tuple(map(int, info.get("LSMinimumSystemVersion", "0").split("."))) < (26, 0):
            raise ValueError("Mac input must retain its stable bundle identity and macOS26.0 minimum")
        if not args.allow_unsigned_test:
            if not args.mac_identity or not args.notary_profile:
                raise ValueError("Mac release requires Developer ID identity and notary profile")
            run(["codesign", "--verify", "--strict", "--deep", args.input])
    elif not args.allow_unsigned_test and not unsigned_preview and not args.windows_sign_script:
        raise ValueError("Unsigned Windows output requires explicit preview or test mode")
    args.output.mkdir(parents=True)
    staging = args.output / "input" / args.input.name
    staging.parent.mkdir()
    shutil.copytree(args.input, staging, symlinks=True)
    output = args.output / "Releases"
    cmd = [*tool_command(args.tool), "--skip-updates", "--yes", "--legacyConsole", "pack",
           "--packId", APP_ID, "--packTitle", PRODUCT, "--packVersion", version,
           "--packDir", str(staging), "--mainExe", args.main_exe, "--runtime", rid,
           "--channel", name, "--outputDir", str(output), "--delta", "None"]
    if rid == "osx-arm64":
        cmd += ["--bundleId", BUNDLE_ID, "--signDisableDeep"]
        if args.mac_identity:
            cmd += ["--signAppIdentity", args.mac_identity]
            entitlement_text = run(["codesign", "-d", "--entitlements", ":-", "--xml", args.input])
            start = entitlement_text.find("<?xml")
            entitlements = plistlib.loads(entitlement_text[start:].encode()) if start >= 0 else {}
            entitlement_file = args.output / "main.entitlements"
            entitlement_file.write_bytes(plistlib.dumps(entitlements))
            cmd += ["--signEntitlements", str(entitlement_file)]
        elif args.allow_unsigned_test:
            # VPK injects UpdateMac and sq.version after staging. Re-seal the
            # disposable fixture so strict verification covers those additions.
            cmd += ["--signAppIdentity", "-"]
        if args.notary_profile:
            cmd += ["--notaryProfile", args.notary_profile]
        if args.mac_installer_identity:
            cmd += ["--signInstallIdentity", args.mac_installer_identity]
        else:
            cmd += ["--noInst"]
    elif args.windows_sign_script:
        script = args.windows_sign_script.resolve(strict=True)
        if '"' in str(script):
            raise ValueError("Signing wrapper path contains a quote")
        cmd += ["--signTemplate", f'powershell -NoProfile -File "{script}" {{{{file}}}}']
    text = run(cmd, 2400)
    (args.output / "vpk-pack.log").write_text(text, encoding="utf-8")
    full, feed, _ = verify_outputs(output, rid, track, version)
    helpers = args.input / "Contents/Helpers"
    helper_before = audit_payload(helpers) if rid == "osx-arm64" and helpers.exists() else None
    verify_packaged_trust(output, full, rid, args.allow_unsigned_test or unsigned_preview, helper_before)
    if audit_payload(args.input) != original:
        raise ValueError("Input app changed during packaging")
    receipt = {"format": "aetherflow.update-package.v1", "app_id": APP_ID, "version": version,
               "display_version": args.version, "platform": rid, "track": track, "channel": name,
               "feed_base": feed_base(track), "feed": feed.name, "full_package": full.name,
               "full_package_sha256": sha256(full), "full_package_bytes": full.stat().st_size,
               "models_included": False, "testing_only": args.allow_unsigned_test,
               "unsigned_preview": unsigned_preview,
               "sdk_bootstrap_check_skipped": False, "native_update_acceptance": "required before mirroring",
               "fresh_archive_trust": "unsigned Windows preview; Authenticode not established" if unsigned_preview else "testing signatures only" if args.allow_unsigned_test else "passed",
               "vpk_version": VPK_VERSION, "vpk_nuget_sha256": VPK_SHA256,
               "windows_install_root": "%LOCALAPPDATA%/AetherFlowStudio",
               "models_root": "%LOCALAPPDATA%/AetherFlow/Models" if rid == "win-x64" else "~/Library/Application Support/AetherFlow/Models"}
    write_json(output / "APP-UPDATE-MANIFEST.json", receipt)
    return receipt


def mirror(args):
    directory = args.packages.resolve(strict=True)
    manifest = json.loads((directory / "APP-UPDATE-MANIFEST.json").read_text(encoding="utf-8"))
    if manifest["testing_only"] or manifest["models_included"] or manifest["sdk_bootstrap_check_skipped"]:
        raise ValueError("Testing/legacy/unverified packages cannot enter a production update feed")
    if manifest.get("unsigned_preview") and (manifest["platform"] != "win-x64" or manifest["track"] != "preview"):
        raise ValueError("Unsigned packages cannot enter a stable or Mac feed")
    full, feed, _ = verify_outputs(directory, manifest["platform"], manifest["track"], manifest["version"])
    acceptance = json.loads(args.acceptance.read_text(encoding="utf-8"))
    if any(acceptance.get(key) != value for key, value in {
        "status": "passed", "full_package_sha256": sha256(full), "channel": manifest["channel"],
        "version": manifest["version"], "native_two_version_update": True,
        "models_preserved": True, "preferences_preserved": True, "uninstall_preserved_models": True,
    }.items()):
        raise ValueError("Native update/preservation acceptance is missing or belongs to different bytes")
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?", args.canonical_tag):
        raise ValueError("Canonical version release tag is invalid")
    canonical = json.loads(run(["gh", "release", "view", args.canonical_tag, "--repo", REPOSITORY,
                                "--json", "isDraft,isPrerelease,assets"], 60))
    if canonical["isDraft"] or canonical["isPrerelease"] != (manifest["track"] == "preview"):
        raise ValueError("Canonical version release must already be eligible and published")
    asset = next((a for a in canonical["assets"] if a["name"] == full.name), None)
    if not asset or asset.get("digest") != "sha256:" + sha256(full):
        raise ValueError("Canonical published full package differs or is missing")
    tag = "updates-" + manifest["track"]
    remote = json.loads(run(["gh", "release", "view", tag, "--repo", REPOSITORY, "--json", "isDraft,assets"], 60))
    if remote["isDraft"]:
        raise ValueError("Official channel release must exist and be public/nonlatest")
    existing = {a["name"]: a for a in remote["assets"]}
    prior = existing.get(full.name)
    if prior:
        if prior.get("digest") != "sha256:" + sha256(full):
            raise ValueError("Refusing to overwrite immutable versioned package")
    else:
        run(["gh", "release", "upload", tag, full, "--repo", REPOSITORY], 900)
    uploaded = json.loads(run(["gh", "release", "view", tag, "--repo", REPOSITORY, "--json", "assets"], 60))
    observed_package = next((a for a in uploaded["assets"] if a["name"] == full.name), None)
    if not observed_package or observed_package.get("digest") != "sha256:" + sha256(full) or observed_package["size"] != full.stat().st_size:
        raise ValueError("New mirrored package must be verified before replacing the feed")
    if feed.name in existing:
        with tempfile.TemporaryDirectory(prefix="aetherflow-feed-review-") as tmp:
            if existing[feed.name]["size"] > 2 * 2**20:
                raise ValueError("Existing feed exceeds size bound")
            run(["gh", "release", "download", tag, "--pattern", feed.name, "--dir", tmp,
                 "--repo", REPOSITORY], 60)
            old = json.loads((Path(tmp) / feed.name).read_text(encoding="utf-8"))
            for item in old.get("Assets", []):
                if item.get("PackageId") != APP_ID or item.get("FileName") != package_name(item["Version"], manifest["channel"]):
                    raise ValueError("Existing feed has foreign identity/channel")
                if tuple(map(int, normalize_version(item["Version"]).split("."))) > tuple(map(int, manifest["version"].split("."))):
                    raise ValueError("Refusing update feed rollback")
    # Only this OS/architecture/track feed is overwritten, AFTER its immutable
    # versioned package exists. Never use a wildcard or gh's bulk upload helper.
    run(["gh", "release", "upload", tag, feed, "--clobber", "--repo", REPOSITORY], 120)
    after = json.loads(run(["gh", "release", "view", tag, "--repo", REPOSITORY, "--json", "assets"], 60))
    now = {a["name"]: a for a in after["assets"]}
    for name, item in existing.items():
        if name != feed.name and now.get(name, {}).get("digest") != item.get("digest"):
            raise ValueError("An unrelated channel asset changed")
    if now[feed.name].get("digest") != "sha256:" + sha256(feed) or now[full.name].get("digest") != "sha256:" + sha256(full):
        raise ValueError("Mirrored public asset digest differs")
    return {"status": "mirrored", "feed_base": feed_base(manifest["track"]), "channel": manifest["channel"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="operation", required=True)
    p = sub.add_parser("provision"); p.add_argument("--output", type=Path, required=True)
    p = sub.add_parser("pack")
    for name in ("input", "output", "tool"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--platform", choices=PLATFORMS, required=True)
    p.add_argument("--track", choices=("preview", "stable"), required=True)
    p.add_argument("--version", required=True)
    p.add_argument("--main-exe", required=True)
    p.add_argument("--allow-unsigned-test", action="store_true")
    p.add_argument("--allow-unsigned-preview", action="store_true")
    p.add_argument("--mac-identity"); p.add_argument("--mac-installer-identity")
    p.add_argument("--notary-profile"); p.add_argument("--windows-sign-script", type=Path)
    p = sub.add_parser("mirror")
    p.add_argument("--packages", type=Path, required=True)
    p.add_argument("--acceptance", type=Path, required=True)
    p.add_argument("--canonical-tag", required=True)
    args = parser.parse_args()
    result = provision(args.output.absolute()) if args.operation == "provision" else build(args) if args.operation == "pack" else mirror(args)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
