"""Local alpha: app and optional generation package stay separate; preserve older builds."""
from pathlib import Path
import shutil,subprocess,plistlib,os
root=Path(__file__).resolve().parents[1];out=root/'out/prototype';app=out/'AetherFlow Material Maps 0.89.app'
assert not app.exists(),'Preserve existing build'
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Generation 0.88.app'),str(app)],check=True)
p=app/'Contents/MacOS/aetherflow-studio';shutil.copy2(root/'target/release/aetherflow-studio',p.with_suffix('.new'));os.replace(p.with_suffix('.new'),p)
p=app/'Contents/Info.plist';d=plistlib.loads(p.read_bytes());d.update(CFBundleIdentifier='org.aetherflow.studio.materialmaps089',CFBundleName='AetherFlow Material Maps',CFBundleDisplayName='AetherFlow Material Maps',CFBundleShortVersionString='0.89',CFBundleVersion='890');p.write_bytes(plistlib.dumps(d))
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
