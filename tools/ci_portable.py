"""Portable source gates. No GPU/model inference or production network activity.

Dependency acquisition is an explicit build step; every subsequent Cargo command
is offline/locked. This scoped suite compiles all targets but does not claim full
platform, GPU, desktop, helper or provider acceptance. Independent checks keep
running after failures. Any failed gate makes the overall run fail.
"""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import time
from source_inventory import source_paths
from verify_png import verify

ROOT = Path(__file__).resolve().parents[1]


def windows_fmt_commands(metadata):
    # cargo fmt passes every absolute target path to rustfmt in one process.
    # Review 82 exceeds CreateProcess's limit in ordinary Windows checkouts.
    # Use the same workspace roots (including build.rs, tests and examples)
    # and let rustfmt discover modules, without scanning vendored dependencies.
    root = Path(metadata['workspace_root'])
    editions = {}
    for package in metadata['packages']:
        if package['id'] in metadata['workspace_members']:
            for target in package['targets']:
                path = Path(target['src_path']).relative_to(root)
                editions.setdefault(target['edition'], set()).add(str(path))
    if not editions:
        raise RuntimeError('Cargo reported no workspace targets to format')
    for edition, paths in sorted(editions.items()):
        prefix = ['rustfmt', '--edition', edition, '--check']
        batch = []
        for path in sorted(paths):
            # Leave headroom for the rustup proxy and Windows quoting.
            line = subprocess.list2cmdline(prefix + batch + [path])
            if batch and len(line.encode('utf-16-le')) > 16_000:
                yield prefix + batch
                batch = []
            batch.append(path)
        yield prefix + batch


