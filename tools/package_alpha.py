"""Package an already-validated local release build. No network or installation."""
from pathlib import Path
import hashlib,json,os,platform,plistlib,shutil,subprocess,zipfile,re
ROOT=Path(__file__).resolve().parents[1];OUT=ROOT/'out/prototype';APP=OUT/'AetherFlow Alpha 0.32.0.app'
for directory in ['Contents/MacOS','Contents/Resources/Examples','Contents/Resources/Licenses']:(APP/directory).mkdir(parents=True,exist_ok=True)
for name in ['aetherflow-studio','afs-bridge','afs-movie']:
 source=ROOT/'target/release'/name;destination=APP/'Contents/MacOS'/name
 shutil.copy2(source,destination.with_suffix('.new'));os.replace(destination.with_suffix('.new'),destination)
(APP/'Contents/Info.plist').write_bytes(plistlib.dumps(dict(CFBundleExecutable='aetherflow-studio',CFBundleIdentifier='org.aetherflow.studio.alpha0320',CFBundleName='AetherFlow Alpha 0.32.0',CFBundleDisplayName='AetherFlow Alpha 0.32.0',CFBundlePackageType='APPL',CFBundleShortVersionString='0.32.0',CFBundleVersion='320',NSHighResolutionCapable=True,LSMinimumSystemVersion='13.0')))
for name in ['editor-demo.json','color-rhythms.json','interaction-stress.json','build_animation.py','media-playground.json','timeline-playground.json','alpha-workspace.json','mattes-and-modes.json','effects-camera-playground.json','connected-compositing.json']:
 shutil.copy2(ROOT/'examples'/name,APP/'Contents/Resources/Examples'/name)
shutil.copytree(ROOT/'examples/media',APP/'Contents/Resources/Examples/media',dirs_exist_ok=True)
shutil.copy2(ROOT/'DEPENDENCIES.md',APP/'Contents/Resources/DEPENDENCIES.md')
# A private, relocatable Python runtime and one approved checkpoint. Preserve framework symlinks.
runtime=ROOT/'out/roto-runtime/afs-roto'
assert (runtime/'afs-roto').is_file(), 'Build and validate the real Roto runtime first'
runtime_dest=APP/'Contents/Resources/afs-roto'
if not runtime_dest.exists():shutil.copytree(runtime,runtime_dest,symlinks=True,ignore=shutil.ignore_patterns('__pycache__','*.nbc','*.nbi'))
else:assert hashlib.sha256((runtime_dest/'afs-roto').read_bytes()).digest()==hashlib.sha256((runtime/'afs-roto').read_bytes()).digest(), 'Use a fresh bundle directory for a changed worker runtime'
model=APP/'Contents/Resources/roto-model';model.mkdir(exist_ok=True)
for name in ['model-manifest.json','SAM2-LICENSE.txt','SAM2-CC-LICENSE.txt','RUNTIME.md','requirements.lock','dependencies.json']:shutil.copy2(ROOT/'native/roto'/name,model/name)
checkpoint=ROOT/'.tooling/roto/sam2.1_hiera_small.pt'
assert hashlib.sha256(checkpoint.read_bytes()).hexdigest()==json.loads((model/'model-manifest.json').read_text())['sha256']
shutil.copy2(checkpoint,model/checkpoint.name)
shutil.copytree(ROOT/'native/roto/notices',APP/'Contents/Resources/Licenses/Roto',dirs_exist_ok=True)
roto_demo=APP/'Contents/Resources/Examples/Roto Brush';roto_demo.mkdir(exist_ok=True)
project=ROOT/'out/roto-native-portrait/Roto Brush.aetherflow'
roto_project=json.loads(project.read_text().split('\n',1)[1]);subjects=roto_project['extensions']['org.aetherflow.roto-brush']
owned={a for o in subjects for f in o['frames'] for a in [f['alpha'],f['segmentation']]}|{o['source'] for o in subjects}
roto_project['assets']=[a for a in roto_project['assets'] if a['id'] in owned]
for item in roto_project['assets']:
 source=Path(item['path']);source=source if source.is_absolute() else project.parent/source
 destination=roto_demo/'Media'/source.name;destination.parent.mkdir(exist_ok=True);shutil.copy2(source,destination);item['path']='Media/'+source.name
