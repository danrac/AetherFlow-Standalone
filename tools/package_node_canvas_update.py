"""Package the validated picture-sequence increment, preserving prior apps."""
from pathlib import Path
import hashlib, json, os, plistlib, re, shutil, subprocess
ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'out/prototype'
assert json.loads((OUT/'gpu-node-canvas.log').read_text())['status'] == 'pass', 'GPU validation must pass before packaging'
APP = OUT / 'AetherFlow Node Canvas Update.app'
BASE = OUT / 'AetherFlow Transitions Update.app'
if APP.exists():
    raise SystemExit('Preserve existing build; use a new bundle name for another update')
subprocess.run(['/bin/cp', '-cRP', str(BASE), str(APP)], check=True)
for name in ['aetherflow-studio', 'afs-bridge', 'afs-movie']:
    dest = APP / 'Contents/MacOS' / name
    shutil.copy2(ROOT / 'target/release' / name, dest.with_suffix('.new'))
    os.replace(dest.with_suffix('.new'), dest)
info = APP / 'Contents/Info.plist'
p = plistlib.loads(info.read_bytes())
p.update(CFBundleIdentifier='org.aetherflow.studio.nodecanvasupdate',
         CFBundleName='AetherFlow Node Canvas Update', CFBundleDisplayName='AetherFlow Node Canvas Update',
         CFBundleShortVersionString='0.64.0', CFBundleVersion='640')
p['CFBundleDocumentTypes'] = [dict(CFBundleTypeName='AetherFlow Project', CFBundleTypeRole='Editor',
    LSHandlerRank='Alternate', LSItemContentTypes=['org.aetherflow.project'])]
p['UTExportedTypeDeclarations'] = [dict(UTTypeIdentifier='org.aetherflow.project',
    UTTypeDescription='AetherFlow Project', UTTypeConformsTo=['public.data'],
    UTTypeTagSpecification={'public.filename-extension':['afp','aetherflow']})]
info.write_bytes(plistlib.dumps(p))
resources = APP / 'Contents/Resources'
for name in ['NODE-CANVAS.md','SEQUENCE-TRANSITIONS.md','SEQUENCE-AUDIO.md','TEST-SESSION-061.md','PICTURE-SEQUENCE.md','BATCH-OUTPUTS.md','TEST-SESSION-060.md','RUNTIME-MANAGER.md','TRACKED-ATTACHMENT-WORKFLOW.md','TRACKING-ITEM-VIEWER.md','TRACKING-KEYER.md','TITLE-WORKFLOW.md','USER-GUIDE.md','LIMITATIONS.md','LUMA-KEY.md','ENVIRONMENT-LIGHTING.md','SCENE-LIGHTS.md','LIGHT-CONTROLLER.md','FILL-LIGHT.md','TEXTURE-FILTERING.md','PRIMITIVE-TEXTURES.md','GPU-TEXTURE-CACHE.md','TEXTURE-MAPPING.md','GPU-MESH-TEXTURES.md','MESH-TEXTURES.md','IMPORTED-MESH-NORMALS.md','SMOOTH-PRIMITIVES.md','SCENE-ANTIALIASING.md','LIVE-TEXT3D.md','GPU-SCENE.md', 'EDITOR-CAMERA.md', 'NATIVE-PRIMITIVES.md', 'EXPRESSIONS.md', 'LIVE-SCRIPTING.md', 'RECOVERY.md', 'NEXT-VERSION-HANDOFF.md', 'FOUNDATIONS-UPDATE.md', 'NEXT-VERSION-ROADMAP.md', 'ADR-NEXT-VERSION-CONTRACTS.md', 'SURFACE-LIGHTING.md']:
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

# Collect the outline alongside a native project with relative paths; no font copied.
demo=resources/'Examples/Live Text 3D';demo.mkdir(exist_ok=True)
source=ROOT/'out/gpu/live-text3d/live-title.afp'
raw=source.read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n')
project=json.loads(raw)
for item in project['assets']:
    if item.get('path'):
        asset=Path(item['path'])
        if not asset.is_absolute(): asset=source.parent/asset
        shutil.copy2(asset,demo/asset.name);item['path']=asset.name
