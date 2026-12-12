"""Prepare one enrolled upstream OPUS model using the bundled converter.

Only the exact source archive and selected, digest-enrolled data files are read.
Archive scripts are never executed. No network or Python environment is needed.
"""
from pathlib import Path, PurePosixPath
import hashlib
import json
import os
import shutil
import stat
import sys
import tempfile
import zipfile


def digest(path):
    with Path(path).open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def canonicalize_generated_json(output):
    # CTranslate2 writes these UTF-8 JSON files in platform text mode. Preserve
    # the existing pinned LF byte format on Windows without changing values.
    for name in ('config.json', 'shared_vocabulary.json'):
        path = output / name
        raw = path.read_bytes()
        json.loads(raw.decode('utf-8'))
        normalized = raw.replace(b'\r\n', b'\n')
        if normalized != raw:
            path.write_bytes(normalized)


def prepare(archive_path, output_path):
    archive_path = Path(archive_path)
    output = Path(output_path)
    manifest_path = Path(getattr(sys, '_MEIPASS', Path(__file__).parent)) / 'opus-source.json'
    manifest = json.loads(manifest_path.read_text())
    if archive_path.is_symlink() or not archive_path.is_file():
        raise ValueError('Translation source must be a regular downloaded archive')
    if archive_path.stat().st_size != manifest['bytes'] or digest(archive_path) != manifest['sha256']:
        raise ValueError('Translation source differs from the enrolled upstream archive')
    if output.exists() or output.is_symlink():
        raise ValueError('Translation conversion output must be new')
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.opus-source-', dir=output.parent) as temporary:
        source = Path(temporary)
        with zipfile.ZipFile(archive_path) as archive:
            entries = archive.infolist()
            names = [entry.filename for entry in entries]
            if len(entries) > 64 or len(set(names)) != len(names) or sum(entry.file_size for entry in entries) > 400 * 1024 * 1024:
                raise ValueError('Translation archive exceeds its bounded inventory')
            for entry in entries:
                path = PurePosixPath(entry.filename)
                if path.is_absolute() or len(path.parts) != 1 or any(part in ('', '.', '..') for part in path.parts):
                    raise ValueError('Translation archive contains an unsafe path')
                kind = stat.S_IFMT(entry.external_attr >> 16)
                if kind not in (0, stat.S_IFREG):
                    raise ValueError('Translation archive contains a non-regular entry')
            for name, record in manifest['files'].items():
                entry = archive.getinfo(name)
                if entry.file_size != record['bytes']:
                    raise ValueError('Translation source file size mismatch')
                destination = source / name
                with archive.open(entry) as original, destination.open('xb') as target:
                    shutil.copyfileobj(original, target, 1024 * 1024)
                if digest(destination) != record['sha256']:
                    raise ValueError('Translation source file checksum mismatch')
        from ctranslate2.converters import OpusMTConverter
        try:
            OpusMTConverter(str(source)).convert(str(output), quantization='int8')
            canonicalize_generated_json(output)
            for name in ('source.spm', 'target.spm', 'LICENSE', 'README.md'):
                shutil.copy2(source / name, output / name)
            (output / 'AETHERFLOW-PROVENANCE.json').write_bytes((json.dumps({
                'source': manifest['url'], 'source_sha256': manifest['sha256'],
                'conversion': 'CTranslate2 4.8.0 OpusMTConverter, int8',
                'notice': 'Format conversion and quantization; upstream model attribution and license are retained.'
            }, sort_keys=True, separators=(',', ':')) + '\n').encode('utf-8'))
            for path in output.iterdir():
                if not path.is_file() or path.is_symlink():
                    raise ValueError('Unexpected translation conversion output')
                os.chmod(path, 0o644)
            os.chmod(output, 0o755)
        except BaseException:
            if output.is_dir() and not output.is_symlink():
                shutil.rmtree(output)
            raise
    return {path.name: {'bytes': path.stat().st_size, 'sha256': digest(path)} for path in sorted(output.iterdir())}
