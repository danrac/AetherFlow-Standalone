"""Package an already-validated local release build. No network or installation."""
from pathlib import Path
import hashlib,json,os,platform,plistlib,shutil,subprocess,zipfile,re
ROOT=Path(__file__).resolve().parents[1];OUT=ROOT/'out/prototype';APP=OUT/'AetherFlow Studio 0.99.app'
ICON=ROOT/'assets/AetherFlowIcon.icns'
ICON_PNG=ROOT/'assets/aetherflow-app-icon.png'
SPLASH=ROOT/'assets/aetherflow-splash.png'
for directory in ['Contents/MacOS','Contents/Resources/Examples','Contents/Resources/Licenses']:(APP/directory).mkdir(parents=True,exist_ok=True)
for name in ['aetherflow-studio','afs-bridge','afs-movie']:
 source=ROOT/'target/release'/name;destination=APP/'Contents/MacOS'/name
 shutil.copy2(source,destination.with_suffix('.new'));os.replace(destination.with_suffix('.new'),destination)
# Build a conventional macOS application bundle. LaunchServices uses the
# package marker and supported-platform declaration to distinguish the GUI
# app from the raw CLI executable in Contents/MacOS; without them a shell
# fallback can leave a Terminal window attached to the process.
(APP/'Contents/Info.plist').write_bytes(plistlib.dumps(dict(CFBundleExecutable='aetherflow-studio',CFBundleIdentifier='org.aetherflow.studio.release099',CFBundleName='AetherFlow Studio 0.99',CFBundleDisplayName='AetherFlow Studio 0.99',CFBundlePackageType='APPL',CFBundleSignature='AETH',CFBundleInfoDictionaryVersion='6.0',CFBundleSupportedPlatforms=['MacOS'],CFBundleIconFile='AetherFlowIcon',CFBundleIconFiles=['AetherFlowIcon'],CFBundleIconName='AetherFlowIcon',CFBundleShortVersionString='0.99.0',CFBundleVersion='99',NSHighResolutionCapable=True,LSMinimumSystemVersion='13.0')))
(APP/'Contents/PkgInfo').write_bytes(b'APPLAETH')
if ICON.exists(): shutil.copy2(ICON, APP/'Contents/Resources/AetherFlowIcon.icns')
if ICON_PNG.exists(): shutil.copy2(ICON_PNG, APP/'Contents/Resources/AetherFlowIcon.png')
if SPLASH.exists(): shutil.copy2(SPLASH, APP/'Contents/Resources/aetherflow-splash.png')
for name in ['editor-demo.json','color-rhythms.json','interaction-stress.json','build_animation.py','media-playground.json','timeline-playground.json']:
 shutil.copy2(ROOT/'examples'/name,APP/'Contents/Resources/Examples'/name)
shutil.copytree(ROOT/'examples/media',APP/'Contents/Resources/Examples/media',dirs_exist_ok=True)
shutil.copy2(ROOT/'DEPENDENCIES.md',APP/'Contents/Resources/DEPENDENCIES.md')
meta=json.loads(subprocess.check_output(['sh','tools/cargo.sh','metadata','--offline','--locked','--format-version','1'],cwd=ROOT))
for package in meta['packages']:
 if package['name']=='aetherflow-headless':continue
 parent=Path(package['manifest_path']).parent
 for path in parent.iterdir():
  if path.is_file() and path.name.lower().startswith(('license','copying','notice')):
   dest=APP/'Contents/Resources/Licenses'/f"{package['name']}-{package['version']}"/path.name;dest.parent.mkdir(exist_ok=True);shutil.copy2(path,dest)
if platform.system()=='Darwin':
 subprocess.run(['/usr/bin/codesign','--force','--sign','-',str(APP)],check=True)
 check=subprocess.run(['/usr/bin/codesign','--verify','--deep','--strict',str(APP)],capture_output=True,text=True);assert check.returncode==0,check.stderr
 (OUT/'bundle-check.txt').write_text('Local ad-hoc bundle signature verified. Not Developer ID signed or notarized.\n'+subprocess.check_output(['/usr/bin/otool','-L',str(APP/'Contents/MacOS/aetherflow-studio')],text=True))
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
source=[]
for p in sorted(ROOT.rglob('*')):
 if p.name == '.DS_Store' or any(d in p.parts for d in ('AetherFlow Media', 'AetherFlow Assets')):continue
 if not p.is_file() or any(s in {'.git','.tooling','target','out','__pycache__'} for s in p.relative_to(ROOT).parts):continue
 if len(p.relative_to(ROOT).parts)==1 and p.suffix=='.json':continue # do not package working project files
 source.append(p)
