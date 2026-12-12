#!/usr/bin/env python3
"""Stage a model-free ad-hoc release preview from explicit local resources.

This is a local transition path, not a fresh-clone production builder. It
refreshes source-owned workers/effects and preserves helper attestations.
"""
import argparse
import json
from pathlib import Path
import plistlib
import shutil
import subprocess

import build_local_test as staging
from package_release import app_inventory, inventory_digest, validate_info, macho_minimum_macos


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--template-app', type=Path, required=True)
    parser.add_argument('--roto-helper-app', type=Path, required=True, help='current-source helper built with --without-model')
    parser.add_argument('--camera-helper-app', type=Path)
    parser.add_argument('--skip-build', action='store_true', help='reuse already freshly built release binaries')
    parser.add_argument('--preview-id', required=True, help='unique identifier, preserving existing app/profile/output')
    args = parser.parse_args()
    if not args.skip_build:
        staging.build_binaries()
    profile, _, _, _ = staging.unique_gpu_test_paths(args.preview_id)
    app = staging.ROOT / "out" / f"release-preview-{staging.VERSION}" / args.preview_id / "AetherFlow.app"
    if profile.exists() or app.exists():
        raise SystemExit('Preserving existing preview app/profile; choose a fresh --preview-id')
    # Preflight source/template payloads before allocating the preview profile.
    app_inventory(args.template_app)
    app_inventory(args.roto_helper_app)
    app.parent.mkdir(parents=True, exist_ok=True)
    staging.OUT.mkdir(parents=True, exist_ok=True)
    result = staging.stage_app(
        roto_helper_app=args.roto_helper_app,
        camera_helper_app=args.camera_helper_app,
        profile_root=profile,
        app_destination=app,
        app_name=app.name,
        bundle_id='org.aetherflow.studio',
        template_app=args.template_app,
        manifest_output=staging.OUT / f"release-preview-{args.preview_id}-manifest.json",
    )
    resources = app / 'Contents/Resources'
    shutil.copy2(staging.ROOT / 'DEPENDENCIES.md', resources / 'DEPENDENCIES.md')
    documentation = resources / 'Documentation'
    documentation.mkdir(exist_ok=True)
    for name in ('USER-GUIDE.md', 'RUNTIME-MANAGER.md', 'AUTOMATIC-MODEL-INSTALLATION.md',
                 'CAPTION-DOWNLOADS.md', 'RELEASE-QUALIFICATION-1.02.35.md',
                 'RELEASE-PREPARATION-2026-12-11.md', 'NOTARIZATION.md',
                 'RELEASING.md', 'LIMITATIONS.md'):
        shutil.copy2(staging.ROOT / 'docs' / name, documentation / name)
    metadata = json.loads(subprocess.check_output(
        ['sh', 'tools/cargo.sh', 'metadata', '--offline', '--locked', '--format-version', '1'],
        cwd=staging.ROOT, text=True,
    ))
    for package in metadata['packages']:
        if package['name'] == 'aetherflow-headless':
            continue
        source = Path(package['manifest_path']).parent
        for notice in source.iterdir():
            if notice.is_file() and notice.name.lower().startswith(('license', 'copying', 'notice')):
                destination = resources / 'Licenses' / f"{package['name']}-{package['version']}"
                destination.mkdir(parents=True, exist_ok=True)
                shutil.copy2(notice, destination / notice.name)
    info_path = app / 'Contents/Info.plist'
    info = plistlib.loads(info_path.read_bytes())
    native_minimum, native_minimums = macho_minimum_macos(app)
    info.update(CFBundleName='AetherFlow', CFBundleDisplayName='AetherFlow',
                LSMinimumSystemVersion=native_minimum,
                CFBundleVersion=str(int(''.join(staging.VERSION.split('.')))))
    info_path.write_bytes(plistlib.dumps(info))
    (app / 'Contents/Resources' / staging.MARKER).unlink()
    subprocess.run(['/usr/bin/codesign', '--force', '--sign', '-', str(app)], check=True)
    subprocess.run(['/usr/bin/codesign', '--verify', '--deep', '--strict', str(app)], check=True)
    validate_info(app, staging.VERSION)
    inventory = app_inventory(app)
    result['executables_sha256'] = {
        name: staging.sha256(app / 'Contents/MacOS' / name)
        for name in ('aetherflow-studio', 'afs-bridge', 'afs-movie')
    }
    result['main_executable_sha256'] = result['executables_sha256']['aetherflow-studio']
    result.update(scope='model-free ad-hoc preview; acceptance pending',
                  app_inventory_sha256=inventory_digest(inventory),
                  models_included=False, minimum_macos=native_minimum, native_minimums=native_minimums, template_app=str(args.template_app.resolve()))
    receipt = app.with_suffix('.preview.json')
    receipt.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'app': str(app), 'receipt': str(receipt),
                      'app_inventory_sha256': result['app_inventory_sha256']}, indent=2))


if __name__ == '__main__':
    main()
