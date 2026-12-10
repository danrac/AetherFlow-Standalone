"""Package the validated native texture-map workflow; retain older apps."""
from pathlib import Path
import json, os, plistlib, shutil, subprocess
root=Path(__file__).resolve().parents[1];out=root/'out/prototype'
assert json.loads((root/'out/validation-report.json').read_text())['status']=='pass'
assert json.loads((out/'gpu-texture-maps-suite.log').read_text())['status']=='pass'
app=out/'AetherFlow Texture Maps 0.87.app'
if app.exists():raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Solid Lighting 0.86.1.app'),str(app)],check=True)
for name in ['aetherflow-studio','afs-bridge','afs-movie']:
 dest=app/'Contents/MacOS'/name;shutil.copy2(root/'target/release'/name,dest.with_suffix('.new'));os.replace(dest.with_suffix('.new'),dest)
info=app/'Contents/Info.plist';data=plistlib.loads(info.read_bytes());data.update(CFBundleIdentifier='org.aetherflow.studio.texturemaps87',CFBundleName='AetherFlow Texture Maps',CFBundleDisplayName='AetherFlow Texture Maps',CFBundleShortVersionString='0.87',CFBundleVersion='87');info.write_bytes(plistlib.dumps(data))
for name in ['GENERATIVE-MATERIAL-NODES.md','SOLID-GROUND-LIGHTING.md','RENDER-QUALITY.md','LIVE-TEXT-BEVELS.md','ENVIRONMENT-REFLECTIONS.md','NEXT-VERSION-HANDOFF.md','NEXT-VERSION-ROADMAP.md']:shutil.copy2(root/'docs'/name,app/'Contents/Resources'/name)
shutil.copy2(out/'texture-maps/texture-maps.afp',app/'Contents/Resources/Texture Maps.afp')
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
