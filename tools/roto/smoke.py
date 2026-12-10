"""Real-model development acceptance smoke; invoke using the isolated pinned runtime."""
from pathlib import Path
import time,json,resource,hashlib,sys,os
os.environ["PYTORCH_ENABLE_MPS_FALLBACK"]="0"
import numpy as np
from PIL import Image
import torch
from sam2.build_sam import build_sam2_video_predictor
from pymatting import estimate_alpha_cf
from scipy.ndimage import binary_erosion,binary_dilation,gaussian_filter
ROOT=Path(__file__).resolve().parents[2]
small='--small' in sys.argv
decoded='--decoded' in sys.argv
OUT=ROOT/('out/roto-smoke-small' if small else 'out/roto-smoke');OUT.mkdir(exist_ok=True)
frames=OUT/'frames';frames.mkdir(exist_ok=True)
for i in range(8):Image.open((ROOT/'out/roto-native-demo/decoded-input.png') if decoded else ROOT/f'out/tracking-keyer-demo/frame-{i:06}.png').convert('RGB').save(frames/f'{i:05}.jpg',quality=100,subsampling=0)
if not torch.backends.mps.is_available():raise RuntimeError('MPS is required for this GPU acceptance smoke')
device='mps'
report={'device':'MPS GPU inference; CPU PyMatting refinement','torch':torch.__version__,'mps_fallback':os.environ['PYTORCH_ENABLE_MPS_FALLBACK'],'model':'sam2.1_hiera_small' if small else 'sam2.1_hiera_tiny','source_resolution':[192,128],'model_resolution':[1024,1024],'span_frames':8}
t=time.perf_counter()
predictor=build_sam2_video_predictor(('configs/sam2.1/sam2.1_hiera_s.yaml' if small else 'configs/sam2.1/sam2.1_hiera_t.yaml'),str(ROOT/('.tooling/roto/sam2.1_hiera_small.pt' if small else '.tooling/roto/sam2.1_hiera_tiny.pt')),device=device,apply_postprocessing=False)
report['load_seconds']=time.perf_counter()-t
with torch.inference_mode():
 t=time.perf_counter();state=predictor.init_state(str(frames),offload_video_to_cpu=True,offload_state_to_cpu=True)
 predictor.add_new_points_or_box(state,frame_idx=0,obj_id=1,points=np.array([[64,64],[20,20]],np.float32),labels=np.array([1,0],np.int32),clear_old_points=True)
 if device=='mps':torch.mps.synchronize()
 report['seed_seconds']=time.perf_counter()-t
 t=time.perf_counter();masks={}
 for f,ids,logits in predictor.propagate_in_video(state,start_frame_idx=0,max_frame_num_to_track=7):masks[f]=(logits[0,0].cpu().numpy()>0)
 report['propagation_seconds']=time.perf_counter()-t
 # Replay all effective positive/negative prompts at a correction frame, then both directions.
 predictor.add_new_points_or_box(state,frame_idx=4,obj_id=1,points=np.array([[66.4,65.4],[100,65]],np.float32),labels=np.array([1,0],np.int32),clear_old_points=True)
 for f,ids,logits in predictor.propagate_in_video(state,start_frame_idx=4,max_frame_num_to_track=3):masks[f]=(logits[0,0].cpu().numpy()>0)
 backward=[f for f,_,_ in predictor.propagate_in_video(state,start_frame_idx=4,max_frame_num_to_track=4,reverse=True)]
 report['backward_frames']=backward
report['iou']=[]
for f,mask in sorted(masks.items()):
 y,x=np.mgrid[:128,:192];truth=(abs(x+.5-(64+.6*(0 if decoded else f)))<22)&(abs(y+.5-(64+.35*(0 if decoded else f)))<22)
 report['iou'].append(float((mask&truth).sum()/max(1,(mask|truth).sum())))
 Image.fromarray(mask.astype(np.uint8)*255).save(OUT/f'segmentation-{f:04}.png')
# Independent fractional-alpha fixture; comparison threshold fixed before evaluation: CF MAE < .03 and below feather baseline.
y,x=np.mgrid[:64,:96];truth=np.clip((34-x)/8,0,1).astype(float)
fg=np.array([.8,.2,.1]);bg=np.array([.1,.3,.8]);rgb=truth[:,:,None]*fg+(1-truth[:,:,None])*bg
trimap=np.full(truth.shape,.5);trimap[x<=24]=1;trimap[x>=36]=0
t=time.perf_counter();alpha=estimate_alpha_cf(rgb,trimap);report['refinement_seconds']=time.perf_counter()-t
unknown=trimap==.5;baseline=gaussian_filter((truth>.5).astype(float),2.)
report['alpha_unknown_mae']=float(np.abs(alpha-truth)[unknown].mean());report['feather_unknown_mae']=float(np.abs(baseline-truth)[unknown].mean())
report['peak_rss_bytes']=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
report['mps_allocated_bytes']=torch.mps.current_allocated_memory() if device=='mps' else 0
report['status']='pass' if len(masks)==8 and min(report['iou'])>.85 and report['alpha_unknown_mae']<.03 and report['alpha_unknown_mae']<report['feather_unknown_mae'] else 'fail'
(OUT/'report.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
assert report['status']=='pass'
