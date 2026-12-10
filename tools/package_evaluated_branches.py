"""Package the evaluated texture-branch alpha without replacing prior builds."""
from pathlib import Path
import os
import plistlib
import shutil
import subprocess

root = Path(__file__).resolve().parents[1]
out = root / "out/prototype"
app = out / "AetherFlow Evaluated Textures 0.92.app"
assert not app.exists(), "Preserve existing build"
subprocess.run(
    ["/bin/cp", "-cRP", str(out / "AetherFlow Mesh Material 0.91.1.app"), str(app)],
    check=True,
)
binary = app / "Contents/MacOS/aetherflow-studio"
staged = binary.with_suffix(".new")
shutil.copy2(root / "target/release/aetherflow-studio", staged)
os.replace(staged, binary)
plist = app / "Contents/Info.plist"
data = plistlib.loads(plist.read_bytes())
data.update(
    CFBundleIdentifier="org.aetherflow.studio.evaluatedtextures092",
    CFBundleName="AetherFlow Evaluated Textures",
    CFBundleDisplayName="AetherFlow Evaluated Textures",
    CFBundleShortVersionString="0.92",
    CFBundleVersion="920",
)
plist.write_bytes(plistlib.dumps(data))
subprocess.run(["codesign", "--force", "--deep", "--sign", "-", str(app)], check=True)
subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], check=True)
print(app)
