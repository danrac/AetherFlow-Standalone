"""Portable source gates. No GPU/model inference or production network activity.

Dependency acquisition is an explicit build step; every subsequent Cargo command
is offline/locked. This scoped suite compiles all targets but does not claim full
platform, GPU, desktop, helper or provider acceptance.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import time
from source_inventory import source_paths
from verify_png import verify

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', required=True)
    args = parser.parse_args()
    out = ROOT / 'out/ci-portable'
    out.mkdir(parents=True, exist_ok=True)
    report = dict(status='running', target=args.target, system=platform.platform(),
                  commands=[], gates=dict(all_targets='not_run', portable_tests='not_run',
                    shader_admission='not_run', headless_oracle='not_run', executables='not_run', headless_app_startup='not_run',
                    software_rendering='not_run', native_gpu='not_run', desktop='not_run',
                    inference='not_run', full_test_suite='not_run'))
    inventory = {p.relative_to(ROOT).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
                 for p in source_paths(ROOT)}
    report['source_inventory_sha256'] = hashlib.sha256(
        json.dumps(inventory, sort_keys=True).encode()).hexdigest()
    (out / 'source-inventory.json').write_text(json.dumps(inventory, indent=2), encoding='utf-8')
    target = ['--target', args.target]

    def run(name, command, expected=0, read_output=False, env=None):
        print(f'[ci] {name}: {command}', flush=True)
        started = time.monotonic()
        # Stream directly to disk: long compile/test output stays bounded in memory.
        log = out / f'{name}.log'
        with log.open('w', encoding='utf-8') as stream:
            result = subprocess.run(command, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT, env=env)
        report['commands'].append(dict(name=name, argv=command, exit_code=result.returncode,
                                       seconds=round(time.monotonic()-started, 3), log=log.name))
        if result.returncode != expected:
            with log.open('rb') as failure:
                failure.seek(max(0, log.stat().st_size - 12000))
                print(failure.read().decode('utf-8', errors='replace'), flush=True)
            raise RuntimeError(f'{name}: exit {result.returncode}, expected {expected}')
        return log.read_text(encoding='utf-8', errors='replace') if read_output else ''

    try:
        run('toolchain', ['rustc', '-Vv'])
        run('format', ['cargo', 'fmt', '--all', '--', '--check'])
        run('fetch', ['cargo', 'fetch', '--locked', *target])
        locked = ['--offline', '--locked', *target]
        run('all-targets', ['cargo', 'check', *locked, '--all-targets'])
        report['gates']['all_targets'] = 'pass'
        run('clippy', ['cargo', 'clippy', *locked, '--all-targets', '--', '-D', 'warnings'])
        # Native GPU tests remain explicit opt-in. Do not skip a failed GPU test
        # and call it a pass; this is a documented portable subset from the start.
        for group in ['app_profile::tests', 'gpu_backend::tests', 'gpu_context::tests']:
            run(group.replace('::', '-'), ['cargo', 'test', *locked, '--lib', group])
        # Exercise the normal Windows drive-letter settings path (including
        # replacement) and the platform archive/layout boundary on native MSVC.
        for group in ['runtime_locations::tests::settings_',
                      'caption_runtime::tests::windows_caption_layout',
                      'caption_runtime::tests::package_paths_refuse',
                      'runtime_download::tests::exact_pinned_archive',
                      'runtime_download::tests::archive_inventory_corruption',
                      'software_update::tests']:
            run(group.replace('::', '-'), ['cargo', 'test', *locked, '--lib', group])
        run('software-update-ui', ['cargo', 'test', *locked, '--bin',
                                    'aetherflow-studio', 'release_updates::tests'])
        for test in ['correctness', 'history', 'timeline', 'expressions', 'scripting',
                     'gpu_shader_admission']:
            run(test, ['cargo', 'test', *locked, '--test', test])
        run('headless-protocol', ['cargo', 'test', *locked, '--bin', 'afs-bridge'])
        report['gates']['portable_tests'] = 'pass'
        report['gates']['shader_admission'] = 'pass; enrolled WGSL/Naga/ABI only'
        run('release', ['cargo', 'build', *locked, '--release', '--bins'])
        report['gates']['executables'] = 'pass'
        run('reference-build', ['cargo', 'build', *locked, '--release', '--example', 'ci_reference'])
        suffix = '.exe' if os.name == 'nt' else ''
        binary = ROOT / 'target' / args.target / 'release' / ('afs' + suffix)
        studio = binary.with_name('aetherflow-studio' + suffix)
        invalid_backend_env = dict(os.environ, AETHERFLOW_GPU_BACKEND='metal' if os.name == 'nt' else 'dx12')
        invalid_backend_env.pop('AETHERFLOW_LOCAL_TEST_PROFILE', None)
        startup = run('headless-invalid-backend', [str(studio)], expected=2,
                      read_output=True, env=invalid_backend_env)
        assert 'GPU backend configuration:' in startup
        report['gates']['headless_app_startup'] = 'pass; invalid backend refused before native initialization'

        reference = ROOT / 'target' / args.target / 'release/examples' / ('ci_reference' + suffix)
        # Unique destination: do not accidentally compare stale outputs.
        import tempfile
        with tempfile.TemporaryDirectory(prefix='headless-', dir=out) as work:
            work = Path(work)
            frames = work / 'frames'
            run('headless-reference', [str(reference), str(frames)])
            comparison = verify(frames)
            (out / 'headless-comparison.json').write_text(json.dumps(comparison, indent=2), encoding='utf-8')
            invalid = run('invalid-frame', [str(binary), 'render', 'examples/two-solids.json',
                                            '--frames', '24', '--output', str(work / 'invalid')], 1, read_output=True)
            assert json.loads(invalid)['code'] == 'TIME_OUT_OF_RANGE'
            assert not list((work / 'invalid').glob('frame-*'))
        report['gates']['headless_oracle'] = 'pass; explicit CPU reference, not GPU rendering'
        report['status'] = 'pass'
    except Exception as error:
        report.update(status='fail', error=str(error))
    finally:
        final_inventory = {p.relative_to(ROOT).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
                           for p in source_paths(ROOT)}
        if final_inventory != inventory:
            report.update(status='fail', error='Source changed during validation')
            report['changed_sources'] = sorted(name for name in inventory.keys() | final_inventory.keys()
                                                if inventory.get(name) != final_inventory.get(name))
        (out / 'report.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
    print(json.dumps(report, indent=2), flush=True)
    return 0 if report['status'] == 'pass' else 1


if __name__ == '__main__':
    sys.exit(main())
