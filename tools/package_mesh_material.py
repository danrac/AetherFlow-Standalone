"""Local alpha: app and optional generation package stay separate; preserve older builds."""
from pathlib import Path
import shutil,subprocess,plistlib,os
root=Path(__file__).resolve().parents[1];out=root/'out/prototype';app=out/'AetherFlow Mesh Material 0.91.1.app'
assert not app.exists(),'Preserve existing build'
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Normal Maps 0.90.app'),str(app)],check=True)
p=app/'Contents/MacOS/aetherflow-studio';shutil.copy2(root/'target/release/aetherflow-studio',p.with_suffix('.new'));os.replace(p.with_suffix('.new'),p)
p=app/'Contents/Info.plist';d=plistlib.loads(p.read_bytes());d.update(CFBundleIdentifier='org.aetherflow.studio.meshmaterial0911',CFBundleName='AetherFlow Mesh Material',CFBundleDisplayName='AetherFlow Mesh Material',CFBundleShortVersionString='0.91.1',CFBundleVersion='911');p.write_bytes(plistlib.dumps(d))
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
