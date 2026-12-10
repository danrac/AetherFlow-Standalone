"""Package the validated solid ground-plane lighting fix; retain older apps."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root=Path(__file__).resolve().parents[1];out=root/'out/prototype'
assert json.loads((root/'out/validation-report.json').read_text())['status']=='pass'
assert json.loads((out/'gpu-solid-ground-suite.log').read_text())['status']=='pass'
app=out/'AetherFlow Solid Lighting 0.86.1.app'
if app.exists():raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Render Quality 0.86.app'),str(app)],check=True)
for name in ['aetherflow-studio','afs-bridge','afs-movie']:
 dest=app/'Contents/MacOS'/name;shutil.copy2(root/'target/release'/name,dest.with_suffix('.new'));os.replace(dest.with_suffix('.new'),dest)
info=app/'Contents/Info.plist';data=plistlib.loads(info.read_bytes());data.update(CFBundleIdentifier='org.aetherflow.studio.solidlighting861',CFBundleName='AetherFlow Solid Lighting',CFBundleDisplayName='AetherFlow Solid Lighting',CFBundleShortVersionString='0.86.1',CFBundleVersion='861');info.write_bytes(plistlib.dumps(data))
for name in ['SOLID-GROUND-LIGHTING.md','RENDER-QUALITY.md','LIVE-TEXT-BEVELS.md','ENVIRONMENT-REFLECTIONS.md','NEXT-VERSION-HANDOFF.md','NEXT-VERSION-ROADMAP.md']:shutil.copy2(root/'docs'/name,app/'Contents/Resources'/name)
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
