"""Package node cache timeline indicator without replacing older applications."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root=Path(__file__).resolve().parents[1];out=root/'out/prototype'
assert json.loads((root/'out/validation-report.json').read_text())['status']=='pass'
assert json.loads((out/'gpu-node-cache-strip.log').read_text())['status']=='pass'
app=out/'AetherFlow Cache Indicator 0.72.1.app'
if app.exists():raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Caption Layout 0.72.app'),str(app)],check=True)
for name in ['aetherflow-studio','afs-bridge']:
 dest=app/'Contents/MacOS'/name;shutil.copy2(root/'target/release'/name,dest.with_suffix('.new'));os.replace(dest.with_suffix('.new'),dest)
info=app/'Contents/Info.plist';data=plistlib.loads(info.read_bytes());data.update(CFBundleIdentifier='org.aetherflow.studio.cacheindicator721',CFBundleName='AetherFlow Cache Indicator',CFBundleDisplayName='AetherFlow Cache Indicator',CFBundleShortVersionString='0.72.1',CFBundleVersion='721');info.write_bytes(plistlib.dumps(data))
for name in ['CAPTION-LAYOUT-072.md','TIMELINE-VIEWERS-071.md','EDITOR-REFINEMENTS-070.md','RUNTIME-MANAGER.md','NEXT-VERSION-HANDOFF.md','NEXT-VERSION-ROADMAP.md']:shutil.copy2(root/'docs'/name,app/'Contents/Resources'/name)
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
