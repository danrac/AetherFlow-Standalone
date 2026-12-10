"""Package 3D modifiers without replacing older applications."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root=Path(__file__).resolve().parents[1];out=root/'out/prototype'
assert json.loads((root/'out/validation-report.json').read_text())['status']=='pass'
assert json.loads((out/'gpu-properties-camera-082.log').read_text())['status']=='pass'
app=out/'AetherFlow Properties Camera 0.82.app'
if app.exists():raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow 3D Detail 0.81.2.app'),str(app)],check=True)
for name in ['aetherflow-studio','afs-bridge','afs-movie']:
 dest=app/'Contents/MacOS'/name;shutil.copy2(root/'target/release'/name,dest.with_suffix('.new'));os.replace(dest.with_suffix('.new'),dest)
info=app/'Contents/Info.plist';data=plistlib.loads(info.read_bytes());data.update(CFBundleIdentifier='org.aetherflow.studio.propertiescamera82',CFBundleName='AetherFlow Properties Camera',CFBundleDisplayName='AetherFlow Properties Camera',CFBundleShortVersionString='0.82.0',CFBundleVersion='820');info.write_bytes(plistlib.dumps(data))
for name in ['SOURCE-PROPERTIES-CAMERA-082.md','MODIFIERS-3D-081.md','MODIFIER-KEYFRAMES-080.md','SOURCE-PROPERTIES-079.md','INTERFACE-REFINEMENTS-078.md','LAYER-MODIFIERS-077.md','LAYER-STACK-SHORTCUTS-076.md','ANIMATION-SHORTCUTS-075.md','TIMELINE-SHORTCUTS-074.md','COMPOSITION-3D-CONTROLS-073.md','CAPTION-LAYOUT-072.md','TIMELINE-VIEWERS-071.md','EDITOR-REFINEMENTS-070.md','RUNTIME-MANAGER.md','NEXT-VERSION-HANDOFF.md','NEXT-VERSION-ROADMAP.md']:shutil.copy2(root/'docs'/name,app/'Contents/Resources'/name)
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