(roto_demo/'Roto Brush.aetherflow').write_text('AETHERFLOW PROJECT 1\n'+json.dumps(roto_project,indent=2)+'\n')
shutil.copy2(ROOT/'docs/ROTO-BRUSH.md',roto_demo/'README.md')
shutil.copy2(ROOT/'examples/roto/provenance.json',roto_demo/'PROVENANCE.json')

demo=APP/'Contents/Resources/Examples/Tracking and Keying';demo.mkdir(exist_ok=True)
shutil.copy2(ROOT/'out/tracking-keyer-demo/plate.mov',demo/'plate.mov')
example=json.loads((ROOT/'out/tracking-keyer-demo/Tracking and Keying.aetherflow.json').read_text())
for item in example['assets']:
 if item.get('path'):item['path']='plate.mov'
composition=example['compositions'][0]
composition['name']='Tracking and Keying'
composition['duration']={'num':1,'den':1}
node=dict(id='comp-input',name='Composition Input',kind='composition',position=[45,70],item=composition['id'],item_name=composition['name'],item_kind='composition',effect=None,inputs=[None,None],mode='normal')
outputs=[dict(id=kind,name=name,kind=kind,position=[310,y],item=None,item_name='',item_kind='',effect=None,inputs=[dict(node='comp-input',port='Image')],mode='normal') for kind,name,y in [('image_output','Viewer',50),('render_output','Render',200)]]
example['extensions']['org.aetherflow.workflows']=dict(version=1,workflows=[dict(id='workflow-demo',name='Tracked composite',width=composition['width'],height=composition['height'],fps=24,frames=24,nodes=[node]+outputs)])
if 'workflows.v1' not in example['requiredFeatures']:example['requiredFeatures'].append('workflows.v1')
(demo/'Tracking and Keying.aetherflow').write_text('AETHERFLOW PROJECT 1\n'+json.dumps(example,indent=2)+'\n')
shutil.copy2(ROOT/'docs/TRACKING-KEYER.md',demo/'README.md')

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
 if len(p.relative_to(ROOT).parts)==1 and p.suffix in {'.json','.aetherflow'}:continue # do not package working project files
 source.append(p)
