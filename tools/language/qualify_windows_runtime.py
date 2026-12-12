#!/usr/bin/env python3
"""Native frozen Windows caption acceptance, including direct pinned model fetch.

Model files live only in the private qualification directory, never in the
runtime payload/artifact. Expected English/Spanish are authored independently.
"""
from pathlib import Path
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_windows_runtime import digest, new_output


def fetch(asset, destination):
    if not asset['url'].startswith('https://'):
        raise ValueError('Pinned downloads require HTTPS')
    destination.parent.mkdir(parents=True, exist_ok=True)
    h = hashlib.sha256()
    count = 0
    with urllib.request.urlopen(asset['url'], timeout=60) as source, destination.open('xb') as target:
        if not source.url.startswith('https://'):
            raise ValueError('Insecure download redirect')
        while chunk := source.read(1024 * 1024):
            count += len(chunk)
            if count > asset['bytes']:
                raise ValueError('Download exceeds pinned byte count')
            h.update(chunk)
            target.write(chunk)
    if count != asset['bytes'] or h.hexdigest() != asset['sha256']:
        raise ValueError('Download differs from enrolled bytes/hash')


def frozen_call(worker, models, request=None, extra=None, environment=None):
    env = dict(os.environ, HF_HUB_OFFLINE='1', TRANSFORMERS_OFFLINE='1', HF_HUB_DISABLE_TELEMETRY='1')
    env.update(environment or {})
    for name in ('PYTHONPATH', 'PYTHONHOME', 'VIRTUAL_ENV', 'CONDA_PREFIX'):
        env.pop(name, None)
    # Exercise the frozen runtime without developer Python/venv/ffmpeg on PATH.
    env['PATH'] = str(Path(os.environ['SystemRoot']) / 'System32')
    command = [str(worker), *(extra or [str(models)])]
    started = time.monotonic()
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               env=env, creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
    try:
        stdout, stderr = process.communicate(json.dumps(request,ensure_ascii=False).encode('utf-8') if request is not None else b'', timeout=240)
    except subprocess.TimeoutExpired:
        subprocess.run(['taskkill.exe', '/PID', str(process.pid), '/T', '/F'], capture_output=True, check=False)
        process.communicate()
        raise ValueError('Frozen caption request exceeded 240 seconds')
    stderr = stderr.decode('utf-8',errors='backslashreplace')
    try:
        stdout = stdout.decode('utf-8',errors='strict')
    except UnicodeDecodeError as error:
        raise ValueError(f'Frozen worker protocol stdout is not valid UTF-8: {error}; tail={stdout[-400:]!r}') from error
    if process.returncode:
        raise ValueError(f'Frozen worker failed ({process.returncode}): {stderr[-3000:]} {stdout[-3000:]}')
    events = []
    for line in stdout.splitlines():
        try:
            events.append(json.loads(line))
        except json.JSONDecodeError:
            pass  # Converter diagnostics are not protocol results.
    if not events or 'error' in events[-1]:
        raise ValueError('Missing successful frozen worker response')
    return events[-1], time.monotonic() - started


def word_error_rate(expected, actual):
    expected = re.findall(r'\w+', expected.lower())
    actual = re.findall(r'\w+', actual.lower())
    row = list(range(len(actual) + 1))
    for i, a in enumerate(expected, 1):
        next_row = [i]
        for j, b in enumerate(actual, 1):
            next_row.append(min(next_row[-1] + 1, row[j] + 1, row[j - 1] + (a != b)))
        row = next_row
    return row[-1] / len(expected)


def tree_files(payload):
    return {p.relative_to(payload).as_posix(): {'bytes': p.stat().st_size, 'sha256': digest(p)}
            for p in sorted(payload.rglob('*')) if p.is_file()}


def verify_translation_with_evidence(output, translated, expected, observations, accepted_texts=()):
    # Keep failed native results available. This evidence does not change the
    # independently authored oracle or promote an observed result to a golden.
    expected_cues = [[dict(expected, text=text)] for text in (expected['text'], *accepted_texts)]
    observations['translation'] = {'expected': expected, 'accepted_texts': list(accepted_texts), 'actual': translated,
        'oracle_match': translated.get('cues') in expected_cues and translated.get('language') == 'es'}
    (output/'inference-observations.json').write_bytes((json.dumps(observations,indent=2,ensure_ascii=False)+'\n').encode('utf-8'))
    if not observations['translation']['oracle_match']:
        raise ValueError('Independent translation oracle failed: '+json.dumps(observations['translation'],ensure_ascii=False))


