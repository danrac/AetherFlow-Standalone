#!/usr/bin/env python3
"""Prepare a model-free notarizable caption runtime and its pinned download catalog.

Stage the wrapper first; sign, notarize and staple it before generating final
release assets. Model weights are never included in these release assets.
"""
from pathlib import Path
import argparse
import gzip
import hashlib
import io
import json
import os
import plistlib
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile

ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools'))
from package_release import app_inventory, macho_minimum_macos, sha256
from build_local_test import _caption_component_owner

APP_REL=Path('afs-language/AetherFlowCaptionRuntime.app')
ASSET_NAME='AetherFlow-Caption-Runtime-1.0.0-macOS-arm64.tar.gz'


def safe_new_output(path):
    path=path.resolve()
    path.relative_to(ROOT/'out')
    if path.exists():raise ValueError(f'Preserving existing output: {path}')
    path.mkdir(parents=True)
    return path


def stage(args):
    output=safe_new_output(args.output)
    payload=output/'payload';payload.mkdir()
    app=payload/APP_REL
    macos=app/'Contents/MacOS'
    macos.mkdir(parents=True)
    runtime=app/'Contents/Resources/runtime'
    shutil.copytree(args.runtime.resolve(),runtime,symlinks=False)
    # copytree flattened PyInstaller's _internal/Python alias to a private
    # regular library. The duplicate framework aliases become an ambiguous
    # bundle for Developer ID signing and are not used by the bootloader.
    private_python=runtime/'_internal/Python'
    framework=runtime/'_internal/Python.framework'
    if framework.exists():
        if not private_python.is_file() or private_python.is_symlink():
            raise ValueError('A standalone private Python library is required before removing framework aliases')
        shutil.rmtree(framework)
    subprocess.run(['/usr/bin/clang','-O2','-Wall','-Wextra','-Werror',str(ROOT/'native/language/caption-launcher.c'),'-o',str(macos/'afs-language')],check=True)
    # Upstream wheels contain VAD weights. They are fetched directly from the
    # primary upstream source during speech installation, never redistributed.
    vad=runtime/'_internal/faster_whisper/assets/silero_vad_v6.onnx'
    if vad.exists():
        expected=next(item['asset'] for item in json.loads((ROOT/'native/language/whisper-downloads.json').read_text()) if item['path'].endswith('/silero_vad_v6.onnx'))
        if sha256(vad)!=expected['sha256']:raise ValueError('Bundled upstream VAD differs from enrolled source')
        vad.unlink()
    # SentencePiece embeds its inference normalizers in the separately fetched
    # .spm models; these packaged tables are only used for training new models.
    for name in ('nfkc.bin','nfkc_cf.bin','nmt_nfkc.bin','nmt_nfkc_cf.bin'):
        table=runtime/'_internal/sentencepiece/package_data'/name
        if table.exists():table.unlink()
    shutil.copy2(args.movie_helper.resolve(),runtime/'afs-movie')
    (app/'Contents/Info.plist').write_bytes(plistlib.dumps({
        'CFBundleIdentifier':'org.aetherflow.captionruntime','CFBundleName':'AetherFlow Caption Runtime',
        'CFBundleExecutable':'afs-language','CFBundlePackageType':'APPL','CFBundleShortVersionString':'1.0.0',
        'CFBundleVersion':'100','LSUIElement':True,'LSMinimumSystemVersion':macho_minimum_macos(app)[0]
    }))
    (app/'Contents/PkgInfo').write_bytes(b'APPL????')
    (payload/'afs-language/afs-language').write_text('#!/bin/sh\nset -eu\nbase=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)\nexec "$base/AetherFlowCaptionRuntime.app/Contents/MacOS/afs-language" "$@"\n')
    (payload/'afs-movie').write_text('#!/bin/sh\nset -eu\nbase=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)\nexec "$base/afs-language/AetherFlowCaptionRuntime.app/Contents/Resources/runtime/afs-movie" "$@"\n')
    os.chmod(payload/'afs-language/afs-language',0o755);os.chmod(payload/'afs-movie',0o755)
    shutil.copytree(ROOT/'native/language/notices',payload/'notices')
    for name in ('dependencies.json','model-sources.json','requirements.lock','faster-whisper-lazy-audio.patch'):
        shutil.copy2(ROOT/'native/language'/name,payload/name)
    for path in payload.rglob('*'):
        if path.is_symlink():raise ValueError(f'Unexpected runtime symlink: {path}')
        if path.is_dir():os.chmod(path,0o755)
        elif path.is_file():os.chmod(path,0o755 if os.access(path,os.X_OK) else 0o644)
        else:raise ValueError('Unexpected runtime special file')
    app_inventory(payload)
    subprocess.run(['/usr/bin/codesign','--force','--sign','-',str(app)],check=True)
    subprocess.run(['/usr/bin/codesign','--verify','--deep','--strict',str(app)],check=True)
    print(json.dumps({'payload':str(payload),'app':str(app),'minimum_macos':macho_minimum_macos(app)[0],
                      'models_included':False,'signing':'ad-hoc staging; sign/notarize/staple before final assets'},indent=2))


