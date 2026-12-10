"""Package the validated local camera authoring update without replacing older app bundles."""
from pathlib import Path
import hashlib, json, os, plistlib, re, shutil, subprocess
ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'out/prototype'
APP = OUT / 'AetherFlow Camera Authoring Update.app'
BASE = OUT / 'AetherFlow GPU Scene Update.app'
if APP.exists():
    raise SystemExit('Preserve existing build; use a new bundle name for another update')
subprocess.run(['/bin/cp', '-cRP', str(BASE), str(APP)], check=True)
for name in ['aetherflow-studio', 'afs-bridge', 'afs-movie']:
    dest = APP / 'Contents/MacOS' / name
    shutil.copy2(ROOT / 'target/release' / name, dest.with_suffix('.new'))
    os.replace(dest.with_suffix('.new'), dest)
info = APP / 'Contents/Info.plist'
p = plistlib.loads(info.read_bytes())
p.update(CFBundleIdentifier='org.aetherflow.studio.cameraauthoringupdate',
         CFBundleName='AetherFlow Camera Authoring Update', CFBundleDisplayName='AetherFlow Camera Authoring Update',
         CFBundleShortVersionString='0.42.0', CFBundleVersion='420')
p['CFBundleDocumentTypes'] = [dict(CFBundleTypeName='AetherFlow Project', CFBundleTypeRole='Editor',
    LSHandlerRank='Alternate', LSItemContentTypes=['org.aetherflow.project'])]
p['UTExportedTypeDeclarations'] = [dict(UTTypeIdentifier='org.aetherflow.project',
    UTTypeDescription='AetherFlow Project', UTTypeConformsTo=['public.data'],
    UTTypeTagSpecification={'public.filename-extension':['afp','aetherflow']})]
info.write_bytes(plistlib.dumps(p))
resources = APP / 'Contents/Resources'
for name in ['GPU-SCENE.md', 'EDITOR-CAMERA.md', 'NATIVE-PRIMITIVES.md', 'EXPRESSIONS.md', 'LIVE-SCRIPTING.md', 'RECOVERY.md', 'NEXT-VERSION-HANDOFF.md', 'FOUNDATIONS-UPDATE.md', 'NEXT-VERSION-ROADMAP.md', 'ADR-NEXT-VERSION-CONTRACTS.md', 'SURFACE-LIGHTING.md']:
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
shutil.copy2(ROOT/'examples/native-primitives.afp', resources/'Examples/native-primitives.afp')
shutil.copy2(ROOT/'out/gpu/mesh-scenes/authored-camera.afp', resources/'Examples/authored-camera.afp')
shutil.copy2(ROOT/'examples/expression-motion.afp', resources/'Examples/expression-motion.afp')
shutil.copytree(ROOT/'examples/scripts', resources/'Examples/scripts', dirs_exist_ok=True)
subprocess.run(['/usr/bin/codesign','--force','--deep','--sign','-',str(APP)],check=True)
subprocess.run(['/usr/bin/codesign','--verify','--deep','--strict',str(APP)],check=True)
def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()
sources = [p for directory in ['src','native','tests','shaders'] for p in (ROOT/directory).rglob('*')
           if p.is_file() and p.suffix in ['.rs','.swift','.wgsl','.py','.json']]
manifest = dict(version='0.42.0', sources={str(p.relative_to(ROOT)):digest(p) for p in sources},
    executables={p.name:digest(p) for p in (APP/'Contents/MacOS').iterdir() if p.is_file()},
    tests=sum(map(int,re.findall(r'test result: ok\. (\d+) passed',(ROOT/'out/tests.log').read_text()))),
    gpu='PASS: out/prototype/gpu-camera-authoring.log and out/gpu/mesh-scenes/report.json; bounded mesh scene accelerated.',
    ui='NOT RUN: native mouse/trackpad acceptance for this build', windows='NOT RUN',
    limitations='Bounded GPU mesh groups; CPU fallback for planes, masks and effects. No AA, PBR, shadows or tracing. Native mouse/Windows/Linux acceptance NOT RUN.')
(OUT/'camera-authoring-update-validation.json').write_text(json.dumps(manifest,indent=2)+'\n')
print(APP)
