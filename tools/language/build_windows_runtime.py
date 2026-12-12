#!/usr/bin/env python3
"""Freeze the Windows x64 CPU caption worker; no models or artist Python required.

Run in a checkout-owned Python 3.12 venv on Windows. This creates a private,
model-free payload. Qualification and public catalog enrollment are separate.
"""
from pathlib import Path
import argparse
import hashlib
import importlib.metadata as metadata
import json
import os
import platform
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
BUILD_ONLY = {'pip', 'setuptools', 'pyinstaller', 'pyinstaller-hooks-contrib', 'altgraph', 'pefile', 'pywin32-ctypes'}


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def new_output(path):
    path = path.resolve()
    path.relative_to(ROOT / 'out')
    if path.exists():
        raise ValueError(f'Preserving existing output: {path}')
    path.mkdir(parents=True)
    return path


def strip_upstream_weights(runtime):
    # These VAD weights come directly from upstream during model installation.
    offered = json.loads((ROOT / 'native/language/whisper-downloads.json').read_text())
    vad = runtime / '_internal/faster_whisper/assets/silero_vad_v6.onnx'
    if vad.exists():
        expected = next(x['asset'] for x in offered if x['path'].endswith('/silero_vad_v6.onnx'))
        if vad.stat().st_size != expected['bytes'] or digest(vad) != expected['sha256']:
            raise ValueError('Unexpected bundled VAD checkpoint')
        vad.unlink()
    for name in ('nfkc.bin', 'nfkc_cf.bin', 'nmt_nfkc.bin', 'nmt_nfkc_cf.bin'):
        path = runtime / '_internal/sentencepiece/package_data' / name
        if path.exists():
            path.unlink()


def validate_codec_notice_closure(directory, source_info):
    aliases = {
        'avcodec': 'ffmpeg', 'avdevice': 'ffmpeg', 'avfilter': 'ffmpeg',
        'avformat': 'ffmpeg', 'avutil': 'ffmpeg', 'swresample': 'ffmpeg', 'swscale': 'ffmpeg',
        'libdav1d': 'dav1d', 'libgcc_s_seh': 'gcc-runtime', 'libstdc++': 'gcc-runtime',
        'libiconv': 'libiconv', 'libmp3lame': 'lame', 'libopencore-amrnb': 'opencore-amr',
        'libopencore-amrwb': 'opencore-amr', 'libopus': 'opus', 'libsharpyuv': 'webp',
        'libsvtav1enc': 'libsvtav1', 'libvpl': 'libvpl', 'libvpx': 'vpx',
        'libwebp': 'webp', 'libwebpmux': 'webp', 'libwinpthread': 'mingw-winpthreads',
        'libx264': 'x264', 'libx265': 'x265', 'zlib1': 'zlib', 'libvmaf': 'vmaf',
    }
    references = {record['name'] for record in source_info['sources'] +
                  source_info['runtime_support_notice_references'] if record.get('notices')}
    if not directory.is_dir():
        raise ValueError('Bundled PyAV codec directory is missing')
    for binary in directory.glob('*.dll'):
        matching = [component for alias, component in aliases.items()
                    if binary.name.lower().startswith(alias + '-')]
        if not matching or not set(matching).issubset(references):
            raise ValueError('Bundled codec has no enrolled upstream notice reference: ' + binary.name)


