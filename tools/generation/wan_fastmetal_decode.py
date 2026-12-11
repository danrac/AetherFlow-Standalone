"""Full learned Wan 2.2 GPU decoder, without tiny VAE or spatial tiling."""
import time
started=time.monotonic()
import os,json,sys,hashlib,subprocess
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent))
from wan_fastmetal_worker import require_versions,validate_request,verified_file,load_array,emit
require_versions()
os.environ.update(PYTORCH_ENABLE_MPS_FALLBACK='0',HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1',PYTORCH_MPS_HIGH_WATERMARK_RATIO='0.75',PYTORCH_MPS_LOW_WATERMARK_RATIO='0.5')
import numpy as np,torch,psutil
from diffusers import AutoencoderKLWan
from accelerate import init_empty_weights
from safetensors import safe_open
library=Path(sys.argv[1]);job=Path(sys.argv[2]);root=library/'models/fastmetal-5b-qad-pilot'
assert torch.backends.mps.is_available();assert psutil.virtual_memory().available>=8*2**30,'Full VAE requires 8 GiB available memory'
torch.mps.set_per_process_memory_fraction(.75)
verified_file(library,'models/fastmetal-5b-qad-pilot/vae/config.json');weights=verified_file(library,'models/fastmetal-5b-qad-pilot/vae/diffusion_pytorch_model.safetensors');config=json.loads((root/'vae/config.json').read_text())
emit(progress='FastMetal · decoding with the full Wan 2.2 VAE')
with init_empty_weights():vae=AutoencoderKLWan.from_config(config)
# Decode never uses the encoder/quant_conv. Keep every learned decode weight.
vae.encoder=torch.nn.Identity();vae.quant_conv=torch.nn.Identity()
required=set(vae.state_dict());state={}
with safe_open(str(weights),framework='pt',device='cpu') as f:
 for key in required:state[key]=f.get_tensor(key)
vae.load_state_dict(state,strict=True,assign=True);del state
vae=vae.requires_grad_(False).to(device='mps',dtype=torch.float16).eval();vae.disable_tiling()
request=validate_request(json.loads((job/'request.json').read_text()));w,h=request['width'],request['height'];frames=request['video']['frames'];a=load_array(job/'latents.npy',(1,48,(frames-1)//4+1,h//16,w//16));assert a.shape==(1,48,(frames-1)//4+1,h//16,w//16) and a.dtype==np.float32 and np.isfinite(a).all()
decode_start=time.monotonic()
with torch.inference_mode():
 latent=torch.from_numpy(a).to('mps',dtype=torch.float32);mean=torch.tensor(config['latents_mean'],device='mps',dtype=torch.float32).view(1,48,1,1,1);std=torch.tensor(config['latents_std'],device='mps',dtype=torch.float32).view(1,48,1,1,1)
 out=vae.decode((latent*std+mean).to(torch.float16),return_dict=False)[0]
 assert tuple(out.shape)==(1,3,frames,h,w),tuple(out.shape)
 assert bool(torch.isfinite(out).all())
 rgb=(((out[0].permute(1,2,3,0).float()/2+.5).clamp(0,1))*255).round().to(torch.uint8).cpu().numpy()
torch.mps.synchronize();decode_seconds=time.monotonic()-decode_start
subprocess.run([sys.argv[3],'-v','error','-f','rawvideo','-pix_fmt','rgb24','-s',f'{w}x{h}','-r',str(request['video']['fps']),'-i','-','-c:v','libx264','-crf','17','-pix_fmt','yuv420p',str(job/'result.mp4')],input=rgb.tobytes(),check=True,timeout=120)
(job/'decode.json').write_text(json.dumps(dict(stage_seconds=time.monotonic()-started,decode_seconds=decode_seconds,full_frame=True,spatial_tiling=False,learned_decoder_complete=True,unused_encoder_weights_loaded=False,dtype='FP16 with FP32 latent denormalization',torch=torch.__version__,output_shape=list(out.shape)),indent=2)+'\n');emit(progress='FastMetal · full-frame decode complete')
