"""Offline AFS-001 validation entry point. Writes reports only in this checkout."""
from pathlib import Path
import datetime
import hashlib
import json
import os
import platform
import subprocess
import sys
from verify_png import verify

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'out'
OUT.mkdir(exist_ok=True)
os.chdir(ROOT)
commands = []

def run(args, name, expected=0):
    result = subprocess.run(args, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    (OUT / (name + '.log')).write_text(result.stdout)
    commands.append({'argv': args, 'exit_code': result.returncode, 'expected_exit': expected, 'log': name + '.log'})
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
    run(['sh', 'tools/cargo.sh', 'fmt', '--check'], 'format')
    run(['sh', 'tools/cargo.sh', 'clippy', '--offline', '--locked', '--all-targets', '--', '-D', 'warnings'], 'lint')
    test_log = run(['sh', 'tools/cargo.sh', 'test', '--offline', '--locked'], 'tests')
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
    sources = sorted(p for p in ROOT.rglob('*') if p.is_file() and p.relative_to(ROOT).parts[0] not in {'.git', '.tooling', 'target', 'out'} and '__pycache__' not in p.parts)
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
print(json.dumps({k: report[k] for k in ['task', 'status', 'gates']}, indent=2))
sys.exit(0 if report['status'] == 'pass' else 1)