def entries_for(payload):
    entries=[]
    for path in sorted(payload.rglob('*')):
        relative=path.relative_to(payload).as_posix()
        if path.is_symlink():raise ValueError(f'Symlink in caption payload: {relative}')
        entry={'path':relative,'kind':'dir' if path.is_dir() else 'file',
               'size':0 if path.is_dir() else path.stat().st_size,
               'mode':stat.S_IMODE(path.stat().st_mode),'sha256':None if path.is_dir() else sha256(path),
               'owner':_caption_component_owner(relative)}
        entries.append(entry)
    return entries



def verify_archived_runtime(archive, temporary_parent, allow_ad_hoc):
    """Require trust checks to survive the exact archive consumers will extract."""
    with tempfile.TemporaryDirectory(prefix='.caption-archive-check-', dir=temporary_parent) as temporary:
        extracted=Path(temporary)
        subprocess.run(['/usr/bin/tar','-xf',str(archive),'-C',str(extracted)],check=True)
        app=extracted/APP_REL
        app_inventory(extracted)
        subprocess.run(['/usr/bin/codesign','--verify','--deep','--strict',str(app)],check=True)
        if not allow_ad_hoc:
            subprocess.run(['/usr/bin/xcrun','stapler','validate',str(app)],check=True)
            subprocess.run(['/usr/sbin/spctl','--assess','--type','execute',str(app)],check=True)


