"""One bounded Metal stage of the WAN node. Process exit releases Metal workspaces."""
import os
import sys
from pathlib import Path
import json
import time
import importlib.metadata

sys.path.insert(0, str(Path(__file__).resolve().parent))
from wan_node_worker import PINS, STEPS, digest, emit, validate_request

REFERENCE_CONTROL = ('runtime/wan-quality-fast-mps/control-cache/832x480-f9.npy', 'a32b9e48c4ae00be464472048a7b8fb57885c23d172f0af6a2a5d10b789e838d')

VERSIONS = {'torch': '2.5.1', 'diffusers': '0.38.0', 'transformers': '4.57.6', 'safetensors': '0.8.0', 'accelerate': '1.14.0', 'psutil': '7.2.2', 'numpy': '1.26.4', 'Pillow': '11.3.0'}


def chunk_attention(dispatch, query, key, value, chunk_size=1024, threshold=6144, **kwargs):
    """Each query attends to every K/V token; chunking bounds the score workspace."""
    if chunk_size < 1 or query.ndim != 4 or key.ndim != 4 or value.shape != key.shape:
        raise ValueError('Invalid WAN attention dimensions')
    if query.shape[0] != key.shape[0] or query.shape[2:] != key.shape[2:] or query.device != key.device or key.device != value.device:
        raise ValueError('Mismatched WAN attention inputs')
    if query.shape[1] <= threshold:
        return dispatch(query, key, value, **kwargs)
    if kwargs.get('attn_mask') is not None or kwargs.get('is_causal', False) or kwargs.get('dropout_p', 0):
        raise ValueError('WAN long-clip attention requires unmasked noncausal inference')
    import torch
    return torch.cat([dispatch(query[:, start:start+chunk_size], key, value, **kwargs) for start in range(0, query.shape[1], chunk_size)], dim=1)


def check_versions(stage):
    if sys.version_info[:2] != (3, 12):
        raise RuntimeError('WAN requires the installed Python 3.12 runtime')
    versions = dict(VERSIONS, torch='2.15.0') if stage in ('sample', 'preflight-fast') else VERSIONS
    for name, expected in versions.items():
        if importlib.metadata.version(name).split('+')[0] != expected:
            raise RuntimeError('WAN runtime version changed: ' + name + '; restore the installed WAN environment')


def reference_control_path(library, width, height, frames):
    """A pinned blank-video GPU encoding; never a prompt or denoising cache."""
    if (width, height, frames) != (832, 480, 9):
        return None
    name, expected = REFERENCE_CONTROL
    path = library / name
    if not path.exists() and not path.is_symlink():
        return None
    if path.resolve(strict=True) != path or not path.is_file() or path.stat().st_size > 32 * 1024 * 1024 or digest(path) != expected:
        raise ValueError('WAN reference control cache changed; remove it to recompute normally')
    return path


def install_static_projections(model):
    """Reuse exact outputs outside compiled blocks within this frozen, private job.

    These modules see immutable pipeline-owned text or control tensors. Strong
    input references prevent identity reuse; unseen inputs take the original path.
    No hidden state from a denoising step or trained block is cached.
    """
    for module, capacity in [(model.vace_patch_embedding, 1), (model.condition_embedder.text_embedder, 2)]:
        original = module.forward
        entries = []
        def cached(value, _original=original, _entries=entries, _capacity=capacity):
            for source, result in _entries:
                if value is source:
                    return result
            result = _original(value)
            if len(_entries) < _capacity:
                _entries.append((value, result))
            return result
        module.forward = cached


def weight_path(library, index):
    name, expected = list(PINS.items())[index]
    path = library / name
    if path.resolve(strict=True) != path or digest(path) != expected:
        raise ValueError('WAN model dependency changed before loading: ' + path.name)
    return path


def save_array(path, value):
    import numpy as np
    # All cache data lives in this newly-created, private job directory.
    with path.open('xb') as stream:
        np.save(stream, value, allow_pickle=False)


def load_array(path, expected_shape):
    import numpy as np
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 32 * 1024 * 1024:
        raise ValueError('Invalid WAN intermediate file')
    value = np.load(path, allow_pickle=False)
    if tuple(value.shape) != expected_shape or value.dtype != np.float32 or not np.isfinite(value).all():
        raise ValueError('WAN intermediate shape or values are invalid')
    return value


def load_vae(library, dtype):
    import torch
    from accelerate import init_empty_weights
    from safetensors.torch import load_file
    from diffusers import AutoencoderKLWan
    from diffusers.loaders.single_file_utils import convert_wan_vae_to_diffusers
    with init_empty_weights():
        vae = AutoencoderKLWan()
    state = convert_wan_vae_to_diffusers(load_file(weight_path(library, 3)))
    vae.load_state_dict(state, strict=True, assign=True)
    del state
    return vae.requires_grad_(False).to(device='mps', dtype=dtype).eval()