manifest=dict(task='AFS-008 timeline and mesh transforms',status='working bounded prototype',platform=platform.platform(),sources={str(p.relative_to(ROOT)):sha(p) for p in source},executables={name:sha(ROOT/'target/release'/name) for name in ['aetherflow-studio','afs-bridge','afs-gpu','afs-movie']},bundle_executables={name:sha(APP/'Contents/MacOS'/name) for name in ['aetherflow-studio','afs-bridge','afs-movie']},checks={'rust':'66 tests and format/lint passed','protocol':'pass; bridge-report.json','gpu':'163 real Metal cases plus full benchmark/soak passed; out/gpu/validation-report.json','ui':'timeline-ui.json; earlier evidence retained', 'movie':'movie-validation.json; system codec timing/color/orientation checks', 'new_protocol':'authoring-protocol.json','broader_M2_acceptance':'incomplete; PROTOTYPE.md lists remaining gates'},evidence_archive_scope='Large native sequences retain manifests/source and selected frames in the source ZIP; full sequences remain in the workspace.',source_state='uncommitted local scoped checkout; no remote or publication')
manifest['source_inventory_sha256']=hashlib.sha256(json.dumps(manifest['sources'],sort_keys=True).encode()).hexdigest()
manifest['evidence']={str(p.relative_to(OUT)):sha(p) for p in [OUT/'timeline-ui.json',OUT/'timeline-3d-screenshot.jpg',OUT/'timeline-screenshot.jpg',OUT/'timing-media-validation.json',OUT/'timing-protocol.json',OUT/'project-ui.json',OUT/'project-screenshot.jpg',OUT/'media-workspace-screenshot.jpg',OUT/'media-validation.json',OUT/'project-protocol.json',OUT/'workspace-ui.json',OUT/'workspace-screenshot.jpg',OUT/'ui-checks.json',OUT/'authoring-ui.json',OUT/'authoring-protocol.json',OUT/'movie-validation.json',OUT/'authoring-screenshot.jpg',OUT/'usability-checks.json',OUT/'usability-screenshot.jpg',OUT/'bridge-report.json',OUT/'gpu-check.json',OUT/'editor-screenshot.jpg',OUT/'bundle-check.txt']}
(OUT/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
quick="""# AetherFlow Studio 0.8

Double-click AetherFlow Studio.app. Editing works offline without Rust, Swift or Python.

Use File → Open → Samples/Media playground.aetherflow.json to try all media types and a nested composition. Keep its media folder beside it.

Project Item → Import Assets (Shift+Cmd+I) imports images, video, audio, SVG and OBJ. Select a Project item and Add to composition to create an independent layer instance. Composition → New Composition (Cmd+N) creates another composition item; double-click a composition in Project to open it. Composition items can be instanced too.

Layers have index 1 in front, drag handles, color labels and an editable index. Expand a layer for labeled X/Y values, rotation, opacity and keys. Arrows seek keys; the circle adds/removes a key. Move up/down commands remain in each layer menu. Properties also provides invert, grayscale and exposure effects. Space plays; Cmd+Z undoes. Double-click numbers to type them.

Native File, Edit, Composition, Project Item, View, Window and Help menus organize actions. Resize panels by their edges. Cmd+I toggles Properties; Cmd+0 fits the viewer. Save/Open use native dialogs. File → Collect Project and Media creates a portable project folder.

Export animation produces PNGs and optional MP4 with audio. PNG preserves transparency; MP4 is an opaque lossy preview. Editing can continue during export.

Drag layer bars to move them; drag their edges to trim. Scrub the shared ruler with all layers collapsed. Drag Project items into the timeline; right-click sources for Reveal in Finder. OBJ layers have XYZ geometry controls with a fixed perspective camera; 3D animation and shared scene depth are future work. SVG text should be outlined. Media preview uses CPU compositing; Metal handles solids. See GUIDE.md for supported formats, timing, bounds and remaining work. This is an Apple Silicon prototype, locally ad-hoc signed and not notarized.
"""
(OUT/'QUICK-START.md').write_text(quick)
guide=(ROOT/'PROTOTYPE.md').read_text()
links={'out/prototype/AetherFlow%20Studio.app':'AetherFlow%20Studio.app','out/prototype/Color%20Rhythms.mp4':'Samples/Color%20Rhythms.mp4','out/prototype/Color%20Rhythms.png':'Samples/Color%20Rhythms.png'}
def app_link(match):
 label,target=match.groups()
 if target.startswith('https://'):return match.group(0)
 if target in links:return f'[{label}]({links[target]})'
 return label+' (in source package)'
guide=re.sub(r'\[([^\]]+)\]\(([^)]+)\)',app_link,guide)
(OUT/'GUIDE.md').write_text(guide)
archive=ROOT.parent/'AetherFlow-Studio-Prototype-0.8-mac-arm64.zip'
with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
 for p in sorted(APP.rglob('*')):
  if p.is_file():z.write(p,Path('AetherFlow Prototype')/p.relative_to(OUT))
 z.write(OUT/'QUICK-START.md','AetherFlow Prototype/START-HERE.md')
 z.write(OUT/'GUIDE.md','AetherFlow Prototype/GUIDE.md')
 z.write(OUT/'Color Rhythms.png','AetherFlow Prototype/Samples/Color Rhythms.png')
 z.write(ROOT/'examples/color-rhythms.json','AetherFlow Prototype/Samples/Color Rhythms.aetherflow.json')
 z.write(OUT/'Media Playground.mp4','AetherFlow Prototype/Samples/Media Playground.mp4')
 z.write(OUT/'Color Rhythms.mp4','AetherFlow Prototype/Samples/Color Rhythms.mp4')
 z.write(ROOT/'examples/build_animation.py','AetherFlow Prototype/Examples/build_animation.py')
 z.write(ROOT/'examples/editor-demo.json','AetherFlow Prototype/Samples/First Motion Study.aetherflow.json')
 z.write(ROOT/'examples/timeline-playground.json','AetherFlow Prototype/Samples/Timeline playground.aetherflow.json')
 z.write(ROOT/'examples/media-playground.json','AetherFlow Prototype/Samples/Media playground.aetherflow.json')
 for p in sorted((ROOT/'examples/media').iterdir()):
  if p.is_file():z.write(p,Path('AetherFlow Prototype/Samples/media')/p.name)
 z.write(ROOT/'examples/interaction-stress.json','AetherFlow Prototype/Samples/100 Layers.aetherflow.json')
 z.write(OUT/'python-demo/Python Animation.aetherflow.json','AetherFlow Prototype/Samples/Python Animation.aetherflow.json')
 z.write(OUT/'manifest.json','AetherFlow Prototype/BUILD-MANIFEST.json')
source_archive=ROOT.parent/'afs-008-source-and-evidence.zip'
with zipfile.ZipFile(source_archive,'w',zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
 for p in source:z.write(p,Path('aetherflow-prototype-source')/p.relative_to(ROOT))
 for p in sorted((ROOT/'out').rglob('*')):
  if 'compatibility' in p.parts or p.name.startswith('Before ') or any(part in ('AetherFlow Media', 'AetherFlow Assets') or part.startswith('AetherFlow Project ') for part in p.parts):continue
  if any(part.startswith('AetherFlow Export ') or part == 'media-demo-sequence' for part in p.parts) and p.suffix=='.png' and p.name not in {'frame-000000.png','frame-000024.png','frame-000048.png','frame-000095.png'}:continue
  if p.is_file() and APP not in p.parents and p.name!='cargo-metadata.json':z.write(p,Path('aetherflow-prototype-source/out')/p.relative_to(ROOT/'out'))
for p in [archive,source_archive]:
 with zipfile.ZipFile(p) as z:assert z.testzip() is None
 print(json.dumps(dict(path=str(p),bytes=p.stat().st_size,sha256=sha(p))))
