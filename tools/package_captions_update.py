"""Package the inline expression patch without changing prior builds."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root = Path(__file__).resolve().parents[1]
out = root / 'out/prototype'
assert json.loads((out / 'gpu-captions-final.log').read_text())['status'] == 'pass'
base = out / 'AetherFlow Workspace Runtime Update.app'
app = out / 'AetherFlow Captions Update.app'
if app.exists():
    raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp', '-cRP', str(base), str(app)], check=True)
target = app / 'Contents/MacOS/aetherflow-studio'
shutil.copy2(root / 'target/release/aetherflow-studio', target.with_suffix('.new'))
os.replace(target.with_suffix('.new'), target)
info = app / 'Contents/Info.plist'
data = plistlib.loads(info.read_bytes())
data.update(CFBundleIdentifier='org.aetherflow.studio.captionsupdate',
    CFBundleName='AetherFlow Captions Update', CFBundleDisplayName='AetherFlow Captions Update',
    CFBundleShortVersionString='0.67.0', CFBundleVersion='670')
info.write_bytes(plistlib.dumps(data))
for name in ['CAPTIONS.md', 'NODE-CANVAS.md', 'EXPRESSIONS.md', 'NEXT-VERSION-HANDOFF.md', 'NEXT-VERSION-ROADMAP.md', 'USER-GUIDE.md', 'RUNTIME-MANAGER.md']:
    shutil.copy2(root / 'docs' / name, app / 'Contents/Resources' / name)
demo = app / 'Contents/Resources/Examples/Captions'
demo.mkdir(exist_ok=True)
source = out / 'caption-demo/captions.afp'
project = json.loads(source.read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n'))
paths = {}
for asset in project['assets']:
    if asset.get('path'):
        media = Path(asset['path'])
        shutil.copy2(media, demo / media.name)
        asset['path'] = media.name
        paths[asset['id']] = media.name
for track in project['extensions'].get('org.aetherflow.captions.v1', {}).values():
    for published in track['published'].values():
        published['asset']['path'] = paths[published['asset']['id']]
(demo / 'captions.afp').write_bytes(b'AETHERFLOW PROJECT 1\n' + json.dumps(project, indent=2).encode())
shutil.copy2(root / 'examples/captions.srt', demo / 'captions.srt')
subprocess.run(['codesign', '--force', '--deep', '--sign', '-', str(app)], check=True)
subprocess.run(['codesign', '--verify', '--deep', '--strict', str(app)], check=True)
print(app)