def run(stage, library, output, ffmpeg=None):
    check_versions(stage)
    # Qualify the default native backend, not optional approximate math flags.
    os.environ.pop("PYTORCH_MPS_FAST_MATH", None)
    os.environ.pop("PYTORCH_MPS_PREFER_METAL", None)
    os.environ.update(PYTORCH_ENABLE_MPS_FALLBACK='0', HF_HUB_OFFLINE='1', TRANSFORMERS_OFFLINE='1', HF_HUB_DISABLE_TELEMETRY='1', TOKENIZERS_PARALLELISM='false', PYTORCH_MPS_HIGH_WATERMARK_RATIO='0.75' if stage == 'decode' else '0.65', PYTORCH_MPS_LOW_WATERMARK_RATIO='0.5')
    os.environ.update(TORCHINDUCTOR_CACHE_DIR=str(output / 'compile-cache'), TORCHINDUCTOR_COMPILE_THREADS='1', TORCHINDUCTOR_USE_FAST_MATH='0')
    import torch
    import numpy as np
    import psutil
    from accelerate import init_empty_weights
    from safetensors.torch import load_file
    from diffusers import WanVACETransformer3DModel, WanVACEPipeline, UniPCMultistepScheduler
    from diffusers.loaders.single_file_utils import convert_wan_transformer_to_diffusers
    if not torch.backends.mps.is_available():
        raise RuntimeError('WAN requires Metal/MPS; implicit CPU fallback is disabled')
    if psutil.virtual_memory().available < 8 * 2**30:
        raise RuntimeError('WAN needs at least 8 GiB available memory; close other heavy apps and retry')
    torch.mps.set_per_process_memory_fraction(.75 if stage == 'decode' else .65)
    request = validate_request(json.loads((output / 'request.json').read_text()))
    width, height = request['width'], request['height']
    frames = request['video']['frames']
    latent_shape = (1, 16, (frames-1)//4+1, height//8, width//8)
    started = time.monotonic()
    if stage in ('preflight', 'preflight-fast'):
        emit(progress='WAN runtime verified · Metal · UniPC 30 steps')
        return
    if stage == 'encode':
        emit(progress='WAN · encoding full-frame VAE control on Metal')
        reference = reference_control_path(library, width, height, frames)
        with torch.inference_mode():
            if reference is not None:
                condition_array = load_array(reference, (1,32,*latent_shape[2:]))
                with (output / 'condition.npy').open('xb') as stream:
                    np.save(stream, condition_array, allow_pickle=False)
                emit(progress='WAN · verified exact blank-control encoding reused')
            else:
                vae = load_vae(library, torch.float32)
                blank = torch.zeros((1,3,frames,height,width), device='mps', dtype=torch.float32)
                encoded = vae.encode(blank).latent_dist.mode()
                mean = encoded.new_tensor(vae.config.latents_mean).view(1,16,1,1,1)
                std = encoded.new_tensor(vae.config.latents_std).view(1,16,1,1,1)
                condition = torch.cat([(encoded-mean)/std, (encoded-mean)/std], dim=1)
                if tuple(encoded.shape) != latent_shape or not torch.isfinite(condition).all():
                    raise ValueError('WAN VAE control is not finite or has the wrong shape')
                save_array(output / 'condition.npy', condition.cpu().numpy())
            torch.manual_seed(request['seed'])
            noise = torch.randn(latent_shape, device='mps', dtype=torch.float32)
            save_array(output / 'noise.npy', noise.cpu().numpy())
    elif stage == 'sample':
        emit(progress='WAN · loading transformer for Metal sampling')
        with init_empty_weights():
            model = WanVACETransformer3DModel(num_attention_heads=12, attention_head_dim=128, ffn_dim=8960, num_layers=30, vace_layers=list(range(0,30,2)), text_dim=4096)
        state = convert_wan_transformer_to_diffusers(load_file(weight_path(library, 1)))
        model.load_state_dict(state, strict=True, assign=True)
        del state
        model = model.requires_grad_(False).to(device='mps', dtype=torch.bfloat16).eval()
        for name, module in model.named_modules():
            if any(part in name.split('.') for part in model._keep_in_fp32_modules):
                module.to(dtype=torch.float32)
        for name, param in model.named_parameters():
            if name.endswith('scale_shift_table'):
                param.data = param.data.float()
        compiled_default = (width, height, frames) == (832, 480, 9)
        if compiled_default:
            install_static_projections(model)
            model.compile_repeated_blocks(fullgraph=True, dynamic=False)
        # Preserve the tested 480p/9-frame route unchanged. Larger token counts
        # use mathematically equivalent full-K/V query chunks on Metal.
        import diffusers.models.transformers.transformer_wan as wan_module
        dispatch = wan_module.dispatch_attention_fn
        wan_module.dispatch_attention_fn = lambda q,k,v,**kw: chunk_attention(dispatch,q,k,v,**kw)
        condition = torch.from_numpy(load_array(output / 'condition.npy', (1,32,*latent_shape[2:]))).to('mps')
        positive = torch.from_numpy(load_array(output / 'positive.npy', (1,512,4096))).to('mps', dtype=torch.bfloat16)
        negative = torch.from_numpy(load_array(output / 'negative.npy', (1,512,4096))).to('mps', dtype=torch.bfloat16)
        original_solve = torch.linalg.solve
        scalar_solves = [0]
        def coefficient_solve(a,b,*args,**kwargs):
            if a.device.type == 'mps':
                if a.ndim != 2 or a.shape[0] != a.shape[1] or a.shape[0] > 2 or b.numel() > 4:
                    raise RuntimeError('Refusing CPU solve outside bounded UniPC scalar control')
                scalar_solves[0] += 1
                return original_solve(a.cpu(),b.cpu(),*args,**kwargs).to(a.device)
            return original_solve(a,b,*args,**kwargs)
        torch.linalg.solve = coefficient_solve
        # The VAE is only used here for its geometry/config; no weights or pixel
        # operations are resident. Encode and decode are separate GPU processes.
        from diffusers import AutoencoderKLWan
        with init_empty_weights():
            vae_config = AutoencoderKLWan()
        vae_config.to_empty(device='cpu')
        scheduler = UniPCMultistepScheduler(prediction_type='flow_prediction', use_flow_sigmas=True, flow_shift=3, solver_order=2)
        pipe = WanVACEPipeline(tokenizer=None, text_encoder=None, vae=vae_config, scheduler=scheduler, transformer=model)
        pipe.set_progress_bar_config(disable=True)
        pipe.prepare_video_latents = lambda *a,**kw: condition
        pipe.prepare_masks = lambda *a,**kw: torch.ones((1,64,*latent_shape[2:]),device='mps',dtype=torch.float32)
        torch.manual_seed(request['seed'])
        latents = torch.from_numpy(load_array(output / 'noise.npy', latent_shape)).to('mps')
        def step(pipe,i,t,values):
            torch.mps.synchronize()
            if psutil.virtual_memory().available < 3 * 2**30:
                raise RuntimeError('WAN memory guard stopped this job; choose a shorter clip or smaller resolution')
            if not torch.isfinite(values['latents']).all():
                raise ValueError('WAN produced non-finite sampled latents')
            emit(progress='WAN · step {}/{} · {:.0f}s'.format(i+1, STEPS, time.monotonic()-started))
            return values
        with torch.inference_mode():
            result = pipe(prompt_embeds=positive, negative_prompt_embeds=negative, height=height, width=width, num_frames=frames, num_inference_steps=STEPS, guidance_scale=5, latents=latents, output_type='latent', callback_on_step_end=step).frames
            save_array(output / 'latents.npy', result.float().cpu().numpy())
        (output / 'sampling.json').write_text(json.dumps(dict(seconds=time.monotonic()-started,torch_version=torch.__version__,cpu_scalar_coefficient_solves=scalar_solves[0],query_chunk_threshold=6144,query_chunk_size=1024,initial_noise='2.5.1 MPS reference RNG',regional_compile=compiled_default,static_projection_reuse=compiled_default)) + '\n')
    elif stage == 'decode':
        emit(progress='WAN · decoding full-frame video on Metal')
        vae = load_vae(library, torch.bfloat16)
        latent = torch.from_numpy(load_array(output / 'latents.npy', latent_shape)).to('mps', dtype=torch.bfloat16)
        with torch.inference_mode():
            mean = latent.new_tensor(vae.config.latents_mean).view(1,16,1,1,1)
            std = latent.new_tensor(vae.config.latents_std).view(1,16,1,1,1)
            decoded = vae.decode(latent*std+mean,return_dict=False)[0]
            if tuple(decoded.shape) != (1,3,frames,height,width) or not torch.isfinite(decoded).all():
                raise ValueError('WAN decoded video has an invalid shape or values')
            rgb = (((decoded[0].permute(1,2,3,0).float()/2+.5).clamp(0,1))*255).round().to(torch.uint8).cpu().numpy()
        import subprocess
        subprocess.run([str(ffmpeg),'-v','error','-f','rawvideo','-pix_fmt','rgb24','-s',str(width)+'x'+str(height),'-r',str(request['video']['fps']),'-i','-','-c:v','libx264','-crf','17','-pix_fmt','yuv420p',str(output / 'result.mp4')], input=rgb.tobytes(), check=True, timeout=120)
    else:
        raise ValueError('Unknown WAN inference stage')
    emit(progress='WAN · ' + stage + ' complete')


if __name__ == '__main__':
    try:
        run(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]), Path(sys.argv[4]) if len(sys.argv)>4 else None)
    except Exception as error:
        import traceback
        traceback.print_exc(file=sys.stderr)
        message = str(error)
        if 'out of memory' in message.lower():
            message = 'WAN reached its GPU memory limit. Choose a smaller resolution or shorter clip.'
        emit(error=message[:1600])
        sys.exit(1)
