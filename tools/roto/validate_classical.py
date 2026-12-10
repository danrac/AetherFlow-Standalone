"""Deterministic authored-prompt, trimap and image-conditioned alpha checks."""
from pathlib import Path
import importlib.util,json,tempfile,time
import numpy as np
from scipy.ndimage import gaussian_filter
ROOT=Path(__file__).resolve().parents[2]
spec=importlib.util.spec_from_file_location('roto_worker',ROOT/'native/roto/worker.py');w=importlib.util.module_from_spec(spec);spec.loader.exec_module(w)
def stroke(mode,points,radius=2):return dict(mode=mode,points=points,radius=radius)
points,labels=w.points_from_strokes([stroke('foreground',[[10,10],[90,10]]),stroke('background',[[10,10],[10,90]])],100,100)
assert set(labels)=={0,1} and len(points)<=32
assert all(np.linalg.norm(p-[10,10])>2 for p in points[labels==1])
long=[[i%100,(i*17)%100] for i in range(4096)]
start=time.perf_counter();p,l=w.points_from_strokes([stroke('foreground',long),stroke('background',[[95,95]])],100,100);prompt_s=time.perf_counter()-start
assert len(p)<=32 and set(l)=={0,1}
y,x=np.mgrid[:64,:96];truth=np.clip((34-x)/8,0,1).astype(float)
# Known alpha, foreground and background are analytic and independent of the solver.
fg=np.array([.8,.2,.1]);bg=np.array([.1,.3,.8]);rgb=truth[:,:,None]*fg+(1-truth[:,:,None])*bg
mask=truth>.5
with tempfile.TemporaryDirectory() as td:
 root=Path(td)
 alpha,trimap=w.refine(rgb,mask,[],1,root,6)
 unknown=trimap==.5;mae=float(np.abs(alpha-truth)[unknown].mean());baseline=gaussian_filter(mask.astype(float),2.)
 feather_mae=float(np.abs(baseline-truth)[unknown].mean())
 assert mae<.03 and mae<feather_mae,(mae,feather_mae)
 errors=[]
 for color in ([0,0,0],[1,1,1],[.2,.8,.1]):
  expected=truth[:,:,None]*fg+(1-truth[:,:,None])*color
  result=alpha[:,:,None]*fg+(1-alpha[:,:,None])*color
  errors.append(float(np.abs(result-expected).max()))
 # Interior semitransparency is solved from the image, with explicit unknown paint.
 inside=np.ones((64,96));inside[x>=70]=0;inside=np.minimum(inside,np.clip((np.abs(x-30)-2)/10,0,1))
 rgb2=inside[:,:,None]*fg+(1-inside[:,:,None])*bg
 a,t=w.refine(rgb2,x<70,[stroke('unknown',[[30,0],[30,63]],12),stroke('known_background',[[30,0],[30,63]],1)],1,root,3)
 interior=float(np.abs(a[:,24:28]-inside[:,24:28]).mean());assert interior<.03,interior
 # Ordered explicit trimap constraints override earlier unknown regions.
 a,t=w.refine(rgb,mask,[stroke('unknown',[[20,20]],5),stroke('known_background',[[20,20]],2)],1,root,3)
 assert t[20,20]==0 and a[20,20]==0
 for bad in [np.zeros_like(mask),np.ones_like(mask)]:
  try:w.refine(rgb,bad,[],1,root,3);raise AssertionError('Invalid mask accepted')
  except ValueError:pass
 (root/'cancel').write_text('stop')
 try:w.refine(rgb,mask,[],1,root,6);raise AssertionError('Cancel ignored')
 except InterruptedError:pass
report=dict(status='pass',alpha_unknown_mae=mae,feather_unknown_mae=feather_mae,composite_max_errors=errors,interior_transparency_mae=interior,prompt_budget=32,long_stroke_conversion_seconds=prompt_s,tolerances={'alpha_mae':.03,'interior_mae':.03},limitations='Analytic color-line fixtures; no hair, glass or real-world accuracy claim')
(ROOT/'out/prototype/roto-classical.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
