"""Copy explicit local model sources into the standalone package; never mutate sources."""
from pathlib import Path
import argparse,subprocess,hashlib,json,shutil,sys
p=argparse.ArgumentParser();p.add_argument('--image',type=Path,required=True);p.add_argument('--hdri',type=Path,required=True);p.add_argument('--output',type=Path,default=Path('out/generation-package/models'));a=p.parse_args()
def digest(p):
 h=hashlib.sha256()
 with p.open('rb') as f:
  for b in iter(lambda:f.read(1048576),b''):h.update(b)
 return h.hexdigest()
for source,name in [(a.image,'z-image-turbo'),(a.hdri,'hdri')]:
 source=source.resolve(strict=True)
 target=a.output/name
 if target.exists():raise SystemExit('Keep installed package intact; choose an empty output')
 target.parent.mkdir(parents=True,exist_ok=True)
 if sys.platform == 'darwin':
  subprocess.run(['/bin/cp','-cRP',str(source),str(target)],check=True)
 else:
  shutil.copytree(source,target,symlinks=True)
 records={}
 for file in sorted(target.rglob('*')):
  if file.is_symlink():raise SystemExit('Package must not depend on source symlinks')
  if file.is_file() and '.cache' not in file.parts:
   records[file.relative_to(target).as_posix()]=digest(file)
 (target/'files.json').write_text(json.dumps(records,sort_keys=True,indent=2))
 print(name,len(records),'verified files',flush=True)