def main():
    if not __debug__:
        raise RuntimeError('Portable PNG verification requires Python assertions')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', required=True)
    args = parser.parse_args()
    out = ROOT / 'out/ci-portable'
    out.mkdir(parents=True, exist_ok=True)
    gates = dict.fromkeys([
        'source_integrity', 'toolchain', 'fetch', 'format', 'all_targets', 'clippy',
        'portable_tests', 'shader_admission', 'executables', 'reference_build',
        'headless_app_startup', 'headless_oracle', 'invalid_frame', 'software_rendering',
        'native_gpu', 'desktop', 'inference', 'full_test_suite',
    ], 'not_run')
    report = dict(status='running', target=args.target, system=platform.platform(),
                  commands=[], gates=gates)
    inventory = {p.relative_to(ROOT).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
                 for p in source_paths(ROOT)}
    report['source_inventory_sha256'] = hashlib.sha256(
        json.dumps(inventory, sort_keys=True).encode()).hexdigest()
    (out / 'source-inventory.json').write_text(json.dumps(inventory, indent=2), encoding='utf-8')
    target = ['--target', args.target]
    failures = []

    @contextmanager
    def gate(name, success='pass'):
        # Keep testing independent gates. A later passing batch or test group
        # must never overwrite a failure or make the overall run successful.
        try:
            yield
        except Exception as error:
            gates[name] = 'fail'
            message = f'{name}: {error!r}'
            failures.append(message)
            print(f'[ci] FAILED {message}', flush=True)
        else:
            if gates[name] != 'fail':
                gates[name] = success

    def run(name, command, expected=0, read_output=False, env=None, stderr=subprocess.STDOUT):
        description = (f'rustfmt --check ({len(command) - 4} targets)'
                       if command[0] == 'rustfmt' else subprocess.list2cmdline(command))
        print(f'[ci] {name}: {description}', flush=True)
        started = time.monotonic()
        # Stream directly to disk: long compile/test output stays bounded in memory.
        log = out / f'{name}.log'
        with log.open('w', encoding='utf-8') as stream:
            result = subprocess.run(command, cwd=ROOT, stdout=stream, stderr=stderr, env=env)
        report['commands'].append(dict(name=name, argv=command, exit_code=result.returncode,
                                       seconds=round(time.monotonic()-started, 3), log=log.name))
        if result.returncode != expected:
            with log.open('rb') as failure:
                failure.seek(max(0, log.stat().st_size - 12000))
                print(failure.read().decode('utf-8', errors='replace'), flush=True)
            raise RuntimeError(f'{name}: exit {result.returncode}, expected {expected}')
        return log.read_text(encoding='utf-8', errors='replace') if read_output else ''

    try:
        with gate('toolchain'):
            run('toolchain', ['rustc', '-Vv'])
        with gate('fetch'):
            run('fetch', ['cargo', 'fetch', '--locked', *target])
        if os.name == 'nt':
            batches = []
            with gate('format'):
                metadata = run('format-metadata', ['cargo', 'metadata', '--offline', '--locked',
                               '--no-deps', '--format-version', '1'], read_output=True, stderr=None)
                batches = list(windows_fmt_commands(json.loads(metadata)))
            for index, batch in enumerate(batches, 1):
                with gate('format'):
                    run(f'format-{index}', batch)
        else:
            with gate('format'):
                run('format', ['cargo', 'fmt', '--all', '--', '--check'])
        locked = ['--offline', '--locked', *target]
        with gate('all_targets'):
            run('all-targets', ['cargo', 'check', *locked, '--all-targets'])
        with gate('clippy'):
            run('clippy', ['cargo', 'clippy', *locked, '--all-targets', '--', '-D', 'warnings'])
        # Native GPU tests remain explicit opt-in. Do not skip a failed GPU test
        # and call it a pass; this is a documented portable subset from the start.
        groups = ['app_profile::tests', 'gpu_backend::tests', 'gpu_context::tests']
        if os.name == 'nt':
            groups.extend(['runtime_locations::tests::settings_', 'capabilities::ipc::windows::tests',
                           'storage::generated_text_durability_tests::windows_',
                           'gpu_scene::dx12::tests', 'gpu_scene::specialize::tests'])
        for group in groups:
            with gate('portable_tests'):
                name = group.replace('::', '-')
                run(name, ['cargo', 'test', *locked, '--lib', group])
                # cargo test exits successfully for a stale filter matching zero tests.
                with (out / f'{name}.log').open(encoding='utf-8', errors='replace') as log:
                    if not any(re.match(r'test result: ok\. [1-9]\d* passed;', line) for line in log):
                        raise RuntimeError(f'{group} did not run any passing tests')
        for test in ['correctness', 'history', 'timeline', 'expressions', 'scripting']:
            with gate('portable_tests'):
                run(test, ['cargo', 'test', *locked, '--test', test])
        with gate('shader_admission', 'pass; enrolled WGSL/Naga/ABI only'):
            run('gpu_shader_admission', ['cargo', 'test', *locked, '--test', 'gpu_shader_admission'])
        with gate('portable_tests'):
            run('headless-protocol', ['cargo', 'test', *locked, '--bin', 'afs-bridge'])
        with gate('executables'):
            run('release', ['cargo', 'build', *locked, '--release', '--bins'])
        with gate('reference_build'):
            run('reference-build', ['cargo', 'build', *locked, '--release', '--example', 'ci_reference'])
        suffix = '.exe' if os.name == 'nt' else ''
        release = ROOT / os.environ.get('CARGO_TARGET_DIR', 'target') / args.target / 'release'
        binary = release / ('afs' + suffix)
        studio = binary.with_name('aetherflow-studio' + suffix)
        reference = release / 'examples' / ('ci_reference' + suffix)
        # Never execute stale binaries from an earlier successful build.
        if gates['executables'] == 'pass':
            with gate('headless_app_startup', 'pass; invalid backend refused before native initialization'):
                invalid_backend_env = dict(os.environ, AETHERFLOW_GPU_BACKEND='metal' if os.name == 'nt' else 'dx12')
                invalid_backend_env.pop('AETHERFLOW_LOCAL_TEST_PROFILE', None)
                startup = run('headless-invalid-backend', [str(studio)], expected=2,
                              read_output=True, env=invalid_backend_env)
                assert 'GPU backend configuration:' in startup, 'missing GPU backend refusal'
        with tempfile.TemporaryDirectory(prefix='headless-', dir=out) as work:
            work = Path(work)
            if gates['reference_build'] == 'pass':
                with gate('headless_oracle', 'pass; explicit CPU reference, not GPU rendering'):
                    frames = work / 'frames'
                    run('headless-reference', [str(reference), str(frames)])
                    comparison = verify(frames)
                    (out / 'headless-comparison.json').write_text(json.dumps(comparison, indent=2), encoding='utf-8')
            if gates['executables'] == 'pass':
                with gate('invalid_frame'):
                    invalid = run('invalid-frame', [str(binary), 'render', 'examples/two-solids.json',
                                  '--frames', '24', '--output', str(work / 'invalid')], 1, read_output=True)
                    assert json.loads(invalid)['code'] == 'TIME_OUT_OF_RANGE', 'unexpected frame error'
                    assert not list((work / 'invalid').glob('frame-*')), 'invalid frame was written'
        report['status'] = 'pass'
    except Exception as error:
        failures.append(repr(error))
    finally:
        final_inventory = {p.relative_to(ROOT).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
                           for p in source_paths(ROOT)}
        gates['source_integrity'] = 'pass' if final_inventory == inventory else 'fail'
        if final_inventory != inventory:
            failures.append('Source changed during validation')
            report['changed_sources'] = sorted(name for name in inventory.keys() | final_inventory.keys()
                                                if inventory.get(name) != final_inventory.get(name))
        if failures or report['status'] != 'pass':
            report['status'] = 'fail'
            report['error'] = '\n'.join(failures)
        (out / 'report.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
        if summary := os.environ.get('GITHUB_STEP_SUMMARY'):
            with open(summary, 'a', encoding='utf-8') as stream:
                print(f"### Portable checks — {report['status']}\n\nGate | Result\n--- | ---", file=stream)
                for name, result in gates.items():
                    print(f'{name} | {result}', file=stream)
    print(json.dumps(report, indent=2), flush=True)
    return 0 if report['status'] == 'pass' else 1


if __name__ == '__main__':
    sys.exit(main())
