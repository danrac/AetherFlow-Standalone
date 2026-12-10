#!/usr/bin/env python3
"""Build a side-by-side local DMG/PKG to exercise the macOS install path."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

from package_effect_plugin_update import (
    PACKAGES,
    verify_camera_helper_bundle,
    verify_roto_helper_bundle,
)

ROOT = Path(__file__).resolve().parents[1]
OUT = Path(os.environ.get("AETHERFLOW_INSTALLER_OUT", ROOT / "out/prototype")).resolve()
APP_VERSION = (ROOT / "APP_VERSION").read_text().strip()
TEST_VERSION_ENV = "AETHERFLOW_INSTALLER_TEST_VERSION"


def valid_version(value: str) -> bool:
    parts = value.split(".")
    return len(parts) in (2, 3) and all(part.isascii() and part.isdigit() for part in parts)


def installer_test_version(environ: dict[str, str] | None = None) -> str:
    selected = (environ if environ is not None else os.environ).get(TEST_VERSION_ENV, APP_VERSION).strip()
    if not valid_version(selected):
        raise ValueError(f"{TEST_VERSION_ENV} must be a numeric dotted version")
    return selected


BASE = OUT / f"AetherFlow External Effects {APP_VERSION} Sandboxed Test.app"
# The optional environment override is only for side-by-side installer tests.
VERSION = installer_test_version()
APP_NAME = f"AetherFlow Installer Test {VERSION}.app"
APP = OUT / APP_NAME
PKG = OUT / f"AetherFlow Installer Test {VERSION}.pkg"
DMG = OUT / f"AetherFlow Installer Test {VERSION}.dmg"
def validate_bundle(bundle: Path, expected_version: str) -> list[str]:
    info_path = bundle / "Contents/Info.plist"
    try:
        info = plistlib.loads(info_path.read_bytes())
    except (OSError, plistlib.InvalidFileException) as error:
        raise ValueError(f"Invalid application Info.plist: {info_path}") from error
    if info.get("CFBundleShortVersionString") != expected_version:
        raise ValueError(
            f"Expected app version {expected_version}, got {info.get('CFBundleShortVersionString')!r}"
        )

    effects = bundle / "Contents/Resources/Effects"
    manifests = sorted(effects.glob("*/aetherflow-effect.json"))
    package_directories = sorted(path.name for path in effects.iterdir() if path.is_dir()) if effects.is_dir() else []
    if len(manifests) != len(PACKAGES) or package_directories != sorted(PACKAGES):
        raise ValueError("Bundled plug-in directory/manifest layout does not match the installer fixture")
    try:
        ids = [json.loads(path.read_text()).get("id") for path in manifests]
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError("Invalid bundled plug-in manifest") from error
    if any(not isinstance(plugin_id, str) or not plugin_id for plugin_id in ids) or len(set(ids)) != len(PACKAGES):
        raise ValueError("Bundled plug-in manifests have missing or duplicate IDs")
    return sorted(ids)


def verify_package_info(
    package_info: Path,
    expected_version: str,
    expected_package_identifier: str,
    expected_bundle_name: str,
    expected_bundle_identifier: str | None = None,
) -> None:
    try:
        root = ET.parse(package_info).getroot()
    except (OSError, ET.ParseError) as error:
        raise ValueError("Invalid expanded installer PackageInfo") from error
    if root.tag != "pkg-info" or root.attrib.get("version") != expected_version:
        raise ValueError("Installer PackageInfo version does not match the app bundle")
    if root.attrib.get("identifier") != expected_package_identifier:
        raise ValueError("Installer PackageInfo identifier does not match the test bundle")
    if root.attrib.get("install-location") != "/Applications":
        raise ValueError("Installer PackageInfo does not target /Applications")
    expected_path = "./" + expected_bundle_name
    bundle_identifier = expected_bundle_identifier or expected_package_identifier
    matching = [
        bundle for bundle in root.findall("./bundle")
        if bundle.attrib.get("id") == bundle_identifier
    ]
    if not any(bundle.attrib.get("path") == expected_path for bundle in matching):
        raise ValueError("Installer PackageInfo does not contain the expected root-relative app bundle")
    if root.find(f"./relocate/bundle[@id='{bundle_identifier}']") is not None:
        raise ValueError("Installer PackageInfo would relocate the app away from /Applications")


def disable_bundle_relocation(component_plist: Path, bundle_name: str) -> None:
    try:
        components = plistlib.loads(component_plist.read_bytes())
    except (OSError, plistlib.InvalidFileException) as error:
        raise ValueError("Invalid installer component property list") from error
    matching = [
        item for item in components
        if item.get("RootRelativeBundlePath") == bundle_name
    ]
    if len(matching) != 1:
        raise ValueError(f"Expected one installer component for {bundle_name}")
    matching[0]["BundleIsRelocatable"] = False
    component_plist.write_bytes(plistlib.dumps(components))


def build_pipeline_manifest(
    version: str,
    app: Path,
    package: Path,
    disk_image: Path | None,
    plugin_ids: list[str],
    validation: dict,
) -> dict:
    return {
        "version": version,
        "scope": "local installer UX test; not a release",
        "application": str(app),
        "package": str(package),
        "disk_image": str(disk_image) if disk_image else None,
        "install_location": "/Applications",
        "bundled_plugin_count": len(plugin_ids),
        "plugin_ids": plugin_ids,
        "first_run_plugin_install": "~/Library/Application Support/AetherFlow/Effects",
        "first_run_enabled_state": "exact-match bundled packages enabled once on first launch",
        "first_run_defaults": {
            "bundled_packages": "enable exact-match AetherFlow packages once",
            "third_party_packages": "disabled until explicitly enabled",
        },
        "upgrade_preservation": {
            "existing_package_directories": (
                "fixture-tested: ledger-owned or exact known historical bundled copies are upgraded; "
                "edited and unknown packages are preserved as conflicts; explicit restore backs up the prior copy"
            ),
            "enabled_plugin_preferences": (
                "fixture-tested: first-run defaults enable the shipped set once; later package sync does not "
                "change saved enabled IDs"
            ),
            "live_installed_upgrade": "not tested by this package fixture",
        },
        "installation_performed": False,
        "signature": "ad-hoc; not Developer ID signed or notarized",
        "validation": validation,
    }


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def verify_entitlements(path: Path, expected: dict[str, bool]) -> None:
    result = subprocess.run(
        ["/usr/bin/codesign", "--display", "--entitlements", ":-", str(path)],
        check=True,
        capture_output=True,
    )
    actual = plistlib.loads(result.stdout) if result.stdout else {}
    if actual != expected:
        raise ValueError(f"Unexpected sandbox entitlements for {path}: {actual!r}")


def verify_frame_sandbox_helper(app: Path) -> None:
    helper = app / "Contents/Helpers/AetherFlowPluginSandbox.app"
    helper_binary = helper / "Contents/MacOS/afs-plugin-sandbox"
    python_app = (
        helper
        / "Contents/Frameworks/Python.framework/Versions/3.14/Resources/Python.app"
    )
    python = python_app / "Contents/MacOS/Python"
    for signed_code in (helper, helper_binary, python_app, python):
        subprocess.run(
            ["/usr/bin/codesign", "--verify", "--strict", str(signed_code)],
            check=True,
        )
    sandbox = {"com.apple.security.app-sandbox": True}
    inherited = {
        "com.apple.security.app-sandbox": True,
        "com.apple.security.inherit": True,
    }
    verify_entitlements(helper, sandbox)
    verify_entitlements(helper_binary, sandbox)
    verify_entitlements(python_app, inherited)
    verify_entitlements(python, inherited)


def verify_roto_sandbox_helper_if_present(app: Path) -> dict | None:
    helper = app / "Contents/Helpers/AetherFlowRotoSandbox.app"
    if not helper.exists():
        return None
    return verify_roto_helper_bundle(helper)


def verify_camera_sandbox_helper_if_present(app: Path) -> dict | None:
    helper = app / "Contents/Helpers/AetherFlowCameraSandbox.app"
    if not helper.exists():
        return None
    return verify_camera_helper_bundle(app)


def run(*args: str) -> None:
    subprocess.run(args, check=True)


def build_component_package(
    payload_root: Path,
    package_path: Path,
    component_plist: Path,
    version: str,
    package_identifier: str,
    bundle_name: str,
) -> None:
    """Build the nonrelocatable /Applications component used by the pipeline."""
    run("/usr/bin/pkgbuild", "--analyze", "--root", str(payload_root), str(component_plist))
    disable_bundle_relocation(component_plist, bundle_name)
    run(
        "/usr/bin/pkgbuild", "--root", str(payload_root),
        "--install-location", "/Applications",
        "--component-plist", str(component_plist),
        "--identifier", package_identifier,
        "--version", version, str(package_path),
    )


def verify_expanded_payload(expanded_path: Path, bundle_name: str) -> Path:
    """Require the component payload to contain only the expected root app."""
    apps = list(expanded_path.rglob(bundle_name))
    if len(apps) != 1:
        raise ValueError("Installer payload must contain exactly one expected app bundle")
    app = apps[0]
    payload_root = app.parent
    if payload_root.name != "Payload" or {child.name for child in payload_root.iterdir()} != {bundle_name}:
        raise ValueError("Installer payload contains files outside the expected app bundle")
    return app


def expand_component_package(package_path: Path, expanded_path: Path, bundle_name: str) -> Path:
    """Expand and return the app from the package payload used by verification."""
    run("/usr/sbin/pkgutil", "--expand-full", str(package_path), str(expanded_path))
    return verify_expanded_payload(expanded_path, bundle_name)


def main() -> None:
    if sys.platform != "darwin":
        raise SystemExit("The macOS installer pipeline requires macOS")
    report = json.loads((ROOT / "out/validation-report.json").read_text())
    if report.get("status") != "pass":
        raise SystemExit("Run tools/validate.py successfully before packaging")
    if not BASE.is_dir():
        raise SystemExit(f"Missing validated source bundle: {BASE}")
    for path in (APP, PKG, DMG):
        if path.exists():
            raise SystemExit(f"Preserving existing output: {path}")

    try:
        found = validate_bundle(BASE, APP_VERSION)
    except ValueError as error:
        raise SystemExit(str(error)) from error

    subprocess.run(["/bin/cp", "-cRP", str(BASE), str(APP)], check=True)
    try:
        for executable in ("aetherflow-studio", "afs-bridge", "afs-movie"):
            destination = APP / "Contents/MacOS" / executable
            staged = destination.with_suffix(".new")
            shutil.copy2(ROOT / "target/release" / executable, staged)
            staged.replace(destination)

        info = APP / "Contents/Info.plist"
        plist = plistlib.loads(info.read_bytes())
        suffix = VERSION.replace(".", "")
        plist.update(
            CFBundleIdentifier=f"org.aetherflow.studio.installertest{suffix}",
            CFBundleName=f"AetherFlow Installer Test {VERSION}",
            CFBundleDisplayName=f"AetherFlow Installer Test {VERSION}",
            CFBundleShortVersionString=VERSION,
            CFBundleVersion=suffix,
        )
        info.write_bytes(plistlib.dumps(plist))
        staged_ids = validate_bundle(APP, VERSION)
        if staged_ids != found:
            raise SystemExit("Staged app bundle changed the bundled plug-in manifests")
        (APP / "Contents/PkgInfo").write_bytes(b"APPLAETH")
        # The frame sandbox helper and its Python child carry distinct sandbox
        # entitlements. Re-sign only the outer app after replacing its binaries;
        # --deep here would replace the nested entitlements with the host's.
        run("/usr/bin/codesign", "--force", "--sign", "-", str(APP))
        run("/usr/bin/codesign", "--verify", "--deep", "--strict", str(APP))
        verify_frame_sandbox_helper(APP)
        staged_roto_metadata = verify_roto_sandbox_helper_if_present(APP)
        staged_camera_metadata = verify_camera_sandbox_helper_if_present(APP)

        with tempfile.TemporaryDirectory(prefix="aetherflow-pkg-root-") as temporary:
            temp = Path(temporary)
            payload = temp / "root"
            payload.mkdir()
            shutil.copytree(APP, payload / APP_NAME, symlinks=True)
            component_plist = temp / "components.plist"
            package_identifier = f"org.aetherflow.studio.installertest{VERSION.replace('.', '')}"
            build_component_package(
                payload, PKG, component_plist, VERSION, package_identifier, APP_NAME
            )

            # Validate the actual package payload before making it available to install.
            expanded = temp / "expanded"
            try:
                packaged_app = expand_component_package(PKG, expanded, APP_NAME)
            except ValueError as error:
                raise SystemExit(str(error)) from error
            packaged_ids = validate_bundle(packaged_app, VERSION)
            if packaged_ids != found:
                raise SystemExit("Installer payload plug-in manifests differ from the staged bundle")
            verify_package_info(expanded / "PackageInfo", VERSION, package_identifier, APP_NAME)
            if sha256(packaged_app / "Contents/MacOS/aetherflow-studio") != sha256(APP / "Contents/MacOS/aetherflow-studio"):
                raise SystemExit("Installer payload executable does not match staged app")
            run("/usr/bin/codesign", "--verify", "--deep", "--strict", str(packaged_app))
            verify_frame_sandbox_helper(packaged_app)
            packaged_roto_metadata = verify_roto_sandbox_helper_if_present(packaged_app)
            if packaged_roto_metadata != staged_roto_metadata:
                raise SystemExit("Installer payload Roto helper differs from staged signed helper")
            packaged_camera_metadata = verify_camera_sandbox_helper_if_present(packaged_app)
            if packaged_camera_metadata != staged_camera_metadata:
                raise SystemExit("Installer payload Camera helper differs from staged signed helper")

        dmg_error = None
        try:
            with tempfile.TemporaryDirectory(prefix="aetherflow-dmg-root-") as temporary:
                image_root = Path(temporary)
                shutil.copy2(PKG, image_root / PKG.name)
                (image_root / "README.txt").write_text(
                    "AetherFlow local installer pipeline test\n\n"
                    "Double-click the PKG to install the test app in /Applications. "
                    "On first launch, AetherFlow copies its bundled plug-ins to the current user's "
                    "~/Library/Application Support/AetherFlow/Effects folder and enables the bundled set.\n\n"
                    "This is an ad-hoc signed local test build. It is not Developer ID signed or notarized.\n"
                )
                run(
                    "/usr/bin/hdiutil", "create", "-srcfolder", str(image_root),
                    "-volname", f"AetherFlow Installer Test {VERSION}",
                    "-format", "UDZO", "-ov", str(DMG),
                )
        except subprocess.CalledProcessError as error:
            dmg_error = f"hdiutil failed with exit code {error.returncode}"
            DMG.unlink(missing_ok=True)

        manifest = build_pipeline_manifest(VERSION, APP, PKG, DMG if DMG.exists() else None, found, report)
        manifest["roto_sandbox_helper"] = (
            {
                "status": "verified in staged app and expanded PKG payload",
                "bundle_identifier": staged_roto_metadata["bundle_identifier"],
                "helper_sha256": staged_roto_metadata["helper_sha256"],
                "worker_sha256": staged_roto_metadata["worker_sha256"],
                "model_sha256": staged_roto_metadata["model_sha256"],
            }
            if staged_roto_metadata else {"status": "not included"}
        )
        manifest["disk_image_error"] = dmg_error
        manifest["camera_sandbox_helper"] = (
            {
                "status": "verified in staged app and expanded PKG payload",
                "bundle_identifier": staged_camera_metadata["bundle_identifier"],
                "protocol": staged_camera_metadata["protocol"],
                "helper_sha256": staged_camera_metadata["helper_sha256"],
                "license_review": staged_camera_metadata.get("license_review", "pending"),
            }
            if staged_camera_metadata else {"status": "not included"}
        )
        manifest_path = OUT / f"installer-pipeline-{VERSION}-manifest.json"
        manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
        print(json.dumps({
            "app": str(APP), "pkg": str(PKG),
            "dmg": str(DMG) if DMG.exists() else None,
            "plugins": len(PACKAGES), "manifest": str(manifest_path),
        }, indent=2))
    except BaseException:
        shutil.rmtree(APP, ignore_errors=True)
        DMG.unlink(missing_ok=True)
        raise


if __name__ == "__main__":
    main()
