"""Package the validated render-quality increment; retain older apps."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root=Path(__file__).resolve().parents[1];out=root/'out/prototype'
assert json.loads((root/'out/validation-report.json').read_text())['status']=='pass'
assert json.loads((out/'gpu-render-quality-suite.log').read_text())['status']=='pass'
app=out/'AetherFlow Render Quality 0.86.app'
if app.exists():raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Text Bevels 0.85.app'),str(app)],check=True)
for name in ['aetherflow-studio','afs-bridge','afs-movie']:
 dest=app/'Contents/MacOS'/name;shutil.copy2(root/'target/release'/name,dest.with_suffix('.new'));os.replace(dest.with_suffix('.new'),dest)
info=app/'Contents/Info.plist';data=plistlib.loads(info.read_bytes());data.update(CFBundleIdentifier='org.aetherflow.studio.renderquality86',CFBundleName='AetherFlow Render Quality',CFBundleDisplayName='AetherFlow Render Quality',CFBundleShortVersionString='0.86',CFBundleVersion='86');info.write_bytes(plistlib.dumps(data))
for name in ['RENDER-QUALITY.md','LIVE-TEXT-BEVELS.md','ENVIRONMENT-REFLECTIONS.md','NEXT-VERSION-HANDOFF.md','NEXT-VERSION-ROADMAP.md']:shutil.copy2(root/'docs'/name,app/'Contents/Resources'/name)
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
