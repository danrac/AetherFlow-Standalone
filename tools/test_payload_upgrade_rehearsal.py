#!/usr/bin/env python3
"""Exercise stable-identity PKG payload layout without running Installer.

This is a filesystem rehearsal only. It does not test macOS Installer's live
replacement, authorization, failure recovery, or rollback behavior.
"""
from __future__ import annotations

import json
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest

from package_installer_pipeline_test import (
    build_component_package,
    expand_component_package,
    verify_package_info,
    verify_expanded_payload,
)


BUNDLE_NAME = "AetherFlow.app"
BUNDLE_ID = "org.aetherflow.studio"
PACKAGE_ID = "org.aetherflow.studio.installer"


def make_payload(root: Path, version: str, build: str, marker: bytes) -> Path:
    app = root / BUNDLE_NAME
    contents = app / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources/Effects/com.aetherflow.builtin.glow").mkdir(parents=True)
    (contents / "MacOS/aetherflow-studio").write_bytes(marker)
    (contents / "Resources/Effects/com.aetherflow.builtin.glow/aetherflow-effect.json").write_text(
        json.dumps({"id": "com.aetherflow.builtin.glow", "version": version}) + "\n"
    )
    (contents / "Info.plist").write_bytes(
        plistlib.dumps(
            {
                "CFBundleIdentifier": BUNDLE_ID,
                "CFBundleName": "AetherFlow",
                "CFBundlePackageType": "APPL",
                "CFBundleShortVersionString": version,
                "CFBundleVersion": build,
            }
        )
    )
    (contents / "PkgInfo").write_bytes(b"APPLAETH")
    return app


def build_and_expand_pkg(app_root: Path, out: Path, version: str, build: str) -> Path:
    pkg = out / f"AetherFlow-{version}.pkg"
    component = out / f"components-{version}.plist"
    build_component_package(app_root, pkg, component, version, PACKAGE_ID, BUNDLE_NAME)
    expanded = out / f"expanded-{version}"
    app = expand_component_package(pkg, expanded, BUNDLE_NAME)
    verify_package_info(
        expanded / "PackageInfo", version, PACKAGE_ID, BUNDLE_NAME,
        expected_bundle_identifier=BUNDLE_ID,
    )
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    if info.get("CFBundleIdentifier") != BUNDLE_ID or info.get("CFBundleVersion") != build:
        raise AssertionError("expanded app has unexpected identity or build version")
    if (expanded / "Scripts").exists():
        raise AssertionError("fixture PKG unexpectedly contains install scripts")
    return app


def tree_bytes(root: Path) -> dict[str, bytes]:
    return {
        path.relative_to(root).as_posix(): path.read_bytes()
        for path in sorted(root.rglob("*"))
        if path.is_file()
    }


@unittest.skipUnless(sys.platform == "darwin", "requires macOS pkgbuild and pkgutil")
class PayloadUpgradeRehearsal(unittest.TestCase):
    def test_stable_id_payload_replacement_leaves_user_support_bytes_untouched(self) -> None:
        with tempfile.TemporaryDirectory(prefix="aetherflow-payload-upgrade-") as temp:
            root = Path(temp)
            old_app_root = root / "v1-root"
            new_app_root = root / "v2-root"
            old_app_root.mkdir()
            new_app_root.mkdir()
            make_payload(old_app_root, "1.0", "100", b"old app executable")
            make_payload(new_app_root, "1.1", "101", b"new app executable")
            old_payload = build_and_expand_pkg(old_app_root, root, "1.0", "100")
            new_payload = build_and_expand_pkg(new_app_root, root, "1.1", "101")
            expanded_v2 = root / "expanded-1.1"
            unexpected = new_payload.parent / "extra-top-level-worker"
            unexpected.write_bytes(b"must not ship outside the app")
            with self.assertRaisesRegex(ValueError, "outside the expected app"):
                verify_expanded_payload(expanded_v2, BUNDLE_NAME)
            unexpected.unlink()

            install_root = root / "Applications"
            installed_app = install_root / BUNDLE_NAME
            install_root.mkdir()
            shutil.copytree(old_payload, installed_app)
            old_info = plistlib.loads((installed_app / "Contents/Info.plist").read_bytes())
            self.assertEqual(old_info["CFBundleIdentifier"], BUNDLE_ID)
            self.assertEqual(old_info["CFBundleVersion"], "100")

            support = root / "User/Library/Application Support/AetherFlow"
            effects = support / "Effects"
            custom_plugin = effects / "studio.custom.user-effect"
            custom_plugin.mkdir(parents=True)
            (custom_plugin / "worker.py").write_bytes(b"user-owned plugin bytes\n")
            (effects / ".aetherflow-bundled-effects.json").write_bytes(
                b'{"user-owned-ledger-fixture":true}\n'
            )
            preferences = support / "Preferences.json"
            preferences.write_bytes(
                b'{"enabled_effect_plugins":["studio.custom.user-effect"],'
                b'"skipped_update_version":"1.0","window_width":903}\n'
            )
            support_before = tree_bytes(support)

            # Mirror payload file replacement with a standard filesystem copy.
            # This deliberately does not invoke Installer or emulate rollback.
            shutil.copytree(new_payload, installed_app, dirs_exist_ok=True)

            new_info = plistlib.loads((installed_app / "Contents/Info.plist").read_bytes())
            self.assertEqual(new_info["CFBundleIdentifier"], BUNDLE_ID)
            self.assertEqual(new_info["CFBundleVersion"], "101")
            self.assertEqual(
                (installed_app / "Contents/MacOS/aetherflow-studio").read_bytes(),
                b"new app executable",
            )
            self.assertEqual(tree_bytes(support), support_before)
            self.assertEqual(tree_bytes(effects)["studio.custom.user-effect/worker.py"], b"user-owned plugin bytes\n")


if __name__ == "__main__":
    unittest.main()