def qualify(args):
    if sys.platform != 'win32':
        raise ValueError('Native Windows execution is required; cross-compilation is not inference acceptance')
    from nt import _getfinalpathname

    output = new_output(args.output)
    payload = args.payload.resolve()
    worker = payload / 'afs-language/afs-language.exe'
    before = tree_files(payload)
    models = output / 'models'
    models.mkdir()
    for item in json.loads((ROOT / 'native/language/whisper-downloads.json').read_text()):
        fetch(item['asset'], output / item['path'])
    opus = json.loads((ROOT / 'native/language/opus-source.json').read_text())
    archive = output / 'opus-source.zip'
    fetch(opus, archive)
    converted, convert_seconds = frozen_call(worker, models, extra=['--prepare-opus', str(archive), str(models / 'opus-en-es')])
    expected_opus = json.loads((ROOT / 'native/language/opus-output.json').read_text())
    if converted.get('prepared') != expected_opus:
        raise ValueError('Windows OPUS conversion differs from the enrolled model inventory')
    fixture = json.loads((ROOT / 'native/language/windows-qualification-fixture.json').read_text())
    audio = output / 'jfk.flac'
    fetch(fixture['audio'], audio)
    managed_models = Path(_getfinalpathname(models))
    speech, speech_seconds = frozen_call(worker, managed_models, {'version': 1, 'operation': 'transcribe', 'path': _getfinalpathname(audio),
        'start_ms': 0, 'end_ms': fixture['speech_duration_ms'], 'destination_ms': 500, 'language': 'en'})
    speech = speech['result']
    actual_text = ' '.join(cue['text'] for cue in speech['cues'])
    wer = word_error_rate(fixture['expected_words'], actual_text)
    if wer > fixture['maximum_word_error_rate'] or not speech['words'] or len(speech['words']) < 18:
        raise ValueError(f'Independent speech oracle failed: WER={wer}, text={actual_text}')
    if not all(500 <= cue['start_ms'] < cue['end_ms'] <= 11500 for cue in speech['cues']):
        raise ValueError('Speech timestamps failed the source/destination bounds')
    cue = {'id': 'acceptance-cue', 'start_ms': 500, 'end_ms': 4320, 'text': fixture['translation_input']}
    translated, translation_seconds = frozen_call(worker, managed_models, {'version': 1, 'operation': 'translate', 'language': 'en', 'cues': [cue]})
    translated = translated['result']
    expected = dict(cue, text=fixture['translation_expected'])
    # Diagnose CPU dispatch differences without promoting observed text to
    # an oracle or converting the failed qualification into a pass.
    numeric_environment = {name: os.environ.get(name) for name in ('CT2_USE_MKL', 'CT2_FORCE_CPU_ISA', 'MKL_CBWR')}
    diagnostics = {'processor': os.environ.get('PROCESSOR_IDENTIFIER'), 'inherited_environment': numeric_environment, 'runs': []}
    for environment in (
        {},
        {'CT2_FORCE_CPU_ISA': 'AVX2', 'CT2_USE_MKL': '1', 'MKL_CBWR': 'AVX2'},
        {'CT2_FORCE_CPU_ISA': 'AVX2', 'CT2_USE_MKL': '0',
         'ONEDNN_MAX_CPU_ISA': 'AVX2', 'DNNL_MAX_CPU_ISA': 'AVX2'},
        {'CT2_FORCE_CPU_ISA': 'GENERIC', 'CT2_USE_MKL': '0',
         'ONEDNN_MAX_CPU_ISA': 'SSE41', 'DNNL_MAX_CPU_ISA': 'SSE41'},
    ):
        try:
            observation, seconds = frozen_call(worker, managed_models,
                {'version': 1, 'operation': 'translate', 'language': 'en', 'cues': [cue]},
                environment=environment)
            diagnostics['runs'].append({'environment': environment, 'result': observation, 'seconds': seconds})
        except Exception as error:
            diagnostics['runs'].append({'environment': environment, 'error': str(error)})
    (output/'cpu-dispatch-diagnostics.json').write_text(json.dumps(diagnostics,indent=2,ensure_ascii=False)+'\n',encoding='utf-8')
    print(json.dumps({'cpu_dispatch_diagnostics': diagnostics},ensure_ascii=False),flush=True)
    verify_translation_with_evidence(output, translated, expected, {
        'status': 'observations; qualification requires all independent checks to pass',
        'worker_sha256': digest(worker),
        'speech': {'result': speech, 'word_error_rate': wer, 'seconds': speech_seconds},
        'translation_seconds': translation_seconds,
    }, accepted_texts=fixture.get('translation_expected_alternatives', []))
    if tree_files(payload) != before:
        raise ValueError('Runtime payload changed during qualification')
    report = {'status': 'pass', 'platform': 'windows-x86_64', 'backend': 'CPU int8, four threads',
        'numeric_environment': numeric_environment,
        'worker_sha256': digest(worker), 'runtime_files': before, 'artist_python_or_pip_required': False,
        'path_without_developer_tools': True, 'official_models_downloaded_and_verified': True,
        'upstream_opus_conversion_matches_enrolled_bytes': True, 'source_audio': fixture['audio'],
        'speech': {'expected_words': fixture['expected_words'], 'actual_text': actual_text, 'word_error_rate': wer,
                   'cues': speech['cues'], 'word_count': len(speech['words']), 'seconds': speech_seconds},
        'translation': {'expected': expected, 'accepted_texts': fixture.get('translation_expected_alternatives', []),
                        'actual': translated['cues'], 'seconds': translation_seconds},
        'conversion_seconds': convert_seconds, 'models_in_runtime_payload': False,
        'scope': 'Real native frozen CPU speech/translation and FLAC codec decoding; not GPU or interactive UI qualification.'}
    (output / 'qualification.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({key: value for key, value in report.items() if key != 'runtime_files'}, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--payload', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    qualify(parser.parse_args())
