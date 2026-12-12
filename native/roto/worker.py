"""Private, persistent offline SAM 2.1 / closed-form matting worker. No project code is loaded."""
import multiprocessing
if __name__=='__main__':multiprocessing.freeze_support()
import os
os.environ['PYTORCH_ENABLE_MPS_FALLBACK']='0'
import sys,json,time,hashlib,traceback,gc,tempfile,struct,io,contextlib,shutil,threading,math,queue
try:import resource
except ImportError:resource=None
from pathlib import Path
from types import MethodType
import numpy as np
from PIL import Image,ImageDraw
import torch
from sam2.build_sam import build_sam2_video_predictor
VERSION=1
CONFIG='configs/sam2.1/sam2.1_hiera_s.yaml'
MODEL_HASH='6d1aa6f30de5c92224f8172114de081d104bbd23dd9dc5c58996f0cad5dc4d38'
MAX_FRAMES=48
MPS_ALLOCATOR_FRACTION=1.0
predictor=None
model_path=None


def _mps_budget_preflight(api):
 """Apply a strict allocator ceiling before loading a model or making tensors."""
 required=('recommended_max_memory','current_allocated_memory',
            'driver_allocated_memory','set_per_process_memory_fraction')
 if any(not callable(getattr(api,name,None)) for name in required):
  raise RuntimeError('MPS memory budget API is unavailable')
 recommended=api.recommended_max_memory()
 current=api.current_allocated_memory()
 driver=api.driver_allocated_memory()
 values=(recommended,current,driver)
 if any(type(value) is not int for value in values):
  raise RuntimeError('MPS memory telemetry returned an invalid value')
 if recommended<=0 or current<0 or driver<0:
  raise RuntimeError('MPS memory telemetry is outside valid bounds')
 if current>recommended:
  raise MemoryError('Current MPS allocation exceeds the recommended working set')
 api.set_per_process_memory_fraction(MPS_ALLOCATOR_FRACTION)
 return {'recommended_max_memory_bytes':recommended,
         'initial_current_allocated_bytes':current,
         'initial_driver_allocated_bytes':driver,
         'allocator_fraction':MPS_ALLOCATOR_FRACTION}


def _release_sam_request_state(state, iterator, mps_api=None):
 """Release request-owned SAM state without replacing an active exception."""
 try:
  close=getattr(iterator,'close',None)
  if callable(close):close()
 except BaseException:
  pass
 try:
  if isinstance(state,dict):state.clear()
 except BaseException:
  pass
 try:
  gc.collect()
 except BaseException:
  pass
 if mps_api is not None:
  try:mps_api.empty_cache()
  except BaseException:pass


def _mps_cubic_weight(distance,a=-0.75):
 """Cubic convolution coefficient evaluated on MPS."""
 x=distance.abs()
 inner=((a+2)*x-(a+3))*x*x+1
 outer=((a*x-5*a)*x+8*a)*x-4*a
 return torch.where(x<=1,inner,torch.where(x<2,outer,torch.zeros_like(x)))

def _mps_resize_axis(value,out_length,axis,a=-0.75):
 """Bicubic resize along one axis with ATen's half-pixel edge semantics."""
 in_length=value.shape[axis]
 if in_length<1 or out_length<1:raise ValueError('Invalid SAM position-embedding dimensions')
 coordinate=(torch.arange(out_length,device=value.device,dtype=torch.float32)+0.5)*(in_length/out_length)-0.5
 base=torch.floor(coordinate);fraction=coordinate-base
 result=None
 for offset in (-1,0,1,2):
  index=(base.to(torch.int64)+offset).clamp(0,in_length-1)
  selected=value.index_select(axis,index)
  shape=[1]*value.ndim;shape[axis]=out_length
  weighted=selected*_mps_cubic_weight(fraction-offset,a).reshape(shape)
  result=weighted if result is None else result+weighted
 return result

def _mps_bicubic_position_resize(value,size):
 """GPU port of `interpolate(..., mode='bicubic', align_corners=False)`.

 PyTorch 2.5.1 does not implement `aten::upsample_bicubic2d.out` on MPS.
 The SAM Hiera positional embedding is a model parameter; this separable port
 keeps the resize on MPS and matches ATen's -0.75 cubic/edge-clamp behavior.
 """
 if value.device.type!='mps' or value.ndim!=4 or len(size)!=2:
  raise ValueError('MPS positional resize requires a four-dimensional MPS tensor')
 resized=_mps_resize_axis(value,int(size[1]),-1,-0.75)
 resized=_mps_resize_axis(resized,int(size[0]),-2,-0.75)
 return resized.to(dtype=value.dtype)

def _mps_sinc(value):
 scaled=value*torch.pi
 safe=torch.where(value==0,torch.ones_like(value),scaled)
 return torch.where(value==0,torch.ones_like(value),torch.sin(scaled)/safe)

def _mps_lanczos_axis(value,out_length,axis):
 """Pillow-compatible Lanczos-3 resize along one axis, with edge extension."""
 axis=axis if axis>=0 else value.ndim+axis
 in_length=value.shape[axis]
 if in_length<1 or out_length<1:raise ValueError('Invalid source raster dimensions')
 scale=in_length/out_length
 support=3*max(1.,scale)
 radius=math.ceil(support)
 centers=(torch.arange(out_length,device=value.device,dtype=torch.float32)+.5)*scale-.5
 offsets=torch.arange(-radius+1,radius+1,device=value.device,dtype=torch.int64)
 source_indices=torch.floor(centers).to(torch.int64)[:,None]+offsets[None,:]
 distance=(source_indices.to(torch.float32)-centers[:,None])/max(1.,scale)
 weights=_mps_sinc(distance)*_mps_sinc(distance/3)
 valid=(source_indices>=0)&(source_indices<in_length)&(distance.abs()<3)
 weights=torch.where(valid,weights,torch.zeros_like(weights))
 weights=weights/weights.sum(dim=1,keepdim=True)
 clamped=source_indices.clamp(0,in_length-1)
 shape=list(value.shape);shape[axis]=out_length*offsets.numel()
 gathered=value.index_select(axis,clamped.reshape(-1)).reshape(*shape[:-1],out_length,offsets.numel()) if axis==value.ndim-1 else None
 if axis!=value.ndim-1:
  gathered_shape=list(value.shape);gathered_shape[axis]=out_length;gathered_shape.insert(axis+1,offsets.numel())
  gathered=value.index_select(axis,clamped.reshape(-1)).reshape(gathered_shape)
 weight_shape=[1]*value.ndim
 weight_shape[axis]=out_length
 weight_shape.insert(axis+1,offsets.numel())
 resized=(gathered*weights.reshape(weight_shape)).sum(dim=axis+1)
 return resized

def _mps_bilinear_aa_axis(value,out_length,axis):
 """Separable PyTorch bilinear antialias axis with half-pixel centers."""
 axis=axis if axis>=0 else value.ndim+axis
 in_length=int(value.shape[axis])
 if in_length<1 or out_length<1:raise ValueError('Invalid bilinear-AA resize extent')
 scale=in_length/out_length
 radius=max(1.0,scale)
 taps=int(math.ceil(2.0*radius))+3
 centers=(torch.arange(out_length,device=value.device,dtype=torch.float32)+0.5)*scale
 starts=torch.floor(centers-radius-0.5).to(torch.int64)
 indices=starts[:,None]+torch.arange(taps,device=value.device,dtype=torch.int64)[None,:]
 valid=(indices>=0)&(indices<in_length)
 distance=(indices.to(torch.float32)+0.5-centers[:,None])/radius
 weights=(1.0-distance.abs()).clamp(min=0.0)
 weights=torch.where(valid,weights,torch.zeros_like(weights))
 total=weights.sum(dim=1,keepdim=True)
 # Positive bounded extents guarantee at least one positive triangular tap.
 # Avoid scalar .item() synchronization on the MPS production path.
 weights=weights/total
 safe=indices.clamp(0,in_length-1).reshape(-1)
 if axis==value.ndim-1:
  gathered=value.index_select(axis,safe)
  shape=list(value.shape);shape[axis]=out_length;shape.append(taps)
  gathered=gathered.reshape(shape)
  weight_shape=[1]*value.ndim+[taps];weight_shape[axis]=out_length
  return (gathered*weights.reshape(weight_shape)).sum(dim=-1)
 moved=value.movedim(axis,-1)
 gathered=moved.index_select(-1,safe)
 shape=list(moved.shape);shape[-1]=out_length;shape.append(taps)
 gathered=gathered.reshape(shape)
 result=(gathered*weights.reshape([1]*(gathered.ndim-2)+[out_length,taps])).sum(dim=-1)
 return result.movedim(-1,axis)


