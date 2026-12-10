from __future__ import annotations

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import build_local_test


class LocalProfileLauncherTests(unittest.TestCase):
    def test_launcher_quotes_paths_and_scopes_profile_to_exec(self) -> None:
        with tempfile.TemporaryDirectory(prefix="profile with ' quote ") as temporary:
            root = Path(temporary).resolve()
            profile = root / "profile with ' quote"
            profile.mkdir()
            (profile / build_local_test.PROFILE_MARKER).write_text(
                build_local_test.PROFILE_MARKER_CONTENTS, encoding="ascii"
            )
            app = root / "AetherFlow GPU 'Test'.app"
            executable = app / "Contents/MacOS/aetherflow-studio"
            executable.parent.mkdir(parents=True)
            executable.write_text(
                "#!/bin/sh\nprintf '%s\\n' \"$AETHERFLOW_LOCAL_TEST_PROFILE\" \"$1\"\n",
                encoding="utf-8",
            )
            executable.chmod(0o755)
            launcher = build_local_test.write_local_test_launcher(profile, app, "org.example.test")
            subprocess.run(["/bin/sh", "-n", str(launcher)], check=True)
            result = subprocess.run(
                [str(launcher), "argument with spaces"],
                check=True,
                capture_output=True,
                text=True,
                env={**os.environ, "AETHERFLOW_LOCAL_TEST_PROFILE": "/must/not/leak"},
            )
            self.assertEqual(
                result.stdout.splitlines(), [str(profile.resolve()), "argument with spaces"]
            )
            self.assertEqual(launcher, app.with_suffix(".command"))
            self.assertTrue(os.access(launcher, os.X_OK))
            original = launcher.read_bytes()
            self.assertEqual(
                build_local_test.write_local_test_launcher(profile, app, "org.example.test"),
                launcher,
            )
            self.assertEqual(launcher.read_bytes(), original)

    def test_launcher_refuses_unowned_file_and_symlink(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            profile = root / "profile"
            profile.mkdir()
            (profile / build_local_test.PROFILE_MARKER).write_text(
                build_local_test.PROFILE_MARKER_CONTENTS, encoding="ascii"
            )
            app = root / "Test.app"
            executable = app / "Contents/MacOS/aetherflow-studio"
            executable.parent.mkdir(parents=True)
            executable.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            executable.chmod(0o755)
            launcher = app.with_suffix(".command")
            launcher.write_text("user-owned script\n", encoding="utf-8")
            with self.assertRaises(FileExistsError):
                build_local_test.write_local_test_launcher(profile, app, "org.example.test")
            launcher.unlink()
            target = root / "other.command"
            target.write_text("user-owned script\n", encoding="utf-8")
            launcher.symlink_to(target)
            with self.assertRaises(FileExistsError):
                build_local_test.write_local_test_launcher(profile, app, "org.example.test")
            self.assertEqual(target.read_text(encoding="utf-8"), "user-owned script\n")

    def test_launcher_refuses_identical_but_non_executable_file(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            profile = root / "profile"
            profile.mkdir()
            (profile / build_local_test.PROFILE_MARKER).write_text(
                build_local_test.PROFILE_MARKER_CONTENTS, encoding="ascii"
            )
            app = root / "Test.app"
            executable = app / "Contents/MacOS/aetherflow-studio"
            executable.parent.mkdir(parents=True)
            executable.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            executable.chmod(0o755)
            launcher = build_local_test.write_local_test_launcher(profile, app, "org.example.test")
            launcher.chmod(0o644)
            with self.assertRaises(FileExistsError):
                build_local_test.write_local_test_launcher(profile, app, "org.example.test")
            self.assertEqual(launcher.stat().st_mode & 0o777, 0o644)

    def test_launcher_fails_closed_for_missing_or_invalid_marker(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            profile = root / "profile"
            profile.mkdir()
            app = root / "Test.app"
            executable = app / "Contents/MacOS/aetherflow-studio"
            executable.parent.mkdir(parents=True)
            executable.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            executable.chmod(0o755)
            launcher = build_local_test.write_local_test_launcher(profile, app, "org.example.test")
            missing = subprocess.run([str(launcher)], capture_output=True, text=True)
            self.assertEqual(missing.returncode, 78)
            self.assertIn("marker is missing or invalid", missing.stderr)
            (profile / build_local_test.PROFILE_MARKER).write_text("wrong\n", encoding="ascii")
            invalid = subprocess.run([str(launcher)], capture_output=True, text=True)
            self.assertEqual(invalid.returncode, 78)
            (profile / build_local_test.PROFILE_MARKER).write_text(
                build_local_test.PROFILE_MARKER_CONTENTS + "\n", encoding="ascii"
            )
            trailing = subprocess.run([str(launcher)], capture_output=True, text=True)
            self.assertEqual(trailing.returncode, 78)


if __name__ == "__main__":
    unittest.main()
