"""Package the inline expression patch without changing prior builds."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root = Path(__file__).resolve().parents[1]
out = root / 'out/prototype'
assert json.loads((out / 'gpu-workspace-runtime.log').read_text())['status'] == 'pass'
base = out / 'AetherFlow Node Selection Update.app'
app = out / 'AetherFlow Workspace Runtime Update.app'
if app.exists():
    raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp', '-cRP', str(base), str(app)], check=True)
target = app / 'Contents/MacOS/aetherflow-studio'
shutil.copy2(root / 'target/release/aetherflow-studio', target.with_suffix('.new'))
os.replace(target.with_suffix('.new'), target)
info = app / 'Contents/Info.plist'
data = plistlib.loads(info.read_bytes())
data.update(CFBundleIdentifier='org.aetherflow.studio.workspaceruntimeupdate',
    CFBundleName='AetherFlow Workspace Runtime Update', CFBundleDisplayName='AetherFlow Workspace Runtime Update',
    CFBundleShortVersionString='0.66.0', CFBundleVersion='660')
info.write_bytes(plistlib.dumps(data))
for name in ['NODE-CANVAS.md', 'EXPRESSIONS.md', 'NEXT-VERSION-HANDOFF.md', 'NEXT-VERSION-ROADMAP.md', 'USER-GUIDE.md', 'RUNTIME-MANAGER.md']:
    shutil.copy2(root / 'docs' / name, app / 'Contents/Resources' / name)
subprocess.run(['codesign', '--force', '--deep', '--sign', '-', str(app)], check=True)
subprocess.run(['codesign', '--verify', '--deep', '--strict', str(app)], check=True)
print(app)
