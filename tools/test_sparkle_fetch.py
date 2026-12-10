from __future__ import annotations

import hashlib
import importlib.util
import io
from pathlib import Path
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("fetch_sparkle", ROOT / "tools/fetch_sparkle.py")
assert SPEC and SPEC.loader
fetch = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(fetch)


class SparkleFetchTests(unittest.TestCase):
    def test_pin_matches_official_archive_and_bad_archive_is_rejected(self) -> None:
        self.assertEqual(len(fetch.ARCHIVE_SHA256), 64)
        config_source = (ROOT / "native/updater/config.rs").read_text()
        self.assertIn(fetch.ARCHIVE_SHA256, config_source)
        with tempfile.TemporaryDirectory(prefix="sparkle-digest-") as tmp:
            archive = Path(tmp) / "artifact"
            archive.write_bytes(b"untrusted")
            self.assertEqual(fetch.sha256(archive), hashlib.sha256(b"untrusted").hexdigest())
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                fetch.verify_archive(archive)

    def test_only_framework_and_license_are_selected(self) -> None:
        self.assertIsNone(fetch.normalize_member("Symbols/Sparkle.dSYM/Contents/file"))
        self.assertEqual(str(fetch.normalize_member("./Sparkle.framework/Versions/B/Sparkle")),
                         "Sparkle.framework/Versions/B/Sparkle")
        with self.assertRaisesRegex(ValueError, "unsafe archive path"):
            fetch.normalize_member("Sparkle.framework/../../outside")
        with self.assertRaisesRegex(ValueError, "escapes (?:output|framework)"):
            fetch.validate_link(fetch.PurePosixPath("Sparkle.framework/Link"), "../../outside")

    def test_recorded_framework_inventory_is_checked_against_the_pinned_archive(self) -> None:
        old_digest = fetch.ARCHIVE_SHA256
        with tempfile.TemporaryDirectory(prefix="sparkle-tree-") as tmp:
            root = Path(tmp)
            archive = root / f"Sparkle-{fetch.VERSION}.tar.xz"
            payload = {
                "Sparkle.framework/Headers/Sparkle.h": b"header",
                "Sparkle.framework/Versions/B/Sparkle": b"binary",
                "LICENSE": b"license",
            }
            with tarfile.open(archive, "w:xz") as bundle:
                for name, contents in payload.items():
                    member = tarfile.TarInfo(name)
                    member.size = len(contents)
                    member.mode = 0o644
                    bundle.addfile(member, io.BytesIO(contents))
            fetch.ARCHIVE_SHA256 = fetch.sha256(archive)
            try:
                cache = fetch.extract_pinned_archive(archive, root)
                self.assertTrue(fetch.verify_cache(cache))
                binary = cache / "Sparkle.framework/Versions/B/Sparkle"
                binary.chmod(0o600)
                self.assertFalse(fetch.verify_cache(cache))
                binary.chmod(0o644)
                binary.write_bytes(b"tampered")
                self.assertFalse(fetch.verify_cache(cache))
            finally:
                fetch.ARCHIVE_SHA256 = old_digest


if __name__ == "__main__":
    unittest.main()
