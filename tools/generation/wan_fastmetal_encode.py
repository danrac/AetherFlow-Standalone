"""Experimental image conditioning using the complete learned VAE encoder on Metal."""
import os,sys,json,time,io
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent))
from wan_fastmetal_worker import require_versions,verified_file,validate_request,image_payload,emit
require_versions()
os.environ.update(PYTORCH_ENABLE_MPS_FALLBACK='0',HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1')
import numpy as np,torch,psutil
from PIL import Image
from diffusers import AutoencoderKLWan
from accelerate import init_empty_weights
from safetensors import safe_open
library=Path(sys.argv[1]);output=Path(sys.argv[2]);started=time.monotonic()
request=validate_request(json.loads((output/'request.json').read_text()));payload=image_payload(output,request)
if not torch.backends.mps.is_available():raise RuntimeError('Image conditioning requires Metal; CPU fallback is disabled')
if psutil.virtual_memory().available<8*2**30:raise RuntimeError('Full image encoder requires 8 GiB available memory')
torch.mps.set_per_process_memory_fraction(.75)
config=json.loads(verified_file(library,'models/fastmetal-5b-qad-pilot/vae/config.json').read_text());weights=verified_file(library,'models/fastmetal-5b-qad-pilot/vae/diffusion_pytorch_model.safetensors')
emit(progress='FastMetal · encoding starting image with the full VAE · experimental')
with init_empty_weights():vae=AutoencoderKLWan.from_config(config)
vae.decoder=torch.nn.Identity();vae.post_quant_conv=torch.nn.Identity();required=set(vae.state_dict());state={}
with safe_open(str(weights),framework='pt',device='cpu') as stream:
 for name in required:state[name]=stream.get_tensor(name)
vae.load_state_dict(state,strict=True,assign=True);del state
vae=vae.requires_grad_(False).to('mps',dtype=torch.float16).eval();vae.disable_tiling()
# CPU only decodes the PNG. Pixel normalization and learned encoding stay on Metal.
with Image.open(io.BytesIO(payload)) as image:
 if image.size!=(request['width'],request['height']):raise ValueError('Conditioning image dimensions changed')
 if image.mode not in ('RGB','RGBA'):raise ValueError('Conditioning PNG must be RGB or RGBA')
 pixels=np.asarray(image).copy()
with torch.inference_mode():
 rgba=torch.from_numpy(pixels).to('mps',dtype=torch.float32);rgb=rgba[:,:,:3]
 if rgba.shape[-1]==4:rgb=rgb*(rgba[:,:,3:4]/255)
 x=rgb.permute(2,0,1)[None,:,None]/127.5-1
 z=vae.encode(x.to(torch.float16)).latent_dist.mode().float()
 mean=torch.tensor(config['latents_mean'],device='mps',dtype=torch.float32).reshape(1,48,1,1,1);std=torch.tensor(config['latents_std'],device='mps',dtype=torch.float32).reshape(1,48,1,1,1)
 z=(z-mean)/std
 if tuple(z.shape)!=(1,48,1,request['height']//16,request['width']//16) or not bool(torch.isfinite(z).all()):raise ValueError('Invalid encoded image latents')
 with (output/'image-latent.npy').open('xb') as file:np.save(file,z.cpu().numpy(),allow_pickle=False)
(output/'image-encoding.json').write_text(json.dumps(dict(seconds=time.monotonic()-started,complete_encoder=True,device='MPS',first_frame_timestep=0,experimental=True))+'\n')
emit(progress='FastMetal · starting image encoded')