def _mps_bilinear_aa_resize(value,size,allow_cpu_reference=False):
 """Exact bounded NCHW bilinear-AA resize used by pinned SAM mask paths."""
 if not isinstance(value,torch.Tensor) or value.ndim!=4 or value.dtype!=torch.float32:
  raise ValueError('SAM bilinear-AA resize requires float32 NCHW tensor')
 if value.device.type!='mps' and not (allow_cpu_reference and value.device.type=='cpu'):
  raise ValueError('SAM bilinear-AA resize requires MPS')
 if len(size)!=2 or any(type(x) is not int or x<1 or x>1024 for x in size):
  raise ValueError('SAM bilinear-AA target extent is outside pinned bounds')
 batch,channels,height,width=map(int,value.shape)
 if batch!=1 or channels!=1:
  raise ValueError('Pinned SAM mask resize supports exactly one batch and channel')
 if min(batch,channels,height,width)<1 or max(height,width)>1024:
  raise ValueError('SAM bilinear-AA source extent is outside pinned bounds')
 if batch*channels*height*width>1024*1024:
  raise ValueError('SAM bilinear-AA source element budget exceeded')
 if height/size[0]>4.0 or width/size[1]>4.0:
  raise ValueError('SAM bilinear-AA downscale exceeds pinned fourfold bound')
 if not bool(torch.isfinite(value).all().item()):
  raise ValueError('SAM bilinear-AA input contains nonfinite values')
 resized=_mps_bilinear_aa_axis(value,int(size[1]),-1)
 resized=_mps_bilinear_aa_axis(resized,int(size[0]),-2)
 return resized


class _MpsAntialiasFunctionalProxy:
 """Per-function F proxy; only pinned MPS bilinear-AA calls are replaced."""
 def __init__(self,functional):self._functional=functional
 def __getattr__(self,name):return getattr(self._functional,name)
 def interpolate(self,input,size=None,scale_factor=None,mode='nearest',align_corners=None,
                 recompute_scale_factor=None,antialias=False):
  if input.device.type=='mps' and antialias:
   if mode!='bilinear':raise ValueError('Pinned SAM MPS AA proxy only supports bilinear mode')
   if align_corners is not False:raise ValueError('Pinned SAM MPS AA proxy requires align_corners=False')
   if size is None or scale_factor is not None or recompute_scale_factor is not None:
    raise ValueError('Pinned SAM MPS AA proxy requires explicit size and no recompute arguments')
   if isinstance(size,int):size=(size,size)
   if not isinstance(size,(tuple,list)) or len(size)!=2 or any(type(x) is not int for x in size):
    raise ValueError('Pinned SAM MPS AA proxy requires a two-integer size')
   return _mps_bilinear_aa_resize(input,tuple(size))
  return self._functional.interpolate(input,size=size,scale_factor=scale_factor,mode=mode,
       align_corners=align_corners,recompute_scale_factor=recompute_scale_factor,antialias=antialias)


def _install_mps_sam_antialias_dispatch(model):
 """Clone SAM mask methods with a local F proxy; leave module globals untouched."""
 import types
 patched=[]
 for name in ('_use_mask_as_output','_forward_sam_heads'):
  bound=getattr(model,name,None)
  function=getattr(bound,'__func__',None)
  if function is None or 'F' not in function.__globals__:
   raise RuntimeError(f'Pinned SAM method {name} is unavailable')
  local_globals=dict(function.__globals__)
  local_globals['F']=_MpsAntialiasFunctionalProxy(local_globals['F'])
  cloned=types.FunctionType(function.__code__,local_globals,function.__name__,function.__defaults__,function.__closure__)
  cloned.__kwdefaults__=function.__kwdefaults__
  cloned.__annotations__=dict(getattr(function,'__annotations__',{}))
  setattr(model,name,MethodType(cloned,model))
  patched.append(name)
 if set(patched)!={'_use_mask_as_output','_forward_sam_heads'}:
  raise RuntimeError('Pinned SAM mask-AA dispatch installation was incomplete')
 return tuple(patched)


def _mps_binary_morphology(mask,iterations,dilate):
 """SciPy default 2D connectivity-one morphology with a false outside border."""
 if mask.device.type!='mps' or mask.ndim!=2 or type(iterations) is not int or iterations<0:
  raise ValueError('Invalid MPS morphology input')
 value=mask.to(torch.float32)[None,None]
 for _ in range(iterations):
  padded=torch.nn.functional.pad(value,(1,1,1,1),mode='constant',value=0)
  center=padded[:,:,1:-1,1:-1]
  neighbors=(center,padded[:,:,:-2,1:-1],padded[:,:,2:,1:-1],
             padded[:,:,1:-1,:-2],padded[:,:,1:-1,2:])
  combine=torch.maximum if dilate else torch.minimum
  value=neighbors[0]
  for neighbor in neighbors[1:]:value=combine(value,neighbor)
 return value[0,0]>0

def _mps_read_rgb_unit(path):
 """Decode RGB image bytes on CPU, then keep pixel values on MPS."""
 with Image.open(path) as image:
  if image.mode!='RGB':raise ValueError('Roto refinement input must be RGB')
  width,height=image.size
  data=bytearray(image.tobytes())
 raw=torch.frombuffer(data,dtype=torch.uint8).reshape(height,width,3).to('mps')
 return raw.to(torch.float32)/255.

def _mps_bilinear_antialias_values(mask,image_size):
 """Separable bounded AA resize for prior masks, returned as float values."""
 if not isinstance(mask,torch.Tensor) or mask.ndim!=2 or mask.dtype!=torch.bool:
  raise ValueError('SAM prior mask must be a two-dimensional bool tensor')
 if mask.device.type!='mps':raise ValueError('SAM prior mask resize requires MPS')
 if type(image_size) is not int or image_size!=1024:
  raise ValueError('SAM prior mask resize requires the pinned 1024-pixel model input')
 height,width=map(int,mask.shape)
 if min(height,width)<1 or max(height,width)>512:
  raise ValueError('SAM prior mask source dimensions exceed the 512-pixel bound')
 return _mps_bilinear_aa_resize(mask[None,None].to(torch.float32),(image_size,image_size))[0,0]


def _mps_resize_prior_mask_for_sam(mask,image_size):
 """Replace SAM2's unsupported MPS AA resize with equivalent MPS bilinear math."""
 return _mps_bilinear_antialias_values(mask,image_size)>=0.5


def _mps_read_binary_mask(path,size):
 """Decode an 8-bit selection mask and perform Pillow-nearest mapping on MPS."""
 with Image.open(path) as image:
  if image.mode!='L':raise ValueError('Roto selection input must be 8-bit grayscale')
  width,height=image.size;raw=torch.frombuffer(bytearray(image.tobytes()),dtype=torch.uint8).reshape(height,width).to('mps')
 if (width,height)!=tuple(size):
  out_width,out_height=map(int,size)
  xs=(torch.arange(out_width,device='mps',dtype=torch.float32)*(width/out_width)).floor().to(torch.int64).clamp(0,width-1)
  ys=(torch.arange(out_height,device='mps',dtype=torch.float32)*(height/out_height)).floor().to(torch.int64).clamp(0,height-1)
  raw=raw.index_select(1,xs).index_select(0,ys)
 return raw>127

def _write_mps_frame(root,frame,mask,alpha,trimap):
 """Transfer final planes for PNG encoding; all matte math stays on the GPU."""
 planes=(('seg',mask.to(torch.uint8)*255,'L'),
         ('trimap',(trimap*255).round().clamp(0,255).to(torch.uint8),'L'))
 seg_path=None
 for name,plane,mode in planes:
  target=root/f'{name}-{frame}.png'
  temp=root/f'{name}-{frame}.partial.png'
  Image.fromarray(plane.cpu().contiguous().numpy(),mode=mode).save(temp);os.replace(temp,target)
  if name=='seg':seg_path=target
 alpha_values=(alpha*65535).round().clamp(0,65535).to(torch.int32).cpu().numpy().astype('<u2')
 temp=root/f'alpha-{frame}.partial.png';Image.fromarray(alpha_values,mode='I;16').save(temp);os.replace(temp,root/f'alpha-{frame}.png')

def _write_mps_selection(root,frame,mask):
 """Transfer only the bounded coarse selection; host GPU owns alpha refinement."""
 if mask.device.type!='mps' or mask.ndim!=2:
  raise ValueError('Coarse selection must remain on MPS')
 values=(mask.to(torch.uint8)*255).cpu().contiguous().numpy()
 temp=root/f'seg-{frame}.partial.png'
 Image.fromarray(values,mode='L').save(temp)
 os.replace(temp,root/f'seg-{frame}.png')

def _mps_lanczos_resize_rgb(rgb_bytes,width,height,size):
 """Resize decoded RGB8 pixels on MPS; codec decode/encode stays at the boundary."""
 expected=width*height*3
 if type(width) is not int or type(height) is not int or len(rgb_bytes)!=expected:
  raise ValueError('Invalid decoded RGB raster')
 raw=torch.frombuffer(bytearray(rgb_bytes),dtype=torch.uint8).reshape(height,width,3).to('mps')
 value=raw.permute(2,0,1).unsqueeze(0).to(torch.float32)
 value=_mps_lanczos_axis(value,int(size[0]),-1)
 value=value.round().clamp(0,255)
 value=_mps_lanczos_axis(value,int(size[1]),-2)
 result=value.round().clamp(0,255).to(torch.uint8)[0].permute(1,2,0).contiguous()
 return result

