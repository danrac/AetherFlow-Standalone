"""Normalize private runtime data under Resources and sign a local candidate."""
from pathlib import Path
import plistlib
import shutil
import subprocess

ROOT=Path(__file__).resolve().parents[2]
WEIGHTS={'.safetensors','.gguf','.ggml','.pt','.pth','.ckpt','.onnx','.tflite','.mlmodel','.mlpackage','.mlmodelc','.bin','.npz','.npy','.h5','.hdf5'}
MAGICS={b'\xcf\xfa\xed\xfe',b'\xce\xfa\xed\xfe',b'\xca\xfe\xba\xbe',b'\xca\xfe\xba\xbf'}

def normalize(package):
    app=package/'AetherFlowFluxRuntime.app';contents=app/'Contents'
    runtime=contents/'Resources/runtime'
    if not runtime.exists():
        runtime.mkdir(parents=True)
        source=contents/'MacOS'
        if (source/'bin').is_dir():source=source/'bin'
        for path in list(source.iterdir()):path.rename(runtime/path.name)
        if source.name=='bin':source.rmdir()
        if (runtime/'python').exists():(runtime/'python').rename(runtime/'afs-flux-runtime')
    for directory in sorted((p for p in runtime.rglob('*') if p.is_dir() and p.name in ('tests','test','testing')),key=lambda p:len(p.parts),reverse=True):
        if directory.exists():shutil.rmtree(directory)
    for path in runtime.rglob('*'):
        if path.is_file() and path.suffix.lower() in WEIGHTS:path.unlink()
    # PyInstaller supplies _internal/Python as the private library. Flattening
    # framework aliases duplicates Resources/Versions and makes codesign see an
    # ambiguous bundle; the standalone private library is sufficient.
    framework=runtime/'_internal/Python.framework'
    if framework.exists():shutil.rmtree(framework)
    info=dict(CFBundleIdentifier='org.aetherflow.FluxRuntime',CFBundleName='AetherFlow FLUX Runtime',CFBundleExecutable='afs-flux-runtime',CFBundlePackageType='APPL',CFBundleVersion='1.0.0',CFBundleShortVersionString='1.0.0',LSMinimumSystemVersion='26.2')
    (contents/'Info.plist').write_bytes(plistlib.dumps(info))
    (contents/'MacOS').mkdir(exist_ok=True)
    subprocess.run(['/usr/bin/clang','-Os','-mmacosx-version-min=13.0',str(ROOT/'tools/generation/runtime_launcher.c'),'-o',str(contents/'MacOS/afs-flux-runtime')],check=True)
    for path in runtime.rglob('*'):
        if path.is_file():
            with path.open('rb') as stream:magic=stream.read(4)
            if magic in MAGICS:subprocess.run(['/usr/bin/codesign','--force','--sign','-',str(path)],check=True,capture_output=True)
    for framework in sorted(runtime.rglob('*.framework'),key=lambda p:len(p.parts),reverse=True):
        subprocess.run(['/usr/bin/codesign','--force','--sign','-',str(framework)],check=True,capture_output=True)
    subprocess.run(['/usr/bin/codesign','--force','--sign','-',str(app)],check=True,capture_output=True)
    subprocess.run(['/usr/bin/codesign','--verify','--strict','--deep',str(app)],check=True,capture_output=True)
    return app

if __name__=='__main__':
    import argparse
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--package',type=Path,required=True);args=parser.parse_args();print(normalize(args.package.resolve()))