def record_notices(payload):
    notices = payload / 'notices'
    shutil.copytree(ROOT / 'native/language/notices/upstream', notices / 'upstream')
    records = []
    for dist in sorted(metadata.distributions(), key=lambda d: d.metadata['Name'].lower()):
        name = dist.metadata['Name']
        record = {'name': name, 'version': dist.version, 'build_only': name.lower() in BUILD_ONLY, 'notices': []}
        if not record['build_only']:
            for entry in dist.files or []:
                if entry.name.lower().startswith(('license', 'copying', 'notice', 'copyright', 'thirdpartynotice')):
                    source = Path(dist.locate_file(entry))
                    if source.is_file():
                        target = notices / name / (hashlib.sha256(str(entry).encode()).hexdigest()[:8] + '-' + source.name)
                        target.parent.mkdir(parents=True, exist_ok=True)
                        shutil.copy2(source, target)
                        record['notices'].append(target.relative_to(notices).as_posix())
        records.append(record)
    python_license = Path(sys.base_prefix) / 'LICENSE.txt'
    if not python_license.is_file():
        raise ValueError('CPython distribution license is required')
    (notices / 'python').mkdir()
    shutil.copy2(python_license, notices / 'python/LICENSE.txt')
    codec_notices = ROOT / 'native/language/windows-codec-notices'
    if not (codec_notices / 'SOURCE-INFO.json').is_file():
        raise ValueError('Reviewed Windows codec notices/source information is required')
    codec_source_info = json.loads((codec_notices / 'SOURCE-INFO.json').read_text())
    if codec_source_info['pyav_version'] != metadata.version('av'):
        raise ValueError('PyAV codec provenance does not match the frozen dependency version')
    for source in codec_source_info['sources']:
        if not source.get('source_archive_verified') or not source.get('notices'):
            raise ValueError('Windows codec source/license inventory is incomplete')
        for notice in source['notices']:
            if digest(codec_notices / notice['file']) != notice['sha256']:
                raise ValueError('Windows codec notice differs from its source inventory')
    for source in codec_source_info['runtime_support_notice_references']:
        if not source.get('primary_notice_bytes_verified') or not source.get('notices'):
            raise ValueError('Windows runtime support notices are incomplete')
        for notice in source['notices']:
            if digest(codec_notices / notice['file']) != notice['sha256']:
                raise ValueError('Windows runtime support notice differs from its primary source')
    validate_codec_notice_closure(payload / 'afs-language/_internal/av.libs', codec_source_info)
    shutil.copytree(codec_notices, notices / 'windows-codecs')
    import av
    from av._core import library_meta
    codec_details = {name: {key: (value.decode('utf-8') if isinstance(value, bytes) else value)
                           for key, value in details.items()} for name, details in library_meta.items()}
    (notices / 'windows-codecs/ACTUAL-BUILD.json').write_bytes((json.dumps(codec_details,indent=2)+'\n').encode('utf-8'))
    dependencies = {'python': sys.version, 'platform': platform.platform(), 'dependencies': records,
                    'codec_libraries': {key: list(value) for key, value in av.library_versions.items()},
                    'codec_build_details': codec_details,
                    'scope': 'Windows x64 CPU caption inference and bundled PyAV codec I/O. No GPU qualification or Authenticode signature claimed.'}
    (payload / 'dependencies.json').write_text(json.dumps(dependencies, indent=2) + '\n')


def build(args):
    if sys.platform != 'win32' or platform.machine().lower() not in ('amd64', 'x86_64') or sys.version_info[:2] != (3, 12):
        raise ValueError('Build requires native Windows x64 Python 3.12')
    Path(sys.prefix).resolve().relative_to(ROOT)
    output = new_output(args.output)
    payload = output / 'payload'
    payload.mkdir()
    # Preserve the Mac build environment and its lazy decoder patch. Windows
    # retains PyAV as a bundled local codec dependency instead of afs-movie.
    command = [sys.executable, '-m', 'PyInstaller', '--noconfirm', '--onedir', '--name', 'afs-language',
               '--distpath', str(payload), '--workpath', str(output / 'work'), '--specpath', str(output / 'spec'),
               '--collect-all', 'faster_whisper', '--collect-all', 'ctranslate2', '--collect-all', 'sentencepiece',
               '--collect-all', 'av',
               '--hidden-import', 'ctranslate2.converters.opus_mt', '--hidden-import', 'ctranslate2.converters.marian',
               '--add-data', str(ROOT / 'native/language/opus-source.json') + os.pathsep + '.',
               '--exclude-module', 'torch', '--exclude-module', 'transformers', '--exclude-module', 'numpy.tests', '--exclude-module', 'numpy.lib.tests',
               str(ROOT / 'native/language/worker.py')]
    subprocess.run(command, cwd=ROOT, check=True,
                   env=dict(os.environ, PYTHONDONTWRITEBYTECODE='1', PYINSTALLER_CONFIG_DIR=str(output / 'pyinstaller-config')))
    runtime = payload / 'afs-language'
    if not (runtime / 'afs-language.exe').is_file():
        raise ValueError('Frozen worker missing')
    strip_upstream_weights(runtime)
    record_notices(payload)
    shutil.copy2(ROOT / 'native/language/model-sources.json', payload / 'model-sources.json')
    shutil.copy2(ROOT / 'native/language/requirements-windows.lock', payload / 'requirements.lock')
    # Metadata describes the shared faster-whisper source adjustment; Windows
    # does not apply it because bundled PyAV is an intentional runtime dependency.
    shutil.copy2(ROOT / 'native/language/faster-whisper-lazy-audio.patch', payload / 'faster-whisper-lazy-audio.patch')
    sources = [ROOT / 'native/language/worker.py', ROOT / 'native/language/prepare_opus.py', Path(__file__).resolve(), ROOT / 'native/language/requirements-windows.lock']
    receipt = {'platform': 'windows-x86_64', 'python': sys.version, 'worker_sha256': digest(runtime / 'afs-language.exe'),
               'sources': {p.relative_to(ROOT).as_posix(): digest(p) for p in sources}, 'models_included': False,
               'qualification': 'not yet run', 'signing': 'unsigned Windows runtime'}
    (output / 'build-receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps({'payload': str(payload), 'worker': str(runtime / 'afs-language.exe')}))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    build(parser.parse_args())
