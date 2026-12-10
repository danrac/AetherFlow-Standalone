"""Record supplied notices and exact dependency/model versions for this local package."""
from pathlib import Path
import importlib.metadata as m,sys,json,hashlib,shutil
root=Path(__file__).resolve().parents[2];out=root/'native/language/notices';out.mkdir(exist_ok=True)
excluded={'av','torch','transformers','safetensors','sympy','mpmath','networkx','jinja2','markupsafe','regex'}
records=[]
for d in sorted(m.distributions(),key=lambda d:d.metadata['Name'].lower()):
 name=d.metadata['Name'];record={'name':name,'version':d.version,'build_only':name.lower() in excluded or name.lower().startswith(('pyinstaller','pip','setuptools')),'license':d.metadata.get('License-Expression') or d.metadata.get('License'),'urls':d.metadata.get_all('Project-URL') or [],'notices':[]}
 if name.lower() not in excluded:
  for f in d.files or []:
   if f.name.lower().startswith(('license','copying','notice','copyright','thirdpartynotice')):
    p=Path(d.locate_file(f))
    if p.is_file():
     target=out/name/(hashlib.sha256(str(f).encode()).hexdigest()[:8]+'-'+p.name);target.parent.mkdir(exist_ok=True);shutil.copy2(p,target);record['notices'].append(str(target.relative_to(out)))
 records.append(record)
(root/'native/language/dependencies.json').write_text(json.dumps({'python':sys.version,'dependencies':records,'scope':'Installed development packages; av, torch and transformers are deliberately excluded from the frozen runtime.'},indent=2)+'\n')
(root/'native/language/requirements.lock').write_text('\n'.join(f"{r['name']}=={r['version']}" for r in records if r['name'].lower()!='pip')+'\n')
models=root/'.tooling/language/models';manifest=json.loads((models/'sources.json').read_text())
for name in ['whisper-tiny','opus-en-es']:
 manifest.append({'package_directory':name,'files':{p.name:{'bytes':p.stat().st_size,'sha256':hashlib.sha256(p.read_bytes()).hexdigest()} for p in sorted((models/name).iterdir()) if p.is_file()}})
(root/'native/language/model-sources.json').write_text(json.dumps(manifest,indent=2)+'\n')
# Include CPython and copied system dependency notices; no Homebrew runtime path is required.
for name,base in [('python',Path(sys.base_prefix)),('openssl',Path('/opt/homebrew/opt/openssl@3')),('mpdecimal',Path('/opt/homebrew/opt/mpdecimal')),('xz',Path('/opt/homebrew/opt/xz'))]:
 if base.exists():
  for i,p in enumerate(p for p in base.rglob('*') if p.is_file() and p.name.lower().startswith(('license','copying','copyright')) and 'site-packages' not in p.parts):
   target=out/name/f'{i}-{p.name}';target.parent.mkdir(exist_ok=True);shutil.copy2(p,target)
print('Recorded',len(records),'installed packages and pinned model hashes')
