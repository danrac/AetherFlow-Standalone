"""Record exact installed dependencies and preserve their supplied redistribution notices."""
from pathlib import Path
import sys,importlib.metadata as metadata,json,hashlib,shutil
ROOT=Path(__file__).resolve().parents[2];OUT=ROOT/'native/roto/notices';OUT.mkdir(exist_ok=True)
inventory=[]
for d in sorted(metadata.distributions(),key=lambda d:d.metadata['Name'].lower()):
 name=d.metadata['Name'];record=dict(name=name,version=d.version,homepage=d.metadata.get('Home-page'),project_urls=d.metadata.get_all('Project-URL') or [],license_files=[])
 folder=OUT/f'{name}-{d.version}'
 for f in d.files or []:
  if any(f.name.lower().startswith(v) for v in ('license','copying','notice','copyright','authors')):
   p=Path(d.locate_file(f))
   if p.is_file():
    folder.mkdir(exist_ok=True);dest=folder/(hashlib.sha256(str(f).encode()).hexdigest()[:8]+'-'+p.name);shutil.copy2(p,dest);record['license_files'].append(str(dest.relative_to(OUT)))
 if not record['license_files'] and d.metadata.get('License'):
  folder.mkdir(exist_ok=True);dest=folder/'METADATA-LICENSE.txt';dest.write_text(d.metadata['License']);record['license_files'].append(str(dest.relative_to(OUT)))
 inventory.append(record)
# CPython and Homebrew-provided support libraries copied by PyInstaller.
for name,base in [('python',Path(sys.base_prefix)),('openssl',Path('/opt/homebrew/opt/openssl@3')),('mpdecimal',Path('/opt/homebrew/opt/mpdecimal')),('sqlite',Path('/opt/homebrew/opt/sqlite')),('xz',Path('/opt/homebrew/opt/xz'))]:
 if base.exists():
  files=[p for p in base.rglob('*') if p.is_file() and p.name.lower().startswith(('license','copying','copyright')) and 'site-packages' not in p.parts]
  for i,p in enumerate(files):
   target=OUT/name/f'{i}-{p.name}';target.parent.mkdir(exist_ok=True);shutil.copy2(p,target)
(ROOT/'native/roto/dependencies.json').write_text(json.dumps(dict(python=sys.version,dependencies=inventory,scope='Installed development/runtime packages; notices include build-only tools. Frozen app includes runtime subset.',caveat='Local alpha. libquadmath LGPL source/relink distribution requirements must be met before external binary publication; see RUNTIME.md.'),indent=2)+'\n')
lines=[f"{d.metadata['Name']}=={d.version}" for d in sorted(metadata.distributions(),key=lambda d:d.metadata['Name'].lower()) if d.metadata['Name'].lower() not in ('sam-2','pip')]
(ROOT/'native/roto/requirements.lock').write_text('\n'.join(lines)+'\n')
print('Recorded',len(inventory),'packages and supplied notices')
