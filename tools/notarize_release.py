#!/usr/bin/env python3
"""Sign a separate model-free app copy, notarize it, and staple its ticket.

Credentials stay in Keychain. Never resign the reviewed input in place, and
never rewrite sandbox entitlements with codesign --deep.
"""
from __future__ import annotations

import argparse
import copy
import json
from pathlib import Path
import plistlib
import subprocess
import tempfile

from helper_provenance import (
    make_bundle_attestation, sha256, tree_fingerprint,
    verify_bundle_attestation, write_json_atomic,
)
from package_release import app_inventory, inventory_digest

ROOT = Path(__file__).resolve().parents[1]
MAGICS = {bytes.fromhex(x) for x in (
    'cffaedfe', 'cefaedfe', 'feedfacf', 'feedface',
    'cafebabe', 'bebafeca', 'cafebabf', 'bfbafeca',
)}
HELPERS = {
    'AetherFlowRotoSandbox.app': ('roto', 'afs-roto-sandbox'),
    'AetherFlowCameraSandbox.app': ('camera', 'afs-camera-sandbox'),
}


def run(*arguments: str, timeout: int = 180) -> subprocess.CompletedProcess:
    return subprocess.run(arguments, check=True, capture_output=True, timeout=timeout)


def code_paths(app: Path) -> tuple[list[Path], list[Path]]:
    leaves, bundles = [], []
    for path in app.rglob('*'):
        if path.is_symlink():
            continue
        if path.is_dir() and path.suffix in {'.app', '.framework', '.xpc', '.bundle'}:
            bundles.append(path)
        elif path.is_file():
            with path.open('rb') as stream:
                if stream.read(4) in MAGICS:
                    leaves.append(path)
    return leaves, sorted(bundles + [app], key=lambda p: len(p.parts), reverse=True)


def entitlements(path: Path) -> dict:
    result = run('/usr/bin/codesign', '--display', '--entitlements', ':-', str(path))
    return plistlib.loads(result.stdout) if result.stdout.strip() else {}


def sign(path: Path, identity: str, expected: dict) -> None:
    if expected.get('com.apple.security.get-task-allow'):
        raise ValueError(f'Debug entitlement prevents distribution: {path}')
    with tempfile.TemporaryDirectory(prefix='aetherflow-sign-') as directory:
        file = Path(directory) / 'entitlements.plist'
        file.write_bytes(plistlib.dumps(expected))
        run('/usr/bin/codesign', '--force', '--sign', identity, '--options', 'runtime',
            '--timestamp', '--preserve-metadata=identifier',
            '--entitlements', str(file), str(path), timeout=600)
    if entitlements(path) != expected:
        raise ValueError(f'Entitlements changed while signing: {path}')
    details = run('/usr/bin/codesign', '--display', '--verbose=4', str(path)).stderr.decode()
    if 'Authority=Developer ID Application:' not in details or 'runtime' not in details:
        raise ValueError(f'Developer ID hardened signature missing: {path}')
    run('/usr/bin/codesign', '--verify', '--strict', str(path))


def helper_receipts(app: Path) -> dict:
    result = {}
    for name, (kind, executable) in HELPERS.items():
        helper = app / 'Contents/Helpers' / name
        if helper.exists():
            receipt_path = app / f'Contents/Resources/{kind}-sandbox-provenance.json'
            result[helper] = verify_bundle_attestation(
                helper, ROOT, kind, f'Contents/MacOS/{executable}', receipt_path)
    return result


def update_helper_manifest(helper: Path) -> None:
    if helper.name != 'AetherFlowRotoSandbox.app':
        return
    resources = helper / 'Contents/Resources'
    path = resources / 'roto-sandbox-bundle.json'
    metadata = json.loads(path.read_text())
    metadata['worker_sha256'] = sha256(resources / 'afs-roto/afs-roto')
    omp = resources / 'afs-roto/_internal/torch/lib/libomp.dylib'
    if omp.exists():
        metadata['torch_libomp_sha256'] = sha256(omp)
    write_json_atomic(path, metadata)


def renew_helper_receipt(app: Path, helper: Path, old: dict, identity: str) -> None:
    kind, executable = HELPERS[helper.name]
    trees = {name: tree_fingerprint(helper / name)
             for name in old.get('payload_tree_sha256', {})}
    lineage = copy.deepcopy(old.get('runtime_lineage', {}))
    for name, item in lineage.items():
        item['post_sign_tree_sha256'] = trees[name]
        item['transformations'].append({
            'kind': 'Developer-ID-hardened-runtime-signing', 'identity': identity,
            'previous_signed_tree_sha256': old['payload_tree_sha256'][name],
        })
    payload = {name: sha256(helper / name) for name in old.get('payload_sha256', {})}
    receipt = make_bundle_attestation(
        ROOT, kind, helper, f'Contents/MacOS/{executable}', payload, trees, lineage)
    path = app / f'Contents/Resources/{kind}-sandbox-provenance.json'
    write_json_atomic(path, receipt)
    (app / f'Contents/Resources/{kind}-sandbox-helper.sha256').write_text(
        sha256(helper / f'Contents/MacOS/{executable}') + '\n')
    verify_bundle_attestation(helper, ROOT, kind, f'Contents/MacOS/{executable}', path)


