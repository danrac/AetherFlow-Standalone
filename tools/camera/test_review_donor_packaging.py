"""Lightweight donor packaging preflight tests (no native code executed)."""
from pathlib import Path
import json
import plistlib
import shutil
import tempfile
import unittest
from unittest.mock import patch

import package_sandbox_helper as package


class DonorTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.app = Path(self.tmp.name) / "Donor.app"
        self.root = self.app / "Contents/Resources"
        self.pin = Path(self.tmp.name) / "pin.json"
        runtime = self.root / "OpenMVG"
        for f in (runtime / "bin", runtime / "lib", runtime / "share/openMVG", self.root / "Licenses/OpenMVG"):
            f.mkdir(parents=True)
        for name in package.BINARIES:
            (runtime / "bin" / name).write_bytes(b"stage")
        (runtime / "lib/libfoo.dylib").write_bytes(b"library")
        (runtime / "share/openMVG/sensor_width_camera_database.txt").write_bytes(b"sensor")
        (self.root / "Licenses/OpenMVG/LICENSE").write_bytes(b"notice")
        (self.app / "Contents/Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": "test.donor"}))
        manifest = self.root / "OpenMVG-RUNTIME-MANIFEST.json"
        manifest.write_text(json.dumps({
            "format": "aetherflow.camera-solver-runtime.v1", "backend": "OpenMVG 2.1",
            "platform": "macOS arm64", "relocated": True,
            "libraries": [{"library":"libfoo.dylib","formula":"foo","version":"1","licenseFiles":[],"licenseReview":"pending"}]
        }))
        files = [*sorted(p for p in runtime.rglob("*") if p.is_file()),
                 self.root/"Licenses/OpenMVG/LICENSE", manifest]
        self.pin.write_text(json.dumps({"schema":"aetherflow.signed-camera-donor.v1",
            "backend":"OpenMVG 2.1","bundle_identifier":"test.donor",
            "entries":[dict(path=p.relative_to(self.root).as_posix(),sha256=package.sha256(p),bytes=p.stat().st_size) for p in files]}))

    @patch.object(package,"run")
    def test_donor_exact_pin_rejects_modified_bytes_and_extra_payload(self, run):
        package.checked_donor(self.app,self.pin)
        run.assert_called_once()
        p=self.root/"OpenMVG/lib/libfoo.dylib"
        p.write_bytes(b"other")
        with self.assertRaisesRegex(ValueError,"differ"):
            package.checked_donor(self.app,self.pin)
        p.write_bytes(b"library"); (p.parent/"extra").write_bytes(b"extra")
        with self.assertRaisesRegex(ValueError,"differ"):
            package.checked_donor(self.app,self.pin)

    @patch.object(package,"run")
    @patch.object(package,"dependencies",return_value=["/opt/homebrew/lib/foo.dylib"])
    def test_donor_copy_refuses_external_libraries(self, deps, run):
        donor=package.checked_donor(self.app,self.pin)
        resources=Path(self.tmp.name)/"staging"
        target=resources/"OpenMVG"
        shutil.copytree(self.root/"OpenMVG/bin",target/"bin")
        shutil.copytree(self.root/"OpenMVG/share",target/"share")
        with self.assertRaisesRegex(RuntimeError,"External"):
            package.copy_donor_libraries(*donor,target,resources)

    @patch.object(package,"run")
    def test_donor_copy_refuses_post_preflight_mutation(self, run):
        donor=package.checked_donor(self.app,self.pin)
        (self.root/"OpenMVG/lib/libfoo.dylib").write_bytes(b"mutated")
        resources=Path(self.tmp.name)/"staging"
        target=resources/"OpenMVG"
        shutil.copytree(self.root/"OpenMVG/bin",target/"bin")
        shutil.copytree(self.root/"OpenMVG/share",target/"share")
        with self.assertRaisesRegex(ValueError,"changed during staging"):
            package.copy_donor_libraries(*donor,target,resources)
