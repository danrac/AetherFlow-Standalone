"""Package an already-validated local release build. No network or installation."""
from pathlib import Path
import hashlib,json,os,platform,plistlib,shutil,subprocess,zipfile,re
ROOT=Path(__file__).resolve().parents[1];OUT=ROOT/'out/prototype';APP=OUT/'AetherFlow Alpha 0.21.0.app'
for directory in ['Contents/MacOS','Contents/Resources/Examples','Contents/Resources/Licenses']:(APP/directory).mkdir(parents=True,exist_ok=True)
for name in ['aetherflow-studio','afs-bridge','afs-movie']:
 source=ROOT/'target/release'/name;destination=APP/'Contents/MacOS'/name
 shutil.copy2(source,destination.with_suffix('.new'));os.replace(destination.with_suffix('.new'),destination)
(APP/'Contents/Info.plist').write_bytes(plistlib.dumps(dict(CFBundleExecutable='aetherflow-studio',CFBundleIdentifier='org.aetherflow.studio.alpha0210',CFBundleName='AetherFlow Alpha 0.21.0',CFBundleDisplayName='AetherFlow Alpha 0.21.0',CFBundlePackageType='APPL',CFBundleShortVersionString='0.21.0',CFBundleVersion='210',NSHighResolutionCapable=True,LSMinimumSystemVersion='13.0')))
for name in ['editor-demo.json','color-rhythms.json','interaction-stress.json','build_animation.py','media-playground.json','timeline-playground.json','alpha-workspace.json','mattes-and-modes.json','effects-camera-playground.json']:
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
 if p.name == '.DS_Store' or 'AetherFlow Media' in p.parts:continue
 if not p.is_file() or any(s in {'.git','.tooling','target','out','__pycache__'} for s in p.relative_to(ROOT).parts):continue
 if len(p.relative_to(ROOT).parts)==1 and p.suffix=='.json':continue # do not package working project files
 source.append(p)
