"""Portable packaging refusal tests and real PyAV sample-value checks."""
from pathlib import Path, PurePosixPath
import importlib.util
import io
import json
import os
import subprocess
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch
import wave
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from package_windows_runtime import archive_payload, candidate_manifest, runtime_entries
from qualify_windows_runtime import fetch, word_error_rate, verify_translation_with_evidence


def load_worker():
    spec = importlib.util.spec_from_file_location('caption_windows_worker_test', ROOT / 'native/language/worker.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class WindowsRuntimeBoundaries(unittest.TestCase):
    def test_native_library_paths_convert_only_windows_drive_and_unc_prefixes(self):
        worker = load_worker()
        cases = [
            (r'\\?\C:\Users\Person Name\日本語\model.bin', r'C:\Users\Person Name\日本語\model.bin'),
            (r'\\?\UNC\server\share\model.bin', r'\\server\share\model.bin'),
            (r'C:\ordinary\model.bin', r'C:\ordinary\model.bin'),
            (r'\\server\share\model.bin', r'\\server\share\model.bin'),
            (r'\\?\Volume{example}\model.bin', r'\\?\Volume{example}\model.bin'),
            (r'\\.\device', r'\\.\device'),
        ]
        with patch.object(worker.sys, 'platform', 'win32'):
            for original, expected in cases:
                with self.subTest(path=original):
                    self.assertEqual(worker.native_path(original), expected)
        with patch.object(worker.sys, 'platform', 'darwin'):
            for original, _ in cases:
                self.assertEqual(worker.native_path(original), original)
            self.assertEqual(worker.native_path(PurePosixPath('/Users/name/model.bin')), '/Users/name/model.bin')

    def test_weight_file_and_weight_hidden_in_code_zip_are_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'model.bin').write_bytes(b'checkpoint')
            with self.assertRaisesRegex(ValueError, 'Model weights'):
                runtime_entries(root)
            (root / 'model.bin').unlink()
            with zipfile.ZipFile(root / 'library.zip', 'w') as archive:
                archive.writestr('hidden/model.safetensors', b'checkpoint')
            with self.assertRaisesRegex(ValueError, 'Model weights'):
                runtime_entries(root)

    def test_symlinks_are_refused_without_reading_target(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            try:
                (root / 'link').symlink_to(root / 'absent')
            except OSError:
                self.skipTest('Creating Windows symlinks requires additional OS privileges')
            with self.assertRaises(ValueError):
                runtime_entries(root)

    def test_roundtrip_windows_manifest_has_no_posix_mode_claim_or_bundled_models(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            payload = root / 'payload'
            (payload / 'afs-language').mkdir(parents=True)
            (payload / 'afs-language/afs-language.exe').write_bytes(b'MZ synthetic packaging fixture')
            entries = runtime_entries(payload)
            self.assertTrue(all(entry['mode'] == 0 for entry in entries))
            archive = root / 'runtime.tar.gz'
            archive_payload(payload, archive, entries)
            manifest = candidate_manifest(entries)
            self.assertEqual((manifest['target_os'], manifest['target_arch']), ('windows', 'x86_64'))
            self.assertTrue(all(entry['mode'] == 0 for entry in manifest['entries']))
            self.assertFalse(any(entry['path'].startswith('models/') for entry in entries))
            self.assertTrue(any(entry['path'] == 'models/opus-en-es/model.bin' for entry in manifest['entries']))
            self.assertFalse(any(entry['path'] == 'afs-movie' for entry in manifest['entries']))

    def test_upstream_download_rejects_bad_hash_size_and_http_redirect(self):
        class Response(io.BytesIO):
            url = 'https://official.example/model'
        for variant in ('hash', 'size', 'redirect'):
            with tempfile.TemporaryDirectory() as folder:
                response = Response(b'abcd')
                if variant == 'redirect':
                    response.url = 'http://insecure.example/model'
                asset = {'url': 'https://official.example/model', 'bytes': 3 if variant == 'size' else 4, 'sha256': '0' * 64}
                with patch('urllib.request.urlopen', return_value=response):
                    with self.assertRaises(ValueError):
                        fetch(asset, Path(folder) / 'private-file')

    def test_windows_json_newline_normalization_preserves_values_and_model_bytes(self):
        spec = importlib.util.spec_from_file_location('caption_prepare_opus_test', ROOT / 'native/language/prepare_opus.py')
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            original = b'{\r\n  "value": "escaped \\r\\n"\r\n}\r\n'
            for name in ('config.json', 'shared_vocabulary.json'):
                (root / name).write_bytes(original)
            model = b'binary model\r\nunchanged'
            (root / 'model.bin').write_bytes(model)
            module.canonicalize_generated_json(root)
            for name in ('config.json', 'shared_vocabulary.json'):
                self.assertEqual((root / name).read_bytes(), original.replace(b'\r\n', b'\n'))
                self.assertEqual(json.loads((root / name).read_bytes()), json.loads(original))
            self.assertEqual((root / 'model.bin').read_bytes(), model)

    def test_fresh_worker_overrides_legacy_console_codepage_with_utf8_protocol(self):
        code = "import sys,runpy; assert sys.stdout.encoding.lower()=='cp1252'; module=runpy.run_path(sys.argv[1],run_name='unicode_protocol_test'); module['emit']({'progress':'Loading speech model · CPU int8','text':'¡Hola! español 日本語'})"
        process = subprocess.run([sys.executable, '-B', '-c', code, str(ROOT/'native/language/worker.py')],
            capture_output=True, env=dict(os.environ,PYTHONIOENCODING='cp1252',PYTHONDONTWRITEBYTECODE='1'),timeout=20)
        self.assertEqual(process.returncode,0,process.stderr)
        event=json.loads(process.stdout.decode('utf-8',errors='strict'))
        self.assertEqual(event,{'progress':'Loading speech model · CPU int8','text':'¡Hola! español 日本語'})
        process.stderr.decode('utf-8',errors='strict')

    def test_failed_translation_is_recorded_without_replacing_the_independent_oracle(self):
        fixture = ROOT/'native/language/windows-qualification-fixture.json'
        original = fixture.read_bytes()
        expected = {'id':'acceptance-cue','start_ms':500,'end_ms':4320,'text':json.loads(original)['translation_expected']}
        actual = {'language':'es','cues':[dict(expected,text='A different observed translation.')],'words':[]}
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            with self.assertRaisesRegex(ValueError,'Independent translation oracle failed'):
                verify_translation_with_evidence(root,actual,expected,{'status':'not qualified'})
            evidence=json.loads((root/'inference-observations.json').read_bytes())
            self.assertEqual(evidence['translation']['actual'],actual)
            self.assertEqual(evidence['translation']['expected'],expected)
            self.assertFalse(evidence['translation']['oracle_match'])
            self.assertEqual(fixture.read_bytes(),original)

    def test_measured_windows_payload_fits_platform_bound_but_excess_still_refuses(self):
        # Native CI measured 603 runtime entries / 246,630,900 bytes; the pinned
        # model components add 18 entries / 165,089,304 bytes. These are data
        # observations, not results generated by the packaging implementation.
        runtime=[{'path':'afs-language/afs-language.exe','kind':'file','size':246630900,'mode':0,'sha256':'a'*64,'owner':'shared'}]
        runtime.extend({'path':f'afs-language/fixture-dir-{i}','kind':'dir','size':0,'mode':0,'sha256':None,'owner':'shared'} for i in range(602))
        manifest=candidate_manifest(runtime)
        self.assertEqual(len(manifest['entries']),621)
        self.assertEqual(sum(entry['size'] for entry in manifest['entries']),411720204)
        with self.assertRaisesRegex(ValueError,'1024 entries / 512 MiB'):
            candidate_manifest(runtime+[dict(runtime[1],path=f'afs-language/extra-{i}') for i in range(404)])
        too_big=[dict(runtime[0],size=512*1024*1024)]
        with self.assertRaisesRegex(ValueError,'1024 entries / 512 MiB'):
            candidate_manifest(too_big)

    def test_reviewed_translation_equivalence_preserves_exact_content_and_metadata(self):
        fixture = json.loads((ROOT/'native/language/windows-qualification-fixture.json').read_text())
        expected = {'id': 'acceptance-cue', 'start_ms': 500, 'end_ms': 4320, 'text': fixture['translation_expected']}
        alternatives = fixture['translation_expected_alternatives']
        with tempfile.TemporaryDirectory() as folder:
            output = Path(folder)
            for text in (expected['text'], *alternatives):
                actual = {'language': 'es', 'cues': [dict(expected, text=text)], 'words': []}
                verify_translation_with_evidence(output, actual, expected, {}, alternatives)
                for changed in (
                    {'language': 'en', 'cues': actual['cues']},
                    {'language': 'es', 'cues': [dict(expected, text=text, start_ms=501)]},
                    {'language': 'es', 'cues': [dict(expected, text=text, id='different')]},
                ):
                    with self.assertRaisesRegex(ValueError, 'Independent translation oracle failed'):
                        verify_translation_with_evidence(output, changed, expected, {}, alternatives)
            for text in (
                'Hola mundo, esta es nuestra historia compartida, gracias por no mirar.',
                'Hola mundo, gracias por ver.',
                'Hola mundo, esta es nuestra historia compartida, gracias por escuchar.',
            ):
                with self.assertRaisesRegex(ValueError, 'Independent translation oracle failed'):
                    verify_translation_with_evidence(output, {'language': 'es', 'cues': [dict(expected, text=text)]}, expected, {}, alternatives)

    def test_codec_notices_retain_verified_upstream_source_links_and_license_files(self):
        root=ROOT/'native/language/windows-codec-notices'
        info=json.loads((root/'SOURCE-INFO.json').read_bytes())
        self.assertEqual(len(info['sources']),14)
        names={record['name'] for record in info['sources']}
        self.assertTrue({'ffmpeg','x264','x265','opus','lame','libsvtav1'}.issubset(names))
        for record in info['sources']:
            self.assertTrue(record['source_archive_verified'])
            self.assertEqual(len(record['sha256']),64)
            self.assertTrue(record['notices'])
            for notice in record['notices']:
                import hashlib
                self.assertEqual(hashlib.sha256((root/notice['file']).read_bytes()).hexdigest(),notice['sha256'])

    def test_windows_runtime_candidate_is_versioned_separately_from_published_catalog(self):
        from package_windows_runtime import ASSET_NAME
        self.assertEqual(ASSET_NAME,'AetherFlow-Caption-Runtime-1.0.2-Windows-x64.tar.gz')
        predecessor=json.loads((ROOT/'native/language/windows-predecessor-1.0.0.json').read_bytes())
        # The published predecessor is retained independently of future catalog enrollment.
        self.assertEqual(predecessor['target_os'],'windows')
        self.assertEqual(predecessor['target_arch'],'x86_64')
        self.assertEqual(len(predecessor['entries']),680)
        successor=json.loads((ROOT/'native/language/windows-predecessor-1.0.1.json').read_bytes())
        self.assertEqual(len(successor['entries']),678)
        self.assertEqual(successor['target_os'],'windows')
        info=json.loads((ROOT/'native/language/windows-codec-notices/SOURCE-INFO.json').read_bytes())
        self.assertEqual(info['pyav_version'],'18.1.1')
        self.assertIn('/8.1.3-1/',info['pyav_vendor_asset_reference'])

    def test_codec_notice_closure_refuses_new_or_unenrolled_libraries(self):
        from build_windows_runtime import validate_codec_notice_closure
        info=json.loads((ROOT/'native/language/windows-codec-notices/SOURCE-INFO.json').read_bytes())
        with tempfile.TemporaryDirectory() as folder:
            directory=Path(folder)
            (directory/'libvmaf-example.dll').write_bytes(b'binary')
            validate_codec_notice_closure(directory,info)
            incomplete=json.loads(json.dumps(info))
            incomplete['runtime_support_notice_references']=[r for r in incomplete['runtime_support_notice_references'] if r['name']!='vmaf']
            with self.assertRaisesRegex(ValueError,'no enrolled upstream notice'):
                validate_codec_notice_closure(directory,incomplete)
            (directory/'unknown-new-codec.dll').write_bytes(b'binary')
            with self.assertRaisesRegex(ValueError,'unknown-new-codec'):
                validate_codec_notice_closure(directory,info)

    def test_runtime_support_notices_preserve_primary_bytes_and_provenance_scope(self):
        import hashlib
        root=ROOT/'native/language/windows-codec-notices'
        records=json.loads((root/'SOURCE-INFO.json').read_bytes())['runtime_support_notice_references']
        self.assertEqual({r['name'] for r in records},{'gcc-runtime','mingw-winpthreads','libiconv','zlib','vmaf'})
        for record in records:
            self.assertTrue(record['primary_notice_bytes_verified'])
            self.assertTrue(record['provenance_scope'])
            self.assertTrue(record['notices'])
            for notice in record['notices']:
                self.assertTrue(notice['url'].startswith('https://'))
                self.assertEqual(hashlib.sha256((root/notice['file']).read_bytes()).hexdigest(),notice['sha256'])

    def test_independent_wer_known_edit_counts(self):
        self.assertEqual(word_error_rate('one two three four', 'one two four'), 0.25)
        self.assertEqual(word_error_rate('one two', 'ONE, two!'), 0)
        self.assertEqual(word_error_rate('one two', 'one six seven'), 1)


@unittest.skipUnless(importlib.util.find_spec('av') and importlib.util.find_spec('numpy'), 'Real PyAV/NumPy build environment required')
class WindowsAudioValues(unittest.TestCase):
    def test_pcm_trim_has_exact_independent_sample_values(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'source.wav'
            samples = [(i % 20000) - 10000 for i in range(16000)]
            with wave.open(str(path), 'wb') as target:
                target.setparams((1, 2, 16000, 16000, 'NONE', 'not compressed'))
                target.writeframes(struct.pack('<' + 'h' * len(samples), *samples))
            result = load_worker().windows_audio_region(path, 250, 750)
            self.assertEqual(result.tolist(), [value / 32768 for value in samples[4000:12000]])

    def test_resample_preserves_constant_signal_and_requested_length(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'source-48khz.wav'
            with wave.open(str(path), 'wb') as target:
                target.setparams((1, 2, 48000, 48000, 'NONE', 'not compressed'))
                target.writeframes(struct.pack('<' + 'h' * 48000, *([8192] * 48000)))
            result = load_worker().windows_audio_region(path, 200, 400)
            self.assertEqual(len(result), 3200)
            self.assertLess(max(abs(float(value) - 0.25) for value in result[128:-128]), 1e-6)


if __name__ == '__main__':
    unittest.main()
