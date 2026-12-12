"""Build the standalone caption worker in an explicitly provisioned environment."""
from pathlib import Path
import argparse
import difflib
import hashlib
import importlib.metadata
import os
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--distpath', type=Path, default=ROOT / 'out/language-runtime')
    parser.add_argument('--workpath', type=Path, default=ROOT / 'out/language-build/work')
    parser.add_argument('--specpath', type=Path, default=ROOT / 'out/language-build/spec')
    args = parser.parse_args()
    audio = Path(importlib.metadata.distribution('faster-whisper').locate_file('faster_whisper/audio.py'))
    source = audio.read_text()
    if '# AetherFlow lazy optional decoder' not in source:
        # The optional decoder import patch may touch only this checkout's
        # explicitly provisioned environment, never a shared/system environment.
        Path(sys.prefix).resolve().relative_to(ROOT)
        assert hashlib.sha256(source.encode()).hexdigest() == '60a1d8638f718cbf6d245aed3e5a5aa61c1f822a0b0fe9b48a7c928d47c23909'
        patched = source.replace('import av\n', '# AetherFlow lazy optional decoder\n')
        patched = patched.replace('    resampler = av.audio', '    import av\n    resampler = av.audio', 1)
        patched = patched.replace('    iterator = iter(frames)', '    import av\n    iterator = iter(frames)', 1)
        patched = patched.replace('    fifo = av.audio', '    import av\n    fifo = av.audio', 1)
        (ROOT / 'native/language/faster-whisper-lazy-audio.patch').write_text(''.join(difflib.unified_diff(source.splitlines(True), patched.splitlines(True), fromfile='faster_whisper/audio.py', tofile='faster_whisper/audio.py')))
        audio.write_text(patched)
    for path in (args.distpath, args.workpath, args.specpath):
        path.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, PYINSTALLER_CONFIG_DIR=str(args.workpath.resolve() / 'config'), PYTHONDONTWRITEBYTECODE='1')
    command = [sys.executable, '-m', 'PyInstaller', '--noconfirm', '--onedir', '--name', 'afs-language',
               '--distpath', str(args.distpath.resolve()), '--workpath', str(args.workpath.resolve()), '--specpath', str(args.specpath.resolve()),
               '--collect-all', 'faster_whisper', '--collect-all', 'ctranslate2', '--collect-all', 'sentencepiece',
               '--add-data', str(ROOT / 'native/language/opus-source.json') + ':.',
               '--hidden-import', 'ctranslate2.converters.opus_mt', '--hidden-import', 'ctranslate2.converters.marian',
               '--exclude-module', 'av', '--exclude-module', 'torch', '--exclude-module', 'transformers',
               str(ROOT / 'native/language/worker.py')]
    subprocess.run(command, cwd=ROOT, env=env, check=True)


if __name__ == '__main__':
    main()
