"""Build a relocatable offline worker; run in the isolated runtime environment."""
from pathlib import Path
import subprocess,sys,os,hashlib,importlib.metadata,difflib
root=Path(__file__).resolve().parents[2]
# Upstream's decoder is optional for array input, but imports PyAV eagerly.
# Defer only those imports; the application supplies PCM through its native helper.
audio=Path(importlib.metadata.distribution('faster-whisper').locate_file('faster_whisper/audio.py'))
source=audio.read_text()
if '# AetherFlow lazy optional decoder' not in source:
    assert hashlib.sha256(source.encode()).hexdigest()=='60a1d8638f718cbf6d245aed3e5a5aa61c1f822a0b0fe9b48a7c928d47c23909'
    patched=source.replace('import av\n','# AetherFlow lazy optional decoder\n')
    patched=patched.replace('    resampler = av.audio', '    import av\n    resampler = av.audio',1)
    patched=patched.replace('    iterator = iter(frames)','    import av\n    iterator = iter(frames)',1)
    patched=patched.replace('    fifo = av.audio','    import av\n    fifo = av.audio',1)
    (root/'native/language/faster-whisper-lazy-audio.patch').write_text(''.join(difflib.unified_diff(source.splitlines(True),patched.splitlines(True),fromfile='faster_whisper/audio.py',tofile='faster_whisper/audio.py')))
    audio.write_text(patched)
env=dict(os.environ,PYINSTALLER_CONFIG_DIR=str(root/'.tooling/language/pyinstaller-config'))
subprocess.run([sys.executable,'-m','PyInstaller','--noconfirm','--onedir','--name','afs-language','--distpath','out/language-runtime','--workpath','.tooling/language/pyinstaller','--specpath','.tooling/language','--collect-all','faster_whisper','--collect-all','ctranslate2','--collect-all','sentencepiece','--exclude-module','av','--exclude-module','torch','--exclude-module','transformers','native/language/worker.py'],cwd=root,env=env,check=True)
