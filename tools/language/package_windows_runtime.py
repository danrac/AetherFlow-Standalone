#!/usr/bin/env python3
"""Package a natively qualified Windows caption runtime without model weights.

Emits a candidate catalog; never enables source installation or publishes assets.
Windows artifacts are explicitly unsigned unless separately signed/requalified.
"""
from pathlib import Path, PurePosixPath
import argparse
import gzip
import hashlib
import json
import os
import stat
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools'))
from package_release import app_inventory, reject_model_path, sha256
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_windows_runtime import new_output
from qualify_windows_runtime import tree_files

ASSET_NAME = 'AetherFlow-Caption-Runtime-1.0.1-Windows-x64.tar.gz'


def runtime_entries(payload):
    # Reuse the release guard, including model paths hidden inside code ZIPs.
    app_inventory(payload)
    entries = []
    folded = set()
    for path in sorted(payload.rglob('*')):
        relative = path.relative_to(payload).as_posix()
        reject_model_path(relative)
        parts = PurePosixPath(relative).parts
        if parts[0].lower() == 'models' or any(':' in p or '\\' in p or p.endswith(('.', ' ')) for p in parts):
            raise ValueError('Unsafe or model-owned runtime path')
        if relative.casefold() in folded:
            raise ValueError('Case-insensitive runtime path collision')
        folded.add(relative.casefold())
        meta = path.lstat()
        if stat.S_ISLNK(meta.st_mode) or getattr(meta, 'st_file_attributes', 0) & 0x400:
            raise ValueError('Runtime contains a symlink or Windows reparse point')
        if not (stat.S_ISREG(meta.st_mode) or stat.S_ISDIR(meta.st_mode)):
            raise ValueError('Runtime contains a special file')
        directory = stat.S_ISDIR(meta.st_mode)
        entries.append({'path': relative, 'kind': 'dir' if directory else 'file', 'size': 0 if directory else meta.st_size,
                        'mode': 0, 'sha256': None if directory else sha256(path), 'owner': 'shared'})
    return entries


def candidate_manifest(entries):
    models = [{'path': 'models', 'kind': 'dir', 'size': 0, 'mode': 0, 'sha256': None, 'owner': 'shared'}]
    whisper = json.loads((ROOT / 'native/language/whisper-downloads.json').read_text())
    for name, owner in [('whisper-tiny', 'transcribe'), ('opus-en-es', 'translate')]:
        models.append({'path': 'models/' + name, 'kind': 'dir', 'size': 0, 'mode': 0, 'sha256': None, 'owner': owner})
    for item in whisper:
        models.append({'path': item['path'], 'kind': 'file', 'size': item['asset']['bytes'], 'mode': 0,
                       'sha256': item['asset']['sha256'], 'owner': 'transcribe'})
    for name, record in json.loads((ROOT / 'native/language/opus-output.json').read_text()).items():
        models.append({'path': 'models/opus-en-es/' + name, 'kind': 'file', 'size': record['bytes'],
                       'mode': 0, 'sha256': record['sha256'], 'owner': 'translate'})
    entries = sorted(entries + models, key=lambda e: e['path'])
    if len(entries) > 1024 or sum(e['size'] for e in entries) > 512 * 1024 * 1024:
        raise ValueError(f'Windows caption package exceeds 1024 entries / 512 MiB: {len(entries)} entries, {sum(e["size"] for e in entries)} bytes')
    return {'format': 2, 'package': 'aetherflow-caption-runtime', 'target_os': 'windows', 'target_arch': 'x86_64',
            'components': ['transcribe', 'translate'], 'entries': entries}


def archive_payload(payload, archive, entries):
    with archive.open('xb') as target, gzip.GzipFile(filename='', fileobj=target, mode='wb', mtime=0) as compressed, \
            tarfile.open(fileobj=compressed, mode='w|', format=tarfile.USTAR_FORMAT) as stream:
        for entry in entries:
            info = tarfile.TarInfo(entry['path'])
            # TAR transport permissions are not Windows ACL/permission claims;
            # the installed Windows manifest deliberately records mode=0.
            info.mode = 0o755 if entry['kind'] == 'dir' else 0o644
            info.mtime = 0
            info.uid = info.gid = 0
            if entry['kind'] == 'dir':
                info.type = tarfile.DIRTYPE
                stream.addfile(info)
            else:
                info.size = entry['size']
                with (payload / entry['path']).open('rb') as source:
                    stream.addfile(info, source)
    with tempfile.TemporaryDirectory(prefix='caption-archive-roundtrip-') as folder:
        root = Path(folder)
        with tarfile.open(archive, 'r:gz') as stream:
            stream.extractall(root, filter='data')
        if runtime_entries(root) != entries:
            raise ValueError('Fresh archive extraction differs from the qualified runtime')


def package(args):
    payload = args.payload.resolve()
    qualification = json.loads(args.qualification.read_text())
    if qualification.get('status') != 'pass' or qualification.get('platform') != 'windows-x86_64':
        raise ValueError('Native Windows frozen inference qualification is required')
    if qualification.get('runtime_files') != tree_files(payload):
        raise ValueError('Runtime changed since native qualification')
    worker = payload / 'afs-language/afs-language.exe'
    if not worker.is_file() or worker.read_bytes()[:2] != b'MZ' or sha256(worker) != qualification['worker_sha256']:
        raise ValueError('Qualified Windows PE worker missing or changed')
    entries = runtime_entries(payload)
    manifest = candidate_manifest(entries)
    if not args.base_url.startswith('https://github.com/danrac/AetherFlow-Standalone/releases/download/'):
        raise ValueError('Release asset origin must be the project GitHub repository')
    output = new_output(args.output)
    archive = output / ASSET_NAME
    archive_payload(payload, archive, entries)
    opus = json.loads((ROOT / 'native/language/opus-source.json').read_text())
    catalog = {'format': 1, 'runtime': {'name': 'Windows x64 CPU caption runtime 1.0.1', 'url': args.base_url.rstrip('/') + '/' + ASSET_NAME,
                'bytes': archive.stat().st_size, 'sha256': sha256(archive)},
               'runtime_files': [{'path': e['path'], 'bytes': e['size'], 'sha256': e['sha256'], 'executable': False}
                                 for e in entries if e['kind'] == 'file'],
               'whisper': json.loads((ROOT / 'native/language/whisper-downloads.json').read_text()),
               'opus': {'name': 'English to Spanish upstream model', 'url': opus['url'], 'bytes': opus['bytes'], 'sha256': opus['sha256']},
               'manifest': manifest}
    catalog_path = output / 'download-catalog-windows.json'
    catalog_path.write_text(json.dumps(catalog, indent=2) + '\n')
    (output / 'SHA256SUMS').write_text(f'{sha256(archive)}  {archive.name}\n{sha256(catalog_path)}  {catalog_path.name}\n')
    receipt = {'status': 'candidate; not automatically enrolled or published', 'models_included': False, 'signing': 'unsigned Windows runtime',
               'archive': str(archive), 'sha256': sha256(archive), 'bytes': archive.stat().st_size, 'manifest_entries': len(manifest['entries']),
               'installed_file_bytes': sum(e['size'] for e in manifest['entries']), 'qualification_sha256': sha256(args.qualification),
               'catalog': str(catalog_path), 'archive_roundtrip': 'pass'}
    (output / 'distribution-receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps(receipt, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--payload', type=Path, required=True)
    parser.add_argument('--qualification', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--base-url', default='https://github.com/danrac/AetherFlow-Standalone/releases/download/runtime-captions-windows-x64-1.0.1')
    package(parser.parse_args())
