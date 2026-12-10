"""Package the validated local lighting update without replacing older app bundles."""
from pathlib import Path
import hashlib, json, os, plistlib, re, shutil, subprocess
ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'out/prototype'
APP = OUT / 'AetherFlow Foundations Update.app'
BASE = OUT / 'AetherFlow Lighting Update.app'
if APP.exists():
    raise SystemExit('Preserve existing build; use a new bundle name for another update')
subprocess.run(['/bin/cp', '-cRP', str(BASE), str(APP)], check=True)
for name in ['aetherflow-studio', 'afs-bridge', 'afs-movie']:
    dest = APP / 'Contents/MacOS' / name
    shutil.copy2(ROOT / 'target/release' / name, dest.with_suffix('.new'))
    os.replace(dest.with_suffix('.new'), dest)
info = APP / 'Contents/Info.plist'
p = plistlib.loads(info.read_bytes())
p.update(CFBundleIdentifier='org.aetherflow.studio.foundationsupdate',
         CFBundleName='AetherFlow Foundations Update', CFBundleDisplayName='AetherFlow Foundations Update',
         CFBundleShortVersionString='0.35.0', CFBundleVersion='350')
p['CFBundleDocumentTypes'] = [dict(CFBundleTypeName='AetherFlow Project', CFBundleTypeRole='Editor',
    LSHandlerRank='Alternate', LSItemContentTypes=['org.aetherflow.project'])]
p['UTExportedTypeDeclarations'] = [dict(UTTypeIdentifier='org.aetherflow.project',
    UTTypeDescription='AetherFlow Project', UTTypeConformsTo=['public.data'],
    UTTypeTagSpecification={'public.filename-extension':['afp','aetherflow']})]
info.write_bytes(plistlib.dumps(p))
resources = APP / 'Contents/Resources'
for name in ['FOUNDATIONS-UPDATE.md', 'NEXT-VERSION-ROADMAP.md', 'ADR-NEXT-VERSION-CONTRACTS.md', 'SURFACE-LIGHTING.md']:
    shutil.copy2(ROOT / 'docs' / name, resources / name)
shutil.copy2(ROOT / 'DEPENDENCIES.md', resources / 'DEPENDENCIES.md')
registry = ROOT / '.tooling/cargo/registry/src'
for package in registry.glob('*/psd-0.3.5'):
    destination = resources / 'Licenses/psd-0.3.5'
    destination.mkdir(exist_ok=True)
    for source in package.iterdir():
        if source.is_file() and source.name.lower().startswith(('license','notice','copying')):
            shutil.copy2(source, destination / source.name)
shutil.copy2(ROOT/'examples/mesh-materials.afp', resources/'Examples/mesh-materials.afp')
subprocess.run(['/usr/bin/codesign','--force','--deep','--sign','-',str(APP)],check=True)
subprocess.run(['/usr/bin/codesign','--verify','--deep','--strict',str(APP)],check=True)
def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()
sources = [p for directory in ['src','native','tests','shaders'] for p in (ROOT/directory).rglob('*')
           if p.is_file() and p.suffix in ['.rs','.swift','.wgsl','.py','.json']]
manifest = dict(version='0.35.0', sources={str(p.relative_to(ROOT)):digest(p) for p in sources},
    executables={p.name:digest(p) for p in (APP/'Contents/MacOS').iterdir() if p.is_file()},
    tests=sum(map(int,re.findall(r'test result: ok\. (\d+) passed',(ROOT/'out/tests.log').read_text()))),
    native_artwork='PASS: synthetic PSD composite and PDF-compatible AI extraction and native path render',
    gpu='See out/prototype/gpu-foundations.log; mesh lighting uses the CPU compositor.',
    ui='NOT RUN: macOS locked; no mouse-based acceptance for this build', windows='NOT RUN',
    limitations='History/workspaces integrated; native mouse UI NOT RUN. Capability introspection is a history slice. Bridge still owns a separate Session; live Python and recovery not implemented.')
(OUT/'foundations-update-validation.json').write_text(json.dumps(manifest,indent=2)+'\n')
print(APP)
