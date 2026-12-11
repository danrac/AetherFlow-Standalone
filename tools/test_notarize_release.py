#!/usr/bin/env python3
"""Distribution refusal and entitlement/integrity regressions, without credentials."""
import hashlib
import json
from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import notarize_release as signing


class SigningRules(unittest.TestCase):
    def test_development_identity_cannot_be_used_as_developer_id(self):
        with self.assertRaisesRegex(ValueError, 'Developer ID Application'):
            signing.available_identity('Apple Development: Example (TEAM)')
        result = subprocess.CompletedProcess([], 0, b'0 valid identities found', b'')
        with patch.object(signing, 'run', return_value=result):
            with self.assertRaisesRegex(ValueError, 'not installed'):
                signing.available_identity('Developer ID Application: Example (TEAM)')

    def test_debug_entitlement_refused_before_signing(self):
        with patch.object(signing, 'run') as command:
            with self.assertRaisesRegex(ValueError, 'Debug entitlement'):
                signing.sign(Path('/test'), 'Developer ID Application: Example',
                             {'com.apple.security.get-task-allow': True})
            command.assert_not_called()

    def test_existing_sandbox_entitlements_are_retained_with_hardening(self):
        expected = {'com.apple.security.app-sandbox': True, 'com.apple.security.inherit': True}
        commands = []

        def run(*args, **kwargs):
            commands.append(args)
            if '--force' in args:
                file = Path(args[args.index('--entitlements') + 1])
                self.assertEqual(plistlib.loads(file.read_bytes()), expected)
            return subprocess.CompletedProcess(args, 0, b'',
                b'Authority=Developer ID Application: Example\nflags=0x10000(runtime)\n')

        with patch.object(signing, 'run', side_effect=run), patch.object(signing, 'entitlements', return_value=expected):
            signing.sign(Path('/test'), 'Developer ID Application: Example', expected)
        sign_command = commands[0]
        self.assertIn('--timestamp', sign_command)
        self.assertEqual(sign_command[sign_command.index('--options') + 1], 'runtime')
        self.assertNotIn('--deep', sign_command)

    def test_worker_enrollment_reflects_final_signed_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            app = Path(directory) / 'AetherFlowRotoSandbox.app'
            resources = app / 'Contents/Resources'
            worker = resources / 'afs-roto/afs-roto'
            worker.parent.mkdir(parents=True)
            worker.write_bytes(b'new signed worker bytes')
            manifest = resources / 'roto-sandbox-bundle.json'
            manifest.write_text(json.dumps({'worker_sha256': 'old', 'model_sha256': 'fixed model'}))
            signing.update_helper_manifest(app)
            actual = json.loads(manifest.read_text())
            self.assertEqual(actual['worker_sha256'], hashlib.sha256(worker.read_bytes()).hexdigest())
            self.assertEqual(actual['model_sha256'], 'fixed model')

    def test_notary_rejection_never_staples_and_accepted_log_is_retained(self):
        for status in ('Invalid', 'Accepted'):
            with self.subTest(status=status), tempfile.TemporaryDirectory() as directory:
                evidence = Path(directory) / 'evidence'
                commands = []

                def run(*args, **kwargs):
                    commands.append(args)
                    output = json.dumps({'status': status, 'issues': ['review warning']}).encode()
                    return subprocess.CompletedProcess(args, 0, output, b'')

                submit = subprocess.CompletedProcess([], 0,
                    json.dumps({'id': 'submission-id', 'status': status}).encode(), b'')
                with patch.object(signing, 'run', side_effect=run), patch.object(signing.subprocess, 'run', return_value=submit):
                    if status == 'Invalid':
                        with self.assertRaisesRegex(ValueError, 'did not accept'):
                            signing.notarize(Path('/Example.app'), 'local-profile', evidence)
                    else:
                        signing.notarize(Path('/Example.app'), 'local-profile', evidence)
                self.assertEqual(json.loads((evidence / 'notary-log.json').read_text())['issues'], ['review warning'])
                self.assertEqual(any('staple' in command for command in commands), status == 'Accepted')

    def test_signing_cannot_overwrite_source_or_existing_output(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(signing, 'available_identity'):
            source = Path(directory) / 'Original.app'
            source.mkdir()
            with self.assertRaisesRegex(ValueError, 'separate'):
                signing.sign_copy(source, source / 'Copy.app', 'Developer ID Application: Example')
            existing = Path(directory) / 'Existing.app'
            existing.mkdir()
            with self.assertRaises(FileExistsError):
                signing.sign_copy(source, existing, 'Developer ID Application: Example')


if __name__ == '__main__':
    unittest.main()
