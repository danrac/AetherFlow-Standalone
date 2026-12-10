"""Package the tested offline language baseline without replacing earlier apps."""
from pathlib import Path
import json,os,plistlib,shutil,subprocess
root=Path(__file__).resolve().parents[1];out=root/'out/prototype'
assert json.loads((root/'out/validation-report.json').read_text())['status']=='pass'
assert json.loads((out/'gpu-language.log').read_text())['status']=='pass'
assert json.loads((out/'language-fixture/validation.json').read_text())['status']=='pass'
app=out/'AetherFlow Language Update 0.68.1.app'
if app.exists():raise SystemExit('Preserve existing bundle')
subprocess.run(['/bin/cp','-cRP',str(out/'AetherFlow Captions Update.app'),str(app)],check=True)
for name in ['aetherflow-studio','afs-movie','afs-bridge']:
 dest=app/'Contents/MacOS'/name;shutil.copy2(root/'target/release'/name,dest.with_suffix('.new'));os.replace(dest.with_suffix('.new'),dest)
info=app/'Contents/Info.plist';data=plistlib.loads(info.read_bytes());data.update(CFBundleIdentifier='org.aetherflow.studio.languageupdate681',CFBundleName='AetherFlow Language Update',CFBundleDisplayName='AetherFlow Language Update',CFBundleShortVersionString='0.68.1',CFBundleVersion='681');info.write_bytes(plistlib.dumps(data))
language=app/'Contents/Resources/language';language.mkdir()
shutil.copytree(root/'out/language-runtime/afs-language',language/'afs-language')
shutil.copy2(root/'target/release/afs-movie',language/'afs-movie')
for name in ['whisper-tiny','opus-en-es']:shutil.copytree(root/'.tooling/language/models'/name,language/'models'/name)
shutil.copytree(root/'native/language/notices',language/'notices')
for name in ['dependencies.json','model-sources.json','requirements.lock','faster-whisper-lazy-audio.patch']:shutil.copy2(root/'native/language'/name,language/name)
assert not list(language.rglob('*avcodec*')) and not list(language.rglob('*x264*'))
for name in ['LANGUAGE-WORKFLOWS.md','CAPTIONS.md','RUNTIME-MANAGER.md','NEXT-VERSION-HANDOFF.md','NEXT-VERSION-ROADMAP.md']:shutil.copy2(root/'docs'/name,app/'Contents/Resources'/name)
demo=app/'Contents/Resources/Examples/Languages';demo.mkdir();fixture=out/'language-fixture'
project=json.loads((fixture/'languages.afp').read_bytes().removeprefix(b'AETHERFLOW PROJECT 1\n'));paths={}
for item in project['assets']:
 if item.get('path'):
  path=Path(item['path']);shutil.copy2(path,demo/path.name);item['path']=path.name;paths[item['id']]=path.name
for track in project['extensions'].get('org.aetherflow.captions.v1',{}).values():
 for published in track['published'].values():published['asset']['path']=paths[published['asset']['id']]
(demo/'languages.afp').write_bytes(b'AETHERFLOW PROJECT 1\n'+json.dumps(project,indent=2).encode())
for name in ['speech.aiff','speech-delayed.mov','validation.json']:shutil.copy2(fixture/name,demo/name)
subprocess.run(['codesign','--force','--deep','--sign','-',str(app)],check=True)
subprocess.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
print(app)
