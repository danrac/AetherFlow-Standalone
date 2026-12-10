from pathlib import Path
import shutil, subprocess, plistlib, os
root=Path(__file__).resolve().parents[1];out=root/'out/prototype';app=out/'AetherFlow Project Open 0.87.4.app'
assert not app.exists(), 'Preserve existing bundle'
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Texture Maps 0.87.app'),str(app)],check=True)
p=app/'Contents/MacOS/aetherflow-studio';shutil.copy2(root/'target/release/aetherflow-studio',p.with_suffix('.new'));os.replace(p.with_suffix('.new'),p)
p=app/'Contents/Info.plist';d=plistlib.loads(p.read_bytes());d.update(CFBundleIdentifier='org.aetherflow.studio.projectopen874',CFBundleName='AetherFlow Project Open',CFBundleDisplayName='AetherFlow Project Open',CFBundleShortVersionString='0.87.4',CFBundleVersion='874');p.write_bytes(plistlib.dumps(d))
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