manifest=dict(task='AFS-009 alpha workspace',status='alpha; bounded features',platform=platform.platform(),sources={str(p.relative_to(ROOT)):sha(p) for p in source},executables={name:sha(ROOT/'target/release'/name) for name in ['aetherflow-studio','afs-bridge','afs-gpu','afs-movie']},bundle_executables={name:sha(APP/'Contents/MacOS'/name) for name in ['aetherflow-studio','afs-bridge','afs-movie']},checks={'rust':'161 tests and format/lint passed','protocol':'pass; bridge-report.json','gpu':'163 real Metal cases plus full benchmark/soak; current result in out/gpu/validation-report.json','ui':'ui-0210.json; simulated interaction and independent viewport tests passed; native visual acceptance pending; alpha-ui.json contains earlier compact layout, After Effects-style Project browser, Project drag, source viewer and floating panel checks; earlier evidence retained', 'movie':'movie-validation.json; system codec timing/color/orientation checks', 'new_protocol':'authoring-protocol.json','broader_M2_acceptance':'incomplete; PROTOTYPE.md lists remaining gates'},evidence_archive_scope='Large native sequences retain manifests/source and selected frames in the source ZIP; full sequences remain in the workspace.',source_state='uncommitted local scoped checkout; no remote or publication')
manifest['source_inventory_sha256']=hashlib.sha256(json.dumps(manifest['sources'],sort_keys=True).encode()).hexdigest()
manifest['evidence']={str(p.relative_to(OUT)):sha(p) for p in [OUT/'ui-0210.json',OUT/'alpha-ui.json',OUT/'timeline-ui.json',OUT/'timeline-3d-screenshot.jpg',OUT/'timeline-screenshot.jpg',OUT/'timing-media-validation.json',OUT/'timing-protocol.json',OUT/'project-ui.json',OUT/'project-screenshot.jpg',OUT/'media-workspace-screenshot.jpg',OUT/'media-validation.json',OUT/'project-protocol.json',OUT/'workspace-ui.json',OUT/'workspace-screenshot.jpg',OUT/'ui-checks.json',OUT/'authoring-ui.json',OUT/'authoring-protocol.json',OUT/'movie-validation.json',OUT/'authoring-screenshot.jpg',OUT/'usability-checks.json',OUT/'usability-screenshot.jpg',OUT/'bridge-report.json',OUT/'gpu-check.json',OUT/'editor-screenshot.jpg',OUT/'bundle-check.txt']}
(OUT/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
quick="""# AetherFlow Alpha 0.21.0

Open AetherFlow Alpha 0.21.0.app. This build is a local Apple Silicon alpha, not notarized. Keep older versions open if they contain unsaved work.

Drag panel headings onto a panel edge to split, or its center to stack. Drop in a gutter to float in the main window. Split dividers resize the layout; clicking panel titles or disclosures collapses it. Window reopens hidden panels, and Save Workspace saves the arrangement. Render Queue uses the same docking system.

Render Queue has per-job H.264 MP4, ProRes 422 MOV and ProRes 4444 MOV choices; 4444 retains alpha. Video is currently encoded from 8-bit RGBA, and all exports retain their PNG sequence. Pending codec choices and saved queues are editable before rendering.

Graph Editor preserves the timeline layer controls and columns. The property selector sits alongside Linear/Smooth/Hold/Weighted. Select keys and choose Weighted to drag their blue temporal handles. This first version uses bounded easing, with shared weights for vector axes.

Effects System adds Blur/Glow, generators, distortion and color effects. Window → Node Editor opens the layer's effect chain. Drag headers to arrange nodes; connect outputs to inputs to reorder effects. This first node model is a serial chain, without branches.

Layer → New Camera adds a keyable camera. The small 3D switch on a timeline row converts a visual layer into a 3D plane; Properties exposes its 3D values. One camera per composition is supported. See GUIDE.md for 3D, effects and graph limits.

Project: click a label to rename (Enter/click away commits, Escape cancels); click an icon to open. Shift/Cmd-click selects multiple items. Drag items into Composition or the timeline; drag onto folders to organize them. Selecting a composition shows its name, dimensions, frame rate, duration and viewer background in Properties. Text layers stay in compositions and are hidden from the Project asset list. File contains importing/new project/folder/solid commands; Composition contains new composition.

Project Settings chooses Frames or non-drop-frame Timecode for the timeline. Scrub the master ruler; drag clips to move or trim. The green strip shows cached frames. Work-area handles set playback/render range. Edit → Purge All Caches clears cached previews. The divider between layer controls and time lanes can clip the controls. Layers use one row with shared Switches, Layer, Parent, Mode and Matte columns; drag header separators to resize columns globally. Shift-scroll zooms time around the pointer in both timeline views. The range slider pans; Fit time restores the full range.

The Composition bottom toolbar contains Fit, Zoom, safe areas and thirds. Canvas images and overlays are clipped below the tabs and above this toolbar. The main Text tool creates text at your click. Pen adds a mask to a selected 2D layer; deselect first to create a shape. Click corners, drag smooth handles, and close with the first point, Enter or Close path in Properties. Closing switches to the white-arrow Point Selection tool. Select a Bézier layer and activate Point Selection to edit it again. Shift-click or drag a marquee to select multiple points, then drag a selected anchor to move the group. Convert Point clicks remove tangents; dragging an anchor pulls out new tangents. Option-drag with Point Selection also converts a point. Properties converts rectangles, ellipses and basic masks to editable paths. Existing anchors and incoming/outgoing handles move independently. Undo/redo keeps the handles synchronized; unfinished paths have point-by-point undo/redo. Properties offers tangent length/angle controls. Paths are closed and static; path animation and open strokes are not implemented yet.

Scroll to zoom Composition/Item; middle-button vertical drag also zooms. Hold Space over Composition to pan; release returns to Selection. Space elsewhere plays. Escape or Cmd+Shift+A deselects layers. Cmd/Ctrl navigation follows the saved key commands in Application Preferences.

Shapes have antialiased vector coverage. Zoomed 2D compositions now rerender the visible viewport at screen density, retaining the base preview while detail renders. Compositions containing 3D layers and nested source rasters keep their existing preview sampling. Exports retain composition resolution. This build passed automated tests and renderer validation; native visual and gesture acceptance remains pending. See GUIDE.md for remaining alpha limits.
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
archive=ROOT.parent/'AetherFlow-Alpha-0.21.0-mac-arm64.zip'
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
 z.write(ROOT/'examples/mattes-and-modes.json','AetherFlow Prototype/Samples/Mattes and modes.aetherflow.json')
 z.write(ROOT/'examples/editor-demo.json','AetherFlow Prototype/Samples/First Motion Study.aetherflow.json')
 z.write(ROOT/'examples/alpha-workspace.json','AetherFlow Prototype/Samples/Alpha workspace.aetherflow.json')
 z.write(ROOT/'examples/effects-camera-playground.json','AetherFlow Prototype/Samples/Effects and Camera.aetherflow.json')
 z.write(ROOT/'examples/timeline-playground.json','AetherFlow Prototype/Samples/Timeline playground.aetherflow.json')
 z.write(ROOT/'examples/media-playground.json','AetherFlow Prototype/Samples/Media playground.aetherflow.json')
 for p in sorted((ROOT/'examples/media').iterdir()):
  if p.is_file():z.write(p,Path('AetherFlow Prototype/Samples/media')/p.name)
 z.write(ROOT/'examples/interaction-stress.json','AetherFlow Prototype/Samples/100 Layers.aetherflow.json')
 z.write(OUT/'python-demo/Python Animation.aetherflow.json','AetherFlow Prototype/Samples/Python Animation.aetherflow.json')
 z.write(OUT/'manifest.json','AetherFlow Prototype/BUILD-MANIFEST.json')
source_archive=ROOT.parent/'afs-0210-alpha-source-and-evidence.zip'
with zipfile.ZipFile(source_archive,'w',zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
 for p in source:z.write(p,Path('aetherflow-prototype-source')/p.relative_to(ROOT))
 for p in sorted((ROOT/'out').rglob('*')):
  if 'compatibility' in p.parts or p.name.startswith('Before ') or any(part == 'AetherFlow Media' or part.startswith('AetherFlow Project ') for part in p.parts):continue
  if any(part.startswith('AetherFlow Export ') or part == 'media-demo-sequence' for part in p.parts) and p.suffix=='.png' and p.name not in {'frame-000000.png','frame-000024.png','frame-000048.png','frame-000095.png'}:continue
  if p.is_file() and not any(part.endswith('.app') for part in p.parts) and p.name!='cargo-metadata.json':z.write(p,Path('aetherflow-prototype-source/out')/p.relative_to(ROOT/'out'))
for p in [archive,source_archive]:
 with zipfile.ZipFile(p) as z:assert z.testzip() is None
 print(json.dumps(dict(path=str(p),bytes=p.stat().st_size,sha256=sha(p))))
