"""Compare real-device prompt placement on the licensed natural-subject fixture."""
import subprocess,json,sys,shutil,time
from pathlib import Path
from PIL import Image
import numpy as np
ROOT=Path(__file__).resolve().parents[2]
device='cpu' if '--cpu' in sys.argv else 'mps'
OUT=ROOT/f'out/roto-diagnose-{device}';OUT.mkdir(exist_ok=True)
shutil.copy2(ROOT/'out/roto-native-portrait/decoded-input.png',OUT/'input.png')
req=dict(version=1,id='diagnose',op='analyze',directory=str(OUT),model=str(ROOT/'.tooling/roto/sam2.1_hiera_small.pt'),device=device,source_size=[512,512],seed=0,reverse=False,band=3,frames=[dict(frame=0,path='input.png')],strokes=[dict(id='foreground',frame=0,mode='foreground',radius=5,points=[[235,130],[235,260],[245,420]]),dict(id='background',frame=0,mode='background',radius=5,points=[[30,30],[460,30]])])
if '--point' in sys.argv:req['strokes'][0]['points']=[[235,130]];req['strokes'][1]['points']=[[30,30]]
if '--sparse' in sys.argv:req['strokes']=[dict(id=str(i),frame=0,mode='foreground' if i<3 else 'background',radius=5,points=[xy]) for i,xy in enumerate([[235,130],[180,270],[170,400],[460,30]])]
if '--subject' in sys.argv:req['strokes']=[dict(id=str(i),frame=0,mode='foreground' if i<6 else 'background',radius=5,points=[xy]) for i,xy in enumerate([[230,50],[230,130],[110,280],[320,300],[80,420],[200,430],[450,40]])]
command=[sys.executable,str(ROOT/'native/roto/worker.py')]
log=(OUT/'stderr.log').open('w');p=subprocess.Popen(command,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=log,text=True)
try:
 print(p.stdout.readline(),flush=True);start=time.perf_counter();p.stdin.write(json.dumps(req)+'\n');p.stdin.flush()
 while True:
  line=p.stdout.readline();print(line,flush=True)
  if not line:raise RuntimeError('worker exited')
  result=json.loads(line)
  if result['stage'] in ('error','complete','cancelled'):break
 print('seconds',time.perf_counter()-start,flush=True)
 if result['stage']=='complete':
  a=np.asarray(Image.open(OUT/'alpha-0.png'))/65535
  print('foreground/background alpha',a[130,235],a[30,30], 'area',(a>.5).mean(),flush=True)
  rgb=np.asarray(Image.open(OUT/'input.png').convert('RGB')).copy();rgb[a<.5]//=4;Image.fromarray(rgb).save(OUT/'overlay.png')
 p.stdin.write(json.dumps(dict(version=1,op='shutdown'))+'\n');p.stdin.flush();p.wait(timeout=15)
finally:
 if p.poll() is None:p.kill();p.wait()
