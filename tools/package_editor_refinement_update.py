"""Package editor refinements without replacing older applications."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root=Path(__file__).resolve().parents[1];out=root/'out/prototype'
assert json.loads((root/'out/validation-report.json').read_text())['status']=='pass'
assert json.loads((out/'gpu-editor-refinement.log').read_text())['status']=='pass'
app=out/'AetherFlow Editor Update 0.70.app'
if app.exists():raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Caption Nodes 0.69.app'),str(app)],check=True)
for name in ['aetherflow-studio','afs-bridge']:
 dest=app/'Contents/MacOS'/name;shutil.copy2(root/'target/release'/name,dest.with_suffix('.new'));os.replace(dest.with_suffix('.new'),dest)
info=app/'Contents/Info.plist';data=plistlib.loads(info.read_bytes());data.update(CFBundleIdentifier='org.aetherflow.studio.editorupdate70',CFBundleName='AetherFlow Editor Update',CFBundleDisplayName='AetherFlow Editor Update',CFBundleShortVersionString='0.70',CFBundleVersion='700');info.write_bytes(plistlib.dumps(data))
for name in ['EDITOR-REFINEMENTS-070.md','RUNTIME-MANAGER.md','NEXT-VERSION-HANDOFF.md','NEXT-VERSION-ROADMAP.md']:shutil.copy2(root/'docs'/name,app/'Contents/Resources'/name)
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
