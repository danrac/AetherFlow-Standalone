"""Offline AFS-001 validation entry point. Writes reports only in this checkout."""
from pathlib import Path
import datetime
import hashlib
import json
import os
import shlex
import platform
import subprocess
import sys
import tempfile
import time
from verify_png import verify
from source_inventory import source_paths

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'out'
OUT.mkdir(exist_ok=True)
os.chdir(ROOT)
commands = []

def run(args, name, expected=0):
    started = time.monotonic()
    print(f"[validate] START {name}: cwd={ROOT} argv={args}", flush=True)
    result = subprocess.run(args, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    log_path = OUT / (name + '.log')
    log_path.write_text(result.stdout)
    elapsed = time.monotonic() - started
    commands.append({'argv': args, 'exit_code': result.returncode, 'expected_exit': expected, 'log': name + '.log', 'elapsed_seconds': round(elapsed, 3)})
    print(f"[validate] END {name}: exit={result.returncode} duration_s={elapsed:.3f} log={log_path.resolve()}", flush=True)
    if result.returncode != expected:
        print(result.stdout)
        raise RuntimeError(f'{name} failed: {result.returncode}')
    return result.stdout

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

report = {'task': 'AFS-001', 'status': 'running', 'commands': commands,
          'date_utc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
          'python': sys.version,
          'hardware': {'system': platform.system(), 'machine': platform.machine(), 'os': platform.mac_ver()[0],
                       'founder_machine_identity': 'not verified', 'gpu': 'not probed'},
          'gates': {'gpu': 'not run; out of scope', 'windows': 'not run', 'artist_acceptance': 'not run', 'release': 'not run'}}
try:
    run([sys.executable, 'tools/test_source_inventory.py'], 'inventory-tests')
    run([sys.executable, 'tools/test_package_release.py'], 'release-packaging-tests')
    run([sys.executable, 'tools/test_notarize_release.py'], 'notarization-policy-tests')
    run([sys.executable, 'tools/test_package_app_updates.py'], 'app-update-packaging-tests')
    run([sys.executable, 'tools/language/test_prepare_opus.py'], 'caption-source-preparation-tests')
    run([sys.executable, 'tools/language/test_windows_runtime.py'], 'windows-caption-contract-tests')
    run([sys.executable, 'tools/generation/test_flux_cuda_worker.py'], 'flux-cuda-contract-tests')
    run([sys.executable, 'tools/test_distribution_metadata.py'], 'distribution-metadata-tests')
    run([sys.executable, 'tools/test_build_local_test.py'], 'local-app-staging-tests')
    run([sys.executable, 'tools/test_payload_upgrade_rehearsal.py'], 'payload-upgrade-rehearsal')
    run([sys.executable, 'tools/test_fd_closefrom_macos.py'], 'native-fd-close-canary')
    run([sys.executable, 'examples/plugins/camera-solver-job/test_worker.py'], 'camera-job-tests')
    run([sys.executable, 'examples/plugins/roto-brush/test_worker.py'], 'roto-job-tests')
    run([sys.executable, 'tools/roto/test_checkpoint_transport.py'], 'roto-checkpoint-transport-tests')
    roto_python = ROOT / '.tooling/roto/venv/bin/python'
    if roto_python.is_file():
        run([str(roto_python), 'tools/roto/test_broker_stdio.py'], 'roto-broker-stdio-lifecycle-tests')
        run([str(roto_python), '-B', 'tools/roto/test_reference_import_boundary.py'], 'roto-production-import-boundary-tests')
    else:
        commands.append({'argv': ['tools/roto/test_broker_stdio.py'], 'status': 'skipped',
                         'reason': 'pinned Roto development environment is not provisioned'})
        print('[validate] SKIP roto-broker-stdio-lifecycle-tests: pinned Roto development environment is not provisioned', flush=True)
        commands.append({'argv': ['tools/roto/test_reference_import_boundary.py'], 'status': 'skipped',
                         'reason': 'pinned Roto development environment is not provisioned'})
    run([sys.executable, 'tests/test_particle_worker_appearance.py'], 'particle-worker-appearance-tests')
    run([sys.executable, 'tools/generation/test_flux_node_worker.py'], 'flux-worker-contract-tests')
    run([sys.executable, 'tools/generation/test_storyboard_flux.py'], 'flux-storyboard-contract-tests')
    run([sys.executable, 'tools/generation/test_flux_image_output.py'], 'flux-image-output-tests')
    run([sys.executable, 'tools/generation/test_wan_node_worker.py'], 'wan-worker-contract-tests')
    run([sys.executable, 'tools/generation/test_wan_fastmetal.py'], 'wan-fastmetal-contract-tests')
    run([sys.executable, 'tools/generation/test_one_to_all_worker.py'], 'one-to-all-worker-contract-tests')
    run([sys.executable, 'tools/generation/test_one_to_all_geometry.py'], 'one-to-all-geometry-contract-tests')
    run(['sh', 'tools/cargo.sh', 'fmt', '--check'], 'format')
    run(['sh', 'tools/cargo.sh', 'clippy', '--offline', '--locked', '--all-targets', '--', '-D', 'warnings'], 'lint')
    test_args = ['sh', 'tools/cargo.sh', 'test', '--offline', '--locked']
    if sys.platform == 'darwin':
        # Metal initializes CoreFoundation bundle discovery before the first
        # render. Launch test executables from a small directory rather than
        # making that discovery enumerate every file in Cargo's deps folder.
        with tempfile.TemporaryDirectory(prefix='macos-test-runner-', dir=OUT) as directory:
            runner = shlex.join([sys.executable, str(ROOT / 'tools/macos_test_runner.py'), directory])
            runner_args = ['--config', f'target.aarch64-apple-darwin.runner={json.dumps(runner)}',
                           '--config', f'target.x86_64-apple-darwin.runner={json.dumps(runner)}']
            # Stateful subprocess/pipe-owner fixtures need a fresh test process.
            # Run all of them unchanged, then every remaining test; none are omitted.
            transport_group = 'media::frame_server_cancelable_transport_tests'
            transport_log = run(test_args + runner_args + ['--lib', transport_group],
                                'native-frame-server-isolated-tests')
            test_log = run(test_args + runner_args + ['--', '--skip', transport_group], 'tests') + '\n' + transport_log
    else:
        test_log = run(test_args, 'tests')
    run(['sh', 'tools/cargo.sh', 'build', '--offline', '--locked', '--release'], 'build')
    run(['target/release/afs', 'render', 'examples/two-solids.json', '--frames', '0,6,12,23', '--output', 'out/frames'], 'render')
    comparison = verify(OUT / 'frames')
    (OUT / 'pixel-comparison.json').write_text(json.dumps(comparison, indent=2))
    invalid = run(['target/release/afs', 'render', 'examples/two-solids.json', '--frames', '24', '--output', 'out/invalid'], 'invalid-frame', expected=1)
    assert json.loads(invalid)['code'] == 'TIME_OUT_OF_RANGE'
    assert not list((OUT / 'invalid').glob('frame-*'))
    # A second invocation must reproduce the same PNG bytes with pinned encoder.
    run(['target/release/afs', 'render', 'examples/two-solids.json', '--frames', '0,6,12,23', '--output', 'out/repeat'], 'repeat')
    for frame in (0, 6, 12, 23):
        assert digest(OUT / f'frames/frame-{frame:04}.png') == digest(OUT / f'repeat/frame-{frame:04}.png')
    env = dict(os.environ, CARGO_HOME=str(ROOT/'.tooling/cargo'), RUSTUP_HOME=str(ROOT/'.tooling/rustup'))
    report['rustc'] = subprocess.check_output([str(ROOT/'.tooling/cargo/bin/rustc'), '-Vv'], text=True, env=env)
    report['source'] = {'git_head': subprocess.run(['git', 'rev-parse', '--verify', 'HEAD'], capture_output=True, text=True).stdout.strip() or 'uncommitted initial checkout',
                        'branch': subprocess.check_output(['git', 'symbolic-ref', '--short', 'HEAD'], text=True).strip()}
    sources = source_paths(ROOT)
    inventory = {p.relative_to(ROOT).as_posix(): digest(p) for p in sources}
    report['source']['inventory_sha256'] = hashlib.sha256(json.dumps(inventory, sort_keys=True).encode()).hexdigest()
    report['source']['files'] = inventory
    report['source']['build_profile'] = 'release, default Cargo optimization'
    report['binary_sha256'] = digest(ROOT/'target/release/afs')
    report['outputs'] = {p.relative_to(ROOT).as_posix(): digest(p) for p in (OUT/'frames').iterdir()}
    report['tests'] = {'integration_tests': test_log.split('Running tests/correctness')[1].split('Doc-tests')[0] if 'Running tests/correctness' in test_log else test_log,
                       'independent_png_decode': 'pass', 'repeat_png_bytes': 'pass', 'frame_24_refusal': 'pass'}
    report['status'] = 'pass'
except Exception as exc:
    report['status'] = 'fail'
    report['error'] = str(exc)
finally:
    (OUT/'validation-report.json').write_text(json.dumps(report, indent=2))
print(f"[validate] REPORT { (OUT / 'validation-report.json').resolve() }", flush=True)
print(json.dumps({k: report[k] for k in ['task', 'status', 'gates']}, indent=2), flush=True)
sys.exit(0 if report['status'] == 'pass' else 1)