def assets(args):
    payload=args.payload.resolve()
    app=payload/APP_REL
    app_inventory(payload)
    subprocess.run(['/usr/bin/codesign','--verify','--deep','--strict',str(app)],check=True)
    if not args.allow_ad_hoc:
        subprocess.run(['/usr/bin/xcrun','stapler','validate',str(app)],check=True)
        subprocess.run(['/usr/sbin/spctl','--assess','--type','execute',str(app)],check=True)
    output=safe_new_output(args.output)
    entries=entries_for(payload)
    runtime_files=[{'path':entry['path'],'bytes':entry['size'],'sha256':entry['sha256'],'executable':bool(entry['mode']&0o111)} for entry in entries if entry['kind']=='file']
    archive=output/ASSET_NAME
    with archive.open('xb') as target,gzip.GzipFile(filename='',fileobj=target,mode='wb',mtime=0) as compressed,tarfile.open(fileobj=compressed,mode='w|',format=tarfile.USTAR_FORMAT) as tar:
        for entry in entries:
            path=payload/entry['path']
            info=tarfile.TarInfo(entry['path']);info.mode=entry['mode'];info.mtime=0;info.uid=0;info.gid=0
            if entry['kind']=='dir':
                info.type=tarfile.DIRTYPE;tar.addfile(info)
            else:
                info.size=entry['size']
                with path.open('rb') as source:tar.addfile(info,source)
    # Run against a fresh extraction before producing or enrolling any catalog.
    verify_archived_runtime(archive, output, args.allow_ad_hoc)
    model_entries=[{'path':'models','kind':'dir','size':0,'mode':0o755,'sha256':None,'owner':'shared'}]
    whisper=json.loads((ROOT/'native/language/whisper-downloads.json').read_text())
    for directory,owner in [('whisper-tiny','transcribe'),('opus-en-es','translate')]:
        model_entries.append({'path':f'models/{directory}','kind':'dir','size':0,'mode':0o755,'sha256':None,'owner':owner})
    for item in whisper:
        model_entries.append({'path':item['path'],'kind':'file','size':item['asset']['bytes'],'mode':0o644,'sha256':item['asset']['sha256'],'owner':'transcribe'})
    for name,record in json.loads((ROOT/'native/language/opus-output.json').read_text()).items():
        model_entries.append({'path':'models/opus-en-es/'+name,'kind':'file','size':record['bytes'],'mode':0o644,'sha256':record['sha256'],'owner':'translate'})
    all_entries=sorted(entries+model_entries,key=lambda entry:entry['path'])
    if len(all_entries)>512 or sum(entry['size'] for entry in all_entries)>350*1024*1024:
        raise ValueError('Caption package exceeds enrolled runtime bounds')
    manifest={'format':2,'package':'aetherflow-caption-runtime','target_os':'macos','target_arch':'aarch64',
              'components':['transcribe','translate'],'entries':all_entries}
    opus=json.loads((ROOT/'native/language/opus-source.json').read_text())
    catalog={'format':1,'runtime':{'name':'Caption runtime 1.0.0','url':args.base_url.rstrip('/')+'/'+ASSET_NAME,
              'bytes':archive.stat().st_size,'sha256':sha256(archive)},'runtime_files':runtime_files,'whisper':whisper,
             'opus':{'name':'English to Spanish upstream model','url':opus['url'],'bytes':opus['bytes'],'sha256':opus['sha256']},'manifest':manifest}
    catalog_path=output/'download-catalog.json';catalog_path.write_text(json.dumps(catalog,indent=2)+'\n')
    if args.update_source:(ROOT/'native/language/download-catalog.json').write_bytes(catalog_path.read_bytes())
    (output/'SHA256SUMS').write_text(f'{sha256(archive)}  {archive.name}\n{sha256(catalog_path)}  {catalog_path.name}\n')
    print(json.dumps({'archive':str(archive),'bytes':archive.stat().st_size,'sha256':sha256(archive),
                      'catalog':str(catalog_path),'entries':len(all_entries),'installed_bytes':sum(entry['size'] for entry in all_entries),
                      'models_included':False,'minimum_macos':macho_minimum_macos(app)[0],
                      'qualification':'ad-hoc testing' if args.allow_ad_hoc else 'Developer ID; notarization staple assessed'},indent=2))


def main():
    parser=argparse.ArgumentParser(description=__doc__);commands=parser.add_subparsers(dest='command',required=True)
    command=commands.add_parser('stage');command.add_argument('--runtime',type=Path,required=True);command.add_argument('--movie-helper',type=Path,required=True);command.add_argument('--output',type=Path,required=True)
    command=commands.add_parser('assets');command.add_argument('--payload',type=Path,required=True);command.add_argument('--output',type=Path,required=True)
    command.add_argument('--base-url',default='https://github.com/danrac/AetherFlow-Standalone/releases/download/runtime-captions-1.0.0')
    command.add_argument('--allow-ad-hoc',action='store_true');command.add_argument('--update-source',action='store_true')
    args=parser.parse_args();stage(args) if args.command=='stage' else assets(args)


if __name__=='__main__':main()