def available_identity(identity: str) -> None:
    if not identity.startswith('Developer ID Application:'):
        raise ValueError('A Developer ID Application identity is required')
    identities = run('/usr/bin/security', 'find-identity', '-v', '-p', 'codesigning').stdout.decode()
    if f'"{identity}"' not in identities:
        raise ValueError('Developer ID Application certificate/private key is not installed')


def sign_copy(source: Path, destination: Path, identity: str) -> dict:
    available_identity(identity)
    if destination.exists() or destination.is_symlink():
        raise FileExistsError('Preserving existing output; select a fresh destination')
    if source.suffix != '.app' or not source.is_dir():
        raise ValueError('Input must be an existing .app bundle')
    if destination.suffix != '.app' or destination.resolve().is_relative_to(source.resolve()):
        raise ValueError('Output must be a separate .app outside the source bundle')
    app_inventory(source)
    run('/usr/bin/codesign', '--verify', '--deep', '--strict', str(source))
    helper_receipts(source)
    destination.parent.mkdir(parents=True, exist_ok=True)
    run('/bin/cp', '-cRP', str(source), str(destination), timeout=600)
    receipts = helper_receipts(destination)
    leaves, bundles = code_paths(destination)
    expected = {p: entitlements(p) for p in leaves + bundles}
    if any(value.get('com.apple.security.get-task-allow') for value in expected.values()):
        raise ValueError('Input contains a development debugging entitlement')
    print(f"Signing {len(leaves)} native files and {len(bundles)} bundles", flush=True)
    for index, leaf in enumerate(leaves, 1):
        sign(leaf, identity, expected[leaf])
        if index == 1 or index % 10 == 0 or index == len(leaves):
            print(f"Signed native files: {index}/{len(leaves)}", flush=True)
    for bundle in bundles:
        if bundle in receipts:
            update_helper_manifest(bundle)
        sign(bundle, identity, expected[bundle])
        if bundle in receipts:
            renew_helper_receipt(destination, bundle, receipts[bundle], identity)
    run('/usr/bin/codesign', '--verify', '--deep', '--strict', str(destination))
    return {'identity': identity, 'macho_files': len(leaves),
            'app_inventory_sha256': inventory_digest(app_inventory(destination))}


def notarize(app: Path, profile: str, evidence_dir: Path) -> dict:
    evidence_dir.mkdir(parents=True, exist_ok=False)
    archive = evidence_dir / 'submission.zip'
    run('/usr/bin/ditto', '-c', '-k', '--sequesterRsrc', '--keepParent', str(app), str(archive), timeout=600)
    print('Submitting signed app to Apple; waiting for notarization', flush=True)
    result = subprocess.run(
        ['/usr/bin/xcrun', 'notarytool', 'submit', str(archive),
         '--keychain-profile', profile, '--output-format', 'json',
         '--wait', '--timeout', '30m'], capture_output=True, timeout=1900)
    try:
        response = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise ValueError('Notary submission failed; check the local Keychain profile and Apple account') from error
    write_json_atomic(evidence_dir / 'notary-response.json', response)
    if response.get('id'):
        try:
            log = run('/usr/bin/xcrun', 'notarytool', 'log', response['id'],
                      '--keychain-profile', profile)
            write_json_atomic(evidence_dir / 'notary-log.json', json.loads(log.stdout))
        except (subprocess.SubprocessError, json.JSONDecodeError):
            if not result.returncode and response.get('status') == 'Accepted':
                raise ValueError('Accepted submission log could not be saved; inspect it before distribution')
    if result.returncode or response.get('status') != 'Accepted':
        raise ValueError(f'Apple did not accept the submission: {response.get("status")}')
    run('/usr/bin/xcrun', 'stapler', 'staple', str(app))
    run('/usr/bin/xcrun', 'stapler', 'validate', str(app))
    run('/usr/bin/codesign', '--verify', '--deep', '--strict', str(app))
    run('/usr/sbin/spctl', '--assess', '--type', 'execute', '--verbose=4', str(app))
    return response


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--app', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--identity', required=True)
    parser.add_argument('--keychain-profile', default='aetherflow-notary')
    parser.add_argument('--sign-only', action='store_true', help='prepare signed copy without claiming notarization')
    args = parser.parse_args()
    app = args.app.resolve(strict=True)
    destination = args.output.absolute()
    report = sign_copy(app, destination, args.identity)
    report['notarization'] = 'not submitted'
    if not args.sign_only:
        report['notarization'] = notarize(
            destination, args.keychain_profile, destination.with_suffix('.notary'))
    report['final_app_inventory_sha256'] = inventory_digest(app_inventory(destination))
    write_json_atomic(destination.with_suffix('.signing.json'), report)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
