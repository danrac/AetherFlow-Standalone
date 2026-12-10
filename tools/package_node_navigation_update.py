"""Package the node navigation/menu patch without changing prior builds."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root = Path(__file__).resolve().parents[1]
out = root / 'out/prototype'
assert json.loads((out / 'gpu-node-navigation.log').read_text())['status'] == 'pass'
base = out / 'AetherFlow Node Canvas Update.app'
app = out / 'AetherFlow Node Navigation Update.app'
if app.exists():
    raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp', '-cRP', str(base), str(app)], check=True)
target = app / 'Contents/MacOS/aetherflow-studio'
shutil.copy2(root / 'target/release/aetherflow-studio', target.with_suffix('.new'))
os.replace(target.with_suffix('.new'), target)
info = app / 'Contents/Info.plist'
data = plistlib.loads(info.read_bytes())
data.update(CFBundleIdentifier='org.aetherflow.studio.nodenavigationupdate',
    CFBundleName='AetherFlow Node Navigation Update', CFBundleDisplayName='AetherFlow Node Navigation Update',
    CFBundleShortVersionString='0.64.1', CFBundleVersion='641')
info.write_bytes(plistlib.dumps(data))
shutil.copy2(root / 'docs/NODE-NAVIGATION-UPDATE.md', app / 'Contents/Resources/NODE-NAVIGATION-UPDATE.md')
subprocess.run(['codesign', '--force', '--deep', '--sign', '-', str(app)], check=True)
subprocess.run(['codesign', '--verify', '--deep', '--strict', str(app)], check=True)
print(app)