(demo/'live-title.afp').write_bytes(b'AETHERFLOW PROJECT 1\n'+json.dumps(project,indent=2).encode())
shutil.copy2(ROOT/'out/gpu/live-text3d/live-title.workflow.json',demo/'live-title.workflow.json')
shutil.copy2(ROOT/'out/gpu/mesh-scenes/smooth.afp',resources/'Examples/smooth-primitives.afp')
shutil.copy2(ROOT/'out/gpu/mesh-scenes/smooth-scaled.afp',resources/'Examples/smooth-scaled.afp')
demo=resources/'Examples/Imported Normals';demo.mkdir(exist_ok=True)
source=ROOT/'out/gpu/mesh-scenes/imported-normals.afp'
project=json.loads(source.read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n'))
for asset in project['assets']:
    if asset.get('path'):
        path=Path(asset['path'])
        if not path.is_absolute(): path=source.parent/path
        shutil.copy2(path,demo/path.name);asset['path']=path.name
(demo/'imported-normals.afp').write_bytes(b'AETHERFLOW PROJECT 1\n'+json.dumps(project,indent=2).encode())
demo=resources/'Examples/Textured Mesh';demo.mkdir(exist_ok=True)
source=ROOT/'out/prototype/textured-mesh/textured.afp'
project=json.loads(source.read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n'))
for asset in project['assets']:
    if asset.get('path'):
        path=Path(asset['path'])
        if not path.is_absolute(): path=source.parent/path
        shutil.copy2(path,demo/path.name);asset['path']=path.name
(demo/'textured.afp').write_bytes(b'AETHERFLOW PROJECT 1\n'+json.dumps(project,indent=2).encode())
for mode in ['repeat','mirror','native-cube','native-sphere','native-cylinder','mip-checker','mip-alpha','mip-npot','mip-gradient']:
    demo=resources/'Examples/Texture Mapping'/mode;demo.mkdir(parents=True,exist_ok=True)
    source=ROOT/'out/prototype/textured-mesh'/f'{mode}.afp'
    project=json.loads(source.read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n'))
    for asset in project['assets']:
        if asset.get('path'):
            path=Path(asset['path'])
            if not path.is_absolute(): path=source.parent/path
            shutil.copy2(path,demo/path.name);asset['path']=path.name
    (demo/f'{mode}.afp').write_bytes(b'AETHERFLOW PROJECT 1\n'+json.dumps(project,indent=2).encode())
for mode in ['fill-cool','fill-only','fill-alpha','fill-roughness-one','controller-start','controller-rotated','native-point','native-animated','native-directional','native-shadow','native-point-shadow','native-unshadowed']:
    shutil.copy2(ROOT/'out/gpu/mesh-scenes'/f'{mode}.afp',resources/'Examples'/f'{mode}.afp')
for mode in ['environment-white','environment-gradient','environment-rotated','environment-hdr','environment-off']:
    demo=resources/'Examples/Environment Lighting'/mode;demo.mkdir(parents=True,exist_ok=True)
    source=ROOT/'out/gpu/mesh-scenes'/f'{mode}.afp'
    project=json.loads(source.read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n'))
    for asset in project['assets']:
        if asset.get('path'):
            path=Path(asset['path'])
            if not path.is_absolute(): path=source.parent/path
            shutil.copy2(path,demo/path.name);asset['path']=path.name
    (demo/f'{mode}.afp').write_bytes(b'AETHERFLOW PROJECT 1\n'+json.dumps(project,indent=2).encode())
demo=resources/'Examples/Luma Key';demo.mkdir(parents=True,exist_ok=True)
source=ROOT/'out/gpu/luma-key/luma-key.afp'
project=json.loads(source.read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n'))
for asset in project['assets']:
    if asset.get('path'):
        path=Path(asset['path'])
        if not path.is_absolute(): path=source.parent/path
        shutil.copy2(path,demo/path.name);asset['path']=path.name
(demo/'luma-key.afp').write_bytes(b'AETHERFLOW PROJECT 1\n'+json.dumps(project,indent=2).encode())
# Collect the tracked footage and durable samples with relative source paths.
demo = resources/'Examples/Tracked Attachment'
demo.mkdir(parents=True, exist_ok=True)
source = ROOT/'out/prototype/tracked-attachment/tracked-attachment.afp'
project = json.loads(source.read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n'))
for item in project['assets']:
    if item.get('path'):
        path = Path(item['path'])
        if not path.is_absolute(): path = source.parent/path
        shutil.copy2(path, demo/path.name)
        item['path'] = path.name
(demo/'tracked-attachment.afp').write_bytes(b'AETHERFLOW PROJECT 1\n'+json.dumps(project,indent=2).encode())
shutil.copy2(source.parent/'tracked-attachment.workflow.json',demo/'tracked-attachment.workflow.json')
shutil.copytree(ROOT/'out/prototype/named-outputs',resources/'Examples/Named Outputs',dirs_exist_ok=True)
shutil.copytree(ROOT/'out/prototype/picture-sequence',resources/'Examples/Picture Sequence',dirs_exist_ok=True)
shutil.copytree(ROOT/'out/prototype/sequence-transition',resources/'Examples/Sequence Transition',dirs_exist_ok=True)
shutil.copytree(ROOT/'out/prototype/node-canvas',resources/'Examples/Node Canvas',dirs_exist_ok=True)
subprocess.run(['/usr/bin/codesign','--force','--deep','--sign','-',str(APP)],check=True)
subprocess.run(['/usr/bin/codesign','--verify','--deep','--strict',str(APP)],check=True)
def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()
sources = [p for directory in ['src','native','tests','shaders'] for p in (ROOT/directory).rglob('*')
           if p.is_file() and p.suffix in ['.rs','.swift','.wgsl','.py','.json']]
manifest = dict(version='0.64.0', sources={str(p.relative_to(ROOT)):digest(p) for p in sources},
    executables={p.name:digest(p) for p in (APP/'Contents/MacOS').iterdir() if p.is_file()},
    tests=sum(map(int,re.findall(r'test result: ok\. (\d+) passed',(ROOT/'out/tests.log').read_text()))),
    gpu='PASS: out/prototype/gpu-node-canvas.log and out/gpu/mesh-scenes/report.json; bounded mesh scene accelerated.',
    ui='NOT RUN: native mouse/trackpad acceptance for this build', windows='NOT RUN',
    limitations='Bounded GPU mesh groups; GPU texture atlas bounded to 4M texels; unsupported/over-limit groups use CPU. One-entry exact atlas upload reuse; CPU atlas assembly still runs. No MTL or UV editor. Live text depth/counters/front-side colors; optional four-sample AA; native point/directional and bounded opaque hard shadows; no bevel, stroke expansion, PBR, reflections or tracing. Native mouse/Windows/Linux acceptance NOT RUN.')
(OUT/'node-canvas-update-validation.json').write_text(json.dumps(manifest,indent=2)+'\n')
print(APP)
