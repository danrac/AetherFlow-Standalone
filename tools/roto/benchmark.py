"""Local packaged-worker benchmark. Upscaled public-domain portrait, not native 4K detail."""
from pathlib import Path
import subprocess,json,time,sys,atexit,shutil
from PIL import Image
ROOT=Path(__file__).resolve().parents[2];OUT=ROOT/'out/roto-benchmark';OUT.mkdir(exist_ok=True)
worker=ROOT/'out/roto-runtime/afs-roto/afs-roto';helper=ROOT/'target/release/afs-movie'
log=(OUT/'worker-stderr.log').open('w');started=time.perf_counter()
p=subprocess.Popen([str(worker)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=log,text=True)
def cleanup():
 if p.poll() is None:p.kill();p.wait()
atexit.register(cleanup)
def read():
 line=p.stdout.readline()
 if not line:raise RuntimeError('Worker exited')
 return json.loads(line)
def send(req):p.stdin.write(json.dumps(req)+'\n');p.stdin.flush()
ready=read();init=time.perf_counter()-started;assert ready['mps']
report=dict(hardware='Apple M4, macOS arm64',model='sam2.1_hiera_small',torch='2.5.1',backend='MPS inference with operator fallback disabled; PyMatting CPU',runtime='frozen PyInstaller worker',initialization_seconds=init,cases=[],limitations='Three-frame resampled NASA portrait pan; no native 4K detail claim. GPU transfers included in inference timings. Process peak RSS and MPS driver allocation overlap in unified memory; do not add them.')
for width,height in [(1920,1080),(3840,2160)]:
 directory=OUT/f'{width}x{height}';directory.mkdir(exist_ok=True)
 im=Image.open(ROOT/'examples/roto/astronaut.png').convert('RGB').resize((height,height),Image.Resampling.LANCZOS)
 offset=(width-height)//2
 for f in range(3):
  frame=Image.new('RGB',(width,height),(90,95,100));frame.paste(im,(offset+f*2,0));frame.save(directory/f'frame-{f:06}.png')
 (directory/'manifest.json').write_text(json.dumps(dict(status='complete',firstFrame=0,lastFrame=2,completedFrames=3,fps=dict(num=24,den=1),width=width,height=height)))
 movie=directory/'source.mov'
 decoded=[];decode_s=0.
 if width<=1920:
  if not movie.exists():subprocess.run([str(helper),'encode',str(directory),str(movie),'prores4444'],check=True,stdout=subprocess.DEVNULL)
  for f in range(3):
   (directory/f'input-{f}.png').unlink(missing_ok=True)
   t=time.perf_counter();metadata=json.loads(subprocess.check_output([str(helper),'frame',str(movie),str(f),'24',str(directory/f'input-{f}.png')]));decode_s+=time.perf_counter()-t;decoded.append(metadata)
 else:
  # The established app movie encoder is limited to 1080p pixels. Exercise actual
  # 4K source rasters without silently relaxing that unrelated output limit.
  for f in range(3):
   t=time.perf_counter()
   with Image.open(directory/f'frame-{f:06}.png') as image:image.convert('RGB').save(directory/f'input-{f}.png')
   decode_s+=time.perf_counter()-t;decoded.append(dict(pts=None))
 points=[[230,50],[230,130],[110,280],[320,300],[80,420],[200,430],[450,40]]
 strokes=[dict(id=str(i),frame=0,mode='foreground' if i<6 else 'background',radius=5*height/512,points=[[offset+x*height/512,y*height/512]]) for i,(x,y) in enumerate(points)]
 req=dict(version=1,id=str(width),op='analyze',directory=str(directory),model=str(ROOT/'.tooling/roto/sam2.1_hiera_small.pt'),device='mps',source_size=[width,height],seed=0,reverse=False,band=3*height/512,frames=[dict(frame=f,path=f'input-{f}.png') for f in range(3)],strokes=strokes)
 wall=time.perf_counter();send(req);frames=[]
 while True:
  result=read();print(width,result,flush=True)
  if result['stage']=='frame':frames.append(result)
  if result['stage'] in ('complete','error','cancelled'):break
 report['cases'].append(dict(source_kind='ProRes MOV via native helper' if width<=1920 else 'PNG raster; native 4K video encode NOT RUN (existing 1080p output limit)',source_size=[width,height],model_size=[1024,1024],refinement_size=frames[0]['size'] if frames else None,source_decode_and_png_seconds=decode_s,worker_wall_seconds=time.perf_counter()-wall,completed_frames=len(frames),result=result,decoded_pts=[v.get('pts') for v in decoded]))
 (OUT/'report.json').write_text(json.dumps(report,indent=2)+'\n')
 assert result['stage']=='complete' and len(frames)==3,result
send(dict(version=1,op='shutdown'));p.wait(timeout=15);assert p.returncode==0
report['status']='pass';(OUT/'report.json').write_text(json.dumps(report,indent=2)+'\n')