def _mps_pillow_cubic_axis(value,out_length,axis):
 """Pillow BICUBIC sampling: a=-0.5, scale widened for downsampling, clipped taps."""
 axis=axis if axis>=0 else value.ndim+axis
 in_length=value.shape[axis]
 scale=in_length/out_length
 filter_scale=max(1.,scale)
 support=2*filter_scale
 radius=math.ceil(support)
 centers=(torch.arange(out_length,device=value.device,dtype=torch.float32)+.5)*scale-.5
 offsets=torch.arange(-radius+1,radius+1,device=value.device,dtype=torch.int64)
 indices=torch.floor(centers).to(torch.int64)[:,None]+offsets[None,:]
 distance=(indices.to(torch.float32)-centers[:,None])/filter_scale
 weights=_mps_cubic_weight(distance,-.5)
 valid=(indices>=0)&(indices<in_length)&(distance.abs()<2)
 weights=torch.where(valid,weights,torch.zeros_like(weights))
 weights=weights/weights.sum(dim=1,keepdim=True)
 gathered_shape=list(value.shape);gathered_shape[axis]=out_length;gathered_shape.insert(axis+1,offsets.numel())
 gathered=value.index_select(axis,indices.clamp(0,in_length-1).reshape(-1)).reshape(gathered_shape)
 weight_shape=[1]*value.ndim;weight_shape[axis]=out_length;weight_shape.insert(axis+1,offsets.numel())
 return (gathered*weights.reshape(weight_shape)).sum(dim=axis+1)

def _mps_sam_video_frames(video_path,image_size,offload_video_to_cpu=False,
                          img_mean=(.485,.456,.406),img_std=(.229,.224,.225),
                          async_loading_frames=False,compute_device=torch.device('mps')):
 """Decode JPEG with Pillow, then perform SAM resize/normalization on MPS."""
 if offload_video_to_cpu or async_loading_frames or torch.device(compute_device).type!='mps':
  raise ValueError('Strict SAM frame loader requires synchronous MPS residency')
 directory=Path(video_path)
 if not directory.is_dir():raise ValueError('SAM source must be the bounded job frame directory')
 paths=sorted((path for path in directory.iterdir() if path.suffix.lower() in ('.jpg','.jpeg')),
             key=lambda path:int(path.stem))
 if not paths:raise ValueError('No SAM frames were decoded')
 mean=torch.tensor(img_mean,dtype=torch.float32,device='mps')[:,None,None]
 std=torch.tensor(img_std,dtype=torch.float32,device='mps')[:,None,None]
 images=[];video_height=video_width=None
 for path in paths:
  with Image.open(path) as source:
   if source.mode!='RGB':raise ValueError('SAM frame decoder requires RGB JPEG data')
   video_width,video_height=source.size
   raw=torch.frombuffer(bytearray(source.tobytes()),dtype=torch.uint8).reshape(video_height,video_width,3).to('mps')
  value=raw.permute(2,0,1).unsqueeze(0).to(torch.float32)
  value=_mps_pillow_cubic_axis(value,int(image_size),-1)
  value=value.round().clamp(0,255)
  value=_mps_pillow_cubic_axis(value,int(image_size),-2)
  value=value.round().clamp(0,255)
  quantized=value.round().clamp(0,255)/255.
  images.append((quantized[0]-mean)/std)
 return images,video_height,video_width

def _install_mps_sam_video_loader():
 """Keep decoded/resize/normalize SAM frames on MPS within this private worker."""
 import sam2.sam2_video_predictor as video_module
 video_module.load_video_frames=_mps_sam_video_frames

