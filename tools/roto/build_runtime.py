"""Rebuild the pinned offline worker from the already-provisioned isolated environment."""
from pathlib import Path
import argparse,subprocess,os,sys,json
ROOT=Path(__file__).resolve().parents[2]
sys.dont_write_bytecode=True
sys.path.insert(0, str(ROOT/'tools'))
from helper_provenance import build_receipt, source_fingerprint, write_json_atomic
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--distpath',type=Path,default=ROOT/'out/roto-runtime')
parser.add_argument('--workpath',type=Path,default=ROOT/'out/roto-runtime-build/work')
parser.add_argument('--specpath',type=Path,default=ROOT/'out/roto-runtime-build/spec')
parser.add_argument('--skip-notices',action='store_true',help='Do not update tracked dependency/license inventories')
args=parser.parse_args()
args.distpath=args.distpath.expanduser().resolve()
args.workpath=args.workpath.expanduser().resolve()
args.specpath=args.specpath.expanduser().resolve()
if (args.distpath/'afs-roto').exists() or (args.distpath/'afs-roto.build-provenance.json').exists():
 raise SystemExit('Preserving existing Roto runtime/build receipt; select a new --distpath')
source_before=source_fingerprint(ROOT,'roto')
for path in (args.distpath,args.workpath,args.specpath):path.mkdir(parents=True,exist_ok=True)
env=os.environ.copy();env['PYINSTALLER_CONFIG_DIR']=str(args.workpath.parent/'pyinstaller-config');env['PYTHONDONTWRITEBYTECODE']='1'
command=[sys.executable,'-m','PyInstaller','--noconfirm','--onedir','--name','afs-roto','--distpath',str(args.distpath),'--workpath',str(args.workpath),'--specpath',str(args.specpath),'--collect-all','sam2','--collect-all','hydra','--exclude-module','pymatting','--exclude-module','numba','--exclude-module','llvmlite','--exclude-module','scipy','--collect-data','omegaconf','--copy-metadata','SAM-2',str(ROOT/'native/roto/worker.py')]
subprocess.run(command,cwd=ROOT,env=env,check=True)
runtime=args.distpath/'afs-roto'
worker=runtime/'afs-roto'
if source_fingerprint(ROOT,'roto') != source_before:
 raise SystemExit('Roto worker sources changed during the PyInstaller build')
# The source-only CPU matting oracle must not pull an LLVM JIT executable-
# memory probe into the hardened, MPS-only production worker.
for excluded in ('pymatting','numba','llvmlite','scipy'):
 if any(path.name.lower().startswith(excluded) for path in runtime.rglob('*')):
  raise SystemExit(f'Excluded CPU-oracle dependency leaked into runtime: {excluded}')
if not worker.is_file():
 raise SystemExit(f'PyInstaller did not produce the Roto worker: {worker}')
receipt=build_receipt(ROOT,'roto',worker,
 build_command=command,
 toolchain=subprocess.check_output([sys.executable,'-m','PyInstaller','--version'],text=True).strip(),
 runtime_tree=runtime)
if receipt['source_fingerprint'] != source_before:
 raise SystemExit('Roto worker source fingerprint changed while recording build provenance')
receipt_path=args.distpath/'afs-roto.build-provenance.json'
write_json_atomic(receipt_path,receipt)
if not args.skip_notices:
 subprocess.run([sys.executable,str(ROOT/'tools/roto/runtime_notices.py')],cwd=ROOT,check=True)
