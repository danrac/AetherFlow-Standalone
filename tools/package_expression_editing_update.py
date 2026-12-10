"""Package the inline expression patch without changing prior builds."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root = Path(__file__).resolve().parents[1]
out = root / 'out/prototype'
assert json.loads((out / 'gpu-expression-editing.log').read_text())['status'] == 'pass'
base = out / 'AetherFlow Inline Expressions Update.app'
app = out / 'AetherFlow Expression Editing Update.app'
if app.exists():
    raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp', '-cRP', str(base), str(app)], check=True)
target = app / 'Contents/MacOS/aetherflow-studio'
shutil.copy2(root / 'target/release/aetherflow-studio', target.with_suffix('.new'))
os.replace(target.with_suffix('.new'), target)
info = app / 'Contents/Info.plist'
data = plistlib.loads(info.read_bytes())
data.update(CFBundleIdentifier='org.aetherflow.studio.expressioneditingupdate',
    CFBundleName='AetherFlow Expression Editing Update', CFBundleDisplayName='AetherFlow Expression Editing Update',
    CFBundleShortVersionString='0.64.3', CFBundleVersion='643')
info.write_bytes(plistlib.dumps(data))
for name in ['EXPRESSIONS.md', 'NEXT-VERSION-HANDOFF.md']:
    shutil.copy2(root / 'docs' / name, app / 'Contents/Resources' / name)
subprocess.run(['codesign', '--force', '--deep', '--sign', '-', str(app)], check=True)
subprocess.run(['codesign', '--verify', '--deep', '--strict', str(app)], check=True)
print(app)