def _install_mps_hiera_position_resize(model):
 """Override only SAM2 Hiera's learned positional-embedding resize call."""
 from sam2.modeling.backbones.hieradet import Hiera
 def get_pos_embed(module,hw):
  h,w=hw
  cache=getattr(module,'_aetherflow_mps_pos_cache',{})
  key=(h,w)
  position=cache.get(key)
  if position is None:
   position=_mps_bicubic_position_resize(module.pos_embed,(h,w))
   window=module.pos_embed_window
   position=position+window.tile([x//y for x,y in zip(position.shape,window.shape)])
   cache={key:position}
   module._aetherflow_mps_pos_cache=cache
  return position.permute(0,2,3,1)
 for module in model.modules():
  if isinstance(module,Hiera):
   module._get_pos_embed=MethodType(get_pos_embed,module)

def _hiera_pool_pair(value,name):
 """Normalize only the scalar/two-int tuple forms used by pinned Hiera."""
 if type(value) is int:
  return (value,value)
 if type(value) is tuple and len(value)==2 and all(type(item) is int for item in value):
  return value
 raise ValueError(f'Invalid Hiera pool {name} representation: {value!r}')

def _install_mps_hiera_pool_contiguous(model):
 """Make only pinned Hiera q-pool inputs contiguous before the MPS MaxPool2d call."""
 if os.environ.get('PYTORCH_ENABLE_MPS_FALLBACK')!='0':
  raise RuntimeError('MPS CPU operator fallback must remain disabled')
 from sam2.modeling.backbones.hieradet import Hiera
 hieras=[module for module in model.modules() if isinstance(module,Hiera)]
 if len(hieras)!=1:
  raise ValueError(f'Expected one Hiera module for pool adapter, found {len(hieras)}')
 hiera=hieras[0]
 if tuple(hiera.stage_ends)!=(0,2,13,15) or tuple(hiera.q_pool_blocks)!=(1,3,14) or len(hiera.blocks)!=16:
  raise ValueError('Hiera small-model stage or q-pool schedule changed')
 targets=[]
 for index in hiera.q_pool_blocks:
  block=hiera.blocks[index]
  pool=getattr(block,'pool',None)
  if not isinstance(pool,torch.nn.MaxPool2d) or getattr(getattr(block,'attn',None),'q_pool',None) is not pool:
   raise ValueError(f'Hiera block {index} no longer shares its MaxPool2d between shortcut and q-pool')
  settings={
   'kernel_size':_hiera_pool_pair(pool.kernel_size,'kernel_size'),
   'stride':_hiera_pool_pair(pool.stride,'stride'),
   'padding':_hiera_pool_pair(pool.padding,'padding'),
   'dilation':_hiera_pool_pair(pool.dilation,'dilation'),
  }
  expected={'kernel_size':(2,2),'stride':(2,2),'padding':(0,0),'dilation':(1,1)}
  if settings!=expected or pool.ceil_mode is not False or pool.return_indices is not False:
   raise ValueError(f'Unsupported Hiera block {index} pool configuration: {settings}')
  installed=getattr(pool,'_aetherflow_mps_contiguous_pool_original',None)
  installed_wrapper=getattr(pool,'_aetherflow_mps_contiguous_pool_wrapper',None)
  if installed is not None or installed_wrapper is not None:
   if getattr(pool,'_aetherflow_mps_contiguous_pool_version',None)!=1 or not callable(installed) or not callable(installed_wrapper) or getattr(pool.forward,'__func__',None) is not installed_wrapper:
    raise RuntimeError(f'Hiera block {index} pool has a conflicting contiguous adapter')
   targets.append((index,pool,None,None))
   continue
  original_forward=pool.forward
  def mps_contiguous_forward(module,input,*args,_original=original_forward,**kwargs):
   if not isinstance(input,torch.Tensor) or input.device.type!='mps':
    return _original(input,*args,**kwargs)
   if args or kwargs:
    raise ValueError('Pinned Hiera MPS pool call received unexpected arguments')
   if input.dtype!=torch.float32 or input.ndim!=4 or input.numel()<1 or input.numel()>12_582_912:
    raise ValueError('Pinned Hiera MPS pool input is outside the validated float32 feature bound')
   return _original(input.contiguous())
  targets.append((index,pool,original_forward,mps_contiguous_forward))
 # Validate every scheduled pool before changing any module.
 installed_now=[]
 try:
  for index,pool,original_forward,wrapper in targets:
   if wrapper is None:
    continue
   installed_now.append((pool,original_forward,wrapper))
   pool._aetherflow_mps_contiguous_pool_original=original_forward
   pool._aetherflow_mps_contiguous_pool_wrapper=wrapper
   pool._aetherflow_mps_contiguous_pool_version=1
   pool.forward=MethodType(wrapper,pool)
 except BaseException:
  for pool,original_forward,wrapper in reversed(installed_now):
   pool.forward=original_forward
   for name in ('_aetherflow_mps_contiguous_pool_original','_aetherflow_mps_contiguous_pool_wrapper','_aetherflow_mps_contiguous_pool_version'):
    pool.__dict__.pop(name,None)
  raise
 return {'q_pool_blocks':list(hiera.q_pool_blocks),'newly_wrapped':sum(wrapper is not None for _,_,_,wrapper in targets),'total_validated':len(targets)}

def mps_capability_probe():
 """Execute a small fixed operator set and report observed tensor devices."""
 if os.environ.get('PYTORCH_ENABLE_MPS_FALLBACK')!='0':
  raise RuntimeError('MPS CPU operator fallback is not disabled')
 if not torch.backends.mps.is_available():raise RuntimeError('MPS device is unavailable')
 device=torch.device('mps')
 left=torch.arange(64,dtype=torch.float32,device=device).reshape(8,8)
 right=torch.eye(8,dtype=torch.float32,device=device)
 product=left@right
 convolved=torch.nn.functional.conv2d(left.reshape(1,1,8,8),torch.ones((1,1,3,3),device=device),padding=1)
 resized=_mps_bicubic_position_resize(left.reshape(1,1,8,8),(11,13))
 torch.mps.synchronize()
 devices={str(value.device) for value in (product,convolved,resized)}
 if devices!={'mps:0'}:raise RuntimeError('MPS capability operators did not remain on the GPU')
 return {'protocol':1,'status':'pass','backend':'mps','device':'mps:0','torch_version':torch.__version__,
         'fallback_disabled':True,'matmul_device':str(product.device),'conv_device':str(convolved.device),
         'position_resize_device':str(resized.device)}

def emit(data):
 print(json.dumps(data,separators=(',',':')),flush=True)

def safe_file(root,value):
 p=(root/value).resolve()
 if not p.is_relative_to(root) or not p.is_file():raise ValueError('Invalid job-owned input path')
 return p

def cancelled(root):
 if (root/'cancel').exists():raise InterruptedError('Cancelled')

def points_from_strokes(strokes,width,height,require_foreground=True):
 """Semantic points only. Ordered conflicts use the newest touched region; both classes survive reduction."""
 candidates=[]
 for stroke in strokes:
  if stroke['mode'] not in ('foreground','background'):continue
  points=np.asarray(stroke['points'],dtype=float)
  radius=float(stroke['radius'])
  if not 0<radius<=512 or points.ndim!=2 or points.shape[1]!=2 or len(points)>4096 or not np.isfinite(points).all():raise ValueError('Invalid stroke')
  if len(points)==0:raise ValueError('Empty stroke')
  lengths=np.linalg.norm(np.diff(points,axis=0),axis=1)
  cumulative=np.concatenate(([0.],np.cumsum(lengths)))
  count=min(512,max(1,int(cumulative[-1]/max(2,radius*.5))+1))
  distances=np.linspace(0,cumulative[-1],count)
  samples=np.column_stack([np.interp(distances,cumulative,points[:,axis]) for axis in (0,1)])
  def touched(p):
   if len(points)==1:return np.linalg.norm(p-points[0])<=radius
   a=points[:-1];delta=np.diff(points,axis=0)
   t=np.clip(np.sum((p-a)*delta,axis=1)/np.maximum(np.sum(delta*delta,axis=1),1e-12),0,1)
   return np.any(np.linalg.norm(p-(a+t[:,None]*delta),axis=1)<=radius)
  candidates=[(p,c) for p,c in candidates if not touched(p)]
  candidates.extend((p,1 if stroke['mode']=='foreground' else 0) for p in samples)
  reduced=[]
  for cls in (1,0):
   values=[p for p,c in candidates if c==cls]
   if values:
    reduced.extend((values[i],cls) for i in np.linspace(0,len(values)-1,min(96,len(values))).round().astype(int))
  candidates=reduced
 result=[]
 for cls in [1,0]:
  values=[p for p,c in candidates if c==cls]
  if values:
   # Even sampling includes each class's most recent point; no implied unpainted background.
   indices=np.linspace(0,len(values)-1,min(16,len(values))).round().astype(int)
   result.extend((values[i],cls) for i in indices)
 if require_foreground and not any(c==1 for _,c in result):raise ValueError('Paint a foreground selection stroke first')
 xy=np.array([p for p,_ in result],np.float32)
 xy[:,0]=np.clip(xy[:,0],0,width-1);xy[:,1]=np.clip(xy[:,1],0,height-1)
 return xy,np.array([c for _,c in result],np.int32)

def refine_cpu_reference(rgb,mask,strokes,scale,root,band):
 """Closed-form color-line alpha solve, not smoothing segmentation probabilities."""
 if getattr(sys,'frozen',False):raise ValueError('CPU matting oracle is source-only; the frozen production runtime requires MPS')
 from scipy.ndimage import binary_erosion,binary_dilation
 from pymatting import estimate_alpha_cf
 if not mask.any() or mask.all():raise ValueError('Empty/full selection lacks foreground/background constraints')
 band=max(1,min(32,int(round(band*scale))))
 fg=binary_erosion(mask,iterations=band,border_value=0)
 bg=~binary_dilation(mask,iterations=band,border_value=0)
 trimap=np.full(mask.shape,.5);trimap[fg]=1;trimap[bg]=0
 for stroke in strokes:
  mode=stroke['mode']
  if mode not in ('unknown','known_foreground','known_background'):continue
  canvas=Image.new('L',(mask.shape[1],mask.shape[0]));draw=ImageDraw.Draw(canvas)
  pts=[(float(p[0])*scale,float(p[1])*scale) for p in stroke['points']]
  r=float(stroke['radius'])*scale
  if len(pts)>1:draw.line(pts,fill=255,width=max(1,int(r*2)))
  for x,y in pts:draw.ellipse((x-r,y-r,x+r,y+r),fill=255)
  trimap[np.asarray(canvas)>0]={'unknown':.5,'known_foreground':1,'known_background':0}[mode]
 if (trimap==0).sum()<4 or (trimap==1).sum()<4:raise ValueError('Matting needs known foreground and background; reduce Unknown region or add constraints')
 def progress(*_):cancelled(root)
 alpha=estimate_alpha_cf(rgb.astype(np.float64),trimap,cg_kwargs={'maxiter':1200,'rtol':1e-6,'callback':progress})
 if not np.isfinite(alpha).all():raise ValueError('Nonfinite matte result')
 return np.clip(alpha,0,1),trimap

def _mps_closed_form_alpha(rgb,trimap,root,diagnostics=None):
 """Matrix-free float32 port of PyMatting's radius-one closed-form Laplacian/CG."""
 if rgb.device.type!='mps' or trimap.device.type!='mps' or rgb.ndim!=3 or rgb.shape[-1]!=3:
  raise ValueError('Closed-form MPS matting requires HWC RGB and trimap tensors on MPS')
 height,width=trimap.shape
 if height<3 or width<3:raise ValueError('Matting raster must be at least 3x3')
 if not torch.isfinite(rgb).all().item():raise ValueError('Nonfinite refinement image')
 unknown=trimap==.5
 rows=unknown.any(dim=1);columns=unknown.any(dim=0)
 y0=int(torch.argmax(rows.to(torch.int32)).item());x0=int(torch.argmax(columns.to(torch.int32)).item())
 y1=height-int(torch.argmax(torch.flip(rows,dims=(0,)).to(torch.int32)).item())
 x1=width-int(torch.argmax(torch.flip(columns,dims=(0,)).to(torch.int32)).item())
 crop_y0=max(0,y0-2);crop_x0=max(0,x0-2);crop_y1=min(height,y1+2);crop_x1=min(width,x1+2)
 if (crop_y0,crop_x0,crop_y1,crop_x1)!=(0,0,height,width):
  result=trimap.clone()
  result[crop_y0:crop_y1,crop_x0:crop_x1]=_mps_closed_form_alpha(
   rgb[crop_y0:crop_y1,crop_x0:crop_x1],trimap[crop_y0:crop_y1,crop_x0:crop_x1],root,diagnostics)
  return result
 known=~unknown
 patches=torch.stack([rgb[y:y+height-2,x:x+width-2] for y in range(3) for x in range(3)],dim=-2)
 patches=patches.reshape(-1,9,3)
 centered=patches-patches.mean(dim=1,keepdim=True)
 covariance=torch.bmm(centered.transpose(1,2),centered)/9.
 regularization=1e-7/9.
 covariance=covariance+torch.eye(3,dtype=torch.float32,device='mps').unsqueeze(0)*regularization
 inverse=torch.linalg.inv(covariance)
 if not torch.isfinite(inverse).all().item():raise ValueError('Closed-form matting covariance is not positive definite')
 projected=torch.bmm(centered,inverse)
 affinity=torch.bmm(projected,centered.transpose(1,2))
 identity=torch.eye(9,dtype=torch.float32,device='mps').unsqueeze(0)
 local=identity-(1+affinity)/9.
 known_windows=torch.stack([known[y:y+height-2,x:x+width-2] for y in range(3) for x in range(3)],dim=-1)
 active=(~known_windows.all(dim=-1)).reshape(-1)
 local=torch.where(active[:,None,None],local,torch.zeros_like(local))
 local_flat=local
 local=local.reshape(height-2,width-2,9,9)
 diagonal=local.diagonal(dim1=2,dim2=3)
 import torch.nn.functional as functional
 diagonal_canvas=torch.stack([
  functional.pad(diagonal[:,:,index],(1+index%3-1,1-(index%3-1),1+index//3-1,1-(index//3-1)))
  for index in range(9)
 ],dim=0).sum(dim=0)
 diagonal_canvas=torch.where(unknown,diagonal_canvas.clamp_min(1e-12),torch.ones_like(diagonal_canvas))

 def apply_laplacian(values):
  vector_windows=torch.stack([values[y:y+height-2,x:x+width-2] for y in range(3) for x in range(3)],dim=-1)
  products=torch.matmul(local_flat,vector_windows.reshape(-1,9,1)).reshape(height-2,width-2,9)
  return torch.stack([
   functional.pad(products[:,:,index],(1+index%3-1,1-(index%3-1),1+index//3-1,1-(index//3-1)))
   for index in range(9)
  ],dim=0).sum(dim=0)

 foreground=(trimap==1).to(torch.float32)
 rhs=torch.where(unknown,-apply_laplacian(foreground),torch.zeros_like(foreground))
 norm_b=float(torch.linalg.vector_norm(rhs).item())
 if not math.isfinite(norm_b):raise ValueError('Nonfinite closed-form matting system')
 if norm_b==0:
  if diagnostics is not None:diagnostics['cg_iterations']=0
  return torch.where(unknown,torch.zeros_like(trimap),trimap).clamp(0,1)
 if diagonal_canvas.shape!=rhs.shape:raise ValueError(f'Closed-form matting diagonal shape mismatch: {tuple(diagonal_canvas.shape)} vs {tuple(rhs.shape)}')
 x=torch.zeros_like(rhs);residual=rhs.clone();z=residual/diagonal_canvas;direction=z.clone()
 rz=torch.sum(residual*z);threshold=1e-6*norm_b
 converged=False
 for iteration in range(1200):
  if iteration%8==0:cancelled(root)
  applied=torch.where(unknown,apply_laplacian(torch.where(unknown,direction,torch.zeros_like(direction))),direction)
  denom=torch.sum(direction*applied)
  step=rz/denom;x=x+step*direction;residual=residual-step*applied
  z=residual/diagonal_canvas;next_rz=torch.sum(residual*z)
  direction=z+(next_rz/rz)*direction;rz=next_rz
  if iteration%8==0 or iteration==1199:
   # Keep CG scalar state on MPS. Reading one packed status vector every eight
   # iterations avoids synchronizing the host for each dot product and norm.
   norm_r=torch.linalg.vector_norm(residual)
   status=torch.stack((denom,norm_r,next_rz)).detach().cpu().tolist()
   denom_value,norm_value,next_rz_value=(float(value) for value in status)
   if not math.isfinite(denom_value) or denom_value<=0:raise ValueError('Closed-form matting CG encountered an invalid denominator')
   if not math.isfinite(norm_value):raise ValueError('Nonfinite closed-form matting residual')
   if not math.isfinite(next_rz_value) or next_rz_value<=0:raise ValueError('Closed-form matting CG became singular')
   if norm_value<threshold:converged=True;break
 if not converged:raise ValueError('Closed-form MPS matting did not converge within 1200 iterations')
 if diagnostics is not None:diagnostics['cg_iterations']=iteration+1
 alpha=torch.where(unknown,x,trimap).clamp(0,1)
 if not torch.isfinite(alpha).all().item():raise ValueError('Nonfinite matte result')
 return alpha

def _mps_refine(rgb,mask,strokes,scale,root,band,diagnostics=None):
 """GPU mask morphology, trimap constraints and closed-form matte solve."""
 if rgb.device.type!='mps' or mask.device.type!='mps' or rgb.ndim!=3 or mask.ndim!=2:
  raise ValueError('MPS refinement inputs must remain resident on the GPU')
 if not torch.any(mask).item() or torch.all(mask).item():
  raise ValueError('Empty/full selection lacks foreground/background constraints')
 iterations=max(1,min(32,int(round(band*scale))))
 foreground=_mps_binary_morphology(mask,iterations,False)
 background=~_mps_binary_morphology(mask,iterations,True)
 trimap=torch.full(mask.shape,.5,dtype=torch.float32,device='mps')
 trimap=torch.where(foreground,torch.ones_like(trimap),trimap)
 trimap=torch.where(background,torch.zeros_like(trimap),trimap)
 height,width=mask.shape
 yy=torch.arange(height,device='mps',dtype=torch.float32)[:,None]
 xx=torch.arange(width,device='mps',dtype=torch.float32)[None,:]
 for stroke in strokes:
  mode=stroke['mode']
  if mode not in ('unknown','known_foreground','known_background'):continue
  points=[(float(point[0])*scale,float(point[1])*scale) for point in stroke['points']]
  radius=float(stroke['radius'])*scale
  if not points or not math.isfinite(radius) or radius<=0:raise ValueError('Invalid refinement constraint stroke')
  painted=torch.zeros((height,width),dtype=torch.bool,device='mps')
  for px,py in points:
   ellipse=((xx-px)/max(radius,1e-6))**2+((yy-py)/max(radius,1e-6))**2<=1
   painted=torch.logical_or(painted,ellipse)
  if len(points)>1:
   line_radius=max(1,int(radius*2))/2
   for (x0,y0),(x1,y1) in zip(points,points[1:]):
    dx=x1-x0;dy=y1-y0;length=max(dx*dx+dy*dy,1e-12)
    t=((xx-x0)*dx+(yy-y0)*dy)/length
    t=t.clamp(0,1)
    distance=(xx-(x0+t*dx))**2+(yy-(y0+t*dy))**2
    painted=torch.logical_or(painted,distance<=line_radius*line_radius)
  value={'unknown':.5,'known_foreground':1.,'known_background':0.}[mode]
  trimap=torch.where(painted,torch.full_like(trimap,value),trimap)
 if int((trimap==0).sum().item())<4 or int((trimap==1).sum().item())<4:
  raise ValueError('Matting needs known foreground and background; reduce Unknown region or add constraints')
 return _mps_closed_form_alpha(rgb,trimap,root,diagnostics),trimap

def load_model(path,device):
 global predictor,model_path
 if device not in ('mps','cpu','cuda'):raise ValueError('Unsupported device')
 if device=='mps' and not torch.backends.mps.is_available():raise ValueError('MPS unavailable; explicitly choose CPU')
 if device=='cuda' and not torch.cuda.is_available():raise ValueError('CUDA unavailable; explicitly choose CPU')
 path=Path(path).resolve()
 key=(str(path),device)
 if key==model_path and predictor is not None:return
 if path.stat().st_size>200*1024*1024:raise ValueError('Model size invalid')
 with path.open('rb') as f:digest=hashlib.file_digest(f,'sha256').hexdigest()
 if digest!=MODEL_HASH:raise ValueError('Unapproved or corrupt model checkpoint')
 predictor=build_sam2_video_predictor(CONFIG,str(path),device=device,apply_postprocessing=False)
 if device=='mps':
  if os.environ.get('PYTORCH_ENABLE_MPS_FALLBACK')!='0':raise ValueError('MPS CPU operator fallback must remain disabled')
  _install_mps_sam_antialias_dispatch(predictor)
  _install_mps_hiera_position_resize(predictor)
  _install_mps_sam_video_loader()
  parameter_devices={parameter.device.type for parameter in predictor.parameters()}
  if parameter_devices!={'mps'}:raise ValueError('SAM model parameters are not entirely resident on MPS')
  _install_mps_hiera_pool_contiguous(predictor)
 model_path=key

def gpu_retry_prompt(mask,strokes,width,height,scale=1.):
 if mask.device.type!='mps' or mask.dtype!=torch.bool or mask.ndim!=2 or max(mask.shape)>512 or min(mask.shape)<1:
  raise ValueError('Retry seed requires a bounded MPS binary mask')
 if os.environ.get('PYTORCH_ENABLE_MPS_FALLBACK')!='0':raise ValueError('Retry seed requires CPU fallback disabled')
 h,w=mask.shape
 xs=torch.arange(w,device='mps',dtype=torch.float32)[None,:]
 ys=torch.arange(h,device='mps',dtype=torch.float32)[:,None]
 bounds=torch.stack([torch.where(mask,xs,float(w)).amin(),torch.where(mask,ys,float(h)).amin(),torch.where(mask,xs,-1.).amax(),torch.where(mask,ys,-1.).amax()])
 x0,y0,x1,y1=bounds.cpu().tolist()
 if x0>x1 or y0>y1:raise ValueError('Retry seed has no selected extent')
 mx=max(4.,(x1-x0)*.05);my=max(4.,(y1-y0)*.05)
 box=np.array([max(0.,x0-mx),max(0.,y0-my),min(float(w),x1+1.+mx),min(float(h),y1+1.+my)],dtype=np.float32)
 xy,labels=points_from_strokes(strokes,width,height)
 points=[];classes=[]
 for cls in (1,0):
  chosen=xy[labels==cls]
  if len(chosen):
   for index in np.linspace(0,len(chosen)-1,min(3,len(chosen))).round().astype(int):
    points.append(chosen[index]*scale);classes.append(cls)
 return np.array(points,dtype=np.float32),np.array(classes,dtype=np.int32),box


def analyze(req):
 if getattr(sys,'frozen',False) and req.get('device')!='mps':raise ValueError('The frozen production Roto runtime requires MPS; CPU/CUDA reference modes are source-only')
 started=time.perf_counter();metrics={};refine_seconds=0.;write_seconds=0.
 root=Path(req['directory']).resolve()
 job=req['id']
 frames=req['frames'];strokes=req['strokes']
 if not 1<=len(frames)<=MAX_FRAMES or len(strokes)>256:raise ValueError('Span/stroke limit exceeded')
 if req['device']=='mps':
  metrics['mps_budget']=_mps_budget_preflight(torch.mps)
 dims=req['source_size'];width,height=map(int,dims)
 if min(dims)<1 or max(dims)>16384:raise ValueError('Invalid dimensions')
 emit({'id':job,'stage':'loading','device':req['device']})
 t=time.perf_counter()
 if not req.get('refine_only'):load_model(req['model'],req['device'])
 metrics['model_load_seconds']=time.perf_counter()-t
 t=time.perf_counter();cancelled(root)
 input_dir=root/'sam-frames';input_dir.mkdir(exist_ok=True)
 refine_dir=root/'refine-frames';refine_dir.mkdir(exist_ok=True)
 scale=min(1.,512/max(width,height));size=(max(1,round(width*scale)),max(1,round(height*scale)))
 for i,frame in enumerate(frames):
  cancelled(root)
  with Image.open(safe_file(root,frame['path'])) as image:
   if image.width*image.height>4096*4096:raise ValueError('Input raster too large')
   if req['device']=='mps':
    if image.mode!='RGB':raise ValueError('Roto worker input must be decoded RGB')
    raw=image.tobytes()
    if image.size!=size:
     pixels=_mps_lanczos_resize_rgb(raw,image.width,image.height,size).cpu().contiguous().numpy().tobytes()
    else:pixels=raw
    rgb=Image.frombytes('RGB',size,pixels)
   else:rgb=image.convert('RGB').resize(size,Image.Resampling.LANCZOS)
   rgb.save(input_dir/f'{i:05}.jpg',quality=100,subsampling=0)
   rgb.save(refine_dir/f'{i:05}.png')
 metrics['prepare_seconds']=time.perf_counter()-t
 if req.get('refine_only'):
  mask=rgb=alpha=trimap=None
  try:
   for i,frame in enumerate(frames):
    cancelled(root);f=frame['frame']
    if req['device']=='mps':
     mask=_mps_read_binary_mask(safe_file(root,frame['segmentation']),size)
     rgb=_mps_read_rgb_unit(refine_dir/f'{i:05}.png')
    else:
     with Image.open(safe_file(root,frame['segmentation'])) as image:mask=np.asarray(image.convert('L').resize(size,Image.Resampling.NEAREST))>127
     with Image.open(refine_dir/f'{i:05}.png') as image:rgb=np.asarray(image).astype(float)/255
    if req.get('defer_refinement') and req['device']=='mps':
     _write_mps_selection(root,f,mask)
     area=float(mask.float().mean().item())
     emit({'id':job,'stage':'frame','frame':f,'segmentation':f'seg-{f}.png','size':list(size),'area_fraction':area,'absent':area==0.,'presence_logit':None})
     continue
    emit({'id':job,'stage':'refining without inference','frame':f})
    if req['device']=='mps':alpha,trimap=_mps_refine(rgb,mask,[s for s in strokes if s['frame']==f],scale,root,float(req.get('band',6)))
    else:alpha,trimap=refine_cpu_reference(rgb,mask,[s for s in strokes if s['frame']==f],scale,root,float(req.get('band',6)))
    if req['device']=='mps':_write_mps_frame(root,f,mask,alpha,trimap);area=float(mask.float().mean().item())
    else:
     for name,data in [('seg',mask.astype(np.uint8)*255),('alpha',np.round(alpha*65535).astype(np.uint16)),('trimap',np.round(trimap*255).astype(np.uint8))]:
      temp=root/f'{name}-{f}.partial.png';Image.fromarray(data).save(temp);os.replace(temp,root/f'{name}-{f}.png')
     area=float(mask.mean())
    emit({'id':job,'stage':'frame','frame':f,'alpha':f'alpha-{f}.png','segmentation':f'seg-{f}.png','trimap':f'trimap-{f}.png','size':list(size),'area_fraction':area})
   emit({'id':job,'stage':'complete'});return
  finally:
   mask=rgb=alpha=trimap=None
   _release_sam_request_state(None,None,torch.mps if req['device']=='mps' else None)
 indices={f['frame']:i for i,f in enumerate(frames)}
 seed=indices[req['seed']];reverse=bool(req['reverse'])
 state=None;propagation=None;logits=None;mask=None;rgb=None;alpha=None;trimap=None;seed_mask=None;seed_output=None
 previous=None;previous_image=None;estimate=None;points=None;labels=None
 try:
  with torch.inference_mode():
   t=time.perf_counter()
   # Keep SAM's persistent state on MPS for MPS inference to avoid repeated
   # CPU<->GPU state transfers. CPU and CUDA debug paths retain CPU offload.
   state=predictor.init_state(str(input_dir),offload_video_to_cpu=False,
                              offload_state_to_cpu=req['device']!='mps')
   for f,i in indices.items():
    local=[s for s in strokes if s['frame']==f and s['mode'] in ('foreground','background')]
    existing=frames[i].get('segmentation') if local or f==req['seed'] else None
    if existing:
     if req['device']=='mps':estimate=_mps_read_binary_mask(safe_file(root,existing),size)
     else:
      with Image.open(safe_file(root,existing)) as image:estimate=np.asarray(image.convert('L').resize(size,Image.Resampling.NEAREST))>127
     if req['device']=='mps' and tuple(estimate.shape)!=(predictor.image_size,predictor.image_size):
      estimate=_mps_resize_prior_mask_for_sam(estimate,int(predictor.image_size))
     predictor.add_new_mask(state,frame_idx=i,obj_id=1,mask=estimate)
    if not local:continue
    points,labels=points_from_strokes(local,width,height,require_foreground=not bool(existing));points*=scale
    seed_output=predictor.add_new_points_or_box(state,frame_idx=i,obj_id=1,points=points,labels=labels,clear_old_points=True)
    gate=req.get('_seed_gate')
    if gate is not None and f==req['seed']:
     if not callable(gate) or req['device']!='mps' or not req.get('defer_refinement'):raise ValueError('Invalid internal seed gate')
     for attempt in range(2):
      prediction=seed_output[2]
      if prediction.device.type!='mps':raise ValueError('Seed prediction left MPS')
      seed_mask=prediction[0,0]>0
      decision=gate(seed_mask,attempt)
      if decision=='accept':break
      if decision!='retry' or attempt!=0:raise ValueError('Seed retry exhausted')
      retry_points,retry_labels,box=gpu_retry_prompt(seed_mask,local,width,height,scale)
      seed_output=predictor.add_new_points_or_box(state,frame_idx=i,obj_id=1,points=retry_points,labels=retry_labels,box=box,clear_old_points=True)
     else:raise ValueError('Seed retry exhausted')

   if not frames[seed].get('segmentation') and not any(s['frame']==req['seed'] and s['mode']=='foreground' for s in strokes):raise ValueError('Base frame needs a foreground stroke')
   metrics['seed_seconds']=time.perf_counter()-t
   propagation_started=time.perf_counter()
   previous=None;previous_image=None;previous_absent=False
   propagation=predictor.propagate_in_video(state,start_frame_idx=seed,max_frame_num_to_track=len(frames)-1,reverse=reverse)
   for i,_,logits in propagation:
    cancelled(root)
    if req['device']=='mps':
     if logits.device.type!='mps':raise ValueError('SAM prediction tensor left the MPS device')
     torch.mps.synchronize()
    f=frames[i]['frame']
    if req['device']=='mps':
     mask=logits[0,0]>0
     rgb=_mps_read_rgb_unit(refine_dir/f'{i:05}.png')
     area=float(mask.float().mean().item())
    else:
     mask=logits[0,0].cpu().numpy()>0
     with Image.open(refine_dir/f'{i:05}.png') as image:rgb=np.asarray(image).astype(float)/255
     area=float(mask.mean())
    outputs=state['output_dict_per_obj'][0]
    current=outputs['cond_frame_outputs'].get(i,outputs['non_cond_frame_outputs'].get(i))
    if current is None or 'object_score_logits' not in current:raise ValueError('Missing object-presence evidence')
    score=float(current['object_score_logits'].reshape(-1)[0].item())
    if not math.isfinite(score):raise ValueError('Non-finite object-presence evidence')
    has_foreground=any(s['frame']==f and s['mode'] in ('foreground','known_foreground') for s in strokes)
    absent=score<=0 and area<.0001 and not has_foreground
    if area>.98 or (area<.0001 and not absent):raise ValueError(f'Uncertain frame {f}: mask collapsed without confirmed absence or filled frame; add a correction')
    if absent:mask=torch.zeros_like(mask)
    if i==seed and req.get('_seed_gate') is not None:
     mask=seed_mask
     area=float(mask.float().mean().item())
    if previous is not None:
     old_area=float(previous.float().mean().item()) if req['device']=='mps' else float(previous.mean())
     jump=abs(area-old_area)/max(old_area,.001)
     cut=float(torch.abs(rgb-previous_image).mean().item()) if req['device']=='mps' else float(np.abs(rgb-previous_image).mean())
     if cut>.3 or (not absent and not previous_absent and jump>1.5):raise ValueError(f'Uncertain frame {f}: abrupt selection/image change; start a new span')
    emit({'id':job,'stage':'refining','frame':f})
    if req.get('defer_refinement') and req['device']=='mps':
     cancelled(root)
     _write_mps_selection(root,f,mask)
     emit({'id':job,'stage':'frame','frame':f,'segmentation':f'seg-{f}.png','size':list(size),'area_fraction':area,'absent':absent,'presence_logit':score})
     previous=mask;previous_image=rgb;previous_absent=absent
     continue
    # Semantic selection strokes are not opaque-alpha constraints. Refine strokes are frame-local.
    t=time.perf_counter()
    if req['device']=='mps':alpha,trimap=_mps_refine(rgb,mask,[s for s in strokes if s['frame']==f],scale,root,float(req.get('band',6)))
    else:alpha,trimap=refine_cpu_reference(rgb,mask,[s for s in strokes if s['frame']==f],scale,root,float(req.get('band',6)))
    refine_seconds+=time.perf_counter()-t
    t=time.perf_counter();cancelled(root)
    if req['device']=='mps':_write_mps_frame(root,f,mask,alpha,trimap)
    else:
     for name,data in [('seg',mask.astype(np.uint8)*255),('alpha',np.round(alpha*65535).astype(np.uint16)),('trimap',np.round(trimap*255).astype(np.uint8))]:
      temp=root/f'{name}-{f}.partial.png';Image.fromarray(data).save(temp);os.replace(temp,root/f'{name}-{f}.png')
    emit({'id':job,'stage':'frame','frame':f,'alpha':f'alpha-{f}.png','segmentation':f'seg-{f}.png','trimap':f'trimap-{f}.png','size':list(size),'area_fraction':area})
    write_seconds+=time.perf_counter()-t
    previous=mask;previous_image=rgb
   metrics['propagation_and_transfer_seconds']=time.perf_counter()-propagation_started-refine_seconds-write_seconds
 finally:
  # Clear all locals held by this frame before rethrow; Python exception tracebacks
  # can otherwise keep GPU tensors and SAM's per-frame state alive.
  iterator=propagation
  propagation=None
  state_to_release=state
  state=None
  logits=mask=rgb=alpha=trimap=previous=previous_image=estimate=points=labels=seed_mask=seed_output=None
  # Cleanup errors are suppressed inside this helper so request errors retain
  # their original type and traceback.
  _release_sam_request_state(state_to_release,iterator,
      torch.mps if req['device']=='mps' else None)
  state_to_release=None;iterator=None
 metrics.update(refinement_seconds=refine_seconds,result_write_seconds=write_seconds,total_seconds=time.perf_counter()-started,peak_rss_bytes=(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss*(1 if sys.platform=='darwin' else 1024) if resource else None),mps_allocated_bytes=torch.mps.current_allocated_memory() if req['device']=='mps' else 0,mps_driver_bytes=torch.mps.driver_allocated_memory() if req['device']=='mps' else 0)
 emit({'id':job,'stage':'complete','metrics':metrics})

def main():
 torch.set_num_threads(4)
 emit({'version':VERSION,'stage':'ready','model':'sam2.1_hiera_small','mps':torch.backends.mps.is_available(),'mps_fallback':os.environ.get('PYTORCH_ENABLE_MPS_FALLBACK'),'cuda':False if getattr(sys,'frozen',False) else torch.cuda.is_available(),'cpu':not getattr(sys,'frozen',False)})
 for line in sys.stdin:
  req={}
  try:
   if len(line)>1024*1024:raise ValueError('Request too large')
   req=json.loads(line)
   if req.get('version')!=VERSION:raise ValueError('Protocol version mismatch')
   if req['op']=='shutdown':
    # Avoid PyTorch/MPS interpreter-finalization hangs in the frozen worker.
    # Requests are synchronous; all asset handles are already closed here.
    sys.stdout.flush();sys.stderr.flush();os._exit(0)
   if req['op']=='verify_model':
    path=Path(req['model'])
    if not path.is_file() or path.stat().st_size>200*1024*1024:raise ValueError('Invalid checkpoint size')
    with path.open('rb') as f:digest=hashlib.file_digest(f,'sha256').hexdigest()
    if digest!=MODEL_HASH:raise ValueError('Unapproved or corrupt checkpoint')
    emit({'id':req['id'],'stage':'verified','sha256':digest});continue
   if req['op']!='analyze':raise ValueError('Unknown operation')
   analyze(req)
  except InterruptedError as e:emit({'id':req.get('id'),'stage':'cancelled','message':str(e)})
  except Exception as e:
   traceback.print_exc(file=sys.stderr)
   emit({'id':req.get('id'),'stage':'error','message':str(e)[:1024]})

BROKER_MAX_HEADER=1024*1024
BROKER_MAX_INPUT=64*1024*1024
BROKER_MAX_OUTPUT=48*1024*1024
BROKER_MAX_FRAMES=48

def _read_exact(stream,length):
 if length<0:raise ValueError('Negative broker length')
 result=bytearray()
 while len(result)<length:
  block=stream.read(min(1024*1024,length-len(result)))
  if not block:raise EOFError('Truncated broker stream')
  result.extend(block)
 return bytes(result)

def _read_record(stream):
 length=struct.unpack('>I',_read_exact(stream,4))[0]
 if not 1<=length<=BROKER_MAX_HEADER:raise ValueError('Broker header exceeds limit')
 value=json.loads(_read_exact(stream,length))
 if not isinstance(value,dict):raise ValueError('Broker header must be an object')
 return value

def _read_exact_fd(fd,length):
 if type(length) is not int or length<0:raise ValueError('Invalid broker read length')
 result=bytearray()
 while len(result)<length:
  try:block=os.read(fd,min(1024*1024,length-len(result)))
  except InterruptedError:continue
  if not block:raise EOFError('Truncated broker stream')
  result.extend(block)
 return bytes(result)

def _read_record_fd(fd):
 length=struct.unpack('>I',_read_exact_fd(fd,4))[0]
 if not 1<=length<=BROKER_MAX_HEADER:raise ValueError('Broker header exceeds limit')
 value=json.loads(_read_exact_fd(fd,length))
 if not isinstance(value,dict):raise ValueError('Broker header must be an object')
 return value

def _exact_keys(value,keys):
 if not isinstance(value,dict) or set(value)!=set(keys):raise ValueError('Invalid broker fields')

def _receive_checkpoint(input_fd, destination, expected_bytes=184416285,
                        expected_sha256='6d1aa6f30de5c92224f8172114de081d104bbd23dd9dc5c58996f0cad5dc4d38'):
 """Accept fixed enrolled checkpoint bytes, never a caller filesystem path."""
 length=struct.unpack('>Q',_read_exact_fd(input_fd,8))[0]
 if length!=expected_bytes:raise ValueError('External checkpoint size differs from enrollment')
 digest=hashlib.sha256();remaining=length
 with destination.open('xb') as output:
  while remaining:
   block=_read_exact_fd(input_fd,min(1024*1024,remaining))
   output.write(block);digest.update(block);remaining-=len(block)
 if digest.hexdigest()!=expected_sha256:raise ValueError('External checkpoint checksum differs from enrollment')
 return destination

def broker_main(external_model=False):
 """Read only bounded decoded pixels; never accept caller paths or commands."""
 root=None
 input_fd=sys.stdin.fileno()
 try:
  # Use raw descriptor reads consistently: the cancellation watcher runs
  # concurrently after the request body, and must not hold BufferedReader's
  # lock while the interpreter closes stdin during worker shutdown.
  external_checkpoint=None
  if external_model:
   root=Path(tempfile.mkdtemp(prefix='afs-roto-broker-'))
   external_checkpoint=_receive_checkpoint(input_fd,root/'checkpoint.pt')
  header=_read_record_fd(input_fd)
  _exact_keys(header,('protocol','operation','token','device','seed_ordinal','reverse','band','refine_only','frames','strokes'))
  token=header['token']
  if header['protocol']!=3 or header['operation']!='analyze' or header['device']!='mps' or not isinstance(token,str) or len(token)!=32 or any(c not in '0123456789abcdef' for c in token):raise ValueError('Invalid broker identity or GPU device')
  descriptors=header['frames'];strokes=header['strokes']
  if not isinstance(descriptors,list) or not 1<=len(descriptors)<=BROKER_MAX_FRAMES or not isinstance(strokes,list) or len(strokes)>256:raise ValueError('Broker count limit exceeded')
  ordinals=set();total=0;dims=[]
  for frame in descriptors:
   _exact_keys(frame,('ordinal','width','height','rgb_len','prior_mask_len'))
   ordinal,width,height,rgb_len,prior_len=(frame[k] for k in ('ordinal','width','height','rgb_len','prior_mask_len'))
   if any(type(v) is not int for v in (ordinal,width,height,rgb_len,prior_len)) or ordinal<0 or ordinal in ordinals or not 1<=width<=512 or not 1<=height<=512:raise ValueError('Invalid broker frame descriptor')
   pixels=width*height
   if rgb_len!=pixels*3 or prior_len not in (0,pixels):raise ValueError('Invalid broker frame byte count')
   total+=rgb_len+prior_len
   if total>BROKER_MAX_INPUT:raise ValueError('Broker input limit exceeded')
   ordinals.add(ordinal);dims.append((ordinal,width,height))
  if type(header['seed_ordinal']) is not int or header['seed_ordinal'] not in ordinals or type(header['reverse']) is not bool or type(header['refine_only']) is not bool or not isinstance(header['band'],(int,float)) or not 1<=float(header['band'])<=32:raise ValueError('Invalid broker controls')
  frame_by_ordinal={}
  for stroke in strokes:
   _exact_keys(stroke,('ordinal','mode','radius','points'))
   if type(stroke['ordinal']) is not int or stroke['ordinal'] not in ordinals or stroke['mode'] not in ('foreground','background','unknown','known_foreground','known_background') or not isinstance(stroke['radius'],(int,float)) or not 0.5<=float(stroke['radius'])<=512 or not isinstance(stroke['points'],list) or not 1<=len(stroke['points'])<=4096:raise ValueError('Invalid broker stroke')
   if not all(isinstance(p,list) and len(p)==2 and all(isinstance(v,(int,float)) and np.isfinite(v) for v in p) for p in stroke['points']):raise ValueError('Invalid broker point')
  if root is None:root=Path(tempfile.mkdtemp(prefix='afs-roto-broker-'))
  frames=[]
  for ordinal,width,height in dims:
   desc=next(f for f in descriptors if f['ordinal']==ordinal)
   rgb=_read_exact_fd(input_fd,desc['rgb_len'])
   image=Image.frombytes('RGB',(width,height),rgb)
   path=f'input-{ordinal}.png';image.save(root/path,format='PNG')
   record={'frame':ordinal,'path':path}
   if desc['prior_mask_len']:
    mask=_read_exact_fd(input_fd,desc['prior_mask_len'])
    prior=f'estimate-{ordinal}.png';Image.frombytes('L',(width,height),mask).save(root/prior,format='PNG');record['segmentation']=prior
   frames.append(record);frame_by_ordinal[ordinal]=record
  for stroke in strokes:
   width,height=next((w,h) for ordinal,w,h in dims if ordinal==stroke['ordinal'])
   if any(x<0 or y<0 or x>=width or y>=height for x,y in stroke['points']):raise ValueError('Broker point outside raster')
  binary_output=sys.stdout.buffer
  decisions=queue.Queue(maxsize=2);control_errors=[]
  def watch_control():
   try:
    while True:
     control=_read_record_fd(input_fd)
     if control.get('operation')=='cancel':
      _exact_keys(control,('protocol','operation','token'))
      if control!={'protocol':3,'operation':'cancel','token':token}:raise ValueError('Invalid cancellation identity')
      try:(root/'cancel').write_bytes(b'cancel')
      except FileNotFoundError:return
      return
     _exact_keys(control,('protocol','operation','token','attempt','decision'))
     if control['protocol']!=3 or control['operation']!='seed-decision' or control['token']!=token or type(control['attempt']) is not int or control['attempt'] not in (0,1) or control['decision'] not in ('accept','retry'):
      raise ValueError('Invalid seed decision')
     decisions.put_nowait(control)
   except EOFError:return
   except (ValueError,TypeError,json.JSONDecodeError,queue.Full):
    control_errors.append('Invalid Roto control record')
  threading.Thread(target=watch_control,name='roto-broker-control',daemon=True).start()
  def seed_gate(mask,attempt):
   if mask.device.type!='mps' or mask.ndim!=2 or mask.dtype!=torch.bool:raise ValueError('Invalid MPS seed preview')
   h,w=mask.shape
   selection=(mask.to(torch.uint8)*255).cpu().contiguous().numpy().tobytes()
   record={'protocol':3,'operation':'seed','token':token,'attempt':attempt,'ordinal':header['seed_ordinal'],'width':w,'height':h,'selection8_len':len(selection)}
   encoded=json.dumps(record,separators=(',',':')).encode()
   binary_output.write(struct.pack('>I',len(encoded)));binary_output.write(encoded);binary_output.write(selection);binary_output.flush()
   deadline=time.monotonic()+45.
   while True:
    cancelled(root)
    if control_errors:raise ValueError(control_errors[0])
    if time.monotonic()>deadline:raise ValueError('Seed decision timed out')
    try:control=decisions.get(timeout=.05)
    except queue.Empty:continue
    if control['attempt']!=attempt or (attempt==1 and control['decision']=='retry'):raise ValueError('Seed decision attempt mismatch')
    return control['decision']
  # The host owns the source-frame mapping. This worker sees only contiguous
  # local ordinals, and the immutable bundled runtime/model paths.
  model=external_checkpoint if external_checkpoint is not None else Path(os.environ.get('AFS_ROTO_MODEL_RESOURCE',''))
  if not model.is_file():raise ValueError('Fixed Roto model resource missing')
  request={'version':VERSION,'id':token,'op':'analyze','directory':str(root),'model':str(model),'device':header['device'],'source_size':[max(w for _,w,_ in dims),max(h for _,_,h in dims)],'seed':header['seed_ordinal'],'reverse':header['reverse'],'band':float(header['band']),'refine_only':header['refine_only'],'defer_refinement':True,'frames':frames,'strokes':[{'id':f'broker-{i}','frame':s['ordinal'],'mode':s['mode'],'radius':float(s['radius']),'points':s['points']} for i,s in enumerate(strokes)]}
  if not header['refine_only']:request['_seed_gate']=seed_gate
  # Suppress legacy progress JSON; stdout is exclusively framed broker records.
  transcript=io.StringIO()
  with contextlib.redirect_stdout(transcript):analyze(request)
  events=[]
  for line in transcript.getvalue().splitlines():
   try:events.append(json.loads(line))
   except json.JSONDecodeError:raise ValueError('Roto emitted invalid internal event')
  if not events:raise ValueError('Roto analysis returned no events')
  failed=next((e for e in events if e.get('stage') in ('error','cancelled')),None)
  if failed is not None:raise ValueError(f"Roto analysis stopped: {str(failed.get('message','cancelled'))[:160]}")
  if events[-1].get('stage')!='complete':raise ValueError('Roto analysis ended without completion')
  expected_ordinals=set(ordinals) if header['refine_only'] else {o for o in ordinals if (o<=header['seed_ordinal'] if header['reverse'] else o>=header['seed_ordinal'])}
  completed_ordinals={e['frame'] for e in events if e.get('stage')=='frame'}
  if completed_ordinals!=expected_ordinals:raise ValueError('Roto result frame set incomplete')
  outputs=[];result_bytes=0
  for ordinal,width,height in dims:
   if ordinal not in expected_ordinals:continue
   selection_path=root/f'seg-{ordinal}.png'
   if not selection_path.is_file():continue
   with Image.open(selection_path) as image:
    if image.mode!='L' or image.size!=(width,height):raise ValueError('Invalid selection artifact')
    selection=np.asarray(image,dtype=np.uint8).tobytes()
   alpha=b''
   result_bytes+=len(selection)
   if result_bytes>BROKER_MAX_OUTPUT:raise ValueError('Broker result limit exceeded')
   outputs.append((ordinal,width,height,alpha,selection))
  if not outputs:raise ValueError('Roto produced no matte frames')
  response={'protocol':3,'operation':'complete','token':token,'alpha_ready':False,'frames':[{'ordinal':o,'width':w,'height':h,'alpha16_len':len(a),'selection8_len':len(s),'absent':next(e for e in events if e.get('stage')=='frame' and e['frame']==o).get('absent',False),'presence_logit':next(e for e in events if e.get('stage')=='frame' and e['frame']==o).get('presence_logit')} for o,w,h,a,s in outputs]}
  encoded=json.dumps(response,separators=(',',':')).encode()
  if len(encoded)>BROKER_MAX_HEADER:raise ValueError('Broker result header exceeds limit')
  sys.stdout.buffer.write(struct.pack('>I',len(encoded)));sys.stdout.buffer.write(encoded)
  for _,_,_,alpha,selection in outputs:sys.stdout.buffer.write(selection)
  sys.stdout.buffer.flush()
 except ValueError as exc:
  # The bounded message identifies protocol/runtime validation failures; never
  # include request bodies, stroke coordinates, or caller-provided paths.
  print(f'Roto broker failed: ValueError: {str(exc)[:160]}',file=sys.stderr,flush=True)
  return 2
 except BaseException as exc:
  # No diagnostic JSON on stdout: the host treats premature EOF/exit as error.
  print(f'Roto broker failed: {type(exc).__name__}',file=sys.stderr,flush=True)
  return 2
 finally:
  if root is not None:shutil.rmtree(root,ignore_errors=True)
 return 0

if __name__=='__main__':
 if sys.argv[1:]==['--mps-probe']:
  try:
   torch.set_num_threads(1)
   print(json.dumps(mps_capability_probe(),separators=(',',':')),flush=True)
  except Exception as exc:
   print(json.dumps({'protocol':1,'status':'error','message':str(exc)[:512]},separators=(',',':')),flush=True)
   raise SystemExit(2)
 elif sys.argv[1:]==['--stdio-broker-v3-external']:
  raise SystemExit(broker_main(external_model=True))
 elif sys.argv[1:]==['--stdio-broker-v3']:
  raise SystemExit(broker_main())
 else:
  main()