manifest=dict(task='AFS-009 alpha workspace',status='alpha; bounded features',platform=platform.platform(),sources={str(p.relative_to(ROOT)):sha(p) for p in source},executables={name:sha(ROOT/'target/release'/name) for name in ['aetherflow-studio','afs-bridge','afs-gpu','afs-movie']},bundle_executables={name:sha(APP/'Contents/MacOS'/name) for name in ['aetherflow-studio','afs-bridge','afs-movie']},checks={'roto':'roto-effect-native.log; roto-natural-corrections-fixed.log; roto-classical.json; roto-worker/report.json; roto-ui-tests.log; ROTO-VALIDATION.md states tested limits', 'rust':str(sum(map(int,re.findall(r'test result: ok\. (\d+) passed',(ROOT/'out/tests.log').read_text()))))+' tests and format/lint passed','protocol':'pass; bridge-report.json','gpu':'163 real Metal cases plus full benchmark/soak; current result in out/gpu/validation-report.json','tracking_keyer':'native-0300.log: all five native tests; tracking-keyer-benchmark.json and docs/TRACKING-KEYER-VALIDATION.md retain measured kernel results', 'ui':'ui-0320.json: native layer-view painting, cache/Freeze, effect visibility/undo and saved-render checks passed; exact scope recorded there; ui-0310.json: native Roto source/alpha/composite, correction, propagation, Freeze and save/reopen; scope and remaining gates recorded there; ui-0300.json retains prior checks; alpha-ui.json contains earlier compact layout, After Effects-style Project browser, Project drag, source viewer and floating panel checks; earlier evidence retained', 'movie':'native-0300.log: H.264, ProRes 422/4444 metadata including audio mix and video-only existing-file protection', 'new_protocol':'authoring-protocol.json','broader_M2_acceptance':'incomplete; PROTOTYPE.md lists remaining gates'},evidence_archive_scope='Large native sequences retain manifests/source and selected frames in the source ZIP; full sequences remain in the workspace.',source_state='local working changes based on private repository v0.21.0; see source inventory')
manifest['source_inventory_sha256']=hashlib.sha256(json.dumps(manifest['sources'],sort_keys=True).encode()).hexdigest()
manifest['evidence']={str(p.relative_to(OUT)):sha(p) for p in [OUT/'ui-0320.json',OUT/'ui-0310.json',OUT/'ui-0300.json',OUT/'alpha-ui.json',OUT/'timeline-ui.json',OUT/'timeline-3d-screenshot.jpg',OUT/'timeline-screenshot.jpg',OUT/'timing-media-validation.json',OUT/'timing-protocol.json',OUT/'project-ui.json',OUT/'project-screenshot.jpg',OUT/'media-workspace-screenshot.jpg',OUT/'media-validation.json',OUT/'project-protocol.json',OUT/'workspace-ui.json',OUT/'workspace-screenshot.jpg',OUT/'ui-checks.json',OUT/'authoring-ui.json',OUT/'authoring-protocol.json',OUT/'movie-validation.json',OUT/'authoring-screenshot.jpg',OUT/'usability-checks.json',OUT/'usability-screenshot.jpg',OUT/'bridge-report.json',OUT/'gpu-check.json',OUT/'editor-screenshot.jpg',OUT/'bundle-check.txt']}
(OUT/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
quick="""# AetherFlow Alpha 0.32.0

Open AetherFlow Alpha 0.32.0.app. This build is a local Apple Silicon alpha, not notarized. Keep older versions open if they contain unsaved work.

New in 0.32: Effects System → Keying → Roto Brush applies a layer effect. Double-click that layer to paint in its Item Viewer; use Cache span and Freeze below the viewer. The old separate Roto Brush panel is retired. Includes real offline brush-guided video segmentation, image-conditioned matting, correction spans, Freeze and durable layer alpha. Read docs/ROTO-BRUSH.md and docs/ROTO-VALIDATION.md for the bounded alpha workflow. The SAM model and runtime are bundled. Examples/Roto Brush contains a frozen natural-subject demo.

Included from 0.30: larger MOV/audio imports, nearest source-frame decoding, Project background deselection, configurable preview cache (2 GiB default), node wheel zoom and grid, and independently minimized Library/Inspector. See docs/releases/v0.32.0.md.

Previously added in 0.29: expandable module groups in Node Library; Composition Input with 0–8 image inputs; Viewer and Render outputs; Layer → New Null; native .aetherflow saves; File → Open Project from Render; Cmd+, for global AetherFlow Preferences. Drag anywhere inside a tracking feature box to move its point. See docs/releases/v0.32.0.md.

Also included: Window → Tracking opens native point analysis and baking. Effects System → Keying → Chroma Key adds the GPU keyer; Sample input / inspect matte opens its diagnostic viewer. Samples/Tracking and Keying includes a tracked attachment over a replacement background. See docs/TRACKING-KEYER.md for controls and limits.

Use the Composition ruler icon to show pixel rulers. Drag from the top ruler for horizontal guides or the left ruler for vertical guides. With Selection active, move a guide or drag it outside the viewer to remove it. Right-click the guide icon for Lock/Clear options. Guides are saved per composition and never render.

Select keys, Cmd+C, move the playhead, then Cmd+V to paste keyframes. Shift-drag empty timeline or graph space adds enclosed keys. Control-Shift-drag removes enclosed keys; click empty time space to clear key selection.

Cmd+C copies selected effects; select destination layers and Cmd+V pastes them. Expand timeline Effects for inline editing. Double-click a layer name to open its source. Node Inspector exposes effect parameters; drag Image sockets to inputs to connect nodes. Project Item / Composition inputs create timeline instances.

Window → Preview opens the dockable transport panel. Timeline options live in its bottom icon toolbar. Click effect names to select, Shift-click to add, drag to reorder, and Delete to remove selected effects.

Use the Composition toolbar grid toggle for four-view object/camera controls and AOV guides. Hover a view to focus it; wheel zooms, Space-drag pans, middle-drag zooms, and F fits. Use the bottom Composition toolbar’s shared Translate / Rotate icons to switch the selected object’s gizmo in all four views. Enable layer and global Motion Blur together. Node Editor → Composition Graph connects actual image results. See docs/USER-GUIDE.md in the source archive for all controls.

Drag panel headings onto a panel edge to split, or its center to stack. Drop in a gutter to float in the main window. Split dividers resize the layout; clicking panel titles or disclosures collapses it. Window reopens hidden panels, and Save Workspace saves the arrangement. Render Queue uses the same docking system.

Add to Render Queue inserts immediately using your last output settings, or Desktop / ProRes 4444 / video-only by default. Expand Output Module to enable Keep PNG sequence. Render Queue starts when you click Render, with enabled job rows, Render Settings, Output Module and Output To controls. It has per-job H.264 MP4, ProRes 422 MOV and ProRes 4444 MOV choices; 4444 retains alpha. Video is currently encoded from 8-bit RGBA, and PNG retention is optional. Pending codec choices and saved queues are editable before rendering.

Graph Editor preserves the timeline layer controls and columns. The property selector sits alongside Linear/Smooth/Hold/Weighted. Select keys and choose Weighted to drag their blue temporal handles. This first version uses bounded easing, with shared weights for vector axes.

Effects System adds Blur/Glow, generators, distortion and color effects. Window → Node Editor opens independent workflow tabs with a draggable Node Library, Object inputs, typed connections and an inspector. Workflow presets load into new tabs; output nodes create new composition snapshots. Existing layer/composition graphs remain available through the Workflow menu. Drag headers to arrange nodes; connect outputs to inputs to reorder effects. Composition Graph also supports branching image connections between layer sources, effects, composites, mattes and a Viewer / Output.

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
archive=ROOT.parent/'AetherFlow-Alpha-0.32.0-mac-arm64.zip'
with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
 for p in sorted(APP.rglob('*')):
  archive_path=str(Path('AetherFlow Prototype')/p.relative_to(OUT))
  if p.is_symlink():
   info=zipfile.ZipInfo(archive_path);info.create_system=3;info.external_attr=(0o120777<<16);z.writestr(info,os.readlink(p))
  elif p.is_file():z.write(p,archive_path)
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
 z.write(ROOT/'examples/connected-compositing.json','AetherFlow Prototype/Samples/Connected Compositing.aetherflow.json')
 for p in sorted(demo.iterdir()):
  if p.is_file():z.write(p,Path('AetherFlow Prototype/Samples/Tracking and Keying')/p.name)
 z.write(ROOT/'docs/releases/v0.32.0.md','AetherFlow Prototype/docs/releases/v0.32.0.md')
 for name in ['USER-GUIDE.md','LIMITATIONS.md','TRACKING-KEYER.md','TRACKING-KEYER-VALIDATION.md','NATIVE-PROJECTS-WORKFLOWS.md','ROTO-BRUSH.md','ROTO-VALIDATION.md']:
  z.write(ROOT/'docs'/name,Path('AetherFlow Prototype/docs')/name)
 z.write(ROOT/'examples/timeline-playground.json','AetherFlow Prototype/Samples/Timeline playground.aetherflow.json')
 z.write(ROOT/'examples/media-playground.json','AetherFlow Prototype/Samples/Media playground.aetherflow.json')
 for p in sorted((ROOT/'examples/media').iterdir()):
  if p.is_file():z.write(p,Path('AetherFlow Prototype/Samples/media')/p.name)
 z.write(ROOT/'examples/interaction-stress.json','AetherFlow Prototype/Samples/100 Layers.aetherflow.json')
 z.write(OUT/'python-demo/Python Animation.aetherflow.json','AetherFlow Prototype/Samples/Python Animation.aetherflow.json')
 z.write(OUT/'manifest.json','AetherFlow Prototype/BUILD-MANIFEST.json')
source_archive=ROOT.parent/'afs-0320-alpha-source-and-evidence.zip'
with zipfile.ZipFile(source_archive,'w',zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
 for p in source:z.write(p,Path('aetherflow-prototype-source')/p.relative_to(ROOT))
 for p in sorted((ROOT/'out').rglob('*')):
  if any(part in {'roto-runtime','roto-benchmark','roto-portrait-plate'} for part in p.parts) and p.suffix not in {'.json','.log','.md'}:continue
  if 'compatibility' in p.parts or p.name.startswith('Before ') or any(part in ('AetherFlow Media', 'AetherFlow Assets') or part.startswith('AetherFlow Project ') for part in p.parts):continue
  if any(part.startswith('AetherFlow Export ') or part == 'media-demo-sequence' for part in p.parts) and p.suffix=='.png' and p.name not in {'frame-000000.png','frame-000024.png','frame-000048.png','frame-000095.png'}:continue
  if p.is_file() and not any(part.endswith('.app') for part in p.parts) and p.name!='cargo-metadata.json':z.write(p,Path('aetherflow-prototype-source/out')/p.relative_to(ROOT/'out'))
for p in [archive,source_archive]:
 with zipfile.ZipFile(p) as z:assert z.testzip() is None
 print(json.dumps(dict(path=str(p),bytes=p.stat().st_size,sha256=sha(p))))
