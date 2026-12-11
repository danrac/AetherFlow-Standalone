"""GPU-only full-resolution FastMetal 5B sampling stage."""
import os,sys,json,time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent))
from wan_fastmetal_worker import CORE_SHA256,require_versions,validate_request,verified_file,load_array,digest,emit

def bootstrap():
    archive=Path(__file__).resolve().with_name('wan_fastmetal_core.zip')
    if archive.is_symlink() or digest(archive)!=CORE_SHA256:raise ValueError('Bundled FastMetal core changed')
    sys.path.insert(0,str(archive))

def conditioned_latents(latents,condition):
    if condition is None:return latents
    import mlx.core as mx
    if tuple(condition.shape)!=(latents.shape[0],latents.shape[1],1,latents.shape[3],latents.shape[4]):raise ValueError('Image latent shape differs from video')
    return mx.concatenate([condition,latents[:,:,1:]],axis=2)

def conditioning_timesteps(batch,tokens,image_tokens,timestep,conditioned):
    import mlx.core as mx
    ts=mx.full((batch,tokens),timestep,dtype=mx.float32)
    if conditioned:
        if not 0<image_tokens<tokens:raise ValueError('Invalid image token extent')
        ts=mx.concatenate([mx.zeros((batch,image_tokens),dtype=mx.float32),ts[:,image_tokens:]],axis=1)
    return ts

def run(stage,library,output):
    started=time.monotonic();require_versions()
    os.environ.update(PYTORCH_ENABLE_MPS_FALLBACK='0',HF_HUB_OFFLINE='1',HF_HUB_DISABLE_TELEMETRY='1',TRANSFORMERS_OFFLINE='1',FASTVIDEO_CONFIGURE_LOGGING='0',FASTVIDEO_MLX_WINDOW='0',FASTVIDEO_MLX_WINDOW_SINK='0',FASTVIDEO_MLX_FAST_NORM='0',FASTVIDEO_MLX_QUANT_GEMM='qmm',FASTVIDEO_MLX_DQ_GEMM='0',WORLD_SIZE='1')
    import numpy as np
    import mlx.core as mx
    import torch,psutil
    from diffusers import FlowMatchEulerDiscreteScheduler
    bootstrap()
    from wan_fastmetal_core.wan22 import mlx_wan22_dit_from_mlx_checkpoint
    from wan_fastmetal_core.sampling import MLXDMDSchedule,dmd_step
    from wan_fastmetal_core.rotary import get_rotary_pos_embed
    if not mx.metal.is_available():raise RuntimeError('FastMetal requires Apple Silicon Metal; CPU fallback is disabled')
    mx.set_default_device(mx.gpu);mx.set_memory_limit(16*2**30);mx.set_cache_limit(2*2**30)
    if psutil.virtual_memory().available<8*2**30:raise RuntimeError('FastMetal needs 8 GiB available memory; close unused heavy apps and retry')
    request=validate_request(json.loads((output/'request.json').read_text()))
    if stage=='preflight':emit(progress='FastMetal runtime verified · local Metal GPU');return
    if stage!='sample':raise ValueError('Unknown FastMetal stage')
    root=library/'models/fastmetal-5b-qad-pilot'
    for name in ['mlx_dit.json','mlx_dit.safetensors']:verified_file(library,'models/fastmetal-5b-qad-pilot/'+name)
    width,height=request['width'],request['height'];frames=request['video']['frames'];shape=(1,48,(frames-1)//4+1,height//16,width//16)
    text=load_array(output/'positive.npy',(1,512,4096));mx.random.seed(request['seed']);latents=mx.random.normal(shape).astype(mx.float16);context=mx.array(text).astype(mx.float16)
    post=(shape[2],shape[3]//2,shape[4]//2);cos,sin=get_rotary_pos_embed(post,3072,24,[44,42,42],rope_theta=10000,dtype=torch.float32);freqs=(mx.array(cos.numpy()),mx.array(sin.numpy()))
    scheduler=FlowMatchEulerDiscreteScheduler(shift=5.0);schedule=MLXDMDSchedule.from_torch_scheduler(scheduler);steps=[float(scheduler.timesteps[1000-index]) for index in [1000,757,522]]
    emit(progress='FastMetal · loading trained 3-step model')
    load_start=time.monotonic();model=mlx_wan22_dit_from_mlx_checkpoint(root,compile=True);load_seconds=time.monotonic()-load_start
    condition=None
    if 'image' in request:
        condition=mx.array(load_array(output/'image-latent.npy',(1,48,1,height//16,width//16))).astype(mx.float16)
        latents=conditioned_latents(latents,condition)
    mx.eval(latents,context,*freqs);sample_start=time.monotonic();times=[];tokens=post[0]*post[1]*post[2]
    for i,timestep in enumerate(steps):
        ts=conditioning_timesteps(1,tokens,post[1]*post[2],timestep,condition is not None)
        mx.synchronize();begin=time.monotonic();prediction=model(latents,context,ts,freqs);x=latents.astype(mx.float32);next_t=steps[i+1] if i+1<len(steps) else None
        latents=dmd_step(latents=x,noise_input_latent=x,pred_noise=prediction.astype(mx.float32),schedule=schedule,timestep=timestep,next_timestep=next_t,noise=mx.random.normal(shape).astype(mx.float32) if next_t is not None else None).astype(mx.float16)
        if condition is not None:latents=conditioned_latents(latents,condition)
        mx.eval(latents);mx.synchronize()
        if not bool(mx.all(mx.isfinite(latents)).item()):raise ValueError('FastMetal produced non-finite latents')
        if psutil.virtual_memory().available<2*2**30:raise RuntimeError('FastMetal memory guard stopped this job; choose a shorter clip or smaller resolution')
        times.append(time.monotonic()-begin);emit(progress='FastMetal · step {}/3 · {:.0f}s'.format(i+1,time.monotonic()-started))
    with (output/'latents.npy').open('xb') as stream:np.save(stream,np.array(latents.astype(mx.float32)),allow_pickle=False)
    (output/'sampling.json').write_text(json.dumps(dict(stage_seconds=time.monotonic()-started,sampling_seconds=time.monotonic()-sample_start,step_seconds=times,load_seconds=load_seconds,peak_mlx_bytes=mx.get_peak_memory(),timesteps=steps,flow_shift=5,dtype='QAT INT8 weights / FP16 activations / FP32 update',image_conditioning=condition is not None,full_attention=True,spatial_resampling=False,frame_interpolation=False),indent=2)+'\n')

if __name__=='__main__':
    try:run(sys.argv[1],Path(sys.argv[2]),Path(sys.argv[3]))
    except Exception as error:emit(error=str(error)[:1800]);raise
