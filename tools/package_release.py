#!/usr/bin/env python3
"""Validate a reviewed model-free macOS app and create GitHub release assets.

This packages an existing app; it never copies historical template payloads,
changes signatures, installs anything, or silently publishes a release.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import plistlib
import re
import stat
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[1]
WEIGHT_SUFFIXES = {'.safetensors', '.gguf', '.ggml', '.pt', '.pth', '.ckpt', '.onnx', '.tflite', '.mlmodel', '.mlpackage', '.mlmodelc', '.bin', '.npz', '.npy', '.h5', '.hdf5'}
WEIGHT_NAMES = {'pytorch_model.bin', 'model.bin', 'diffusion_pytorch_model.bin', 'consolidated.00.pth'}


def sha256(path: Path) -> str:
    result = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            result.update(chunk)
    return result.hexdigest()


def reject_model_path(name: str) -> None:
    for part in PurePosixPath(name.lower()).parts:
        # setuptools installs this Python path-hook source inside its wheel.
        if part == 'distutils-precedence.pth':
            continue
        if Path(part).suffix in WEIGHT_SUFFIXES or part in WEIGHT_NAMES:
            raise ValueError(f'Model weights must be downloaded separately: {name}')


def app_inventory(app: Path) -> dict:
    """Include symlinks without following them; reject external bundle links."""
    entries = {}
    for folder, directories, filenames in os.walk(app, followlinks=False):
        for name in sorted(directories + filenames):
            path = Path(folder) / name
            relative = path.relative_to(app).as_posix()
            reject_model_path(relative)
            entry = path.lstat()
            mode = entry.st_mode
            junction = os.name == 'nt' and entry.st_reparse_tag == stat.IO_REPARSE_TAG_MOUNT_POINT
            if stat.S_ISLNK(mode) or junction:
                # os.walk follows Windows junctions even with followlinks=False.
                # Inventory the redirect itself, never a second tree underneath it.
                if name in directories:
                    directories.remove(name)
                target = os.readlink(path)
                try:
                    path.resolve(strict=True).relative_to(app.resolve())
                except (OSError, ValueError, RuntimeError) as error:
                    raise ValueError(f'Broken or external app symlink: {relative}') from error
                entries[relative] = {'link': target}
            elif stat.S_ISREG(mode):
                if path.suffix.lower() in {'.zip', '.whl'}:
                    with zipfile.ZipFile(path) as archive:
                        for member in archive.namelist():
                            reject_model_path(f'{relative}/{member}')
                entries[relative] = {'sha256': sha256(path), 'bytes': path.stat().st_size,
                                     'mode': stat.S_IMODE(mode)}
            elif not stat.S_ISDIR(mode):
                raise ValueError(f'Unsupported bundle entry: {relative}')
    if not entries:
        raise ValueError('Application bundle is empty')
    return entries


def inventory_digest(inventory: dict) -> str:
    return hashlib.sha256(json.dumps(inventory, sort_keys=True).encode()).hexdigest()



def macho_minimum_macos(app: Path) -> tuple[str, dict[str, str]]:
    """Inspect every real Mach-O leaf so template requirements cannot understate them."""
    magic_values = {bytes.fromhex(value) for value in (
        'cffaedfe', 'cefaedfe', 'feedfacf', 'feedface',
        'cafebabe', 'bebafeca', 'cafebabf', 'bfbafeca',
    )}
    minimums = {}
    for directory, _, names in os.walk(app, followlinks=False):
        for name in names:
            path = Path(directory) / name
            if path.is_symlink() or not path.is_file():
                continue
            with path.open('rb') as stream:
                if stream.read(4) not in magic_values:
                    continue
            output = subprocess.check_output(['/usr/bin/otool', '-l', str(path)], text=True)
            versions = []
            for command, block in re.findall(
                r'cmd (LC_BUILD_VERSION|LC_VERSION_MIN_MACOSX)\n(.*?)(?=\nLoad command|\Z)', output, re.S
            ):
                field = 'minos' if command == 'LC_BUILD_VERSION' else 'version'
                match = re.search(r'\b' + field + r'\s+(\d+(?:\.\d+){0,2})', block)
                if match:
                    versions.append(match.group(1))
            if versions:
                minimums[path.relative_to(app).as_posix()] = max(versions, key=macos_version_tuple)
    if not minimums:
        raise ValueError('No native macOS deployment requirements found')
    return max(minimums.values(), key=macos_version_tuple), minimums


def macos_version_tuple(version: str) -> tuple[int, ...]:
    parts = tuple(int(part) for part in version.split('.'))
    return parts + (0,) * (3 - len(parts))

def validate_info(app: Path, version: str) -> dict:
    info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    if info.get('CFBundleShortVersionString') != version:
        raise ValueError('App version must match APP_VERSION')
    if info.get('CFBundleIdentifier') != 'org.aetherflow.studio':
        raise ValueError('Release app must use stable identity org.aetherflow.studio')
    if not re.fullmatch(r'[1-9][0-9]*', str(info.get('CFBundleVersion', ''))):
        raise ValueError('CFBundleVersion must be a positive numeric build number')
    if info.get('CFBundleExecutable') != 'aetherflow-studio':
        raise ValueError('Release executable must be aetherflow-studio')
    for binary in ('aetherflow-studio', 'afs-bridge', 'afs-movie'):
        path = app / 'Contents/MacOS' / binary
        if not path.is_file() or not os.access(path, os.X_OK):
            raise ValueError(f'Missing executable: {binary}')
    if (app / 'Contents/Resources/LOCAL-TEST-BUILD.json').exists():
        raise ValueError('Local-test bundle must be rebuilt with release identity and resources')
    if not (app / 'Contents/Resources/DEPENDENCIES.md').is_file():
        raise ValueError('Bundle must include dependency inventory and license notices')
    if not any((app / f'Contents/Resources/{name}').is_dir() for name in ('Licenses', 'Notices')):
        raise ValueError('Bundle must include third-party license notices')
    return info


def run(*args: str) -> str:
    return subprocess.check_output(args, cwd=ROOT, text=True, stderr=subprocess.STDOUT).strip()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--app', type=Path, required=True, help='reviewed, signed, model-free release .app')
    parser.add_argument('--evidence', type=Path, required=True, help='JSON acceptance record bound to source commit and app inventory')
    parser.add_argument('--notes', type=Path, required=True, help='reviewed Markdown release notes')
    parser.add_argument('--allow-ad-hoc', action='store_true', help='explicitly permit an unnotarized testing candidate')
    parser.add_argument('--testing-candidate', action='store_true', help='record incomplete acceptance explicitly; requires --allow-ad-hoc')
    parser.add_argument('--tag', help='release tag (defaults to vAPP_VERSION); preview suffix permitted')
    parser.add_argument('--draft', action='store_true', help='create a draft prerelease on GitHub using gh; never publish')
    args = parser.parse_args()
    if sys.platform != 'darwin':
        parser.error('macOS is required to verify and archive an application')
    version = (ROOT / 'APP_VERSION').read_text().strip()
    if not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', version):
        raise ValueError('APP_VERSION must contain three numeric components')
    if run('git', 'status', '--porcelain', '--untracked-files=normal'):
        raise ValueError('Commit the intended source before packaging; working tree must be clean')
    commit = run('git', 'rev-parse', 'HEAD')
    app = args.app.resolve(strict=True)
    if app.suffix != '.app' or not app.is_dir():
        raise ValueError('--app must be an existing application bundle')
    info = validate_info(app, version)
    architectures = run('/usr/bin/lipo', '-archs', str(app / 'Contents/MacOS/aetherflow-studio')).split()
    if 'arm64' not in architectures:
        raise ValueError('Release candidate must include Apple Silicon arm64 code')
    native_minimum, native_minimums = macho_minimum_macos(app)
    declared_minimum = info.get('LSMinimumSystemVersion', '')
    if not declared_minimum or macos_version_tuple(declared_minimum) < macos_version_tuple(native_minimum):
        raise ValueError(f'LSMinimumSystemVersion must cover native requirement macOS {native_minimum}')
    inventory = app_inventory(app)
    digest = inventory_digest(inventory)
    evidence = json.loads(args.evidence.read_text())
    if evidence.get('source_commit') != commit or evidence.get('app_inventory_sha256') != digest:
        raise ValueError('Evidence must name current source_commit and exact app_inventory_sha256')
    required_checks = ('source_validation', 'gpu_validation', 'native_launch', 'install', 'runtime_manager')
    checks = evidence.get('checks', {})
    if args.testing_candidate and not args.allow_ad_hoc:
        raise ValueError('--testing-candidate requires --allow-ad-hoc')
    if not args.testing_candidate and any(checks.get(name) != 'passed' for name in required_checks):
        raise ValueError('Acceptance evidence must pass: ' + ', '.join(required_checks))
    run('/usr/bin/codesign', '--verify', '--deep', '--strict', str(app))
    if not args.allow_ad_hoc:
        signature = run('/usr/bin/codesign', '-dv', '--verbose=4', str(app))
        if 'Authority=Developer ID Application:' not in signature:
            raise ValueError('Expected Developer ID signing; use --allow-ad-hoc only for testing candidates')
        run('/usr/sbin/spctl', '--assess', '--type', 'execute', '--verbose=4', str(app))
        run('/usr/bin/xcrun', 'stapler', 'validate', str(app))
    output = ROOT / 'out/releases' / f'v{version}-{commit[:12]}'
    output.mkdir(parents=True, exist_ok=False)
    archive = output / f'AetherFlow-{version}-macOS-arm64.zip'
    # ditto preserves framework symlinks, executable modes, and signed bundle resources.
    run('/usr/bin/ditto', '-c', '-k', '--sequesterRsrc', '--keepParent', str(app), str(archive))
    with zipfile.ZipFile(archive) as packaged:
        damaged = packaged.testzip()
        if damaged is not None:
            raise ValueError(f'Release archive failed integrity check: {damaged}')
    if app_inventory(app) != inventory:
        raise ValueError('App changed during packaging; discard the candidate')
    notes = args.notes.read_text()
    if args.testing_candidate:
        notes = '**Preview acceptance is incomplete.** See BUILD-MANIFEST.json for exact checks and limitations.\n\n' + notes
    if args.allow_ad_hoc:
        notes = '**Testing candidate: ad-hoc signed or unnotarized; Gatekeeper trust is not established.**\n\n' + notes
    (output / 'RELEASE-NOTES.md').write_text(notes)
    manifest = {'version': version, 'source_commit': commit, 'bundle_id': info['CFBundleIdentifier'],
                'build_number': info['CFBundleVersion'], 'platform': 'macOS Apple Silicon',
                'models_included': False, 'minimum_macos': declared_minimum, 'native_minimums': native_minimums, 'signature': 'testing candidate' if args.allow_ad_hoc else 'Developer ID; notarization assessed and staple verified',
                'app_inventory_sha256': digest, 'app_inventory': inventory, 'acceptance': evidence,
                'archive_sha256': sha256(archive)}
    (output / 'BUILD-MANIFEST.json').write_text(json.dumps(manifest, indent=2) + '\n')
    attachments = [archive, output / 'BUILD-MANIFEST.json', output / 'RELEASE-NOTES.md']
    checksums = output / 'SHA256SUMS'
    checksums.write_text(''.join(f'{sha256(path)}  {path.name}\n' for path in attachments))
    attachments.append(checksums)
    tag = args.tag or f'v{version}'
    if not re.fullmatch(re.escape(f'v{version}') + r'(?:-[a-zA-Z0-9.-]+)?', tag):
        raise ValueError('--tag must match APP_VERSION with an optional preview suffix')
    if args.draft:
        run('gh', 'release', 'create', tag, '--repo', 'danrac/AetherFlow-Standalone',
            '--target', commit, '--draft', '--prerelease', '--title', f'AetherFlow {version}',
            '--notes-file', str(output / 'RELEASE-NOTES.md'), *(str(path) for path in attachments))
    print(output)


if __name__ == '__main__':
    main()
