"""Package the validated caption workflow increment, preserving earlier bundles."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root = Path(__file__).resolve().parents[1]
out = root / 'out/prototype'
assert json.loads((root/'out/validation-report.json').read_text())['status'] == 'pass'
assert json.loads((out/'gpu-caption-nodes.log').read_text())['status'] == 'pass'
assert 'test result: ok. 1 passed' in (out/'caption-demo-ui.log').read_text()
app = out/'AetherFlow Caption Nodes 0.69.app'
if app.exists():
    raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp', '-cRP', str(out/'AetherFlow Language Update 0.68.1.app'), str(app)], check=True)
for name in ['aetherflow-studio', 'afs-bridge']:
    dest = app/'Contents/MacOS'/name
    shutil.copy2(root/'target/release'/name, dest.with_suffix('.new'))
    os.replace(dest.with_suffix('.new'), dest)
info = app/'Contents/Info.plist'
data = plistlib.loads(info.read_bytes())
data.update(CFBundleIdentifier='org.aetherflow.studio.captionnodes69', CFBundleName='AetherFlow Caption Nodes', CFBundleDisplayName='AetherFlow Caption Nodes', CFBundleShortVersionString='0.69', CFBundleVersion='690')
info.write_bytes(plistlib.dumps(data))
for name in ['CAPTION-NODES.md', 'NEXT-VERSION-HANDOFF.md', 'NEXT-VERSION-ROADMAP.md']:
    shutil.copy2(root/'docs'/name, app/'Contents/Resources'/name)
fixture = out/'caption-workflow'
demo = app/'Contents/Resources/Examples/Caption Workflow'
demo.mkdir()
magic = b'AETHERFLOW PROJECT 1\n'
project = json.loads((fixture/'localized-captions.afp').read_bytes().removeprefix(magic))
paths = {}
for item in project['assets']:
    if item.get('path'):
        path = Path(item['path'])
        if not path.is_absolute():
            path = fixture/path
        name = item['id'] + path.suffix
        shutil.copy2(path, demo/name)
        item['path'] = name
        paths[item['id']] = name
for track in project['extensions'].get('org.aetherflow.captions.v1', {}).values():
    for published in track['published'].values():
        published['asset']['path'] = paths[published['asset']['id']]
(demo/'localized-captions.afp').write_bytes(magic + json.dumps(project, indent=2).encode())
for image in fixture.glob('Localized*.png'):
    shutil.copy2(image, demo/image.name)
subprocess.run(['codesign', '--force', '--deep', '--sign', '-', str(app)], check=True)
subprocess.run(['codesign', '--verify', '--deep', '--strict', str(app)], check=True)
print(app)
