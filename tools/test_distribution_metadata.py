"""Metadata-only checks for the local installer fixture; never installs a package."""
from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import plistlib
import tempfile
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET
from package_effect_plugin_update import (
    apply_sparkle_info,
    sparkle_configuration,
    validate_sparkle_policy,
    verify_sparkle_binary_config,
    validate_roto_bundle_metadata,
    verify_roto_helper_bundle,
)

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "installer_pipeline_fixture", ROOT / "tools/package_installer_pipeline_test.py"
)
assert SPEC and SPEC.loader
installer = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(installer)


class DistributionMetadataTests(unittest.TestCase):
    def test_roto_bundle_metadata_matches_broker_v3_contract(self) -> None:
        model = {"sha256": "b" * 64}
        valid = {
            "bundle_identifier": "org.aetherflow.RotoSandbox",
            "strict_mode": "mps-only-stdio-broker-v3",
            "model_sha256": "b" * 64,
        }
        validate_roto_bundle_metadata(valid, model)
        validate_roto_bundle_metadata(
            {**valid, "model_included": False, "external_model_transport": "stdio-checkpoint-v1"}, model
        )
        with self.assertRaisesRegex(SystemExit, "does not match the broker policy"):
            validate_roto_bundle_metadata({**valid, "model_included": False}, model)
        for changed in (
            {**valid, "strict_mode": "mps-only-stdio-broker-v1"},
            {**valid, "strict_mode": "mps-only-stdio-broker-v2"},
            {**valid, "strict_mode": "other"},
            {key: value for key, value in valid.items() if key != "strict_mode"},
            {key: value for key, value in valid.items() if key != "bundle_identifier"},
            {key: value for key, value in valid.items() if key != "model_sha256"},
        ):
            with self.subTest(metadata=changed), self.assertRaisesRegex(
                SystemExit, "does not match the broker policy"
            ):
                validate_roto_bundle_metadata(changed, model)

    def test_roto_helper_manifest_cannot_embed_its_executable_self_hash(self) -> None:
        with tempfile.TemporaryDirectory(prefix="aetherflow-roto-metadata-") as tmp:
            app = Path(tmp) / "AetherFlowRotoSandbox.app"
            contents = app / "Contents"
            (contents / "Resources").mkdir(parents=True)
            (contents / "MacOS").mkdir()
            (contents / "Info.plist").write_bytes(
                plistlib.dumps({"CFBundleIdentifier": "org.aetherflow.RotoSandbox"})
            )
            (contents / "Resources/roto-sandbox-bundle.json").write_text(
                json.dumps({"helper_sha256": "a" * 64})
            )
            (contents / "Resources/roto-model/model-manifest.json").parent.mkdir()
            (contents / "Resources/roto-model/model-manifest.json").write_text("{}")
            with self.assertRaisesRegex(SystemExit, "must not embed its own executable hash"):
                verify_roto_helper_bundle(app)

    def test_sparkle_configuration_is_all_or_none_and_never_enables_auto_install(self) -> None:
        with tempfile.TemporaryDirectory(prefix="aetherflow-sparkle-policy-") as tmp:
            executable = Path(tmp) / "studio"
            executable.write_bytes(b"test")
            with patch("package_effect_plugin_update.linked_sparkle", return_value=(False, "")):
                self.assertIsNone(sparkle_configuration({}, executable))
            # The no-config path is tested by the build integration; here the
            # configured policy must reject partial values before touching paths.
            with self.assertRaisesRegex(SystemExit, "requires framework directory"):
                sparkle_configuration(
                    {"AETHERFLOW_SPARKLE_FEED_URL": "https://updates.example.test/appcast.xml"},
                    executable,
                )
            with patch(
                "package_effect_plugin_update.linked_sparkle",
                return_value=(True, "Sparkle.framework/Versions/B/Sparkle"),
            ):
                with self.assertRaisesRegex(SystemExit, "links Sparkle but packaging configuration is absent"):
                    sparkle_configuration({}, executable)
        valid_key = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
        validate_sparkle_policy("https://updates.example.test/appcast.xml", valid_key)
        for feed in (
            "http://updates.example.test/appcast.xml",
            "https://user@updates.example.test/appcast.xml",
            "https://:8443/appcast.xml",
            "https://updates.example.test:65536/appcast.xml",
            "https://updates.example.test/é",
        ):
            with self.assertRaises(SystemExit):
                validate_sparkle_policy(feed, valid_key)
        with self.assertRaises(SystemExit):
            validate_sparkle_policy("https://updates.example.test/appcast.xml", "short")
        feed = "https://updates.example.test/appcast.xml"
        with self.assertRaisesRegex(SystemExit, "missing its relocatable framework linkage"):
            verify_sparkle_binary_config(feed, valid_key, "", f"{feed} {valid_key}")
        linked = "@rpath/Sparkle.framework/Versions/B/Sparkle"
        with self.assertRaisesRegex(SystemExit, "differ from the values compiled"):
            verify_sparkle_binary_config(feed, valid_key, linked, "different feed and key")
        verify_sparkle_binary_config(feed, valid_key, linked, f"{feed} {valid_key}")

    def test_sparkle_plist_policy_has_no_auto_install_and_removes_stale_config(self) -> None:
        configured = {"feed_url": "https://updates.example.test/appcast.xml", "public_key": "A" * 43 + "="}
        info = {"SUAutomaticallyUpdate": True, "SUFeedURL": "https://old.invalid/"}
        apply_sparkle_info(info, configured)
        self.assertEqual(info["SUFeedURL"], configured["feed_url"])
        self.assertEqual(info["SUPublicEDKey"], configured["public_key"])
        self.assertIs(info["SUEnableAutomaticChecks"], True)
        self.assertIs(info["SUAutomaticallyUpdate"], False)
        self.assertIs(info["SUAllowsAutomaticUpdates"], False)
        apply_sparkle_info(info, None)
        self.assertFalse(any(key.startswith("SU") for key in info))

    def test_common_version_source_and_explicit_test_override(self) -> None:
        self.assertEqual(installer.APP_VERSION, (ROOT / "APP_VERSION").read_text().strip())
        self.assertEqual(installer.installer_test_version({}), installer.APP_VERSION)
        self.assertEqual(
            installer.installer_test_version({installer.TEST_VERSION_ENV: "1.02.23"}),
            "1.02.23",
        )
        with self.assertRaises(ValueError):
            installer.installer_test_version({installer.TEST_VERSION_ENV: "vnext"})

    def test_bundle_and_installer_metadata_use_the_same_version_and_layout(self) -> None:
        with tempfile.TemporaryDirectory(prefix="aetherflow-metadata-") as tmp:
            bundle = Path(tmp) / "AetherFlow Installer Test.app"
            (bundle / "Contents/Resources/Effects").mkdir(parents=True)
            (bundle / "Contents/MacOS").mkdir()
            (bundle / "Contents/Info.plist").write_bytes(
                plistlib.dumps({"CFBundleShortVersionString": "1.02.23"})
            )
            for folder in installer.PACKAGES:
                package = bundle / "Contents/Resources/Effects" / folder
                package.mkdir()
                (package / "aetherflow-effect.json").write_text(
                    json.dumps({"id": f"test.{folder}"})
                )

            ids = installer.validate_bundle(bundle, "1.02.23")
            manifest = installer.build_pipeline_manifest(
                "1.02.23", bundle, Path(tmp) / "test.pkg", None, ids, {"status": "pass"}
            )
            self.assertEqual(manifest["version"], "1.02.23")
            self.assertEqual(manifest["bundled_plugin_count"], len(installer.PACKAGES))
            self.assertFalse(manifest["installation_performed"])
            self.assertEqual(
                manifest["first_run_defaults"]["third_party_packages"],
                "disabled until explicitly enabled",
            )
            preservation = manifest["upgrade_preservation"]
            self.assertIn("fixture-tested", preservation["existing_package_directories"])
            self.assertIn("fixture-tested", preservation["enabled_plugin_preferences"])
            self.assertEqual(
                preservation["live_installed_upgrade"],
                "not tested by this package fixture",
            )

            package_info = Path(tmp) / "PackageInfo"
            package_root = ET.Element(
                "pkg-info",
                {
                    "version": "1.02.23",
                    "identifier": "org.aetherflow.test",
                    "install-location": "/Applications",
                },
            )
            ET.SubElement(
                package_root,
                "bundle",
                {
                    "path": "./AetherFlow Installer Test.app",
                    "id": "org.aetherflow.test",
                },
            )
            relocation = ET.SubElement(package_root, "relocate")
            ET.SubElement(relocation, "bundle", {"id": "org.aetherflow.test"})
            package_info.write_bytes(ET.tostring(package_root))
            with self.assertRaises(ValueError):
                installer.verify_package_info(
                    package_info,
                    "1.02.23",
                    "org.aetherflow.test",
                    "AetherFlow Installer Test.app",
                )
            package_root = ET.parse(package_info).getroot()
            package_root.remove(package_root.find("./relocate"))
            package_info.write_bytes(ET.tostring(package_root))
            installer.verify_package_info(
                package_info,
                "1.02.23",
                "org.aetherflow.test",
                "AetherFlow Installer Test.app",
            )
            component_plist = Path(tmp) / "components.plist"
            component_plist.write_bytes(
                plistlib.dumps(
                    [{"RootRelativeBundlePath": "AetherFlow Installer Test.app", "BundleIsRelocatable": True}]
                )
            )
            installer.disable_bundle_relocation(component_plist, "AetherFlow Installer Test.app")
            self.assertFalse(plistlib.loads(component_plist.read_bytes())[0]["BundleIsRelocatable"])
            with self.assertRaises(ValueError):
                installer.verify_package_info(
                    package_info,
                    "1.02.22",
                    "org.aetherflow.test",
                    "AetherFlow Installer Test.app",
                )

            with self.assertRaises(ValueError):
                installer.validate_bundle(bundle, "1.02.22")
            (bundle / "Contents/Resources/Effects" / installer.PACKAGES[0] / "aetherflow-effect.json").unlink()
            with self.assertRaises(ValueError):
                installer.validate_bundle(bundle, "1.02.23")


if __name__ == "__main__":
    unittest.main()
